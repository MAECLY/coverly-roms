//! What the kept fill journals say about the files they wrote.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::{journals, parse, JobKind, Line, Op, WriteError};

/// A file a fill wrote, as its journal says while it is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilledFile {
    /// When the job began and when it wrote its last line, Unix seconds.
    pub from: i64,
    pub until: i64,
    /// Of the bytes written, lower-case hex.
    pub sha1: String,
}

/// Every file the kept fill jobs wrote and left there, by its path: the
/// newest job of a path counts, and one that removed it takes it out.
/// Images written before Coverly kept their origin are only known here.
pub fn filled_files(data_dir: &Path) -> Result<HashMap<PathBuf, FilledFile>, WriteError> {
    let mut out: HashMap<PathBuf, Option<FilledFile>> = HashMap::new();
    for journal in journals(data_dir)?.into_iter().filter(|j| !j.undone) {
        // Organise jobs can be long: only the header of those is read.
        if !matches!(header_kind(&journal.path), Some(JobKind::Fill)) {
            continue;
        }
        let Ok((Line::Header { created_at, .. }, entries, _)) = parse(&journal.path) else {
            continue;
        };
        let Some(from) = crate::time::unix_of_rfc3339(&created_at) else {
            continue;
        };
        let until = fs::metadata(&journal.path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_secs()).ok())
            .unwrap_or(from);
        // Newest line first: the last thing the job did to a path counts.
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
    }
    Ok(out.into_iter().filter_map(|(p, f)| Some((p, f?))).collect())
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
    }
}
