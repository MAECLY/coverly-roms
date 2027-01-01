//! The library database (library spec, block 3 tanda A): one library that
//! lives on this computer, its roots across volumes, a snapshot of every
//! root so it can be browsed while a drive is unplugged, and the record of
//! imports.
//!
//! Unlike the cache (ADR 0009), this is the user's own data: a corrupt or
//! newer file is **never** set aside, rebuilt or emptied (D2). The file is
//! `<platform data dir>/library/library.sqlite3` (D1), versioned with
//! `PRAGMA user_version`, opened in WAL mode so the app and the CLI share
//! it (D21), and backed up with `VACUUM INTO` before every migration and at
//! most once a day (D3).

pub mod achievements;
pub mod art_list;
pub mod art_origins;
pub mod art_store;
pub mod check;
pub mod choices_sync;
pub mod collections;
pub mod export;
pub mod ext_ids_of;
pub mod import;
pub mod integrity;
pub mod job_disks;
pub mod moves;
pub mod pins;
pub mod play;
pub mod reclaim;
pub mod roots;
mod schema;
pub mod sizes;
pub mod snapshot;
pub mod storage;
pub mod structure;
pub mod tags;
pub mod variants;

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};

pub use roots::{
    location_label, location_names, validate_name, ForbiddenDirs, Library, LocationRow, PathCheck,
    RootState, RootStatus,
};
#[cfg(feature = "test-util")]
#[doc(hidden)]
pub use roots::{set_many_per_disk_override, MANY_PER_DISK_ENV};
pub use schema::SCHEMA_VERSION;

/// How many rolling backups are kept (D3).
pub const KEEP_BACKUPS: usize = 7;
/// File name of the database inside the library dir.
pub const LIBRARY_FILE: &str = "library.sqlite3";
/// Folder of the rolling backups inside the library dir.
pub const BACKUPS_DIR: &str = "backups";

/// How long a write waits for another process holding the lock (D21).
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Why a folder cannot be a root (D10). Serialised for the UI's reasons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RootInvalid {
    /// Inside another root of the library, or contains one.
    Nested,
    /// The whole boot volume.
    SystemRoot,
    /// The user's home folder itself.
    Home,
    /// Holds (or is inside) the app's cache, data or job data folder.
    AppDir,
    /// Not an existing folder.
    NotAFolder,
}

impl RootInvalid {
    /// The wire name (`nested`, `system-root`…).
    pub fn as_str(self) -> &'static str {
        match self {
            RootInvalid::Nested => "nested",
            RootInvalid::SystemRoot => "system-root",
            RootInvalid::Home => "home",
            RootInvalid::AppDir => "app-dir",
            RootInvalid::NotAFolder => "not-a-folder",
        }
    }
}

/// A rolling backup of the database.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BackupInfo {
    /// File name inside `backups/` (`library-20261218-101500.sqlite3`).
    pub name: String,
    /// Unix seconds, from the name.
    pub created_at: i64,
    pub bytes: u64,
}

/// Why a library operation failed. No user-facing text: the CLI and the
/// app render these.
#[derive(Debug, thiserror::Error)]
pub enum LibraryDbError {
    #[error("the library database cannot be read")]
    Corrupt { newest_backup: Option<BackupInfo> },
    #[error("the library database has schema {found}, newer than this build")]
    Newer { found: i32 },
    #[error("the library database is busy")]
    Busy,
    #[error("a library already exists")]
    Exists,
    #[error("invalid library name")]
    BadName,
    #[error("that folder cannot be a library root ({})", .0.as_str())]
    RootInvalid(RootInvalid),
    #[error("that root still has games")]
    RootHasGames,
    #[error("that folder does not hold this root's games")]
    RootMismatch,
    #[error("the root cannot be found")]
    RootMissing,
    #[error("two connected volumes match the root")]
    RootAmbiguous,
    #[error("unknown layout profile `{0}`")]
    UnknownProfile(String),
    #[error("the source is inside the library")]
    SourceInsideLibrary,
    #[error("the library is inside the source")]
    LibraryInsideSource,
    #[error("the root cannot be written to")]
    RootReadOnly,
    #[error("an import into this library is already running")]
    ImportRunning,
    #[error("not found")]
    NotFound,
    /// «Actualizar ruta» on a location that is connected (A.2 D37).
    #[error("that location is already connected at {}", .path.display())]
    LocationOnline { path: std::path::PathBuf },
    /// A location that is not online (offline, missing or ambiguous):
    /// a cleanup or a write is refused (A.2 D36).
    #[error("{label} is not connected")]
    LocationOffline { label: String },
    /// A location connected at another path than the plan or the journal
    /// names (storage spec S20).
    #[error("{label} is now at {}", .path.display())]
    LocationMoved {
        label: String,
        path: std::path::PathBuf,
    },
    /// Nothing says that the disk at `path` is the one a job used (storage
    /// spec S20): it is another one, or the journal does not name it and
    /// the location is no longer in the library.
    #[error("the disk at {} may not be the one this job used", .path.display())]
    DiskUnconfirmed { path: std::path::PathBuf },
    /// A location whose folder takes no files (storage spec S12).
    #[error("{label} cannot be written to")]
    LocationReadOnly { label: String },
    /// A location an import or a move is using, or a paused one will
    /// (storage spec S26).
    #[error("an import or a move is using {label}")]
    LocationBusy { label: String },
    /// «Añadir ubicación» on a folder that holds an offline location's
    /// games (A.2 D37): update that location's path instead.
    #[error("that folder looks like location {label}")]
    LocationMatches { id: String, label: String },
    /// One location per disk (storage spec S22): `path`, on the same disk,
    /// is one already. `id` is empty when both folders were given at once
    /// (creating the library).
    #[error("{label} already has a location at {}", .path.display())]
    DiskHasLocation {
        id: String,
        label: String,
        path: std::path::PathBuf,
    },
    #[error("library database: {0}")]
    Io(String),
}

