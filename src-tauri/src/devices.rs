//! Devices (devices spec): the user's consoles and cards, their reads and
//! their comparison with the library. Nothing is written on a device but
//! Coverly's own file, when the user compares. What the user answers about a
//! card, and since when it is connected, live here in memory only.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use coverly_core::cache::{Cache, CACHE_FILE};
use coverly_core::dedupe::source::{CacheDats, DatLookup, NoDats};
use coverly_core::devices::card_file::{
    delete_card_file, look_at_card_file, update_card_file, CardState, How, WriteEnv,
};
use coverly_core::devices::card_store::{peek, CardFileError};
use coverly_core::devices::choice::{pick_games, GameAnswer, Picked};
use coverly_core::devices::detect::{device_profiles, places_for, probe, Marker, ProfileGuess};
use coverly_core::devices::gather::{gather_evidence, Again, Passed};
use coverly_core::devices::identity::{alike, note_clones, resolve_storage, Answers, StorageMatch};
use coverly_core::devices::kept::{
    confirm_answer, is_unconfirmed, restore_sure, store_read, undo_answer, Stored,
};
use coverly_core::devices::pairs::{check_game, pair_by_hand, pair_games};
use coverly_core::devices::places::{check_copy_place, check_place, looks_like_library};
use coverly_core::devices::read::{look_at, read_storage, ReadEnv, ReadStep};
use coverly_core::devices::space::Versions;
use coverly_core::devices::store::{DevicePatch, NewDevice, SystemPatch};
use coverly_core::devices::twins::read_twins;
use coverly_core::devices::view::{
    decide_games, device_of_game, device_rows, outcome, pick_filter, pick_seen, Decide, Decided,
    Decision, DeviceRows, RowsQuery, Shown,
};
use coverly_core::devices::{
    AskWhy, CardWant, Device, DeviceError, DeviceStorage, NotAllowedWhy, Place, PlaceRole, Question,
};
use coverly_core::library::roots::is_within;
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::{shown_path, MountedVolume, VolumeResolver};
use serde::{Deserialize, Serialize};

use crate::device_copy::{Copying, DeviceCopyView, DeviceJobCard};
use crate::device_follow::Following;
use crate::error::IpcError;
use crate::library_db::now_unix;
use crate::locations::StateHost;
use crate::state::AppState;

/// Payload: a [`DevicesView`].
pub const DEVICES_EVENT: &str = "devices";
/// Payload: a [`DeviceReadEvent`].
pub const DEVICE_READ_EVENT: &str = "device-read";
/// Payload: a [`DeviceCopyView`].
pub const DEVICE_COPY_EVENT: &str = "device-copy";

