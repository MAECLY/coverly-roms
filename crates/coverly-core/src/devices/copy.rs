//! Copying games to a card, each one whole or not at all (devices spec V28,
//! V32, V44, V46). It only adds: nothing that was there is replaced, renamed
//! or deleted. Every step is noted on the computer before the next one, and
//! the card is asked for before anything is written on it.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Cursor, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use rusqlite::{params, TransactionBehavior};
use serde::Serialize;

use super::card_file::{forget_in_card_file, WriteEnv};
use super::card_io::{create_new, pour, read_back, sync_names, sync_renamed, Broke, Sums};
use super::card_store::CardFileError;
use super::identity::Held;
use super::journal::{
    paused_job, DeviceJournal, DeviceTag, JobGame, OpenFile, OpenFolder, OpenGame, ReadyFile,
};
use super::lease::StorageLease;
use super::leave::WriteLeave;
use super::listing::join;
use super::mods::is_mod_file;
use super::packed::one_game;
use super::plan::{DevicePlan, ItemOf, PictureSpec, PlannedGame};
use super::watch::StorageWatch;
use super::whole::extension;
use super::{inside, real_dir, DeviceError, NoWay};
use crate::archive::{open_archive, ArchiveError, ArchiveReader, Budget, Limits};
use crate::image::{process_image, Fit, ImageLimits, OutputSpec};
use crate::library::LibraryDb;
use crate::organize::cluster_size;
use crate::write::{
    apple_double, mtime_ns, put_asides_back, remove_dir, remove_file, remove_known,
    rename_dir_noclobber, rename_noclobber_indexed, HeldDisks, Known, WriteError,
};

const JPEG_QUALITY: u8 = 90;

/// Kept free on the card, for its own tables.
const SPARE: u64 = 8 << 20;

pub struct CopyEnv<'a> {
    pub write: WriteEnv<'a>,
    /// The folder of the library's database.
    pub library_dir: &'a Path,
    /// Where the journals are.
    pub data_dir: &'a Path,
    /// The locations that are connected, by id.
    pub roots: &'a HashMap<String, PathBuf>,
    pub cancel: &'a AtomicBool,
    pub progress: &'a dyn Fn(CopyProgress),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyProgress {
    /// From 1.
    pub game: usize,
    pub games: usize,
    pub title: String,
    pub bytes: u64,
    pub total: u64,
}

/// Why a job stopped before its end. It can go on from there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Paused {
    /// The card is not there any more, or it is another one.
    Card,
    /// It is there, and gives errors or does not keep what is written.
    CardFailed,
    Full,
    ReadOnly,
    /// The journal cannot grow, so nothing else is done.
    ComputerFull,
    Library {
        root_id: String,
    },
    /// The user stopped it.
    Stopped,
}

/// Why a game was not copied. The others are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CopyWhy {
    /// The file of the library is not there.
    Missing,
    /// It is not the one that was going to be copied.
    Changed,
    Unreadable,
    /// Something took one of its names on the card.
    NameTaken,
    /// The card cannot have that name.
    BadName,
    TooBig,
    /// There is room on the card, and not for more names in that folder.
    FolderFull,
    /// What the card has is not what was written.
    ReadBack,
    /// The list of games of the console cannot be read, so it is left.
    BadList,
    /// The console was turned off without saving what it knows of its games,
    /// and it would lose it if its list changed.
    UnsavedList,
    /// The copy of the list that was kept on the computer is not there.
    NoBackup,
}

impl CopyWhy {
    const ALL: [CopyWhy; 11] = [
        CopyWhy::Missing,
        CopyWhy::Changed,
        CopyWhy::Unreadable,
        CopyWhy::NameTaken,
        CopyWhy::BadName,
        CopyWhy::TooBig,
        CopyWhy::FolderFull,
        CopyWhy::ReadBack,
        CopyWhy::BadList,
        CopyWhy::UnsavedList,
        CopyWhy::NoBackup,
    ];

    pub fn parse(key: &str) -> Option<CopyWhy> {
        Self::ALL.into_iter().find(|w| w.key() == key)
    }

    pub fn key(self) -> &'static str {
        match self {
            CopyWhy::Missing => "missing",
            CopyWhy::Changed => "changed",
            CopyWhy::Unreadable => "unreadable",
            CopyWhy::NameTaken => "name-taken",
            CopyWhy::BadName => "bad-name",
            CopyWhy::TooBig => "too-big",
            CopyWhy::FolderFull => "folder-full",
            CopyWhy::ReadBack => "read-back",
            CopyWhy::BadList => "bad-list",
            CopyWhy::UnsavedList => "unsaved-list",
            CopyWhy::NoBackup => "no-backup",
        }
    }
}

/// Games are said by their id in the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CopyReport {
    pub job: String,
    pub done: Vec<String>,
    pub failed: Vec<(String, CopyWhy)>,
    /// Copied before the job stopped, and not on the card any more: they may
    /// have been removed, so they are not copied again.
    pub gone: Vec<String>,
    pub paused: Option<Paused>,
    /// Games that a paused job has not copied yet.
    pub left: usize,
    /// The games whose pictures were copied, one for each picture. The lists
    /// above are of games alone.
    pub pictures: Vec<String>,
    pub pictures_failed: Vec<(String, CopyWhy)>,
    pub pictures_left: usize,
    /// The systems whose list of games on the console names the pictures now.
    pub lists: Vec<String>,
    /// Their lists stay as they were, and nobody sees their pictures.
    pub lists_failed: Vec<(String, CopyWhy)>,
}

/// A moment of the copy of a game, after it happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Opened,
    /// A folder was made.
    Folder,
    /// A temporary file was made, still empty.
    Temp,
    /// Some of it is written.
    Part,
    Written,
    Flushed,
    ReadBack,
    Ready,
    /// It is noted that its files are about to get their names.
    Naming,
    /// A file, or a new folder, got its name.
    Named,
    NamesFlushed,
    /// Where something with a new name begins is on the card's disk too.
    Saved,
    Done,
    Stored,
    /// A file of the job was deleted.
    Deleted,
    /// A file of the card is whole on the computer, with its name.
    Kept,
    /// And the manifest names it.
    Manifest,
    /// All the files of a game that goes have a name that nobody looks for.
    SetAside,
    /// Their bytes were looked for once more, where they are now.
    LookedAgain,
    /// It is noted that they are about to be deleted.
    Going,
}

/// What a test makes of a step.
#[derive(Debug)]
pub enum Act {
    Go,
    /// The program is killed: nothing else runs.
    Kill,
    /// The card answers with an error.
    Fail(io::Error),
}

