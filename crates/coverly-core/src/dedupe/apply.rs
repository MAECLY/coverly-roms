//! Setting duplicate copies aside (duplicates spec §7–§9).
//!
//! [`apply_dedupe`] applies the user's decisions to a copy of the plan,
//! checks that every group keeps one copy, preflights the destination
//! (free space across volumes, FAT32 sizes, names, path lengths, the
//! Trash of each volume), then moves each extra, its travelling
//! companions and art into `<quarantine>/<system folder>/<rel_dir>/` (or
//! sends them to the Trash) through one journaled [`Writer`]. Errors of
//! the volume pause the run; [`resume_dedupe`] finishes the same job.
//!
//! The Trash action reuses the journaled Trash backend organise built for
//! archives (`write::trash`, plan deviation AP-3): the same three journal
//! ops carry a set-aside ROM and its companions, so undo brings them back
//! from the exact place the OS put them.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::cache::{Cache, ContentRow};
use crate::gamelist::{rel_slash, remove_from};
use crate::jobs::ItemErrorKind;
use crate::organize::apply::{user_available, ApplyError};
use crate::organize::target::{file_system_is_fat32, DirIndex};
use crate::volumes::volume_uuid;
use crate::write::trash::{TrashBackend, TrashError};
use crate::write::{
    ensure_within, file_matches_fp, is_disk_gone, job_archive_steps, job_transfers, name_key,
    put_asides_back, safe_file_name, same_volume, ArchiveRecord, ArchiveStep, Collision,
    DirOutcome, JobKind, JobMeta, MoveOutcome, TransferRecord, WriteError, Writer,
};

use super::alike;
use super::companions::sides;
use super::plan::{set_keeper, skip_group};
use super::proof::{is_rom_name, proves, same_files, Proof, Tools};
use super::same_file::{hard_linked, probe, same_by_metadata, share_a_file, unnamed_volume, Seen};
use super::saves::{is_save_suffix, written_since, SaveIndex};
use super::units::{mtime_ns, UnitKind};
use super::{
    DedupeDecisions, DedupeError, DedupePlan, GroupAction, Member, ReportWhy, SavePlace, UnitRef,
};

/// FAT32 cannot store a file of this size or larger.
const FAT32_LIMIT: u64 = 4 << 30;
/// Longest file name most file systems store, in bytes and UTF-16 units.
const MAX_NAME: usize = 255;
/// Longest path Windows tools cope with, in UTF-16 units.
const WINDOWS_MAX_PATH: usize = 259;
/// Longest path macOS and Linux calls take, in bytes.
const UNIX_MAX_PATH: usize = 1023;
/// Progress is reported at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// The save folders are listed again at most this often: listing them
/// before each of many copies would take longer than the copies.
const SAVES_EVERY: Duration = Duration::from_secs(1);

/// What happened to one extra copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum DedupeItemStatus {
    /// In the quarantine; `to` is where its primary file landed.
    Quarantined {
        to: PathBuf,
    },
    /// In the Trash, at `location` when the OS said where.
    Trashed {
        location: Option<PathBuf>,
    },
    Skipped {
        reason: DedupeSkip,
    },
    Failed {
        kind: ItemErrorKind,
        detail: String,
    },
}

/// Why an extra copy stayed where it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[non_exhaustive]
pub enum DedupeSkip {
    /// The copy that stays changed or vanished since the plan: the whole
    /// group is left alone (hard rule 3).
    KeeperChanged,
    /// A file of this copy changed since the plan (hard rule 9).
    ChangedSincePlan,
    SourceMissing,
    /// The destination cannot hold it (hard rule 13).
    DestinationLimit {
        why: DestLimit,
    },
    /// Its volume has no Trash.
    TrashUnavailable,
    /// Real saves that differ (spec §8.3).
    Conflict,
    /// The group is only reported (spec §7.3).
    ReportOnly,
    /// You left the group or its system out.
    Excluded,
    Cancelled,
    /// A file of the set already sits in the quarantine under that name:
    /// a set is never renamed by halves.
    Taken,
    /// It is the copy that stays, seen through another location (a network
    /// share mounted twice): there is only one.
    SameFile,
    /// Nothing tells it from the copy that stays, in another location: it
    /// may be the only one, so it stays (storage spec S30).
    MayBeSameFile,
    /// Both copies were read, and something of this one is not in the copy
    /// that stays, or could not be read there.
    NotInKeeper,
    /// Another disc of its game, or its update, stays: they leave together
    /// or not at all.
    SetStays,
    /// A program has a file of it open, and would go on writing in the
    /// original after its copy went to another disk.
    InUse,
}

/// What the destination cannot hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DestLimit {
    /// 4 GiB or more on FAT32.
    Fat32Size,
    /// A name FAT, exFAT or NTFS reject (`: * ? " < > |`, a trailing dot
    /// or space).
    BadName,
    PathTooLong,
    /// A file of a set whose name only differs by case from one there.
    CaseCollision,
}

/// Things worth saying about a finished run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[non_exhaustive]
pub enum DedupeApplyNote {
    /// The game list of `system` lies outside the folder Coverly writes
    /// into (a quarantine on another volume): its entries stay.
    GamelistNotUpdated { system: String },
    /// Art left with a copy and `keeper` has none in that slot now.
    ArtLeaves { keeper: PathBuf },
    /// Another file took the name of an original that was about to be
    /// deleted, and it stays: it is here now.
    OriginalRenamed { to: PathBuf },
}

/// One extra copy and what happened to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DedupeOutcome {
    pub group: u64,
    pub member: usize,
    #[serde(flatten)]
    pub status: DedupeItemStatus,
    /// Where its files are now: the unit's files, then companions and art.
    pub files: Vec<PathBuf>,
}

/// What an apply (or a resume) did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DedupeReport {
    /// The journal of the job; `None` when nothing changed.
    pub job: Option<String>,
    pub outcomes: Vec<DedupeOutcome>,
    /// Bytes of the copies set aside (they left the ROMs folder).
    pub bytes_out: u64,
    /// Copies that stay without art the extras took away.
    pub art_left: Vec<PathBuf>,
    /// Set when the run stopped on a full, read-only or vanished volume.
    pub paused: Option<ItemErrorKind>,
    /// `(group, member)` not attempted yet: what a resume does.
    pub resumable: Vec<(u64, usize)>,
    pub notes: Vec<DedupeApplyNote>,
}

/// What apply needs besides the plan.
pub struct DedupeApplyEnv<'a> {
    pub data_dir: &'a Path,
    pub trash: &'a dyn TrashBackend,
    /// Keeper picks are remembered here and content rows follow moves.
    pub cache: &'a Cache,
    /// `(done, total)` extras, at most every 100 ms.
    pub progress: &'a (dyn Fn(usize, usize) + Sync),
    /// Checked between groups, never inside a set.
    pub cancel: &'a AtomicBool,
    /// The job group and library location the journal is tagged with
    /// (library A.2 D45); ignored when resuming.
    pub tag: crate::write::JournalTag,
    /// Set by the app when the drive of the plan's root or quarantine left
    /// (A.2 D56): checked between groups, after `cancel`; pauses as
    /// `VolumeGone`.
    pub volume_lost: Option<&'a AtomicBool>,
}

/// Applies `plan` with `decisions`: the extras of every acting group go to
/// the quarantine (or the Trash), journaled so undo puts them back. The
/// plan, decisions applied, is saved next to the journal before the first
/// move, so a paused or interrupted job can be resumed.
pub fn apply_dedupe(
    plan: &DedupePlan,
    decisions: &DedupeDecisions,
    env: &DedupeApplyEnv,
) -> Result<DedupeReport, ApplyError> {
    if plan.locations.len() > 1 {
        return Err(DedupeError::SeveralLocations.into());
    }
    let plan = with_decisions(plan, decisions, env.cache)?;
    check_plan(&plan)?;
    let works = works(&plan);
    let mut report = DedupeReport::default();
    left_alone(&plan, &mut report);
    if works.is_empty() {
        return Ok(report);
    }
    let layout = Layout::of(&plan);
    if !plan.root.is_dir() {
        pause_all(&plan, &works, &mut report, ItemErrorKind::VolumeGone);
        return Ok(report);
    }
    check_inside(&plan, &layout)?;
    check_space(&plan, &works)?;
    if layout.source_root.is_some() {
        fs::create_dir_all(&layout.root).map_err(WriteError::from)?;
    }
    let writer = Writer::begin_with(
        &layout.root,
        env.data_dir,
        JobMeta {
            kind: JobKind::Dedupe,
            source_root: layout.source_root.clone(),
            tag: env.tag.clone(),
            ..JobMeta::default()
        },
    )?;
    if let Err(e) = save_plan(env.data_dir, writer.job_id(), &plan) {
        let _ = writer.discard();
        return Err(e.into());
    }
    let run = Run::new(&plan, env, writer, layout, Vec::new(), Vec::new(), false);
    Ok(run.run(&works, report))
}

/// Continues the paused or interrupted duplicates job `job` from its saved
/// plan: extras the journal shows as started are finished, the rest are
/// revalidated and set aside into the same journal.
pub fn resume_dedupe(job: &str, env: &DedupeApplyEnv) -> Result<DedupeReport, ApplyError> {
    let plan = load_dedupe_plan(env.data_dir, job)?;
    // The plan outlives an undo; the journal is renamed by it.
    let undone = env
        .data_dir
        .join("jobs")
        .join(format!("{job}.undone.jsonl"));
    if undone.exists() {
        return Err(ApplyError::Undone(job.to_string()));
    }
    check_plan(&plan)?;
    let works = works(&plan);
    let mut report = DedupeReport::default();
    left_alone(&plan, &mut report);
    let layout = Layout::of(&plan);
    if !plan.root.is_dir() || !layout.root.is_dir() {
        report.job = Some(job.to_string());
        pause_all(&plan, &works, &mut report, ItemErrorKind::VolumeGone);
        return Ok(report);
    }
    check_inside(&plan, &layout)?;
    let writer = Writer::resume(&layout.root, env.data_dir, job)?;
    // The journal must be this plan's: a duplicates job taking files from
    // the library the plan names, whatever its header was edited to say.
    let source = layout.source_root.as_deref().unwrap_or(&layout.root);
    if writer.kind() != JobKind::Dedupe || writer.source_root() != source {
        return Err(WriteError::Journal(format!(
            "job {job} is not a duplicates job of {}",
            plan.root.display()
        ))
        .into());
    }
    let records = job_transfers(env.data_dir, job)?;
    // Before what is where says how far the job went.
    let both = |r: &TransferRecord| [r.from.clone(), r.target.clone()];
    let paths: Vec<PathBuf> = records.iter().flat_map(both).collect();
    for to in put_asides_back(job, &paths) {
        report.notes.push(DedupeApplyNote::OriginalRenamed { to });
    }
    let steps = job_archive_steps(env.data_dir, job)?;
    let dirs: Vec<PathBuf> = quarantine_dirs(&plan, &works)
        .into_iter()
        .chain(writer.made_before().iter().cloned())
        .filter(|d| ensure_within(&layout.root, d).is_ok())
        .collect();
    writer.clean_temps(&dirs);
    let run = Run::new(&plan, env, writer, layout, records, steps, true);
    Ok(run.run(&works, report))
}

