//! Undo of the organise ops of a journal (spec §10): moved files go back
//! where they came from, copies and the folders the job created are
//! removed, and manual identities follow the files back. Nothing is ever
//! replaced: a source that is taken again keeps its file and the moved
//! copy stays (`skipped_occupied`); a target changed after the job stays
//! too (`skipped_modified`). Whole files are only read when a CRC must
//! decide: a changed mtime, two files that may be the same copy, or a copy
//! about to leave, which another file of its size and date may be by now.
//!
//! Extracted items (archives spec §9.2): every archive the job sent to
//! the Trash is brought back first ([`restore_archives`]); an archive
//! that cannot come back keeps its extracted files (the only copy of the
//! game left). Extracted files are then deleted when they still match
//! the job's fingerprint, or, for an intent never completed, when their
//! size and a full CRC-32 re-read equal what the archive lists.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use super::beside::{self, is_save_of, is_unchanged};
use super::in_use::{is_open, open_among};
use super::noclobber::{self, is_cross_device, rename_dir_noclobber, with_sharing_retries};
use super::transfer::{
    clean_job_temps, crc_of, dir_matches_fp, fault, is_junk_name, keeps_changing, mtime_ns,
    put_asides_back, remove_unwritten, same_entry, stream_copy, take_back, Removed, Seen, TRIES,
};
use super::trash::TrashBackend;
use super::undo_log::{brought_back, UndoLog, Unmade};
use super::{
    absolute_from, apple_double, create_dirs, ensure_within, find_twin, is_another_file,
    is_disk_gone, is_job_temp, map_io, name_key, remove_apple_doubles, rename_noclobber_indexed,
    CopyStage, Disks, Fingerprint, Line, Op, UndoReport, Via, WriteError,
};
use crate::art::choices::{ArtChoices, CHOICES_FILE};
use crate::dedupe::saves::is_save_name;
use crate::identify::overrides::{Overrides, OVERRIDES_FILE};

/// How deep an emptied folder is searched for leftovers before it counts
/// as holding the user's things.
const LITTER_DEPTH: u32 = 8;

/// What one organise undo needs besides the entry.
pub(super) struct Ctx<'a> {
    pub root: &'a Path,
    pub source_root: &'a Path,
    /// The disks of those folders, as the undo found them.
    pub disks: &'a Disks,
    /// Emulator data folders the job could write into (header, D17).
    pub extra_roots: &'a [PathBuf],
    /// Where the rekeyed identities and art choices live (the job data
    /// folder unless the journal header names another).
    pub overrides_dir: &'a Path,
    pub job: &'a str,
    /// Temp file counter of the copies back across volumes.
    pub counter: u32,
    /// Rekeyed manual identities (`from`, `to`), restored once every file
    /// had its chance to go back (see [`restore_overrides`]).
    pub overrides: Vec<(PathBuf, PathBuf)>,
    /// Art choices rekeyed by the job, put back like `overrides`.
    pub choices: Vec<(PathBuf, PathBuf)>,
    /// Archives that could not be brought back, and their plan items:
    /// what was extracted from them stays.
    pub lost_archives: HashSet<PathBuf>,
    pub lost_items: HashSet<usize>,
    /// Extraction temps whose intent is settled by a later line (a
    /// completion or a rollback), so the intent itself decides nothing.
    pub settled_temps: HashSet<String>,
    /// Items no file of which goes back ([`items_that_stay`]), by what was
    /// found before anything did and right before the turn of each one.
    pub staying: HashMap<usize, Stay>,
    /// The lines that announce what did not happen, or that an earlier
    /// line undoes, by their place in the journal.
    pub unmade: HashMap<usize, Unmade>,
    /// A file at the target of the line being undone that looks like the
    /// job's is the job's: a rename without its source's number cannot say.
    pub sure: bool,
    /// Where the journals are.
    pub data_dir: &'a Path,
    /// The number of what the line being undone renamed.
    pub ino: Option<u64>,
    /// What goes back, for the library (imports and moves only).
    pub log: Option<UndoLog>,
    /// What could not be undone, and why ([`Ctx::leave`]).
    pub left: Vec<(PathBuf, String)>,
    /// The first of `left`, while each of them only lacked leave to write.
    pub denied: Option<PathBuf>,
    /// Items one file of which could not go back while the others were still
    /// where the job put them: they wait with it.
    pub held: HashSet<usize>,
    /// Items with a file back at its old place.
    pub returned: HashSet<usize>,
    /// The files that a program has open.
    pub open: Vec<PathBuf>,
}

impl Ctx<'_> {
    /// `e` stopped the undo of `target`. One file that fails stays, and is
    /// named, and the others go back; an error of the whole disk (it left,
    /// is full or takes no writes) or of the journal stops the undo.
    pub fn leave(&mut self, target: PathBuf, e: WriteError) -> Result<(), WriteError> {
        self.disks.still_there()?;
        let of_the_file = match &e {
            WriteError::Io(_) => !is_disk_gone(&e),
            WriteError::CrossDevice(_) | WriteError::InUse(_) => true,
            // A locked file, or a disk that takes no writes.
            WriteError::Denied(_) => {
                let ends = [self.root, self.source_root].into_iter();
                (ends.chain(self.extra_roots.iter().map(PathBuf::as_path)))
                    .filter(|dir| dir.is_dir())
                    .all(|dir| takes_writes(dir, self.job))
            }
            _ => false,
        };
        if !of_the_file {
            return Err(e);
        }
        self.denied = match (&e, self.left.is_empty()) {
            (WriteError::Denied(at), true) => Some(at.clone()),
            (WriteError::Denied(_), false) => self.denied.take(),
            _ => None,
        };
        let why = match e {
            WriteError::InUse(open) => {
                self.has_open(open);
                "open in another program: close it".into()
            }
            e => e.to_string(),
        };
        self.left.push((target, why));
        Ok(())
    }

    /// Whether the undo of `target` already failed: its older lines wait too.
    pub fn is_left(&self, target: &Path) -> bool {
        self.left.iter().any(|(path, _)| path == target)
    }

    /// A program has `file` open.
    pub fn has_open(&mut self, file: PathBuf) {
        if !self.open.contains(&file) {
            self.open.push(file);
        }
    }

    /// A game of the library is never split by a file that fails: while no
    /// other file of its item went back, they all wait for the next undo.
    pub fn hold(&mut self, item: Option<usize>, old_place: Option<&Path>) {
        let back = old_place.is_some_and(|p| fs::symlink_metadata(p).is_ok());
        if let Some(item) = item.filter(|i| {
            let waits = self.returned.contains(i) || self.staying.contains_key(i);
            self.log.is_some() && !waits
        }) {
            if !back {
                self.held.insert(item);
            }
        }
    }
}

/// Whether files can be made in `dir`. Windows only says so when asked for
/// one.
fn takes_writes(dir: &Path, job: &str) -> bool {
    if !cfg!(windows) {
        return crate::organize::plan::dir_writable(dir);
    }
    let probe = dir.join(format!(".coverly-{job}-0.tmp"));
    let made = fs::File::create_new(&probe);
    let takes = !matches!(&made, Err(e) if e.kind() != ErrorKind::AlreadyExists);
    if made.is_ok() {
        drop(made);
        let _ = noclobber::remove_file(&probe);
    }
    takes
}

/// Why no file of an item goes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stay {
    /// Another file has the old place of one of its files.
    Taken,
    /// One of its files changed where the job put it (a save, once the
    /// game was played there).
    Changed,
    /// A program has one of its files open: the next undo brings it back.
    Open,
}

