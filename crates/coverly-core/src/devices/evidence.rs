//! What a file is, without reading it whole (devices spec V12): what its
//! container says of its content, and the checksum of its first bytes.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use serde::{Deserialize, Deserializer, Serialize};

use super::whole::{chd_is_whole, extension, reads_disc};
use crate::archive::sevenz::SourceStamp;
use crate::archive::{file_entries, ArchiveError, ArchiveReader, Limits, SevenZReader, ZipReader};
use crate::consoles::whole::read_at;
use crate::consoles::{self, never_travels, Budgeted, TitleKind};
use crate::dedupe::keys::{has_title_ids, parse_chd_header, title_of, ExactKey};
use crate::disc::source::AtSource;
use crate::disc::{DiscReader, DiscSystem};
use crate::identify::sniff::ReadAt;
use crate::organize::inspect::is_metadata_entry;

/// First bytes of a file whose checksum is kept.
pub const PREFIX: usize = 131_072;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Evidence {
    /// Of every byte, read then (Unix seconds).
    Full {
        crc32: u32,
        read_at: i64,
    },
    /// What an archive says of the only file in it.
    Listed {
        crc32: u32,
        size: u64,
    },
    /// What the header of a complete CHD says of its content.
    Chd {
        sha1: String,
    },
    /// What the header of a console's package says it is.
    Title {
        id: String,
        version: Option<String>,
    },
    Serial {
        id: String,
        disc: Option<u8>,
    },
    /// Of the first [`PREFIX`] bytes, or of all of a shorter file.
    Prefix {
        crc32: u32,
    },
    /// Whether it is all there (spec V51). Without it, nobody knows.
    Whole {
        yes: bool,
    },
    /// The names a sheet has: the memory of the scan, never compared.
    Sheet {
        names: Vec<String>,
    },
    /// Whether a folder is one console game: the same.
    Folder {
        console: bool,
    },
}

/// What is known of a file, and when it was read (Unix seconds).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEvidence {
    pub at: i64,
    /// A later read found the file as it was, long enough after `at`: its
    /// date hid no change (spec V15).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settled: bool,
    /// A kind this version does not know is left out.
    #[serde(deserialize_with = "known_items")]
    pub items: Vec<Evidence>,
}

