//! The table of a device: its games beside the library's (devices spec
//! §11.3). It reads the database and no disk.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::types::ValueRef;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::compare::Proof;
use super::doubt::{Content, Doubts, Holds, Twins};
use super::evidence::{Evidence, FileEvidence, Gist};
use super::facts::{Facts, Seen};
use super::gather::is_learned;
use super::whole::extension;
use super::{is_left_out, Device, DeviceError};
use crate::library::snapshot::{FileRole, GameKind};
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
    /// Something of one of its sides was not read yet; or it is on one side,
    /// and a file of the other that was not read may be it.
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
    /// Another computer read one of them, and wrote it on the card.
    pub from_card: bool,
    pub system_id: String,
    pub library: Option<RowSide>,
    pub device: Option<RowSide>,
    pub odd_sheet: bool,
    pub by_user: bool,
    pub library_offline: bool,
    /// Of an unchecked one, the file of each side that is still to be read:
    /// of the game, or one that may be it.
    pub unread_library: Option<String>,
    pub unread_device: Option<String>,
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

/// The games of each side that have no pair, and may still have one.
pub(super) fn alone<'a>(
    kept: &'a [Kept],
    library: &'a HashMap<String, Side>,
) -> (Vec<&'a Side>, Vec<&'a Side>) {
    let pair = |k: &'a Kept| k.game_id.as_deref().filter(|id| library.contains_key(*id));
    let taken: HashSet<&str> = kept.iter().filter_map(pair).collect();
    let device = (kept.iter())
        .filter(|k| pair(k).is_none() && !k.by_user)
        .map(|k| &k.side);
    let library = (library.values()).filter(|l| !taken.contains(l.side.id.as_str()));
    (device.collect(), library.collect())
}

/// One side of a row, before it is known whether it is shown.
pub(super) struct Side {
    pub side: RowSide,
    pub system: String,
    root: String,
    kind: GameKind,
    /// The first file of it that was not read yet.
    pending: Option<String>,
    pub content: Content,
    cut: bool,
}

impl Side {
    /// Notes it when it may still be a game of the other side; `new`: it was
    /// not compared as it is.
    fn doubt<'a>(&'a self, doubts: &mut Doubts<'a>, new: bool) {
        let file = (self.content.unread.as_deref()).or(new.then_some(self.side.rel_path.as_str()));
        if let Some(file) = file {
            doubts.add(&self.system, &self.content, file);
        }
    }
}

/// A row of `device_games`.
pub(super) struct Kept {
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
    let Sides {
        kept,
        library,
        outdated,
    } = sides(db, &device)?;
    let on_device: HashSet<&str> = kept.iter().map(|k| k.side.system.as_str()).collect();
    let in_library: HashSet<&str> = library.values().map(|s| s.system.as_str()).collect();

    // What each side has that may still be a game of the other: what was
    // not read, and what was not compared as it is now. What the user paired
    // is settled.
    let mut by_hand: HashSet<&str> = HashSet::new();
    let mut settled: HashSet<&str> = HashSet::new();
    let mut of_device = Doubts::default();
    for k in &kept {
        let id = k.game_id.as_deref();
        if k.by_user {
            by_hand.extend(id);
            continue;
        }
        settled.extend(id.filter(|_| k.holds));
        let new = !k.holds || (outdated && id.is_none());
        k.side.doubt(&mut of_device, new);
    }
    let mut of_library = Doubts::default();
    for lib in library.values() {
        let id = lib.side.id.as_str();
        if !by_hand.contains(id) {
            lib.doubt(&mut of_library, outdated && !settled.contains(id));
        }
    }

