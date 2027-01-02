//! The library itself in the app (library spec §7.2): Inicio's view of
//! the library database, root maintenance, roots opened online or from
//! their snapshot, and the hooks that keep imports and snapshots in step
//! with organise applies and undos. The database is opened per call
//! (WAL, a 5 s busy timeout), so the CLI can use it at the same time.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use coverly_core::devices::bring_job::not_yet;
use coverly_core::identify::names::parse_name;
use coverly_core::library::import::{ImportCounts, ImportMode, ImportRow, ImportStatus};
use coverly_core::library::snapshot::{self, ScannedRoot, SyncOutcome};
use coverly_core::library::{
    location_label, ForbiddenDirs, Library, LibraryDb, LibraryDbError, RootState, RootStatus,
};
use coverly_core::organize::{ApplyError, OrganizeReport};
use coverly_core::profiles::custom::{all_profiles, find_profile, ProfileFile};
use coverly_core::profiles::{games_folder, Profile, LIBRARY_PROFILE_ID};
use coverly_core::scan::{LibraryScan, ScanOptions};
use coverly_core::settings::Settings;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::VolumeResolver;
use coverly_core::write::{list_jobs, JobKind, JobSummary};
use serde::{Deserialize, Serialize};

use crate::error::IpcError;
use crate::library::open::{LocationRef, OpenLibrary, Part};
use crate::library::view::{
    ArtMark, ArtMarks, EntryView, LibraryRootRef, LibraryView, ProfileView, ScanProgressEvent,
    SystemView, WarningView,
};
use crate::library::{open_session_scan, other_covers, OpenRequest};
use crate::state::gallery::overlay_kept;
use crate::state::AppState;
use crate::storage::LibraryHandle;
use coverly_core::identify::overrides::{Overrides, OVERRIDES_FILE};
use coverly_core::library::choices_sync::{import_choices_once, reconcile_choices};

/// The library folder inside the platform data dir (D1).
pub const LIBRARY_DIR: &str = "library";
/// Imports listed in Inicio.
const RECENT_IMPORTS: usize = 5;

/// What Inicio shows of the library (§7.2).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LibraryHomeView {
    pub library: Option<LibraryRefView>,
    pub roots: Vec<RootView>,
    /// Games per system across every root, largest first: the shelf.
    pub systems: Vec<ShelfSystem>,
    pub recent_imports: Vec<ImportView>,
    /// A recent folder to offer as the first root (D18), only while there
    /// is no library.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LibraryRefView {
    pub id: String,
    pub name: String,
    pub layout: String,
}

/// One root and where it is now (§5.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RootView {
    pub id: String,
    /// The volume's name, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Where it is now, else where it was last seen.
    pub path: String,
    pub state: RootState,
    pub main: bool,
    pub games: u64,
    pub bytes: u64,
    pub last_scan_at: Option<i64>,
    /// The paths that hold it when two volumes share its identity.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    /// Online and writable: imports can go there.
    pub writable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShelfSystem {
    pub id: String,
    pub games: u64,
}

/// A folder read by the onboarding before the library exists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProbeView {
    pub path: String,
    pub games: u64,
    /// Games per system, largest first.
    pub systems: Vec<ShelfSystem>,
    /// The device layout the folder looks like, when it is not the
    /// library layout (the onboarding notes it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_profile: Option<String>,
}

/// A library created with its system folders: Inicio, and the structure
/// job that History can undo.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StructureHomeView {
    pub home: LibraryHomeView,
    pub job: String,
}

/// What «Actualizar ruta» checked for a new folder (A.2 D48), paths as
/// strings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PathCheckView {
    pub found: usize,
    pub sampled: usize,
    pub accepted: bool,
    pub old_path: String,
    pub new_path: String,
    pub same_volume: bool,
    pub volume_label: Option<String>,
}

/// What «Deshacer las carpetas creadas» did (library A.2 D51): empty
/// system folders removed, and folders left because they hold files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct StructureUndoView {
    pub removed: usize,
    pub kept: usize,
}

/// One import, for the list in Inicio.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportView {
    pub id: String,
    pub mode: ImportMode,
    pub status: ImportStatus,
    pub job: Option<String>,
    pub root_id: Option<String>,
    pub source: String,
    pub counts: Option<ImportCounts>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

/// A library backup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BackupView {
    pub name: String,
    pub created_at: i64,
    pub bytes: u64,
}

/// `OrganizeRequest.import` (D23): only the root; the rest comes from
/// the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ImportRequest {
    pub root_id: String,
    /// What the rules per system do in this import (storage spec S25).
    #[serde(default)]
    pub rules: RulesRequest,
}

/// `ImportRequest.rules`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RulesRequest {
    /// A system with a rule for another location stays in the pile.
    #[default]
    Follow,
    /// «Importar aquí igualmente».
    Ignore,
    /// «Importar estos N en …»: only the systems with a rule for here.
    Only,
}

impl From<&ImportRow> for ImportView {
    fn from(r: &ImportRow) -> ImportView {
        ImportView {
            id: r.id.clone(),
            mode: r.mode,
            status: r.status,
            job: r.job_id.clone(),
            root_id: r.root_id.clone(),
            source: r.source_path.display().to_string(),
            counts: r.counts.clone(),
            started_at: r.started_at,
            finished_at: r.finished_at,
        }
    }
}

fn root_view(r: &RootStatus) -> RootView {
    let path = r.path.as_ref().unwrap_or(&r.last_path);
    RootView {
        id: r.id.clone(),
        label: r.label.clone(),
        path: path.display().to_string(),
        state: r.state,
        main: r.main,
        games: r.games,
        bytes: r.bytes,
        last_scan_at: r.last_scan_at,
        candidates: r
            .candidates
            .iter()
            .map(|c| c.display().to_string())
            .collect(),
        writable: r.state == RootState::Online
            && r.path
                .as_deref()
                .is_some_and(coverly_core::organize::plan::dir_writable),
    }
}

pub(crate) fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// `coverly-library` and the custom profiles with game folders (D9).
pub fn library_layouts(custom: &[ProfileFile]) -> Vec<String> {
    all_profiles(custom)
        .into_iter()
        .filter(|(p, builtin)| p.id == LIBRARY_PROFILE_ID || (!builtin && p.game_folders))
        .map(|(p, _)| p.id)
        .collect()
}

