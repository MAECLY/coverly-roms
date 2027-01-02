//! IPC commands exposed to the webview. Each is a thin wrapper over
//! `state`/`jobs`/`library`; blocking work runs on the blocking thread pool;
//! fill jobs report through Tauri events.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use coverly_core::catalog::CatalogStatus;
use coverly_core::credentials::CredentialStatus;
use coverly_core::credits::CreditLink;
use coverly_core::organize::LargeConfirm;
use coverly_core::profiles::custom::{PreviewExample, ProfileFile};
use coverly_core::profiles::Media;
use coverly_core::sources::KeyCheck;
use coverly_core::systems::SystemDb;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::dedupe::view::{
    DedupeJobView, DedupePlanView, DedupeProgressEvent, DedupeRequest, DEDUPE_CHANGED_EVENT,
    DEDUPE_PROGRESS_EVENT,
};
use crate::dedupe::DedupeEvents;
use crate::device_bring::{self, BothAnswers, BothView, BringGames, BringView};
use crate::device_choice::{ChoiceOf, GameOnDevice};
use crate::device_copy::{self, CopyAnswer, CopyPlan, DeviceCopyView, JobGoes, JobRequest};
use crate::device_follow::{follow_collections, look_again};
use crate::device_kept::KeptCard;
use crate::device_out::{self, ChangeView, OutGames, RemovalView};
use crate::devices::{
    self, AddDevice, Answer, CardFileAction, DecideGames, DeviceChange, DeviceEvents,
    DeviceReadEvent, DevicesView, PickGames, PlaceView, ProbeView,
};
use crate::devices_overview::{OnDevicesView, OverviewView};
use crate::error::IpcError;
use crate::jobs::view::{
    CandidateView, DecisionIn, EntriesUpdatedEvent, ExportFormat, FillRequest, ItemFilter,
    JobHistoryView, JobItemView, JobProgressEvent, JobView, SourceAnswerView, UndoView,
};
use crate::jobs::JobEvents;
use crate::library::art::entry_path;
use crate::library::images::{LibraryImage, RemovedImage};
use crate::library::misplaced::{ArtPlacesView, MovedCoversView};
use crate::library::refresh::EntryArtUpdate;
use crate::library::view::{LibrarySettingsView, LibraryView, RecentView};
use crate::library_db::{BackupView, LibraryHomeView};
use crate::organize::view::{
    FolderProbeView, OrganizeJobView, OrganizePlanView, OrganizeProgressEvent, OrganizeRequest,
    OrganizeUndoView, ORGANIZE_CHANGED_EVENT, ORGANIZE_PROGRESS_EVENT,
};
use crate::organize::OrganizeEvents;
use crate::prefs::{credit_url, link_url, LinkId, SettingsUpdateView, SettingsView};
use crate::profiles::{ProfileInfoView, ProfilePreviewView, ProfileSaveView};
use crate::sources::SourceInfoView;
use crate::state::{AppState, CandidateOpts, SgdbGamePick, SgdbGameView};
use crate::storage::{MovePreviewView, StorageScreenView};
use crate::update::{
    job_blocks_update, CheckTrigger, UpdateCheckView, UpdateInstallView, UpdateManager,
    UpdateProgressEvent,
};
use crate::AppHost;
use coverly_core::devices::answers::Answers;
use coverly_core::devices::choice::{ChoicePart, Picked, Take};
use coverly_core::devices::draft::{Choice, Draft, DraftSpace};
use coverly_core::devices::keep::Emptied;
use coverly_core::devices::overview::OverviewQuery;
use coverly_core::devices::space::Space;
use coverly_core::devices::store::SystemPatch;
use coverly_core::devices::template::Offers;
use coverly_core::devices::view::{Decided, DeviceRows, RowsQuery};
use coverly_core::library::reclaim::ReclaimItem;
use coverly_core::library::storage::Problems;

/// Product name shown in the UI and reported over IPC.
pub const APP_NAME: &str = "Coverly ROMs";
/// Event carrying `ScanProgressEvent` while a library opens.
pub const SCAN_PROGRESS_EVENT: &str = "library-scan-progress";
/// Event carrying `JobProgressEvent` (throttled).
pub const JOB_PROGRESS_EVENT: &str = "fill-job-progress";
/// A move of pictures: `{done, total}`.
pub const COVERS_PROGRESS_EVENT: &str = "covers-progress";
/// Event carrying the `JobView` after every state change.
pub const JOB_CHANGED_EVENT: &str = "fill-job-changed";
/// Event carrying `EntriesUpdatedEvent` after art was written.
pub const ENTRIES_UPDATED_EVENT: &str = "library-entries-updated";
/// An OS drop recorded under a token (part D D11): names, sizes and the
/// position, never a path.
pub const EXTRAS_DROP_EVENT: &str = "extras://drop";
/// Where a background Extras add is (part D D13).
pub const EXTRAS_PROGRESS_EVENT: &str = "extras://progress";
/// A background Extras add ended.
pub const EXTRAS_ADDED_EVENT: &str = "extras://added";
/// Event carrying the saved `Settings` after an update or a reset.
pub const SETTINGS_CHANGED_EVENT: &str = "settings-changed";
/// Event carrying `UpdateProgressEvent` while an update downloads (throttled).
pub const UPDATE_PROGRESS_EVENT: &str = "update-progress";
/// Event carrying a `downloading` `CatalogStatus` while the Switch
/// catalogue downloads (throttled).
pub const CATALOG_PROGRESS_EVENT: &str = "catalog-progress";

/// Name and versions of the app and of the core library it is built on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub core_version: String,
    /// `std::env::consts::OS` (`macos`, `windows`, `linux`, …): picks the
    /// per-OS keychain copy; other values get the generic one.
    pub platform: &'static str,
}

/// Whether the app's window is full screen (the image viewer).
#[tauri::command]
pub fn window_fullscreen(window: tauri::WebviewWindow) -> Result<bool, IpcError> {
    window
        .is_fullscreen()
        .map_err(|e| IpcError::Io(e.to_string()))
}

/// Makes the app's window full screen, or gives it back. A command of ours,
/// so the webview needs no permission over windows.
#[tauri::command]
pub fn set_window_fullscreen(window: tauri::WebviewWindow, on: bool) -> Result<(), IpcError> {
    window
        .set_fullscreen(on)
        .map_err(|e| IpcError::Io(e.to_string()))
}

/// Who we are and which versions are running.
#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: APP_NAME.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        core_version: coverly_core::VERSION.to_owned(),
        platform: std::env::consts::OS,
    }
}

/// One system Coverly knows, for the organise screen's system pickers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SystemInfo {
    pub id: String,
    pub name: String,
    /// `console`, `handheld`, `computer`, `arcade` or `engine`: the
    /// picker group (spec §9.1).
    pub family: String,
    /// No public emulator runs it (systems batch 3 D22): the UI shows
    /// «Sin emulador» and names no emulator.
    pub no_emulator: bool,
    /// Runs only on PC hardware (Type X): the shelf says it does not run
    /// on ARM handhelds; no loader is named.
    pub pc_only: bool,
}

/// The built-in systems, by display name (case-insensitive).
#[tauri::command]
pub fn list_systems() -> Vec<SystemInfo> {
    let mut systems: Vec<SystemInfo> = SystemDb::builtin()
        .all()
        .iter()
        .map(|s| SystemInfo {
            id: s.id.clone(),
            name: s.name.clone(),
            family: s.family.as_str().into(),
            no_emulator: s.no_emulator,
            pc_only: s.pc_only,
        })
        .collect();
    systems.sort_by_cached_key(|s| (s.name.to_lowercase(), s.id.clone()));
    systems
}

pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, IpcError> + Send + 'static,
) -> Result<T, IpcError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| IpcError::Io(e.to_string()))?
}

/// Opens a library folder, emitting `library-scan-progress` events.
#[tauri::command]
pub async fn open_library(
    app: AppHandle,
    path: String,
    profile_id: Option<String>,
) -> Result<LibraryView, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        state.open(
            Path::new(&path),
            profile_id.as_deref(),
            &SystemDb::builtin(),
            &mut |event| {
                let _ = app.emit(SCAN_PROGRESS_EVENT, event);
            },
        )
    })
    .await
}

#[tauri::command]
pub async fn recent_libraries(app: AppHandle) -> Result<Vec<RecentView>, IpcError> {
    blocking(move || Ok(app.state::<AppState>().recent())).await
}

/// Inicio's library: its roots and their state, the shelf and the last
/// imports (library spec §7.2). Never creates the database.
#[tauri::command]
pub async fn library_home(app: AppHandle) -> Result<LibraryHomeView, IpcError> {
    blocking(move || app.state::<AppState>().library_home()).await
}

/// Creates the library (one per computer); the first root is the main one.
#[tauri::command]
pub async fn create_library(
    app: AppHandle,
    name: String,
    layout: String,
    roots: Vec<String>,
) -> Result<LibraryHomeView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .create_library(&name, &layout, &roots)
    })
    .await
}

#[tauri::command]
pub async fn add_library_root(app: AppHandle, path: String) -> Result<LibraryHomeView, IpcError> {
    blocking(move || app.state::<AppState>().add_library_root(&path)).await
}

#[tauri::command]
pub async fn remove_library_root(
    app: AppHandle,
    root_id: String,
) -> Result<LibraryHomeView, IpcError> {
    blocking(move || app.state::<AppState>().remove_library_root(&root_id)).await
}

/// Points a root that was not found at `path` when it holds the root's
/// games (D6).
#[tauri::command]
pub async fn locate_library_root(
    app: AppHandle,
    root_id: String,
    path: String,
) -> Result<LibraryHomeView, IpcError> {
    blocking(move || app.state::<AppState>().locate_library_root(&root_id, &path)).await
}

/// Picks which of two volumes with the same identity holds the root.
#[tauri::command]
pub async fn pick_library_root(
    app: AppHandle,
    root_id: String,
    path: String,
) -> Result<LibraryHomeView, IpcError> {
    blocking(move || app.state::<AppState>().pick_library_root(&root_id, &path)).await
}

/// Opens a library root: scanned when connected (emitting
/// `library-scan-progress`), from its snapshot otherwise.
#[tauri::command]
pub async fn open_library_root(app: AppHandle, root_id: String) -> Result<LibraryView, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        state.open_library_root(&root_id, &mut |event| {
            let _ = app.emit(SCAN_PROGRESS_EVENT, event);
        })
    })
    .await
}

/// Opens the whole library as one view (library A.2 D27): online
/// locations scanned (emitting `library-scan-progress`), the others
/// from their snapshot.
#[tauri::command]
pub async fn open_my_library(app: AppHandle) -> Result<LibraryView, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        state.open_my_library(&mut |event| {
            let _ = app.emit(SCAN_PROGRESS_EVENT, event);
        })
    })
    .await
}

/// Reads one location again after its drive came back (library A.2
/// D29): a new generation that keeps every other location's part.
#[tauri::command]
pub async fn refresh_location(
    app: AppHandle,
    generation: u64,
    location_id: String,
) -> Result<LibraryView, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        state.refresh_location(generation, &location_id, &mut |event| {
            let _ = app.emit(SCAN_PROGRESS_EVENT, event);
        })
    })
    .await
}

/// Reads a folder for the onboarding, before anything is created.
#[tauri::command]
pub async fn probe_library_folder(
    app: AppHandle,
    path: String,
) -> Result<crate::library_db::ProbeView, IpcError> {
    blocking(move || app.state::<AppState>().probe_library_folder(&path)).await
}

/// Creates the system folders and the library on a new location.
#[tauri::command]
pub async fn create_library_structure(
    app: AppHandle,
    name: String,
    layout: String,
    location: String,
    systems: Vec<String>,
) -> Result<crate::library_db::StructureHomeView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .create_library_structure(&name, &layout, &location, &systems)
    })
    .await
}

#[tauri::command]
pub async fn add_library_location(
    app: AppHandle,
    path: String,
) -> Result<LibraryHomeView, IpcError> {
    blocking(move || app.state::<AppState>().add_library_location(&path)).await
}

