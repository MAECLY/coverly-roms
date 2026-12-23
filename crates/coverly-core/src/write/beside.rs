//! The saves that are where a game moves to before it gets there: another
//! game's of the same name, or those of a copy that was deleted. The journal
//! says which and what they were, so an undo knows them from the ones the
//! game made there.
use super::transfer::Seen;
use super::{name_key, Fingerprint, Line};
use crate::dedupe::saves::{is_save_name, is_save_suffix};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

/// A save in the folder of a target when its item began to move there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Beside {
    name: String,
    fp: Fingerprint,
}

/// Whether `name` is a save of a game whose file is `target`: named after
/// it, with or without its extension. Both by [`name_key`].
pub(super) fn is_save_of(name: &str, target: &Path) -> bool {
    let named_after = |stem: &OsStr| {
        let rest = name.strip_prefix(&name_key(&stem.to_string_lossy()));
        rest.and_then(|r| r.strip_prefix('.'))
            .is_some_and(is_save_suffix)
    };
    [target.file_stem(), target.file_name()]
        .into_iter()
        .flatten()
        .any(named_after)
}

/// What a run of a job finds beside its targets.
#[derive(Default)]
pub(super) struct BesideLog {
    /// Items an earlier run began to move: their games may have been played
    /// at the new place since.
    begun: HashSet<usize>,
    /// The saves in each folder before this run moved anything into it.
    saves: HashMap<PathBuf, Vec<(String, PathBuf)>>,
    /// The saves told for an item. What they are later says nothing.
    told: HashSet<(usize, PathBuf)>,
}

impl BesideLog {
    /// Of a job that goes on after `entries`.
    pub(super) fn after(entries: &[Line]) -> BesideLog {
        let item = |line: &Line| match line {
            Line::Entry { item, .. } => *item,
            _ => None,
        };
        BesideLog {
            begun: entries.iter().filter_map(item).collect(),
            ..BesideLog::default()
        }
    }

    /// The saves beside `target`, about to get a file of `item`, that go by
    /// its name and are not told yet. One that cannot be read is not told:
    /// an undo takes it for a new one.
    pub(super) fn of(&mut self, item: usize, target: &Path) -> Vec<Beside> {
        let Some(dir) = target.parent() else {
            return Vec::new();
        };
        let saves = (self.saves.entry(dir.to_path_buf())).or_insert_with(|| saves_in(dir));
        if self.begun.contains(&item) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (key, path) in saves.iter() {
            if !is_save_of(key, target) || !self.told.insert((item, path.clone())) {
                continue;
            }
            if let Ok(seen) = Seen::now(path) {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                out.push(Beside {
                    name: name.into_owned(),
                    fp: seen.fingerprint(),
                });
            }
        }
        out
    }
}

fn saves_in(dir: &Path) -> Vec<(String, PathBuf)> {
    let files = fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| is_save_name(p))
        .map(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            (name_key(&name), p.clone())
        })
        .collect()
}

/// The saves the journal says were there, by item and [`name_key`] of their
/// path.
pub(super) fn told(entries: &[Line]) -> HashMap<(usize, String), Fingerprint> {
    let mut out = HashMap::new();
    for line in entries {
        let Line::Entry {
            target,
            item: Some(item),
            beside,
            ..
        } = line
        else {
            continue;
        };
        for save in beside {
            let path = target.with_file_name(&save.name);
            out.entry((*item, name_key(&path.to_string_lossy())))
                .or_insert(save.fp);
        }
    }
    out
}

/// Whether the file at `path` is still what `was` says, by its bytes.
pub(super) fn is_unchanged(path: &Path, was: &Fingerprint) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == was.size)
        && Seen::now(path).is_ok_and(|now| now.is_what(was))
}
