//! `gametdb.sqlite`, in the cache folder: GameTDB's own lists, kept 30
//! days (block 3.1, tanda 2 §4.3, N6). Apart from the shared cache so a
//! long import never holds the lock scans use. Nothing is downloaded
//! unless the person turned GameTDB on, one request at a time and 30
//! seconds apart, images included ([`limiter`]).

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use rusqlite::{params, Connection, OptionalExtension};

use super::fields::{validate, FieldId, FieldValue};
use super::gametdb_xml::{reduce_zip, GametdbError, GametdbGame, GametdbLimits};
use super::source::{FieldRow, SourceId};
use crate::identify::title_ids::TitleIds;
use crate::net::{Http, HttpRequest, Limiter, NetError};

pub const GAMETDB_FILE: &str = "gametdb.sqlite";
/// Schema version in this file's own `PRAGMA user_version`.
const STORE_VERSION: i32 = 1;
/// How long a list is used before it is asked for again.
pub const LIST_TTL_SECS: i64 = 30 * 24 * 60 * 60;
/// How long after a failed download the next automatic one may run.
const RETRY_SECS: i64 = 60 * 60;
/// GameTDB asks programs to wait this long between two requests.
pub const REQUEST_INTERVAL: Duration = Duration::from_secs(30);
/// The longest one list may take to arrive.
pub const LIST_TIMEOUT: Duration = Duration::from_secs(15 * 60);

const SCHEMA: &str = "
CREATE TABLE meta (
    db TEXT PRIMARY KEY,
    etag TEXT,
    fetched_at INTEGER NOT NULL DEFAULT 0,
    tried_at INTEGER NOT NULL DEFAULT 0,
    rows INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE games (
    db TEXT NOT NULL,
    id TEXT NOT NULL,
    json TEXT NOT NULL,
    PRIMARY KEY (db, id)
) WITHOUT ROWID;
";

/// System id → GameTDB list. The Wii list holds GameCube too.
const LISTS: &[(&str, &str)] = &[
    ("wii", "wiitdb"),
    ("gamecube", "wiitdb"),
    ("wiiu", "wiiutdb"),
    ("3ds", "3dstdb"),
    ("nds", "dstdb"),
    ("ps3", "ps3tdb"),
];

/// Every system with a list, for messages.
pub const GAMETDB_SYSTEMS: [&str; 6] = ["wii", "gamecube", "wiiu", "3ds", "nds", "ps3"];

/// The list that holds `system`, when GameTDB has one Coverly reads.
pub fn gametdb_db(system: &str) -> Option<&'static str> {
    LISTS.iter().find(|(s, _)| *s == system).map(|(_, d)| *d)
}

/// The one queue to GameTDB of this process: lists and images share it.
pub fn limiter() -> Arc<Limiter> {
    static ONE: OnceLock<Arc<Limiter>> = OnceLock::new();
    Arc::clone(ONE.get_or_init(|| Limiter::new(1, REQUEST_INTERVAL)))
}

/// [`limiter`], unless `base` is a server on this computer (tests).
pub fn limiter_for(base: &str) -> Arc<Limiter> {
    if base.starts_with("http://127.0.0.1:") {
        return Limiter::new(1, Duration::ZERO);
    }
    limiter()
}

/// The ids to look `ids` up with, in GameTDB's form, best first: ID6 or
/// ID4 for Nintendo, `BLUS30443` for PS3.
pub fn gametdb_ids(system: &str, ids: &TitleIds) -> Vec<String> {
    let mut out = Vec::new();
    for serial in &ids.serials {
        let id = match system {
            "wii" | "gamecube" | "wiiu" | "nds" => serial.clone(),
            // `CTR-P-BP4J`, `KTR-P-…`: the four characters after the kind.
            "3ds" => serial.rsplit('-').next().unwrap_or_default().to_string(),
            "ps3" => serial.replace('-', ""),
            _ => continue,
        };
        let fits = matches!(id.len(), 4 | 6 | 9) && id.bytes().all(|b| b.is_ascii_alphanumeric());
        let id = id.to_ascii_uppercase();
        if fits && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// Whether `system`'s images are filed under a longer code than `ids`
/// hold, so only the list can say which (Wii U product codes, WADs).
pub fn needs_list(system: &str, ids: &TitleIds) -> bool {
    matches!(gametdb_db(system), Some("wiitdb" | "wiiutdb"))
        && gametdb_ids(system, ids)
            .first()
            .is_some_and(|i| i.len() == 4)
}

/// What [`GametdbStore::ensure`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreStatus {
    /// The list is recent: nothing was asked.
    Fresh,
    /// Asked; it has not changed.
    NotModified,
    /// Downloaded, with this many games.
    Updated(usize),
    /// The last download failed a moment ago; the old rows (if any) serve.
    Waiting,
}

/// One list as `coverly catalog gametdb status` prints it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListInfo {
    pub db: String,
    pub rows: u64,
    /// Unix seconds.
    pub fetched_at: i64,
}