#[tauri::command]
pub async fn remove_library_location(
    app: AppHandle,
    id: String,
    forget_games: bool,
) -> Result<LibraryHomeView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .remove_library_location(&id, forget_games)
    })
    .await
}

/// The devices and their reads, as Tauri events.
pub(crate) struct TauriDeviceEvents(pub(crate) AppHandle);

impl DeviceEvents for TauriDeviceEvents {
    fn devices(&self, view: DevicesView) {
        let _ = self.0.emit(devices::DEVICES_EVENT, view);
    }

    fn read(&self, event: DeviceReadEvent) {
        let _ = self.0.emit(devices::DEVICE_READ_EVENT, event);
    }

    fn copy(&self, view: DeviceCopyView) {
        let _ = self.0.emit(devices::DEVICE_COPY_EVENT, view);
    }
}

/// What a read needs: the app's state and where to tell.
fn device_host(app: &AppHandle) -> (AppHost, Arc<dyn DeviceEvents>) {
    let events = Arc::new(TauriDeviceEvents(app.clone()));
    (AppHost(app.clone()), events)
}

/// «Dispositivos»: the user's consoles and cards, and the connected ones
/// that could be added.
#[tauri::command]
pub async fn list_devices(app: AppHandle) -> Result<DevicesView, IpcError> {
    blocking(move || app.state::<AppState>().list_devices()).await
}

/// What a folder has that may be added; asked again with what the user
/// chose.
#[tauri::command]
pub async fn probe_device(
    app: AppHandle,
    path: String,
    profile_id: Option<String>,
    places: Vec<PlaceView>,
    systems: Vec<SystemPatch>,
) -> Result<ProbeView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .probe_device(&path, profile_id, places, systems)
    })
    .await
}

#[tauri::command]
pub async fn add_device(app: AppHandle, request: AddDevice) -> Result<DevicesView, IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        devices::add_device(&host, &request, &events)
    })
    .await
}

#[tauri::command]
pub async fn update_device(
    app: AppHandle,
    id: String,
    patch: DeviceChange,
) -> Result<DevicesView, IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        devices::update_device(&host, &id, patch, &events)
    })
    .await
}

/// Forgets a device in Coverly. With `card_file`, Coverly's own file is
/// deleted from its card first; nothing else on it is touched.
#[tauri::command]
pub async fn forget_device(
    app: AppHandle,
    id: String,
    card_file: bool,
) -> Result<DevicesView, IpcError> {
    blocking(move || app.state::<AppState>().forget_device(&id, card_file)).await
}

/// Coverly's own file on the card: written after a read, deleted, or not
/// used.
#[tauri::command]
pub async fn device_card_file(
    app: AppHandle,
    id: String,
    action: CardFileAction,
) -> Result<DevicesView, IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        devices::device_card_file(&host, &id, action, &events)
    })
    .await
}

/// Which card it is, said by the user.
#[tauri::command]
pub async fn answer_device(
    app: AppHandle,
    id: String,
    answer: Answer,
) -> Result<DevicesView, IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        devices::answer_device(&host, &id, answer, &events)
    })
    .await
}

/// Reads a device in the background, telling `device-read`.
#[tauri::command]
pub async fn read_device(app: AppHandle, id: String, all: bool) -> Result<(), IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        devices::read_device(&host, &id, all, &events)
    })
    .await
}

#[tauri::command]
pub async fn stop_device_read(app: AppHandle, id: String) -> Result<(), IpcError> {
    blocking(move || {
        app.state::<AppState>().stop_device_read(&id);
        Ok(())
    })
    .await
}

/// A page of the table of a device, as it was last read. `fresh`: what it
/// follows is worked out again.
#[tauri::command]
pub async fn device_comparison(
    app: AppHandle,
    id: String,
    query: RowsQuery,
    fresh: bool,
) -> Result<DeviceRows, IpcError> {
    blocking(move || {
        if fresh {
            let (host, events) = device_host(&app);
            look_again(&host, &id, &events)?;
        }
        app.state::<AppState>().device_comparison(&id, query)
    })
    .await
}

/// «Comprobar del todo»: one game, read whole in the background.
#[tauri::command]
pub async fn check_device_game(app: AppHandle, id: String, game: String) -> Result<(), IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        devices::check_device_game(&host, &id, &game, &events)
    })
    .await
}

/// The user says which game of the library one of a device is, or none.
#[tauri::command]
pub async fn pair_device_game(
    app: AppHandle,
    game: String,
    library_game: Option<String>,
) -> Result<(), IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .pair_device_game(&game, library_game.as_deref())
    })
    .await
}

/// Chooses games for a device, or stops taking them. Nothing is copied.
#[tauri::command]
pub async fn pick_device_games(
    app: AppHandle,
    id: String,
    request: PickGames,
) -> Result<Picked, IpcError> {
    blocking(move || app.state::<AppState>().pick_device_games(&id, request)).await
}

/// Keeps what a device has of the games to decide, or has both. Nothing is
/// copied.
#[tauri::command]
pub async fn decide_device_games(
    app: AppHandle,
    id: String,
    request: DecideGames,
) -> Result<Decided, IpcError> {
    blocking(move || app.state::<AppState>().decide_device_games(&id, request)).await
}

/// The games of the panel «Llevar», with what may go with each one.
#[tauri::command]
pub async fn device_choice(app: AppHandle, id: String, of: ChoiceOf) -> Result<Choice, IpcError> {
    blocking(move || app.state::<AppState>().device_choice(&id, of)).await
}

/// The space that everything would take with the draft of the panel.
#[tauri::command]
pub async fn device_draft_space(
    app: AppHandle,
    id: String,
    draft: Draft,
) -> Result<DraftSpace, IpcError> {
    blocking(move || app.state::<AppState>().device_draft_space(&id, &draft)).await
}

/// Stores what the panel says, all or nothing. Nothing is copied.
#[tauri::command]
pub async fn take_device_draft(
    app: AppHandle,
    id: String,
    draft: Draft,
) -> Result<Picked, IpcError> {
    blocking(move || app.state::<AppState>().take_device_draft(&id, &draft)).await
}

/// «Qué se lleva»: what a device says, and who says another thing.
#[tauri::command]
pub async fn device_answers(app: AppHandle, id: String) -> Result<Answers, IpcError> {
    blocking(move || app.state::<AppState>().device_answers(&id)).await
}

/// Answers one part of a device, or of a game on it; none, as inherited.
#[tauri::command]
pub async fn set_device_rule(
    app: AppHandle,
    id: String,
    game: Option<String>,
    part: ChoicePart,
    take: Option<Take>,
) -> Result<(), IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_device_rule(&id, game.as_deref(), &part, take)
    })
    .await
}

/// Answers one part of every game of a system; none, as the device says.
#[tauri::command]
pub async fn set_device_system_rule(
    app: AppHandle,
    id: String,
    system: String,
    part: ChoicePart,
    take: Option<Take>,
) -> Result<(), IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_device_system_rule(&id, &system, &part, take)
    })
    .await
}

/// Whether the games of a system go on a device.
#[tauri::command]
pub async fn set_device_system_goes(
    app: AppHandle,
    id: String,
    system: String,
    goes: bool,
) -> Result<(), IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_device_system_goes(&id, &system, goes)
    })
    .await
}

/// A system goes as its device says.
#[tauri::command]
pub async fn forget_device_system(
    app: AppHandle,
    id: String,
    system: String,
) -> Result<(), IpcError> {
    blocking(move || app.state::<AppState>().forget_device_system(&id, &system)).await
}

/// One game on every device, for its sheet.
#[tauri::command]
pub async fn game_on_devices(app: AppHandle, game: String) -> Result<Vec<GameOnDevice>, IpcError> {
    blocking(move || app.state::<AppState>().game_on_devices(&game)).await
}

/// Which games of the library each device has.
#[tauri::command]
pub async fn games_on_devices(app: AppHandle) -> Result<OnDevicesView, IpcError> {
    blocking(move || app.state::<AppState>().games_on_devices()).await
}

/// A page of the table of all the devices, as they were last read.
#[tauri::command]
pub async fn devices_overview(
    app: AppHandle,
    query: OverviewQuery,
    offset: usize,
    limit: usize,
    token: Option<u64>,
) -> Result<OverviewView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .devices_overview(&query, offset, limit, token)
    })
    .await
}

/// Answers one update or DLC of a game; none, as its part says.
#[tauri::command]
pub async fn set_device_item(
    app: AppHandle,
    id: String,
    game: String,
    item: String,
    take: Option<bool>,
) -> Result<(), IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_device_item(&id, &game, &item, take)
    })
    .await
}

/// What a device would get now, and what does not go and why. Nothing is
/// written.
#[tauri::command]
pub async fn plan_device_sync(
    app: AppHandle,
    id: String,
    all_covers: bool,
) -> Result<CopyPlan, IpcError> {
    blocking(move || app.state::<AppState>().plan_device_sync(&id, all_covers)).await
}

/// Copies the plan `token` of a device, telling `device-copy`. `said_yes`:
/// to «is it this card?». A plan that is not the one of now comes back new.
#[tauri::command]
pub async fn apply_device_sync(
    app: AppHandle,
    id: String,
    token: String,
    said_yes: bool,
    large: bool,
) -> Result<CopyAnswer, IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        device_copy::apply_device_sync(&host, &id, &token, said_yes, large, &events)
    })
    .await
}

/// What removing games of a device would do, and what stays. Nothing is
/// written.
#[tauri::command]
pub async fn plan_device_removal(
    app: AppHandle,
    id: String,
    of: OutGames,
) -> Result<RemovalView, IpcError> {
    blocking(move || app.state::<AppState>().plan_device_removal(&id, of)).await
}

/// Removes the games of the list `token`, telling `device-copy`.
#[tauri::command]
pub async fn apply_device_removal(
    app: AppHandle,
    id: String,
    token: String,
    said_yes: bool,
) -> Result<CopyAnswer<RemovalView>, IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        device_out::apply_device_removal(&host, &id, &token, said_yes, &events)
    })
    .await
}

/// What changing games of a device for the version of the library would do.
#[tauri::command]
pub async fn plan_device_change(
    app: AppHandle,
    id: String,
    games: Vec<String>,
) -> Result<ChangeView, IpcError> {
    blocking(move || app.state::<AppState>().plan_device_change(&id, &games)).await
}

/// Changes the versions of the list `token`, telling `device-copy`.
#[tauri::command]
pub async fn apply_device_change(
    app: AppHandle,
    id: String,
    token: String,
    said_yes: bool,
) -> Result<CopyAnswer<ChangeView>, IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        device_out::apply_device_change(&host, &id, &token, said_yes, &events)
    })
    .await
}

/// What bringing games of a device to the library would do. Nothing is
/// written.
#[tauri::command]
pub async fn plan_device_import(
    app: AppHandle,
    id: String,
    of: BringGames,
) -> Result<BringView, IpcError> {
    blocking(move || app.state::<AppState>().plan_device_import(&id, &of)).await
}

/// Brings the games of the list `token`, telling `device-copy`.
#[tauri::command]
pub async fn apply_device_import(
    app: AppHandle,
    id: String,
    token: String,
    large: bool,
) -> Result<CopyAnswer<BringView>, IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        device_bring::apply_device_import(&host, &id, &token, large, &events)
    })
    .await
}

/// What both directions would do with those answers, and what is asked.
/// Nothing is written, nor are the answers kept.
#[tauri::command]
pub async fn plan_device_both(
    app: AppHandle,
    id: String,
    answers: BothAnswers,
) -> Result<BothView, IpcError> {
    blocking(move || app.state::<AppState>().plan_device_both(&id, answers)).await
}

/// Copies to the device and then brings to the library, as the list `token`
/// says, telling `device-copy`. `said_yes`: to «is it this card?».
#[tauri::command]
pub async fn apply_device_both(
    app: AppHandle,
    id: String,
    token: String,
    said_yes: bool,
    large: bool,
) -> Result<CopyAnswer<BothView>, IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        device_bring::apply_device_both(&host, &id, &token, said_yes, large, &events)
    })
    .await
}

