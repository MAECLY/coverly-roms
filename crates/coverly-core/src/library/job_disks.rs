//! The disks of a job, kept in its journal and asked again before it is
//! undone or resumed (storage spec S20): what it says to do is only right
//! on the disk it was done on.
//!
//! A volume with an identity of its own is known by it. One without (a
//! memory card formatted by a console, a network share) answers to
//! whatever is mounted at its path, and the numbers its file system gives
//! are no help: FAT counts them again on every card, so the first folder
//! of all of them has the same one. Such a volume is known by what was in
//! it: some of its files, written down when the job began, and what the
//! job itself left there.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::import::{ImportCounts, ImportMode, ImportStatus};
use super::moves::check_place;
use super::{LibraryDb, LibraryDbError};
use crate::dedupe::{keepers_elsewhere, DedupePlan};
use crate::organize::OrganizePlan;
use crate::time::rfc3339_utc;
use crate::volumes::{existing_ancestor, VolumeResolver};
use crate::write::{
    crc_of, file_number, mtime_ns, same_mtime, DiskId, Fingerprint, JobDisks, JobKind, JobSummary,
    SeenFile,
};

/// How many files of a volume without an identity a journal keeps.
const SAMPLE: usize = 64;
/// How many names are read to choose them.
const LOOK_AT: usize = 6_000;
/// Fewer files than these say nothing on their own: two cards may well
/// have one game in common.
const ENOUGH: usize = 3;
/// How many of the files looked for have to be there.
const SAME_DISK_PERCENT: usize = 80;
/// What is read at most to compare what a job left with what is there,
/// when the rest already says that it is the disk.
const READ_AT_MOST: u64 = 64 << 20;

/// The disk of `path` as a journal keeps it; `first` are files to look
/// for before any other. A folder still to be made is on the disk of the
/// one that will hold it.
fn disk_of(r: &dyn VolumeResolver, path: &Path, first: &[PathBuf]) -> Option<DiskId> {
    let v = r.identity(existing_ancestor(path)?)?;
    let files = if v.weak {
        sample(path, first)
    } else {
        Vec::new()
    };
    Some(DiskId {
        id: v.id,
        weak: v.weak,
        folder: folder_number(path),
        serial: r.serial(existing_ancestor(path)?),
        born: v.weak.then(|| born(path)).flatten(),
        files,
    })
}

fn folder_number(path: &Path) -> Option<u64> {
    file_number(&fs::canonicalize(path).ok()?)
}

/// When the folder `path` was made (nanoseconds); `None` where the volume
/// does not say: the root of a FAT card has no date, which reads as 1970
/// or 1980.
fn born(path: &Path) -> Option<i64> {
    const NO_DATE: u64 = 10 * 366 * 86_400;
    let made = fs::metadata(path).ok()?.created().ok()?;
    (made.duration_since(UNIX_EPOCH).ok()?.as_secs() > NO_DATE).then(|| mtime_ns(made))
}