#[cfg(feature = "test-util")]
type Hook = Box<dyn FnMut(Step, &Path) -> Act>;

#[cfg(feature = "test-util")]
thread_local! {
    static HOOK: std::cell::RefCell<Option<Hook>> = const { std::cell::RefCell::new(None) };
}

/// Test hook: asked after each step of the copies of the calling thread.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn set_copy_hook(hook: Option<Hook>) {
    HOOK.with(|h| *h.borrow_mut() = hook);
}

/// Test hook: stops at the time number `n` (from 0) of a step, as a killed
/// program does.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn set_copy_cut(at: Option<(Step, usize)>) {
    set_copy_hook(at.map(|(step, n)| {
        let mut seen = 0;
        Box::new(move |s: Step, _: &Path| {
            seen += usize::from(s == step);
            match s == step && seen == n + 1 {
                true => Act::Kill,
                false => Act::Go,
            }
        }) as Hook
    }));
}

pub(super) fn act(_step: Step, _path: &Path) -> Act {
    #[cfg(feature = "test-util")]
    return HOOK.with(|h| match &mut *h.borrow_mut() {
        Some(hook) => hook(_step, _path),
        None => Act::Go,
    });
    #[cfg(not(feature = "test-util"))]
    Act::Go
}

/// Why the copy of a game did not get to its end.
#[derive(Debug)]
pub(super) enum Stop {
    /// Only this game.
    Drop(CopyWhy),
    Pause(Paused),
    Kill,
}

/// The journal could not grow.
pub(super) fn journal_full(_: WriteError) -> Stop {
    Stop::Pause(Paused::ComputerFull)
}

/// The card of a job, and what may be done on it.
pub(super) struct Card<'a> {
    pub root: PathBuf,
    pub watch: StorageWatch<'a>,
}