/// The plan saved with duplicates job `job` (what [`resume_dedupe`]
/// continues from). [`ApplyError::NoPlan`] when there is none.
pub fn load_dedupe_plan(data_dir: &Path, job: &str) -> Result<DedupePlan, ApplyError> {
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

/// The items of duplicates job `job` that left together, by set, as its
/// journal numbers them: the ones the plan knows and the ones that may be
/// discs of one game. While a file of one is open none of them comes back, or
/// the game would be in two places; another undo brings back them all.
pub(crate) fn items_together(data_dir: &Path, job: &str) -> Vec<Vec<usize>> {
    let Ok(plan) = load_dedupe_plan(data_dir, job) else {
        return Vec::new();
    };
    let works = works(&plan);
    let sets = batches(&plan, &works, &may_be_sets(&plan, &works))
        .into_iter()
        .filter(|b| b.set);
    sets.map(|b| b.works.iter().map(|w| w.item).collect())
        .collect()
}

fn plan_path(data_dir: &Path, job: &str) -> PathBuf {
    data_dir.join("jobs").join(format!("{job}.plan.json"))
}

fn save_plan(data_dir: &Path, job: &str, plan: &DedupePlan) -> Result<(), WriteError> {
    let text = serde_json::to_vec_pretty(plan).map_err(|e| WriteError::Journal(e.to_string()))?;
    let mut file = File::create_new(plan_path(data_dir, job))?;
    io::Write::write_all(&mut file, &text)?;
    file.sync_all()?;
    Ok(())
}

/// `plan` with the user's decisions: what a plan over several locations
/// needs before it is split.
pub fn with_decisions(
    plan: &DedupePlan,
    decisions: &DedupeDecisions,
    cache: &Cache,
) -> Result<DedupePlan, DedupeError> {
    let mut plan = plan.clone();
    decide(&mut plan, decisions, cache)?;
    Ok(plan)
}

/// Whether `m` is this plan's to set aside: any copy, but in the part of a
/// plan over several locations only the copies of its own location.
fn is_ours(plan: &DedupePlan, m: &Member) -> bool {
    plan.locations.is_empty() || m.unit.primary.starts_with(&plan.root)
}

/// The user's decisions applied to the plan: picks first (remembered by
/// content for later runs), then the groups and systems left out.
fn decide(plan: &mut DedupePlan, d: &DedupeDecisions, cache: &Cache) -> Result<(), DedupeError> {
    for &(group, member) in &d.keepers {
        let g = plan
            .groups
            .iter()
            .find(|g| g.id == group)
            .ok_or(DedupeError::NoGroup(group))?;
        if member >= g.members.len() {
            return Err(DedupeError::NoMember { group, member });
        }
        if g.keeper != member {
            set_keeper(plan, group, member, cache)?;
        }
    }
    for &group in &d.skipped_groups {
        if !plan.groups.iter().any(|g| g.id == group) {
            return Err(DedupeError::NoGroup(group));
        }
        skip_group(plan, group, true);
    }
    let systems: Vec<u64> = plan
        .groups
        .iter()
        .filter(|g| d.skipped_systems.contains(&g.system))
        .map(|g| g.id)
        .collect();
    for group in systems {
        skip_group(plan, group, true);
    }
    Ok(())
}

/// Every acting group keeps exactly one copy that does not move (hard
/// rule 4), checked again here whatever the plan says.
fn check_plan(plan: &DedupePlan) -> Result<(), DedupeError> {
    for g in plan.groups.iter().filter(|g| g.action == GroupAction::Act) {
        let Some(keeper) = g.members.get(g.keeper) else {
            return Err(DedupeError::NoMember {
                group: g.id,
                member: g.keeper,
            });
        };
        let every = g.members.len() < 2
            || keeper.dest.is_some()
            || g.members.iter().enumerate().any(|(i, m)| {
                // A folder game goes to the quarantine in a Trash plan
                // too (spec D19).
                let trashed = plan.trash && m.unit.kind != UnitKind::Folder;
                i != g.keeper
                    && (m.dest.is_some() == trashed
                        || m.unit.files.iter().any(|f| keeper.unit.files.contains(f))
                        || m.dest.as_deref() == Some(m.unit.primary.as_path()))
            });
        if every {
            return Err(DedupeError::EveryMemberMoves(g.id));
        }
        // A game whose folder holds updates, DLC or a fixed folder is never
        // set aside (game folders spec D9, Q13): the planner reports such
        // a group; a plan that says otherwise is refused whole.
        if g.members
            .iter()
            .any(|m| m.id != g.keeper && m.unit.holds_children)
        {
            return Err(DedupeError::RemovesGameFolder(g.id));
        }
    }
    // No extra may carry away a file a copy that stays uses: a keeper's
    // files and companions, a shared companion, or any file of a group that
    // does not act, in this group or another one.
    let mut stays: BTreeSet<&Path> = BTreeSet::new();
    for g in &plan.groups {
        for m in &g.members {
            let stays_put = g.action != GroupAction::Act || m.id == g.keeper;
            if stays_put {
                stays.extend(m.unit.files.iter().map(PathBuf::as_path));
                stays.extend(m.travels.iter().map(|t| t.from.as_path()));
            }
            stays.extend(m.stays.iter().map(|s| s.path.as_path()));
        }
    }
    for g in plan.groups.iter().filter(|g| g.action == GroupAction::Act) {
        let takes = g
            .members
            .iter()
            .filter(|m| m.id != g.keeper)
            .flat_map(|m| {
                let travels = m.travels.iter().map(|t| &t.from);
                m.unit.files.iter().chain(travels)
            })
            .any(|f| stays.contains(f.as_path()));
        if takes {
            return Err(DedupeError::EveryMemberMoves(g.id));
        }
    }
    Ok(())
}

/// One extra copy to set aside: indices into the plan, and its item number
/// in the journal.
#[derive(Clone, Copy, Debug)]
struct Work {
    g: usize,
    m: usize,
    item: usize,
}

/// The extras of the acting groups, in plan order.
fn works(plan: &DedupePlan) -> Vec<Work> {
    let mut out = Vec::new();
    for (g, group) in plan.groups.iter().enumerate() {
        if group.action != GroupAction::Act {
            continue;
        }
        let extra = |m: &usize| *m != group.keeper && is_ours(plan, &group.members[*m]);
        for m in (0..group.members.len()).filter(extra) {
            let item = out.len();
            out.push(Work { g, m, item });
        }
    }
    out
}

/// The copies done in one go: the extras of a group, or a set that leaves
/// whole.
struct Batch {
    works: Vec<Work>,
    set: bool,
    /// Some of the set does not leave: the plan was changed since.
    short: bool,
}

/// The pairs of `works` that may be discs of one game, though the plan does
/// not say so ([`alike`]).
fn may_be_sets(plan: &DedupePlan, works: &[Work]) -> Vec<(usize, usize)> {
    let leaves = |w: &Work| {
        let g = &plan.groups[w.g];
        alike::Copy {
            system: &g.system,
            group: w.g,
            unit: &g.members[w.m].unit,
            keeper: Some(&g.members[g.keeper].unit),
        }
    };
    alike::pairs(&works.iter().map(leaves).collect::<Vec<_>>())
}

/// `works` in the order they are done: a set all together, where its first
/// one was. The `pairs` are of one set too, unless the plan knows each one
/// to be of another.
fn batches(plan: &DedupePlan, works: &[Work], pairs: &[(usize, usize)]) -> Vec<Batch> {
    let by_id: HashMap<(u64, usize), usize> = (works.iter().enumerate())
        .map(|(at, w)| (ids(plan, w), at))
        .collect();
    let mut known: Vec<Option<usize>> = vec![None; works.len()];
    // The set of each one, by the first of it.
    let mut set_of: Vec<usize> = (0..works.len()).collect();
    let mut join = |a: usize, b: usize| {
        let (a, b) = (set_of[a], set_of[b]);
        if a == b {
            return;
        }
        for set in set_of.iter_mut().filter(|s| **s == a.max(b)) {
            *set = a.min(b);
        }
    };
    let mut short: Vec<usize> = Vec::new();
    for (n, set) in plan.together.iter().enumerate() {
        let of_it: Vec<usize> = (set.iter())
            .filter_map(|id| by_id.get(id).copied())
            .collect();
        for &at in &of_it {
            known[at] = Some(n);
            join(of_it[0], at);
        }
        if of_it.len() < set.len() {
            short.extend(of_it.first());
        }
    }
    // A known set that has a disc of its own is whole without another copy.
    let has_its_own = |set: Option<usize>, other: usize| {
        let group = ids(plan, &works[other]).0;
        set.is_some_and(|n| plan.together[n].iter().any(|(g, _)| *g == group))
    };
    for &(a, b) in pairs {
        let apart = known[a].is_some() && known[b].is_some();
        if !apart && !has_its_own(known[a], b) && !has_its_own(known[b], a) {
            join(a, b);
        }
    }
    let mut sets: BTreeMap<usize, Vec<Work>> = BTreeMap::new();
    for (at, w) in works.iter().enumerate() {
        sets.entry(set_of[at]).or_default().push(*w);
    }
    let short: BTreeSet<usize> = short.into_iter().map(|at| set_of[at]).collect();
    let mut out: Vec<Batch> = Vec::new();
    for (first, of_it) in sets {
        let g = of_it[0].g;
        let set = of_it.len() > 1 || known[first].is_some();
        match out.last_mut() {
            Some(b) if !set && !b.set && b.works[0].g == g => b.works.extend(of_it),
            _ => out.push(Batch {
                works: of_it,
                set,
                short: short.contains(&first),
            }),
        }
    }
    out
}

/// The copies of groups that do not act, reported as skipped.
fn left_alone(plan: &DedupePlan, report: &mut DedupeReport) {
    for g in &plan.groups {
        let reason = match &g.action {
            GroupAction::Act => continue,
            GroupAction::Conflict { .. } => DedupeSkip::Conflict,
            GroupAction::ReportOnly {
                why: ReportWhy::UserSkipped,
            } => DedupeSkip::Excluded,
            GroupAction::ReportOnly { .. } => DedupeSkip::ReportOnly,
        };
        let extras = g.members.iter().filter(|m| m.id != g.keeper);
        for m in extras.filter(|m| is_ours(plan, m)) {
            report.outcomes.push(DedupeOutcome {
                group: g.id,
                member: m.id,
                status: DedupeItemStatus::Skipped {
                    reason: reason.clone(),
                },
                files: Vec::new(),
            });
        }
    }
}

fn pause_all(plan: &DedupePlan, works: &[Work], report: &mut DedupeReport, kind: ItemErrorKind) {
    report.paused = Some(kind);
    report.resumable = works.iter().map(|w| ids(plan, w)).collect();
}

fn ids(plan: &DedupePlan, w: &Work) -> (u64, usize) {
    let g = &plan.groups[w.g];
    (g.id, g.members[w.m].id)
}

/// Where the writer writes from and to.
#[derive(Clone, Debug)]
struct Layout {
    /// The writer's root: the library root, or a quarantine outside it.
    root: PathBuf,
    /// The library root when the writer's root is the quarantine.
    source_root: Option<PathBuf>,
}

impl Layout {
    /// The library root holds the default quarantine and is where the
    /// Trash takes files from; a quarantine outside the library is the
    /// writer's root, with the library as the source root.
    fn of(plan: &DedupePlan) -> Layout {
        if plan.trash || plan.quarantine.starts_with(&plan.root) {
            Layout {
                root: plan.root.clone(),
                source_root: None,
            }
        } else {
            Layout {
                root: plan.quarantine.clone(),
                source_root: Some(plan.root.clone()),
            }
        }
    }
}

/// The quarantine of a plan that sets copies aside inside the library
/// resolves inside it on disk: `_Duplicados` (or a folder above it) made a
/// symlink out of the library is refused before anything moves, rather
/// than failing copy by copy. Every write is also checked on its own.
fn check_inside(plan: &DedupePlan, layout: &Layout) -> Result<(), WriteError> {
    if plan.trash || layout.source_root.is_some() {
        return Ok(());
    }
    ensure_within(&layout.root, &plan.quarantine).map(|_| ())
}

/// Copies across volumes need their bytes plus 1 % free on the
/// quarantine's volume. Unknown free space is not checked.
fn check_space(plan: &DedupePlan, works: &[Work]) -> Result<(), ApplyError> {
    if plan.trash || same_volume(&plan.root, &plan.quarantine) {
        return Ok(());
    }
    let sum: u64 = works
        .iter()
        .map(|w| {
            let m = &plan.groups[w.g].members[w.m];
            let travels: u64 = m
                .travels
                .iter()
                .filter_map(|t| fs::metadata(&t.from).ok())
                .map(|meta| meta.len())
                .sum();
            m.size + travels
        })
        .sum();
    let needed = sum.saturating_add(sum.div_ceil(100));
    match user_available(&plan.quarantine) {
        Some(free) if free < needed => Err(ApplyError::NoSpace { needed, free }),
        _ => Ok(()),
    }
}

/// Where `file` (of a copy in `system`) goes in the quarantine: the same
/// place relative to the folder of system folders, else to the library
/// root, else `<quarantine>/<system>/<name>`.
fn quarantine_path(plan: &DedupePlan, system: &str, file: &Path) -> PathBuf {
    let q = &plan.quarantine;
    if let Ok(rel) = file.strip_prefix(&plan.roms_dir) {
        if !rel.as_os_str().is_empty() {
            return q.join(rel);
        }
    }
    if let Ok(rel) = file.strip_prefix(&plan.root) {
        if !rel.as_os_str().is_empty() {
            return q.join(rel);
        }
    }
    q.join(system).join(file.file_name().unwrap_or_default())
}

/// The quarantine folders the extras land in (for temp clean-up).
fn quarantine_dirs(plan: &DedupePlan, works: &[Work]) -> Vec<PathBuf> {
    let mut dirs = BTreeSet::new();
    for w in works {
        let g = &plan.groups[w.g];
        let m = &g.members[w.m];
        let files = m.unit.files.iter().chain(m.travels.iter().map(|t| &t.from));
        for f in files {
            if let Some(dir) = quarantine_path(plan, &g.system, f).parent() {
                dirs.insert(dir.to_path_buf());
            }
        }
    }
    dirs.into_iter().collect()
}

/// What the destination cannot hold of `m`'s files, checked once per
/// destination folder before anything is copied (hard rule 13).
fn dest_limit(
    plan: &DedupePlan,
    system: &str,
    m: &Member,
    fat32: &mut HashMap<PathBuf, bool>,
) -> Option<DestLimit> {
    for f in &m.unit.files {
        let dest = quarantine_path(plan, system, f);
        let name = dest.file_name()?.to_string_lossy().into_owned();
        if safe_file_name(&name).ok().as_deref() != Some(name.as_str()) {
            return Some(DestLimit::BadName);
        }
        let below = dest.strip_prefix(&plan.quarantine).unwrap_or(&dest);
        let too_long = below.components().any(|c| {
            let part = c.as_os_str().to_string_lossy();
            part.len() > MAX_NAME || part.encode_utf16().count() > MAX_NAME
        }) || dest.as_os_str().len() > UNIX_MAX_PATH
            || (cfg!(windows) && dest.to_string_lossy().encode_utf16().count() > WINDOWS_MAX_PATH);
        if too_long {
            return Some(DestLimit::PathTooLong);
        }
        let size = fs::symlink_metadata(f).map_or(0, |meta| meta.len());
        if size >= FAT32_LIMIT {
            let dir = dest.parent().unwrap_or(&plan.quarantine).to_path_buf();
            let on_fat32 = *fat32
                .entry(dir)
                .or_insert_with_key(|dir| file_system_is_fat32(dir));
            if on_fat32 {
                return Some(DestLimit::Fat32Size);
            }
        }
    }
    None
}

/// `"{stem} ({n}).{ext}"`, as the writer numbers names.
fn numbered(name: &str, n: u32) -> String {
    match name.rfind('.').filter(|&i| i > 0) {
        Some(i) => format!("{} ({n}){}", &name[..i], &name[i..]),
        None => format!("{name} ({n})"),
    }
}

fn split(path: &Path) -> Option<(&Path, &str)> {
    Some((path.parent()?, path.file_name()?.to_str()?))
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn is_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

/// How one extra ended, or why the run stops at it.
enum Step {
    Done(DedupeItemStatus, Vec<PathBuf>),
    /// Cancelled while the two copies were read: nothing of it moved.
    Cancelled,
    /// The volume is the problem: this extra and the rest are resumable.
    Pause(ItemErrorKind),
}

fn skipped(reason: DedupeSkip) -> Step {
    Step::Done(DedupeItemStatus::Skipped { reason }, Vec::new())
}

/// The copy landed, and its original could not be deleted.
fn original_stays(landed: Vec<PathBuf>) -> Step {
    let detail = "copied to the quarantine, but the original could not be removed".into();
    let kind = ItemErrorKind::Io;
    Step::Done(DedupeItemStatus::Failed { kind, detail }, landed)
}

fn is_in_use(step: &Step) -> bool {
    let Step::Done(DedupeItemStatus::Skipped { reason }, _) = step else {
        return false;
    };
    *reason == DedupeSkip::InUse
}

/// `ended`, of a copy that stays, with what is left of it in the quarantine:
/// `copies`, with their originals. One without its original is a half.
fn with_copies(ended: Step, m: &Member, copies: Vec<(PathBuf, PathBuf)>) -> Step {
    let halves = copies.iter().any(|(from, _)| !exists(from));
    let there: Vec<PathBuf> = copies.into_iter().map(|(_, to)| to).collect();
    match ended {
        Step::Done(DedupeItemStatus::Skipped { .. }, _) if halves => {
            let detail = format!(
                "some files of {} are only in the quarantine: undo brings them back",
                m.unit.primary.display()
            );
            let kind = ItemErrorKind::Io;
            Step::Done(DedupeItemStatus::Failed { kind, detail }, there)
        }
        Step::Done(status, _) => Step::Done(status, there),
        step => step,
    }
}

/// The files of a copy, and what travels with it.
fn files_of(m: &Member) -> impl Iterator<Item = &PathBuf> {
    m.unit.files.iter().chain(m.travels.iter().map(|t| &t.from))
}

/// Whether a copy is still the one the plan saw: every file there, the
/// primary's modification time (each file's, for a set the plan timed)
/// and the total size unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Check {
    Same,
    Changed,
    Missing,
}

fn check_unit(m: &Member) -> Check {
    if m.unit.kind == UnitKind::Folder {
        // A folder game is measured by its tree (metadata only): it must
        // still be a folder (not a link) at its place, with the bytes and
        // the newest file time the plan measured, so a file added or
        // rewritten since keeps it where it is (spec D19).
        return match fs::symlink_metadata(&m.unit.primary) {
            Ok(meta) if meta.is_dir() => {
                // A fixed folder that appeared since the plan (Organizar
                // filled `Updates/`) is left out of the measure below, yet
                // would leave with the folder: the copy changed (D9).
                if !m.unit.holds_children && holds_fixed_folder(&m.unit.primary) {
                    return Check::Changed;
                }
                // A library folder game was measured without its fixed
                // folders (game folders spec D5), a pile one whole.
                let now = if m.unit.in_library {
                    crate::organize::walk::tree_now_without_fixed(&m.unit.primary)
                } else {
                    crate::organize::walk::tree_now(&m.unit.primary)
                };
                let same_time = now.files == 0 || now.newest_mtime_ns == m.unit.mtime_ns;
                if now.bytes == m.size && same_time {
                    Check::Same
                } else {
                    Check::Changed
                }
            }
            Ok(_) => Check::Changed,
            Err(_) => Check::Missing,
        };
    }
    let mut size = 0u64;
    for (i, f) in m.unit.files.iter().enumerate() {
        let meta = match fs::symlink_metadata(f) {
            Ok(meta) if meta.file_type().is_file() => meta,
            Ok(_) => return Check::Changed,
            Err(_) => return Check::Missing,
        };
        let planned = match m.unit.mtimes_ns.get(i) {
            Some(&t) if m.unit.mtimes_ns.len() == m.unit.files.len() => Some(t),
            _ if i == 0 => Some(m.unit.mtime_ns),
            _ => None,
        };
        if planned.is_some_and(|t| mtime_ns(&meta) != t) {
            return Check::Changed;
        }
        size += meta.len();
    }
    if size == m.size {
        Check::Same
    } else {
        Check::Changed
    }
}

/// A save beside `m` that the plan did not see: the game was played since,
/// and its save would stay without it. One beside another game of the same
/// name may be of that one.
fn has_a_new_save_beside(m: &Member) -> bool {
    let key = |p: &Path| name_key(&p.to_string_lossy());
    let name = |p: Option<&std::ffi::OsStr>| p.map(|n| name_key(&n.to_string_lossy()));
    let seen: BTreeSet<String> = (m.unit.files.iter())
        .chain(m.travels.iter().map(|t| &t.from))
        .chain(m.stays.iter().map(|s| &s.path))
        .chain(m.saves_seen.iter().map(|s| &s.path))
        .map(|p| key(p))
        .collect();
    let mut dirs: BTreeMap<&Path, BTreeSet<String>> = BTreeMap::new();
    for f in &m.unit.files {
        if let Some(dir) = f.parent() {
            let names = [name(f.file_stem()), name(f.file_name())];
            dirs.entry(dir)
                .or_default()
                .extend(names.into_iter().flatten());
        }
    }
    dirs.into_iter().any(|(dir, stems)| {
        // Its name first: a folder may hold thousands of games.
        let named: Vec<(PathBuf, String)> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| (e.path(), lower(&e.file_name().to_string_lossy())))
            .filter(|(_, n)| n.match_indices('.').any(|(at, _)| stems.contains(&n[..at])))
            .filter(|(p, _)| !seen.contains(&key(p)) && is_file(p))
            .collect();
        let of_it = |(_, n): &(PathBuf, String)| {
            let mut dots = n.match_indices('.').map(|(at, _)| at);
            dots.any(|at| stems.contains(&n[..at]) && is_save_suffix(&n[at + 1..]))
        };
        let other_game = |(p, _): &(PathBuf, String)| {
            name(p.file_stem()).is_some_and(|n| stems.contains(&n)) && is_rom_name(p)
        };
        named.iter().any(of_it) && !named.iter().any(other_game)
    })
}