/// What this computer keeps of the games that left a card.
#[tauri::command]
pub async fn kept_files(app: AppHandle) -> Result<Vec<KeptCard>, IpcError> {
    blocking(move || app.state::<AppState>().kept_files()).await
}

/// Deletes for good what those jobs keep.
#[tauri::command]
pub async fn empty_kept_files(
    app: AppHandle,
    jobs: Vec<String>,
    also_only_copies: bool,
) -> Result<Emptied, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .empty_kept_files(&jobs, also_only_copies)
    })
    .await
}

/// Whether the version compatible with RetroAchievements goes to a device.
#[tauri::command]
pub async fn prefer_device_ra(app: AppHandle, id: String, on: bool) -> Result<(), IpcError> {
    blocking(move || app.state::<AppState>().prefer_device_ra(&id, on)).await
}

/// The question or the list of a device is closed: its card is let go.
#[tauri::command]
pub async fn close_device_sync(app: AppHandle) -> Result<(), IpcError> {
    blocking(move || {
        app.state::<AppState>().close_device_sync();
        Ok(())
    })
    .await
}

/// Stops the copy that runs, after the piece it is at.
#[tauri::command]
pub async fn stop_device_sync(app: AppHandle) -> Result<(), IpcError> {
    blocking(move || {
        app.state::<AppState>().stop_device_sync();
        Ok(())
    })
    .await
}

/// Goes on with a copy that stopped, or asks which card this is.
#[tauri::command]
pub async fn resume_device_sync(
    app: AppHandle,
    request: JobRequest,
) -> Result<CopyAnswer, IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        device_copy::go_on(&host, JobGoes::On, &request, &events)
    })
    .await
}

/// Takes what a copy left out of its card, or asks which card this is.
#[tauri::command]
pub async fn undo_device_sync(app: AppHandle, request: JobRequest) -> Result<CopyAnswer, IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        device_copy::go_on(&host, JobGoes::Back, &request, &events)
    })
    .await
}

/// «Darlo por terminado»: nothing is written on the card.
#[tauri::command]
pub async fn close_device_job(app: AppHandle, job: String) -> Result<DevicesView, IpcError> {
    blocking(move || app.state::<AppState>().close_device_job(&job)).await
}

/// The copy that runs, or how the last one ended.
#[tauri::command]
pub async fn device_copy(app: AppHandle) -> Result<Option<DeviceCopyView>, IpcError> {
    blocking(move || Ok(app.state::<AppState>().device_copy())).await
}

/// Asks the system to eject the card of a device, and waits for it.
#[tauri::command]
pub async fn eject_device(app: AppHandle, id: String) -> Result<(), IpcError> {
    blocking(move || app.state::<AppState>().eject_device(&id)).await
}

/// The folder that a system gets on a device that has none for it.
#[tauri::command]
pub async fn set_device_folder(
    app: AppHandle,
    id: String,
    system: String,
    folder: String,
) -> Result<(), IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_device_folder(&id, &system, &folder)
    })
    .await
}

/// A game goes as its device says.
#[tauri::command]
pub async fn forget_device_answers(
    app: AppHandle,
    id: String,
    game: String,
) -> Result<(), IpcError> {
    blocking(move || app.state::<AppState>().forget_device_answers(&id, &game)).await
}

/// The templates, and what each one would do to a device.
#[tauri::command]
pub async fn device_templates(app: AppHandle, id: String) -> Result<Offers, IpcError> {
    blocking(move || app.state::<AppState>().device_templates(&id)).await
}

/// Copies what a template says to a device.
#[tauri::command]
pub async fn apply_device_template(
    app: AppHandle,
    id: String,
    template: String,
    drop_exceptions: bool,
) -> Result<(), IpcError> {
    blocking(move || {
        (app.state::<AppState>()).apply_device_template(&id, &template, drop_exceptions)
    })
    .await
}

/// Keeps what a device says now with a name.
#[tauri::command]
pub async fn save_device_template(
    app: AppHandle,
    id: String,
    name: String,
) -> Result<(), IpcError> {
    blocking(move || app.state::<AppState>().save_device_template(&id, &name)).await
}

/// Forgets one of the user's templates. No device changes.
#[tauri::command]
pub async fn delete_device_template(app: AppHandle, template: String) -> Result<(), IpcError> {
    blocking(move || app.state::<AppState>().delete_device_template(&template)).await
}

/// The space that the whole library would take, before it is chosen.
#[tauri::command]
pub async fn whole_library_space(app: AppHandle, id: String) -> Result<Space, IpcError> {
    blocking(move || app.state::<AppState>().whole_library_space(&id)).await
}

/// The whole library goes, or only what is chosen. Nothing is copied.
#[tauri::command]
pub async fn take_whole_library(app: AppHandle, id: String, on: bool) -> Result<(), IpcError> {
    blocking(move || app.state::<AppState>().take_whole_library(&id, on)).await
}

/// The collections that a device follows: these and no other.
#[tauri::command]
pub async fn follow_device_collections(
    app: AppHandle,
    id: String,
    collections: Vec<String>,
) -> Result<(), IpcError> {
    blocking(move || {
        let (host, events) = device_host(&app);
        follow_collections(&host, &id, &collections, &events)
    })
    .await
}

/// «Almacenamiento»: locations, games and systems with their sizes, and
/// where new games go.
#[tauri::command]
pub async fn library_storage(app: AppHandle) -> Result<StorageScreenView, IpcError> {
    blocking(move || app.state::<AppState>().library_storage()).await
}

#[tauri::command]
pub async fn set_main_location(app: AppHandle, id: String) -> Result<StorageScreenView, IpcError> {
    blocking(move || app.state::<AppState>().set_main_location(&id)).await
}

/// New games of `system` go to location `id`.
#[tauri::command]
pub async fn set_location_rule(
    app: AppHandle,
    system: String,
    id: String,
) -> Result<StorageScreenView, IpcError> {
    blocking(move || app.state::<AppState>().set_location_rule(&system, &id)).await
}

#[tauri::command]
pub async fn clear_location_rule(
    app: AppHandle,
    system: String,
) -> Result<StorageScreenView, IpcError> {
    blocking(move || app.state::<AppState>().clear_location_rule(&system)).await
}

#[tauri::command]
pub async fn dismiss_disk_notice(
    app: AppHandle,
    volume_id: String,
) -> Result<StorageScreenView, IpcError> {
    blocking(move || app.state::<AppState>().dismiss_disk_notice(&volume_id)).await
}

/// Reads location `id` again and lists what is missing or changed.
#[tauri::command]
pub async fn location_problems(app: AppHandle, id: String) -> Result<Problems, IpcError> {
    blocking(move || app.state::<AppState>().location_problems(&id)).await
}

/// What moving `games` to location `to` would do; nothing is written.
#[tauri::command]
pub async fn plan_move(
    app: AppHandle,
    games: Vec<String>,
    to: String,
) -> Result<MovePreviewView, IpcError> {
    blocking(move || app.state::<AppState>().plan_move(&games, &to)).await
}

/// Moves the games of a plan, as an organise job.
#[tauri::command]
pub async fn apply_move(
    app: AppHandle,
    plan_id: u64,
    confirm: Option<LargeConfirm>,
) -> Result<OrganizeJobView, IpcError> {
    blocking(move || {
        let events: Arc<dyn OrganizeEvents> = Arc::new(TauriOrganizeEvents(app.clone()));
        app.state::<AppState>()
            .apply_move(plan_id, confirm.as_ref(), events)
    })
    .await
}

/// Old updates and demos that could go.
#[tauri::command]
pub async fn reclaim_suggestions(app: AppHandle) -> Result<Vec<ReclaimItem>, IpcError> {
    blocking(move || app.state::<AppState>().reclaim_suggestions()).await
}

/// Sets suggestions aside (the Trash, or each location's own folder), as
/// an organise job.
#[tauri::command]
pub async fn apply_reclaim(
    app: AppHandle,
    ids: Vec<String>,
    trash: bool,
) -> Result<OrganizeJobView, IpcError> {
    blocking(move || {
        let events: Arc<dyn OrganizeEvents> = Arc::new(TauriOrganizeEvents(app.clone()));
        app.state::<AppState>().apply_reclaim(&ids, trash, events)
    })
    .await
}

/// «Actualizar ruta» for an offline or missing location.
#[tauri::command]
pub async fn update_location_path(
    app: AppHandle,
    id: String,
    path: String,
) -> Result<LibraryHomeView, IpcError> {
    blocking(move || app.state::<AppState>().update_location_path(&id, &path)).await
}

/// What «Actualizar ruta» would check for `path` (nothing written).
#[tauri::command]
pub async fn check_location_path(
    app: AppHandle,
    id: String,
    path: String,
) -> Result<crate::library_db::PathCheckView, IpcError> {
    blocking(move || app.state::<AppState>().check_location_path(&id, &path)).await
}

/// Where «Empiezo de cero» proposes the library (never looked at).
#[tauri::command]
pub fn default_fresh_location(state: State<'_, AppState>) -> String {
    state.default_fresh_location()
}

#[tauri::command]
pub async fn library_backups(app: AppHandle) -> Result<Vec<BackupView>, IpcError> {
    blocking(move || app.state::<AppState>().library_backups()).await
}

/// Restores a library backup; the current file is kept aside.
#[tauri::command]
pub async fn restore_library_backup(
    app: AppHandle,
    name: String,
) -> Result<LibraryHomeView, IpcError> {
    blocking(move || app.state::<AppState>().restore_library_backup(&name)).await
}

/// The drives and SD cards connected now (only lists folders, never writes).
#[tauri::command]
pub async fn mounted_volumes() -> Result<Vec<coverly_core::volumes::Volume>, IpcError> {
    blocking(|| Ok(coverly_core::volumes::mounted_volumes())).await
}

#[tauri::command]
pub fn forget_recent_library(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<RecentView>, IpcError> {
    state.forget(Path::new(&path))
}

#[tauri::command]
pub fn library_settings(state: State<'_, AppState>) -> LibrarySettingsView {
    state.library_settings()
}

#[tauri::command]
pub fn set_library_settings(
    state: State<'_, AppState>,
    ignored_dirs: Vec<String>,
) -> Result<LibrarySettingsView, IpcError> {
    state.set_ignored_dirs(ignored_dirs)
}

/// The raw bytes of one art image (an `ArrayBuffer` in JS).
#[tauri::command]
pub async fn read_art(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
    still: Option<bool>,
) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .read_entry_art_with(generation, entry_id, media, still.unwrap_or(false))
            .map(tauri::ipc::Response::new)
    })
    .await
}

/// Identifies one entry (manual match, else hash → DAT, else name); never
/// fails for lack of network.
#[tauri::command]
pub async fn identify_entry(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
) -> Result<crate::library::identify::IdentityView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .identify_entry(generation, entry_id, &SystemDb::builtin())
    })
    .await
}

/// What the game panel reads lazily (part C D3): offline, off the UI
/// thread; `request` comes back so the webview drops a superseded answer.
#[tauri::command]
pub async fn game_details(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    request: u32,
) -> Result<crate::library::details::GameDetailsView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .game_details(generation, entry_id, request)
    })
    .await
}

/// A game's sheet (tanda B §7.2): from the library database and local
/// data only, never a request; `request` comes back so the webview drops
/// a superseded answer.
#[tauri::command]
pub async fn game_sheet(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    request: u32,
) -> Result<crate::library::sheet::GameSheetView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .game_sheet(generation, entry_id, request)
    })
    .await
}

/// «Actualizar desde las fuentes»: the network gather (source failures
/// are notes on the sheet).
#[tauri::command]
pub async fn refresh_game_sheet(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    request: u32,
) -> Result<crate::library::sheet::GameSheetView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .refresh_game_sheet(generation, entry_id, request)
    })
    .await
}

/// The person's own value of a sheet field (`null` = «empty by choice»).
#[tauri::command]
pub async fn set_game_field(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    field: String,
    qualifier: String,
    value: Option<serde_json::Value>,
) -> Result<crate::library::sheet::GameSheetView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_game_field(generation, entry_id, &field, &qualifier, value)
    })
    .await
}