/// Whether `op` is one of the organise ops this module undoes.
pub(super) fn is_organize_op(op: &Op) -> bool {
    matches!(
        op,
        Op::Moved { .. }
            | Op::Copied { .. }
            | Op::DirCreated
            | Op::DirMoved { .. }
            | Op::OverrideMoved { .. }
            | Op::ChoiceMoved { .. }
            | Op::Extracted { .. }
            | Op::RolledBack { .. }
            | Op::ArchiveTrash { .. }
            | Op::ArchiveTrashed { .. }
            | Op::ArchiveKept { .. }
            | Op::DirRemoved
            | Op::CopiedIn { .. }
    )
}

/// What is at `target` is another game of the same size and time as the one
/// that a library import or move, now undone, renamed there as number
/// `ino`. One that the undo of a later job brought back by copy has a new
/// number, and its log says so.
fn is_twin(ctx: &Ctx<'_>, target: &Path, ino: Option<u64>) -> bool {
    ctx.log.is_some() && is_another_file(target, ino) && !brought_back(ctx.data_dir, target)
}

/// Undoes one organise entry.
pub(super) fn undo_entry(
    ctx: &mut Ctx<'_>,
    target: PathBuf,
    op: Op,
    fp: Option<Fingerprint>,
    item: Option<usize>,
    report: &mut UndoReport,
) -> Result<(), WriteError> {
    match op {
        Op::OverrideMoved { from, to } => {
            ctx.overrides.push((from, to));
            Ok(())
        }
        Op::ChoiceMoved { from, to } => {
            ctx.choices.push((from, to));
            Ok(())
        }
        Op::DirCreated => {
            remove_created_dir(ctx, &target, report);
            Ok(())
        }
        Op::Moved { from, via } => {
            let named = target;
            let target = within_either(ctx, &named)?;
            let from = source_path(ctx.source_root, &from)?;
            match item.and_then(|i| ctx.staying.get(&i)).copied() {
                Some(Stay::Open) => return wait_for_it(ctx, named, &target),
                Some(why) => return keep_moved(ctx, &target, &from, fp, why, report),
                None => {}
            }
            match fp {
                Some(fp) => undo_move(ctx, &target, &from, via, &fp, report),
                None => undo_intent(ctx, &target, &from, true, report),
            }
        }
        Op::DirMoved { from } => {
            let target = within_either(ctx, &target)?;
            let from = source_path(ctx.source_root, &from)?;
            undo_dir_move(ctx, &target, &from, fp, report)
        }
        Op::Copied { from } => {
            let target = within_either(ctx, &target)?;
            let from = source_path(ctx.source_root, &from)?;
            match fp {
                Some(fp) => undo_copy(ctx, &target, &fp, report),
                None => undo_intent(ctx, &target, &from, false, report),
            }
        }
        Op::DirRemoved => {
            let target = within_either(ctx, &target)?;
            undo_dir_removed(&target, report)
        }
        Op::CopiedIn { from, temp } => {
            // `from` is never opened here: only its metadata is read.
            let target = within_either(ctx, &target)?;
            match fp {
                Some(fp) => {
                    ctx.settled_temps.insert(temp);
                    if !source_still_there(&from, &fp) {
                        // The copy is the only one left: never deleted.
                        if fs::symlink_metadata(&target).is_ok() {
                            report.skipped_modified.push(target);
                        }
                        return Ok(());
                    }
                    undo_copy(ctx, &target, &fp, report)
                }
                None => {
                    // Only the job temp is surely ours: whatever has the
                    // target's name may be the user's.
                    remove_job_temp(ctx, &target, &temp);
                    Ok(())
                }
            }
        }
        Op::Created
        | Op::Replaced { .. }
        | Op::Removed { .. }
        | Op::GameOpen(_)
        | Op::GameReady { .. }
        | Op::GameNaming
        | Op::GameUnnamed
        | Op::GameListed(_)
        | Op::GameDone
        | Op::GameDropped { .. }
        | Op::GameUndoing
        | Op::GameUndone
        | Op::GameOut { .. }
        | Op::BringSettled
        | Op::Unknown => {
            unreachable!("only organise ops reach here")
        }
        Op::Extracted {
            from,
            size,
            crc32,
            temp,
            ..
        } => {
            let target = ensure_within(ctx.root, &target)?;
            let from = absolute_from(ctx.source_root, from);
            if ctx.lost_archives.contains(&from)
                || item.is_some_and(|i| ctx.lost_items.contains(&i))
            {
                return Ok(());
            }
            match fp {
                Some(fp) => {
                    ctx.settled_temps.insert(temp);
                    undo_copy(ctx, &target, &fp, report)
                }
                None => {
                    if !ctx.settled_temps.contains(&temp) {
                        undo_extract_intent(ctx, &target, size, crc32, report)?;
                    }
                    remove_job_temp(ctx, &target, &temp);
                    Ok(())
                }
            }
        }
        Op::RolledBack { temp } if temp.is_empty() => Ok(()),
        Op::RolledBack { temp } => {
            let target = ensure_within(ctx.root, &target)?;
            remove_job_temp(ctx, &target, &temp);
            ctx.settled_temps.insert(temp);
            Ok(())
        }
        // Brought back before any entry is undone (`restore_archives`).
        Op::ArchiveTrash { .. } | Op::ArchiveTrashed { .. } | Op::ArchiveKept { .. } => Ok(()),
    }
}

/// Pictures, videos and texts that go with a game: one in the old place
/// is no reason for the game to stay away.
fn is_art(path: &Path) -> bool {
    const ART: [&str; 14] = [
        "png", "jpg", "jpeg", "webp", "gif", "bmp", "svg", "mp4", "mkv", "avi", "webm", "pdf",
        "xml", "txt",
    ];
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ART.contains(&e.to_ascii_lowercase().as_str()))
}

/// A file of an item where the job left it: its item, its old place, how it
/// went, what it was and its number.
type Moved<'l> = (usize, &'l Path, Via, &'l Fingerprint, Option<u64>);

/// The games of a journal: what is asked of each one before it goes back.
pub(super) struct Games<'l> {
    /// The last line of a target says what it is.
    last: HashMap<&'l Path, Option<Moved<'l>>>,
    /// The targets of each item, and the folders made for it.
    of: HashMap<usize, (Vec<&'l Path>, Vec<&'l Path>)>,
    /// The [`name_key`] of every target.
    known: HashSet<String>,
    was_there: HashMap<(usize, String), Fingerprint>,
    listed: Listings,
}

impl<'l> Games<'l> {
    pub fn read(ctx: &Ctx<'_>, entries: &'l [Line]) -> Games<'l> {
        let mut last: HashMap<&Path, Option<Moved<'_>>> = HashMap::new();
        let mut of: HashMap<usize, (Vec<&Path>, Vec<&Path>)> = HashMap::new();
        for (n, line) in entries.iter().enumerate() {
            let Line::Entry {
                target,
                op,
                fp,
                item,
                ino,
                ..
            } = line
            else {
                continue;
            };
            if let (Op::DirCreated, Some(item)) = (op, item) {
                of.entry(*item).or_default().1.push(target);
            }
            if ctx.unmade.contains_key(&n) {
                continue;
            }
            match (op, fp, item) {
                (Op::Moved { from, via }, Some(fp), Some(item)) => {
                    last.insert(target, Some((*item, from, *via, fp, *ino)));
                }
                (Op::Moved { .. } | Op::Copied { .. }, ..) => {
                    last.insert(target, None);
                }
                _ => {}
            }
        }
        for (target, moved) in &last {
            if let Some((item, ..)) = moved {
                of.entry(*item).or_default().0.push(target);
            }
        }
        let known = last.keys().map(|p| name_key(&p.to_string_lossy()));
        Games {
            known: known.collect(),
            was_there: beside::told(entries),
            listed: Listings::default(),
            last,
            of,
        }
    }

    /// The files of the job where it put them, or those of one item.
    fn files(&self, only: Option<usize>) -> Vec<(&'l Path, Option<Moved<'l>>)> {
        match only {
            None => self.last.iter().map(|(p, m)| (*p, *m)).collect(),
            Some(item) => {
                let of = self.of.get(&item).into_iter().flat_map(|(files, _)| files);
                of.map(|p| (*p, self.last[p])).collect()
            }
        }
    }

    fn folders(&self, only: Option<usize>) -> Vec<(usize, &'l Path)> {
        let of = self
            .of
            .iter()
            .filter(|(i, _)| only.is_none_or(|o| o == **i));
        of.flat_map(|(i, (_, dirs))| dirs.iter().map(|d| (*i, *d)))
            .collect()
    }
}