/// [`name_key`], without the tables of Unicode for a name with none of it.
fn lower(name: &str) -> String {
    if name.is_ascii() {
        name.to_ascii_lowercase()
    } else {
        name_key(name)
    }
}

/// Something of `m`, which an earlier run began to set aside, is still at
/// its place.
fn still_here(m: &Member) -> bool {
    let mut files = m.unit.files.iter().chain(m.travels.iter().map(|t| &t.from));
    files.any(|f| fs::symlink_metadata(f).is_ok())
}

/// A copy an earlier run began with does not go on. When some of its files
/// went already it is not a copy left alone: it is in two halves.
fn left_halfway(m: &Member, why: DedupeSkip) -> Step {
    let gone = m
        .unit
        .files
        .iter()
        .filter(|f| fs::symlink_metadata(f).is_err())
        .count();
    if gone == 0 {
        return skipped(why);
    }
    Step::Done(
        DedupeItemStatus::Failed {
            kind: ItemErrorKind::Io,
            detail: format!(
                "{gone} of the files of {} were set aside before the job stopped, and it can't \
                 go on ({}); undo brings them back",
                m.unit.primary.display(),
                match why {
                    DedupeSkip::KeeperChanged => "the copy that stays changed",
                    DedupeSkip::NotInKeeper => "the copy that stays has not all of it",
                    DedupeSkip::SetStays => "another disc of its game stays",
                    DedupeSkip::InUse => "a program has it open",
                    _ => "this copy changed",
                }
            ),
        },
        Vec::new(),
    )
}

