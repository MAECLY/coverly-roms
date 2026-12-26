//! What is known of each file of a card and of the library, learned a few
//! bytes at a time and once (devices spec V12, V15, V16, V47).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use rusqlite::{params, OptionalExtension, TransactionBehavior};

use super::dates::{is_doubtful, unchanged};
use super::evidence::{cheap_evidence, Evidence, FileEvidence};
use super::kept::{evidence_json, kept_games, KeptGame};
use super::read::{connected, still_there, unix_now, ReadEnv};
use super::whole::{extension, looks_whole, reads_disc};
use super::{is_left_out, DeviceError, Spot};
use crate::cache::mtime_ns;
use crate::consoles::open_rom;
use crate::identify::sniff::FileAt;
use crate::library::LibraryDb;
use crate::scan::multifile::is_list_extension;

/// Files of a card that are read again although nothing changed, to notice
/// that their dates do not tell the truth.
pub const PROBES: usize = 32;
/// What was learned is written this often.
const BATCH: usize = 64;
const EVERY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gathered {
    /// Files opened.
    pub read: usize,
    /// Files to open that the stop left for the next call.
    pub left: usize,
}

/// What one read of the contents went past already, in as many calls as it
/// takes: none of them starts again at a file that cannot be read.
#[derive(Debug, Default)]
pub struct Passed {
    /// The location of the library, or none for the card, and the path.
    past: HashSet<(Option<String>, String)>,
    /// Files of the card that could not be read.
    pub unread: BTreeSet<String>,
    /// The same of the library.
    pub unread_library: BTreeSet<String>,
}

impl Passed {
    fn has(&self, t: &Todo) -> bool {
        self.past.contains(&t.key())
    }

