//! «Copia de la biblioteca» (tanda D spec T19–T24): the whole library as
//! one portable `.coverly-library` file, and its import into a new or
//! empty library with a preview and the locations re-bound by volume.
//!
//! The file is a zip with exactly `manifest.json`, `library.sqlite3` (a
//! `VACUUM INTO` snapshot) and `art/<aa>/<sha1>.<ext>` for the stored
//! images the library uses. Nothing is read in any location: no game
//! file, no console key or licence ever goes in, and provider credentials
//! live only in the keychain.

use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use super::art_store::{self, ART_DIR};
use super::collections::exchange::{write_atomic_with, AtomicWriteError};
use super::{
    set_aside, ForbiddenDirs, LibraryDb, LibraryDbError, LocationRow, RootState, LIBRARY_FILE,
    SCHEMA_VERSION,
};
use crate::devices::{travel, DeviceError};
use crate::paths::is_plain_name;
use crate::volumes::VolumeResolver;

/// The file extension, without the dot.
pub const EXPORT_EXT: &str = "coverly-library";
/// `manifest.format`.
pub const EXPORT_FORMAT: &str = "coverly-library";
/// `manifest.version`: the shape of the file, not of the database.
pub const EXPORT_VERSION: u32 = 1;
/// Most entries an import opens.
pub const MAX_EXPORT_ENTRIES: usize = 200_000;
/// Largest archive, and most bytes inflated from one (the art store cap
/// plus room for the database).
pub const MAX_EXPORT_BYTES: u64 = 2 * 1024 * 1024 * 1024 + 64 * 1024 * 1024;
/// Largest `manifest.json`: room for [`MAX_EXPORT_ENTRIES`] images of
/// about 180 bytes each and the locations.
pub const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
/// Largest inflated/compressed ratio of one entry (a zip bomb is refused).
pub const MAX_RATIO: u64 = 100;

pub(crate) const MANIFEST_NAME: &str = "manifest.json";
/// How long an import preview may be applied (K21).
pub const IMPORT_TOKEN_SECS: i64 = 600;
/// Prefix of an import's staging folder in the library folder.
pub const IMPORT_STAGING_PREFIX: &str = "import-";
/// The file in a staging folder where `inspect` records its own time: an
/// import expires by it, never by a time the caller hands back.
const PREVIEW_RECORD: &str = "preview.json";

/// Every table and index a library database of schema v1–v8 may hold.
/// An imported database with anything else (or any trigger or view) is
/// refused; SQLite's own `sqlite_autoindex_*`/`sqlite_stat*`/
/// `sqlite_sequence` are allowed too.
pub const KNOWN_TABLES: &[&str] = &[
    "meta",
    "libraries",
    "roots",
    "games",
    "games_system",
    "games_content",
    "games_title_id",
    "files",
    "files_game",
    "art_assets",
    "art_assets_one_chosen",
    "art_assets_game",
    "art_origins",
    "save_files",
    "imports",
    "game_fields",
    "game_fields_game",
    "game_ext_ids",
    "game_sheet_state",
    "collections",
    "collections_name",
    "collections_system",
    "collection_members",
    "collection_members_game",
    "showcase_shelves",
    "collection_undo",
    "tags",
    "tags_name",
    "game_tags",
    "game_tags_tag",
    "tag_undo",
    "game_variants",
    "game_play",
    "game_play_game",
    "play_import_undo",
    "game_integrity",
    "game_achievements",
    "game_achievements_ra",
    "game_parts",
    "location_rules",
    "import_games",
    "import_games_game",
    "devices",
    "device_storages",
    "device_places",
    "device_systems",
    "device_games",
    "device_games_game",
    "device_files",
    "device_picks",
    "device_picks_game",
    "device_rules",
    "device_rules_scope",
    "device_rules_game",
    "device_item_rules",
    "device_item_rules_game",
    "device_collections",
    "device_left",
    "device_left_game",
    "device_held",
    "device_held_game",
    "device_templates",
    "file_evidence",
];

/// What goes in a copy beside the library itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExportParts {
    /// The stored images it uses.
    pub art: bool,
    /// The user's devices, as [`crate::devices::travel`] leaves them.
    pub devices: bool,
}

/// The manifest's library identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestLibrary {
    pub id: String,
    pub name: String,
}

/// What the file holds, counted when it was written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestCounts {
    pub games: u64,
    pub locations: u64,
    pub collections: u64,
    pub tags: u64,
    pub art: u64,
}

/// One stored image in the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestArt {
    /// `art/<aa>/<sha1>.<ext>`.
    pub path: String,
    pub sha1: String,
    pub bytes: u64,
}

/// One location as it was when the file was written: enough to find it
/// again on another computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestLocation {
    pub id: String,
    pub label: Option<String>,
    pub volume_id: String,
    pub volume_weak: bool,
    pub last_path: String,
    pub rel_path: String,
    pub games: u64,
}

/// `manifest.json` (spec T19).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    pub created_at: i64,
    pub app_version: String,
    /// The database's `user_version`.
    pub schema: i32,
    pub library: ManifestLibrary,
    pub counts: ManifestCounts,
    /// SHA-1 of `library.sqlite3`, lowercase hex.
    pub db_sha1: String,
    pub art: Vec<ManifestArt>,
    pub locations: Vec<ManifestLocation>,
    /// How many devices it has. `None`: they did not go, and any row of
    /// theirs is taken out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devices: Option<u64>,
}

/// What an export wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExportReport {
    pub path: PathBuf,
    pub bytes: u64,
    pub art: usize,
    pub games: usize,
    /// `None`: they did not go.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub devices: Option<u64>,
}

