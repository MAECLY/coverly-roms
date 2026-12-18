//! Importing into the library (library spec D13–D17, D23): Organise with a
//! preset (the library's layout, flat, into a root; copy unless the user
//! asks to move), and the `imports` table that links each run to its
//! organise job so an undo updates the library.

use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::roots::is_within;
use super::{new_id, Library, LibraryDb, LibraryDbError};
use crate::organize::{OrganizeOptions, OrganizeReport, TransferMode};
use crate::settings::OrganizeDedupeMode;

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

    fn parse(text: &str) -> ImportStatus {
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
    "id, root_id, job_id, source_path, mode, status, counts_json, started_at, finished_at, undone_at";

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
    })
}

impl LibraryDb {
    /// Starts an import into root `root_id` (§9): refused with
    /// `ImportRunning` when another import of the library is applying,
    /// checked and recorded in one write transaction so the app and the
    /// CLI never run two.
    pub fn claim_import(
        &mut self,
        root_id: &str,
        source: &Path,
        source_volume: Option<&str>,
        mode: ImportMode,
        now: i64,
    ) -> Result<ImportRow, LibraryDbError> {
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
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
        let id = new_id();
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
        self.import(&id)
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
            "UPDATE imports SET status = 'undone', undone_at = ?2 WHERE job_id = ?1",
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

    /// Imports left `applying` by a process that stopped (§9): each
    /// becomes `paused` when its job can still be resumed, else `failed`.
    /// `resumable(job)` tells; an import without a job failed before its
    /// first write. Call only when no import runs in this process.
    pub fn settle_interrupted(
        &mut self,
        resumable: &dyn Fn(&str) -> bool,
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
        for (id, job) in &stale {
            let status = match job {
                Some(job) if resumable(job) => ImportStatus::Paused,
                _ => ImportStatus::Failed,
            };
            self.conn.execute(
                "UPDATE imports SET status = ?2 WHERE id = ?1",
                params![id, status.as_str()],
            )?;
        }
        Ok(stale.len())
    }
}