/// What is in folders, by [`name_key`]. A folder that takes long to read
/// is not read again for each of its games: the reading takes at most a
/// twentieth of the time.
#[derive(Default)]
struct Listings(HashMap<PathBuf, Listing>);

struct Listing {
    at: Instant,
    took: Duration,
    names: HashSet<String>,
    files: Vec<(String, PathBuf)>,
}

impl Listings {
    fn of(&mut self, dir: &Path) -> &Listing {
        let old = |l: &Listing| l.at.elapsed() > l.took * 20;
        if self.0.get(dir).is_none_or(old) {
            let began = Instant::now();
            let (mut names, mut files) = (HashSet::new(), Vec::new());
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = name_key(&entry.file_name().to_string_lossy());
                if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                    files.push((name.clone(), entry.path()));
                }
                names.insert(name);
            }
            let listing = Listing {
                took: began.elapsed(),
                at: Instant::now(),
                names,
                files,
            };
            self.0.insert(dir.to_path_buf(), listing);
        }
        &self.0[dir]
    }
}

/// The saves and states made at the new place of each item since: any file
/// but art in the folder of a folder game, and what is named after a loose
/// one beside it, unless the journal says that it was there before and is
/// the same.
fn made_since(
    ctx: &Ctx<'_>,
    games: &mut Games<'_>,
    only: Option<usize>,
) -> Result<Vec<(usize, PathBuf)>, WriteError> {
    let key = |p: &Path| name_key(&p.to_string_lossy());
    let (files, folders) = (games.files(only), games.folders(only));
    let Games {
        known,
        was_there,
        listed,
        ..
    } = games;
    let strange =
        |p: &Path, name: &str| !is_junk_name(name) && !is_art(p) && !known.contains(&key(p));
    let mut out: Vec<(usize, PathBuf)> = Vec::new();
    for (item, dir) in folders {
        for file in files_below(&within_either(ctx, dir)?, LITTER_DEPTH) {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            if strange(&file, &name) && !is_job_temp(ctx.job, &name) {
                out.push((item, file));
            }
        }
    }
    for (target, moved) in files {
        let (Some((item, ..)), Some(dir)) = (moved, target.parent()) else {
            continue;
        };
        for (name, file) in &listed.of(dir).files {
            if !is_save_of(name, target) || !strange(file, name) {
                continue;
            }
            let was = was_there.get(&(item, key(file)));
            let file = within_either(ctx, file)?;
            if !was.is_some_and(|was| is_unchanged(&file, was)) {
                out.push((item, file));
            }
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// The regular files in `dir` and, `depth` levels down, in its folders.
fn files_below(dir: &Path, depth: u32) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_file() => out.push(entry.path()),
            Ok(kind) if kind.is_dir() && depth > 0 => {
                out.extend(files_below(&entry.path(), depth - 1))
            }
            _ => {}
        }
    }
    out
}

/// What the job, or an undo of it that stopped, was about to delete is
/// where it was again, or beside the file that took its name, which is named.
pub(super) fn put_back_asides(ctx: &Ctx<'_>, entries: &[Line], report: &mut UndoReport) {
    let mut paths: HashSet<PathBuf> = HashSet::new();
    for line in entries {
        if let Line::Entry { target, op, .. } = line {
            if let Op::Moved { from, .. } | Op::Copied { from } = op {
                paths.extend(source_path(ctx.source_root, from));
            } else if !matches!(op, Op::Extracted { .. } | Op::CopiedIn { .. }) {
                continue;
            }
            paths.extend(within_either(ctx, target));
        }
    }
    let mut paths: Vec<PathBuf> = paths.into_iter().collect();
    paths.sort();
    for renamed in put_asides_back(ctx.job, &paths) {
        occupied(report, &renamed);
    }
    // The pieces of a copy an undo was making when it was killed: what it
    // copied is still whole where it was.
    let dirs: HashSet<PathBuf> = (paths.iter().filter_map(|p| p.parent()))
        .map(Path::to_path_buf)
        .collect();
    let dirs: Vec<PathBuf> = dirs.into_iter().collect();
    clean_job_temps(&format!("undo-{}", ctx.job), &dirs);
}

/// The items that stay where they are, whole: a program has a file of them
/// open there, and undoing them would delete it after its copy went back. One
/// that a rename takes back stays open, and loses nothing. Of an item that
/// stopped halfway the rest is still at the old place: what went follows it.
/// The items of one of `sets` stay together. Also the files that are open.
pub(super) fn items_in_use(
    ctx: &Ctx<'_>,
    games: &Games<'_>,
    sets: &[Vec<usize>],
    only: Option<usize>,
) -> (HashSet<usize>, Vec<PathBuf>) {
    let mut copied: HashMap<PathBuf, usize> = HashMap::new();
    let mut halfway: HashSet<usize> = HashSet::new();
    let asked: Vec<Option<usize>> = match only {
        None => vec![None],
        Some(item) => together(sets, item).into_iter().map(Some).collect(),
    };
    for (target, moved) in asked.into_iter().flat_map(|i| games.files(i)) {
        let Some((item, from, via, ..)) = moved else {
            continue;
        };
        if fs::symlink_metadata(absolute_from(ctx.source_root, from.to_path_buf())).is_ok() {
            halfway.insert(item);
        } else if let (Via::Copy, Ok(target)) = (via, within_either(ctx, target)) {
            copied.insert(target, item);
        }
    }
    copied.retain(|_, item| !halfway.contains(item));
    let open = open_among(copied.keys().map(PathBuf::as_path));
    let mut out: HashSet<usize> = open.iter().map(|path| copied[path]).collect();
    for set in sets {
        let one_stays = set.iter().any(|item| out.contains(item));
        if one_stays && !set.iter().any(|item| halfway.contains(item)) {
            out.extend(set);
        }
    }
    (out, open)
}

/// `item` and the ones that go back with it.
pub(super) fn together(sets: &[Vec<usize>], item: usize) -> Vec<usize> {
    let set = sets.iter().find(|set| set.contains(&item));
    set.cloned().unwrap_or_else(|| vec![item])
}

