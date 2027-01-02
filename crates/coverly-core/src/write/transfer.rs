//! Moving and copying ROMs into the library for organise jobs (spec §9):
//! every change is journaled before it happens (write-ahead), nothing is
//! ever replaced, copies are streamed (never `fs::copy`, which carries
//! xattrs and makes `._*` files on FAT), keep the source's modification
//! time and are verified by re-reading them before a source is deleted.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use super::in_use::{is_open, open_among};
use super::noclobber::{
    self, is_cross_device, rename_dir_noclobber, rename_noclobber_indexed, with_sharing_retries,
};
use super::undo_organize::{file_matches_fp, same_mtime};
use super::{
    create_dirs, ensure_within, find_twin, is_job_temp, map_io, name_key, remove_apple_doubles,
    rename_noclobber, safe_file_name, same_volume, Fingerprint, Op, Via, WriteError, Writer,
};
use crate::dedupe::saves::is_save_name;

/// What to do when the target name (or a case/NFC twin of it) is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collision {
    /// Use the next free `"{stem} ({n}).{ext}"`, from 2.
    Rename,
    /// Leave the source where it is.
    Skip,
}

/// Result of one [`Writer::move_file`] or [`Writer::copy_file`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum MoveOutcome {
    /// The file is now at `to` (`renamed`: under another name than asked).
    Moved { to: PathBuf, renamed: bool },
    /// A copy is at `to`; the source stays (asked for).
    Copied { to: PathBuf, renamed: bool },
    /// A move across volumes copied the file but could not delete the
    /// source, or a program has it open ([`Writer::take_in_use`]): both
    /// exist.
    CopiedNotRemoved { to: PathBuf, renamed: bool },
    /// The target name is taken and the collision policy is
    /// [`Collision::Skip`].
    SkippedExists { existing: PathBuf },
}

/// Result of one [`Writer::move_dir`] or [`Writer::copy_dir`] (spec D25).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum DirOutcome {
    /// The folder is now at `to` (`renamed`: under another name than asked).
    Moved { to: PathBuf, renamed: bool },
    /// A copy of the tree is at `to`; the source stays (asked for).
    Copied { to: PathBuf, renamed: bool },
    /// Every file copied and verified, but the source tree could not be
    /// removed (a file that is not the job's is still in it, a program has
    /// one open, or a delete failed): what could not go stays at the source.
    /// With a file open ([`Writer::take_in_use`]) that is the whole tree.
    CopiedNotRemoved { to: PathBuf, renamed: bool },
    /// The target name is taken and the policy is [`Collision::Skip`].
    SkippedExists { existing: PathBuf },
}

/// The points of a move or copy where tests inject faults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyStage {
    /// The same-volume rename of the source.
    Rename,
    /// The re-read of a finished copy.
    Verify,
    /// Deleting the source after a copy.
    Delete,
    /// The source has its other name (the path) and is not deleted yet.
    Aside,
    /// A copy just made (the path) is taken away again: right before it is
    /// read to know it, and once more right after.
    Back,
}

/// A fault hook: an error to return instead of doing `stage` on the path.
pub type CopyFault = fn(CopyStage, &Path) -> Option<io::Error>;

#[cfg(feature = "test-util")]
thread_local! {
    static COPY_FAULT: std::cell::Cell<Option<CopyFault>> = const { std::cell::Cell::new(None) };
}

/// Test hook: makes the moves and copies of the calling thread fail at the
/// stages `f` returns an error for. `None` clears it.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn set_copy_fault(f: Option<CopyFault>) {
    COPY_FAULT.with(|c| c.set(f));
}

pub(super) fn fault(stage: CopyStage, path: &Path) -> Option<io::Error> {
    #[cfg(feature = "test-util")]
    {
        COPY_FAULT.with(|c| c.get()).and_then(|f| f(stage, path))
    }
    #[cfg(not(feature = "test-util"))]
    {
        let _ = (stage, path);
        None
    }
}

/// Copy and verify buffer size.
const CHUNK: usize = 1 << 20;
/// Names tried after a collision before giving up.
const MAX_NAMES: u32 = 100;

pub(crate) fn mtime_ns(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_nanos()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_nanos()).unwrap_or(i64::MAX),
    }
}

/// A source as it was when it was read for its copy. A game can be played
/// while it moves: a file written since is not the one that was copied,
/// and is never deleted on the strength of that copy.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seen {
    len: u64,
    mtime_ns: i64,
    crc32: u32,
    /// It was written right before it was read, or later by the clock of this
    /// computer: a disk that keeps times by whole seconds gives the next
    /// write the same one, so its time says nothing and its bytes do.
    fresh: bool,
}

impl Seen {
    /// What a file up to this size is read again to be told: some disks
    /// keep times by whole seconds, and a save is written over at its size.
    const READ_AGAIN: u64 = 4 << 20;
    /// A file written less than this before it was read is read again
    /// whatever its size: twice the two seconds of FAT.
    const FRESH_NS: i64 = 4_000_000_000;

    /// The time `mtime_ns` is too near `began`, when the file was opened
    /// (or later than it), to tell the next write.
    fn is_fresh(mtime_ns: i64, began: SystemTime) -> bool {
        mtime_ns.saturating_add(Self::FRESH_NS) >= self::mtime_ns(began)
    }

    /// The file at `path` as it is now, read whole.
    pub(super) fn now(path: &Path) -> Result<Seen, WriteError> {
        let began = SystemTime::now();
        let (len, mtime_ns) =
            Seen::before(path).ok_or_else(|| WriteError::NotAFile(path.to_path_buf()))?;
        Ok(Seen {
            len,
            mtime_ns,
            crc32: crc_of(path)?,
            fresh: Seen::is_fresh(mtime_ns, began),
        })
    }

    pub(super) fn fingerprint(&self) -> Fingerprint {
        Fingerprint {
            size: self.len,
            mtime_ns: self.mtime_ns,
            crc32: Some(self.crc32),
        }
    }

    /// It is the file of `fp`: its bytes where they are known, else its
    /// size and its time.
    pub(super) fn is_what(&self, fp: &Fingerprint) -> bool {
        self.len == fp.size
            && match fp.crc32 {
                Some(crc) => self.crc32 == crc,
                None => same_mtime(self.mtime_ns, fp.mtime_ns),
            }
    }

    /// Its bytes are the ones of `other`.
    pub(super) fn same_bytes(&self, other: &Seen) -> bool {
        (self.len, self.crc32) == (other.len, other.crc32)
    }

    /// Waits until the next write of the file gets another time: FAT keeps
    /// them by two seconds, exFAT by a hundredth. At most twice those. A time
    /// further ahead than that is of a device with another clock: what is
    /// written here gets another one already.
    fn let_its_time_pass(&self) {
        const STEPS: [i64; 3] = [2_000_000_000, 1_000_000_000, 10_000_000];
        let Some(step) = STEPS.into_iter().find(|s| self.mtime_ns % s == 0) else {
            return;
        };
        let ahead = self
            .mtime_ns
            .saturating_sub(self::mtime_ns(SystemTime::now()));
        let left = ahead.saturating_add(step);
        if ahead <= step && left > 0 {
            let left = u64::try_from(left).unwrap_or(0);
            std::thread::sleep(std::time::Duration::from_nanos(left));
        }
    }

    /// `(length, time)` of the file at `path`, before it is read.
    fn before(path: &Path) -> Option<(u64, i64)> {
        let meta = fs::symlink_metadata(path).ok()?;
        meta.file_type()
            .is_file()
            .then(|| (meta.len(), meta.modified().map_or(0, mtime_ns)))
    }

    /// The file at `path` is still the one that was read. One that is gone
    /// was not written over.
    pub(super) fn still(&self, path: &Path) -> bool {
        let as_it_was = || Seen::before(path) == Some((self.len, self.mtime_ns));
        if Seen::before(path).is_none() {
            return fs::symlink_metadata(path).is_err_and(|e| e.kind() == ErrorKind::NotFound);
        }
        if !as_it_was() {
            return false;
        }
        if !self.fresh && self.len > Self::READ_AGAIN {
            return true;
        }
        if self.fresh {
            self.let_its_time_pass();
        }
        // Written while it was read again: its time says so by now.
        crc_of(path).is_ok_and(|crc| crc == self.crc32) && as_it_was()
    }
}

/// What [`remove_unwritten`] did with a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Removed {
    Yes,
    /// It was written since it was read: it stays.
    Written,
    /// A program has it open and may write in it at any time: it stays.
    InUse,
}

/// The files of a game that move one by one: none of the originals goes
/// while a program has one of them open.
#[derive(Default)]
pub(super) struct Together {
    paths: Vec<PathBuf>,
    /// Whether one was open when the first original was about to go.
    held: Option<bool>,
    /// The ones that were open.
    open: Vec<PathBuf>,
}

impl Together {
    fn found(&mut self, open: impl IntoIterator<Item = PathBuf>) {
        for path in open {
            if !self.open.contains(&path) {
                self.open.push(path);
            }
        }
    }
}