impl Card<'_> {
    /// Asked before each thing that is written.
    pub fn there(&self) -> Result<(), Stop> {
        self.watch.may_write().map_err(|e| pause_of(&e))
    }

    /// What an error of the card stops.
    pub fn broke(&self, e: io::Error) -> Stop {
        let left = self.watch.told(&e);
        match e.kind() {
            _ if left == CardFileError::Left => Stop::Pause(Paused::Card),
            ErrorKind::FileTooLarge => Stop::Drop(CopyWhy::TooBig),
            ErrorKind::InvalidFilename | ErrorKind::InvalidInput => Stop::Drop(CopyWhy::BadName),
            _ => match crate::organize::extract::is_disk_full(&e) {
                true => Stop::Pause(Paused::Full),
                false => pause_of(&left),
            },
        }
    }

    pub fn no_way(&self, e: NoWay) -> Stop {
        match e {
            // A link, or a file where a folder has to be.
            NoWay::Bad | NoWay::Link => Stop::Drop(CopyWhy::NameTaken),
            NoWay::Io(e) if e.kind() == ErrorKind::NotADirectory => Stop::Drop(CopyWhy::NameTaken),
            NoWay::Io(e) => self.broke(e),
        }
    }

    pub fn at(&self, step: Step, path: &Path) -> Result<(), Stop> {
        match act(step, path) {
            Act::Go => Ok(()),
            Act::Kill => Err(Stop::Kill),
            Act::Fail(e) => Err(self.broke(e)),
        }
    }

    /// The path of `rel`, whose folder is on the card and behind no link.
    pub fn path(&self, rel: &str) -> Result<PathBuf, NoWay> {
        let (dir, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        let dir = real_dir(&self.root, dir)?;
        inside(&dir, name).map_err(|_| NoWay::Bad)
    }

    /// Whether something is there with that name; a link counts.
    pub fn is_taken(&self, rel: &str) -> Result<bool, Stop> {
        let path = match self.path(rel) {
            Ok(path) => path,
            Err(NoWay::Io(e)) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(self.no_way(e)),
        };
        match fs::symlink_metadata(path) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(self.broke(e)),
        }
    }

    /// Deletes a file with its final name that was just proved, by way of
    /// another name, and looks at it once more. `false`: it stays.
    pub fn take_out(&self, path: &Path, known: &Known, job: &str) -> Result<bool, Stop> {
        self.there()?;
        let gone = match remove_known(path, known, job) {
            Ok(gone) => gone,
            Err(e) if e.kind() == ErrorKind::NotFound => true,
            Err(e) => return Err(self.broke(e)),
        };
        self.at(Step::Deleted, path)?;
        Ok(gone)
    }

    /// Deletes a file with a temporary name of the job. One that is gone is no matter.
    pub fn delete(&self, path: &Path) -> Result<(), Stop> {
        self.there()?;
        let double = Double::of(path);
        match remove_file(path) {
            Ok(()) => {
                double.clean();
                self.at(Step::Deleted, path)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(self.broke(e)),
        }
    }

    /// Gives the files that a deletion had set aside when it was cut their
    /// names again.
    pub fn asides_back(&self, job: &str, open: &OpenGame) {
        let paths: Vec<PathBuf> = (open.files.iter())
            .filter_map(|f| self.path(&f.to).ok())
            .collect();
        put_asides_back(job, &paths);
    }

    /// Deletes folders that the job made, the inner ones first, if nothing is
    /// in them.
    pub fn delete_empty(&self, dirs: &[String]) -> Result<(), Stop> {
        for dir in dirs.iter().rev() {
            self.there()?;
            if let Ok(path) = real_dir(&self.root, dir) {
                // What is in it is of somebody.
                let _ = remove_dir(&path);
            }
        }
        Ok(())
    }

    /// Takes away the empty folder that a new game was about to have its name
    /// from, where no other way of naming it was there and the program died in
    /// between. Only while the game still has its temporary name, and only an
    /// empty one: whatever is in it is of somebody.
    pub fn clear_stub(&self, open: &OpenGame) -> Result<(), Stop> {
        let Some(folder) = &open.folder else {
            return Ok(());
        };
        match real_dir(&self.root, &folder.temp) {
            Ok(_) => self.delete_empty(std::slice::from_ref(&folder.to)),
            Err(_) => Ok(()),
        }
    }

    /// The folders of a new game that has its name. While it has the temporary
    /// one, what is at the final one is of somebody.
    pub fn own_dirs(&self, open: &OpenGame) -> Vec<String> {
        let is_temp = |folder: &OpenFolder| real_dir(&self.root, &folder.temp).is_ok();
        match open.folder.as_ref().is_some_and(is_temp) {
            true => Vec::new(),
            false => open.inner_dirs(),
        }
    }

    /// Gives `temp` its name, unless something has it: `false` then.
    pub fn give(&self, temp: &str, to: &str, is_dir: bool) -> Result<bool, Stop> {
        self.there()?;
        let temp = self.path(temp).map_err(|e| self.no_way(e))?;
        let to = match self.path(to) {
            Ok(to) => to,
            Err(NoWay::Bad | NoWay::Link) => return Ok(false),
            Err(e) => return Err(self.no_way(e)),
        };
        let double = Double::of(&to);
        let done = match is_dir {
            true => rename_dir_noclobber(&temp, &to),
            false => rename_noclobber_indexed(&temp, &to),
        };
        match done {
            Ok(()) => {
                double.clean();
                self.at(Step::Named, &to)?;
                Ok(true)
            }
            Err(e) if is_taken(&e) => Ok(false),
            Err(e) => Err(self.broke(e)),
        }
    }

    /// Saves the names that a game was given.
    pub fn save_given(&self, open: &OpenGame) -> Result<(), Stop> {
        self.save_names(&open.holders())?;
        let renamed: Vec<&str> = match &open.folder {
            Some(folder) => vec![&folder.to],
            None => open.files.iter().map(|f| &*f.to).collect(),
        };
        self.save_renamed(&renamed)
    }

    /// Deletes what a game has with temporary names, and only that.
    pub fn delete_temps(&self, open: &OpenGame) -> Result<(), Stop> {
        let Some(folder) = &open.folder else {
            for f in &open.files {
                if let Ok(path) = self.path(&f.temp) {
                    self.delete(&path)?;
                }
            }
            return Ok(());
        };
        if real_dir(&self.root, &folder.temp).is_err() {
            return Ok(());
        }
        for f in &open.files {
            if let Ok(path) = self.path(&f.temp) {
                self.delete(&path)?;
            }
        }
        self.delete_empty(&open.temp_dirs())
    }

    /// Whether the file at `path` is, byte for byte, the one that was left.
    /// One that is not there is not.
    pub fn is_left(
        &self,
        path: &Path,
        f: &OpenFile,
        r: &ReadyFile,
        cancel: &AtomicBool,
    ) -> Result<bool, Stop> {
        Ok(self.prove(path, f, r, cancel)?.is_some())
    }

    /// Reads the file at `path` whole: what it is, if it is the one that was
    /// left.
    pub fn prove(
        &self,
        path: &Path,
        f: &OpenFile,
        r: &ReadyFile,
        cancel: &AtomicBool,
    ) -> Result<Option<Known>, Stop> {
        let began = SystemTime::now();
        let mtime_ns = match fs::symlink_metadata(path) {
            Ok(m) if m.is_file() && m.len() == f.size => m.modified().map_or(0, mtime_ns),
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(self.broke(e)),
        };
        match read_back(path, cancel) {
            Ok(s) if s.size == f.size && s.sha1 == r.sha1 && s.crc32 == r.crc32 => {
                let known = |crc32| Known {
                    len: s.size,
                    mtime_ns,
                    crc32,
                    began,
                };
                Ok(u32::from_str_radix(&s.crc32, 16).ok().map(known))
            }
            Ok(_) => Ok(None),
            Err(Broke::Stopped) => Err(Stop::Pause(Paused::Stopped)),
            Err(Broke::From(e) | Broke::To(e)) => Err(self.broke(e)),
        }
    }

    pub fn save_names(&self, dirs: &[String]) -> Result<(), Stop> {
        for dir in dirs {
            let path = real_dir(&self.root, dir).map_err(|e| self.no_way(e))?;
            sync_names(&path).map_err(|e| self.broke(e))?;
        }
        Ok(())
    }

    /// The same for what was given its final name.
    pub fn save_renamed(&self, rels: &[&str]) -> Result<(), Stop> {
        for rel in rels {
            let path = self.path(rel).map_err(|e| self.no_way(e))?;
            sync_renamed(&path).map_err(|e| self.broke(e))?;
            self.at(Step::Saved, &path)?;
        }
        Ok(())
    }

    /// Saves the names of the files `rels`, and the files with them, where
    /// they are: also the ones that a run that was cut gave and did not save.
    pub fn save_named(&self, rels: &[&str]) -> Result<(), Stop> {
        self.save_gone(rels.iter().copied())?;
        for rel in rels {
            if self.is_taken(rel)? {
                self.save_renamed(&[rel])?;
            }
        }
        Ok(())
    }

    /// Saves that the files and folders `rels` are not there any more: a card
    /// that is pulled out later does not have them again, whole or in part.
    /// To be called before the journal forgets their names.
    pub fn save_gone<'r>(&self, rels: impl Iterator<Item = &'r str>) -> Result<(), Stop> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        for rel in rels {
            // The folder it was in may be gone too.
            let mut dir = rel;
            let path = loop {
                dir = dir.rsplit_once('/').map_or("", |(dir, _)| dir);
                match real_dir(&self.root, dir) {
                    Ok(path) => break path,
                    // Or somebody has something else there by now.
                    Err(NoWay::Bad | NoWay::Link) if !dir.is_empty() => {}
                    Err(NoWay::Io(e)) if is_no_dir(&e) && !dir.is_empty() => {}
                    Err(e) => return Err(self.no_way(e)),
                }
            };
            if !dirs.contains(&path) {
                dirs.push(path);
            }
        }
        for dir in dirs {
            sync_names(&dir).map_err(|e| self.broke(e))?;
        }
        Ok(())
    }

    /// Makes a folder. One that is there by now is as good.
    pub fn make_dir(&self, rel: &str) -> Result<(), Stop> {
        self.there()?;
        let path = self.path(rel).map_err(|e| self.no_way(e))?;
        let double = Double::of(&path);
        match fs::create_dir(&path) {
            Ok(()) => double.clean(),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                real_dir(&self.root, rel).map_err(|e| self.no_way(e))?;
            }
            Err(e) => return Err(self.broke(e)),
        }
        self.at(Step::Folder, &path)
    }
}

impl OpenGame {
    /// The folder of a new game and the ones in it, by their names while it
    /// is written, the outer ones first.
    pub(super) fn temp_dirs(&self) -> Vec<String> {
        self.folders(|folder| &folder.temp, |f| &f.temp)
    }

    /// The same by their final names.
    pub(super) fn inner_dirs(&self) -> Vec<String> {
        self.folders(|folder| &folder.to, |f| &f.to)
    }