impl From<rusqlite::Error> for LibraryDbError {
    fn from(err: rusqlite::Error) -> Self {
        if let rusqlite::Error::SqliteFailure(e, _) = &err {
            match e.code {
                ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => return LibraryDbError::Busy,
                ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt => {
                    return LibraryDbError::Corrupt {
                        newest_backup: None,
                    }
                }
                _ => {}
            }
        }
        LibraryDbError::Io(err.to_string())
    }
}

impl From<std::io::Error> for LibraryDbError {
    fn from(err: std::io::Error) -> Self {
        LibraryDbError::Io(err.to_string())
    }
}

impl From<serde_json::Error> for LibraryDbError {
    fn from(err: serde_json::Error) -> Self {
        LibraryDbError::Io(err.to_string())
    }
}

/// An open library database.
pub struct LibraryDb {
    conn: Connection,
    dir: PathBuf,
}

impl std::fmt::Debug for LibraryDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibraryDb").field("dir", &self.dir).finish()
    }
}

impl LibraryDb {
    /// `<library_dir>/library.sqlite3`.
    pub fn path_in(library_dir: &Path) -> PathBuf {
        library_dir.join(LIBRARY_FILE)
    }

    /// Whether the database file exists.
    pub fn exists(library_dir: &Path) -> bool {
        Self::path_in(library_dir).is_file()
    }

    /// Opens the database, creating the folder and the file when missing.
    pub fn open(library_dir: &Path) -> Result<LibraryDb, LibraryDbError> {
        std::fs::create_dir_all(library_dir)?;
        let conn = Connection::open(Self::path_in(library_dir))?;
        Self::prepare(conn, library_dir)
    }