/// Deletes `path`, whose copy is elsewhere, unless it was written since it
/// was read as `seen` or a program has it open: it stays then. It takes the
/// name `aside` first, so whoever opens it from then on finds nothing, and
/// who has it open is asked with that name. What was written before is told
/// after that: nobody can write any more. [`put_asides_back`] knows it by
/// that name when the job stops here. One that stays and whose name another
/// file took meanwhile gets another, which goes to `renamed`.
pub(super) fn remove_unwritten(
    path: &Path,
    seen: &Seen,
    job: &str,
    renamed: &mut Vec<PathBuf>,
) -> io::Result<Removed> {
    if !seen.still(path) {
        return Ok(Removed::Written);
    }
    // A name with no room for it is deleted where it is.
    let aside = aside_of(path, job);
    match with_sharing_retries(|| rename_noclobber_indexed(path, &aside)) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(e),
        Err(_) if is_open(path) => return Ok(Removed::InUse),
        Err(_) if !seen.still(path) => return Ok(Removed::Written),
        Err(_) => {
            return with_sharing_retries(|| noclobber::remove_file(path)).map(|()| Removed::Yes)
        }
    }
    if let Some(e) = fault(CopyStage::Aside, &aside) {
        return Err(e);
    }
    let save = is_save_name(path);
    if save {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let stays = if is_open(&aside) {
        Some(Removed::InUse)
    } else if Seen::before(&aside) != Some((seen.len, seen.mtime_ns))
        || (save && !seen.still(&aside))
    {
        Some(Removed::Written)
    } else {
        None
    };
    if let Some(why) = stays {
        return name_back(&aside, path, renamed).map(|()| why);
    }
    if let Err(e) = with_sharing_retries(|| noclobber::remove_file(&aside)) {
        let _ = name_back(&aside, path, renamed);
        return Err(e);
    }
    remove_apple_doubles(&[path.to_path_buf(), aside]);
    Ok(Removed::Yes)
}

/// [`name_again`], noting in `renamed` a file that did not get its name.
fn name_back(aside: &Path, path: &Path, renamed: &mut Vec<PathBuf>) -> io::Result<()> {
    let to = name_again(aside, path, &[]).inspect_err(|_| renamed.push(aside.to_path_buf()))?;
    if to != path {
        renamed.push(to);
    }
    Ok(())
}

/// A file that was read whole, and what it was then.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Known {
    pub len: u64,
    pub mtime_ns: i64,
    pub crc32: u32,
    /// Right before it was opened.
    pub began: SystemTime,
}

/// Deletes the file at `path` for `job`, by way of a name of its own, if it
/// is still as `known`. `false`: it is not, or a program has it open.
pub(crate) fn remove_known(path: &Path, known: &Known, job: &str) -> io::Result<bool> {
    let seen = Seen {
        len: known.len,
        mtime_ns: known.mtime_ns,
        crc32: known.crc32,
        fresh: Seen::is_fresh(known.mtime_ns, known.began),
    };
    Ok(remove_unwritten(path, &seen, job, &mut Vec::new())? == Removed::Yes)
}

/// Takes away the copy that `job` just made at `path`, which is already a
/// file that a program may open and write: `false` when it is not the copy
/// (`is_copy`) or it is open, and it stays. What is compared and what is told
/// right before the delete is one reading. With two, what is written between
/// them passes for the copy.
pub(super) fn take_back(
    path: &Path,
    job: &str,
    is_copy: impl FnOnce(&Seen) -> bool,
) -> Result<bool, WriteError> {
    if let Some(e) = fault(CopyStage::Back, path) {
        return Err(map_io(e, path));
    }
    if Seen::before(path).is_none() {
        return Ok(false);
    }
    let seen = Seen::now(path)?;
    if let Some(e) = fault(CopyStage::Back, path) {
        return Err(map_io(e, path));
    }
    if !is_copy(&seen) {
        return Ok(false);
    }
    let done = remove_unwritten(path, &seen, job, &mut Vec::new()).map_err(|e| map_io(e, path))?;
    Ok(done == Removed::Yes)
}

/// Where `path` waits to be deleted by `job`. No clean-up of temp files
/// takes it for one: it may hold a save written at the last moment.
fn aside_of(path: &Path, job: &str) -> PathBuf {
    let mut name = std::ffi::OsString::from(format!(".coverly-{job}-aside-"));
    name.push(path.file_name().unwrap_or_default());
    path.with_file_name(name)
}

/// Gives the files of `paths` that `job` was about to delete when it
/// stopped their names again. One whose name is taken by now may hold a save
/// that is nowhere else: it gets a name beside it that can be seen, none of
/// `paths`. Returns where those are.
pub(crate) fn put_asides_back(job: &str, paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut renamed = Vec::new();
    for path in paths {
        let aside = aside_of(path, job);
        if !fs::symlink_metadata(&aside).is_ok_and(|m| m.file_type().is_file()) {
            continue;
        }
        match name_again(&aside, path, paths) {
            Ok(to) if to == *path => {}
            Ok(to) => renamed.push(to),
            Err(_) => renamed.push(aside),
        }
    }
    renamed
}

/// Gives `aside` its name `path` again, or, when another file has it by now, a
/// free one beside it. Returns the one it has.
fn name_again(aside: &Path, path: &Path, taken: &[PathBuf]) -> io::Result<PathBuf> {
    // On a FAT of Linux a new name has nothing in it until the file is saved,
    // and this one may be the only copy of what is in it.
    let save = |to: &Path| {
        if cfg!(target_os = "linux") {
            for path in to.parent().into_iter().chain([to]) {
                let _ = File::open(path).and_then(|f| f.sync_all());
            }
        }
    };
    let Err(e) = rename_noclobber(aside, path) else {
        save(path);
        return Ok(path.to_path_buf());
    };
    if let Some(to) = beside(path, taken) {
        if rename_noclobber(aside, &to).is_ok() {
            save(&to);
            return Ok(to);
        }
    }
    Err(e)
}

/// A free name beside `path`, and none of `taken`.
fn beside(path: &Path, taken: &[PathBuf]) -> Option<PathBuf> {
    let (dir, name) = (path.parent()?, path.file_name()?.to_str()?);
    let mut n = 1;
    loop {
        let (free, at) = next_free(dir, name, n).ok()?;
        let to = dir.join(free);
        if !taken.contains(&to) {
            return Some(to);
        }
        n = at + 1;
    }
}

/// A file that a folder copy made.
struct CopiedFile {
    source: PathBuf,
    target: PathBuf,
    fp: Fingerprint,
    seen: Seen,
}

/// How often a file (or a folder) that changes while it is copied is copied
/// again before its game stays where it is.
pub(super) const TRIES: usize = 3;

pub(super) fn keeps_changing(path: &Path) -> WriteError {
    WriteError::Io(io::Error::new(
        ErrorKind::ResourceBusy,
        format!("{} changed while it was being copied", path.display()),
    ))
}

fn fingerprint(meta: &fs::Metadata, crc32: Option<u32>) -> Fingerprint {
    Fingerprint {
        size: meta.len(),
        mtime_ns: meta.modified().map_or(0, mtime_ns),
        crc32,
    }
}

/// `"{stem} ({n}).{ext}"` (no extension: `"{stem} ({n})"`).
fn numbered(name: &str, n: u32) -> String {
    match name.rfind('.').filter(|&i| i > 0) {
        Some(i) => format!("{} ({n}){}", &name[..i], &name[i..]),
        None => format!("{name} ({n})"),
    }
}

/// The first `numbered(name, n)` from `from_n` with no twin in `dir`.
fn next_free(dir: &Path, name: &str, from_n: u32) -> Result<(String, u32), WriteError> {
    for n in from_n..from_n + MAX_NAMES {
        let candidate = numbered(name, n);
        if find_twin(dir, &candidate)?.is_none() {
            return Ok((candidate, n));
        }
    }
    Err(WriteError::Io(io::Error::new(
        ErrorKind::AlreadyExists,
        format!("no free name for {name} in {}", dir.display()),
    )))
}

fn file_name_of(path: &Path) -> Result<&str, WriteError> {
    path.file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| WriteError::NameInvalid(path.display().to_string()))
}

/// What a move or a copy should do once the target is settled.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Move,
    Copy,
}

/// The checked inputs of a move or copy.
struct Prepared {
    from: PathBuf,
    parent: PathBuf,
    name: String,
    /// The name asked for; `renamed` compares against it.
    asked: String,
    /// The next `n` to try after a collision.
    next_n: u32,
    /// The caller's directory index vouches for the name: no listing.
    indexed: bool,
}

impl Writer {
    /// The next files to move are the ones of one game, `paths` (absolute):
    /// while a program has one of them open, none of the originals goes
    /// after its copy. [`Writer::take_in_use`] ends it.
    pub(crate) fn move_together(&mut self, paths: Vec<PathBuf>) {
        self.together = Together {
            paths,
            ..Together::default()
        };
    }

