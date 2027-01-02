//! Applying an organise plan (organise spec §9, §10): every item is
//! re-validated against the plan, moved or copied through the journaled
//! [`Writer`] (never replacing anything), with one directory index for the
//! whole run, manual identities following moved ROMs, a pause on a full,
//! read-only or vanished volume and a resume into the same journal, so one
//! undo reverts every run of a job.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::archive::{open_archive_with, FoundTool, Limits, ToolsOnDemand};
use crate::art::choices::{ArtChoices, CHOICES_FILE};
use crate::dedupe::apply::{in_the_trash, trash_file, SavesNow, TrashStep};
use crate::dedupe::proof::{looks_whole, proves_paths, Proof, Tools};
use crate::dedupe::units::UnitKind;
use crate::dedupe::Relation;
use crate::disc::sheets::SheetKind;
use crate::extras::index::{read_index, IndexRead};
use crate::extras::ops::{write_organized, OrganizedIndex, PlacedExtra};
use crate::identify::overrides::{Overrides, OVERRIDES_FILE};
use crate::jobs::ItemErrorKind;
use crate::organize::extract::{
    archive_unchanged, crash_point, decode_total, dispose_archive, extract_and_commit, m3u_text,
    m3u_text_in_order, Adopted, ArchiveFate, CommitRequest, ExtractError, ExtractRequest,
    ExtractTick,
};
use crate::organize::plan::{
    ArchiveAfter, Companion, ExtractEntry, ExtractSource, GameRole, ItemKind, OnTaken,
    OrganizeAction, OrganizeItem, OrganizePhase, OrganizePlan, OrganizeProgress, Transfer,
    TransferMode, SPACE_RESERVE,
};
use crate::organize::target::DirIndex;
use crate::organize::walk::plain_tree;
use crate::progress::PauseKind;
use crate::volumes::{disk_space, existing_ancestor};
use crate::write::trash::TrashBackend;
use crate::write::{
    bring::job_kind, file_matches_fp, is_disk_gone, job_archive_steps, job_transfers,
    put_asides_back, same_volume, ArchiveRecord, ArchiveStep, Collision, DirOutcome, Fingerprint,
    JobKind, JobMeta, MoveOutcome, TransferRecord, WriteError, Writer,
};

/// What happened to one item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ItemStatus {
    Moved,
    Copied,
    /// A move across volumes copied the file but could not delete the
    /// source: both exist.
    CopiedNotRemoved,
    /// The archive's entries were extracted and committed; in move mode
    /// with nothing left in it, the archive went to the Trash.
    Extracted,
    /// Extracted, but the archive meant for the Trash stays where it was
    /// (no Trash on its volume, the Trash refused it, or it changed).
    ExtractedKept,
    /// A duplicate set aside in the pile's quarantine (`targets` say
    /// where its files are now).
    Quarantined,
    /// A duplicate sent to the Trash (`targets` are its places there, when
    /// the OS said).
    Trashed,
    Skipped {
        reason: SkipReason,
    },
    Failed {
        kind: ItemErrorKind,
        detail: String,
    },
}

/// Why an item was not moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkipReason {
    /// A source's size or modification time differs from the plan.
    ChangedSincePlan,
    /// A duplicate, an old update or a demo: what was to stay in its place
    /// is gone, is not whole, or has not everything that would leave.
    KeeperUnproven,
    SourceMissing,
    /// The same content already sits at the target.
    AlreadyPresent,
    /// A file of a set is taken at the target: the whole set stays.
    CollisionSet,
    /// A review item without the user's answer.
    NotDecided,
    Cancelled,
    /// The external tool the plan opened the archive with is gone or is
    /// another version now.
    ToolGone,
    /// A duplicate meant for the Trash: its volume has none, or the Trash
    /// refused it. It stays where it was.
    TrashUnavailable,
    /// Its place is taken and the plan refuses another name
    /// ([`OnTaken::Refuse`]).
    TargetTaken,
    /// The game went on from where this job had put it, before the job
    /// ended: the rest of it stays where it is.
    MovedOn,
}

/// One item of the plan and what happened to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemOutcome {
    /// The plan item's id.
    pub item: usize,
    #[serde(flatten)]
    pub status: ItemStatus,
    /// Where its files are now (absolute): ROM or set members, then
    /// companions.
    pub targets: Vec<PathBuf>,
    /// Its licences that stayed where they were (absolute; game folders
    /// spec D17): their rename failed, so they were never copied. Left
    /// out of the JSON when none did.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub licences_left: Vec<PathBuf>,
    /// Its other companions that stayed (absolute): they could not be read
    /// or written, or their name is taken at the target (only with
    /// [`OnTaken::Refuse`]). Left out of the JSON when none did.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub companions_left: Vec<PathBuf>,
    /// Its files that a program had open (absolute), so its originals stay
    /// besides the copies ([`ItemStatus::CopiedNotRemoved`]). Left out of
    /// the JSON when none was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub in_use: Vec<PathBuf>,
}

/// What an apply (or resume) did.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OrganizeReport {
    /// The journal of the job; `None` when nothing changed.
    pub job: Option<String>,
    pub moved: usize,
    pub copied: usize,
    /// Archives whose entries were extracted (left out of the JSON when
    /// none was).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub extracted: usize,
    pub skipped: usize,
    pub failed: usize,
    /// Duplicates set aside or sent to the Trash (left out of the JSON
    /// when none was).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub set_aside: usize,
    pub items: Vec<ItemOutcome>,
    /// Set when the run stopped on a full, read-only or vanished volume.
    pub paused: Option<PauseKind>,
    /// Which of those it was (`disk-full`, `write-denied`, `volume-gone`).
    #[serde(default)]
    pub pause_reason: Option<ItemErrorKind>,
    /// Items not attempted yet: what a resume does.
    pub resumable_items: Vec<usize>,
    /// Unreadable `extras.json` files copied aside (absolute) before the
    /// index of a game whose extras were placed was written (extras spec
    /// D5). Left out of the JSON when none was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extras_saved: Vec<PathBuf>,
    /// `Extras/` folders (absolute) whose placed extras got no record:
    /// the index could not be written. The files are in place; the panel
    /// lists them as found. Left out of the JSON when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extras_unwritten: Vec<PathBuf>,
    /// Originals (absolute, under their new names) that were about to be
    /// deleted and whose name another file took: they stay beside it. Left out of the JSON when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub originals_renamed: Vec<PathBuf>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// What apply needs besides the plan.
pub struct ApplyEnv<'a> {
    pub data_dir: &'a Path,
    pub progress: &'a (dyn Fn(OrganizeProgress) + Sync),
    /// Checked between items, and between and inside the entries of an
    /// extraction until its files are renamed into place.
    pub cancel: &'a AtomicBool,
    /// Where move mode sends an archive whose entries were all extracted.
    pub trash: &'a dyn TrashBackend,
    /// The external tools extractions may use; `None` finds them on first
    /// need (never inside the source or target roots).
    pub tools: Option<&'a [FoundTool]>,
    /// Where the manual identities and art choices to rekey live; `None`
    /// = `data_dir` (the CLI keeps them there; the app in its own data
    /// folder, apart from a custom backup location).
    pub overrides_dir: Option<&'a Path>,
    /// The job group and library location the journal is tagged with
    /// (library A.2 D45); ignored when resuming.
    pub tag: crate::write::JournalTag,
    /// Set by the app when a drive of the source or target left (A.2
    /// D56): checked between items, after `cancel`, and pauses as
    /// `VolumeGone`.
    pub volume_lost: Option<&'a AtomicBool>,
}

#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    #[error("not enough space: {needed} bytes needed, {free} free")]
    NoSpace { needed: u64, free: u64 },
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error("the plan of job {0} is missing")]
    NoPlan(String),
    /// The job was undone: resuming it would redo it in a journal undo no
    /// longer lists.
    #[error("job {0} was undone: there is nothing to resume")]
    Undone(String),
    /// A duplicates plan or its decisions cannot be applied (nothing was
    /// written).
    #[error(transparent)]
    Dedupe(#[from] crate::dedupe::DedupeError),
}

/// Apply progress is reported at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

#[cfg(feature = "test-util")]
type FreeSpaceFn = fn(&Path) -> Option<u64>;

#[cfg(feature = "test-util")]
thread_local! {
    static FREE_SPACE: std::cell::Cell<Option<FreeSpaceFn>> = const { std::cell::Cell::new(None) };
    static CLUSTER_SIZE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    static LAST_DIR_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Test hook: makes [`free_space`] (and [`user_available`]) on the calling
/// thread answer with `f`. `None` clears it.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn set_free_space_override(f: Option<FreeSpaceFn>) {
    FREE_SPACE.with(|c| c.set(f));
}

/// Test hook: makes [`cluster_size`] on the calling thread answer
/// `bytes`. `None` clears it.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn set_cluster_size_override(bytes: Option<u64>) {
    CLUSTER_SIZE.with(|c| c.set(bytes));
}

/// Test hook: how many folders the last apply on the calling thread
/// listed into its directory index.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn last_apply_dir_reads() -> usize {
    LAST_DIR_READS.with(std::cell::Cell::get)
}

/// Bytes free for this user on the volume holding `path` (or its nearest
/// existing parent); `None` when it cannot be told. The same as
/// [`user_available`].
pub fn free_space(path: &Path) -> Option<u64> {
    user_available(path)
}

/// Bytes the calling user may still write on the volume holding `path`
/// (or its nearest existing parent): `statvfs` `f_bavail × f_frsize`
/// (blocks reserved for root are not counted), Windows
/// `GetDiskFreeSpaceExW`'s caller quota. `None` when it cannot be told.
pub fn user_available(path: &Path) -> Option<u64> {
    #[cfg(feature = "test-util")]
    if let Some(f) = FREE_SPACE.with(std::cell::Cell::get) {
        return f(path);
    }
    disk_space(path).map(|s| s.free)
}

/// The allocation unit of the volume holding `path` (or its nearest
/// existing parent): every file takes a whole number of these. `statvfs`
/// `f_frsize`, Windows `GetDiskFreeSpaceW` sectors per cluster × bytes
/// per sector. `None` when it cannot be told.
pub fn cluster_size(path: &Path) -> Option<u64> {
    #[cfg(feature = "test-util")]
    if let Some(bytes) = CLUSTER_SIZE.with(std::cell::Cell::get) {
        return Some(bytes);
    }
    os_cluster_size(existing_ancestor(path)?).filter(|&c| c > 0)
}

#[cfg(unix)]
fn os_cluster_size(path: &Path) -> Option<u64> {
    let st = crate::volumes::statvfs_of(path)?;
    #[allow(clippy::unnecessary_cast)]
    Some(st.f_frsize as u64)
}

#[cfg(windows)]
fn os_cluster_size(path: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceW, GetVolumePathNameW};
    let wide = crate::volumes::wide_path(path);
    let mut root = [0u16; 1024];
    // SAFETY: `wide` is NUL-terminated and `root` holds `len` u16s.
    let ok = unsafe { GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) };
    if ok == 0 {
        return None;
    }
    let (mut sectors, mut bytes, mut free, mut total) = (0u32, 0u32, 0u32, 0u32);
    // SAFETY: `root` was NUL-terminated by the call above (a volume root
    // with its trailing backslash); the outputs are valid pointers.
    let ok = unsafe {
        GetDiskFreeSpaceW(
            root.as_ptr(),
            &mut sectors,
            &mut bytes,
            &mut free,
            &mut total,
        )
    };
    (ok != 0).then(|| u64::from(sectors) * u64::from(bytes))
}

#[cfg(not(any(unix, windows)))]
fn os_cluster_size(_: &Path) -> Option<u64> {
    None
}

/// Applies `plan`: the `Auto` items with a target are moved (or copied)
/// into place. The plan is saved next to the journal before the first
/// action, so a paused or interrupted job can be resumed.
pub fn apply_organize(plan: &OrganizePlan, env: &ApplyEnv) -> Result<OrganizeReport, ApplyError> {
    let mut report = OrganizeReport::default();
    not_decided(plan, &mut report);
    let pending: Vec<&OrganizeItem> = plan.items.iter().filter(|i| applicable(i)).collect();
    if pending.is_empty() {
        return Ok(report);
    }
    let created = match prepare_roots(plan, false) {
        Ok(created) => created,
        Err(reason) => {
            pause(&mut report, reason, &pending);
            return Ok(report);
        }
    };
    let begun = check_space(plan, &pending, 0).and_then(|()| {
        Writer::begin_with(
            &plan.target_root,
            env.data_dir,
            JobMeta {
                kind: JobKind::Organize,
                source_root: Some(plan.source_root.clone()),
                created_roots: created.clone(),
                extra_roots: plan.emulator_roots.iter().map(|r| r.path.clone()).collect(),
                import: plan.import.clone(),
                overrides_dir: env.overrides_dir.map(Path::to_path_buf),
                tag: env.tag.clone(),
                device: None,
                plan: None,
            },
        )
        .map_err(ApplyError::from)
    });
    let writer = match begun {
        Ok(writer) => writer,
        Err(e) => {
            remove_created(&created);
            return Err(e);
        }
    };
    if let Err(e) = save_plan(env.data_dir, writer.job_id(), plan) {
        if writer.discard().is_ok() {
            remove_created(&created);
        }
        return Err(e.into());
    }
    Ok(Run::new(plan, env, writer, false, Vec::new()).run(&pending, 0, report))
}

/// Continues the paused or interrupted job `job` from its saved plan:
/// items the journal shows as done are counted, the rest are re-validated
/// and applied into the same journal.
pub fn resume_organize(job: &str, env: &ApplyEnv) -> Result<OrganizeReport, ApplyError> {
    // Before anything is read: the path of its card may be of another one.
    if job_kind(env.data_dir, job) == Some(JobKind::Bring) {
        return Err(WriteError::NeedsDevice(job.to_string()).into());
    }
    let plan = load_plan(env.data_dir, job)?;
    let mut report = OrganizeReport::default();
    not_decided(&plan, &mut report);
    let records = job_transfers(env.data_dir, job)?;
    // Before what is where says how far the job went.
    let both = |r: &TransferRecord| [r.from.clone(), r.target.clone()];
    let paths: Vec<PathBuf> = records.iter().flat_map(both).collect();
    // One whose name was taken is beside it, where the user sees it.
    report.originals_renamed = put_asides_back(job, &paths);
    let steps = job_archive_steps(env.data_dir, job)?;
    let applicable: Vec<&OrganizeItem> = plan.items.iter().filter(|i| applicable(i)).collect();
    let mut pending = Vec::new();
    let mut started = HashMap::new();
    // Extras earlier runs placed: their index is written again only when
    // it does not say all of it yet (a crash before the write).
    let mut earlier_extras = Vec::new();
    // Bytes of the entries earlier runs already extracted: they take no
    // more room (adjustments spec D17 checks extractions up front).
    // A folder game's copied files count too when the plan copies.
    let mut in_place: u64 = 0;
    let crosses = crosses_volumes(&plan);
    for item in &applicable {
        if moved_on(&plan, item, &records) {
            let reason = SkipReason::MovedOn;
            record_outcome(
                &mut report,
                item.id,
                ItemStatus::Skipped { reason },
                Vec::new(),
            );
            continue;
        }
        if item.is_set_aside() {
            match set_aside_done(&plan, item, &records, &steps) {
                Some((status, targets)) => record_outcome(&mut report, item.id, status, targets),
                None => pending.push(*item),
            }
            continue;
        }
        if item.kind == ItemKind::Folder {
            match folder_done(&plan, item, &records) {
                Some((status, targets)) => record_outcome(&mut report, item.id, status, targets),
                None => {
                    if crosses {
                        in_place = in_place.saturating_add(copied_bytes(item, &records));
                    }
                    pending.push(*item);
                }
            }
            continue;
        }
        if matches!(item.transfer, Transfer::Extract { .. }) {
            let journal = ExtractJournal::of(&plan, item, &records, &steps);
            match journal.done(&plan, item) {
                Some((status, mut targets)) if !has_leftovers(&plan, item, &records) => {
                    targets.extend(companion_records(&plan, item, &records));
                    record_outcome(&mut report, item.id, status, targets)
                }
                _ => {
                    in_place = in_place.saturating_add(journal.completed_bytes(item));
                    pending.push(*item);
                }
            }
            continue;
        }
        match finished_record(&plan, item, &records) {
            Some(record) => {
                let status = match (record.copied, plan.mode) {
                    (false, _) => ItemStatus::Moved,
                    (true, TransferMode::Copy) => ItemStatus::Copied,
                    (true, TransferMode::Move) => ItemStatus::CopiedNotRemoved,
                };
                if has_leftovers(&plan, item, &records) {
                    // The ROM is in place but set members or companions
                    // are not (a pause or a crash in the middle of the
                    // item): the run finishes them.
                    started.insert(item.id, (status, record.target.clone()));
                    pending.push(*item);
                } else {
                    if let Some(placed) = placed_of(item, &record.target) {
                        earlier_extras.push(placed);
                    }
                    let targets = item_targets(&plan, item, &records);
                    record_outcome(&mut report, item.id, status, targets);
                }
            }
            None => pending.push(*item),
        }
    }
    let done = applicable.len() - pending.len();
    if let Err(reason) = prepare_roots(&plan, true) {
        report.job = Some(job.to_string());
        pause(&mut report, reason, &pending);
        return Ok(report);
    }
    check_space(&plan, &pending, in_place)?;
    let writer = Writer::resume(&plan.target_root, env.data_dir, job)?;
    writer.clean_temps(&target_dirs(&plan, &applicable));
    let mut run = Run::new(&plan, env, writer, true, records);
    run.started = started;
    run.archive_steps = steps;
    for placed in earlier_extras {
        run.note_placed(placed);
    }
    Ok(run.run(&pending, done, report))
}