/// Why an export or an import did nothing. No user-facing text: the CLI
/// and the app render [`ExportError::code`].
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    /// Import only goes into a new or empty library (T22).
    #[error("the library is not empty")]
    NotEmpty,
    /// A file or database from a newer Coverly.
    #[error("made by a newer Coverly (schema {found})")]
    Newer { found: i32 },
    /// Not a library copy, or one that fails a check.
    #[error("not a library copy: {0}")]
    Format(String),
    /// The preview is older than ten minutes.
    #[error("the import preview expired")]
    Expired,
    /// The destination is inside a location or an app folder.
    #[error("that folder cannot hold the copy")]
    ForbiddenDir,
    /// A path of the copy that cannot be on a Windows disk. It may be a
    /// legal one of the Mac or the Linux it comes from.
    #[error(
        "Windows does not allow \\ or : in a name, and the copy has \"{0}\"; rename it on the \
         computer it comes from, read the location again and export it again"
    )]
    WindowsName(String),
    /// The copy would pass a limit of the import: nothing is written.
    #[error("the library is too large for one copy: {0}")]
    TooLarge(String),
    #[error("{0}")]
    Io(String),
    #[error(transparent)]
    Db(#[from] LibraryDbError),
}

impl ExportError {
    /// The wire code (`library-not-empty`, `library-newer`, …).
    pub fn code(&self) -> &'static str {
        match self {
            ExportError::NotEmpty => "library-not-empty",
            ExportError::Newer { .. } => "library-newer",
            ExportError::Format(_) | ExportError::WindowsName(_) => "import-format",
            ExportError::Expired => "import-expired",
            ExportError::ForbiddenDir => "forbidden-dir",
            ExportError::TooLarge(_) => "export-too-large",
            ExportError::Io(_) => "io",
            ExportError::Db(LibraryDbError::Newer { .. }) => "library-newer",
            ExportError::Db(LibraryDbError::Busy) => "library-busy",
            ExportError::Db(LibraryDbError::Corrupt { .. }) => "library-corrupt",
            ExportError::Db(_) => "io",
        }
    }
}

impl From<std::io::Error> for ExportError {
    fn from(e: std::io::Error) -> Self {
        ExportError::Io(e.to_string())
    }
}

impl From<rusqlite::Error> for ExportError {
    fn from(e: rusqlite::Error) -> Self {
        ExportError::Db(e.into())
    }
}

impl From<zip::result::ZipError> for ExportError {
    fn from(e: zip::result::ZipError) -> Self {
        match e {
            zip::result::ZipError::Io(e) => ExportError::Io(e.to_string()),
            other => ExportError::Format(other.to_string()),
        }
    }
}

/// Lowercase hex of `bytes`.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// SHA-1 and length of the file at `path`, read in blocks.
pub(crate) fn sha1_of_file(path: &Path) -> std::io::Result<(String, u64)> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let read = f.read(&mut buf)?;
        if read == 0 {
            break;
        }
        h.update(&buf[..read]);
        n += read as u64;
    }
    Ok((hex(&h.finalize()), n))
}

/// The relative name of a stored image inside the file and the store.
pub(crate) fn art_entry_name(sha1: &str, ext: &str) -> Option<String> {
    art_store::path_of(Path::new(""), sha1, ext)?;
    Some(format!("{ART_DIR}/{}/{sha1}.{ext}", sha1.get(..2)?))
}

