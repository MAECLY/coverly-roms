//! The table of a device: its games beside the library's (devices spec
//! §11.3). It reads the database and no disk.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::compare::Proof;
use super::evidence::{json_is_read, Evidence, FileEvidence};
use super::facts::Facts;
use super::gather::is_learned;
use super::whole::extension;
use super::{is_left_out, Device, DeviceError};
use crate::library::LibraryDb;

/// What a row of the table is (spec V13): the first that applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Incomplete,
    Same,
    OtherFormat,
    OtherVersion,
    Unsure,
    OnlyLibrary,
    OnlyDevice,
    /// Nothing was read yet of one of its sides.
    Unchecked,
}

impl Status {
    pub const ALL: [Status; 8] = [
        Status::Incomplete,
        Status::Same,
        Status::OtherFormat,
        Status::OtherVersion,
        Status::Unsure,
        Status::OnlyLibrary,
        Status::OnlyDevice,
        Status::Unchecked,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Status::Incomplete => "incomplete",
            Status::Same => "same",
            Status::OtherFormat => "other-format",
            Status::OtherVersion => "other-version",
            Status::Unsure => "unsure",
            Status::OnlyLibrary => "only-library",
            Status::OnlyDevice => "only-device",
            Status::Unchecked => "unchecked",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|v| v.as_str() == s)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RowsQuery {
    pub status: Option<Status>,
    pub system: Option<String>,
    /// Part of a title, in any case and without accents.
    pub text: String,
    /// The biggest first; by title without it.
    pub by_size: bool,
    pub offset: usize,
    pub limit: usize,
}

/// A game as one side has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RowSide {
    pub id: String,
    pub title: String,
    pub rel_path: String,
    /// Its extension; `""` for a folder.
    pub format: String,
    pub files: usize,
    pub bytes: u64,
    pub incomplete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceRow {
    pub status: Status,
    pub proof: Option<Proof>,
    /// Both sides are known to be whole.
    pub whole: bool,
    /// When the files of the device were read (Unix seconds).
    pub read_at: Option<i64>,
    pub system_id: String,
    pub library: Option<RowSide>,
    pub device: Option<RowSide>,
    pub odd_sheet: bool,
    pub by_user: bool,
    pub library_offline: bool,
    /// Other devices of the same profile that have it.
    pub also_on: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceRows {
    pub rows: Vec<DeviceRow>,
    /// The rows that match, in every page.
    pub total: usize,
    /// Of the rows of that system and text, by state.
    pub counts: BTreeMap<Status, usize>,
    /// Of the rows with that text, by system.
    pub systems: Vec<(String, usize)>,
    /// The library or the device is not as it was when they were compared:
    /// [`super::pairs::pair_games`] is due. Until then no row says more
    /// than what still holds.
    #[serde(skip)]
    pub outdated: bool,
}

/// One side of a row, before it is known whether it is shown.
struct Side {
    side: RowSide,
    system: String,
    root: String,
    /// Something of it was not read yet.
    pending: bool,
    cut: bool,
}

/// A row of `device_games`.
struct Kept {
    side: Side,
    /// What it says was said of the games as they are now.
    holds: bool,
    game_id: Option<String>,
    relation: Option<String>,
    proof: Option<String>,
    whole: Option<String>,
    odd_sheet: bool,
    by_user: bool,
}

/// A page of the table of a device. `offline` are the locations of the
/// library that are not connected.
pub fn device_rows(
    db: &LibraryDb,
    device_id: &str,
    offline: &HashSet<String>,
    q: &RowsQuery,
) -> Result<DeviceRows, DeviceError> {
    let device = db.device(device_id)?;
    // The facts are the ones of the rows, whoever writes now.
    let _snapshot = db.conn().unchecked_transaction()?;
    let (kept, mut outdated) = kept_sides(db, &device)?;
    outdated |= kept.iter().any(|k| !k.holds);
    let library = library_sides(db)?;
    let on_device: HashSet<&str> = kept.iter().map(|k| k.side.system.as_str()).collect();
    let in_library: HashSet<&str> = library.values().map(|s| s.system.as_str()).collect();

    let mut taken: HashSet<&str> = HashSet::new();
    let mut rows: Vec<DeviceRow> = Vec::with_capacity(kept.len() + library.len());
    for k in &kept {
        let lib = (k.game_id.as_deref()).and_then(|id| library.get(id));
        if let Some(lib) = lib {
            taken.insert(&lib.side.id);
        }
        let whole = (k.whole.as_deref()).filter(|_| k.holds).unwrap_or_default();
        let cut = |who: &str| whole == who || whole == "no-both";
        let mut device = k.side.side.clone();
        device.incomplete = cut("no-device");
        let mut other = lib.map(|l| l.side.clone());
        if let Some(other) = &mut other {
            other.incomplete = cut("no-library");
        }
        let pending = !k.holds || k.side.pending || lib.is_some_and(|l| l.pending);
        let status = if device.incomplete || other.as_ref().is_some_and(|o| o.incomplete) {
            Status::Incomplete
        } else {
            match (lib, k.relation.as_deref().filter(|_| k.holds)) {
                (Some(_), Some("same")) => Status::Same,
                (Some(_), Some("other-format")) => Status::OtherFormat,
                (Some(_), Some("other-version")) => Status::OtherVersion,
                (Some(_), _) if pending => Status::Unchecked,
                (Some(_), _) => Status::Unsure,
                // Where the library has nothing there is nothing to read.
                (None, _) if pending && !k.by_user && in_library.contains(&*k.side.system) => {
                    Status::Unchecked
                }
                (None, _) => Status::OnlyDevice,
            }
        };
        rows.push(DeviceRow {
            status,
            proof: (k.proof.as_deref().filter(|_| k.holds)).and_then(Proof::parse),
            whole: whole == "yes",
            read_at: None,
            system_id: k.side.system.clone(),
            library: other,
            device: Some(device),
            odd_sheet: k.odd_sheet,
            by_user: k.by_user,
            library_offline: lib.is_some_and(|l| offline.contains(&l.root)),
            also_on: Vec::new(),
        });
    }
    for lib in library.values() {
        if taken.contains(lib.side.id.as_str()) {
            continue;
        }
        let status = match lib {
            l if l.cut => Status::Incomplete,
            l if l.pending && on_device.contains(l.system.as_str()) => Status::Unchecked,
            _ => Status::OnlyLibrary,
        };
        rows.push(DeviceRow {
            status,
            proof: None,
            whole: false,
            read_at: None,
            system_id: lib.system.clone(),
            library: Some(RowSide {
                incomplete: lib.cut,
                ..lib.side.clone()
            }),
            device: None,
            odd_sheet: false,
            by_user: false,
            library_offline: offline.contains(&lib.root),
            also_on: Vec::new(),
        });
    }

    // The systems the user turned off are not compared.
    let off: HashSet<String> = (db.device_systems(device_id)?.into_iter())
        .filter(|s| s.accepted == Some(false))
        .map(|s| s.system_id)
        .collect();
    let text = fold(q.text.trim());
    let mut counts = BTreeMap::new();
    let mut systems: BTreeMap<String, usize> = BTreeMap::new();
    rows.retain(|r| {
        if off.contains(&r.system_id) {
            return false;
        }
        let has = |s: &Option<RowSide>| s.as_ref().is_some_and(|s| fold(&s.title).contains(&text));
        if !text.is_empty() && !has(&r.library) && !has(&r.device) {
            return false;
        }
        *systems.entry(r.system_id.clone()).or_default() += 1;
        if q.system.as_ref().is_some_and(|s| *s != r.system_id) {
            return false;
        }
        *counts.entry(r.status).or_default() += 1;
        q.status.is_none_or(|s| s == r.status)
    });
    let shown = |r: &DeviceRow| -> Option<(String, String, u64)> {
        let side = r.library.as_ref().or(r.device.as_ref())?;
        let bytes = r.device.as_ref().unwrap_or(side).bytes;
        Some((fold(&side.title), side.rel_path.clone(), bytes))
    };
    rows.sort_by_cached_key(|r| {
        let (title, path, bytes) = shown(r).unwrap_or_default();
        let size = if q.by_size { u64::MAX - bytes } else { 0 };
        (size, title, r.system_id.clone(), path)
    });
    let total = rows.len();
    let mut rows: Vec<DeviceRow> = rows.into_iter().skip(q.offset).take(q.limit).collect();
    for r in &mut rows {
        if let Some(device) = &r.device {
            r.read_at = read_at(db, &device.id, r.proof == Some(Proof::Full))?;
        }
        if let Some(library) = &r.library {
            r.also_on = also_on(db, device_id, &library.id)?;
        }
    }
    Ok(DeviceRows {
        rows,
        total,
        counts,
        systems: systems.into_iter().collect(),
        outdated,
    })
}

/// Without accents or capitals.
fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !('\u{0300}'..='\u{036F}').contains(c))
        .collect::<String>()
        .to_lowercase()
}