/// Everything an import or a move needs to record itself once it ends.
pub(crate) struct ImportHook {
    pub lib: LibraryHandle,
    pub import_id: String,
    pub root_id: String,
    /// The location a move takes its games from (storage spec S15).
    pub from_root: Option<String>,
    pub layout: Profile,
    /// Held until the hook is dropped, after [`ImportHook::finish`]: while
    /// it is, no process settles the import (§9).
    pub _lease: Option<coverly_core::library::import::ImportLease>,
}

impl ImportHook {
    /// Records how the apply ended, makes the rows of moved games follow
    /// their files and syncs the snapshots. Never fails the apply: a
    /// database problem is logged.
    pub fn finish(&self, outcome: &Result<OrganizeReport, ApplyError>, in_library: usize) {
        let result = (|| -> Result<(), LibraryDbError> {
            let mut db = self.lib.open()?;
            let (status, counts) = match outcome {
                Ok(report) => {
                    if let Some(job) = &report.job {
                        db.set_import_job(&self.import_id, job)?;
                    }
                    let status = if report.paused.is_some() {
                        ImportStatus::Paused
                    } else if report.failed > 0 && report.copied + report.moved == 0 {
                        ImportStatus::Failed
                    } else {
                        ImportStatus::Done
                    };
                    (status, ImportCounts::from_report(report, in_library))
                }
                Err(_) => (ImportStatus::Failed, ImportCounts::default()),
            };
            db.finish_import(&self.import_id, status, &counts, now_unix())?;
            // Before the scans: a scan first would take a moved game for a
            // new one (storage spec S17).
            self.lib.settle(&mut db)?;
            for root in self.from_root.iter().chain([&self.root_id]) {
                // The other location of a move may be the one that left.
                if let Err(e) = rescan_root(
                    &mut db,
                    root,
                    &self.layout,
                    &self.lib.scan,
                    &self.lib.data_dir,
                    &*self.lib.resolver,
                ) {
                    log::warn!("import {}: {root} not read again: {e}", self.import_id);
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            log::warn!(
                "import {}: the library was not updated: {e}",
                self.import_id
            );
        }
    }
}

/// Scans root `root_id` again when it is online and syncs its snapshot.
pub(crate) fn rescan_root(
    db: &mut LibraryDb,
    root_id: &str,
    layout: &Profile,
    scan: &ScanOptions,
    data_dir: &Path,
    resolver: &dyn VolumeResolver,
) -> Result<SyncOutcome, LibraryDbError> {
    // An offline location is never synced: that would mark its games
    // missing (library A.2 §5.4).
    let root = db.require_online(root_id, resolver)?;
    let Some(path) = root.path.as_deref() else {
        return Ok(SyncOutcome::Skipped);
    };
    // What an import from a device did not finish to bring is not a game yet.
    let scan = ScanOptions {
        not_yet: not_yet(data_dir, root_id, path),
        ..scan.clone()
    };
    let scanned = snapshot::scan_root(path, layout, &SystemDb::builtin(), &scan);
    // Re-checked after the scan: a drive unplugged mid-scan marks nothing.
    snapshot::sync_checked(db, &root, &scanned, resolver, now_unix())
}

/// Marks `kept` every slot of a snapshot part's games the library keeps
/// an image for (tanda B B17): an offline game still shows its art.
fn mark_kept(db: &LibraryDb, root_id: &str, view: &mut LibraryView) {
    for entry in &mut view.entries {
        let Ok(Some(game)) = db.game_by_location_path(root_id, &entry.rel_path) else {
            continue;
        };
        for art in db.chosen_art(&game.id).unwrap_or_default() {
            if art.sha1.is_some() {
                entry.art.set_library_kept(art.slot);
            }
        }
    }
}

/// Gives each entry of a part its library game id and the time the
/// library first saw it (tanda 3.3 §7.1): one query per location.
fn stamp_game_ids(db: &LibraryDb, root_id: &str, view: &mut LibraryView) {
    let ids = match db.game_ids_by_path(root_id) {
        Ok(ids) => ids,
        Err(e) => {
            log::warn!("location {root_id}: game ids not read ({e})");
            return;
        }
    };
    for entry in &mut view.entries {
        if let Some((id, first_seen)) = ids.get(&entry.rel_path) {
            entry.game_id = Some(id.clone());
            entry.added = Some(*first_seen);
        }
    }
}

/// A snapshot part's own view (D20, library A.2 §10.1): the location's
/// games from the database with no art (every mark `unsupported`).
/// Systems and ids are part-local; the merge offsets them.
fn snapshot_part_view(generation: u64, layout: &Profile, scanned: &ScannedRoot) -> LibraryView {
    let db = SystemDb::builtin();
    let mut by_system: BTreeMap<&str, Vec<&snapshot::ScannedGame>> = BTreeMap::new();
    for g in &scanned.games {
        by_system.entry(g.system_id.as_str()).or_default().push(g);
    }
    let mut systems = Vec::new();
    let mut entries = Vec::new();
    for (index, (system_id, games)) in by_system.into_iter().enumerate() {
        let index = u16::try_from(index).unwrap_or(u16::MAX);
        let folder = games
            .first()
            .and_then(|g| g.rel_path.split('/').next())
            .unwrap_or(system_id)
            .to_string();
        systems.push(SystemView {
            index,
            folder: folder.clone(),
            dir: folder,
            system_id: Some(system_id.to_string()),
            name: db
                .get(system_id)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| system_id.to_string()),
            roms: u32::try_from(games.len()).unwrap_or(u32::MAX),
            location_dirs: None,
        });
        for g in games {
            let primary = g.files.iter().find(|f| f.rel_path == g.rel_path);
            let file_name = g.rel_path.rsplit('/').next().unwrap_or(&g.rel_path);
            let ext = match file_name.rsplit_once('.') {
                Some((_, e)) if primary.is_some() => e.to_lowercase(),
                _ => String::new(),
            };
            entries.push(EntryView {
                id: u32::try_from(entries.len()).unwrap_or(u32::MAX),
                system: index,
                rel_path: g.rel_path.clone(),
                dir: g
                    .rel_path
                    .rsplit_once('/')
                    .map(|(d, _)| d.to_string())
                    .unwrap_or_default(),
                name: g.title.clone(),
                ext,
                size: g.files.iter().map(|f| f.size).sum(),
                mtime: primary.map_or(0, |f| f.mtime_ns / 1_000_000_000),
                regions: parse_name(&g.title, false).regions,
                art: ArtMarks::legacy(
                    ArtMark::Unsupported,
                    ArtMark::Unsupported,
                    ArtMark::Unsupported,
                ),
                location: 0,
                game_id: None,
                added: None,
                content: Default::default(),
            });
        }
    }
    LibraryView {
        generation,
        root: String::new(),
        name: String::new(),
        profile: ProfileView {
            id: layout.id.clone(),
            name: layout.name.clone(),
            media: Vec::new(),
            detected: false,
            evidence: Vec::new(),
            fitted: false,
            gamelist: false,
        },
        systems,
        entries,
        warnings: Vec::new(),
        scan_ms: 0,
        loose_files: 0,
        revision_defaults: BTreeMap::new(),
        library: None,
        locations: Vec::new(),
    }
}

/// How a location of the library appears in the open library.
fn location_ref(root: &RootStatus) -> LocationRef {
    LocationRef {
        id: Some(root.id.clone()),
        label: location_label(root),
        path: root.path.clone().unwrap_or_else(|| root.last_path.clone()),
        main: root.main,
        volume_id: Some(root.volume_id.clone()),
    }
}

/// The library side of [`AppState`].
impl AppState {
    /// The library as a worker thread needs it.
    pub(crate) fn library_handle(&self) -> LibraryHandle {
        let cfg = self.fill_config();
        LibraryHandle {
            library_dir: self.library_dir().to_path_buf(),
            data_dir: cfg.data_dir.clone(),
            overrides_dir: cfg.overrides_dir.clone(),
            config_dir: self.config_dir().to_path_buf(),
            resolver: self.resolver(),
            choices_lock: self.choices_lock(),
            prefs: self.prefs(),
            scan: self.scan_options(),
        }
    }

    pub(crate) fn library_db(&self) -> Result<Option<LibraryDb>, IpcError> {
        Ok(LibraryDb::open_existing(self.library_dir())?)
    }

    /// The library database, if one was created (never creates it).
    pub(crate) fn open_library_db(&self) -> Result<Option<LibraryDb>, IpcError> {
        self.library_db()
    }

    pub(crate) fn require_library_db(&self) -> Result<(LibraryDb, Library), IpcError> {
        let db = self
            .library_db()?
            .ok_or_else(|| IpcError::BadRequest("there is no library yet".into()))?;
        let library = db
            .library()?
            .ok_or_else(|| IpcError::BadRequest("there is no library yet".into()))?;
        Ok((db, library))
    }

    /// The library's layout profile.
    pub(crate) fn library_layout(&self, library: &Library) -> Result<Profile, IpcError> {
        find_profile(&self.custom_profiles(), &library.layout)
            .ok_or_else(|| IpcError::UnknownProfile(library.layout.clone()))
    }

    /// The folder a location chosen at `path` is: the one that holds the
    /// systems, also when the person picked the folder around it (D8).
    fn location_folder(&self, layout: &str, path: &str) -> Result<PathBuf, IpcError> {
        let path = std::path::absolute(Path::new(path)).map_err(|e| IpcError::Io(e.to_string()))?;
        Ok(match find_profile(&self.custom_profiles(), layout) {
            Some(layout) => games_folder(&layout, &path, &SystemDb::builtin()),
            // Refused by name when it is used.
            None => path,
        })
    }

    /// Folders a root may not be or hold (D10).
    pub(crate) fn forbidden_dirs(&self) -> ForbiddenDirs {
        let (cache, data) = self.base_dirs();
        let mut app = vec![
            cache.to_path_buf(),
            data.to_path_buf(),
            self.config_dir().to_path_buf(),
            self.fill_config().data_dir.clone(),
        ];
        app.dedup();
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        ForbiddenDirs { home, app }
    }

    /// Imports left `applying` by a process that stopped become `paused`
    /// or `failed` (§9). A live import (this app's or a CLI's) holds its
    /// lease and is left alone. Then the rows of moved games follow their
    /// files (storage spec S17): every reader and every scan comes after.
    pub(crate) fn settle_imports(&self, db: &mut LibraryDb) {
        let data_dir = self.fill_config().data_dir.clone();
        let resumable = |import: &str, job: Option<&str>| {
            coverly_core::library::import::resumable_job(&data_dir, import, job)
        };
        if let Err(e) = db.settle_interrupted(&resumable) {
            log::warn!("cannot settle interrupted imports: {e}");
        }
        if let Err(e) = self.library_handle().settle(db) {
            log::warn!("cannot settle moved games: {e}");
        }
    }

    pub(crate) fn home_of(&self, db: &mut LibraryDb) -> Result<LibraryHomeView, IpcError> {
        let Some(library) = db.library()? else {
            return Ok(self.empty_home());
        };
        self.settle_imports(db);
        let roots = db.refresh_roots(&*self.resolver())?;
        Ok(LibraryHomeView {
            library: Some(LibraryRefView {
                id: library.id,
                name: library.name,
                layout: library.layout,
            }),
            roots: roots.iter().map(root_view).collect(),
            systems: snapshot::systems_across_roots(db)?
                .into_iter()
                .map(|(id, games)| ShelfSystem { id, games })
                .collect(),
            recent_imports: db
                .recent_imports(RECENT_IMPORTS)?
                .iter()
                .map(ImportView::from)
                .collect(),
            suggestion: None,
        })
    }

    /// No library yet: the most recent folder opened with the library
    /// layout, as a suggestion (D18).
    fn empty_home(&self) -> LibraryHomeView {
        let settings: Settings = self.settings();
        let suggestion = settings
            .library
            .recent
            .iter()
            .filter(|r| r.profile_id == LIBRARY_PROFILE_ID && r.path.is_dir())
            .max_by_key(|r| r.opened_at)
            .map(|r| r.path.display().to_string());
        LibraryHomeView {
            suggestion,
            ..LibraryHomeView::default()
        }
    }

    /// Inicio's library (`library_home`): never creates the database.
    pub fn library_home(&self) -> Result<LibraryHomeView, IpcError> {
        match LibraryDb::open_existing(self.library_dir()) {
            Ok(None) => Ok(self.empty_home()),
            Ok(Some(mut db)) => self.home_of(&mut db),
            Err(LibraryDbError::Newer { .. }) => Err(IpcError::LibraryNewer {
                backup: LibraryDb::newest_usable_backup(self.library_dir()).map(Into::into),
            }),
            Err(e) => Err(e.into()),
        }
    }

    /// Creates the library with `roots` (the first is the main root).
    pub fn create_library(
        &self,
        name: &str,
        layout: &str,
        roots: &[String],
    ) -> Result<LibraryHomeView, IpcError> {
        if let Some(db) = self.library_db()? {
            if db.library()?.is_some() {
                return Err(IpcError::LibraryExists);
            }
        }
        let roots: Vec<PathBuf> = roots
            .iter()
            .map(|r| self.location_folder(layout, r))
            .collect::<Result<_, _>>()?;
        let mut db = LibraryDb::open(self.library_dir())?;
        let created = db.create_library(
            name,
            layout,
            &roots,
            &library_layouts(&self.custom_profiles()),
            &self.forbidden_dirs(),
            &*self.resolver(),
        );
        match created {
            Ok(library) => {
                log::info!("library «{}» created ({} roots)", library.name, roots.len());
                self.bump_library_rev();
                self.home_of(&mut db)
            }
            Err(e) => {
                // A refused first create leaves no empty database behind.
                if db.library().ok().flatten().is_none() {
                    drop(db);
                    remove_database(self.library_dir());
                }
                Err(e.into())
            }
        }
    }

    pub fn add_library_root(&self, path: &str) -> Result<LibraryHomeView, IpcError> {
        let (mut db, library) = self.require_library_db()?;
        let path = self.location_folder(&library.layout, path)?;
        db.add_root(&path, &self.forbidden_dirs(), &*self.resolver())?;
        {
            self.bump_library_rev();
            self.home_of(&mut db)
        }
    }

    pub fn remove_library_root(&self, root_id: &str) -> Result<LibraryHomeView, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        db.remove_root(root_id)?;
        {
            self.bump_library_rev();
            self.home_of(&mut db)
        }
    }

    pub fn locate_library_root(
        &self,
        root_id: &str,
        path: &str,
    ) -> Result<LibraryHomeView, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        db.locate_root(root_id, Path::new(path), &*self.resolver())?;
        {
            self.bump_library_rev();
            self.home_of(&mut db)
        }
    }