/// Bytes of the folder item `item` that earlier runs already copied to
/// the target, never more than the item.
fn copied_bytes(item: &OrganizeItem, records: &[TransferRecord]) -> u64 {
    let copied: BTreeMap<&Path, u64> = records
        .iter()
        .filter(|r| r.item == Some(item.id) && r.finished && r.extracted.is_none())
        .filter_map(|r| {
            let meta = fs::symlink_metadata(&r.target).ok()?;
            meta.file_type()
                .is_file()
                .then_some((r.target.as_path(), meta.len()))
        })
        .collect();
    copied
        .values()
        .copied()
        .fold(0, u64::saturating_add)
        .min(item.size)
}

/// Items apply moves: automatic ones with a target (review items become
/// automatic only through the user's decisions), and duplicates set aside
/// as they are (never extracted first).
fn applicable(item: &OrganizeItem) -> bool {
    (item.action == OrganizeAction::Auto && item.target.is_some())
        || (item.is_set_aside() && item.transfer == Transfer::AsIs)
}

/// Review items are reported as waiting for the user.
fn not_decided(plan: &OrganizePlan, report: &mut OrganizeReport) {
    for item in plan
        .items
        .iter()
        .filter(|i| i.action == OrganizeAction::Review)
    {
        let status = ItemStatus::Skipped {
            reason: SkipReason::NotDecided,
        };
        record_outcome(report, item.id, status, Vec::new());
    }
}

fn record_outcome(
    report: &mut OrganizeReport,
    item: usize,
    status: ItemStatus,
    targets: Vec<PathBuf>,
) {
    match status {
        ItemStatus::Moved => report.moved += 1,
        ItemStatus::Copied | ItemStatus::CopiedNotRemoved => report.copied += 1,
        ItemStatus::Extracted | ItemStatus::ExtractedKept => report.extracted += 1,
        ItemStatus::Quarantined | ItemStatus::Trashed => report.set_aside += 1,
        ItemStatus::Skipped { .. } => report.skipped += 1,
        ItemStatus::Failed { .. } => report.failed += 1,
    }
    report.items.push(ItemOutcome {
        item,
        status,
        targets,
        licences_left: Vec::new(),
        companions_left: Vec::new(),
        in_use: Vec::new(),
    });
}

fn pause(report: &mut OrganizeReport, reason: ItemErrorKind, rest: &[&OrganizeItem]) {
    pause_as(report, reason, PauseKind::Volume, rest);
}

fn pause_as(
    report: &mut OrganizeReport,
    reason: ItemErrorKind,
    kind: PauseKind,
    rest: &[&OrganizeItem],
) {
    report.paused = Some(kind);
    report.pause_reason = Some(reason);
    report.resumable_items = rest.iter().map(|i| i.id).collect();
}

/// Makes the target root exist when D19 allows it: the folders created,
/// outermost first, for the journal header; `Err` pauses as volume gone.
/// A resumed job never creates its root (plan P-4): its writer already
/// began, so a root missing now vanished.
fn prepare_roots(plan: &OrganizePlan, resumed: bool) -> Result<Vec<PathBuf>, ItemErrorKind> {
    use super::roots::{roots_state, OsRootProbe, RootsState};
    let mounts = crate::volumes::mount_parents();
    // The target root, then each emulator data folder the plan writes
    // into (mods spec D17): the same D19 rule with its own anchor.
    let roots = std::iter::once((&plan.target_root, plan.target_anchor.as_ref())).chain(
        plan.emulator_roots
            .iter()
            .map(|r| (&r.path, r.anchor.as_ref())),
    );
    // Every root is judged before any folder is made: creating the target
    // first would otherwise move a sibling emulator folder's nearest
    // existing ancestor off its recorded anchor (`card/roms` and
    // `card/azahar` under a new `card/`).
    let mut to_make = Vec::new();
    for (root, anchor) in roots {
        match roots_state(&plan.source_root, root, anchor, &mounts, &OsRootProbe) {
            RootsState::Ready => {}
            RootsState::CreateTarget { missing } if !resumed => to_make.push(missing),
            RootsState::VolumeGone | RootsState::CreateTarget { .. } => {
                return Err(ItemErrorKind::VolumeGone);
            }
        }
    }
    let mut made: Vec<PathBuf> = Vec::new();
    for missing in to_make {
        for dir in missing {
            if made.contains(&dir) {
                continue;
            }
            // One level at a time, never `create_dir_all`: a volume
            // pulled meanwhile fails here instead of being recreated on
            // the system disk.
            match fs::create_dir(&dir) {
                Ok(()) => made.push(dir),
                Err(e) if e.kind() == ErrorKind::AlreadyExists && dir.is_dir() => {}
                Err(_) => {
                    remove_created(&made);
                    return Err(ItemErrorKind::VolumeGone);
                }
            }
        }
    }
    Ok(made)
}

/// Removes the target folders [`prepare_roots`] created, innermost first,
/// when the job did not start after all (only empty ones go).
fn remove_created(created: &[PathBuf]) {
    for dir in created.iter().rev() {
        let _ = crate::write::remove_dir(dir);
    }
}

/// `volume-gone` when the source or the target root is not there.
fn roots_gone(plan: &OrganizePlan) -> Option<ItemErrorKind> {
    (!plan.source_root.is_dir() || !plan.target_root.is_dir()).then_some(ItemErrorKind::VolumeGone)
}

/// Bytes from which Organizar asks before writing (systems batch 3 D23):
/// 10 GB, decimal.
pub const LARGE_TRANSFER: u64 = 10_000_000_000;

/// What a plan writes to its target when that reaches [`LARGE_TRANSFER`]
/// (systems batch 3 D23): the numbers the confirmation shows and the
/// apply gate checks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LargeTransfer {
    /// Bytes written to the target.
    pub bytes: u64,
    /// Items that write them.
    pub items: usize,
    /// Copy mode (a move across volumes copies, then removes: `false`).
    pub copies: bool,
    /// Bytes free for this user on the target volume; `None` when it
    /// cannot be told (network shares).
    pub free: Option<u64>,
    /// The mounted volume holding the target (longest path prefix in
    /// [`crate::volumes::mounted_volumes`]), else the target folder's own
    /// name.
    pub volume: String,
    /// The items asked one by one (adjustments spec D15), in plan order.
    pub huge: Vec<HugeItem>,
    /// Bytes of every non-huge item (D16b: the aggregate question asks for
    /// these only when they alone reach [`LARGE_TRANSFER`]).
    pub rest: u64,
}

/// One item asked on its own before apply (adjustments spec D15): it
/// alone, with the overlays that follow it, writes [`LARGE_TRANSFER`] or
/// more to the target, or it extracts a folder game out of an archive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HugeItem {
    /// [`OrganizeItem::id`].
    pub item: usize,
    /// The item's file or folder name in the pile.
    pub name: String,
    pub system: String,
    /// Bytes this item writes, its followers included (shadPS4 overlays,
    /// systems batch 3 D11 e).
    pub bytes: u64,
    /// The item is extracted out of an archive.
    pub extract: bool,
    /// The items that follow it (they are left with it when it is
    /// declined), in plan order.
    pub followers: Vec<usize>,
}

/// What the user confirmed (adjustments spec D16): every huge item they
/// accepted and the bytes they were shown for the decided plan.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LargeConfirm {
    pub bytes: u64,
    pub items: Vec<usize>,
}

#[cfg(feature = "test-util")]
thread_local! {
    static LARGE_TRANSFER_AT: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Test builds only: a threshold in this environment variable (decimal
/// bytes) replaces [`LARGE_TRANSFER`], so end-to-end tests of the CLI
/// never write 10 GB.
#[cfg(feature = "test-util")]
pub const LARGE_TRANSFER_ENV: &str = "COVERLY_TEST_LARGE_TRANSFER";

/// Test hook: makes [`large_transfer`] on the calling thread use `bytes`
/// as its threshold. `None` clears it.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn set_large_transfer_override(bytes: Option<u64>) {
    LARGE_TRANSFER_AT.with(|c| c.set(bytes));
}

/// The bytes from which an item is asked on its own, or a plan as a whole
/// ([`LARGE_TRANSFER`], or a test build's override).
pub fn large_transfer_threshold() -> u64 {
    #[cfg(feature = "test-util")]
    {
        if let Some(bytes) = LARGE_TRANSFER_AT.with(std::cell::Cell::get) {
            return bytes;
        }
        if let Some(bytes) = std::env::var(LARGE_TRANSFER_ENV)
            .ok()
            .and_then(|v| v.trim().parse().ok())
        {
            return bytes;
        }
    }
    LARGE_TRANSFER
}

/// The bytes `item` of `plan` writes to its target, `None` when it writes
/// nothing there (systems batch 3 D23, [`check_space`]'s rule): the
/// items apply writes (automatic, with a target; an undecided review item
/// is skipped, a duplicate set aside stays on the pile's volume), as they
/// are in copy mode or across volumes, plus the bytes extractions write
/// in any mode. A same-volume move is a rename and counts nothing.
fn written_bytes(item: &OrganizeItem, crosses: bool) -> Option<u64> {
    if item.action != OrganizeAction::Auto || item.target.is_none() {
        return None;
    }
    match &item.transfer {
        Transfer::Extract { bytes, .. } => Some(*bytes),
        Transfer::AsIs if crosses => Some(item.size),
        Transfer::AsIs => None,
    }
}

/// Whether `plan` copies (copy mode, or a move across volumes).
fn crosses_volumes(plan: &OrganizePlan) -> bool {
    plan.mode == TransferMode::Copy || !same_volume(&plan.source_root, &plan.target_root)
}

/// For each item of `plan` that moves in, the shadPS4 overlays that
/// follow it (systems batch 3 D11): a PS4 item whose target sits beside
/// the base's, named like it plus an update suffix (what
/// `sibling_targets` gave it). Keyed by item position.
fn overlay_followers(plan: &OrganizePlan) -> HashMap<usize, Vec<usize>> {
    let ps4 = |i: &OrganizeItem| i.system_id.as_deref() == Some("ps4") && i.moves_in();
    let mut by_target: HashMap<(PathBuf, String), usize> = HashMap::new();
    for (pos, item) in plan.items.iter().enumerate().filter(|(_, i)| ps4(i)) {
        if let Some(t) = &item.target {
            let name = t
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let dir = t.parent().map(Path::to_path_buf).unwrap_or_default();
            by_target.insert((dir, name), pos);
        }
    }
    let mut followers: HashMap<usize, Vec<usize>> = HashMap::new();
    for (pos, item) in plan.items.iter().enumerate().filter(|(_, i)| ps4(i)) {
        let Some(t) = &item.target else { continue };
        let Some(name) = t.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let dir = t.parent().map(Path::to_path_buf).unwrap_or_default();
        let base = crate::consoles::sony::UPDATE_SUFFIXES.iter().find_map(|s| {
            let stem = crate::organize::target::strip_suffix_ignoring_case(&name, s)?;
            by_target
                .get(&(dir.clone(), stem.to_lowercase()))
                .copied()
                .filter(|&b| b != pos)
        });
        if let Some(base) = base {
            followers.entry(base).or_default().push(pos);
        }
    }
    followers
}

/// What `plan` writes to its target, when that reaches
/// [`LARGE_TRANSFER`] or when an item has to be asked on its own
/// (systems batch 3 D23, adjustments spec D15): the items apply writes
/// (automatic, with a target; an undecided review item is skipped, a
/// duplicate set aside stays on the pile's volume), in copy mode or
/// across volumes, plus the bytes extractions write in any mode. A
/// same-volume move is a rename and counts nothing. An item is huge when
/// it alone, with the overlays that follow it, writes the threshold or
/// more, or when it extracts a folder game out of an archive (any size);
/// `rest` is what every other item writes.
pub fn large_transfer(plan: &OrganizePlan) -> Option<LargeTransfer> {
    let crosses = crosses_volumes(plan);
    let threshold = large_transfer_threshold();
    // An overlay follows only a base apply writes: under a base still to
    // review (skipped), it is weighed on its own.
    let mut followers = overlay_followers(plan);
    followers.retain(|&base, _| {
        plan.items
            .get(base)
            .is_some_and(|b| written_bytes(b, crosses).is_some())
    });
    let following: std::collections::HashSet<usize> =
        followers.values().flatten().copied().collect();
    let mut bytes: u64 = 0;
    let mut items = 0usize;
    let mut huge = Vec::new();
    let mut huge_bytes: u64 = 0;
    for (pos, item) in plan.items.iter().enumerate() {
        if let Some(add) = written_bytes(item, crosses) {
            bytes = bytes.saturating_add(add);
            items += 1;
        }
        if following.contains(&pos) || !item.moves_in() {
            continue;
        }
        let Some(own) = written_bytes(item, crosses) else {
            continue;
        };
        let follow: Vec<usize> = followers.get(&pos).cloned().unwrap_or_default();
        let with_followers = follow
            .iter()
            .filter_map(|&f| plan.items.get(f))
            .filter_map(|f| written_bytes(f, crosses))
            .fold(own, u64::saturating_add);
        let extract = matches!(item.transfer, Transfer::Extract { .. });
        let folder_game = matches!(
            item.transfer,
            Transfer::Extract {
                folder_game: true,
                ..
            }
        );
        if with_followers >= threshold || folder_game {
            huge_bytes = huge_bytes.saturating_add(with_followers);
            huge.push(HugeItem {
                item: item.id,
                name: item
                    .sources
                    .first()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                system: item.system_id.clone().unwrap_or_default(),
                bytes: with_followers,
                extract,
                followers: follow
                    .iter()
                    .filter_map(|&f| plan.items.get(f))
                    .map(|f| f.id)
                    .collect(),
            });
        }
    }
    (bytes >= threshold || !huge.is_empty()).then(|| LargeTransfer {
        bytes,
        items,
        copies: plan.mode == TransferMode::Copy,
        free: user_available(&plan.target_root),
        volume: volume_name(&plan.target_root),
        rest: bytes.saturating_sub(huge_bytes),
        huge,
    })
}

/// The apply gate shared by the app and the CLI (adjustments spec D16):
/// `plan` (the decided plan) may start when it writes nothing to confirm,
/// or when `confirm` names every huge item and at least the bytes the
/// plan writes. Otherwise the numbers to confirm. Declined items are
/// already left in the decided plan, so they are not asked again.
pub fn gate(plan: &OrganizePlan, confirm: Option<&LargeConfirm>) -> Result<(), LargeTransfer> {
    let Some(t) = large_transfer(plan) else {
        return Ok(());
    };
    let ok = confirm
        .is_some_and(|c| t.huge.iter().all(|h| c.items.contains(&h.item)) && c.bytes >= t.bytes);
    if ok {
        Ok(())
    } else {
        Err(t)
    }
}

/// The name of the mounted volume holding `target` (the longest mount
/// path it sits under, compared by component), else `target`'s own name.
fn volume_name(target: &Path) -> String {
    crate::volumes::mounted_volumes()
        .into_iter()
        .filter(|v| target.starts_with(Path::new(&v.path)))
        .max_by_key(|v| Path::new(&v.path).components().count())
        .map(|v| v.name)
        .or_else(|| target.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| target.display().to_string())
}

/// What the items write to the target (what [`large_transfer`] counts:
/// extraction bytes in every mode, the item's size when copying or
/// crossing volumes; a duplicate set aside stays on the pile's volume)
/// needs that plus 1 % free on the target volume (adjustments spec D17).
/// `in_place` is what a resumed job already wrote of them (extracted
/// entries journaled complete). Unknown free space is not checked.
fn check_space(
    plan: &OrganizePlan,
    items: &[&OrganizeItem],
    in_place: u64,
) -> Result<(), ApplyError> {
    let crosses = crosses_volumes(plan);
    let sum: u64 = items
        .iter()
        .filter(|i| !i.is_set_aside())
        .filter_map(|i| match &i.transfer {
            Transfer::Extract { bytes, .. } => Some(*bytes),
            Transfer::AsIs if crosses => Some(i.size),
            Transfer::AsIs => None,
        })
        .fold(0u64, u64::saturating_add)
        .saturating_sub(in_place);
    if sum == 0 {
        return Ok(());
    }
    let needed = sum.saturating_add(sum.div_ceil(100));
    match free_space(&plan.target_root) {
        Some(free) if free < needed => Err(ApplyError::NoSpace { needed, free }),
        _ => Ok(()),
    }
}

fn plan_path(data_dir: &Path, job: &str) -> PathBuf {
    data_dir.join("jobs").join(format!("{job}.plan.json"))
}

fn save_plan(data_dir: &Path, job: &str, plan: &OrganizePlan) -> Result<(), WriteError> {
    let text = serde_json::to_vec_pretty(plan).map_err(|e| WriteError::Journal(e.to_string()))?;
    let path = plan_path(data_dir, job);
    let mut file = File::create_new(&path)?;
    io::Write::write_all(&mut file, &text)?;
    file.sync_all()?;
    Ok(())
}

/// The plan saved with organise job `job` (what [`resume_organize`]
/// continues from). [`ApplyError::NoPlan`] when there is none.
pub fn load_plan(data_dir: &Path, job: &str) -> Result<OrganizePlan, ApplyError> {
    let valid = !job.is_empty()
        && job
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid {
        return Err(ApplyError::NoPlan(job.to_string()));
    }
    let bytes = match fs::read(plan_path(data_dir, job)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Err(ApplyError::NoPlan(job.to_string()))
        }
        Err(e) => return Err(WriteError::Io(e).into()),
    };
    serde_json::from_slice(&bytes)
        .map_err(|e| WriteError::Journal(format!("plan of job {job}: {e}")).into())
}

