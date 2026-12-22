//! The exact ids a game carries in its own headers (block 3.1, tanda 2
//! §4.1): serials, title id, content id and the No-Intro prefix of an
//! Xbox 360 package. Read once per file with the budgeted readers Organizar
//! and Duplicates already use, then remembered by path, size and mtime.
//! Only clear headers are read; key material is never opened.

use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::archive::Limits;
use crate::cache::{mtime_ns, Cache};
use crate::consoles::{self, ConsoleId, TitleKind};
use crate::dedupe::archive::ArchiveEntryListing;
use crate::dedupe::disc::ReaderDiscProbe;
use crate::dedupe::source::{DiscProbe, EntryListing};
use crate::organize::walk::{MetaProbe, OsMetaProbe};
use crate::systems::System;

/// Cache namespace of the ids read; bump it when a reader learns more.
pub const TITLE_IDS_NS: &str = "title-ids-1";
/// Most serials kept for one game (a long multi-disc set).
pub const MAX_SERIALS: usize = 8;
/// Most root entries whose mtime counts in a folder game's stamp.
const MAX_STAMPED: usize = 4096;

/// Systems whose titles the console header readers know.
const CONSOLES: [&str; 13] = [
    "3ds", "gamecube", "ps3", "ps4", "ps5", "psp", "psvita", "switch", "wii", "wiiu", "xbox",
    "xbox360", "xboxone",
];
/// Systems whose serial the disc reader finds.
const DISCS: [&str; 6] = ["dreamcast", "ps2", "psp", "psx", "saturn", "segacd"];

/// Files inside a folder game that hold its ids: one changing changes the
/// folder's stamp even when the folder itself keeps its mtime.
const PROBES: [&[&str]; 6] = [
    &["PS3_GAME", "PARAM.SFO"],
    &["sce_sys", "param.sfo"],
    &["sce_sys", "param.json"],
    &["meta", "meta.xml"],
    &["code", "app.xml"],
    &["Content", "MicrosoftGame.config"],
];

/// What a game says it is. Every field comes from its own headers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TitleIds {
    /// Normalised serials (`SLUS-20062`), in disc order, at most
    /// [`MAX_SERIALS`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub serials: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
    /// `<titleid8><contenttype8>` of an Xbox 360 package.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stfs_prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc_no: Option<u8>,
    pub kind: TitleKind,
}

impl TitleIds {
    /// No id at all (a kind or a disc number alone finds nothing).
    pub fn is_empty(&self) -> bool {
        self.serials.is_empty()
            && self.title_id.is_none()
            && self.content_id.is_none()
            && self.stfs_prefix.is_none()
    }

    fn of_console(c: &ConsoleId) -> TitleIds {
        TitleIds {
            serials: c.serial.iter().cloned().collect(),
            title_id: c.title_id.clone(),
            content_id: c.content_id.clone(),
            stfs_prefix: consoles::xbox::dat_name_prefix(c),
            disc_no: c.disc_no,
            kind: c.kind,
        }
    }
}

/// Whether the games of `system` carry ids a reader finds; the files of any
/// other system are never opened for them.
pub fn has_reader(system: &System) -> bool {
    let id = system.id.as_str();
    matches!(id, "nds" | "xboxseries") || CONSOLES.contains(&id) || DISCS.contains(&id)
}

/// The ids of the game at `path` (a file or a game folder) in `system`:
/// from the memo, from what Organizar already read, or from its headers.
/// Empty for a system without a reader, key material, a cloud placeholder,
/// a file that says it belongs to another system, or one that cannot be
/// read (only this last case is asked again next time).
pub fn read_title_ids(path: &Path, system: &System, cache: &Cache) -> TitleIds {
    let none = TitleIds::default();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    if !has_reader(system) || consoles::is_key_material(&name) {
        return none;
    }
    let Ok(meta) = fs::metadata(path) else {
        return none;
    };
    if OsMetaProbe.cloud_only(path, &meta) {
        return none;
    }
    let Some((size, mtime)) = stamp(path, &meta) else {
        return read(path, system, None).unwrap_or_default();
    };
    let key = format!(
        "{}\u{1f}{}\u{1f}{size}\u{1f}{mtime}",
        system.id,
        path.to_string_lossy()
    );
    if let Ok(Some(s)) = cache.get_json::<TitleIds>(TITLE_IDS_NS, &key) {
        return s.value;
    }
    let memo = crate::organize::plan::memoised_console(cache, path, size, mtime);
    let Some(ids) = read(path, system, memo) else {
        return none;
    };
    // The memo only saves work: failing to store is not an error.
    let _ = cache.put_json(TITLE_IDS_NS, &key, &ids, None);
    ids
}