    pub fn pick_library_root(
        &self,
        root_id: &str,
        path: &str,
    ) -> Result<LibraryHomeView, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        db.pick_root(root_id, Path::new(path), &*self.resolver())?;
        {
            self.bump_library_rev();
            self.home_of(&mut db)
        }
    }

    /// Opens root `root_id`: the whole library opens (library A.2 D27);
    /// kept for the tanda A webview until it calls `open_my_library`.
    pub fn open_library_root(
        &self,
        _root_id: &str,
        emit: &mut dyn FnMut(ScanProgressEvent),
    ) -> Result<LibraryView, IpcError> {
        self.open_my_library(emit)
    }

    /// Opens the library as one merged view (library A.2 D27–D29): each
    /// online location is scanned (its snapshot synced from that scan,
    /// re-checked first), each offline, missing or ambiguous one comes
    /// from its snapshot. A location whose scan fails shows its snapshot
    /// with a warning. Never remembered as a recent folder.
    pub fn open_my_library(
        &self,
        emit: &mut dyn FnMut(ScanProgressEvent),
    ) -> Result<LibraryView, IpcError> {
        let (mut db, library) = self.require_library_db()?;
        let layout = self.library_layout(&library)?;
        self.settle_imports(&mut db);
        let generation = self.begin_open();
        emit(ScanProgressEvent {
            generation,
            done: 0,
            total: 0,
            folder: String::new(),
            roms: 0,
        });
        let settings = self.settings();
        let custom = self.custom_profiles();
        let resolver = self.resolver();
        let systems = SystemDb::builtin();
        let choices = self.read_choices();
        let roots = db.refresh_roots(&*resolver)?;
        let mut parts = Vec::with_capacity(roots.len());
        for root in &roots {
            let location = location_ref(root);
            if let (RootState::Online, Some(path)) = (root.state, &root.path) {
                let opened = open_session_scan(
                    &OpenRequest {
                        path,
                        profile_id: Some(&layout.id),
                        scan: &self.scan_options(),
                        generation,
                        custom: &custom,
                        default_profile: None,
                        settings: Some(&settings),
                    },
                    &systems,
                    &mut |p| emit(ScanProgressEvent::new(generation, p)),
                );
                match opened {
                    Ok((session, mut view, scan)) => {
                        if !choices.is_empty() {
                            for (v, e) in view.entries.iter_mut().zip(&session.entries) {
                                overlay_kept(&mut v.art, &choices, &e.rom.path);
                            }
                        }
                        self.sync_from_scan(&mut db, root, path, &scan, &session.profile);
                        stamp_game_ids(&db, &root.id, &mut view);
                        let covers = other_covers(path, &scan, &view, &systems);
                        parts.push(Arc::new(
                            Part::live(location, session, view, true).with_other_covers(covers),
                        ));
                        continue;
                    }
                    Err(e) => {
                        log::warn!("location {}: not read ({e}); showing its snapshot", root.id);
                        let scanned = snapshot::load(&db, &root.id)?;
                        let mut view = snapshot_part_view(generation, &layout, &scanned);
                        mark_kept(&db, &root.id, &mut view);
                        stamp_game_ids(&db, &root.id, &mut view);
                        view.warnings.push(WarningView {
                            path: path.display().to_string(),
                            message: format!("this location could not be read: {e}"),
                        });
                        parts.push(Arc::new(Part::snapshot(
                            location,
                            RootState::Offline,
                            root.last_scan_at.unwrap_or(0),
                            view,
                        )));
                        continue;
                    }
                }
            }
            let scanned = snapshot::load(&db, &root.id)?;
            let mut view = snapshot_part_view(generation, &layout, &scanned);
            mark_kept(&db, &root.id, &mut view);
            stamp_game_ids(&db, &root.id, &mut view);
            parts.push(Arc::new(Part::snapshot(
                location,
                root.state,
                root.last_scan_at.unwrap_or(0),
                view,
            )));
        }
        // The first open with sheets: the existing art choices of every
        // online location become the library's own (tanda B §7.4).
        let online: Vec<RootStatus> = roots
            .iter()
            .filter(|r| r.state == RootState::Online)
            .cloned()
            .collect();
        let overrides_dir = self.fill_config().overrides_dir.clone();
        let imported = if online.is_empty() {
            Ok(0)
        } else {
            import_choices_once(
                &mut db,
                self.library_dir(),
                &overrides_dir,
                &choices,
                &online,
                now_unix(),
            )
        };
        if let Err(e) = imported {
            log::warn!("art choices not imported into the library: {e}");
        }
        let library_ref = LibraryRootRef {
            id: library.id.clone(),
            name: library.name.clone(),
        };
        let (open, view) = OpenLibrary::build(generation, Some(library_ref), parts);
        self.install(open)?;
        log::info!(
            "library «{}» opened: {} locations, {} games",
            library.name,
            view.locations.len(),
            view.entries.len()
        );
        Ok(view)
    }

    /// A folder as the onboarding's «Ya tengo juegos» shows it before
    /// anything is created (library A.2 §9.4): its games and systems read
    /// with the library layout, and the device layout it looks like.
    /// Read-only; never creates the database.
    pub fn probe_library_folder(&self, path: &str) -> Result<ProbeView, IpcError> {
        let chosen =
            std::path::absolute(Path::new(path)).map_err(|e| IpcError::Io(e.to_string()))?;
        if !chosen.is_dir() {
            return Err(IpcError::NotFound(chosen.display().to_string()));
        }
        let path = self.location_folder(LIBRARY_PROFILE_ID, &chosen.display().to_string())?;
        let layout = find_profile(&self.custom_profiles(), LIBRARY_PROFILE_ID)
            .ok_or_else(|| IpcError::UnknownProfile(LIBRARY_PROFILE_ID.into()))?;
        let scanned =
            snapshot::scan_root(&path, &layout, &SystemDb::builtin(), &self.scan_options());
        let mut per: BTreeMap<String, u64> = BTreeMap::new();
        for g in &scanned.games {
            *per.entry(g.system_id.clone()).or_default() += 1;
        }
        let mut systems: Vec<ShelfSystem> = per
            .into_iter()
            .map(|(id, games)| ShelfSystem { id, games })
            .collect();
        systems.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| a.id.cmp(&b.id)));
        let device_profile = coverly_core::profiles::detect(&chosen)
            .into_iter()
            .map(|d| d.profile_id)
            .find(|id| id != LIBRARY_PROFILE_ID);
        Ok(ProbeView {
            path: path.display().to_string(),
            games: scanned.games.len() as u64,
            systems,
            device_profile,
        })
    }

    /// Adds a location (A.2 D36): a folder whose files match an offline
    /// location is refused with `location-matches`, so the webview offers
    /// «Actualizar ruta» instead of a second copy.
    pub fn add_library_location(&self, path: &str) -> Result<LibraryHomeView, IpcError> {
        let (mut db, library) = self.require_library_db()?;
        let path = self.location_folder(&library.layout, path)?;
        db.add_location(&path, &self.forbidden_dirs(), &*self.resolver())?;
        self.bump_library_rev();
        self.home_of(&mut db)
    }

    /// «Actualizar ruta», step one (A.2 D48): what Coverly would check
    /// before pointing location `id` at `path`; nothing is written.
    /// `location-online` while it is connected; `root-invalid` as the
    /// update.
    pub fn check_location_path(&self, id: &str, path: &str) -> Result<PathCheckView, IpcError> {
        let (db, _) = self.require_library_db()?;
        let path = std::path::absolute(Path::new(path)).map_err(|e| IpcError::Io(e.to_string()))?;
        let c = db.check_location_path(id, &path, &self.forbidden_dirs(), &*self.resolver())?;
        Ok(PathCheckView {
            found: c.found,
            sampled: c.sampled,
            accepted: c.accepted,
            old_path: c.old_path.display().to_string(),
            new_path: c.new_path.display().to_string(),
            same_volume: c.same_volume,
            volume_label: c.volume_label,
        })
    }

    /// «Actualizar ruta» (A.2 D37): an offline or missing location now
    /// lives at `path`; refused for a connected one and for a folder that
    /// does not hold its files.
    pub fn update_location_path(&self, id: &str, path: &str) -> Result<LibraryHomeView, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        let path = std::path::absolute(Path::new(path)).map_err(|e| IpcError::Io(e.to_string()))?;
        db.update_location_path(id, &path, &self.forbidden_dirs(), &*self.resolver())
            .map_err(|e| match e {
                LibraryDbError::RootMismatch => IpcError::LocationMismatch,
                e => e.into(),
            })?;
        self.bump_library_rev();
        self.home_of(&mut db)
    }

    /// Where «Empiezo de cero» proposes the library (A.2 D41): the
    /// Documents folder's `ROMs`, never looked at until the user creates.
    pub fn default_fresh_location(&self) -> String {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_default();
        let xdg = std::env::var_os("XDG_DOCUMENTS_DIR").map(PathBuf::from);
        fresh_location(&home, xdg, cfg!(target_os = "linux"))
            .display()
            .to_string()
    }

    /// Undoes the «Empiezo de cero» structure job `job` (library A.2
    /// D51): its empty system folders go; a folder that holds files stays
    /// (counted in `kept`); the library and its main folder stay.
    /// `bad-request` for any other journal or one already undone.
    pub fn undo_library_structure(&self, job: &str) -> Result<StructureUndoView, IpcError> {
        let data_dir = self.fill_config().data_dir.clone();
        let summary = list_jobs(&data_dir)?
            .into_iter()
            .find(|j| j.job == job && j.kind == JobKind::Structure && !j.undone)
            .ok_or_else(|| IpcError::BadRequest(format!("{job} is not a structure job to undo")))?;
        self.check_job_places(&summary)?;
        let _writing = self.jobs().begin_manual()?;
        let report = coverly_core::write::undo_job(&data_dir, job)?;
        Ok(StructureUndoView {
            removed: report.dirs_removed.len(),
            kept: report.dirs_kept.len(),
        })
    }

    /// «Empiezo de cero» (A.2 D40): creates the system folders of
    /// `systems` in an empty (or absent) `location` as an undoable
    /// structure job, then the library on it. A refused library takes
    /// the folders back.
    pub fn create_library_structure(
        &self,
        name: &str,
        layout: &str,
        location: &str,
        systems: &[String],
    ) -> Result<StructureHomeView, IpcError> {
        let path =
            std::path::absolute(Path::new(location)).map_err(|e| IpcError::Io(e.to_string()))?;
        if !coverly_core::library::structure::is_empty_or_absent(&path) {
            return Err(IpcError::StructureExists);
        }
        if let Some(db) = self.library_db()? {
            if db.library()?.is_some() {
                return Err(IpcError::LibraryExists);
            }
        }
        let profile = find_profile(&self.custom_profiles(), layout)
            .ok_or_else(|| IpcError::UnknownProfile(layout.into()))?;
        let data_dir = self.fill_config().data_dir.clone();
        // Made here so that the journal can name the disk it is on.
        std::fs::create_dir_all(&path).map_err(|e| IpcError::Io(e.to_string()))?;
        let report = coverly_core::library::structure::create_structure(
            &path,
            &profile,
            systems,
            &SystemDb::builtin(),
            &data_dir,
            &coverly_core::write::JournalTag {
                disks: coverly_core::library::moves::job_disks(&*self.resolver(), &path, None),
                ..Default::default()
            },
        )
        .map_err(|e| match e {
            coverly_core::library::structure::StructureError::NotEmpty(_) => {
                IpcError::StructureExists
            }
            coverly_core::library::structure::StructureError::UnknownSystem(s) => {
                IpcError::BadRequest(format!("unknown system {s}"))
            }
            other => IpcError::Io(other.to_string()),
        })?;
        match self.create_library(name, layout, &[path.display().to_string()]) {
            Ok(home) => Ok(StructureHomeView {
                home,
                job: report.job,
            }),
            Err(e) => {
                if let Err(u) = coverly_core::write::undo_job(&data_dir, &report.job) {
                    log::warn!("structure {} not taken back: {u}", report.job);
                }
                Err(e)
            }
        }
    }

    /// The library's location rows (the monitor's cache); empty when
    /// there is no library.
    pub fn location_rows(&self) -> Result<Vec<coverly_core::library::LocationRow>, IpcError> {
        match self.library_db()? {
            Some(db) => Ok(db.location_rows()?),
            None => Ok(Vec::new()),
        }
    }

    /// Whether a fill gathers or applies, or an organise or duplicates
    /// apply runs: a refresh would swap the view under it.
    pub(crate) fn writes_running(&self) -> bool {
        use crate::dedupe::view::DedupeJobState;
        use crate::organize::view::OrganizeJobState;
        self.jobs().busy()
            || self.devices.copying.is_running()
            || self
                .organize_job()
                .is_some_and(|j| j.state == OrganizeJobState::Applying)
            || self
                .dedupe_job()
                .is_some_and(|j| j.state == DedupeJobState::Applying)
    }

    /// Reads location `location_id` again after a reconnect (library A.2
    /// D29): scanned outside the lock, then installed as a new generation
    /// that reuses every other part. A newer open or refresh in between
    /// makes this one `stale-library`.
    pub fn refresh_location(
        &self,
        generation: u64,
        location_id: &str,
        emit: &mut dyn FnMut(ScanProgressEvent),
    ) -> Result<LibraryView, IpcError> {
        if self.writes_running() {
            return Err(IpcError::JobRunning);
        }
        let current = self.open_library(generation)?;
        let k = current
            .slots
            .iter()
            .position(|s| s.part.location.id.as_deref() == Some(location_id))
            .ok_or_else(|| IpcError::BadRequest("that location is not in this view".into()))?;
        let (mut db, library) = self.require_library_db()?;
        let layout = self.library_layout(&library)?;
        self.settle_imports(&mut db);
        let root = db.resolve_root(location_id, &*self.resolver())?;
        let (RootState::Online, Some(path)) = (root.state, root.path.clone()) else {
            return Err(IpcError::LocationOffline {
                volume: location_label(&root),
            });
        };
        let settings = self.settings();
        let custom = self.custom_profiles();
        let (session, mut view, scan) = open_session_scan(
            &OpenRequest {
                path: &path,
                profile_id: Some(&layout.id),
                scan: &self.scan_options(),
                generation,
                custom: &custom,
                default_profile: None,
                settings: Some(&settings),
            },
            &SystemDb::builtin(),
            &mut |p| emit(ScanProgressEvent::new(generation, p)),
        )?;
        let choices = self.read_choices();
        if !choices.is_empty() {
            for (v, e) in view.entries.iter_mut().zip(&session.entries) {
                overlay_kept(&mut v.art, &choices, &e.rom.path);
            }
        }
        self.sync_from_scan(&mut db, &root, &path, &scan, &session.profile);
        stamp_game_ids(&db, &root.id, &mut view);
        let covers = other_covers(&path, &scan, &view, &SystemDb::builtin());
        let part = Arc::new(
            Part::live(location_ref(&root), session, view, true).with_other_covers(covers),
        );
        let parts: Vec<Arc<Part>> = current
            .slots
            .iter()
            .enumerate()
            .map(|(i, s)| {
                if i == k {
                    Arc::clone(&part)
                } else {
                    Arc::clone(&s.part)
                }
            })
            .collect();
        let view = self.install_refreshed(generation, current.library.clone(), parts)?;
        log::info!("location «{}» read again", location_label(&root));
        Ok(view)
    }

    fn sync_from_scan(
        &self,
        db: &mut LibraryDb,
        root: &RootStatus,
        path: &Path,
        scan: &LibraryScan,
        profile: &Profile,
    ) {
        // A root is the folder holding the system folders (D8): an
        // emptied root, which the open no longer fits, is that folder.
        let roms = snapshot::roms_dir(path, profile);
        let roms = if roms.is_dir() {
            roms
        } else {
            path.to_path_buf()
        };
        let scanned = ScannedRoot::from_scan(scan, path, &roms).with_sizes(
            scan,
            path,
            profile,
            &SystemDb::builtin(),
        );
        let result = snapshot::sync_checked(db, root, &scanned, &*self.resolver(), now_unix());
        match result {
            Ok(outcome) => {
                self.reconcile_after_sync(db, root, &outcome);
                self.spawn_ra_pass(&root.id);
                self.spawn_ids_pass(&root.id);
            }
            Err(e) => log::warn!("root {}: snapshot not saved: {e}", root.id),
        }
    }

    /// After a sync of `root` (tanda B §7.4): renamed games keep their
    /// art choices and manual identities, and the choices mirror and the
    /// library's own art rows agree. A failure is logged: the scan stays.
    pub(crate) fn reconcile_after_sync(
        &self,
        db: &mut LibraryDb,
        root: &RootStatus,
        outcome: &SyncOutcome,
    ) {
        let SyncOutcome::Synced { moved, .. } = outcome else {
            return;
        };
        let cfg = self.fill_config();
        let overrides_path = cfg.overrides_dir.join(OVERRIDES_FILE);
        let mut overrides = Overrides::load_for_update(&overrides_path);
        let mut failed = None;
        let mut overrides_changed = false;
        let saved = self.update_choices_if(&cfg, |choices| {
            let before = choices.clone();
            let ids_before = overrides.clone();
            match reconcile_choices(
                db,
                self.library_dir(),
                &cfg.overrides_dir,
                choices,
                &mut overrides,
                root,
                moved,
                now_unix(),
            ) {
                Ok(_) => {
                    overrides_changed = overrides != ids_before;
                    *choices != before
                }
                Err(e) => {
                    failed = Some(e);
                    false
                }
            }
        });
        if let Some(e) = failed {
            log::warn!("root {}: art choices not reconciled: {e}", root.id);
        }
        if let Err(e) = saved {
            log::warn!("root {}: art choices not saved: {e}", root.id);
        }
        if overrides_changed {
            if let Err(e) = overrides.save(&overrides_path) {
                log::warn!("root {}: manual identities not saved: {e}", root.id);
            }
        }
    }

    pub fn library_backups(&self) -> Result<Vec<BackupView>, IpcError> {
        Ok(LibraryDb::backups(self.library_dir())
            .into_iter()
            .map(|b| BackupView {
                name: b.name,
                created_at: b.created_at,
                bytes: b.bytes,
            })
            .collect())
    }

    /// Puts backup `name` in place of the database (the current file is
    /// kept aside, never deleted).
    pub fn restore_library_backup(&self, name: &str) -> Result<LibraryHomeView, IpcError> {
        let mut db = LibraryDb::restore(self.library_dir(), name)?;
        {
            self.bump_library_rev();
            self.home_of(&mut db)
        }
    }

    /// The import options of `req` (D13, D14, D23): the root, the
    /// library's layout and the preset; the webview's layout, target,
    /// flat, game folders and duplicates are ignored.
    pub(crate) fn import_options(
        &self,
        import: &ImportRequest,
        source: &Path,
        mut base: coverly_core::organize::OrganizeOptions,
        mode: Option<coverly_core::organize::TransferMode>,
    ) -> Result<(coverly_core::organize::OrganizeOptions, Profile), IpcError> {
        let (db, library) = self.require_library_db()?;
        let layout = self.library_layout(&library)?;
        let roots = db.roots(&*self.resolver())?;
        let root = roots
            .iter()
            .find(|r| r.id == import.root_id)
            .ok_or_else(|| IpcError::BadRequest("unknown root".into()))?;
        let path = match (root.state, &root.path) {
            (RootState::Online, Some(p)) => p.clone(),
            (RootState::Ambiguous, _) => return Err(IpcError::RootAmbiguous),
            _ => return Err(IpcError::RootMissing),
        };
        let every: Vec<PathBuf> = roots
            .iter()
            .map(|r| r.path.clone().unwrap_or_else(|| r.last_path.clone()))
            .collect();
        coverly_core::library::import::check_source(source, &every)?;
        if !coverly_core::organize::plan::dir_writable(&path) {
            return Err(IpcError::RootReadOnly);
        }
        let mode = match mode {
            Some(coverly_core::organize::TransferMode::Move) => ImportMode::Move,
            _ => ImportMode::Copy,
        };
        base.layout = layout.id.clone();
        let mut opts = coverly_core::library::import::preset(base, &library, &path, mode);
        opts.game_folders = Some(layout.game_folders);
        opts.rules = match import.rules {
            RulesRequest::Ignore => None,
            r => Some(coverly_core::library::import::rules_for(
                &db,
                &root.id,
                r == RulesRequest::Only,
            )?),
        };
        Ok((opts, layout))
    }

    /// Claims the import of an apply into `root_id` (§9): refused when
    /// another import of the library is applying, or when `disks`, the ones
    /// the plan was made with, are not there any more.
    pub(crate) fn claim_import(
        &self,
        root_id: &str,
        plan: &coverly_core::organize::OrganizePlan,
        mode: ImportMode,
        disks: Option<&coverly_core::write::JobDisks>,
    ) -> Result<(coverly_core::organize::ImportTag, ImportHook), IpcError> {
        let (mut db, library) = self.require_library_db()?;
        let source = plan.source_root.as_path();
        // The location is where the plan says, with its own disk in it.
        coverly_core::library::moves::check_place(
            &db,
            &*self.resolver(),
            root_id,
            &plan.target_root,
        )?;
        let layout = self.library_layout(&library)?;
        let volume = coverly_core::volumes::volume_identity(source).map(|v| v.id);
        self.settle_imports(&mut db);
        let (row, lease) = db.claim_import(root_id, source, volume.as_deref(), mode, now_unix())?;
        coverly_core::library::job_disks::confirm_claimed(
            &mut db,
            &*self.resolver(),
            &row.id,
            disks,
            plan,
        )?;
        let tag = coverly_core::organize::ImportTag {
            library_id: library.id,
            import_id: row.id.clone(),
        };
        Ok((
            tag,
            self.import_hook(row.id, root_id.to_string(), None, layout, Some(lease)),
        ))
    }

    fn import_hook(
        &self,
        import_id: String,
        root_id: String,
        from_root: Option<String>,
        layout: Profile,
        lease: Option<coverly_core::library::import::ImportLease>,
    ) -> ImportHook {
        ImportHook {
            _lease: lease,
            lib: self.library_handle(),
            import_id,
            root_id,
            from_root,
            layout,
        }
    }

    /// The hook of a resumed import job (its plan carries the tag): the
    /// import goes back to `applying` under a new lease, refused with
    /// `ImportRunning` while another import of the library applies. Any
    /// other problem (no library, another library's tag) resumes the job
    /// without recording it, as before.
    pub(crate) fn resume_hook(
        &self,
        tag: &coverly_core::organize::ImportTag,
    ) -> Result<Option<ImportHook>, IpcError> {
        let Ok((mut db, library)) = self.require_library_db() else {
            return Ok(None);
        };
        if library.id != tag.library_id {
            return Ok(None);
        }
        let Ok(row) = db.import(&tag.import_id) else {
            return Ok(None);
        };
        let (Some(root_id), Ok(layout)) = (row.root_id.clone(), self.library_layout(&library))
        else {
            return Ok(None);
        };
        self.settle_imports(&mut db);
        let lease = match db.reclaim_import(&row.id) {
            Ok(lease) => lease,
            Err(LibraryDbError::ImportRunning) => return Err(LibraryDbError::ImportRunning.into()),
            Err(e) => {
                log::warn!("import {}: resume not recorded: {e}", row.id);
                return Ok(None);
            }
        };
        Ok(Some(self.import_hook(
            row.id,
            root_id,
            row.from_root,
            layout,
            Some(lease),
        )))
    }

    /// After an undo that stopped at one of `jobs`: the games of each that
    /// is a move are looked for again.
    pub(crate) fn note_half_undone(&self, jobs: &[JobSummary]) {
        let Ok((mut db, _)) = self.require_library_db() else {
            return;
        };
        for j in jobs {
            if let Err(e) = db.unsettle_move(&j.job) {
                log::warn!("job {}: half undone, not recorded: {e}", j.job);
            }
        }
        self.settle_imports(&mut db);
        // The rest of an undo that one file did not let end went back.
        let tagged = jobs.iter().filter(|j| {
            matches!(j.kind, JobKind::Organize | JobKind::Dedupe | JobKind::Bring)
                && !matches!(
                    coverly_core::write::job_import(&self.fill_config().data_dir, &j.job),
                    Ok(Some(_))
                )
        });
        let tagged = tagged.filter_map(|j| j.location.as_ref());
        let roots: BTreeSet<String> = tagged.map(|l| l.root_id.clone()).collect();
        self.sync_after_undo(&mut db, roots);
    }

    /// After undoing organise jobs: each that was an import is marked
    /// undone, the games of a move go back to where their files are, and
    /// the locations they touched are synced (best effort).
    pub(crate) fn note_undone(&self, jobs: &[JobSummary]) {
        let data_dir = self.fill_config().data_dir.clone();
        let imports: Vec<&JobSummary> = jobs
            .iter()
            .filter(|j| {
                matches!(
                    coverly_core::write::job_import(&data_dir, &j.job),
                    Ok(Some(_))
                )
            })
            .collect();
        // Files set aside in a location (storage spec S29) carry its tag.
        let tagged = jobs
            .iter()
            .filter(|j| matches!(j.kind, JobKind::Organize | JobKind::Dedupe | JobKind::Bring))
            .filter_map(|j| j.location.as_ref());
        let mut roots: BTreeSet<String> = tagged.map(|l| l.root_id.clone()).collect();
        if imports.is_empty() && roots.is_empty() {
            return;
        }
        let Ok((mut db, _)) = self.require_library_db() else {
            return;
        };
        for j in imports {
            if let Ok(Some(row)) = db.import_by_job(&j.job) {
                roots.extend(row.root_id);
                roots.extend(row.from_root);
            }
            if let Err(e) = db.mark_undone(&j.job, now_unix()) {
                log::warn!("import job {}: undo not recorded: {e}", j.job);
            }
        }
        self.settle_imports(&mut db);
        self.sync_after_undo(&mut db, roots);
    }

    /// Reads locations `roots` again after an undo (best effort).
    fn sync_after_undo(&self, db: &mut LibraryDb, roots: BTreeSet<String>) {
        if roots.is_empty() {
            return;
        }
        let Ok(Some(library)) = db.library() else {
            return;
        };
        let Ok(layout) = self.library_layout(&library) else {
            return;
        };
        let scan = self.scan_options();
        let data_dir = self.fill_config().data_dir.clone();
        for root in roots {
            match rescan_root(db, &root, &layout, &scan, &data_dir, &*self.resolver()) {
                Ok(outcome) => {
                    if let Ok(status) = db.resolve_root(&root, &*self.resolver()) {
                        self.reconcile_after_sync(db, &status, &outcome);
                    }
                }
                Err(e) => log::warn!("root {root}: snapshot not synced after undo: {e}"),
            }
        }
    }
}