/// A duplicate's files: where each goes in the pile's quarantine (the
/// plan's `dest` for the primary, the same place below the quarantine for
/// the other files of a set). Absolute.
fn set_aside_paths(plan: &OrganizePlan, item: &OrganizeItem) -> Vec<(PathBuf, PathBuf)> {
    let OrganizeAction::SetAside { dest, .. } = &item.action else {
        return Vec::new();
    };
    let src = &plan.source_root;
    // `dest` is `<quarantine>/<primary's path>`: the quarantine is what is
    // left once the primary's path is taken off.
    let base = item
        .sources
        .first()
        .and_then(|first| {
            let mut base = dest.clone();
            for _ in first.components() {
                if !base.pop() {
                    return None;
                }
            }
            dest.ends_with(first).then_some(base)
        })
        .or_else(|| dest.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    item.sources
        .iter()
        .enumerate()
        .map(|(i, rel)| {
            let to = if i == 0 {
                src.join(dest)
            } else {
                src.join(&base).join(rel)
            };
            (src.join(rel), to)
        })
        .collect()
}

/// A duplicate an earlier run of the job finished: every file in the
/// quarantine by the journal, or (Trash) every file's last line `trashed`.
fn set_aside_done(
    plan: &OrganizePlan,
    item: &OrganizeItem,
    records: &[TransferRecord],
    steps: &[ArchiveRecord],
) -> Option<(ItemStatus, Vec<PathBuf>)> {
    let paths = set_aside_paths(plan, item);
    if paths.is_empty() {
        return None;
    }
    if item.kind == ItemKind::Folder {
        // A folder game is set aside whole, never trashed (spec D19).
        let record = record_of(records, item.id, &paths[0].0)?;
        return Some((ItemStatus::Quarantined, vec![record.target.clone()]));
    }
    let mut targets = Vec::with_capacity(paths.len());
    for (from, _) in &paths {
        if plan.set_aside_trash {
            match last_step(steps, item.id, from) {
                Some(ArchiveStep::Trashed { trash }) => targets.extend(trash.clone()),
                _ => return None,
            }
        } else {
            targets.push(record_of(records, item.id, from)?.target.clone());
        }
    }
    // A companion still at its source with no line yet: the run stopped
    // before it followed.
    for companion in &item.companions {
        let from = plan.source_root.join(&companion.source);
        if let Some(record) = record_of(records, item.id, &from) {
            targets.push(record.target.clone());
        } else if let Some(step) = last_step(steps, item.id, &from) {
            if let ArchiveStep::Trashed { trash } = step {
                targets.extend(trash.clone());
            }
        } else if fs::symlink_metadata(&from).is_ok_and(|m| m.file_type().is_file()) {
            return None;
        }
    }
    let status = if plan.set_aside_trash {
        ItemStatus::Trashed
    } else {
        ItemStatus::Quarantined
    };
    Some((status, targets))
}

/// The newest archive line of `from` for item `id`.
fn last_step<'s>(steps: &'s [ArchiveRecord], id: usize, from: &Path) -> Option<&'s ArchiveStep> {
    steps
        .iter()
        .rev()
        .find(|s| s.item == Some(id) && s.from == from)
        .map(|s| &s.step)
}

/// A folder item an earlier run finished (spec D25): moved by one rename
/// (its journal line, the source gone), or, in move mode, copied file by
/// file with its source tree gone. A copy (copy mode, or a source that
/// could not be removed) is run again: it adopts its folder and skips
/// every file already verified, so nothing is copied twice.
fn folder_done(
    plan: &OrganizePlan,
    item: &OrganizeItem,
    records: &[TransferRecord],
) -> Option<(ItemStatus, Vec<PathBuf>)> {
    let folder = plan.source_root.join(item.sources.first()?);
    if let Some(record) = record_of(records, item.id, &folder) {
        return Some((ItemStatus::Moved, vec![record.target.clone()]));
    }
    if plan.mode != TransferMode::Move || fs::symlink_metadata(&folder).is_ok() {
        return None;
    }
    // The game folder at the target: a copied file's target without the
    // part of its path below the source folder.
    let top = records.iter().rev().find_map(|r| {
        if r.item != Some(item.id) || !r.finished || r.copied {
            return None;
        }
        let rel = r.from.strip_prefix(&folder).ok()?;
        let depth = rel.components().count();
        let mut top = r.target.clone();
        for _ in 0..depth {
            top = top.parent()?.to_path_buf();
        }
        Some(top)
    })?;
    Some((ItemStatus::Moved, vec![top]))
}

/// The journal record showing `item` done: its primary file was copied
/// (the copy finished), or moved and is no longer at its source.
fn finished_record<'r>(
    plan: &OrganizePlan,
    item: &OrganizeItem,
    records: &'r [TransferRecord],
) -> Option<&'r TransferRecord> {
    record_of(
        records,
        item.id,
        &plan.source_root.join(item.sources.first()?),
    )
}

/// The finished journal record of `from` (a file of `item`): a finished
/// copy that is still at its target (a set rolled back deletes the copies
/// it made), or a finished move whose source is gone. Files extracted
/// from an archive never count as the archive moved or copied.
fn record_of<'r>(
    records: &'r [TransferRecord],
    id: usize,
    from: &Path,
) -> Option<&'r TransferRecord> {
    records.iter().rev().find(|r| {
        r.item == Some(id)
            && r.extracted.is_none()
            && r.from == from
            && r.finished
            && if r.copied {
                fs::symlink_metadata(&r.target).is_ok_and(|m| m.file_type().is_file())
            } else {
                fs::symlink_metadata(from).is_err()
            }
    })
}

/// What the job moved of the main file of `item`, or of its folder, and is no
/// longer at its source.
fn went<'r>(
    plan: &OrganizePlan,
    item: &OrganizeItem,
    records: &'r [TransferRecord],
) -> Vec<&'r TransferRecord> {
    let Some(main) = item.sources.first().map(|s| plan.source_root.join(s)) else {
        return Vec::new();
    };
    let of_it = |r: &&TransferRecord| {
        r.item == Some(item.id)
            && r.finished
            && r.extracted.is_none()
            && match item.kind {
                ItemKind::Folder => r.from.starts_with(&main),
                _ => r.from == main,
            }
            && fs::symlink_metadata(&r.from).is_err()
    };
    records.iter().filter(of_it).collect()
}

/// Something of `item` is still where it was.
fn is_left(plan: &OrganizePlan, item: &OrganizeItem) -> bool {
    let files = item
        .sources
        .iter()
        .chain(item.companions.iter().map(|c| &c.source));
    files
        .map(|rel| plan.source_root.join(rel))
        .any(|from| fs::symlink_metadata(from).is_ok())
}

/// A move of `item` that stopped halfway, and whose game (its main file, or
/// all that went of a folder) is not where the job put it: the user moved it
/// on. What is left would only be sent to a place without its game.
fn moved_on(plan: &OrganizePlan, item: &OrganizeItem, records: &[TransferRecord]) -> bool {
    if plan.mode != TransferMode::Move || item.is_set_aside() || !is_left(plan, item) {
        return false;
    }
    let went = went(plan, item, records);
    !went.is_empty() && (went.iter()).all(|r| fs::symlink_metadata(&r.target).is_err())
}

/// The items of the stopped move `job` that are split: a file of each left
/// its old place, and another one did not.
pub(crate) fn halfway_items(data_dir: &Path, job: &str) -> std::collections::HashSet<usize> {
    let (Ok(plan), Ok(records)) = (load_plan(data_dir, job), job_transfers(data_dir, job)) else {
        return Default::default();
    };
    let halfway = |item: &&OrganizeItem| {
        applicable(item)
            && is_left(&plan, item)
            && records.iter().any(|r| {
                r.item == Some(item.id)
                    && r.finished
                    && r.extracted.is_none()
                    && fs::symlink_metadata(&r.from).is_err()
                    && fs::symlink_metadata(&r.target).is_ok()
            })
    };
    plan.items.iter().filter(halfway).map(|i| i.id).collect()
}

/// Set members or companions of a started item still at their source
/// without a finished record: what a resume still has to transfer.
fn has_leftovers(plan: &OrganizePlan, item: &OrganizeItem, records: &[TransferRecord]) -> bool {
    let members = item.sources.iter().skip(1);
    let companions = item.companions.iter().map(|c| &c.source);
    let unwritten = item
        .playlist
        .as_ref()
        .is_some_and(|p| fs::symlink_metadata(plan.target_root.join(&p.path)).is_err());
    unwritten
        || members.chain(companions).any(|rel| {
            let from = plan.source_root.join(rel);
            fs::symlink_metadata(&from).is_ok_and(|m| m.file_type().is_file())
                && record_of(records, item.id, &from).is_none()
        })
}

/// Where a finished item's files are by the journal: primary, members,
/// then companions.
fn item_targets(
    plan: &OrganizePlan,
    item: &OrganizeItem,
    records: &[TransferRecord],
) -> Vec<PathBuf> {
    let companions = item.companions.iter().map(|c| &c.source);
    item.sources
        .iter()
        .chain(companions)
        .filter_map(|rel| record_of(records, item.id, &plan.source_root.join(rel)))
        .map(|r| r.target.clone())
        .collect()
}

/// Where earlier runs put the companions of `item`.
fn companion_records(
    plan: &OrganizePlan,
    item: &OrganizeItem,
    records: &[TransferRecord],
) -> Vec<PathBuf> {
    (item.companions.iter())
        .filter_map(|c| record_of(records, item.id, &plan.source_root.join(&c.source)))
        .map(|r| r.target.clone())
        .collect()
}

/// What earlier runs of the job journaled for one entry of an `Extract`
/// item: its latest intent, unless a `rolled-back` line undid it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum EntryLog {
    /// Nothing, or only rolled-back intents.
    None,
    /// An intent without its completion: a crash in phase A/B (the temp
    /// is a leftover), or between the rename and the completion line.
    Intent { temp: String },
    /// Renamed into place and journaled complete.
    Completed { temp: String, fp: Fingerprint },
}

/// What earlier runs of the job journaled for one `Extract` item (resume,
/// archives spec §9.3).
struct ExtractJournal {
    /// One per plan entry, in plan order.
    entries: Vec<EntryLog>,
    /// The item's last archive line.
    archive: Option<ArchiveStep>,
}

impl ExtractJournal {
    fn of(
        plan: &OrganizePlan,
        item: &OrganizeItem,
        records: &[TransferRecord],
        steps: &[ArchiveRecord],
    ) -> ExtractJournal {
        let Transfer::Extract { entries, .. } = &item.transfer else {
            return ExtractJournal {
                entries: Vec::new(),
                archive: None,
            };
        };
        // The item's own lines, found once: a resume of thousands of
        // items must not rescan the whole journal for every entry.
        let of_item: Vec<&TransferRecord> = records
            .iter()
            .filter(|r| r.item == Some(item.id) && r.extracted.is_some())
            .collect();
        let entries = entries
            .iter()
            .map(|e| {
                let target = plan.target_root.join(&e.target);
                let mine: Vec<&TransferRecord> = of_item
                    .iter()
                    .copied()
                    .filter(|r| {
                        r.target == target
                            && r.extracted.as_ref().is_some_and(|x| x.entry == e.name)
                    })
                    .collect();
                // A rollback line marks the intent; a completion it undid
                // came before it, so the whole temp's story is undone.
                let undone = |temp: &str| {
                    mine.iter().any(|r| {
                        r.extracted
                            .as_ref()
                            .is_some_and(|x| x.temp == temp && x.rolled_back)
                    })
                };
                let mut log = EntryLog::None;
                for r in &mine {
                    let Some(x) = r.extracted.as_ref() else {
                        continue;
                    };
                    log = match (undone(&x.temp), r.finished, r.fp) {
                        (true, ..) => EntryLog::None,
                        (false, true, Some(fp)) => EntryLog::Completed {
                            temp: x.temp.clone(),
                            fp,
                        },
                        _ => EntryLog::Intent {
                            temp: x.temp.clone(),
                        },
                    };
                }
                log
            })
            .collect();
        let archive = steps
            .iter()
            .rev()
            .find(|s| s.item == Some(item.id))
            .map(|s| s.step.clone());
        ExtractJournal { entries, archive }
    }