/// A file of the set that is still at its place is not the one the plan
/// saw: the ones that went first do not make it part of them.
fn changed_here(m: &Member) -> bool {
    m.unit.kind != UnitKind::Folder
        && m.unit.files.iter().enumerate().any(|(i, f)| {
            let planned = m.unit.mtimes_ns.get(i).copied();
            let planned = planned.or((i == 0).then_some(m.unit.mtime_ns));
            fs::symlink_metadata(f).is_ok_and(|meta| {
                !meta.file_type().is_file() || planned.is_some_and(|t| mtime_ns(&meta) != t)
            })
        })
}

/// Whether the folder `dir` holds a real folder named like a fixed
/// folder (`Updates/`, `DLC/`, `Mods/`, `Cheats/`, `Extras/`, `Saves/`):
/// one listing, one `symlink_metadata` per such name.
fn holds_fixed_folder(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            crate::game_folder::FixedFolder::from_dir_name(&e.file_name().to_string_lossy())
                .is_some()
                && fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir())
        })
    })
}

/// The finished journal record of `from` for `item`: a finished move whose
/// source is gone.
fn record_of<'r>(
    records: &'r [TransferRecord],
    item: usize,
    from: &Path,
) -> Option<&'r TransferRecord> {
    records.iter().rev().find(|r| {
        r.item == Some(item)
            && r.extracted.is_none()
            && r.from == from
            && r.finished
            && fs::symlink_metadata(from).is_err()
    })
}

/// `lines` grouped by the item `item_of` names (lines of no item are
/// never looked up), each group in journal order.
fn by_item<T>(lines: Vec<T>, item_of: impl Fn(&T) -> Option<usize>) -> HashMap<usize, Vec<T>> {
    let mut out: HashMap<usize, Vec<T>> = HashMap::new();
    for line in lines {
        if let Some(item) = item_of(&line) {
            out.entry(item).or_default().push(line);
        }
    }
    out
}

/// The saves of the library as they were a moment ago.
pub(crate) struct SavesNow {
    pub places: Vec<(SavePlace, SaveIndex)>,
    at: Instant,
    /// How long it took to list them.
    took: Duration,
}

impl SavesNow {
    pub fn list(profile_id: &str, places: &[SavePlace], systems: &[PathBuf]) -> SavesNow {
        let start = Instant::now();
        let index = |p: &SavePlace| {
            let index = SaveIndex::with_systems(profile_id, &p.root, systems);
            (p.clone(), index)
        };
        SavesNow {
            places: places.iter().map(index).collect(),
            at: Instant::now(),
            took: start.elapsed(),
        }
    }

    /// To be listed again, unless that takes most of the time.
    pub fn is_old(&self) -> bool {
        self.at.elapsed() > SAVES_EVERY.max(self.took * 4)
    }
}

/// Where in the Trash `steps`, of one item, put `from`, when it is still
/// there.
pub(crate) fn in_the_trash<'s>(
    steps: impl Iterator<Item = &'s ArchiveRecord>,
    from: &Path,
    trash: &dyn TrashBackend,
) -> Option<PathBuf> {
    let mut fp = None;
    let mut at = None;
    for s in steps.filter(|s| s.from == from) {
        match &s.step {
            ArchiveStep::TrashIntent { fp: seen } => (fp, at) = (*seen, None),
            ArchiveStep::Trashed { trash } => at.clone_from(trash),
            ArchiveStep::Kept => (fp, at) = (None, None),
        }
    }
    let fp = fp?;
    at.filter(|at| trash.holds(from, at) && file_matches_fp(at, &fp))
        .or_else(|| {
            let name = from.file_name()?.to_str()?;
            trash.find(from, name, &fp)
        })
}

struct Run<'a> {
    plan: &'a DedupePlan,
    env: &'a DedupeApplyEnv<'a>,
    writer: Writer,
    layout: Layout,
    resumed: bool,
    /// One listing per quarantine folder for the whole run.
    index: DirIndex,
    /// The journal's transfers and Trash lines before this run (resume),
    /// by item, in journal order: a resume of a job of many thousand copies
    /// looks each one up without walking the whole journal.
    records: HashMap<usize, Vec<TransferRecord>>,
    steps: HashMap<usize, Vec<ArchiveRecord>>,
    /// Keepers already named in `art_left`, systems already noted for
    /// their game list: one note each, without a scan of every note.
    art_seen: BTreeSet<PathBuf>,
    gamelists_noted: BTreeSet<String>,
    /// Extras the destination cannot hold, by item.
    limits: HashMap<usize, DestLimit>,
    /// A sample path per volume and whether it has a Trash.
    trash_ok: Vec<(PathBuf, bool)>,
    /// Game list → entries to remove, flushed once per run.
    gamelists: BTreeMap<PathBuf, Vec<String>>,
    /// Content rows follow moves: the volumes of library and quarantine.
    volumes: (Option<String>, Option<String>),
    /// Folder of a copy and of the one that stays, in another location:
    /// whether they are one folder.
    one_folder: HashMap<(PathBuf, PathBuf), Seen>,
    /// A copy that left took the one that stays with it: no other copy of
    /// a keeper in another location goes.
    seen_twice: bool,
    saves: Option<SavesNow>,
    /// The files that kept the last copy from leaving ([`DedupeSkip::InUse`]).
    in_use: Vec<PathBuf>,
}