    /// The files that a program had open since [`Writer::move_together`] (or
    /// the last call), whose originals stay.
    pub fn take_in_use(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.together).open
    }

    /// The originals that stay with another name, as another file took theirs
    /// when they were about to go.
    pub(crate) fn take_renamed(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.renamed)
    }

    /// Whether the original `from`, or one that goes with it, is open.
    fn held_open<'p>(&mut self, from: impl IntoIterator<Item = &'p Path>) -> bool {
        if let Some(held) = self.together.held {
            return held;
        }
        let alone = self.together.paths.is_empty();
        let mut paths: HashSet<PathBuf> = self.together.paths.iter().cloned().collect();
        paths.extend(from.into_iter().map(Path::to_path_buf));
        let open = open_among(paths.iter().map(PathBuf::as_path));
        let held = !open.is_empty();
        self.together.found(open);
        self.together.held = (!alone).then_some(held);
        held
    }

    /// [`remove_unwritten`] of an original, noting the one that is open.
    fn remove_original(&mut self, from: &Path, seen: &Seen) -> io::Result<Removed> {
        let done = match fault(CopyStage::Delete, from) {
            Some(e) => Err(e),
            None => remove_unwritten(from, seen, &self.job, &mut self.renamed),
        }?;
        if done == Removed::InUse {
            self.together.found([from.to_path_buf()]);
        }
        Ok(done)
    }

    /// Creates `dir` (inside the root) and its missing parents, journaling
    /// each folder before creating it so undo can remove the ones the job
    /// made. Folders that already exist are not journaled.
    pub fn ensure_dir(&mut self, dir: &Path) -> Result<(), WriteError> {
        if dir == self.root || self.is_extra_root(dir) {
            return Ok(());
        }
        let (dir, base) = self.within_any(dir)?;
        let mut missing = Vec::new();
        let mut probe = Some(dir.as_path());
        // Only a NotFound folder is ours (see `create_dirs`).
        while let Some(p) = probe.filter(|p| {
            *p != base && fs::symlink_metadata(p).is_err_and(|e| e.kind() == ErrorKind::NotFound)
        }) {
            missing.push(p.to_path_buf());
            probe = p.parent();
        }
        missing.reverse();
        if !missing.is_empty() {
            self.still_there()?;
        }
        for folder in &missing {
            self.append_entry(folder.clone(), Op::DirCreated, None, None, None)?;
            match fs::create_dir(folder) {
                Ok(()) => self.changes += 1,
                // Appeared meanwhile: not ours, but the entry is harmless
                // (undo only removes empty folders).
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(map_io(e, folder)),
            }
        }
        remove_apple_doubles(&missing);
        Ok(())
    }

    /// Moves `from` (inside the source root) to `to` (inside the root):
    /// a no-clobber rename on one volume, else a verified copy and then the
    /// source deleted. A target that only differs from the source by case
    /// is a no-op.
    pub fn move_file(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        item: Option<usize>,
    ) -> Result<MoveOutcome, WriteError> {
        self.transfer(from, to, collision, item, Mode::Move, true)
    }

    /// [`Writer::move_file`] for a caller that keeps a directory index and
    /// has checked that `to`'s name (ignoring case) is free: the target
    /// folder is not listed again (once per file is O(n²) for thousands of
    /// files landing in one folder). The no-clobber rename and the
    /// exclusive create still refuse a name taken meanwhile.
    pub fn move_file_indexed(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        item: Option<usize>,
    ) -> Result<MoveOutcome, WriteError> {
        self.transfer(from, to, collision, item, Mode::Move, false)
    }

    /// Moves the licence `from` (inside the source root) to `to` (inside
    /// the root) by one exclusive rename on one volume, journaled as any
    /// move (game folders spec D17). Never a copy (it would read its
    /// bytes), never a numbered name, never a look at a file already at
    /// `to`: only `symlink_metadata` touches the licence. `Ok(None)` when
    /// it stays: `to`'s name (or a case/NFC twin) is taken, or `to` is on
    /// another volume.
    pub fn rename_licence(
        &mut self,
        from: &Path,
        to: &Path,
        item: Option<usize>,
    ) -> Result<Option<PathBuf>, WriteError> {
        let from = ensure_within(&self.source_root, from)?;
        let to = self.ensure_within_any(to)?;
        let meta = fs::symlink_metadata(&from).map_err(|e| map_io(e, &from))?;
        if !meta.file_type().is_file() {
            return Err(WriteError::NotAFile(from));
        }
        let asked = file_name_of(&to)?.to_string();
        if safe_file_name(&asked)? != asked {
            return Err(WriteError::NameInvalid(asked));
        }
        let parent = to
            .parent()
            .ok_or_else(|| WriteError::OutsideRoot(to.clone()))?
            .to_path_buf();
        // The licence's folder, never the licence itself (a stat).
        let home = from.parent().unwrap_or(&from);
        if !same_volume(home, &parent) {
            return Ok(None);
        }
        self.ensure_dir(&parent)?;
        if find_twin(&parent, &asked)?.is_some() {
            return Ok(None);
        }
        let mut prepared = Prepared {
            from,
            parent,
            name: asked.clone(),
            asked,
            next_n: 2,
            indexed: false,
        };
        match self.rename_into(&mut prepared, Collision::Skip, &meta, item)? {
            Renamed::Done(MoveOutcome::Moved { to, .. }) => Ok(Some(to)),
            Renamed::Done(_) | Renamed::CrossDevice => Ok(None),
        }
    }

    /// Moves `from` to `to`: a pile copy the duplicates step sets aside
    /// (duplicates spec §7.1), on the pile's own side when `to` is inside
    /// the source root, else in the library's quarantine (a pile inside a
    /// system folder); an instant rename either way. Journaled as any move
    /// (folders it creates too), so undo puts it back.
    pub fn set_aside_file(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        item: Option<usize>,
    ) -> Result<MoveOutcome, WriteError> {
        if !to.starts_with(&self.source_root) {
            return self.transfer(from, to, collision, item, Mode::Move, true);
        }
        let library = std::mem::replace(&mut self.root, self.source_root.clone());
        let out = self.transfer(from, to, collision, item, Mode::Move, true);
        self.root = library;
        out
    }

    /// [`Writer::set_aside_file`] for a folder game (adjustments spec D19):
    /// the whole tree, journaled as [`Writer::move_dir`] journals it, on
    /// the pile's own side when `to` is inside the source root.
    pub fn set_aside_dir(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        item: Option<usize>,
    ) -> Result<DirOutcome, WriteError> {
        let mut quiet = |_: u64| {};
        if !to.starts_with(&self.source_root) {
            return self.transfer_dir(from, to, collision, item, Mode::Move, &mut quiet);
        }
        let library = std::mem::replace(&mut self.root, self.source_root.clone());
        let out = self.transfer_dir(from, to, collision, item, Mode::Move, &mut quiet);
        self.root = library;
        out
    }

    /// Puts back a file this run just moved from `from` to `to` (a set
    /// rolled back by its caller): a no-clobber rename, or across volumes a
    /// streamed, verified copy home and then `to` deleted. The journal says
    /// that the move of plan item `item` is not one after all; without an
    /// item it keeps the move, and undo later finds the file already at
    /// `from` and leaves it. An `AlreadyExists` I/O error means `from` was
    /// taken meanwhile and nothing changed.
    pub fn move_back(
        &mut self,
        to: &Path,
        from: &Path,
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        self.back_home(to, from)?;
        if item.is_some() {
            self.append_not_moved(to, item);
        }
        Ok(())
    }

    /// Deletes a copy this run just made of `from` at `to` (a set rolled
    /// back by its caller), only while the source is there. One that a
    /// program wrote or has open stays.
    pub(crate) fn drop_copy(
        &mut self,
        to: &Path,
        from: &Path,
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        self.still_there()?;
        let to = self.ensure_within_any(to)?;
        let from = ensure_within(&self.source_root, from)?;
        fs::symlink_metadata(&from).map_err(|e| map_io(e, &from))?;
        let made = self.copied.get(&to).copied();
        if !take_back(&to, &self.job, |copy| {
            made.is_some_and(|fp| copy.is_what(&fp))
        })? {
            return Err(keeps_changing(&to));
        }
        self.append_not_moved(&to, item);
        Ok(())
    }

    /// Deletes the copy at `to` that this job made (`fp`) of `from`, whose
    /// original stays: unless `from` is gone, or the copy is not as it was
    /// made or is open. The journal says that the move is not one after all.
    pub(crate) fn drop_own_copy(
        &mut self,
        to: &Path,
        from: &Path,
        fp: &Fingerprint,
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        self.still_there()?;
        let to = self.ensure_within_any(to)?;
        let from = ensure_within(&self.source_root, from)?;
        let seen = Seen::now(&to)?;
        let there = fs::symlink_metadata(&from).map_err(|e| map_io(e, &from))?;
        if !there.is_file() || same_entry(&from, &to) || !seen.is_what(fp) {
            return Err(keeps_changing(&to));
        }
        match remove_unwritten(&to, &seen, &self.job, &mut Vec::new())
            .map_err(|e| map_io(e, &to))?
        {
            Removed::Yes => self.append_not_moved(&to, item),
            Removed::Written | Removed::InUse => return Err(keeps_changing(&to)),
        }
        Ok(())
    }

    fn back_home(&mut self, to: &Path, from: &Path) -> Result<(), WriteError> {
        self.still_there()?;
        let to = self.ensure_within_any(to)?;
        let from = ensure_within(&self.source_root, from)?;
        // The folders of a game kept as one went with it.
        if let Some(parent) = from.parent() {
            remove_apple_doubles(&create_dirs(parent)?);
        }
        let renamed = with_sharing_retries(|| match fault(CopyStage::Rename, &to) {
            Some(e) => Err(e),
            None => rename_noclobber(&to, &from),
        });
        match renamed {
            Ok(()) => Ok(()),
            Err(e) if is_cross_device(&e) => {
                let (_, seen) = self.stream_copy(&to, &from, true)?;
                self.kept_on_its_disk(&from, &seen)?;
                let done = remove_unwritten(&to, &seen, &self.job, &mut Vec::new())
                    .map_err(|e| map_io(e, &to))?;
                if done != Removed::Yes {
                    // A save written there too is not the copy: both stay.
                    let _ = take_back(&from, &self.job, |back| back.same_bytes(&seen));
                    return Err(keeps_changing(&to));
                }
                Ok(())
            }
            Err(e) => Err(map_io(e, &to)),
        }
    }

    /// Copies `from` (inside the source root) to `to` (inside the root),
    /// streamed and verified; the source stays.
    pub fn copy_file(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        item: Option<usize>,
    ) -> Result<MoveOutcome, WriteError> {
        self.transfer(from, to, collision, item, Mode::Copy, true)
    }

    /// [`Writer::copy_file`] without listing the target folder (see
    /// [`Writer::move_file_indexed`]).
    pub fn copy_file_indexed(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        item: Option<usize>,
    ) -> Result<MoveOutcome, WriteError> {
        self.transfer(from, to, collision, item, Mode::Copy, false)
    }

    /// Moves the folder `from` (inside the source root) to `to` (inside the
    /// root), never merging into or replacing a folder (spec D25): one
    /// no-clobber rename on one volume, journaled as [`Op::DirMoved`];
    /// across volumes the tree is copied file by file (each streamed,
    /// verified and journaled like a file move, each folder journaled as
    /// created), and only once every file is verified are the sources
    /// deleted and the emptied source folders removed. `progress` gets the
    /// bytes copied so far within the folder.
    pub fn move_dir(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        item: Option<usize>,
        progress: &mut dyn FnMut(u64),
    ) -> Result<DirOutcome, WriteError> {
        self.transfer_dir(from, to, collision, item, Mode::Move, progress)
    }

    /// Copies the folder `from` to `to` file by file, as a move across
    /// volumes does; the source stays.
    pub fn copy_dir(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        item: Option<usize>,
        progress: &mut dyn FnMut(u64),
    ) -> Result<DirOutcome, WriteError> {
        self.transfer_dir(from, to, collision, item, Mode::Copy, progress)
    }

    /// Copies the file `from` (absolute, from anywhere: a file picker or
    /// an OS drop; never checked against the source root) to `to` (inside
    /// the root), streamed and verified; the source stays and is only
    /// read. `from` must be a regular file: a symlink, a folder or a FIFO
    /// is refused. A taken name (any case or Unicode spelling) gets the
    /// next free `"{stem} ({n}).{ext}"` under [`Collision::Rename`]; nothing
    /// is ever replaced. Journaled [`Op::CopiedIn`] twice: the intent
    /// naming the job temp before the copy streams into it, and the
    /// completion with the copy's fingerprint after the rename.
    pub fn copy_in(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
    ) -> Result<MoveOutcome, WriteError> {
        if !from.is_absolute() {
            return Err(WriteError::NotAFile(from.to_path_buf()));
        }
        let meta = fs::symlink_metadata(from).map_err(|e| map_io(e, from))?;
        if !meta.file_type().is_file() {
            return Err(WriteError::NotAFile(from.to_path_buf()));
        }
        let to = self.ensure_within_any(to)?;
        let asked = file_name_of(&to)?.to_string();
        if safe_file_name(&asked)? != asked {
            return Err(WriteError::NameInvalid(asked));
        }
        let parent = to
            .parent()
            .ok_or_else(|| WriteError::OutsideRoot(to.clone()))?
            .to_path_buf();
        self.ensure_dir(&parent)?;
        let mut p = Prepared {
            from: from.to_path_buf(),
            parent,
            name: asked.clone(),
            asked,
            next_n: 2,
            indexed: false,
        };
        if let Some(existing) = find_twin(&p.parent, &p.name)? {
            if collision == Collision::Skip {
                return Ok(MoveOutcome::SkippedExists { existing });
            }
            self.take_next_name(&mut p)?;
        }
        for _ in 0..MAX_NAMES {
            let target = p.parent.join(&p.name);
            let source = open_source(from)?;
            // A temp name nothing holds yet: names an earlier run left
            // behind are skipped, never written through.
            let temp = loop {
                let temp = self.extract_temp();
                if fs::symlink_metadata(p.parent.join(&temp)).is_err() {
                    break temp;
                }
            };
            let op = |temp: &str| Op::CopiedIn {
                from: p.from.clone(),
                temp: temp.to_string(),
            };
            self.append_entry(target.clone(), op(&temp), None, None, None)?;
            self.extract_temps.insert(temp.clone());
            let tmp = p.parent.join(&temp);
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.custom_flags(libc::O_NOFOLLOW);
            }
            let file = opts.open(&tmp).map_err(|e| map_io(e, &target))?;
            match copy_through(source, from, tmp, file, &target, true, &mut |_| {}) {
                Ok((fp, _)) => {
                    if let Err(e) =
                        self.append_entry(target.clone(), op(&temp), None, Some(fp), None)
                    {
                        // Not journaled as done, so no undo would remove
                        // it: renamed into place this very moment, it is
                        // ours to drop.
                        let _ = noclobber::remove_file(&target);
                        remove_apple_doubles(&[target]);
                        return Err(e);
                    }
                    self.changes += 1;
                    return Ok(MoveOutcome::Copied {
                        renamed: p.name != p.asked,
                        to: target,
                    });
                }
                Err(WriteError::Io(e)) if e.kind() == ErrorKind::AlreadyExists => {
                    if collision == Collision::Skip {
                        return Ok(MoveOutcome::SkippedExists { existing: target });
                    }
                    self.take_next_name(&mut p)?;
                }
                Err(e) => return Err(e),
            }
        }
        Err(too_many_collisions(&p.parent, &p.asked))
    }

    /// Deletes this job's temp files (`.coverly-<job>-*.tmp`) and their
    /// AppleDouble sidecars directly in `dirs`, best effort: what a crash
    /// in the middle of a copy leaves behind.
    pub fn clean_temps(&self, dirs: &[PathBuf]) {
        clean_job_temps(&self.job, dirs);
    }

    /// The folders earlier runs of this job made: where a crash may have
    /// left a temp file of a tree it was copying.
    pub(crate) fn made_before(&self) -> &HashSet<PathBuf> {
        &self.prior_dirs
    }

    fn transfer(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        item: Option<usize>,
        mode: Mode,
        list_target: bool,
    ) -> Result<MoveOutcome, WriteError> {
        let from = ensure_within(&self.source_root, from)?;
        let to = self.ensure_within_any(to)?;
        let meta = fs::symlink_metadata(&from).map_err(|e| map_io(e, &from))?;
        if !meta.file_type().is_file() {
            return Err(WriteError::NotAFile(from));
        }
        let asked = file_name_of(&to)?.to_string();
        if safe_file_name(&asked)? != asked {
            return Err(WriteError::NameInvalid(asked));
        }
        let parent = to
            .parent()
            .ok_or_else(|| WriteError::OutsideRoot(to.clone()))?
            .to_path_buf();
        // Already there under another case: nothing to do (a case-only
        // rename would fail or be invisible on FAT/exFAT).
        if mode == Mode::Move
            && from.parent() == Some(parent.as_path())
            && name_key(file_name_of(&from)?) == name_key(&asked)
        {
            return Ok(MoveOutcome::Moved {
                to: from,
                renamed: false,
            });
        }
        if collision == Collision::Skip && mode == Mode::Move {
            if let Some(done) = self.adopt_copy(&from, &parent.join(&asked), item)? {
                return Ok(done);
            }
        }
        self.ensure_dir(&parent)?;
        let mut prepared = Prepared {
            from,
            parent,
            name: asked.clone(),
            asked,
            next_n: 2,
            indexed: !list_target,
        };
        let twin = if list_target {
            find_twin(&prepared.parent, &prepared.name)?
        } else {
            None
        };
        if let Some(existing) = twin {
            // The twin is the source itself, reached through a folder that
            // only differs by case (`gba/x.gba` asked as `GBA/x.gba` on a
            // case-insensitive volume): already there.
            if mode == Mode::Move && same_entry(&prepared.from, &existing) {
                return Ok(MoveOutcome::Moved {
                    to: prepared.from,
                    renamed: false,
                });
            }
            if collision == Collision::Skip {
                return Ok(MoveOutcome::SkippedExists { existing });
            }
            self.take_next_name(&mut prepared)?;
        }
        if mode == Mode::Move && same_volume(&prepared.from, &prepared.parent) {
            match self.rename_into(&mut prepared, collision, &meta, item)? {
                Renamed::Done(outcome) => return Ok(outcome),
                Renamed::CrossDevice => {}
            }
        }
        self.copy_into(&mut prepared, collision, mode, item)
    }

    fn take_next_name(&self, p: &mut Prepared) -> Result<(), WriteError> {
        let (name, n) = next_free(&p.parent, &p.asked, p.next_n)?;
        p.name = name;
        p.next_n = n + 1;
        // The index was wrong about this folder: list it from now on.
        p.indexed = false;
        Ok(())
    }

    /// Step 5: journal, then rename without replacing; a name taken
    /// meanwhile moves on to the next free one.
    fn rename_into(
        &mut self,
        p: &mut Prepared,
        collision: Collision,
        meta: &fs::Metadata,
        item: Option<usize>,
    ) -> Result<Renamed, WriteError> {
        // A rename keeps the size and the modification time.
        let fp = fingerprint(meta, None);
        for _ in 0..MAX_NAMES {
            let target = p.parent.join(&p.name);
            self.append_entry(
                target.clone(),
                Op::Moved {
                    from: p.from.clone(),
                    via: Via::Rename,
                },
                None,
                Some(fp),
                item,
            )?;
            let result = with_sharing_retries(|| match fault(CopyStage::Rename, &p.from) {
                Some(e) => Err(e),
                None if p.indexed => rename_noclobber_indexed(&p.from, &target),
                None => rename_noclobber(&p.from, &target),
            });
            match result {
                Ok(()) => {
                    self.changes += 1;
                    return Ok(Renamed::Done(MoveOutcome::Moved {
                        renamed: p.name != p.asked,
                        to: target,
                    }));
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    self.append_not_moved(&target, item);
                    if collision == Collision::Skip {
                        return Ok(Renamed::Done(MoveOutcome::SkippedExists {
                            existing: target,
                        }));
                    }
                    self.take_next_name(p)?;
                }
                Err(e) if is_cross_device(&e) => return Ok(Renamed::CrossDevice),
                Err(e) => {
                    self.append_not_moved(&target, item);
                    return Err(map_io(e, &p.from));
                }
            }
        }
        Err(too_many_collisions(&p.parent, &p.asked))
    }

    /// Step 6: journal the intent, stream a verified copy, journal the
    /// result; a move then deletes the source.
    fn copy_into(
        &mut self,
        p: &mut Prepared,
        collision: Collision,
        mode: Mode,
        item: Option<usize>,
    ) -> Result<MoveOutcome, WriteError> {
        let source = p.from.clone();
        let op = || match mode {
            Mode::Move => Op::Moved {
                from: source.clone(),
                via: Via::Copy,
            },
            Mode::Copy => Op::Copied {
                from: source.clone(),
            },
        };
        for _ in 0..MAX_NAMES {
            let target = p.parent.join(&p.name);
            self.append_entry(target.clone(), op(), None, None, item)?;
            let (fp, seen) = match self.stream_copy(&p.from, &target, !p.indexed) {
                Ok(done) => done,
                Err(WriteError::Io(e)) if e.kind() == ErrorKind::AlreadyExists => {
                    if collision == Collision::Skip {
                        return Ok(MoveOutcome::SkippedExists { existing: target });
                    }
                    self.take_next_name(p)?;
                    continue;
                }
                Err(e) => return Err(e),
            };
            self.kept_on_its_disk(&target, &seen)?;
            self.changes += 1;
            self.append_entry(target.clone(), op(), None, Some(fp), item)?;
            let renamed = p.name != p.asked;
            if mode == Mode::Copy {
                return Ok(MoveOutcome::Copied {
                    to: target,
                    renamed,
                });
            }
            return self.remove_copied(&p.from, target, fp, &seen, renamed, item);
        }
        Err(too_many_collisions(&p.parent, &p.asked))
    }

    /// The end of a move by copy: the source goes, or the journal says
    /// both stayed. One written since it was copied stays, and so does one
    /// that a program has open, or whose game has a file open.
    fn remove_copied(
        &mut self,
        from: &Path,
        to: PathBuf,
        fp: Fingerprint,
        seen: &Seen,
        renamed: bool,
        item: Option<usize>,
    ) -> Result<MoveOutcome, WriteError> {
        self.still_there()?;
        let gone = !self.held_open([from])
            && (self.remove_original(from, seen)).is_ok_and(|done| done == Removed::Yes);
        if gone {
            return Ok(MoveOutcome::Moved { to, renamed });
        }
        // It did not stay: its disk left. The job waits, as if it had been
        // stopped before the delete.
        self.still_there()?;
        let op = Op::Copied {
            from: from.to_path_buf(),
        };
        self.append_entry(to.clone(), op, None, Some(fp), item)?;
        Ok(MoveOutcome::CopiedNotRemoved { to, renamed })
    }

    /// The copy just made at `at` is on the disk it was meant for: when a
    /// disk left meanwhile it goes, since the folder where a disk is
    /// mounted may stay and be of another one. Not one that a program wrote
    /// or has open.
    fn kept_on_its_disk(&self, at: &Path, seen: &Seen) -> Result<(), WriteError> {
        self.still_there().inspect_err(|_| {
            let _ = take_back(at, &self.job, |copy| copy.same_bytes(seen));
        })
    }

    /// Deletes the file `at` that this job extracted (`fp`), and says whether
    /// it did: one that a program wrote or has open stays.
    pub(crate) fn drop_extracted(&self, at: &Path, fp: &Fingerprint) -> Result<bool, WriteError> {
        take_back(at, &self.job, |file| file.is_what(fp))
    }

    /// Whether an earlier run of this job copied (or began to copy) `from`
    /// to `to`.
    pub(crate) fn has_prior_copy(&self, from: &Path, to: &Path) -> bool {
        self.prior_copies.get(to).is_some_and(|(f, _)| f == from)
    }

    /// Finishes a move whose copy an earlier run of this job already put
    /// at `to`: the source goes only when both hold the same bytes (read
    /// again, both). `None` when `to` is not that copy.
    fn adopt_copy(
        &mut self,
        from: &Path,
        to: &Path,
        item: Option<usize>,
    ) -> Result<Option<MoveOutcome>, WriteError> {
        if !self.has_prior_copy(from, to)
            || !fs::symlink_metadata(to).is_ok_and(|m| m.file_type().is_file())
        {
            return Ok(None);
        }
        let op = Op::Moved {
            from: from.to_path_buf(),
            via: Via::Copy,
        };
        let (fp, seen) = match self.earlier_copy(from, to, op, item) {
            Ok(Some(copy)) => copy,
            Ok(None) => return Ok(None),
            Err(WriteError::Io(e)) if e.kind() == ErrorKind::AlreadyExists => return Ok(None),
            Err(e) => return Err(e),
        };
        self.changes += 1;
        self.remove_copied(from, to.to_path_buf(), fp, &seen, false, item)
            .map(Some)
    }

    fn stream_copy(
        &mut self,
        from: &Path,
        to: &Path,
        list_target: bool,
    ) -> Result<(Fingerprint, Seen), WriteError> {
        let prefix = format!(".coverly-{}-", self.job);
        stream_copy_with(
            from,
            to,
            &self.job,
            &prefix,
            &mut self.counter,
            list_target,
            &mut |_| {},
        )
    }

    fn transfer_dir(
        &mut self,
        from: &Path,
        to: &Path,
        collision: Collision,
        item: Option<usize>,
        mode: Mode,
        progress: &mut dyn FnMut(u64),
    ) -> Result<DirOutcome, WriteError> {
        let from = ensure_within(&self.source_root, from)?;
        let to = self.ensure_within_any(to)?;
        let meta = fs::symlink_metadata(&from).map_err(|e| map_io(e, &from))?;
        if !meta.is_dir() {
            return Err(not_a_folder(&from));
        }
        // A copy into itself would never end; a rename into itself fails.
        if to.starts_with(&from) {
            return Err(WriteError::Io(io::Error::new(
                ErrorKind::InvalidInput,
                format!("{} cannot go inside itself", from.display()),
            )));
        }
        let asked = file_name_of(&to)?.to_string();
        if safe_file_name(&asked)? != asked {
            return Err(WriteError::NameInvalid(asked));
        }
        let parent = to
            .parent()
            .ok_or_else(|| WriteError::OutsideRoot(to.clone()))?
            .to_path_buf();
        if mode == Mode::Move
            && from.parent() == Some(parent.as_path())
            && name_key(file_name_of(&from)?) == name_key(&asked)
        {
            return Ok(DirOutcome::Moved {
                to: from,
                renamed: false,
            });
        }
        self.ensure_dir(&parent)?;
        let mut rename = mode == Mode::Move && same_volume(&from, &parent);
        let mut name = asked.clone();
        let mut n = 1u32;
        loop {
            if n > MAX_NAMES {
                return Err(too_many_collisions(&parent, &asked));
            }
            let candidate = parent.join(&name);
            let renamed = name != asked;
            let taken = |existing: PathBuf, n: &mut u32, name: &mut String| {
                *n += 1;
                *name = numbered_dir(&asked, *n);
                (collision == Collision::Skip).then_some(DirOutcome::SkippedExists { existing })
            };
            if let Some(existing) = find_twin(&parent, &name)? {
                // A folder an earlier run of this job started copying the
                // tree into: carry on there instead of starting over.
                if self.started_copy(&from, &existing) {
                    return self.copy_tree(&from, &existing, mode, item, renamed, progress);
                }
                if let Some(skip) = taken(existing, &mut n, &mut name) {
                    return Ok(skip);
                }
                continue;
            }
            if rename {
                match self.rename_dir_into(&from, &candidate, item)? {
                    DirRenamed::Done => {
                        return Ok(DirOutcome::Moved {
                            to: candidate,
                            renamed,
                        })
                    }
                    DirRenamed::Taken => {
                        if let Some(skip) = taken(candidate, &mut n, &mut name) {
                            return Ok(skip);
                        }
                        continue;
                    }
                    DirRenamed::CrossDevice => {
                        rename = false;
                        continue;
                    }
                }
            }
            // The top folder is created exclusively: an existing one is
            // never merged into.
            self.still_there()?;
            self.append_entry(candidate.clone(), Op::DirCreated, None, None, item)?;
            match fs::create_dir(&candidate) {
                Ok(()) => {
                    self.changes += 1;
                    remove_apple_doubles(std::slice::from_ref(&candidate));
                    return self.copy_tree(&from, &candidate, mode, item, renamed, progress);
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    if let Some(skip) = taken(candidate, &mut n, &mut name) {
                        return Ok(skip);
                    }
                }
                Err(e) => return Err(map_io(e, &candidate)),
            }
        }
    }

    /// Journals the folder move (with the tree's fingerprint, so undo can
    /// tell the folder is still the one moved), then renames without
    /// replacing or merging.
    fn rename_dir_into(
        &mut self,
        from: &Path,
        to: &Path,
        item: Option<usize>,
    ) -> Result<DirRenamed, WriteError> {
        let fp = dir_fingerprint(from).map_err(|e| map_io(e, from))?;
        self.append_entry(
            to.to_path_buf(),
            Op::DirMoved {
                from: from.to_path_buf(),
            },
            None,
            Some(fp),
            item,
        )?;
        let result = match fault(CopyStage::Rename, from) {
            Some(e) => Err(e),
            None => rename_dir_noclobber(from, to),
        };
        match result {
            Ok(()) => {
                self.changes += 1;
                Ok(DirRenamed::Done)
            }
            Err(e) if is_cross_device(&e) => Ok(DirRenamed::CrossDevice),
            Err(e) => {
                self.append_not_moved(to, item);
                if e.kind() == ErrorKind::AlreadyExists {
                    return Ok(DirRenamed::Taken);
                }
                Err(map_io(e, from))
            }
        }
    }

    /// Whether an earlier run of this job created `existing` and copied
    /// files of `from` into it.
    fn started_copy(&self, from: &Path, existing: &Path) -> bool {
        if !self.prior_dirs.contains(existing) {
            return false;
        }
        // Stopped before its first file: only folders are in it.
        if list_tree(existing).is_ok_and(|t| t.files.is_empty()) {
            return true;
        }
        self.prior_copies
            .iter()
            .any(|(target, (source, _))| target.starts_with(existing) && source.starts_with(from))
    }

    /// Copies the tree `from` into the folder `top` (created by this job),
    /// then, for a move, deletes the sources. A failure that pauses the job
    /// (a full or read-only target) keeps the verified copies for the
    /// resume; any other failure removes the copies and folders this item
    /// made, so no half game is left in the library. The sources are never
    /// touched before every file is verified.
    fn copy_tree(
        &mut self,
        from: &Path,
        top: &Path,
        mode: Mode,
        item: Option<usize>,
        renamed: bool,
        progress: &mut dyn FnMut(u64),
    ) -> Result<DirOutcome, WriteError> {
        let mut tree = match list_tree(from) {
            Ok(tree) => tree,
            Err(e) => {
                // Refused before a byte was copied: the folder this item
                // just made goes too (only while it is still empty).
                let empty = Tree {
                    dirs: Vec::new(),
                    files: Vec::new(),
                };
                roll_back_tree(top, &empty.dirs, &[], &self.job);
                return Err(e);
            }
        };
        let mut copied: Vec<CopiedFile> = Vec::new();
        let mut dirs = tree.dirs.clone();
        let result = (|| {
            for _ in 0..TRIES {
                self.copy_files(from, top, &tree, mode, item, progress, &mut copied)?;
                if mode == Mode::Copy {
                    return Ok(());
                }
                // A save written or made since is copied again.
                let now = list_tree(from)?;
                dirs.extend(now.dirs.iter().filter(|d| !tree.dirs.contains(d)).cloned());
                let (kept, stale): (Vec<_>, Vec<_>) =
                    copied.drain(..).partition(|c| c.seen.still(&c.source));
                copied = kept;
                for file in &stale {
                    self.drop_stale(&file.target, &file.fp, item)?;
                }
                let known: HashSet<&Path> = copied.iter().map(|c| c.source.as_path()).collect();
                let new = now
                    .files
                    .iter()
                    .any(|(rel, _)| !known.contains(from.join(rel).as_path()));
                if stale.is_empty() && !new {
                    return Ok(());
                }
                tree = now;
            }
            Err(keeps_changing(from))
        })();
        if let Err(e) = result {
            let e = match e {
                WriteError::Io(io) => map_io(io, top),
                other => other,
            };
            // A disk that left still has what was copied to it.
            self.still_there()?;
            if !matches!(e, WriteError::DiskFull | WriteError::Denied(_)) {
                roll_back_tree(top, &dirs, &copied, &self.job);
                self.still_there()?;
                for file in &copied {
                    let gone = fs::symlink_metadata(&file.target)
                        .is_err_and(|e| e.kind() == ErrorKind::NotFound);
                    if gone {
                        self.append_not_moved(&file.target, item);
                    }
                }
            }
            return Err(e);
        }
        let to = top.to_path_buf();
        if mode == Mode::Copy {
            return Ok(DirOutcome::Copied { to, renamed });
        }
        let mut kept = false;
        let held = self.held_open(copied.iter().map(|c| c.source.as_path()));
        for file in &copied {
            self.still_there()?;
            let source = &file.source;
            let deleted = match held {
                true => Err(io::Error::from(ErrorKind::ResourceBusy)),
                false => self.remove_original(source, &file.seen).and_then(|done| {
                    let stays = || io::Error::from(ErrorKind::ResourceBusy);
                    (done == Removed::Yes).then_some(()).ok_or_else(stays)
                }),
            };
            let gone = |e: &io::Error| {
                e.kind() == ErrorKind::NotFound
                    && fs::symlink_metadata(source).is_err_and(|e| e.kind() == ErrorKind::NotFound)
            };
            if deleted.is_err_and(|e| !gone(&e)) {
                self.still_there()?;
                kept = true;
                // Both exist now: undo removes the copy, never the source.
                let op = Op::Copied {
                    from: source.clone(),
                };
                self.append_entry(file.target.clone(), op, None, Some(file.fp), item)?;
            }
        }
        // Deepest first; known junk goes, anything else keeps its folder.
        dirs.sort();
        for rel in dirs.iter().rev().chain([&PathBuf::new()]) {
            let dir = from.join(rel);
            remove_junk_in(&dir);
            if noclobber::remove_dir(&dir).is_err() {
                kept = true;
            }
        }
        if !kept {
            remove_apple_doubles(&[from.to_path_buf()]);
            Ok(DirOutcome::Moved { to, renamed })
        } else {
            self.still_there()?;
            Ok(DirOutcome::CopiedNotRemoved { to, renamed })
        }
    }

    /// Step one of [`Writer::copy_tree`]: the folders, then every file
    /// streamed and verified, each journaled before and after. A file an
    /// earlier run finished (journaled, still as it left it) is not copied
    /// again.
    #[allow(clippy::too_many_arguments)]
    fn copy_files(
        &mut self,
        from: &Path,
        top: &Path,
        tree: &Tree,
        mode: Mode,
        item: Option<usize>,
        progress: &mut dyn FnMut(u64),
        copied: &mut Vec<CopiedFile>,
    ) -> Result<(), WriteError> {
        progress(0);
        for rel in &tree.dirs {
            self.ensure_dir(&top.join(rel))?;
        }
        let mut done = 0u64;
        let known: HashSet<PathBuf> = copied.iter().map(|c| c.source.clone()).collect();
        for (rel, len) in &tree.files {
            let source = from.join(rel);
            let target = top.join(rel);
            if known.contains(&source) {
                done = done.saturating_add(*len);
                continue;
            }
            let op = || match mode {
                Mode::Move => Op::Moved {
                    from: source.clone(),
                    via: Via::Copy,
                },
                Mode::Copy => Op::Copied {
                    from: source.clone(),
                },
            };
            let (fp, seen) = match self.earlier_copy(&source, &target, op(), item)? {
                Some(copy) => copy,
                None => {
                    self.append_entry(target.clone(), op(), None, None, item)?;
                    let prefix = format!(".coverly-{}-", self.job);
                    let (fp, seen) = stream_copy_with(
                        &source,
                        &target,
                        &self.job,
                        &prefix,
                        &mut self.counter,
                        false,
                        &mut |n| progress(done + n),
                    )?;
                    self.kept_on_its_disk(&target, &seen)?;
                    self.changes += 1;
                    self.append_entry(target.clone(), op(), None, Some(fp), item)?;
                    (fp, seen)
                }
            };
            copied.push(CopiedFile {
                source,
                target,
                fp,
                seen,
            });
            done = done.saturating_add(*len);
            progress(done);
        }
        Ok(())
    }

    /// The fingerprint of `target` when an earlier run of the job already
    /// copied `source` there: journaled finished and unchanged, or (a stop
    /// between the rename into place and its journal line) the same size,
    /// time and CRC-32 as the source, which is then journaled finished.
    fn earlier_copy(
        &mut self,
        source: &Path,
        target: &Path,
        op: Op,
        item: Option<usize>,
    ) -> Result<Option<(Fingerprint, Seen)>, WriteError> {
        let Some((from, fp)) = self.prior_copies.get(target).cloned() else {
            return Ok(None);
        };
        if from != source {
            return Ok(None);
        }
        let began = SystemTime::now();
        let Some((len, mtime)) = Seen::before(source) else {
            return Ok(None);
        };
        let seen = |crc32| Seen {
            len,
            mtime_ns: mtime,
            crc32,
            fresh: Seen::is_fresh(mtime, began),
        };
        // Equal in size and time is not enough: the source is deleted on
        // the strength of this copy.
        if let Some(fp) = fp {
            if file_matches_fp(target, &fp) {
                let (crc, there) = (crc_of(source)?, crc_of(target)?);
                if crc == there {
                    return Ok(Some((fp, seen(crc))));
                }
                // Written since the job stopped: both stay, and the user says.
                return Ok(None);
            }
        }
        let (Ok(t), Ok(s)) = (fs::symlink_metadata(target), fs::symlink_metadata(source)) else {
            return Ok(None);
        };
        let same = t.file_type().is_file()
            && t.len() == s.len()
            && matches!((t.modified(), s.modified()), (Ok(a), Ok(b)) if same_mtime(mtime_ns(a), mtime_ns(b)));
        let crc = if same { Some(crc_of(target)?) } else { None };
        let Some(crc) = crc.filter(|crc| crc_of(source).is_ok_and(|s| s == *crc)) else {
            // Not the job's copy (or torn): never overwritten.
            return Err(WriteError::Io(io::Error::from(ErrorKind::AlreadyExists)));
        };
        let fp = fingerprint(&t, Some(crc));
        self.append_entry(target.to_path_buf(), op, None, Some(fp), item)?;
        Ok(Some((fp, seen(crc))))
    }
}