    /// Bytes of the item's entries an earlier run journaled complete.
    fn completed_bytes(&self, item: &OrganizeItem) -> u64 {
        let Transfer::Extract { entries, .. } = &item.transfer else {
            return 0;
        };
        entries
            .iter()
            .zip(&self.entries)
            .filter(|(_, log)| matches!(log, EntryLog::Completed { .. }))
            .map(|(e, _)| e.size)
            .fold(0u64, u64::saturating_add)
    }

    /// An earlier run left something of the item behind.
    fn started(&self) -> bool {
        self.archive.is_some() || self.entries.iter().any(|e| *e != EntryLog::None)
    }

    /// The item's outcome when an earlier run finished it: every entry
    /// journaled complete, the playlist in place, and (move mode, archive
    /// to the Trash) its archive line final, not just the intent.
    fn done(&self, plan: &OrganizePlan, item: &OrganizeItem) -> Option<(ItemStatus, Vec<PathBuf>)> {
        let Transfer::Extract {
            entries,
            archive_after,
            m3u,
            ..
        } = &item.transfer
        else {
            return None;
        };
        if entries.is_empty() || self.entries.len() != entries.len() {
            return None;
        }
        let mut targets: Vec<PathBuf> = Vec::with_capacity(entries.len() + 1);
        for (e, log) in entries.iter().zip(&self.entries) {
            if !matches!(log, EntryLog::Completed { .. }) {
                return None;
            }
            targets.push(plan.target_root.join(&e.target));
        }
        if let Some(m3u) = m3u {
            let m3u = plan.target_root.join(m3u);
            if !fs::symlink_metadata(&m3u).is_ok_and(|m| m.file_type().is_file()) {
                return None;
            }
            targets.push(m3u);
        }
        let status = if trashes(plan, *archive_after) {
            match self.archive {
                Some(ArchiveStep::Trashed { .. }) => ItemStatus::Extracted,
                Some(ArchiveStep::Kept) => ItemStatus::ExtractedKept,
                _ => return None,
            }
        } else {
            ItemStatus::Extracted
        };
        Some((status, targets))
    }
}

/// Whether an extracted item's archive goes to the Trash afterwards.
fn trashes(plan: &OrganizePlan, after: ArchiveAfter) -> bool {
    after == ArchiveAfter::Trash && plan.mode == TransferMode::Move
}

/// Every folder the items' files go to (absolute, without repeats), and for
/// a folder game the ones of its tree, where a copy that stopped may have
/// left a temp file.
fn target_dirs(plan: &OrganizePlan, items: &[&OrganizeItem]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for item in items {
        let extracted: Vec<&PathBuf> = match &item.transfer {
            Transfer::Extract { entries, m3u, .. } => {
                entries.iter().map(|e| &e.target).chain(m3u).collect()
            }
            Transfer::AsIs => Vec::new(),
        };
        let targets = item
            .target
            .iter()
            .chain(&item.set_targets)
            .chain(item.companions.iter().map(|c| &c.target))
            .chain(item.playlist.as_ref().map(|p| &p.path))
            .chain(extracted);
        for target in targets {
            if let Some(dir) = plan.target_root.join(target).parent() {
                if !dirs.iter().any(|d| d == dir) {
                    dirs.push(dir.to_path_buf());
                }
            }
        }
        if let Some(target) = &item.target {
            folders_from(&plan.target_root.join(target), 8, &mut dirs);
        }
    }
    dirs
}

/// `dir`, when it is a folder, and the ones in it down to `depth` levels.
fn folders_from(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return;
    }
    out.push(dir.to_path_buf());
    if depth > 0 {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            folders_from(&entry.path(), depth - 1, out);
        }
    }
}

/// Bytes the target needs free for the extractions among `items`: every
/// entry and playlist rounded up to whole `cluster`s, plus 1 % and the
/// reserve (archives spec §8.4); 0 when none extracts.
fn extract_need(items: &[&OrganizeItem], cluster: u64) -> u64 {
    let cluster = cluster.max(1);
    let round = |n: u64| n.div_ceil(cluster).saturating_mul(cluster);
    let sum = items
        .iter()
        .filter_map(|i| match &i.transfer {
            Transfer::Extract { entries, m3u, .. } => Some(
                entries
                    .iter()
                    .map(|e| round(e.size))
                    .chain(m3u.as_ref().map(|_| round(1)))
                    .fold(0u64, u64::saturating_add),
            ),
            Transfer::AsIs => None,
        })
        .fold(0u64, u64::saturating_add);
    if sum == 0 {
        return 0;
    }
    sum.saturating_add(sum.div_ceil(100))
        .saturating_add(SPACE_RESERVE)
}

/// Runs `f` with a cancel flag of its own that follows `outer` (polled by
/// a helper thread until `f` returns): the decode budget of an extraction
/// needs a shared flag, the apply environment lends a plain one.
fn with_linked_cancel<T>(outer: &AtomicBool, f: impl FnOnce(&Arc<AtomicBool>) -> T) -> T {
    /// Stops the helper when `f` returns or unwinds: the scope waits for
    /// it, so a panic in `f` must not leave it polling forever.
    struct Over<'f>(&'f AtomicBool);
    impl Drop for Over<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let inner = Arc::new(AtomicBool::new(outer.load(Ordering::SeqCst)));
    let over = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !over.load(Ordering::SeqCst) {
                if outer.load(Ordering::SeqCst) {
                    inner.store(true, Ordering::SeqCst);
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let _over = Over(&over);
        f(&inner)
    })
}

fn mtime_ns(meta: &fs::Metadata) -> Option<i64> {
    let t = meta.modified().ok()?;
    Some(match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_nanos()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_nanos()).unwrap_or(i64::MAX),
    })
}

/// `"{stem} ({n}).{ext}"` (no extension: `"{stem} ({n})"`), as the writer
/// numbers names.
fn numbered(name: &str, n: u32) -> String {
    match name.rfind('.').filter(|&i| i > 0) {
        Some(i) => format!("{} ({n}){}", &name[..i], &name[i..]),
        None => format!("{name} ({n})"),
    }
}

fn stem(name: &str) -> &str {
    match name.rfind('.').filter(|&i| i > 0) {
        Some(i) => &name[..i],
        None => name,
    }
}

/// A companion's planned target `to`, renamed after its item when the item
/// landed under another name (`planned` → `actual`, file names): a name
/// starting with the item's planned stem takes the actual one. A child's
/// art slots of a folder item are named after the whole folder name (part
/// C D10 d), so they follow the whole name, not a stem cut at a dot.
fn companion_target(
    to: &Path,
    kind: ItemKind,
    child_art: bool,
    planned: &str,
    actual: &str,
) -> PathBuf {
    let (from, into) = if child_art && kind == ItemKind::Folder {
        (planned, actual)
    } else {
        (stem(planned), stem(actual))
    };
    if from != into {
        if let Some(rest) = to
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix(from))
        {
            return to.with_file_name(format!("{into}{rest}"));
        }
    }
    to.to_path_buf()
}

/// The `Extras/` folder (relative to the target root) an `Extra` item's
/// target lies in: `<game folder>/Extras/<Category>/<name>`.
fn extras_dir_of(item: &OrganizeItem) -> Option<&Path> {
    if item.game.as_ref()?.role != GameRole::Extra {
        return None;
    }
    item.target.as_deref()?.parent()?.parent()
}

/// What the index records of `item`, an `Extra` placed at `at`.
fn placed_of(item: &OrganizeItem, at: &Path) -> Option<PlacedExtra> {
    let game = item.game.as_ref()?;
    if game.role != GameRole::Extra {
        return None;
    }
    let link = game.extra.as_ref()?;
    let from_name = item
        .sources
        .first()?
        .file_name()?
        .to_string_lossy()
        .into_owned();
    Some(PlacedExtra {
        path: at.to_path_buf(),
        provenance: link.provenance,
        format: link.format,
        from_name,
        rip: link.rip.clone(),
    })
}

fn split(path: &Path) -> Option<(&Path, &str)> {
    Some((path.parent()?, path.file_name()?.to_str()?))
}