    /// Goes past `t`, which was opened or could not be.
    fn add(&mut self, t: &Todo, found: &io::Result<Option<FileEvidence>>) {
        let (root, rel_path) = t.key();
        match (found, &root) {
            (Ok(Some(_)), _) => {}
            (_, None) => {
                self.unread.insert(rel_path.clone());
            }
            // It changed since the library was scanned, or its disk left.
            (Ok(None), Some(_)) => {}
            (Err(e), Some(_)) if e.kind() == io::ErrorKind::NotFound => {}
            (Err(_), Some(_)) => {
                self.unread_library.insert(rel_path.clone());
            }
        }
        self.past.insert((root, rel_path));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    /// Only what is new, changed or doubtful.
    Changed,
    /// «Read everything again».
    All,
}

/// One file to open.
#[derive(Clone)]
struct Todo {
    at: Spot,
    system: String,
    size: u64,
    mtime_ns: i64,
    only_track: bool,
    /// What the scan keeps in its row.
    memory: Vec<Evidence>,
    /// What it said the last time, to see that it says the same.
    said: Option<Vec<Evidence>>,
    /// The card's own file said it, and the first bytes prove all of it: a
    /// checksum of the whole file stays the other computer's (spec V47).
    from_card: bool,
    rows: Vec<Row>,
}

impl Todo {
    fn key(&self) -> (Option<String>, String) {
        match self.rows.first() {
            Some(Row::Card { rel_path, .. }) => (None, rel_path.clone()),
            Some(Row::Library { root, rel_path }) => (Some(root.clone()), rel_path.clone()),
            None => (None, String::new()),
        }
    }
}

#[derive(Clone)]
enum Row {
    Card { game: String, rel_path: String },
    Library { root: String, rel_path: String },
}

/// The connection of each storage whose files were probed already.
static PROBED: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

fn probed(storage: &str, seed: u64) -> bool {
    let all = PROBED.lock().unwrap_or_else(PoisonError::into_inner);
    all.as_ref().and_then(|all| all.get(storage)) == Some(&seed)
}

/// Drops what is known of the files of a storage, for the next read to
/// learn it all again.
pub fn forget_evidence(db: &mut LibraryDb, storage_id: &str) -> Result<(), DeviceError> {
    db.conn().execute(
        "UPDATE device_files SET evidence_json = NULL, evidence_from = 'read' WHERE device_game_id IN
           (SELECT id FROM device_games WHERE storage_id = ?1)",
        [storage_id],
    )?;
    Ok(())
}

/// Opens the files of a storage that nothing is known of, and [`PROBES`]
/// more at random once per `seed` (one per connection); then the ones of
/// the library in the same systems. If one of those says something else
/// than the last time, nothing stored of that card counts and all of it is
/// read. It stops when `env.cancel` says so, and goes on at the next call
/// with the same `passed`.
pub fn gather_evidence(
    db: &mut LibraryDb,
    storage_id: &str,
    again: Again,
    seed: u64,
    env: &ReadEnv,
    passed: &mut Passed,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Gathered, DeviceError> {
    let (path, _) = connected(db, storage_id, env)?;
    let mut card = card_files(db, storage_id, &path)?;
    let mut library = library_files(db, storage_id, env)?;
    library.retain(|t| !passed.has(t));
    let mut probes = match again {
        Again::All => {
            forget_all_but_memory(db, &card)?;
            card.iter_mut().for_each(|t| t.said = None);
            Vec::new()
        }
        Again::Changed if probed(storage_id, seed) => Vec::new(),
        Again::Changed => pick(&card, seed),
    };
    probes.retain(|i| !passed.has(&card[*i]));
    let mut pass = Pass {
        db,
        storage_id,
        env,
        path: &path,
        learned: Vec::new(),
        since: Instant::now(),
        read: 0,
    };
    let mut done = 0;
    let is_new = |t: &&Todo, passed: &Passed| t.said.is_none() && !passed.has(t);
    let news = card.iter().filter(|t| is_new(t, passed)).count();
    let mut total = probes.len() + news + library.len();
    let mut liar = false;
    for i in probes {
        if pass.stopped() {
            return pass.end(total - done);
        }
        let probe = &card[i];
        let found = pass.open(probe);
        passed.add(probe, &found);
        if let Ok(Some(found)) = found {
            if probe.said.as_ref() != Some(&found.items) {
                liar = true;
                break;
            }
            pass.confirm(probe)?;
        }
        done += 1;
        progress(done, total);
    }
    if liar {
        // It may be that the card is another one by now.
        pass.flush()?;
        forget_evidence(pass.db, storage_id)?;
        for t in &mut card {
            t.said = None;
            t.memory.clear();
        }
        passed.past.clear();
        total = done + card.len() + library.len();
    }
    {
        let mut all = PROBED.lock().unwrap_or_else(PoisonError::into_inner);
        all.get_or_insert_default()
            .insert(storage_id.to_string(), seed);
    }

    let todo: Vec<&Todo> = (card.iter().filter(|t| is_new(t, passed)))
        .chain(&library)
        .collect();
    let mut left = todo.len();
    for t in todo {
        if pass.stopped() {
            break;
        }
        // One that cannot be read now stays unknown.
        let found = pass.open(t);
        passed.add(t, &found);
        if let Ok(Some(found)) = found {
            pass.learn(t, found)?;
        }
        left -= 1;
        done += 1;
        progress(done, total);
    }
    pass.end(left)
}

struct Pass<'a> {
    db: &'a mut LibraryDb,
    storage_id: &'a str,
    env: &'a ReadEnv<'a>,
    path: &'a Path,
    learned: Vec<(Vec<Row>, FileEvidence, (u64, i64))>,
    since: Instant,
    read: usize,
}

impl Pass<'_> {
    fn stopped(&self) -> bool {
        self.env.cancel.load(Ordering::Relaxed)
    }

    fn open(&mut self, t: &Todo) -> io::Result<Option<FileEvidence>> {
        let found = learn_file(&t.at, &t.system, t.size, t.mtime_ns, t.only_track);
        if matches!(found, Ok(Some(_))) {
            self.read += 1;
        }
        found
    }

