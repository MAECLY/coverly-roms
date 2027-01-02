//! The journal of games brought from a card to the library (devices spec
//! V36). Its copies say where they came from by their path in the card: the
//! folder where the card was says nothing of the one that is there now, and
//! whoever reads the journal says which folder it is.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use super::undo_log::{note_undoing, undoing_path};
use super::undo_organize::remove_empty_dir;
use super::{
    header_kind_group, journals, map_io, moved_root, parse, undo_refusal, valid_job_id, Disks,
    Fingerprint, JobKind, Line, LocationTag, Op, WriteError, Writer,
};
use crate::devices::journal::DeviceTag;
use crate::organize::ImportTag;

/// How far a file of the job got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Came {
    /// It was about to come: it may have its name and not be told.
    Begun,
    /// It came whole.
    Done(Fingerprint),
    /// The job took it back, or was about to.
    Back,
}

/// A file that the job brought, or began to.
#[derive(Clone, Debug)]
pub(crate) struct CameFile {
    pub item: usize,
    /// On the card, from its folder.
    pub from: String,
    /// Absolute.
    pub target: PathBuf,
    pub came: Came,
    /// What it was when it came, also after it went back.
    pub fp: Option<Fingerprint>,
}

/// What the journal of an import from a card says.
#[derive(Debug)]
pub(crate) struct BringLines {
    /// The location of the library, where it was.
    pub root: PathBuf,
    pub tag: DeviceTag,
    pub group: Option<String>,
    pub location: Option<LocationTag>,
    pub import: Option<ImportTag>,
    /// Each one once, in the order they began.
    pub files: Vec<CameFile>,
    /// The folders it made, the outer ones first.
    pub dirs: Vec<PathBuf>,
    pub complete: bool,
}

impl BringLines {
    /// The location is at `root` now.
    pub(crate) fn move_to(&mut self, root: &Path) {
        let was = std::mem::replace(&mut self.root, root.to_path_buf());
        let targets = self.files.iter_mut().map(|f| &mut f.target);
        for path in targets.chain(&mut self.dirs) {
            *path = moved_root(path, &was, root);
        }
    }
}

/// Whether an undo got to its end, and what stayed is whole.
pub(super) fn is_settled(entries: &[Line]) -> bool {
    let settled = |l: &Line| {
        matches!(
            l,
            Line::Entry {
                op: Op::BringSettled,
                ..
            }
        )
    };
    entries.iter().any(settled)
}

/// The lines of `job`, an import from a card that is not undone.
pub(crate) fn bring_lines(data_dir: &Path, job: &str) -> Result<BringLines, WriteError> {
    if !valid_job_id(job) {
        return Err(WriteError::NothingToUndo);
    }
    let path = data_dir.join("jobs").join(format!("{job}.jsonl"));
    let (header, entries, complete) = parse(&path).map_err(|e| match e {
        WriteError::Io(e) if e.kind() == ErrorKind::NotFound => WriteError::NothingToUndo,
        e => e,
    })?;
    let bad = |why: &str| WriteError::Journal(format!("{}: {why}", path.display()));
    let Line::Header {
        root,
        source_root: Some(_),
        kind: JobKind::Bring,
        device: Some(tag),
        group,
        location,
        import,
        ..
    } = header
    else {
        return Err(bad("it is not an import from a device"));
    };
    if let Some(why) = undo_refusal(&entries) {
        return Err(bad(why));
    }
    let mut files: Vec<CameFile> = Vec::new();
    let mut at: HashMap<PathBuf, usize> = HashMap::new();
    let mut dirs = Vec::new();
    for line in entries {
        let Line::Entry {
            target,
            op,
            fp,
            item,
            ..
        } = line
        else {
            continue;
        };
        match op {
            Op::DirCreated => {
                if !dirs.contains(&target) {
                    dirs.push(target);
                }
            }
            Op::Copied { from } => {
                let item = item.ok_or_else(|| bad("a copy is of no game"))?;
                let from = inside_card(&from).ok_or_else(|| bad("a file is not of the card"))?;
                let came = fp.map_or(Came::Begun, Came::Done);
                match at.get(&target) {
                    Some(&n) => {
                        let file = &mut files[n];
                        (file.item, file.from, file.came) = (item, from, came);
                        file.fp = fp;
                    }
                    None => {
                        at.insert(target.clone(), files.len());
                        files.push(CameFile {
                            item,
                            from,
                            target,
                            came,
                            fp,
                        });
                    }
                }
            }
            Op::RolledBack { .. } => {
                if let Some(&n) = at.get(&target) {
                    files[n].came = Came::Back;
                }
            }
            Op::BringSettled => {}
            _ => return Err(bad("a line is not of an import from a device")),
        }
    }
    Ok(BringLines {
        root,
        tag: *tag,
        group,
        location,
        import,
        files,
        dirs,
        complete,
    })
}

/// `from` as the plan writes it; `None` when it is not below the card.
fn inside_card(from: &Path) -> Option<String> {
    let mut out = String::new();
    for piece in from.components() {
        let Component::Normal(name) = piece else {
            return None;
        };
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(name.to_str()?);
    }
    (!out.is_empty()).then_some(out)
}