pub struct GametdbStore {
    conn: Mutex<Connection>,
    base: String,
    limiter: Arc<Limiter>,
}

/// The lists with the client that may download them.
#[derive(Clone, Copy)]
pub struct GametdbLists<'a> {
    pub store: &'a GametdbStore,
    pub http: &'a dyn Http,
}

impl GametdbStore {
    /// Opens (creating) the lists of `cache_dir`, downloaded from `base`.
    pub fn open(cache_dir: &Path, base: &str) -> Result<GametdbStore, GametdbError> {
        GametdbStore::with(cache_dir, base, limiter_for(base))
    }

    /// [`open`](Self::open) with its own queue (tests).
    pub fn with(
        cache_dir: &Path,
        base: &str,
        limiter: Arc<Limiter>,
    ) -> Result<GametdbStore, GametdbError> {
        std::fs::create_dir_all(cache_dir).map_err(|e| GametdbError::Io(e.to_string()))?;
        let path = cache_dir.join(GAMETDB_FILE);
        let conn = match open_db(&path) {
            Ok(c) => c,
            // It is a cache: a file that cannot be read is made again.
            Err(e) if crate::catalog::store::is_unusable(&e) => {
                for p in files(&path) {
                    let _ = std::fs::remove_file(p);
                }
                open_db(&path)?
            }
            Err(e) => return Err(e.into()),
        };
        Ok(GametdbStore {
            conn: Mutex::new(conn),
            base: base.trim_end_matches('/').to_string(),
            limiter,
        })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Downloads the list of `system` when there is none or it is 30 days
    /// old (`force`: now). A failed import keeps the old rows.
    pub fn ensure(
        &self,
        http: &dyn Http,
        system: &str,
        now: i64,
        force: bool,
    ) -> Result<StoreStatus, GametdbError> {
        self.ensure_unless(http, system, now, force, LIST_TIMEOUT, &|| false)
    }

    /// [`ensure`](Self::ensure), given up with [`GametdbError::Stopped`]
    /// soon after `stop` says so, while waiting or downloading. The wait
    /// for a turn and the download take at most `within` each.
    pub fn ensure_unless(
        &self,
        http: &dyn Http,
        system: &str,
        now: i64,
        force: bool,
        within: Duration,
        stop: &dyn Fn() -> bool,
    ) -> Result<StoreStatus, GametdbError> {
        let db = gametdb_db(system).ok_or(GametdbError::NoList)?;
        let (etag, fetched_at, tried_at, rows) = self.meta(db)?;
        // A clock set back must not keep a list for ever.
        let recent = |at: i64, ttl: i64| (0..ttl).contains(&(now - at));
        if !force {
            if rows > 0 && recent(fetched_at, LIST_TTL_SECS) {
                return Ok(StoreStatus::Fresh);
            }
            if recent(tried_at, RETRY_SECS) {
                return Ok(StoreStatus::Waiting);
            }
        }
        let limits = GametdbLimits::default();
        // One attempt: a repeat would skip the queue of this host.
        let req = HttpRequest::get(format!("{}/{db}.zip", self.base))
            .same_host_redirects()
            .single_attempt()
            .timeout(within)
            .max_bytes(limits.max_packed)
            .if_none_match(etag.filter(|_| rows > 0));
        let mut body = Vec::new();
        let resp = {
            let since = Instant::now();
            let turn = self
                .limiter
                .acquire_unless(&|| stop() || since.elapsed() > within);
            let _turn = turn.ok_or(GametdbError::Stopped)?;
            self.note_try(db, now)?;
            http.get_stream(&req, &mut |_, from| {
                let mut chunk = [0; 16 * 1024];
                loop {
                    if stop() {
                        return Err(NetError::Timeout);
                    }
                    match from.read(&mut chunk) {
                        Ok(0) => return Ok(()),
                        Ok(n) => body.extend_from_slice(&chunk[..n]),
                        Err(e) => return Err(NetError::Offline(e.to_string())),
                    }
                }
            })
        };
        if resp.is_err() && stop() {
            // The person's stop is not a failure of GameTDB to wait for.
            self.note_try(db, tried_at)?;
            return Err(GametdbError::Stopped);
        }
        let resp = resp?;
        match resp.status {
            304 => {
                self.conn().execute(
                    "UPDATE meta SET fetched_at = ?2 WHERE db = ?1",
                    params![db, now],
                )?;
                Ok(StoreStatus::NotModified)
            }
            200..=299 => self
                .import(db, Cursor::new(body), &limits, resp.etag, now)
                .map(StoreStatus::Updated),
            status => Err(NetError::Status {
                status,
                url: req.url,
            }
            .into()),
        }
    }

    /// Remembers when the list of `db` was last asked for.
    fn note_try(&self, db: &str, at: i64) -> Result<(), GametdbError> {
        self.conn().execute(
            "INSERT INTO meta (db, tried_at) VALUES (?1, ?2)
             ON CONFLICT(db) DO UPDATE SET tried_at = ?2",
            params![db, at],
        )?;
        Ok(())
    }

    /// Replaces the rows of `db` by the list in `zip`, or changes nothing.
    fn import(
        &self,
        db: &str,
        zip: impl Read + std::io::Seek,
        limits: &GametdbLimits,
        etag: Option<String>,
        now: i64,
    ) -> Result<usize, GametdbError> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM games WHERE db = ?1", [db])?;
        let games = {
            let mut put =
                tx.prepare("INSERT OR REPLACE INTO games (db, id, json) VALUES (?1, ?2, ?3)")?;
            reduce_zip(zip, limits, &mut |g| {
                let json =
                    serde_json::to_string(&g).map_err(|e| GametdbError::Io(e.to_string()))?;
                put.execute(params![db, g.id, json])?;
                Ok(())
            })?
        };
        if games == 0 {
            // An empty answer is a fault, not «GameTDB has no games».
            return Err(GametdbError::Xml("the list is empty".into()));
        }
        tx.execute(
            "UPDATE meta SET etag = ?2, fetched_at = ?3, rows = ?4 WHERE db = ?1",
            params![db, etag, now, games as i64],
        )?;
        tx.commit()?;
        Ok(games)
    }

