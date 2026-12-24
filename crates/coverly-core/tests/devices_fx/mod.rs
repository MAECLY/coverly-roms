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
            let path = e.path();
            // Not of the entry: Windows answers with what the folder
            // remembers, and its dates lag.
            let meta = std::fs::symlink_metadata(&path).unwrap();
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

/// Bytes that count what is read of them.
pub struct Counted {
    pub bytes: Vec<u8>,
    pub read: usize,
    pub fails: bool,
}

impl Counted {
    pub fn new(bytes: &[u8]) -> Counted {
        Counted {
            bytes: bytes.to_vec(),
            read: 0,
            fails: false,
        }
    }
}

impl coverly_core::identify::sniff::ReadAt for Counted {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.fails {
            return Err(std::io::Error::other("the card left"));
        }
        self.read += buf.len();
        coverly_core::identify::sniff::SliceAt(&self.bytes).read_at(offset, buf)
    }
}

/// Bytes with no pattern an archive could shorten.
pub fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x2545_F491u32;
    std::iter::repeat_with(|| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as u8
    })
    .take(n)
    .collect()
}

/// A CHD v5 with one piece of metadata, `data` bytes of content and its map
/// at the end; `sha1` fills its combined SHA-1.
pub fn chd(sha1: u8, data: usize) -> Vec<u8> {
    let mut out = vec![0; 124];
    out[..8].copy_from_slice(b"MComprHD");
    out[8..12].copy_from_slice(&124u32.to_be_bytes());
    out[12..16].copy_from_slice(&5u32.to_be_bytes());
    out[16..20].copy_from_slice(b"cdlz");
    out[48..56].copy_from_slice(&124u64.to_be_bytes());
    out[64..84].fill(sha1 ^ 0xFF);
    out[84..104].fill(sha1);
    out.extend(b"CHT2");
    out.extend([1, 0, 0, 10]);
    out.extend([0; 8]);
    out.extend([b'm'; 10]);
    out.extend(noise(data));
    let map = out.len() as u64;
    out[40..48].copy_from_slice(&map.to_be_bytes());
    out.extend(200u32.to_be_bytes());
    out.extend([0; 12]);
    out.extend([3; 200]);
    out
}

/// A zip with one file.
pub fn zip_of(name: &str, body: &[u8]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file(name, options).unwrap();
    std::io::Write::write_all(&mut zip, body).unwrap();
    zip.finish().unwrap().into_inner()
}