    /// The names that its files have, or had while they were written.
    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.files.iter().flat_map(|f| [&*f.to, &*f.temp])
    }

    /// The folders that have the names of the game, temporary or final, and
    /// the ones that were made for it, the outer ones first.
    fn holders(&self) -> Vec<String> {
        let dir_of = |rel: &String| rel.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
        let mut dirs: Vec<String> = match &self.folder {
            Some(folder) => vec![dir_of(&folder.to)],
            None => self.files.iter().map(|f| dir_of(&f.to)).collect(),
        };
        dirs.extend(self.dirs.iter().map(dir_of));
        dirs.sort();
        dirs.dedup();
        dirs
    }

    fn folders(
        &self,
        top: impl Fn(&OpenFolder) -> &String,
        of: impl Fn(&OpenFile) -> &String,
    ) -> Vec<String> {
        let Some(top) = self.folder.as_ref().map(top) else {
            return Vec::new();
        };
        let mut dirs: Vec<String> = (self.files.iter())
            .flat_map(|f| folders_of(of(f), top))
            .collect();
        dirs.push(top.clone());
        // One is before the ones in it.
        dirs.sort();
        dirs.dedup();
        dirs
    }
}

/// The folders between `top` and the file `rel`, the outer ones first.
fn folders_of(rel: &str, top: &str) -> Vec<String> {
    let below = rel.strip_prefix(top).unwrap_or_default();
    let mut out = Vec::new();
    let mut at = top.to_string();
    let mut pieces: Vec<&str> = below.split('/').filter(|p| !p.is_empty()).collect();
    pieces.pop();
    for piece in pieces {
        at = join(&at, piece);
        out.push(at.clone());
    }
    out
}

fn pause_of(e: &CardFileError) -> Stop {
    Stop::Pause(match e {
        CardFileError::Left => Paused::Card,
        CardFileError::ReadOnly => Paused::ReadOnly,
        CardFileError::Full => Paused::Full,
        _ => Paused::CardFailed,
    })
}

/// The `._` file that macOS makes beside a new one on a card. One that was
/// there before is not ours.
pub(super) struct Double(Option<PathBuf>);

impl Double {
    pub fn of(path: &Path) -> Double {
        let there = |p: &PathBuf| fs::symlink_metadata(p).is_ok();
        Double(apple_double(path).filter(|p| !there(p)))
    }

    pub fn clean(self) {
        if let Some(path) = self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

/// The locations of the library, held from the beginning of the job.
struct Library<'a> {
    roots: &'a HashMap<String, PathBuf>,
    /// Of the database, with the pictures that the user chose.
    dir: &'a Path,
    held: HashMap<String, HeldDisks>,
}

impl Library<'_> {
    fn of<'a>(roots: &'a HashMap<String, PathBuf>, dir: &'a Path) -> Library<'a> {
        let hold = |(id, path): (&String, &PathBuf)| (id.clone(), HeldDisks::of(path, path));
        let own = (String::new(), HeldDisks::of(dir, dir));
        Library {
            roots,
            dir,
            held: roots.iter().map(hold).chain([own]).collect(),
        }
    }

    fn left(root_id: &str) -> Stop {
        Stop::Pause(Paused::Library {
            root_id: root_id.to_string(),
        })
    }

    fn file(&self, f: &OpenFile) -> Result<PathBuf, Stop> {
        let root = match &*f.root_id {
            "" => Some(self.dir),
            id => self.roots.get(id).map(PathBuf::as_path),
        };
        let root = root.filter(|r| r.is_dir());
        let root = root.ok_or_else(|| Library::left(&f.root_id))?;
        inside(root, &f.from).map_err(|_| Stop::Drop(CopyWhy::Missing))
    }

    /// What an error of the file `f` stops.
    fn broke(&self, f: &OpenFile, e: &io::Error) -> Stop {
        let there = |h: &HeldDisks| h.still_there().is_ok();
        if !self.held.get(&f.root_id).is_some_and(there) {
            return Library::left(&f.root_id);
        }
        Stop::Drop(match e.kind() {
            ErrorKind::NotFound => CopyWhy::Missing,
            _ => CopyWhy::Unreadable,
        })
    }

    /// The file is the one that was going to be copied.
    fn is_same(&self, f: &OpenFile) -> Result<PathBuf, Stop> {
        let path = self.file(f)?;
        let meta = fs::metadata(&path).map_err(|e| self.broke(f, &e))?;
        match is_planned(f, &meta) {
            true => Ok(path),
            false => Err(Stop::Drop(CopyWhy::Changed)),
        }
    }

    /// Opens the archive that `f` is in, at `path`. It has to have what it had
    /// when the copy was planned, and nothing else.
    fn archive(&self, f: &OpenFile, path: &Path) -> Result<Option<Box<dyn ArchiveReader>>, Stop> {
        let Some(entry) = &f.entry else {
            return Ok(None);
        };
        let archive = match open_archive(path, &Limits::default()) {
            Ok(Some(archive)) => archive,
            Ok(None) => return Err(Stop::Drop(CopyWhy::Changed)),
            Err(e) => return Err(self.broke(f, &e.into())),
        };
        let ext = extension(&entry.name);
        match one_game(&*archive, entry.packed, |e| e == ext) {
            Ok(Some((now, size))) if now == *entry && size == f.size => Ok(Some(archive)),
            _ => Err(Stop::Drop(CopyWhy::Changed)),
        }
    }

    /// The bytes that the picture `f` has on the card, as its console wants
    /// it. One that cannot be read, or is enormous, is left out.
    fn picture(&self, f: &OpenFile, spec: &PictureSpec) -> Result<Vec<u8>, Stop> {
        let path = self.is_same(f)?;
        let limits = ImageLimits::default();
        let unreadable = || Stop::Drop(CopyWhy::Unreadable);
        if f.size > limits.max_input_bytes as u64 {
            return Err(unreadable());
        }
        let bytes = fs::read(&path).map_err(|e| self.broke(f, &e))?;
        self.is_same(f)?;
        let output = OutputSpec {
            format: spec.format,
            max_size: spec.max_size,
            fit: Fit::default(),
            jpeg_quality: JPEG_QUALITY,
        };
        let made = process_image(&bytes, &output, &limits).map_err(|_| unreadable())?;
        Ok(made.bytes)
    }
}

/// Hands the file `index` of `archive` to `write`. Its reader fails at the end
/// if the size or the CRC are not the ones that the archive says.
fn extract(
    archive: &mut dyn ArchiveReader,
    index: usize,
    write: &mut dyn FnMut(&mut dyn Read) -> Result<Sums, Broke>,
) -> Result<Sums, Broke> {
    let mut poured = None;
    let streamed = archive.stream_entries(&[index], &mut Budget::apply(), &mut |_, from| {
        let done = write(from);
        let whole = done.is_ok();
        poured = Some(done);
        // Any error ends it; the one that counts is in `poured`.
        whole.then_some(()).ok_or(ArchiveError::Cancelled)
    });
    match (poured, streamed) {
        (Some(Err(why)), _) => Err(why),
        (_, Err(e)) => Err(Broke::From(e.into())),
        (Some(sums), Ok(())) => sums,
        (None, Ok(())) => Err(Broke::From(ErrorKind::InvalidData.into())),
    }
}

