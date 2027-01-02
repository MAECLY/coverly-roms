//! The games of a device against the library's, stored (devices spec V12 to
//! V14, V51).

use std::collections::{HashMap, HashSet};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

use super::bring::BesideGame;
use super::choice::{
    leave_its_place, pick_what_is_there, take_its_place_again, unpick_what_was_there,
};
use super::compare::{
    checksums, compare, GamePair, PairHints, PairState, Proof, SideFile, SideGame, Whole,
};
use super::evidence::{full_evidence, Evidence, FileEvidence};
use super::facts::{Facts, LibraryFacts};
use super::gather::{as_listed, is_learned, learn_file, only_track};
use super::held::let_go_of_what_is_there;
use super::kept::{evidence_json, free_game, kept_games, said_again, KeptGame};
use super::read::{connected, still_there, unix_now, ReadEnv};
use super::whole::extension;
use super::{DeviceError, Spot};
use crate::consoles::open_rom;
use crate::dedupe::source::DatLookup;
use crate::library::snapshot::{FileRole, GameKind};
use crate::library::LibraryDb;

/// Says which game of the library each game of the device is, with what is
/// known of both, and from which facts it was said. It opens no file.
pub fn pair_games(
    db: &mut LibraryDb,
    device_id: &str,
    dats: &dyn DatLookup,
) -> Result<(), DeviceError> {
    let device = db.device(device_id)?;
    for storage in &device.storages {
        // The facts are the ones that are compared, whoever writes now.
        let snapshot = db.conn().unchecked_transaction()?;
        let of_library = LibraryFacts::of(&snapshot, &mut |_| Ok(()))?;
        let facts = Facts::of(&snapshot, &storage.id, &of_library, &mut |_| Ok(()))?;
        let kept: Vec<KeptGame> = (kept_games(db, &storage.id)?.into_iter())
            .filter(|g| g.missing_since.is_none())
            .collect();
        let systems: HashSet<&str> = kept.iter().map(|g| g.system_id.as_str()).collect();
        let library = library_games(db, &systems, dats)?;
        drop(snapshot);
        let there: HashSet<&str> = library.iter().map(|g| g.key.as_str()).collect();
        let mut hints = PairHints::default();
        for g in kept.iter().filter(|g| g.by_user) {
            match &g.game_id {
                Some(id) if there.contains(id.as_str()) => {
                    hints.same.push((id.clone(), g.id.clone()));
                }
                // Its game is out for now: no other takes its place.
                Some(_) => {
                    hints.alone.insert(g.id.clone());
                }
                // Its game left the library for good.
                None if g.relation.is_some() => {}
                None => {
                    hints.alone.insert(g.id.clone());
                }
            }
        }
        let device: Vec<SideGame> = kept.iter().map(|g| device_side(g, dats)).collect();
        let pairs = compare(&library, &device, &hints);
        let kept: HashMap<&str, &KeptGame> = kept.iter().map(|g| (g.id.as_str(), g)).collect();
        let tx = db
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut update = tx.prepare(
                "UPDATE device_games SET game_id = ?2, relation = ?3, proof = ?4, whole = ?5,
                   by_user = ?6, facts = ?7 WHERE id = ?1",
            )?;
            for pair in &pairs {
                let Some(row) = (pair.device.as_deref()).and_then(|id| kept.get(id)) else {
                    continue;
                };
                let out = row.by_user && row.game_id.is_some() && pair.library.is_none();
                let new = Columns::of(pair);
                let game_id = if out { &row.game_id } else { &pair.library };
                let relation = if out { Some("unsure") } else { new.relation };
                let of = facts.of_pair(&row.id, game_id.as_deref());
                let same = row.facts == Some(of)
                    && *game_id == row.game_id
                    && relation == row.relation.as_deref()
                    && new.proof == row.proof.as_deref()
                    && new.whole == row.whole.as_deref()
                    && pair.by_user == row.by_user;
                if !same {
                    update.execute(params![
                        row.id,
                        game_id,
                        relation,
                        new.proof,
                        new.whole,
                        pair.by_user,
                        of
                    ])?;
                }
            }
        }
        tx.execute(
            "UPDATE device_storages SET paired_from = ?2 WHERE id = ?1",
            params![storage.id, facts.of_all()],
        )?;
        pick_what_is_there(&tx, &storage.id)?;
        let_go_of_what_is_there(&tx, &storage.id)?;
        tx.commit()?;
    }
    Ok(())
}