/// CRC-32 of a file; `None` when it cannot be read.
fn crc_of(path: &Path) -> Option<u32> {
    let mut file = crate::consoles::open_rom(path).ok()?;
    let mut hasher = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        match file.read(&mut buf) {
            Ok(0) => return Some(hasher.finalize()),
            Ok(n) => hasher.update(&buf[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// Two regular files with the same size and bytes (by CRC-32).
fn same_content(a: &Path, b: &Path) -> bool {
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(ma), Ok(mb)) if ma.is_file() && mb.is_file() && ma.len() == mb.len() => {
            crc_of(a).is_some_and(|x| Some(x) == crc_of(b))
        }
        _ => false,
    }
}

/// How one item ended, or the pause that stopped the run.
enum Step {
    Done(ItemStatus, Vec<PathBuf>),
    Pause(ItemErrorKind),
    /// A pause of another kind than [`PauseKind::Volume`] (a full disk
    /// during an extraction, with the numbers).
    PauseAs(ItemErrorKind, PauseKind),
    /// Stopped at an injected crash point: the run ends as if killed (no
    /// more lines, the job not finished).
    Abort,
}

/// One apply (or resume) run.
struct Run<'a> {
    plan: &'a OrganizePlan,
    env: &'a ApplyEnv<'a>,
    writer: Writer,
    resumed: bool,
    /// One listing per target folder for the whole run.
    index: DirIndex,
    overrides_path: PathBuf,
    /// The manual identities as the run started; `None` without any.
    overrides: Option<Overrides>,
    choices_path: PathBuf,
    /// The art choices as the run started; `None` without any.
    choices: Option<ArtChoices>,
    /// The journal's transfers before this run (resume only).
    records: Vec<TransferRecord>,
    /// Items whose primary file a previous run already transferred, with
    /// its status and where it went (resume only).
    started: HashMap<usize, (ItemStatus, PathBuf)>,
    /// Items done before the current one, and the run's item count (for
    /// extraction progress).
    at: (usize, usize),
    /// Free space the current and later extractions need.
    extract_need: u64,
    /// The external tools, found on first need.
    tools: ToolsOnDemand,
    /// The journal's archive lines before this run (resume only).
    archive_steps: Vec<ArchiveRecord>,
    /// The saves of the locations, for the demos that are to go.
    saves: Option<SavesNow>,
    /// Per item, the licences that stayed at their source (game folders
    /// spec D17), for its outcome.
    licences_left: HashMap<usize, Vec<PathBuf>>,
    /// Per item, the companions that could not follow it.
    companions_left: HashMap<usize, Vec<PathBuf>>,
    /// Extras placed by this job, by their game's `Extras/` folder: each
    /// folder's `extras.json` is written once, at the end of the run, in
    /// this journal (extras spec D3, D10).
    extras: BTreeMap<PathBuf, Vec<PlacedExtra>>,
}

impl<'a> Run<'a> {
    fn new(
        plan: &'a OrganizePlan,
        env: &'a ApplyEnv<'a>,
        writer: Writer,
        resumed: bool,
        records: Vec<TransferRecord>,
    ) -> Self {
        let dir = env.overrides_dir.unwrap_or(env.data_dir);
        let overrides_path = dir.join(OVERRIDES_FILE);
        let overrides = Some(Overrides::read(&overrides_path)).filter(|o| !o.is_empty());
        let choices_path = dir.join(CHOICES_FILE);
        let choices = Some(ArtChoices::read(&choices_path)).filter(|c| !c.is_empty());
        Run {
            plan,
            env,
            writer,
            resumed,
            index: DirIndex::new(),
            overrides_path,
            overrides,
            choices_path,
            choices,
            records,
            started: HashMap::new(),
            at: (0, 0),
            extract_need: 0,
            tools: ToolsOnDemand::new(&[&plan.source_root, &plan.target_root]),
            archive_steps: Vec::new(),
            saves: None,
            licences_left: HashMap::new(),
            companions_left: HashMap::new(),
            extras: BTreeMap::new(),
        }
    }

    fn run(
        mut self,
        pending: &[&OrganizeItem],
        done_before: usize,
        mut report: OrganizeReport,
    ) -> OrganizeReport {
        let total = done_before + pending.len();
        let mut last: Option<Instant> = None;
        for (n, item) in pending.iter().enumerate() {
            if self.env.cancel.load(Ordering::SeqCst) {
                for rest in &pending[n..] {
                    let status = ItemStatus::Skipped {
                        reason: SkipReason::Cancelled,
                    };
                    record_outcome(&mut report, rest.id, status, Vec::new());
                }
                break;
            }
            if self
                .env
                .volume_lost
                .is_some_and(|f| f.load(Ordering::SeqCst))
            {
                pause(&mut report, ItemErrorKind::VolumeGone, &pending[n..]);
                break;
            }
            if self.disk_left() {
                pause(&mut report, ItemErrorKind::VolumeGone, &pending[n..]);
                break;
            }
            if last.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY) {
                last = Some(Instant::now());
                self.progress(done_before + n, total);
            }
            self.at = (done_before + n, total);
            if matches!(item.transfer, Transfer::Extract { .. }) {
                let cluster = cluster_size(&self.plan.target_root).unwrap_or(4096);
                self.extract_need = extract_need(&pending[n..], cluster);
            }
            self.writer.move_together(self.files_of(item));
            let step = self.apply_item(item);
            let in_use = self.writer.take_in_use();
            report.originals_renamed.extend(self.writer.take_renamed());
            match step {
                Step::Done(mut status, targets) => {
                    // Its save, or another file that goes with it, stays.
                    if status == ItemStatus::Moved && !in_use.is_empty() {
                        status = ItemStatus::CopiedNotRemoved;
                    }
                    self.read_child_art(item, &status, &targets);
                    self.placed_extra(item, &status, &targets);
                    record_outcome(&mut report, item.id, status, targets);
                    if let (Some(left), Some(outcome)) =
                        (self.licences_left.remove(&item.id), report.items.last_mut())
                    {
                        outcome.licences_left = left;
                    }
                    if let (Some(left), Some(outcome)) = (
                        self.companions_left.remove(&item.id),
                        report.items.last_mut(),
                    ) {
                        outcome.companions_left = left;
                    }
                    if let Some(outcome) = report.items.last_mut() {
                        outcome.in_use = in_use;
                    }
                }
                Step::Pause(reason) => {
                    pause(&mut report, reason, &pending[n..]);
                    break;
                }
                Step::PauseAs(reason, kind) => {
                    pause_as(&mut report, reason, kind, &pending[n..]);
                    break;
                }
                Step::Abort => {
                    report.resumable_items = pending[n..].iter().map(|i| i.id).collect();
                    report.job = Some(self.writer.job_id().to_string());
                    return report;
                }
            }
        }
        // Also on a pause: what is placed gets its record now, and a
        // resume writes again only what changed.
        self.write_extras_indexes(&mut report);
        #[cfg(feature = "test-util")]
        LAST_DIR_READS.with(|c| c.set(self.index.read_dirs()));
        let job = self.writer.job_id().to_string();
        report.job = if report.paused.is_some() {
            self.progress(total - report.resumable_items.len(), total);
            Some(job)
        } else {
            self.progress(total, total);
            if self.writer.has_entries() || self.resumed {
                Some(self.writer.finish().unwrap_or(job))
            } else {
                // Nothing changed: no job to list or undo, so the target
                // folders created for it go too (only when still empty).
                let created = self.writer.created_roots().to_vec();
                if self.writer.discard().is_ok() {
                    remove_created(&created);
                }
                let _ = fs::remove_file(plan_path(self.env.data_dir, &job));
                None
            }
        };
        report
    }

    fn progress(&self, done: usize, total: usize) {
        (self.env.progress)(OrganizeProgress {
            phase: OrganizePhase::Apply,
            done,
            total,
        });
    }

    /// The source or the target is gone, or its disk is: the folder where
    /// one is mounted can stay without it.
    fn disk_left(&self) -> bool {
        roots_gone(self.plan).is_some() || self.writer.still_there().is_err()
    }

    /// A pause for errors that stop the whole run (full, read-only or
    /// vanished volume), else the item fails and the run goes on.
    fn on_error(&self, e: &WriteError) -> Step {
        if self.disk_left() || is_disk_gone(e) {
            return Step::Pause(ItemErrorKind::VolumeGone);
        }
        match e {
            WriteError::DiskFull => Step::Pause(ItemErrorKind::DiskFull),
            WriteError::Denied(_) => Step::Pause(ItemErrorKind::WriteDenied),
            _ => Step::Done(
                ItemStatus::Failed {
                    kind: ItemErrorKind::from(e),
                    detail: e.to_string(),
                },
                Vec::new(),
            ),
        }
    }

    /// Each source must still be the file the plan saw.
    fn revalidate(&self, item: &OrganizeItem) -> Option<Step> {
        for (i, rel) in item.sources.iter().enumerate() {
            let path = self.plan.source_root.join(rel);
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    if self.disk_left() {
                        return Some(Step::Pause(ItemErrorKind::VolumeGone));
                    }
                    return Some(skipped(SkipReason::SourceMissing));
                }
                Err(e) => return Some(self.on_error(&WriteError::Io(e))),
            };
            if item.kind == ItemKind::Folder {
                if !self.same_tree(item, &path, &meta) {
                    return Some(skipped(SkipReason::ChangedSincePlan));
                }
                continue;
            }
            let same = meta.file_type().is_file()
                && item
                    .fps
                    .get(i)
                    .is_none_or(|fp| fp.size == meta.len() && Some(fp.mtime_ns) == mtime_ns(&meta));
            if !same {
                return Some(skipped(SkipReason::ChangedSincePlan));
            }
        }
        None
    }

    /// A folder game is still the tree the plan measured: a real folder
    /// (not a link) whose total bytes and newest mtime match (D25).
    fn same_tree(&self, item: &OrganizeItem, path: &Path, meta: &fs::Metadata) -> bool {
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return false;
        }
        let tree = plain_tree(path);
        // A link or a cloud placeholder that appeared since the plan does
        // not change the bytes or the newest time, but the plan would
        // have left the folder for it: a rename would carry the link into
        // the library, a copy would download the placeholder.
        if tree.symlink || tree.cloud_only {
            return false;
        }
        item.fps
            .first()
            .is_some_and(|fp| fp.size == tree.bytes && fp.mtime_ns == tree.newest_mtime_ns)
    }

    fn transfer(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        id: usize,
    ) -> Result<MoveOutcome, WriteError> {
        // The copy an earlier run made right before it stopped: its original
        // goes, instead of being copied again under another name.
        let made = (self.copy_made_before(from, id)).filter(|_| collision == Collision::Rename);
        let (to, collision) = match &made {
            Some(at) => (at.as_path(), Collision::Skip),
            None => (to, collision),
        };
        let outcome = match self.plan.mode {
            TransferMode::Move => self.writer.move_file_indexed(from, to, collision, Some(id)),
            TransferMode::Copy => self.writer.copy_file_indexed(from, to, collision, Some(id)),
        }?;
        if let MoveOutcome::Moved { to, .. }
        | MoveOutcome::Copied { to, .. }
        | MoveOutcome::CopiedNotRemoved { to, .. } = &outcome
        {
            if let Some((dir, name)) = split(to) {
                self.index.claim(dir, name);
            }
        }
        Ok(outcome)
    }

    /// How a taken name is handled for this plan's own files.
    fn collision(&self) -> Collision {
        match self.plan.on_taken {
            OnTaken::Rename => Collision::Rename,
            OnTaken::Refuse => Collision::Skip,
        }
    }

    /// The plan refuses taken names and `to`'s is taken, by anything but
    /// this job's own copy of `from` (a run that stopped after copying).
    fn refused(&mut self, from: &Path, to: &Path) -> bool {
        self.plan.on_taken == OnTaken::Refuse
            && split(to).is_none_or(|(dir, name)| self.index.taken(dir, name))
            && !self.writer.has_prior_copy(from, to)
    }

    /// Where an earlier run of this move copied `from`, when that copy still
    /// has its bytes.
    fn copy_made_before(&self, from: &Path, id: usize) -> Option<PathBuf> {
        if self.plan.mode != TransferMode::Move {
            return None;
        }
        self.copy_left(from, id)
    }

    /// [`Run::copy_made_before`] of a file that is set aside, which moves in
    /// a copy plan too.
    fn copy_left(&self, from: &Path, id: usize) -> Option<PathBuf> {
        let mut records = self.records.iter().rev();
        let copy = records.find(|r| {
            r.item == Some(id)
                && r.from == from
                && r.finished
                && self.writer.has_prior_copy(from, &r.target)
        })?;
        same_content(from, &copy.target).then(|| copy.target.clone())
    }

    /// The first free name for `want` in its folder by the index: itself,
    /// then `" (2)"`, `" (3)"`, …
    fn free_name(&mut self, want: &Path) -> PathBuf {
        let Some((dir, name)) = split(want) else {
            return want.to_path_buf();
        };
        if !self.index.taken(dir, name) {
            return want.to_path_buf();
        }
        let dir = dir.to_path_buf();
        (2..1000)
            .map(|n| numbered(name, n))
            .find(|candidate| !self.index.taken(&dir, candidate))
            .map_or_else(|| want.to_path_buf(), |free| dir.join(free))
    }

    /// What a move takes of `item` from the source.
    fn files_of(&self, item: &OrganizeItem) -> Vec<PathBuf> {
        if self.plan.mode != TransferMode::Move {
            return Vec::new();
        }
        let companions = item.companions.iter().map(|c| &c.source);
        (item.sources.iter().chain(companions))
            .map(|s| self.plan.source_root.join(s))
            .collect()
    }

    fn apply_item(&mut self, item: &OrganizeItem) -> Step {
        if let Some((status, primary)) = self.started.remove(&item.id) {
            return self.finish_started(item, status, primary);
        }
        if self.resumed && matches!(item.transfer, Transfer::Extract { .. }) {
            let journal = ExtractJournal::of(self.plan, item, &self.records, &self.archive_steps);
            if journal.started() {
                return self.resume_extract(item, &journal);
            }
        }
        if item.is_set_aside() {
            return self.apply_set_aside(item);
        }
        if item.kind == ItemKind::Folder {
            return self.apply_folder(item);
        }
        if let Some(step) = self.revalidate(item) {
            return step;
        }
        if let Some(step) = self.extras_index_newer(item) {
            return step;
        }
        if matches!(item.transfer, Transfer::Extract { .. }) {
            return self.apply_extract(item, &[]);
        }
        let Some(target) = &item.target else {
            return skipped(SkipReason::NotDecided);
        };
        let root = &self.plan.target_root;
        let sources: Vec<PathBuf> = item
            .sources
            .iter()
            .map(|s| self.plan.source_root.join(s))
            .collect();
        let dests: Vec<PathBuf> = std::iter::once(target)
            .chain(&item.set_targets)
            .map(|t| root.join(t))
            .collect();
        let step = if item.kind == ItemKind::Set || sources.len() > 1 {
            self.apply_set(item.id, &sources, &dests)
        } else {
            self.apply_single(item.id, &sources[0], &dests[0])
        };
        let Step::Done(status, mut targets) = step else {
            return step;
        };
        if matches!(
            status,
            ItemStatus::Skipped { .. } | ItemStatus::Failed { .. }
        ) {
            return Step::Done(status, targets);
        }
        if self.plan.mode == TransferMode::Move {
            for (from, to) in sources.iter().zip(&targets) {
                self.rekey_override(item.id, from, to);
                self.rekey_choice(item.id, from, to);
            }
        }
        if let Some(pause) = self.move_companions(item, &mut targets) {
            return pause;
        }
        if let Some(pause) = self.write_playlist(item, &mut targets) {
            return pause;
        }
        Step::Done(status, targets)
    }

    /// A game that is a folder (spec D25): one rename on one volume, else
    /// a verified copy file by file, the source tree removed only after.
    /// An earlier run's copy is carried on, not checked against the plan's
    /// tree again (its own sources are what it is deleting).
    fn apply_folder(&mut self, item: &OrganizeItem) -> Step {
        let started = self.resumed && self.records.iter().any(|r| r.item == Some(item.id));
        if !started {
            if let Some(step) = self.revalidate(item) {
                return step;
            }
        }
        let (Some(target), Some(source)) = (&item.target, item.sources.first()) else {
            return skipped(SkipReason::NotDecided);
        };
        let from = self.plan.source_root.join(source);
        let to = self.plan.target_root.join(target);
        let (done, total) = self.at;
        let progress = self.env.progress;
        let (id, bytes_total) = (item.id, item.size);
        let mut last: Option<Instant> = None;
        let mut on_bytes = |bytes_done: u64| {
            // The first and the last count always go out; the rest ride
            // the 100 ms cadence.
            let edge = bytes_done == 0 || bytes_done >= bytes_total;
            if edge || last.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY) {
                last = Some(Instant::now());
                progress(OrganizeProgress {
                    phase: OrganizePhase::Folder {
                        item: id,
                        bytes_done: bytes_done.min(bytes_total),
                        bytes_total,
                    },
                    done,
                    total,
                });
            }
        };
        let collision = self.collision();
        let outcome = match self.plan.mode {
            TransferMode::Move => {
                self.writer
                    .move_dir(&from, &to, collision, Some(id), &mut on_bytes)
            }
            TransferMode::Copy => {
                self.writer
                    .copy_dir(&from, &to, collision, Some(id), &mut on_bytes)
            }
        };
        let (status, at) = match outcome {
            Ok(DirOutcome::Moved { to, .. }) => (ItemStatus::Moved, to),
            Ok(DirOutcome::Copied { to, .. }) => (ItemStatus::Copied, to),
            Ok(DirOutcome::CopiedNotRemoved { to, .. }) => (ItemStatus::CopiedNotRemoved, to),
            // Only with `OnTaken::Refuse`.
            Ok(DirOutcome::SkippedExists { .. }) => return skipped(SkipReason::TargetTaken),
            Err(e) => return self.on_error(&e),
        };
        if let Some((dir, name)) = split(&at) {
            self.index.claim(dir, name);
        }
        let mut targets = vec![at];
        // A licence beside the folder game follows it (game folders spec
        // D17), or its outcome says it stayed.
        if let Some(pause) = self.move_companions(item, &mut targets) {
            return pause;
        }
        Step::Done(status, targets)
    }

    /// Sets a duplicate aside (duplicates spec §7.1): its files go to the
    /// pile's quarantine as instant renames on the pile's volume, a set
    /// whole (every name must be free), or to the Trash. Files an earlier
    /// run of the job already set aside are not done again. When one of a
    /// set can't go, the ones that went come back.
    fn apply_set_aside(&mut self, item: &OrganizeItem) -> Step {
        let paths = set_aside_paths(self.plan, item);
        if paths.is_empty() {
            return skipped(SkipReason::NotDecided);
        }
        let step = self.leave(item, &paths);
        let why = match &step {
            Step::Done(ItemStatus::Failed { detail, .. }, _) => detail.clone(),
            Step::Done(ItemStatus::Skipped { reason }, _) if *reason != SkipReason::Cancelled => {
                "another file of the set stays".into()
            }
            _ => return step,
        };
        if paths.len() == 1 {
            return step;
        }
        let stayed = self.set_back(item, &paths);
        if self.disk_left() {
            return Step::Pause(ItemErrorKind::VolumeGone);
        }
        match step {
            Step::Done(status, _) if stayed.is_empty() => Step::Done(status, Vec::new()),
            _ => split_set(&why, stayed),
        }
    }

    /// Puts back what left of `item`, in this run or before it. Returns what
    /// could not go back, where it is: undo finds it there.
    fn set_back(&mut self, item: &OrganizeItem, paths: &[(PathBuf, PathBuf)]) -> Vec<PathBuf> {
        let (dir, job) = (self.env.data_dir, self.writer.job_id());
        if let (Ok(records), Ok(steps)) = (job_transfers(dir, job), job_archive_steps(dir, job)) {
            self.records = records;
            self.archive_steps = steps;
        }
        let companions = item.companions.iter();
        let companions = companions.map(|c| self.plan.source_root.join(&c.source));
        let files = paths.iter().map(|(from, _)| from.clone()).chain(companions);
        let mut stayed = Vec::new();
        for from in files.collect::<Vec<_>>().into_iter().rev() {
            if fs::symlink_metadata(&from).is_ok() {
                continue;
            }
            let steps = self.archive_steps.iter();
            let steps = steps.filter(|s| s.item == Some(item.id));
            let (at, back) = if let Some(r) = record_of(&self.records, item.id, &from) {
                let at = r.target.clone();
                let back = self.writer.move_back(&at, &from, Some(item.id));
                (at, back)
            } else if let Some(at) = in_the_trash(steps, &from, self.env.trash) {
                let back = self.writer.back_from_trash(&at, &from, Some(item.id));
                (at, back)
            } else {
                continue;
            };
            if back.is_err() {
                stayed.push(at);
            }
        }
        stayed
    }

    /// Whether a demo has a save written since the library read it, in any
    /// location: it was played, and the user did not know when choosing it.
    fn played_since(&mut self, item: &OrganizeItem) -> bool {
        let Some(read_at) = item.read_at else {
            return false;
        };
        let plan = self.plan;
        if self.saves.as_ref().is_none_or(SavesNow::is_old) {
            let now = SavesNow::list(&plan.layout, &plan.save_places, &plan.save_systems);
            self.saves = Some(now);
        }
        let files: Vec<PathBuf> = item
            .sources
            .iter()
            .map(|s| plan.source_root.join(s))
            .collect();
        let kind = match item.kind {
            ItemKind::Folder => UnitKind::Folder,
            _ => UnitKind::Single,
        };
        let places = self.saves.iter().flat_map(|now| &now.places);
        places.into_iter().any(|(place, index)| {
            let found = index.found(&files, kind, &[]);
            let mut found = found.iter().map(|(path, _)| path);
            found.any(|path| {
                !path.starts_with(&place.quarantine)
                    && fs::metadata(path)
                        .ok()
                        .and_then(|m| mtime_ns(&m))
                        .is_some_and(|at| at > read_at.saturating_mul(1_000_000_000))
            })
        })
    }

    /// [`Run::apply_set_aside`], up to the first file that can't go.
    fn leave(&mut self, item: &OrganizeItem, paths: &[(PathBuf, PathBuf)]) -> Step {
        // The records of a folder are of the files in it.
        let in_part = item.kind == ItemKind::Folder
            && self.resumed
            && self.records.iter().any(|r| r.item == Some(item.id));
        let started = in_part
            || paths.iter().any(|(from, _)| {
                record_of(&self.records, item.id, from).is_some()
                    || last_step(&self.archive_steps, item.id, from).is_some()
            });
        if !started {
            if let Some(step) = self.revalidate(item) {
                return step;
            }
        } else if self.rest_changed(item, paths) {
            return skipped(SkipReason::ChangedSincePlan);
        }
        // Also when an earlier run began it: what stays may be gone since.
        let still_here = paths
            .iter()
            .any(|(from, _)| fs::symlink_metadata(from).is_ok());
        if still_here {
            match self.keeper_stays(item, started) {
                Proof::Held => {}
                Proof::Stopped => return skipped(SkipReason::Cancelled),
                Proof::NotHeld if self.disk_left() => {
                    return Step::Pause(ItemErrorKind::VolumeGone)
                }
                Proof::NotHeld => return skipped(SkipReason::KeeperUnproven),
            }
            if self.played_since(item) {
                return skipped(SkipReason::ChangedSincePlan);
            }
        }
        if item.kind == ItemKind::Folder {
            return self.set_aside_folder(item, paths);
        }
        if self.plan.set_aside_trash {
            return self.trash_set_aside(item, paths);
        }
        let set = paths.len() > 1;
        if set
            && paths.iter().any(|(from, to)| {
                record_of(&self.records, item.id, from).is_none()
                    && fs::symlink_metadata(to).is_ok()
                    && !self.writer.has_prior_copy(from, to)
            })
        {
            return skipped(SkipReason::CollisionSet);
        }
        let collision = if set {
            Collision::Skip
        } else {
            Collision::Rename
        };
        let mut targets = Vec::with_capacity(paths.len());
        for (from, to) in paths {
            if let Some(record) = record_of(&self.records, item.id, from) {
                targets.push(record.target.clone());
                continue;
            }
            match self.set_file_aside(from, to, collision, item.id) {
                Ok(
                    MoveOutcome::Moved { to, .. }
                    | MoveOutcome::Copied { to, .. }
                    | MoveOutcome::CopiedNotRemoved { to, .. },
                ) => targets.push(to),
                Ok(MoveOutcome::SkippedExists { .. }) => return skipped(SkipReason::CollisionSet),
                Err(e) => return self.on_error(&e),
            }
        }
        if let Some(pause) = self.set_aside_companions(item, &mut targets) {
            return pause;
        }
        Step::Done(ItemStatus::Quarantined, targets)
    }

    /// Sets one file aside; the copy an earlier run made right before it
    /// stopped is the one that stays.
    fn set_file_aside(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        id: usize,
    ) -> Result<MoveOutcome, WriteError> {
        let made = (self.copy_left(from, id)).filter(|_| collision == Collision::Rename);
        let (to, collision) = match &made {
            Some(at) => (at.as_path(), Collision::Skip),
            None => (to, collision),
        };
        self.writer.set_aside_file(from, to, collision, Some(id))
    }

    /// Whether a file that an earlier run left at its place is not the one
    /// of the plan any more.
    fn rest_changed(&self, item: &OrganizeItem, paths: &[(PathBuf, PathBuf)]) -> bool {
        item.kind != ItemKind::Folder
            && paths.iter().zip(&item.fps).any(|((from, _), fp)| {
                fs::symlink_metadata(from)
                    .is_ok_and(|m| m.len() != fp.size || mtime_ns(&m) != Some(fp.mtime_ns))
            })
    }

    /// What stays in place of `item`, looked at just before it goes: in the
    /// library, or in the source when it was not organised (yet). A copy
    /// has to hold every byte that leaves; an update, or the full game of a
    /// demo, is another program: it has to be whole.
    fn keeper_stays(&self, item: &OrganizeItem, started: bool) -> Proof {
        let OrganizeAction::SetAside {
            keeper, relation, ..
        } = &item.action
        else {
            return Proof::NotHeld;
        };
        let plan = self.plan;
        let organised = plan
            .items
            .iter()
            .filter(|i| i.target.as_ref() == Some(keeper))
            .filter_map(|i| Some(plan.source_root.join(i.sources.first()?)));
        let places = [plan.target_root.join(keeper), plan.source_root.join(keeper)];
        let Some(keeper) = places
            .into_iter()
            .chain(organised)
            .find(|p| fs::symlink_metadata(p).is_ok())
        else {
            return Proof::NotHeld;
        };
        let system = item.system_id.as_deref().unwrap_or_default();
        if *relation == Relation::Version || started {
            return Proof::when(looks_whole(&keeper));
        }
        let files: Vec<PathBuf> = item
            .sources
            .iter()
            .map(|s| plan.source_root.join(s))
            .collect();
        let tools = Tools {
            on: self.env.tools.is_none_or(|found| !found.is_empty()),
            avoid: &[&plan.source_root, &plan.target_root],
        };
        proves_paths(&keeper, &files, system, *relation, tools, self.env.cancel)
    }

    /// Sets a folder game aside whole in the pile's quarantine (spec D19),
    /// one journaled rename, in a Trash plan too: the Trash takes files
    /// only, and undo puts the folder back either way.
    fn set_aside_folder(&mut self, item: &OrganizeItem, paths: &[(PathBuf, PathBuf)]) -> Step {
        let Some((from, to)) = paths.first() else {
            return skipped(SkipReason::NotDecided);
        };
        if let Some(record) = record_of(&self.records, item.id, from) {
            return Step::Done(ItemStatus::Quarantined, vec![record.target.clone()]);
        }
        match self
            .writer
            .set_aside_dir(from, to, Collision::Rename, Some(item.id))
        {
            Ok(DirOutcome::Moved { to, .. } | DirOutcome::Copied { to, .. }) => {
                Step::Done(ItemStatus::Quarantined, vec![to])
            }
            Ok(DirOutcome::CopiedNotRemoved { to, .. }) => {
                Step::Done(ItemStatus::CopiedNotRemoved, vec![to])
            }
            Ok(DirOutcome::SkippedExists { .. }) => skipped(SkipReason::CollisionSet),
            Err(e) => self.on_error(&e),
        }
    }

    /// The companions of a set-aside item follow it below the quarantine
    /// (or to the Trash); one that cannot stays where it is and never fails
    /// the item, unless the volume itself is the problem (`Some`: a pause).
    fn set_aside_companions(
        &mut self,
        item: &OrganizeItem,
        targets: &mut Vec<PathBuf>,
    ) -> Option<Step> {
        let src = self.plan.source_root.clone();
        for companion in &item.companions {
            let from = src.join(&companion.source);
            if let Some(record) = record_of(&self.records, item.id, &from) {
                targets.push(record.target.clone());
                continue;
            }
            if let Some(ArchiveStep::Trashed { trash }) =
                last_step(&self.archive_steps, item.id, &from)
            {
                targets.extend(trash.clone());
                continue;
            }
            if !fs::symlink_metadata(&from).is_ok_and(|m| m.file_type().is_file()) {
                continue;
            }
            let result = if self.plan.set_aside_trash {
                trash_file(&mut self.writer, self.env.trash, &from, Some(item.id)).map(|step| {
                    if let TrashStep::Trashed { location } = step {
                        targets.extend(location);
                    }
                })
            } else {
                self.set_file_aside(
                    &from,
                    &src.join(&companion.target),
                    Collision::Rename,
                    item.id,
                )
                .map(|outcome| match outcome {
                    MoveOutcome::Moved { to, .. }
                    | MoveOutcome::Copied { to, .. }
                    | MoveOutcome::CopiedNotRemoved { to, .. } => targets.push(to),
                    MoveOutcome::SkippedExists { .. } => {}
                })
            };
            if let Err(e) = result {
                if let Step::Pause(reason) = self.on_error(&e) {
                    return Some(Step::Pause(reason));
                }
            }
        }
        None
    }

    /// Sends a duplicate's files to the Trash through the journaled
    /// Trash steps (undo brings them back from there).
    fn trash_set_aside(&mut self, item: &OrganizeItem, paths: &[(PathBuf, PathBuf)]) -> Step {
        let mut targets = Vec::new();
        for (from, _) in paths {
            if let Some(ArchiveStep::Trashed { trash }) =
                last_step(&self.archive_steps, item.id, from)
            {
                targets.extend(trash.clone());
                continue;
            }
            match trash_file(&mut self.writer, self.env.trash, from, Some(item.id)) {
                Ok(TrashStep::Trashed { location }) => targets.extend(location),
                Ok(TrashStep::Gone) => {}
                Ok(TrashStep::Kept { .. }) => return skipped(SkipReason::TrashUnavailable),
                Err(e) => return self.on_error(&e),
            }
        }
        if let Some(pause) = self.set_aside_companions(item, &mut targets) {
            return pause;
        }
        Step::Done(ItemStatus::Trashed, targets)
    }

    /// Finishes an item whose primary file an earlier run already put at
    /// `primary`: the set members and companions still at their source
    /// follow it, as they would have in one go.
    fn finish_started(
        &mut self,
        item: &OrganizeItem,
        mut status: ItemStatus,
        primary: PathBuf,
    ) -> Step {
        let root = &self.plan.target_root;
        let mut targets = vec![primary];
        for (rel, dest) in item.sources.iter().skip(1).zip(&item.set_targets) {
            let from = self.plan.source_root.join(rel);
            if let Some(record) = record_of(&self.records, item.id, &from) {
                targets.push(record.target.clone());
                continue;
            }
            let dest = root.join(dest);
            let failed = |detail: String| ItemStatus::Failed {
                kind: ItemErrorKind::Io,
                detail,
            };
            if !fs::symlink_metadata(&from).is_ok_and(|m| m.file_type().is_file()) {
                let detail = format!("{} of the set is gone", from.display());
                return Step::Done(failed(detail), targets);
            }
            match self.transfer(&from, &dest, Collision::Skip, item.id) {
                Ok(MoveOutcome::SkippedExists { existing }) => {
                    let detail = format!(
                        "{} of the set stayed: {} is taken",
                        from.display(),
                        existing.display()
                    );
                    return Step::Done(failed(detail), targets);
                }
                Ok(outcome) => {
                    if matches!(outcome, MoveOutcome::CopiedNotRemoved { .. }) {
                        status = ItemStatus::CopiedNotRemoved;
                    }
                    if let MoveOutcome::Moved { to, .. }
                    | MoveOutcome::Copied { to, .. }
                    | MoveOutcome::CopiedNotRemoved { to, .. } = outcome
                    {
                        targets.push(to);
                    }
                }
                Err(e) => return self.on_error(&e),
            }
        }
        if self.plan.mode == TransferMode::Move {
            let sources: Vec<PathBuf> = item
                .sources
                .iter()
                .map(|s| self.plan.source_root.join(s))
                .collect();
            for (from, to) in sources.iter().zip(targets.clone()) {
                self.rekey_override(item.id, from, &to);
                self.rekey_choice(item.id, from, &to);
            }
        }
        if let Some(pause) = self.move_companions(item, &mut targets) {
            return pause;
        }
        if let Some(pause) = self.write_playlist(item, &mut targets) {
            return pause;
        }
        Step::Done(status, targets)
    }

    /// An update or DLC that landed in its game folder of the library gets
    /// the art its package carries in the clear in its empty slots, in
    /// this job's journal (part C D11 a). Best effort: the child is in
    /// place either way, and a slot already filled (by its own art that
    /// followed it) is kept without opening the package.
    fn read_child_art(&mut self, item: &OrganizeItem, status: &ItemStatus, targets: &[PathBuf]) {
        if self.plan.layout != crate::profiles::LIBRARY_PROFILE_ID
            || !matches!(
                status,
                ItemStatus::Moved
                    | ItemStatus::Copied
                    | ItemStatus::CopiedNotRemoved
                    | ItemStatus::Extracted
                    | ItemStatus::ExtractedKept
            )
            || !item.game.as_ref().is_some_and(|g| {
                matches!(g.role, GameRole::Update | GameRole::Dlc) && g.folder.is_some()
            })
        {
            return;
        }
        let Some(child) = targets.first() else {
            return;
        };
        let _ = crate::art::children::read_child_art(&[child.as_path()], &mut self.writer);
    }

    /// Companions follow the ROM (already at `targets[0]`), under its final
    /// name; a companion an earlier run transferred is not done again.
    /// `Some` is a pause: the volume itself is the problem.
    fn move_companions(&mut self, item: &OrganizeItem, targets: &mut Vec<PathBuf>) -> Option<Step> {
        let root = &self.plan.target_root;
        let planned = item
            .target
            .as_deref()
            .and_then(Path::file_name)
            .and_then(|n| n.to_str())
            .unwrap_or("");
        let actual = targets
            .first()
            .and_then(|t| t.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let target_of = |companion: &Companion| {
            companion_target(
                &root.join(&companion.target),
                item.kind,
                companion.child_art,
                planned,
                &actual,
            )
        };
        // A child's art (part C D10 d) follows whole or not at all: one
        // slot name taken since the plan keeps every one of them, and its
        // origin file, where they were (the origin file would vouch for
        // someone else's art).
        let child_art_stays = item.companions.iter().any(|companion| {
            if !companion.child_art {
                return false;
            }
            let from = self.plan.source_root.join(&companion.source);
            if record_of(&self.records, item.id, &from).is_some()
                || !fs::symlink_metadata(&from).is_ok_and(|m| m.file_type().is_file())
            {
                return false;
            }
            split(&target_of(companion)).is_some_and(|(dir, name)| self.index.taken(dir, name))
        });
        for companion in &item.companions {
            let from = self.plan.source_root.join(&companion.source);
            if let Some(record) = record_of(&self.records, item.id, &from) {
                targets.push(record.target.clone());
                continue;
            }
            if companion.child_art && child_art_stays {
                continue;
            }
            if !fs::symlink_metadata(&from).is_ok_and(|m| m.file_type().is_file()) {
                // Gone with its disk, not deleted: it follows on a resume.
                if self.disk_left() {
                    return Some(Step::Pause(ItemErrorKind::VolumeGone));
                }
                continue;
            }
            let mut to = target_of(companion);
            if companion.licence {
                if let Some(pause) = self.move_licence(item.id, &from, &to, targets) {
                    return Some(pause);
                }
                continue;
            }
            // A child's art keeps its slot name: a numbered or replaced
            // slot would no longer map to its child.
            if self.refused(&from, &to) {
                self.companions_left.entry(item.id).or_default().push(from);
                continue;
            }
            let refuse = self.plan.on_taken == OnTaken::Refuse;
            let collision = if companion.child_art || refuse {
                Collision::Skip
            } else {
                to = self.free_name(&to);
                Collision::Rename
            };
            match self.transfer(&from, &to, collision, item.id) {
                Ok(
                    MoveOutcome::Moved { to, .. }
                    | MoveOutcome::Copied { to, .. }
                    | MoveOutcome::CopiedNotRemoved { to, .. },
                ) => targets.push(to),
                Ok(MoveOutcome::SkippedExists { .. }) if refuse => {
                    self.companions_left.entry(item.id).or_default().push(from);
                }
                Ok(MoveOutcome::SkippedExists { .. }) => {}
                // The ROM is in place; a companion that cannot follow
                // stays where it is unless the volume itself is the
                // problem.
                Err(e) => {
                    if let Step::Pause(reason) = self.on_error(&e) {
                        return Some(Step::Pause(reason));
                    }
                    self.companions_left.entry(item.id).or_default().push(from);
                }
            }
        }
        None
    }

    /// A licence companion (game folders spec D17): one exclusive rename
    /// on one volume in move mode, or it stays where it is and the item's
    /// outcome says so. Never a copy, never a numbered name, never a look
    /// at a file already at `to`; the item's own move stands either way.
    /// `Some` is a pause: the volume itself is gone.
    fn move_licence(
        &mut self,
        id: usize,
        from: &Path,
        to: &Path,
        targets: &mut Vec<PathBuf>,
    ) -> Option<Step> {
        let moved = match self.plan.mode {
            TransferMode::Move => self.writer.rename_licence(from, to, Some(id)),
            TransferMode::Copy => Ok(None),
        };
        match moved {
            Ok(Some(at)) => {
                if let Some((dir, name)) = split(&at) {
                    self.index.claim(dir, name);
                }
                targets.push(at);
            }
            Ok(None) => self.licences_left.entry(id).or_default().push(from.into()),
            Err(_) if self.disk_left() => {
                return Some(Step::Pause(ItemErrorKind::VolumeGone));
            }
            Err(_) => self.licences_left.entry(id).or_default().push(from.into()),
        }
        None
    }

    /// An extra whose game's `extras.json` turned newer since the dry run
    /// stays where it is: it is never placed without its record (extras
    /// spec D5).
    fn extras_index_newer(&self, item: &OrganizeItem) -> Option<Step> {
        let extras = self.plan.target_root.join(extras_dir_of(item)?);
        matches!(read_index(&extras), IndexRead::Newer { .. })
            .then(|| skipped(SkipReason::ChangedSincePlan))
    }

    /// Remembers an extra this run placed, for its game's index.
    fn placed_extra(&mut self, item: &OrganizeItem, status: &ItemStatus, targets: &[PathBuf]) {
        if !matches!(
            status,
            ItemStatus::Moved | ItemStatus::Copied | ItemStatus::CopiedNotRemoved
        ) {
            return;
        }
        if let Some(placed) = targets.first().and_then(|t| placed_of(item, t)) {
            self.note_placed(placed);
        }
    }

    fn note_placed(&mut self, placed: PlacedExtra) {
        let Some(extras) = placed.path.parent().and_then(Path::parent) else {
            return;
        };
        self.extras
            .entry(extras.to_path_buf())
            .or_default()
            .push(placed);
    }

    /// Writes the `extras.json` of every game this job placed extras for,
    /// once each, through the job's own writer (extras spec D3, D10): one
    /// journal, so one undo takes back the files and their records.
    fn write_extras_indexes(&mut self, report: &mut OrganizeReport) {
        let now = SystemTime::now();
        for (extras, placed) in std::mem::take(&mut self.extras) {
            match write_organized(&mut self.writer, &extras, &placed, now) {
                Ok(OrganizedIndex::Written { saved: Some(name) }) => {
                    report.extras_saved.push(extras.join(name));
                }
                Ok(OrganizedIndex::Written { saved: None } | OrganizedIndex::Unchanged) => {}
                Err(_) => report.extras_unwritten.push(extras),
            }
        }
    }

    fn apply_single(&mut self, id: usize, from: &Path, want: &Path) -> Step {
        if self.refused(from, want) {
            return skipped(SkipReason::TargetTaken);
        }
        if self.plan.on_taken == OnTaken::Refuse {
            return self.settle_single(Collision::Skip, id, from, want);
        }
        if let Some((dir, name)) = split(want) {
            if let Some(existing) = self.index.existing(dir, name) {
                if self.copy_made_before(from, id).is_none() && same_content(from, &existing) {
                    return skipped(SkipReason::AlreadyPresent);
                }
            }
        }
        let to = self.free_name(want);
        self.settle_single(Collision::Rename, id, from, &to)
    }

    fn settle_single(&mut self, collision: Collision, id: usize, from: &Path, to: &Path) -> Step {
        match self.transfer(from, to, collision, id) {
            Ok(MoveOutcome::Moved { to, .. }) => Step::Done(ItemStatus::Moved, vec![to]),
            Ok(MoveOutcome::Copied { to, .. }) => Step::Done(ItemStatus::Copied, vec![to]),
            Ok(MoveOutcome::CopiedNotRemoved { to, .. }) => {
                Step::Done(ItemStatus::CopiedNotRemoved, vec![to])
            }
            // Only with `OnTaken::Refuse`.
            Ok(MoveOutcome::SkippedExists { .. }) => skipped(SkipReason::TargetTaken),
            Err(e) => self.on_error(&e),
        }
    }

    /// A set moves whole or not at all: every member's name must be free,
    /// and a member that finds its name taken meanwhile puts the members
    /// already moved back.
    fn apply_set(&mut self, id: usize, sources: &[PathBuf], dests: &[PathBuf]) -> Step {
        let taken = match self.plan.on_taken {
            OnTaken::Rename => SkipReason::CollisionSet,
            OnTaken::Refuse => SkipReason::TargetTaken,
        };
        if dests.len() != sources.len()
            || sources.iter().zip(dests).any(|(from, d)| {
                split(d).is_none_or(|(dir, name)| self.index.taken(dir, name))
                    && !((taken == SkipReason::TargetTaken || self.plan.mode == TransferMode::Move)
                        && self.writer.has_prior_copy(from, d))
            })
        {
            return skipped(taken);
        }
        let mut done: Vec<(PathBuf, MoveOutcome)> = Vec::new();
        let mut status = match self.plan.mode {
            TransferMode::Move => ItemStatus::Moved,
            TransferMode::Copy => ItemStatus::Copied,
        };
        for (from, to) in sources.iter().zip(dests) {
            match self.transfer(from, to, Collision::Skip, id) {
                Ok(MoveOutcome::SkippedExists { .. }) => {
                    let stayed = self.roll_back(id, &done);
                    if stayed.is_empty() {
                        return skipped(taken);
                    }
                    return split_set("a file of the set is taken at the target", stayed);
                }
                Ok(outcome) => {
                    if matches!(outcome, MoveOutcome::CopiedNotRemoved { .. }) {
                        status = ItemStatus::CopiedNotRemoved;
                    }
                    done.push((from.clone(), outcome));
                }
                Err(e) => {
                    let step = self.on_error(&e);
                    // A resume carries on from where a pause stopped, and a
                    // full disk or one that left is no place to go back from.
                    let Step::Done(ItemStatus::Failed { kind, detail }, _) = step else {
                        return step;
                    };
                    let stayed = self.roll_back(id, &done);
                    if self.disk_left() {
                        return Step::Pause(ItemErrorKind::VolumeGone);
                    }
                    if stayed.is_empty() {
                        return Step::Done(ItemStatus::Failed { kind, detail }, Vec::new());
                    }
                    return split_set(&detail, stayed);
                }
            }
        }
        let targets = done
            .into_iter()
            .filter_map(|(_, o)| match o {
                MoveOutcome::Moved { to, .. }
                | MoveOutcome::Copied { to, .. }
                | MoveOutcome::CopiedNotRemoved { to, .. } => Some(to),
                MoveOutcome::SkippedExists { .. } => None,
            })
            .collect();
        Step::Done(status, targets)
    }

    /// Puts the members of a set that were already moved back, newest first,
    /// across volumes too; copies are deleted. Stops at the first that
    /// cannot go back, and returns the members that stayed at the target:
    /// they are in the journal, so undo brings them back.
    fn roll_back(&mut self, id: usize, done: &[(PathBuf, MoveOutcome)]) -> Vec<PathBuf> {
        let mut left = done.len();
        for (from, outcome) in done.iter().rev() {
            let back = match outcome {
                MoveOutcome::Moved { to, .. } if to != from => {
                    self.writer.move_back(to, from, Some(id))
                }
                MoveOutcome::Copied { to, .. } | MoveOutcome::CopiedNotRemoved { to, .. } => {
                    self.writer.drop_copy(to, from, Some(id))
                }
                _ => Ok(()),
            };
            if back.is_err() {
                break;
            }
            left -= 1;
        }
        done[..left]
            .iter()
            .filter_map(|(_, outcome)| match outcome {
                MoveOutcome::Moved { to, .. }
                | MoveOutcome::Copied { to, .. }
                | MoveOutcome::CopiedNotRemoved { to, .. } => Some(to.clone()),
                MoveOutcome::SkippedExists { .. } => None,
            })
            .collect()
    }

    /// Extracts an `Extract` item (archives spec §9.1): the external tool
    /// is the one the plan used, the volume has room for what is left to
    /// extract, then phases A–C, then (move mode, nothing left behind) the
    /// archive goes to the Trash once the reader has closed it. `adopted`
    /// entries (resume) are in place already: only checked, never
    /// rewritten.
    fn apply_extract(&mut self, item: &OrganizeItem, adopted: &[Adopted]) -> Step {
        let Transfer::Extract {
            entries,
            archive_after,
            source,
            sheet_check,
            m3u,
            ..
        } = &item.transfer
        else {
            return skipped(SkipReason::NotDecided);
        };
        let Some(rel) = item.sources.first() else {
            return skipped(SkipReason::SourceMissing);
        };
        let archive = self.plan.source_root.join(rel);
        let tool: Vec<FoundTool> = match source {
            ExtractSource::Builtin => Vec::new(),
            ExtractSource::Tool { tool, version } => {
                let found = match self.env.tools {
                    Some(tools) => tools,
                    None => self.tools.get(),
                };
                match found
                    .iter()
                    .find(|t| t.tool == *tool && t.version == *version)
                {
                    Some(t) => vec![t.clone()],
                    None => return skipped(SkipReason::ToolGone),
                }
            }
        };
        if self.extract_need > 0 {
            if let Some(free) =
                user_available(&self.plan.target_root).filter(|&f| f < self.extract_need)
            {
                let needed = self.extract_need;
                return Step::PauseAs(
                    ItemErrorKind::DiskFull,
                    PauseKind::DiskFull { needed, free },
                );
            }
        }
        let limits = Limits {
            external_tools: !tool.is_empty(),
            ..Limits::default()
        };
        let mut reader = match open_archive_with(&archive, &limits, Some(&tool)) {
            Ok(Some(reader)) => reader,
            Ok(None) => {
                return failed(ItemErrorKind::Decode, "not an archive any more".into());
            }
            Err(e) => return failed(ItemErrorKind::Decode, e.to_string()),
        };
        if !tool.is_empty()
            && reader.tool().map(|t| (&t.tool, &t.version))
                != tool.first().map(|t| (&t.tool, &t.version))
        {
            return skipped(SkipReason::ToolGone);
        }
        let bytes_total = decode_total(reader.entries(), entries);
        let (done, total) = self.at;
        let progress = self.env.progress;
        let item_id = item.id;
        let entries_total = entries.len();
        let report = |bytes_done: u64, entries_done: usize| {
            progress(OrganizeProgress {
                phase: OrganizePhase::Extract {
                    item: item_id,
                    bytes_done,
                    bytes_total,
                    entries_done,
                    entries_total,
                },
                done,
                total,
            })
        };
        report(0, 0);
        let last = std::cell::Cell::new(Instant::now());
        let all_staged = std::cell::Cell::new(false);
        let on_tick = |tick: ExtractTick| {
            // The count rides the 100 ms cadence; only the moment every
            // entry is staged goes out at once (phase B starts and no tick
            // follows it).
            let edge = tick.entries_done == entries_total && !all_staged.replace(true);
            if edge || last.get().elapsed() >= PROGRESS_EVERY {
                last.set(Instant::now());
                report(tick.bytes, tick.entries_done);
            }
        };
        let fp = item.fps.first().copied();
        let cancel = self.env.cancel;
        let writer = &mut self.writer;
        let committed = with_linked_cancel(cancel, |flag| {
            extract_and_commit(
                writer,
                reader.as_mut(),
                &CommitRequest {
                    extract: ExtractRequest {
                        item: item.id,
                        archive: &archive,
                        entries,
                        cancel: flag,
                        progress: &on_tick,
                    },
                    archive_fp: fp,
                    sheet_check: *sheet_check,
                    m3u: m3u.as_deref(),
                    adopted,
                },
            )
        });
        // Closed before the Trash: Windows cannot move an open file.
        drop(reader);
        let targets = match committed {
            Ok(targets) => targets,
            Err(e) => return self.on_extract_error(e),
        };
        report(bytes_total, entries_total);
        for t in &targets {
            if let Some((dir, name)) = split(t) {
                self.index.claim(dir, name);
            }
        }
        let targets = match self.carry_companions(item, targets) {
            Ok(targets) => targets,
            Err(step) => return step,
        };
        if !trashes(self.plan, *archive_after) {
            return Step::Done(ItemStatus::Extracted, targets);
        }
        self.dispose(item.id, &archive, fp, targets)
    }

    /// The companions of an extracted item, whose files are all at
    /// `targets`, before anything happens to its archive. They follow the
    /// item's target, which need not be the first entry.
    fn carry_companions(
        &mut self,
        item: &OrganizeItem,
        mut targets: Vec<PathBuf>,
    ) -> Result<Vec<PathBuf>, Step> {
        if item.companions.is_empty() {
            return Ok(targets);
        }
        if crash_point().is_err() {
            return Err(Step::Abort);
        }
        let mut carried: Vec<PathBuf> = (item.target.iter())
            .map(|t| self.plan.target_root.join(t))
            .collect();
        let own = carried.len();
        match self.move_companions(item, &mut carried) {
            Some(pause) => Err(pause),
            None => {
                targets.extend(carried.drain(own..));
                Ok(targets)
            }
        }
    }

    /// Phase D: the archive to the Trash (it must still be the planned
    /// file), and the item's status by what became of it. It stays when a
    /// companion had to stay.
    fn dispose(
        &mut self,
        id: usize,
        archive: &Path,
        fp: Option<crate::organize::plan::SourceFp>,
        targets: Vec<PathBuf>,
    ) -> Step {
        if self.companions_left.contains_key(&id) {
            return match self.writer.archive_kept(archive, Some(id)) {
                Ok(_) => Step::Done(ItemStatus::ExtractedKept, targets),
                Err(e) => self.on_error(&e),
            };
        }
        match dispose_archive(&mut self.writer, id, archive, fp, self.env.trash) {
            ArchiveFate::Trashed { .. } => Step::Done(ItemStatus::Extracted, targets),
            ArchiveFate::Kept { .. } => Step::Done(ItemStatus::ExtractedKept, targets),
            ArchiveFate::Aborted => Step::Abort,
        }
    }

    /// Resumes an `Extract` item an earlier run started (archives spec
    /// §9.3; leftover job temps were deleted when the run began):
    /// - every entry complete and its final intact: only the playlist, the
    ///   companions and the archive's fate are left (a Trash intent without a follow-up
    ///   is trashed again, or looked up in the Trash when the archive is
    ///   gone from its place);
    /// - else, the archive changed or vanished since the plan: everything
    ///   the item put in place is rolled back (each final only while it is
    ///   still the job's file);
    /// - else phases A–C again: complete finals that still match their
    ///   line, and finals of an intent that match the listing's size and a
    ///   full CRC re-read, are adopted (decoded to a sink and checked,
    ///   never rewritten); the rest is extracted again.
    fn resume_extract(&mut self, item: &OrganizeItem, journal: &ExtractJournal) -> Step {
        let Transfer::Extract {
            entries,
            archive_after,
            m3u,
            ..
        } = &item.transfer
        else {
            return skipped(SkipReason::NotDecided);
        };
        let Some(rel) = item.sources.first() else {
            return skipped(SkipReason::SourceMissing);
        };
        if self.disk_left() {
            return Step::Pause(ItemErrorKind::VolumeGone);
        }
        // Finished but for what goes beside it: nothing of the game or of
        // its archive is looked at again.
        if let Some((status, targets)) = journal.done(self.plan, item) {
            return match self.carry_companions(item, targets) {
                Ok(targets) => Step::Done(status, targets),
                Err(step) => step,
            };
        }
        let root = self.plan.target_root.clone();
        let archive = self.plan.source_root.join(rel);
        let fp = item.fps.first().copied();
        let logs = entries.iter().zip(&journal.entries);
        let intact = logs.clone().all(|(e, log)| match log {
            EntryLog::Completed { fp, .. } => file_matches_fp(&root.join(&e.target), fp),
            _ => false,
        });
        if intact && journal.entries.len() == entries.len() {
            let mut targets: Vec<PathBuf> = entries.iter().map(|e| root.join(&e.target)).collect();
            if let Some(m3u) = m3u {
                let m3u = root.join(m3u);
                if let Err(step) = self.ensure_m3u(item.id, entries, &m3u) {
                    return step;
                }
                targets.push(m3u);
            }
            let targets = match self.carry_companions(item, targets) {
                Ok(targets) => targets,
                Err(step) => return step,
            };
            return self.resume_archive(item, &archive, *archive_after, journal, targets);
        }
        if !archive_unchanged(&archive, fp) {
            let missing = !fs::symlink_metadata(&archive).is_ok_and(|m| m.file_type().is_file());
            self.roll_back_started(item.id, entries, journal);
            return skipped(if missing {
                SkipReason::SourceMissing
            } else {
                SkipReason::ChangedSincePlan
            });
        }
        let mut adopted = Vec::new();
        for (e, log) in logs {
            let target = root.join(&e.target);
            match log {
                EntryLog::None => {}
                EntryLog::Completed { temp, fp } => {
                    if file_matches_fp(&target, fp) {
                        let Some(crc32) = fp.crc32.or_else(|| crc_of(&target)) else {
                            return failed(
                                ItemErrorKind::Io,
                                format!("{} unreadable", target.display()),
                            );
                        };
                        adopted.push(Adopted {
                            index: e.index,
                            temp: temp.clone(),
                            crc32,
                            journaled: true,
                        });
                    } else if fs::symlink_metadata(&target).is_ok() {
                        let detail = format!("{} changed since it was extracted", target.display());
                        return failed(ItemErrorKind::Io, detail);
                    }
                    // Gone since: extracted again under a new intent.
                }
                EntryLog::Intent { temp } => {
                    let same_size = fs::symlink_metadata(&target)
                        .is_ok_and(|m| m.file_type().is_file() && m.len() == e.size);
                    let crc = same_size.then(|| crc_of(&target)).flatten();
                    match crc.filter(|c| e.crc32.is_none_or(|want| want == *c)) {
                        Some(crc32) => adopted.push(Adopted {
                            index: e.index,
                            temp: temp.clone(),
                            crc32,
                            journaled: false,
                        }),
                        None => {
                            // Never renamed (its temp was a leftover), or
                            // the file there is not the entry: the intent
                            // is closed, the entry extracted again.
                            if let Err(e) = self.writer.rolled_back(&target, temp, Some(item.id)) {
                                return self.on_error(&e);
                            }
                        }
                    }
                }
            }
        }
        // The adopted finals take their room already: the free-space
        // check counts only what is left to extract (archives spec §8.4).
        if !adopted.is_empty() {
            let cluster = cluster_size(&self.plan.target_root).unwrap_or(4096).max(1);
            let in_place = entries
                .iter()
                .filter(|e| adopted.iter().any(|a| a.index == e.index))
                .map(|e| e.size.div_ceil(cluster).saturating_mul(cluster))
                .fold(0u64, u64::saturating_add);
            self.extract_need = self.extract_need.saturating_sub(in_place);
        }
        self.apply_extract(item, &adopted)
    }

    /// The playlist of a loose multi-disc set (adjustments spec D24),
    /// once its discs are in place: a new file, journaled so undo removes
    /// it, in copy mode too. A file already at its name (the user's, or
    /// this job's own on a resume) is kept as it is. `Some` is a pause.
    fn write_playlist(&mut self, item: &OrganizeItem, targets: &mut Vec<PathBuf>) -> Option<Step> {
        let playlist = item.playlist.as_ref()?;
        let root = &self.plan.target_root;
        let m3u = root.join(&playlist.path);
        let discs: Vec<PathBuf> = playlist.discs.iter().map(|d| root.join(d)).collect();
        let refs: Vec<&Path> = discs.iter().map(PathBuf::as_path).collect();
        let text = m3u_text_in_order(&refs, &m3u)?;
        if fs::symlink_metadata(&m3u).is_ok() {
            return None;
        }
        match self
            .writer
            .create_new_file(&m3u, text.as_bytes(), Some(item.id))
        {
            Ok(()) => targets.push(m3u),
            Err(WriteError::Io(e)) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => {
                if let Step::Pause(reason) = self.on_error(&e) {
                    return Some(Step::Pause(reason));
                }
            }
        }
        None
    }

    /// The generated playlist of a resumed item whose entries are all in
    /// place: written when it is missing; one with the very text is kept.
    fn ensure_m3u(&mut self, id: usize, entries: &[ExtractEntry], m3u: &Path) -> Result<(), Step> {
        let sheets: Vec<PathBuf> = entries
            .iter()
            .filter(|e| {
                let ext = e.name.rsplit_once('.').map_or("", |(_, x)| x);
                matches!(
                    SheetKind::from_extension(ext),
                    Some(SheetKind::Cue | SheetKind::Gdi)
                )
            })
            .map(|e| self.plan.target_root.join(&e.target))
            .collect();
        let refs: Vec<&Path> = sheets.iter().map(PathBuf::as_path).collect();
        let Some(text) = m3u_text(&refs, m3u) else {
            return Err(failed(
                ItemErrorKind::Io,
                format!("{} cannot list the discs", m3u.display()),
            ));
        };
        if fs::symlink_metadata(m3u).is_ok() {
            return match fs::read(m3u) {
                Ok(bytes) if bytes == text.as_bytes() => Ok(()),
                _ => Err(skipped(SkipReason::CollisionSet)),
            };
        }
        match self.writer.create_new_file(m3u, text.as_bytes(), Some(id)) {
            Ok(()) => Ok(()),
            Err(WriteError::Io(e)) if e.kind() == ErrorKind::AlreadyExists => {
                Err(skipped(SkipReason::CollisionSet))
            }
            Err(e) => Err(self.on_error(&e)),
        }
    }

    /// What is left of phase D for a resumed item whose files are all in
    /// place.
    fn resume_archive(
        &mut self,
        item: &OrganizeItem,
        archive: &Path,
        after: ArchiveAfter,
        journal: &ExtractJournal,
        targets: Vec<PathBuf>,
    ) -> Step {
        if !trashes(self.plan, after) {
            return Step::Done(ItemStatus::Extracted, targets);
        }
        let at_from = fs::symlink_metadata(archive).is_ok_and(|m| m.file_type().is_file());
        match &journal.archive {
            Some(ArchiveStep::Trashed { .. }) => Step::Done(ItemStatus::Extracted, targets),
            Some(ArchiveStep::Kept) => Step::Done(ItemStatus::ExtractedKept, targets),
            // Killed during the Trash call: the archive left; only the
            // Trash knows where it went.
            Some(ArchiveStep::TrashIntent { fp }) if !at_from => {
                let name = archive.file_name().and_then(|n| n.to_str());
                let found = match (name, fp) {
                    (Some(name), Some(fp)) => self.env.trash.find(archive, name, fp),
                    _ => None,
                };
                if let Err(e) =
                    self.writer
                        .archive_trashed(archive, found.as_deref(), Some(item.id))
                {
                    return self.on_error(&e);
                }
                Step::Done(ItemStatus::Extracted, targets)
            }
            // Killed before the Trash call, or before phase D began.
            _ if at_from => self.dispose(item.id, archive, item.fps.first().copied(), targets),
            // Gone from its place without a line saying so: nothing left
            // to send to the Trash.
            _ => Step::Done(ItemStatus::Extracted, targets),
        }
    }

    /// Rolls back what earlier runs put in place for an item whose archive
    /// changed since the plan: each final that is still the job's file (a
    /// complete one by its fingerprint, one with only an intent by the
    /// listing's size and a full CRC re-read) is deleted, and every open
    /// intent gets its `rolled-back` line (one whose final could not be
    /// deleted stays open for undo). Best effort.
    fn roll_back_started(&mut self, id: usize, entries: &[ExtractEntry], journal: &ExtractJournal) {
        for (e, log) in entries.iter().zip(&journal.entries) {
            let target = self.plan.target_root.join(&e.target);
            let (temp, ours) = match log {
                EntryLog::None => continue,
                EntryLog::Completed { temp, fp } => {
                    (temp, file_matches_fp(&target, fp).then_some(*fp))
                }
                EntryLog::Intent { temp } => {
                    let ours = e.crc32.is_some()
                        && fs::symlink_metadata(&target)
                            .is_ok_and(|m| m.file_type().is_file() && m.len() == e.size)
                        && crc_of(&target) == e.crc32;
                    let fp = Fingerprint {
                        size: e.size,
                        mtime_ns: 0,
                        crc32: e.crc32,
                    };
                    (temp, ours.then_some(fp))
                }
            };
            if let Some(fp) = ours {
                if !matches!(self.writer.drop_extracted(&target, &fp), Ok(true)) {
                    // Still in place, or open: its lines stay open, so undo
                    // still knows it as the job's file.
                    continue;
                }
            }
            let _ = self.writer.rolled_back(&target, temp, Some(id));
        }
    }

    /// How a failed extraction ends: rolled back in every case; a full
    /// volume pauses the job, a write the volume refuses pauses as for a
    /// move, anything else skips or fails the item only.
    fn on_extract_error(&self, e: ExtractError) -> Step {
        if let Some(PauseKind::DiskFull { needed, free }) = e.pause() {
            return Step::PauseAs(
                ItemErrorKind::DiskFull,
                PauseKind::DiskFull { needed, free },
            );
        }
        match e {
            ExtractError::Aborted => Step::Abort,
            ExtractError::Cancelled => skipped(SkipReason::Cancelled),
            ExtractError::ChangedSincePlan | ExtractError::ListingChanged { .. } => {
                skipped(SkipReason::ChangedSincePlan)
            }
            ExtractError::Collision { .. } => skipped(SkipReason::CollisionSet),
            ExtractError::UnsafeTarget { .. } => failed(ItemErrorKind::OutsideRoot, e.to_string()),
            ExtractError::Write(w) => self.on_error(&w),
            ExtractError::Archive(_)
            | ExtractError::EntryMissing { .. }
            | ExtractError::SetIncomplete { .. } => failed(ItemErrorKind::Decode, e.to_string()),
            ExtractError::RereadMismatch { .. } | ExtractError::DiskFull { .. } => {
                failed(ItemErrorKind::Io, e.to_string())
            }
        }
    }

    /// The manual identity keyed by `from` moves to `to`: journaled first
    /// so undo puts it back; best effort (a failure keeps the old key).
    fn rekey_override(&mut self, id: usize, from: &Path, to: &Path) {
        if from == to
            || !self
                .overrides
                .as_ref()
                .is_some_and(|o| o.get(from).is_some())
        {
            return;
        }
        if self
            .writer
            .record_override_moved(from, to, Some(id))
            .is_err()
        {
            return;
        }
        let mut current = Overrides::load_for_update(&self.overrides_path);
        let Some(identity) = current.get(from).cloned() else {
            return;
        };
        current.remove(from);
        current.set(to, identity);
        let _ = current.save(&self.overrides_path);
    }

    /// The art choices keyed by `from` move to `to`, like
    /// [`Run::rekey_override`].
    fn rekey_choice(&mut self, id: usize, from: &Path, to: &Path) {
        if from == to || !self.choices.as_ref().is_some_and(|c| c.get(from).is_some()) {
            return;
        }
        if self.writer.record_choice_moved(from, to, Some(id)).is_err() {
            return;
        }
        let mut current = ArtChoices::load_for_update(&self.choices_path);
        if current.rekey(from, to) {
            let _ = current.save(&self.choices_path);
        }
    }
}