/// A file removed when dropped (the snapshot of an export).
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Counts and locations read from a library database connection.
pub(crate) fn read_counts(
    conn: &rusqlite::Connection,
) -> Result<(ManifestCounts, Vec<ManifestLocation>), ExportError> {
    let count = |sql: &str| -> Result<u64, ExportError> {
        Ok(conn.query_row(sql, [], |r| r.get::<_, i64>(0))?.max(0) as u64)
    };
    let counts = ManifestCounts {
        games: count("SELECT count(*) FROM games WHERE missing_since IS NULL")?,
        locations: count("SELECT count(*) FROM roots")?,
        collections: count("SELECT count(*) FROM collections WHERE kind <> 'system'")?,
        tags: count("SELECT count(*) FROM tags")?,
        art: 0,
    };
    let mut stmt = conn.prepare(
        "SELECT r.id, r.volume_label, r.volume_id, r.volume_weak, r.last_path, r.rel_path,
                (SELECT count(*) FROM games g WHERE g.root_id = r.id AND g.missing_since IS NULL)
         FROM roots r ORDER BY r.position",
    )?;
    let locations = stmt
        .query_map([], |r| {
            Ok(ManifestLocation {
                id: r.get(0)?,
                label: r.get(1)?,
                volume_id: r.get(2)?,
                volume_weak: r.get::<_, i64>(3)? != 0,
                last_path: r.get(4)?,
                rel_path: r.get(5)?,
                games: r.get::<_, i64>(6)?.max(0) as u64,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((counts, locations))
}

impl LibraryDb {
    /// The stored images the library uses (`(sha1, ext, path, bytes)`),
    /// only those whose file is in the store.
    fn exported_art(&self) -> Result<Vec<(String, String, PathBuf, u64)>, ExportError> {
        let mut stmt = self.conn().prepare(
            "SELECT DISTINCT store_sha1, ext FROM art_assets
             WHERE store_sha1 IS NOT NULL AND ext IS NOT NULL ORDER BY store_sha1, ext",
        )?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(sha1, ext)| {
                let path = art_store::path_of(self.dir(), &sha1, &ext)?;
                let bytes = std::fs::metadata(&path).ok().filter(|m| m.is_file())?.len();
                Some((sha1, ext, path, bytes))
            })
            .collect())
    }

    /// About how many bytes an export writes before compression: the
    /// database, and the `parts` that go.
    pub fn export_size(&self, parts: ExportParts) -> Result<u64, ExportError> {
        let pages: i64 = self
            .conn()
            .pragma_query_value(None, "page_count", |r| r.get(0))?;
        let size: i64 = self
            .conn()
            .pragma_query_value(None, "page_size", |r| r.get(0))?;
        let mut total = (pages.max(0) as u64) * (size.max(0) as u64);
        if !parts.devices {
            total = total.saturating_sub(travel::bytes(self.conn())?);
        }
        if parts.art {
            total += self.exported_art()?.iter().map(|a| a.3).sum::<u64>();
        }
        Ok(total)
    }

    /// Writes the library to `dest` (T19–T21): a daily backup first, a
    /// `VACUUM INTO` snapshot in the library folder, then the zip through
    /// a temp file and a rename beside `dest` — never inside a location
    /// or an app folder, never over an existing file unless `overwrite`
    /// (the next free `name (n).coverly-library` instead). Reads nothing
    /// in any location; works with every location offline.
    pub fn export_to(
        &self,
        dest: &Path,
        parts: ExportParts,
        forbidden: &ForbiddenDirs,
        locations: &[PathBuf],
        overwrite: bool,
    ) -> Result<ExportReport, ExportError> {
        let library = self
            .library()?
            .ok_or(ExportError::Db(LibraryDbError::NotFound))?;
        self.backup_daily()?;
        let snap = TempFile(self.dir().join(format!(
            ".export-{}-{}.sqlite3",
            std::process::id(),
            crate::library::new_id()
        )));
        self.conn()
            .execute("VACUUM INTO ?1", [snap.0.to_string_lossy().as_ref()])?;
        let devices = {
            let mut conn = rusqlite::Connection::open(&snap.0)?;
            let own: Vec<&Path> = (forbidden.home.iter().chain(&forbidden.app))
                .map(PathBuf::as_path)
                .chain([self.dir()])
                .collect();
            travel::pack(&mut conn, parts.devices, &own).map_err(|e| match e {
                DeviceError::Db(e) => ExportError::Db(e),
                e => ExportError::Io(e.to_string()),
            })?;
            parts.devices.then(|| travel::count(&conn)).transpose()?
        };
        let (db_sha1, db_bytes) = sha1_of_file(&snap.0)?;
        let schema: i32 = self
            .conn()
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        let (mut counts, locs) = read_counts(self.conn())?;
        let art = if parts.art {
            self.exported_art()?
        } else {
            Vec::new()
        };
        let mut listed = Vec::new();
        for (sha1, ext, path, bytes) in &art {
            // A store file that no longer matches its name is left out.
            let Ok((actual, _)) = sha1_of_file(path) else {
                continue;
            };
            if actual != *sha1 {
                continue;
            }
            if let Some(name) = art_entry_name(sha1, ext) {
                listed.push((
                    ManifestArt {
                        path: name,
                        sha1: sha1.clone(),
                        bytes: *bytes,
                    },
                    path.clone(),
                ));
            }
        }
        counts.art = listed.len() as u64;
        let manifest = Manifest {
            format: EXPORT_FORMAT.into(),
            version: EXPORT_VERSION,
            created_at: crate::time::now_unix(),
            app_version: crate::VERSION.into(),
            schema,
            library: ManifestLibrary {
                id: library.id,
                name: library.name,
            },
            counts,
            db_sha1,
            art: listed.iter().map(|(a, _)| a.clone()).collect(),
            locations: locs,
            devices,
        };
        let manifest_json =
            serde_json::to_vec(&manifest).map_err(|e| ExportError::Io(e.to_string()))?;
        check_export_limits(
            listed.len() + 2,
            manifest_json.len() as u64,
            db_bytes,
            listed.iter().map(|(a, _)| a.bytes).sum(),
        )?;
        let path = write_atomic_with(dest, forbidden, locations, overwrite, |f| {
            write_archive(f, &manifest_json, &snap.0, &listed, true)?;
            if !ratios_accepted(f)? {
                // A database of mostly empty pages packs better than an
                // import believes: it goes in as it is.
                f.set_len(0)?;
                f.seek(SeekFrom::Start(0))?;
                write_archive(f, &manifest_json, &snap.0, &listed, false)?;
            }
            Ok(())
        })
        .map_err(|e| match e {
            AtomicWriteError::ForbiddenDir => ExportError::ForbiddenDir,
            AtomicWriteError::Io(e) => ExportError::Io(e),
        })?;
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Ok(ExportReport {
            path,
            bytes,
            art: listed.len(),
            games: counts.games as usize,
            devices,
        })
    }
}

/// The limits [`inspect`] applies, checked before an export writes: a copy
/// that could not be imported is never made.
fn check_export_limits(
    entries: usize,
    manifest: u64,
    db: u64,
    art: u64,
) -> Result<(), ExportError> {
    let too_large = |what: &str| Err(ExportError::TooLarge(what.into()));
    if entries > MAX_EXPORT_ENTRIES {
        return too_large("too many images");
    }
    if manifest > MAX_MANIFEST_BYTES {
        return too_large("the list of images");
    }
    // The archive itself: every byte stored, plus its directory (about
    // 300 bytes an entry).
    let total = manifest
        .saturating_add(db)
        .saturating_add(art)
        .saturating_add(entries as u64 * 300);
    if total > MAX_EXPORT_BYTES {
        return too_large("the database and the images");
    }
    Ok(())
}

/// Writes the zip of an export; `deflate`: compress the manifest and the
/// database (images are stored as they are).
fn write_archive(
    f: &mut std::fs::File,
    manifest: &[u8],
    db: &Path,
    art: &[(ManifestArt, PathBuf)],
    deflate: bool,
) -> std::io::Result<()> {
    let mut zip = zip::ZipWriter::new(f);
    let stored = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    let packed = if deflate {
        stored.compression_method(zip::CompressionMethod::Deflated)
    } else {
        stored
    };
    let zerr = |e: zip::result::ZipError| std::io::Error::other(e.to_string());
    zip.start_file(MANIFEST_NAME, packed).map_err(zerr)?;
    zip.write_all(manifest)?;
    zip.start_file(LIBRARY_FILE, packed).map_err(zerr)?;
    std::io::copy(&mut std::fs::File::open(db)?, &mut zip)?;
    for (a, src) in art {
        zip.start_file(a.path.as_str(), stored).map_err(zerr)?;
        std::io::copy(&mut std::fs::File::open(src)?, &mut zip)?;
    }
    zip.finish().map_err(zerr)?;
    Ok(())
}

/// Whether an entry inflates more than an import accepts.
fn inflates_too_much(size: u64, compressed: u64) -> bool {
    size > compressed.max(1).saturating_mul(MAX_RATIO)
}

/// Whether every entry of the archive just written passes [`MAX_RATIO`].
fn ratios_accepted(f: &mut std::fs::File) -> std::io::Result<bool> {
    let zerr = |e: zip::result::ZipError| std::io::Error::other(e.to_string());
    let mut zip = zip::ZipArchive::new(f).map_err(zerr)?;
    for i in 0..zip.len().min(2) {
        let e = zip.by_index_raw(i).map_err(zerr)?;
        if inflates_too_much(e.size(), e.compressed_size()) {
            return Ok(false);
        }
    }
    Ok(true)
}

// ------------------------------------------------------------------ import

/// Where a location of the copy is on this computer (T22).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MatchState {
    /// Its volume is connected: nothing to change.
    Connected,
    /// Not under its volume id, but a connected volume with the same label
    /// holds its games at `path` (≥ 80 % of the sample): re-bound there.
    Found { path: PathBuf },
    /// Not here now: its games stay, in grey, until «Actualizar ruta».
    Offline,
}

/// One location of the copy and where it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocationMatch {
    pub id: String,
    pub label: Option<String>,
    pub last_path: PathBuf,
    pub games: u64,
    pub state: MatchState,
}