    /// What the card's own file said of `t` was read here now.
    fn confirm(&self, t: &Todo) -> Result<(), DeviceError> {
        for row in t.rows.iter().filter(|_| t.from_card) {
            if let Row::Card { game, rel_path } = row {
                self.db.conn().execute(
                    "UPDATE device_files SET evidence_from = 'read'
                     WHERE device_game_id = ?1 AND rel_path = ?2",
                    [game, rel_path],
                )?;
            }
        }
        Ok(())
    }

    fn learn(&mut self, t: &Todo, mut found: FileEvidence) -> Result<(), DeviceError> {
        found.items.extend(t.memory.iter().cloned());
        found.items.extend(self.left_whole(t, found.at)?);
        self.learned
            .push((t.rows.clone(), found, (t.size, t.mtime_ns)));
        if self.learned.len() >= BATCH || self.since.elapsed() >= EVERY {
            self.flush()?;
        }
        Ok(())
    }

    /// The checksum of a file that Coverly left on the card, that it read back
    /// whole. Without it nothing says that a game taken out of an archive is
    /// the one that the archive lists.
    fn left_whole(&self, t: &Todo, read_at: i64) -> Result<Option<Evidence>, DeviceError> {
        let Some(Row::Card { rel_path, .. }) = t.rows.first() else {
            return Ok(None);
        };
        let size = i64::try_from(t.size).unwrap_or(i64::MAX);
        let crc32: Option<String> = (self.db.conn())
            .prepare_cached(
                "SELECT crc32 FROM device_left WHERE storage_id = ?1 AND rel_path = ?2
                   AND size = ?3 AND mtime_ns = ?4 AND verified = 1",
            )?
            .query_row(params![self.storage_id, rel_path, size, t.mtime_ns], |r| {
                r.get(0)
            })
            .optional()?;
        let crc32 = crc32.and_then(|c| u32::from_str_radix(&c, 16).ok());
        Ok(crc32.map(|crc32| Evidence::Full { crc32, read_at }))
    }