impl Writer {
    /// The copy at `target` goes: its source was written after it was read,
    /// and is copied again.
    fn drop_stale(
        &mut self,
        target: &Path,
        fp: &Fingerprint,
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        self.still_there()?;
        if take_back(target, &self.job, |copy| copy.is_what(fp))? {
            self.append_not_moved(target, item);
        }
        Ok(())
    }
}

enum DirRenamed {
    Done,
    /// The name was taken meanwhile: nothing moved.
    Taken,
    /// The folders are on two volumes after all: copy instead.
    CrossDevice,
}

fn not_a_folder(path: &Path) -> WriteError {
    WriteError::Io(io::Error::new(
        ErrorKind::InvalidInput,
        format!("not a folder: {}", path.display()),
    ))
}

/// Files the OS leaves in folders, never copied and deleted with the
/// folder: Finder's `.DS_Store`, AppleDouble `._*`, Windows' `Thumbs.db`
/// and `desktop.ini`.
pub(crate) fn is_junk_name(name: &str) -> bool {
    name == ".DS_Store"
        || name.starts_with("._")
        || name.eq_ignore_ascii_case("Thumbs.db")
        || name.eq_ignore_ascii_case("desktop.ini")
}

/// A folder's contents by metadata only, relative to it, in name order
/// (pre-order): folders and the regular files to copy with their sizes.
/// Junk is left out.
struct Tree {
    dirs: Vec<PathBuf>,
    files: Vec<(PathBuf, u64)>,
}