/// A sheet field back to its sources' value.
#[tauri::command]
pub async fn revert_game_field(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    field: String,
    qualifier: String,
) -> Result<crate::library::sheet::GameSheetView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .revert_game_field(generation, entry_id, &field, &qualifier)
    })
    .await
}

/// The person's own external id of `kind` (`null` = «no id»).
#[tauri::command]
pub async fn set_game_ext_id(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    kind: String,
    value: Option<String>,
) -> Result<crate::library::sheet::GameSheetView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_game_ext_id(generation, entry_id, &kind, value.as_deref())
    })
    .await
}

/// An external id back to its sources' value.
#[tauri::command]
pub async fn revert_game_ext_id(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    kind: String,
) -> Result<crate::library::sheet::GameSheetView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .revert_game_ext_id(generation, entry_id, &kind)
    })
    .await
}

/// The image the library keeps for `media` of a game, connected or not
/// (tanda B B17): raw bytes, like `read_entry_art`.
#[tauri::command]
pub async fn read_kept_art(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .read_kept_art(generation, entry_id, media)
            .map(tauri::ipc::Response::new)
    })
    .await
}

/// A game's `Extras/` by entry id, with the revision later handles name
/// (part D D4, D22): read off the UI thread, never written.
#[tauri::command]
pub async fn extras_list(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
) -> Result<crate::library::extras::ExtrasView, IpcError> {
    blocking(move || app.state::<AppState>().extras_list(generation, entry_id)).await
}

/// Runs one Extras write (part D D10, D22) and emits the entry's new
/// counts as `library-entries-updated`.
async fn extras_write(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    action: crate::library::extras::ExtrasAction,
) -> Result<crate::library::extras::ExtrasWriteView, IpcError> {
    blocking(move || {
        let done = app
            .state::<AppState>()
            .extras_write(generation, entry_id, rev, action)?;
        if let Some(event) = done.updated {
            let _ = app.emit(ENTRIES_UPDATED_EVENT, event);
        }
        Ok(done.view)
    })
    .await
}

/// Renames extra `index` of listing `rev` to the typed `stem` (its
/// extension stays).
#[tauri::command]
pub async fn extras_rename(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    index: u32,
    stem: String,
) -> Result<crate::library::extras::ExtrasWriteView, IpcError> {
    use crate::library::extras::ExtrasAction;
    extras_write(
        app,
        generation,
        entry_id,
        rev,
        ExtrasAction::Rename { index, stem },
    )
    .await
}

/// Moves extras `files` of listing `rev` into category `to`.
#[tauri::command]
pub async fn extras_move(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    files: Vec<u32>,
    to: coverly_core::extras::CategoryRef,
) -> Result<crate::library::extras::ExtrasWriteView, IpcError> {
    use crate::library::extras::ExtrasAction;
    extras_write(
        app,
        generation,
        entry_id,
        rev,
        ExtrasAction::Move { files, to },
    )
    .await
}

/// Sends extras `files` of listing `rev` to the Trash (set aside where
/// the drive has none; never a permanent delete).
#[tauri::command]
pub async fn extras_trash(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    files: Vec<u32>,
) -> Result<crate::library::extras::ExtrasWriteView, IpcError> {
    use crate::library::extras::ExtrasAction;
    extras_write(
        app,
        generation,
        entry_id,
        rev,
        ExtrasAction::Trash { files },
    )
    .await
}

/// Replaces the tags of extra `index` of listing `rev`.
#[tauri::command]
pub async fn extras_set_tags(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    index: u32,
    tags: Vec<String>,
) -> Result<crate::library::extras::ExtrasWriteView, IpcError> {
    use crate::library::extras::ExtrasAction;
    extras_write(
        app,
        generation,
        entry_id,
        rev,
        ExtrasAction::SetTags { index, tags },
    )
    .await
}

/// «Olvidar»: drops record `missing` of listing `rev`'s «No encontrados».
#[tauri::command]
pub async fn extras_forget(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    missing: u32,
) -> Result<crate::library::extras::ExtrasWriteView, IpcError> {
    use crate::library::extras::ExtrasAction;
    extras_write(
        app,
        generation,
        entry_id,
        rev,
        ExtrasAction::Forget { missing },
    )
    .await
}

/// Creates the user category `name`.
#[tauri::command]
pub async fn extras_category_create(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    name: String,
) -> Result<crate::library::extras::ExtrasWriteView, IpcError> {
    use crate::library::extras::ExtrasAction;
    extras_write(
        app,
        generation,
        entry_id,
        rev,
        ExtrasAction::CategoryCreate { name },
    )
    .await
}

/// Renames the user category `from` to `to`.
#[tauri::command]
pub async fn extras_category_rename(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    from: String,
    to: String,
) -> Result<crate::library::extras::ExtrasWriteView, IpcError> {
    use crate::library::extras::ExtrasAction;
    extras_write(
        app,
        generation,
        entry_id,
        rev,
        ExtrasAction::CategoryRename { from, to },
    )
    .await
}

/// Removes the user category `name`, its files to the Trash.
#[tauri::command]
pub async fn extras_category_remove(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    name: String,
) -> Result<crate::library::extras::ExtrasWriteView, IpcError> {
    use crate::library::extras::ExtrasAction;
    extras_write(
        app,
        generation,
        entry_id,
        rev,
        ExtrasAction::CategoryRemove { name },
    )
    .await
}

/// Undoes Extras job `job` of this game and answers its listing after.
#[tauri::command]
pub async fn extras_undo(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    job: String,
) -> Result<crate::library::extras::ExtrasUndone, IpcError> {
    blocking(move || {
        let done = app
            .state::<AppState>()
            .extras_undo(generation, entry_id, &job)?;
        if let Some(event) = &done.updated {
            let _ = app.emit(ENTRIES_UPDATED_EVENT, event);
        }
        Ok(done)
    })
    .await
}

/// Grants extra `index` of listing `rev` to the asset protocol, that one
/// file only (part D D12), and answers what `convertFileSrc` needs.
#[tauri::command]
pub async fn extras_media(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    index: u32,
) -> Result<crate::library::extras_media::MediaView, IpcError> {
    blocking(move || {
        let scope = app.asset_protocol_scope();
        app.state::<AppState>()
            .extras_media(generation, entry_id, rev, index, &scope)
    })
    .await
}

/// The text of extra `index` (txt, md, nfo; at most 1 MiB, D17).
#[tauri::command]
pub async fn extras_read_text(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    index: u32,
) -> Result<crate::library::extras_media::TextView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .extras_read_text(generation, entry_id, rev, index)
    })
    .await
}

/// Shows extra `index` in Finder / Explorer / the file manager.
#[tauri::command]
pub async fn extras_reveal(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    index: u32,
) -> Result<(), IpcError> {
    blocking(move || {
        let path = app
            .state::<AppState>()
            .extras_reveal_target(generation, entry_id, rev, index)?;
        app.opener()
            .reveal_item_in_dir(path)
            .map_err(|e| IpcError::Io(e.to_string()))
    })
    .await
}

/// Opens extra `index` with the system's app for its type: allow-listed
/// types only (D17); executables, scripts, shortcuts and packages are
/// refused (`reveal-only`).
#[tauri::command]
pub async fn extras_open_external(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    index: u32,
) -> Result<(), IpcError> {
    blocking(move || {
        let path = app
            .state::<AppState>()
            .extras_open_target(generation, entry_id, rev, index)?;
        // The path itself, not a lossy string of it.
        tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|e| IpcError::Io(e.to_string()))
    })
    .await
}

/// The native multi-file dialog, opened from Rust (part D D13): no path
/// crosses the bridge. Called on a blocking worker, never the main thread
/// (where it deadlocks on macOS and GTK).
struct DialogPicker<'a>(&'a AppHandle);

impl crate::library::extras::Picker for DialogPicker<'_> {
    fn pick_files(&self) -> Option<Vec<PathBuf>> {
        let files = self
            .0
            .dialog()
            .file()
            .set_can_create_directories(false)
            .blocking_pick_files()?;
        Some(
            files
                .into_iter()
                .filter_map(|f| f.into_path().ok())
                .collect(),
        )
    }
}

/// Emits a background add's progress and end, and the entry's counts.
struct TauriAddEvents(AppHandle);

impl crate::library::extras::ExtrasAddEvents for TauriAddEvents {
    fn progress(&self, event: crate::library::extras::AddProgressEvent) {
        let _ = self.0.emit(EXTRAS_PROGRESS_EVENT, event);
    }

    fn finished(&self, event: crate::library::extras::AddFinishedEvent) {
        let _ = self.0.emit(EXTRAS_ADDED_EVENT, event);
    }

    fn entries_updated(&self, event: EntriesUpdatedEvent) {
        let _ = self.0.emit(ENTRIES_UPDATED_EVENT, event);
    }
}

/// «Añadir archivos»: the native picker, then the plan the add dialog
/// shows (files by index, never by path); `None` when cancelled.
#[tauri::command]
pub async fn extras_add_pick(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
) -> Result<Option<crate::library::extras::AddPlanView>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .extras_add_pick(generation, entry_id, &DialogPicker(&app))
    })
    .await
}

/// The plan of OS drop `token` for the add dialog (a drop on no category).
#[tauri::command]
pub async fn extras_add_plan(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    token: u64,
) -> Result<crate::library::extras::AddPlanView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .extras_add_plan(generation, entry_id, token)
    })
    .await
}

/// Copies the files of plan `plan` the dialog chose, each to its category.
#[tauri::command]
pub async fn extras_add_commit(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    plan: u64,
    choices: Vec<crate::library::extras::AddChoice>,
) -> Result<crate::library::extras::AddStarted, IpcError> {
    blocking(move || {
        let events = Arc::new(TauriAddEvents(app.clone()));
        app.state::<AppState>()
            .extras_add_commit(generation, entry_id, rev, plan, &choices, events)
    })
    .await
}

/// Copies what OS drop `token` recorded into `category` (a drop on a
/// category).
#[tauri::command]
pub async fn extras_add_dropped(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    rev: u64,
    token: u64,
    category: coverly_core::extras::CategoryRef,
) -> Result<crate::library::extras::AddStarted, IpcError> {
    blocking(move || {
        let events = Arc::new(TauriAddEvents(app.clone()));
        app.state::<AppState>()
            .extras_add_dropped(generation, entry_id, rev, token, category, events)
    })
    .await
}

/// «Cancelar» on a background add: stops after the current file.
#[tauri::command]
pub fn extras_add_cancel(state: State<'_, AppState>, add: u64) -> bool {
    state.extras_add_cancel(add)
}

/// Makes this revision the default of its group (part C D7); answers the
/// library's choices (version group → `rel_path`).
#[tauri::command]
pub async fn set_default_revision(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
) -> Result<std::collections::BTreeMap<String, String>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_default_revision(generation, entry_id)
    })
    .await
}

/// «Leer el arte incluido»: the art a game's updates and DLC carry in the
/// clear, written to their empty slots in an undoable job (part C D11 b).
#[tauri::command]
pub async fn read_child_art(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
) -> Result<crate::library::view::ChildArtReadView, IpcError> {
    blocking(move || app.state::<AppState>().read_child_art(generation, entry_id)).await
}

/// The raw bytes of one art slot of an update or DLC (an `ArrayBuffer` in
/// JS); the child is named by its index, never by a path.
#[tauri::command]
pub async fn read_child_art_bytes(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    child_index: u32,
    slot: coverly_core::art::children::ChildMedia,
) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        let (session, local) = app
            .state::<AppState>()
            .entry_session(generation, entry_id)?;
        crate::library::art::read_child_art_bytes(&session, local, child_index, slot)
            .map(tauri::ipc::Response::new)
    })
    .await
}

/// Shows the entry's file in Finder / Explorer / the file manager.
#[tauri::command]
pub fn reveal_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    generation: u64,
    entry_id: u32,
) -> Result<(), IpcError> {
    let (session, local) = state.entry_session(generation, entry_id)?;
    let path = entry_path(&session, local)?;
    app.opener()
        .reveal_item_in_dir(path)
        .map_err(|e| IpcError::Io(e.to_string()))
}