/// The items of a library import or move that stay whole where the job put
/// them: the old place of one of their files is taken by another file, and
/// half a disc, or a game away from its save, is no game at either place.
/// So is a game that was played where it is now: a save or a state that the
/// job did not put there is named in `report`.
/// Reads names, and whole files only to know a copy from its source. The
/// items it could not tell about are in the second list, with the file.
/// Asked of all the items before anything goes back, and of each one (`only`)
/// right before its turn: a game may be started meanwhile.
pub(super) fn items_that_stay(
    ctx: &Ctx<'_>,
    games: &mut Games<'_>,
    only: Option<usize>,
    report: &mut UndoReport,
) -> Result<Look, WriteError> {
    let last = games.files(only);
    let mut out = HashMap::new();
    // Of a move that stopped halfway, the rest is still at the old place:
    // what went follows it back, and the save is only named.
    let halfway: HashSet<usize> = (last.iter())
        .filter_map(|(_, moved)| moved.as_ref())
        .filter(|(_, from, ..)| {
            fs::symlink_metadata(absolute_from(ctx.source_root, from.to_path_buf())).is_ok()
        })
        .map(|(item, ..)| *item)
        .collect();
    for (item, file) in made_since(ctx, games, only)? {
        if !halfway.contains(&item) {
            out.insert(item, Stay::Changed);
        }
        modified(report, &file);
    }
    // The user moved it on, or deleted it: what is left of it stays, and what
    // is not there is named.
    let mut gone: HashMap<usize, Option<PathBuf>> = HashMap::new();
    for (target, moved) in &last {
        let Some((item, from, ..)) = moved.as_ref().filter(|(_, from, ..)| !is_art(from)) else {
            continue;
        };
        let away = fs::symlink_metadata(target).is_err()
            && fs::symlink_metadata(absolute_from(ctx.source_root, from.to_path_buf())).is_err();
        if away {
            if let Some(first) = gone
                .entry(*item)
                .or_insert_with(|| Some(target.to_path_buf()))
            {
                if *target < first.as_path() && !is_save_name(target) {
                    *first = target.to_path_buf();
                }
            }
        } else if !is_save_name(target) {
            gone.insert(*item, None);
        }
    }
    for (item, file) in gone {
        if let Some(file) = file.filter(|file| !is_save_name(file)) {
            out.insert(item, Stay::Changed);
            modified(report, &file);
        }
    }
    // A game that is open where it is now is being played there. One that a
    // rename takes back stays open, and loses nothing.
    let copied = |(target, moved): &(&Path, Option<Moved<'_>>)| {
        let (item, _, via, ..) = (*moved)?;
        let goes = via == Via::Copy && !halfway.contains(&item) && !out.contains_key(&item);
        goes.then(|| Some((within_either(ctx, target).ok()?, item)))?
    };
    let copied: HashMap<PathBuf, usize> = last.iter().filter_map(copied).collect();
    let open = open_among(copied.keys().map(PathBuf::as_path));
    out.extend(open.iter().map(|path| (copied[path], Stay::Open)));
    let mut untold: Vec<Untold> = Vec::new();
    for (target, moved) in last {
        let Some((item, from, via, fp, ino)) = moved else {
            continue;
        };
        if out.get(&item) == Some(&Stay::Taken) || is_art(from) {
            continue;
        }
        let target = within_either(ctx, target)?;
        let from = source_path(ctx.source_root, from)?;
        let moved = fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_file());
        if moved && (!file_matches_fp(&target, fp) || is_twin(ctx, &target, ino)) {
            out.insert(item, Stay::Changed);
            continue;
        }
        let (Some(dir), Some(name)) = (from.parent(), from.file_name()) else {
            continue;
        };
        let name = name_key(&name.to_string_lossy());
        if !games.listed.of(dir).names.contains(&name) {
            continue;
        }
        let why = || -> Result<Option<Stay>, WriteError> {
            let Some(occupant) = occupant(&from)? else {
                return Ok(None);
            };
            if !moved || is_spare_copy(&occupant, &from, &target, via)? {
                return Ok(None);
            }
            let ours = has_its_bytes(&target, fp)?;
            Ok(Some(if ours { Stay::Taken } else { Stay::Changed }))
        };
        match why() {
            Ok(Some(why)) => {
                out.insert(item, why);
            }
            Ok(None) => {}
            Err(e) => untold.push((item, target, e)),
        }
    }
    untold.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(Look {
        stay: out,
        untold,
        open,
    })
}

/// What [`items_that_stay`] found.
pub(super) struct Look {
    pub stay: HashMap<usize, Stay>,
    pub untold: Vec<Untold>,
    pub open: Vec<PathBuf>,
}

/// An item, a file of it that could not be looked at, and why.
type Untold = (usize, PathBuf, WriteError);

/// A file of an item one of whose files is open: it is left for the next
/// undo, and so named.
fn wait_for_it(ctx: &mut Ctx<'_>, named: PathBuf, target: &Path) -> Result<(), WriteError> {
    if target_meta(ctx, target)?.is_none() {
        return Ok(());
    }
    if ctx.open.iter().any(|p| p == target) {
        return Err(WriteError::InUse(target.to_path_buf()));
    }
    let why = "waits for a file of its game that is open";
    ctx.left.push((named, why.into()));
    ctx.denied = None;
    Ok(())
}

/// A file of an item that stays whole: it is said to, and nothing moves.
fn keep_moved(
    ctx: &mut Ctx<'_>,
    target: &Path,
    from: &Path,
    fp: Option<Fingerprint>,
    why: Stay,
    report: &mut UndoReport,
) -> Result<(), WriteError> {
    let (Some(fp), Some(meta)) = (fp, target_meta(ctx, target)?) else {
        return Ok(());
    };
    if meta.file_type().is_file() && !is_twin(ctx, target, ctx.ino) && is_ours(target, &meta, &fp)?
    {
        if why == Stay::Taken {
            return stays(ctx, report, target, from);
        }
        note_kept(ctx, from)?;
    }
    modified(report, target);
    Ok(())
}

/// A line of the journal for something that did not happen, or that an
/// earlier line undoes: nothing to do. When only the source's number says
/// so, a file that looks like the job's is named: a file system may give a
/// number again.
pub(super) fn skip_unmade(
    ctx: &Ctx<'_>,
    target: &Path,
    op: &Op,
    fp: Option<Fingerprint>,
    why: Unmade,
    report: &mut UndoReport,
) {
    let (Unmade::InPlace, Op::Moved { .. }, Some(fp)) = (why, op, fp) else {
        return;
    };
    if let Ok(target) = within_either(ctx, target) {
        if file_matches_fp(&target, &fp) {
            occupied(report, &target);
        }
    }
}

/// `target` stays because its old place is taken: in the report, and for
/// the library.
fn stays(
    ctx: &mut Ctx<'_>,
    report: &mut UndoReport,
    target: &Path,
    from: &Path,
) -> Result<(), WriteError> {
    occupied(report, target);
    note_kept(ctx, from)
}

/// The file of `from` is where the job put it, for the library; said only
/// when it is known to be that file.
fn note_kept(ctx: &mut Ctx<'_>, from: &Path) -> Result<(), WriteError> {
    if !ctx.sure {
        return Ok(());
    }
    ctx.log.as_mut().map_or(Ok(()), |log| log.kept(from))
}

/// `target` inside the job's root, inside its source root (a pile copy the
/// duplicates step set aside stays on the pile's side: moves and the
/// folders they created), or inside one of the header's extra roots (an
/// emulator data folder, D17).
fn within_either(ctx: &Ctx<'_>, target: &Path) -> Result<PathBuf, WriteError> {
    ensure_within(ctx.root, target).or_else(|e| {
        std::iter::once(ctx.source_root)
            .chain(ctx.extra_roots.iter().map(PathBuf::as_path))
            .find_map(|r| ensure_within(r, target).ok())
            .ok_or(e)
    })
}

/// Where the newest line for an archive leaves it.
enum ArchiveLast {
    /// Sent to the Trash, maybe (no line after the intent: a crash during
    /// the Trash call).
    TrashIntent,
    /// In the Trash, at the location when the OS said.
    Trashed(Option<PathBuf>),
    /// Never left.
    Kept,
}

/// One archive of the journal: its newest step and the fingerprint its
/// trash intent recorded.
struct ArchiveState {
    from: PathBuf,
    item: Option<usize>,
    last: ArchiveLast,
    fp: Option<Fingerprint>,
}

