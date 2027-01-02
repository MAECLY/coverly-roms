//! What a device had at its last complete read (devices spec §3, V7, V11).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use super::card_format::IndexEntry;
use super::dates::{is_doubtful, unchanged};
use super::evidence::{Evidence, FileEvidence};
use super::held::{hold, let_go_of_what_is_there};
use super::identity::take_sample;
use super::read::DeviceRead;
use super::{ArtPlace, DeviceError, DeviceStorage, Lineage, SampleFile};
use crate::library::snapshot::GameKind;
use crate::library::{new_id, LibraryDb};
use crate::organize::file_system_is_fat32;
use crate::scan::multifile::is_list_extension;
use crate::volumes::VolumeResolver;

/// Games gone from this many on, and in this share, are asked about before
/// they are taken for gone.
const MANY: usize = 10;
const MANY_PERCENT: usize = 20;

/// A game of `device_games`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptGame {
    pub id: String,
    pub system_id: String,
    pub title: String,
    pub rel_path: String,
    pub kind: String,
    pub odd_sheet: bool,
    pub game_id: Option<String>,
    pub relation: Option<String>,
    pub proof: Option<String>,
    pub whole: Option<String>,
    /// What those were said of ([`super::facts`]).
    #[serde(default)]
    pub facts: Option<i64>,
    pub by_user: bool,
    pub first_seen_at: i64,
    pub missing_since: Option<i64>,
    pub files: Vec<KeptFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptFile {
    pub rel_path: String,
    pub role: String,
    pub size: u64,
    pub mtime_ns: i64,
    pub evidence: Option<FileEvidence>,
    /// The card's own file says it: it was not read here.
    #[serde(default)]
    pub from_card: bool,
}

impl KeptFile {
    /// It is there as it was read: what is known of it still counts.
    pub fn holds(&self, size: u64, mtime_ns: i64, shift: Option<i64>) -> bool {
        self.size == size
            && unchanged(self.mtime_ns, mtime_ns, shift)
            && (self.evidence.as_ref()).is_some_and(|e| {
                e.settled || !is_doubtful(self.mtime_ns, e.at.saturating_mul(1_000_000_000))
            })
    }
}

/// What a storage goes back to when it was not that card.
#[derive(Serialize, Deserialize)]
struct Before {
    sample: Vec<SampleFile>,
    games: Vec<KeptGame>,
    last_read_at: Option<i64>,
    #[serde(default)]
    skipped_links: Vec<String>,
    #[serde(default)]
    unknown_folders: Option<Vec<String>>,
    /// Who the card of the answer says it is, for when the user confirms it.
    #[serde(default)]
    card: Option<SaidCard>,
}

/// The id in the file of a card, and its index.
type SaidCard = (String, Option<Lineage>);

/// The last index of the card that was taken or written here: after an
/// answer, the one of the card that the answer was for.
pub(super) fn remembered(
    db: &LibraryDb,
    storage: &DeviceStorage,
    answered: bool,
) -> Result<Option<Lineage>, DeviceError> {
    let json: Option<String> = match answered {
        true => db.conn().query_row(
            "SELECT before_json FROM device_storages WHERE id = ?1",
            [&storage.id],
            |r| r.get(0),
        )?,
        false => None,
    };
    let of_answer = json.map(|j| before_from(&j)).transpose()?;
    Ok(match of_answer.and_then(|b| b.card) {
        Some((_, line)) => line,
        None => storage.card_index.clone(),
    })
}