/// The imports from a card that are not undone, newest first.
pub(crate) fn bring_jobs(data_dir: &Path) -> Result<Vec<String>, WriteError> {
    let all = journals(data_dir)?.into_iter().filter(|j| !j.undone);
    Ok(all
        .filter(|j| header_kind_group(&j.path).0 == JobKind::Bring)
        .map(|j| j.job)
        .collect())
}

/// The kind of job `job`, undone or not; `None` when it cannot be told.
pub(crate) fn job_kind(data_dir: &Path, job: &str) -> Option<JobKind> {
    let all = journals(data_dir).ok()?;
    let journal = all.iter().find(|j| j.job == job)?;
    match parse(&journal.path).ok()?.0 {
        Line::Header { kind, .. } => Some(kind),
        _ => None,
    }
}

/// Whether an undo of `job` began and did not end.
pub(crate) fn is_undoing(data_dir: &Path, job: &str) -> bool {
    valid_job_id(job) && undoing_path(data_dir, job).exists()
}

/// Notes that the undo of `job` begins, before anything is deleted.
pub(crate) fn begin_undoing(data_dir: &Path, job: &str) -> Result<(), WriteError> {
    note_undoing(data_dir, job);
    match is_undoing(data_dir, job) {
        true => Ok(()),
        false => Err(WriteError::DiskFull),
    }
}

pub(crate) fn end_undoing(data_dir: &Path, job: &str) {
    let _ = fs::remove_file(undoing_path(data_dir, job));
}

impl Writer {
    /// `op` as the journal has it: what comes from a card, by its path in it.
    pub(super) fn as_journaled(&self, op: Op) -> Op {
        let Op::Copied { from } = &op else { return op };
        if self.kind != JobKind::Bring {
            return op;
        }
        let rel = from.strip_prefix(&self.source_root).ok();
        match rel.map(Path::to_path_buf) {
            Some(from) => Op::Copied { from },
            None => op,
        }
    }

    /// `target` as the journal has it.
    pub(super) fn as_named(&self, target: PathBuf) -> PathBuf {
        match &self.named_root {
            Some(was) => moved_root(&target, &self.root, was),
            None => target,
        }
    }

    /// Goes on with `job`, an import, with its location at `root` and its
    /// card at `card` now: whoever calls knows that they are those. `None`:
    /// the card is not there, and nothing is copied.
    pub(crate) fn resume_bring(
        root: &Path,
        card: Option<&Path>,
        data_dir: &Path,
        job: &str,
    ) -> Result<Writer, WriteError> {
        let mut writer = Writer::resume_at(root, data_dir, job, true)?;
        if writer.kind != JobKind::Bring {
            return Err(WriteError::Journal(format!("{job} is not an import")));
        }
        writer.source_root = card.unwrap_or(root).to_path_buf();
        writer.disks = Disks::of([Some(root), card].into_iter().flatten());
        writer.prior_copies.clear();
        if let Some(was) = &writer.named_root {
            let dirs = writer.prior_dirs.iter();
            writer.prior_dirs = dirs.map(|d| moved_root(d, was, root)).collect();
        }
        Ok(writer)
    }

    /// The file at `target` is the copy of `from` that the job was making
    /// when it stopped: whoever calls has read both.
    pub(crate) fn it_came(
        &mut self,
        target: &Path,
        from: &Path,
        fp: Fingerprint,
        item: usize,
    ) -> Result<(), WriteError> {
        let from = from.to_path_buf();
        let op = Op::Copied { from };
        self.append_entry(target.to_path_buf(), op, None, Some(fp), Some(item))
    }

    /// What the copy that this run made at `target` was then.
    pub(crate) fn made(&self, target: &Path) -> Option<Fingerprint> {
        self.copied.get(target).copied()
    }

    /// The copy at `target` is about to be deleted.
    pub(crate) fn goes_back(&mut self, target: &Path, item: usize) -> Result<(), WriteError> {
        let temp = String::new();
        let op = Op::RolledBack { temp };
        self.append_entry(target.to_path_buf(), op, None, None, Some(item))
    }

    /// The undo got to its end, and what it kept is whole.
    pub(crate) fn note_settled(&mut self) -> Result<(), WriteError> {
        let journal = self.journal_path.clone();
        self.append_entry(journal, Op::BringSettled, None, None, None)
    }

    /// Deletes those of `dirs`, which the job made, that hold nothing of
    /// anybody.
    pub(crate) fn drop_empty_dirs(&self, dirs: &[PathBuf]) {
        if self.still_there().is_err() {
            return;
        }
        let mut dirs: Vec<&PathBuf> = dirs.iter().collect::<HashSet<_>>().into_iter().collect();
        dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        for dir in dirs {
            if self.ensure_within_any(dir).is_ok() {
                remove_empty_dir(&self.job, dir);
            }
        }
    }
}

/// The plan saved with `job`, as it was written.
pub(crate) fn saved_plan(data_dir: &Path, job: &str) -> Result<Vec<u8>, WriteError> {
    if !valid_job_id(job) {
        return Err(WriteError::NothingToUndo);
    }
    let path = super::plan_path(&data_dir.join("jobs"), job);
    fs::read(&path).map_err(|e| map_io(e, &path))
}