/// Job events as Tauri events; written art refreshes the open library.
struct TauriEvents(AppHandle);

impl JobEvents for TauriEvents {
    fn progress(&self, event: JobProgressEvent) {
        let _ = self.0.emit(JOB_PROGRESS_EVENT, event);
    }
    fn changed(&self, view: JobView) {
        let _ = self.0.emit(JOB_CHANGED_EVENT, view);
    }
    fn written(&self, generation: u64, ids: Vec<u32>) {
        let state = self.0.state::<AppState>();
        if let Ok(entries) = state.refresh_entries(generation, &ids, &SystemDb::builtin()) {
            let _ = self.0.emit(
                ENTRIES_UPDATED_EVENT,
                EntriesUpdatedEvent {
                    generation,
                    entries,
                },
            );
        }
    }
}

fn job_events(app: &AppHandle) -> Arc<dyn JobEvents> {
    Arc::new(TauriEvents(app.clone()))
}

/// Starts the dry run of a fill (progress and the result arrive as events).
#[tauri::command]
pub async fn start_fill(
    app: AppHandle,
    generation: u64,
    request: FillRequest,
) -> Result<JobView, IpcError> {
    let events = job_events(&app);
    blocking(move || {
        app.state::<AppState>()
            .start_fill(generation, &request, events)
    })
    .await
}

/// Asks the sources a fill is waiting for whether they answer now.
#[tauri::command]
pub async fn check_fill_sources(
    app: AppHandle,
    job: u64,
    sources: Vec<String>,
) -> Result<Vec<SourceAnswerView>, IpcError> {
    blocking(move || app.state::<AppState>().check_fill_sources(job, &sources)).await
}

/// The current (or last) fill job of this app session, if any.
#[tauri::command]
pub fn fill_job(state: State<'_, AppState>) -> Option<JobView> {
    state.jobs().current()
}

/// The plan items of `job` that match `filter`.
#[tauri::command]
pub async fn fill_job_items(
    app: AppHandle,
    job: u64,
    filter: ItemFilter,
) -> Result<Vec<JobItemView>, IpcError> {
    blocking(move || app.state::<AppState>().jobs().items(job, filter)).await
}

/// Records review decisions of a planned job.
#[tauri::command]
pub fn decide_fill(
    state: State<'_, AppState>,
    job: u64,
    decisions: Vec<DecisionIn>,
) -> Result<JobView, IpcError> {
    state.decide_fill(job, &decisions)
}

/// Applies a planned job (progress and the result arrive as events).
#[tauri::command]
pub fn run_fill(app: AppHandle, state: State<'_, AppState>, job: u64) -> Result<JobView, IpcError> {
    state.run_fill(job, job_events(&app))
}

/// Continues a paused job into the same journal.
#[tauri::command]
pub fn resume_fill(
    app: AppHandle,
    state: State<'_, AppState>,
    job: u64,
) -> Result<JobView, IpcError> {
    state.resume_fill(job, job_events(&app))
}

/// «Deshacer las carpetas creadas»: undoes the «Empiezo de cero» structure
/// job (only its empty folders go; library A.2 D51).
#[tauri::command]
pub async fn undo_library_structure(
    app: AppHandle,
    job: String,
) -> Result<crate::library_db::StructureUndoView, IpcError> {
    blocking(move || app.state::<AppState>().undo_library_structure(&job)).await
}

/// «Continuar sin {disco}»: a job paused on a missing drive goes on with
/// its other locations (library A.2 D54).
#[tauri::command]
pub fn skip_fill_location(
    app: AppHandle,
    state: State<'_, AppState>,
    job: u64,
) -> Result<JobView, IpcError> {
    state.skip_fill_location(job, job_events(&app))
}

/// Stops a running job or ends a planned or paused one.
#[tauri::command]
pub fn cancel_fill(state: State<'_, AppState>, job: u64) -> Result<JobView, IpcError> {
    state.jobs().cancel(job)
}

/// A candidate image of a plan item, re-encoded as it would be written.
#[tauri::command]
pub async fn candidate_art(
    app: AppHandle,
    job: u64,
    index: u32,
    candidate: u32,
) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        state
            .jobs()
            .candidate_image(&state.fill_config(), job, index, candidate)
            .map(tauri::ipc::Response::new)
    })
    .await
}

/// Undoes the newest not-undone journal of the open library.
#[tauri::command]
pub async fn undo_last_job(app: AppHandle, generation: u64) -> Result<UndoView, IpcError> {
    blocking(move || app.state::<AppState>().undo_last_job(generation)).await
}

/// Moves the pictures a location has where its frontend does not look;
/// answers when it ends, with `covers-progress` events meanwhile.
#[tauri::command]
pub async fn move_misplaced_covers(
    app: AppHandle,
    generation: u64,
    location: u16,
) -> Result<MovedCoversView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .move_misplaced_covers(generation, location, &mut |event| {
                let _ = app.emit(COVERS_PROGRESS_EVENT, event);
            })
    })
    .await
}

/// Ends the running move after the picture it is on.
#[tauri::command]
pub fn cancel_misplaced_covers(app: AppHandle) {
    app.state::<AppState>().cancel_misplaced_covers();
}

/// The art of the open library read again, and its locations.
#[tauri::command]
pub async fn refresh_art_places(
    app: AppHandle,
    generation: u64,
) -> Result<ArtPlacesView, IpcError> {
    blocking(move || app.state::<AppState>().refresh_art_places(generation)).await
}

/// Every journal kept, newest first.
#[tauri::command]
pub async fn job_history(app: AppHandle) -> Result<Vec<JobHistoryView>, IpcError> {
    blocking(move || app.state::<AppState>().job_history()).await
}

const IMAGE_FILTER: &str = "PNG / JPEG / WebP / GIF / BMP";
const IMAGE_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

fn ext(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Csv => "csv",
        ExportFormat::Json => "json",
    }
}

/// Asks where to save `default_name`; `None` when the user cancels.
fn save_path(
    app: &AppHandle,
    default_name: &str,
    format: ExportFormat,
) -> Result<Option<PathBuf>, IpcError> {
    let Some(file) = app
        .dialog()
        .file()
        .set_file_name(default_name)
        .add_filter(ext(format).to_uppercase(), &[ext(format)])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    file.into_path()
        .map(Some)
        .map_err(|e| IpcError::Io(e.to_string()))
}

fn shown_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[tauri::command]
pub async fn entry_candidates(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
    opts: Option<CandidateOpts>,
) -> Result<Vec<CandidateView>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .entry_candidates(generation, entry_id, media, opts)
    })
    .await
}

#[tauri::command]
pub async fn entry_candidate_art(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
    candidate: u32,
    thumb: Option<bool>,
    animated: Option<bool>,
) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        // `animated`: the original bytes of an animated candidate, for
        // the gallery to play on hover (a still otherwise).
        if animated.unwrap_or(false) {
            return state
                .entry_candidate_moving(generation, entry_id, media, candidate)
                .map(tauri::ipc::Response::new);
        }
        state
            .entry_candidate_art(
                generation,
                entry_id,
                media,
                candidate,
                thumb.unwrap_or(false),
            )
            .map(tauri::ipc::Response::new)
    })
    .await
}

/// SteamGridDB games for a title («No es este juego»).
#[tauri::command]
pub async fn sgdb_games(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    query: Option<String>,
) -> Result<Vec<SgdbGameView>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .sgdb_games(generation, entry_id, query)
    })
    .await
}

/// Records (or forgets, with `null`) the SteamGridDB game of an entry.
#[tauri::command]
pub async fn set_sgdb_game(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    game: Option<SgdbGamePick>,
) -> Result<Option<SgdbGameView>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_sgdb_game(generation, entry_id, game)
    })
    .await
}

/// Drops the pinned image of a slot and restores the one before it; with
/// `forget` («Quitar»), drops it and the one before it.
#[tauri::command]
pub async fn clear_entry_choice(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
    forget: Option<bool>,
) -> Result<Vec<EntryArtUpdate>, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        if forget.unwrap_or(false) {
            return state.forget_entry_choice(generation, entry_id, media);
        }
        state.clear_entry_choice(generation, entry_id, media)
    })
    .await
}

#[tauri::command]
pub async fn set_entry_art(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
    candidate: u32,
) -> Result<Vec<EntryArtUpdate>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_entry_art(generation, entry_id, media, candidate)
    })
    .await
}

/// Opens the native image picker; `None` when the user cancels.
#[tauri::command]
pub async fn set_entry_art_from_file(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
) -> Result<Option<Vec<EntryArtUpdate>>, IpcError> {
    blocking(move || {
        let Some(file) = app
            .dialog()
            .file()
            .add_filter(IMAGE_FILTER, &IMAGE_EXTS)
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = file.into_path().map_err(|e| IpcError::Io(e.to_string()))?;
        app.state::<AppState>()
            .set_entry_art_from_file(generation, entry_id, media, &path)
            .map(Some)
    })
    .await
}

#[tauri::command]
pub async fn remove_entry_art(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
) -> Result<Vec<EntryArtUpdate>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .remove_entry_art(generation, entry_id, media)
    })
    .await
}

/// Every image of the open library («Imágenes»).
#[tauri::command]
pub async fn library_images(
    app: AppHandle,
    generation: u64,
) -> Result<Vec<LibraryImage>, IpcError> {
    blocking(move || app.state::<AppState>().library_images(generation)).await
}

/// How many of them the user added, for the sidebar.
#[tauri::command]
pub async fn count_library_images(app: AppHandle, generation: u64) -> Result<usize, IpcError> {
    blocking(move || app.state::<AppState>().count_library_images(generation)).await
}

/// One of them, what is known checked against the file itself.
#[tauri::command]
pub async fn library_image(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
) -> Result<LibraryImage, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .library_image(generation, entry_id, media)
    })
    .await
}

/// A small picture of one: raw bytes, like `read_art`.
#[tauri::command]
pub async fn library_image_thumb(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .library_image_thumb(generation, entry_id, media)
            .map(tauri::ipc::Response::new)
    })
    .await
}

/// «Quitar» in «Imágenes»; the ticket brings it back.
#[tauri::command]
pub async fn remove_library_image(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
) -> Result<RemovedImage, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .remove_library_image(generation, entry_id, media)
    })
    .await
}

#[tauri::command]
pub async fn undo_remove_library_image(
    app: AppHandle,
    generation: u64,
    ticket: u32,
) -> Result<Vec<EntryArtUpdate>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .undo_remove_library_image(generation, ticket)
    })
    .await
}

/// Saves the audit through the native save dialog; returns the file name.
#[tauri::command]
pub async fn export_audit(
    app: AppHandle,
    generation: u64,
    format: ExportFormat,
) -> Result<Option<String>, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        // The library names the file: it lists every connected location.
        let library = state.open_library(generation)?.library.is_some();
        let label = state.audit_name(generation)?;
        let name = if library {
            format!("coverly-audit-{}.{}", file_safe(&label), ext(format))
        } else {
            format!("coverly-audit.{}", ext(format))
        };
        let Some(path) = save_path(&app, &name, format)? else {
            return Ok(None);
        };
        state.export_audit(generation, format, &path)?;
        Ok(Some(shown_name(&path)))
    })
    .await
}

/// `label` as a file name part: path separators and characters Windows
/// refuses become `-` (never sliced: works on any character).
fn file_safe(label: &str) -> String {
    let cleaned: String = label
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "location".into()
    } else {
        trimmed.to_string()
    }
}

#[tauri::command]
pub async fn export_job_report(
    app: AppHandle,
    job: u64,
    format: ExportFormat,
) -> Result<Option<String>, IpcError> {
    blocking(move || {
        let name = format!("coverly-job-{job}.{}", ext(format));
        let Some(path) = save_path(&app, &name, format)? else {
            return Ok(None);
        };
        app.state::<AppState>()
            .export_job_report(job, format, &path)?;
        Ok(Some(shown_name(&path)))
    })
    .await
}