/// Brings every archive the job sent to the Trash back to where it was,
/// newest first, each resolved by its last line: already back (it matches
/// the intent's fingerprint) → done; a recorded Trash location holding
/// it → a no-clobber rename back (across volumes, a verified copy); no
/// location (or a stale one) → looked up in the Trash by name and
/// fingerprint. An archive that cannot come back is reported in
/// `archive_lost` and its item's extracted files are kept.
pub(super) fn restore_archives(
    ctx: &mut Ctx<'_>,
    entries: &[Line],
    trash: &dyn TrashBackend,
    report: &mut UndoReport,
) -> Result<(), WriteError> {
    let mut states: Vec<ArchiveState> = Vec::new();
    for line in entries {
        let Line::Entry { op, fp, item, .. } = line else {
            continue;
        };
        let (from, last) = match op {
            Op::ArchiveTrash { from } => (from, ArchiveLast::TrashIntent),
            Op::ArchiveTrashed { from, trash } => (from, ArchiveLast::Trashed(trash.clone())),
            Op::ArchiveKept { from } => (from, ArchiveLast::Kept),
            _ => continue,
        };
        let from = absolute_from(ctx.source_root, from.clone());
        // Newest line last: the archive's earlier lines are superseded.
        let earlier = states
            .iter()
            .position(|s| s.from == from)
            .map(|i| states.remove(i));
        let intent_fp = match last {
            ArchiveLast::TrashIntent => *fp,
            _ => earlier.as_ref().and_then(|s| s.fp),
        };
        states.push(ArchiveState {
            from,
            item: *item,
            last,
            fp: intent_fp,
        });
    }
    for state in states.into_iter().rev() {
        if matches!(state.last, ArchiveLast::Kept) {
            continue;
        }
        let restored = source_path(ctx.source_root, &state.from)
            .and_then(|from| Ok((restore_archive(ctx, &from, &state, trash)?, from)));
        match restored {
            Ok((Restore::NeverLeft, _)) => {}
            Ok((Restore::Back, from)) => report.restored.push(from),
            Ok((Restore::Lost, from)) => {
                ctx.lost_archives.insert(state.from.clone());
                ctx.lost_items.extend(state.item);
                report.archive_lost.push(from);
            }
            Err(e) => {
                // What was extracted from it stays until it is back.
                ctx.lost_archives.insert(state.from.clone());
                ctx.lost_items.extend(state.item);
                ctx.leave(state.from, e)?;
            }
        }
    }
    Ok(())
}

enum Restore {
    /// The Trash call never happened: the archive is where it was.
    NeverLeft,
    /// At its place again (now, or by an earlier, interrupted undo).
    Back,
    Lost,
}

fn restore_archive(
    ctx: &mut Ctx<'_>,
    from: &Path,
    state: &ArchiveState,
    trash: &dyn TrashBackend,
) -> Result<Restore, WriteError> {
    let Some(fp) = state.fp else {
        return Ok(Restore::Lost);
    };
    let at_from = || -> Result<Restore, WriteError> {
        if !fs::symlink_metadata(from).is_ok_and(|m| m.file_type().is_file()) {
            return Ok(Restore::Lost);
        }
        Ok(match state.last {
            ArchiveLast::TrashIntent => Restore::NeverLeft,
            _ => Restore::Back,
        })
    };
    if let Some(occupant) = occupant(from)? {
        // Back already (or never left) when it is the archive itself;
        // anything else in its place is not ours to move.
        let meta = fs::symlink_metadata(&occupant).map_err(|e| map_io(e, &occupant))?;
        if occupant == from && meta.file_type().is_file() && matches_fp(from, &meta, &fp)? {
            return at_from();
        }
        return Ok(Restore::Lost);
    }
    let recorded = match &state.last {
        ArchiveLast::Trashed(Some(at)) => Some(at.clone()),
        _ => None,
    }
    // Only an item of this Trash: a journal edited to name any other file
    // of the same size and time never brings that file into the library.
    .filter(|at| trash.holds(from, at))
    .filter(|at| {
        fs::symlink_metadata(at)
            .ok()
            .filter(|m| m.file_type().is_file())
            .is_some_and(|m| matches_fp(at, &m, &fp).unwrap_or(false))
    });
    let found = recorded.or_else(|| {
        let name = from.file_name()?.to_str()?;
        trash.find(from, name, &fp)
    });
    let Some(at) = found else {
        return Ok(Restore::Lost);
    };
    if put_back(ctx, &at, from)? {
        Ok(Restore::Back)
    } else {
        Ok(Restore::Lost)
    }
}

/// An extraction intent never completed (a crash between the rename and
/// its journal line): the file at `target` is the job's only when its
/// size and a full CRC-32 re-read equal what the archive lists.
fn undo_extract_intent(
    ctx: &mut Ctx<'_>,
    target: &Path,
    size: u64,
    crc32: Option<u32>,
    report: &mut UndoReport,
) -> Result<(), WriteError> {
    let Some(meta) = target_meta(ctx, target)? else {
        return Ok(());
    };
    if !meta.file_type().is_file() {
        return Ok(());
    }
    let fp = crc32.map(|crc| Fingerprint {
        size,
        mtime_ns: 0,
        crc32: Some(crc),
    });
    match fp {
        Some(fp) => undo_copy(ctx, target, &fp, report),
        None => {
            modified(report, target);
            Ok(())
        }
    }
}

/// Deletes the playlist or the list of games at `target` that the job made,
/// which was `bytes` when it was read: `false` when it was written since.
/// One that a program has open waits for the next undo.
pub(super) fn delete_list(
    ctx: &mut Ctx<'_>,
    target: &Path,
    bytes: &[u8],
) -> Result<bool, WriteError> {
    let seen = Seen::now(target)?;
    let read = Fingerprint {
        size: bytes.len() as u64,
        mtime_ns: 0,
        crc32: Some(crc32fast::hash(bytes)),
    };
    Ok(seen.is_what(&read) && delete_unless_written(ctx, target, &seen)?)
}

/// Deletes the job temp `temp` next to `target` (best effort; a name that
/// is not one of this job's temps is never touched).
fn remove_job_temp(ctx: &Ctx<'_>, target: &Path, temp: &str) {
    let Some(dir) = target.parent() else {
        return;
    };
    if !is_job_temp(ctx.job, temp) {
        return;
    }
    let path = dir.join(temp);
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_file()) {
        let _ = noclobber::remove_file(&path);
        remove_apple_doubles(&[path]);
    }
}

/// `from` as an absolute path inside the source root (journals written by
/// hand or by a later format may keep it relative to it).
fn source_path(source_root: &Path, from: &Path) -> Result<PathBuf, WriteError> {
    let from = if from.is_absolute() {
        from.to_path_buf()
    } else {
        source_root.join(from)
    };
    let rel = from
        .strip_prefix(source_root)
        .map_err(|_| WriteError::OutsideRoot(from.clone()))?;
    if rel.as_os_str().is_empty() || rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(WriteError::OutsideRoot(from));
    }
    // A symlink put where the source was is an occupant, not a way out.
    if fs::symlink_metadata(&from).is_ok_and(|m| m.file_type().is_symlink()) {
        return Ok(from);
    }
    ensure_within(source_root, &from)
}

/// `path` is a regular file the job left there as `fp` says (size, and
/// the modification time within the volume's precision or else the
/// CRC-32): what undo and resume treat as the job's file.
pub(crate) fn file_matches_fp(path: &Path, fp: &Fingerprint) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| {
        meta.file_type().is_file() && matches_fp(path, &meta, fp).unwrap_or(false)
    })
}

/// The file now at `target` is still the one the job left there: same
/// size and modification time, or (mtime changed) the same CRC-32.
fn matches_fp(target: &Path, meta: &fs::Metadata, fp: &Fingerprint) -> Result<bool, WriteError> {
    if meta.len() != fp.size {
        return Ok(false);
    }
    if meta
        .modified()
        .map(mtime_ns)
        .is_ok_and(|now| same_mtime(now, fp.mtime_ns))
    {
        return Ok(true);
    }
    match fp.crc32 {
        Some(crc) => Ok(crc_of(target)? == crc),
        None => Ok(false),
    }
}