/// The names in `dir`. The standard library panics when it cannot close a
/// folder it listed, which is what happens when the disk leaves meanwhile:
/// that one is left open, and the error is the one of a disk that is gone.
pub(super) fn names_in(dir: &Path) -> io::Result<Vec<std::ffi::OsString>> {
    let mut listing = std::mem::ManuallyDrop::new(fs::read_dir(dir)?);
    let mut names = Vec::new();
    let mut failed = None;
    for entry in listing.by_ref() {
        match entry {
            Ok(entry) => names.push(entry.file_name()),
            Err(e) => {
                failed = Some(e);
                break;
            }
        }
    }
    let there = match failed {
        Some(e) => Err(e),
        None => fs::metadata(dir).map(|_| ()),
    };
    there?;
    let closed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        drop(std::mem::ManuallyDrop::into_inner(listing));
    }));
    closed.map_err(|_| io::Error::from(ErrorKind::NotFound))?;
    Ok(names)
}

/// Lists `root` with `symlink_metadata` (no link followed). A symlink or
/// anything but a file or a folder inside refuses the whole tree before
/// anything is written: a rename would move the link, a copy would not
/// follow it.
fn list_tree(root: &Path) -> Result<Tree, WriteError> {
    let mut tree = Tree {
        dirs: Vec::new(),
        files: Vec::new(),
    };
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let dir = root.join(&rel);
        let mut names: Vec<(String, fs::Metadata)> = Vec::new();
        for name in names_in(&dir).map_err(|e| map_io(e, &dir))? {
            let path = dir.join(&name);
            let Some(name) = name.to_str() else {
                return Err(WriteError::NameInvalid(path.display().to_string()));
            };
            let meta = fs::symlink_metadata(&path).map_err(|e| map_io(e, &path))?;
            names.push((name.to_string(), meta));
        }
        names.sort_by(|a, b| a.0.cmp(&b.0));
        let mut subdirs = Vec::new();
        for (name, meta) in names {
            let child = rel.join(&name);
            let kind = meta.file_type();
            if kind.is_dir() {
                tree.dirs.push(child.clone());
                subdirs.push(child);
            } else if kind.is_file() {
                if !is_junk_name(&name) {
                    tree.files.push((child, meta.len()));
                }
            } else {
                return Err(WriteError::NotAFile(root.join(child)));
            }
        }
        // Reversed onto the stack, so folders come out in name order.
        stack.extend(subdirs.into_iter().rev());
    }
    Ok(tree)
}