fn is_planned(f: &OpenFile, meta: &fs::Metadata) -> bool {
    let date = meta.modified().map_or(0, mtime_ns);
    let size = f.entry.as_ref().map_or(f.size, |e| e.packed);
    meta.is_file() && meta.len() == size && date == f.mtime_ns
}

/// A game that is to be copied, or that was begun and has to get to its end.
pub(super) struct Todo<'a> {
    /// Its place in the plan.
    pub item: usize,
    pub game: &'a PlannedGame,
    pub begun: Option<&'a JobGame>,
}

/// One run of a job.
pub(super) struct Run<'a, 'e> {
    pub db: &'a mut LibraryDb,
    pub env: &'a CopyEnv<'e>,
    pub storage: String,
    pub card: Card<'e>,
    pub journal: DeviceJournal,
    pub report: CopyReport,
    /// All that the job copies, and which of it is there.
    pub planned: &'a [PlannedGame],
    pub on_card: HashSet<usize>,
    library: Library<'a>,
    /// The bytes of the picture that is about to be written.
    picture: Vec<u8>,
    /// What the user said of the card.
    said: Held,
    /// Places that are taken now, and will be free by the time that a game
    /// gets its names, as [`name_key`] has them.
    pub freed: HashSet<String>,
    /// Of the next temporary name.
    pub temps: u32,
    cluster: u64,
    /// The rows of some game could not be stored.
    pub rows_lack: bool,
    bytes: u64,
    total: u64,
}

impl<'a, 'e> Run<'a, 'e> {
    pub fn new(
        db: &'a mut LibraryDb,
        env: &'a CopyEnv<'e>,
        leave: &WriteLeave,
        journal: DeviceJournal,
        planned: &'a [PlannedGame],
        temps: u32,
    ) -> Run<'a, 'e> {
        Run {
            db,
            env,
            storage: leave.storage().to_string(),
            card: Card {
                root: leave.path().to_path_buf(),
                watch: leave.watch(&env.write),
            },
            report: CopyReport {
                job: journal.job().to_string(),
                ..CopyReport::default()
            },
            journal,
            planned,
            on_card: HashSet::new(),
            library: Library::of(env.roots, env.library_dir),
            picture: Vec::new(),
            said: env.write.answers.holding(leave.path()),
            freed: HashSet::new(),
            temps,
            cluster: cluster_size(leave.path()).unwrap_or(1),
            rows_lack: false,
            bytes: 0,
            total: 0,
        }
    }

    /// Copies `todo`, and ends the job if nothing stops it.
    pub fn go(mut self, todo: &[Todo]) -> Result<CopyReport, DeviceError> {
        // A picture weighs nothing beside a game.
        let weighs = |g: &PlannedGame| match g.of.is_game() {
            true => g.files.iter().map(|f| f.size).sum::<u64>(),
            false => 0,
        };
        self.total = todo.iter().map(|t| weighs(t.game)).sum();
        // A game and its pictures are one step for the user.
        let is_list = |n: usize| todo[n].game.of == ItemOf::List;
        let is_next =
            |n: usize| !is_list(n) && (n == 0 || todo[n - 1].game.game != todo[n].game.game);
        let games = (0..todo.len()).filter(|n| is_next(*n)).count();
        let mut at = 0;
        // One that does not come back as it was written may be the file. Two
        // in a row are the card.
        let mut wrong = 0;
        let mut through = 0;
        for (n, Todo { item, game, begun }) in todo.iter().enumerate() {
            at += usize::from(is_next(n));
            let (is_game, is_list) = (game.of.is_game(), is_list(n));
            // Without its game it is of no use to anybody.
            let is_of = |id: &String| *id == game.game;
            let lost = self.report.failed.iter().any(|(id, _)| is_of(id))
                || self.report.gone.iter().any(is_of);
            if game.of.picture().is_some() && begun.is_none() && lost {
                continue;
            }
            let progress = |bytes, total| {
                (self.env.progress)(CopyProgress {
                    game: at,
                    games,
                    title: game.title.clone(),
                    bytes,
                    total,
                });
            };
            self.bytes = through;
            if !is_list {
                progress(self.bytes, self.total);
            }
            let mut out = false;
            let done = match is_list {
                true => self.list(*item, game, *begun),
                false => self.one(*item, game, *begun, &progress).map(|()| true),
            };
            let stop = match done {
                Ok(done) => {
                    wrong = 0;
                    self.on_card.insert(*item);
                    match is_game {
                        _ if is_list => {
                            let system = done.then(|| game.system.clone());
                            self.report.lists.extend(system);
                        }
                        true => self.report.done.push(game.game.clone()),
                        false => self.report.pictures.push(game.game.clone()),
                    }
                    None
                }
                Err(Stop::Drop(why)) => {
                    wrong = if why == CopyWhy::ReadBack {
                        wrong + 1
                    } else {
                        0
                    };
                    match self.journal.dropped(*item, why.key()) {
                        Err(_) => Some(Stop::Pause(Paused::ComputerFull)),
                        Ok(()) => {
                            out = true;
                            let of = (game.game.clone(), why);
                            match is_game {
                                _ if is_list => {
                                    let of = (game.system.clone(), why);
                                    self.report.lists_failed.push(of);
                                }
                                true => self.report.failed.push(of),
                                false => self.report.pictures_failed.push(of),
                            }
                            (wrong == 2).then_some(Stop::Pause(Paused::CardFailed))
                        }
                    }
                }
                Err(stop) => Some(stop),
            };
            match stop {
                None | Some(Stop::Drop(_)) => {}
                Some(Stop::Kill) => return Err(DeviceError::Cancelled),
                Some(Stop::Pause(why)) => {
                    let rest = &todo[n + usize::from(out)..];
                    self.report.left = rest.iter().filter(|t| t.game.of.is_game()).count();
                    let pictures = rest.iter().filter(|t| t.game.of.picture().is_some());
                    self.report.pictures_left = pictures.count();
                    self.report.paused = Some(why);
                    break;
                }
            }
            through += weighs(game);
        }
        self.end()
    }