/// A pair as `device_games` keeps it.
struct Columns {
    relation: Option<&'static str>,
    proof: Option<&'static str>,
    whole: Option<&'static str>,
}

impl Columns {
    fn of(pair: &GamePair) -> Columns {
        let (relation, proof) = match pair.state {
            PairState::Same(proof) => (Some("same"), Some(proof.as_str())),
            PairState::OtherFormat => (Some("other-format"), None),
            PairState::OtherVersion => (Some("other-version"), None),
            PairState::Unsure => (Some("unsure"), None),
            PairState::OnlyLibrary | PairState::OnlyDevice => (None, None),
        };
        let whole = match (pair.library_whole, pair.device_whole) {
            (Whole::No, Whole::No) => Some("no-both"),
            (Whole::No, _) => Some("no-library"),
            (_, Whole::No) => Some("no-device"),
            (Whole::Yes, Whole::Yes) => Some("yes"),
            _ => None,
        };
        Columns {
            relation,
            proof,
            whole,
        }
    }
}

impl Proof {
    pub fn as_str(self) -> &'static str {
        match self {
            Proof::Full => "full",
            Proof::Declared => "declared",
            Proof::Title => "title",
            Proof::Prefix => "prefix",
        }
    }

    pub fn parse(s: &str) -> Option<Proof> {
        [Proof::Full, Proof::Declared, Proof::Title, Proof::Prefix]
            .into_iter()
            .find(|p| p.as_str() == s)
    }
}

pub(super) fn device_side(g: &KeptGame, dats: &dyn DatLookup) -> SideGame {
    let files = (g.files.iter())
        .map(|f| SideFile {
            rel_path: f.rel_path.clone(),
            role: FileRole::parse(&f.role),
            size: f.size,
            evidence: (f.evidence.as_ref()).map_or_else(Vec::new, |e| e.items.clone()),
        })
        .collect();
    let game = SideGame {
        key: g.id.clone(),
        system_id: g.system_id.clone(),
        title: g.title.clone(),
        rel_path: g.rel_path.clone(),
        kind: GameKind::parse(&g.kind),
        files,
        odd_sheet: g.odd_sheet,
        catalogue: None,
    };
    named(game, dats)
}

/// `game` with its name in the catalogue: the one that lists all its files.
fn named(mut game: SideGame, dats: &dyn DatLookup) -> SideGame {
    let Some(sums) = checksums(&game) else {
        return game;
    };
    let mut names: Option<Vec<String>> = None;
    for (crc32, size) in sums {
        let hits: Vec<String> = (dats.by_crc(&game.system_id, crc32, size).into_iter())
            .filter(|h| !h.is_bios)
            .map(|h| h.game)
            .collect();
        let left = match names {
            None => hits,
            Some(names) => names.into_iter().filter(|n| hits.contains(n)).collect(),
        };
        if left.is_empty() {
            return game;
        }
        names = Some(left);
    }
    game.catalogue = names.and_then(|names| names.into_iter().min());
    game
}