/// Some files of `root`, from all over it: those of `first`, then others
/// evenly among the ones found.
fn sample(root: &Path, first: &[PathBuf]) -> Vec<SeenFile> {
    let stat = |path: &Path| {
        let meta = fs::symlink_metadata(path).ok().filter(|m| m.is_file())?;
        let rel = path.strip_prefix(root).ok()?;
        Some(SeenFile {
            path: rel
                .iter()
                .map(|c| c.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/"),
            size: meta.len(),
            mtime_ns: meta.modified().map_or(0, mtime_ns),
        })
    };
    let spread = |files: &[PathBuf], most: usize| -> Vec<SeenFile> {
        let step = files.len().div_ceil(most.max(1)).max(1);
        files.iter().step_by(step).filter_map(|p| stat(p)).collect()
    };
    let mut out = spread(first, SAMPLE / 2);
    for file in spread(&files_around(root), SAMPLE - out.len()) {
        if !out.contains(&file) {
            out.push(file);
        }
    }
    out
}

/// Files below `root`, one folder of each branch at a time so that no
/// system takes all the places; at most [`LOOK_AT`] names are read.
fn files_around(root: &Path) -> Vec<PathBuf> {
    const BRANCHES: usize = 8;
    let mut files = Vec::new();
    let mut seen = 0;
    let mut branches: VecDeque<VecDeque<PathBuf>> = VecDeque::from([[root.to_path_buf()].into()]);
    while let Some(mut branch) = branches.pop_front() {
        let Some(dir) = branch.pop_front() else {
            continue;
        };
        let mut inside: Vec<_> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .take(LOOK_AT - seen)
            .collect();
        seen += inside.len();
        inside.sort_by_key(fs::DirEntry::file_name);
        for entry in inside {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            // The system's own files come and go.
            if name.starts_with('.') || name == "System Volume Information" || name.starts_with('$')
            {
                continue;
            }
            match entry.file_type() {
                Ok(t) if t.is_dir() && branches.len() < BRANCHES => {
                    branches.push_back([entry.path()].into());
                }
                Ok(t) if t.is_dir() => branch.push_back(entry.path()),
                Ok(t) if t.is_file() => files.push(entry.path()),
                _ => {}
            }
        }
        branches.push_back(branch);
        if seen >= LOOK_AT {
            break;
        }
    }
    files
}

/// The disks a job that writes in `root` and takes from `source` is about
/// to use, for its journal's tag.
pub fn job_disks(r: &dyn VolumeResolver, root: &Path, source: Option<&Path>) -> Option<JobDisks> {
    Some(JobDisks {
        root: disk_of(r, root, &[]),
        source: source
            .filter(|s| *s != root)
            .and_then(|s| disk_of(r, s, &[])),
        keepers: Vec::new(),
        extra: Vec::new(),
    })
}

/// [`job_disks`] of an organise job that may also write in the emulator
/// data folders `extra`.
pub fn organize_disks(
    r: &dyn VolumeResolver,
    root: &Path,
    source: Option<&Path>,
    extra: &[&Path],
) -> Option<JobDisks> {
    let of = |dir: &&Path| {
        // As its journal names it.
        let dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let disk = disk_of(r, &dir, &[]).unwrap_or_default();
        (dir, disk)
    };
    Some(JobDisks {
        extra: extra.iter().map(of).collect(),
        ..job_disks(r, root, source)?
    })
}

/// The disks of a duplicates job over `part`, one location of `plan`: the
/// one it takes copies from, and those with the copies that stay.
pub fn dedupe_disks(
    r: &dyn VolumeResolver,
    plan: &DedupePlan,
    part: &DedupePlan,
) -> Option<JobDisks> {
    let keepers = keepers_elsewhere(plan, part)
        .into_iter()
        .map(|(place, files)| {
            let disk = disk_of(r, &place.root, &files).unwrap_or_default();
            (place.root, disk)
        })
        .collect();
    // A quarantine of its own elsewhere is the folder the job writes in.
    let own = part.trash || part.quarantine.starts_with(&part.root);
    let disks = match own {
        true => job_disks(r, &part.root, None),
        false => job_disks(r, &part.quarantine, Some(&part.root)),
    };
    Some(JobDisks { keepers, ..disks? })
}

/// The copies that stay for those that leave `part` are on the disks where
/// `plan` saw them, right before the first one goes: with another disk
/// there, the only good copy could be the one set aside.
pub fn check_keepers(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    plan: &DedupePlan,
    part: &DedupePlan,
) -> Result<(), LibraryDbError> {
    keepers_elsewhere(plan, part)
        .iter()
        .try_for_each(|(place, _)| check_place(db, r, &place.root_id, &place.root))
}

/// The time a volume gives a file, which on FAT is the clock on the wall:
/// it reads some hours off when the time zone changes.
pub(crate) fn same_time(now: i64, then: i64) -> bool {
    const QUARTER: i64 = 15 * 60 * 1_000_000_000;
    const DAY: i64 = 26 * 4 * QUARTER;
    let gap = now.saturating_sub(then);
    if same_mtime(now, then) {
        return true;
    }
    let quarters = (gap + QUARTER / 2).div_euclid(QUARTER) * QUARTER;
    gap.abs() <= DAY && same_mtime(now, then.saturating_add(quarters))
}

fn is_there(root: &Path, file: &SeenFile) -> bool {
    let path = file
        .path
        .split('/')
        .fold(root.to_path_buf(), |p, c| p.join(c));
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.is_file()
            && m.len() == file.size
            && m.modified()
                .is_ok_and(|t| same_time(mtime_ns(t), file.mtime_ns))
    })
}