    /// Writes what was learned, if the card is still the one it is of.
    fn flush(&mut self) -> Result<(), DeviceError> {
        self.since = Instant::now();
        if !still_there(self.db, self.storage_id, self.env, self.path)? {
            return Err(DeviceError::Changed);
        }
        let tx = self
            .db
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut card = tx.prepare_cached(
                "UPDATE device_files SET evidence_json = ?3, evidence_from = 'read'
                 WHERE device_game_id = ?1 AND rel_path = ?2 AND size = ?4 AND mtime_ns = ?5",
            )?;
            // The location may have been removed in the meantime.
            let mut library = tx.prepare_cached(
                "INSERT INTO file_evidence (root_id, rel_path, evidence_json, size, mtime_ns)
                 SELECT id, ?2, ?3, ?4, ?5 FROM roots WHERE id = ?1
                 ON CONFLICT (root_id, rel_path) DO UPDATE SET size = excluded.size,
                   mtime_ns = excluded.mtime_ns, evidence_json = excluded.evidence_json",
            )?;
            for (rows, evidence, (size, mtime)) in self.learned.drain(..) {
                let json = evidence_json(&Some(evidence))?;
                let size = i64::try_from(size).unwrap_or(i64::MAX);
                for row in rows {
                    match row {
                        Row::Card { game, rel_path } => {
                            card.execute(params![game, rel_path, json, size, mtime])?
                        }
                        Row::Library { root, rel_path } => {
                            library.execute(params![root, rel_path, json, size, mtime])?
                        }
                    };
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    fn end(mut self, left: usize) -> Result<Gathered, DeviceError> {
        self.flush()?;
        self.db.conn().execute(
            "DELETE FROM file_evidence WHERE NOT EXISTS (SELECT 1 FROM files f
               WHERE f.root_id = file_evidence.root_id AND f.rel_path = file_evidence.rel_path)",
            [],
        )?;
        Ok(Gathered {
            read: self.read,
            left,
        })
    }
}

/// The path to open, if what is at `spot` has this size and date.
pub(super) fn as_listed(spot: &Spot, size: u64, date: i64) -> io::Result<Option<PathBuf>> {
    let (path, meta) = spot.file()?;
    let same =
        meta.is_file() && meta.len() == size && unchanged(date, mtime_ns(meta.modified()?), None);
    Ok(same.then_some(path))
}

/// Reads the few bytes that say what the file at `spot` is. `None` when it
/// is not the one that was listed any more.
pub(super) fn learn_file(
    spot: &Spot,
    system: &str,
    size: u64,
    date: i64,
    only_track: bool,
) -> io::Result<Option<FileEvidence>> {
    let Some(path) = as_listed(spot, size, date)? else {
        return Ok(None);
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let at = unix_now();
    let mut file = FileAt(open_rom(&path)?);
    let mut items = cheap_evidence(system, &name, &mut file, size)?;
    let whole = looks_whole(system, &name, &mut file, size, only_track)?;
    items.extend(whole.map(|yes| Evidence::Whole { yes }));
    Ok(Some(FileEvidence {
        at,
        settled: false,
        items,
    }))
}

/// Whether the files of a game have only one track of a disc.
pub(super) fn only_track<'a>(system: &str, names: impl Iterator<Item = &'a str>) -> bool {
    names.filter(|n| reads_disc(system, &extension(n))).count() == 1
}

/// Nothing is learned of a sheet but its names, which the scan reads.
pub(super) fn is_learned(rel_path: &str) -> bool {
    let name = rel_path.rsplit('/').next().unwrap_or_default();
    !is_list_extension(&extension(name)) && !is_left_out(rel_path)
}

/// The files of the games of a storage, each one once.
fn card_files(db: &LibraryDb, storage_id: &str, path: &Path) -> Result<Vec<Todo>, DeviceError> {
    let games: Vec<KeptGame> = (kept_games(db, storage_id)?.into_iter())
        .filter(|g| g.missing_since.is_none())
        .collect();
    let mut at: HashMap<&str, usize> = HashMap::new();
    let mut out: Vec<Todo> = Vec::new();
    for g in &games {
        let only_track = only_track(&g.system_id, g.files.iter().map(|f| f.rel_path.as_str()));
        for f in g.files.iter().filter(|f| is_learned(&f.rel_path)) {
            let row = Row::Card {
                game: g.id.clone(),
                rel_path: f.rel_path.clone(),
            };
            if let Some(i) = at.get(f.rel_path.as_str()) {
                out[*i].rows.push(row);
                continue;
            }
            let known = f.evidence.as_ref();
            let has_full = (known.into_iter().flat_map(|e| &e.items))
                .any(|e| matches!(e, Evidence::Full { .. }));
            let (memory, said): (Vec<_>, Vec<_>) = (known.into_iter().flat_map(|e| &e.items))
                .filter(|e| !matches!(e, Evidence::Full { .. }))
                .cloned()
                .partition(Evidence::is_memory);
            at.insert(&f.rel_path, out.len());
            out.push(Todo {
                at: Spot::card(path, &f.rel_path)?,
                system: g.system_id.clone(),
                size: f.size,
                mtime_ns: f.mtime_ns,
                only_track,
                memory,
                said: (!said.is_empty()).then_some(said),
                from_card: f.from_card && !has_full,
                rows: vec![row],
            });
        }
    }
    Ok(out)
}

/// The files of the library to read: the ones of the systems of the storage
/// that are connected, and of which nothing is known as they are now.
fn library_files(
    db: &LibraryDb,
    storage_id: &str,
    env: &ReadEnv,
) -> Result<Vec<Todo>, DeviceError> {
    let roots: HashMap<String, PathBuf> = (db.roots(env.resolver)?.into_iter())
        .filter_map(|r| Some((r.id, r.path?)))
        .collect();
    let mut query = db.conn().prepare(
        "SELECT f.game_id, f.root_id, g.system_id, f.rel_path, f.size, f.mtime_ns, e.evidence_json
         FROM files f JOIN games g ON g.id = f.game_id
         LEFT JOIN file_evidence e ON e.root_id = f.root_id AND e.rel_path = f.rel_path
           AND e.size = f.size AND e.mtime_ns = f.mtime_ns
         WHERE f.missing_since IS NULL AND g.missing_since IS NULL AND g.system_id IN
           (SELECT system_id FROM device_games WHERE storage_id = ?1 AND missing_since IS NULL)
         ORDER BY g.system_id, f.game_id, f.rel_path",
    )?;
    let rows = query.query_map([storage_id], |r| {
        Ok((
            (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
            (r.get::<_, String>(2)?, r.get::<_, String>(3)?),
            (r.get::<_, i64>(4)?, r.get::<_, i64>(5)?),
            r.get::<_, Option<String>>(6)?,
        ))
    })?;
    let mut games: Vec<(String, Vec<Todo>, Vec<String>)> = Vec::new();
    for row in rows {
        let ((game, root), (system, rel_path), (size, mtime_ns), evidence) = row?;
        if games.last().is_none_or(|(id, ..)| *id != game) {
            games.push((game, Vec::new(), Vec::new()));
        }
        let Some((_, todo, names)) = games.last_mut() else {
            continue;
        };
        names.push(rel_path.clone());
        let known: Option<FileEvidence> = evidence.and_then(|e| serde_json::from_str(&e).ok());
        let known = known.is_some_and(|e| {
            e.is_read() && !is_doubtful(mtime_ns, e.at.saturating_mul(1_000_000_000))
        });
        let Some(base) = roots.get(&root).filter(|_| !known && is_learned(&rel_path)) else {
            continue;
        };
        todo.push(Todo {
            at: Spot::library(base, &rel_path)?,
            system,
            size: u64::try_from(size).unwrap_or(0),
            mtime_ns,
            only_track: false,
            memory: Vec::new(),
            said: None,
            from_card: false,
            rows: vec![Row::Library { root, rel_path }],
        });
    }
    Ok((games.into_iter())
        .flat_map(|(_, mut todo, names)| {
            for t in &mut todo {
                t.only_track = only_track(&t.system, names.iter().map(String::as_str));
            }
            todo
        })
        .collect())
}

/// Leaves only what the scan of a moment ago learned.
fn forget_all_but_memory(db: &mut LibraryDb, card: &[Todo]) -> Result<(), DeviceError> {
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    {
        let mut update = tx.prepare(
            "UPDATE device_files SET evidence_json = ?3, evidence_from = 'read'
             WHERE device_game_id = ?1 AND rel_path = ?2",
        )?;
        for t in card.iter().filter(|t| t.said.is_some()) {
            let memory = (!t.memory.is_empty()).then(|| FileEvidence {
                items: t.memory.clone(),
                ..FileEvidence::default()
            });
            let json = evidence_json(&memory)?;
            for row in &t.rows {
                if let Row::Card { game, rel_path } = row {
                    update.execute(params![game, rel_path, json])?;
                }
            }
        }
    }
    tx.commit()?;
    Ok(())
}

/// [`PROBES`] of the files something is known of, at random.
fn pick(card: &[Todo], seed: u64) -> Vec<usize> {
    let known: Vec<usize> = (card.iter().enumerate())
        .filter(|(_, t)| t.said.is_some())
        .map(|(i, _)| i)
        .collect();
    if known.len() <= PROBES {
        return known;
    }
    let mut out = HashSet::new();
    let mut x = seed;
    while out.len() < PROBES {
        // SplitMix64.
        x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        out.insert(known[(z % known.len() as u64) as usize]);
    }
    let mut out: Vec<usize> = out.into_iter().collect();
    out.sort_unstable();
    out
}