/// Every game of a storage, missing ones too.
pub(crate) fn kept_games(db: &LibraryDb, storage_id: &str) -> Result<Vec<KeptGame>, DeviceError> {
    let mut games: Vec<KeptGame> = db
        .conn()
        .prepare(
            "SELECT id, system_id, title, rel_path, kind, odd_sheet, game_id, relation, proof,
               whole, by_user, first_seen_at, missing_since, facts
             FROM device_games WHERE storage_id = ?1 ORDER BY rel_path",
        )?
        .query_map([storage_id], |r| {
            Ok(KeptGame {
                id: r.get(0)?,
                system_id: r.get(1)?,
                title: r.get(2)?,
                rel_path: r.get(3)?,
                kind: r.get(4)?,
                odd_sheet: r.get(5)?,
                game_id: r.get(6)?,
                relation: r.get(7)?,
                proof: r.get(8)?,
                whole: r.get(9)?,
                by_user: r.get(10)?,
                first_seen_at: r.get(11)?,
                missing_since: r.get(12)?,
                facts: r.get(13)?,
                files: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let at: HashMap<String, usize> = (games.iter().enumerate())
        .map(|(i, g)| (g.id.clone(), i))
        .collect();
    let mut files = db.conn().prepare(
        "SELECT f.device_game_id, f.rel_path, f.role, f.size, f.mtime_ns, f.evidence_json,
           f.evidence_from
         FROM device_files f JOIN device_games g ON g.id = f.device_game_id
         WHERE g.storage_id = ?1 ORDER BY f.id",
    )?;
    let rows = files.query_map([storage_id], |r| {
        let evidence: Option<String> = r.get(5)?;
        let file = KeptFile {
            rel_path: r.get(1)?,
            role: r.get(2)?,
            size: u64::try_from(r.get::<_, i64>(3)?).unwrap_or(0),
            mtime_ns: r.get(4)?,
            evidence: evidence.and_then(|e| serde_json::from_str(&e).ok()),
            from_card: r.get::<_, String>(6)? == "card",
        };
        Ok((r.get::<_, String>(0)?, file))
    })?;
    for row in rows {
        let (id, file) = row?;
        if let Some(i) = at.get(&id) {
            games[*i].files.push(file);
        }
    }
    Ok(games)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stored {
    Done {
        games: usize,
        missing: usize,
    },
    /// Nothing was stored: is it true that so many are gone?
    ManyMissing {
        missing: usize,
        before: usize,
    },
}

/// Keeps a complete read, all of it or nothing. After an answer of the user
/// nothing is taken for missing, and [`undo_answer`] can go back. A card
/// recognised by itself is the one of the last sure read: what an answer
/// put in its place goes first.
pub fn store_read(
    db: &mut LibraryDb,
    read: &DeviceRead,
    accept_missing: bool,
    now: i64,
) -> Result<Stored, DeviceError> {
    db.device_storage(&read.storage_id)?;
    if !read.answered {
        restore_sure(db, &read.storage_id)?;
    }
    let others: Vec<DeviceStorage> = (db.devices()?.into_iter())
        .flat_map(|d| d.storages)
        .collect();
    let storage = (others.iter())
        .find(|s| s.id == read.storage_id)
        .ok_or(DeviceError::NotFound)?
        .clone();
    let mut kept = kept_games(db, &read.storage_id)?;
    let there: HashSet<&str> = (read.games.iter())
        .map(|g| g.game.rel_path.as_str())
        .collect();
    // What was not looked at stays as it is.
    let (present, mut gone): (Vec<_>, Vec<_>) = (kept.iter())
        .filter(|g| g.missing_since.is_none() && read.covers(&g.rel_path))
        .partition(|g| there.contains(g.rel_path.as_str()));
    let before = present.len() + gone.len();
    if !read.answered && !accept_missing && many(&present, &gone) {
        return Ok(Stored::ManyMissing {
            missing: gone.len(),
            before,
        });
    }
    if read.answered {
        gone.clear();
    }
    let missing: Vec<String> = gone.iter().map(|g| g.id.clone()).collect();
    // Of a copy, until it has an id of its own, the file says nothing.
    let card = (read.card.as_ref())
        .filter(|c| {
            let id = Some(c.id.as_str());
            !(others.iter()).any(|s| s.id != read.storage_id && s.card_id.as_deref() == id)
        })
        .map(|c| (c.id.as_str().to_string(), c.line.clone()));

    let there_now: HashMap<&str, (u64, i64)> = (read.games.iter().flat_map(|g| &g.game.files))
        .map(|f| (f.rel_path.as_str(), (f.size, f.mtime_ns)))
        .collect();
    let files = (read.games.iter().flat_map(|g| &g.game.files))
        .map(|f| (f.rel_path.as_str(), f.size, f.mtime_ns));
    let elsewhere = (kept.iter())
        .filter(|g| g.missing_since.is_none() && !read.covers(&g.rel_path))
        .flat_map(|g| &g.files)
        .map(|f| (f.rel_path.as_str(), f.size, f.mtime_ns));
    let sample = sample_of(files.chain(elsewhere), &others, &read.storage_id);
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    if read.answered {
        let first: Option<String> = tx.query_row(
            "SELECT before_json FROM device_storages WHERE id = ?1",
            [&read.storage_id],
            |r| r.get(0),
        )?;
        // The last sure read, however many answers came after it. A card
        // just added has nothing to go back to.
        let before = match first {
            Some(json) => Some(before_from(&json)?),
            None => (storage.last_read_at.is_some()).then(|| Before {
                sample: storage.sample.clone(),
                games: kept.clone(),
                last_read_at: storage.last_read_at,
                skipped_links: storage.skipped_links.clone(),
                unknown_folders: storage.unknown_folders.clone(),
                card: None,
            }),
        };
        if let Some(mut before) = before {
            if let Some((id, line)) = &card {
                before.card = Some((id.clone(), line.clone()));
            }
            tx.execute(
                "UPDATE device_storages SET before_json = ?2 WHERE id = ?1",
                params![read.storage_id, to_json(&before)?],
            )?;
        }
        for g in kept
            .iter()
            .filter(|g| read.covers(&g.rel_path) && !there.contains(g.rel_path.as_str()))
        {
            tx.execute("DELETE FROM device_games WHERE id = ?1", [&g.id])?;
        }
    } else {
        for id in &missing {
            tx.execute(
                "UPDATE device_games SET missing_since = ?2 WHERE id = ?1",
                params![id, now],
            )?;
        }
        // A playlist that the user added makes one game of several discs.
        let is_there =
            |f: &KeptFile| (there_now.get(&*f.rel_path)).is_some_and(|now| now.0 == f.size);
        let removed: Vec<String> = (gone.iter())
            .filter(|g| g.files.is_empty() || !g.files.iter().all(is_there))
            .map(|g| g.id.clone())
            .collect();
        hold(&tx, &read.storage_id, &removed, now)?;
    }
    // An index that another computer wrote since: of a copy, once.
    let told = (read.card.as_ref())
        .filter(|c| c.files.is_some() && (card.is_some() || storage.last_read_at.is_none()))
        .map(|c| c.holding(&|rel| there_now.get(rel).copied()));
    let mut old: HashMap<String, KeptGame> =
        (kept.drain(..)).map(|g| (g.rel_path.clone(), g)).collect();
    // The answer may have been right: what the user paired since then
    // stays, of the files that are on this card too.
    let said = match read.answered {
        true => Vec::new(),
        false => said_since(&tx, &read.storage_id)?,
    };
    for said in said.into_iter().filter(|g| is_as_read(g, read)) {
        if let Some(game) = &said.game_id {
            // One game of the library is one of each storage.
            free_game(&tx, &read.storage_id, game)?;
            for own in old
                .values_mut()
                .filter(|g| g.game_id.as_ref() == Some(game))
            {
                own.by_user = false;
                own.game_id = None;
                own.relation = None;
                own.facts = None;
            }
        }
        match old.get_mut(&said.rel_path) {
            Some(own) => {
                own.by_user = true;
                own.game_id = said.game_id;
                own.relation = said.relation;
                own.facts = None;
            }
            None => {
                let files = Vec::new();
                old.insert(said.rel_path.clone(), KeptGame { files, ..said });
            }
        }
    }
    for g in &read.games {
        let mut game = merged(old.remove(&g.game.rel_path), g, read, now);
        if let Some(told) = &told {
            take_told(&mut game, told);
        }
        put_game(&tx, &read.storage_id, &game)?;
    }
    if !read.answered {
        keep_said(&tx, &read.storage_id, &[])?;
    }
    if !read.answered || storage.last_read_at.is_none() {
        tx.execute(
            "UPDATE device_storages SET sample_json = ?2 WHERE id = ?1",
            params![read.storage_id, to_json(&sample)?],
        )?;
    }
    let bytes = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
    // The size and the format tell cards apart: the ones of a card that may
    // be another wait for the user to confirm it.
    let own = !read.answered || storage.last_read_at.is_none();
    tx.execute(
        "UPDATE device_storages SET last_path = ?2, disk_total = COALESCE(?3, disk_total),
           disk_free = COALESCE(?4, disk_free), fat32 = COALESCE(?5, fat32),
           last_seen_at = ?6, last_read_at = ?6, links_json = COALESCE(?7, links_json),
           cluster = COALESCE(?8, cluster), art_place = COALESCE(?9, art_place),
           android = max(COALESCE(android, 0), ?10),
           folders_json = COALESCE(?11, folders_json) WHERE id = ?1",
        params![
            read.storage_id,
            read.path.to_string_lossy(),
            read.space.filter(|_| own).map(|s| bytes(s.total)),
            read.space.map(|s| bytes(s.free)),
            read.fat32.filter(|_| own),
            now,
            // The ones of the other folders were not looked for.
            (read.only.is_none())
                .then(|| to_json(&read.skipped_links))
                .transpose()?,
            read.cluster.map(bytes),
            read.art_place.map(ArtPlace::as_str),
            read.android,
            (read.only.is_none())
                .then(|| to_json(&read.unknown_folders))
                .transpose()?,
        ],
    )?;
    if let Some((id, line)) = card.filter(|_| own) {
        // What is left of a write that was cut: the next one goes after it.
        let cut = (storage.card_index.as_ref().zip(line.as_ref()))
            .is_some_and(|(known, line)| !read.answered && known.comes_from(line));
        let line = line.filter(|_| !cut);
        set_card(&tx, &read.storage_id, &id, line.as_ref())?;
    }
    let_go_of_what_is_there(&tx, &read.storage_id)?;
    tx.commit()?;
    Ok(Stored::Done {
        games: read.games.len(),
        missing: missing.len(),
    })
}

/// What another computer wrote of the files of `game`, over what is known
/// here: that computer had the card since. What it tells differently, or
/// not at all, is to be read; what is new here is taken as it says.
fn take_told(game: &mut KeptGame, told: &HashMap<&str, &IndexEntry>) {
    let folder = (game.kind == GameKind::Folder.as_str()).then(|| game.rel_path.clone());
    for f in &mut game.files {
        let entry = (told.get(f.rel_path.as_str()))
            .filter(|e| e.system == game.system_id && e.folder == folder);
        match (entry, &f.evidence) {
            (Some(e), None) => {
                f.evidence = Some(e.evidence());
                f.from_card = true;
            }
            (Some(e), Some(known)) if says_the_same(&known.items, &e.items) => {}
            (None, None) => {}
            _ => {
                f.evidence = None;
                f.from_card = false;
            }
        }
    }
}

/// What each says that the other says too is the same, and neither says
/// something of the file that the other does not. The checksum of all of it
/// may be known to one of them, and the memory of the scan too.
fn says_the_same(a: &[Evidence], b: &[Evidence]) -> bool {
    let full = |all: &[Evidence]| {
        all.iter().find_map(|e| match e {
            Evidence::Full { crc32, .. } => Some(*crc32),
            _ => None,
        })
    };
    let rest = |all: &[Evidence]| -> Vec<Evidence> {
        (all.iter())
            .filter(|e| !e.is_memory() && !matches!(e, Evidence::Full { .. }))
            .cloned()
            .collect()
    };
    let (rest_a, rest_b) = (rest(a), rest(b));
    full(a).zip(full(b)).is_none_or(|(a, b)| a == b)
        && rest_a.len() == rest_b.len()
        && rest_a.iter().all(|e| rest_b.contains(e))
}

/// What the index of a card says of a storage: the files of its games that
/// are there, of which something certain is known.
pub fn index_entries(db: &LibraryDb, storage_id: &str) -> Result<Vec<IndexEntry>, DeviceError> {
    let games = kept_games(db, storage_id)?;
    Ok((games.into_iter())
        .filter(|g| g.missing_since.is_none())
        .flat_map(|g| {
            let folder = (g.kind == GameKind::Folder.as_str()).then_some(g.rel_path);
            let system = g.system_id;
            g.files.into_iter().filter_map(move |f| {
                let doubtful = |e: &FileEvidence| {
                    !e.settled && is_doubtful(f.mtime_ns, e.at.saturating_mul(1_000_000_000))
                };
                let known = f.evidence.filter(|e| !e.items.is_empty() && !doubtful(e))?;
                Some(IndexEntry {
                    path: f.rel_path,
                    size: f.size,
                    mtime_ns: f.mtime_ns,
                    day: known.at.div_euclid(86_400),
                    system: system.clone(),
                    folder: folder.clone(),
                    items: known.items,
                })
            })
        })
        .collect())
}

/// Which card it says it is, and the index it has. Without one, the last
/// that is known stays.
pub(super) fn set_card(
    tx: &Transaction<'_>,
    storage_id: &str,
    id: &str,
    line: Option<&Lineage>,
) -> Result<(), DeviceError> {
    tx.execute(
        "UPDATE device_storages SET card_id = ?2, card_index = COALESCE(?3, card_index)
         WHERE id = ?1",
        params![storage_id, id, line.map(to_json).transpose()?],
    )?;
    Ok(())
}

/// The pairs the user made since an answer, until a sure read says which of
/// their files are on the card.
fn said_since(tx: &Transaction<'_>, storage_id: &str) -> Result<Vec<KeptGame>, DeviceError> {
    let json: Option<String> = tx.query_row(
        "SELECT said_json FROM device_storages WHERE id = ?1",
        [storage_id],
        |r| r.get(0),
    )?;
    Ok((json.and_then(|json| serde_json::from_str(&json).ok())).unwrap_or_default())
}

fn keep_said(tx: &Transaction<'_>, storage_id: &str, said: &[KeptGame]) -> Result<(), DeviceError> {
    let json = (!said.is_empty()).then(|| to_json(&said)).transpose()?;
    tx.execute(
        "UPDATE device_storages SET said_json = ?2 WHERE id = ?1",
        params![storage_id, json],
    )?;
    Ok(())
}

/// What was said before of this file, or of this game of the library, does
/// not count any more: the user has just said something else.
pub(super) fn said_again(
    tx: &Transaction<'_>,
    storage_id: &str,
    rel_path: &str,
    game: Option<&str>,
) -> Result<(), DeviceError> {
    let mut said = said_since(tx, storage_id)?;
    let before = said.len();
    said.retain(|g| g.rel_path != rel_path && (game.is_none() || g.game_id.as_deref() != game));
    match said.len() == before {
        true => Ok(()),
        false => keep_said(tx, storage_id, &said),
    }
}

/// No game of a storage is `game` of the library.
pub(super) fn free_game(
    tx: &Transaction<'_>,
    storage_id: &str,
    game: &str,
) -> Result<(), DeviceError> {
    tx.execute(
        "UPDATE device_games SET game_id = NULL, relation = NULL, proof = NULL, whole = NULL,
           by_user = 0, facts = NULL
         WHERE game_id = ?1 AND storage_id = ?2",
        [game, storage_id],
    )?;
    Ok(())
}

/// The files of `game` are the ones that were read now.
fn is_as_read(game: &KeptGame, read: &DeviceRead) -> bool {
    let now = read.games.iter().find(|g| g.game.rel_path == game.rel_path);
    now.is_some_and(|now| {
        now.game.files.len() == game.files.len()
            && now.game.files.iter().all(|f| {
                (game.files.iter()).any(|k| {
                    k.rel_path == f.rel_path
                        && k.size == f.size
                        && unchanged(k.mtime_ns, f.mtime_ns, read.shift)
                })
            })
    })
}

/// The sample of a storage that has these files (path, size and date).
fn sample_of<'a>(
    files: impl Iterator<Item = (&'a str, u64, i64)>,
    all: &[DeviceStorage],
    storage_id: &str,
) -> Vec<SampleFile> {
    let files: Vec<SampleFile> = files
        .filter(|(rel_path, ..)| !is_list_extension(&super::whole::extension(rel_path)))
        .map(|(rel_path, size, mtime_ns)| SampleFile {
            rel_path: rel_path.to_string(),
            size,
            mtime_ns,
        })
        .collect();
    let others: Vec<&DeviceStorage> = all.iter().filter(|s| s.id != storage_id).collect();
    take_sample(&files, &others)
}

fn to_json<T: Serialize>(value: &T) -> Result<String, DeviceError> {
    serde_json::to_string(value).map_err(|e| DeviceError::Io(e.into()))
}

/// Too many are gone to believe it without asking: of the card, or all the
/// games of one system.
fn many(present: &[&KeptGame], gone: &[&KeptGame]) -> bool {
    if gone.len() < MANY {
        return false;
    }
    if gone.len() * 100 >= (present.len() + gone.len()) * MANY_PERCENT {
        return true;
    }
    let left: HashSet<&str> = present.iter().map(|g| g.system_id.as_str()).collect();
    let mut emptied: HashMap<&str, usize> = HashMap::new();
    for g in gone.iter().filter(|g| !left.contains(g.system_id.as_str())) {
        *emptied.entry(&g.system_id).or_default() += 1;
    }
    emptied.values().any(|n| *n >= MANY)
}

/// The row of a game that is there: its id, its first date and what the
/// user said stay, and what is known of each file that did not change.
fn merged(
    old: Option<KeptGame>,
    new: &super::read::ReadGame,
    read: &DeviceRead,
    now: i64,
) -> KeptGame {
    // What is known of a file depends on the system it was read for.
    let same = old.filter(|g| g.system_id == new.game.system_id);
    let mut known: HashMap<String, KeptFile> = (same.iter().flat_map(|g| &g.files))
        .map(|f| (f.rel_path.clone(), f.clone()))
        .collect();
    let files = (new.game.files.iter())
        .map(|f| {
            let kept =
                (known.remove(&f.rel_path)).filter(|k| k.holds(f.size, f.mtime_ns, read.shift));
            let from_card = kept.as_ref().is_some_and(|k| k.from_card);
            let kept = kept.and_then(|k| k.evidence);
            KeptFile {
                rel_path: f.rel_path.clone(),
                role: f.role.as_str().to_string(),
                size: f.size,
                mtime_ns: f.mtime_ns,
                evidence: with_memory(kept, read.learned.get(&f.rel_path), read.at),
                from_card,
            }
        })
        .collect();
    KeptGame {
        id: same.as_ref().map_or_else(new_id, |g| g.id.clone()),
        system_id: new.game.system_id.clone(),
        title: new.game.title.clone(),
        rel_path: new.game.rel_path.clone(),
        kind: new.game.kind.as_str().to_string(),
        odd_sheet: new.odd_sheet,
        game_id: same.as_ref().and_then(|g| g.game_id.clone()),
        relation: same.as_ref().and_then(|g| g.relation.clone()),
        proof: same.as_ref().and_then(|g| g.proof.clone()),
        whole: same.as_ref().and_then(|g| g.whole.clone()),
        facts: same.as_ref().and_then(|g| g.facts),
        by_user: same.as_ref().is_some_and(|g| g.by_user),
        first_seen_at: same.as_ref().map_or(now, |g| g.first_seen_at),
        missing_since: None,
        files,
    }
}

/// What stays known of a file, and what this scan had to read of it.
fn with_memory(
    kept: Option<FileEvidence>,
    learned: Option<&Evidence>,
    at: i64,
) -> Option<FileEvidence> {
    let kept = kept.map(|e| FileEvidence { settled: true, ..e });
    let Some(learned) = learned else {
        return kept;
    };
    let mut items: Vec<Evidence> = (kept.into_iter().flat_map(|e| e.items))
        .filter(|e| !e.is_memory())
        .collect();
    items.push(learned.clone());
    Some(FileEvidence {
        at,
        settled: false,
        items,
    })
}

pub(crate) fn evidence_json(e: &Option<FileEvidence>) -> Result<Option<String>, DeviceError> {
    e.as_ref().map(to_json).transpose()
}

fn put_game(tx: &Transaction<'_>, storage: &str, g: &KeptGame) -> Result<(), DeviceError> {
    // The library's game may be gone since `before_json` was written.
    let game_id: Option<String> = match &g.game_id {
        Some(id) => {
            (tx.query_row("SELECT id FROM games WHERE id = ?1", [id], |r| r.get(0))).optional()?
        }
        None => None,
    };
    let mut delete = tx.prepare_cached(
        "DELETE FROM device_games WHERE id = ?1 OR (storage_id = ?2 AND rel_path = ?3)",
    )?;
    delete.execute([&g.id, storage, &g.rel_path])?;
    let mut game = tx.prepare_cached(
        "INSERT INTO device_games (id, storage_id, system_id, title, rel_path, kind, odd_sheet,
           game_id, relation, proof, whole, by_user, first_seen_at, missing_since, facts)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
    )?;
    game.execute(params![
        g.id,
        storage,
        g.system_id,
        g.title,
        g.rel_path,
        g.kind,
        g.odd_sheet,
        game_id,
        g.relation,
        g.proof,
        g.whole,
        g.by_user,
        g.first_seen_at,
        g.missing_since,
        g.facts
    ])?;
    let mut file = tx.prepare_cached(
        "INSERT OR IGNORE INTO device_files
           (device_game_id, rel_path, role, size, mtime_ns, evidence_json, evidence_from)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for f in &g.files {
        file.execute(params![
            g.id,
            f.rel_path,
            f.role,
            i64::try_from(f.size).unwrap_or(i64::MAX),
            f.mtime_ns,
            evidence_json(&f.evidence)?,
            if f.from_card { "card" } else { "read" }
        ])?;
    }
    Ok(())
}

/// The games of the last sure read: the ones of before the answer, when
/// there was one.
pub(crate) fn sure_games(db: &LibraryDb, storage_id: &str) -> Result<Vec<KeptGame>, DeviceError> {
    let json: Option<String> = db.conn().query_row(
        "SELECT before_json FROM device_storages WHERE id = ?1",
        [storage_id],
        |r| r.get(0),
    )?;
    match json {
        Some(json) => Ok(before_from(&json)?.games),
        None => kept_games(db, storage_id),
    }
}

fn before_from(json: &str) -> Result<Before, DeviceError> {
    serde_json::from_str(json).map_err(|e| DeviceError::Io(e.into()))
}

/// «It was not this card»: back to its last sure read, and nothing that
/// was said of the other one counts.
pub fn undo_answer(db: &mut LibraryDb, storage_id: &str) -> Result<(), DeviceError> {
    db.device_storage(storage_id)?;
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    go_back(&tx, storage_id)?;
    keep_said(&tx, storage_id, &[])?;
    tx.commit()?;
    Ok(())
}

/// The card was recognised by itself: it is the one of the last sure read,
/// and what an answer put in its place goes, before it is read again. The
/// pairs the user made since then wait for that read.
pub fn restore_sure(db: &mut LibraryDb, storage_id: &str) -> Result<(), DeviceError> {
    if !is_unconfirmed(db, storage_id)? {
        return Ok(());
    }
    let new: Vec<KeptGame> = (kept_games(db, storage_id)?.into_iter())
        .filter(|g| g.by_user)
        .collect();
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    for g in &new {
        said_again(&tx, storage_id, &g.rel_path, g.game_id.as_deref())?;
    }
    let mut said = said_since(&tx, storage_id)?;
    said.extend(new);
    go_back(&tx, storage_id)?;
    keep_said(&tx, storage_id, &said)?;
    tx.commit()?;
    Ok(())
}

/// Every card goes back to its last sure read, and nothing that was said of
/// another counts: for a copy of the library.
pub(super) fn back_to_sure(conn: &mut Connection) -> Result<(), DeviceError> {
    let waiting: Vec<(String, String)> = conn
        .prepare("SELECT id, before_json FROM device_storages WHERE before_json IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for (id, json) in waiting {
        if before_from(&json).is_ok() {
            go_back(&tx, &id)?;
            continue;
        }
        // Nobody can say what it had: as one that was never read.
        tx.execute("DELETE FROM device_games WHERE storage_id = ?1", [&id])?;
        tx.execute(
            "UPDATE device_storages SET before_json = NULL, sample_json = '[]',
               last_read_at = NULL WHERE id = ?1",
            [&id],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn go_back(tx: &Transaction<'_>, storage_id: &str) -> Result<(), DeviceError> {
    let json: Option<String> = tx.query_row(
        "SELECT before_json FROM device_storages WHERE id = ?1",
        [storage_id],
        |r| r.get(0),
    )?;
    let Some(json) = json else {
        return Ok(());
    };
    let before = before_from(&json)?;
    tx.execute(
        "DELETE FROM device_games WHERE storage_id = ?1",
        [storage_id],
    )?;
    for g in &before.games {
        put_game(tx, storage_id, g)?;
    }
    tx.execute(
        "UPDATE device_storages SET before_json = NULL, sample_json = ?2, last_read_at = ?3,
           links_json = ?4, folders_json = ?5 WHERE id = ?1",
        params![
            storage_id,
            to_json(&before.sample)?,
            before.last_read_at,
            to_json(&before.skipped_links)?,
            (before.unknown_folders.as_ref()).map(to_json).transpose()?
        ],
    )?;
    Ok(())
}

/// What is stored was read after an answer, and can still be undone.
pub fn is_unconfirmed(db: &LibraryDb, storage_id: &str) -> Result<bool, DeviceError> {
    Ok(db.conn().query_row(
        "SELECT before_json IS NOT NULL FROM device_storages WHERE id = ?1",
        [storage_id],
        |r| r.get(0),
    )?)
}

/// «Yes, it is this one»: there is nothing to go back to, and from now on
/// the card is known by what it has. `at` is where it is, if it still is:
/// then its volume is the one of the storage too. Of one that came in a copy
/// of a library that is all there is to keep before it is read.
pub fn confirm_answer(
    db: &mut LibraryDb,
    storage_id: &str,
    at: Option<(&dyn VolumeResolver, &Path)>,
) -> Result<(), DeviceError> {
    let unconfirmed = is_unconfirmed(db, storage_id)?;
    if !unconfirmed && !db.device_storage(storage_id)?.is_imported() {
        return Ok(());
    }
    let sure = unconfirmed.then(|| sure_now(db, storage_id)).transpose()?;
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some((sample, card)) = sure {
        tx.execute(
            "UPDATE device_storages SET before_json = NULL, said_json = NULL, sample_json = ?2
             WHERE id = ?1",
            params![storage_id, sample],
        )?;
        if let Some((id, line)) = card {
            set_card(&tx, storage_id, &id, line.as_ref())?;
        }
    }
    if let Some((r, path)) = at {
        if let Some(v) = r.identity(path) {
            let total = r.space(path).and_then(|s| i64::try_from(s.total).ok());
            tx.execute(
                "UPDATE device_storages SET volume_id = ?2, volume_weak = ?3, volume_serial = ?4,
                   volume_label = ?5, disk_total = COALESCE(?6, disk_total), fat32 = ?7
                 WHERE id = ?1",
                params![
                    storage_id,
                    v.id,
                    v.weak,
                    r.serial(path),
                    v.label,
                    total,
                    file_system_is_fat32(path)
                ],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// The sample of what an answer put in a storage, and who its card says it
/// is.
fn sure_now(db: &LibraryDb, storage_id: &str) -> Result<(String, Option<SaidCard>), DeviceError> {
    let all: Vec<DeviceStorage> = (db.devices()?.into_iter())
        .flat_map(|d| d.storages)
        .collect();
    let games = kept_games(db, storage_id)?;
    let files = (games.iter().filter(|g| g.missing_since.is_none()))
        .flat_map(|g| &g.files)
        .map(|f| (f.rel_path.as_str(), f.size, f.mtime_ns));
    let sample = to_json(&sample_of(files, &all, storage_id))?;
    let before: String = db.conn().query_row(
        "SELECT before_json FROM device_storages WHERE id = ?1",
        [storage_id],
        |r| r.get(0),
    )?;
    Ok((sample, before_from(&before)?.card))
}