/// The settings with what loading them had to do (a one-time notice) and
/// the external archive tools found. Off the main thread: finding a tool
/// runs its version banner.
#[tauri::command]
pub async fn get_settings(app: AppHandle) -> Result<SettingsView, IpcError> {
    blocking(move || Ok(app.state::<AppState>().settings_view())).await
}

/// Validates and saves a JSON merge patch of the settings; field problems
/// come back as data. Emits `settings-changed` and applies the log level
/// when something was saved.
#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    patch: serde_json::Value,
) -> Result<SettingsUpdateView, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        let out = state.update_settings(&patch)?;
        if out.errors.is_empty() {
            crate::logging::set_level(out.settings.advanced.log_level);
            let _ = app.emit(SETTINGS_CHANGED_EVENT, &out.settings);
        }
        Ok(out)
    })
    .await
}

/// Defaults again (recent libraries kept, a backup copy first).
#[tauri::command]
pub async fn reset_settings(app: AppHandle) -> Result<SettingsView, IpcError> {
    blocking(move || {
        let view = app.state::<AppState>().reset_settings()?;
        crate::logging::set_level(view.settings.advanced.log_level);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &view.settings);
        Ok(view)
    })
    .await
}

fn open_dir(app: &AppHandle, dir: &Path) -> Result<(), IpcError> {
    std::fs::create_dir_all(dir).map_err(|e| IpcError::Io(e.to_string()))?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| IpcError::Io(e.to_string()))
}

/// Shows the settings folder (chosen here, never by the webview).
#[tauri::command]
pub fn open_config_folder(app: AppHandle, state: State<'_, AppState>) -> Result<(), IpcError> {
    open_dir(&app, state.config_dir())
}

/// Shows the logs folder.
#[tauri::command]
pub fn open_logs_folder(app: AppHandle, state: State<'_, AppState>) -> Result<(), IpcError> {
    open_dir(&app, &state.logs_dir())
}

/// Opens one of the fixed project links in the browser.
#[tauri::command]
pub fn open_link(app: AppHandle, link: LinkId) -> Result<(), IpcError> {
    app.opener()
        .open_url(link_url(link), None::<&str>)
        .map_err(|e| IpcError::Io(e.to_string()))
}

/// Opens the provider's public game page of an external id. The URL is
/// built in Rust from the id validated again (tanda B §6.4).
#[tauri::command]
pub fn open_ext_id(app: AppHandle, kind: String, value: String) -> Result<(), IpcError> {
    let url = crate::prefs::ext_id_url(&kind, &value)?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| IpcError::Io(e.to_string()))
}

/// Opens the image of a slot at the server it came from. The address is
/// the one stored when Coverly wrote it, checked against the art servers.
#[tauri::command]
pub async fn open_art_origin(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
) -> Result<(), IpcError> {
    let handle = app.clone();
    let url = blocking(move || {
        handle
            .state::<AppState>()
            .art_origin_url(generation, entry_id, media)
    })
    .await?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| IpcError::Io(e.to_string()))
}

/// Opens the site (`which = "site"`) or licence (`"license"`) of credit
/// entry `id` in the browser. The URL comes from the compiled-in
/// `credits/credits.json`, never from the webview (adjustments D27).
#[tauri::command]
pub fn open_credit(app: AppHandle, id: String, which: CreditLink) -> Result<(), IpcError> {
    let url = credit_url(&id, which)?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| IpcError::Io(e.to_string()))
}

// The optional Switch name catalogue (adjustments D2–D10).

/// The catalogue's state, without any request. `locale` is the language
/// the webview shows (used while the language setting is automatic).
#[tauri::command]
pub async fn catalog_status(
    app: AppHandle,
    locale: Option<String>,
) -> Result<CatalogStatus, IpcError> {
    blocking(move || Ok(app.state::<AppState>().catalog_status(locale.as_deref()))).await
}

/// Downloads the catalogue now, or refreshes it when due; progress
/// arrives as `catalog-progress` (a `downloading` status, at most every
/// quarter second). `bad-request` while the setting is off.
#[tauri::command]
pub async fn catalog_update(
    app: AppHandle,
    locale: Option<String>,
) -> Result<CatalogStatus, IpcError> {
    blocking(move || {
        let last = std::sync::Mutex::new(None::<std::time::Instant>);
        let emit = |status: coverly_core::catalog::CatalogStatus| {
            let mut last = last
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(250)) {
                return;
            }
            *last = Some(std::time::Instant::now());
            let _ = app.emit(CATALOG_PROGRESS_EVENT, status);
        };
        app.state::<AppState>()
            .catalog_update(locale.as_deref(), &emit)
    })
    .await
}

/// Stops a running catalogue download (nothing of it is kept).
#[tauri::command]
pub fn catalog_cancel(state: State<'_, AppState>) {
    state.catalog_cancel();
}

/// «Borrar catálogo»: deletes the catalogue and its cached icons; the
/// status after it (`remove-failed` when another process holds the file).
#[tauri::command]
pub async fn catalog_remove(app: AppHandle) -> Result<CatalogStatus, IpcError> {
    blocking(move || app.state::<AppState>().catalog_remove()).await
}

/// The cached eShop icon of title `tid` (16 hex digits) as PNG bytes,
/// fetched on demand while «Iconos de Switch» is on; `art-missing`
/// otherwise. The webview never gets a remote URL (D8).
#[tauri::command]
pub async fn catalog_icon(app: AppHandle, tid: String) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .catalog_icon(&tid)
            .map(tauri::ipc::Response::new)
    })
    .await
}

/// Bytes used by the cache.
#[tauri::command]
pub async fn cache_usage(app: AppHandle) -> Result<u64, IpcError> {
    blocking(move || Ok(app.state::<AppState>().cache_usage())).await
}

/// Clears the cache (refused while a job runs); returns the bytes freed.
#[tauri::command]
pub async fn clear_cache(app: AppHandle) -> Result<u64, IpcError> {
    blocking(move || app.state::<AppState>().clear_cache()).await
}

// Profiles, credentials and "Search by title". Keychain calls block and may
// raise an OS prompt: they run on the blocking pool, never the main thread.

/// Built-in (read-only) and custom layout profiles.
#[tauri::command]
pub async fn list_profiles(app: AppHandle) -> Result<Vec<ProfileInfoView>, IpcError> {
    blocking(move || Ok(app.state::<AppState>().list_profiles())).await
}

/// Saves a custom profile (`replaces` = the id it had); field problems come back as data.
#[tauri::command]
pub async fn save_profile(
    app: AppHandle,
    profile: ProfileFile,
    replaces: Option<String>,
) -> Result<ProfileSaveView, IpcError> {
    blocking(move || app.state::<AppState>().save_profile(profile, replaces)).await
}

#[tauri::command]
pub async fn delete_profile(app: AppHandle, id: String) -> Result<Vec<ProfileInfoView>, IpcError> {
    blocking(move || app.state::<AppState>().delete_profile(&id)).await
}

/// Where a profile being edited puts the art of an example ROM.
#[tauri::command]
pub fn preview_profile(
    state: State<'_, AppState>,
    profile: ProfileFile,
    example: PreviewExample,
) -> ProfilePreviewView {
    state.preview_profile(&profile, &example)
}

/// Whether the keychain works and which keys are set (never the values).
#[tauri::command]
pub async fn credential_status(app: AppHandle) -> Result<CredentialStatus, IpcError> {
    blocking(move || Ok(app.state::<AppState>().credential_status())).await
}

/// Stores a credential in the keychain; the value never comes back.
#[tauri::command]
pub async fn set_credential(
    app: AppHandle,
    key: String,
    value: String,
) -> Result<CredentialStatus, IpcError> {
    blocking(move || app.state::<AppState>().set_credential(&key, &value)).await
}

#[tauri::command]
pub async fn clear_credential(app: AppHandle, key: String) -> Result<CredentialStatus, IpcError> {
    blocking(move || app.state::<AppState>().clear_credential(&key)).await
}

/// Which sources this build has and which are ready to run.
#[tauri::command]
pub async fn sources_info(app: AppHandle) -> Result<Vec<SourceInfoView>, IpcError> {
    blocking(move || Ok(app.state::<AppState>().sources_info())).await
}

/// One cheap authenticated request with the stored key; never returns it.
#[tauri::command]
pub async fn test_source_key(app: AppHandle, source: String) -> Result<KeyCheck, IpcError> {
    blocking(move || app.state::<AppState>().test_source_key(&source)).await
}

/// "Search by title" for one entry's media.
#[tauri::command]
pub async fn search_entry_art(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
    query: String,
) -> Result<Vec<CandidateView>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .search_entry_art(generation, entry_id, media, &query)
    })
    .await
}

/// A found candidate's image, re-encoded as it would be written (raw bytes).
#[tauri::command]
pub async fn entry_search_art(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
    candidate: u32,
) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .entry_search_art(generation, entry_id, media, candidate)
            .map(tauri::ipc::Response::new)
    })
    .await
}

/// Writes a found candidate under the ROM's own name and remembers the match.
#[tauri::command]
pub async fn set_entry_art_from_search(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    media: Media,
    candidate: u32,
) -> Result<Vec<EntryArtUpdate>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_entry_art_from_search(generation, entry_id, media, candidate)
    })
    .await
}

/// «Buscar arte» on an update or DLC: a title search (ScreenScraper and
/// SteamGridDB results only); nothing is written.
#[tauri::command]
pub async fn search_child_art(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    child_index: u32,
    query: String,
) -> Result<Vec<CandidateView>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .search_child_art(generation, entry_id, child_index, &query)
    })
    .await
}

/// A child search result as it would be written (raw PNG bytes).
#[tauri::command]
pub async fn child_search_art(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    child_index: u32,
    candidate: u32,
) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .child_search_art(generation, entry_id, child_index, candidate)
            .map(tauri::ipc::Response::new)
    })
    .await
}

/// «Buscar arte» on an update or DLC: writes a found candidate into the
/// child's slot (by index, never a path) and answers the game's children.
#[tauri::command]
pub async fn set_child_art_from_search(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
    child_index: u32,
    slot: coverly_core::art::children::ChildMedia,
    candidate: u32,
) -> Result<Vec<crate::library::view::ChildView>, IpcError> {
    blocking(move || {
        app.state::<AppState>().set_child_art_from_search(
            generation,
            entry_id,
            child_index,
            slot,
            candidate,
        )
    })
    .await
}

/// "Forget manual match".
#[tauri::command]
pub async fn clear_identity_override(
    app: AppHandle,
    generation: u64,
    entry_id: u32,
) -> Result<(), IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .clear_identity_override(generation, entry_id)
    })
    .await
}

/// Checks the channel's manifest. A startup check with "check on start" off
/// requests nothing and answers `skipped`.
#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    trigger: CheckTrigger,
) -> Result<UpdateCheckView, IpcError> {
    blocking(move || {
        let general = app.state::<AppState>().settings().general;
        app.state::<UpdateManager>()
            .check(trigger, &general, env!("CARGO_PKG_VERSION"))
    })
    .await
}

/// Downloads (and verifies) the offered update, emitting `update-progress`.
#[tauri::command]
pub async fn download_update(app: AppHandle) -> Result<(), IpcError> {
    blocking(move || {
        let step = std::time::Duration::from_millis(100);
        let mut last: Option<std::time::Instant> = None;
        let manager = app.state::<UpdateManager>();
        manager.download(&mut |downloaded, total| {
            let done = total == Some(downloaded);
            if done || last.is_none_or(|t| t.elapsed() >= step) {
                last = Some(std::time::Instant::now());
                let _ = app.emit(
                    UPDATE_PROGRESS_EVENT,
                    UpdateProgressEvent { downloaded, total },
                );
            }
        })
    })
    .await
}

/// Installs the downloaded update; refused while a fill job is running or paused.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<UpdateInstallView, IpcError> {
    blocking(move || {
        let held = job_blocks_update(app.state::<AppState>().jobs().current().map(|j| j.state));
        app.state::<UpdateManager>().install(held)
    })
    .await
}

