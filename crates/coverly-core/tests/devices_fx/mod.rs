//! What the device tests share: trees of files on made-up cards, and the
//! proof that nothing in them changed.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A date that no test writes by itself: 2024-01-01 12:00:00 UTC.
pub const T: u64 = 1_704_110_400;

/// Writes `bytes` at `root/rel`, dated `at` (Unix seconds).
pub fn put(root: &Path, rel: &str, bytes: &[u8], at: u64) -> PathBuf {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, bytes).unwrap();
    set_date(&p, at);
    p
}

pub fn set_date(path: &Path, at: u64) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(at))
        .unwrap();
}

/// `root/rel` for each of `rels`, a few bytes that differ from one to the
/// next, all dated [`T`].
pub fn files(root: &Path, rels: &[&str]) {
    for rel in rels {
        put(root, rel, format!("content of {rel}").as_bytes(), T);
    }
}

/// Copies the files of `from` into `to` with their dates.
pub fn copy_tree(from: &Path, to: &Path) {
    for (rel, entry) in tree(from) {
        if let Entry::File { bytes, .. } = entry {
            let date = std::fs::metadata(from.join(&rel)).unwrap();
            let p = put(to, &rel, &bytes, 0);
            let file = std::fs::File::options().write(true).open(p).unwrap();
            file.set_modified(date.modified().unwrap()).unwrap();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Dir(SystemTime),
    File { bytes: Vec<u8>, date: SystemTime },
    Closed,
}

/// Every entry below `root`, with its bytes and date: equal before and
/// after what must not write.
pub fn tree(root: &Path) -> BTreeMap<String, Entry> {
    let mut out = BTreeMap::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let (path, meta) = (e.path(), e.metadata().unwrap());
            let date = meta.modified().unwrap();
            let entry = if meta.is_dir() {
                todo.push(path.clone());
                Entry::Dir(date)
            } else {
                match std::fs::read(&path) {
                    Ok(bytes) => Entry::File { bytes, date },
                    Err(_) => Entry::Closed,
                }
            };
            let rel = path.strip_prefix(root).unwrap();
            out.insert(rel.to_string_lossy().replace('\\', "/"), entry);
        }
    }
    let own = std::fs::metadata(root).unwrap().modified().unwrap();
    out.insert(String::new(), Entry::Dir(own));
    out
}
