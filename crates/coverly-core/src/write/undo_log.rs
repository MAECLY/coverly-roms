//! What an undo did with each file of a library import or move, kept
//! beside the journal as `jobs/<job>.returned.jsonl` (storage spec S17):
//! the library's rows follow a game back only when this says that its
//! main file went back. Sizes and times cannot tell: another dump of the
//! same size may have the old place.
//!
//! A line is written before a rename back and after a copy back, so an
//! undo that dies halfway leaves enough to say, for every file, whether
//! it went. The journal itself is never changed: an older build still
//! reads it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::transfer::mtime_ns;
use super::{file_matches_fp, map_io, Fingerprint, Line, Op, WriteError};
use crate::time::now_unix;

/// A file as the folder entry it is: a rename keeps all three.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    /// Device and inode, where the system has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    size: u64,
    mtime_ns: i64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Stamp> {
        let meta = fs::symlink_metadata(path).ok()?;
        #[cfg(unix)]
        let id = {
            use std::os::unix::fs::MetadataExt;
            Some(format!("{}:{}", meta.dev(), meta.ino()))
        };
        #[cfg(not(unix))]
        let id = None;
        Some(Stamp {
            id,
            size: if meta.is_dir() { 0 } else { meta.len() },
            mtime_ns: meta.modified().map_or(0, mtime_ns),
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum Note {
    /// An undo begins, over a journal of `entries` lines: what a resume
    /// writes after them says more than what follows here.
    Run { entries: usize },
    /// `target` is about to be renamed back to `from`.
    Moving {
        from: PathBuf,
        target: PathBuf,
        stamp: Stamp,
        at: i64,
    },
    /// `from` is back. `same`: the file was at both places and the bytes
    /// are equal, so the one at `from` stayed.
    Returned {
        from: PathBuf,
        at: i64,
        #[serde(default)]
        same: bool,
    },
    /// The file of `from` stays where the job left it: its place is taken.
    Kept { from: PathBuf },
    /// Nothing is known of `from` after all.
    Left { from: PathBuf },
    /// The undo ended: every rename it announced happened.
    Done,
    /// The library looked at what is above.
    Seen,
}

/// Where an undo left a file, or a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Back {
    /// Back at its old place since `at` (Unix seconds).
    Returned { at: i64, same: bool },
    /// Where the job had put it.
    Kept,
}

/// `<job>.returned.jsonl` beside the journals: its name is not a job's.
pub(super) fn log_path(data_dir: &Path, job: &str) -> PathBuf {
    data_dir.join("jobs").join(format!("{job}.returned.jsonl"))
}

/// The notes of `path`; a torn or strange line is no note.
fn read(path: &Path) -> Vec<Note> {
    fs::read(path)
        .unwrap_or_default()
        .split(|&b| b == b'\n')
        .filter_map(|l| serde_json::from_slice(l).ok())
        .collect()
}

/// A rename that was announced happened: the file that was at `target` is
/// the one at `from`.
fn went(from: &Path, target: &Path, stamp: &Stamp) -> bool {
    fs::symlink_metadata(target).is_err_and(|e| e.kind() == ErrorKind::NotFound)
        && Stamp::of(from).as_ref() == Some(stamp)
}

/// The log of one undo while it runs.
pub(super) struct UndoLog {
    path: PathBuf,
    file: File,
    kept: HashSet<PathBuf>,
}

impl UndoLog {
    /// Opens the log of `job`. What an undo that died left open is settled
    /// first, while the files are still as it left them.
    pub fn begin(data_dir: &Path, job: &str, entries: usize) -> Result<UndoLog, WriteError> {
        let path = log_path(data_dir, job);
        let earlier = read(&path);
        let torn = fs::read(&path).is_ok_and(|b| b.last().is_some_and(|&b| b != b'\n'));
        let file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&path)
            .map_err(|e| map_io(e, &path))?;
        let mut log = UndoLog {
            path,
            file,
            kept: HashSet::new(),
        };
        if torn {
            log.file
                .write_all(b"\n")
                .map_err(|e| map_io(e, &log.path))?;
        }
        for (from, open) in open_renames(&earlier) {
            let note = if went(&from, &open.target, &open.stamp) {
                Note::Returned {
                    from,
                    at: open.at,
                    same: false,
                }
            } else {
                Note::Left { from }
            };
            log.write(&note)?;
        }
        log.write(&Note::Run { entries })?;
        Ok(log)
    }

    fn write(&mut self, note: &Note) -> Result<(), WriteError> {
        let mut text =
            serde_json::to_string(note).map_err(|e| WriteError::Journal(e.to_string()))?;
        text.push('\n');
        self.file
            .write_all(text.as_bytes())
            .and_then(|()| self.file.sync_all())
            .map_err(|e| map_io(e, &self.path))
    }

    pub fn moving(&mut self, target: &Path, from: &Path) -> Result<(), WriteError> {
        let Some(stamp) = Stamp::of(target) else {
            return Ok(());
        };
        self.write(&Note::Moving {
            from: from.to_path_buf(),
            target: target.to_path_buf(),
            stamp,
            at: now_unix(),
        })
    }

    pub fn returned(&mut self, from: &Path, same: bool) -> Result<(), WriteError> {
        self.write(&Note::Returned {
            from: from.to_path_buf(),
            at: now_unix(),
            same,
        })
    }

    pub fn kept(&mut self, from: &Path) -> Result<(), WriteError> {
        if !self.kept.insert(from.to_path_buf()) {
            return Ok(());
        }
        self.write(&Note::Kept {
            from: from.to_path_buf(),
        })
    }

    pub fn done(&mut self) -> Result<(), WriteError> {
        self.write(&Note::Done)
    }
}

/// A rename announced with nothing after it that says how it ended.
struct Open {
    target: PathBuf,
    stamp: Stamp,
    at: i64,
}

fn open_renames(notes: &[Note]) -> Vec<(PathBuf, Open)> {
    let mut open: Vec<(PathBuf, Open)> = Vec::new();
    for note in notes {
        match note {
            Note::Moving {
                from,
                target,
                stamp,
                at,
            } => {
                open.retain(|(f, _)| f != from);
                open.push((
                    from.clone(),
                    Open {
                        target: target.clone(),
                        stamp: stamp.clone(),
                        at: *at,
                    },
                ));
            }
            Note::Returned { from, .. } | Note::Kept { from } | Note::Left { from } => {
                open.retain(|(f, _)| f != from);
            }
            Note::Done => open.clear(),
            Note::Run { .. } | Note::Seen => {}
        }
    }
    open
}

/// What the undos of `job` did with each file, by its old place. A file
/// the job moved again since (a resume after an undo that stopped) is left
/// out. `entries` is the journal's.
pub(super) fn outcomes(data_dir: &Path, job: &str, entries: &[Line]) -> HashMap<PathBuf, Back> {
    let notes = read(&log_path(data_dir, job));
    if notes.is_empty() {
        return HashMap::new();
    }
    // The last journal line that moves each file.
    let mut last_move: HashMap<&Path, usize> = HashMap::new();
    for (n, line) in entries.iter().enumerate() {
        if let Line::Entry {
            op: Op::Moved { from, .. } | Op::DirMoved { from },
            ..
        } = line
        {
            last_move.insert(from, n);
        }
    }
    let mut out: HashMap<PathBuf, (Back, usize)> = HashMap::new();
    let mut announced: HashMap<PathBuf, i64> = HashMap::new();
    let mut run = 0;
    for note in &notes {
        let (from, back) = match note {
            Note::Run { entries } => {
                run = *entries;
                continue;
            }
            Note::Moving { from, at, .. } => {
                announced.insert(from.clone(), *at);
                out.remove(from);
                continue;
            }
            Note::Seen => continue,
            Note::Done => {
                for (from, at) in announced.drain() {
                    out.insert(from, (Back::Returned { at, same: false }, run));
                }
                continue;
            }
            Note::Returned { from, at, same } => (
                from,
                Some(Back::Returned {
                    at: *at,
                    same: *same,
                }),
            ),
            Note::Kept { from } => (from, Some(Back::Kept)),
            Note::Left { from } => (from, None),
        };
        announced.remove(from);
        match back {
            Some(back) => out.insert(from.clone(), (back, run)),
            None => out.remove(from),
        };
    }
    // An undo that died at a rename: the file itself says if it went.
    for (from, open) in open_renames(&notes) {
        if went(&from, &open.target, &open.stamp) {
            let back = Back::Returned {
                at: open.at,
                same: false,
            };
            out.insert(from, (back, run));
        }
    }
    out.into_iter()
        .filter(|(from, (_, run))| last_move.get(from.as_path()).is_none_or(|n| n < run))
        .map(|(from, (back, _))| (from, back))
        .collect()
}

/// The jobs an undo began with and did not end: some of their files may be
/// back. Not the ones the library has looked at since.
pub(crate) fn half_undone_jobs(data_dir: &Path) -> Vec<String> {
    let jobs = data_dir.join("jobs");
    let mut out: Vec<String> = fs::read_dir(&jobs)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            Some(name.to_str()?.strip_suffix(".returned.jsonl")?.to_string())
        })
        .filter(|job| jobs.join(format!("{job}.jsonl")).is_file())
        .filter(|job| {
            !matches!(
                read(&log_path(data_dir, job)).last(),
                None | Some(Note::Seen)
            )
        })
        .collect();
    out.sort();
    out
}