/// The ids, or `None` when the game could not be read.
fn read(path: &Path, system: &System, memo: Option<ConsoleId>) -> Option<TitleIds> {
    let id = system.id.as_str();
    if id == "nds" {
        return nds(path);
    }
    let mut failed = false;
    if DISCS.contains(&id) {
        let listing = ArchiveEntryListing::new(Limits::default());
        match ReaderDiscProbe::new(listing).probe(path, id) {
            Ok(Some(d)) if !d.serials.is_empty() => {
                return Some(TitleIds {
                    serials: d.serials.into_iter().take(MAX_SERIALS).collect(),
                    disc_no: d.disc_no,
                    kind: TitleKind::Base,
                    ..TitleIds::default()
                });
            }
            Ok(_) => {}
            Err(_) => failed = true,
        }
    }
    if !DISCS.contains(&id) || id == "psp" {
        let found = memo
            .filter(|c| belongs(c, id))
            .or_else(|| crate::sources::embedded::console_on_disk(path));
        if let Some(c) = found {
            // A header of another system says the file is misplaced, not
            // what this game is.
            return Some(if belongs(&c, id) {
                TitleIds::of_console(&c)
            } else {
                TitleIds::default()
            });
        }
        // The console readers do not tell «no console header» from «cannot
        // be read».
        failed |= !readable(path);
    }
    (!failed).then(TitleIds::default)
}

/// Bytes of a DS cartridge header.
const NDS_HEADER: usize = 0x160;

/// The four-character game code of a DS cartridge (a loose file, or the
/// first `.nds` of an archive), from a header whose own CRC16 holds. A
/// home-made ROM says `####` and gives none.
fn nds(path: &Path) -> Option<TitleIds> {
    let listing = ArchiveEntryListing::new(Limits::default());
    let head = match crate::scan::classify::extension(path).as_str() {
        "zip" | "7z" => {
            let entries = listing.list(path).ok()??;
            let rom = entries
                .iter()
                .position(|e| e.name.to_ascii_lowercase().ends_with(".nds"));
            match rom {
                Some(n) => listing.head(path, n, NDS_HEADER).ok()?.unwrap_or_default(),
                None => Vec::new(),
            }
        }
        _ => {
            let mut head = Vec::with_capacity(NDS_HEADER);
            consoles::open_rom(path)
                .ok()?
                .take(NDS_HEADER as u64)
                .read_to_end(&mut head)
                .ok()?;
            head
        }
    };
    let whole = head.len() == NDS_HEADER
        && crate::identify::sniff::crc16_modbus(&head[..0x15E]).to_le_bytes() == head[0x15E..];
    let code = whole
        .then(|| std::str::from_utf8(&head[0x0C..0x10]).ok())
        .flatten()
        .filter(|_| head[0x0C..0x10].iter().any(u8::is_ascii_alphabetic))
        .and_then(|c| crate::disc::serial::normalise_console_serial("nds", c));
    Some(TitleIds {
        serials: code.into_iter().collect(),
        kind: if whole {
            TitleKind::Base
        } else {
            TitleKind::Unknown
        },
        ..TitleIds::default()
    })
}

/// An Xbox package header can fit both current consoles.
fn belongs(c: &ConsoleId, system: &str) -> bool {
    let current = |s: &str| matches!(s, "xboxone" | "xboxseries");
    c.system == system || (current(&c.system) && current(system))
}

fn readable(path: &Path) -> bool {
    if path.is_dir() {
        fs::read_dir(path).is_ok()
    } else {
        fs::File::open(path).is_ok()
    }
}

/// Size and mtime the memo is kept under. For a folder: how many entries
/// its root has and the newest mtime of the folder, those entries and the
/// files its ids come from; `None` when it cannot be listed.
fn stamp(path: &Path, meta: &fs::Metadata) -> Option<(u64, i64)> {
    if !meta.is_dir() {
        return Some((meta.len(), mtime_ns(meta.modified().ok()?)));
    }
    let mut newest: SystemTime = meta.modified().ok()?;
    let mut count = 0u64;
    let mut see = |m: io::Result<fs::Metadata>| {
        if let Some(t) = m.ok().and_then(|m| m.modified().ok()) {
            newest = newest.max(t);
        }
    };
    for entry in fs::read_dir(path).ok()?.take(MAX_STAMPED) {
        count += 1;
        // Asked again by path: on Windows a listing gives the times the
        // folder's index remembers, which lag behind the real ones.
        see(fs::symlink_metadata(entry.ok()?.path()));
    }
    for probe in PROBES {
        let file: std::path::PathBuf = probe.iter().collect();
        see(fs::symlink_metadata(path.join(file)));
    }
    Some((count, mtime_ns(newest)))
}