/// Removes a database file just created by a refused create (and its WAL
/// files); the folder stays.
fn remove_database(dir: &Path) {
    for name in [
        coverly_core::library::LIBRARY_FILE.to_string(),
        format!("{}-wal", coverly_core::library::LIBRARY_FILE),
        format!("{}-shm", coverly_core::library::LIBRARY_FILE),
    ] {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

/// `<Documents>/ROMs` (capital R, lowercase s: Miguel, 2026-12-19): the
/// home's `Documents`, or on Linux `$XDG_DOCUMENTS_DIR` when set. Only a
/// path; nothing is read.
fn fresh_location(home: &Path, xdg_documents: Option<PathBuf>, linux: bool) -> PathBuf {
    let docs = xdg_documents
        .filter(|d| linux && d.is_absolute())
        .unwrap_or_else(|| home.join("Documents"));
    docs.join("ROMs")
}

#[cfg(test)]
mod fresh_location_tests {
    use super::fresh_location;
    use std::path::{Path, PathBuf};

    #[test]
    fn macos_and_windows_propose_documents_roms() {
        let got = fresh_location(Path::new("/Users/ana"), None, false);
        assert_eq!(got, PathBuf::from("/Users/ana/Documents/ROMs"));
    }

    #[test]
    fn linux_uses_the_xdg_documents_folder() {
        // Absolute on the host running the test (a `/data/Docs` is not
        // absolute on Windows).
        let docs = std::env::temp_dir().join("Docs");
        let got = fresh_location(Path::new("/home/ana"), Some(docs.clone()), true);
        assert_eq!(got, docs.join("ROMs"));
    }

    #[test]
    fn linux_without_xdg_still_proposes_documents_roms() {
        let got = fresh_location(Path::new("/home/ana"), None, true);
        assert_eq!(got, PathBuf::from("/home/ana/Documents/ROMs"));
    }

    #[test]
    fn the_folder_is_spelled_roms_with_a_lowercase_s() {
        let got = fresh_location(Path::new("/Users/ana"), None, false);
        assert_eq!(got.file_name().and_then(|n| n.to_str()), Some("ROMs"));
    }
}
