//! The disks of a job, kept in its journal and asked again before it is
//! undone or resumed: what it says to do is only right on the disk it was
//! done on. On another card at the same place every file looks gone, that
//! is, undone.
//!
//! A volume with an identity of its own is known by it. One without (a
//! memory card formatted by a console, a network share) answers to
//! whatever is mounted at its path, and is known by some of the files it
//! had when the job began and by what the job left there, in its Trash too.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::transfer::{dir_matches_fp, mtime_ns};
use super::{
    absolute_from, file_matches_fp, journals, name_key, parse, Fingerprint, Line, Op, WriteError,
};
use crate::volumes::volume_uuid;

/// How many files of a volume without an identity a journal keeps.
const SAMPLE: usize = 32;
/// How many names are read to choose them.
const LOOK_AT: usize = 6_000;
/// How many of the files looked for have to be there.
const SAME_DISK_PERCENT: usize = 80;

/// A disk as a job knew it, to know it again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskId {
    /// The volume's identity.
    pub id: String,
    /// It is only where the volume was mounted: any other disk there has
    /// the same one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub weak: bool,
    /// Some of the files a weak one had when the job began.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<SeenFile>,
}

/// A file of a disk without an identity, `path` below the job's folder
/// with `/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenFile {
    pub path: String,
    pub size: u64,
    pub mtime_ns: i64,
}

/// The disks of a job: the one of its root, and the one its files came
/// from when the job names another folder for them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobDisks {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<DiskId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<DiskId>,
}

/// Says the identity of the volume of a path instead of the system.
#[cfg(feature = "test-util")]
pub type DiskHook = fn(&Path) -> Option<String>;

#[cfg(feature = "test-util")]
thread_local! {
    static DISK: std::cell::Cell<Option<DiskHook>> = const { std::cell::Cell::new(None) };
}

/// Test hook: a path `f` answers for is on that volume, for the calling
/// thread. `None` clears it.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn set_disk_hook(f: Option<DiskHook>) {
    DISK.with(|c| c.set(f));
}

/// The identity of the volume of `path`, and whether it is only its place.
fn identity(path: &Path) -> Option<(String, bool)> {
    #[cfg(feature = "test-util")]
    if let Some(id) = DISK.with(std::cell::Cell::get).and_then(|f| f(path)) {
        return Some((id.clone(), id.starts_with("path:")));
    }
    let id = volume_uuid(path)?;
    let weak = id.starts_with("path:");
    #[cfg(windows)]
    if let Some(serial) = super::disks::serial_number(path).filter(|_| weak) {
        return Some((format!("serial:{serial:08x}"), false));
    }
    Some((if weak { id } else { format!("uuid:{id}") }, weak))
}

impl JobDisks {
    /// The disks a job that writes in `root` and takes from `source` is
    /// about to use.
    pub(crate) fn of(root: &Path, source: Option<&Path>) -> JobDisks {
        JobDisks {
            root: disk_of(root),
            source: source.filter(|s| *s != root).and_then(disk_of),
        }
    }

    /// They are the ones at `root` and `source` now.
    /// [`WriteError::OtherDisk`] names the folder of one that is not.
    pub(super) fn check(
        &self,
        data_dir: &Path,
        job: &str,
        root: &Path,
        source: &Path,
        entries: &[Line],
    ) -> Result<(), WriteError> {
        for (path, disk) in [(root, &self.root), (source, &self.source)] {
            let Some(disk) = disk else { continue };
            if !is_disk(path, disk, || Since::of(data_dir, job, source, entries)) {
                return Err(WriteError::OtherDisk(path.to_path_buf()));
            }
        }
        Ok(())
    }
}

fn disk_of(path: &Path) -> Option<DiskId> {
    let (id, weak) = identity(path)?;
    let files = if weak { sample(path) } else { Vec::new() };
    Some(DiskId { id, weak, files })
}

/// What was done with the files of a disk since a job began on it.
struct Since {
    /// Where the job moved each file or folder.
    moves: HashMap<PathBuf, PathBuf>,
    /// The paths it, or a later job, wrote, took or moved again.
    touched: HashSet<String>,
    /// The folders where something it moved or sent to the Trash is as it
    /// left it.
    left: HashSet<PathBuf>,
}