/// The games of a device, and whether any of its storages is to be paired
/// again.
fn kept_sides(db: &LibraryDb, device: &Device) -> Result<(Vec<Kept>, bool), DeviceError> {
    let mut facts = HashMap::new();
    let mut outdated = false;
    for storage in &device.storages {
        let now = Facts::of(db.conn(), &storage.id)?;
        let then: Option<i64> = db.conn().query_row(
            "SELECT paired_from FROM device_storages WHERE id = ?1",
            [&storage.id],
            |r| r.get(0),
        )?;
        outdated |= then != Some(now.of_all());
        facts.insert(storage.id.clone(), now);
    }
    let mut query = db.conn().prepare(
        "SELECT g.id, g.title, g.rel_path, g.system_id, g.game_id, g.relation, g.proof, g.whole,
           g.odd_sheet, g.by_user, g.facts, g.storage_id
         FROM device_games g JOIN device_storages s ON s.id = g.storage_id
         WHERE s.device_id = ?1 AND g.missing_since IS NULL",
    )?;
    let mut kept: Vec<Kept> = query
        .query_map([&device.id], |r| {
            let (id, game_id): (String, Option<String>) = (r.get(0)?, r.get(4)?);
            let now =
                (facts.get(r.get_ref(11)?.as_str()?)).map(|f| f.of_pair(&id, game_id.as_deref()));
            Ok(Kept {
                holds: now.is_some() && now == r.get(10)?,
                side: side(id, r.get(1)?, r.get(2)?, r.get(3)?, String::new()),
                game_id,
                relation: r.get(5)?,
                proof: r.get(6)?,
                whole: r.get(7)?,
                odd_sheet: r.get(8)?,
                by_user: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let at: HashMap<String, usize> = (kept.iter().enumerate())
        .map(|(i, k)| (k.side.side.id.clone(), i))
        .collect();
    let mut query = db.conn().prepare(
        "SELECT f.device_game_id, f.rel_path, f.size, f.evidence_json
         FROM device_files f JOIN device_games g ON g.id = f.device_game_id
           JOIN device_storages s ON s.id = g.storage_id
         WHERE s.device_id = ?1 AND g.missing_since IS NULL",
    )?;
    let mut rows = query.query([&device.id])?;
    while let Some(r) = rows.next()? {
        if let Some(i) = at.get(r.get_ref(0)?.as_str().unwrap_or_default()) {
            add_file(&mut kept[*i].side, r)?;
        }
    }
    Ok((kept, outdated))
}

fn library_sides(db: &LibraryDb) -> Result<HashMap<String, Side>, DeviceError> {
    let mut query = db.conn().prepare(
        "SELECT id, title, rel_path, system_id, root_id FROM games WHERE missing_since IS NULL",
    )?;
    let mut games: HashMap<String, Side> = query
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let side = side(id.clone(), r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
            Ok((id, side))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut query = db.conn().prepare(
        "SELECT f.game_id, f.rel_path, f.size, e.evidence_json
         FROM files f LEFT JOIN file_evidence e ON e.root_id = f.root_id
           AND e.rel_path = f.rel_path AND e.size = f.size AND e.mtime_ns = f.mtime_ns
         WHERE f.missing_since IS NULL",
    )?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        if let Some(side) = games.get_mut(r.get_ref(0)?.as_str().unwrap_or_default()) {
            add_file(side, r)?;
        }
    }
    Ok(games)
}

fn side(id: String, title: String, rel_path: String, system: String, root: String) -> Side {
    Side {
        side: RowSide {
            id,
            title,
            rel_path,
            format: String::new(),
            files: 0,
            bytes: 0,
            incomplete: false,
        },
        system,
        root,
        pending: false,
        cut: false,
    }
}

/// A file (its path, its size and what is known of it) of a side.
fn add_file(side: &mut Side, r: &rusqlite::Row) -> rusqlite::Result<()> {
    let rel_path = r.get_ref(1)?.as_str().unwrap_or_default();
    if is_left_out(rel_path) {
        return Ok(());
    }
    let known = r.get_ref(3)?.as_str_or_null()?.unwrap_or_default();
    side.side.files += 1;
    side.side.bytes += u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0);
    side.pending |= is_learned(rel_path) && !json_is_read(known);
    side.cut |= known.contains("\"kind\":\"whole\",\"yes\":false");
    if rel_path == side.side.rel_path {
        side.side.format = extension(rel_path);
    }
    Ok(())
}

/// When the files of a game of the device were read: the first of them.
fn read_at(db: &LibraryDb, id: &str, full: bool) -> Result<Option<i64>, DeviceError> {
    let mut query = db.conn().prepare_cached(
        "SELECT rel_path, evidence_json FROM device_files WHERE device_game_id = ?1",
    )?;
    let mut rows = query.query([id])?;
    let mut first: Option<i64> = None;
    while let Some(r) = rows.next()? {
        let json: Option<String> = r.get(1)?;
        if !is_learned(&r.get::<_, String>(0)?) {
            continue;
        }
        let known: Option<FileEvidence> = json.and_then(|j| serde_json::from_str(&j).ok());
        let Some(known) = known.filter(FileEvidence::is_read) else {
            continue;
        };
        let whole = known.items.iter().find_map(|e| match e {
            Evidence::Full { read_at, .. } if full => Some(*read_at),
            _ => None,
        });
        let at = whole.unwrap_or(known.at);
        first = Some(first.map_or(at, |f| f.min(at)));
    }
    Ok(first)
}

fn also_on(db: &LibraryDb, device_id: &str, game: &str) -> Result<Vec<String>, DeviceError> {
    let mut query = db.conn().prepare_cached(
        "SELECT DISTINCT d.nickname FROM device_games g
           JOIN device_storages s ON s.id = g.storage_id
           JOIN devices d ON d.id = s.device_id
         WHERE g.game_id = ?1 AND g.missing_since IS NULL AND d.id <> ?2
           AND d.profile_id = (SELECT profile_id FROM devices WHERE id = ?2)
         ORDER BY d.nickname",
    )?;
    let names = query.query_map([game, device_id], |r| r.get(0))?;
    Ok(names.collect::<rusqlite::Result<_>>()?)
}

/// The device of a game of the table.
pub fn device_of_game(db: &LibraryDb, device_game_id: &str) -> Result<String, DeviceError> {
    (db.conn())
        .query_row(
            "SELECT s.device_id FROM device_games g JOIN device_storages s ON s.id = g.storage_id
             WHERE g.id = ?1",
            [device_game_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(DeviceError::NotFound)
}