/// The identity of the disk at `path` does not rule out that it is `disk`.
/// One that had none may have one now: of two cards alike only the first
/// to come in has its own.
fn may_be(r: &dyn VolumeResolver, path: &Path, disk: &DiskId) -> bool {
    r.identity(path)
        .is_some_and(|v| v.id == disk.id || (disk.weak && !v.weak))
        && same_serial(r, path, disk) != Some(false)
}

/// Whether the volume at `path` has the serial number of `disk`; `None`
/// when one of them has none.
fn same_serial(r: &dyn VolumeResolver, path: &Path, disk: &DiskId) -> Option<bool> {
    Some(r.serial(path)? == disk.serial?)
}

/// `file` is on the volume of `root`: what is on another disk says nothing
/// of the one at `root`.
fn on_volume_of(r: &dyn VolumeResolver, root: &Path, file: &Path) -> bool {
    let id = |p: &Path| Some(r.identity(existing_ancestor(p)?)?.id);
    id(root).is_some_and(|there| id(file) == Some(there))
}

/// How many of the files written down for `disk` are at `root`, where they
/// were or where `job` put them since.
fn files_there(root: &Path, disk: &DiskId, job: Option<&JobSummary>) -> usize {
    let moved = |f: &SeenFile| {
        let from = f.path.split('/').fold(root.to_path_buf(), |p, c| p.join(c));
        let to = job?.trace.went_to(&from)?;
        let rel = to.strip_prefix(root).ok()?;
        Some(SeenFile {
            path: rel
                .iter()
                .map(|c| c.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/"),
            ..f.clone()
        })
    };
    disk.files
        .iter()
        .filter(|f| is_there(root, f) || moved(f).is_some_and(|m| is_there(root, &m)))
        .count()
}

/// Whether `left`, what the job left there, is there byte for byte; `None` when
/// nothing of it is as it was left. Reads the smallest file whatever its
/// size when `must`, and more while they are small.
fn left_there(left: &[&(PathBuf, Fingerprint)], must: bool) -> Option<bool> {
    const FILES: usize = 4;
    let mut read = 0;
    let mut sure = None;
    let mut seen = 0;
    for (path, fp) in left {
        let Some(crc) = fp.crc32 else { continue };
        if seen == FILES || (read + fp.size > READ_AT_MOST && !(must && sure.is_none())) {
            break;
        }
        if !as_it_was(path, fp) {
            continue;
        }
        (read, seen) = (read + fp.size, seen + 1);
        match crc_of(path) {
            Ok(now) if now == crc => sure = Some(true),
            Ok(_) => return Some(false),
            Err(_) => {}
        }
    }
    sure
}

fn as_it_was(path: &Path, fp: &Fingerprint) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.is_file()
            && m.len() == fp.size
            && m.modified()
                .is_ok_and(|t| same_time(mtime_ns(t), fp.mtime_ns))
    })
}

/// Where a disk was, and what is known of it besides its journal.
struct Place<'p> {
    path: &'p Path,
    /// The library has it there: its last scan can tell too.
    location: Option<(&'p LibraryDb, &'p str)>,
    /// The job that left files in it.
    left: Option<&'p JobSummary>,
    /// The job that worked in it.
    job: Option<&'p JobSummary>,
}

