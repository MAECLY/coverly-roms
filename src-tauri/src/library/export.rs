//! «Copia de la biblioteca» in the app (tanda D spec T19–T25): export to
//! a `.coverly-library` file, import one with a preview into a new or
//! empty library, and undo the last import of this session.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use coverly_core::library::export::{
    apply_import, discard_preview, inspect, undo_import, ExportParts, ImportPreview, MatchState,
    EXPORT_EXT, IMPORT_TOKEN_SECS,
};
use serde::Serialize;

use crate::error::IpcError;
use crate::library_db::LibraryHomeView;
use crate::state::{now_unix, AppState};

/// Previews kept at most (the oldest goes).
const MAX_PREVIEWS: usize = 4;

/// Import previews by token and the last import of this session.
#[derive(Default)]
pub struct LibraryImports {
    previews: HashMap<String, ImportPreview>,
    /// Where the last import put the previous database.
    last_aside: Option<PathBuf>,
}

impl LibraryImports {
    /// Keeps `preview`; the expired ones and the oldest beyond
    /// [`MAX_PREVIEWS`] go with their staging folders.
    fn keep(&mut self, library_dir: &Path, preview: ImportPreview, now: i64) {
        let expired: Vec<String> = self
            .previews
            .iter()
            .filter(|(_, p)| now - p.created_at > IMPORT_TOKEN_SECS)
            .map(|(k, _)| k.clone())
            .collect();
        for k in expired {
            if let Some(p) = self.previews.remove(&k) {
                discard_preview(library_dir, &p);
            }
        }
        while self.previews.len() >= MAX_PREVIEWS {
            let oldest = self
                .previews
                .iter()
                .min_by_key(|(_, p)| p.created_at)
                .map(|(k, _)| k.clone());
            match oldest.and_then(|k| self.previews.remove(&k)) {
                Some(p) => discard_preview(library_dir, &p),
                None => break,
            }
        }
        self.previews.insert(preview.token.clone(), preview);
    }
}

/// Where an export goes and whether it may replace what is there: the
/// dialog asked only about the very name it returned, so a name Coverly
/// completes with the extension never replaces another copy.
pub fn export_dest(picked: PathBuf) -> (PathBuf, bool) {
    if picked.extension().and_then(|e| e.to_str()) == Some(EXPORT_EXT) {
        let overwrite = picked.exists();
        return (picked, overwrite);
    }
    let mut name = picked.into_os_string();
    name.push(format!(".{EXPORT_EXT}"));
    (PathBuf::from(name), false)
}

/// What an export wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LibraryExportView {
    pub path: String,
    pub bytes: u64,
    pub games: usize,
    pub art: usize,
    /// Null: they did not go.
    pub devices: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportCountsView {
    pub games: u64,
    pub locations: u64,
    pub collections: u64,
    pub tags: u64,
    pub art: u64,
}

/// One location of the copy and where it was found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportLocationView {
    pub id: String,
    pub label: String,
    pub games: u64,
    /// `connected`, `found` or `offline`.
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// The preview of an import (spec §7.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LibraryImportPreviewView {
    pub token: String,
    pub library_name: String,
    pub created_at: i64,
    pub app_version: String,
    pub counts: ImportCountsView,
    pub locations: Vec<ImportLocationView>,
    pub art_bad: usize,
    /// Null: the copy does not have them.
    pub devices: Option<u64>,
    /// The ones of this library, which is set aside.
    pub devices_here: u64,
}

impl From<&ImportPreview> for LibraryImportPreviewView {
    fn from(p: &ImportPreview) -> Self {
        let c = &p.counts;
        LibraryImportPreviewView {
            token: p.token.clone(),
            library_name: p.manifest.library.name.clone(),
            created_at: p.manifest.created_at,
            app_version: p.manifest.app_version.clone(),
            counts: ImportCountsView {
                games: c.games,
                locations: c.locations,
                collections: c.collections,
                tags: c.tags,
                art: c.art,
            },
            locations: p
                .locations
                .iter()
                .map(|l| {
                    let (state, path) = match &l.state {
                        MatchState::Connected => ("connected", None),
                        MatchState::Found { path } => ("found", Some(path.display().to_string())),
                        MatchState::Offline => ("offline", None),
                    };
                    ImportLocationView {
                        id: l.id.clone(),
                        // A location without a volume name shows its last folder.
                        label: l
                            .label
                            .clone()
                            .filter(|n| !n.trim().is_empty())
                            .unwrap_or_else(|| {
                                l.last_path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| l.last_path.display().to_string())
                            }),
                        games: l.games,
                        state,
                        path,
                    }
                })
                .collect(),
            art_bad: p.art_bad,
            devices: p.devices,
            devices_here: p.devices_here,
        }
    }
}