/// The library knows that the undo of `job` stopped halfway. When this is
/// not written it only looks once more.
pub(crate) fn half_undone_seen(data_dir: &Path, job: &str) {
    let _ = OpenOptions::new()
        .append(true)
        .open(log_path(data_dir, job))
        .and_then(|mut f| f.write_all(b"\n{\"type\":\"seen\"}\n"));
}

/// A file a job moved, by its last line in the journal.
struct MovedFile {
    target: PathBuf,
    fp: Option<Fingerprint>,
}

/// What a journal, undone or not, and the undos of it say about the files
/// of a move.
#[derive(Default)]
pub(crate) struct MoveTrace {
    /// Items whose every line is finished.
    pub finished: HashSet<usize>,
    /// By their old place, relative to the source root, with `/`: a game's
    /// files are found without going through all the others.
    files: BTreeMap<String, Vec<MovedFile>>,
    back: HashMap<String, Back>,
}

impl MoveTrace {
    pub(super) fn new(
        source_root: &Path,
        records: Vec<super::TransferRecord>,
        back: HashMap<PathBuf, Back>,
    ) -> MoveTrace {
        let rel = |p: &Path| -> Option<String> {
            let below = p.strip_prefix(source_root).ok()?;
            Some(
                below
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/"),
            )
        };
        let mut last: HashMap<(Option<usize>, PathBuf), (PathBuf, Option<Fingerprint>)> =
            HashMap::new();
        for r in records {
            last.insert((r.item, r.target), (r.from, r.fp));
        }
        let half: HashSet<usize> = last
            .iter()
            .filter(|(_, (_, fp))| fp.is_none())
            .filter_map(|((item, _), _)| *item)
            .collect();
        let finished = last
            .keys()
            .filter_map(|(item, _)| *item)
            .filter(|item| !half.contains(item))
            .collect();
        let mut files: BTreeMap<String, Vec<MovedFile>> = BTreeMap::new();
        for ((_, target), (from, fp)) in last {
            if let Some(from) = rel(&from) {
                files
                    .entry(from)
                    .or_default()
                    .push(MovedFile { target, fp });
            }
        }
        MoveTrace {
            finished,
            files,
            back: back
                .into_iter()
                .filter_map(|(from, b)| Some((rel(&from)?, b)))
                .collect(),
        }
    }

