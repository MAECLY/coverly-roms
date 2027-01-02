//! App-wide state behind the IPC commands: the open library session, the
//! generation counter that lets a newer open supersede an older one, and
//! the settings (loaded once, saved on every change; each job keeps the
//! snapshot it started with). Free of Tauri types so it is unit-testable.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use coverly_core::art::children::{ChildMedia, ChildOrigin, SkipWhy};
use coverly_core::art::choices::{ArtChoice, CHOICES_DIR};
use coverly_core::art::{resolve_art, target_path};
use coverly_core::audit::{
    build_report, write_csv, write_csv_locations, LibraryAudit, LocationAudit,
};
use coverly_core::cache::{Cache, CACHE_FILE};
use coverly_core::catalog::latest::{LatestVersions, NoTitleList};
use coverly_core::catalog::TitleNames;
use coverly_core::credentials::{
    store_secret, CredentialError, CredentialKey, CredentialStatus, CredentialStore, MemoryStore,
    Presence, SourceKeys,
};
use coverly_core::devices::bring_job::not_yet_anywhere;
use coverly_core::fill::{
    read_children_art, remove_art_and, write_child_image, write_local_image, ArtError,
    FillSettings, ManualOptions, RomRef,
};
use coverly_core::gather::{Scope, CATALOGUES_ID};
use coverly_core::identify::dat::DatStore;
use coverly_core::identify::overrides::{
    forget_manual, remember_manual, Overrides, OVERRIDES_FILE,
};
use coverly_core::integrations::status::{Origin, Seen};
use coverly_core::jobs::{write_report_csv, ApplyOptions, ItemErrorKind, ItemStatus};
use coverly_core::library::job_disks::{
    check_kept_disks, dedupe_disks, job_disks, still_the_disks,
};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::organize::evidence::OnlineLookup;
use coverly_core::organize::online::ScreenScraperLookup;
use coverly_core::organize::{
    apply_organize, load_plan, plan_from_survey, probe_folder, resume_organize, survey,
    Decision as OrganizeDecision, LargeConfirm, OrganizeEnv, OrganizeOptions, OrganizePlan,
    OsMetaProbe,
};
use coverly_core::plan::{Decision, Plan};
use coverly_core::profiles::custom::{
    all_profiles, find_profile, preview_paths, validate_profile, PreviewExample, ProfileFile,
    ProfileStore, PROFILES_DIR,
};
use coverly_core::profiles::{builtin_profiles, fit_to_root, has_frontend, Media, Profile};
use coverly_core::progress::NoProgress;
use coverly_core::settings::{
    backup_settings, load_settings_with_renames, save_settings, FieldError, FieldErrorCode,
    LoadReport, RecentLibrary, Settings,
};
use coverly_core::sources::screenscraper::{ScreenScraperSource, SsConfig};
use coverly_core::sources::{Candidate, SourceTrouble, TroubleKind};
use coverly_core::systems::SystemDb;
use coverly_core::write::{
    group_members, job_targets, list_jobs, new_group_id, undo_group, undo_jobs_until_error,
    undone_jobs, HeldDisks, JobDisks, JobKind, JobSummary, JournalTag, LocationTag,
    OverwritePolicy, WriteError,
};

use crate::device_bring::{with_later, Undone};
use crate::error::IpcError;
use crate::integrations::board::{Asking, Observer};
use crate::jobs::view::{
    candidate_view, candidate_views, candidates_of, CandidateView, DecisionIn, ExportFormat,
    FillRequest, JobHistoryView, JobState, JobView, MovedHistoryView, SourceAnswerView, UndoView,
};
use crate::jobs::{
    with_env, FillConfig, JobEvents, JobManager, JobPlace, ManualWrite, OfflineSkip, PartSpec,
    PlaceCheck,
};
use crate::library::art::{inside_root, media_name, MAX_ART_BYTES};
use crate::library::details::GameDetailsView;
use crate::library::identify::IdentityView;
use crate::library::open::{folder_location, OpenLibrary, Part};
use crate::library::refresh::{ids_for_art_paths, refresh_entries, subset_scan, EntryArtUpdate};
use crate::library::view::{
    ChildArtReadView, ChildSkipView, LibraryRootRef, LibrarySettingsView, LibraryView, RecentView,
    ScanProgressEvent,
};
use crate::library::{open_session_scan, OpenRequest, Session};
use crate::organize::view::{
    DropRestView, FolderProbeView, OrganizeJobView, OrganizePlanView, OrganizeRequest,
    OrganizeUndoView,
};
use crate::organize::{ApplyStart, OrganizeEvents, OrganizeManager, StoredPlan, Throttle};
use crate::prefs::{SettingsUpdateView, SettingsView};
use crate::profiles::{ProfileInfoView, ProfilePreviewView, ProfileSaveView};
use crate::storage::LegEnd;
use coverly_core::archive::external::{discover, discover_with, FoundTool, Search};
use coverly_core::archive::{Limits, ToolsOnDemand};
use coverly_core::dedupe::archive::ArchiveEntryListing;
use coverly_core::dedupe::disc::ReaderDiscProbe;
use coverly_core::dedupe::keys::{DiskBytes, FileBytes};
use coverly_core::dedupe::{
    apply_dedupe, load_dedupe_plan, plan_dedupe, plan_dedupe_locations, regroup, resume_dedupe,
    set_keeper, DedupeEnv, DedupeOptions, DedupePart, QuarantineChoice,
};
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::write::trash::{OsTrash, TrashBackend};

use crate::dedupe::view::{DedupeJobView, DedupePlanView, DedupeRequest};
use crate::dedupe::{
    ArtSource as DedupeArt, DedupeEvents, DedupeManager, StoredDedupe, Throttle as DedupeThrottle,
};
use coverly_core::dedupe::art::{libretro_cached_url, OfflineHttp};
use coverly_core::jobs::ArtStore;
use coverly_core::sources::libretro::{LibretroConfig, LibretroSource, INDEX_TTL_SECS};

pub struct AppState {
    latest: AtomicU64,
    /// Shared with a background Extras add, which refreshes the entry's
    /// counts when it ends (part D D13).
    pub(crate) session: Arc<Mutex<Option<Arc<OpenLibrary>>>>,
    /// Wakes the location monitor when a write finds its drive gone
    /// (library A.2 §6.2); nothing until the monitor starts.
    nudge: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Bumped by every command that changes the library's locations, so
    /// the monitor reads them again only then.
    library_rev: AtomicU64,
    config_dir: PathBuf,
    /// Shared with a move between locations, whose worker makes the default
    /// revisions follow (storage spec S19).
    prefs: Arc<Mutex<Prefs>>,
    /// Folders, endpoints and test timings; the settings complete it.
    base: FillConfig,
    jobs: JobManager,
    picks: Mutex<Option<EntryPick>>,
    /// Serialises every load-change-save of `art-choices.json` in this
    /// process, so two writers never drop each other's pin (nor sweep a
    /// kept image the other just stored).
    choices_lock: Arc<Mutex<()>>,
    /// Size cap of the library's own art store (tanda B B13).
    pub(crate) art_store_cap: u64,
    /// Where IGDB and its token are asked (tests point them elsewhere).
    pub(crate) igdb_config: coverly_core::metadata::igdb::IgdbConfig,
    searches: Mutex<Option<EntrySearch>>,
    credentials: Arc<dyn CredentialStore>,
    /// The source keys last read from `credentials`, so drawing thumbnails
    /// or listing history never goes back to the keychain.
    keys: Mutex<KeyCache>,
    /// What the last connection test or job said about each integration
    /// and the last ScreenScraper quota seen (memory only, spec §12.4).
    integrations: Arc<crate::integrations::board::Board>,
    /// Organise plans by id and the survey in progress.
    organize: OrganizeManager,
    /// Moves between locations as planned (storage spec).
    pub(crate) moves: crate::storage::MovePlans,
    /// Duplicates plans by id, the plan being made and the apply.
    dedupe: DedupeManager,
    /// Where duplicates go when sent to the Trash, and where undo looks for
    /// them (the OS Trash; tests use a fake one).
    trash: Arc<dyn TrashBackend>,
    /// How duplicates planning opens loose files (a seam to count reads).
    file_bytes: Arc<dyn FileBytes>,
    /// Where external archive tools are looked for (`None` = this
    /// process's `PATH` and the fixed locations; tests point it elsewhere).
    tool_search: Option<Search>,
    /// The optional Switch catalogue, opened on first use (adjustments
    /// D2–D10); dropped before its file is deleted.
    catalog: Mutex<catalog::CatalogHandle>,
    /// Stops the running catalogue download.
    catalog_cancel: AtomicBool,
    /// Ends the running move of pictures.
    pub(crate) covers_cancel: AtomicBool,
    /// Where the catalogue files are read from (`None` = blawar/titledb;
    /// tests use a mock server).
    catalog_base: Option<String>,
    /// The language the webview last said it shows (`es-ES`, `en`…), for
    /// the catalogue's region file while the language setting is automatic.
    ui_locale: Mutex<Option<String>>,
    /// The offline title list that knows a title's newest version (the 3.1
    /// seam, part C D6): [`NoTitleList`] until 3.1 ships one.
    title_list: Box<dyn LatestVersions>,
    /// The last Extras listing of each entry of the open library, by
    /// revision (part D D22, P-4).
    extras: Arc<Mutex<crate::library::extras::ExtrasCache>>,
    /// The paths of the last OS drops, by token (part D D11, P-5).
    drops: Mutex<crate::library::extras::DropTokens>,
    /// Add plans for the add dialog and the running adds (part D D13).
    adds: Arc<Mutex<crate::library::extras::AddPlans>>,
    /// What «Imágenes» remembers: the sizes it read, the last removal.
    pub(crate) images: Mutex<crate::library::images::ImagesState>,
    /// The library database folder: `<platform data dir>/library`, never
    /// the job data folder (library spec D1).
    library_dir: PathBuf,
    /// Finds the volumes a library root may be on (tests use a fake one).
    resolver: Arc<dyn coverly_core::volumes::VolumeResolver>,
    /// Collection import previews, kept ten minutes (tanda 3.3 K21).
    import_previews: Mutex<crate::library::collections::ImportPreviews>,
    /// Play-import previews, kept ten minutes (tanda C C11).
    play_previews: Mutex<crate::library::player::PlayPreviews>,
    /// RetroAchievements: its API base (tests point it elsewhere), the
    /// one-request-a-second limiter, the account read once per key
    /// generation, and the background post-scan pass (tanda D).
    pub(crate) ra: crate::library::achievements::RaRuntime,
    /// GameTDB's own lists, opened on first use (block 3.1, tanda 2).
    pub(crate) gametdb: Mutex<Option<Arc<coverly_core::metadata::gametdb_store::GametdbStore>>>,
    /// The background reading of serials and title ids after a scan
    /// (block 3.1, tanda 2).
    pub(crate) ids: crate::library::ids_pass::IdsRuntime,
    /// The running library check (tanda D §7.1): one at a time.
    pub(crate) checks: Arc<crate::library::integrity::CheckManager>,
    /// The devices' reads and what the user answered about them.
    pub(crate) devices: crate::devices::Devices,
    /// Library import previews by token, kept ten minutes, and the last
    /// import of this session (tanda D T22, T23).
    pub(crate) library_imports: Mutex<crate::library::export::LibraryImports>,
}

/// A snapshot of the stored keys, dropped when a credential is saved or
/// removed. `generation` keeps a read that raced a save from being kept.
#[derive(Default)]
struct KeyCache {
    generation: u64,
    keys: Option<SourceKeys>,
    /// Which keys hold a usable value, from the same read as `keys`.
    presence: Vec<(CredentialKey, bool)>,
    /// Why the last read failed, with what could be used all the same.
    failed: Option<(SourceKeys, CredentialError)>,
}

/// The settings in use and what loading them had to do.
pub(crate) struct Prefs {
    pub(crate) settings: Settings,
    report: LoadReport,
}

/// The candidates last listed in the drawer, so a pick names one of them.
struct EntryPick {
    generation: u64,
    id: u32,
    media: Media,
    plan: Plan,
    /// The SteamGridDB game the images came from («Cargar más», D22).
    sgdb_game: Option<u64>,
    /// Pages of SteamGridDB images listed so far (1 = the first).
    pages: u8,
    /// Listed against the virtual slot of a layout that lacks it (D26):
    /// a pick is kept in Coverly, never written.
    kept: bool,
}

/// The candidates last found by "Search by title", so a pick names one of them.
struct EntrySearch {
    generation: u64,
    id: u32,
    media: Media,
    /// The update or DLC searched for («Buscar arte», D11); `None` for the
    /// entry's own art. One search at a time: a child's search makes a
    /// pick from the entry's earlier search fail («search first») rather
    /// than write the wrong image, and the other way round.
    child: Option<u32>,
    candidates: Vec<Candidate>,
}

fn json_to<T: serde::Serialize>(w: &mut BufWriter<File>, v: &T) -> io::Result<()> {
    serde_json::to_writer_pretty(w, v).map_err(io::Error::other)
}

/// The IPC error of a failed (or paused) item.
pub(crate) fn item_error(kind: ItemErrorKind, message: &str) -> IpcError {
    let m = message.to_string();
    match kind {
        ItemErrorKind::NoArt | ItemErrorKind::Network => IpcError::Network(m),
        ItemErrorKind::Decode => IpcError::BadImage(m),
        ItemErrorKind::WriteDenied => IpcError::WriteDenied(m),
        ItemErrorKind::DiskFull => IpcError::DiskFull,
        ItemErrorKind::NameInvalid => IpcError::NameInvalid(m),
        ItemErrorKind::OutsideRoot => IpcError::OutsideLibrary(m),
        ItemErrorKind::VolumeGone => IpcError::VolumeGone(m),
        ItemErrorKind::Io => IpcError::Io(m),
    }
}

/// The reports of a group's journals as one (counts and paths summed).
fn merged_undo(reports: Vec<coverly_core::write::UndoReport>) -> coverly_core::write::UndoReport {
    let mut it = reports.into_iter();
    let Some(mut first) = it.next() else {
        return coverly_core::write::UndoReport {
            job: String::new(),
            removed: Vec::new(),
            restored: Vec::new(),
            skipped_modified: Vec::new(),
            skipped_occupied: Vec::new(),
            dirs_removed: Vec::new(),
            dirs_kept: Vec::new(),
            archive_lost: Vec::new(),
        };
    };
    for r in it {
        first.removed.extend(r.removed);
        first.restored.extend(r.restored);
        first.skipped_modified.extend(r.skipped_modified);
        first.skipped_occupied.extend(r.skipped_occupied);
        first.dirs_removed.extend(r.dirs_removed);
        first.dirs_kept.extend(r.dirs_kept);
        first.archive_lost.extend(r.archive_lost);
    }
    first
}

fn absolute_root(session: &Session) -> Result<PathBuf, IpcError> {
    std::path::absolute(&session.root).map_err(|e| IpcError::Io(e.to_string()))
}

/// Where the profile stores `media` for entry `id`.
pub(crate) fn art_target(session: &Session, id: u32, media: Media) -> Result<PathBuf, IpcError> {
    let entry = &session.entries[id as usize];
    let sys = &session.systems[entry.system as usize];
    let db = SystemDb::builtin();
    let system = db.get(&entry.system_id).ok_or(IpcError::UnknownEntry(id))?;
    target_path(
        &absolute_root(session)?,
        &session.profile,
        &sys.dir,
        system,
        &entry.rom.rel_dir,
        &entry.rom.stem,
        media,
    )
    .ok_or_else(|| IpcError::BadRequest("this layout cannot store that media".into()))
}