impl<'a> Run<'a> {
    fn new(
        plan: &'a DedupePlan,
        env: &'a DedupeApplyEnv<'a>,
        writer: Writer,
        layout: Layout,
        records: Vec<TransferRecord>,
        steps: Vec<ArchiveRecord>,
        resumed: bool,
    ) -> Run<'a> {
        let volumes = if plan.trash {
            (None, None)
        } else {
            (volume_uuid(&plan.root), volume_uuid(&layout.root))
        };
        Run {
            plan,
            env,
            writer,
            layout,
            resumed,
            index: DirIndex::new(),
            records: by_item(records, |r| r.item),
            steps: by_item(steps, |s| s.item),
            art_seen: BTreeSet::new(),
            gamelists_noted: BTreeSet::new(),
            limits: HashMap::new(),
            trash_ok: Vec::new(),
            gamelists: BTreeMap::new(),
            volumes,
            one_folder: HashMap::new(),
            seen_twice: false,
            saves: None,
            in_use: Vec::new(),
        }
    }

    /// `m` was played since the plan: a save of it is not as it was, or it
    /// has one that was not there. A save in another location may be of
    /// `keeper`, by its name: it was that one that was played.
    fn played_since(&mut self, m: &Member, keeper: &Member) -> bool {
        has_a_new_save_beside(m) || self.saves_changed(m, keeper)
    }

    /// [`Run::played_since`] by what was listed up to a moment ago.
    fn saves_changed(&mut self, m: &Member, keeper: &Member) -> bool {
        let here = |path: &Path| path.starts_with(&self.plan.root);
        let mut written: Vec<PathBuf> = (m.saves_seen.iter())
            .filter(|s| written_since(s))
            .map(|s| s.path.clone())
            .collect();
        if written.iter().any(|p| here(p)) {
            return true;
        }
        let Some(systems) = &self.plan.save_systems else {
            return !written.is_empty();
        };
        if self.saves.as_ref().is_none_or(SavesNow::is_old) {
            let own = [SavePlace {
                root: self.plan.root.clone(),
                quarantine: self.plan.quarantine.clone(),
            }];
            let places = match &self.plan.save_places[..] {
                [] => &own[..],
                places => places,
            };
            self.saves = Some(SavesNow::list(&self.plan.profile_id, places, systems));
        }
        let Some(now) = &self.saves else {
            return !written.is_empty();
        };
        let mut of_the_keeper = BTreeSet::new();
        for (place, index) in &now.places {
            let found = index.found(&m.unit.files, m.unit.kind, &m.serials);
            let new = found.into_iter().map(|(path, _)| path).filter(|path| {
                // What this job set aside is in its folder.
                !path.starts_with(&place.quarantine)
                    && !m.saves_seen.iter().any(|s| s.path == *path)
                    && is_file(path)
            });
            written.extend(new);
            if keeper.unit.primary.starts_with(&place.root) {
                let found = index.found(&keeper.unit.files, keeper.unit.kind, &keeper.serials);
                of_the_keeper.extend(found.into_iter().map(|(path, _)| path));
            }
        }
        written
            .iter()
            .any(|p| here(p) || !of_the_keeper.contains(p))
    }

    /// Whether `m` and the copy that stays are two copies: in another
    /// location, by their metadata, by the identities of their volumes, or
    /// because what is made beside one does not show beside the other.
    fn apart(&mut self, m: &Member, keeper: &Member) -> Seen {
        let (a, b) = (&m.unit.primary, &keeper.unit.primary);
        // One location shows a game twice when a folder of it is a link.
        if same_by_metadata(a, b, false) || share_a_file(&m.unit.files, &keeper.unit.files) {
            return Seen::Same;
        }
        let elsewhere = !b.starts_with(&self.plan.root);
        if elsewhere && (self.seen_twice || hard_linked(a, b)) {
            return Seen::Same;
        }
        let (Some(here), Some(there)) = (a.parent(), b.parent()) else {
            return Seen::Unknown;
        };
        // Two names in one folder are two files.
        let name = |p: &Path| p.file_name().map(|n| name_key(&n.to_string_lossy()));
        if name(a) != name(b) {
            return Seen::Apart;
        }
        let folders = (here.to_path_buf(), there.to_path_buf());
        if let Some(seen) = self.one_folder.get(&folders) {
            return *seen;
        }
        // In one location too: a server may show a folder under two names.
        let unnamed = unnamed_volume(here) || unnamed_volume(there);
        let seen = if same_by_metadata(a, b, unnamed && elsewhere) {
            Seen::Same
        } else if unnamed {
            let name = format!(
                ".coverly-same-{}-{}.tmp",
                self.writer.job_id(),
                self.one_folder.len()
            );
            probe(a, b, &name)
        } else {
            // A volume with an identity of its own is told apart by it.
            Seen::Apart
        };
        self.one_folder.insert(folders, seen);
        seen
    }

    /// The copy that stays went away when `m` did:
    /// they were one file. Its disk leaving at that moment is not that.
    fn took_the_keeper(&mut self, keeper: &Member) -> bool {
        let at = &keeper.unit.primary;
        let gone = fs::symlink_metadata(at).is_err_and(|e| e.kind() == ErrorKind::NotFound)
            && at.parent().is_some_and(Path::is_dir);
        self.seen_twice |= gone;
        gone
    }

    fn run(mut self, works: &[Work], mut report: DedupeReport) -> DedupeReport {
        if !self.plan.trash {
            let mut fat32 = HashMap::new();
            for w in works {
                let g = &self.plan.groups[w.g];
                if let Some(limit) = dest_limit(self.plan, &g.system, &g.members[w.m], &mut fat32) {
                    self.limits.insert(w.item, limit);
                }
            }
        }
        let total = works.len();
        let batches = batches(self.plan, works, &may_be_sets(self.plan, works));
        let works: Vec<Work> = batches.iter().flat_map(|b| b.works.clone()).collect();
        let mut last: Option<Instant> = None;
        let mut stopped = false;
        let mut at = 0;
        for batch in &batches {
            if self.env.cancel.load(Ordering::SeqCst) {
                self.cancelled(&works[at..], &mut report);
                stopped = true;
                break;
            }
            if self
                .env
                .volume_lost
                .is_some_and(|f| f.load(Ordering::SeqCst))
            {
                pause_all(
                    self.plan,
                    &works[at..],
                    &mut report,
                    ItemErrorKind::VolumeGone,
                );
                stopped = true;
                break;
            }
            if self.disk_left() {
                pause_all(
                    self.plan,
                    &works[at..],
                    &mut report,
                    ItemErrorKind::VolumeGone,
                );
                stopped = true;
                break;
            }
            if last.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY) {
                last = Some(Instant::now());
                (self.env.progress)(at, total);
            }
            let stop = if batch.set {
                self.set(batch, &mut report)
            } else {
                self.group(&batch.works, &mut report)
            };
            if let Some((stop, from)) = stop {
                at += from;
                let Some(kind) = stop else {
                    self.cancelled(&works[at..], &mut report);
                    stopped = true;
                    break;
                };
                report.paused = Some(kind);
                report.resumable = works[at..].iter().map(|w| ids(self.plan, w)).collect();
                stopped = true;
                break;
            }
            at += batch.works.len();
        }
        for to in self.writer.take_renamed() {
            report.notes.push(DedupeApplyNote::OriginalRenamed { to });
        }
        self.flush_gamelists(&mut report);
        if !stopped {
            self.write_list(&report);
        }
        let job = self.writer.job_id().to_string();
        if stopped {
            (self.env.progress)(total - report.resumable.len(), total);
            if self.writer.has_entries() || self.resumed {
                report.job = Some(job);
            } else {
                // Nothing changed: no job to resume; applying again does
                // what is left.
                let _ = self.writer.discard();
                let _ = fs::remove_file(plan_path(self.env.data_dir, &job));
            }
            return report;
        }
        (self.env.progress)(total, total);
        report.job = if self.writer.has_entries() || self.resumed {
            Some(self.writer.finish().unwrap_or(job))
        } else {
            let _ = self.writer.discard();
            let _ = fs::remove_file(plan_path(self.env.data_dir, &job));
            None
        };
        report
    }

    /// `rest` was not looked at: the user stopped the job.
    fn cancelled(&self, rest: &[Work], report: &mut DedupeReport) {
        for w in rest {
            let (group, member) = ids(self.plan, w);
            report.outcomes.push(DedupeOutcome {
                group,
                member,
                status: DedupeItemStatus::Skipped {
                    reason: DedupeSkip::Cancelled,
                },
                files: Vec::new(),
            });
            report.resumable.push((group, member));
        }
    }

    /// The copy that stays, the copy `w` is of, and their system.
    fn copies(&self, w: &Work) -> (&'a Member, &'a Member, &'a str) {
        let g = &self.plan.groups[w.g];
        (&g.members[g.keeper], &g.members[w.m], &g.system)
    }

    /// The copies of a set, all or none. Nothing of it moves before each
    /// one was compared; what is found out after the first one left brings
    /// it back. The result is as in [`Run::group`].
    fn set(
        &mut self,
        batch: &Batch,
        report: &mut DedupeReport,
    ) -> Option<(Option<ItemErrorKind>, usize)> {
        let works = &batch.works;
        let started: Vec<bool> = works
            .iter()
            .map(|w| self.started(w, self.copies(w).1))
            .collect();
        let whole_left =
            (works.iter().zip(&started)).all(|(w, s)| *s && !still_here(self.copies(w).1));
        if !whole_left {
            let mut refused = batch.short.then_some((None, DedupeSkip::SetStays));
            // What takes no time first: reading the discs may take minutes.
            for quick in [true, false] {
                for (n, w) in works.iter().enumerate() {
                    if refused.is_some() {
                        break;
                    }
                    let step = self.why_not_in_a_set(w, started[n], quick);
                    match step {
                        None => {}
                        Some(Step::Cancelled) => return Some((None, 0)),
                        Some(Step::Pause(kind)) => return Some((Some(kind), 0)),
                        Some(Step::Done(DedupeItemStatus::Skipped { reason }, _)) => {
                            refused = Some((Some(n), reason));
                        }
                        Some(Step::Done(..)) => refused = Some((Some(n), DedupeSkip::NotInKeeper)),
                    }
                }
            }
            if let Some((n, reason)) = refused {
                self.set_stays(works, n, &skipped(reason), report);
                return None;
            }
        }
        let mut done: Vec<(DedupeItemStatus, Vec<PathBuf>)> = Vec::new();
        for (n, w) in works.iter().enumerate() {
            let (keeper, m, system) = self.copies(w);
            // The discs that are still to leave, and all that stay.
            let changed = (!whole_left).then(|| self.set_changed(works, n)).flatten();
            let step = match changed {
                Some((at, reason)) => {
                    if self.disk_left() {
                        Step::Pause(ItemErrorKind::VolumeGone)
                    } else {
                        self.set_stays(works, Some(at), &skipped(reason), report);
                        return None;
                    }
                }
                None => {
                    let step = self.move_away(&works[n..], m, keeper, system, started[n]);
                    self.only_copy(step, m, keeper)
                }
            };
            match step {
                Step::Done(
                    status @ (DedupeItemStatus::Quarantined { .. }
                    | DedupeItemStatus::Trashed { .. }),
                    files,
                ) => done.push((status, files)),
                step @ Step::Done(..) => {
                    let open = is_in_use(&step).then(|| self.who_is_open(works));
                    self.set_stays(works, open.flatten().or(Some(n)), &step, report);
                    return None;
                }
                Step::Cancelled => return Some((None, 0)),
                // The disk is there: the set waits whole.
                Step::Pause(kind) if kind != ItemErrorKind::VolumeGone => {
                    self.all_back(works);
                    return Some((Some(kind), 0));
                }
                Step::Pause(kind) => {
                    self.say(works, done, report);
                    return Some((Some(kind), n));
                }
            }
        }
        self.say(works, done, report);
        None
    }

    /// Why `w`, of a set, does not leave, if so; `quick` reads no copy.
    fn why_not_in_a_set(&mut self, w: &Work, started: bool, quick: bool) -> Option<Step> {
        let (keeper, m, system) = self.copies(w);
        let ok = check_unit(keeper) == Check::Same;
        if !ok && self.disk_left() {
            return Some(Step::Pause(ItemErrorKind::VolumeGone));
        }
        match (started, quick) {
            (false, true) => self.ready(w, m, keeper, ok),
            (false, false) => self.why_not(w, m, keeper, system, ok),
            (true, true) if !ok => Some(skipped(DedupeSkip::KeeperChanged)),
            (true, true) if changed_here(m) || (still_here(m) && self.played_since(m, keeper)) => {
                Some(skipped(DedupeSkip::ChangedSincePlan))
            }
            (true, true) => None,
            (true, false) => self.why_not_the_rest(w, m, keeper, system),
        }
    }

    /// The first of `works` that is not as it was when it was compared, by
    /// what the disk says: those before `from` left, so only their copies
    /// are looked at.
    fn set_changed(&mut self, works: &[Work], from: usize) -> Option<(usize, DedupeSkip)> {
        for (n, w) in works.iter().enumerate() {
            let (keeper, m, _) = self.copies(w);
            if check_unit(keeper) != Check::Same {
                return Some((n, DedupeSkip::KeeperChanged));
            }
            let here = if self.started(w, m) {
                changed_here(m)
            } else {
                check_unit(m) != Check::Same
            };
            if n >= from && (here || (still_here(m) && self.played_since(m, keeper))) {
                return Some((n, DedupeSkip::ChangedSincePlan));
            }
        }
        None
    }

    /// Puts back what left of `works`, in this run or before it.
    fn all_back(&mut self, works: &[Work]) {
        let (dir, job) = (self.env.data_dir, self.writer.job_id());
        if let (Ok(records), Ok(steps)) = (job_transfers(dir, job), job_archive_steps(dir, job)) {
            self.records = by_item(records, |r| r.item);
            self.steps = by_item(steps, |s| s.item);
        }
        for w in works.iter().rev() {
            self.bring_back(w, self.copies(w).1);
        }
    }

    /// The set does not leave, because of its `n`th copy (none when it is
    /// not all there), which ended as `step`: what left comes back.
    fn set_stays(
        &mut self,
        works: &[Work],
        n: Option<usize>,
        step: &Step,
        report: &mut DedupeReport,
    ) {
        self.all_back(works);
        let mut copies = Vec::new();
        if is_in_use(step) {
            copies.extend(works.iter().map(|w| self.drop_copies(w)));
        }
        for (i, w) in works.iter().enumerate() {
            let m = self.copies(w).1;
            let (group, member) = ids(self.plan, w);
            let ended = match step {
                Step::Done(DedupeItemStatus::Skipped { reason }, _) if n == Some(i) => {
                    left_halfway(m, reason.clone())
                }
                Step::Done(status, files) if n == Some(i) => Step::Done(
                    status.clone(),
                    files.iter().filter(|f| exists(f)).cloned().collect(),
                ),
                _ => left_halfway(m, DedupeSkip::SetStays),
            };
            let ended = match copies.get_mut(i) {
                Some(left) => with_copies(ended, m, std::mem::take(left)),
                None => ended,
            };
            if let Step::Done(status, files) = ended {
                report.outcomes.push(DedupeOutcome {
                    group,
                    member,
                    status,
                    files,
                });
            }
        }
    }

    /// The first of `works` left, as `done` says.
    fn say(
        &mut self,
        works: &[Work],
        done: Vec<(DedupeItemStatus, Vec<PathBuf>)>,
        report: &mut DedupeReport,
    ) {
        for (w, (status, files)) in works.iter().zip(done) {
            let (keeper, m, system) = self.copies(w);
            self.set_aside(system, keeper, m, report);
            let (group, member) = ids(self.plan, w);
            report.outcomes.push(DedupeOutcome {
                group,
                member,
                status,
                files,
            });
        }
    }

    /// Which of `works` has a file that a program has open.
    fn who_is_open(&self, works: &[Work]) -> Option<usize> {
        works.iter().position(|w| {
            let m = self.copies(w).1;
            let folder = m.unit.kind == UnitKind::Folder;
            self.in_use.iter().any(|open| {
                files_of(m).any(|f| f == open) || (folder && open.starts_with(&m.unit.primary))
            })
        })
    }

    /// Sets `m` aside, the first of `works`, or what an earlier run left of
    /// it. While a program has a file of `works` open none of it goes to
    /// another disk, and the caller brings back what had gone.
    fn move_away(
        &mut self,
        works: &[Work],
        m: &Member,
        keeper: &Member,
        system: &str,
        started: bool,
    ) -> Step {
        let files = works.iter().flat_map(|w| files_of(self.copies(w).1));
        self.writer.move_together(files.cloned().collect());
        let step = self.leave(&works[0], m, keeper, system, started);
        self.in_use = self.writer.take_in_use();
        if self.in_use.is_empty() || matches!(step, Step::Pause(_)) {
            return step;
        }
        skipped(DedupeSkip::InUse)
    }

    fn leave(
        &mut self,
        w: &Work,
        m: &Member,
        keeper: &Member,
        system: &str,
        started: bool,
    ) -> Step {
        // A folder game goes to the quarantine whole, one journaled rename
        // (spec D19): the Trash takes files only.
        if m.unit.kind == UnitKind::Folder {
            self.quarantine_folder(w, system, m)
        } else if self.plan.trash {
            self.trash_extra(w, m)
        } else if started {
            self.finish_started(w, system, m)
        } else {
            self.quarantine_extra(w, system, m, keeper)
        }
    }

    /// `step`, unless `m` was the copy that stays seen in two places.
    fn only_copy(&mut self, step: Step, m: &Member, keeper: &Member) -> Step {
        match step {
            Step::Done(
                DedupeItemStatus::Quarantined { .. } | DedupeItemStatus::Trashed { .. },
                files,
            ) if self.took_the_keeper(keeper) => Step::Done(
                DedupeItemStatus::Failed {
                    kind: ItemErrorKind::Io,
                    detail: format!(
                        "{} was the only copy, seen in two places; undo brings it back",
                        m.unit.primary.display()
                    ),
                },
                files,
            ),
            step => step,
        }
    }

    /// The extras of one group. `Some((kind, n))` stops the run at its
    /// `n`th extra: a pause, or no kind when it was cancelled.
    fn group(
        &mut self,
        batch: &[Work],
        report: &mut DedupeReport,
    ) -> Option<(Option<ItemErrorKind>, usize)> {
        let plan = self.plan;
        let g = &plan.groups[batch[0].g];
        let keeper = &g.members[g.keeper];
        for (n, w) in batch.iter().enumerate() {
            let m = &g.members[w.m];
            // Looked at before every copy, also one that an earlier run
            // began: it may be on a disk that leaves halfway, or have gone
            // while the job waited.
            let ok = check_unit(keeper) == Check::Same;
            if !ok && self.disk_left() {
                return Some((Some(ItemErrorKind::VolumeGone), n));
            }
            let started = self.started(w, m);
            let step = if started && !ok && still_here(m) {
                left_halfway(m, DedupeSkip::KeeperChanged)
            } else if started && changed_here(m) {
                left_halfway(m, DedupeSkip::ChangedSincePlan)
            } else if started && still_here(m) && self.played_since(m, keeper) {
                self.bring_back(w, m);
                left_halfway(m, DedupeSkip::ChangedSincePlan)
            } else {
                let why = if !started {
                    self.why_not(w, m, keeper, &g.system, ok)
                } else if m.unit.files.iter().any(|f| exists(f)) {
                    match self.why_not_the_rest(w, m, keeper, &g.system) {
                        Some(Step::Done(..)) => Some(left_halfway(m, DedupeSkip::NotInKeeper)),
                        why => why,
                    }
                } else {
                    None
                };
                why.unwrap_or_else(|| self.move_away(&[*w], m, keeper, &g.system, started))
            };
            let step = if is_in_use(&step) {
                self.all_back(&[*w]);
                let copies = self.drop_copies(w);
                with_copies(left_halfway(m, DedupeSkip::InUse), m, copies)
            } else {
                self.only_copy(step, m, keeper)
            };
            match step {
                Step::Pause(kind) => return Some((Some(kind), n)),
                Step::Cancelled => return Some((None, n)),
                Step::Done(status, files) => {
                    if matches!(
                        status,
                        DedupeItemStatus::Quarantined { .. } | DedupeItemStatus::Trashed { .. }
                    ) {
                        self.set_aside(&g.system, keeper, m, report);
                    }
                    report.outcomes.push(DedupeOutcome {
                        group: g.id,
                        member: m.id,
                        status,
                        files,
                    });
                }
            }
        }
        None
    }

    /// Why nothing of `m` moves, if so: it is not ready, it is the copy that
    /// stays under another name, or something of it is not in that copy.
    fn why_not(
        &mut self,
        w: &Work,
        m: &Member,
        keeper: &Member,
        system: &str,
        keeper_ok: bool,
    ) -> Option<Step> {
        if let Some(step) = self.ready(w, m, keeper, keeper_ok) {
            return Some(step);
        }
        match self.apart(m, keeper) {
            Seen::Same => return Some(skipped(DedupeSkip::SameFile)),
            Seen::Unknown => return Some(skipped(DedupeSkip::MayBeSameFile)),
            Seen::Apart => {}
        }
        match self.proof(&m.unit, m, keeper, system) {
            Proof::Held => self.why_not_now(m, keeper),
            Proof::Stopped => Some(Step::Cancelled),
            Proof::NotHeld if self.disk_left() => Some(Step::Pause(ItemErrorKind::VolumeGone)),
            Proof::NotHeld => Some(skipped(DedupeSkip::NotInKeeper)),
        }
    }

    /// Why `m` stays although it could leave a moment ago: reading two discs
    /// takes minutes.
    fn why_not_now(&mut self, m: &Member, keeper: &Member) -> Option<Step> {
        let why = if check_unit(keeper) != Check::Same {
            DedupeSkip::KeeperChanged
        } else if check_unit(m) != Check::Same || self.played_since(m, keeper) {
            DedupeSkip::ChangedSincePlan
        } else {
            return None;
        };
        if self.disk_left() {
            return Some(Step::Pause(ItemErrorKind::VolumeGone));
        }
        Some(skipped(why))
    }

    /// Whether the copy that stays has all of `unit`, which is `m` or where
    /// its files are now.
    fn proof(&self, unit: &UnitRef, m: &Member, keeper: &Member, system: &str) -> Proof {
        let outside = self.plan.tools_outside.as_deref();
        let avoid: Vec<&Path> = outside
            .iter()
            .copied()
            .flatten()
            .map(PathBuf::as_path)
            .collect();
        let tools = Tools {
            on: outside.is_some(),
            avoid: &avoid,
        };
        let proof = proves(
            &keeper.unit,
            unit,
            system,
            m.relation,
            &keeper.sums,
            tools,
            self.env.cancel,
        );
        if proof != Proof::Held {
            return proof;
        }
        let here: Vec<_> = m
            .travels
            .iter()
            .filter(|t| is_file(&t.from))
            .cloned()
            .collect();
        match sides(&keeper.unit.files, &m.unit.files, &here) {
            Some(pairs) => same_files(&pairs, self.env.cancel),
            None => Proof::NotHeld,
        }
    }

    /// Why `m`, which an earlier run began to set aside, does not go on: the
    /// copy that stays was read then, and may have gone bad with its size
    /// and its time as they were.
    fn why_not_the_rest(
        &self,
        w: &Work,
        m: &Member,
        keeper: &Member,
        system: &str,
    ) -> Option<Step> {
        let now = |from: &PathBuf| {
            if exists(from) {
                return Some(from.clone());
            }
            let moved = record_of(self.records_of(w.item), w.item, from);
            moved
                .map(|r| r.target.clone())
                .or_else(|| self.in_the_trash(w.item, from))
        };
        let files: Option<Vec<PathBuf>> = m.unit.files.iter().map(now).collect();
        let proof = match files {
            Some(files) => {
                let primary = files[0].clone();
                let unit = UnitRef {
                    primary,
                    files,
                    ..m.unit.clone()
                };
                self.proof(&unit, m, keeper, system)
            }
            // The Trash was emptied: there is nothing to bring back.
            None if !m.unit.files.iter().any(|f| exists(f)) => Proof::Held,
            None => Proof::NotHeld,
        };
        match proof {
            Proof::Held => None,
            Proof::Stopped => Some(Step::Cancelled),
            Proof::NotHeld if self.disk_left() => Some(Step::Pause(ItemErrorKind::VolumeGone)),
            Proof::NotHeld => Some(skipped(DedupeSkip::NotInKeeper)),
        }
    }

    /// Why `m` cannot be set aside now, if it cannot.
    fn ready(&mut self, w: &Work, m: &Member, keeper: &Member, keeper_ok: bool) -> Option<Step> {
        if !keeper_ok {
            return Some(skipped(DedupeSkip::KeeperChanged));
        }
        if let Some(why) = self.limits.get(&w.item) {
            return Some(skipped(DedupeSkip::DestinationLimit { why: *why }));
        }
        let folder = m.unit.kind == UnitKind::Folder;
        if self.plan.trash && !folder && !self.trash_available(&m.unit.primary) {
            return Some(skipped(DedupeSkip::TrashUnavailable));
        }
        match check_unit(m) {
            Check::Same if self.saves_changed(m, keeper) => {
                Some(skipped(DedupeSkip::ChangedSincePlan))
            }
            Check::Same => None,
            Check::Changed => Some(skipped(DedupeSkip::ChangedSincePlan)),
            Check::Missing if self.disk_left() => Some(Step::Pause(ItemErrorKind::VolumeGone)),
            Check::Missing => Some(skipped(DedupeSkip::SourceMissing)),
        }
    }

    /// An earlier run of this job already moved or trashed some of `m`'s
    /// files (resume only). A try that left every file where it was is no
    /// start: that copy is looked at like any other.
    fn started(&self, w: &Work, m: &Member) -> bool {
        if !self.resumed {
            return false;
        }
        if self.plan.trash && m.unit.kind != UnitKind::Folder {
            return self.steps.contains_key(&w.item)
                && m.unit
                    .files
                    .iter()
                    .any(|f| fs::symlink_metadata(f).is_err());
        }
        let files = m.unit.files.iter().chain(m.travels.iter().map(|t| &t.from));
        files
            .into_iter()
            .any(|f| record_of(self.records_of(w.item), w.item, f).is_some())
    }

    /// The journal's transfers of `item` before this run.
    fn records_of(&self, item: usize) -> &[TransferRecord] {
        self.records.get(&item).map_or(&[], Vec::as_slice)
    }

    fn trash_available(&mut self, path: &Path) -> bool {
        if let Some((_, ok)) = self.trash_ok.iter().find(|(p, _)| same_volume(p, path)) {
            return *ok;
        }
        let ok = self.env.trash.available(path);
        self.trash_ok.push((path.to_path_buf(), ok));
        ok
    }

    /// The library or the quarantine is gone, or its disk is.
    fn disk_left(&self) -> bool {
        !self.plan.root.is_dir() || !self.layout.root.is_dir() || self.writer.still_there().is_err()
    }

    /// A pause for errors that stop the whole run (full, read-only or
    /// vanished volume), else the extra fails and the run goes on.
    fn on_error(&self, e: &WriteError) -> Step {
        if self.disk_left() || is_disk_gone(e) {
            return Step::Pause(ItemErrorKind::VolumeGone);
        }
        match e {
            WriteError::DiskFull => Step::Pause(ItemErrorKind::DiskFull),
            WriteError::Denied(_) => Step::Pause(ItemErrorKind::WriteDenied),
            _ => Step::Done(
                DedupeItemStatus::Failed {
                    kind: ItemErrorKind::from(e),
                    detail: e.to_string(),
                },
                Vec::new(),
            ),
        }
    }

    /// The first free name for `want` in its folder by the index: itself,
    /// then `" (2)"`, `" (3)"`, … (hard rule 6).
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

    /// Moves `from` to `to` (already free by the index) for `item`; the
    /// landing place is claimed and the content row follows.
    fn move_one(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        item: usize,
    ) -> Result<MoveOutcome, WriteError> {
        let adopted = match self.copy_made_before(from, item) {
            Some(at) if collision == Collision::Rename => {
                let skip = Collision::Skip;
                let outcome = (self.writer).move_file_indexed(from, &at, skip, Some(item))?;
                (!matches!(outcome, MoveOutcome::SkippedExists { .. })).then_some(outcome)
            }
            _ => None,
        };
        let outcome = match adopted {
            Some(outcome) => outcome,
            None => (self.writer).move_file_indexed(from, to, collision, Some(item))?,
        };
        if let MoveOutcome::Moved { to, .. } | MoveOutcome::CopiedNotRemoved { to, .. } = &outcome {
            if let Some((dir, name)) = split(to) {
                self.index.claim(dir, name);
            }
            self.follow_content(from, to);
        }
        Ok(outcome)
    }

    /// The copy of `from` an earlier run of the job made before it stopped:
    /// its original goes, instead of being copied again under another name.
    fn copy_made_before(&self, from: &Path, item: usize) -> Option<PathBuf> {
        let mut copies = self.records_of(item).iter().rev();
        let copy = copies.find(|r| {
            r.from == from
                && r.finished
                && is_file(&r.target)
                && self.writer.has_prior_copy(from, &r.target)
        })?;
        Some(copy.target.clone())
    }

    /// The content row of a moved file follows it (spec §7.1, step 8).
    /// Best effort: a row left behind is only a cache miss.
    fn follow_content(&self, from: &Path, to: &Path) {
        let (Some(src), Some(dst)) = &self.volumes else {
            return;
        };
        if src == dst {
            let _ = self.env.cache.rekey_content(src, from, to);
            return;
        }
        let Ok(meta) = fs::metadata(to) else {
            return;
        };
        if let Ok(Some(row)) = self
            .env
            .cache
            .content_row(src, from, meta.len(), mtime_ns(&meta))
        {
            let _ = self.env.cache.put_content_row(&ContentRow {
                volume_uuid: dst.clone(),
                path: to.to_path_buf(),
                ..row
            });
        }
    }

    /// Sets `m` aside in the quarantine: the unit's files (a set all or
    /// nothing), then its travelling companions and art.
    fn quarantine_extra(&mut self, w: &Work, system: &str, m: &Member, keeper: &Member) -> Step {
        let files = &m.unit.files;
        let dests: Vec<PathBuf> = files
            .iter()
            .map(|f| quarantine_path(self.plan, system, f))
            .collect();
        let mut landed: Vec<PathBuf> = Vec::new();
        let mut not_removed = false;
        if files.len() == 1 {
            let to = self.free_name(&dests[0]);
            match self.move_one(&files[0], &to, Collision::Rename, w.item) {
                Ok(MoveOutcome::Moved { to, .. }) => landed.push(to),
                Ok(MoveOutcome::CopiedNotRemoved { to, .. }) => {
                    not_removed = true;
                    landed.push(to);
                }
                Ok(_) => return skipped(DedupeSkip::Taken),
                Err(e) => return self.on_error(&e),
            }
        } else {
            for (from, d) in files.iter().zip(&dests) {
                // The copy an earlier run made right before it stopped: the
                // move compares both again before the original goes.
                if self.writer.has_prior_copy(from, d) && is_file(d) {
                    continue;
                }
                let Some((dir, name)) = split(d) else {
                    return skipped(DedupeSkip::DestinationLimit {
                        why: DestLimit::BadName,
                    });
                };
                if let Some(existing) = self.index.existing(dir, name) {
                    let exact = existing.file_name().and_then(|n| n.to_str()) == Some(name);
                    return skipped(if exact {
                        DedupeSkip::Taken
                    } else {
                        DedupeSkip::DestinationLimit {
                            why: DestLimit::CaseCollision,
                        }
                    });
                }
                if self.index.claimed(dir, name) {
                    return skipped(DedupeSkip::Taken);
                }
            }
            let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
            for (from, to) in files.iter().zip(&dests) {
                match self.move_one(from, to, Collision::Skip, w.item) {
                    Ok(MoveOutcome::Moved { to, .. }) => done.push((from.clone(), to)),
                    Ok(MoveOutcome::CopiedNotRemoved { to, .. }) => {
                        not_removed = true;
                        done.push((from.clone(), to));
                    }
                    Ok(_) => {
                        let left = self.roll_back(w.item, &done);
                        if left.is_empty() {
                            return skipped(DedupeSkip::Taken);
                        }
                        return split_set(left, "its name is taken in the quarantine");
                    }
                    Err(e) => {
                        let left = self.roll_back(w.item, &done);
                        return match self.on_error(&e) {
                            Step::Done(DedupeItemStatus::Failed { detail, .. }, _)
                                if !left.is_empty() =>
                            {
                                split_set(left, &detail)
                            }
                            step => step,
                        };
                    }
                }
            }
            landed.extend(done.into_iter().map(|(_, to)| to));
        }
        let primary = landed[0].clone();
        // Before its saves and art follow: the only copy goes back.
        if self.took_the_keeper(keeper) {
            let done: Vec<_> = files.iter().cloned().zip(landed.clone()).collect();
            if self.roll_back(w.item, &done).is_empty() {
                return skipped(DedupeSkip::SameFile);
            }
            return Step::Done(DedupeItemStatus::Quarantined { to: primary }, landed);
        }
        if let Some(pause) = self.move_travels(w, system, m, &mut landed) {
            return pause;
        }
        if not_removed {
            return original_stays(landed);
        }
        Step::Done(DedupeItemStatus::Quarantined { to: primary }, landed)
    }

    /// Sets the folder game `m` aside in the quarantine under a free name:
    /// one no-clobber rename on the volume (across volumes a verified copy
    /// of the tree), journaled so undo puts it back. A move an earlier run
    /// of the job finished is only counted.
    fn quarantine_folder(&mut self, w: &Work, system: &str, m: &Member) -> Step {
        let from = &m.unit.primary;
        if let Some(r) = record_of(self.records_of(w.item), w.item, from) {
            let to = r.target.clone();
            return Step::Done(DedupeItemStatus::Quarantined { to: to.clone() }, vec![to]);
        }
        if !fs::symlink_metadata(from).is_ok_and(|meta| meta.is_dir()) {
            return skipped(DedupeSkip::SourceMissing);
        }
        // Not `free_name`: `move_dir` finds one by itself, and knows the
        // folder an earlier run began to copy this one to.
        let to = quarantine_path(self.plan, system, from);
        let outcome = self
            .writer
            .move_dir(from, &to, Collision::Rename, Some(w.item), &mut |_| {});
        let (to, removed) = match outcome {
            Ok(DirOutcome::Moved { to, .. } | DirOutcome::Copied { to, .. }) => (to, true),
            Ok(DirOutcome::CopiedNotRemoved { to, .. }) => (to, false),
            Ok(DirOutcome::SkippedExists { .. }) => return skipped(DedupeSkip::Taken),
            Err(e) => return self.on_error(&e),
        };
        if let Some((dir, name)) = split(&to) {
            self.index.claim(dir, name);
        }
        let mut landed = vec![to.clone()];
        if let Some(pause) = self.move_travels(w, system, m, &mut landed) {
            return pause;
        }
        if !removed {
            return original_stays(landed);
        }
        Step::Done(DedupeItemStatus::Quarantined { to }, landed)
    }

    /// Puts the files of a set already moved back home, newest first,
    /// renamed or (across volumes) copied back and verified; their content
    /// rows go back with them. Returns the files that stayed in the
    /// quarantine: the journal keeps them, so undo brings them back.
    fn roll_back(&mut self, item: usize, done: &[(PathBuf, PathBuf)]) -> Vec<PathBuf> {
        let mut left = Vec::new();
        for (from, to) in done.iter().rev() {
            match self.writer.move_back(to, from, Some(item)) {
                Ok(()) => self.follow_content(to, from),
                Err(_) => left.push(to.clone()),
            }
        }
        left.reverse();
        left
    }

    /// The files of `w` that the journal says are in the quarantine, by the
    /// last line of each.
    fn copies_of(&self, w: &Work) -> Vec<TransferRecord> {
        let mut last = BTreeMap::new();
        for r in self.records_of(w.item) {
            if r.finished && r.extracted.is_none() {
                last.insert(&r.target, r);
            }
        }
        let there = last.into_values().filter(|r| is_file(&r.target));
        there.cloned().collect()
    }

    /// Deletes the copies of `w` whose originals never went, and the folders
    /// that are empty then: a next try finds its names free. Returns the
    /// ones that are still there, with their originals.
    fn drop_copies(&mut self, w: &Work) -> Vec<(PathBuf, PathBuf)> {
        let mut left = Vec::new();
        for r in self.copies_of(w) {
            // Something else may be by now where an original was that went.
            let gone = r.fp.filter(|_| r.copied).is_some_and(|fp| {
                let done = self.writer.drop_own_copy(&r.target, &r.from, &fp, r.item);
                done.is_ok()
            });
            if !gone {
                left.push((r.from, r.target));
            }
        }
        for r in self.records_of(w.item) {
            let above = r.target.ancestors().skip(1);
            let inside = |dir: &&Path| {
                dir.starts_with(&self.plan.quarantine) && *dir != self.plan.quarantine
            };
            for dir in above.take_while(inside) {
                if crate::write::remove_dir(dir).is_err() && exists(dir) {
                    break;
                }
            }
        }
        left
    }

    /// Puts all that left of `m` back at its place, wherever the journal
    /// says it is. What can't go back stays where it is, and in the journal.
    fn bring_back(&mut self, w: &Work, m: &Member) {
        if m.unit.kind == UnitKind::Folder {
            // One that went to another disk did so file by file.
            for r in self.copies_of(w) {
                if r.from.starts_with(&m.unit.primary) && !exists(&r.from) {
                    self.roll_back(w.item, &[(r.from, r.target)]);
                }
            }
        }
        let travels = m.travels.iter().map(|t| &t.from);
        for from in m.unit.files.iter().chain(travels) {
            if fs::symlink_metadata(from).is_ok() {
                continue;
            }
            if let Some(r) = record_of(self.records_of(w.item), w.item, from) {
                let to = r.target.clone();
                self.roll_back(w.item, &[(from.clone(), to)]);
            } else if let Some(at) = self.in_the_trash(w.item, from) {
                let _ = self.writer.back_from_trash(&at, from, Some(w.item));
            }
        }
    }

    /// Where in the Trash the job put `from`, when it is still there.
    fn in_the_trash(&self, item: usize, from: &Path) -> Option<PathBuf> {
        in_the_trash(self.steps.get(&item)?.iter(), from, self.env.trash)
    }

    /// Travelling companions and art follow into the same relative places,
    /// each under a free name. One that cannot move stays where it is and
    /// never fails the extra; `Some` is a pause (the volume itself).
    fn move_travels(
        &mut self,
        w: &Work,
        system: &str,
        m: &Member,
        landed: &mut Vec<PathBuf>,
    ) -> Option<Step> {
        for t in &m.travels {
            if let Some(r) = record_of(self.records_of(w.item), w.item, &t.from) {
                landed.push(r.target.clone());
                continue;
            }
            if !is_file(&t.from) {
                continue;
            }
            let to = self.free_name(&quarantine_path(self.plan, system, &t.from));
            match self.move_one(&t.from, &to, Collision::Rename, w.item) {
                Ok(MoveOutcome::Moved { to, .. } | MoveOutcome::CopiedNotRemoved { to, .. }) => {
                    landed.push(to)
                }
                Ok(_) => {}
                Err(e) => {
                    if let Step::Pause(kind) = self.on_error(&e) {
                        return Some(Step::Pause(kind));
                    }
                }
            }
        }
        None
    }

    /// Finishes an extra an earlier run of the job started: what the
    /// journal shows moved is counted, what is still at its place follows.
    fn finish_started(&mut self, w: &Work, system: &str, m: &Member) -> Step {
        let mut landed = Vec::new();
        let mut not_removed = false;
        for from in &m.unit.files {
            if let Some(r) = record_of(self.records_of(w.item), w.item, from) {
                landed.push(r.target.clone());
                continue;
            }
            if !is_file(from) {
                continue;
            }
            let to = quarantine_path(self.plan, system, from);
            match self.move_one(from, &to, Collision::Skip, w.item) {
                Ok(MoveOutcome::Moved { to, .. }) => landed.push(to),
                Ok(MoveOutcome::CopiedNotRemoved { to, .. }) => {
                    not_removed = true;
                    landed.push(to);
                }
                Ok(_) => {
                    let detail = format!(
                        "{} of the set stayed: its name is taken in the quarantine",
                        from.display()
                    );
                    let kind = ItemErrorKind::Io;
                    return Step::Done(DedupeItemStatus::Failed { kind, detail }, landed);
                }
                Err(e) => return self.on_error(&e),
            }
        }
        if let Some(pause) = self.move_travels(w, system, m, &mut landed) {
            return pause;
        }
        if not_removed {
            return original_stays(landed);
        }
        match landed.first() {
            Some(primary) => Step::Done(
                DedupeItemStatus::Quarantined {
                    to: primary.clone(),
                },
                landed,
            ),
            None => skipped(DedupeSkip::SourceMissing),
        }
    }

    /// Sends `m`'s files, then its travelling companions and art, to the
    /// Trash, each journaled on its own (spec §7.2). Files already gone
    /// (a resumed run) are skipped without a journal line.
    fn trash_extra(&mut self, w: &Work, m: &Member) -> Step {
        let units = m.unit.files.len();
        let mut location = self.trashed_at(w.item, &m.unit.primary);
        let mut landed = Vec::new();
        let travels = m.travels.iter().map(|t| &t.from);
        for (k, f) in m.unit.files.iter().chain(travels).enumerate() {
            if k >= units && !is_file(f) {
                continue;
            }
            match trash_file(&mut self.writer, self.env.trash, f, Some(w.item)) {
                Ok(TrashStep::Trashed { location: at }) => {
                    if k == 0 {
                        location.clone_from(&at);
                    }
                    landed.push(at.unwrap_or_else(|| f.clone()));
                }
                Ok(TrashStep::Gone) => {
                    if let Some(at) = self.trashed_at(w.item, f) {
                        landed.push(at);
                    }
                }
                Ok(TrashStep::Kept { why }) if k == 0 => {
                    return match why {
                        TrashKept::Unavailable => skipped(DedupeSkip::TrashUnavailable),
                        TrashKept::Refused => Step::Done(
                            DedupeItemStatus::Failed {
                                kind: ItemErrorKind::Io,
                                detail: format!("the Trash refused {}", f.display()),
                            },
                            Vec::new(),
                        ),
                    };
                }
                Ok(TrashStep::Kept { .. }) if k < units => {
                    let detail = format!(
                        "{} of the set stayed: the Trash refused it; undo brings the rest back",
                        f.display()
                    );
                    let kind = ItemErrorKind::Io;
                    return Step::Done(DedupeItemStatus::Failed { kind, detail }, landed);
                }
                Ok(TrashStep::Kept { .. }) => {}
                Err(e) => return self.on_error(&e),
            }
        }
        if landed.is_empty() {
            return skipped(DedupeSkip::SourceMissing);
        }
        Step::Done(DedupeItemStatus::Trashed { location }, landed)
    }

    /// Where an earlier run of the job put `from` in the Trash.
    fn trashed_at(&self, item: usize, from: &Path) -> Option<PathBuf> {
        let steps = self.steps.get(&item).map_or(&[][..], Vec::as_slice);
        steps.iter().rev().find_map(|s| match &s.step {
            ArchiveStep::Trashed { trash } if s.item == Some(item) && s.from == from => {
                trash.clone()
            }
            _ => None,
        })
    }

    /// What setting `m` aside means for the report and the game list.
    fn set_aside(&mut self, system: &str, keeper: &Member, m: &Member, report: &mut DedupeReport) {
        report.bytes_out += m.size;
        if !m.art_leaves.is_empty() && self.art_seen.insert(keeper.unit.primary.clone()) {
            report.art_left.push(keeper.unit.primary.clone());
            report.notes.push(DedupeApplyNote::ArtLeaves {
                keeper: keeper.unit.primary.clone(),
            });
        }
        if let Some(entry) = &m.gamelist {
            if entry.gamelist.starts_with(&self.layout.root) && self.layout.source_root.is_none() {
                self.gamelists
                    .entry(entry.gamelist.clone())
                    .or_default()
                    .push(entry.path.clone());
            } else {
                if self.gamelists_noted.insert(system.to_string()) {
                    note_gamelist(report, system);
                }
            }
        }
    }

    /// Removes the entries of the extras set aside from each game list, one
    /// backed-up write per list (undo restores it byte for byte).
    fn flush_gamelists(&mut self, report: &mut DedupeReport) {
        let lists = std::mem::take(&mut self.gamelists);
        for (path, roms) in lists {
            if remove_from(&mut self.writer, &path, &roms).is_err() {
                let system = self
                    .plan
                    .groups
                    .iter()
                    .flat_map(|g| g.members.iter().map(move |m| (g, m)))
                    .find(|(_, m)| m.gamelist.as_ref().is_some_and(|e| e.gamelist == path))
                    .map(|(g, _)| g.system.clone())
                    .unwrap_or_default();
                note_gamelist(report, &system);
            }
        }
    }

    /// `<quarantine>/<job>.txt`, for people who look at the folder without
    /// Coverly (spec §7.1): one line per extra set aside,
    /// `<kept> <- <set aside> (<relation>, <keep reason>)`. Quarantine
    /// action only; best effort.
    fn write_list(&mut self, report: &DedupeReport) {
        if self.plan.trash {
            return;
        }
        let mut text = String::new();
        for o in &report.outcomes {
            if !matches!(o.status, DedupeItemStatus::Quarantined { .. }) {
                continue;
            }
            let Some(g) = self.plan.groups.iter().find(|g| g.id == o.group) else {
                continue;
            };
            let (Some(keeper), Some(m)) = (g.members.get(g.keeper), g.members.get(o.member)) else {
                continue;
            };
            let kebab = |v: serde_json::Value| match v {
                serde_json::Value::String(s) => s,
                serde_json::Value::Object(map) => map
                    .get("kind")
                    .and_then(|k| k.as_str())
                    .unwrap_or_default()
                    .to_string(),
                _ => String::new(),
            };
            let relation = serde_json::to_value(m.relation).map_or_else(|_| String::new(), kebab);
            let reason = serde_json::to_value(&g.reason).map_or_else(|_| String::new(), kebab);
            text.push_str(&format!(
                "{} <- {} ({relation}, {reason})\n",
                self.rel(&keeper.unit.primary),
                self.rel(&m.unit.primary)
            ));
        }
        if text.is_empty() {
            return;
        }
        let q = self.plan.quarantine.clone();
        if self.writer.ensure_dir(&q).is_err() {
            return;
        }
        let target = q.join(format!("{}.txt", self.writer.job_id()));
        if !is_file(&target) {
            let _ = self.writer.create_new_file(&target, text.as_bytes(), None);
        }
    }

    /// `path` relative to the folder of system folders, `/`-separated.
    fn rel(&self, path: &Path) -> String {
        let rel = path
            .strip_prefix(&self.plan.roms_dir)
            .or_else(|_| path.strip_prefix(&self.plan.root))
            .unwrap_or(path);
        rel_slash(rel).trim_start_matches("./").to_string()
    }
}