impl Since {
    fn of(data_dir: &Path, job: &str, source: &Path, entries: &[Line]) -> Since {
        let mut since = Since {
            moves: HashMap::new(),
            touched: HashSet::new(),
            left: HashSet::new(),
        };
        // What each file was when it was about to go to the Trash.
        let mut going: HashMap<&Path, &Fingerprint> = HashMap::new();
        for line in entries {
            let Line::Entry { target, op, fp, .. } = line else {
                continue;
            };
            match (op, fp) {
                (Op::Moved { from, .. } | Op::DirMoved { from }, Some(fp)) => {
                    let there = match op {
                        Op::DirMoved { .. } => target.is_dir() && dir_matches_fp(target, fp),
                        _ => file_matches_fp(target, fp),
                    };
                    if there {
                        since.left.extend(target.parent().map(Path::to_path_buf));
                    }
                    let from = absolute_from(source, from.clone());
                    since.moves.insert(from, target.clone());
                }
                (Op::ArchiveTrash { from }, Some(fp)) => {
                    going.insert(from, fp);
                    since.note(source, line);
                }
                (Op::ArchiveTrashed { from, trash }, _) => {
                    let was = going.get(from.as_path());
                    let there = |at: &&PathBuf| was.is_some_and(|fp| file_matches_fp(at, fp));
                    let dir = trash.as_ref().filter(there).and_then(|at| at.parent());
                    since.left.extend(dir.map(Path::to_path_buf));
                    since.note(source, line);
                }
                _ => since.note(source, line),
            }
        }
        for later in journals(data_dir).unwrap_or_default() {
            if later.job.as_str() <= job {
                continue;
            }
            let Ok((
                Line::Header {
                    root, source_root, ..
                },
                lines,
                _,
            )) = parse(&later.path)
            else {
                continue;
            };
            let source = source_root.unwrap_or(root);
            for line in &lines {
                since.note(&source, line);
            }
        }
        since
    }

    fn note(&mut self, source: &Path, line: &Line) {
        let Line::Entry { target, op, .. } = line else {
            return;
        };
        let from = match op {
            Op::Moved { from, .. }
            | Op::DirMoved { from }
            | Op::ArchiveTrash { from }
            | Op::ArchiveTrashed { from, .. } => Some(absolute_from(source, from.clone())),
            _ => None,
        };
        for path in from.iter().chain([target]) {
            self.touched.insert(name_key(&path.to_string_lossy()));
        }
    }

    fn has(&self, path: &Path) -> bool {
        path.ancestors()
            .any(|p| self.touched.contains(&name_key(&p.to_string_lossy())))
    }

    /// Where the job put what was at `path`, on its own or with its folder.
    fn went_to(&self, path: &Path) -> Option<PathBuf> {
        path.ancestors().find_map(|from| {
            let to = self.moves.get(from)?;
            let below = path.strip_prefix(from).ok()?;
            Some(match below.as_os_str().is_empty() {
                true => to.clone(),
                false => to.join(below),
            })
        })
    }
}

/// The disk at `root` is `disk`. One that had no identity may have one
/// now: of two cards alike only the first to come in has its own.
fn is_disk(root: &Path, disk: &DiskId, since: impl FnOnce() -> Since) -> bool {
    let Some((id, weak)) = identity(root) else {
        return false;
    };
    if id != disk.id && (weak || !disk.weak) {
        return false;
    }
    if !disk.weak {
        return true;
    }
    // Names and sizes: the times of FAT change with the time zone.
    let is_there = |path: &Path, size: u64| {
        fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == size)
    };
    let since = since();
    let (mut there, mut asked) = (0, 0);
    for file in &disk.files {
        let path = file
            .path
            .split('/')
            .fold(root.to_path_buf(), |p, c| p.join(c));
        let to = since.went_to(&path);
        // What a job took away, or wrote over, says nothing of its disk.
        let gone = |p: &Path| since.has(p) || !p.starts_with(root);
        if since.has(&path) || to.as_deref().is_some_and(gone) {
            continue;
        }
        asked += 1;
        let found =
            is_there(&path, file.size) || to.as_deref().is_some_and(|to| is_there(to, file.size));
        there += usize::from(found);
    }
    // Of a few files, those that the user changed since are many: what the
    // job left on this disk says it is the one. On another disk it does not.
    there * 100 >= asked * SAME_DISK_PERCENT
        || since
            .left
            .iter()
            .any(|dir| identity(dir).is_some_and(|(there, _)| there == id))
}

/// Some files of `root`, from all over it.
fn sample(root: &Path) -> Vec<SeenFile> {
    let files = files_around(root);
    let step = files.len().div_ceil(SAMPLE).max(1);
    let seen = |path: &PathBuf| {
        let meta = fs::symlink_metadata(path).ok()?;
        let rel = path.strip_prefix(root).ok()?;
        let names: Vec<_> = rel.iter().map(|c| c.to_string_lossy()).collect();
        Some(SeenFile {
            path: names.join("/"),
            size: meta.len(),
            mtime_ns: meta.modified().map_or(0, mtime_ns),
        })
    };
    files.iter().step_by(step).filter_map(seen).collect()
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