/// A picked file, at most [`MAX_ART_BYTES`].
fn read_capped(file: &Path) -> Result<Vec<u8>, IpcError> {
    let shown = file.display().to_string();
    let meta = fs::metadata(file).map_err(|_| IpcError::Unreadable(shown.clone()))?;
    if !meta.is_file() {
        return Err(IpcError::BadImage(shown));
    }
    if meta.len() > MAX_ART_BYTES {
        return Err(IpcError::ArtTooLarge(meta.len()));
    }
    let mut bytes = Vec::new();
    File::open(file)
        .and_then(|f| f.take(MAX_ART_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| IpcError::Io(e.to_string()))?;
    if bytes.len() as u64 > MAX_ART_BYTES {
        return Err(IpcError::ArtTooLarge(bytes.len() as u64));
    }
    Ok(bytes)
}

/// The art file `path` a duplicates plan recorded, when its canonical path
/// stays inside `root`'s (a symlink out of the library is refused) and it
/// is a file of at most [`MAX_ART_BYTES`]. Every failure is `None`.
fn read_plan_art(root: &Path, path: &Path) -> Option<Vec<u8>> {
    let (canon_root, canon) = match (fs::canonicalize(root), fs::canonicalize(path)) {
        (Ok(r), Ok(p)) => (r, p),
        _ => {
            log::debug!("duplicates art: {} is unreadable", path.display());
            return None;
        }
    };
    if !canon.starts_with(&canon_root) {
        log::warn!(
            "duplicates art: {} is outside the library, not served",
            path.display()
        );
        return None;
    }
    let meta = fs::metadata(&canon).ok()?;
    if !meta.is_file() || meta.len() > MAX_ART_BYTES {
        log::debug!("duplicates art: {} is not a servable file", path.display());
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(&canon)
        .and_then(|f| f.take(MAX_ART_BYTES + 1).read_to_end(&mut bytes))
        .ok()?;
    (bytes.len() as u64 <= MAX_ART_BYTES).then_some(bytes)
}

/// Refuses a job data folder inside the library (backups would become
/// library files, and a scan would list them).
fn check_data_dir(cfg: &FillConfig, session: &Session) -> Result<(), IpcError> {
    let root = absolute_root(session)?;
    let data = std::path::absolute(&cfg.data_dir).map_err(|e| IpcError::Io(e.to_string()))?;
    let canon = fs::canonicalize(&data).ok();
    if data.starts_with(&root)
        || data.starts_with(&session.root_canon)
        || canon.is_some_and(|c| c.starts_with(&session.root_canon))
    {
        return Err(IpcError::BadRequest(
            "the backup folder is inside the library".into(),
        ));
    }
    Ok(())
}

/// A folder a duplicates plan looks in, with its layout, and the id and
/// name of the library location it is.
type DedupePlace = (PathBuf, Profile, Option<(String, String)>);

/// Refuses an organise write whose backup folder (journals, saved plans)
/// is inside the pile or the organised folder: like a fill, the journal
/// must never live in the tree it writes to (a later fill there would be
/// refused, and the files of the job would be organised with the pile).
pub(crate) fn check_organize_data_dir(cfg: &FillConfig, roots: &[&Path]) -> Result<(), IpcError> {
    let data = std::path::absolute(&cfg.data_dir).map_err(|e| IpcError::Io(e.to_string()))?;
    let canon = fs::canonicalize(&data).ok();
    for root in roots {
        let abs = std::path::absolute(root).map_err(|e| IpcError::Io(e.to_string()))?;
        let root_canon = fs::canonicalize(&abs).ok();
        let inside = data.starts_with(&abs)
            || root_canon.as_ref().is_some_and(|r| {
                data.starts_with(r) || canon.as_ref().is_some_and(|c| c.starts_with(r))
            });
        if inside {
            return Err(IpcError::BadRequest(
                "the backup folder is inside the folder being organised".into(),
            ));
        }
    }
    Ok(())
}

mod catalog;
mod extras;
pub(crate) mod gallery;

use gallery::{
    append_candidates, check_style, choice_of, overlay_kept, replace_sgdb, sgdb_game_of,
    GALLERY_MAX_ASSETS,
};
pub use gallery::{CandidateOpts, SgdbGamePick, SgdbGameView};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Built-in and custom profile ids.
fn known_ids(custom: &[ProfileFile]) -> Vec<String> {
    builtin_profiles()
        .into_iter()
        .map(|p| p.id)
        .chain(custom.iter().map(|c| c.id.clone()))
        .collect()
}

/// The custom profiles folder: the setting, else `<config>/profiles`.
fn custom_dir_store(config_dir: &Path, custom_dir: Option<&Path>) -> ProfileStore {
    ProfileStore::new(custom_dir.map_or_else(|| config_dir.join(PROFILES_DIR), Path::to_path_buf))
}

/// The top-level groups that differ (never values: they may be paths).
fn changed_groups(before: &Settings, after: &Settings) -> Vec<String> {
    let (Ok(serde_json::Value::Object(a)), Ok(serde_json::Value::Object(b))) =
        (serde_json::to_value(before), serde_json::to_value(after))
    else {
        return Vec::new();
    };
    b.iter()
        .filter(|(k, v)| a.get(*k) != Some(*v))
        .map(|(k, _)| k.clone())
        .collect()
}

fn write_export(
    dest: &Path,
    f: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> Result<(), IpcError> {
    let mut w = BufWriter::new(File::create(dest).map_err(|e| IpcError::Io(e.to_string()))?);
    f(&mut w)
        .and_then(|()| w.flush())
        .map_err(|e| IpcError::Io(e.to_string()))
}

/// Whether `there` is the game that was read as `rom`: by its kind, and by
/// its size when it is one file.
fn is_the_rom(there: &Path, rom: &coverly_core::scan::RomEntry) -> bool {
    std::fs::metadata(there).is_ok_and(|m| {
        if rom.is_dir {
            m.is_dir()
        } else {
            m.is_file() && (!rom.companions.is_empty() || m.len() == rom.size)
        }
    })
}

fn most_of(found: usize, sampled: usize) -> bool {
    found * 100 >= sampled * coverly_core::library::roots::LOCATE_PERCENT
}

/// The disk at `root` is `want`, the one the games of `session` were read
/// from. A card without a serial answers to its path, as any other put
/// there does: it is told by its games.
fn same_disk(
    r: &dyn coverly_core::volumes::VolumeResolver,
    root: &Path,
    want: &str,
    session: &Session,
) -> bool {
    use coverly_core::library::roots::LOCATE_SAMPLE;
    let Some(now) = r.identity(root).filter(|v| v.id == want) else {
        return false;
    };
    let games = &session.entries;
    if !now.weak || games.is_empty() {
        return true;
    }
    let sample = || games.iter().step_by(games.len().div_ceil(LOCATE_SAMPLE));
    let found = sample().filter(|e| is_the_rom(&e.rom.path, &e.rom));
    most_of(found.count(), sample().count())
}

impl AppState {
    /// Loads the settings of `config_dir` once (a broken file never fails:
    /// defaults for the bad parts, a backup, a notice in [`Self::settings_view`]).
    pub fn new(config_dir: PathBuf, base: FillConfig) -> AppState {
        let mut store = custom_dir_store(&config_dir, None);
        let mut loaded = store.load_all();
        let (mut settings, mut report) =
            load_settings_with_renames(&config_dir, &known_ids(&loaded.files), &loaded.renamed);
        // Custom profiles elsewhere: the default profile may be one of them.
        if let Some(dir) = settings.advanced.custom_dir.clone() {
            store = ProfileStore::new(dir);
            loaded = store.load_all();
            let (s, r) =
                load_settings_with_renames(&config_dir, &known_ids(&loaded.files), &loaded.renamed);
            settings = s;
            if r.notice.is_some() {
                report = r;
            }
        }
        // A custom profile kept under a new id (game folders spec D2):
        // the settings that followed it are saved first, then the file
        // moves to its new id, so the next start renames nothing.
        if !loaded.renamed.is_empty() && save_settings(&config_dir, &settings).is_ok() {
            let _ = store.persist_renames(&loaded);
        }
        AppState {
            latest: AtomicU64::new(0),
            session: Arc::new(Mutex::new(None)),
            nudge: Mutex::new(None),
            library_rev: AtomicU64::new(0),
            config_dir,
            prefs: Arc::new(Mutex::new(Prefs { settings, report })),
            jobs: JobManager::default(),
            picks: Mutex::new(None),
            choices_lock: Arc::default(),
            moves: Default::default(),
            art_store_cap: coverly_core::library::art_store::MAX_ART_STORE,
            igdb_config: coverly_core::metadata::igdb::IgdbConfig::default(),
            searches: Mutex::new(None),
            credentials: Arc::new(MemoryStore::default()),
            keys: Mutex::new(KeyCache::default()),
            integrations: Arc::default(),
            organize: OrganizeManager::default(),
            dedupe: DedupeManager::default(),
            trash: Arc::new(OsTrash),
            file_bytes: Arc::new(DiskBytes),
            tool_search: None,
            catalog: Mutex::new(None),
            catalog_cancel: AtomicBool::new(false),
            covers_cancel: AtomicBool::new(false),
            catalog_base: None,
            ui_locale: Mutex::new(None),
            title_list: Box::new(NoTitleList),
            extras: Arc::new(Mutex::new(Default::default())),
            drops: Mutex::new(Default::default()),
            adds: Arc::new(Mutex::new(Default::default())),
            images: Mutex::default(),
            library_dir: base.data_dir.join(crate::library_db::LIBRARY_DIR),
            resolver: Arc::new(coverly_core::volumes::OsVolumeResolver),
            import_previews: Mutex::new(Default::default()),
            play_previews: Mutex::new(Default::default()),
            ra: Default::default(),
            gametdb: Mutex::new(None),
            ids: Default::default(),
            checks: Default::default(),
            devices: Default::default(),
            library_imports: Mutex::new(Default::default()),
            base,
        }
    }

    /// Looks for library roots with `resolver` instead of the OS (tests).
    pub fn with_volume_resolver(
        mut self,
        resolver: Arc<dyn coverly_core::volumes::VolumeResolver>,
    ) -> AppState {
        self.resolver = resolver;
        self
    }

    /// The library database folder (library spec D1).
    pub fn library_dir(&self) -> &Path {
        &self.library_dir
    }

    pub(crate) fn choices_lock(&self) -> Arc<Mutex<()>> {
        Arc::clone(&self.choices_lock)
    }

    pub(crate) fn prefs(&self) -> Arc<Mutex<Prefs>> {
        Arc::clone(&self.prefs)
    }

    pub(crate) fn organize_manager(&self) -> &OrganizeManager {
        &self.organize
    }

    pub(crate) fn move_plans(&self) -> &crate::storage::MovePlans {
        &self.moves
    }

    pub(crate) fn trash_backend(&self) -> Arc<dyn TrashBackend> {
        Arc::clone(&self.trash)
    }

    /// The collection import previews (tanda 3.3 K21).
    pub fn import_previews(&self) -> &Mutex<crate::library::collections::ImportPreviews> {
        &self.import_previews
    }

    /// The play-import previews (tanda C C11).
    pub fn play_previews(&self) -> &Mutex<crate::library::player::PlayPreviews> {
        &self.play_previews
    }

    pub(crate) fn trash(&self) -> &dyn TrashBackend {
        &*self.trash
    }

    /// The name of a location, as it is shown.
    pub(crate) fn location_label(&self, id: &str) -> Option<String> {
        self.location_labels().remove(id)
    }

    pub(crate) fn resolver(&self) -> Arc<dyn coverly_core::volumes::VolumeResolver> {
        Arc::clone(&self.resolver)
    }

    /// The platform cache and data folders (never the job data folder).
    pub(crate) fn base_dirs(&self) -> (&Path, &Path) {
        (&self.base.cache_dir, &self.base.data_dir)
    }

    /// Asks IGDB and its token at `config` instead of the real hosts (tests).
    pub fn with_igdb_config(
        mut self,
        config: coverly_core::metadata::igdb::IgdbConfig,
    ) -> AppState {
        self.igdb_config = config;
        self
    }

    /// Caps the library's art store at `bytes` instead of 2 GiB (tests).
    pub fn with_art_store_cap(mut self, bytes: u64) -> AppState {
        self.art_store_cap = bytes;
        self
    }

    /// Asks `list` for a title's newest version instead of nobody (tests).
    pub fn with_title_list(mut self, list: Box<dyn LatestVersions>) -> AppState {
        self.title_list = list;
        self
    }

    /// Looks for external archive tools with `search` instead of this
    /// process's `PATH` (tests).
    pub fn with_tool_search(mut self, search: Search) -> AppState {
        self.tool_search = Some(search);
        self
    }

    /// Sends duplicates to `trash` (and undoes from it) instead of the OS
    /// Trash (tests).
    pub fn with_trash(mut self, trash: Arc<dyn TrashBackend>) -> AppState {
        self.trash = trash;
        self
    }

    /// Opens loose files for duplicates planning through `bytes` (tests
    /// count the reads).
    pub fn with_file_bytes(mut self, bytes: Arc<dyn FileBytes>) -> AppState {
        self.file_bytes = bytes;
        self
    }

    /// The external archive tools of this machine (each banner is read
    /// once per call: a tool installed meanwhile shows up).
    fn found_tools(&self) -> Vec<FoundTool> {
        match &self.tool_search {
            Some(search) => discover_with(search, &[]),
            None => discover(&[]),
        }
    }

    /// Uses `store` for source credentials (the OS keychain in the app).
    pub fn with_credentials(mut self, store: Arc<dyn CredentialStore>) -> AppState {
        self.credentials = store;
        self.forget_keys();
        self
    }

    /// The usable source keys (what a fill sends, and what makes a source
    /// ready): read from the store once, then remembered until a
    /// credential is saved or removed. A failing read is not remembered.
    pub fn source_keys(&self) -> SourceKeys {
        self.read_keys().0
    }

    /// Per credential key, whether a usable value is stored (never the
    /// value), from the same cached read as [`Self::source_keys`]; `Err`
    /// when the keychain could not be read.
    pub fn key_presence(&self) -> Presence {
        self.read_keys().1
    }

    fn read_keys(&self) -> (SourceKeys, Presence) {
        let generation = {
            let cache = lock(&self.keys);
            if let Some(k) = &cache.keys {
                return (k.clone(), Ok(cache.presence.clone()));
            }
            // Asking again would show the system's prompt again.
            if let Some((k, e @ CredentialError::Denied)) = &cache.failed {
                return (k.clone(), Err(e.clone()));
            }
            cache.generation
        };
        let (keys, presence) = SourceKeys::read_with_presence(self.credentials.as_ref());
        let mut cache = lock(&self.keys);
        if cache.generation == generation {
            match &presence {
                Ok(p) => {
                    cache.keys = Some(keys.clone());
                    cache.presence = p.clone();
                    cache.failed = None;
                }
                Err(e) => cache.failed = Some((keys.clone(), e.clone())),
            }
            drop(cache);
            // The status bar shows what was read, and does not read it.
            self.integrations.changed();
        }
        (keys, presence)
    }

    /// What the last read of the keychain said, without reading it.
    pub(crate) fn known_presence(&self) -> Option<Presence> {
        let cache = lock(&self.keys);
        match (&cache.keys, &cache.failed) {
            (Some(_), _) => Some(Ok(cache.presence.clone())),
            (None, Some((_, e))) => Some(Err(e.clone())),
            (None, None) => None,
        }
    }

    /// The person wants to try again after refusing the keychain.
    pub(crate) fn retry_keychain(&self) {
        lock(&self.keys).failed = None;
    }

    pub(crate) fn observer_since(&self, generation: u64) -> Observer {
        Observer::new(Arc::clone(&self.integrations), generation)
    }

    pub(crate) fn integrations_changed(&self) {
        self.integrations.changed();
    }

    /// What to call when the status of a service changed (the app sends an
    /// event; once, at start).
    pub fn on_integrations_changed(&self, notify: Arc<dyn Fn() + Send + Sync>) {
        self.integrations.on_change(notify);
    }

    /// The in-memory integration health (connection tests, job troubles).
    pub(crate) fn integration_book(
        &self,
    ) -> std::sync::MutexGuard<'_, crate::integrations::HealthBook> {
        self.integrations.book()
    }

    /// Bumped whenever a credential is saved or removed.
    pub(crate) fn key_generation(&self) -> u64 {
        lock(&self.keys).generation
    }

    pub(crate) fn forget_keys(&self) {
        let mut cache = lock(&self.keys);
        cache.generation += 1;
        cache.keys = None;
        cache.failed = None;
        self.integrations.set_generation(cache.generation);
    }

    /// Where source credentials are kept.
    pub fn credentials(&self) -> &dyn CredentialStore {
        self.credentials.as_ref()
    }

    /// The settings in use.
    pub fn settings(&self) -> Settings {
        lock(&self.prefs).settings.clone()
    }

    /// How a scan goes: with the settings in use, and what the cache knows of
    /// the archives.
    pub(crate) fn scan_options(&self) -> ScanOptions {
        let settings = self.settings();
        ScanOptions {
            archive_notes: Some(self.base.cache_dir.join(CACHE_FILE)),
            not_yet: not_yet_anywhere(&settings.data_dir(&self.base.data_dir)),
            ..settings.scan_options()
        }
    }

    /// The settings with what loading them had to do, and the external
    /// archive tools found.
    pub fn settings_view(&self) -> SettingsView {
        let view = {
            let p = lock(&self.prefs);
            SettingsView::new(p.settings.clone(), &p.report)
        };
        view.with_tools(&self.found_tools())
    }

    /// The custom profiles folder.
    pub fn custom_store(&self) -> ProfileStore {
        custom_dir_store(
            &self.config_dir,
            self.settings().advanced.custom_dir.as_deref(),
        )
    }

    /// The custom profiles that load (bad files are skipped).
    pub fn custom_profiles(&self) -> Vec<ProfileFile> {
        self.custom_store().load().0
    }

    /// Built-in and custom profile ids.
    pub fn known_profiles(&self) -> Vec<String> {
        known_ids(&self.custom_profiles())
    }

    /// Validates and saves `patch`; field problems come back as data and
    /// nothing is saved then.
    pub fn update_settings(
        &self,
        patch: &serde_json::Value,
    ) -> Result<SettingsUpdateView, IpcError> {
        let known = self.known_profiles();
        let mut p = lock(&self.prefs);
        match p.settings.with_patch(patch, &known) {
            Err(errors) => Ok(SettingsUpdateView {
                settings: p.settings.clone(),
                errors,
                reopen: false,
            }),
            Ok(next) => {
                save_settings(&self.config_dir, &next)
                    .map_err(|e| IpcError::Settings(e.to_string()))?;
                let reopen = p.settings.needs_reopen(&next);
                log::info!(
                    "settings saved: {}",
                    changed_groups(&p.settings, &next).join(", ")
                );
                let before = std::mem::replace(&mut p.settings, next.clone());
                p.report = LoadReport::default();
                drop(p);
                self.catalog_settings_changed(&before, &next);
                if before.sources.metadata.igdb && !next.sources.metadata.igdb {
                    self.forget_igdb_answers();
                }
                Ok(SettingsUpdateView {
                    settings: next,
                    errors: Vec::new(),
                    reopen,
                })
            }
        }
    }

    /// Defaults again (recent libraries kept), after a backup copy.
    pub fn reset_settings(&self) -> Result<SettingsView, IpcError> {
        let mut p = lock(&self.prefs);
        backup_settings(&self.config_dir, "reset")
            .map_err(|e| IpcError::Settings(e.to_string()))?;
        let mut next = Settings::default();
        next.library.recent = p.settings.library.recent.clone();
        save_settings(&self.config_dir, &next).map_err(|e| IpcError::Settings(e.to_string()))?;
        log::info!("settings reset to defaults");
        p.settings = next;
        p.report = LoadReport::default();
        let view = SettingsView::new(p.settings.clone(), &p.report);
        drop(p);
        Ok(view.with_tools(&self.found_tools()))
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    /// `<app data dir>/logs` (never the backup location).
    pub fn logs_dir(&self) -> PathBuf {
        self.base.data_dir.join("logs")
    }

    /// The fill configuration with the current settings: each job keeps
    /// the snapshot it started with.
    pub fn fill_config(&self) -> Arc<FillConfig> {
        let s = self.settings();
        // Before the keys: one saved in between is newer than the run.
        let observer = self.observer();
        Arc::new(FillConfig {
            observer: Some(observer),
            cache_dir: self.base.cache_dir.clone(),
            data_dir: s.data_dir(&self.base.data_dir),
            endpoints: self.base.endpoints.clone(),
            net: NetConfig {
                min_interval: self.base.net.min_interval,
                backoff_base: self.base.net.backoff_base,
                ..s.net_config()
            },
            overrides_dir: self.base.overrides_dir.clone(),
            library_dir: Some(self.library_dir.clone()),
            settings: s,
            keys: self.source_keys(),
        })
    }

    /// Bytes used by the cache (database and downloaded art).
    pub fn cache_usage(&self) -> u64 {
        coverly_core::cache::cache_usage(&self.base.cache_dir)
    }

    /// Clears the cache; refused while a job or a manual write runs.
    pub fn clear_cache(&self) -> Result<u64, IpcError> {
        let _writing = self.jobs.begin_manual()?;
        coverly_core::cache::clear_cache(&self.base.cache_dir)
            .map_err(|e| IpcError::Io(e.to_string()))
    }

    /// Reserves the generation of a new open; any older open in flight
    /// will be [`IpcError::Superseded`].
    pub fn begin_open(&self) -> u64 {
        self.latest.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Makes `library` the open library unless a newer open began.
    pub fn install(&self, library: OpenLibrary) -> Result<(), IpcError> {
        let mut slot = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if self.latest.load(Ordering::SeqCst) != library.generation {
            return Err(IpcError::Superseded);
        }
        *slot = Some(Arc::new(library));
        Ok(())
    }

    /// Installs `parts` as the generation after `generation`, unless
    /// another open or refresh began since (compare-and-swap under the
    /// slot lock): the refreshed view.
    pub(crate) fn install_refreshed(
        &self,
        generation: u64,
        library: Option<LibraryRootRef>,
        parts: Vec<Arc<Part>>,
    ) -> Result<LibraryView, IpcError> {
        let mut slot = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        let same = slot.as_ref().is_some_and(|s| s.generation == generation);
        if !same || self.latest.load(Ordering::SeqCst) != generation {
            return Err(IpcError::StaleLibrary);
        }
        let next = self.begin_open();
        let (open, view) = OpenLibrary::build(next, library, parts);
        *slot = Some(Arc::new(open));
        Ok(view)
    }

    /// The open library, if it is `generation`.
    pub fn open_library(&self, generation: u64) -> Result<Arc<OpenLibrary>, IpcError> {
        let slot = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        match slot.as_ref() {
            None => Err(IpcError::NoLibrary),
            Some(s) if s.generation != generation => Err(IpcError::StaleLibrary),
            Some(s) => Ok(Arc::clone(s)),
        }
    }

    /// The live session of the open library's first location, if it is
    /// `generation` (folder mode: the whole library).
    pub fn session(&self, generation: u64) -> Result<Arc<Session>, IpcError> {
        let library = self.open_library(generation)?;
        library
            .slots
            .first()
            .and_then(|s| s.part.session())
            .cloned()
            .ok_or(IpcError::NoLibrary)
    }

    /// The one fill job of the app.
    pub fn jobs(&self) -> &JobManager {
        &self.jobs
    }

    /// Starts the dry run of a fill on the open library `generation`: one
    /// job across every connected location holding the chosen games (all
    /// of them for `None`), one part per location, in location order,
    /// under one journal group (library A.2 D53). Locations that are not
    /// connected are left out and named in the plan.
    pub fn start_fill(
        &self,
        generation: u64,
        req: &FillRequest,
        events: Arc<dyn JobEvents>,
    ) -> Result<JobView, IpcError> {
        let library = self.open_library(generation)?;
        self.ids.stop();
        let chosen: Vec<(usize, Option<Vec<u32>>)> = match &req.entry_ids {
            Some(ids) => {
                let groups = library.group_ids(ids);
                if groups.is_empty() {
                    return Err(IpcError::BadRequest("no game was chosen".into()));
                }
                let mut groups: Vec<(usize, Option<Vec<u32>>)> = groups
                    .into_iter()
                    .map(|(k, local, _)| (k, Some(local)))
                    .collect();
                groups.sort_by_key(|(k, _)| *k);
                groups
            }
            None => (0..library.slots.len()).map(|k| (k, None)).collect(),
        };
        let cfg = self.fill_config();
        let group = new_group_id();
        let mut parts = Vec::new();
        let mut offline = Vec::new();
        for (k, local_ids) in chosen {
            let slot = &library.slots[k];
            let entries = local_ids
                .as_ref()
                .map_or(slot.len as usize, |ids| ids.len());
            let live = slot
                .part
                .session()
                .filter(|s| {
                    let here = s.root.is_dir();
                    if !here {
                        slot.part.set_gone();
                    }
                    here
                })
                .cloned();
            let Some(session) = live else {
                if entries > 0 {
                    offline.push(OfflineSkip {
                        id: slot.part.location.id.clone().unwrap_or_default(),
                        label: slot.part.location.label.clone(),
                        entries,
                    });
                }
                continue;
            };
            if entries == 0 {
                continue;
            }
            check_data_dir(&cfg, &session)?;
            let disks = library
                .library
                .as_ref()
                .and_then(|_| job_disks(&*self.resolver(), &absolute_root(&session).ok()?, None));
            let location = library.library.as_ref().and_then(|l| {
                slot.part.location.id.as_ref().map(|root_id| LocationTag {
                    library_id: l.id.clone(),
                    root_id: root_id.clone(),
                })
            });
            parts.push(PartSpec {
                session,
                offset: slot.offset,
                tag: JournalTag {
                    group: Some(group.clone()),
                    location,
                    disks,
                    held: None,
                },
                label: slot.part.location.label.clone(),
                volume_id: slot.part.location.volume_id.clone(),
                location_id: slot.part.location.id.clone(),
                entry_ids: local_ids,
            });
        }
        if parts.is_empty() {
            let volume = offline
                .first()
                .map(|o| o.label.clone())
                .or_else(|| library.slots.first().map(|s| s.part.location.label.clone()))
                .unwrap_or_default();
            return Err(IpcError::LocationOffline { volume });
        }
        let view = self.jobs.start_parts(
            generation,
            cfg,
            parts,
            offline,
            Some(self.place_check()),
            req,
            events,
        )?;
        log::info!("fill job {} started", view.id);
        Ok(view)
    }

    /// Asks each of `sources` now whether it answers, before a fill is
    /// repeated for what job `job` left waiting for them. A source with a
    /// key gets the request of «Test key».
    pub fn check_fill_sources(
        &self,
        job: u64,
        sources: &[String],
    ) -> Result<Vec<SourceAnswerView>, IpcError> {
        let cfg = self.fill_config();
        sources
            .iter()
            .map(|source| {
                let keyed = coverly_core::integrations::for_source(source)
                    .is_some_and(|e| !e.fields.is_empty());
                if keyed {
                    let started = self.key_generation();
                    let check = self.check_source(source)?;
                    self.record_check(source, started, check.verdict, check.quota);
                    return Ok(SourceAnswerView::of_check(source, &check, now_unix()));
                }
                let answers = self.jobs.source_answers(&cfg, job, source)?;
                let seen = match answers {
                    Ok(()) => Some(Seen::Answered),
                    Err(Some(why)) => Seen::of_trouble(why),
                    // Their client has told what it saw (`Asking`).
                    Err(None) if source == CATALOGUES_ID => None,
                    Err(None) => Some(Seen::Down { closed: false }),
                };
                if let Some(seen) = seen {
                    self.observer().observe(&[(source, seen)], Origin::Check);
                }
                Ok(SourceAnswerView {
                    source: source.clone(),
                    answers: answers.is_ok(),
                    trouble: None,
                    asked_at: now_unix(),
                })
            })
            .collect()
    }

    /// The check a fill job runs before each part starts (and the run and
    /// resume commands before they spawn it): the part's folder is there,
    /// its location is not marked gone, and the drive mounted there is the
    /// one the job started on (a swapped drive at the same letter or mount
    /// path answers `location-offline`).
    pub(crate) fn place_check(&self) -> PlaceCheck {
        let session = Arc::clone(&self.session);
        let resolver = self.resolver();
        let nudge = lock(&self.nudge).clone();
        Arc::new(move |place: &JobPlace| {
            let offline = || IpcError::LocationOffline {
                volume: place.label.clone(),
            };
            let library = session
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if let Some(id) = &place.location_id {
                let gone = library.as_ref().is_some_and(|l| {
                    l.slots.iter().any(|s| {
                        s.part.location.id.as_ref() == Some(id) && s.part.session().is_none()
                    })
                });
                if gone {
                    return Err(offline());
                }
            }
            // The drive is back at another mount path (`/Volumes/X 1`):
            // the location is connected (the library matched it by its
            // volume UUID there), but the part's journal keeps the old
            // path, so it answers `location-moved` and the resume checks
            // whether it can be rebound there (A.2 §29).
            let moved = || {
                let (Some(id), Some(l)) = (&place.location_id, &library) else {
                    return None;
                };
                l.slots
                    .iter()
                    .find_map(|s| {
                        (s.part.location.id.as_ref() == Some(id))
                            .then(|| s.part.session())
                            .flatten()
                            .filter(|live| live.root != place.root && live.root.is_dir())
                    })
                    .map(|live| IpcError::LocationMoved {
                        volume: place.label.clone(),
                        path: live.root.display().to_string(),
                    })
            };
            if !place.root.is_dir() {
                if let Some(e) = moved() {
                    return Err(e);
                }
                // The folder vanished under the job: its part is marked
                // gone and the monitor looks again.
                if let (Some(id), Some(l)) = (&place.location_id, &library) {
                    for s in &l.slots {
                        if s.part.location.id.as_ref() == Some(id) && s.part.set_gone() {
                            log::info!("location «{}» went offline", s.part.location.label);
                        }
                    }
                    if let Some(nudge) = &nudge {
                        nudge();
                    }
                }
                return Err(offline());
            }
            if let Some(want) = &place.volume_id {
                if !same_disk(&*resolver, &place.root, want, &place.session) {
                    // Another drive sits at the old path (two drives with
                    // one label): the job's own drive may be live at
                    // another mount path.
                    return Err(moved().unwrap_or_else(offline));
                }
            }
            Ok(())
        })
    }

    /// Checks fill job `job`'s next part (see [`Self::place_check`]).
    fn check_job_place(&self, job: u64) -> Result<(), IpcError> {
        let place = self.jobs.place(job)?;
        (self.place_check())(&place)
    }

    /// Refuses fill job `job` unless its games are the ones on screen. A
    /// library read again since, or another one, numbers its games anew:
    /// the image shown as the current one would be another game's.
    fn check_job_library(&self, job: u64) -> Result<(), IpcError> {
        match self.jobs.current() {
            Some(j) if j.id == job => self.open_library(j.generation).map(drop),
            // The job itself says what is wrong with it.
            _ => Ok(()),
        }
    }

    /// Records review decisions of fill job `job` (see
    /// [`JobManager::decide`]).
    pub fn decide_fill(&self, job: u64, decisions: &[DecisionIn]) -> Result<JobView, IpcError> {
        self.check_job_library(job)?;
        self.jobs.decide(job, decisions)
    }

    /// Applies planned fill job `job`, or what was accepted of a finished
    /// one while its library is the open one. A job on one place is refused when
    /// that place is not there (nothing else could run); a job on several
    /// locations runs, and each part is checked when its turn comes, so a
    /// missing drive pauses on its part with «Continuar sin {disco}».
    pub fn run_fill(&self, job: u64, events: Arc<dyn JobEvents>) -> Result<JobView, IpcError> {
        // One not run yet may go on at the new path of its drive (§29).
        let again = |j: JobView| j.id == job && j.state == JobState::Done;
        if self.jobs.current().is_some_and(again) {
            self.check_job_library(job)?;
        }
        if self.jobs.places(job)?.len() <= 1 {
            self.check_or_rebind(job)?;
        }
        self.jobs.run(job, events)
    }

    /// Resumes paused fill job `job` once its paused location is checked;
    /// a drive back at another mount point is rebound first when it is
    /// the same drive with the same files (A.2 §29).
    pub fn resume_fill(&self, job: u64, events: Arc<dyn JobEvents>) -> Result<JobView, IpcError> {
        self.check_or_rebind(job)?;
        self.jobs.resume(job, events)
    }

    /// [`Self::check_job_place`], and on `location-moved` the rebind of
    /// §29: when every check passes the job's next part moves to the new
    /// path and the place is checked again; otherwise nothing changes and
    /// the answer stays `location-moved`.
    fn check_or_rebind(&self, job: u64) -> Result<(), IpcError> {
        match self.check_job_place(job) {
            Err(moved @ IpcError::LocationMoved { .. }) => match self.rebind_moved(job) {
                Ok(true) => self.check_job_place(job),
                Ok(false) => Err(moved),
                Err(e) => {
                    log::warn!("fill job {job}: not rebound to the new path: {e}");
                    Err(moved)
                }
            },
            other => other,
        }
    }

    /// The checks and the rebind of A.2 §29. `Ok(false)` when a check
    /// fails (nothing was written anywhere).
    fn rebind_moved(&self, job: u64) -> Result<bool, IpcError> {
        use coverly_core::library::roots::LOCATE_SAMPLE;
        let enough = |found, sampled| sampled == 0 || most_of(found, sampled);
        let place = self.jobs.place(job)?;
        // 1. A library location whose drive the job knows.
        let (Some(id), Some(want)) = (&place.location_id, &place.volume_id) else {
            return Ok(false);
        };
        // 2. The location is live at another folder.
        let library = lock(&self.session).clone();
        let live = library.as_ref().and_then(|l| {
            l.slots.iter().find_map(|s| {
                (s.part.location.id.as_ref() == Some(id))
                    .then(|| s.part.session())
                    .flatten()
            })
        });
        let Some(live) = live else {
            return Ok(false);
        };
        if live.root == place.root || !live.root.is_dir() {
            return Ok(false);
        }
        // 3. The same drive.
        let now = self.resolver().identity(&live.root).map(|i| i.id);
        if now.as_deref() != Some(want.as_str()) {
            log::info!("fill job {job}: another drive at {}", live.root.display());
            return Ok(false);
        }
        let next = self.jobs.next_part(job)?;
        let old = &next.session;
        // 4. The part's games are at the same relative paths.
        let (mut found, mut sampled) = (0, 0);
        for e in old.entries.iter().take(LOCATE_SAMPLE) {
            let Some(there) = coverly_core::write::rebased_path(&e.rom.path, &old.root, &live.root)
                .or_else(|| {
                    coverly_core::write::rebased_path(&e.rom.path, &old.root_canon, &live.root)
                })
            else {
                continue;
            };
            sampled += 1;
            if is_the_rom(&there, &e.rom) {
                found += 1;
            }
        }
        if !enough(found, sampled) {
            log::info!("fill job {job}: {found} of {sampled} games at the new path");
            return Ok(false);
        }
        // 5. What it wrote is there, unchanged.
        if let Some(journal) = &next.journal {
            let from = std::path::absolute(&old.root).map_err(|e| IpcError::Io(e.to_string()))?;
            let to = std::path::absolute(&live.root).map_err(|e| IpcError::Io(e.to_string()))?;
            let (found, sampled) = coverly_core::write::journal_written_sample(
                &next.data_dir,
                journal,
                &from,
                &to,
                LOCATE_SAMPLE,
            )?;
            if !enough(found, sampled) {
                log::info!("fill job {job}: {found} of {sampled} written files at the new path");
                return Ok(false);
            }
        }
        self.jobs.rebind(job, live)?;
        Ok(true)
    }

    /// «Continuar sin {disco}» (A.2 D54): fill job `job`, paused because
    /// a location's drive is not there, goes on with the other locations.
    pub fn skip_fill_location(
        &self,
        job: u64,
        events: Arc<dyn JobEvents>,
    ) -> Result<JobView, IpcError> {
        self.jobs.skip_location(job, events)
    }

    /// Undoes the newest not-undone journal of the open library
    /// `generation` (fill, drawer change, removal) and refreshes the
    /// entries it touched. Refused while a job gathers, applies or is
    /// paused (a paused job resumes into its journal); journals of other
    /// libraries are never touched. Journals keep `absolute(session.root)`
    /// (the root of every app write).
    pub fn undo_last_job(&self, generation: u64) -> Result<UndoView, IpcError> {
        self.undo_newest_job(generation, None)
    }

    /// [`Self::undo_last_job`], and only when the newest job is `expect`:
    /// `nothing-to-undo` otherwise, so a newer one is never undone instead.
    pub(crate) fn undo_newest_job(
        &self,
        generation: u64,
        expect: Option<&str>,
    ) -> Result<UndoView, IpcError> {
        let paused = self
            .jobs
            .current()
            .is_some_and(|j| j.state == JobState::Paused);
        if paused {
            return Err(IpcError::JobRunning);
        }
        let _writing = self.jobs.begin_manual()?;
        let library = self.open_library(generation)?;
        let data_dir = self.fill_config().data_dir.clone();
        // Where each location's files are: a journal belongs to this
        // library by its tag, or (untagged, tanda A) by its root.
        let roots: Vec<Option<PathBuf>> = library
            .slots
            .iter()
            .map(|s| {
                let path = s
                    .part
                    .any_session()
                    .map_or_else(|| s.part.location.path.clone(), |x| x.root.clone());
                std::path::absolute(path).ok()
            })
            .collect();
        let slot_of = |j: &coverly_core::write::JobSummary| -> Option<usize> {
            if let (Some(tag), Some(lib)) = (&j.location, &library.library) {
                if tag.library_id == lib.id {
                    return library
                        .slots
                        .iter()
                        .position(|s| s.part.location.id.as_deref() == Some(tag.root_id.as_str()));
                }
                return None;
            }
            roots
                .iter()
                .position(|r| r.as_deref() == Some(j.root.as_path()))
        };
        // Jobs on pictures only: an organise job moves the ROMs themselves and is
        // undone from the organise screen, which checks later jobs.
        let job = list_jobs(&data_dir)?
            .into_iter()
            .find(|j| {
                let ours = matches!(j.kind, JobKind::Fill | JobKind::Covers);
                !j.undone && ours && slot_of(j).is_some()
            })
            .filter(|j| expect.is_none_or(|e| e == j.job))
            .ok_or(IpcError::NothingToUndo)?;
        // Every location of the group must be connected now, at the path
        // and on the drive its journal names (A.2 D31, R3): the newest
        // job is refused whole, never an older one undone instead.
        let members = group_members(&data_dir, &job.job)?;
        for m in &members {
            let Some(k) = slot_of(m) else {
                return Err(IpcError::NothingToUndo);
            };
            let part = &library.slots[k].part;
            let offline = || IpcError::LocationOffline {
                volume: part.location.label.clone(),
            };
            let live = part.session().ok_or_else(offline)?;
            let here = std::path::absolute(&live.root).ok();
            // The live root decides whether the drive is here: a drive
            // back at another mount path (`/Volumes/X 1`) is connected,
            // so it is never marked gone for the journal's old path.
            if !live.root.is_dir() {
                if part.set_gone() {
                    self.nudge_monitor();
                }
                return Err(offline());
            }
            if here.as_deref() != Some(m.root.as_path()) {
                return Err(IpcError::LocationMoved {
                    volume: part.location.label.clone(),
                    path: live.root.display().to_string(),
                });
            }
            if let Some(want) = &part.location.volume_id {
                let id = self.resolver().identity(&m.root).map(|i| i.id);
                if id.as_deref() != Some(want.as_str()) {
                    return Err(offline());
                }
            }
            // A drive without an identity is told by what is in it.
            self.check_job_places(m)?;
        }
        // Everything the jobs wrote, not only what this undo takes back: an
        // earlier one that could not end took the rest.
        let wrote: Vec<Vec<PathBuf>> = (members.iter())
            .map(|m| job_targets(&data_dir, &m.job).unwrap_or_default())
            .collect();
        let reports = undo_group(&data_dir, &job.job);
        let undone = undone_jobs(&data_dir);
        // A gallery pick written by those jobs goes with them (its
        // previous pin, if any, comes back).
        let cfg = self.fill_config();
        for m in members.iter().filter(|m| undone.contains(&m.job)) {
            if let Err(e) = self.update_choices_if(&cfg, |c| c.unpin_job(&m.job)) {
                log::warn!("art choice of the undone job not taken back: {e}");
            }
        }
        let mut ids = Vec::new();
        for (m, paths) in members.iter().zip(&wrote) {
            let Some(k) = slot_of(m) else { continue };
            let slot = &library.slots[k];
            let Some(session) = slot.part.any_session() else {
                continue;
            };
            ids.extend(
                ids_for_art_paths(session, paths)
                    .into_iter()
                    .map(|l| slot.global(l)),
            );
        }
        // The undo is done; a library reopened meanwhile only loses the refresh.
        let entries = self
            .refresh_entries(generation, &ids, &SystemDb::builtin())
            .unwrap_or_default();
        Ok(UndoView::new(&merged_undo(reports?), entries))
    }

    /// The live session holding global entry `id` of the open library
    /// `generation` and the entry's id inside it (library A.2 D27). An
    /// entry on a disconnected location answers `location-offline`.
    pub(crate) fn entry_session(
        &self,
        generation: u64,
        id: u32,
    ) -> Result<(Arc<Session>, u32), IpcError> {
        let library = self.open_library(generation)?;
        let (k, local) = library.slot_of(id).ok_or(IpcError::UnknownEntry(id))?;
        let part = &library.slots[k].part;
        match part.session() {
            Some(s) if s.entries.get(local as usize).is_some() => Ok((Arc::clone(s), local)),
            Some(_) => Err(IpcError::UnknownEntry(id)),
            None => Err(IpcError::LocationOffline {
                volume: part.location.label.clone(),
            }),
        }
    }

    /// The revision of the library's locations (see `library_rev`).
    pub fn library_rev(&self) -> u64 {
        self.library_rev.load(Ordering::SeqCst)
    }

    /// Marks the locations changed (added, removed, moved, restored).
    pub(crate) fn bump_library_rev(&self) {
        self.library_rev.fetch_add(1, Ordering::SeqCst);
    }

    /// Marks the live part of location `id` gone (its drive went away):
    /// writes to it refuse at once, and a running fill, organise or
    /// duplicates apply on it pauses before its next item (A.2 D56).
    /// Called when the drive leaves; a location that stays away is only
    /// marked ([`Self::mark_location_gone`]).
    pub fn location_gone(&self, id: &str) {
        self.forget_plans_of(id);
        let roots = self.mark_gone_roots(id);
        let mut paused = None;
        for (label, root) in roots {
            let fill = self.jobs.location_lost(Some(id), &root);
            let organise = self.organize.location_lost(&root);
            let dedupe = self.dedupe.location_lost(&root);
            if fill || organise || dedupe {
                paused = Some(label);
            }
        }
        if let Some(label) = paused {
            log::info!("paused job on {label}");
        }
    }

    /// Marks the live part of location `id` gone without pausing any job:
    /// for a location that was already away. Pausing on every check would
    /// pause, again and again, a job on another drive mounted at the same
    /// path (the case «Actualizar ruta» is for).
    pub fn mark_location_gone(&self, id: &str) {
        self.mark_gone_roots(id);
    }

    /// Marks location `id`'s part gone; the roots it was connected at in
    /// this session, by label. A location never connected in this session
    /// has none: nothing of the app can be writing there.
    fn mark_gone_roots(&self, id: &str) -> Vec<(String, PathBuf)> {
        let mut roots = Vec::new();
        let slot = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(library) = slot.as_ref() {
            for s in &library.slots {
                if s.part.location.id.as_deref() != Some(id) {
                    continue;
                }
                if s.part.set_gone() {
                    log::info!("location «{}» went offline", s.part.location.label);
                }
                if let Some(x) = s.part.any_session() {
                    roots.push((s.part.location.label.clone(), x.root.clone()));
                    if x.root_canon != x.root {
                        roots.push((s.part.location.label.clone(), x.root_canon.clone()));
                    }
                }
            }
        }
        roots
    }

    /// The open library's generation and its locations as they are now.
    pub fn open_locations(&self) -> (Option<u64>, Vec<crate::library::view::LocationView>) {
        let slot = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        match slot.as_ref() {
            Some(l) => (Some(l.generation), l.location_views()),
            None => (None, Vec::new()),
        }
    }

    /// Wakes the location monitor (a write found a drive gone): it
    /// resolves the locations again and tells the webview.
    pub(crate) fn nudge_monitor(&self) {
        if let Some(nudge) = lock(&self.nudge).clone() {
            nudge();
        }
    }

    /// Wakes the location monitor with `nudge` when a write finds its
    /// location's drive gone.
    pub fn set_monitor_nudge(&self, nudge: Arc<dyn Fn() + Send + Sync>) {
        *lock(&self.nudge) = Some(nudge);
    }

    /// The journal tag of a manual write on global entry `id` (library
    /// A.2 D31): its library and location, so undo finds the journal by
    /// location even after the drive's path changed. Untagged in folder
    /// mode.
    pub(crate) fn entry_tag(&self, generation: u64, id: u32) -> JournalTag {
        let Ok(library) = self.open_library(generation) else {
            return JournalTag::default();
        };
        let tagged = library.library.as_ref().and_then(|l| {
            let (k, _) = library.slot_of(id)?;
            let part = &library.slots[k].part;
            let location = LocationTag {
                library_id: l.id.clone(),
                root_id: part.location.id.clone()?,
            };
            let root = part.session().and_then(|s| absolute_root(s).ok());
            Some((
                location,
                root.and_then(|root| job_disks(&*self.resolver(), &root, None)),
            ))
        });
        let (location, disks) = tagged.map_or((None, None), |(l, d)| (Some(l), d));
        JournalTag {
            group: None,
            location,
            disks,
            held: None,
        }
    }

    /// The manual write options of entry `id` (output, history, tag).
    fn manual_options_for(&self, cfg: &FillConfig, generation: u64, id: u32) -> ManualOptions {
        ManualOptions {
            tag: self.entry_tag(generation, id),
            library_dir: Some(self.library_dir.clone()),
            ..cfg.settings.manual_options()
        }
    }

    /// [`Self::entry_session`] for a write: the location's folder is
    /// checked first; a drive gone since the last look marks its part
    /// gone, wakes the monitor and answers `location-offline`.
    pub(crate) fn entry_for_write(
        &self,
        generation: u64,
        id: u32,
    ) -> Result<(Arc<Session>, u32), IpcError> {
        let (session, local) = self.entry_session(generation, id)?;
        if !session.root.is_dir() {
            let library = self.open_library(generation)?;
            if let Some((k, _)) = library.slot_of(id) {
                let part = &library.slots[k].part;
                if part.set_gone() {
                    log::info!("location «{}» gone during a write", part.location.label);
                    self.nudge_monitor();
                }
                return Err(IpcError::LocationOffline {
                    volume: part.location.label.clone(),
                });
            }
        }
        Ok((session, local))
    }

    /// The session of entry `id` and its id there, if it exists and no
    /// job is writing.
    fn known_entry(&self, generation: u64, id: u32) -> Result<(Arc<Session>, u32), IpcError> {
        if self.jobs.busy() {
            return Err(IpcError::JobRunning);
        }
        self.entry_session(generation, id)
    }

    /// [`Self::known_entry`], marked as the one writer of the library
    /// until the guard drops, with the settings snapshot of the write. The
    /// job data folder is checked first.
    pub(crate) fn writable_entry(
        &self,
        generation: u64,
        id: u32,
    ) -> Result<(ManualWrite<'_>, Arc<Session>, u32, Arc<FillConfig>), IpcError> {
        let writing = self.jobs.begin_manual()?;
        if self.jobs.busy() {
            return Err(IpcError::JobRunning);
        }
        let (session, local) = self.entry_for_write(generation, id)?;
        // Another disk may be there since the library was opened.
        let library = self.open_library(generation)?;
        if let Some((k, _)) = library.slot_of(id) {
            let at = &library.slots[k].part.location;
            let there = at.volume_id.as_ref().is_none_or(|want| {
                !session.root.is_dir()
                    || same_disk(&*self.resolver(), &session.root, want, &session)
            });
            if !there {
                return Err(IpcError::LocationOffline {
                    volume: at.label.clone(),
                });
            }
        }
        let cfg = self.fill_config();
        check_data_dir(&cfg, &session)?;
        Ok((writing, session, local, cfg))
    }

    fn picked(&self, generation: u64, id: u32, media: Media) -> Result<Plan, IpcError> {
        let slot = self.picks.lock().unwrap_or_else(PoisonError::into_inner);
        match slot.as_ref() {
            Some(p) if p.generation == generation && p.id == id && p.media == media => {
                Ok(p.plan.clone())
            }
            _ => Err(IpcError::BadRequest("list the candidates first".into())),
        }
    }

    /// Every candidate for `media` of entry `id`, best first (the drawer's
    /// "Change…" and the gallery). Existing art does not hide candidates.
    /// A new media the layout lacks is listed against a virtual slot
    /// (D26); `opts.page` ≥ 1 appends one more SteamGridDB page and returns
    /// only the new candidates; `opts.style` narrows SteamGridDB to one
    /// style.
    pub fn entry_candidates(
        &self,
        generation: u64,
        id: u32,
        media: Media,
        opts: Option<CandidateOpts>,
    ) -> Result<Vec<CandidateView>, IpcError> {
        let opts = opts.unwrap_or_default();
        let (session, local) = self.known_entry(generation, id)?;
        let kept = session.profile.slot(media).is_none();
        if kept && media.is_legacy() {
            return Err(IpcError::BadRequest(
                "this layout cannot store that media".into(),
            ));
        }
        let style = opts.style.as_deref().map(check_style).transpose()?;
        let cfg = self.fill_config();
        if opts.page.unwrap_or(0) > 0 {
            return self.more_candidates(
                generation,
                id,
                media,
                opts.page.unwrap_or(0),
                style,
                &cfg,
            );
        }
        let profile = cfg.settings.kept_profile(&session.profile, media);
        let mut plan = with_env(&cfg, |env| {
            let db = SystemDb::builtin();
            let (scan, _) = subset_scan(&session, &[local]);
            let art = resolve_art(&scan, &profile, &db, &[media]);
            let settings = FillSettings {
                media: vec![media],
                scope: Scope::All,
                overrides_dir: Some(cfg.overrides_dir.clone()),
                max_assets: GALLERY_MAX_ASSETS,
                // Someone is looking at the gallery: a slow GameTDB must
                // not hold the other sources back.
                list_wait: Duration::from_secs(15),
                limited_wait: Duration::ZERO,
                ..cfg.settings.fill_settings()
            };
            Ok(env.plan(
                &absolute_root(&session)?,
                &profile,
                &db,
                &art,
                &settings,
                &NoProgress,
                &AtomicBool::new(false),
            ))
        })?;
        cfg.saw(&plan);
        if let Some(why) = &plan.paused {
            return Err(IpcError::Network(why.clone()));
        }
        let sgdb_game = plan
            .items
            .first()
            .and_then(|item| candidates_of(item).into_iter().find_map(sgdb_game_of));
        if let (Some(style), Some(game)) = (style, sgdb_game) {
            let only = with_env(&cfg, |env| {
                Ok(env.sgdb_page(
                    &cfg.settings.sources.steamgriddb,
                    game,
                    media,
                    0,
                    Some(style),
                )?)
            })?;
            if let Some(item) = plan.items.first_mut() {
                replace_sgdb(item, only);
            }
        } else if let Some(game) = sgdb_game.filter(|_| cfg.settings.sources.steamgriddb.animated) {
            // Animated images are asked for here only, never by a fill
            // (which never picks one): the static page is cached already.
            let page = with_env(&cfg, |env| {
                Ok(env.sgdb_page(&cfg.settings.sources.steamgriddb, game, media, 0, None)?)
            });
            match page {
                Ok(page) => {
                    if let Some(item) = plan.items.first_mut() {
                        let known: BTreeSet<String> =
                            candidates_of(item).iter().map(|c| c.url.clone()).collect();
                        let moving: Vec<Candidate> = page
                            .into_iter()
                            .filter(|c| c.animated && !known.contains(&c.url))
                            .collect();
                        append_candidates(item, moving);
                    }
                }
                // The static images are listed anyway.
                Err(e) => log::warn!("animated SteamGridDB images not listed: {e:?}"),
            }
        }
        let candidates = plan.items.first().map(candidate_views).unwrap_or_default();
        if candidates.is_empty() {
            // Nothing found while a source was down is not «no images».
            for t in plan.troubles.iter().filter(|t| t.source != CATALOGUES_ID) {
                match t.kind {
                    TroubleKind::NotResponding | TroubleKind::Offline => {
                        return Err(IpcError::SourceDown(t.source.clone()))
                    }
                    TroubleKind::Limited | TroubleKind::Closed => {
                        return Err(IpcError::RateLimited)
                    }
                    _ => {}
                }
            }
        }
        *self.picks.lock().unwrap_or_else(PoisonError::into_inner) = Some(EntryPick {
            generation,
            id,
            media,
            plan,
            sgdb_game,
            pages: 1,
            kept,
        });
        Ok(candidates)
    }

    /// Page `page` (1–3) of the SteamGridDB images of the listed game,
    /// appended to the pick with continuing indices.
    fn more_candidates(
        &self,
        generation: u64,
        id: u32,
        media: Media,
        page: u8,
        style: Option<&str>,
        cfg: &FillConfig,
    ) -> Result<Vec<CandidateView>, IpcError> {
        if page >= coverly_core::sources::steamgriddb::MAX_PAGES {
            return Err(IpcError::BadRequest("no more pages".into()));
        }
        let same = |p: &EntryPick| p.generation == generation && p.id == id && p.media == media;
        // The lock is not held across the network: thumbnails and a pick
        // of a listed candidate go on while the page loads.
        let game = {
            let slot = self.picks.lock().unwrap_or_else(PoisonError::into_inner);
            match slot.as_ref() {
                Some(p) if same(p) => p.sgdb_game,
                _ => return Err(IpcError::BadRequest("list the candidates first".into())),
            }
        };
        let Some(game) = game else {
            return Ok(Vec::new());
        };
        let more = with_env(cfg, |env| {
            Ok(env.sgdb_page(&cfg.settings.sources.steamgriddb, game, media, page, style)?)
        })?;
        let mut slot = self.picks.lock().unwrap_or_else(PoisonError::into_inner);
        let pick = match slot.as_mut() {
            // Listed again meanwhile (another entry, media or game): the
            // page belongs to a list that is gone.
            Some(p) if same(p) && p.sgdb_game == Some(game) => p,
            _ => return Err(IpcError::BadRequest("list the candidates first".into())),
        };
        let Some(item) = pick.plan.items.first_mut() else {
            return Ok(Vec::new());
        };
        let start = candidates_of(item).len();
        let known: BTreeSet<String> = candidates_of(item).iter().map(|c| c.url.clone()).collect();
        let fresh: Vec<Candidate> = more
            .into_iter()
            .filter(|c| !known.contains(&c.url))
            .collect();
        append_candidates(item, fresh.clone());
        pick.pages = pick.pages.max(page + 1);
        Ok(fresh
            .iter()
            .enumerate()
            .map(|(i, c)| candidate_view(start + i, c, None))
            .collect())
    }

    /// Candidate `candidate` of the listed ones, re-encoded as it would be
    /// written, or its small preview when `thumb`.
    pub fn entry_candidate_art(
        &self,
        generation: u64,
        id: u32,
        media: Media,
        candidate: u32,
        thumb: bool,
    ) -> Result<Vec<u8>, IpcError> {
        let (session, _) = self.entry_session(generation, id)?;
        let plan = self.picked(generation, id, media)?;
        let c = plan
            .items
            .first()
            .and_then(|item| {
                candidates_of(item)
                    .get(candidate as usize)
                    .map(|c| (*c).clone())
            })
            .ok_or_else(|| IpcError::BadRequest(format!("no candidate {candidate}")))?;
        let cfg = self.fill_config();
        let opts = cfg.settings.manual_options();
        with_env(&cfg, |env| {
            if thumb {
                return Ok(env.thumb_image(&c)?.bytes);
            }
            Ok(env.candidate_image(&session.profile, &c, &opts)?.bytes)
        })
    }

    /// Candidate `candidate` as the source serves it when it is animated
    /// (the gallery plays it on hover), else as [`Self::entry_candidate_art`]
    /// gives it.
    pub fn entry_candidate_moving(
        &self,
        generation: u64,
        id: u32,
        media: Media,
        candidate: u32,
    ) -> Result<Vec<u8>, IpcError> {
        let plan = self.picked(generation, id, media)?;
        let c = plan
            .items
            .first()
            .and_then(|item| {
                candidates_of(item)
                    .get(candidate as usize)
                    .map(|c| (*c).clone())
            })
            .ok_or_else(|| IpcError::BadRequest(format!("no candidate {candidate}")))?;
        if let Some(bytes) = with_env(&self.fill_config(), |env| Ok(env.animated_original(&c)?))? {
            return Ok(bytes);
        }
        self.entry_candidate_art(generation, id, media, candidate, false)
    }

    /// Writes candidate `candidate` of the listed ones (existing art
    /// backed up) and pins it; on a slot the layout lacks it is kept in
    /// Coverly instead (D26).
    pub fn set_entry_art(
        &self,
        generation: u64,
        id: u32,
        media: Media,
        candidate: u32,
    ) -> Result<Vec<EntryArtUpdate>, IpcError> {
        let (_writing, session, local, cfg) = self.writable_entry(generation, id)?;
        self.art_store_room(generation, id)?;
        let mut plan = self.picked(generation, id, media)?;
        plan.library_dir
            .get_or_insert_with(|| self.library_dir.clone());
        let kept = self.picked_kept(generation, id, media);
        let chosen = plan
            .items
            .first()
            .and_then(|item| {
                candidates_of(item)
                    .get(candidate as usize)
                    .map(|c| (*c).clone())
            })
            .ok_or_else(|| IpcError::BadRequest(format!("no candidate {candidate}")))?;
        let rom = session.entries[local as usize].rom.path.clone();
        if kept {
            let choice = with_env(&cfg, |env| {
                Ok(env.keep_candidate(&cfg.overrides_dir.join(CHOICES_DIR), &chosen)?)
            })?;
            self.update_choices(&cfg, |c| c.pin(&rom, media, choice))?;
            self.keep_pick(generation, id, media, None);
            return self.refresh_entries(generation, &[id], &SystemDb::builtin());
        }
        plan.decide(&BTreeMap::from([(
            0,
            Decision::Pick {
                candidate: candidate as usize,
            },
        )]));
        let opts = ApplyOptions {
            overwrite: OverwritePolicy::Backup,
            include_review: false,
            concurrency: 1,
            // A failed or paused change leaves no job (like a local image).
            discard_empty: true,
            resume_job: None,
            tag: self.entry_tag(generation, id),
            ..cfg.settings.apply_options(&absolute_root(&session)?)
        };
        let report = with_env(&cfg, |env| {
            env.apply(
                &plan,
                &session.profile,
                &opts,
                &NoProgress,
                &AtomicBool::new(false),
            )
            .map_err(IpcError::from)
        })?;
        if let Some(ItemStatus::Failed { kind, message }) = report.items.first().map(|i| &i.status)
        {
            return Err(item_error(*kind, message));
        }
        if let Some(why) = report.paused {
            return Err(IpcError::Network(why));
        }
        // The pick is remembered so a later fill never replaces it; a
        // store that cannot be written never fails the write itself.
        // Undoing the write's job takes the pin back too.
        let choice = ArtChoice {
            job: report.job_id.clone(),
            ..choice_of(&chosen)
        };
        if let Err(e) = self.update_choices(&cfg, |c| c.pin(&rom, media, choice)) {
            log::warn!("art choice not remembered: {e}");
        }
        self.keep_pick(generation, id, media, None);
        self.refresh_entries(generation, &[id], &SystemDb::builtin())
    }

    /// Whether the listed pick is for a slot the layout lacks.
    fn picked_kept(&self, generation: u64, id: u32, media: Media) -> bool {
        let slot = self.picks.lock().unwrap_or_else(PoisonError::into_inner);
        slot.as_ref()
            .is_some_and(|p| p.generation == generation && p.id == id && p.media == media && p.kept)
    }

    /// Writes the image file the user picked (decoded and re-encoded).
    pub fn set_entry_art_from_file(
        &self,
        generation: u64,
        id: u32,
        media: Media,
        file: &Path,
    ) -> Result<Vec<EntryArtUpdate>, IpcError> {
        let (_writing, session, local, cfg) = self.writable_entry(generation, id)?;
        let target = art_target(&session, local, media)?;
        self.art_store_room(generation, id)?;
        let bytes = read_capped(file)?;
        let entry = &session.entries[local as usize];
        let sys = &session.systems[entry.system as usize];
        let rel_path = entry
            .rom
            .path
            .strip_prefix(&sys.dir)
            .unwrap_or(&entry.rom.path);
        let rom = RomRef {
            system_id: &entry.system_id,
            folder: &sys.folder,
            system_dir: &sys.dir,
            rel_path,
            stem: &entry.rom.stem,
        };
        write_local_image(
            &absolute_root(&session)?,
            &session.profile,
            &rom,
            media,
            &target,
            &bytes,
            &cfg.data_dir,
            &self.manual_options_for(&cfg, generation, id),
        )?;
        self.forget_choice(&cfg, &entry.rom.path, media);
        self.keep_pick(generation, id, media, Some("upload"));
        self.refresh_entries(generation, &[id], &SystemDb::builtin())
    }

    /// Removes the art file of `media` (backed up, undoable).
    pub fn remove_entry_art(
        &self,
        generation: u64,
        id: u32,
        media: Media,
    ) -> Result<Vec<EntryArtUpdate>, IpcError> {
        Ok(self.remove_entry_art_job(generation, id, media)?.0)
    }

    /// [`Self::remove_entry_art`], and the job that set the file aside.
    pub(crate) fn remove_entry_art_job(
        &self,
        generation: u64,
        id: u32,
        media: Media,
    ) -> Result<(Vec<EntryArtUpdate>, Option<String>), IpcError> {
        let (_writing, session, local, cfg) = self.writable_entry(generation, id)?;
        let path = session.entries[local as usize]
            .art
            .get(&media)
            .cloned()
            .ok_or_else(|| IpcError::ArtMissing(media_name(media)))?;
        inside_root(&session, &path)?;
        let entry = &session.entries[local as usize];
        let sys = &session.systems[entry.system as usize];
        let rel_path = (entry.rom.path)
            .strip_prefix(&sys.dir)
            .unwrap_or(&entry.rom.path);
        let rom = RomRef {
            system_id: &entry.system_id,
            folder: &sys.folder,
            system_dir: &sys.dir,
            rel_path,
            stem: &entry.rom.stem,
        };
        let root = absolute_root(&session)?;
        let (job, _) = remove_art_and(
            &root,
            &path,
            &rom.old_files(&root, &session.profile, media),
            &cfg.data_dir,
            &self.manual_options_for(&cfg, generation, id),
        )?;
        self.forget_choice(&cfg, &session.entries[local as usize].rom.path, media);
        self.unkeep_pick(generation, id, media);
        let entries = self.refresh_entries(generation, &[id], &SystemDb::builtin())?;
        Ok((entries, job))
    }

    /// Writes the audit of what is open, read again from disk, to `dest`:
    /// every connected location of the library in one file (storage spec
    /// S31), or the open folder. Returns the name of what it covers.
    pub fn export_audit(
        &self,
        generation: u64,
        format: ExportFormat,
        dest: &Path,
    ) -> Result<String, IpcError> {
        let library = self.open_library(generation)?;
        let label = self.audit_name(generation)?;
        let live: Vec<(&crate::library::open::Slot, Arc<Session>)> = library
            .slots
            .iter()
            .filter_map(|s| Some((s, Arc::clone(s.part.session().filter(|x| x.root.is_dir())?))))
            .collect();
        let systems = SystemDb::builtin();
        let scan = self.scan_options();
        // The columns the report shows (sources tanda 2 N18): the three
        // every view knows and the types that are on.
        let active = self.settings().art.media.clone();
        let report = |session: &Session| {
            let media: Vec<Media> = Media::ALL
                .into_iter()
                .filter(|m| m.is_legacy() || active.contains(m))
                .filter(|m| session.profile.slot(*m).is_some())
                .collect();
            build_report(&session.root, &session.profile, &systems, &scan, &media)
        };
        if library.library.is_none() {
            let (_, session) = live.first().ok_or(IpcError::NoLibrary)?;
            let report = report(session);
            write_export(dest, |w| match format {
                ExportFormat::Csv => write_csv(&report, w, false),
                ExportFormat::Json => json_to(w, &report),
            })?;
            return Ok(label);
        }
        let id = |s: &crate::library::open::Slot| s.part.location.id.clone().unwrap_or_default();
        let audit = LibraryAudit {
            locations: live
                .iter()
                .map(|(s, session)| LocationAudit {
                    id: id(s),
                    label: s.part.location.label.clone(),
                    path: session.root.clone(),
                    report: report(session),
                })
                .collect(),
            not_included: library
                .slots
                .iter()
                .filter(|s| !live.iter().any(|(l, _)| id(l) == id(s)))
                .map(|s| s.part.location.label.clone())
                .collect(),
        };
        write_export(dest, |w| match format {
            ExportFormat::Csv => write_csv_locations(&audit.locations, w, false),
            ExportFormat::Json => json_to(w, &audit),
        })?;
        Ok(label)
    }

    /// What an audit export covers, for its file name: the library, or the
    /// open folder. `location-offline` when nothing of it is connected.
    pub fn audit_name(&self, generation: u64) -> Result<String, IpcError> {
        let library = self.open_library(generation)?;
        let live =
            |s: &&crate::library::open::Slot| s.part.session().is_some_and(|x| x.root.is_dir());
        let Some(first) = library.slots.iter().find(live) else {
            return Err(match library.slots.first() {
                Some(s) if library.library.is_some() => IpcError::LocationOffline {
                    volume: s.part.location.label.clone(),
                },
                _ => IpcError::NoLibrary,
            });
        };
        Ok(match &library.library {
            Some(l) => l.name.clone(),
            None => first.part.location.label.clone(),
        })
    }

    /// Writes the item outcomes of job `job` to `dest`.
    pub fn export_job_report(
        &self,
        job: u64,
        format: ExportFormat,
        dest: &Path,
    ) -> Result<(), IpcError> {
        let report = self.jobs.report(job)?;
        write_export(dest, |w| match format {
            ExportFormat::Csv => write_report_csv(&report, w),
            ExportFormat::Json => {
                serde_json::to_writer_pretty(w, &report).map_err(io::Error::other)
            }
        })
    }

    /// Every journal kept, newest first; an Extras job carries the game
    /// folder it wrote in (its root is the library, part D P-1).
    pub fn job_history(&self) -> Result<Vec<JobHistoryView>, IpcError> {
        let data_dir = self.fill_config().data_dir.clone();
        let labels = self.location_labels();
        let db = self.open_library_db().ok().flatten();
        let moved = |s: &JobSummary| {
            let row = db.as_ref()?.import_by_job(&s.job).ok()??;
            let name = |id: &Option<String>| {
                id.as_ref()
                    .and_then(|id| labels.get(id).cloned())
                    .unwrap_or_default()
            };
            Some(MovedHistoryView {
                from: name(&Some(row.from_root.clone()?)),
                to: name(&row.root_id),
                games: db.as_ref()?.moved_games(&row.id).ok()?,
            })
        };
        Ok(list_jobs(&data_dir)?
            .into_iter()
            .map(|s| {
                let game = (s.kind == JobKind::Extras)
                    .then(|| coverly_core::write::job_targets(&data_dir, &s.job).ok())
                    .flatten()
                    .and_then(|targets| crate::library::extras::job_game(&s.root, &targets));
                let moved = (s.kind == JobKind::Organize && s.location.is_some())
                    .then(|| moved(&s))
                    .flatten();
                // An import names its import; nothing else organises in a
                // location.
                let reclaimed = (s.kind == JobKind::Organize
                    && s.location.is_some()
                    && moved.is_none()
                    && matches!(coverly_core::write::job_import(&data_dir, &s.job), Ok(None)))
                .then(|| coverly_core::write::job_items_moved(&data_dir, &s.job).ok())
                .flatten();
                let device = db.as_ref().and_then(|db| self.copied_to(db, &s));
                let mut view = JobHistoryView {
                    device,
                    game,
                    moved,
                    reclaimed,
                    ..JobHistoryView::from(s)
                };
                if let Some(l) = view.location.as_mut() {
                    l.label = labels.get(&l.id).cloned().unwrap_or_default();
                }
                view
            })
            .collect())
    }

    /// The name of every location of the library by id: the open
    /// library's, else the database's (for the history, A.2 D55).
    fn location_labels(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        if let Some(l) = lock(&self.session).clone() {
            for s in &l.slots {
                if let Some(id) = &s.part.location.id {
                    out.insert(id.clone(), s.part.location.label.clone());
                }
            }
        }
        if let Ok(Some(db)) = self.open_library_db() {
            if let Ok(roots) = db.roots(&*self.resolver()) {
                for r in roots {
                    out.entry(r.id.clone())
                        .or_insert_with(|| coverly_core::library::location_label(&r));
                }
            }
        }
        out
    }

    /// Lists entry `id`'s `Extras/` (blocking; part D D4, D22): never
    /// writes, keeps the listing under a new revision for later handles,
    /// and answers view only while a job or a write holds the library.
    pub fn extras_list(
        &self,
        generation: u64,
        id: u32,
    ) -> Result<crate::library::extras::ExtrasView, IpcError> {
        let (session, local) = self.entry_session(generation, id)?;
        let (game_dir, listing) = crate::library::extras::read_listing(&session, local)?;
        let system = session.entries[local as usize].system_id.clone();
        let listed = lock(&self.extras).store(generation, id, game_dir, listing);
        Ok(crate::library::extras::view(
            id,
            &system,
            &listed,
            self.jobs.occupied(),
            self.trash.as_ref(),
        ))
    }

    /// The file at `index` of entry `id`'s listing `rev`:
    /// [`IpcError::ExtrasChanged`] once a newer listing replaced it.
    pub fn extras_handle(
        &self,
        generation: u64,
        id: u32,
        rev: u64,
        index: u32,
    ) -> Result<crate::library::extras::ExtrasHandle, IpcError> {
        self.open_library(generation)?;
        let listed = lock(&self.extras).get(generation, id, rev)?;
        crate::library::extras::handle(&listed, index)
    }

    /// Grants file `index` of entry `id`'s listing `rev` to the asset
    /// protocol `scope`, alone, after the canonical checks of part D D12
    /// (a regular file under the game's `Extras/` inside the open library,
    /// not a link, not key material, unchanged since the listing).
    pub fn extras_media(
        &self,
        generation: u64,
        id: u32,
        rev: u64,
        index: u32,
        scope: &tauri::scope::fs::Scope,
    ) -> Result<crate::library::extras_media::MediaView, IpcError> {
        let (session, _) = self.entry_session(generation, id)?;
        let handle = self.extras_handle(generation, id, rev, index)?;
        let (canon, view) =
            crate::library::extras_media::media_target(&handle, &session.root_canon)?;
        scope
            .allow_file(&canon)
            .map_err(|e| IpcError::Io(e.to_string()))?;
        Ok(view)
    }

    /// The text of file `index` (txt, md, nfo; at most 1 MiB, D17).
    pub fn extras_read_text(
        &self,
        generation: u64,
        id: u32,
        rev: u64,
        index: u32,
    ) -> Result<crate::library::extras_media::TextView, IpcError> {
        let (session, _) = self.entry_session(generation, id)?;
        let handle = self.extras_handle(generation, id, rev, index)?;
        crate::library::extras_media::read_text(&handle, &session.root_canon)
    }

    /// The path of file `index` to hand to another app: allow-listed
    /// types only (D17), resolved here, never sent by the webview.
    pub fn extras_open_target(
        &self,
        generation: u64,
        id: u32,
        rev: u64,
        index: u32,
    ) -> Result<PathBuf, IpcError> {
        let (session, _) = self.entry_session(generation, id)?;
        let handle = self.extras_handle(generation, id, rev, index)?;
        crate::library::extras_media::open_target(&handle, &session.root_canon)
    }

    /// The path of file `index` to show in the file manager.
    pub fn extras_reveal_target(
        &self,
        generation: u64,
        id: u32,
        rev: u64,
        index: u32,
    ) -> Result<PathBuf, IpcError> {
        let (session, _) = self.entry_session(generation, id)?;
        let handle = self.extras_handle(generation, id, rev, index)?;
        crate::library::extras_media::reveal_target(&handle, &session.root_canon)
    }

    /// Resolves the art of `ids` again and installs the updated session,
    /// if `generation` is still the open library.
    pub fn refresh_entries(
        &self,
        generation: u64,
        ids: &[u32],
        systems: &SystemDb,
    ) -> Result<Vec<EntryArtUpdate>, IpcError> {
        let mut slot = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        let current = match slot.as_ref() {
            None => return Err(IpcError::NoLibrary),
            Some(s) if s.generation != generation => return Err(IpcError::StaleLibrary),
            Some(s) => Arc::clone(s),
        };
        let (next, mut updates) = current.refreshed(ids, |session, local| {
            refresh_entries(session, local, systems)
        });
        let choices = self.read_choices();
        for u in &mut updates {
            let path = next.slot_of(u.id).and_then(|(k, local)| {
                let session = next.slots[k].part.any_session()?;
                Some(session.entries.get(local as usize)?.rom.path.clone())
            });
            if let Some(path) = path {
                overlay_kept(&mut u.art, &choices, &path);
            }
        }
        *slot = Some(Arc::new(next));
        Ok(updates)
    }

    /// Opens `path` (blocking), installs it and remembers it as recent. A
    /// settings file that cannot be written never fails the open.
    pub fn open(
        &self,
        path: &Path,
        profile_id: Option<&str>,
        systems: &SystemDb,
        emit: &mut dyn FnMut(ScanProgressEvent),
    ) -> Result<LibraryView, IpcError> {
        self.open_scanned(path, profile_id, systems, emit)
            .map(|(view, _, _)| view)
    }

    /// [`Self::open`], also handing back its scan and the profile it used
    /// (a library root's snapshot is synced from them).
    pub(crate) fn open_scanned(
        &self,
        path: &Path,
        profile_id: Option<&str>,
        systems: &SystemDb,
        emit: &mut dyn FnMut(ScanProgressEvent),
    ) -> Result<(LibraryView, coverly_core::scan::LibraryScan, Profile), IpcError> {
        let settings = self.settings();
        let custom = self.custom_profiles();
        let generation = self.begin_open();
        // Announce the new generation at once so the UI can drop progress
        // from a superseded scan that is still running.
        emit(ScanProgressEvent {
            generation,
            done: 0,
            total: 0,
            folder: String::new(),
            roms: 0,
        });
        let volume = self.resolver().identity(path).map(|v| v.id);
        // What it was opened as, while the folder of that frontend is there:
        // the pictures of another layout beside the games would decide.
        let last = (settings.library.recent.iter())
            .find(|r| r.path == path)
            .map(|r| r.profile_id.as_str())
            .filter(|id| has_frontend(path, id));
        let default = settings.library.default_profile.as_deref();
        let profile_id = profile_id.or(if default.is_none() { last } else { None });
        let (session, view, scan) = open_session_scan(
            &OpenRequest {
                path,
                profile_id,
                scan: &self.scan_options(),
                generation,
                custom: &custom,
                default_profile: settings.library.default_profile.as_deref(),
                settings: Some(&settings),
            },
            systems,
            &mut |p| emit(ScanProgressEvent::new(generation, p)),
        )?;
        let mut view = view;
        let choices = self.read_choices();
        if !choices.is_empty() {
            for (v, e) in view.entries.iter_mut().zip(&session.entries) {
                overlay_kept(&mut v.art, &choices, &e.rom.path);
            }
        }
        let profile = session.profile.clone();
        let part = Part::live(folder_location(path, volume), session, view, true);
        let (library, view) = OpenLibrary::build(generation, None, vec![Arc::new(part)]);
        self.install(library)?;
        log::info!(
            "library opened: {} ({} ROMs)",
            view.name,
            view.entries.len()
        );
        let mut p = lock(&self.prefs);
        let mut next = p.settings.clone();
        next.remember(RecentLibrary {
            path: path.to_path_buf(),
            name: view.name.clone(),
            profile_id: view.profile.id.clone(),
            roms: u32::try_from(view.entries.len()).unwrap_or(u32::MAX),
            opened_at: now_unix(),
        });
        match save_settings(&self.config_dir, &next) {
            Ok(()) => p.settings = next,
            Err(e) => {
                // Remembered for this session anyway.
                p.settings = next;
                log::warn!("cannot save settings in {}: {e}", self.config_dir.display());
            }
        }
        Ok((view, scan, profile))
    }

    /// Applies `edit` to the settings and saves them.
    fn edit(&self, edit: impl FnOnce(&mut Settings)) -> Result<Settings, IpcError> {
        let mut p = lock(&self.prefs);
        let mut next = p.settings.clone();
        edit(&mut next);
        save_settings(&self.config_dir, &next).map_err(|e| IpcError::Settings(e.to_string()))?;
        p.settings = next.clone();
        Ok(next)
    }

    /// Recent libraries, most recent first, with their availability.
    pub fn recent(&self) -> Vec<RecentView> {
        recent_views(&self.settings())
    }

    pub fn forget(&self, path: &Path) -> Result<Vec<RecentView>, IpcError> {
        let settings = self.edit(|s| s.forget(path))?;
        Ok(recent_views(&settings))
    }

    pub fn library_settings(&self) -> LibrarySettingsView {
        LibrarySettingsView {
            ignored_dirs: self.settings().library.ignored_dirs,
        }
    }

    /// Saves the ignored folders (normalised) through the settings update.
    pub fn set_ignored_dirs(&self, dirs: Vec<String>) -> Result<LibrarySettingsView, IpcError> {
        let out =
            self.update_settings(&serde_json::json!({ "library": { "ignored_dirs": dirs } }))?;
        if let Some(e) = out.errors.first() {
            return Err(IpcError::BadRequest(format!("{} is not valid", e.field)));
        }
        Ok(LibrarySettingsView {
            ignored_dirs: out.settings.library.ignored_dirs,
        })
    }

    /// What the game panel reads lazily for entry `id` (part C D3):
    /// offline, from Organizar's memo or the budgeted header readers.
    /// `request` is echoed so the webview drops a superseded answer.
    pub fn game_details(
        &self,
        generation: u64,
        id: u32,
        request: u32,
    ) -> Result<GameDetailsView, IpcError> {
        let (session, local) = self.entry_session(generation, id)?;
        // The memo only saves reads: without it every header is read again.
        let cache = self.cache().ok();
        crate::library::details::game_details(
            &session,
            local,
            request,
            self.title_list.as_ref(),
            cache.as_ref(),
        )
    }

    /// Makes entry `id` the default revision of its group in this library
    /// (part C D7), prunes this library's stale choices and answers its
    /// choices (version group → `rel_path`).
    pub fn set_default_revision(
        &self,
        generation: u64,
        id: u32,
    ) -> Result<BTreeMap<String, String>, IpcError> {
        let (session, local) = self.entry_session(generation, id)?;
        let (group, rel) = crate::library::revision_choice(&session, local)?;
        let root = session.root.clone();
        let settings = self.edit(|s| {
            s.set_revision_default(&root, &group, &rel);
            s.prune_revision_defaults(&root, &|g, r| crate::library::revision_live(&session, g, r));
        })?;
        Ok(settings
            .revision_defaults_of(&root)
            .cloned()
            .unwrap_or_default())
    }

    /// Reads the art the updates and DLC of entry `id` carry in the clear
    /// into their empty slots, in a job undone like any manual write (part
    /// C D11 b). A child that resolves outside the library is not read.
    /// `WriteDenied` when nothing could be written and a write was refused
    /// (the read-only reason the panel shows).
    pub fn read_child_art(&self, generation: u64, id: u32) -> Result<ChildArtReadView, IpcError> {
        let (_writing, session, local, cfg) = self.writable_entry(generation, id)?;
        let root = absolute_root(&session)?;
        let entry = &session.entries[local as usize];
        let mut skipped = Vec::new();
        let mut inside: Vec<(u32, &Path)> = Vec::new();
        for (index, child) in entry.rom.children.iter().enumerate() {
            match inside_root(&session, &child.path) {
                Ok(_) => inside.push((index as u32, child.path.as_path())),
                Err(_) => skipped.push(ChildSkipView {
                    index: index as u32,
                    why: SkipWhy::Refused,
                }),
            }
        }
        let paths: Vec<&Path> = inside.iter().map(|(_, p)| *p).collect();
        let (job, report) = read_children_art(
            &root,
            &paths,
            &cfg.data_dir,
            &self.manual_options_for(&cfg, generation, id),
        )?;
        // Nothing written and a write refused: the library cannot be
        // written (children without art in the clear do not hide that).
        if report.written.is_empty()
            && report
                .skipped
                .iter()
                .any(|(_, why)| *why == SkipWhy::ReadOnly)
        {
            return Err(IpcError::WriteDenied(session.root.display().to_string()));
        }
        for (path, why) in &report.skipped {
            if let Some((index, _)) = inside.iter().find(|(_, p)| p == path) {
                skipped.push(ChildSkipView {
                    index: *index,
                    why: *why,
                });
            }
        }
        skipped.sort_by_key(|s| s.index);
        Ok(ChildArtReadView {
            job,
            written: u32::try_from(report.written.len()).unwrap_or(u32::MAX),
            skipped,
            children: crate::library::entry_children(&session, local)?,
        })
    }

    /// The shared SQLite cache (hash memo, DATs), created on first use.
    pub fn cache(&self) -> Result<Cache, IpcError> {
        let dir = &self.base.cache_dir;
        std::fs::create_dir_all(dir).map_err(|e| IpcError::Io(e.to_string()))?;
        Cache::open(&dir.join(CACHE_FILE)).map_err(|e| IpcError::Io(e.to_string()))
    }

    /// Drops the stored IGDB answers (IGDB turned off or a key of it
    /// removed): its terms allow keeping them only while in use (B10).
    pub(crate) fn forget_igdb_answers(&self) {
        if let Ok(cache) = self.cache() {
            coverly_core::metadata::igdb::forget_cached(&cache);
        }
    }

    /// [`AppState::forget_igdb_answers`] when `key` is one of IGDB's.
    pub(crate) fn forget_igdb_answers_of(&self, key: CredentialKey) {
        if matches!(
            key,
            CredentialKey::IgdbClientId | CredentialKey::IgdbClientSecret
        ) {
            self.forget_igdb_answers();
        }
    }
}

/// Profiles, credentials and "Search by title".
impl AppState {
    /// Built-ins (read-only) first, then the custom profiles that load.
    pub fn list_profiles(&self) -> Vec<ProfileInfoView> {
        all_profiles(&self.custom_profiles())
            .iter()
            .map(|(p, builtin)| ProfileInfoView::of(p, *builtin))
            .collect()
    }

    /// Saves custom profile `p`, replacing custom profile `replaces` (a
    /// rename moves the default profile and the max size with it). Problems
    /// come back as field errors and nothing is saved then.
    pub fn save_profile(
        &self,
        p: ProfileFile,
        replaces: Option<String>,
    ) -> Result<ProfileSaveView, IpcError> {
        let store = self.custom_store();
        let customs = store.load().0;
        if let Some(old) = &replaces {
            if !customs.iter().any(|c| &c.id == old) {
                return Err(IpcError::BadRequest(format!("no custom profile `{old}`")));
            }
        }
        let builtin_ids: Vec<String> = builtin_profiles().into_iter().map(|b| b.id).collect();
        let mut errors = validate_profile(&p, &builtin_ids);
        let taken = customs.iter().any(|c| {
            c.id.eq_ignore_ascii_case(&p.id) && replaces.as_deref() != Some(c.id.as_str())
        });
        if taken && !errors.iter().any(|e| e.field == "id") {
            errors.push(FieldError::new("id", FieldErrorCode::Duplicate));
        }
        if !errors.is_empty() {
            return Ok(ProfileSaveView {
                profiles: self.list_profiles(),
                errors,
            });
        }
        store
            .save(&p, replaces.as_deref())
            .map_err(|e| IpcError::Settings(e.to_string()))?;
        log::info!("custom profile saved: {}", p.id);
        if let Some(old) = replaces.filter(|o| *o != p.id) {
            self.rename_profile_refs(&old, Some(&p.id))?;
        }
        Ok(ProfileSaveView {
            profiles: self.list_profiles(),
            errors: Vec::new(),
        })
    }

    /// Deletes custom profile `id`; the default profile falls back to
    /// detection and its max size goes with it. Built-ins are read-only.
    pub fn delete_profile(&self, id: &str) -> Result<Vec<ProfileInfoView>, IpcError> {
        if builtin_profiles()
            .iter()
            .any(|b| b.id.eq_ignore_ascii_case(id))
        {
            return Err(IpcError::BadRequest(
                "built-in profiles are read-only".into(),
            ));
        }
        let deleted = self
            .custom_store()
            .delete(id)
            .map_err(|_| IpcError::UnknownProfile(id.to_string()))?;
        if !deleted {
            return Err(IpcError::UnknownProfile(id.to_string()));
        }
        log::info!("custom profile deleted: {id}");
        self.rename_profile_refs(id, None)?;
        Ok(self.list_profiles())
    }

    /// The default profile and the per-profile max size follow a rename
    /// (or are dropped with a delete).
    fn rename_profile_refs(&self, old: &str, new: Option<&str>) -> Result<(), IpcError> {
        let s = self.settings();
        let mut patch = serde_json::Map::new();
        if s.library.default_profile.as_deref() == Some(old) {
            patch.insert(
                "library".into(),
                serde_json::json!({ "default_profile": new }),
            );
        }
        if let Some(size) = s.art.max_size.get(old) {
            // A merge patch merges maps: the old key is removed with an
            // explicit null, or it stays (and fails validation as an
            // unknown profile once the file is gone).
            let mut sizes = serde_json::Map::new();
            sizes.insert(old.to_string(), serde_json::Value::Null);
            if let Some(n) = new {
                sizes.insert(n.to_string(), serde_json::json!(size));
            }
            patch.insert("art".into(), serde_json::json!({ "max_size": sizes }));
        }
        if let Some(on) = s.organize.game_folders.get(old) {
            // The game folders override follows the profile (game folders
            // spec D1), like its size above.
            let mut map = serde_json::Map::new();
            map.insert(old.to_string(), serde_json::Value::Null);
            if let Some(n) = new {
                map.insert(n.to_string(), serde_json::json!(on));
            }
            patch.insert(
                "organize".into(),
                serde_json::json!({ "game_folders": map }),
            );
        }
        if patch.is_empty() {
            return Ok(());
        }
        let out = self.update_settings(&serde_json::Value::Object(patch))?;
        match out.errors.first() {
            None => Ok(()),
            Some(e) => Err(IpcError::Settings(format!("{} is not valid", e.field))),
        }
    }

    /// Where `p` puts the art of `ex`, with its layout problems (the id of
    /// a profile being created may still be empty: id errors are left out).
    pub fn preview_profile(&self, p: &ProfileFile, ex: &PreviewExample) -> ProfilePreviewView {
        let builtin_ids: Vec<String> = builtin_profiles().into_iter().map(|b| b.id).collect();
        ProfilePreviewView {
            paths: preview_paths(p, ex, &SystemDb::builtin()),
            errors: validate_profile(p, &builtin_ids)
                .into_iter()
                .filter(|e| e.field != "id")
                .collect(),
        }
    }

    /// Whether the keychain works and which keys are set (never values).
    pub fn credential_status(&self) -> CredentialStatus {
        coverly_core::credentials::status(self.credentials.as_ref())
    }

    /// Stores a credential (an empty value clears it); only the status comes back.
    pub fn set_credential(&self, key: &str, value: &str) -> Result<CredentialStatus, IpcError> {
        let key = credential_key(key)?;
        let stored = store_secret(self.credentials.as_ref(), key, value);
        self.forget_keys();
        self.forget_health_of(key);
        if value.is_empty() {
            self.forget_igdb_answers_of(key);
        }
        stored?;
        log::info!("credential set: {}", key.account());
        Ok(self.credential_status())
    }

    pub fn clear_credential(&self, key: &str) -> Result<CredentialStatus, IpcError> {
        let key = credential_key(key)?;
        if !self.credentials.available() {
            return Err(IpcError::KeychainUnavailable);
        }
        let cleared = self.credentials.clear(key);
        self.forget_keys();
        self.forget_health_of(key);
        self.forget_igdb_answers_of(key);
        let data = if matches!(
            key,
            CredentialKey::RetroachievementsUser | CredentialKey::RetroachievementsApiKey
        ) {
            self.forget_ra_data()
        } else {
            Ok(())
        };
        cleared?;
        data?;
        log::info!("credential cleared: {}", key.account());
        Ok(self.credential_status())
    }

    /// Identifies entry `id`: a manual identity (kept in the app data dir,
    /// never the backup folder) first, else hash → DAT, else the name.
    pub fn identify_entry(
        &self,
        generation: u64,
        id: u32,
        systems: &SystemDb,
    ) -> Result<IdentityView, IpcError> {
        let (session, local) = self.entry_session(generation, id)?;
        let cache = self.cache()?;
        let cfg = self.fill_config();
        let http = PoliteHttp::new(UreqHttp::new(&cfg.net), &cfg.net);
        let http = Asking::new(&http, &cfg);
        let overrides = Overrides::read(&cfg.overrides_dir.join(OVERRIDES_FILE));
        crate::library::identify::identify_entry(
            &session,
            local,
            systems,
            &cache,
            &http,
            &cfg.endpoints.database,
            &overrides,
        )
    }

    /// "Search by title": candidates for a typed title (untrusted: empty,
    /// over-long or control-character queries are refused), best first.
    pub fn search_entry_art(
        &self,
        generation: u64,
        id: u32,
        media: Media,
        query: &str,
    ) -> Result<Vec<CandidateView>, IpcError> {
        let (session, local) = self.known_entry(generation, id)?;
        if session.profile.slot(media).is_none() {
            return Err(IpcError::BadRequest(
                "this layout cannot store that media".into(),
            ));
        }
        let cfg = self.fill_config();
        let db = SystemDb::builtin();
        let system = db
            .get(&session.entries[local as usize].system_id)
            .ok_or(IpcError::UnknownEntry(id))?;
        let settings = cfg.settings.fill_settings();
        let found = with_env(&cfg, |env| {
            Ok(env.search_title(system, media, query, &settings)?)
        })?;
        let views = found
            .iter()
            .enumerate()
            // Search results are not a pick: no reason.
            .map(|(i, c)| candidate_view(i, c, None))
            .collect();
        *lock(&self.searches) = Some(EntrySearch {
            generation,
            id,
            media,
            child: None,
            candidates: found,
        });
        Ok(views)
    }

    /// «Buscar arte» on update or DLC `child_index` of entry `id` (D11):
    /// a title search (refused like the drawer's: empty, over-long or
    /// control characters) keeping only ScreenScraper and SteamGridDB
    /// results, the origins a child slot records. Nothing is written.
    pub fn search_child_art(
        &self,
        generation: u64,
        id: u32,
        child_index: u32,
        query: &str,
    ) -> Result<Vec<CandidateView>, IpcError> {
        let (session, local) = self.known_entry(generation, id)?;
        let entry = &session.entries[local as usize];
        if entry.rom.children.get(child_index as usize).is_none() {
            return Err(IpcError::UnknownChild(child_index));
        }
        let cfg = self.fill_config();
        let db = SystemDb::builtin();
        let system = db.get(&entry.system_id).ok_or(IpcError::UnknownEntry(id))?;
        let settings = cfg.settings.fill_settings();
        let found: Vec<Candidate> = with_env(&cfg, |env| {
            match env.search_title(system, Media::Cover, query, &settings) {
                // A source whose images are not used here may be down.
                Err(ArtError::NotResponding(s)) if child_origin(&s).is_none() => Ok(Vec::new()),
                found => Ok(found?),
            }
        })?
        .into_iter()
        .filter(|c| child_origin(&c.source).is_some())
        .collect();
        let views = found
            .iter()
            .enumerate()
            .map(|(i, c)| candidate_view(i, c, None))
            .collect();
        *lock(&self.searches) = Some(EntrySearch {
            generation,
            id,
            media: Media::Cover,
            child: Some(child_index),
            candidates: found,
        });
        Ok(views)
    }

    /// Candidate `candidate` of the last search for child `child_index`.
    fn searched_child(
        &self,
        generation: u64,
        id: u32,
        child_index: u32,
        candidate: u32,
    ) -> Result<Candidate, IpcError> {
        match lock(&self.searches).as_ref() {
            Some(s) if s.generation == generation && s.id == id && s.child == Some(child_index) => {
                s.candidates
                    .get(candidate as usize)
                    .cloned()
                    .ok_or_else(|| IpcError::BadRequest(format!("no candidate {candidate}")))
            }
            _ => Err(IpcError::BadRequest("search first".into())),
        }
    }

    /// Found candidate `candidate` for a child, as it would be written
    /// (a PNG for its slot).
    pub fn child_search_art(
        &self,
        generation: u64,
        id: u32,
        child_index: u32,
        candidate: u32,
    ) -> Result<Vec<u8>, IpcError> {
        self.open_library(generation)?;
        let c = self.searched_child(generation, id, child_index, candidate)?;
        with_env(&self.fill_config(), |env| Ok(env.child_candidate_png(&c)?))
    }

    fn searched(
        &self,
        generation: u64,
        id: u32,
        media: Media,
        candidate: u32,
    ) -> Result<Candidate, IpcError> {
        match lock(&self.searches).as_ref() {
            Some(s)
                if s.generation == generation
                    && s.id == id
                    && s.media == media
                    && s.child.is_none() =>
            {
                s.candidates
                    .get(candidate as usize)
                    .cloned()
                    .ok_or_else(|| IpcError::BadRequest(format!("no candidate {candidate}")))
            }
            _ => Err(IpcError::BadRequest("search first".into())),
        }
    }

    /// Found candidate `candidate`, re-encoded as it would be written.
    pub fn entry_search_art(
        &self,
        generation: u64,
        id: u32,
        media: Media,
        candidate: u32,
    ) -> Result<Vec<u8>, IpcError> {
        let (session, _) = self.entry_session(generation, id)?;
        let c = self.searched(generation, id, media, candidate)?;
        let cfg = self.fill_config();
        let opts = cfg.settings.manual_options();
        with_env(&cfg, |env| {
            Ok(env.candidate_image(&session.profile, &c, &opts)?.bytes)
        })
    }

    /// Writes found candidate `candidate` to the ROM's own art target
    /// (never renamed; existing art backed up, undoable) and remembers the
    /// pick as the ROM's manual identity.
    pub fn set_entry_art_from_search(
        &self,
        generation: u64,
        id: u32,
        media: Media,
        candidate: u32,
    ) -> Result<Vec<EntryArtUpdate>, IpcError> {
        let (_writing, session, local, cfg) = self.writable_entry(generation, id)?;
        self.art_store_room(generation, id)?;
        let c = self.searched(generation, id, media, candidate)?;
        let target = art_target(&session, local, media)?;
        let root = absolute_root(&session)?;
        let entry = &session.entries[local as usize];
        let sys = &session.systems[entry.system as usize];
        let rel_path = entry
            .rom
            .path
            .strip_prefix(&sys.dir)
            .unwrap_or(&entry.rom.path);
        let rom = RomRef {
            system_id: &entry.system_id,
            folder: &sys.folder,
            system_dir: &sys.dir,
            rel_path,
            stem: &entry.rom.stem,
        };
        let history = self.manual_options_for(&cfg, generation, id);
        let report = with_env(&cfg, |env| {
            env.apply_candidate(&root, &session.profile, &rom, media, &target, &c, &history)
                .map_err(IpcError::from)
        })?;
        if let Some(ItemStatus::Failed { kind, message }) = report.items.first().map(|i| &i.status)
        {
            return Err(item_error(*kind, message));
        }
        if let Some(why) = report.paused {
            return Err(IpcError::Network(why));
        }
        remember_manual(&cfg.overrides_dir, &entry.rom.path, &c.name, &c.source)
            .map_err(|e| IpcError::Io(e.to_string()))?;
        // Another image is in the slot now: an older gallery pin must not
        // bring its image back on a later replacing fill.
        self.forget_choice(&cfg, &entry.rom.path, media);
        self.keep_pick(generation, id, media, Some(&c.source));
        self.refresh_entries(generation, &[id], &SystemDb::builtin())
    }

    /// «Buscar arte» on an update or DLC (part C D11): writes candidate
    /// `candidate` of that child's last search ([`Self::search_child_art`])
    /// into its `slot`, stamped with the service it came from. Only an
    /// explicit pick writes; only ScreenScraper and SteamGridDB results
    /// are taken (the origins a child slot records). The child is resolved
    /// from the session, never from a path the webview sends, and must lie
    /// inside the library. Answers the game's children with their new art
    /// marks.
    pub fn set_child_art_from_search(
        &self,
        generation: u64,
        id: u32,
        child_index: u32,
        slot: ChildMedia,
        candidate: u32,
    ) -> Result<Vec<crate::library::view::ChildView>, IpcError> {
        let (_writing, session, local, cfg) = self.writable_entry(generation, id)?;
        let child = session.entries[local as usize]
            .rom
            .children
            .get(child_index as usize)
            .ok_or(IpcError::UnknownChild(child_index))?;
        let c = self.searched_child(generation, id, child_index, candidate)?;
        let origin = child_origin(&c.source).ok_or_else(|| {
            IpcError::BadRequest(format!("{} art is not kept for add-ons", c.source))
        })?;
        inside_root(&session, &child.path)?;
        let png = with_env(&cfg, |env| Ok(env.child_candidate_png(&c)?))?;
        let root = absolute_root(&session)?;
        let (_job, why) = write_child_image(
            &root,
            &child.path,
            slot,
            &png,
            origin,
            &cfg.data_dir,
            &self.manual_options_for(&cfg, generation, id),
        )?;
        let shown = || child.path.display().to_string();
        match why {
            None => {}
            Some(SkipWhy::ReadOnly) => return Err(IpcError::WriteDenied(shown())),
            Some(SkipWhy::PathTooLong) => return Err(IpcError::NameInvalid(shown())),
            Some(SkipWhy::Refused) => return Err(IpcError::OutsideLibrary(shown())),
            Some(why) => {
                return Err(IpcError::BadRequest(format!("{why:?}: {}", shown())));
            }
        }
        crate::library::entry_children(&session, local)
    }

    /// "Forget manual match": entry `id` is identified as before again.
    pub fn clear_identity_override(&self, generation: u64, id: u32) -> Result<(), IpcError> {
        let (session, local) = self.known_entry(generation, id)?;
        forget_manual(
            &self.fill_config().overrides_dir,
            &session.entries[local as usize].rom.path,
        )
        .map(|_| ())
        .map_err(|e| IpcError::Io(e.to_string()))
    }
}

/// The origin a child art slot records for a search result from
/// `source`; `None` for a source a child slot does not record.
pub(crate) fn child_origin(source: &str) -> Option<ChildOrigin> {
    match source {
        "screenscraper" => Some(ChildOrigin::Screenscraper),
        "steamgriddb" => Some(ChildOrigin::Steamgriddb),
        _ => None,
    }
}

/// Only the closed set of credential names.
fn credential_key(name: &str) -> Result<CredentialKey, IpcError> {
    CredentialKey::parse(name)
        .ok_or_else(|| IpcError::BadRequest(format!("unknown credential `{name}`")))
}

fn recent_views(settings: &Settings) -> Vec<RecentView> {
    settings
        .library
        .recent
        .iter()
        .map(|r| RecentView {
            path: r.path.display().to_string(),
            name: r.name.clone(),
            profile_id: r.profile_id.clone(),
            roms: r.roms,
            opened_at: r.opened_at,
            available: r.path.is_dir(),
        })
        .collect()
}

pub(crate) fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// The folder at `path`, or why it cannot be used.
fn existing_folder(path: &Path) -> Result<(), IpcError> {
    let shown = path.display().to_string();
    match fs::metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(IpcError::NotAFolder(shown)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(IpcError::NotFound(shown)),
        Err(_) => Err(IpcError::Unreadable(shown)),
    }
}

impl AppState {
    /// What an organise survey learned about ScreenScraper (D29): a
    /// reported quota, a used-up quota, or an answer (the account works).
    fn note_online_lookup(&self, ss: &ScreenScraperSource<'_>) {
        let quota = ss.last_quota();
        if let Some(q) = quota {
            self.note_ss_quota(q);
        }
        let exhausted = ss.is_exhausted();
        let troubles: Vec<SourceTrouble> = exhausted
            .then(|| SourceTrouble {
                source: "screenscraper".into(),
                kind: TroubleKind::Exhausted,
            })
            .into_iter()
            .collect();
        // `ssuser` comes only with an answer the account was accepted for.
        let answered: BTreeSet<String> = quota
            .map(|_| "screenscraper".to_string())
            .into_iter()
            .collect();
        if !troubles.is_empty() || !answered.is_empty() {
            self.note_troubles(&troubles, &answered);
        }
    }
}

/// ScreenScraper is asked by CRC only when it is enabled, its account is
/// set and the plan is not offline (organise spec §6.5).
fn online_wanted(s: &Settings, keys: &SourceKeys, offline: bool) -> bool {
    !offline
        && keys.screenscraper_dev.is_some()
        && keys.screenscraper_user.is_some()
        && s.sources
            .order
            .iter()
            .any(|e| e.id == "screenscraper" && e.enabled)
}

/// Organising a loose pile (organise spec §4): the probe, plans kept by id.
impl AppState {
    /// The plans of the organise screen (apply and undo use them too).
    pub fn organize(&self) -> &OrganizeManager {
        &self.organize
    }

    /// A quick, name-only look at `path` (no file is read).
    pub fn probe_folder(&self, path: &Path) -> Result<FolderProbeView, IpcError> {
        existing_folder(path)?;
        // The default layout, when set, is where the pile would go: its
        // own folder names count as sorted.
        let layout = self
            .settings()
            .library
            .default_profile
            .and_then(|id| find_profile(&self.custom_profiles(), &id));
        probe_folder(path, &SystemDb::builtin(), layout.as_ref(), &OsMetaProbe)
            .map(FolderProbeView::from)
            .map_err(|_| IpcError::Unreadable(path.display().to_string()))
    }

    /// The options of `req` over `settings.organize`, with absolute paths.
    fn organize_options(
        settings: &Settings,
        req: &OrganizeRequest,
    ) -> Result<(PathBuf, OrganizeOptions), IpcError> {
        if req.source.trim().is_empty() {
            return Err(IpcError::BadRequest("no folder to organise".into()));
        }
        let source =
            std::path::absolute(Path::new(&req.source)).map_err(|e| IpcError::Io(e.to_string()))?;
        let mut opts = OrganizeOptions::from_settings(settings, req.layout.as_deref());
        opts.target = req
            .target
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| std::path::absolute(Path::new(t)).map_err(|e| IpcError::Io(e.to_string())))
            .transpose()?;
        if let Some(flat) = req.flat {
            opts.flat = flat;
        }
        if let Some(mode) = req.mode {
            opts.mode = Some(mode);
        }
        if let Some(names) = req.names {
            opts.names = names;
        }
        if let Some(duplicates) = req.duplicates {
            opts.duplicates = duplicates;
        }
        opts.offline = req.offline.unwrap_or(false);
        // The webview picks an emulator per system, never a folder to
        // write into: emulator data folders are CLI only (mods spec D16,
        // Q2).
        opts.emulators = req.emulators.clone();
        opts.emulator_data.clear();
        Ok((source, opts))
    }

    /// Plans organising `req.source` (blocking) with `decisions`. A survey
    /// kept for the same pile and options is reused (no file is read and
    /// no progress is sent); otherwise the pile is surveyed with throttled
    /// progress and can be cancelled with [`Self::organize_cancel`]. The
    /// plan is kept under a new id.
    pub fn organize_plan(
        &self,
        req: &OrganizeRequest,
        decisions: &[OrganizeDecision],
        events: Arc<dyn OrganizeEvents>,
    ) -> Result<OrganizePlanView, IpcError> {
        let cfg = self.fill_config();
        let (req, only, drop_rest) = self.resolve_drop(req)?;
        let req = &req;
        let (source, mut opts) = Self::organize_options(&cfg.settings, req)?;
        opts.only = only;
        existing_folder(&source)?;
        let profiles: Vec<Profile> = all_profiles(&self.custom_profiles())
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        let layout = match &req.import {
            // An import (library spec D23): everything but the source,
            // names, emulators and offline comes from the library.
            Some(import) => {
                let (import_opts, layout) = self.import_options(import, &source, opts, req.mode)?;
                opts = import_opts;
                layout
            }
            None => {
                let layout = profiles
                    .iter()
                    .find(|p| p.id == opts.layout)
                    .cloned()
                    .ok_or_else(|| IpcError::UnknownProfile(opts.layout.clone()))?;
                // Resolved for the layout this run uses (game folders spec
                // D1): the request, else the user's override, else the
                // profile's own.
                opts.game_folders = Some(
                    req.game_folders
                        .unwrap_or_else(|| layout.uses_game_folders(&cfg.settings.organize)),
                );
                layout
            }
        };
        if let Some(target) = &opts.target {
            existing_folder(target)?;
        }
        let db = SystemDb::builtin();
        fs::create_dir_all(&cfg.cache_dir).map_err(|e| IpcError::Io(e.to_string()))?;
        let cache = Cache::open(&cfg.cache_dir.join(CACHE_FILE))
            .map_err(|e| IpcError::Io(e.to_string()))?;
        let http = PoliteHttp::new(UreqHttp::new(&cfg.net), &cfg.net);
        let http = Asking::new(&http, &cfg);
        let store = DatStore::new(&http, &cache, cfg.endpoints.database.clone());
        let screenscraper = online_wanted(&cfg.settings, &cfg.keys, opts.offline)
            .then(|| {
                let dev = cfg.keys.screenscraper_dev.clone()?;
                Some(ScreenScraperSource::new(
                    &http,
                    &cache,
                    dev,
                    cfg.keys.screenscraper_user.clone(),
                    SsConfig {
                        base: cfg.endpoints.screenscraper.clone(),
                        ..SsConfig::default()
                    },
                ))
            })
            .flatten();
        let lookup = screenscraper
            .as_ref()
            .map(|source| ScreenScraperLookup::new(source, &db));
        let env = OrganizeEnv {
            db: &db,
            profiles: &profiles,
            cache: &cache,
            dats: (!opts.offline && opts.download_dats).then_some(&store),
            probe: &OsMetaProbe,
            online: lookup.as_ref().map(|l| l as &dyn OnlineLookup),
            titles: None,
            now: SystemTime::now(),
        };

        let plan_id = self.organize.next_id();
        let online = lookup.is_some();
        let kept = if req.rescan {
            None
        } else {
            self.organize.survey_for(&source, &opts, &layout, online)
        };
        // What was read of another disk at the same place says nothing.
        let kept = kept.filter(|(_, disk)| {
            let then = JobDisks {
                source: disk.clone(),
                ..JobDisks::default()
            };
            still_the_disks(&*self.resolver(), &then, &source, &source).is_ok()
        });
        let target = opts.target.clone().unwrap_or_else(|| source.clone());
        let mut disks = job_disks(&*self.resolver(), &target, Some(&source));
        let survey = match kept {
            Some((kept, disk)) => {
                if let Some(now) = &mut disks {
                    match target == source {
                        true => now.root = disk,
                        false => now.source = disk,
                    }
                }
                kept
            }
            None => {
                let cancel = self.organize.begin(plan_id);
                let throttle = Throttle::new(plan_id, events);
                let found = survey(&source, &opts, &env, &|p| throttle.progress(p), &cancel);
                self.organize.finish(plan_id);
                if let Some(ss) = &screenscraper {
                    self.note_online_lookup(ss);
                }
                let found = found?;
                log::info!(
                    "organise plan {plan_id}: surveyed {} items",
                    found.entries.len()
                );
                Arc::new(found)
            }
        };
        // The optional Switch catalogue (plan P-2): fetched or refreshed
        // only when it is on, the plan is online and the pile has a Switch
        // item; identification then reads it locally (P-1).
        let catalog = self.plan_catalog(
            &cfg.settings,
            &cfg.net,
            &cfg.data_dir,
            &survey,
            opts.offline,
        );
        let env = OrganizeEnv {
            titles: catalog.as_deref().map(|c| c as &dyn TitleNames),
            ..env
        };
        let plan = plan_from_survey(&survey, &opts, decisions, &env);
        self.release_catalog(catalog, &cfg.data_dir);
        let mut plan = plan?;
        // After the survey, so a quota it found used up is already noted.
        plan.integration_notices = crate::integrations::organize_notices(
            &self.integrations_view(),
            opts.offline,
            survey.has_switch(),
        );
        let stored = self.organize.store(
            plan_id,
            StoredPlan {
                // A kept plan never asks to read the folder again.
                request: OrganizeRequest {
                    rescan: false,
                    ..req.clone()
                },
                source,
                opts,
                layout,
                online,
                survey,
                disks,
                plan,
                drop_rest: drop_rest.clone(),
            },
        );
        Ok(OrganizePlanView {
            plan_id,
            rule_legs: coverly_core::organize::rule_legs(&stored.plan),
            plan: stored.plan.clone(),
            drop_rest,
        })
    }

    /// A drop import's request (library A.2 D52): the dropped files of
    /// `req.drop` grouped by folder; the first folder is the source and
    /// only its files are planned; the others are counted. A re-plan of
    /// the same drop reuses the kept plan's files (a token is used once).
    #[allow(clippy::type_complexity)]
    fn resolve_drop(
        &self,
        req: &OrganizeRequest,
    ) -> Result<(OrganizeRequest, Option<Vec<PathBuf>>, Option<DropRestView>), IpcError> {
        let Some(token) = req.drop else {
            return Ok((req.clone(), None, None));
        };
        if let Some(kept) = self.organize.plan_of_drop(token) {
            let req = OrganizeRequest {
                source: kept.source.display().to_string(),
                ..req.clone()
            };
            return Ok((req, kept.opts.only.clone(), kept.drop_rest.clone()));
        }
        let paths = lock(&self.drops)
            .take(token, Instant::now())
            .ok_or_else(|| IpcError::BadRequest("the dropped files are gone".into()))?;
        let mut groups: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
        for p in paths {
            let p = std::path::absolute(&p).map_err(|e| IpcError::Io(e.to_string()))?;
            let Some(parent) = p.parent().map(Path::to_path_buf) else {
                continue;
            };
            match groups.iter_mut().find(|(d, _)| *d == parent) {
                Some((_, files)) => files.push(p),
                None => groups.push((parent, vec![p])),
            }
        }
        let mut groups = groups.into_iter();
        let (source, only) = groups
            .next()
            .ok_or_else(|| IpcError::BadRequest("nothing was dropped".into()))?;
        let rest: Vec<(PathBuf, Vec<PathBuf>)> = groups.collect();
        let drop_rest = rest.first().map(|(folder, _)| DropRestView {
            count: rest.iter().map(|(_, f)| f.len()).sum(),
            folder: folder.display().to_string(),
        });
        let req = OrganizeRequest {
            source: source.display().to_string(),
            ..req.clone()
        };
        Ok((req, Some(only), drop_rest))
    }

    /// Cancels plan `plan_id` while its survey runs; a no-op otherwise.
    pub fn organize_cancel(&self, plan_id: u64) -> Result<(), IpcError> {
        self.organize.cancel(plan_id);
        Ok(())
    }

    /// Plan `plan_id` again from its kept survey with `decisions` (no file
    /// is read): what apply runs, so the webview never sends a plan.
    fn decided_plan(
        &self,
        plan_id: u64,
        decisions: &[OrganizeDecision],
        cfg: &FillConfig,
    ) -> Result<OrganizePlan, IpcError> {
        let stored = self.organize.get(plan_id)?;
        let db = SystemDb::builtin();
        fs::create_dir_all(&cfg.cache_dir).map_err(|e| IpcError::Io(e.to_string()))?;
        let cache = Cache::open(&cfg.cache_dir.join(CACHE_FILE))
            .map_err(|e| IpcError::Io(e.to_string()))?;
        // The layout as surveyed, even if its custom profile changed since.
        let profiles = [stored.layout.clone()];
        let catalog = self.kept_catalog(&cfg.settings, &cfg.data_dir, &stored.survey);
        let env = OrganizeEnv {
            db: &db,
            profiles: &profiles,
            cache: &cache,
            dats: None,
            probe: &OsMetaProbe,
            online: None,
            titles: catalog.as_deref().map(|c| c as &dyn TitleNames),
            now: SystemTime::now(),
        };
        let plan = plan_from_survey(&stored.survey, &stored.opts, decisions, &env);
        self.release_catalog(catalog, &cfg.data_dir);
        Ok(plan?)
    }

    /// Takes the manual-write guard for an organise write: refused while a
    /// fill gathers, applies or is paused (it resumes into its journal),
    /// or another write (or apply) runs.
    pub(crate) fn organize_guard(&self) -> Result<crate::jobs::OwnedManualWrite, IpcError> {
        if self.jobs.paused() {
            return Err(IpcError::JobRunning);
        }
        // A job wants the disk: the background reading ends, and goes on at
        // the next scan.
        self.ids.stop();
        self.jobs.begin_manual_owned()
    }

    /// The guard of a copy to a device: the files of the library stay where
    /// they are until it drops.
    pub(crate) fn copy_guard(&self) -> Result<crate::jobs::OwnedManualWrite, IpcError> {
        self.ids.stop();
        self.jobs.begin_manual_owned()
    }

    /// Applies plan `plan_id` with `decisions` on a worker thread (the
    /// backend re-plans from its own survey). Fills and other writes are
    /// refused until it ends; progress and the end arrive through
    /// `events`. The kept plans are dropped: the pile changes.
    ///
    /// When the decided plan writes 10 GB or more, or has huge items
    /// (systems batch 3 D23, adjustments D15, D16), nothing starts unless
    /// `confirm` names every huge item and at least the decided plan's
    /// bytes: [`IpcError::LargeTransfer`] carries the numbers to ask
    /// about. A huge item the user declined is sent as `Choice::Decline`,
    /// so the decided plan already leaves it.
    pub fn organize_apply(
        &self,
        plan_id: u64,
        decisions: &[OrganizeDecision],
        confirm: Option<&LargeConfirm>,
        events: Arc<dyn OrganizeEvents>,
    ) -> Result<OrganizeJobView, IpcError> {
        let cfg = self.fill_config();
        let mut plan = self.decided_plan(plan_id, decisions, &cfg)?;
        coverly_core::organize::gate(&plan, confirm)?;
        let stored = self.organize.get(plan_id)?;
        let external_tools = stored.opts.limits.external_tools;
        check_organize_data_dir(&cfg, &[&plan.source_root, &plan.target_root])?;
        let guard = self.organize_guard()?;
        fs::create_dir_all(&cfg.data_dir).map_err(|e| IpcError::Io(e.to_string()))?;
        let held = Some(HeldDisks::of(&plan.target_root, &plan.source_root));
        // Another disk may be there since the plan was made.
        if let Some(disks) = &stored.disks {
            still_the_disks(
                &*self.resolver(),
                disks,
                &plan.target_root,
                &plan.source_root,
            )?;
        }
        // It is undone and resumed on its own disks only.
        let disks = stored.disks.clone().or_else(|| {
            job_disks(
                &*self.resolver(),
                &plan.target_root,
                Some(&plan.source_root),
            )
        });
        // An import claims its row last, once nothing else can refuse it
        // (library spec §9): the tag goes into the journal header.
        let hook = match &stored.request.import {
            Some(import) => {
                let mode = match stored.opts.mode {
                    Some(coverly_core::organize::TransferMode::Move) => {
                        coverly_core::library::import::ImportMode::Move
                    }
                    _ => coverly_core::library::import::ImportMode::Copy,
                };
                let (tag, hook) =
                    self.claim_import(&import.root_id, &plan, mode, disks.as_ref())?;
                plan.import = Some(tag);
                Some(hook)
            }
            None => None,
        };
        let in_library = plan.counts.in_library;
        // A copy leaves its source alone, so that disk may go.
        let moves = plan.mode == coverly_core::organize::TransferMode::Move;
        let tag = JournalTag {
            disks: disks.map(|d| JobDisks {
                source: d.source.filter(|_| moves),
                ..d
            }),
            held,
            ..JournalTag::default()
        };
        self.organize.forget_all();
        log::info!(
            "organise plan {plan_id}: applying {} items",
            plan.counts.roms
        );
        let start = ApplyStart {
            plan_id,
            job: None,
            target_root: plan.target_root.display().to_string(),
            layout: plan.layout.clone(),
            roots: vec![plan.source_root.clone(), plan.target_root.clone()],
            data_dir: cfg.data_dir.clone(),
            overrides_dir: cfg.overrides_dir.clone(),
            external_tools,
        };
        Ok(self.organize.spawn_apply(start, guard, events, move |env| {
            let env = coverly_core::organize::ApplyEnv { tag, ..*env };
            let outcome = apply_organize(&plan, &env);
            if let Some(hook) = &hook {
                hook.finish(&outcome, in_library);
            }
            outcome
        }))
    }

    /// Continues the paused or interrupted organise job `job` from the
    /// plan saved with it, into the same journal (like [`Self::organize_apply`]).
    pub fn organize_resume(
        &self,
        job: &str,
        events: Arc<dyn OrganizeEvents>,
    ) -> Result<OrganizeJobView, IpcError> {
        let cfg = self.fill_config();
        let plan = load_plan(&cfg.data_dir, job)?;
        let summary = list_jobs(&cfg.data_dir)?
            .into_iter()
            .find(|j| j.job == job)
            .ok_or(IpcError::NoPlan)?;
        if summary.undone || summary.complete {
            return Err(IpcError::BadRequest(format!(
                "job {job} has nothing left to resume"
            )));
        }
        // Its card is asked for, and the import stays as it is.
        if summary.kind == JobKind::Bring {
            return Err(WriteError::NeedsDevice(job.to_string()).into());
        }
        check_organize_data_dir(&cfg, &[&plan.source_root, &plan.target_root])?;
        self.check_job_places(&summary)?;
        let guard = self.organize_guard()?;
        self.organize.forget_all();
        self.moves.forget_all();
        let start = ApplyStart {
            plan_id: self.organize.next_id(),
            job: Some(job.to_string()),
            target_root: plan.target_root.display().to_string(),
            layout: plan.layout.clone(),
            roots: vec![plan.source_root.clone(), plan.target_root.clone()],
            data_dir: cfg.data_dir.clone(),
            overrides_dir: cfg.overrides_dir.clone(),
            external_tools: OrganizeOptions::from_settings(&cfg.settings, None)
                .limits
                .external_tools,
        };
        let end = match (plan.import.as_ref(), &summary.location) {
            (Some(tag), _) => self
                .resume_hook(tag)?
                .map(|hook| LegEnd::Import(Box::new(hook))),
            (None, Some(at)) => self.set_aside_end(at),
            (None, None) => None,
        };
        let trash = Arc::clone(&self.trash);
        let in_library = plan.counts.in_library;
        let job = job.to_string();
        Ok(self.organize.spawn_apply(start, guard, events, move |env| {
            let outcome = resume_organize(
                &job,
                &coverly_core::organize::ApplyEnv {
                    tag: Default::default(),
                    trash: &*trash,
                    ..*env
                },
            );
            if let Some(end) = &end {
                end.finish(&plan, &outcome, in_library);
            }
            outcome
        }))
    }

    /// Stops the running apply before its next item (a no-op otherwise).
    pub fn organize_cancel_apply(&self) -> Result<(), IpcError> {
        self.organize.cancel_apply();
        Ok(())
    }

    /// The current (or last) organise apply of this app session.
    pub fn organize_job(&self) -> Option<OrganizeJobView> {
        self.organize.current_apply()
    }

    /// Undoes job `job`. Newer jobs that wrote under its folders (a fill
    /// that added covers to the organised tree) would be orphaned: refused
    /// with [`IpcError::LaterJobs`] (their ids as detail) unless
    /// `include_later`, which undoes them too, newest first.
    pub fn organize_undo(
        &self,
        job: &str,
        include_later: bool,
    ) -> Result<OrganizeUndoView, IpcError> {
        if self.jobs.paused() {
            return Err(IpcError::JobRunning);
        }
        let _writing = self.jobs.begin_manual()?;
        let data_dir = self.fill_config().data_dir.clone();
        // A move from several locations is one job of the user's: its whole
        // group goes back.
        let (members, later) = with_later(&data_dir, job)?;
        if !later.is_empty() && !include_later {
            let ids: Vec<&str> = later.iter().map(|j| j.job.as_str()).collect();
            return Err(IpcError::LaterJobs(ids.join(", ")));
        }
        let jobs: Vec<JobSummary> = later.iter().chain(&members).cloned().collect();
        // What came from a device goes back by its own way.
        if jobs.iter().any(|j| j.kind == JobKind::Bring) {
            let mut out = Undone {
                may_undo: later.iter().map(|j| j.job.clone()).collect(),
                ..Undone::default()
            };
            self.forget_library_plans();
            let never = AtomicBool::new(false);
            self.undo_in_turn(&data_dir, &jobs, &never, &|_| {}, &mut out)?;
            // One with games that stay, or that wait, was not undone.
            let now = list_jobs(&data_dir)?;
            let is_undone = |id: &str| now.iter().all(|j| j.job != id || j.undone);
            let done = later.into_iter().filter(|j| is_undone(&j.job));
            return Ok(OrganizeUndoView {
                report: out.reports,
                brought: out.brought,
                later_jobs: done.map(JobHistoryView::from).collect(),
            });
        }
        // Every disk of every job, before any is undone.
        for j in &jobs {
            self.check_job_places(j)?;
        }
        let ids: Vec<String> = jobs.iter().map(|j| j.job.clone()).collect();
        let (mut report, stopped) = undo_jobs_until_error(&data_dir, &ids, self.trash.as_ref());
        // The folders a move of pictures emptied are not pictures.
        for r in &mut report {
            if (jobs.iter()).any(|j| j.job == r.job && j.kind == JobKind::Covers) {
                r.restored.retain(|p| !p.is_dir());
            }
        }
        self.organize.forget_all();
        self.dedupe.forget_all();
        self.moves.forget_all();
        log::info!("undid organise job {job} ({} jobs)", report.len());
        let (undone, left): (Vec<JobSummary>, Vec<JobSummary>) = jobs
            .into_iter()
            .partition(|j| report.iter().any(|r| r.job == j.job));
        // The one it stopped at may be half undone: its games too are
        // where their files are.
        if stopped.is_some() {
            self.note_half_undone(&left);
        }
        self.note_undone(&undone);
        if let Some(e) = stopped {
            return Err(e.into());
        }
        Ok(OrganizeUndoView {
            report,
            brought: Vec::new(),
            later_jobs: later.into_iter().map(JobHistoryView::from).collect(),
        })
    }

    /// Writes plan `plan_id` (as planned, decisions included) to `dest` as JSON.
    pub fn organize_export_plan(&self, plan_id: u64, dest: &Path) -> Result<(), IpcError> {
        let stored = self.organize.get(plan_id)?;
        write_export(dest, |w| {
            serde_json::to_writer_pretty(w, &stored.plan).map_err(io::Error::other)
        })
    }
}

/// Duplicates (duplicates spec §11, §12): plans kept by id, picks, the
/// apply behind the manual-write guard. Undo is `organize_undo`.
impl AppState {
    /// The plans of the duplicates screen and its apply.
    pub fn dedupe(&self) -> &DedupeManager {
        &self.dedupe
    }

    /// The options of `req` over `settings.dedupe`.
    fn dedupe_options(settings: &Settings, req: &DedupeRequest) -> Result<DedupeOptions, IpcError> {
        let mut opts = DedupeOptions::from_settings(&settings.dedupe);
        Self::regroup_options(&mut opts, req)?;
        if let Some(systems) = &req.systems {
            opts.systems = Some(systems.clone());
        }
        opts.offline = req.offline.unwrap_or(false);
        opts.reset_choices = req.reset_choices;
        opts.forced_keepers = req
            .forced_keepers
            .iter()
            .filter(|p| !p.trim().is_empty())
            .map(|p| std::path::absolute(Path::new(p)).map_err(|e| IpcError::Io(e.to_string())))
            .collect::<Result<_, _>>()?;
        Ok(opts)
    }

    /// What a regroup may change: levels, 1G1R, rules and where the copies go.
    fn regroup_options(opts: &mut DedupeOptions, req: &DedupeRequest) -> Result<(), IpcError> {
        if let Some(levels) = &req.levels {
            opts.levels = levels.clone();
        }
        if let Some(on) = req.one_game_one_rom {
            opts.one_game_one_rom = on;
        }
        if let Some(rules) = &req.rules {
            opts.rules = rules.clone();
        }
        if let Some(q) = &req.quarantine {
            opts.quarantine = match q {
                QuarantineChoice::Folder { path } => QuarantineChoice::Folder {
                    path: std::path::absolute(path).map_err(|e| IpcError::Io(e.to_string()))?,
                },
                other => other.clone(),
            };
        }
        Ok(())
    }

    /// Plans the duplicates of the library at `root`, or of every connected
    /// location of the library for `None` (storage spec S30); blocking, a
    /// dry run: throttled progress through `events`, cancelled by
    /// [`Self::dedupe_cancel`]. The plan is kept under a new id.
    pub fn dedupe_plan<'a>(
        &self,
        root: impl Into<Option<&'a Path>>,
        req: &DedupeRequest,
        events: Arc<dyn DedupeEvents>,
    ) -> Result<DedupePlanView, IpcError> {
        let cfg = self.fill_config();
        let settings = &cfg.settings;
        let db = SystemDb::builtin();
        // Each folder looked in, with its layout; the location it is.
        let mut places: Vec<DedupePlace> = Vec::new();
        match root.into() {
            None => {
                let (layout, connected) = self.connected_locations()?;
                let layout = settings.art_profile(&layout);
                for l in connected {
                    let here = fit_to_root(&layout, &l.path, &db);
                    places.push((l.path, here, Some((l.id, l.name))));
                }
            }
            Some(root) => {
                existing_folder(root)?;
                let root = std::path::absolute(root).map_err(|e| IpcError::Io(e.to_string()))?;
                // The open library's profile when it is this library (what
                // its screen shows), else picked as opening it would.
                let open = lock(&self.session).clone();
                let open = open.and_then(|lib| {
                    lib.slots
                        .iter()
                        .filter_map(|s| s.part.session().cloned())
                        .find(|s| std::path::absolute(&s.root).ok() == Some(root.clone()))
                });
                let profile = match open {
                    Some(s) if req.profile.is_none() => s.profile.clone(),
                    _ => crate::library::library_profile(
                        &root,
                        req.profile.as_deref(),
                        &self.custom_profiles(),
                        settings,
                        &db,
                    )?,
                };
                places.push((root, profile, None));
            }
        }
        let opts = Self::dedupe_options(settings, req)?;
        let root = places[0].0.clone();
        let cache = self.cache()?;
        let http = PoliteHttp::new(UreqHttp::new(&cfg.net), &cfg.net);
        let http = Asking::new(&http, &cfg);
        let store = DatStore::new(&http, &cache, cfg.endpoints.database.clone());
        // External tools as organise uses them (one setting), never found
        // inside the library (it holds the quarantine) or a custom
        // quarantine.
        let limits = Limits {
            external_tools: OrganizeOptions::from_settings(settings, None)
                .limits
                .external_tools,
            ..Limits::default()
        };
        let mut avoid: Vec<&Path> = places.iter().map(|(p, _, _)| p.as_path()).collect();
        if let QuarantineChoice::Folder { path } = &opts.quarantine {
            avoid.push(path);
        }
        let tools = Arc::new(match &self.tool_search {
            Some(search) => ToolsOnDemand::with_search(search.clone(), &avoid),
            None => ToolsOnDemand::new(&avoid),
        });
        let listing = ArchiveEntryListing::with_tools_on_demand(limits.clone(), Arc::clone(&tools));
        let discs = ReaderDiscProbe::new(ArchiveEntryListing::with_tools_on_demand(limits, tools));

        let plan_id = self.dedupe.next_id();
        let cancel = self.dedupe.begin(plan_id);
        let throttle = DedupeThrottle::new(plan_id, events);
        let progress = |p: coverly_core::dedupe::DedupeProgress| throttle.progress(&p);
        let scans: Vec<_> = places
            .iter()
            .map(|(root, profile, _)| scan_library(root, profile, &db, &self.scan_options()))
            .collect();
        let env = DedupeEnv {
            cache: &cache,
            db: &db,
            profile: &places[0].1,
            settings,
            listing: &listing,
            discs: &discs,
            dats: (!opts.offline).then_some(&store),
            bytes: self.file_bytes.as_ref(),
            progress: &progress,
            cancel: &cancel,
        };
        let parts: Vec<DedupePart> = places
            .iter()
            .zip(&scans)
            .filter_map(|((_, profile, location), scan)| {
                let (root_id, label) = location.clone()?;
                Some(DedupePart {
                    root_id,
                    label,
                    scan,
                    profile,
                })
            })
            .collect();
        let planned = if parts.is_empty() {
            plan_dedupe(&scans[0], &opts, &env)
        } else {
            plan_dedupe_locations(&parts, &opts, &env)
        };
        drop(parts);
        self.dedupe.finish(plan_id);
        let plan = planned?;
        log::info!(
            "duplicates plan {plan_id}: {} groups, {} extras",
            plan.totals.groups,
            plan.totals.extras
        );
        let trash_available = places.iter().all(|(p, _, _)| self.trash.available(p));
        Ok(self.dedupe.store(
            plan_id,
            StoredDedupe {
                root,
                opts,
                plan,
                skipped_groups: Default::default(),
                skipped_systems: Default::default(),
                trash_available,
            },
        ))
    }

    /// Cancels plan `plan_id` while it is being made; a no-op otherwise.
    pub fn dedupe_cancel(&self, plan_id: u64) -> Result<(), IpcError> {
        self.dedupe.cancel(plan_id);
        Ok(())
    }

    /// Plan `plan_id` again with other levels, rules or destination, from
    /// what was read (no ROM is read again). Same id; picks and skips stay.
    pub fn dedupe_regroup(
        &self,
        plan_id: u64,
        req: &DedupeRequest,
    ) -> Result<DedupePlanView, IpcError> {
        self.dedupe.edit(plan_id, |stored| {
            let mut opts = stored.opts.clone();
            Self::regroup_options(&mut opts, req)?;
            stored.plan = regroup(&stored.plan, &opts)?;
            stored.opts = opts;
            stored.reapply_skips(None);
            Ok(())
        })
    }

    /// Makes `member` the copy of `group` that stays, remembered by content
    /// for later runs.
    pub fn dedupe_set_keeper(
        &self,
        plan_id: u64,
        group: u64,
        member: usize,
    ) -> Result<DedupePlanView, IpcError> {
        let cache = self.cache()?;
        self.dedupe.edit(plan_id, |stored| {
            set_keeper(&mut stored.plan, group, member, &cache)?;
            stored.reapply_skips(None);
            Ok(())
        })
    }

    /// Skips group `group` (nothing moves) or takes it back.
    pub fn dedupe_skip_group(
        &self,
        plan_id: u64,
        group: u64,
        skip: bool,
    ) -> Result<DedupePlanView, IpcError> {
        self.dedupe
            .edit(plan_id, |stored| stored.skip_group(group, skip))
    }

    /// Skips every group of `system` or takes them back.
    pub fn dedupe_skip_system(
        &self,
        plan_id: u64,
        system: &str,
        skip: bool,
    ) -> Result<DedupePlanView, IpcError> {
        self.dedupe.edit(plan_id, |stored| {
            stored.skip_system(system, skip);
            Ok(())
        })
    }

    /// Forgets the keepers chosen for the library at `root` (`systems`, or
    /// every system): the rules decide again on the next plan. Returns how
    /// many picks were forgotten.
    pub fn dedupe_reset_choices<'a>(
        &self,
        root: impl Into<Option<&'a Path>>,
        systems: Option<&[String]>,
    ) -> Result<usize, IpcError> {
        if let Some(root) = root.into() {
            existing_folder(root)?;
        }
        let all: Vec<String>;
        let systems = match systems {
            Some(s) => s,
            None => {
                all = SystemDb::builtin()
                    .all()
                    .iter()
                    .map(|s| s.id.clone())
                    .collect();
                &all
            }
        };
        let cleared = self
            .cache()?
            .clear_dedupe_choices(systems)
            .map_err(|e| IpcError::Io(e.to_string()))?;
        log::info!("duplicates: {cleared} remembered picks forgotten");
        Ok(cleared)
    }

    /// Applies plan `plan_id` with its picks and skips on a worker thread:
    /// the extras go to the quarantine (or the Trash), journaled. Refused
    /// while a fill, an organise job or another write runs; progress and
    /// the end arrive through `events`. The kept plans are dropped: the
    /// library changes. `shown` are the groups that act on the screen with
    /// the copy that stays in each: when the plan has others, the user
    /// approved something else, and nothing is done.
    pub fn dedupe_apply(
        &self,
        plan_id: u64,
        shown: &[(u64, usize)],
        events: Arc<dyn DedupeEvents>,
    ) -> Result<DedupeJobView, IpcError> {
        let cfg = self.fill_config();
        let kept = self.dedupe.get(plan_id)?;
        let (plan, decisions) = {
            let stored = lock(&kept);
            if crate::dedupe::keepers(&stored.plan) != shown.iter().copied().collect() {
                return Err(IpcError::DedupePlanChanged);
            }
            (stored.plan.clone(), stored.decisions())
        };
        if !plan.locations.is_empty() {
            return self.dedupe_apply_library(plan_id, &plan, &decisions, events);
        }
        check_organize_data_dir(&cfg, &[&plan.root, &plan.quarantine])?;
        let guard = self.organize_guard()?;
        fs::create_dir_all(&cfg.data_dir).map_err(|e| IpcError::Io(e.to_string()))?;
        self.dedupe.forget_all();
        log::info!(
            "duplicates plan {plan_id}: setting aside {} copies",
            plan.totals.extras
        );
        let start = crate::dedupe::ApplyStart {
            plan_id,
            job: None,
            root: plan.root.display().to_string(),
            quarantine: plan.quarantine.display().to_string(),
            trash: plan.trash,
            data_dir: cfg.data_dir.clone(),
            cache_dir: cfg.cache_dir.clone(),
            backend: Arc::clone(&self.trash),
            roots: Vec::new(),
            parts: Default::default(),
        };
        // It is undone and resumed with this disk only.
        let tag = JournalTag {
            disks: dedupe_disks(&*self.resolver(), &plan, &plan),
            ..JournalTag::default()
        };
        Ok(self.dedupe.spawn_apply(start, guard, events, move |env| {
            let env = coverly_core::dedupe::DedupeApplyEnv {
                tag: tag.clone(),
                ..*env
            };
            apply_dedupe(&plan, &decisions, &env)
        }))
    }

    /// Continues the paused or interrupted duplicates job `job` from the
    /// plan saved with it, into the same journal.
    pub fn dedupe_resume(
        &self,
        job: &str,
        events: Arc<dyn DedupeEvents>,
    ) -> Result<DedupeJobView, IpcError> {
        let cfg = self.fill_config();
        let plan = load_dedupe_plan(&cfg.data_dir, job).map_err(|e| match e {
            coverly_core::organize::apply::ApplyError::NoPlan(_) => IpcError::NoDedupePlan,
            e => e.into(),
        })?;
        let summary = list_jobs(&cfg.data_dir)?
            .into_iter()
            .find(|j| j.job == job)
            .ok_or(IpcError::NoDedupePlan)?;
        if summary.undone || summary.complete {
            return Err(IpcError::BadRequest(format!(
                "job {job} has nothing left to resume"
            )));
        }
        check_organize_data_dir(&cfg, &[&plan.root, &plan.quarantine])?;
        self.check_job_places(&summary)?;
        check_kept_disks(&*self.resolver(), &summary, &plan)?;
        let guard = self.organize_guard()?;
        self.dedupe.forget_all();
        let after = summary
            .location
            .as_ref()
            .and_then(|at| self.dedupe_part_end(at));
        let start = crate::dedupe::ApplyStart {
            plan_id: self.dedupe.next_id(),
            job: Some(job.to_string()),
            root: plan.root.display().to_string(),
            quarantine: plan.quarantine.display().to_string(),
            trash: plan.trash,
            data_dir: cfg.data_dir.clone(),
            cache_dir: cfg.cache_dir.clone(),
            backend: Arc::clone(&self.trash),
            roots: Vec::new(),
            parts: Default::default(),
        };
        let job = job.to_string();
        Ok(self.dedupe.spawn_apply(start, guard, events, move |env| {
            let outcome = resume_dedupe(&job, env);
            if let (Some(after), Ok(report)) = (&after, &outcome) {
                after.finish(&plan, report);
            }
            outcome
        }))
    }

    /// Stops the running duplicates apply between groups (a no-op otherwise).
    pub fn dedupe_cancel_apply(&self) -> Result<(), IpcError> {
        self.dedupe.cancel_apply();
        Ok(())
    }

    /// The current (or last) duplicates apply of this app session.
    pub fn dedupe_job(&self) -> Option<DedupeJobView> {
        self.dedupe.current_apply()
    }

    /// Writes plan `plan_id` (picks and skips applied) to `dest` as JSON.
    pub fn dedupe_export_plan(&self, plan_id: u64, dest: &Path) -> Result<(), IpcError> {
        let kept = self.dedupe.get(plan_id)?;
        let plan = lock(&kept).plan.clone();
        write_export(dest, |w| {
            serde_json::to_writer_pretty(w, &plan).map_err(io::Error::other)
        })
    }

    /// The bytes of group `group`'s cover (`member: None`) or of one copy's
    /// own art in plan `plan_id` (dedupe UI spec D4, D16). Offline only: a
    /// recorded art file, read only when its canonical path stays inside
    /// the plan root's and it is at most [`MAX_ART_BYTES`], else an
    /// already downloaded libretro-thumbnails image of the catalogue name.
    /// Anything else, an unknown id included, is `ArtMissing`.
    pub fn dedupe_art_bytes(
        &self,
        plan_id: u64,
        group: u64,
        member: Option<usize>,
        media: Media,
    ) -> Result<Vec<u8>, IpcError> {
        let missing = || IpcError::ArtMissing(media_name(media));
        let source = match self.dedupe.art_source(plan_id, group, member, media) {
            Err(IpcError::NoDedupePlan) => return Err(missing()),
            other => other?,
        };
        let bytes = match source {
            DedupeArt::Library { root, path } => read_plan_art(&root, &path),
            DedupeArt::Libretro { system, name } => {
                self.libretro_cover(plan_id, group, media, &system, &name)
            }
        };
        bytes.ok_or_else(missing)
    }

    /// The libretro cover of `name` already in the art store, through the
    /// plan's memo; never reaches the network.
    fn libretro_cover(
        &self,
        plan_id: u64,
        group: u64,
        media: Media,
        system: &str,
        name: &str,
    ) -> Option<Vec<u8>> {
        let cache = match self.cache() {
            Ok(c) => c,
            Err(e) => {
                log::debug!("duplicates art: no cache: {e:?}");
                return None;
            }
        };
        let store = ArtStore::new(&self.base.cache_dir, &cache);
        let url = match self.dedupe.libretro_memo(plan_id, group, media, name) {
            Some(url) => url,
            None => {
                let cfg = LibretroConfig {
                    base: self.base.endpoints.libretro.clone(),
                    raw_base: self.base.endpoints.libretro_raw.clone(),
                    ttl_secs: INDEX_TTL_SECS,
                };
                let src = LibretroSource::new(&OfflineHttp, &cache, cfg);
                let db = SystemDb::builtin();
                let url = db
                    .get(system)
                    .and_then(|s| libretro_cached_url(&src, &store, s, media, name));
                self.dedupe
                    .remember_libretro(plan_id, group, media, name, url.clone());
                url
            }
        };
        url.and_then(|u| store.get(&u))
    }

    /// `path` when the file manager may show it: inside the open library,
    /// a kept duplicates plan's library or quarantine, or the last
    /// duplicates job's, a kept Organise plan's pile or target, or the
    /// current Organise apply's target; the nearest existing folder when
    /// it is gone. Matched by path component, never by text prefix.
    pub fn revealable(&self, path: &Path) -> Result<PathBuf, IpcError> {
        let shown = path.display().to_string();
        if !path.is_absolute()
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(IpcError::OutsideLibrary(shown));
        }
        let mut folders = self.dedupe.known_folders();
        folders.extend(self.organize.known_folders());
        if let Some(lib) = lock(&self.session).as_ref() {
            for s in lib.slots.iter().filter_map(|s| s.part.session()) {
                folders.push(s.root.clone());
                folders.push(s.root_canon.clone());
            }
        }
        if !folders
            .iter()
            .filter(|f| !f.as_os_str().is_empty())
            .any(|f| path.starts_with(f))
        {
            return Err(IpcError::OutsideLibrary(shown));
        }
        path.ancestors()
            .find(|p| p.exists())
            .map(Path::to_path_buf)
            .ok_or(IpcError::NotFound(shown))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A child slot records only the services a pick can come from (D11).
    #[test]
    fn child_art_origin_is_screenscraper_or_steamgriddb() {
        assert_eq!(
            child_origin("screenscraper"),
            Some(ChildOrigin::Screenscraper)
        );
        assert_eq!(child_origin("steamgriddb"), Some(ChildOrigin::Steamgriddb));
        assert_eq!(child_origin("libretro"), None);
        assert_eq!(child_origin("embedded"), None);
    }

    /// Mods spec D16, Q2: the webview picks an emulator per system but can
    /// never name a folder for Coverly to write into; an `emulator_data`
    /// sent anyway is ignored.
    #[test]
    fn a_request_carries_its_emulators_and_never_an_emulator_data_folder() {
        use coverly_core::organize::{EmulatorChoice, EmulatorId};

        let req: OrganizeRequest = serde_json::from_value(serde_json::json!({
            "source": "/pile",
            "emulators": { "ps4": "shadps4", "switch": "none" },
            "emulator_data": { "shadps4": "/Users/me/shadPS4" }
        }))
        .unwrap();
        let (_, opts) = AppState::organize_options(&Settings::default(), &req).unwrap();
        assert_eq!(
            opts.emulators,
            BTreeMap::from([
                (
                    "ps4".to_string(),
                    EmulatorChoice::Emulator(EmulatorId::Shadps4)
                ),
                ("switch".to_string(), EmulatorChoice::None),
            ])
        );
        assert!(opts.emulator_data.is_empty());

        let bare: OrganizeRequest =
            serde_json::from_value(serde_json::json!({ "source": "/pile" })).unwrap();
        let (_, opts) = AppState::organize_options(&Settings::default(), &bare).unwrap();
        assert!(opts.emulators.is_empty());
        assert!(opts.emulator_data.is_empty());
    }

    #[test]
    fn a_pulled_volume_is_its_own_error() {
        let e = item_error(ItemErrorKind::VolumeGone, "/sd gone");
        assert_eq!(e, IpcError::VolumeGone("/sd gone".into()));
        assert_eq!(
            serde_json::to_value(e).unwrap(),
            serde_json::json!({ "code": "volume-gone", "detail": "/sd gone" })
        );
        assert_eq!(item_error(ItemErrorKind::Io, "x"), IpcError::Io("x".into()));
    }

    use coverly_core::dedupe::{
        ArtSeen, DedupePlan, DupGroup, GroupAction, KeepReason, Member, MemberFacts, Relation,
        UnitKind, UnitRef,
    };
    use tempfile::TempDir;

    const TETRIS: &str = "Tetris (World) (Rev 1)";
    const TETRIS_URL: &str = "https://thumbnails.libretro.com/Nintendo%20-%20Game%20Boy/Named_Boxarts/Tetris%20(World)%20(Rev%201).png";

    /// An app state over temp config and cache folders.
    fn art_state(dirs: &TempDir) -> AppState {
        let base = FillConfig::new(dirs.path().join("cache"), dirs.path().join("data"));
        AppState::new(dirs.path().join("config"), base)
    }

    fn art_member(id: usize, primary: PathBuf, art: Option<PathBuf>) -> Member {
        Member {
            id,
            unit: UnitRef {
                files: vec![primary.clone()],
                primary,
                kind: UnitKind::Single,
                mtime_ns: 0,
                in_library: true,
                mtimes_ns: Vec::new(),
                holds_children: false,
            },
            relation: Relation::Exact,
            size: 32,
            travels: Vec::new(),
            sums: Vec::new(),
            stays: Vec::new(),
            saves_seen: Vec::new(),
            dest: None,
            catalogue_name: None,
            serials: Vec::new(),
            confidence: 1.0,
            gamelist: None,
            art_leaves: Default::default(),
            facts: MemberFacts {
                art: art
                    .into_iter()
                    .map(|path| ArtSeen {
                        media: Media::Cover,
                        path,
                        size: 4,
                    })
                    .collect(),
                ..MemberFacts::default()
            },
        }
    }

    /// Keeps a plan of group 7 (keeper 0 without art, member 1 with
    /// `art`) over `root`, and returns its id.
    fn keep_art_plan(st: &AppState, root: &Path, art: Option<PathBuf>) -> u64 {
        let gb = root.join("ROMS").join("GB");
        let mut keeper = art_member(0, gb.join("Tetris.gb"), None);
        keeper.catalogue_name = Some(TETRIS.into());
        let plan = DedupePlan {
            root: root.to_path_buf(),
            quarantine: root.join("_Duplicados"),
            groups: vec![DupGroup {
                id: 7,
                system: "gb".into(),
                title: "Tetris".into(),
                keeper: 0,
                reason: KeepReason::InLibrary,
                runner_up: None,
                members: vec![keeper, art_member(1, gb.join("Tetris (1).gb"), art)],
                action: GroupAction::Act,
                tie: false,
                choice_dropped: false,
                basis: None,
            }],
            ..DedupePlan::default()
        };
        let id = st.dedupe.next_id();
        st.dedupe.store(
            id,
            StoredDedupe {
                root: root.to_path_buf(),
                opts: DedupeOptions::default(),
                plan,
                skipped_groups: Default::default(),
                skipped_systems: Default::default(),
                trash_available: false,
            },
        );
        id
    }

    fn library_with_art(bytes: &[u8]) -> (TempDir, PathBuf) {
        let lib = tempfile::tempdir().unwrap();
        let imgs = lib.path().join("ROMS").join("GB").join("Imgs");
        fs::create_dir_all(&imgs).unwrap();
        let art = imgs.join("a.png");
        fs::write(&art, bytes).unwrap();
        (lib, art)
    }

    fn is_art_missing(r: Result<Vec<u8>, IpcError>) -> bool {
        matches!(r, Err(IpcError::ArtMissing(_)))
    }

    #[test]
    fn dedupe_art_returns_member_art_bytes() {
        let dirs = tempfile::tempdir().unwrap();
        let st = art_state(&dirs);
        let (lib, art) = library_with_art(b"PNG1");
        let id = keep_art_plan(&st, lib.path(), Some(art));
        assert_eq!(
            st.dedupe_art_bytes(id, 7, Some(1), Media::Cover).unwrap(),
            b"PNG1"
        );
        assert_eq!(
            st.dedupe_art_bytes(id, 7, None, Media::Cover).unwrap(),
            b"PNG1",
            "the group cover falls back to the first member with art"
        );
    }

    #[test]
    fn dedupe_art_missing_cases_are_art_missing() {
        let dirs = tempfile::tempdir().unwrap();
        let st = art_state(&dirs);
        let (lib, art) = library_with_art(b"PNG1");
        let id = keep_art_plan(&st, lib.path(), Some(art.clone()));
        assert!(
            is_art_missing(st.dedupe_art_bytes(id + 9, 7, None, Media::Cover)),
            "unknown plan"
        );
        assert!(
            is_art_missing(st.dedupe_art_bytes(id, 8, None, Media::Cover)),
            "unknown group"
        );
        assert!(
            is_art_missing(st.dedupe_art_bytes(id, 7, Some(5), Media::Cover)),
            "unknown member"
        );
        assert!(
            is_art_missing(st.dedupe_art_bytes(id, 7, Some(0), Media::Cover)),
            "no art"
        );
        assert!(
            is_art_missing(st.dedupe_art_bytes(id, 7, Some(1), Media::Title)),
            "other media"
        );

        File::create(&art)
            .unwrap()
            .set_len(MAX_ART_BYTES + 1)
            .unwrap();
        assert!(
            is_art_missing(st.dedupe_art_bytes(id, 7, Some(1), Media::Cover)),
            "too large"
        );

        fs::remove_file(&art).unwrap();
        assert!(
            is_art_missing(st.dedupe_art_bytes(id, 7, Some(1), Media::Cover)),
            "deleted"
        );
    }

    #[test]
    fn dedupe_art_refuses_art_recorded_outside_the_root() {
        let dirs = tempfile::tempdir().unwrap();
        let st = art_state(&dirs);
        let (lib, _) = library_with_art(b"PNG1");
        let (other, outside) = library_with_art(b"SECRET");
        let id = keep_art_plan(&st, lib.path(), Some(outside));
        assert!(is_art_missing(st.dedupe_art_bytes(
            id,
            7,
            Some(1),
            Media::Cover
        )));
        drop(other);
    }

    #[test]
    fn dedupe_art_libretro_fallback_reads_the_store() {
        let dirs = tempfile::tempdir().unwrap();
        let st = art_state(&dirs);
        {
            let cache = st.cache().unwrap();
            cache
                .put_json(
                    "libretro-root-2",
                    "root",
                    &vec!["Nintendo - Game Boy".to_string()],
                    None,
                )
                .unwrap();
            cache
                .put_json(
                    "libretro-index-2",
                    "Nintendo - Game Boy/Named_Boxarts",
                    &vec![format!("{TETRIS}.png")],
                    None,
                )
                .unwrap();
            coverly_core::jobs::ArtStore::new(&dirs.path().join("cache"), &cache)
                .put(TETRIS_URL, b"PNGL")
                .unwrap();
        }
        let lib = tempfile::tempdir().unwrap();
        let id = keep_art_plan(&st, lib.path(), None);
        assert_eq!(st.dedupe.libretro_memo(id, 7, Media::Cover, TETRIS), None);
        assert_eq!(
            st.dedupe_art_bytes(id, 7, None, Media::Cover).unwrap(),
            b"PNGL"
        );
        assert_eq!(
            st.dedupe.libretro_memo(id, 7, Media::Cover, TETRIS),
            Some(Some(TETRIS_URL.to_string()))
        );
        assert_eq!(
            st.dedupe_art_bytes(id, 7, None, Media::Cover).unwrap(),
            b"PNGL",
            "the memo serves the second call"
        );
        // A copy's own art never falls back to libretro.
        assert!(is_art_missing(st.dedupe_art_bytes(
            id,
            7,
            Some(0),
            Media::Cover
        )));
        // Nothing downloaded for that media: remembered as none.
        assert!(is_art_missing(st.dedupe_art_bytes(
            id,
            7,
            None,
            Media::Title
        )));
        assert_eq!(
            st.dedupe.libretro_memo(id, 7, Media::Title, TETRIS),
            Some(None)
        );
        st.dedupe.forget_all();
        assert_eq!(st.dedupe.libretro_memo(id, 7, Media::Cover, TETRIS), None);
    }

    #[test]
    fn dedupe_art_libretro_follows_a_new_keeper_name() {
        const JAPAN: &str = "Tetris (Japan)";
        const JAPAN_URL: &str = "https://thumbnails.libretro.com/Nintendo%20-%20Game%20Boy/Named_Boxarts/Tetris%20(Japan).png";
        let dirs = tempfile::tempdir().unwrap();
        let st = art_state(&dirs);
        {
            let cache = st.cache().unwrap();
            cache
                .put_json(
                    "libretro-root-2",
                    "root",
                    &vec!["Nintendo - Game Boy".to_string()],
                    None,
                )
                .unwrap();
            cache
                .put_json(
                    "libretro-index-2",
                    "Nintendo - Game Boy/Named_Boxarts",
                    &vec![format!("{TETRIS}.png"), format!("{JAPAN}.png")],
                    None,
                )
                .unwrap();
            let store = coverly_core::jobs::ArtStore::new(&dirs.path().join("cache"), &cache);
            store.put(TETRIS_URL, b"WORLD").unwrap();
            store.put(JAPAN_URL, b"JAPAN").unwrap();
        }
        let lib = tempfile::tempdir().unwrap();
        let id = keep_art_plan(&st, lib.path(), None);
        st.dedupe
            .edit(id, |s| {
                s.plan.groups[0].members[1].catalogue_name = Some(JAPAN.into());
                Ok(())
            })
            .unwrap();
        assert_eq!(
            st.dedupe_art_bytes(id, 7, None, Media::Cover).unwrap(),
            b"WORLD"
        );
        // Another keeper (a pick or other rules), same plan id and group.
        st.dedupe
            .edit(id, |s| {
                s.plan.groups[0].keeper = 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(
            st.dedupe_art_bytes(id, 7, None, Media::Cover).unwrap(),
            b"JAPAN",
            "the cover follows the new keeper's catalogue name"
        );
    }

    /// Keeps an Organise plan of the pile `source` into `target` and
    /// returns its id.
    fn keep_organize_plan(st: &AppState, source: &Path, target: &Path) -> u64 {
        use coverly_core::organize::{Counts as OrganizeCounts, NameMode, Survey, TransferMode};
        let plan = OrganizePlan {
            import: None,
            source_root: source.to_path_buf(),
            target_root: target.to_path_buf(),
            roms_dir: target.join("ROMS"),
            layout: "anbernic-stock".into(),
            mode: TransferMode::Move,
            names: NameMode::Keep,
            items: Vec::new(),
            counts: OrganizeCounts::default(),
            sorted_folders: Vec::new(),
            deep_folders: Vec::new(),
            other_files: Vec::new(),
            warnings: Vec::new(),
            broad_root: false,
            fat32: false,
            move_allowed: true,
            target_detected: None,
            created_at: String::new(),
            duplicates: Vec::new(),
            set_aside_trash: false,
            updates: 0,
            integration_notices: Vec::new(),
            on_taken: Default::default(),
            target_anchor: None,
            translated: Vec::new(),
            emulator_roots: Vec::new(),
            save_places: Vec::new(),
            save_systems: Vec::new(),
        };
        let id = st.organize.next_id();
        st.organize.store(
            id,
            StoredPlan {
                request: OrganizeRequest::default(),
                source: source.to_path_buf(),
                opts: OrganizeOptions::default(),
                layout: builtin_profiles().remove(0),
                online: false,
                drop_rest: None,
                disks: None,
                survey: Arc::new(Survey {
                    source_root: source.to_path_buf(),
                    target_root: target.to_path_buf(),
                    broad_root: false,
                    entries: Vec::new(),
                    walked: Default::default(),
                }),
                plan,
            },
        );
        id
    }

    fn is_outside(r: Result<PathBuf, IpcError>) -> bool {
        matches!(r, Err(IpcError::OutsideLibrary(_)))
    }

    #[test]
    fn revealable_accepts_an_organise_pile_path_while_kept() {
        let dirs = tempfile::tempdir().unwrap();
        let st = art_state(&dirs);
        let tmp = tempfile::tempdir().unwrap();
        let pile = tmp.path().join("Downloads");
        let target = tmp.path().join("SD");
        fs::create_dir_all(&pile).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(pile.join("a.gb"), b"GB").unwrap();
        assert!(is_outside(st.revealable(&pile.join("a.gb"))), "no plan yet");

        keep_organize_plan(&st, &pile, &target);
        assert_eq!(
            st.revealable(&pile.join("a.gb")).unwrap(),
            pile.join("a.gb")
        );
        assert_eq!(
            st.revealable(&target.join("ROMS").join("GB").join("a.gb"))
                .unwrap(),
            target,
            "a target file not there yet shows its nearest folder"
        );

        st.organize.forget_all();
        assert!(is_outside(st.revealable(&pile.join("a.gb"))), "forgotten");

        keep_organize_plan(&st, &pile, &target);
        for _ in 0..crate::organize::KEPT_PLANS {
            let other = tmp.path().join("Other");
            fs::create_dir_all(&other).unwrap();
            keep_organize_plan(&st, &other, &other);
        }
        assert!(is_outside(st.revealable(&pile.join("a.gb"))), "evicted");
    }

    #[test]
    fn revealable_refuses_a_sibling_prefix() {
        let dirs = tempfile::tempdir().unwrap();
        let st = art_state(&dirs);
        let tmp = tempfile::tempdir().unwrap();
        let sd = tmp.path().join("SD");
        let sd2 = tmp.path().join("SD2");
        fs::create_dir_all(&sd).unwrap();
        fs::create_dir_all(&sd2).unwrap();
        fs::write(sd2.join("x.gb"), b"GB").unwrap();
        keep_organize_plan(&st, &sd, &sd);
        keep_art_plan(&st, &sd, None);
        assert!(st.revealable(&sd).is_ok());
        assert!(is_outside(st.revealable(&sd2.join("x.gb"))));
        assert!(is_outside(st.revealable(&sd2)));
    }

    #[test]
    fn revealable_refuses_parent_components_and_relative_paths() {
        let dirs = tempfile::tempdir().unwrap();
        let st = art_state(&dirs);
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("SD");
        fs::create_dir_all(root.join("ROMS")).unwrap();
        keep_organize_plan(&st, &root, &root);
        keep_art_plan(&st, &root, None);
        let escape = root.join("ROMS").join("..").join("..").join("etc");
        assert!(is_outside(st.revealable(&escape)));
        let relative = PathBuf::from_iter(["ROMS", "x.gb"]);
        assert!(is_outside(st.revealable(&relative)));
    }

    #[cfg(windows)]
    mod windows_tests {
        use super::*;

        #[test]
        fn revealable_matches_by_component() {
            let dirs = tempfile::tempdir().unwrap();
            let st = art_state(&dirs);
            let tmp = tempfile::tempdir().unwrap();
            let root = PathBuf::from_iter([tmp.path(), Path::new("Roms"), Path::new("SD")]);
            let gb = root.join("GB");
            fs::create_dir_all(&gb).unwrap();
            fs::write(gb.join("x.gb"), b"GB").unwrap();
            keep_organize_plan(&st, &root, &root);
            assert_eq!(st.revealable(&gb.join("x.gb")).unwrap(), gb.join("x.gb"));
            let sibling = PathBuf::from_iter([tmp.path(), Path::new("Roms"), Path::new("SD2")]);
            fs::create_dir_all(&sibling).unwrap();
            assert!(is_outside(st.revealable(&sibling)));
        }
    }

    #[cfg(unix)]
    mod unix_tests {
        use super::*;

        #[test]
        fn dedupe_art_refuses_a_symlink_out_of_the_root() {
            let dirs = tempfile::tempdir().unwrap();
            let st = art_state(&dirs);
            let (lib, art) = library_with_art(b"PNG1");
            let other = tempfile::tempdir().unwrap();
            let secret = other.path().join("secret.png");
            fs::write(&secret, b"SECRET").unwrap();
            fs::remove_file(&art).unwrap();
            std::os::unix::fs::symlink(&secret, &art).unwrap();
            let id = keep_art_plan(&st, lib.path(), Some(art));
            assert!(is_art_missing(st.dedupe_art_bytes(
                id,
                7,
                Some(1),
                Media::Cover
            )));
            assert!(is_art_missing(st.dedupe_art_bytes(
                id,
                7,
                None,
                Media::Cover
            )));
        }
    }
}