/// What an import did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportAppliedView {
    pub rebound: usize,
    pub offline: usize,
    pub art_copied: usize,
    pub art_skipped: usize,
    /// Where the previous database went (nothing is deleted).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aside: Option<String>,
}

impl AppState {
    fn imports(&self) -> std::sync::MutexGuard<'_, LibraryImports> {
        self.library_imports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// The name the save dialog suggests: the library's, then the date.
    pub fn library_export_name(&self) -> Result<String, IpcError> {
        let db = self.collections_db()?;
        let name = db
            .library()?
            .map(|l| l.name)
            .unwrap_or_else(|| "Coverly".into());
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_control() || "/\\:*?\"<>|".contains(c) {
                    '-'
                } else {
                    c
                }
            })
            .collect();
        let safe = safe.trim().trim_matches('.').to_string();
        let safe = if safe.is_empty() {
            "Coverly".into()
        } else {
            safe
        };
        Ok(format!(
            "{safe}.{}",
            coverly_core::library::export::EXPORT_EXT
        ))
    }

    /// How many bytes an export would write about (the database and,
    /// when asked, the art and the devices).
    pub fn library_export_size(&self, parts: ExportParts) -> Result<u64, IpcError> {
        Ok(self.collections_db()?.export_size(parts)?)
    }

    /// «Exportar biblioteca…» to `dest` (chosen in the save dialog, which
    /// already asked before replacing a file).
    pub fn export_library(
        &self,
        dest: &Path,
        parts: ExportParts,
        overwrite: bool,
    ) -> Result<LibraryExportView, IpcError> {
        let db = self.collections_db()?;
        let locations = self.location_paths(&db)?;
        let report = db.export_to(dest, parts, &self.forbidden_dirs(), &locations, overwrite)?;
        log::info!(
            "library exported: {} games, {} images, {} bytes",
            report.games,
            report.art,
            report.bytes
        );
        Ok(LibraryExportView {
            path: report.path.display().to_string(),
            bytes: report.bytes,
            games: report.games,
            art: report.art,
            devices: report.devices,
        })
    }

    /// «Importar biblioteca…»: checks `path` and keeps its preview ten
    /// minutes. Nothing in the library changes.
    pub fn inspect_library_import(
        &self,
        path: &Path,
    ) -> Result<LibraryImportPreviewView, IpcError> {
        let now = now_unix();
        let preview = inspect(path, self.library_dir(), &*self.resolver(), now)?;
        let view = LibraryImportPreviewView::from(&preview);
        self.imports().keep(self.library_dir(), preview, now);
        Ok(view)
    }

    /// Applies the import of preview `token`.
    pub fn apply_library_import(&self, token: &str) -> Result<ImportAppliedView, IpcError> {
        self.apply_library_import_at(token, now_unix())
    }

    /// [`AppState::apply_library_import`] at time `now` (tests).
    #[doc(hidden)]
    pub fn apply_library_import_at(
        &self,
        token: &str,
        now: i64,
    ) -> Result<ImportAppliedView, IpcError> {
        self.devices.rest()?;
        let preview = self
            .imports()
            .previews
            .remove(token)
            .ok_or(IpcError::ImportExpired)?;
        let result = apply_import(
            self.library_dir(),
            &preview,
            &*self.resolver(),
            &self.forbidden_dirs(),
            now,
        );
        // A refused apply drops its staging folder: a new preview is needed.
        let report = result?;
        self.bump_library_rev();
        self.imports().last_aside = report.aside.clone();
        log::info!(
            "library imported: {} locations re-bound, {} offline, {} images",
            report.rebound,
            report.offline,
            report.art_copied
        );
        self.devices.other_library();
        Ok(ImportAppliedView {
            rebound: report.rebound,
            offline: report.offline,
            art_copied: report.art_copied,
            art_skipped: report.art_skipped,
            aside: report.aside.map(|p| p.display().to_string()),
        })
    }

    /// «Deshacer» of the last import of this session: the previous
    /// database comes back (the imported one is set aside, not deleted).
    pub fn undo_library_import(&self) -> Result<LibraryHomeView, IpcError> {
        self.devices.rest()?;
        let aside = self
            .imports()
            .last_aside
            .take()
            .ok_or(IpcError::UndoExpired)?;
        if let Err(e) = undo_import(self.library_dir(), &aside, now_unix()) {
            self.imports().last_aside = Some(aside);
            return Err(e.into());
        }
        self.bump_library_rev();
        self.devices.other_library();
        log::info!("library import undone");
        self.library_home()
    }
}