/// The contents of [`PREVIEW_RECORD`].
#[derive(Serialize, Deserialize)]
struct PreviewRecord {
    created_at: i64,
}

/// What an import would do, checked and staged; applied with its token
/// within ten minutes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportPreview {
    pub token: String,
    pub manifest: Manifest,
    /// What the checked database holds and the images that will be copied:
    /// counted here, never taken from the manifest.
    pub counts: ManifestCounts,
    pub locations: Vec<LocationMatch>,
    /// The devices that come with it; `None`: the file has none to give.
    pub devices: Option<u64>,
    /// The ones of the library that is here, which are set aside with it.
    pub devices_here: u64,
    /// Images that passed their SHA-1 check and are ones the store keeps.
    pub art_ok: usize,
    /// Images that did not, and will not be copied.
    pub art_bad: usize,
    /// The checked database, in the staging folder.
    pub staged: PathBuf,
    /// For ordering and display only: the expiry is measured against the
    /// time recorded in the staging folder.
    pub created_at: i64,
}

/// What an import did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportReport {
    /// Where the previous (empty) database went; `None` when there was none.
    pub aside: Option<PathBuf>,
    pub rebound: usize,
    pub offline: usize,
    pub art_copied: usize,
    pub art_skipped: usize,
}

/// The database of `library_dir` as it is, without migrating it.
fn open_existing(library_dir: &Path) -> Result<Option<rusqlite::Connection>, ExportError> {
    let path = LibraryDb::path_in(library_dir);
    if !path.is_file() {
        return Ok(None);
    }
    let conn = rusqlite::Connection::open_with_flags(
        &path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(Some(conn))
}

/// The devices of the library in `library_dir`. An empty one may have them.
fn devices_here(library_dir: &Path) -> Result<u64, ExportError> {
    Ok(match open_existing(library_dir)? {
        Some(conn) => travel::count(&conn)?,
        None => 0,
    })
}

/// Whether `library_dir` may receive an import (T22): no database, or
/// one with no games, no collections but the system ones and no tags.
/// Nothing is written.
pub fn library_is_empty(library_dir: &Path) -> Result<bool, ExportError> {
    let Some(conn) = open_existing(library_dir)? else {
        return Ok(true);
    };
    let has = |t: &str| -> Result<bool, ExportError> {
        Ok(conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [t],
            |r| r.get::<_, i64>(0),
        )? > 0)
    };
    let count =
        |sql: &str| -> Result<i64, ExportError> { Ok(conn.query_row(sql, [], |r| r.get(0))?) };
    if has("games")? && count("SELECT count(*) FROM games")? > 0 {
        return Ok(false);
    }
    if has("collections")? && count("SELECT count(*) FROM collections WHERE kind <> 'system'")? > 0
    {
        return Ok(false);
    }
    if has("tags")? && count("SELECT count(*) FROM tags")? > 0 {
        return Ok(false);
    }
    Ok(true)
}