/// Whether the file at `target` holds the bytes the job copied there, when
/// the journal says which; reads it whole then.
fn has_its_bytes(target: &Path, fp: &Fingerprint) -> Result<bool, WriteError> {
    match fp.crc32 {
        Some(crc) => Ok(crc_of(target)? == crc),
        None => Ok(true),
    }
}

/// The file at `target` is the job's, known by its bytes where it can be:
/// another game of the same name, size and date may be there by now.
fn is_ours(target: &Path, meta: &fs::Metadata, fp: &Fingerprint) -> Result<bool, WriteError> {
    Ok(matches_fp(target, meta, fp)? && has_its_bytes(target, fp)?)
}

/// Whether the modification time `now` read back is the `recorded` one,
/// allowing for the volume storing less than the job saw: FAT keeps even
/// seconds (`now` a whole even second within 2 s), exFAT hundredths of a
/// second, Windows 100 ns ticks (`now` a whole one within one).
pub(crate) fn same_mtime(now: i64, recorded: i64) -> bool {
    const FAT: i64 = 2_000_000_000;
    const EXFAT: i64 = 10_000_000;
    const TICK: i64 = 100;
    let gap = now.abs_diff(recorded);
    now == recorded
        || (now % FAT == 0 && gap < FAT.unsigned_abs())
        || (now % EXFAT == 0 && gap < EXFAT.unsigned_abs())
        || (now % TICK == 0 && gap < TICK.unsigned_abs())
}

/// Whatever takes the name `from` in its folder (any case or Unicode
/// spelling); `None` when the name, or the folder, is free.
fn occupant(from: &Path) -> Result<Option<PathBuf>, WriteError> {
    let (Some(parent), Some(name)) = (from.parent(), from.file_name().and_then(|n| n.to_str()))
    else {
        return Err(WriteError::NameInvalid(from.display().to_string()));
    };
    match fs::symlink_metadata(parent) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(map_io(e, parent)),
        // A link to a folder is that folder ([`source_path`] asked that it
        // stays inside the root).
        Ok(m) if !m.is_dir() && !(m.file_type().is_symlink() && parent.is_dir()) => {
            return Ok(Some(parent.to_path_buf()))
        }
        Ok(_) => {}
    }
    let twin = find_twin(parent, name)?;
    // A volume that tells the two names apart has room for both.
    Ok(twin.filter(|t| *t == from || fs::symlink_metadata(from).is_ok()))
}

/// Reports `target` as kept because its source name is taken, once: a
/// move across volumes journals the rename it tried, the copy intent and
/// the copy, and all three name the same target.
fn occupied(report: &mut UndoReport, target: &Path) {
    if !report.skipped_occupied.iter().any(|p| p == target) {
        report.skipped_occupied.push(target.to_path_buf());
    }
}

/// Reports `target` as kept because it changed or is open, once: a copy has
/// two lines, its intent and its end.
fn modified(report: &mut UndoReport, target: &Path) {
    if !report.skipped_modified.iter().any(|p| p == target) {
        report.skipped_modified.push(target.to_path_buf());
    }
}

/// Whether `occupant` (what [`occupant`] found for `from`) is the file at
/// `from` itself, under any spelling the volume folds to it, rather than
/// a case/NFC twin a case-sensitive volume keeps beside it.
fn is_from_itself(occupant: &Path, from: &Path) -> bool {
    occupant == from || same_entry(occupant, from)
}

/// Two regular files with the same size and CRC-32.
fn same_bytes(a: &Path, b: &Path) -> Result<bool, WriteError> {
    Ok(same_size(a, b) && crc_of(a)? == crc_of(b)?)
}

/// Two regular files of one size.
fn same_size(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::symlink_metadata(a), fs::symlink_metadata(b)) else {
        return false;
    };
    ma.file_type().is_file() && mb.file_type().is_file() && ma.len() == mb.len()
}

/// Whether the source of a copy in is still a regular file of the copy's
/// size (by metadata alone, never opened): only then does undo remove the
/// copy. A source deleted or replaced since leaves the copy as the only
/// one, so it stays.
fn source_still_there(from: &Path, fp: &Fingerprint) -> bool {
    fs::symlink_metadata(from).is_ok_and(|m| m.file_type().is_file() && m.len() == fp.size)
}

/// Deletes `target`, a file that is also at its old place, unless it was
/// written since it was read as `seen` (`false`) or is open
/// ([`WriteError::InUse`]): it stays. A game can save while its move is
/// undone. One that is gone was not written over.
fn delete_unless_written(
    ctx: &mut Ctx<'_>,
    target: &Path,
    seen: &Seen,
) -> Result<bool, WriteError> {
    ctx.disks.still_there()?;
    if let Some(e) = fault(CopyStage::Delete, target) {
        return Err(map_io(e, target));
    }
    match remove_unwritten(target, seen, ctx.job, &mut Vec::new()) {
        Err(e) if e.kind() == ErrorKind::NotFound && fs::symlink_metadata(target).is_err() => {
            Ok(true)
        }
        Ok(Removed::InUse) => Err(WriteError::InUse(target.to_path_buf())),
        done => done
            .map(|done| done == Removed::Yes)
            .map_err(|e| map_io(e, target)),
    }
}

/// The target is gone: only the temp files a crash may have left remain.
fn target_gone(ctx: &Ctx<'_>, target: &Path) {
    if let Some(dir) = target.parent() {
        clean_job_temps(ctx.job, &[dir.to_path_buf()]);
    }
}

/// `target`'s metadata; `None` (after cleaning temps) when it is gone.
fn target_meta(ctx: &Ctx<'_>, target: &Path) -> Result<Option<fs::Metadata>, WriteError> {
    match fs::symlink_metadata(target) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            target_gone(ctx, target);
            Ok(None)
        }
        Err(e) => Err(map_io(e, target)),
    }
}

/// A finished move: put the file back at `from`.
fn undo_move(
    ctx: &mut Ctx<'_>,
    target: &Path,
    from: &Path,
    via: Via,
    fp: &Fingerprint,
    report: &mut UndoReport,
) -> Result<(), WriteError> {
    let Some(meta) = target_meta(ctx, target)? else {
        return Ok(());
    };
    if !meta.file_type().is_file()
        || is_twin(ctx, target, ctx.ino)
        || !matches_fp(target, &meta, fp)?
    {
        report.skipped_modified.push(target.to_path_buf());
        return Ok(());
    }
    if let Some(occupant) = occupant(from)? {
        // A move across volumes copies, journals, then deletes the source:
        // a crash in between leaves both. Only then is the target a spare
        // copy; a rename never leaves two. A case/NFC twin with the same
        // bytes is another file (a kept duplicate on a case-sensitive
        // volume), never the source: the target is then the only copy of
        // that file and stays.
        let Some(seen) = spare_copy(&occupant, from, target, via)? else {
            if via == Via::Copy && !has_its_bytes(target, fp)? {
                report.skipped_modified.push(target.to_path_buf());
                return Ok(());
            }
            return stays(ctx, report, target, from);
        };
        return drop_spare(ctx, target, from, &seen, true, report);
    }
    if via == Via::Copy && is_open(target) {
        return Err(WriteError::InUse(target.to_path_buf()));
    }
    if via == Via::Copy && !has_its_bytes(target, fp)? {
        modified(report, target);
        return Ok(());
    }
    if let Some(log) = &mut ctx.log {
        log.moving(target, from)?;
    }
    if !put_back(ctx, target, from)? {
        return stays(ctx, report, target, from);
    }
    report.restored.push(from.to_path_buf());
    Ok(())
}