/// Removes what one failed folder copy made: each copied file still as it
/// left it, then the folders bottom-up when empty (best effort; the
/// journal still lets undo finish the job).
/// A copy whose source is gone is the only one left: it stays.
fn roll_back_tree(top: &Path, dirs: &[PathBuf], copied: &[CopiedFile], job: &str) {
    for CopiedFile {
        source, target, fp, ..
    } in copied
    {
        if fs::symlink_metadata(source).is_ok() {
            let _ = take_back(target, job, |copy| copy.is_what(fp));
        }
    }
    let mut dirs: Vec<&PathBuf> = dirs.iter().collect();
    dirs.sort();
    let whole = PathBuf::new();
    for rel in dirs.into_iter().rev().chain([&whole]) {
        let dir = top.join(rel);
        remove_junk_in(&dir);
        if noclobber::remove_dir(&dir).is_ok() {
            remove_apple_doubles(&[dir]);
        }
    }
}

/// Deletes the junk files directly in `dir` when nothing else is in it,
/// best effort: a folder that stays keeps its litter, since an
/// AppleDouble `._x` there is the metadata of a file `x` that stays.
fn remove_junk_in(dir: &Path) {
    let Ok(names) = names_in(dir) else {
        return;
    };
    let mut junk = Vec::new();
    for name in names {
        let path = dir.join(&name);
        let is_junk = name.to_str().is_some_and(is_junk_name)
            && fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
        if !is_junk {
            return;
        }
        junk.push(path);
    }
    for path in junk {
        let _ = noclobber::remove_file(&path);
    }
}

