//! Importing into the library (library spec D13–D17, D23): Organise with a
//! preset (the library's layout, flat, into a root; copy unless the user
//! asks to move), and the `imports` table that links each run to its
//! organise job so an undo updates the library.

use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::roots::is_within;
use super::{is_new_id, new_id, Library, LibraryDb, LibraryDbError};
use crate::organize::{ImportRules, OrganizeOptions, OrganizeReport, TransferMode};
use crate::settings::OrganizeDedupeMode;
use crate::write::{JobKind, JobSummary};

/// How an import takes files from its source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImportMode {
    /// The source is left as it was (D13, D14).
    #[default]
    Copy,
    /// Files leave the source; explicit only.
    Move,
}

impl ImportMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ImportMode::Copy => "copy",
            ImportMode::Move => "move",
        }
    }

    fn parse(text: &str) -> ImportMode {
        if text == "move" {
            ImportMode::Move
        } else {
            ImportMode::Copy
        }
    }
}

/// Where an import run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImportStatus {
    Planned,
    Applying,
    Paused,
    Done,
    Failed,
    Undone,
}

impl ImportStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ImportStatus::Planned => "planned",
            ImportStatus::Applying => "applying",
            ImportStatus::Paused => "paused",
            ImportStatus::Done => "done",
            ImportStatus::Failed => "failed",
            ImportStatus::Undone => "undone",
        }
    }

    pub(super) fn parse(text: &str) -> ImportStatus {
        match text {
            "planned" => ImportStatus::Planned,
            "applying" => ImportStatus::Applying,
            "paused" => ImportStatus::Paused,
            "failed" => ImportStatus::Failed,
            "undone" => ImportStatus::Undone,
            _ => ImportStatus::Done,
        }
    }
}

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportCounts {
    pub copied: usize,
    pub moved: usize,
    /// Games already in the library, not copied (D14).
    pub in_library: usize,
    pub skipped: usize,
    pub failed: usize,
}

impl ImportCounts {
    /// The counts of an organise run; `in_library` comes from its plan.
    pub fn from_report(report: &OrganizeReport, in_library: usize) -> ImportCounts {
        ImportCounts {
            copied: report.copied,
            moved: report.moved,
            in_library,
            skipped: report.skipped,
            failed: report.failed,
        }
    }
}

/// A row of `imports`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportRow {
    pub id: String,
    pub root_id: Option<String>,
    pub job_id: Option<String>,
    pub source_path: PathBuf,
    pub mode: ImportMode,
    pub status: ImportStatus,
    pub counts: Option<ImportCounts>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub undone_at: Option<i64>,
    /// The location a move takes its games from (storage spec S15); `None`
    /// for an import.
    pub from_root: Option<String>,
}

/// Held by the process applying an import (§9): an OS lock on
/// `<library>/imports/<id>.lock`. The OS lets go of it when the process
/// ends, however it ends, so another process (the app, the CLI) can tell
/// a live import from one a crash left `applying`. Dropping the lease
/// releases the lock and removes the file. Only an id [`new_id`] made
/// names a lock: a row may come from a library made elsewhere.
#[derive(Debug)]
pub struct ImportLease {
    file: Option<std::fs::File>,
    path: PathBuf,
}

impl ImportLease {
    /// The lock file of import `import_id`; `None` for an id that is not
    /// one of ours, which could name a file anywhere.
    fn path_for(library_dir: &Path, import_id: &str) -> Option<PathBuf> {
        is_new_id(import_id).then(|| {
            library_dir
                .join("imports")
                .join(format!("{import_id}.lock"))
        })
    }

    /// Takes the lock of import `import_id`; held by nobody else since
    /// the id is new.
    pub(super) fn take(library_dir: &Path, import_id: &str) -> Result<ImportLease, LibraryDbError> {
        let path = Self::path_for(library_dir, import_id).ok_or(LibraryDbError::NotFound)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)?;
        match file.try_lock() {
            Ok(()) => Ok(ImportLease {
                file: Some(file),
                path,
            }),
            Err(std::fs::TryLockError::WouldBlock) => Err(LibraryDbError::ImportRunning),
            Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }

    /// Whether a live process holds the lease of import `import_id`. A
    /// missing lock file (a crash before it was made, an older build)
    /// means no.
    pub fn held(library_dir: &Path, import_id: &str) -> bool {
        let Some(path) = Self::path_for(library_dir, import_id) else {
            return false;
        };
        let Ok(file) = std::fs::OpenOptions::new().write(true).open(&path) else {
            return false;
        };
        matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))
    }

    /// Removes the lock file of a settled import (its lock is free).
    fn remove_stale(library_dir: &Path, import_id: &str) {
        if let Some(path) = Self::path_for(library_dir, import_id) {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Drop for ImportLease {
    fn drop(&mut self) {
        // Close (and so unlock) before removing: Windows refuses to
        // remove an open file.
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The job an interrupted import can still be resumed with, if any:
/// `job` when the row knows it, else the journal whose header carries the
/// import (library spec D23); resumable when it is neither complete nor
/// undone.
pub fn resumable_job(data_dir: &Path, import_id: &str, job: Option<&str>) -> Option<String> {
    let job = match job {
        Some(job) => job.to_string(),
        None => crate::write::job_for_import(data_dir, import_id).ok()??,
    };
    // One from a card whose undo was cut did not fail either: its journal may
    // be whole, when nothing had been deleted yet.
    let undoing = |j: &JobSummary| {
        j.kind == JobKind::Bring && crate::write::bring::is_undoing(data_dir, &j.job)
    };
    let may = |j: &JobSummary| !j.complete || undoing(j);
    crate::write::list_jobs(data_dir)
        .ok()?
        .into_iter()
        .any(|j| j.job == job && !j.undone && may(&j))
        .then_some(job)
}

/// The options of an import (D13–D16) over `base`, the options the caller
/// built from the user's settings: the library's layout, flat, into
/// `root_path`; copy or move as asked (never «move on one volume, copy
/// across», which `None` means); duplicates only reported in copy mode,
/// so nothing is set aside in the source; sorted folders descended so a
/// device's games are found; the layout's own game folders.
pub fn preset(
    base: OrganizeOptions,
    library: &Library,
    root_path: &Path,
    mode: ImportMode,
) -> OrganizeOptions {
    let duplicates = match mode {
        ImportMode::Copy => OrganizeDedupeMode::Report,
        ImportMode::Move => base.duplicates,
    };
    OrganizeOptions {
        layout: library.layout.clone(),
        target: Some(root_path.to_path_buf()),
        flat: true,
        mode: Some(match mode {
            ImportMode::Copy => TransferMode::Copy,
            ImportMode::Move => TransferMode::Move,
        }),
        duplicates,
        descend_sorted: true,
        game_folders: None,
        ..base
    }
}

/// The library's rules for an import into location `here` (S25).
pub fn rules_for(
    db: &LibraryDb,
    here: &str,
    only_here: bool,
) -> Result<ImportRules, LibraryDbError> {
    Ok(ImportRules {
        here: here.to_string(),
        by_system: db
            .rules()?
            .into_iter()
            .map(|r| (r.system_id, r.root_id))
            .collect(),
        only_here,
    })
}

/// Refuses a source that is a root or inside one, or that holds a root
/// (D10, §9). Paths are compared canonical.
pub fn check_source(source: &Path, roots: &[PathBuf]) -> Result<(), LibraryDbError> {
    let source = std::fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
    for root in roots {
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        if is_within(&source, &root) {
            return Err(LibraryDbError::SourceInsideLibrary);
        }
        if is_within(&root, &source) {
            return Err(LibraryDbError::LibraryInsideSource);
        }
    }
    Ok(())
}

const IMPORT_COLUMNS: &str =
    "id, root_id, job_id, source_path, mode, status, counts_json, started_at, finished_at, undone_at, from_root";

fn import_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ImportRow> {
    let counts: Option<String> = r.get(6)?;
    Ok(ImportRow {
        id: r.get(0)?,
        root_id: r.get(1)?,
        job_id: r.get(2)?,
        source_path: PathBuf::from(r.get::<_, String>(3)?),
        mode: ImportMode::parse(&r.get::<_, String>(4)?),
        status: ImportStatus::parse(&r.get::<_, String>(5)?),
        counts: counts.and_then(|c| serde_json::from_str(&c).ok()),
        started_at: r.get(7)?,
        finished_at: r.get(8)?,
        undone_at: r.get(9)?,
        from_root: r.get(10)?,
    })
}

/// The library of root `root_id`, when no import or move of it is applying
/// (inside the transaction that records the new one).
pub(super) fn free_to_run(
    tx: &rusqlite::Transaction<'_>,
    root_id: &str,
) -> Result<String, LibraryDbError> {
    let library_id: String = tx
        .query_row(
            "SELECT library_id FROM roots WHERE id = ?1",
            [root_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(LibraryDbError::NotFound)?;
    let running: i64 = tx.query_row(
        "SELECT count(*) FROM imports WHERE library_id = ?1 AND status = 'applying'",
        [&library_id],
        |r| r.get(0),
    )?;
    if running > 0 {
        return Err(LibraryDbError::ImportRunning);
    }
    Ok(library_id)
}

impl LibraryDb {
    /// Starts an import into root `root_id` (§9): refused with
    /// `ImportRunning` when another import of the library is applying,
    /// checked and recorded in one write transaction so the app and the
    /// CLI never run two. The lease is taken before the row is written and
    /// must be held until [`LibraryDb::finish_import`]: while it is held,
    /// no process settles the row.
    pub fn claim_import(
        &mut self,
        root_id: &str,
        source: &Path,
        source_volume: Option<&str>,
        mode: ImportMode,
        now: i64,
    ) -> Result<(ImportRow, ImportLease), LibraryDbError> {
        self.backup_daily()?;
        let id = new_id();
        let lease = ImportLease::take(&self.dir, &id)?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let library_id = free_to_run(&tx, root_id)?;
        tx.execute(
            "INSERT INTO imports (id, library_id, root_id, source_path, source_volume, mode, status, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'applying', ?7)",
            params![
                id,
                library_id,
                root_id,
                source.to_string_lossy(),
                source_volume,
                mode.as_str(),
                now
            ],
        )?;
        tx.commit()?;
        Ok((self.import(&id)?, lease))
    }

    /// Takes a paused import up again for a resume (§9): back to
    /// `applying` under a new lease, refused with `ImportRunning` when
    /// another import of the library is applying.
    pub fn reclaim_import(&mut self, import_id: &str) -> Result<ImportLease, LibraryDbError> {
        let lease = ImportLease::take(&self.dir, import_id)?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let library_id: String = tx
            .query_row(
                "SELECT library_id FROM imports WHERE id = ?1",
                [import_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(LibraryDbError::NotFound)?;
        let running: i64 = tx.query_row(
            "SELECT count(*) FROM imports WHERE library_id = ?1 AND status = 'applying' AND id <> ?2",
            params![library_id, import_id],
            |r| r.get(0),
        )?;
        if running > 0 {
            return Err(LibraryDbError::ImportRunning);
        }
        tx.execute(
            "UPDATE imports SET status = 'applying', settled = (from_root IS NULL) WHERE id = ?1",
            [import_id],
        )?;
        tx.commit()?;
        Ok(lease)
    }

    /// Refuses while an import, or the undo of one from a card, is running in
    /// this program or another: one may take for the copy that stays what the
    /// other deletes.
    pub fn no_import_runs(&self) -> Result<(), LibraryDbError> {
        let mut query = (self.conn).prepare("SELECT id FROM imports WHERE status = 'applying'")?;
        let ids = query
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        match ids.iter().any(|id| ImportLease::held(&self.dir, id)) {
            true => Err(LibraryDbError::ImportRunning),
            false => Ok(()),
        }
    }

    /// One import row.
    pub fn import(&self, id: &str) -> Result<ImportRow, LibraryDbError> {
        self.conn
            .query_row(
                &format!("SELECT {IMPORT_COLUMNS} FROM imports WHERE id = ?1"),
                [id],
                import_row,
            )
            .optional()?
            .ok_or(LibraryDbError::NotFound)
    }

    /// Links an import to its organise job once the job id is known.
    pub fn set_import_job(&mut self, import_id: &str, job: &str) -> Result<(), LibraryDbError> {
        let n = self.conn.execute(
            "UPDATE imports SET job_id = ?2 WHERE id = ?1",
            params![import_id, job],
        )?;
        if n == 0 {
            return Err(LibraryDbError::NotFound);
        }
        Ok(())
    }

    /// Records how an import run ended.
    pub fn finish_import(
        &mut self,
        import_id: &str,
        status: ImportStatus,
        counts: &ImportCounts,
        now: i64,
    ) -> Result<(), LibraryDbError> {
        let n = self.conn.execute(
            "UPDATE imports SET status = ?2, counts_json = ?3, finished_at = ?4 WHERE id = ?1",
            params![
                import_id,
                status.as_str(),
                serde_json::to_string(counts)?,
                now
            ],
        )?;
        if n == 0 {
            return Err(LibraryDbError::NotFound);
        }
        Ok(())
    }

    /// Marks the import whose organise job is `job` as undone; `false`
    /// when no import has that job.
    pub fn mark_undone(&mut self, job: &str, now: i64) -> Result<bool, LibraryDbError> {
        let n = self.conn.execute(
            "UPDATE imports SET status = 'undone', undone_at = ?2, settled = (from_root IS NULL) WHERE job_id = ?1",
            params![job, now],
        )?;
        Ok(n > 0)
    }

    /// The import whose organise job is `job`.
    pub fn import_by_job(&self, job: &str) -> Result<Option<ImportRow>, LibraryDbError> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {IMPORT_COLUMNS} FROM imports WHERE job_id = ?1"),
                [job],
                import_row,
            )
            .optional()?)
    }

    /// The newest imports first.
    pub fn recent_imports(&self, limit: usize) -> Result<Vec<ImportRow>, LibraryDbError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {IMPORT_COLUMNS} FROM imports ORDER BY started_at DESC, rowid DESC LIMIT ?1"
        ))?;
        let rows = stmt
            .query_map([limit as i64], import_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Imports left `applying` by a process that stopped (§9): each whose
    /// lease no live process holds becomes `paused` (with its job) when
    /// `resumable(import, job)` names a job that can still be resumed,
    /// else `failed`, as one with an id that is not ours. Imports a live process (this one or another) is
    /// applying are left alone, so the app and the CLI may both call this
    /// at any time. Returns how many were settled.
    pub fn settle_interrupted(
        &mut self,
        resumable: &dyn Fn(&str, Option<&str>) -> Option<String>,
    ) -> Result<usize, LibraryDbError> {
        let stale: Vec<(String, Option<String>)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id, job_id FROM imports WHERE status = 'applying'")?;
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let mut settled = 0;
        for (id, job) in &stale {
            if ImportLease::held(&self.dir, id) {
                continue;
            }
            let resumed = is_new_id(id)
                .then(|| resumable(id, job.as_deref()))
                .flatten();
            let (status, job) = match resumed {
                Some(job) => (ImportStatus::Paused, Some(job)),
                None => (ImportStatus::Failed, job.clone()),
            };
            // Only while still `applying`: a writer that finished between
            // the select and here keeps its own status.
            settled += self.conn.execute(
                "UPDATE imports SET status = ?2, job_id = ?3 WHERE id = ?1 AND status = 'applying'",
                params![id, status.as_str(), job],
            )?;
            ImportLease::remove_stale(&self.dir, id);
        }
        Ok(settled)
    }
}