    fn end(self) -> Result<CopyReport, DeviceError> {
        let Run {
            db,
            env,
            journal,
            report,
            rows_lack,
            card,
            said,
            ..
        } = self;
        if card.there().is_ok() {
            said.renew();
        }
        if report.paused.is_none() {
            journal.finish()?;
        }
        if rows_lack {
            // They are made again from the journal the next time too.
            let _ = store_again(db, env.data_dir, &report.job);
        }
        Ok(report)
    }

    fn one(
        &mut self,
        item: usize,
        game: &PlannedGame,
        begun: Option<&JobGame>,
        progress: &dyn Fn(u64, u64),
    ) -> Result<(), Stop> {
        if let Some(begun) = begun {
            if self.recover(begun)? {
                return Ok(());
            }
        }
        self.game(item, game, progress)
    }

    pub fn game(
        &mut self,
        item: usize,
        game: &PlannedGame,
        progress: &dyn Fn(u64, u64),
    ) -> Result<(), Stop> {
        let (open, ready) = self.whole(item, game, progress)?;
        self.name(item, &open, &ready, &[])
    }

    /// Reads whole what a game is copied from, before anything goes to make
    /// room for it.
    pub fn read_library(&self, game: &PlannedGame) -> Result<(), Stop> {
        for f in &game.files {
            let f = OpenFile {
                root_id: f.root_id.clone(),
                from: f.from.clone(),
                to: f.to.clone(),
                temp: String::new(),
                size: f.size,
                mtime_ns: f.mtime_ns,
                entry: f.entry.clone(),
            };
            let path = self.library.is_same(&f)?;
            match read_back(&path, self.env.cancel) {
                Ok(_) => {}
                Err(Broke::Stopped) => return Err(Stop::Pause(Paused::Stopped)),
                Err(Broke::From(e) | Broke::To(e)) => return Err(self.library.broke(&f, &e)),
            }
            self.library.is_same(&f)?;
        }
        Ok(())
    }

    /// Writes a game with its temporary names, whole and read back.
    pub fn whole(
        &mut self,
        item: usize,
        game: &PlannedGame,
        progress: &dyn Fn(u64, u64),
    ) -> Result<(OpenGame, Vec<ReadyFile>), Stop> {
        if self.env.cancel.load(Ordering::Relaxed) {
            return Err(Stop::Pause(Paused::Stopped));
        }
        self.card.there()?;
        let open = self.prepare(game)?;
        if open.of.is_game() {
            for f in &open.files {
                self.library.is_same(f)?;
            }
        }
        self.has_room(&open)?;
        (self.journal.open(item, open.clone())).map_err(journal_full)?;
        self.card.at(Step::Opened, &self.card.root)?;
        match self.write(item, &open, progress) {
            Ok(ready) => Ok((open, ready)),
            Err(Stop::Kill) => Err(Stop::Kill),
            Err(stop) => {
                // Without its card, or with one that fails, it stays for when
                // the job goes on.
                self.card.delete_temps(&open)?;
                self.card.delete_empty(&open.dirs)?;
                self.card.save_gone(open.names())?;
                Err(match stop {
                    Stop::Pause(Paused::Full) if self.has_room(&open).is_ok() => {
                        Stop::Drop(CopyWhy::FolderFull)
                    }
                    stop => stop,
                })
            }
        }
    }

    /// A temporary name in the folder `dir` of the card, that nothing had.
    pub fn temp(&mut self, dir: &str) -> String {
        let name = format!(".coverly-{}-{}.tmp", self.journal.job(), self.temps);
        self.temps += 1;
        join(dir, &name)
    }

    /// The paths of a game on the card, its temporary names, and the folders
    /// that are to be made. Nothing has any of its names.
    fn prepare(&mut self, game: &PlannedGame) -> Result<OpenGame, Stop> {
        let mut temp = |dir: &str| self.temp(dir);
        let dir_of = |rel: &str| rel.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
        let folder = (game.new_folder.as_ref()).map(|to| OpenFolder {
            to: to.clone(),
            temp: temp(&dir_of(to)),
        });
        let mut files: Vec<OpenFile> = (game.files.iter())
            .map(|f| OpenFile {
                root_id: f.root_id.clone(),
                from: f.from.clone(),
                to: f.to.clone(),
                temp: match &folder {
                    Some(folder) => f.to.replacen(&folder.to, &folder.temp, 1),
                    None => temp(&dir_of(&f.to)),
                },
                size: f.size,
                mtime_ns: f.mtime_ns,
                entry: f.entry.clone(),
            })
            .collect();
        let tops: Vec<&str> = match &folder {
            Some(folder) => vec![&folder.to],
            None => files.iter().map(|f| &*f.to).collect(),
        };
        let mut dirs: Vec<String> = Vec::new();
        for to in tops {
            let mut missing = Vec::new();
            let mut dir = dir_of(to);
            while !dir.is_empty() && !dirs.contains(&dir) {
                match real_dir(&self.card.root, &dir) {
                    Ok(_) => break,
                    Err(NoWay::Io(e)) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => return Err(self.card.no_way(e)),
                }
                missing.push(dir.clone());
                dir = dir_of(&dir);
            }
            dirs.extend(missing.into_iter().rev());
            if !self.freed.contains(&crate::write::name_key(to)) && self.card.is_taken(to)? {
                return Err(Stop::Drop(CopyWhy::NameTaken));
            }
        }
        if let (Some(spec), [file]) = (game.of.picture(), &mut files[..]) {
            self.picture = self.library.picture(file, &spec)?;
            file.size = self.picture.len() as u64;
        }
        Ok(OpenGame {
            of: game.of,
            game: game.game.clone(),
            title: game.title.clone(),
            system: game.system.clone(),
            files,
            folder,
            dirs,
            in_list: game.in_list.clone(),
        })
    }

    pub fn has_room(&self, open: &OpenGame) -> Result<(), Stop> {
        let blocks = |bytes: u64| bytes.div_ceil(self.cluster) * self.cluster;
        let files: u64 = open.files.iter().map(|f| blocks(f.size)).sum();
        let inner = open.inner_dirs().len();
        let needed = files + (open.dirs.len() + inner) as u64 * self.cluster + SPARE;
        match self.card.watch.free() {
            Some(free) if free < needed => {
                self.card.there()?;
                Err(Stop::Pause(Paused::Full))
            }
            _ => Ok(()),
        }
    }