pub(super) fn known_items<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Evidence>, D::Error> {
    let items = Vec::<serde_json::Value>::deserialize(d)?;
    Ok((items.into_iter())
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

impl FileEvidence {
    /// What was learned of the file itself, and not for the scan.
    pub fn is_read(&self) -> bool {
        self.items.iter().any(|e| !e.is_memory())
    }
}

/// What the table needs of the stored text of a [`FileEvidence`], for
/// thousands of files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Gist {
    /// [`FileEvidence::is_read`].
    pub read: bool,
    pub title: bool,
    pub serial: bool,
    /// [`Evidence::Full`].
    pub full: bool,
    /// Checksum and size of what an archive lists.
    pub listed: Option<(u32, u64)>,
}

impl Gist {
    pub fn of(json: &str) -> Gist {
        const KIND: &str = "\"kind\":\"";
        let mut out = Gist::default();
        // A quote inside a name is written with a backslash before it.
        for (at, _) in json.match_indices(KIND) {
            let kind = &json[at + KIND.len()..];
            let is = |name: &str| kind.strip_prefix(name).is_some_and(|k| k.starts_with('"'));
            out.read |= !is("sheet") && !is("folder");
            out.title |= is("title");
            out.serial |= is("serial");
            out.full |= is("full");
            if is("listed") {
                let number = |name: &str| -> Option<u64> {
                    let (_, n) = kind.split_once(name)?;
                    n[..n.find(|c: char| !c.is_ascii_digit())?].parse().ok()
                };
                let crc32 = number("\"crc32\":").and_then(|n| u32::try_from(n).ok());
                out.listed = crc32.zip(number("\"size\":"));
            }
        }
        out
    }
}

impl Evidence {
    /// It is for the next scan, and says nothing of the content.
    pub fn is_memory(&self) -> bool {
        matches!(self, Evidence::Sheet { .. } | Evidence::Folder { .. })
    }
}

/// The evidence of the `size` bytes behind `bytes`, whose file is `name` in
/// a folder of `system`. An error is one of reading: what a damaged file
/// says of itself is only left out. A licence is never opened.
pub fn cheap_evidence(
    system: &str,
    name: &str,
    bytes: &mut (dyn ReadAt + Send),
    size: u64,
) -> io::Result<Vec<Evidence>> {
    if never_travels(name) {
        return Ok(Vec::new());
    }
    let mut watch = Watched::new(bytes);
    let found = evidence_of(system, name, &mut watch, size);
    match watch.failed {
        // The readers take a failed read for a file that is not theirs.
        Some(e) => Err(e),
        None => found,
    }
}

fn evidence_of(
    system: &str,
    name: &str,
    bytes: &mut Watched,
    size: u64,
) -> io::Result<Vec<Evidence>> {
    let mut out = Vec::new();
    let ext = extension(name);
    let declared = match ext.as_str() {
        "chd" => chd(bytes, size)?,
        "zip" | "7z" => open_archive(&ext, bytes, size).ok().and_then(listed),
        _ => None,
    };
    if let Some(declared) = declared {
        return Ok(vec![declared]);
    }
    if has_title_ids(system) {
        out.extend(title(system, &ext, name, bytes, size));
    }
    if reads_disc(system, &ext) {
        let id = DiscReader::identify(&mut AtSource::new(bytes, size)?);
        out.extend(id.and_then(|id| {
            let of_system = matches!(id.system, DiscSystem::Known(s) if s == system);
            Some(Evidence::Serial {
                id: id.serials.into_iter().next().filter(|_| of_system)?,
                disc: id.disc_no,
            })
        }));
    }
    let start = read_at(bytes, 0, size.min(PREFIX as u64) as usize)?;
    out.push(Evidence::Prefix {
        crc32: crc32fast::hash(&start),
    });
    Ok(out)
}

/// The checksum of every byte `read` gives.
pub fn full_evidence(read: &mut dyn Read, now: i64, cancel: &AtomicBool) -> io::Result<Evidence> {
    let mut hash = crc32fast::Hasher::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::other("cancelled"));
        }
        match read.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hash.update(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(Evidence::Full {
        crc32: hash.finalize(),
        read_at: now,
    })
}

fn chd(bytes: &mut Watched, size: u64) -> io::Result<Option<Evidence>> {
    let head = read_at(bytes, 0, size.min(124) as usize)?;
    let sha1 = parse_chd_header(&head).and_then(|(_, sha1, _)| sha1);
    Ok(match (sha1, chd_is_whole(bytes, size)?) {
        (Some(sha1), Some(true)) => Some(Evidence::Chd { sha1 }),
        _ => None,
    })
}

/// The checksum the archive lists for its only file, besides what an
/// operating system leaves.
fn listed(archive: Box<dyn ArchiveReader + '_>) -> Option<Evidence> {
    let mut files = file_entries(&*archive).filter(|e| !is_metadata_entry(e.name.as_str()));
    let only = files.next().filter(|_| files.next().is_none())?;
    if only.encrypted || only.size == 0 || never_travels(only.name.file_name()) {
        return None;
    }
    Some(Evidence::Listed {
        crc32: only.crc32?,
        size: only.size,
    })
}

/// The title id in the content. An update, a DLC and each disc of a game
/// may carry the id of the game: they are told apart in it.
fn title(system: &str, ext: &str, name: &str, bytes: &mut Watched, size: u64) -> Option<Evidence> {
    let all = consoles::identify_all(&mut Budgeted::new(bytes, size), ext, name);
    let found = all.iter().find_map(|id| title_of(id, system))?;
    let ExactKey::Title {
        title_id,
        kind,
        version,
        disc,
        by_name: false,
    } = found
    else {
        return None;
    };
    let kind = match kind {
        TitleKind::Update => ":update",
        TitleKind::Dlc => ":dlc",
        TitleKind::Demo => ":demo",
        _ => "",
    };
    let disc = disc.map_or(String::new(), |n| format!(":d{n}"));
    Some(Evidence::Title {
        id: format!("{title_id}{kind}{disc}"),
        version,
    })
}