    /// Where the undo left the file at `rel`, or the folder that went with
    /// everything in it.
    pub fn file(&self, rel: &str) -> Option<Back> {
        std::iter::once(rel)
            .chain(rel.rmatch_indices('/').map(|(at, _)| &rel[..at]))
            .find_map(|r| self.back.get(r).copied())
    }

    /// The file at the new place of `rel` is the one the job put there. A
    /// rename is journaled before it happens, so its line alone does not
    /// say so. True for what went inside a folder.
    pub fn arrived(&self, rel: &str) -> bool {
        self.files.get(rel).is_none_or(|files| {
            files.iter().any(|f| {
                f.target.is_dir() || f.fp.is_some_and(|fp| file_matches_fp(&f.target, &fp))
            })
        })
    }

    /// Where the undo left the game at `rel`: its main file, or, for a
    /// folder whose files went one by one, most of them.
    pub fn game(&self, rel: &str) -> Option<Back> {
        if let Some(back) = self.file(rel) {
            return Some(back);
        }
        let below = format!("{rel}/");
        let files = self
            .files
            .range(below.clone()..)
            .take_while(|(from, _)| from.starts_with(&below))
            .flat_map(|(from, files)| files.iter().map(move |f| (from, f)));
        let (mut back, mut since, mut same, mut stay, mut kept) = (0, i64::MAX, true, 0, false);
        for (from, f) in files {
            match self.back.get(from) {
                Some(Back::Returned { at, same: s }) => {
                    back += 1;
                    since = since.min(*at);
                    same &= s;
                }
                other => {
                    kept |= other.is_some();
                    let there = f.fp.is_some() && fs::symlink_metadata(&f.target).is_ok();
                    stay += usize::from(there);
                }
            }
        }
        if back > 0 && back >= stay {
            Some(Back::Returned { at: since, same })
        } else {
            kept.then_some(Back::Kept)
        }
    }
}