    /// Writes the files of a game with their temporary names, and notes that
    /// they are whole.
    fn write(
        &mut self,
        item: usize,
        open: &OpenGame,
        progress: &dyn Fn(u64, u64),
    ) -> Result<Vec<ReadyFile>, Stop> {
        for dir in &open.dirs {
            self.card.make_dir(dir)?;
        }
        if let Some(folder) = &open.folder {
            self.card.make_dir(&folder.temp)?;
        }
        let mut ready = Vec::with_capacity(open.files.len());
        for f in &open.files {
            if let Some(folder) = &open.folder {
                for dir in folders_of(&f.temp, &folder.temp) {
                    if real_dir(&self.card.root, &dir).is_err() {
                        self.card.make_dir(&dir)?;
                    }
                }
            }
            ready.push(self.file(f, open.of.is_game(), progress)?);
        }
        // What is noted as whole has to be found there after a pull, also in
        // a folder that is new. The names in a new folder go with it, and
        // nobody looks at them again. A test on plain folders cannot tell
        // whether this was done: `devices_images.rs`, that pulls out a disk
        // image, is what fails without it.
        self.card.save_names(&open.holders())?;
        self.card.save_names(&open.temp_dirs())?;
        (self.journal.ready(item, ready.clone())).map_err(journal_full)?;
        self.card.at(Step::Ready, &self.card.root)?;
        Ok(ready)
    }

    /// Writes a file of the library or, if it is not `of_game`, the picture
    /// that was just made.
    fn file(
        &mut self,
        f: &OpenFile,
        of_game: bool,
        progress: &dyn Fn(u64, u64),
    ) -> Result<ReadyFile, Stop> {
        let made = std::mem::take(&mut self.picture);
        let (card, library) = (&self.card, &self.library);
        let (mut source, mut archive, date): (Box<dyn Read>, _, _) = match of_game {
            true => {
                let from = library.is_same(f)?;
                let file = File::open(&from).map_err(|e| library.broke(f, &e))?;
                let date = file.metadata().and_then(|m| m.modified()).ok();
                (Box::new(file), library.archive(f, &from)?, date)
            }
            false => (Box::new(Cursor::new(made)), None, None),
        };
        card.there()?;
        let temp = card.path(&f.temp).map_err(|e| card.no_way(e))?;
        let double = Double::of(&temp);
        let mut out = create_new(&temp).map_err(|e| card.broke(e))?;
        card.at(Step::Temp, &temp)?;
        let (mut killed, total) = (false, self.total);
        let bytes = &mut self.bytes;
        let mut through = |n| {
            *bytes += if of_game { n } else { 0 };
            progress(*bytes, total);
            match act(Step::Part, &temp) {
                Act::Go => Ok(()),
                Act::Fail(e) => Err(e),
                Act::Kill => {
                    killed = true;
                    Err(io::Error::other("killed"))
                }
            }
        };
        let mut write = |from: &mut dyn Read| {
            let mut from = from;
            pour(&mut from, Some(&mut out), self.env.cancel, &mut through)
        };
        let poured = match (&mut archive, &f.entry) {
            (Some(archive), Some(entry)) => extract(&mut **archive, entry.index, &mut write),
            _ => write(&mut source),
        };
        let sums = match poured {
            Ok(sums) => sums,
            Err(_) if killed => return Err(Stop::Kill),
            Err(Broke::Stopped) => return Err(Stop::Pause(Paused::Stopped)),
            Err(Broke::From(e)) => return Err(library.broke(f, &e)),
            Err(Broke::To(e)) => return Err(card.broke(e)),
        };
        if sums.size != f.size {
            return Err(Stop::Drop(CopyWhy::Changed));
        }
        // A date that the card cannot keep is no reason to leave the game.
        if let Some(date) = date {
            let _ = out.set_modified(date);
        }
        card.at(Step::Written, &temp)?;
        out.sync_all().map_err(|e| card.broke(e))?;
        drop(out);
        double.clean();
        card.at(Step::Flushed, &temp)?;
        let back = match read_back(&temp, self.env.cancel) {
            Ok(back) => back,
            Err(Broke::Stopped) => return Err(Stop::Pause(Paused::Stopped)),
            Err(Broke::From(e) | Broke::To(e)) => return Err(card.broke(e)),
        };
        card.at(Step::ReadBack, &temp)?;
        if of_game {
            library.is_same(f)?;
        }
        let kept = fs::symlink_metadata(&temp).map_err(|e| card.broke(e))?;
        // Whatever was read, it was of this card.
        card.there()?;
        if back != sums {
            return Err(Stop::Drop(CopyWhy::ReadBack));
        }
        Ok(ReadyFile {
            crc32: sums.crc32,
            sha1: sums.sha1,
            mtime_ns: kept.modified().map_or(0, mtime_ns),
        })
    }

    /// Gives the files of a game that are whole their names, the sheet last,
    /// and notes that it is about to, and that it is there. `named`: which ones have theirs already.
    /// One that cannot get them all is taken back: nothing of it stays.
    pub fn name(
        &mut self,
        item: usize,
        open: &OpenGame,
        ready: &[ReadyFile],
        named: &[bool],
    ) -> Result<(), Stop> {
        self.journal.naming(item).map_err(journal_full)?;
        self.card.at(Step::Naming, &self.card.root)?;
        match self.give_all(open, named) {
            Ok(()) => {}
            Err(Stop::Drop(why)) => {
                self.take_back(item, open, Some(ready))?;
                return Err(Stop::Drop(why));
            }
            Err(stop) => return Err(stop),
        }
        let card = &self.card;
        self.journal.done(item).map_err(journal_full)?;
        card.at(Step::Done, &card.root)?;
        self.rows_lack |=
            store_rows(self.db, &self.storage, &self.report.job, &[(open, ready)]).is_err();
        self.card.at(Step::Stored, &self.card.root)
    }

    fn give_all(&self, open: &OpenGame, named: &[bool]) -> Result<(), Stop> {
        let card = &self.card;
        let has = |n: usize| named.get(n).copied().unwrap_or(false);
        let given = match &open.folder {
            Some(folder) => has(0) || card.give(&folder.temp, &folder.to, true)?,
            None => {
                let mut all = true;
                for (n, f) in open.files.iter().enumerate() {
                    all = all && (has(n) || card.give(&f.temp, &f.to, false)?);
                }
                all
            }
        };
        if !given {
            // Whoever took the name keeps it, and nobody sees half a game.
            return Err(Stop::Drop(CopyWhy::NameTaken));
        }
        card.save_given(open)?;
        card.at(Step::NamesFlushed, &card.root)?;
        card.there()
    }