/// Whether `target` is a copy whose source is still at `from`: a move
/// across volumes that stopped before it deleted it.
fn is_spare_copy(
    occupant: &Path,
    from: &Path,
    target: &Path,
    via: Via,
) -> Result<bool, WriteError> {
    Ok(via == Via::Copy && is_from_itself(occupant, from) && same_bytes(occupant, target)?)
}

/// [`is_spare_copy`], with the target as it was compared.
fn spare_copy(
    occupant: &Path,
    from: &Path,
    target: &Path,
    via: Via,
) -> Result<Option<Seen>, WriteError> {
    if via != Via::Copy || !is_from_itself(occupant, from) {
        return Ok(None);
    }
    equal_copy(occupant, target)
}

/// `target` as it is, when it is a regular file with the bytes of `other`.
fn equal_copy(other: &Path, target: &Path) -> Result<Option<Seen>, WriteError> {
    if !same_size(other, target) {
        return Ok(None);
    }
    let seen = Seen::now(target)?;
    Ok(Seen::now(other)?.same_bytes(&seen).then_some(seen))
}

/// The copy at `target` goes, since `from` still has the file. One written
/// since the two were compared stays, and is named.
fn drop_spare(
    ctx: &mut Ctx<'_>,
    target: &Path,
    from: &Path,
    seen: &Seen,
    moved: bool,
    report: &mut UndoReport,
) -> Result<(), WriteError> {
    if let Some(log) = ctx.log.as_mut().filter(|_| moved) {
        log.returned(from, true)?;
    }
    if !delete_unless_written(ctx, target, seen)? {
        modified(report, target);
    } else if moved {
        report.restored.push(from.to_path_buf());
    } else {
        report.removed.push(target.to_path_buf());
    }
    Ok(())
}

/// A folder the job removed while empty: created again (empty) when
/// nothing has its name; left alone when it is back already, or when
/// something else took the name.
fn undo_dir_removed(target: &Path, report: &mut UndoReport) -> Result<(), WriteError> {
    match fs::symlink_metadata(target) {
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(map_io(e, target)),
    }
    let parent = target
        .parent()
        .ok_or_else(|| WriteError::OutsideRoot(target.to_path_buf()))?;
    remove_apple_doubles(&create_dirs(parent)?);
    match fs::create_dir(target) {
        Ok(()) => {
            report.restored.push(target.to_path_buf());
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(map_io(e, target)),
    }
}

/// A folder moved by one rename (spec D25): renamed back the same way,
/// never onto a taken name (`skipped_occupied`), and only while its tree
/// is still the one moved (`skipped_modified` once something inside was
/// added, removed or changed). A target that is not there, or is not a
/// folder, was never moved (a stop between the journal line and the
/// rename) or is gone already.
fn undo_dir_move(
    ctx: &mut Ctx<'_>,
    target: &Path,
    from: &Path,
    fp: Option<Fingerprint>,
    report: &mut UndoReport,
) -> Result<(), WriteError> {
    let is_dir = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    if !is_dir(target) {
        return Ok(());
    }
    if is_twin(ctx, target, ctx.ino) {
        report.skipped_modified.push(target.to_path_buf());
        return Ok(());
    }
    if occupant(from)?.is_some() {
        if ctx.log.is_some() && fp.is_some_and(|fp| dir_matches_fp(target, &fp)) {
            return stays(ctx, report, target, from);
        }
        occupied(report, target);
        return Ok(());
    }
    if !fp.is_some_and(|fp| dir_matches_fp(target, &fp)) {
        report.skipped_modified.push(target.to_path_buf());
        return Ok(());
    }
    let parent = from
        .parent()
        .ok_or_else(|| WriteError::OutsideRoot(from.to_path_buf()))?;
    remove_apple_doubles(&create_dirs(parent)?);
    if let Some(log) = &mut ctx.log {
        log.moving(target, from)?;
    }
    match rename_dir_noclobber(target, from) {
        Ok(()) => {
            report.restored.push(from.to_path_buf());
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => stays(ctx, report, target, from),
        Err(e) => Err(map_io(e, target)),
    }
}

/// Moves `target` back to the free name `from`: a no-clobber rename, or
/// across volumes a verified copy and then the target deleted. `false`
/// when `from` was taken meanwhile (nothing changed).
fn put_back(ctx: &mut Ctx<'_>, target: &Path, from: &Path) -> Result<bool, WriteError> {
    let parent = from
        .parent()
        .ok_or_else(|| WriteError::OutsideRoot(from.to_path_buf()))?;
    ctx.disks.still_there()?;
    remove_apple_doubles(&create_dirs(parent)?);
    let renamed = with_sharing_retries(|| match fault(CopyStage::Rename, target) {
        Some(e) => Err(e),
        None => rename_noclobber_indexed(target, from),
    });
    match renamed {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) if is_cross_device(&e) => copy_back(ctx, target, from),
        Err(e) => Err(map_io(e, target)),
    }
}

/// [`put_back`] across volumes. A save written since it was copied is
/// copied again: what goes back is the last one, and it is only deleted
/// here once it is there.
fn copy_back(ctx: &mut Ctx<'_>, target: &Path, from: &Path) -> Result<bool, WriteError> {
    let prefix = format!(".coverly-undo-{}-", ctx.job);
    for _ in 0..TRIES {
        let (_, seen) = match stream_copy(target, from, ctx.job, &prefix, &mut ctx.counter, false) {
            Ok(done) => done,
            Err(WriteError::Io(e)) if e.kind() == ErrorKind::AlreadyExists => return Ok(false),
            Err(e) => return Err(e),
        };
        // The disk of `from` left: the copy is on another one.
        if let Err(e) = ctx.disks.still_there() {
            let _ = take_back(from, ctx.job, |back| back.same_bytes(&seen));
            return Err(e);
        }
        if let Some(log) = &mut ctx.log {
            log.returned(from, false)?;
        }
        let gone = match delete_unless_written(ctx, target, &seen) {
            Ok(true) => return Ok(true),
            Err(e) if !matches!(e, WriteError::InUse(_)) => return Err(e),
            gone => gone,
        };
        if let Some(log) = &mut ctx.log {
            log.left(from)?;
        }
        // Both were written, or are open: both stay, and the user says.
        ctx.disks.still_there()?;
        if !take_back(from, ctx.job, |back| back.same_bytes(&seen))? {
            return Ok(false);
        }
        gone?;
    }
    Err(keeps_changing(target))
}

/// An intent entry (journaled before a copy, never completed): a crash
/// after the copy finished leaves a target equal to the source, which is
/// the job's copy. Anything else at the target is not the job's.
fn undo_intent(
    ctx: &mut Ctx<'_>,
    target: &Path,
    from: &Path,
    moved: bool,
    report: &mut UndoReport,
) -> Result<(), WriteError> {
    let Some(meta) = target_meta(ctx, target)? else {
        return Ok(());
    };
    if !meta.file_type().is_file() {
        return Ok(());
    }
    let Some(occupant) = occupant(from)? else {
        return Ok(());
    };
    if !is_from_itself(&occupant, from) {
        // A twin of the source's name, not the source: the target may be
        // the only copy left of it.
        occupied(report, target);
        return Ok(());
    }
    match equal_copy(&occupant, target)? {
        Some(seen) => drop_spare(ctx, target, from, &seen, moved, report),
        None => Ok(()),
    }
}

/// A finished copy: remove it unless it changed.
fn undo_copy(
    ctx: &mut Ctx<'_>,
    target: &Path,
    fp: &Fingerprint,
    report: &mut UndoReport,
) -> Result<(), WriteError> {
    let Some(meta) = target_meta(ctx, target)? else {
        return Ok(());
    };
    // As it was read: a save may be written meanwhile.
    let ours = if meta.file_type().is_file() && meta.len() == fp.size {
        let seen = Seen::now(target)?;
        seen.is_what(fp).then_some(seen)
    } else {
        None
    };
    match ours {
        Some(seen) if delete_unless_written(ctx, target, &seen)? => {
            report.removed.push(target.to_path_buf());
        }
        _ => modified(report, target),
    }
    Ok(())
}

/// Files the system leaves in folders: Finder's `.DS_Store` and
/// AppleDouble `._*` files.
fn is_litter_name(name: &str) -> bool {
    name == ".DS_Store" || name.starts_with("._")
}

/// Whether `dir` holds nothing but litter and folders that themselves
/// hold nothing else (an emptied `Imgs/` left by an undone fill job).
fn only_litter(dir: &Path, depth: u32) -> bool {
    let Ok(read) = fs::read_dir(dir) else {
        return false;
    };
    for entry in read {
        let Ok(entry) = entry else {
            return false;
        };
        let Ok(kind) = entry.file_type() else {
            return false;
        };
        let name = entry.file_name();
        let litter = if kind.is_dir() {
            depth > 0 && only_litter(&entry.path(), depth - 1)
        } else {
            kind.is_file() && name.to_str().is_some_and(is_litter_name)
        };
        if !litter {
            return false;
        }
    }
    true
}

/// Deletes the litter (and emptied folders) in `dir`, best effort.
fn remove_litter(dir: &Path) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                remove_litter(&path);
                let _ = noclobber::remove_dir(&path);
            }
            Ok(kind) if kind.is_file() => {
                let _ = noclobber::remove_file(&path);
            }
            _ => {}
        }
    }
}