/// The disk at `at` is `disk`, the one a journal names.
fn is_disk(r: &dyn VolumeResolver, at: &Place, disk: &DiskId) -> Result<bool, LibraryDbError> {
    let path = at.path;
    if !path.is_dir() || !may_be(r, path, disk) {
        return Ok(false);
    }
    if !disk.weak || same_serial(r, path, disk) == Some(true) {
        return Ok(true);
    }
    let there = files_there(path, disk, at.job);
    let most = there * 100 >= disk.files.len() * SAME_DISK_PERCENT;
    let mut sure = disk.files.len() >= ENOUGH && most;
    if let (false, Some((db, id))) = (sure, at.location) {
        let (found, sampled) = db.sample_counts(id, path)?;
        sure = sampled >= ENOUGH && found * 100 >= sampled * SAME_DISK_PERCENT;
    }
    let left: Vec<_> = (at.left.iter().flat_map(|job| &job.left))
        .filter(|(p, _)| on_volume_of(r, path, p))
        .collect();
    match left_there(&left, !sure) {
        // Another file of the same name, size and time.
        Some(false) => return Ok(false),
        Some(true) if disk.files.len() < ENOUGH && most => return Ok(true),
        _ => {}
    }
    if sure {
        return Ok(true);
    }
    // Of a few files, one that the user deleted since is much: what the job
    // set aside on this same disk is on no other.
    let set_aside = |(p, fp): &(PathBuf, Fingerprint)| on_volume_of(r, path, p) && as_it_was(p, fp);
    if disk.files.len() < ENOUGH && at.job.is_some_and(|j| j.aside.iter().any(set_aside)) {
        return Ok(true);
    }
    // A job that only put the few files of this disk in order: every one of
    // them is where it put it, and nothing would leave the disk.
    let within = at
        .job
        .is_some_and(|j| j.source_root.as_ref().is_none_or(|s| *s == j.root));
    if within && !disk.files.is_empty() && there == disk.files.len() {
        return Ok(true);
    }
    // Nothing there now, and nothing but what the jobs took before: there
    // is nothing to mistake.
    if disk.files.is_empty()
        && at.left.is_none_or(|job| job.left.is_empty())
        && files_around(path).is_empty()
    {
        return Ok(true);
    }
    // Too few files to tell: the folder itself, by its number and the
    // moment it was made, with something of what the job left in it.
    let folder = most
        && (left.is_empty() || left.iter().any(|(p, _)| fs::symlink_metadata(p).is_ok()))
        && disk.born.is_some()
        && disk.folder.is_some()
        && disk.born == born(path)
        && disk.folder == folder_number(path);
    Ok(folder)
}

/// When the file at `path` came to it, as far as its disk says: whatever its
/// date, a copy has the time it was made and, but on FAT, a rename leaves its
/// own too.
fn came(path: &Path) -> Option<SystemTime> {
    let meta = fs::symlink_metadata(path).ok().filter(|m| m.is_file())?;
    #[cfg(unix)]
    let changed = {
        use std::os::unix::fs::MetadataExt;
        let secs = u64::try_from(meta.ctime()).ok()?;
        Some(UNIX_EPOCH + Duration::from_secs(secs))
    };
    #[cfg(not(unix))]
    let changed = None;
    changed.max(meta.created().ok())
}

/// The volume at `path` is the very one of `disk`, not another without an
/// identity in its place: by that, by its number, or by its folder.
fn same_medium(r: &dyn VolumeResolver, path: &Path, disk: &DiskId) -> bool {
    let folder = disk.born.is_some()
        && disk.folder.is_some()
        && disk.born == born(path)
        && disk.folder == folder_number(path);
    !disk.weak || same_serial(r, path, disk) == Some(true) || folder
}

/// Everything job `job` took is at its place because an undo that began, or
/// the user after the job stopped, put it back: the disk still has something
/// the job `left` in it, or every one of those files came there since. On a
/// copy of the disk made before the job they are older.
fn put_back(
    r: &dyn VolumeResolver,
    job: &JobSummary,
    path: &Path,
    disk: &DiskId,
    left: bool,
) -> bool {
    let Some(since) = &job.trace.back_since else {
        return false;
    };
    // FAT keeps a time in steps of two seconds, rounded down.
    let not_before = |at: SystemTime| rfc3339_utc(at + Duration::from_secs(2)) >= *since;
    let mut files = job.trace.took.iter().filter(|p| !p.is_dir()).peekable();
    let came_since = files.peek().is_some() && files.all(|p| came(p).is_some_and(not_before));
    same_medium(r, path, disk) && (left || came_since)
}