/// What a folder's tree looks like, by metadata only: the bytes of its
/// regular files and the newest modification time among them (junk left
/// out). A rename keeps both; undo of a folder move checks them.
pub(super) fn dir_fingerprint(root: &Path) -> io::Result<Fingerprint> {
    let mut size = 0u64;
    let mut newest = i64::MIN;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for name in names_in(&dir)? {
            let path = dir.join(&name);
            let meta = fs::symlink_metadata(&path)?;
            if meta.is_dir() {
                stack.push(path);
            } else if meta.file_type().is_file() && !name.to_str().is_some_and(is_junk_name) {
                size = size.saturating_add(meta.len());
                newest = newest.max(meta.modified().map_or(0, mtime_ns));
            }
        }
    }
    Ok(Fingerprint {
        size,
        mtime_ns: if newest == i64::MIN { 0 } else { newest },
        crc32: None,
    })
}

/// Whether the tree at `root` still has the fingerprint `fp` (sizes
/// exactly, the newest time within what the volume stores).
pub(super) fn dir_matches_fp(root: &Path, fp: &Fingerprint) -> bool {
    dir_fingerprint(root)
        .is_ok_and(|now| now.size == fp.size && same_mtime(now.mtime_ns, fp.mtime_ns))
}

/// `"{name} ({n})"`, or before a short suffix such as `.ps3` or `.nsp`
/// (`"Game (2).ps3"`): 1–8 ASCII letters or digits with at least one
/// letter. A dot in a title (`Super Mario Bros. 3`) is not a suffix.
pub(super) fn numbered_dir(name: &str, n: u32) -> String {
    let suffix = name.rfind('.').filter(|&i| i > 0).filter(|&i| {
        let ext = &name[i + 1..];
        (1..=8).contains(&ext.len())
            && ext.bytes().all(|b| b.is_ascii_alphanumeric())
            && ext.bytes().any(|b| b.is_ascii_alphabetic())
    });
    match suffix {
        Some(i) => format!("{} ({n}){}", &name[..i], &name[i..]),
        None => format!("{name} ({n})"),
    }
}

/// Deletes the temp files of job `job` (`.coverly-<job>-<n>.tmp`) and
/// their AppleDouble sidecars directly in `dirs`, best effort.
pub(super) fn clean_job_temps(job: &str, dirs: &[PathBuf]) {
    for dir in dirs {
        let Ok(read) = fs::read_dir(dir) else {
            continue;
        };
        for entry in read.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let ours = is_job_temp(job, name);
            let path = entry.path();
            if ours && fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_file()) {
                let _ = noclobber::remove_file(&path);
                remove_apple_doubles(&[path]);
            }
        }
    }
}

/// Copies `from` to `to` through a temp file next to `to` named
/// `<tmp_prefix><n>.tmp` (`n` from `counter`): CRC-32 while copying,
/// fsync, the source's modification time, a no-clobber rename into place,
/// then a re-read that must give the same CRC. On any error nothing is
/// left at `to` or in the temp file. `AlreadyExists` means `to` was taken
/// meanwhile. `list_target: false` skips listing `to`'s folder for case
/// twins (the caller's directory index checked it). What it returns says
/// whether `from` was written since: ask it right before deleting it.
pub(super) fn stream_copy(
    from: &Path,
    to: &Path,
    job: &str,
    tmp_prefix: &str,
    counter: &mut u32,
    list_target: bool,
) -> Result<(Fingerprint, Seen), WriteError> {
    stream_copy_with(from, to, job, tmp_prefix, counter, list_target, &mut |_| {})
}