/// A folder the job created: removed when it holds nothing of the user's
/// (litter and emptied folders do not count); otherwise kept untouched.
fn remove_created_dir(ctx: &Ctx<'_>, dir: &Path, report: &mut UndoReport) {
    let Ok(dir) = within_either(ctx, dir) else {
        return;
    };
    match remove_empty_dir(ctx.job, &dir) {
        Some(true) => report.dirs_removed.push(dir),
        Some(false) => report.dirs_kept.push(dir),
        None => {}
    }
}

/// Deletes the folder `dir`, which `job` made, when it holds nothing of the
/// user's: `Some(false)` when it does, `None` when it is not there or could
/// not go.
pub(super) fn remove_empty_dir(job: &str, dir: &Path) -> Option<bool> {
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return None;
    }
    clean_job_temps(job, &[dir.to_path_buf()]);
    if !only_litter(dir, LITTER_DEPTH) {
        return Some(false);
    }
    remove_litter(dir);
    noclobber::remove_dir(dir).ok()?;
    // The folder's own sidecar in its parent is the job's too.
    if let Some(sidecar) = apple_double(dir) {
        let _ = noclobber::remove_file(&sidecar);
    }
    Some(true)
}

/// The target folders apply created before the job began (D19), removed
/// innermost first when they hold nothing of the user's. Only the job root
/// and its ancestors count: anything else in the header is ignored.
pub(super) fn remove_created_roots(
    ctx: &Ctx<'_>,
    created: &[PathBuf],
    structure: bool,
    report: &mut UndoReport,
) {
    for dir in created.iter().rev() {
        // A structure job's folders are the system folders inside its
        // location (A.2 D40); the location itself is never among them.
        if structure {
            if dir.is_absolute() && dir.starts_with(ctx.root) && dir != ctx.root {
                remove_created_root(ctx, dir, report);
            }
            continue;
        }
        // A created emulator data folder (or a parent of one, D17): the
        // header keeps its resolved form.
        let resolved = fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
        let extra = ctx
            .extra_roots
            .iter()
            .any(|r| r.starts_with(dir) || r.starts_with(&resolved));
        if dir.is_absolute() && (ctx.root.starts_with(dir) || extra) {
            remove_created_root(ctx, dir, report);
        }
    }
}

/// [`remove_created_dir`] for a created target root, which lies at or
/// above the job root (checked by the caller) instead of inside it.
fn remove_created_root(ctx: &Ctx<'_>, dir: &Path, report: &mut UndoReport) {
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return;
    }
    clean_job_temps(ctx.job, &[dir.to_path_buf()]);
    if !only_litter(dir, LITTER_DEPTH) {
        report.dirs_kept.push(dir.to_path_buf());
        return;
    }
    remove_litter(dir);
    if noclobber::remove_dir(dir).is_ok() {
        if let Some(sidecar) = apple_double(dir) {
            let _ = noclobber::remove_file(&sidecar);
        }
        report.dirs_removed.push(dir.to_path_buf());
    }
}

/// Puts each manual identity the job rekeyed from `from` to `to` back
/// under `from`, after the files were undone: an identity follows its
/// file, so one whose file is still at `to` (changed after the job, or its
/// source taken again) stays there, and `from` keeps any identity of its
/// own it has by now.
pub(super) fn restore_overrides(ctx: &mut Ctx<'_>) -> Result<(), WriteError> {
    let pending = std::mem::take(&mut ctx.overrides);
    let path = ctx.overrides_dir.join(OVERRIDES_FILE);
    if pending.is_empty() || fs::symlink_metadata(&path).is_err() {
        return Ok(());
    }
    let mut overrides = Overrides::load_for_update(&path);
    let mut changed = false;
    for (from, to) in pending {
        match fs::symlink_metadata(&to) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            // Still there (or unreadable): the file did not go back.
            _ => continue,
        }
        let Some(identity) = overrides.get(&to).cloned() else {
            continue;
        };
        if overrides.get(&from).is_some() {
            continue;
        }
        overrides.remove(&to);
        overrides.set(&from, identity);
        changed = true;
    }
    if !changed {
        return Ok(());
    }
    overrides.save(&path).map_err(|e| map_io(e, &path))
}

/// Puts the art choices the job rekeyed back under `from`, with the same
/// rules as [`restore_overrides`].
pub(super) fn restore_choices(ctx: &mut Ctx<'_>) -> Result<(), WriteError> {
    let pending = std::mem::take(&mut ctx.choices);
    let path = ctx.overrides_dir.join(CHOICES_FILE);
    if pending.is_empty() || fs::symlink_metadata(&path).is_err() {
        return Ok(());
    }
    let mut choices = ArtChoices::load_for_update(&path);
    let mut changed = false;
    for (from, to) in pending {
        match fs::symlink_metadata(&to) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            _ => continue,
        }
        changed |= choices.rekey(&to, &from);
    }
    if !changed {
        return Ok(());
    }
    choices.save(&path).map_err(|e| map_io(e, &path))
}

#[cfg(test)]
mod tests {
    use super::same_mtime;

    #[test]
    fn mtimes_match_within_what_the_volume_stores() {
        let t = 1_700_000_000_123_456_789i64;
        assert!(same_mtime(t, t));
        // FAT: rounded to an even second, up to 2 s off.
        assert!(same_mtime(
            1_700_000_000_000_000_000,
            1_700_000_001_999_999_999
        ));
        assert!(!same_mtime(
            1_700_000_000_000_000_000,
            1_700_000_002_000_000_001
        ));
        // Windows: whole 100 ns ticks.
        assert!(same_mtime(1_700_000_000_123_456_700, t));
        assert!(!same_mtime(1_700_000_000_123_456_600, t));
        // A precise mtime that differs is a different mtime.
        assert!(!same_mtime(t + 1, t));
        // exFAT: hundredths of a second.
        assert!(same_mtime(
            1_700_000_001_440_000_000,
            1_700_000_001_444_963_214
        ));
        assert!(!same_mtime(
            1_700_000_001_430_000_000,
            1_700_000_001_444_963_214
        ));
    }
}
