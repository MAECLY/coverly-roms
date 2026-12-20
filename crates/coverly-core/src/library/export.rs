//! «Copia de la biblioteca» (tanda D spec T19–T24): the whole library as
//! one portable `.coverly-library` file, and its import into a new or
//! empty library with a preview and the locations re-bound by volume.
//!
//! The file is a zip with exactly `manifest.json`, `library.sqlite3` (a
//! `VACUUM INTO` snapshot) and `art/<aa>/<sha1>.<ext>` for the stored
//! images the library uses. Nothing is read in any location: no game
//! file, no console key or licence ever goes in, and provider credentials
//! live only in the keychain.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use super::art_store::{self, ART_DIR};
use super::collections::exchange::{write_atomic_with, AtomicWriteError};
use super::{ForbiddenDirs, LibraryDb, LibraryDbError, LIBRARY_FILE};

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
/// Largest `manifest.json`.
pub const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
/// Largest inflated/compressed ratio of one entry (a zip bomb is refused).
pub const MAX_RATIO: u64 = 100;

pub(crate) const MANIFEST_NAME: &str = "manifest.json";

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
}

/// What an export wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExportReport {
    pub path: PathBuf,
    pub bytes: u64,
    pub art: usize,
    pub games: usize,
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
            ExportError::Format(_) => "import-format",
            ExportError::Expired => "import-expired",
            ExportError::ForbiddenDir => "forbidden-dir",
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
    /// database and, with `with_art`, the stored images it uses.
    pub fn export_size(&self, with_art: bool) -> Result<u64, ExportError> {
        let pages: i64 = self
            .conn()
            .pragma_query_value(None, "page_count", |r| r.get(0))?;
        let size: i64 = self
            .conn()
            .pragma_query_value(None, "page_size", |r| r.get(0))?;
        let mut total = (pages.max(0) as u64) * (size.max(0) as u64);
        if with_art {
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
        with_art: bool,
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
        let (db_sha1, _) = sha1_of_file(&snap.0)?;
        let schema: i32 = self
            .conn()
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        let (mut counts, locs) = read_counts(self.conn())?;
        let art = if with_art {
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
        };
        let manifest_json =
            serde_json::to_vec_pretty(&manifest).map_err(|e| ExportError::Io(e.to_string()))?;
        let path = write_atomic_with(dest, forbidden, locations, overwrite, |f| {
            let mut zip = zip::ZipWriter::new(&mut *f);
            let deflated = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .large_file(true);
            let stored = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .large_file(true);
            let zerr = |e: zip::result::ZipError| std::io::Error::other(e.to_string());
            zip.start_file(MANIFEST_NAME, deflated).map_err(zerr)?;
            zip.write_all(&manifest_json)?;
            zip.start_file(LIBRARY_FILE, deflated).map_err(zerr)?;
            std::io::copy(&mut std::fs::File::open(&snap.0)?, &mut zip)?;
            for (a, src) in &listed {
                zip.start_file(a.path.as_str(), stored).map_err(zerr)?;
                std::io::copy(&mut std::fs::File::open(src)?, &mut zip)?;
            }
            zip.finish().map_err(zerr)?;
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
        })
    }
}