/// Restarts into the installed update; refused while a fill job is running or paused.
#[tauri::command]
pub fn restart_app(
    app: AppHandle,
    state: State<'_, AppState>,
    updates: State<'_, UpdateManager>,
) -> Result<(), IpcError> {
    updates.can_restart(job_blocks_update(state.jobs().current().map(|j| j.state)))?;
    app.restart()
}

/// A quick, name-only look at a folder no layout was detected in.
#[tauri::command]
pub async fn probe_folder(app: AppHandle, path: String) -> Result<FolderProbeView, IpcError> {
    blocking(move || app.state::<AppState>().probe_folder(Path::new(&path))).await
}

/// Planning and apply progress, and the end of an apply, as Tauri events.
struct TauriOrganizeEvents(AppHandle);

impl OrganizeEvents for TauriOrganizeEvents {
    fn progress(&self, event: OrganizeProgressEvent) {
        let _ = self.0.emit(ORGANIZE_PROGRESS_EVENT, event);
    }

    fn changed(&self, view: OrganizeJobView) {
        let _ = self.0.emit(ORGANIZE_CHANGED_EVENT, view);
    }
}

/// Plans organising a loose pile (a dry run), emitting `organize-progress`.
#[tauri::command]
pub async fn organize_plan(
    app: AppHandle,
    request: OrganizeRequest,
    decisions: Option<Vec<coverly_core::organize::Decision>>,
) -> Result<OrganizePlanView, IpcError> {
    blocking(move || {
        let events: Arc<dyn OrganizeEvents> = Arc::new(TauriOrganizeEvents(app.clone()));
        app.state::<AppState>()
            .organize_plan(&request, &decisions.unwrap_or_default(), events)
    })
    .await
}

#[tauri::command]
pub fn organize_cancel(state: State<'_, AppState>, plan_id: u64) -> Result<(), IpcError> {
    state.organize_cancel(plan_id)
}

/// The icon a pile's update, DLC or demo carries in the clear, for its
/// Organizar row (part C D15): raw PNG bytes (an `ArrayBuffer` in JS), by
/// plan id and item id, never a path; nothing is written.
#[tauri::command]
pub async fn organize_child_thumb(
    app: AppHandle,
    plan_id: u64,
    item_id: usize,
) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        let stored = app.state::<AppState>().organize().get(plan_id)?;
        crate::organize::child_thumb(&stored, item_id).map(tauri::ipc::Response::new)
    })
    .await
}

/// Saves plan `plan_id` as JSON where the user picks; `None` when cancelled.
#[tauri::command]
pub async fn organize_export_plan(
    app: AppHandle,
    plan_id: u64,
) -> Result<Option<String>, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        state.organize().get(plan_id)?;
        let Some(path) = save_path(&app, "coverly-organize-plan.json", ExportFormat::Json)? else {
            return Ok(None);
        };
        state.organize_export_plan(plan_id, &path)?;
        Ok(Some(shown_name(&path)))
    })
    .await
}

/// Applies plan `plan_id` with `decisions` (the backend re-plans from its
/// own survey); progress arrives as `organize-progress`, the end as
/// `organize-changed`. A decided plan writing 10 GB or more, or with huge
/// items, needs `confirm` naming every huge item and at least its bytes,
/// else `large-transfer` with `huge` and `rest` (systems batch 3 D23,
/// adjustments D16). A declined huge item travels as a `decline`
/// decision.
#[tauri::command]
pub async fn organize_apply(
    app: AppHandle,
    plan_id: u64,
    decisions: Vec<coverly_core::organize::Decision>,
    confirm: Option<LargeConfirm>,
) -> Result<OrganizeJobView, IpcError> {
    blocking(move || {
        let events: Arc<dyn OrganizeEvents> = Arc::new(TauriOrganizeEvents(app.clone()));
        app.state::<AppState>()
            .organize_apply(plan_id, &decisions, confirm.as_ref(), events)
    })
    .await
}

/// Continues a paused or interrupted organise job into its journal.
#[tauri::command]
pub async fn organize_resume(app: AppHandle, job: String) -> Result<OrganizeJobView, IpcError> {
    blocking(move || {
        let events: Arc<dyn OrganizeEvents> = Arc::new(TauriOrganizeEvents(app.clone()));
        app.state::<AppState>().organize_resume(&job, events)
    })
    .await
}

/// Stops the running organise apply before its next item.
#[tauri::command]
pub fn organize_cancel_apply(state: State<'_, AppState>) -> Result<(), IpcError> {
    state.organize_cancel_apply()
}

/// Undoes organise job `job`; with `include_later`, the newer jobs that
/// wrote under it too (newest first), else those make it `later-jobs`.
#[tauri::command]
pub async fn organize_undo(
    app: AppHandle,
    job: String,
    include_later: bool,
) -> Result<OrganizeUndoView, IpcError> {
    blocking(move || app.state::<AppState>().organize_undo(&job, include_later)).await
}

/// Duplicates planning and apply progress, and the end of an apply, as
/// Tauri events.
struct TauriDedupeEvents(AppHandle);

impl DedupeEvents for TauriDedupeEvents {
    fn progress(&self, event: DedupeProgressEvent) {
        let _ = self.0.emit(DEDUPE_PROGRESS_EVENT, event);
    }

    fn changed(&self, view: DedupeJobView) {
        let _ = self.0.emit(DEDUPE_CHANGED_EVENT, view);
    }
}

fn dedupe_events(app: &AppHandle) -> Arc<dyn DedupeEvents> {
    Arc::new(TauriDedupeEvents(app.clone()))
}

/// Looks for duplicates in the library at `root`, or in every connected
/// location of the library without one (a dry run), emitting
/// `dedupe-progress`.
#[tauri::command]
pub async fn dedupe_plan(
    app: AppHandle,
    root: Option<String>,
    opts: Option<DedupeRequest>,
) -> Result<DedupePlanView, IpcError> {
    blocking(move || {
        let events = dedupe_events(&app);
        app.state::<AppState>().dedupe_plan(
            root.as_deref().map(Path::new),
            &opts.unwrap_or_default(),
            events,
        )
    })
    .await
}

#[tauri::command]
pub fn dedupe_cancel(state: State<'_, AppState>, plan_id: u64) -> Result<(), IpcError> {
    state.dedupe_cancel(plan_id)
}

/// Plan `plan_id` with other levels, rules or destination (nothing is read
/// again).
#[tauri::command]
pub async fn dedupe_regroup(
    app: AppHandle,
    plan_id: u64,
    opts: DedupeRequest,
) -> Result<DedupePlanView, IpcError> {
    blocking(move || app.state::<AppState>().dedupe_regroup(plan_id, &opts)).await
}

#[tauri::command]
pub async fn dedupe_set_keeper(
    app: AppHandle,
    plan_id: u64,
    group: u64,
    member: usize,
) -> Result<DedupePlanView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .dedupe_set_keeper(plan_id, group, member)
    })
    .await
}

#[tauri::command]
pub async fn dedupe_skip_group(
    app: AppHandle,
    plan_id: u64,
    group: u64,
    skip: bool,
) -> Result<DedupePlanView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .dedupe_skip_group(plan_id, group, skip)
    })
    .await
}

#[tauri::command]
pub async fn dedupe_skip_system(
    app: AppHandle,
    plan_id: u64,
    system: String,
    skip: bool,
) -> Result<DedupePlanView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .dedupe_skip_system(plan_id, &system, skip)
    })
    .await
}

/// Forgets the keepers chosen for `root`, or for the library without one
/// (`systems`, or all); returns how many.
#[tauri::command]
pub async fn dedupe_reset_choices(
    app: AppHandle,
    root: Option<String>,
    systems: Option<Vec<String>>,
) -> Result<usize, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .dedupe_reset_choices(root.as_deref().map(Path::new), systems.as_deref())
    })
    .await
}

/// Sets the extras of plan `plan_id` aside; progress arrives as
/// `dedupe-progress`, the end as `dedupe-changed`. Undo with `organize_undo`.
/// `keepers` are the groups that act on the screen, each with the copy that
/// stays: `dedupe-plan-changed` when the plan has others.
#[tauri::command]
pub async fn dedupe_apply(
    app: AppHandle,
    plan_id: u64,
    keepers: Vec<(u64, usize)>,
) -> Result<DedupeJobView, IpcError> {
    blocking(move || {
        let events = dedupe_events(&app);
        app.state::<AppState>()
            .dedupe_apply(plan_id, &keepers, events)
    })
    .await
}

/// Stops the running duplicates apply between groups.
#[tauri::command]
pub fn dedupe_cancel_apply(state: State<'_, AppState>) -> Result<(), IpcError> {
    state.dedupe_cancel_apply()
}

/// The current (or last) duplicates apply of this app session.
#[tauri::command]
pub fn dedupe_job(state: State<'_, AppState>) -> Option<DedupeJobView> {
    state.dedupe_job()
}

/// Continues a paused or interrupted duplicates job into its journal.
#[tauri::command]
pub async fn dedupe_resume(app: AppHandle, job: String) -> Result<DedupeJobView, IpcError> {
    blocking(move || {
        let events = dedupe_events(&app);
        app.state::<AppState>().dedupe_resume(&job, events)
    })
    .await
}

/// Saves plan `plan_id` as JSON where the user picks; `None` when cancelled.
#[tauri::command]
pub async fn dedupe_export_plan(app: AppHandle, plan_id: u64) -> Result<Option<String>, IpcError> {
    blocking(move || {
        let state = app.state::<AppState>();
        state.dedupe().get(plan_id)?;
        let Some(path) = save_path(&app, "coverly-duplicates-plan.json", ExportFormat::Json)?
        else {
            return Ok(None);
        };
        state.dedupe_export_plan(plan_id, &path)?;
        Ok(Some(shown_name(&path)))
    })
    .await
}

/// The bytes of a duplicate group's cover (`member: None`) or of one copy's
/// own art, offline only; `art-missing` when there is none. The webview
/// names ids only: the path comes from the kept plan and stays inside its
/// library.
#[tauri::command]
pub async fn dedupe_art(
    app: AppHandle,
    plan_id: u64,
    group: u64,
    member: Option<usize>,
    media: Media,
) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .dedupe_art_bytes(plan_id, group, member, media)
            .map(tauri::ipc::Response::new)
    })
    .await
}

/// Shows `path` (a copy, its quarantine folder) in Finder / Explorer / the
/// file manager: only inside the open library, a duplicates plan's
/// library or quarantine, or a kept Organise plan's pile or target. Off the
/// main thread: the file manager call may block on a slow volume.
#[tauri::command]
pub async fn reveal_path(app: AppHandle, path: String) -> Result<(), IpcError> {
    blocking(move || {
        let path = app.state::<AppState>().revealable(Path::new(&path))?;
        app.opener()
            .reveal_item_in_dir(path)
            .map_err(|e| IpcError::Io(e.to_string()))
    })
    .await
}

// ------------------------------------------------------ collections (3.3)

use crate::library::collections::{
    CollectionChange, CollectionPatchIn, CollectionsView, ExportOptions, ExportReportView,
    GameFactsView, ImportPreviewView, ImportTarget, ShelfInput,
};

/// Every collection and the Vitrina's shelves.
#[tauri::command]
pub async fn library_collections(app: AppHandle) -> Result<CollectionsView, IpcError> {
    blocking(move || app.state::<AppState>().library_collections()).await
}

/// The facts smart rules read, by game id.
#[tauri::command]
pub async fn library_game_facts(app: AppHandle) -> Result<GameFactsView, IpcError> {
    blocking(move || app.state::<AppState>().library_game_facts()).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_collection(
    app: AppHandle,
    name: String,
    kind: String,
    rule: Option<serde_json::Value>,
    icon: Option<String>,
    color: Option<String>,
    games: Option<Vec<String>>,
) -> Result<CollectionChange, IpcError> {
    blocking(move || {
        app.state::<AppState>().create_collection(
            &name,
            &kind,
            rule.as_ref(),
            icon,
            color,
            games.unwrap_or_default(),
        )
    })
    .await
}

#[tauri::command]
pub async fn update_collection(
    app: AppHandle,
    id: String,
    patch: CollectionPatchIn,
) -> Result<CollectionChange, IpcError> {
    blocking(move || app.state::<AppState>().update_collection(&id, patch)).await
}

#[tauri::command]
pub async fn delete_collection(app: AppHandle, id: String) -> Result<CollectionChange, IpcError> {
    blocking(move || app.state::<AppState>().delete_collection(&id)).await
}

#[tauri::command]
pub async fn set_collection_members(
    app: AppHandle,
    id: String,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<CollectionChange, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_collection_members(&id, &add, &remove)
    })
    .await
}