    fn meta(&self, db: &str) -> Result<(Option<String>, i64, i64, i64), GametdbError> {
        Ok(self
            .conn()
            .query_row(
                "SELECT etag, fetched_at, tried_at, rows FROM meta WHERE db = ?1",
                [db],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .unwrap_or_default())
    }

    /// The game with one of `ids`, from the lists already here. A
    /// four-character code finds its six-character game when only one
    /// game has it.
    pub fn lookup(&self, system: &str, ids: &TitleIds) -> Option<GametdbGame> {
        let db = gametdb_db(system)?;
        let conn = self.conn();
        gametdb_ids(system, ids).iter().find_map(|id| {
            let exact: Option<String> = conn
                .query_row(
                    "SELECT json FROM games WHERE db = ?1 AND id = ?2",
                    params![db, id],
                    |r| r.get(0),
                )
                .optional()
                .ok()?;
            let json = match exact {
                Some(j) => j,
                // ID4 of a product code or a WAD: `ARDE` → `ARDE01`.
                None if id.len() == 4 => {
                    let mut stmt = conn
                        .prepare_cached(
                            "SELECT json FROM games WHERE db = ?1 AND id > ?2 AND id < ?3 LIMIT 2",
                        )
                        .ok()?;
                    // Ids are upper-case letters and digits: `[` is past them.
                    let found: Vec<String> = stmt
                        .query_map(params![db, id, format!("{id}[")], |r| r.get(0))
                        .ok()?
                        .collect::<Result<_, _>>()
                        .ok()?;
                    let [one] = found.as_slice() else {
                        return None;
                    };
                    one.clone()
                }
                None => return None,
            };
            serde_json::from_str(&json).ok()
        })
    }

    /// The lists downloaded, by name.
    pub fn status(&self) -> Result<Vec<ListInfo>, GametdbError> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT db, rows, fetched_at FROM meta WHERE rows > 0 ORDER BY db")?;
        let rows = stmt.query_map([], |r| {
            Ok(ListInfo {
                db: r.get(0)?,
                rows: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                fetched_at: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Deletes the list of `system`, or every list.
    pub fn remove(&self, system: Option<&str>) -> Result<(), GametdbError> {
        let conn = self.conn();
        match system {
            Some(s) => {
                let db = gametdb_db(s).ok_or(GametdbError::NoList)?;
                conn.execute("DELETE FROM games WHERE db = ?1", [db])?;
                conn.execute("DELETE FROM meta WHERE db = ?1", [db])?;
            }
            None => conn.execute_batch("DELETE FROM games; DELETE FROM meta;")?,
        }
        conn.execute_batch("VACUUM")?;
        Ok(())
    }
}

fn files(path: &Path) -> [PathBuf; 3] {
    let with = |tail: &str| {
        let mut s = path.as_os_str().to_owned();
        s.push(tail);
        PathBuf::from(s)
    };
    [path.to_path_buf(), with("-wal"), with("-shm")]
}

fn open_db(path: &Path) -> rusqlite::Result<Connection> {
    let mut conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    match tx.pragma_query_value(None, "user_version", |r| r.get::<_, i32>(0))? {
        STORE_VERSION => {}
        0 => {
            tx.execute_batch(SCHEMA)?;
            tx.pragma_update(None, "user_version", STORE_VERSION)?;
        }
        // Another version's file: made again by the caller.
        _ => return Err(rusqlite::Error::InvalidQuery),
    }
    tx.query_row("SELECT count(*) FROM meta", [], |r| r.get::<_, i64>(0))?;
    tx.commit()?;
    Ok(conn)
}

/// `(region name, release qualifier)` of a GameTDB region.
fn region_of(region: &str) -> Option<(&'static str, &'static str)> {
    Some(match region.trim() {
        "NTSC-U" => ("usa", "us"),
        "PAL" => ("europe", "eu"),
        "NTSC-J" => ("japan", "jp"),
        "NTSC-K" => ("korea", "kr"),
        _ => return None,
    })
}

/// The sheet rows of one game (source `gametdb`). A value that does not
/// fit its field is dropped.
pub fn rows_from_game(g: &GametdbGame, now: i64) -> Vec<FieldRow> {
    let mut out = Vec::new();
    let mut push = |field: FieldId, q: &str, v: Option<FieldValue>| {
        if let Some(v) = v.and_then(|v| validate(field, q, v).ok()) {
            out.push(FieldRow::new(field, q, SourceId::Gametdb, v, now));
        }
    };
    let text = |s: &str| FieldValue::Text { text: s.into() };
    let list = |items: Vec<String>| (!items.is_empty()).then_some(FieldValue::List { items });
    let title = g
        .names
        .iter()
        .find(|(l, _)| l == "EN")
        .or_else(|| g.names.first());
    push(FieldId::Title, "", title.map(|(_, t)| text(t)));
    push(
        FieldId::Developer,
        "",
        list(g.developer.iter().cloned().collect()),
    );
    push(
        FieldId::Publisher,
        "",
        list(g.publisher.iter().cloned().collect()),
    );
    let region = g.region.as_deref().and_then(region_of);
    push(
        FieldId::ReleaseDate,
        region.map_or("", |(_, q)| q),
        g.date.map(|date| FieldValue::Date { date }),
    );
    push(FieldId::Genres, "", list(g.genres.clone()));
    push(
        FieldId::Players,
        "",
        g.players.map(|max| FieldValue::Players { min: 1, max }),
    );
    if let Some((org, value)) = &g.rating {
        push(
            FieldId::AgeRating,
            &org.to_ascii_lowercase(),
            Some(text(value)),
        );
    }
    // `ZHCN` and `ZHTW` are both Chinese; the rest are ISO 639-1 already.
    let langs = g
        .languages
        .iter()
        .filter_map(|l| l.get(..2))
        .map(str::to_ascii_lowercase)
        .collect();
    push(FieldId::Language, "", list(langs));
    push(
        FieldId::Region,
        "",
        region.and_then(|(name, _)| list(vec![name.into()])),
    );
    out
}