/// What job `job` did can be seen at `path`, one of its folders. A copy of
/// the disk has its identity too, and tells itself by this: nothing the job
/// left is there, or everything it took still is, and not [`put_back`].
fn shows_the_job(
    r: &dyn VolumeResolver,
    job: &JobSummary,
    path: &Path,
    disk: Option<&DiskId>,
) -> bool {
    let there = |p: &PathBuf| fs::symlink_metadata(p).is_ok();
    let trace = &job.trace;
    if trace.undo_began {
        return true;
    }
    let source = job.source_root.as_ref().unwrap_or(&job.root);
    let took = path == source;
    let elsewhere = |p: &&PathBuf| job.extra_roots.iter().any(|r| p.starts_with(r));
    let made: Vec<&PathBuf> = if *path == job.root {
        trace.made.iter().filter(|p| !elsewhere(p)).collect()
    } else if job.extra_roots.iter().any(|r| r == path) {
        (trace.made.iter())
            .filter(|p| p.starts_with(path))
            .collect()
    } else {
        Vec::new()
    };
    let left = made.iter().any(|p| there(p));
    let nothing_left = !made.is_empty() && !left;
    let all_back = took && !trace.took.is_empty() && trace.took.iter().all(there);
    !nothing_left && (!all_back || disk.is_some_and(|d| put_back(r, job, path, d, left)))
}

/// The disks at `root` and `source` are still the ones `then` names, with
/// most of what was in them: asked right before a plan made with them is
/// applied.
pub fn still_the_disks(
    r: &dyn VolumeResolver,
    then: &JobDisks,
    root: &Path,
    source: &Path,
) -> Result<(), LibraryDbError> {
    let extra = then.extra.iter().map(|(at, disk)| (&**at, Some(disk)));
    let ends = [(root, then.root.as_ref()), (source, then.source.as_ref())];
    for (path, disk) in ends.into_iter().chain(extra) {
        // A folder that is gone is told by the apply itself; one still to
        // be made would be made on any disk.
        let Some(disk) = disk.filter(|d| path.is_dir() || d.folder.is_none()) else {
            continue;
        };
        let at = existing_ancestor(path).unwrap_or(path);
        let there = disk.files.iter().filter(|f| is_there(path, f)).count();
        if r.identity(at).is_none_or(|v| v.id != disk.id)
            || same_serial(r, at, disk) == Some(false)
            || there * 100 < disk.files.len() * SAME_DISK_PERCENT
        {
            return Err(LibraryDbError::DiskUnconfirmed {
                path: path.to_path_buf(),
            });
        }
    }
    Ok(())
}

/// [`still_the_disks`] once import `import_id` is claimed, right before its
/// first write: the first claim of a day copies the whole database, and the
/// disks may change meanwhile. On another disk the import ends as failed.
pub fn confirm_claimed(
    db: &mut LibraryDb,
    r: &dyn VolumeResolver,
    import_id: &str,
    then: Option<&JobDisks>,
    plan: &OrganizePlan,
) -> Result<(), LibraryDbError> {
    let Some(then) = then else { return Ok(()) };
    let still = still_the_disks(r, then, &plan.target_root, &plan.source_root);
    if still.is_err() {
        let (failed, none) = (ImportStatus::Failed, ImportCounts::default());
        db.finish_import(import_id, failed, &none, crate::time::now_unix())?;
    }
    still
}

