//! What the fill journals say about the files they wrote, also after they
//! are pruned.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use super::{journals, parse, JobKind, Journal, Line, Op, WriteError};

/// What the pruned journals said, in the data folder.
const LEDGER: &str = "filled.json";

/// A file a fill wrote, as its journal says or said before it was pruned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilledFile {
    /// When the job began and when it wrote its last line, Unix seconds.
    pub from: i64,
    pub until: i64,
    /// Of the bytes written, lower-case hex.
    pub sha1: String,
}

/// A file of the ledger, and the job that wrote it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Told {
    job: String,
    #[serde(flatten)]
    file: FilledFile,
}

fn ledger(data_dir: &Path) -> BTreeMap<PathBuf, Told> {
    fs::read(data_dir.join(LEDGER))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Every file fill jobs wrote and left there, by its path: the newest job
/// of a path counts, and one that removed it takes it out. Images written
/// before Coverly kept their origin are only known here.
pub fn filled_files(data_dir: &Path) -> Result<HashMap<PathBuf, FilledFile>, WriteError> {
    let mut out: HashMap<PathBuf, (String, Option<FilledFile>)> = HashMap::new();
    for journal in journals(data_dir)? {
        for (path, file) in files_of(&journal) {
            out.entry(path)
                .or_insert_with(|| (journal.job.clone(), file));
        }
    }
    for (path, told) in ledger(data_dir) {
        // Jobs are not pruned in order: a removal is kept for longer.
        if out.get(&path).is_none_or(|(job, _)| *job < told.job) {
            out.insert(path, (told.job, Some(told.file)));
        }
    }
    Ok(out
        .into_iter()
        .filter_map(|(p, (_, f))| Some((p, f?)))
        .collect())
}

/// Writes down what `pruned` (newest first) say, before they are deleted.
pub(super) fn remember(data_dir: &Path, pruned: &[&Journal]) -> Result<(), WriteError> {
    let mut all = ledger(data_dir);
    let mut changed = false;
    for journal in pruned.iter().rev() {
        for (path, file) in files_of(journal) {
            if all.get(&path).is_some_and(|t| t.job > journal.job) {
                continue;
            }
            changed = true;
            match file {
                Some(file) => {
                    let job = journal.job.clone();
                    all.insert(path, Told { job, file });
                }
                None => {
                    all.remove(&path);
                }
            }
        }
    }
    if !changed {
        return Ok(());
    }
    let bytes = serde_json::to_vec(&all).map_err(|e| WriteError::Journal(e.to_string()))?;
    super::atomic_write(&data_dir.join(LEDGER), &bytes, ".filled.tmp")
}

/// What `journal` did last to each path, when it is a fill that was not
/// undone: the file it wrote, or `None` for one it removed.
fn files_of(journal: &Journal) -> HashMap<PathBuf, Option<FilledFile>> {
    let mut out = HashMap::new();
    // Organise jobs can be long: only the header of those is read.
    if journal.undone || !matches!(header_kind(&journal.path), Some(JobKind::Fill)) {
        return out;
    }
    let Ok((Line::Header { created_at, .. }, entries, _)) = parse(&journal.path) else {
        return out;
    };
    let Some(from) = crate::time::unix_of_rfc3339(&created_at) else {
        return out;
    };
    let until = fs::metadata(&journal.path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(from);
    // Newest line first.
    for line in entries.into_iter().rev() {
        let Line::Entry {
            target, op, sha1, ..
        } = line
        else {
            continue;
        };
        let file = match (op, sha1) {
            (Op::Created | Op::Replaced { .. }, Some(sha1)) => Some(FilledFile {
                from,
                until,
                sha1: sha1.to_ascii_lowercase(),
            }),
            (Op::Removed { .. }, _) => None,
            _ => continue,
        };
        out.entry(target).or_insert(file);
    }
    out
}

/// Whether the journal at `path` only took files away («Quitar»). It is
/// read up to the first line that says otherwise.
pub(super) fn only_removes(path: &Path) -> bool {
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut removes = false;
    for line in std::io::BufRead::lines(std::io::BufReader::new(file)) {
        match line.ok().and_then(|l| serde_json::from_str(&l).ok()) {
            Some(Line::Header { .. } | Line::Done) => {}
            Some(Line::Entry {
                op: Op::Removed { .. },
                ..
            }) => removes = true,
            _ => return false,
        }
    }
    removes
}

/// The kind of the job whose journal is at `path`, from its first line.
fn header_kind(path: &Path) -> Option<JobKind> {
    let mut first = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(fs::File::open(path).ok()?),
        &mut first,
    )
    .ok()?;
    match serde_json::from_str(&first).ok()? {
        Line::Header { kind, .. } => Some(kind),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write::{undo_job, Writer};

    #[test]
    fn the_newest_job_of_a_path_counts_and_an_undone_one_does_not() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().canonicalize().unwrap().join("roms");
        let data = tmp.path().join("data");
        fs::create_dir_all(&root).unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let mut w = Writer::begin(&root, &data).unwrap();
            w.write(
                &root.join(name),
                bytes,
                crate::write::OverwritePolicy::Backup,
            )
            .unwrap();
            w.finish().unwrap()
        };
        write("a.png", b"one");
        write("a.png", b"two");
        write("b.png", b"b");
        write("c.png", b"c");
        let mut w = Writer::begin(&root, &data).unwrap();
        w.remove(&root.join("b.png")).unwrap();
        w.finish().unwrap();
        let last = write("d.png", b"d");
        undo_job(&data, &last).unwrap();
        let files = filled_files(&data).unwrap();
        let mut names: Vec<_> = files
            .keys()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect();
        names.sort_unstable();
        assert_eq!(names, ["a.png", "c.png"]);
        let a = &files[&root.join("a.png")];
        assert_eq!(a.sha1, crate::write::sha1_hex(b"two").to_ascii_lowercase());
        assert!(a.from <= a.until && a.from > 1_700_000_000);
        // A pruned journal leaves what it said, and nothing it did not.
        crate::write::prune_jobs(&data, 1).unwrap();
        assert_eq!(crate::write::list_jobs(&data).unwrap().len(), 2);
        assert_eq!(filled_files(&data).unwrap(), files);
        write("a.png", b"three");
        write("e.png", b"e");
        crate::write::prune_jobs(&data, 1).unwrap();
        let files = filled_files(&data).unwrap();
        assert_eq!(files.len(), 3);
        let three = crate::write::sha1_hex(b"three").to_ascii_lowercase();
        assert_eq!(files[&root.join("a.png")].sha1, three);
    }
}