    /// Deletes what a game that did not get to its end has on the card, if
    /// it is as it was left. While something of it cannot be deleted the job
    /// stops there: a game that is left out is not looked at again. `named`:
    /// what was read of its files, if they may have their names. Without it
    /// what has them is of somebody: the old version has the same ones.
    pub fn take_back(
        &mut self,
        item: usize,
        open: &OpenGame,
        named: Option<&[ReadyFile]>,
    ) -> Result<(), Stop> {
        let done = match named {
            Some(ready) => self.take_names(item, open, ready),
            None => Ok(()),
        };
        let done = done.and_then(|()| self.take_temps(open));
        done.map_err(|stop| match stop {
            Stop::Drop(_) => Stop::Pause(Paused::CardFailed),
            stop => stop,
        })
    }

    fn take_names(
        &mut self,
        item: usize,
        open: &OpenGame,
        ready: &[ReadyFile],
    ) -> Result<(), Stop> {
        let card = &self.card;
        for (f, r) in open.files.iter().zip(ready).rev() {
            // While it has its temporary name, the other one is of somebody,
            // and so is what is where one of its folders would be.
            match card.is_taken(&f.to) {
                Ok(true) if !card.is_taken(&f.temp)? => {}
                Ok(_) | Err(Stop::Drop(_)) => continue,
                Err(stop) => return Err(stop),
            }
            let path = card.path(&f.to).map_err(|e| card.no_way(e))?;
            if let Some(known) = card.prove(&path, f, r, self.env.cancel)? {
                if !card.take_out(&path, &known, self.journal.job())? {
                    return Err(Stop::Pause(Paused::CardFailed));
                }
            }
        }
        card.save_gone(open.names())?;
        self.journal.unnamed(item).map_err(journal_full)
    }

    fn take_temps(&self, open: &OpenGame) -> Result<(), Stop> {
        let card = &self.card;
        let own = card.own_dirs(open);
        card.delete_temps(open)?;
        card.delete_empty(&own)?;
        card.delete_empty(&open.dirs)?;
        card.save_gone(open.names())
    }
}

/// There is no folder there.
fn is_no_dir(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// Something has the name already.
fn is_taken(e: &io::Error) -> bool {
    use ErrorKind::{AlreadyExists, DirectoryNotEmpty, IsADirectory};
    matches!(e.kind(), AlreadyExists | DirectoryNotEmpty | IsADirectory)
}

/// Notes in the database the files that Coverly left, whole.
pub(super) fn store_rows(
    db: &mut LibraryDb,
    storage: &str,
    job: &str,
    games: &[(&OpenGame, &[ReadyFile])],
) -> Result<(), DeviceError> {
    let tx = (db.conn_mut()).transaction_with_behavior(TransactionBehavior::Immediate)?;
    {
        let mut insert = tx.prepare_cached(
            "INSERT OR REPLACE INTO device_left
               (storage_id, rel_path, game_id, part, size, mtime_ns, crc32, sha1, verified, job)
             SELECT ?1, ?2, (SELECT id FROM games WHERE id = ?3),
               COALESCE(?11, (SELECT role FROM files WHERE root_id = ?4 AND rel_path = ?5
                              AND role IN ('update', 'dlc')), 'rom'), ?6, ?7, ?8, ?9, 1, ?10
             WHERE EXISTS (SELECT 1 FROM device_storages WHERE id = ?1)",
        )?;
        for (open, ready) in games {
            for (f, r) in open.files.iter().zip(*ready) {
                insert.execute(params![
                    storage,
                    f.to,
                    open.game,
                    f.root_id,
                    f.from,
                    i64::try_from(f.size).unwrap_or(i64::MAX),
                    r.mtime_ns,
                    r.crc32,
                    r.sha1,
                    job,
                    match open.of.is_game() {
                        true => is_mod_file(&f.from).then_some("mod"),
                        false => Some("art"),
                    },
                ])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

/// The rows of every game that `job` left, from its journal.
pub(super) fn store_again(
    db: &mut LibraryDb,
    data_dir: &Path,
    job: &str,
) -> Result<(), DeviceError> {
    use super::journal::{device_job, GameState};
    let read = device_job(data_dir, job)?;
    let games: Vec<(&OpenGame, &[ReadyFile])> = (read.games.iter())
        .filter(|g| g.state == GameState::Done && !g.is_list())
        .filter_map(|g| Some((g.open.as_ref()?, g.ready.as_deref()?)))
        .collect();
    store_rows(db, &read.tag.storage, job, &games)
}

/// The files of a game are not what was written there.
pub(super) fn unchecked(db: &LibraryDb, storage: &str, game: &JobGame) -> Result<(), DeviceError> {
    for (f, _) in game.files() {
        db.conn().execute(
            "UPDATE device_left SET verified = 0 WHERE storage_id = ?1 AND rel_path = ?2",
            params![storage, f.to],
        )?;
    }
    Ok(())
}

/// Copies the games of `plan` to the card of `leave`. What stops it leaves
/// the job paused, with the games before whole.
pub fn copy_games(
    db: &mut LibraryDb,
    leave: WriteLeave,
    plan: &DevicePlan,
    env: &CopyEnv,
) -> Result<CopyReport, DeviceError> {
    if leave.storage() != plan.storage || plan.is_empty() {
        return Err(DeviceError::BadChoice);
    }
    let _lease = StorageLease::take(env.library_dir, leave.storage())?;
    if let Some(job) = paused_job(env.data_dir, leave.storage())? {
        return Err(DeviceError::Busy { job });
    }
    let tag = DeviceTag::of(db, leave.storage())?;
    may_begin(&leave, env)?;
    let items = plan.items();
    let paths = items.iter().flat_map(|g| &g.files).map(|f| &*f.to);
    out_of_the_index(db, leave.storage(), paths, env);
    let journal = DeviceJournal::begin(leave.path(), env.data_dir, tag, None, &items)?;
    let run = Run::new(db, env, &leave, journal, &items, 0);
    let todo: Vec<Todo> = (items.iter().enumerate())
        .map(|(item, game)| Todo {
            item,
            game,
            begun: None,
        })
        .collect();
    run.go(&todo)
}

/// What is about to be written is not told by the card's own file. One that
/// cannot be written does not stop a copy: the next connection reads more.
pub(super) fn out_of_the_index<'a>(
    db: &mut LibraryDb,
    storage: &str,
    paths: impl Iterator<Item = &'a str>,
    env: &CopyEnv,
) {
    let _ = forget_in_card_file(db, storage, &paths.collect(), &env.write);
}

/// The card is there and can be written on.
pub(super) fn may_begin(leave: &WriteLeave, env: &CopyEnv) -> Result<(), DeviceError> {
    (leave.watch(&env.write).may_write()).map_err(|e| match e {
        CardFileError::ReadOnly => DeviceError::ReadOnly,
        _ => DeviceError::NotConnected,
    })
}
