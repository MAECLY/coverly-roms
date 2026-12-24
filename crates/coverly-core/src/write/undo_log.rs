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
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::transfer::{dir_matches_fp, mtime_ns, same_entry};
use super::{
    absolute_from, file_matches_fp, file_number, map_io, transfers, Fingerprint, Line, Op,
    WriteError,
};
use crate::time::{now_unix, rfc3339_utc};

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
        // Both ends of a rename are on one volume: its number is enough.
        #[cfg(not(unix))]
        let id = file_number(path).map(|n| format!("0:{n}"));
        Some(Stamp {
            id,
            size: if meta.is_dir() { 0 } else { meta.len() },
            mtime_ns: meta.modified().map_or(0, mtime_ns),
        })
    }

    /// The inode alone: a disk gets another device each time it comes.
    fn ino(&self) -> Option<u64> {
        self.id.as_ref()?.rsplit(':').next()?.parse().ok()
    }
}

/// Back at its place, to be looked at ([`MoveTrace::look`]).
fn returned(at: i64, same: bool, ino: Option<u64>) -> Back {
    Back::Returned {
        at,
        same,
        ino,
        there: There::File,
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
        /// The number the file system gives it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ino: Option<u64>,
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
    Returned {
        at: i64,
        same: bool,
        /// The number it had there.
        ino: Option<u64>,
        there: There,
    },
    /// Where the job had put it.
    Kept,
}

/// What is now at the place a file came back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum There {
    /// That file.
    File,
    /// The folder it is in, whose contents may have changed since.
    Folder,
    /// Nothing, or something else.
    No,
}

/// `<job>.returned.jsonl` beside the journals: its name is not a job's.
pub(super) fn log_path(data_dir: &Path, job: &str) -> PathBuf {
    data_dir.join("jobs").join(format!("{job}.returned.jsonl"))
}

/// `<job>.undoing`: when the first undo of a job of no import began. Those of
/// an import have the log above.
pub(super) fn undoing_path(data_dir: &Path, job: &str) -> PathBuf {
    data_dir.join("jobs").join(format!("{job}.undoing"))
}

/// Notes that an undo of `job` begins, unless an earlier one did. It is only
/// a help for the next one to know the disk: the undo goes on without it.
pub(super) fn note_undoing(data_dir: &Path, job: &str) {
    let path = undoing_path(data_dir, job);
    if !path.exists() {
        let now = rfc3339_utc(std::time::SystemTime::now());
        let _ = fs::write(path, now);
    }
}

/// When the first undo of `job` began, as [`note_undoing`] wrote it.
pub(super) fn undoing_since(data_dir: &Path, job: &str) -> Option<String> {
    let text = fs::read_to_string(undoing_path(data_dir, job)).ok()?;
    // One cut short says nothing.
    (text.len() == 20 && text.ends_with('Z')).then_some(text)
}

/// An undo of `job` began.
pub(super) fn began(data_dir: &Path, job: &str) -> bool {
    log_path(data_dir, job).exists()
}

/// The notes of `path`; a torn or strange line is no note.
fn read(path: &Path) -> Vec<Note> {
    fs::read(path)
        .unwrap_or_default()
        .split(|&b| b == b'\n')
        .filter_map(|l| serde_json::from_slice(l).ok())
        .collect()
}