#[tauri::command]
pub async fn order_collection(
    app: AppHandle,
    id: String,
    games: Vec<String>,
) -> Result<CollectionChange, IpcError> {
    blocking(move || app.state::<AppState>().order_collection(&id, &games)).await
}

#[tauri::command]
pub async fn order_collections(
    app: AppHandle,
    ids: Vec<String>,
) -> Result<CollectionChange, IpcError> {
    blocking(move || app.state::<AppState>().order_collections(&ids)).await
}

#[tauri::command]
pub async fn convert_collection(
    app: AppHandle,
    id: String,
    games: Vec<String>,
) -> Result<CollectionChange, IpcError> {
    blocking(move || app.state::<AppState>().convert_collection(&id, &games)).await
}

#[tauri::command]
pub async fn set_showcase_shelves(
    app: AppHandle,
    shelves: Vec<ShelfInput>,
) -> Result<CollectionChange, IpcError> {
    blocking(move || app.state::<AppState>().set_showcase_shelves(shelves)).await
}

#[tauri::command]
pub async fn undo_collection_change(
    app: AppHandle,
    undo: i64,
) -> Result<CollectionsView, IpcError> {
    blocking(move || app.state::<AppState>().undo_collection_change(undo)).await
}

#[tauri::command]
pub async fn export_collections(
    app: AppHandle,
    ids: Vec<String>,
    format: String,
    dest: String,
    options: Option<ExportOptions>,
) -> Result<ExportReportView, IpcError> {
    blocking(move || {
        app.state::<AppState>().export_collections(
            &ids,
            &format,
            &dest,
            options.unwrap_or_default(),
        )
    })
    .await
}

/// The files an export would replace; the app asks before replacing.
#[tauri::command]
pub async fn collection_export_conflicts(
    app: AppHandle,
    ids: Vec<String>,
    format: String,
    dest: String,
    options: Option<ExportOptions>,
) -> Result<Vec<String>, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .export_conflicts(&ids, &format, &dest, options.unwrap_or_default())
    })
    .await
}

#[tauri::command]
pub async fn preview_collection_import(
    app: AppHandle,
    path: String,
    format: String,
) -> Result<ImportPreviewView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .preview_collection_import(&path, &format)
    })
    .await
}

#[tauri::command]
pub async fn apply_collection_import(
    app: AppHandle,
    token: String,
    targets: Vec<ImportTarget>,
) -> Result<CollectionChange, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .apply_collection_import(&token, &targets)
    })
    .await
}

/// How many collections hold games of a location (the removal note).
#[tauri::command]
pub async fn location_collection_count(app: AppHandle, id: String) -> Result<usize, IpcError> {
    blocking(move || app.state::<AppState>().location_collection_count(&id)).await
}

// ------------------------------------------- tags, player state (tanda C)

use crate::library::player::{PlayApplyView, PlayPreviewView, PlayerView, VariantsView};
use crate::library::tags::{TagChange, TagView};

/// Every tag, by name.
#[tauri::command]
pub async fn library_tags(app: AppHandle) -> Result<Vec<TagView>, IpcError> {
    blocking(move || app.state::<AppState>().library_tags()).await
}

#[tauri::command]
pub async fn create_tag(app: AppHandle, name: String) -> Result<TagChange, IpcError> {
    blocking(move || app.state::<AppState>().create_tag(&name)).await
}

#[tauri::command]
pub async fn rename_tag(app: AppHandle, id: String, name: String) -> Result<TagChange, IpcError> {
    blocking(move || app.state::<AppState>().rename_tag(&id, &name)).await
}

#[tauri::command]
pub async fn delete_tag(app: AppHandle, id: String) -> Result<TagChange, IpcError> {
    blocking(move || app.state::<AppState>().delete_tag(&id)).await
}

/// Adds tags by name and removes tags by id on every game, as one change.
#[tauri::command]
pub async fn tag_games(
    app: AppHandle,
    games: Vec<String>,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<TagChange, IpcError> {
    blocking(move || app.state::<AppState>().tag_games(&games, &add, &remove)).await
}

#[tauri::command]
pub async fn undo_tag_change(app: AppHandle, undo: i64) -> Result<Vec<TagView>, IpcError> {
    blocking(move || app.state::<AppState>().undo_tag_change(undo)).await
}

/// A game's player state with each field's source.
#[tauri::command]
pub async fn game_player(app: AppHandle, game: String) -> Result<PlayerView, IpcError> {
    blocking(move || app.state::<AppState>().game_player(&game)).await
}

/// `mode`: `set` (with `value`), `clear` or `revert`.
#[tauri::command]
pub async fn set_player_field(
    app: AppHandle,
    game: String,
    field: String,
    value: Option<serde_json::Value>,
    mode: String,
) -> Result<PlayerView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_player_field(&game, &field, value.as_ref(), &mode)
    })
    .await
}

/// A game's variant labels with their source.
#[tauri::command]
pub async fn game_variants(app: AppHandle, game: String) -> Result<VariantsView, IpcError> {
    blocking(move || app.state::<AppState>().game_variants(&game)).await
}

/// The person's variant list; `null` goes back to the sources.
#[tauri::command]
pub async fn set_game_variants(
    app: AppHandle,
    game: String,
    variants: Option<Vec<String>>,
) -> Result<VariantsView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .set_game_variants(&game, variants.as_deref())
    })
    .await
}

/// Reads play data from RetroArch or ES-DE and matches it; writes nothing.
#[tauri::command]
pub async fn preview_play_import(
    app: AppHandle,
    kind: String,
    path: String,
    utc_offset_minutes: i32,
) -> Result<PlayPreviewView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .preview_play_import(&kind, &path, utc_offset_minutes)
    })
    .await
}

#[tauri::command]
pub async fn apply_play_import(
    app: AppHandle,
    token: String,
    exclude: Vec<String>,
    include: Vec<String>,
) -> Result<PlayApplyView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .apply_play_import(&token, &exclude, &include)
    })
    .await
}

#[tauri::command]
pub async fn undo_play_import(app: AppHandle, undo: i64) -> Result<(), IpcError> {
    blocking(move || app.state::<AppState>().undo_play_import(undo)).await
}

// ---------------------------------------------------------------- tanda D

use crate::library::achievements::{AchievementsView, RaConnected};

/// «Guardar y probar» of RetroAchievements; `user` and `key` are never
/// logged and the typed name is never stored.
#[tauri::command]
pub async fn ra_connect(
    app: AppHandle,
    user: String,
    key: String,
) -> Result<RaConnected, IpcError> {
    blocking(move || app.state::<AppState>().ra_connect(&user, &key)).await
}

/// The sheet's «Logros» block (no request).
#[tauri::command]
pub async fn game_achievements(app: AppHandle, game: String) -> Result<AchievementsView, IpcError> {
    blocking(move || app.state::<AppState>().game_achievements(&game)).await
}

/// «Actualizar logros» on one game.
#[tauri::command]
pub async fn refresh_achievements(
    app: AppHandle,
    game: String,
) -> Result<AchievementsView, IpcError> {
    blocking(move || app.state::<AppState>().refresh_achievements(&game)).await
}

use crate::library::integrity::{
    CheckDoneEvent, CheckEvents, CheckProgressEvent, CheckStarted, IntegrityView, ScopeArg,
    CHECK_DONE_EVENT, CHECK_PROGRESS_EVENT,
};

/// A library check's progress and end as Tauri events.
struct TauriCheckEvents(AppHandle);

impl CheckEvents for TauriCheckEvents {
    fn progress(&self, event: CheckProgressEvent) {
        let _ = self.0.emit(CHECK_PROGRESS_EVENT, event);
    }

    fn done(&self, event: CheckDoneEvent) {
        let _ = self.0.emit(CHECK_DONE_EVENT, event);
    }
}

/// «Comprobar la biblioteca»: `library-check-progress` while it runs,
/// `library-check-done` at the end.
#[tauri::command]
pub async fn start_library_check(
    app: AppHandle,
    scope: ScopeArg,
    integrity: bool,
    ra: bool,
    download_dats: bool,
) -> Result<CheckStarted, IpcError> {
    blocking(move || {
        let events = Arc::new(TauriCheckEvents(app.clone()));
        app.state::<AppState>()
            .start_library_check(scope, integrity, ra, download_dats, events)
    })
    .await
}

#[tauri::command]
pub fn cancel_library_check(state: State<'_, AppState>, task: u64) {
    state.cancel_library_check(task);
}

/// The webview event after a scan's background pass over achievements.
pub const ACHIEVEMENTS_EVENT: &str = "library-achievements-changed";

/// Something was seen of a service (no payload: ask for its status).
pub const INTEGRATIONS_EVENT: &str = "integrations-changed";

/// The image of one badge the sheet shows (only RetroAchievements' own
/// badge URLs, only while badges are on).
#[tauri::command]
pub async fn achievement_badge(
    app: AppHandle,
    url: String,
) -> Result<tauri::ipc::Response, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .achievement_badge(&url)
            .map(tauri::ipc::Response::new)
    })
    .await
}

/// The sheet's «Integridad» block.
#[tauri::command]
pub async fn game_integrity(app: AppHandle, game: String) -> Result<IntegrityView, IpcError> {
    blocking(move || app.state::<AppState>().game_integrity(&game)).await
}

use crate::library::export::{ImportAppliedView, LibraryExportView, LibraryImportPreviewView};
use coverly_core::library::export::ExportParts;

/// About how many bytes «Exportar biblioteca…» would write.
#[tauri::command]
pub async fn library_export_size(
    app: AppHandle,
    with_art: bool,
    with_devices: bool,
) -> Result<u64, IpcError> {
    let parts = ExportParts {
        art: with_art,
        devices: with_devices,
    };
    blocking(move || app.state::<AppState>().library_export_size(parts)).await
}

/// «Exportar biblioteca…»: the save dialog (which asks before replacing a
/// file), then the export; `null` when the dialog is cancelled.
#[tauri::command]
pub async fn export_library(
    app: AppHandle,
    with_art: bool,
    with_devices: bool,
) -> Result<Option<LibraryExportView>, IpcError> {
    let parts = ExportParts {
        art: with_art,
        devices: with_devices,
    };
    blocking(move || {
        let state = app.state::<AppState>();
        let name = state.library_export_name()?;
        let ext = coverly_core::library::export::EXPORT_EXT;
        let Some(file) = app
            .dialog()
            .file()
            .set_file_name(&name)
            .add_filter("Coverly", &[ext])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let picked = file.into_path().map_err(|e| IpcError::Io(e.to_string()))?;
        let (dest, overwrite) = crate::library::export::export_dest(picked);
        state.export_library(&dest, parts, overwrite).map(Some)
    })
    .await
}

/// «Importar biblioteca…»: checks the file picked and gives its preview.
#[tauri::command]
pub async fn inspect_library_import(
    app: AppHandle,
    path: String,
) -> Result<LibraryImportPreviewView, IpcError> {
    blocking(move || {
        app.state::<AppState>()
            .inspect_library_import(Path::new(&path))
    })
    .await
}

#[tauri::command]
pub async fn apply_library_import(
    app: AppHandle,
    token: String,
) -> Result<ImportAppliedView, IpcError> {
    blocking(move || app.state::<AppState>().apply_library_import(&token)).await
}

/// «Deshacer» of the last import of this session.
#[tauri::command]
pub async fn undo_library_import(app: AppHandle) -> Result<LibraryHomeView, IpcError> {
    blocking(move || app.state::<AppState>().undo_library_import()).await
}