fn skipped(reason: SkipReason) -> Step {
    Step::Done(ItemStatus::Skipped { reason }, Vec::new())
}

fn failed(kind: ItemErrorKind, detail: String) -> Step {
    Step::Done(ItemStatus::Failed { kind, detail }, Vec::new())
}

/// A set that ended in two places: where its moved files are, and why.
fn split_set(why: &str, stayed: Vec<PathBuf>) -> Step {
    let detail = format!("{why}, and the files already moved could not go back");
    Step::Done(
        ItemStatus::Failed {
            kind: ItemErrorKind::Io,
            detail,
        },
        stayed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_names_match_the_writer() {
        assert_eq!(numbered("Tetris.gb", 2), "Tetris (2).gb");
        assert_eq!(numbered("README", 3), "README (3)");
        assert_eq!(stem("Game (2).cue"), "Game (2)");
        assert_eq!(stem(".hidden"), ".hidden");
    }

    /// Part C D10 d: a folder child's slots are named after its whole
    /// folder name, so a folder renamed at apply (`v1.3.0` → `v1.3.0 (2)`)
    /// takes its art to the whole new name, never to the slot of the
    /// folder it collided with.
    #[test]
    fn a_renamed_folder_child_takes_its_art_to_its_whole_new_name() {
        let media = Path::new("Game").join("Updates").join(".media");
        let icon = media.join("Tidewalker v1.3.0-icon.png");
        assert_eq!(
            companion_target(
                &icon,
                ItemKind::Folder,
                true,
                "Tidewalker v1.3.0",
                "Tidewalker v1.3.0 (2)"
            ),
            media.join("Tidewalker v1.3.0 (2)-icon.png")
        );
        // A file child and other companions keep the stem rule.
        let file_icon = media.join("Pack v1.0-icon.png");
        assert_eq!(
            companion_target(
                &file_icon,
                ItemKind::File,
                true,
                "Pack v1.0.cia",
                "Pack v1.0 (2).cia"
            ),
            media.join("Pack v1.0 (2)-icon.png")
        );
        let sav = Path::new("GB").join("Tetris.sav");
        assert_eq!(
            companion_target(&sav, ItemKind::File, false, "Tetris.gb", "Tetris (2).gb"),
            Path::new("GB").join("Tetris (2).sav")
        );
        // Unchanged names leave the target alone.
        assert_eq!(
            companion_target(
                &icon,
                ItemKind::Folder,
                true,
                "Tidewalker v1.3.0",
                "Tidewalker v1.3.0"
            ),
            icon
        );
    }

    #[test]
    fn reports_round_trip_through_json() {
        let report = OrganizeReport {
            job: Some("j".into()),
            moved: 1,
            items: vec![
                ItemOutcome {
                    item: 3,
                    status: ItemStatus::Skipped {
                        reason: SkipReason::ChangedSincePlan,
                    },
                    targets: Vec::new(),
                    licences_left: Vec::new(),
                    companions_left: Vec::new(),
                    in_use: Vec::new(),
                },
                ItemOutcome {
                    item: 4,
                    status: ItemStatus::Failed {
                        kind: ItemErrorKind::Io,
                        detail: "x".into(),
                    },
                    targets: vec![PathBuf::from("/t/a.gb")],
                    licences_left: vec![PathBuf::from("/p/BLUS30001.rap")],
                    companions_left: Vec::new(),
                    in_use: Vec::new(),
                },
            ],
            paused: Some(PauseKind::Volume),
            pause_reason: Some(ItemErrorKind::DiskFull),
            ..OrganizeReport::default()
        };
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["items"][0]["status"], "skipped");
        assert_eq!(json["items"][0]["reason"], "changed-since-plan");
        assert_eq!(json["pause_reason"], "disk-full");
        assert!(json["items"][0].get("licences_left").is_none());
        assert_eq!(json["items"][1]["licences_left"][0], "/p/BLUS30001.rap");
        let back: OrganizeReport = serde_json::from_value(json).unwrap();
        assert_eq!(back, report);
    }

    #[test]
    fn a_panic_inside_a_linked_cancel_unwinds_instead_of_hanging() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let outer = AtomicBool::new(false);
            let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                with_linked_cancel(&outer, |_| -> () { panic!("a bug inside an extraction") })
            }));
            let _ = tx.send(caught.is_err());
        });
        let unwound = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("with_linked_cancel hung after a panic");
        assert!(unwound);
    }
}