    // A loose file and an archive are told to be the same only when the
    // loose one was read whole.
    let (mut own_twins, mut library_twins) = (Twins::default(), Twins::default());
    let (alone, library_alone) = alone(&kept, &library);
    for side in &alone {
        own_twins.add(&side.system, &side.content);
    }
    for side in &library_alone {
        library_twins.add(&side.system, &side.content);
    }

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
        let alone = lib.is_none() && !k.by_user;
        let (system, content) = (&*k.side.system, &k.side.content);
        let own = (k.side.pending.as_deref()).or_else(|| {
            let waits = alone && library_twins.may_hold(system, content);
            waits.then_some(&*content.path)
        });
        let theirs = match lib {
            Some(lib) => lib.pending.as_deref(),
            None if k.by_user => None,
            None => {
                (of_library.of(system, content)).or_else(|| library_twins.held_by(system, content))
            }
        };
        let pending = !k.holds || own.is_some() || theirs.is_some();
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
        let unread = |file: Option<&str>| {
            file.filter(|_| status == Status::Unchecked)
                .map(str::to_string)
        };
        rows.push(DeviceRow {
            status,
            unread_library: unread(theirs),
            unread_device: unread(own),
            proof: (k.proof.as_deref().filter(|_| k.holds)).and_then(Proof::parse),
            whole: whole == "yes",
            read_at: None,
            from_card: false,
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
        let (system, content) = (&*lib.system, &lib.content);
        let own = (lib.pending.as_deref()).or_else(|| {
            own_twins
                .may_hold(system, content)
                .then_some(&*content.path)
        });
        // The user said that a game is none of the library's, and not which
        // ones the device does not have.
        let theirs = (of_device.of(system, content)).or_else(|| own_twins.held_by(system, content));
        let status = match (own, theirs) {
            _ if lib.cut => Status::Incomplete,
            (None, None) => Status::OnlyLibrary,
            _ if on_device.contains(lib.system.as_str()) => Status::Unchecked,
            _ => Status::OnlyLibrary,
        };
        let unread = |file: Option<&str>| {
            file.filter(|_| status == Status::Unchecked)
                .map(str::to_string)
        };
        rows.push(DeviceRow {
            status,
            unread_library: unread(own),
            unread_device: unread(theirs),
            proof: None,
            whole: false,
            read_at: None,
            from_card: false,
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
            (r.read_at, r.from_card) = read_at(db, &device.id, r.proof == Some(Proof::Full))?;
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
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    text.nfd()
        .filter(|c| !('\u{0300}'..='\u{036F}').contains(c))
        .collect::<String>()
        .to_lowercase()
}

/// Both sides, as they are and as they were compared.
pub(super) struct Sides {
    pub kept: Vec<Kept>,
    pub library: HashMap<String, Side>,
    /// The device is to be paired again.
    outdated: bool,
}

pub(super) fn sides(db: &LibraryDb, device: &Device) -> Result<Sides, DeviceError> {
    let mut out = Sides {
        kept: Vec::new(),
        library: HashMap::new(),
        outdated: false,
    };
    for (i, storage) in device.storages.iter().enumerate() {
        let from = out.kept.len();
        let mut at: HashMap<String, usize> = HashMap::new();
        let mut said: Vec<Option<i64>> = Vec::new();
        let now = Facts::of(db.conn(), &storage.id, &mut |seen| {
            match seen {
                Seen::DeviceGame(r) => {
                    let side = side(r, String::new())?;
                    at.insert(side.side.id.clone(), out.kept.len());
                    said.push(r.get(11)?);
                    out.kept.push(Kept {
                        side,
                        holds: false,
                        odd_sheet: r.get(5)?,
                        game_id: r.get(6)?,
                        relation: r.get(7)?,
                        proof: r.get(8)?,
                        whole: r.get(9)?,
                        by_user: r.get(10)?,
                    });
                }
                Seen::DeviceFile(r) => {
                    if let Some(i) = at.get(r.get_ref(0)?.as_str()?) {
                        add_file(&mut out.kept[*i].side, r, false)?;
                    }
                }
                // The library is the same for each storage.
                Seen::Game(_) | Seen::File(_) if i > 0 => {}
                Seen::Game(r) => {
                    let side = side(r, r.get(5)?)?;
                    out.library.insert(side.side.id.clone(), side);
                }
                Seen::File(r) => {
                    if let Some(side) = out.library.get_mut(r.get_ref(0)?.as_str()?) {
                        // «Comprobar la biblioteca» read it whole.
                        let checked = r.get_ref(6)? != ValueRef::Null;
                        add_file(side, r, checked)?;
                    }
                }
            }
            Ok(())
        })?;
        for (k, said) in out.kept[from..].iter_mut().zip(said) {
            k.holds = said == Some(now.of_pair(&k.side.side.id, k.game_id.as_deref()));
            out.outdated |= !k.holds;
        }
        let then: Option<i64> = db.conn().query_row(
            "SELECT paired_from FROM device_storages WHERE id = ?1",
            [&storage.id],
            |r| r.get(0),
        )?;
        out.outdated |= then != Some(now.of_all());
    }
    Ok(out)
}

/// A game of either side, without its files.
fn side(r: &rusqlite::Row, root: String) -> rusqlite::Result<Side> {
    Ok(Side {
        side: RowSide {
            id: r.get(0)?,
            title: r.get(2)?,
            rel_path: r.get(3)?,
            format: String::new(),
            files: 0,
            bytes: 0,
            incomplete: false,
        },
        system: r.get(1)?,
        root,
        kind: GameKind::parse(&r.get::<_, String>(4)?),
        pending: None,
        content: Content {
            // Until its own file is seen.
            folder: true,
            ..Content::default()
        },
        cut: false,
    })
}

/// A file of a side; `checked`: its checksum is known by other means.
fn add_file(side: &mut Side, r: &rusqlite::Row, checked: bool) -> rusqlite::Result<()> {
    let rel_path = r.get_ref(1)?.as_str().unwrap_or_default();
    let known = r.get_ref(5)?.as_str_or_null()?.unwrap_or_default();
    let gist = Gist::of(known);
    // What is left out is never read.
    if !gist.read && is_left_out(rel_path) {
        return Ok(());
    }
    side.side.files += 1;
    let size = u64::try_from(r.get::<_, i64>(3)?).unwrap_or(0);
    side.side.bytes += size;
    side.cut |= known.contains("\"kind\":\"whole\",\"yes\":false");
    if rel_path == side.side.rel_path {
        side.side.format = extension(rel_path);
        side.content.folder = false;
    }
    if !is_learned(rel_path) {
        return Ok(());
    }
    if !gist.read && side.pending.is_none() {
        side.pending = Some(rel_path.to_string());
    }
    // Updates are parts of their own (V14).
    let role = FileRole::parse(r.get_ref(2)?.as_str()?);
    if !matches!(role, FileRole::Update | FileRole::Dlc) || side.kind == GameKind::Unknown {
        let ext = extension(rel_path);
        let listed = gist.listed.map(|(_, size)| size);
        let holds = Holds::of(&ext, size, gist.read, listed);
        (side.content).add(&side.system, rel_path, &ext, holds, gist.read);
        side.content.listed = gist.listed;
        side.content.full = gist.full || checked;
        side.content.titled |= gist.title;
        side.content.serial |= gist.serial;
    }
    Ok(())
}

/// When the files of a game of the device were read: the first of them, and
/// whether the card's own file says what is known of one.
fn read_at(db: &LibraryDb, id: &str, full: bool) -> Result<(Option<i64>, bool), DeviceError> {
    let mut query = db.conn().prepare_cached(
        "SELECT rel_path, evidence_json, evidence_from FROM device_files WHERE device_game_id = ?1",
    )?;
    let mut rows = query.query([id])?;
    let mut first: Option<i64> = None;
    let mut from_card = false;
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
        from_card |= r.get::<_, String>(2)? == "card";
    }
    Ok((first, from_card))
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