/// The library's games of `systems` that are there, with what is known of
/// their files as they are now.
pub(super) fn library_games(
    db: &LibraryDb,
    systems: &HashSet<&str>,
    dats: &dyn DatLookup,
) -> Result<Vec<SideGame>, DeviceError> {
    let mut query = db.conn().prepare(
        "SELECT id, system_id, title, rel_path, kind FROM games WHERE missing_since IS NULL
         ORDER BY rel_path, id",
    )?;
    let mut games: Vec<SideGame> = query
        .query_map([], |r| {
            Ok(SideGame {
                key: r.get(0)?,
                system_id: r.get(1)?,
                title: r.get(2)?,
                rel_path: r.get(3)?,
                kind: GameKind::parse(&r.get::<_, String>(4)?),
                files: Vec::new(),
                odd_sheet: false,
                catalogue: None,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    games.retain(|g| systems.contains(g.system_id.as_str()));
    let at: HashMap<String, usize> = (games.iter().enumerate())
        .map(|(i, g)| (g.key.clone(), i))
        .collect();
    let mut query = db.conn().prepare(
        "SELECT f.game_id, f.rel_path, f.role, f.size, f.crc32, e.evidence_json
         FROM files f LEFT JOIN file_evidence e ON e.root_id = f.root_id
           AND e.rel_path = f.rel_path AND e.size = f.size AND e.mtime_ns = f.mtime_ns
         WHERE f.missing_since IS NULL ORDER BY f.rel_path",
    )?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        let Some(i) = at.get(&r.get::<_, String>(0)?) else {
            continue;
        };
        let rel_path: String = r.get(1)?;
        let known: Option<FileEvidence> =
            (r.get::<_, Option<String>>(5)?).and_then(|e| serde_json::from_str(&e).ok());
        let mut evidence = known.map_or_else(Vec::new, |e| e.items);
        // «Comprobar la biblioteca» read it whole. Of a zip it keeps the
        // checksum of what is in it, not of the file.
        let checked = (r.get::<_, Option<String>>(4)?)
            .filter(|_| extension(&rel_path) != "zip")
            .and_then(|c| u32::from_str_radix(&c, 16).ok());
        if let Some(crc32) = checked {
            if !evidence.iter().any(|e| matches!(e, Evidence::Full { .. })) {
                evidence.push(Evidence::Full { crc32, read_at: 0 });
            }
        }
        games[*i].files.push(SideFile {
            rel_path,
            role: FileRole::parse(&r.get::<_, String>(2)?),
            size: u64::try_from(r.get::<_, i64>(3)?).unwrap_or(0),
            evidence,
        });
    }
    Ok(games.into_iter().map(|g| named(g, dats)).collect())
}

/// One file to read whole.
pub(super) struct ToRead {
    pub at: Spot,
    pub rel_path: String,
    pub root: Option<String>,
    pub size: u64,
    pub mtime_ns: i64,
    pub known: Option<FileEvidence>,
    pub only_track: bool,
}

/// «Comprobar del todo»: [`check_files`], and what it says of the pair.
pub fn check_game(
    db: &mut LibraryDb,
    device_game_id: &str,
    env: &ReadEnv,
    dats: &dyn DatLookup,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), DeviceError> {
    let device_id = check_files(db, device_game_id, env, progress)?;
    pair_games(db, &device_id, dats)
}

/// Reads both sides of one game whole. The library's is left when it is
/// not connected. `progress` has the bytes read and all. The device it is
/// of, whose games are then to be paired again.
pub fn check_files(
    db: &mut LibraryDb,
    device_game_id: &str,
    env: &ReadEnv,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<String, DeviceError> {
    check_files_with(db, device_game_id, &[], env, progress)
}

/// [`check_files`], and the games `also` of the library: what was not read
/// whole of them.
pub fn check_files_with(
    db: &mut LibraryDb,
    device_game_id: &str,
    also: &[String],
    env: &ReadEnv,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<String, DeviceError> {
    let storage_id: String = (db.conn())
        .query_row(
            "SELECT storage_id FROM device_games WHERE id = ?1 AND missing_since IS NULL",
            [device_game_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(DeviceError::NotFound)?;
    let device_id = db.device_storage(&storage_id)?.device_id;
    let (path, _) = connected(db, &storage_id, env)?;
    let game = (kept_games(db, &storage_id)?.into_iter())
        .find(|g| g.id == device_game_id)
        .ok_or(DeviceError::NotFound)?;
    let mut todo = Vec::new();
    let single = only_track(&game.system_id, game.files.iter().map(|f| &*f.rel_path));
    for f in game.files.iter().filter(|f| is_learned(&f.rel_path)) {
        todo.push(ToRead {
            at: Spot::card(&path, &f.rel_path)?,
            rel_path: f.rel_path.clone(),
            root: None,
            size: f.size,
            mtime_ns: f.mtime_ns,
            known: f.evidence.clone(),
            only_track: single,
        });
    }
    if let Some(id) = &game.game_id {
        let mut library = library_whole(db, id, env)?;
        let only = only_track(&game.system_id, library.iter().map(|t| &*t.rel_path));
        library.iter_mut().for_each(|t| t.only_track = only);
        todo.extend(library);
    }
    for id in also.iter().filter(|id| game.game_id.as_ref() != Some(id)) {
        let mut library = library_whole(db, id, env)?;
        let only = only_track(&game.system_id, library.iter().map(|t| &*t.rel_path));
        library.iter_mut().for_each(|t| t.only_track = only);
        let read = |t: &ToRead| {
            let known = t.known.iter().flat_map(|k| &k.items);
            known
                .into_iter()
                .any(|e| matches!(e, Evidence::Full { .. }))
        };
        todo.extend(library.into_iter().filter(|t| !read(t)));
    }
    let total = todo.iter().map(|t| t.size).sum();
    let mut done = 0;
    for t in todo {
        read_and_keep(db, &storage_id, &path, &game.system_id, t, env, &mut |n| {
            done += n;
            progress(done, total);
        })?;
    }
    Ok(device_id)
}

/// Reads a file of a game of `system` whole, and stores its checksum in
/// every row that has it, if the card is still the one at `path`.
pub(super) fn read_and_keep(
    db: &LibraryDb,
    storage_id: &str,
    path: &Path,
    system: &str,
    t: ToRead,
    env: &ReadEnv,
    more: &mut dyn FnMut(u64),
) -> Result<u32, DeviceError> {
    let read = read_whole(&t, env, more);
    let crc = match read {
        Ok(crc) => crc,
        Err(_) if env.cancel.load(Ordering::Relaxed) => return Err(DeviceError::Cancelled),
        Err(e) => {
            return Err(match still_there(db, storage_id, env, path)? {
                true => DeviceError::Io(e),
                false => DeviceError::Changed,
            })
        }
    };
    if !still_there(db, storage_id, env, path)? {
        return Err(DeviceError::Changed);
    }
    let crc32 = match crc {
        Evidence::Full { crc32, .. } => crc32,
        _ => 0,
    };
    note_evidence(system, t, crc)?.store(db.conn(), &Rows::Card(storage_id))?;
    Ok(crc32)
}

/// What is known of a file, to be stored.
pub(super) struct Noted {
    root: Option<String>,
    rel_path: String,
    size: i64,
    mtime_ns: i64,
    json: Option<String>,
}

/// Which rows of a file of a card: a disc of two lists has one in each game.
pub(super) enum Rows<'a> {
    /// All of this card, which takes longer the more games it has.
    Card(&'a str),
    /// The ones of these games of the card.
    Games(&'a [String]),
}

/// The checksum `full` of a file with what its kind says, for which it is
/// opened only if it was not known. Nothing is stored.
pub(super) fn note_evidence(system: &str, t: ToRead, full: Evidence) -> Result<Noted, DeviceError> {
    let mut known = match t.known.filter(FileEvidence::is_read) {
        Some(known) => known,
        None => learn_file(&t.at, system, t.size, t.mtime_ns, t.only_track)?
            .ok_or(DeviceError::Changed)?,
    };
    known.items.retain(|e| !matches!(e, Evidence::Full { .. }));
    known.items.push(full);
    Ok(Noted {
        json: evidence_json(&Some(known))?,
        size: i64::try_from(t.size).unwrap_or(i64::MAX),
        root: t.root,
        rel_path: t.rel_path,
        mtime_ns: t.mtime_ns,
    })
}

impl Noted {
    /// Stores it: of a file of the card in `rows`, if they still say that it
    /// is that one.
    pub(super) fn store(&self, conn: &Connection, rows: &Rows<'_>) -> Result<(), DeviceError> {
        let (json, rel, size, mtime) = (&self.json, &self.rel_path, self.size, self.mtime_ns);
        if let Some(root) = &self.root {
            conn.prepare_cached(
                "INSERT INTO file_evidence (root_id, rel_path, size, mtime_ns, evidence_json)
                   SELECT id, ?2, ?3, ?4, ?1 FROM roots WHERE id = ?5
                   ON CONFLICT (root_id, rel_path) DO UPDATE SET size = excluded.size,
                     mtime_ns = excluded.mtime_ns, evidence_json = excluded.evidence_json",
            )?
            .execute(params![json, rel, size, mtime, root])?;
            return Ok(());
        }
        match rows {
            Rows::Card(storage) => {
                conn.prepare_cached(
                    "UPDATE device_files SET evidence_json = ?1, evidence_from = 'read'
                       WHERE rel_path = ?2 AND size = ?3 AND mtime_ns = ?4 AND device_game_id IN
                         (SELECT id FROM device_games WHERE storage_id = ?5)",
                )?
                .execute(params![json, rel, size, mtime, storage])?;
            }
            Rows::Games(games) => {
                let mut one = conn.prepare_cached(
                    "UPDATE device_files SET evidence_json = ?1, evidence_from = 'read'
                       WHERE device_game_id = ?5 AND rel_path = ?2 AND size = ?3
                         AND mtime_ns = ?4",
                )?;
                for game in *games {
                    one.execute(params![json, rel, size, mtime, game])?;
                }
            }
        }
        Ok(())
    }
}

/// The locations that are connected, and where.
pub(super) fn connected_roots(
    db: &LibraryDb,
    env: &ReadEnv,
) -> Result<HashMap<String, PathBuf>, DeviceError> {
    let all = db.roots(env.resolver)?.into_iter();
    Ok(all.filter_map(|r| Some((r.id, r.path?))).collect())
}

/// The files of a game of the library whose location is connected.
pub(super) fn library_whole(
    db: &LibraryDb,
    id: &str,
    env: &ReadEnv,
) -> Result<Vec<ToRead>, DeviceError> {
    library_files(db, id, &connected_roots(db, env)?)
}

/// [`library_whole`], with the locations already found.
pub(super) fn library_files(
    db: &LibraryDb,
    id: &str,
    roots: &HashMap<String, PathBuf>,
) -> Result<Vec<ToRead>, DeviceError> {
    let mut query = db.conn().prepare_cached(
        "SELECT f.root_id, f.rel_path, f.size, f.mtime_ns, e.evidence_json
         FROM files f LEFT JOIN file_evidence e ON e.root_id = f.root_id
           AND e.rel_path = f.rel_path AND e.size = f.size AND e.mtime_ns = f.mtime_ns
         WHERE f.game_id = ?1 AND f.missing_since IS NULL ORDER BY f.rel_path",
    )?;
    let mut rows = query.query([id])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let (root, rel_path): (String, String) = (r.get(0)?, r.get(1)?);
        let Some(base) = roots.get(&root).filter(|_| is_learned(&rel_path)) else {
            continue;
        };
        out.push(ToRead {
            at: Spot::library(base, &rel_path)?,
            rel_path,
            root: Some(root),
            size: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
            mtime_ns: r.get(3)?,
            known: (r.get::<_, Option<String>>(4)?).and_then(|e| serde_json::from_str(&e).ok()),
            only_track: false,
        });
    }
    Ok(out)
}

/// Reads a file that is, before and after, the one that was listed.
fn read_whole(t: &ToRead, env: &ReadEnv, more: &mut dyn FnMut(u64)) -> io::Result<Evidence> {
    let as_it_was = || {
        as_listed(&t.at, t.size, t.mtime_ns)?
            .ok_or_else(|| io::Error::other("the file changed since it was listed"))
    };
    let path = as_it_was()?;
    let mut file = Counting {
        file: open_rom(&path)?,
        more,
    };
    let read = full_evidence(&mut file, unix_now(), env.cancel)?;
    as_it_was()?;
    Ok(read)
}

struct Counting<'a, R> {
    file: R,
    more: &'a mut dyn FnMut(u64),
}

impl<R: Read> Read for Counting<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(buf)?;
        (self.more)(n as u64);
        Ok(n)
    }
}

/// The user says which game of the library it is, or with `None` that it is
/// none. What the pair is, [`pair_games`] says after it.
pub fn pair_by_hand(
    db: &mut LibraryDb,
    device_game_id: &str,
    library_game: Option<&str>,
) -> Result<(), DeviceError> {
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (storage, rel_path): (String, String) = (tx.query_row(
        "SELECT storage_id, rel_path FROM device_games WHERE id = ?1",
        [device_game_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ))
    .optional()?
    .ok_or(DeviceError::NotFound)?;
    if let Some(id) = library_game {
        let there = tx
            .query_row("SELECT 1 FROM games WHERE id = ?1", [id], |_| Ok(()))
            .optional()?;
        if there.is_none() {
            return Err(DeviceError::NotFound);
        }
        // One game of the library is one of each storage.
        free_game(&tx, &storage, id)?;
    }
    said_again(&tx, &storage, &rel_path, library_game)?;
    unpick_what_was_there(&tx, device_game_id, library_game)?;
    tx.execute(
        "UPDATE device_games SET game_id = ?2, by_user = 1, proof = NULL, whole = NULL,
           facts = NULL, relation = CASE WHEN ?2 IS NULL THEN NULL ELSE 'unsure' END
         WHERE id = ?1",
        params![device_game_id, library_game],
    )?;
    tx.commit()?;
    Ok(())
}

/// The game `id` of the card is `new` from now on, which came from it, and not
/// the one it was beside. What the pair is, [`pair_games`] says after it. Once
/// it is so, doing it again changes nothing that the user said since.
pub(super) fn pass_to(
    tx: &Transaction<'_>,
    id: &str,
    beside: &BesideGame,
    new: &str,
) -> Result<(), DeviceError> {
    // An update that came into the folder of its game is no other game.
    if beside.game == new {
        return Ok(());
    }
    tx.execute(
        "UPDATE device_games SET game_id = ?2, by_user = 0, proof = NULL, whole = NULL,
           facts = NULL, relation = 'unsure' WHERE id = ?1 AND game_id = ?3",
        params![id, new, beside.game],
    )?;
    // Somebody may have compared them before this: then it is that one already.
    let is_it: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM device_games WHERE id = ?1 AND game_id = ?2)",
        [id, new],
        |r| r.get(0),
    )?;
    if is_it {
        leave_its_place(tx, &device_of(tx, id)?, beside, new)?;
    }
    Ok(())
}

/// What came of it is not in the library any more: it is beside the one of
/// before again.
pub(super) fn pass_back(
    tx: &Transaction<'_>,
    id: &str,
    beside: &BesideGame,
) -> Result<(), DeviceError> {
    let is_free: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM device_games g WHERE g.id = ?1 AND NOT EXISTS (
                          SELECT 1 FROM games o WHERE o.id = g.game_id AND o.missing_since IS NULL))
            AND EXISTS (SELECT 1 FROM games WHERE id = ?2 AND missing_since IS NULL)",
        [id, &beside.game],
        |r| r.get(0),
    )?;
    if !is_free {
        return Ok(());
    }
    // Without the user's word, the comparison says it again.
    tx.execute(
        "UPDATE device_games SET game_id = iif(?3, ?2, NULL), by_user = ?3, proof = NULL,
           whole = NULL, facts = NULL, relation = iif(?3, 'unsure', NULL) WHERE id = ?1",
        params![id, beside.game, beside.by_user],
    )?;
    take_its_place_again(tx, &device_of(tx, id)?, beside)
}

fn device_of(tx: &Transaction<'_>, id: &str) -> Result<String, DeviceError> {
    Ok(tx.query_row(
        "SELECT s.device_id FROM device_games g JOIN device_storages s ON s.id = g.storage_id
         WHERE g.id = ?1",
        [id],
        |r| r.get(0),
    )?)
}