    /// Opens the database only when its file exists: `None` otherwise, and
    /// nothing is created (no empty file on first launch, spec §11).
    pub fn open_existing(library_dir: &Path) -> Result<Option<LibraryDb>, LibraryDbError> {
        if !Self::exists(library_dir) {
            return Ok(None);
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(Self::path_in(library_dir), flags)?;
        Self::prepare(conn, library_dir).map(Some)
    }

    /// Checks the file and brings it to [`SCHEMA_VERSION`]. A garbage or
    /// newer file is refused before anything is written to it.
    fn prepare(conn: Connection, dir: &Path) -> Result<LibraryDb, LibraryDbError> {
        let corrupt = || LibraryDbError::Corrupt {
            newest_backup: Self::backups(dir).into_iter().next(),
        };
        conn.busy_timeout(BUSY_TIMEOUT)?;
        let version: i32 = match conn.pragma_query_value(None, "user_version", |r| r.get(0)) {
            Ok(v) => v,
            Err(err) => {
                return Err(match LibraryDbError::from(err) {
                    LibraryDbError::Corrupt { .. } => corrupt(),
                    other => other,
                })
            }
        };
        if version > SCHEMA_VERSION {
            return Err(LibraryDbError::Newer { found: version });
        }
        let check: String = match conn.query_row("PRAGMA quick_check", [], |r| r.get(0)) {
            Ok(v) => v,
            Err(err) => {
                return Err(match LibraryDbError::from(err) {
                    LibraryDbError::Corrupt { .. } => corrupt(),
                    other => other,
                })
            }
        };
        if check != "ok" {
            return Err(corrupt());
        }
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let mode: String =
            conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(LibraryDbError::Io(format!("journal mode {mode}")));
        }
        let mut db = LibraryDb {
            conn,
            dir: dir.to_path_buf(),
        };
        if version < SCHEMA_VERSION {
            let has_tables: i64 = db.conn.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table'",
                [],
                |r| r.get(0),
            )?;
            if version > 0 || has_tables > 0 {
                db.backup_now()?;
            }
            db.migrate()?;
        }
        Ok(db)
    }

    /// Applies the schema steps in one write transaction. The version is
    /// read again under the lock so a racing process changes nothing.
    fn migrate(&mut self) -> Result<(), LibraryDbError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version: i32 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version == SCHEMA_VERSION {
            return Ok(());
        }
        if !(0..SCHEMA_VERSION).contains(&version) {
            return Err(LibraryDbError::Newer { found: version });
        }
        for from in version..SCHEMA_VERSION {
            let sql = schema::step(from)
                .ok_or_else(|| LibraryDbError::Io(format!("no schema step from {from}")))?;
            tx.execute_batch(sql)?;
            if from == 0 {
                let now = crate::time::now_unix();
                tx.execute(
                    "INSERT OR IGNORE INTO meta (key, value) VALUES ('created_by', ?1)",
                    [crate::VERSION],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO meta (key, value) VALUES ('created_at', ?1)",
                    [now.to_string()],
                )?;
            }
        }
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        Ok(())
    }

    /// The folder holding the database.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The raw connection (tests and read-only queries of this crate).
    #[doc(hidden)]
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    #[doc(hidden)]
    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Tests only: a shorter busy timeout.
    #[doc(hidden)]
    pub fn set_busy_timeout_ms(&mut self, ms: u64) -> Result<(), LibraryDbError> {
        self.conn.busy_timeout(Duration::from_millis(ms))?;
        Ok(())
    }

    /// A `meta` value.
    pub fn meta(&self, key: &str) -> Result<Option<String>, LibraryDbError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    /// Sets a `meta` value.
    pub fn set_meta(&mut self, key: &str, value: &str) -> Result<(), LibraryDbError> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// A consistent copy of the live database in `backups/`, then rotation.
    pub fn backup_now(&self) -> Result<BackupInfo, LibraryDbError> {
        self.backup_at(crate::time::now_unix())
    }

    /// [`Self::backup_now`] stamped `ts` (tests pin the names).
    #[doc(hidden)]
    pub fn backup_at(&self, ts: i64) -> Result<BackupInfo, LibraryDbError> {
        let dir = self.dir.join(BACKUPS_DIR);
        std::fs::create_dir_all(&dir)?;
        let stamp = backup_stamp(ts);
        let mut n = 1;
        let name = loop {
            let name = if n == 1 {
                format!("library-{stamp}.sqlite3")
            } else {
                format!("library-{stamp}-{n}.sqlite3")
            };
            if !dir.join(&name).exists() {
                break name;
            }
            n += 1;
        };
        let target = dir.join(&name);
        self.conn
            .execute("VACUUM INTO ?1", [target.to_string_lossy().as_ref()])?;
        let bytes = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
        rotate(&self.dir);
        Ok(BackupInfo {
            name,
            created_at: ts,
            bytes,
        })
    }

    /// A backup when none was taken this UTC day (D3, before the first
    /// write of the day); `None` when one exists.
    pub fn backup_daily(&self) -> Result<Option<BackupInfo>, LibraryDbError> {
        let now = crate::time::now_unix();
        let today = now.div_euclid(86_400);
        if Self::backups(&self.dir)
            .iter()
            .any(|b| b.created_at.div_euclid(86_400) == today)
        {
            return Ok(None);
        }
        self.backup_at(now).map(Some)
    }

    /// The backups in `library_dir`, newest first.
    pub fn backups(library_dir: &Path) -> Vec<BackupInfo> {
        let Ok(entries) = std::fs::read_dir(library_dir.join(BACKUPS_DIR)) else {
            return Vec::new();
        };
        let mut out: Vec<(i64, u32, BackupInfo)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let (ts, n) = parse_backup_name(&name)?;
                let bytes = e.metadata().ok().filter(|m| m.is_file())?.len();
                Some((
                    ts,
                    n,
                    BackupInfo {
                        name,
                        created_at: ts,
                        bytes,
                    },
                ))
            })
            .collect();
        out.sort_by_key(|b| std::cmp::Reverse((b.0, b.1)));
        out.into_iter().map(|(_, _, b)| b).collect()
    }

    /// The newest backup this build can open: a library that a newer
    /// Coverly brought to its own version was copied right before that.
    /// The backups are only read.
    pub fn newest_usable_backup(library_dir: &Path) -> Option<BackupInfo> {
        let folder = library_dir.join(BACKUPS_DIR);
        Self::backups(library_dir).into_iter().find(|b| {
            let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
            let Ok(conn) = Connection::open_with_flags(folder.join(&b.name), flags) else {
                return false;
            };
            let version = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i32>(0));
            let check = conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0));
            matches!(version, Ok(v) if (1..=SCHEMA_VERSION).contains(&v))
                && check.is_ok_and(|c| c == "ok")
        })
    }

    /// Puts the backup `name` in place of the database. The current file
    /// (and its `-wal`/`-shm`) is first renamed
    /// `library.sqlite3.replaced-<unix secs>`, never deleted. The caller
    /// must have dropped its own connection.
    pub fn restore(library_dir: &Path, name: &str) -> Result<LibraryDb, LibraryDbError> {
        let Some(backup) = Self::backups(library_dir)
            .into_iter()
            .find(|b| b.name == name)
        else {
            return Err(LibraryDbError::NotFound);
        };
        let source = library_dir.join(BACKUPS_DIR).join(&backup.name);
        set_aside(library_dir, crate::time::now_unix())?;
        std::fs::copy(&source, Self::path_in(library_dir))?;
        Self::open(library_dir)
    }
}