/// [`stream_copy`], telling `progress` the bytes copied so far after each
/// chunk, and what the source was. One written meanwhile is copied again,
/// up to [`TRIES`] times.
fn stream_copy_with(
    from: &Path,
    to: &Path,
    job: &str,
    tmp_prefix: &str,
    counter: &mut u32,
    list_target: bool,
    progress: &mut dyn FnMut(u64),
) -> Result<(Fingerprint, Seen), WriteError> {
    for _ in 0..TRIES {
        let (fp, seen) = stream_copy_once(from, to, tmp_prefix, counter, list_target, progress)?;
        if seen.still(from) {
            return Ok((fp, seen));
        }
        // A save written there too is not the copy: both stay.
        if !take_back(to, job, |copy| copy.same_bytes(&seen))? {
            break;
        }
    }
    Err(keeps_changing(from))
}

fn stream_copy_once(
    from: &Path,
    to: &Path,
    tmp_prefix: &str,
    counter: &mut u32,
    list_target: bool,
    progress: &mut dyn FnMut(u64),
) -> Result<(Fingerprint, Seen), WriteError> {
    let dir = to
        .parent()
        .ok_or_else(|| WriteError::OutsideRoot(to.to_path_buf()))?;
    let source = File::open(from).map_err(|e| map_io(e, from))?;
    // A crash (or an earlier run of a resumed job) can leave a temp
    // file with the next name behind: skip past it.
    let (tmp, file) = loop {
        let tmp = dir.join(format!("{tmp_prefix}{counter}.tmp"));
        *counter = counter.wrapping_add(1);
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(map_io(e, to)),
        }
    };
    copy_through(source, from, tmp, file, to, list_target, progress)
}

/// The body of [`stream_copy`] once the source is open and the temp file
/// `tmp` is created (`file`): streams the bytes with their CRC-32, keeps
/// the source's modification time, fsyncs, reads the temp again to verify
/// the CRC and renames it to `to` without replacing anything. On any error
/// `to` is as it was and nothing is left at `tmp`.
fn copy_through(
    mut source: File,
    from: &Path,
    tmp: PathBuf,
    mut file: File,
    to: &Path,
    list_target: bool,
    progress: &mut dyn FnMut(u64),
) -> Result<(Fingerprint, Seen), WriteError> {
    let copied = (|| {
        let began = SystemTime::now();
        let modified = source
            .metadata()
            .and_then(|m| m.modified())
            .map_err(|e| map_io(e, from))?;
        let mut hasher = crc32fast::Hasher::new();
        let mut buf = vec![0u8; CHUNK];
        let mut total = 0u64;
        loop {
            let n = match source.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(map_io(e, from)),
            };
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| map_io(e, to))?;
            total = total.saturating_add(n as u64);
            progress(total);
        }
        file.set_modified(modified).map_err(|e| map_io(e, to))?;
        file.sync_all().map_err(|e| map_io(e, to))?;
        Ok(Seen {
            len: total,
            mtime_ns: mtime_ns(modified),
            crc32: hasher.finalize(),
            fresh: Seen::is_fresh(mtime_ns(modified), began),
        })
    })();
    drop(file);
    // Read again before it has its name: from then on a game may save
    // over it, and a copy that is wrong was never there.
    let named = copied.and_then(|seen| {
        let again = match fault(CopyStage::Verify, to) {
            Some(e) => return Err(WriteError::Io(e)),
            None => crc_of(&tmp)?,
        };
        if again != seen.crc32 {
            return Err(WriteError::Io(io::Error::new(
                ErrorKind::InvalidData,
                "copy verification failed",
            )));
        }
        let meta = fs::metadata(&tmp).map_err(|e| map_io(e, to))?;
        let fp = fingerprint(&meta, Some(seen.crc32));
        let renamed = if list_target {
            rename_noclobber(&tmp, to)
        } else {
            rename_noclobber_indexed(&tmp, to)
        };
        renamed.map(|()| (fp, seen)).map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists => WriteError::Io(e),
            _ => map_io(e, to),
        })
    });
    let done = match named {
        Ok(done) => done,
        Err(e) => {
            let _ = noclobber::remove_file(&tmp);
            remove_apple_doubles(&[tmp]);
            return Err(e);
        }
    };
    remove_apple_doubles(&[tmp]);
    // `to` is new: its sidecar (if the volume made one) is ours.
    remove_apple_doubles(&[to.to_path_buf()]);
    Ok(done)
}

/// Opens `from` for reading without following a final symlink
/// (`O_NOFOLLOW` on Unix, the reparse point itself on Windows) and
/// without blocking on a FIFO (`O_NONBLOCK`), then checks the open handle
/// is a regular file: the path may have been swapped since it was checked.
fn open_source(from: &Path) -> Result<File, WriteError> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = opts.open(from).map_err(|e| {
        #[cfg(unix)]
        if e.raw_os_error() == Some(libc::ELOOP) {
            return WriteError::NotAFile(from.to_path_buf());
        }
        map_io(e, from)
    })?;
    let meta = file.metadata().map_err(|e| map_io(e, from))?;
    if !meta.file_type().is_file() {
        return Err(WriteError::NotAFile(from.to_path_buf()));
    }
    Ok(file)
}

enum Renamed {
    Done(MoveOutcome),
    /// The source is on another volume after all: copy instead.
    CrossDevice,
}

fn too_many_collisions(dir: &Path, name: &str) -> WriteError {
    WriteError::Io(io::Error::new(
        ErrorKind::AlreadyExists,
        format!("no free name for {name} in {}", dir.display()),
    ))
}

/// Whether `a` and `b` name the same directory entry: the same file in
/// the same folder (a hard link elsewhere is another entry). The folders
/// are compared through links: a system folder may be one.
pub(crate) fn same_entry(a: &Path, b: &Path) -> bool {
    let (Some(pa), Some(pb)) = (a.parent(), b.parent()) else {
        return false;
    };
    let (Some(na), Some(nb)) = (
        a.file_name().and_then(|n| n.to_str()),
        b.file_name().and_then(|n| n.to_str()),
    ) else {
        return false;
    };
    name_key(na) == name_key(nb) && same_folder(pa, pb) && same_file(a, b)
}

/// Whether two existing paths lead to the same folder, links followed.
pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y || same_file(&x, &y),
        _ => false,
    }
}

/// Whether two existing paths are the same file (or folder) on disk.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!(
            (fs::symlink_metadata(a), fs::symlink_metadata(b)),
            (Ok(x), Ok(y)) if x.dev() == y.dev() && x.ino() == y.ino()
        )
    }
    #[cfg(not(unix))]
    {
        matches!(
            (fs::canonicalize(a), fs::canonicalize(b)),
            (Ok(x), Ok(y)) if x == y
        )
    }
}

/// CRC-32 of the file at `path`, read in 1 MiB chunks.
pub(crate) fn crc_of(path: &Path) -> Result<u32, WriteError> {
    let mut file = File::open(path).map_err(|e| map_io(e, path))?;
    let mut hasher = crc32fast::Hasher::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        match file.read(&mut buf) {
            Ok(0) => return Ok(hasher.finalize()),
            Ok(n) => hasher.update(&buf[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(map_io(e, path)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_names_keep_the_extension() {
        assert_eq!(numbered("Tetris.gb", 2), "Tetris (2).gb");
        assert_eq!(
            numbered("Tetris (JUE) [!].gb", 3),
            "Tetris (JUE) [!] (3).gb"
        );
        assert_eq!(numbered("README", 2), "README (2)");
        assert_eq!(numbered(".hidden", 2), ".hidden (2)");
    }

    #[test]
    fn numbered_folders_go_before_a_short_suffix_only() {
        assert_eq!(numbered_dir("Zelda", 2), "Zelda (2)");
        assert_eq!(numbered_dir("Game.ps3", 2), "Game (2).ps3");
        assert_eq!(numbered_dir("Mario.gbdir", 3), "Mario (3).gbdir");
        assert_eq!(
            numbered_dir("Super Mario Bros. 3", 2),
            "Super Mario Bros. 3 (2)"
        );
        assert_eq!(numbered_dir("Vol.2", 2), "Vol.2 (2)");
        assert_eq!(numbered_dir(".hidden", 2), ".hidden (2)");
    }

    #[test]
    fn junk_names_are_the_os_litter_only() {
        for junk in [
            ".DS_Store",
            "._a.bin",
            "Thumbs.db",
            "desktop.ini",
            "DESKTOP.INI",
        ] {
            assert!(is_junk_name(junk), "{junk}");
        }
        for kept in ["a.bin", "DS_Store", "thumbs.dbx", "PARAM.SFO"] {
            assert!(!is_junk_name(kept), "{kept}");
        }
    }

    #[test]
    fn mtimes_before_the_epoch_are_negative() {
        // 500 ns: a whole number of Windows' 100 ns ticks.
        let t = UNIX_EPOCH - std::time::Duration::from_nanos(500);
        assert_eq!(mtime_ns(t), -500);
        assert_eq!(
            mtime_ns(UNIX_EPOCH + std::time::Duration::from_secs(1)),
            1_000_000_000
        );
    }
}