/// A folder removed when dropped unless kept (the staging folder of a
/// failed preview).
struct Staging {
    path: PathBuf,
    keep: bool,
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

fn bad(why: impl Into<String>) -> ExportError {
    ExportError::Format(why.into())
}

/// What a zip entry name is: the manifest, the database or an image.
enum EntryKind {
    Manifest,
    Database,
    Art,
}

fn entry_kind(name: &str) -> Option<EntryKind> {
    match name {
        MANIFEST_NAME => return Some(EntryKind::Manifest),
        LIBRARY_FILE => return Some(EntryKind::Database),
        _ => {}
    }
    let file = name.strip_prefix(ART_DIR)?.strip_prefix('/')?;
    let (_, file) = file.split_once('/')?;
    let (sha1, ext) = file.split_once('.')?;
    (art_entry_name(sha1, ext)? == name).then_some(EntryKind::Art)
}

/// Copies one entry to `dest` (created new), never past its declared
/// size nor past `budget` bytes in all; returns its SHA-1 and length.
fn extract_bounded(
    entry: &mut impl Read,
    declared: u64,
    dest: &Path,
    budget: &mut u64,
) -> Result<(String, u64), ExportError> {
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let read = entry.read(&mut buf)?;
        if read == 0 {
            break;
        }
        n += read as u64;
        if n > declared || n > *budget {
            return Err(bad("an entry is larger than it says"));
        }
        h.update(&buf[..read]);
        out.write_all(&buf[..read])?;
    }
    *budget -= n;
    Ok((hex(&h.finalize()), n))
}