/// The disks job `job` wrote in or took from are the ones mounted where
/// its journal says, before it is resumed or undone. Its locations are
/// asked first, for as long as the library has them; the disks its journal
/// names decide in any case, so a location that was removed, or removed
/// and added again, changes nothing. A job of a library whose journal
/// names no disk (made before they were kept) needs its locations: without
/// them it is refused. A job of no library whose journal names no disk is
/// not checked. `db` is `None`
/// when there is no library.
pub fn check_job_disks(
    db: Option<&LibraryDb>,
    r: &dyn VolumeResolver,
    job: &JobSummary,
) -> Result<(), LibraryDbError> {
    let row = db
        .map(|db| db.import_by_job(&job.job))
        .transpose()?
        .flatten();
    let in_library = job.location.is_some() || row.is_some();
    if !in_library && job.disks.is_none() {
        return Ok(());
    }
    let disks = job.disks.clone().unwrap_or_default();
    let to = job
        .location
        .as_ref()
        .map(|tag| tag.root_id.as_str())
        .or_else(|| row.as_ref().and_then(|r| r.root_id.as_deref()));
    let from = row.as_ref().and_then(|r| r.from_root.as_deref());
    // Duplicates name the location they are taken from; the folder they go
    // to may be outside every location.
    let duplicates = job.kind == JobKind::Dedupe;
    let (to, from) = match &job.source_root {
        Some(source) if duplicates && *source != job.root => (None, to),
        _ => (to, from),
    };
    let moved = duplicates || row.as_ref().is_some_and(|r| r.mode == ImportMode::Move);
    // Where an import takes its files from is no location of the library:
    // only a journal that names its disk can tell it. A copy left them
    // there, so nothing goes back to that disk.
    let mut ends = vec![(to, &job.root, disks.root, true)];
    if let Some(source) = job.source_root.as_ref().filter(|s| **s != job.root) {
        ends.push((from, source, disks.source, moved));
    }
    for (id, path, disk, needed) in ends {
        let known = match (db, id) {
            (Some(db), Some(id)) => match check_place(db, r, id, path) {
                Ok(()) => true,
                Err(LibraryDbError::DiskUnconfirmed { .. }) => false,
                Err(e) => return Err(e),
            },
            _ => false,
        };
        let sure = match &disk {
            Some(disk) => {
                let at = Place {
                    path,
                    location: db.zip(id).filter(|_| known),
                    left: (*path == job.root).then_some(job),
                    job: Some(job),
                };
                is_disk(r, &at, disk)?
            }
            None => known || !needed || !in_library,
        };
        if !sure || (job.disks.is_some() && !shows_the_job(r, job, path, disk.as_ref())) {
            return Err(LibraryDbError::DiskUnconfirmed { path: path.clone() });
        }
    }
    // One that a job made before they were kept is known by what it left.
    let named = job.disks.as_ref().map_or(&[][..], |d| &d.extra);
    for path in &job.extra_roots {
        let left = JobSummary {
            left: (job.left.iter())
                .filter(|(p, _)| p.starts_with(path))
                .cloned()
                .collect(),
            ..job.clone()
        };
        let sure = match named.iter().find(|(at, _)| at == path) {
            Some((_, disk)) => {
                let at = Place {
                    path,
                    location: None,
                    left: Some(&left),
                    job: Some(job),
                };
                is_disk(r, &at, disk)?
            }
            None => true,
        };
        // A job that ended without writing there does not need it any more.
        let needed = !job.complete || job.trace.made.iter().any(|p| p.starts_with(path));
        if needed && (!sure || !shows_the_job(r, job, path, None)) {
            return Err(LibraryDbError::DiskUnconfirmed { path: path.clone() });
        }
    }
    Ok(())
}

/// The copies that stay for those that `plan` still has to set aside are
/// on the disks the journal of `job` names, before that job goes on. An
/// undo does not need them.
pub fn check_kept_disks(
    r: &dyn VolumeResolver,
    job: &JobSummary,
    plan: &DedupePlan,
) -> Result<(), LibraryDbError> {
    let named = job.disks.as_ref().map_or(&[][..], |d| &d.keepers);
    for (path, disk) in named {
        let at = Place {
            path,
            location: None,
            left: None,
            job: Some(job),
        };
        if !is_disk(r, &at, disk)? {
            return Err(LibraryDbError::DiskUnconfirmed { path: path.clone() });
        }
    }
    // A copy that stays on a disk the journal does not name.
    match plan
        .keepers_outside()
        .find(|k| !named.iter().any(|(p, _)| k.starts_with(p)))
    {
        Some(keeper) => Err(LibraryDbError::DiskUnconfirmed {
            path: keeper.to_path_buf(),
        }),
        None => Ok(()),
    }
}

/// [`check_job_disks`] with the library's database at hand.
pub fn check_job_places(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    job: &JobSummary,
) -> Result<(), LibraryDbError> {
    check_job_disks(Some(db), r, job)
}
