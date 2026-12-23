//! What a journal says that did not happen. A rename is journaled before it
//! is made: when it failed, or the job stopped in between, a file at its
//! target is not the job's, and undo leaves it alone.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::transfer::same_entry;
use super::{absolute_from, file_matches_fp, file_number, Fingerprint, Line, Op};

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