/// Opens a staged database read-only and checks it (T22): schema not
/// newer, `quick_check`, foreign keys, only known tables and indexes, one
/// library, no path that leaves its location, no import id that is not
/// ours, and the `devices` that the manifest announces. Returns what it
/// holds and its locations.
fn check_staged_db(
    path: &Path,
    schema: i32,
    devices: Option<u64>,
) -> Result<(ManifestCounts, Vec<ManifestLocation>), ExportError> {
    let conn = rusqlite::Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| bad(e.to_string()))?;
    let fail = |e: rusqlite::Error| bad(e.to_string());
    let version: i32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(fail)?;
    if version > SCHEMA_VERSION {
        return Err(ExportError::Newer { found: version });
    }
    if version != schema || version < 1 {
        return Err(bad("the database schema is not the manifest's"));
    }
    let check: String = conn
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(fail)?;
    if check != "ok" {
        return Err(bad("the database fails its check"));
    }
    let broken: i64 = conn
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .map_err(fail)?;
    if broken > 0 {
        return Err(bad("the database has broken references"));
    }
    let objects: Vec<(String, String)> = conn
        .prepare("SELECT type, name FROM sqlite_master")
        .and_then(|mut st| {
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(fail)?;
    for (kind, name) in &objects {
        let known = KNOWN_TABLES.contains(&name.as_str())
            || name.starts_with("sqlite_autoindex_")
            || name.starts_with("sqlite_stat")
            || name == "sqlite_sequence";
        if !matches!(kind.as_str(), "table" | "index") || !known {
            return Err(bad(format!("unexpected {kind} {name}")));
        }
    }
    let libraries: i64 = conn
        .query_row("SELECT count(*) FROM libraries", [], |r| r.get(0))
        .map_err(fail)?;
    if libraries != 1 {
        return Err(bad("the database must hold exactly one library"));
    }
    // Coverly joins these to a location and reads there.
    let mut joined = vec![
        ("SELECT rel_path FROM games", false),
        ("SELECT rel_path FROM files", false),
        ("SELECT rel_path FROM roots", true),
    ];
    if version >= 6 {
        joined.push((
            "SELECT from_rel FROM import_games UNION ALL SELECT to_rel FROM import_games
             UNION ALL SELECT unit_from FROM import_games UNION ALL SELECT unit_to FROM import_games",
            false,
        ));
    }
    for (sql, root) in joined {
        let mut st = conn.prepare(sql).map_err(fail)?;
        let mut rows = st.query([]).map_err(fail)?;
        while let Some(r) = rows.next().map_err(fail)? {
            let rel: String = r.get(0).map_err(fail)?;
            check_path(&rel, root, "a path leaves its location")?;
        }
    }
    // An import's id names its lock file. Every version made it with
    // `new_id`; other tables hold ids of other forms, never used as names.
    // Its job names a journal.
    let mut st = conn
        .prepare("SELECT id, job_id FROM imports")
        .map_err(fail)?;
    let mut rows = st.query([]).map_err(fail)?;
    while let Some(r) = rows.next().map_err(fail)? {
        let id: String = r.get(0).map_err(fail)?;
        if !super::is_new_id(&id) {
            return Err(bad("an import has an id that is not Coverly's"));
        }
        let job: Option<String> = r.get(1).map_err(fail)?;
        if job.is_some_and(|job| !crate::write::valid_job_id(&job)) {
            return Err(bad("an import has a job that is not Coverly's"));
        }
    }
    if let Some(devices) = devices {
        // No version before it writes them.
        if version < travel::SINCE {
            return Err(bad("its database is too old to have devices"));
        }
        travel::check(&conn, devices)?;
    }
    read_counts(&conn)
}

/// `rel`, of a file that anybody may have written, [`stays_inside`]; `why`
/// it is refused if it does not.
pub(crate) fn check_path(rel: &str, root: bool, why: &str) -> Result<(), ExportError> {
    if stays_inside(rel, root) {
        return Ok(());
    }
    Err(if cfg!(windows) && rel.contains(['\\', ':']) {
        ExportError::WindowsName(rel.into())
    } else {
        bad(why)
    })
}

/// Whether `rel` names something below the folder it is joined to: plain
/// names only, neither absolute nor with `..`. The folder itself (`root`)
/// only for a location at the top of its volume.
pub(crate) fn stays_inside(rel: &str, root: bool) -> bool {
    (root || !rel.is_empty())
        && !rel.starts_with('/')
        && (rel.split('/').filter(|p| !p.is_empty())).all(is_plain_name)
}

/// Whether `real` holds ≥ 80 % of location `id`'s sampled snapshot files
/// with the same size, read from the staged database (A.2 D37 rule).
fn staged_sample_matches(db: &Path, id: &str, real: &Path) -> Result<bool, ExportError> {
    let conn = rusqlite::Connection::open_with_flags(
        db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let sample: Vec<(String, i64)> = conn
        .prepare(
            "SELECT rel_path, size FROM files WHERE root_id = ?1 AND missing_since IS NULL
             ORDER BY rel_path LIMIT ?2",
        )?
        .query_map(
            rusqlite::params![id, super::roots::LOCATE_SAMPLE as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let found = sample
        .iter()
        .filter(|(rel, size)| {
            let p = rel
                .split('/')
                .filter(|c| !c.is_empty() && *c != "." && *c != "..")
                .fold(real.to_path_buf(), |p, c| p.join(c));
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() as i64 == *size)
        })
        .count();
    Ok(!sample.is_empty() && found * 100 >= sample.len() * super::roots::LOCATE_PERCENT)
}

/// Where each location of a staged database is on this computer.
fn match_locations(
    db: &Path,
    locations: &[ManifestLocation],
    resolver: &dyn VolumeResolver,
) -> Result<Vec<LocationMatch>, ExportError> {
    let rows: Vec<LocationRow> = locations
        .iter()
        .enumerate()
        .map(|(i, l)| LocationRow {
            id: l.id.clone(),
            position: i as u32,
            volume_id: l.volume_id.clone(),
            weak: l.volume_weak,
            rel_path: l.rel_path.clone(),
            last_path: PathBuf::from(&l.last_path),
            label: l.label.clone(),
        })
        .collect();
    let states = LibraryDb::resolve_rows(&rows, resolver);
    let mounted = resolver.mounted();
    let mut out = Vec::new();
    for (l, (_, state, _)) in locations.iter().zip(states) {
        let state = if state == RootState::Online {
            MatchState::Connected
        } else {
            let mut found = None;
            for v in mounted
                .iter()
                .filter(|v| l.label.is_some() && v.identity.label == l.label)
            {
                let candidate = l
                    .rel_path
                    .split('/')
                    .filter(|c| !c.is_empty() && *c != "." && *c != "..")
                    .fold(v.mount.clone(), |p, c| p.join(c));
                if candidate.is_dir() && staged_sample_matches(db, &l.id, &candidate)? {
                    found = Some(std::fs::canonicalize(&candidate).unwrap_or(candidate));
                    break;
                }
            }
            match found {
                Some(path) => MatchState::Found { path },
                None => MatchState::Offline,
            }
        };
        out.push(LocationMatch {
            id: l.id.clone(),
            label: l.label.clone(),
            last_path: PathBuf::from(&l.last_path),
            games: l.games,
            state,
        });
    }
    Ok(out)
}

/// When `inspect` made the preview in `staging`, as Coverly recorded it
/// there; `None` when the record is missing or unreadable.
fn recorded_preview_time(staging: &Path) -> Option<i64> {
    let mut raw = Vec::new();
    std::fs::File::open(staging.join(PREVIEW_RECORD))
        .ok()?
        .take(1024)
        .read_to_end(&mut raw)
        .ok()?;
    let record: PreviewRecord = serde_json::from_slice(&raw).ok()?;
    Some(record.created_at)
}

/// Whether `name` is a staging folder's: the prefix and a token of 32 hex
/// digits. A person's `import-…` folder never matches.
fn is_staging_name(name: &str) -> bool {
    name.strip_prefix(IMPORT_STAGING_PREFIX)
        .is_some_and(|t| t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Removes the staging folders of imports nobody can apply any more (a
/// closed app or a crash leaves them) and says how many went. A folder
/// without a record counts from its modification time. Links are never
/// followed.
pub fn remove_expired_staging(library_dir: &Path, now: i64) -> usize {
    let Ok(entries) = std::fs::read_dir(library_dir) else {
        return 0;
    };
    let mut removed = 0;
    for e in entries.flatten() {
        if !is_staging_name(&e.file_name().to_string_lossy()) {
            continue;
        }
        let path = e.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        let Some(made) = recorded_preview_time(&path).or_else(|| {
            let modified = meta.modified().ok()?;
            Some(crate::cache::mtime_ns(modified) / 1_000_000_000)
        }) else {
            continue;
        };
        // A time well in the future (the clock went back) is no better.
        if now.abs_diff(made) > IMPORT_TOKEN_SECS as u64 && std::fs::remove_dir_all(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Step one of an import (T22): checks the copy at `file` without
/// touching the library, stages its database and images in
/// `<library_dir>/import-<token>/` and says where each location is.
/// Refused with `library-not-empty` unless the library is new or empty;
/// any failure removes the staging folder.
pub fn inspect(
    file: &Path,
    library_dir: &Path,
    resolver: &dyn VolumeResolver,
    now: i64,
) -> Result<ImportPreview, ExportError> {
    remove_expired_staging(library_dir, now);
    if !library_is_empty(library_dir)? {
        return Err(ExportError::NotEmpty);
    }
    let meta = std::fs::metadata(file)?;
    if !meta.is_file() {
        return Err(bad("not a file"));
    }
    if meta.len() > MAX_EXPORT_BYTES {
        return Err(bad("the file is too large"));
    }
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file)?)?;
    if zip.len() > MAX_EXPORT_ENTRIES {
        return Err(bad("too many entries"));
    }
    // Names, kinds and sizes first: nothing is inflated yet.
    let mut seen = HashSet::new();
    let mut art_names: BTreeMap<String, usize> = BTreeMap::new();
    let (mut manifest_at, mut db_at) = (None, None);
    let mut declared = 0u64;
    for i in 0..zip.len() {
        let e = zip.by_index_raw(i)?;
        let name = e
            .name()
            .map_err(|_| bad("an entry name is not text"))?
            .to_string();
        if !seen.insert(name.clone()) {
            return Err(bad(format!("{name} is there twice")));
        }
        if e.is_dir() || e.is_symlink() {
            return Err(bad(format!("{name} is not a plain file")));
        }
        if inflates_too_much(e.size(), e.compressed_size()) {
            return Err(bad(format!("{name} inflates too much")));
        }
        declared = declared.saturating_add(e.size());
        match entry_kind(&name) {
            Some(EntryKind::Manifest) => manifest_at = Some(i),
            Some(EntryKind::Database) => db_at = Some(i),
            Some(EntryKind::Art) => {
                art_names.insert(name, i);
            }
            None => return Err(bad(format!("unexpected entry {name}"))),
        }
    }
    if declared > MAX_EXPORT_BYTES {
        return Err(bad("the copy inflates too much"));
    }
    let (Some(manifest_at), Some(db_at)) = (manifest_at, db_at) else {
        return Err(bad("the manifest or the database is missing"));
    };
    let manifest: Manifest = {
        let e = zip.by_index(manifest_at)?;
        if e.size() > MAX_MANIFEST_BYTES {
            return Err(bad("the manifest is too large"));
        }
        let mut raw = Vec::new();
        e.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut raw)?;
        if raw.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(bad("the manifest is too large"));
        }
        serde_json::from_slice(&raw).map_err(|e| bad(format!("manifest: {e}")))?
    };
    if manifest.format != EXPORT_FORMAT {
        return Err(bad("not a Coverly library copy"));
    }
    if manifest.version > EXPORT_VERSION {
        return Err(ExportError::Newer {
            found: manifest.version as i32,
        });
    }
    if manifest.schema > SCHEMA_VERSION {
        return Err(ExportError::Newer {
            found: manifest.schema,
        });
    }
    let listed: BTreeMap<&str, &ManifestArt> =
        manifest.art.iter().map(|a| (a.path.as_str(), a)).collect();
    if listed.len() != manifest.art.len()
        || listed
            .keys()
            .copied()
            .ne(art_names.keys().map(String::as_str))
    {
        return Err(bad("the images are not the manifest's"));
    }
    std::fs::create_dir_all(library_dir)?;
    let token = crate::library::new_id().replace('-', "");
    let staging = Staging {
        path: library_dir.join(format!("{IMPORT_STAGING_PREFIX}{token}")),
        keep: false,
    };
    std::fs::create_dir(&staging.path)?;
    std::fs::write(
        staging.path.join(PREVIEW_RECORD),
        serde_json::to_vec(&PreviewRecord { created_at: now })
            .map_err(|e| ExportError::Io(e.to_string()))?,
    )?;
    let mut budget = MAX_EXPORT_BYTES;
    let staged = staging.path.join(LIBRARY_FILE);
    {
        let mut e = zip.by_index(db_at)?;
        let size = e.size();
        let (sha1, _) = extract_bounded(&mut e, size, &staged, &mut budget)?;
        // Only the database: thousands of images synced one by one take
        // minutes, and an image lost to a crash is chosen again.
        std::fs::OpenOptions::new()
            .write(true)
            .open(&staged)?
            .sync_all()?;
        if sha1 != manifest.db_sha1 {
            return Err(bad("the database is not the one the manifest names"));
        }
    }
    let (mut art_ok, mut art_bad) = (0, 0);
    for (name, i) in &art_names {
        let want = listed[name.as_str()];
        let dest = name.split('/').fold(staging.path.clone(), |p, c| p.join(c));
        std::fs::create_dir_all(dest.parent().unwrap_or(&staging.path))?;
        let mut e = zip.by_index(*i)?;
        let size = e.size();
        if size > art_store::MAX_IMAGE_BYTES as u64 {
            // The store never keeps one this large.
            art_bad += 1;
            continue;
        }
        let (sha1, n) = extract_bounded(&mut e, size, &dest, &mut budget)?;
        let file_sha = name
            .rsplit('/')
            .next()
            .and_then(|f| f.split_once('.'))
            .map(|(s, _)| s);
        let image = std::fs::read(&dest).is_ok_and(|b| art_store::is_image(&b));
        if sha1 == want.sha1 && Some(sha1.as_str()) == file_sha && n == want.bytes && image {
            art_ok += 1;
        } else {
            let _ = std::fs::remove_file(&dest);
            art_bad += 1;
        }
    }
    let (mut counts, locations) = check_staged_db(&staged, manifest.schema, manifest.devices)?;
    counts.art = art_ok as u64;
    let locations = match_locations(&staged, &locations, resolver)?;
    let mut staging = staging;
    staging.keep = true;
    Ok(ImportPreview {
        token,
        devices: manifest.devices,
        devices_here: devices_here(library_dir)?,
        manifest,
        counts,
        locations,
        art_ok,
        art_bad,
        staged,
        created_at: now,
    })
}

/// Step two (T22): puts the previewed copy in place. Rechecks that the
/// library is still empty and the preview is under ten minutes old (by the
/// time `inspect` recorded in the staging folder), sets
/// the current database aside (never deleted), moves the checked one in
/// and opens it (migrating it after its own backup when older), re-binds
/// the found locations and copies the images that pass their SHA-1
/// check. The staging folder is removed on every path. The caller must
/// have dropped its connections to the library.
pub fn apply_import(
    library_dir: &Path,
    preview: &ImportPreview,
    resolver: &dyn VolumeResolver,
    forbidden: &ForbiddenDirs,
    now: i64,
) -> Result<ImportReport, ExportError> {
    if preview.token.is_empty() || !preview.token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("not an import token"));
    }
    let staging = Staging {
        path: library_dir.join(format!("{IMPORT_STAGING_PREFIX}{}", preview.token)),
        keep: false,
    };
    let staged = staging.path.join(LIBRARY_FILE);
    let live = recorded_preview_time(&staging.path)
        .is_some_and(|made| (0..=IMPORT_TOKEN_SECS).contains(&now.saturating_sub(made)));
    remove_expired_staging(library_dir, now);
    if !live || !staged.is_file() {
        return Err(ExportError::Expired);
    }
    if !library_is_empty(library_dir)? {
        return Err(ExportError::NotEmpty);
    }
    if sha1_of_file(&staged)?.0 != preview.manifest.db_sha1 {
        return Err(bad("the staged database changed"));
    }
    // What the preview said that would be set aside.
    if devices_here(library_dir)? != preview.devices_here {
        return Err(ExportError::Expired);
    }
    // Before it is the library: no card of the file is ever taken for known.
    travel::unpack(
        &mut rusqlite::Connection::open(&staged)?,
        preview.devices.is_some(),
    )?;
    let aside = set_aside(library_dir, now)?;
    // The library as it was, when the copy cannot take its place.
    let put_back = || {
        let _ = match &aside {
            Some(aside) => undo_import(library_dir, aside, now),
            None => set_aside(library_dir, now)
                .map(|_| ())
                .map_err(ExportError::from),
        };
    };
    if let Err(e) = std::fs::rename(&staged, LibraryDb::path_in(library_dir)) {
        put_back();
        return Err(e.into());
    }
    let mut db = match LibraryDb::open(library_dir) {
        Ok(db) => db,
        Err(e) => {
            put_back();
            return Err(e.into());
        }
    };
    // What only means something on the computer that made the copy: the
    // moves it had half done and the disks it saw (storage spec §5).
    if let Err(e) = db.conn_mut().execute_batch(
        "BEGIN IMMEDIATE;
         DELETE FROM import_games;
         UPDATE imports SET settled = 1 WHERE settled <> 1;
         UPDATE roots SET disk_total = NULL, disk_free = NULL, disk_seen_at = NULL;
         COMMIT;",
    ) {
        drop(db);
        put_back();
        return Err(super::LibraryDbError::from(e).into());
    }
    let (mut rebound, mut offline) = (0, 0);
    for l in &preview.locations {
        match &l.state {
            MatchState::Connected => {}
            MatchState::Found { path } => {
                match db.update_location_path(&l.id, path, forbidden, resolver) {
                    Ok(_) => rebound += 1,
                    Err(_) => offline += 1,
                }
            }
            MatchState::Offline => offline += 1,
        }
    }
    drop(db);
    // The library is in place from here on: an image that cannot be copied
    // is counted, never an error that would hide the import and its undo.
    let (mut art_copied, mut art_skipped) = (0, 0);
    let mut used = art_store::store_used(library_dir);
    for a in &preview.manifest.art {
        let src = a
            .path
            .split('/')
            .fold(staging.path.clone(), |p, c| p.join(c));
        let ext = a.path.rsplit('.').next().unwrap_or_default();
        let Some(dest) = art_store::path_of(library_dir, &a.sha1, ext) else {
            art_skipped += 1;
            continue;
        };
        if !matches!(sha1_of_file(&src), Ok((s, _)) if s == a.sha1) {
            art_skipped += 1;
            continue;
        }
        if !dest.is_file() {
            if used.saturating_add(a.bytes) > art_store::MAX_ART_STORE
                || put_image(&src, &dest).is_err()
            {
                art_skipped += 1;
                continue;
            }
            used += a.bytes;
        }
        art_copied += 1;
    }
    Ok(ImportReport {
        aside,
        rebound,
        offline,
        art_copied,
        art_skipped,
    })
}

/// Moves (or copies) a staged image to its place in the store; a failed
/// copy leaves nothing behind.
fn put_image(src: &Path, dest: &Path) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::rename(src, dest).is_ok() {
        return Ok(());
    }
    std::fs::copy(src, dest).map(|_| ()).inspect_err(|_| {
        let _ = std::fs::remove_file(dest);
    })
}

/// Drops a preview that will not be applied: its staging folder goes
/// (a dry run leaves the library folder as it was).
pub fn discard_preview(library_dir: &Path, preview: &ImportPreview) {
    if preview.token.is_empty() || !preview.token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return;
    }
    let _ = std::fs::remove_dir_all(
        library_dir.join(format!("{IMPORT_STAGING_PREFIX}{}", preview.token)),
    );
}

/// Undoes an import (T23): sets the imported database aside and puts the
/// file `aside` (and its `-wal`/`-shm`) back. Nothing is deleted. The
/// caller must have dropped its connections to the library.
pub fn undo_import(library_dir: &Path, aside: &Path, now: i64) -> Result<(), ExportError> {
    let prefix = format!("{LIBRARY_FILE}.replaced-");
    let name = aside
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some(stamp) = name.strip_prefix(&prefix) else {
        return Err(bad("not a set-aside library file"));
    };
    if aside.parent() != Some(library_dir) || !aside.is_file() {
        return Err(bad("not a set-aside library file"));
    }
    let stamp = stamp.to_string();
    set_aside(library_dir, now)?;
    std::fs::rename(aside, LibraryDb::path_in(library_dir))?;
    for suffix in ["-wal", "-shm"] {
        let side = library_dir.join(format!("{LIBRARY_FILE}{suffix}.replaced-{stamp}"));
        if side.is_file() {
            std::fs::rename(&side, library_dir.join(format!("{LIBRARY_FILE}{suffix}")))?;
        }
    }
    Ok(())
}