/// A set that could not move whole and whose files `left` could not go
/// back either: it is reported failed with where those files are.
fn split_set(left: Vec<PathBuf>, why: &str) -> Step {
    let detail = format!(
        "the set could not be set aside ({why}) and {} of its files stayed in the quarantine; undo brings them back",
        left.len()
    );
    Step::Done(
        DedupeItemStatus::Failed {
            kind: ItemErrorKind::Io,
            detail,
        },
        left,
    )
}

fn note_gamelist(report: &mut DedupeReport, system: &str) {
    let note = DedupeApplyNote::GamelistNotUpdated {
        system: system.to_string(),
    };
    if !report.notes.contains(&note) {
        report.notes.push(note);
    }
}

/// What sending one file to the Trash did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrashStep {
    /// In the Trash, at `location` when the OS said where.
    Trashed { location: Option<PathBuf> },
    /// Still where it was.
    Kept { why: TrashKept },
    /// Nothing was there any more.
    Gone,
}

/// Why a file stayed where it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrashKept {
    /// Its volume has no Trash.
    Unavailable,
    /// The Trash refused it.
    Refused,
}

/// Sends the file `path` (inside the job's source root) to `trash`,
/// journaled for plan item `item`: `archive_trash_intent` before the
/// call (so undo can look the file up by name and fingerprint even if the
/// run dies during it), then `archive_trashed` with the location the OS
/// gave. A volume without a Trash or a refusal journals `archive_kept`
/// and leaves the file in place; a file no longer there is
/// [`TrashStep::Gone`]. A Trash I/O error and a failed journal append are
/// returned with the intent left unresolved: the journal is then kept and
/// undo looks the file up at its place and in the Trash.
#[doc(hidden)]
pub fn trash_file(
    w: &mut Writer,
    trash: &dyn TrashBackend,
    path: &Path,
    item: Option<usize>,
) -> Result<TrashStep, WriteError> {
    match w.archive_trash_intent(path, item) {
        Ok(_) => {}
        Err(WriteError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(TrashStep::Gone)
        }
        Err(e) => return Err(e),
    }
    let why = match trash.trash(path) {
        Ok(location) => {
            w.archive_trashed(path, location.as_deref(), item)?;
            return Ok(TrashStep::Trashed { location });
        }
        Err(TrashError::Missing(_)) => {
            // Gone between the intent and the call: nothing left to undo.
            w.archive_kept(path, item)?;
            return Ok(TrashStep::Gone);
        }
        Err(TrashError::Unavailable(_)) => TrashKept::Unavailable,
        Err(TrashError::Refused { .. }) => TrashKept::Refused,
        // Where the file is now is not known: the intent stays the last
        // line, so undo checks its place and the Trash.
        Err(TrashError::Io(e)) => return Err(WriteError::Io(e)),
    };
    w.archive_kept(path, item)?;
    Ok(TrashStep::Kept { why })
}