/// Renames the database file (and its `-wal`/`-shm`) of `library_dir`
/// to `library.sqlite3.replaced-<now>` (`-<n>` when taken), never
/// deleting anything; returns where the main file went, `None` when there
/// was none. The caller must have dropped its connections.
pub(crate) fn set_aside(library_dir: &Path, now: i64) -> std::io::Result<Option<PathBuf>> {
    let mut main = None;
    for suffix in ["", "-wal", "-shm"] {
        let current = library_dir.join(format!("{LIBRARY_FILE}{suffix}"));
        if current.exists() {
            let mut aside = library_dir.join(format!("{LIBRARY_FILE}{suffix}.replaced-{now}"));
            let mut n = 2;
            while aside.exists() {
                aside = library_dir.join(format!("{LIBRARY_FILE}{suffix}.replaced-{now}-{n}"));
                n += 1;
            }
            std::fs::rename(&current, &aside)?;
            if suffix.is_empty() {
                main = Some(aside);
            }
        }
    }
    Ok(main)
}

/// `(unix secs, counter)` of `library-<YYYYMMDD-HHMMSS>[-N].sqlite3`.
fn parse_backup_name(name: &str) -> Option<(i64, u32)> {
    let core = name.strip_prefix("library-")?.strip_suffix(".sqlite3")?;
    let (stamp, n) = match core.get(15..) {
        Some("") => (core, 1),
        Some(rest) => (core.get(..15)?, rest.strip_prefix('-')?.parse().ok()?),
        None => return None,
    };
    Some((parse_backup_stamp(stamp)?, n))
}

/// `YYYYMMDD-HHMMSS` (UTC) of Unix seconds `ts`.
fn backup_stamp(ts: i64) -> String {
    let time = std::time::UNIX_EPOCH + Duration::from_secs(u64::try_from(ts).unwrap_or(0));
    // `20261016T030000Z` → `20261016-030000`.
    crate::time::compact_utc(time)
        .trim_end_matches('Z')
        .replace('T', "-")
}

/// The Unix seconds of a [`backup_stamp`].
fn parse_backup_stamp(stamp: &str) -> Option<i64> {
    if stamp.len() != 15 || stamp.as_bytes()[8] != b'-' {
        return None;
    }
    let compact = format!("{}T{}Z", &stamp[..8], &stamp[9..]);
    let time = crate::time::parse_compact_utc(&compact)?;
    let secs = time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    i64::try_from(secs).ok()
}

/// Deletes the oldest backups beyond [`KEEP_BACKUPS`].
fn rotate(library_dir: &Path) {
    for old in LibraryDb::backups(library_dir)
        .into_iter()
        .skip(KEEP_BACKUPS)
    {
        let _ = std::fs::remove_file(library_dir.join(BACKUPS_DIR).join(old.name));
    }
}

/// A fresh random id (UUID v4, D22).
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Whether `id` is written as [`new_id`] writes one (a hyphenated,
/// lowercase UUID), so it can name a file.
pub(crate) fn is_new_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id)
}