/// Lists a zip or a 7z. Nothing in it is decoded but the list.
pub(super) fn open_archive<'a>(
    ext: &str,
    bytes: &'a mut (dyn ReadAt + Send),
    size: u64,
) -> Result<Box<dyn ArchiveReader + 'a>, ArchiveError> {
    let src = SeekAt {
        bytes,
        size,
        pos: 0,
    };
    let limits = Limits::default();
    Ok(match ext {
        "7z" => Box::new(SevenZReader::new(src, &limits)?),
        _ => Box::new(ZipReader::new(src, &limits)?),
    })
}

/// Keeps the first error of a source.
pub(super) struct Watched<'a> {
    bytes: &'a mut (dyn ReadAt + Send),
    pub(super) failed: Option<io::Error>,
}

impl<'a> Watched<'a> {
    pub(super) fn new(bytes: &'a mut (dyn ReadAt + Send)) -> Watched<'a> {
        Watched {
            bytes,
            failed: None,
        }
    }
}

impl ReadAt for Watched<'_> {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.bytes.read_at(offset, buf);
        if let Err(e) = &read {
            if e.kind() != io::ErrorKind::Interrupted && self.failed.is_none() {
                self.failed = Some(match e.raw_os_error() {
                    Some(code) => io::Error::from_raw_os_error(code),
                    None => io::Error::new(e.kind(), e.to_string()),
                });
            }
        }
        read
    }
}

/// A [`ReadAt`] as the archive readers want it.
struct SeekAt<'a> {
    bytes: &'a mut (dyn ReadAt + Send),
    size: u64,
    pos: u64,
}

impl Read for SeekAt<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.size.saturating_sub(self.pos);
        let most = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        if most == 0 {
            return Ok(0);
        }
        let n = self.bytes.read_at(self.pos, &mut buf[..most])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for SeekAt<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let to = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.size.checked_add_signed(by),
            SeekFrom::Current(by) => self.pos.checked_add_signed(by),
        };
        self.pos = to.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

impl SourceStamp for SeekAt<'_> {
    fn stamp(&self) -> io::Result<Option<(u64, Option<SystemTime>)>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stored_text_says_what_it_has() {
        let sheet = || Evidence::Sheet {
            names: vec!["\"kind\":\"prefix\"".into()],
        };
        let folder = Evidence::Folder { console: true };
        let (crc32, size) = (1, 2);
        let id = || String::from("ab");
        let read = [
            Evidence::Title {
                id: id(),
                version: None,
            },
            Evidence::Serial {
                id: id(),
                disc: Some(1),
            },
            Evidence::Prefix { crc32 },
            Evidence::Full { crc32, read_at: 3 },
            Evidence::Listed { crc32, size },
            Evidence::Chd { sha1: "ab".into() },
        ];
        let mut all = vec![vec![], vec![sheet()], vec![folder]];
        all.extend(read.into_iter().map(|e| vec![sheet(), e]));
        for items in all {
            let known = FileEvidence {
                items,
                ..FileEvidence::default()
            };
            let json = serde_json::to_string(&known).unwrap();
            let has = |like: fn(&Evidence) -> bool| known.items.iter().any(like);
            let gist = Gist {
                read: known.is_read(),
                title: has(|e| matches!(e, Evidence::Title { .. })),
                serial: has(|e| matches!(e, Evidence::Serial { .. })),
                full: has(|e| matches!(e, Evidence::Full { .. })),
                listed: has(|e| matches!(e, Evidence::Listed { .. })).then_some((crc32, size)),
            };
            assert_eq!(Gist::of(&json), gist, "{json}");
        }
    }
}