/// The file announced with `stamp` is at `from` and no longer at `target`,
/// where another file may be by now. The disk may have come back since, so
/// its device says nothing.
fn went(from: &Path, target: &Path, stamp: &Stamp) -> bool {
    let is_it = |at: &Path| {
        Stamp::of(at).is_some_and(|s| {
            (s.ino(), s.size, s.mtime_ns) == (stamp.ino(), stamp.size, stamp.mtime_ns)
        })
    };
    is_it(from) && !is_it(target)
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
                    ino: open.stamp.ino(),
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
            .map_err(|e| match map_io(e, &self.path) {
                // Not of the file being undone: the undo stops.
                WriteError::Io(e) => WriteError::Journal(e.to_string()),
                e => e,
            })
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
            ino: file_number(from),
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

    /// What was said of `from` last is not so.
    pub fn left(&mut self, from: &Path) -> Result<(), WriteError> {
        self.write(&Note::Left {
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
    let mut announced: HashMap<PathBuf, (i64, Option<u64>)> = HashMap::new();
    let mut run = 0;
    for note in &notes {
        let (from, back) = match note {
            Note::Run { entries } => {
                run = *entries;
                continue;
            }
            Note::Moving {
                from, at, stamp, ..
            } => {
                announced.insert(from.clone(), (*at, stamp.ino()));
                out.remove(from);
                continue;
            }
            Note::Seen => continue,
            Note::Done => {
                for (from, (at, ino)) in announced.drain() {
                    out.insert(from, (returned(at, false, ino), run));
                }
                continue;
            }
            Note::Returned {
                from,
                at,
                same,
                ino,
            } => (from, Some(returned(*at, *same, *ino))),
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
            out.insert(from, (returned(open.at, false, open.stamp.ino()), run));
        }
    }
    out.into_iter()
        .filter(|(from, (_, run))| last_move.get(from.as_path()).is_none_or(|n| n < run))
        .map(|(from, (back, _))| (from, back))
        .collect()
}

/// An undo brought back what is at `path`, or a file of that folder.
pub(super) fn brought_back(data_dir: &Path, path: &Path) -> bool {
    let of_path = |from: &Path| from.starts_with(path);
    fs::read_dir(data_dir.join("jobs"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".returned.jsonl"))
        .flat_map(|e| read(&e.path()))
        .any(|note| match note {
            Note::Returned { from, ino, .. } => {
                of_path(&from) && ino.is_some() && file_number(&from) == ino
            }
            Note::Moving { from, stamp, .. } => {
                of_path(&from) && stamp.ino().is_some() && file_number(&from) == stamp.ino()
            }
            _ => false,
        })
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

/// Why a line of a journal that says a file or folder moved is passed over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unmade {
    /// The rename could not cross to another disk: the copy lines that
    /// follow say what happened.
    Copied,
    /// It failed, and the journal says so.
    Failed,
    /// The source is still at its place with the number it had: a rename
    /// journaled and never made.
    InPlace,
    /// The source could not be deleted after its copy, or is there again:
    /// the line of the copy undoes both.
    SourceStayed,
}

/// The lines of a journal, by position, that say a move that did not
/// happen, or one that another line already undoes.
pub(super) fn unmade(source_root: &Path, entries: &[Line]) -> HashMap<usize, Unmade> {
    struct Last<'l> {
        line: usize,
        from: &'l Path,
        rename: bool,
        finished: bool,
    }
    let mut out = HashMap::new();
    // The last line that moves something from each place.
    let taken: HashMap<PathBuf, usize> = entries
        .iter()
        .enumerate()
        .filter_map(|(n, line)| match line {
            Line::Entry {
                op: Op::Moved { from, .. } | Op::DirMoved { from },
                ..
            } => Some((absolute_from(source_root, from.clone()), n)),
            _ => None,
        })
        .collect();
    // The last line that moves something to each target.
    let mut last: HashMap<&Path, Last> = HashMap::new();
    for (n, line) in entries.iter().enumerate() {
        let Line::Entry {
            target,
            op,
            fp,
            ino,
            ..
        } = line
        else {
            continue;
        };
        let before = last.get(target.as_path());
        match op {
            Op::Moved { from, .. } | Op::DirMoved { from } => {
                let rename = op.is_rename();
                if let Some(b) = before.filter(|b| !rename && b.rename && b.from == from) {
                    out.insert(b.line, Unmade::Copied);
                }
                let source = absolute_from(source_root, from.clone());
                // A name that only changes its case still leads to the file
                // on most disks: one that went on from there was made.
                let went_on = || taken.get(target.as_path()).is_some_and(|&later| later > n);
                if rename
                    && in_place(&source, op, fp, ino)
                    && !same_entry(&source, target)
                    && !went_on()
                {
                    out.insert(n, Unmade::InPlace);
                }
                let finished = fp.is_some();
                last.insert(
                    target,
                    Last {
                        line: n,
                        from,
                        rename,
                        finished,
                    },
                );
            }
            Op::DirCreated => {
                if let Some(b) = before.filter(|b| b.rename) {
                    out.insert(b.line, Unmade::Copied);
                }
            }
            Op::Copied { from } => {
                if before.is_some_and(|b| !b.rename && b.finished && b.from == from) {
                    out.insert(n, Unmade::SourceStayed);
                }
            }
            Op::RolledBack { temp } if temp.is_empty() => {
                if let Some(b) = last.remove(target.as_path()) {
                    out.insert(b.line, Unmade::Failed);
                }
            }
            _ => {}
        }
    }
    out
}

/// What a rename line says left is still at `from`: the same number, and
/// for a file the size and time it had.
fn in_place(from: &Path, op: &Op, fp: &Option<Fingerprint>, ino: &Option<u64>) -> bool {
    ino.is_some()
        && file_number(from) == *ino
        && match (op, fp) {
            (Op::DirMoved { .. }, _) => from.is_dir(),
            (_, Some(fp)) => file_matches_fp(from, fp),
            _ => false,
        }
}

/// A file a job moved, by its last line in the journal.
struct MovedFile {
    target: PathBuf,
    /// `None`: it did not get there, or nothing says that it did.
    fp: Option<Fingerprint>,
    /// The journal says that it failed.
    failed: bool,
    /// A rename whose source has no number: it may not have happened.
    unsure: bool,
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
        mut entries: Vec<Line>,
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
        let unmade = unmade(source_root, &entries);
        let (mut failed, mut unsure) = (HashSet::new(), HashSet::new());
        for (n, line) in entries.iter_mut().enumerate() {
            let Line::Entry {
                target,
                op,
                fp,
                ino,
                ..
            } = line
            else {
                continue;
            };
            match unmade.get(&n) {
                Some(Unmade::SourceStayed) => {}
                // The copy lines that follow say it all.
                Some(Unmade::Copied) => *op = Op::DirCreated,
                Some(why) => {
                    *fp = None;
                    if *why == Unmade::Failed {
                        failed.insert(target.clone());
                    }
                }
                None if op.is_rename() && ino.is_none() => {
                    unsure.insert(target.clone());
                }
                None if fp.is_some() => {
                    unsure.remove(target);
                }
                None => {}
            }
        }
        let mut last: HashMap<(Option<usize>, PathBuf), (PathBuf, Option<Fingerprint>)> =
            HashMap::new();
        for r in transfers(source_root, entries) {
            let at = last
                .entry((r.item, r.target))
                .or_insert_with(|| (r.from.clone(), None));
            // A second try that failed does not undo the first.
            if r.fp.is_some() || at.0 != r.from {
                *at = (r.from, r.fp);
            }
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
                files.entry(from).or_default().push(MovedFile {
                    failed: fp.is_none() && failed.contains(&target),
                    unsure: unsure.contains(&target),
                    target,
                    fp,
                });
            }
        }
        let mut trace = MoveTrace {
            finished,
            files,
            back: HashMap::new(),
        };
        for (from, b) in back {
            if let Some(rel) = rel(&from) {
                let b = trace.look(&rel, &from, b);
                trace.back.insert(rel, b);
            }
        }
        trace
    }

    /// `b` with what is at `from`, the old place, now: a file that came
    /// back may have been moved on, or replaced by another, since.
    fn look(&self, rel: &str, from: &Path, b: Back) -> Back {
        let Back::Returned { at, same, ino, .. } = b else {
            return b;
        };
        let now = file_number(from);
        let known = ino.is_some() && now.is_some();
        let fps = self
            .files
            .get(rel)
            .into_iter()
            .flatten()
            .filter_map(|f| f.fp);
        let there = if from.is_dir() {
            if known && ino == now {
                // Whatever changed inside, it is the folder.
                There::Folder
            } else if !known && fps.clone().any(|fp| dir_matches_fp(from, &fp)) {
                There::Folder
            } else {
                There::No
            }
        } else if (!known || ino == now)
            && fs::symlink_metadata(from).is_ok()
            && (fps.clone().next().is_none() || fps.clone().any(|fp| file_matches_fp(from, &fp)))
        {
            There::File
        } else {
            There::No
        };
        Back::Returned {
            at,
            same,
            ino,
            there,
        }
    }

    /// Where the undo left the file at `rel`, or the folder that went with
    /// everything in it.
    pub fn file(&self, rel: &str) -> Option<Back> {
        above(rel).find_map(|r| self.back.get(r).copied())
    }

    /// The last lines of what the file at `rel` moved with: itself, or a
    /// folder above it.
    fn moved(&self, rel: &str) -> Option<&Vec<MovedFile>> {
        above(rel).find_map(|r| self.files.get(r))
    }

    /// The lines of the files in the folder `rel`.
    fn below(&self, rel: &str) -> impl Iterator<Item = (&String, &MovedFile)> {
        let below = format!("{rel}/");
        self.files
            .range(below.clone()..)
            .take_while(move |(from, _)| from.starts_with(&below))
            .flat_map(|(from, files)| files.iter().map(move |f| (from, f)))
    }

    /// The bytes of the files copied from the folder `rel`.
    pub fn bytes_below(&self, rel: &str) -> u64 {
        self.below(rel)
            .filter_map(|(_, f)| f.fp)
            .map(|fp| fp.size)
            .sum()
    }

    /// The journal says that the file at `rel`, or a folder above it, got
    /// to its new place.
    pub fn has_copied(&self, rel: &str) -> bool {
        self.moved(rel)
            .is_some_and(|files| files.iter().any(|f| f.fp.is_some()))
    }

    /// Where the job put the file at `rel`, relative to `root`.
    pub fn target_in(&self, rel: &str, root: &Path) -> Option<String> {
        let file = self.files.get(rel)?.iter().find(|f| f.fp.is_some())?;
        let below = file.target.strip_prefix(root).ok()?;
        Some(
            below
                .iter()
                .map(|c| c.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/"),
        )
    }

    /// The file at the new place of `rel` is the one the job put there. A
    /// rename is journaled before it happens, so its line alone does not
    /// say so. A folder whose files went one by one is there when each of
    /// them got there; one the journal never named is not.
    pub fn arrived(&self, rel: &str) -> bool {
        match self.moved(rel) {
            Some(files) => files.iter().any(|f| {
                f.fp.is_some_and(|fp| f.target.is_dir() || file_matches_fp(&f.target, &fp))
            }),
            None => {
                let mut below = self.below(rel).peekable();
                below.peek().is_some() && below.all(|(_, f)| f.fp.is_some())
            }
        }
    }

    /// The file at the new place of `rel` holds the bytes the job copied:
    /// it is read whole, for when the old place has a file too and a size
    /// and a date do not say which of the two is the game.
    pub fn has_its_bytes(&self, rel: &str) -> bool {
        self.moved(rel).is_none_or(|files| {
            files.iter().any(|f| {
                f.fp.is_some_and(|fp| {
                    f.target.is_dir()
                        || fp
                            .crc32
                            .is_none_or(|crc| super::crc_of(&f.target).is_ok_and(|now| now == crc))
                })
            })
        })
    }

    /// `at`, the old place of the file at `rel`, still has the file that was
    /// copied: by size and date, and with `whole` by its bytes too.
    pub fn is_original(&self, rel: &str, at: &Path, whole: bool) -> bool {
        self.files.get(rel).into_iter().flatten().any(|f| {
            f.fp.is_some_and(|fp| {
                // A rename has no checksum, and leaves no original.
                fp.crc32.is_some_and(|crc| {
                    !at.is_dir()
                        && file_matches_fp(at, &fp)
                        && (!whole || super::crc_of(at).is_ok_and(|now| now == crc))
                })
            })
        })
    }

    /// The file at `at` has the bytes the job read from `rel`; read whole. True
    /// too when the journal has no checksum of it, as for a rename.
    pub fn may_be(&self, rel: &str, at: &Path) -> bool {
        let known = |f: &MovedFile| f.fp.and_then(|fp| Some((fp.size, fp.crc32?)));
        let mut sums = (self.files.get(rel).into_iter().flatten())
            .filter_map(known)
            .peekable();
        sums.peek().is_none()
            || sums.any(|(size, crc)| {
                at.metadata().is_ok_and(|m| m.len() == size)
                    && super::crc_of(at).is_ok_and(|now| now == crc)
            })
    }

    /// The journal has a line for the file at `rel`, or a folder above it.
    pub fn names(&self, rel: &str) -> bool {
        self.moved(rel).is_some()
    }

    /// The journal says that the file at `rel` did not move.
    pub fn failed(&self, rel: &str) -> bool {
        self.moved(rel)
            .is_some_and(|files| files.iter().all(|f| f.failed))
    }

    /// Whether the rename of the file at `rel` happened cannot be told.
    pub fn unsure(&self, rel: &str) -> bool {
        self.moved(rel)
            .is_some_and(|files| files.iter().any(|f| f.unsure))
    }

    /// Where the undo left the game at `rel`: its main file, or, for a
    /// folder whose files went one by one, most of them.
    pub fn game(&self, rel: &str) -> Option<Back> {
        if let Some(back) = self.file(rel) {
            return Some(back);
        }
        let files = self.below(rel);
        let (mut back, mut gone, mut since, mut same) = (0, 0, i64::MAX, true);
        let (mut stay, mut kept) = (0, false);
        for (from, f) in files {
            match self.back.get(from) {
                Some(Back::Returned {
                    at, same: s, there, ..
                }) => {
                    if *there == There::No {
                        gone += 1;
                    } else {
                        back += 1;
                    }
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
        if back + gone > 0 && back + gone >= stay {
            Some(Back::Returned {
                at: since,
                same,
                ino: None,
                there: if back > gone { There::File } else { There::No },
            })
        } else {
            kept.then_some(Back::Kept)
        }
    }
}

/// `rel` and every folder above it, `/`-separated.
fn above(rel: &str) -> impl Iterator<Item = &str> {
    std::iter::once(rel).chain(rel.rmatch_indices('/').map(|(at, _)| &rel[..at]))
}