/// The table learns what the background read found this often.
const ROUND: Duration = Duration::from_secs(10);
/// Progress events, at most this often.
pub(crate) const EVERY: Duration = Duration::from_millis(100);
/// A read looks this often whether a job of the library ended.
const WAIT: Duration = Duration::from_millis(200);
/// Rows in one page, at most.
pub(crate) const PAGE: usize = 500;
/// How long a read is waited for, after it was told to stop.
const REST: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DevicesView {
    pub devices: Vec<DeviceCard>,
    /// Connected and not added yet, the ones with games first.
    pub volumes: Vec<DeviceVolume>,
    /// It changes when a followed collection may hold other games: the
    /// table that is open is to be asked for again.
    pub looks: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeviceState {
    Connected,
    Offline,
    NeedsAnswer,
    Reading,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DeviceCard {
    pub id: String,
    pub nickname: String,
    pub icon: String,
    pub profile_id: String,
    pub state: DeviceState,
    pub path: Option<String>,
    pub games: usize,
    pub free: Option<u64>,
    pub total: Option<u64>,
    pub last_read_at: Option<i64>,
    pub connected_since: Option<i64>,
    /// What is shown was read after an answer that is not confirmed.
    pub answered: bool,
    pub question: Option<QuestionView>,
    pub unknown_folders: Vec<String>,
    /// Links its last read went past: games may be behind them.
    pub skipped_links: Vec<String>,
    /// Files whose content its last read could not learn, from the card.
    pub unread_files: Vec<String>,
    /// The same of the library, from its location.
    pub unread_library: Vec<String>,
    /// Why its last read did not end.
    pub problem: Option<IpcError>,
    pub places: Vec<PlaceView>,
    /// What the user corrected per system.
    pub systems: Vec<SystemPatch>,
    pub card_file: CardFileView,
    /// A copy to it that stopped before its end.
    pub job: Option<DeviceJobCard>,
    /// Games of the last copy, if what the card has of them is not what was
    /// written.
    pub not_kept: Vec<String>,
}

/// Coverly's own file on a card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CardFileView {
    pub want: CardWant,
    /// None: it is not connected.
    pub state: Option<CardState>,
    pub written_at: Option<i64>,
    pub bytes: Option<u64>,
    /// Of its last write: `full`, `read-only` or `failed`.
    pub problem: Option<String>,
    /// After an answer: three games that are on it, to confirm which card
    /// it is before writing.
    pub examples: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CardFileAction {
    /// It is wanted, and written after a read.
    Create,
    Update,
    Delete,
    /// It is not wanted; the one there stays.
    Off,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceVolume {
    pub path: String,
    pub label: String,
    pub total: Option<u64>,
    pub profile_id: Option<String>,
    pub boot: bool,
    pub games_first: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProfileChoice {
    pub id: String,
    pub name: String,
    /// The console somebody tried it on.
    pub tried: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceView {
    pub role: String,
    pub emulator: String,
    pub rel_path: String,
}

/// A folder that may be added as a device.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProbeView {
    pub path: String,
    /// The one proposed.
    pub name: String,
    /// The frontend, or the ones it may be; empty when it cannot be told.
    pub profile_ids: Vec<String>,
    pub because: Vec<Marker>,
    pub choices: Vec<ProfileChoice>,
    pub boot: bool,
    pub places: Vec<PlaceView>,
    pub games: usize,
    pub systems: usize,
    pub unknown_folders: Vec<String>,
    /// Devices with the same frontend.
    pub same_profile: usize,
    /// Why it cannot be added: `library`, `added`, `same-id` (it may be a
    /// copy), or a reason of the folder.
    pub refused: Option<String>,
    /// The device it is, or whose games it has.
    pub same_as: Option<String>,
    pub looks_like_library: bool,
    /// It was in an Android device.
    pub android: bool,
    /// What it has where Coverly's own file goes.
    pub card_file: CardState,
    pub read_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct QuestionView {
    pub why: String,
    pub path: String,
    pub found: Option<usize>,
    pub sample: Option<usize>,
    pub options: Vec<QuestionOption>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct QuestionOption {
    pub device_id: String,
    pub nickname: String,
    pub last_seen_at: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AddDevice {
    pub path: String,
    pub nickname: String,
    pub icon: String,
    pub profile_id: String,
    pub places: Vec<PlaceView>,
    pub systems: Vec<SystemPatch>,
    /// «Es una copia de otra tarjeta».
    pub is_copy: bool,
    /// «No es la biblioteca».
    pub other_folder: bool,
    /// «Es otra»: it has the games of a known one.
    pub other_card: bool,
    /// Keep Coverly's own file on the card.
    pub card_file: bool,
}

/// What changes in a device; what is missing stays.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct DeviceChange {
    pub nickname: Option<String>,
    pub icon: Option<String>,
    pub profile_id: Option<String>,
    pub places: Vec<PlaceView>,
    pub systems: Vec<SystemPatch>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Answer {
    ItIs,
    ItIsAnother,
    /// «No era esta tarjeta».
    ItWasNot,
    /// «Sí, es esta».
    Confirm,
    AcceptMissing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Step {
    /// A job of the library has to end first.
    Waiting,
    Listing,
    Games,
    /// The table can be used; what each file is, is being learned.
    Contents,
    /// One game, read whole: `done` and `total` are bytes.
    Checking,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DeviceReadEvent {
    pub id: String,
    pub step: Step,
    /// The folder of [`Step::Games`].
    pub system: Option<String>,
    pub done: u64,
    pub total: u64,
    pub finished: bool,
    pub error: Option<IpcError>,
}

/// Tells the webview. It is called from the thread that reads.
pub trait DeviceEvents: Send + Sync {
    fn devices(&self, view: DevicesView);
    fn read(&self, event: DeviceReadEvent);
    /// A copy to a device, or its undo: how it goes, and its end.
    fn copy(&self, view: DeviceCopyView);
}

/// A card that is there, and since when.
#[derive(Clone)]
struct Connection {
    path: PathBuf,
    since: i64,
    /// One per connection: which files are looked at again.
    seed: u64,
}

#[derive(Clone, PartialEq)]
pub(crate) enum Work {
    Read { all: bool },
    Check { game: String },
}

struct Task {
    device: String,
    work: Work,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
pub(crate) struct Inner {
    answers: Answers,
    connected: HashMap<String, Connection>,
    queue: VecDeque<Task>,
    current: Option<(String, Work, Arc<AtomicBool>)>,
    working: bool,
    problems: HashMap<String, IpcError>,
    /// Of the card, and of the library.
    unread: HashMap<String, (Vec<String>, Vec<String>)>,
    accept_missing: HashSet<String>,
    /// The cards whose file is written when their read ends, because the
    /// user asked for that read.
    write_after: HashMap<String, How>,
    /// Why the file of a card was not written the last time.
    card_problems: HashMap<String, &'static str>,
    /// What a card did not keep of its last copy, by its games.
    pub(crate) not_kept: HashMap<String, NotKept>,
}

/// What a card has of a copy, and is not what was written.
pub(crate) struct NotKept {
    pub job: String,
    /// Their titles.
    pub games: Vec<String>,
}

/// What the app keeps about devices while it is open.
#[derive(Default)]
pub(crate) struct Devices {
    inner: Mutex<Inner>,
    /// Held while the file of a card is written or deleted.
    card: Mutex<()>,
    pub(crate) following: Following,
    pub(crate) copying: Copying,
    /// The table of all of them.
    pub(crate) overview: crate::devices_overview::Kept,
}

impl Devices {
    pub(crate) fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_card(&self) -> MutexGuard<'_, ()> {
        self.card.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn answers(&self) -> Answers {
        self.lock().answers.clone()
    }

    /// Another library is there, whose devices may have the same ids: what
    /// was said of the ones of before is not said of them.
    pub(crate) fn other_library(&self) {
        let mut inner = self.lock();
        // Its thread, if there is one, ends by itself.
        *inner = Inner {
            current: inner.current.take(),
            working: inner.working,
            ..Inner::default()
        };
    }

    /// Ends the reads before another library takes the place of this one:
    /// none of them may have its database open then.
    pub(crate) fn rest(&self) -> Result<(), IpcError> {
        if self.copying.is_running() {
            return Err(IpcError::JobRunning);
        }
        {
            let mut inner = self.lock();
            inner.queue.clear();
            inner.write_after.clear();
            if let Some((_, _, cancel)) = &inner.current {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        let until = Instant::now() + REST;
        while self.lock().working {
            if Instant::now() > until {
                return Err(IpcError::JobRunning);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    /// The user said that the card at `path` is `storage`, to write on it.
    pub(crate) fn confirm(
        &self,
        db: &LibraryDb,
        r: &dyn VolumeResolver,
        path: &Path,
        storage: &DeviceStorage,
    ) -> Result<(), DeviceError> {
        let mut inner = self.lock();
        inner.answers.confirm(r, path, storage);
        let mut answers = inner.answers.clone();
        answers.settle(db, r, &storage.id)?;
        inner.answers = answers;
        Ok(())
    }
}

impl Inner {
    /// Of its connection now.
    pub(crate) fn seed(&self, id: &str) -> u64 {
        self.connected.get(id).map_or(0, |c| c.seed)
    }

    pub(crate) fn since(&self, id: &str) -> Option<i64> {
        self.connected.get(id).map(|c| c.since)
    }

    /// Whether the thread of the reads is at `id`.
    pub(crate) fn is_at(&self, id: &str) -> bool {
        self.current.iter().any(|(d, ..)| d == id)
    }

    /// Games are missing and the user has not said that they are.
    pub(crate) fn many_missing(&self, id: &str) -> Option<IpcError> {
        let many = |e: &&IpcError| matches!(e, IpcError::DeviceManyMissing { .. });
        self.problems.get(id).filter(many).cloned()
    }

    pub(crate) fn is_reading(&self, id: &str) -> bool {
        (self.current.iter()).any(|(d, w, _)| d == id && matches!(w, Work::Read { .. }))
            || self.queue.iter().any(|t| t.device == id)
    }

    /// Stops what is done or waits for `id`.
    pub(crate) fn stop(&mut self, id: &str) {
        self.write_after.remove(id);
        self.queue.retain(|t| t.device != id);
        if let Some((_, _, cancel)) = self.current.iter().find(|(d, ..)| d == id) {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl From<DeviceError> for IpcError {
    fn from(e: DeviceError) -> IpcError {
        match e {
            DeviceError::NotFound => IpcError::BadRequest("unknown device or game".into()),
            DeviceError::NotConnected => IpcError::DeviceNotConnected,
            DeviceError::ListLost => IpcError::DeviceListLost,
            DeviceError::LaterJobs { jobs } => IpcError::LaterJobs(jobs.join(", ")),
            DeviceError::NoSpace { needed, free, .. } => {
                IpcError::NoSpace(format!("{needed}/{free}"))
            }
            e @ DeviceError::Ended { .. } => IpcError::BadRequest(e.to_string()),
            DeviceError::WasUndoing { .. } => IpcError::DeviceWasUndoing,
            DeviceError::NeedsAnswer(_) | DeviceError::AskAgain => IpcError::DeviceNeedsAnswer,
            DeviceError::NotTheSame | DeviceError::Changed | DeviceError::NotDoneHere { .. } => {
                IpcError::DeviceChanged
            }
            DeviceError::Incomplete { folders, links } => {
                IpcError::DeviceIncomplete { folders, links }
            }
            DeviceError::IsLibrary | DeviceError::LooksLikeLibrary { .. } => {
                IpcError::DeviceIsLibrary
            }
            DeviceError::NotAllowed(why) => IpcError::DeviceNotAllowed {
                why: refusal(&why).into(),
            },
            DeviceError::ReadOnly => IpcError::DeviceReadOnly,
            DeviceError::BadName => IpcError::BadRequest("the name is empty or too long".into()),
            DeviceError::NameTaken => IpcError::DeviceTemplateExists,
            DeviceError::NoTemplate => IpcError::BadRequest("unknown template".into()),
            DeviceError::BadProfile => IpcError::BadRequest("unknown frontend".into()),
            DeviceError::BadFolder(folder) => IpcError::DeviceBadFolder { folder },
            DeviceError::BadChoice | DeviceError::NotOffered { .. } => {
                IpcError::BadRequest("that cannot be chosen".into())
            }
            DeviceError::ChoiceChanged => IpcError::DeviceChoiceChanged,
            DeviceError::Working => IpcError::JobRunning,
            DeviceError::Busy { .. } => IpcError::DeviceJobWaiting,
            DeviceError::Journal(e) => e.into(),
            DeviceError::Cancelled => IpcError::Cancelled,
            DeviceError::Db(e) => e.into(),
            DeviceError::Io(e) => IpcError::Io(e.to_string()),
        }
    }
}

impl From<CardFileError> for IpcError {
    fn from(e: CardFileError) -> IpcError {
        match e {
            CardFileError::Left => IpcError::DeviceNotConnected,
            CardFileError::Unconfirmed => IpcError::DeviceNeedsAnswer,
            e => IpcError::DeviceCardFile {
                why: card_problem(e).unwrap_or("failed").into(),
            },
        }
    }
}

/// What is told of a file that was not written. None: there is nothing to
/// tell, or its state says it.
fn card_problem(e: CardFileError) -> Option<&'static str> {
    match e {
        CardFileError::Off | CardFileError::Gone | CardFileError::Unconfirmed => None,
        CardFileError::Foreign | CardFileError::Newer => None,
        CardFileError::Full => Some("full"),
        CardFileError::ReadOnly => Some("read-only"),
        CardFileError::Left
        | CardFileError::Moved
        | CardFileError::NotAllowed
        | CardFileError::Failed => Some("failed"),
    }
}

fn refusal(why: &NotAllowedWhy) -> &'static str {
    match why {
        NotAllowedWhy::NotAFolder => "not-a-folder",
        NotAllowedWhy::SystemRoot => "system-root",
        NotAllowedWhy::Home => "home",
        NotAllowedWhy::AppDir => "app-dir",
        NotAllowedWhy::Boot => "boot",
        NotAllowedWhy::OtherDevice { .. } => "same-id",
    }
}

/// The code of an error, for the log: never a name of a folder.
pub(crate) fn code(e: &IpcError) -> String {
    let json = serde_json::to_value(e).unwrap_or_default();
    json["code"].as_str().unwrap_or("io").to_string()
}

fn place(view: &PlaceView, proposed: &[Place]) -> Result<Place, IpcError> {
    let role = PlaceRole::parse(&view.role)
        .ok_or_else(|| IpcError::BadRequest("unknown place of a device".into()))?;
    let as_proposed = (proposed.iter())
        .any(|p| p.role == role && p.emulator == view.emulator && p.rel_path == view.rel_path);
    Ok(Place {
        role,
        emulator: view.emulator.clone(),
        rel_path: view.rel_path.clone(),
        by_user: !as_proposed,
    })
}

/// The ones that the user has not said since the last read.
fn unknown_folders(storage: &DeviceStorage, systems: &[SystemPatch]) -> Vec<String> {
    let said = |f: &String| systems.iter().any(|s| s.folder.as_ref() == Some(f));
    (storage.unknown_folders.iter().flatten())
        .filter(|f| !said(f))
        .cloned()
        .collect()
}

fn place_views(places: &[Place]) -> Vec<PlaceView> {
    (places.iter())
        .map(|p| PlaceView {
            role: p.role.as_str().into(),
            emulator: p.emulator.clone(),
            rel_path: p.rel_path.clone(),
        })
        .collect()
}

pub(crate) fn storage(device: &Device) -> Result<&DeviceStorage, IpcError> {
    (device.storages.first()).ok_or_else(|| DeviceError::NotFound.into())
}

/// Which games go on a device, or stop going.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct PickGames {
    /// Without a filter.
    pub games: Vec<String>,
    pub filter: Option<PickFilter>,
    /// The filter that is ticked while `games` are named.
    pub seen: Option<PickFilter>,
    pub take: bool,
    pub answer: GameAnswer,
}

/// Every game of a filter, in all its pages.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PickFilter {
    pub query: RowsQuery,
    /// Of the page the user was looking at.
    pub stamp: String,
    /// The games that were left out by hand.
    #[serde(default)]
    pub except: Vec<String>,
}

/// What the user says of the games to decide that are named, or of every one
/// of a filter.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DecideGames {
    #[serde(default)]
    pub games: Vec<String>,
    #[serde(default)]
    pub filter: Option<PickFilter>,
    /// As in [`PickGames`].
    #[serde(default)]
    pub seen: Option<PickFilter>,
    pub decision: Decision,
}

impl PickFilter {
    /// With what is not in the database.
    fn with(mut self, base: &RowsQuery) -> Self {
        self.query.versions = base.versions.clone();
        self.query.followed = base.followed.clone();
        self
    }

    fn shown(&self) -> Shown<'_> {
        Shown {
            query: &self.query,
            stamp: &self.stamp,
            except: &self.except,
        }
    }
}

impl AppState {
    /// The devices and the cards that could be added. Without a library
    /// there are only cards.
    pub fn list_devices(&self) -> Result<DevicesView, IpcError> {
        let r = self.resolver();
        let mounted = r.mounted();
        let db = self.open_library_db()?;
        let mut view = DevicesView {
            looks: self.devices.following.looks(),
            ..DevicesView::default()
        };
        let mut taken: Vec<PathBuf> = Vec::new();
        if let Some(db) = &db {
            for device in db.devices()? {
                let (card, at) = self.device_card(db, &device)?;
                taken.extend(at);
                view.devices.push(card);
            }
            taken.extend(db.roots(&*r)?.into_iter().filter_map(|l| l.path));
        }
        let own = self.forbidden_dirs();
        taken.extend(own.home);
        taken.extend(own.app);
        for m in &mounted {
            let used = taken.iter().any(|p| is_within(p, &m.mount));
            if !used {
                view.volumes.extend(volume(&*r, m));
            }
        }
        view.volumes
            .sort_by_key(|v| (!v.games_first, v.label.to_lowercase(), v.path.clone()));
        Ok(view)
    }

    /// A device, and where the card is that is or may be it.
    fn device_card(
        &self,
        db: &LibraryDb,
        device: &Device,
    ) -> Result<(DeviceCard, Option<PathBuf>), IpcError> {
        let storage = storage(device)?;
        let answers = self.devices.answers();
        let found = resolve_storage(db, &*self.resolver(), &storage.id, &answers)?;
        let look = match &found {
            StorageMatch::Sure { path, .. } => Some(look_at_card_file(path, storage)),
            _ => None,
        };
        let job = self.waiting_job(&storage.id)?;
        let inner = self.devices.lock();
        // One recognised by itself is not the one of an answer.
        let by_itself = matches!(
            found,
            StorageMatch::Sure {
                answered: false,
                ..
            }
        );
        let (unread_files, unread_library) =
            inner.unread.get(&device.id).cloned().unwrap_or_default();
        let (state, path, question) = match found {
            StorageMatch::Sure { path, .. } if inner.is_reading(&device.id) => {
                (DeviceState::Reading, Some(path), None)
            }
            StorageMatch::Sure { path, .. } => (DeviceState::Connected, Some(path), None),
            StorageMatch::Ask(q) => {
                let question = question_view(db, &q)?;
                (DeviceState::NeedsAnswer, Some(q.path), Some(question))
            }
            StorageMatch::Offline => (DeviceState::Offline, None, None),
        };
        let connected = path.is_some() && question.is_none();
        let answered = !by_itself && is_unconfirmed(db, &storage.id)?;
        let card_file = CardFileView {
            want: storage.card_want,
            state: look.map(|l| l.state),
            written_at: look.and_then(|l| l.written_at),
            bytes: look.map(|l| l.bytes),
            problem: (inner.card_problems.get(&device.id)).map(|p| p.to_string()),
            examples: if answered && connected {
                db.device_game_titles(&device.id, 3)?
            } else {
                Vec::new()
            },
        };
        let systems = db.device_systems(&device.id)?;
        let card = DeviceCard {
            id: device.id.clone(),
            nickname: device.nickname.clone(),
            icon: device.icon.clone(),
            profile_id: device.profile_id.clone(),
            state,
            path: path.as_ref().map(|p| p.display().to_string()),
            games: db.device_game_count(&device.id)?,
            free: storage.disk_free,
            total: storage.disk_total,
            last_read_at: storage.last_read_at,
            connected_since: (inner.connected.get(&device.id))
                .filter(|_| connected)
                .map(|c| c.since),
            answered,
            question,
            unknown_folders: unknown_folders(storage, &systems),
            skipped_links: storage.skipped_links.clone(),
            unread_files,
            unread_library,
            problem: inner.problems.get(&device.id).cloned(),
            places: place_views(&db.device_places(&storage.id)?),
            systems,
            card_file,
            job,
            not_kept: (inner.not_kept.get(&device.id)).map_or(vec![], |bad| bad.games.clone()),
        };
        Ok((card, path))
    }

    /// Looks at a folder that may be added: its names, and how many games
    /// it has. `profile_id` and `systems` are what the user chose.
    pub fn probe_device(
        &self,
        path: &str,
        profile_id: Option<String>,
        places: Vec<PlaceView>,
        systems: Vec<SystemPatch>,
    ) -> Result<ProbeView, IpcError> {
        let (db, _) = self.require_library_db()?;
        let r = self.resolver();
        let mut view = ProbeView {
            path: path.to_string(),
            name: String::new(),
            profile_ids: Vec::new(),
            because: Vec::new(),
            choices: (device_profiles().into_iter())
                .map(|p| ProfileChoice {
                    id: p.profile.id,
                    name: p.profile.name,
                    tried: p.tried.map(str::to_string),
                })
                .collect(),
            boot: false,
            places: Vec::new(),
            games: 0,
            systems: 0,
            unknown_folders: Vec::new(),
            same_profile: 0,
            refused: None,
            same_as: None,
            looks_like_library: false,
            android: false,
            card_file: CardState::Absent,
            read_only: false,
        };
        let forbidden = self.forbidden_dirs();
        let checked = match check_place(&db, &*r, &forbidden, Path::new(path)) {
            Ok(checked) => checked,
            Err(DeviceError::IsLibrary) => {
                view.refused = Some("library".into());
                return Ok(view);
            }
            Err(DeviceError::NotAllowed(NotAllowedWhy::OtherDevice { device_id })) => {
                let known = db.device(&device_id)?;
                let answers = self.devices.answers();
                let here = resolve_storage(&db, &*r, &storage(&known)?.id, &answers)?;
                let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.into());
                let added = matches!(&here, StorageMatch::Sure { path, .. } if *path == real);
                view.same_as = Some(device_id);
                view.refused = Some(if added { "added" } else { "same-id" }.into());
                if added {
                    return Ok(view);
                }
                check_copy_place(&db, &*r, &forbidden, Path::new(path))?
            }
            Err(DeviceError::NotAllowed(why)) => {
                view.refused = Some(refusal(&why).into());
                return Ok(view);
            }
            Err(e) => return Err(e.into()),
        };
        let probe = probe(&checked.real, checked.identity.label.as_deref())
            .map_err(|e| IpcError::Unreadable(e.to_string()))?;
        view.boot = probe.boot;
        view.android = probe.android;
        view.card_file = peek(&checked.real).state.into();
        view.read_only = r.read_only(&checked.real) == Some(true);
        match (&profile_id, &probe.guess) {
            (Some(id), _) => view.profile_ids = vec![id.clone()],
            (None, ProfileGuess::Sure { profile_id, .. }) => {
                view.profile_ids = vec![profile_id.clone()];
            }
            (None, ProfileGuess::Several(all)) => {
                view.profile_ids = all.iter().map(|(id, _)| id.clone()).collect();
            }
            (None, ProfileGuess::Unknown) => {}
        }
        view.because = match &probe.guess {
            ProfileGuess::Sure { because, .. } => vec![*because],
            ProfileGuess::Several(all) => all.iter().map(|(_, m)| *m).collect(),
            ProfileGuess::Unknown => Vec::new(),
        };
        let chosen = view.profile_ids.first().cloned();
        let proposed = match &chosen {
            Some(id) => {
                places_for(&checked.real, id).map_err(|e| IpcError::Unreadable(e.to_string()))?
            }
            None => probe.places,
        };
        let mut all = proposed.clone();
        for given in &places {
            let given = place(given, &proposed)?;
            all.retain(|p| (p.role, &p.emulator) != (given.role, &given.emulator));
            all.push(given);
        }
        view.places = place_views(&all);
        let devices = db.devices()?;
        if let [id] = &view.profile_ids[..] {
            view.same_profile = devices.iter().filter(|d| d.profile_id == *id).count();
        }
        let choice = (view.choices.iter()).find(|c| Some(&c.id) == chosen.as_ref());
        view.name = choice.map_or_else(String::new, |c| c.name.clone());
        let roms = (all.iter().find(|p| p.role == PlaceRole::Roms))
            .map_or(String::new(), |p| p.rel_path.clone());
        view.looks_like_library = looks_like_library(&db, &*r, &checked.real, &roms)?.is_some();
        if view.same_as.is_none() {
            view.same_as = alike(&db, &checked.real)?.into_iter().next();
        }
        // With no frontend chosen, the names any of them may have.
        let look = look_at(
            &checked.real,
            chosen.as_deref().unwrap_or("batocera"),
            &all,
            &systems,
            &SystemDb::builtin(),
            &AtomicBool::new(false),
        );
        match look {
            Ok(look) => {
                view.games = look.games;
                view.systems = look.systems;
                view.unknown_folders = look.unknown_folders;
            }
            // Its read will say which folders.
            Err(DeviceError::Incomplete { .. }) => {}
            Err(e) => return Err(e.into()),
        }
        Ok(view)
    }

    /// Adds a device and says its card is this one.
    fn store_device(&self, new: &AddDevice) -> Result<String, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        let r = self.resolver();
        let check = if new.is_copy {
            check_copy_place
        } else {
            check_place
        };
        let checked = check(&db, &*r, &self.forbidden_dirs(), Path::new(&new.path))?;
        let proposed = places_for(&checked.real, &new.profile_id)
            .map_err(|e| IpcError::Unreadable(e.to_string()))?;
        let places = (new.places.iter())
            .map(|p| place(p, &proposed))
            .collect::<Result<Vec<_>, _>>()?;
        let roms =
            (places.iter().find(|p| p.role == PlaceRole::Roms)).map_or("", |p| p.rel_path.as_str());
        if !new.other_folder && looks_like_library(&db, &*r, &checked.real, roms)?.is_some() {
            return Err(IpcError::DeviceNeedsAnswer);
        }
        if !new.other_card && !new.is_copy && !alike(&db, &checked.real)?.is_empty() {
            return Err(IpcError::DeviceNeedsAnswer);
        }
        let real = checked.real.clone();
        let added = db.add_device(
            &NewDevice {
                place: checked,
                nickname: new.nickname.clone(),
                icon: new.icon.clone(),
                profile_id: new.profile_id.clone(),
                places,
                systems: new.systems.clone(),
                apart_ok: new.other_folder,
                is_copy: new.is_copy,
                card_want: match new.card_file {
                    true => CardWant::On,
                    false => CardWant::Off,
                },
            },
            now_unix(),
        )?;
        let mut inner = self.devices.lock();
        let stored = storage(&added)?;
        // They pointed at this very card.
        inner.answers.say(&*r, &real, stored);
        inner.answers.confirm(&*r, &real, stored);
        inner.connected.insert(added.id.clone(), connection(real));
        if new.card_file {
            inner.write_after.insert(added.id.clone(), How::Create);
        }
        log::info!("device {} added", added.id);
        Ok(added.id)
    }

    fn change_device(&self, id: &str, change: DeviceChange) -> Result<bool, IpcError> {
        self.not_copying(id)?;
        let (mut db, _) = self.require_library_db()?;
        let again =
            change.profile_id.is_some() || !change.places.is_empty() || !change.systems.is_empty();
        let patch = DevicePatch {
            nickname: change.nickname,
            icon: change.icon,
            profile_id: change.profile_id,
            places: (change.places.iter())
                .map(|p| place(p, &[]))
                .collect::<Result<_, _>>()?,
            systems: change.systems,
        };
        db.update_device(id, &patch)?;
        Ok(again)
    }

    /// Deletes Coverly's own file from the card; its reads stop first.
    fn delete_file(&self, db: &mut LibraryDb, device: &Device) -> Result<(), IpcError> {
        let env = WriteEnv {
            resolver: &*self.resolver(),
            answers: &self.devices.answers(),
            forbidden: &self.forbidden_dirs(),
        };
        delete_card_file(db, &storage(device)?.id, &env)?;
        self.devices.lock().card_problems.remove(&device.id);
        log::info!("device {}: file of the card deleted", device.id);
        Ok(())
    }

    /// After a read that the user asked for. What goes wrong is told on its
    /// card, and is no error of the read.
    fn write_file(&self, id: &str, how: How) -> Result<(), IpcError> {
        let _one = self.devices.lock_card();
        let (mut db, _) = self.require_library_db()?;
        let storage = storage(&db.device(id)?)?.id.clone();
        let env = WriteEnv {
            resolver: &*self.resolver(),
            answers: &self.devices.answers(),
            forbidden: &self.forbidden_dirs(),
        };
        let problem = match update_card_file(&mut db, &storage, how, &env) {
            Ok(_) => None,
            Err(e) => {
                log::info!("device {id}: file of the card not written: {e}");
                card_problem(e)
            }
        };
        let mut inner = self.devices.lock();
        match problem {
            Some(why) => inner.card_problems.insert(id.into(), why),
            None => inner.card_problems.remove(id),
        };
        Ok(())
    }

    /// Its reads stop first. With `card_file`, Coverly's own file is deleted
    /// from the card, and if it cannot be, the device stays.
    pub fn forget_device(&self, id: &str, card_file: bool) -> Result<DevicesView, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        let device = db.device(id)?;
        self.not_copying(id)?;
        // Its journal is of a storage that would not be there any more.
        if self.waiting_job(&storage(&device)?.id)?.is_some() {
            return Err(IpcError::DeviceJobWaiting);
        }
        self.devices.lock().stop(id);
        let _one = self.devices.lock_card();
        if card_file {
            self.delete_file(&mut db, &device)?;
        }
        {
            let mut inner = self.devices.lock();
            inner.stop(id);
            for s in &device.storages {
                inner.answers.forget(&s.id);
            }
            inner.connected.remove(id);
            inner.problems.remove(id);
            inner.unread.remove(id);
            inner.card_problems.remove(id);
            inner.not_kept.remove(id);
        }
        db.forget_device(id)?;
        log::info!("device {id} forgotten");
        self.list_devices()
    }

    pub fn stop_device_read(&self, id: &str) {
        self.devices.lock().stop(id);
    }

    /// What the user says of the card. True: it has to be read.
    fn store_answer(&self, id: &str, answer: Answer) -> Result<bool, IpcError> {
        self.not_copying(id)?;
        let (mut db, _) = self.require_library_db()?;
        let r = self.resolver();
        let device = db.device(id)?;
        let storage = storage(&device)?.clone();
        let found = resolve_storage(&db, &*r, &storage.id, &self.devices.answers())?;
        match (answer, found) {
            (Answer::ItIs, StorageMatch::Ask(q)) => {
                let mut inner = self.devices.lock();
                inner.answers.say(&*r, &q.path, &storage);
                inner.connected.insert(id.into(), connection(q.path));
                Ok(true)
            }
            (Answer::ItIsAnother, StorageMatch::Ask(q)) => {
                self.devices.lock().answers.deny(&*r, &q.path, &storage);
                Ok(false)
            }
            (Answer::ItWasNot, found) => {
                self.devices.lock().stop(id);
                undo_answer(&mut db, &storage.id)?;
                let mut inner = self.devices.lock();
                if let StorageMatch::Sure {
                    answered: false, ..
                } = found
                {
                    // The one that is there now is the right one.
                    return Ok(true);
                }
                inner.answers.forget(&storage.id);
                inner.connected.remove(id);
                if let StorageMatch::Sure { path, .. } = found {
                    let before = db.device_storage(&storage.id)?;
                    inner.answers.deny(&*r, &path, &before);
                }
                Ok(false)
            }
            (Answer::Confirm, StorageMatch::Sure { path, .. }) => {
                confirm_answer(&mut db, &storage.id, Some((&*r, &path)))?;
                self.devices.confirm(&db, &*r, &path, &storage)?;
                Ok(false)
            }
            (Answer::Confirm, _) => {
                confirm_answer(&mut db, &storage.id, None)?;
                Ok(false)
            }
            (Answer::AcceptMissing, StorageMatch::Sure { .. }) => {
                self.devices.lock().accept_missing.insert(id.into());
                Ok(true)
            }
            (_, StorageMatch::Offline) => Err(IpcError::DeviceNotConnected),
            // Somebody else answered meanwhile.
            (Answer::ItIs | Answer::ItIsAnother, StorageMatch::Sure { .. }) => Ok(false),
            (Answer::AcceptMissing, StorageMatch::Ask(_)) => Err(IpcError::DeviceNeedsAnswer),
        }
    }

    /// The read of `id` that is under way, or the next one, ends by writing
    /// its file.
    fn write_after(&self, id: &str, how: How) {
        let mut inner = self.devices.lock();
        let asked = inner.write_after.entry(id.into()).or_insert(how);
        if how == How::Create {
            *asked = how;
        }
    }

    fn is_connected(&self, id: &str) -> bool {
        self.devices.lock().connected.contains_key(id)
    }

    /// A page of the table of a device, as it was last read.
    pub fn device_comparison(
        &self,
        id: &str,
        mut query: RowsQuery,
    ) -> Result<DeviceRows, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        let offline;
        (offline, query.versions) = self.locations_for_devices(&db)?;
        query.followed = self.followed(&db, id)?;
        query.limit = query.limit.min(PAGE);
        let rows = device_rows(&db, id, &offline, &query)?;
        // A read pairs by itself as it learns.
        if !rows.outdated || self.devices.lock().is_reading(id) {
            return Ok(rows);
        }
        if let Err(e) = self.with_dats(|dats| pair_games(&mut db, id, dats)) {
            // Its rows say only what still holds.
            log::warn!("device {id} not compared again: {}", code(&e.into()));
            return Ok(rows);
        }
        Ok(device_rows(&db, id, &offline, &query)?)
    }

    /// The locations that are not connected, and the versions the user
    /// chose in each one.
    pub(crate) fn locations_for_devices(
        &self,
        db: &LibraryDb,
    ) -> Result<(HashSet<String>, Versions), IpcError> {
        let roots = db.roots(&*self.resolver())?;
        let folders = (roots.iter()).map(|r| (&*r.id, r.path.as_deref().unwrap_or(&r.last_path)));
        let versions = Versions::of(&self.settings(), folders);
        let offline = roots.into_iter().filter(|r| r.path.is_none());
        Ok((offline.map(|r| r.id).collect(), versions))
    }

    /// Chooses games for a device, or stops taking them: the ones that are
    /// named, or every one of a filter. Only the database changes, so the
    /// card and the disks of the library may be away.
    pub fn pick_device_games(&self, id: &str, request: PickGames) -> Result<Picked, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        let PickGames {
            games,
            filter,
            seen,
            take,
            answer,
        } = request;
        let (offline, base) = self.query_for_device(&db, id)?;
        let (filter, seen) = (filter.map(|f| f.with(&base)), seen.map(|f| f.with(&base)));
        let mut picked = match (&filter, &seen) {
            (Some(f), _) => pick_filter(&db, id, &offline, f.shown(), take, &answer)?,
            (None, Some(f)) => pick_seen(&db, id, &offline, f.shown(), &games, take, &answer)?,
            (None, None) => pick_games(&mut db, id, &games, take, &answer, &base.followed)?,
        };
        outcome(&db, id, &offline, &base, &mut picked)?;
        Ok(picked)
    }

    /// Keeps what a device has of the games to decide, or has both. Only the
    /// database changes.
    pub fn decide_device_games(&self, id: &str, request: DecideGames) -> Result<Decided, IpcError> {
        let (db, _) = self.require_library_db()?;
        let (offline, base) = self.query_for_device(&db, id)?;
        let filter = request.filter.map(|f| f.with(&base));
        let seen = request.seen.map(|f| f.with(&base));
        let of = match (&filter, &seen) {
            (Some(f), _) => Decide::Filter(f.shown()),
            (None, Some(f)) => Decide::Seen(&request.games, f.shown()),
            (None, None) => Decide::Games(&request.games, &base),
        };
        Ok(decide_games(&db, id, &offline, of, request.decision)?)
    }

    /// The user says which game of the library it is, or that it is none.
    pub fn pair_device_game(&self, game: &str, library_game: Option<&str>) -> Result<(), IpcError> {
        let (mut db, _) = self.require_library_db()?;
        let device = device_of_game(&db, game)?;
        pair_by_hand(&mut db, game, library_game)?;
        self.with_dats(|dats| pair_games(&mut db, &device, dats))?;
        Ok(())
    }

    /// The name catalogues that are at hand; none is downloaded.
    pub(crate) fn with_dats<T>(&self, f: impl FnOnce(&dyn DatLookup) -> T) -> T {
        let file = self.base_dirs().0.join(CACHE_FILE);
        let systems = SystemDb::builtin();
        match file.exists().then(|| Cache::open(&file).ok()).flatten() {
            Some(cache) => f(&CacheDats::new(&cache, &systems)),
            None => f(&NoDats),
        }
    }

    /// The mounted volumes changed: which cards came and which left. The
    /// ones that came, to be read.
    fn devices_mounted(&self) -> Result<Vec<String>, IpcError> {
        let Some(mut db) = self.open_library_db()? else {
            return Ok(Vec::new());
        };
        let r = self.resolver();
        self.devices.lock().answers.keep_mounted(&r.mounted());
        let devices = db.devices()?;
        if devices.is_empty() {
            return Ok(Vec::new());
        }
        note_clones(&mut db, &*r)?;
        let mut came = Vec::new();
        for device in devices {
            let answers = self.devices.answers();
            let found = resolve_storage(&db, &*r, &storage(&device)?.id, &answers)?;
            let mut inner = self.devices.lock();
            let before = inner.connected.get(&device.id).map(|c| c.path.clone());
            match found {
                StorageMatch::Sure { path, .. } if before.as_ref() == Some(&path) => {}
                StorageMatch::Sure { path, answered } => {
                    inner.connected.insert(device.id.clone(), connection(path));
                    drop(inner);
                    if !answered {
                        // Until it is read, what it had is shown, and not
                        // what an answer put in its place.
                        restore_sure(&mut db, &storage(&device)?.id)?;
                    }
                    came.push(device.id);
                }
                StorageMatch::Ask(_) | StorageMatch::Offline => {
                    if before.is_some() {
                        inner.stop(&device.id);
                        inner.connected.remove(&device.id);
                        inner.problems.remove(&device.id);
                        inner.card_problems.remove(&device.id);
                    }
                }
            }
        }
        Ok(came)
    }
}

fn connection(path: PathBuf) -> Connection {
    let nanos = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH))
        .map_or(0, |d| d.as_nanos());
    Connection {
        path,
        since: now_unix(),
        seed: nanos as u64,
    }
}

fn question_view(db: &LibraryDb, q: &Question) -> Result<QuestionView, IpcError> {
    let (why, found, sample) = match q.why {
        AskWhy::Alike => ("alike", None, None),
        AskWhy::OtherCard => ("other-card", None, None),
        AskWhy::ChangedALot { found, sample } => ("changed-a-lot", Some(found), Some(sample)),
        AskWhy::IdAndContentDisagree => ("id-and-content-disagree", None, None),
        AskWhy::SharedId => ("shared-id", None, None),
        AskWhy::Empty => ("empty", None, None),
        AskWhy::MaybeCopy => ("maybe-copy", None, None),
        AskWhy::OlderCopy => ("older-copy", None, None),
        AskWhy::OtherBranch => ("other-branch", None, None),
        AskWhy::Imported => ("imported", None, None),
    };
    let mut options = Vec::new();
    for d in db.devices()? {
        let seen = d.storages.iter().find(|s| q.options.contains(&s.id));
        if let Some(s) = seen {
            options.push(QuestionOption {
                last_seen_at: s.last_seen_at,
                device_id: d.id.clone(),
                nickname: d.nickname.clone(),
            });
        }
    }
    Ok(QuestionView {
        why: why.into(),
        path: q.path.display().to_string(),
        found,
        sample,
        options,
    })
}

/// A connected volume, by the names in it. One that cannot be looked at is
/// left out.
fn volume(r: &dyn VolumeResolver, m: &MountedVolume) -> Option<DeviceVolume> {
    let label = m.identity.label.clone();
    let probe = probe(&m.mount, label.as_deref()).ok()?;
    let profile_id = match probe.guess {
        ProfileGuess::Sure { profile_id, .. } => Some(profile_id),
        _ => None,
    };
    let roms = (probe.places.iter()).any(|p| p.role == PlaceRole::Roms && !p.rel_path.is_empty());
    Some(DeviceVolume {
        path: m.mount.display().to_string(),
        label: label.unwrap_or_else(|| shown_path(&m.mount)),
        total: r.space(&m.mount).map(|s| s.total),
        games_first: !probe.boot && (roms || profile_id.is_some()),
        profile_id,
        boot: probe.boot,
    })
}

/// Called by the monitor when the mounted volumes may have changed.
pub(crate) fn volumes_changed<H: StateHost + Clone>(host: &H, events: &Arc<dyn DeviceEvents>) {
    let state = host.state();
    match state.devices_mounted() {
        Ok(came) => {
            for id in came {
                log::info!("device {id} connected");
                start(host, &id, Work::Read { all: false }, events);
            }
        }
        Err(e) => log::warn!("devices not looked at: {}", code(&e)),
    }
    tell(state, &**events);
}

pub(crate) fn tell(state: &AppState, events: &dyn DeviceEvents) {
    match state.list_devices() {
        Ok(view) => events.devices(view),
        Err(e) => log::warn!("devices not listed: {}", code(&e)),
    }
}

/// Adds a device and reads it.
pub fn add_device<H: StateHost + Clone>(
    host: &H,
    new: &AddDevice,
    events: &Arc<dyn DeviceEvents>,
) -> Result<DevicesView, IpcError> {
    let id = host.state().store_device(new)?;
    start(host, &id, Work::Read { all: false }, events);
    host.state().list_devices()
}

/// Corrects a device, and reads it again when that changes its games.
pub fn update_device<H: StateHost + Clone>(
    host: &H,
    id: &str,
    change: DeviceChange,
    events: &Arc<dyn DeviceEvents>,
) -> Result<DevicesView, IpcError> {
    if host.state().change_device(id, change)? && host.state().is_connected(id) {
        // One that is under way has the old folders. What it had to write
        // after it, the new one does.
        {
            let mut inner = host.state().devices.lock();
            let how = inner.write_after.remove(id);
            inner.stop(id);
            if let Some(how) = how {
                inner.write_after.insert(id.into(), how);
            }
        }
        start(host, id, Work::Read { all: false }, events);
    }
    host.state().list_devices()
}

pub fn answer_device<H: StateHost + Clone>(
    host: &H,
    id: &str,
    answer: Answer,
    events: &Arc<dyn DeviceEvents>,
) -> Result<DevicesView, IpcError> {
    if host.state().store_answer(id, answer)? {
        start(host, id, Work::Read { all: false }, events);
    }
    host.state().list_devices()
}

/// «Comparar ahora», or with `all` «Leer todo otra vez». One that is under
/// way goes on.
pub fn read_device<H: StateHost + Clone>(
    host: &H,
    id: &str,
    all: bool,
    events: &Arc<dyn DeviceEvents>,
) -> Result<(), IpcError> {
    let (db, _) = host.state().require_library_db()?;
    db.device(id)?;
    host.state().write_after(id, How::Update);
    start(host, id, Work::Read { all }, events);
    Ok(())
}

/// Coverly's own file on the card of a device.
pub fn device_card_file<H: StateHost + Clone>(
    host: &H,
    id: &str,
    action: CardFileAction,
    events: &Arc<dyn DeviceEvents>,
) -> Result<DevicesView, IpcError> {
    let state = host.state();
    state.not_copying(id)?;
    let (mut db, _) = state.require_library_db()?;
    let device = db.device(id)?;
    let storage = &storage(&device)?.id;
    match action {
        CardFileAction::Create | CardFileAction::Update => {
            let how = if action == CardFileAction::Create {
                db.set_card_want(storage, CardWant::On)?;
                How::Create
            } else {
                How::Update
            };
            state.write_after(id, how);
            start(host, id, Work::Read { all: false }, events);
        }
        CardFileAction::Delete => {
            state.devices.lock().stop(id);
            let _one = state.devices.lock_card();
            state.delete_file(&mut db, &device)?;
        }
        CardFileAction::Off => {
            db.set_card_want(storage, CardWant::Off)?;
            state.devices.lock().card_problems.remove(id);
        }
    }
    state.list_devices()
}

/// «Comprobar del todo».
pub fn check_device_game<H: StateHost + Clone>(
    host: &H,
    id: &str,
    game: &str,
    events: &Arc<dyn DeviceEvents>,
) -> Result<(), IpcError> {
    let (db, _) = host.state().require_library_db()?;
    if device_of_game(&db, game)? != id {
        return Err(DeviceError::NotFound.into());
    }
    let game = game.to_string();
    start(host, id, Work::Check { game }, events);
    Ok(())
}

/// Puts `work` in the queue, and a thread to it when there is none.
pub(crate) fn start<H: StateHost + Clone>(
    host: &H,
    id: &str,
    work: Work,
    events: &Arc<dyn DeviceEvents>,
) {
    let mut inner = host.state().devices.lock();
    let same = |device: &str, other: &Work| {
        device == id
            && match (other, &work) {
                (Work::Read { all }, Work::Read { all: wanted }) => *all || !wanted,
                (other, work) => other == work,
            }
    };
    let joined = inner.queue.iter().any(|t| same(&t.device, &t.work))
        || (inner.current.iter())
            .any(|(d, w, cancel)| same(d, w) && !cancel.load(Ordering::Relaxed));
    if joined {
        return;
    }
    inner.queue.push_back(Task {
        device: id.to_string(),
        work,
        cancel: Arc::new(AtomicBool::new(false)),
    });
    if std::mem::replace(&mut inner.working, true) {
        return;
    }
    let (host, events) = (host.clone(), Arc::clone(events));
    let spawned = std::thread::Builder::new()
        .name("coverly-devices".into())
        .spawn(move || run(host.state(), &*events));
    if spawned.is_err() {
        inner.working = false;
        inner.queue.clear();
    }
}

fn run(state: &AppState, events: &dyn DeviceEvents) {
    loop {
        let task = {
            let mut inner = state.devices.lock();
            let Some(task) = inner.queue.pop_front() else {
                inner.current = None;
                inner.working = false;
                return;
            };
            let cancel = Arc::clone(&task.cancel);
            inner.current = Some((task.device.clone(), task.work.clone(), cancel));
            task
        };
        let mut teller = Teller {
            events,
            id: &task.device,
            last: None,
            step: Step::Waiting,
        };
        tell(state, events);
        let done = perform(state, &task, &mut teller);
        let error = match done {
            Ok(()) | Err(IpcError::Cancelled) => None,
            // Stopped, or forgotten: what failed for it is no problem.
            Err(_) if task.cancel.load(Ordering::Relaxed) => None,
            Err(e) => {
                log::warn!("device {}: {}", task.device, code(&e));
                Some(e)
            }
        };
        loop {
            let mut inner = state.devices.lock();
            if matches!(task.work, Work::Read { .. }) && !task.cancel.load(Ordering::Relaxed) {
                // Asked for until the very end: the read ends with the lock.
                let how = inner.write_after.remove(&task.device);
                if let (true, Some(how)) = (error.is_none(), how) {
                    drop(inner);
                    if let Err(e) = state.write_file(&task.device, how) {
                        log::warn!("device {}: {}", task.device, code(&e));
                    }
                    continue;
                }
            }
            inner.current = None;
            inner.accept_missing.remove(&task.device);
            if matches!(task.work, Work::Read { .. }) {
                match &error {
                    Some(e) if inner.connected.contains_key(&task.device) => {
                        inner.problems.insert(task.device.clone(), e.clone());
                    }
                    _ => {
                        inner.problems.remove(&task.device);
                    }
                }
            }
            break;
        }
        tell(state, events);
        teller.finish(error);
        if matches!(task.work, Work::Read { .. }) {
            state.look_after_read(&task.device, events);
        }
    }
}

/// Tells the progress of a read, not too often.
struct Teller<'a> {
    events: &'a dyn DeviceEvents,
    id: &'a str,
    last: Option<Instant>,
    step: Step,
}

impl Teller<'_> {
    fn say(&mut self, step: Step, system: Option<String>, done: u64, total: u64) {
        let soon = self.last.is_some_and(|t| t.elapsed() < EVERY);
        if soon && step == self.step && done < total {
            return;
        }
        self.last = Some(Instant::now());
        self.step = step;
        self.events.read(DeviceReadEvent {
            id: self.id.to_string(),
            step,
            system,
            done,
            total,
            finished: false,
            error: None,
        });
    }

    fn finish(self, error: Option<IpcError>) {
        self.events.read(DeviceReadEvent {
            id: self.id.to_string(),
            step: self.step,
            system: None,
            done: 0,
            total: 0,
            finished: true,
            error,
        });
    }
}

fn perform(state: &AppState, task: &Task, teller: &mut Teller) -> Result<(), IpcError> {
    let stopped = || task.cancel.load(Ordering::Relaxed);
    while state.writes_running() {
        teller.say(Step::Waiting, None, 0, 0);
        if stopped() {
            return Err(IpcError::Cancelled);
        }
        std::thread::sleep(WAIT);
    }
    let (mut db, _) = state.require_library_db()?;
    let r = state.resolver();
    let systems = SystemDb::builtin();
    let device = db.device(&task.device)?;
    let storage_id = storage(&device)?.id.clone();
    if let Work::Check { game } = &task.work {
        let answers = state.devices.answers();
        let env = ReadEnv {
            resolver: &*r,
            systems: &systems,
            answers: &answers,
            cancel: &task.cancel,
        };
        let mut progress = |done, total| teller.say(Step::Checking, None, done, total);
        return Ok(state.with_dats(|dats| check_game(&mut db, game, &env, dats, &mut progress))?);
    }

    let answers = state.devices.answers();
    let env = ReadEnv {
        resolver: &*r,
        systems: &systems,
        answers: &answers,
        cancel: &task.cancel,
    };
    let read = read_storage(&db, &storage_id, &env, &mut |step| match step {
        ReadStep::Listing => teller.say(Step::Listing, None, 0, 0),
        ReadStep::System { name, done, total } => {
            teller.say(Step::Games, Some(name), done as u64, total as u64);
        }
    })?;
    if stopped() {
        return Err(IpcError::Cancelled);
    }
    // What was copied the last time, now that the memory of the computer
    // has nothing of it.
    if let Err(e) = state.look_at_last_copy(&db, &device, &task.cancel) {
        log::warn!("device {}: {}", device.id, code(&e));
    }
    let accept = state.devices.lock().accept_missing.contains(&device.id);
    match store_read(&mut db, &read, accept, now_unix())? {
        Stored::Done { games, missing } => {
            log::info!("device {}: {games} games, {missing} missing", device.id);
        }
        Stored::ManyMissing { missing, before } => {
            return Err(IpcError::DeviceManyMissing { missing, before });
        }
    }
    let seed = {
        let mut inner = state.devices.lock();
        let mut answers = inner.answers.clone();
        answers.settle(&db, &*r, &storage_id)?;
        inner.answers = answers;
        inner.connected.get(&device.id).map_or(0, |c| c.seed)
    };
    state.with_dats(|dats| pair_games(&mut db, &device.id, dats))?;

    // The table can be used from here on: it learns more in rounds.
    let answers = state.devices.answers();
    let mut again = match task.work {
        Work::Read { all: true } => Again::All,
        _ => Again::Changed,
    };
    let mut before = 0;
    let mut passed = Passed::default();
    teller.say(Step::Contents, None, 0, 0);
    loop {
        let round = AtomicBool::new(stopped());
        let env = ReadEnv {
            resolver: &*r,
            systems: &systems,
            answers: &answers,
            cancel: &round,
        };
        let since = Instant::now();
        let mut done_now = 0;
        let found = gather_evidence(
            &mut db,
            &storage_id,
            again,
            seed,
            &env,
            &mut passed,
            &mut |done, total| {
                done_now = done;
                teller.say(
                    Step::Contents,
                    None,
                    (before + done) as u64,
                    (before + total) as u64,
                );
                if stopped() || since.elapsed() >= ROUND {
                    round.store(true, Ordering::Relaxed);
                }
            },
        )?;
        again = Again::Changed;
        before += done_now;
        tell_unread(state, &device.id, &passed);
        state.with_dats(|dats| pair_games(&mut db, &device.id, dats))?;
        if stopped() {
            return Err(IpcError::Cancelled);
        }
        if found.left == 0 || !round.load(Ordering::Relaxed) {
            break;
        }
    }

    // What an archive of the other side may hold is read whole, which a
    // round has no time for.
    let env = ReadEnv {
        resolver: &*r,
        systems: &systems,
        answers: &answers,
        cancel: &task.cancel,
    };
    let read = read_twins(
        &mut db,
        &storage_id,
        &env,
        &mut passed,
        &mut |done, total| {
            let (done, total) = (before + done, before + total);
            teller.say(Step::Contents, None, done as u64, total as u64);
        },
    );
    tell_unread(state, &device.id, &passed);
    // What it read before it was stopped counts.
    if !matches!(read, Ok(0)) {
        state.with_dats(|dats| pair_games(&mut db, &device.id, dats))?;
    }
    read?;
    Ok(())
}

/// Keeps the files that could not be read, to be named.
fn tell_unread(state: &AppState, id: &str, passed: &Passed) {
    let unread = |files: &BTreeSet<String>| files.iter().cloned().collect();
    (state.devices.lock().unread).insert(
        id.to_string(),
        (unread(&passed.unread), unread(&passed.unread_library)),
    );
}
