//! What is written on the card of a device (devices spec §11.4 and §11.6):
//! the list, the question of which card it is, the work in its own thread,
//! going on with one that stopped, undoing it, and ejecting the card. One at
//! a time. What takes games off a card is listed in `device_out.rs`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use coverly_core::devices::both::BothPlan;
use coverly_core::devices::bring_job::how_far as how_far_brought;
use coverly_core::devices::card_file::WriteEnv;
use coverly_core::devices::change::{
    change_games, resume_change, ChangePlan, ChangeReport, ChangeWhy,
};
use coverly_core::devices::copy::{copy_games, CopyEnv, CopyProgress, CopyReport, CopyWhy, Paused};
use coverly_core::devices::detect::device_profiles;
use coverly_core::devices::finish::{finish_job, look_again, look_waits, FinishEnv, SecondLook};
use coverly_core::devices::journal::{
    device_job, paused_of, DeviceJob, GameState, JobGame, JobOut, OutState,
};
use coverly_core::devices::leave::{ask_to_write, Asked, CardFace, WriteLeave, WriteProof};
use coverly_core::devices::plan::{plan_sync, ArtQuery, DevicePlan, ItemOf, PlanQuery};
use coverly_core::devices::put_back::{
    put_back_kept, resume_removal, undo_removal, RemovalUndo, StaysOff,
};
use coverly_core::devices::read::ReadEnv;
use coverly_core::devices::removal::RemovalPlan;
use coverly_core::devices::remove::{remove_games_from, RemovalReport};
use coverly_core::devices::resume::{left_of, looks_as_left, resume_copy, storage_of, LeftSays};
use coverly_core::devices::store::{DevicePatch, SystemPatch};
use coverly_core::devices::undo::{close_job, undo_copy, DeviceUndo};
use coverly_core::devices::{Device, DeviceError, DeviceStorage};
use coverly_core::library::roots::is_within;
use coverly_core::library::LibraryDb;
use coverly_core::organize::large_transfer_threshold;
use coverly_core::profiles::Media;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::eject::{eject, EjectError};
use coverly_core::volumes::physical::{disks_of, is_apart, system_root, Disks, Shared};
use coverly_core::write::{list_jobs, JobKind, JobSummary};
use serde::{Deserialize, Serialize};

use crate::device_bring::{self, BackQuestion, Bring, BringEnd};
use crate::devices::{code, start, storage, tell, DeviceEvents, DevicesView, NotKept, Work, EVERY};
use crate::error::IpcError;
use crate::jobs::view::DeviceHistoryView;
use crate::jobs::OwnedManualWrite;
use crate::locations::StateHost;
use crate::state::AppState;

const WAIT: Duration = Duration::from_millis(50);

/// What a job does on a card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Task {
    #[default]
    Copy,
    /// It takes games off.
    Remove,
    /// It changes games for the version of the library.
    Change,
    /// It brings games to the library, and writes nothing on the card.
    Bring,
}

impl Task {
    pub(crate) fn of(job: &DeviceJob) -> Task {
        match (job.is_change(), job.is_removal()) {
            (true, _) => Task::Change,
            (_, true) => Task::Remove,
            _ => Task::Copy,
        }
    }
}

/// A job that stopped, on the card of its device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceJobCard {
    pub job: String,
    pub task: Task,
    /// Games copied, removed or changed; or undone, of an undo that stopped.
    pub done: usize,
    pub of: usize,
    pub undoing: bool,
    /// It is of pictures alone, and they are what is counted.
    pub pictures: bool,
    /// Pictures yet to be copied, when no game is.
    pub pictures_left: usize,
    /// Of `of`, the games of a location of the library that did not begin:
    /// going on does not bring them.
    pub not_begun: usize,
}

/// «Is it this card?», with what is on it now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CopyQuestion {
    pub nickname: String,
    pub face: CardFace,
    pub task: Task,
    /// How many games an undo would take out, or put back if the job took
    /// them off; `None`: it is not one.
    pub undo: Option<usize>,
    /// And how many pictures.
    pub pictures: usize,
    /// All of them are covers.
    pub only_covers: bool,
    /// The card says by itself which one it is.
    pub sure: bool,
}

/// What would be copied, and what it needs before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CopyPlan {
    /// To copy this list, and no other.
    pub token: String,
    pub plan: DevicePlan,
    /// `None`: the card says by itself which one it is.
    pub question: Option<CopyQuestion>,
    /// It is so much that it is asked twice.
    pub large: bool,
    /// Somebody tried its frontend on a console (spec V52).
    pub tried: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CopyAnswer<P = CopyPlan> {
    Started,
    /// Something changed since the list: this is the one of now.
    Expired {
        plan: Box<P>,
    },
    /// Which card it is has to be said, with this `token`.
    Ask {
        token: String,
        question: CopyQuestion,
    },
    /// Few of the files that the job left are on that card.
    NotDoneHere {
        there: usize,
        of: usize,
    },
    /// There was nothing to do but to keep what the user said.
    Kept,
    /// What came to the library would leave it: it has to be said, with this
    /// `token`.
    AskBack {
        token: String,
        question: BackQuestion,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobGoes {
    On,
    Back,
}

/// To go on with a job, or to undo it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct JobRequest {
    pub job: String,
    /// Of the question that was said yes to.
    pub token: Option<String>,
    /// Only to undo: also when most of it is not there any more.
    pub only_what_matches: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CopyKind {
    Copy,
    Undo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CopyState {
    Running,
    /// All is copied: it is looked at again, and the table is read.
    Finishing,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NotCopied {
    pub title: String,
    pub why: CopyWhy,
}

/// A game that stays on the card as it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NotTaken {
    pub title: String,
    pub why: ChangeWhy,
}

/// How a job or an undo ended, by the titles of its games.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CopyEnd {
    pub job: String,
    pub task: Task,
    pub of: usize,
    /// Copied, removed, changed or undone.
    pub done: Vec<String>,
    /// The ones that were not removed, or not changed.
    pub not_taken: Vec<NotTaken>,
    /// How many of the ones that left the card have a copy on this computer.
    pub kept: usize,
    /// The files that could not be deleted: they are on the card.
    pub stayed: Vec<String>,
    /// The ones that an undo did not put back. It can be undone again.
    pub not_back: Vec<StaysOff>,
    /// The pictures of the new versions that were not copied.
    pub change_pictures_failed: usize,
    pub failed: Vec<NotCopied>,
    /// They were not on the card any more.
    pub gone: Vec<String>,
    /// They stay on the card: they are not as they were left.
    pub changed: Vec<String>,
    /// They stay on the card: the library does not have them any more.
    pub only_copy: Vec<String>,
    /// They stay on the card until their disk of the library is there.
    pub waiting: Vec<String>,
    /// They stay whole on the card: a program has some file of them open.
    pub in_use: Vec<String>,
    /// Some of their files were deleted and the others could not be.
    pub partly: Vec<String>,
    /// The ones that a copy that stopped has not copied.
    pub left: usize,
    pub paused: Option<Paused>,
    /// The name of the location that is not there, if that stopped it.
    pub library: Option<String>,
    /// The card does not keep what is written on it.
    pub not_kept: bool,
    /// What the card has of the job, then.
    pub not_kept_games: Vec<String>,
    /// How many pictures were copied, or taken out. The lists above are of
    /// games alone.
    pub pictures: usize,
    pub pictures_failed: Vec<NotCopied>,
    pub pictures_left: usize,
    /// Of games that were taken out: the picture is another one by now.
    pub pictures_kept: Vec<String>,
    /// What came to the library, or left it again: all there is of a job that
    /// brings games, and the second part of one that goes both ways.
    pub bring: Option<Box<BringEnd>>,
    /// The systems whose list of games on the console could not be changed,
    /// by their ids as titles: nobody sees their pictures.
    pub lists_failed: Vec<NotCopied>,
    /// The ones whose list keeps some line of what was taken out.
    pub lists_kept: Vec<NotCopied>,
    /// It was of pictures alone, and `of` is of them.
    pub only_pictures: bool,
    /// All its pictures are covers.
    pub only_covers: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceCopyView {
    /// The device.
    pub id: String,
    pub nickname: String,
    pub kind: CopyKind,
    /// The part that runs, of one that goes both ways.
    pub task: Task,
    /// It copies to the device, and then brings games to the library.
    pub both: bool,
    pub state: CopyState,
    /// From 1; 0 before the first one.
    pub game: usize,
    pub games: usize,
    pub title: String,
    pub bytes: u64,
    pub total: u64,
    pub end: Option<CopyEnd>,
    pub error: Option<IpcError>,
}

/// The card that is held while a question about it is on screen.
pub(crate) struct Question {
    pub token: String,
    pub of: Of,
    pub asked: Asked,
}

/// The list on screen.
pub(crate) struct List {
    pub token: String,
    pub device: String,
    pub stamp: String,
    pub what: ListOf,
}

pub(crate) enum ListOf {
    Copy { all_covers: bool },
    Out(crate::device_out::Out),
    Bring(crate::device_bring::Picked),
    Both(crate::device_bring::BothAnswers),
}

/// The question on screen about undoing a job that brought games.
#[derive(PartialEq, Eq)]
pub(crate) struct BackAsked {
    pub token: String,
    pub job: String,
    /// The newer jobs that go with it, as they were told.
    pub later: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Of {
    Device(String),
    Job(String),
}

#[derive(Default)]
pub(crate) struct Slot {
    pub question: Option<Question>,
    pub back: Option<BackAsked>,
    pub list: Option<List>,
    pub view: Option<DeviceCopyView>,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
pub(crate) struct Copying {
    slot: Mutex<Slot>,
    running: AtomicBool,
    tokens: AtomicU64,
}

impl Copying {
    pub(crate) fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// What «Parar» sets, of what runs now.
    pub(crate) fn cancel(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.lock().cancel)
    }

    pub(crate) fn token(&self) -> String {
        self.tokens.fetch_add(1, Ordering::Relaxed).to_string()
    }
}

/// Marks that a copy runs until it drops, also when its thread panics.
pub(crate) struct Running<H: StateHost> {
    host: H,
    _library: OwnedManualWrite,
}

impl<H: StateHost> Drop for Running<H> {
    fn drop(&mut self) {
        let copying = &self.host.state().devices.copying;
        copying.running.store(false, Ordering::SeqCst);
        let mut slot = copying.lock();
        if let Some(v) = slot.view.as_mut().filter(|v| v.state != CopyState::Ended) {
            v.state = CopyState::Ended;
            v.error = Some(IpcError::Io("the copy ended before its time".into()));
        }
    }
}

pub(crate) enum Job {
    Copy(Box<DevicePlan>),
    Remove(Box<RemovalPlan>),
    Change(Box<ChangePlan>),
    On(String),
    Back {
        job: String,
        only: bool,
    },
    /// Only what this computer keeps of it is left.
    Kept(String),
}

/// What a thread does. Only the first one may write on the card.
pub(crate) enum Doing {
    Writes(WriteLeave, Job),
    Brings(Bring),
    /// `None`: nothing was to be copied.
    Both(Option<WriteLeave>, Box<BothPlan>),
}

enum Done {
    Copy(CopyReport),
    Removed(RemovalReport),
    Changed(ChangeReport),
    Undo(DeviceUndo),
    PutBack(RemovalUndo),
}

impl AppState {
    /// The locations that are connected, by id.
    pub(crate) fn connected_roots(
        &self,
        db: &LibraryDb,
    ) -> Result<HashMap<String, PathBuf>, IpcError> {
        let roots = db.roots(&*self.resolver())?.into_iter();
        Ok(roots.filter_map(|r| Some((r.id, r.path?))).collect())
    }

    /// Refused while something is being copied to `id`.
    pub(crate) fn not_copying(&self, id: &str) -> Result<(), IpcError> {
        let copying = &self.devices.copying;
        let of = |v: &DeviceCopyView| v.id == id;
        match copying.is_running() && copying.lock().view.as_ref().is_some_and(of) {
            true => Err(IpcError::JobRunning),
            false => Ok(()),
        }
    }

    /// The copy to a storage that stopped, if nothing is copying now.
    pub(crate) fn waiting_job(&self, storage: &str) -> Result<Option<DeviceJobCard>, IpcError> {
        if self.devices.copying.is_running() {
            return Ok(None);
        }
        let data_dir = &*self.data_dir();
        let Some(paused) = paused_of(data_dir, storage)? else {
            return Ok(None);
        };
        let job = paused.job;
        if paused.kind == JobKind::Bring {
            let far = how_far_brought(data_dir, &job);
            return Ok(Some(DeviceJobCard {
                job,
                task: Task::Bring,
                done: far.map_or(0, |f| f.done),
                of: far.map_or(0, |f| f.of + f.rest),
                undoing: far.is_some_and(|f| f.undoing),
                pictures: false,
                pictures_left: 0,
                not_begun: far.map_or(0, |f| f.rest),
            }));
        }
        // One whose list cannot be read is still there, to be undone or
        // closed.
        let read = device_job(data_dir, &job).ok();
        let (undoing, done, of) = read.as_ref().map_or((false, 0, 0), how_far);
        let task = read.as_ref().map_or(Task::Copy, Task::of);
        let pictures = task == Task::Copy && read.as_ref().is_some_and(|j| j.is_of_pictures());
        let pictures_left = match read.as_ref().map(left_of) {
            Some((0, left)) if task == Task::Copy && !pictures && !undoing => left,
            _ => 0,
        };
        Ok(Some(DeviceJobCard {
            pictures,
            task,
            job,
            done,
            of,
            undoing,
            pictures_left,
            not_begun: 0,
        }))
    }

    pub fn device_copy(&self) -> Option<DeviceCopyView> {
        self.devices.copying.lock().view.clone()
    }

    /// The list or the question is closed, and the card is let go.
    pub fn close_device_sync(&self) {
        let mut slot = self.devices.copying.lock();
        (slot.question, slot.back, slot.list) = (None, None, None);
    }

    pub fn stop_device_sync(&self) {
        let slot = self.devices.copying.lock();
        slot.cancel.store(true, Ordering::Relaxed);
    }

    /// What `id` would get now; `all_covers`: also the covers that lack the
    /// games that were there before, or whose cover was removed. The card is held
    /// while it has to be asked
    /// which one it is.
    pub fn plan_device_sync(&self, id: &str, all_covers: bool) -> Result<CopyPlan, IpcError> {
        let (db, device, asked) = self.may_list(id)?;
        let plan = self.plan_of(&db, &device, &asked, all_covers)?;
        let token = self.devices.copying.token();
        let proven = asked.proof() == WriteProof::Proven;
        let shown = CopyPlan {
            token: token.clone(),
            question: which_card(&device, &asked, Task::Copy),
            large: plan.space.adds >= large_transfer_threshold(),
            tried: self.is_tried(&device),
            plan,
        };
        let mut slot = self.devices.copying.lock();
        slot.list = Some(List {
            token: token.clone(),
            device: id.to_string(),
            stamp: shown.plan.stamp.clone(),
            what: ListOf::Copy { all_covers },
        });
        // One that proves itself is held from the button on.
        slot.question = (!proven).then(|| Question {
            token,
            of: Of::Device(id.to_string()),
            asked,
        });
        Ok(shown)
    }

    /// Somebody tried its frontend on a console.
    pub(crate) fn is_tried(&self, device: &Device) -> bool {
        (device_profiles().iter()).any(|p| p.profile.id == device.profile_id && p.tried.is_some())
    }

    /// The device and its card, if a list of what would be written on it can
    /// be made now. The one that was on screen is closed.
    pub(crate) fn may_list(&self, id: &str) -> Result<(LibraryDb, Device, Asked), IpcError> {
        let (db, device) = self.may_read(id)?;
        let asked = self.ask(&db, &storage(&device)?.id)?;
        Ok((db, device, asked))
    }

    /// The same, of a list that only reads the card.
    pub(crate) fn may_read(&self, id: &str) -> Result<(LibraryDb, Device), IpcError> {
        if self.devices.copying.is_running() {
            return Err(IpcError::JobRunning);
        }
        self.close_device_sync();
        let (db, _) = self.require_library_db()?;
        let device = db.device(id)?;
        let stored = storage(&device)?;
        if self.waiting_job(&stored.id)?.is_some() {
            return Err(IpcError::DeviceJobWaiting);
        }
        {
            let inner = self.devices.lock();
            if inner.is_reading(id) {
                return Err(IpcError::JobRunning);
            }
            if let Some(many) = inner.many_missing(id) {
                return Err(many);
            }
        }
        if stored.last_read_at.is_none() {
            return Err(IpcError::BadRequest("the device was never read".into()));
        }
        Ok((db, device))
    }

    pub(crate) fn ask(&self, db: &LibraryDb, storage: &str) -> Result<Asked, IpcError> {
        let env = WriteEnv {
            resolver: &*self.resolver(),
            answers: &self.devices.answers(),
            forbidden: &self.forbidden_dirs(),
        };
        Ok(ask_to_write(db, storage, &env)?)
    }

    fn plan_of(
        &self,
        db: &LibraryDb,
        device: &Device,
        asked: &Asked,
        all_covers: bool,
    ) -> Result<DevicePlan, IpcError> {
        self.with_plan_query(db, device, all_covers, |query| {
            plan_sync(db, device, asked.path(), &query)
        })
    }

    pub(crate) fn with_plan_query<T>(
        &self,
        db: &LibraryDb,
        device: &Device,
        all_covers: bool,
        f: impl FnOnce(PlanQuery) -> Result<T, DeviceError>,
    ) -> Result<T, IpcError> {
        let library = db.library()?;
        let library = library.ok_or_else(|| IpcError::BadRequest("no library".into()))?;
        let layout = self.library_layout(&library)?;
        let (_, base) = self.query_for_device(db, &device.id)?;
        Ok(f(PlanQuery {
            systems: &SystemDb::builtin(),
            resolver: &*self.resolver(),
            roots: &self.connected_roots(db)?,
            base: &base,
            art: Some(ArtQuery {
                library_dir: self.library_dir(),
                layout: &layout,
                of_all: all_covers,
            }),
            cancel: &AtomicBool::new(false),
        })?)
    }

    pub(crate) fn accept(
        &self,
        db: &mut LibraryDb,
        asked: Asked,
        stored: &DeviceStorage,
        said_yes: bool,
    ) -> Result<WriteLeave, IpcError> {
        let r = self.resolver();
        let env = WriteEnv {
            resolver: &*r,
            answers: &self.devices.answers(),
            forbidden: &self.forbidden_dirs(),
        };
        let leave = asked.accept(db, &env, said_yes)?;
        if said_yes {
            self.devices.confirm(db, &*r, leave.path(), stored)?;
        }
        Ok(leave)
    }

    /// Of a job of the history, the device that it copied to.
    pub(crate) fn copied_to(&self, db: &LibraryDb, job: &JobSummary) -> Option<DeviceHistoryView> {
        let tag = job.device.as_ref()?;
        let id = storage_of(db, tag).ok().map(|(device, _)| device.id);
        if job.kind == JobKind::Bring {
            let far = how_far_brought(&self.data_dir(), &job.job);
            return Some(DeviceHistoryView {
                nickname: tag.nickname.clone(),
                not_kept: false,
                id,
                games: far.map_or(0, |f| f.done),
                of: far.map_or(0, |f| f.of + f.rest),
                undoing: far.is_some_and(|f| f.undoing),
                pictures: false,
                task: Task::Bring,
            });
        }
        let read = device_job(&self.data_dir(), &job.job).ok();
        let task = read.as_ref().map_or(Task::Copy, Task::of);
        let (undoing, games, of) = match &read {
            Some(j) if j.is_undoing() || task != Task::Copy => how_far(j),
            Some(j) => (false, job.entries, count(j)),
            None => (false, job.entries, 0),
        };
        let inner = self.devices.lock();
        let bad = id.as_ref().and_then(|id| inner.not_kept.get(id));
        Some(DeviceHistoryView {
            nickname: tag.nickname.clone(),
            not_kept: bad.is_some_and(|b| b.job == job.job),
            id,
            games,
            of,
            undoing,
            pictures: task == Task::Copy && read.is_some_and(|j| j.is_of_pictures()),
            task,
        })
    }

    /// «Darlo por terminado».
    pub fn close_device_job(&self, job: &str) -> Result<DevicesView, IpcError> {
        close_job(self.library_dir(), &self.data_dir(), job)?;
        let mut slot = self.devices.copying.lock();
        let of = |v: &DeviceCopyView| v.end.as_ref().is_some_and(|e| e.job == job);
        if !self.devices.copying.is_running() && slot.view.as_ref().is_some_and(of) {
            slot.view = None;
        }
        drop(slot);
        log::info!("copy {job} closed");
        self.list_devices()
    }

    /// The folder a system gets, which the card does not have. It is made
    /// when something is copied to it.
    pub fn set_device_folder(&self, id: &str, system: &str, folder: &str) -> Result<(), IpcError> {
        self.not_copying(id)?;
        let (mut db, _) = self.require_library_db()?;
        let device = db.device(id)?;
        let known = db.device_systems(&device.id)?;
        let before = known.into_iter().find(|s| s.system_id == system);
        let patch = SystemPatch {
            folder: Some(folder.trim().to_string()),
            ..before.unwrap_or(SystemPatch {
                system_id: system.to_string(),
                accepted: None,
                emulator: None,
                folder: None,
            })
        };
        db.update_device(
            id,
            &DevicePatch {
                systems: vec![patch],
                ..DevicePatch::default()
            },
        )?;
        Ok(())
    }

    /// Lets go of the card, and asks the system to eject it.
    pub fn eject_device(&self, id: &str) -> Result<(), IpcError> {
        self.eject_with(id, &disks_of, &eject)
    }

    pub fn eject_with(
        &self,
        id: &str,
        disks_of: &dyn Fn(&std::path::Path) -> Option<Disks>,
        eject: &dyn Fn(&std::path::Path) -> Result<(), EjectError>,
    ) -> Result<(), IpcError> {
        self.not_copying(id)?;
        self.close_device_sync();
        let (db, _) = self.require_library_db()?;
        let device = db.device(id)?;
        let path = self.ask_path(&db, &storage(&device)?.id)?;
        let mounted = self.resolver().mounted();
        let mount = (mounted.into_iter().map(|m| m.mount))
            .filter(|m| is_within(&path, m))
            .max_by_key(|m| m.components().count())
            .ok_or(IpcError::DeviceNotEjected)?;
        // The whole disk goes, with every volume that is on it: not the one
        // of the computer, nor one that has something of the library.
        let own = self.forbidden_dirs();
        let roots = self.connected_roots(&db)?;
        let computer = system_root();
        let library: Vec<&std::path::Path> = roots.values().map(|p| &**p).collect();
        let system: Vec<&std::path::Path> = (own.home.iter().chain(&own.app))
            .chain([&computer])
            .map(|p| &**p)
            .collect();
        let has = |paths: &[&std::path::Path]| paths.iter().any(|p| is_within(p, &mount));
        let apart = match (has(&library), has(&system)) {
            (true, _) => Err(Shared::Library),
            (_, true) => Err(Shared::System),
            _ => is_apart(&mount, &library, &system, disks_of),
        };
        if let Err(why) = apart {
            log::info!("device {id} not ejected: its disk is shared: {}", why.key());
            return Err(IpcError::DeviceDiskStays {
                why: why.key().into(),
            });
        }
        self.wait_for_reads(id);
        let done = eject(&mount);
        self.nudge_monitor();
        done.map_err(|e| {
            log::info!("device {id} not ejected: {e}");
            match e {
                EjectError::InUse { by } => IpcError::DeviceInUse { by },
                _ => IpcError::DeviceNotEjected,
            }
        })
    }

    pub(crate) fn ask_path(&self, db: &LibraryDb, storage: &str) -> Result<PathBuf, IpcError> {
        use coverly_core::devices::identity::{resolve_storage, StorageMatch};
        match resolve_storage(db, &*self.resolver(), storage, &self.devices.answers())? {
            StorageMatch::Sure { path, .. } => Ok(path),
            StorageMatch::Ask(_) => Err(IpcError::DeviceNeedsAnswer),
            StorageMatch::Offline => Err(IpcError::DeviceNotConnected),
        }
    }

    /// Stops what is read of `id`, and waits until it has ended. True: there
    /// was something.
    fn wait_for_reads(&self, id: &str) -> bool {
        let mut any = false;
        loop {
            {
                let mut inner = self.devices.lock();
                any |= inner.is_reading(id);
                // One that begins meanwhile, too.
                inner.stop(id);
                if !inner.is_at(id) {
                    return any;
                }
            }
            std::thread::sleep(WAIT);
        }
    }

    /// The first read of a connection looks at the last copy again.
    pub(crate) fn look_at_last_copy(
        &self,
        db: &LibraryDb,
        device: &Device,
        cancel: &AtomicBool,
    ) -> Result<(), IpcError> {
        let stored = &storage(device)?.id;
        let since = self.devices.lock().since(&device.id);
        let waits = look_waits(self.library_dir(), stored)
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .is_some_and(|t| since.is_some_and(|s| s > t.as_secs() as i64));
        if !waits {
            return Ok(());
        }
        let job = self.last_job(stored);
        let look = self.with_finish(db, &device.id, cancel, |env| look_again(db, stored, env))?;
        if look == Some(SecondLook::Bad) {
            let (id, games) = job.map(|j| (j.job.clone(), copied(&j))).unwrap_or_default();
            self.not_kept(&device.id, &id, games);
        }
        Ok(())
    }

    fn last_job(&self, storage: &str) -> Option<DeviceJob> {
        let data_dir = &*self.data_dir();
        let jobs = list_jobs(data_dir).ok()?;
        let of = |j: &&JobSummary| {
            let here = j.device.as_ref().is_some_and(|d| d.storage == storage);
            // An import wrote nothing on the card.
            here && !j.undone && j.kind == JobKind::Device
        };
        let last = jobs.iter().filter(of).max_by(|a, b| a.job.cmp(&b.job))?;
        device_job(data_dir, &last.job).ok()
    }

    fn not_kept(&self, id: &str, job: &str, games: Vec<String>) {
        log::warn!("device {id}: the card does not keep what is written on it");
        let job = job.to_string();
        let bad = NotKept { job, games };
        self.devices.lock().not_kept.insert(id.into(), bad);
    }

    fn with_finish<T>(
        &self,
        db: &LibraryDb,
        id: &str,
        cancel: &AtomicBool,
        f: impl FnOnce(&FinishEnv) -> Result<T, DeviceError>,
    ) -> Result<T, IpcError> {
        let (r, systems) = (self.resolver(), SystemDb::builtin());
        let (answers, forbidden) = (self.devices.answers(), self.forbidden_dirs());
        let roots = self.connected_roots(db)?;
        let seed = self.devices.lock().seed(id);
        let done = self.with_dats(|dats| {
            f(&FinishEnv {
                read: ReadEnv {
                    resolver: &*r,
                    systems: &systems,
                    answers: &answers,
                    cancel,
                },
                forbidden: &forbidden,
                dats,
                seed,
                library_dir: self.library_dir(),
                data_dir: &self.data_dir(),
                roots: &roots,
            })
        });
        Ok(done?)
    }
}

/// «Is it this card?», of a list. `None`: the card says it by itself.
pub(crate) fn which_card(device: &Device, asked: &Asked, task: Task) -> Option<CopyQuestion> {
    (asked.proof() != WriteProof::Proven).then(|| CopyQuestion {
        nickname: device.nickname.clone(),
        face: asked.face().clone(),
        task,
        undo: None,
        pictures: 0,
        only_covers: true,
        sure: false,
    })
}

/// The games that the job took off the card, also only in part, and the ones
/// that are there again.
fn outs_of(job: &DeviceJob) -> (usize, usize) {
    let count = |of: fn(&JobOut) -> bool| job.outs.iter().filter(|o| of(o)).count();
    (
        count(|o| {
            use OutState::{Done, Going, Open, Undoing};
            matches!(o.state, Done | Going | Open | Undoing)
        }),
        count(|o| o.state == OutState::Undone),
    )
}

/// Whether it is an undo that stopped; how many of its games are copied,
/// removed, changed or undone; and of how many.
fn how_far(job: &DeviceJob) -> (bool, usize, usize) {
    if Task::of(job) != Task::Copy {
        let (out, back) = outs_of(job);
        if job.is_undoing() {
            return (true, back, out + back);
        }
        let done = job.outs.iter().filter(|o| o.state == OutState::Done);
        return (false, done.count(), count(job));
    }
    if job.is_undoing() {
        let (undone, of) = job.undone();
        return (true, undone, of);
    }
    let done = job.counted().filter(|g| g.state == GameState::Done);
    (false, done.count(), count(job))
}

/// How many of its games, or of its pictures, an undo has yet to take out.
fn there(job: &DeviceJob, pictures: bool) -> usize {
    let over = |g: &JobGame| matches!(g.state, GameState::Undone | GameState::Dropped(_));
    (job.games.iter())
        .filter(|g| g.ready.is_some() && !g.is_list() && !over(g))
        .filter(|g| g.is_picture() == pictures)
        .count()
}

fn only_covers(job: &DeviceJob) -> bool {
    let mut of = job
        .games
        .iter()
        .filter_map(|g| g.open.as_ref()?.of.picture());
    of.all(|p| p.media == Media::Cover)
}

/// 0: its list cannot be read.
fn count(job: &DeviceJob) -> usize {
    match (job.is_list_lost(), Task::of(job)) {
        (true, _) => 0,
        (_, Task::Copy) => job.count(),
        _ => job.planned_outs.len(),
    }
}

/// The titles of what a job has on the card, also only in part.
fn copied(job: &DeviceJob) -> Vec<String> {
    job.counted()
        .filter(|g| matches!(g.state, GameState::Done | GameState::Undoing))
        .filter_map(|g| g.open.as_ref().map(|o| o.title.clone()))
        .collect()
}

/// Copies the list `token` to `id`, if it is still the one of now.
pub fn apply_device_sync<H: StateHost + Clone>(
    host: &H,
    id: &str,
    token: &str,
    said_yes: bool,
    large: bool,
    events: &Arc<dyn DeviceEvents>,
) -> Result<CopyAnswer, IpcError> {
    let state = host.state();
    if state.devices.copying.is_running() {
        return Err(IpcError::JobRunning);
    }
    let (list, question) = {
        let mut slot = state.devices.copying.lock();
        (slot.list.take(), slot.question.take())
    };
    let covers = |l: &List| matches!(l.what, ListOf::Copy { all_covers: true });
    let is_copy = |l: &List| matches!(l.what, ListOf::Copy { .. });
    let all_covers = list.as_ref().is_some_and(covers);
    let expired = || {
        let plan = Box::new(state.plan_device_sync(id, all_covers)?);
        Ok(CopyAnswer::Expired { plan })
    };
    let Some(list) = list.filter(|l| l.token == token && l.device == id && is_copy(l)) else {
        return expired();
    };
    let (mut db, _) = state.require_library_db()?;
    let device = db.device(id)?;
    let stored = storage(&device)?.clone();
    if state.devices.lock().is_reading(id) {
        return Err(IpcError::JobRunning);
    }
    let asked = match question.filter(|q| q.token == token) {
        // It was shown a card, and that one is still held.
        Some(q) => q.asked,
        None => state.ask(&db, &stored.id)?,
    };
    let plan = state.plan_of(&db, &device, &asked, all_covers)?;
    if plan.stamp != list.stamp {
        drop(asked);
        return expired();
    }
    if plan.is_empty() || plan.space.short_by > 0 {
        return Err(IpcError::BadRequest("that list cannot be copied".into()));
    }
    if plan.space.adds >= large_transfer_threshold() && !large {
        return Err(IpcError::BadRequest(
            "a copy so large is asked twice".into(),
        ));
    }
    let mut items = plan.items();
    items.retain(|g| g.of != ItemOf::List);
    let games = items.chunk_by(|a, b| a.game == b.game).count();
    let running = begin(host, &device, CopyKind::Copy, Task::Copy, games)?;
    let leave = state.accept(&mut db, asked, &stored, said_yes);
    let leave = leave.inspect_err(|_| forget_view(state))?;
    let doing = Doing::Writes(leave, Job::Copy(Box::new(plan)));
    run(running, device, doing, events);
    Ok(CopyAnswer::Started)
}

/// Goes on with a job, or undoes it, asking which card it is when the card
/// does not say so by itself: in each job, and not once for all. An undo
/// deletes, so it is always asked.
pub fn go_on<H: StateHost + Clone>(
    host: &H,
    goes: JobGoes,
    request: &JobRequest,
    events: &Arc<dyn DeviceEvents>,
) -> Result<CopyAnswer, IpcError> {
    let state = host.state();
    if state.devices.copying.is_running() {
        return Err(IpcError::JobRunning);
    }
    let (question, back_asked) = {
        let mut slot = state.devices.copying.lock();
        slot.list = None;
        (slot.question.take(), slot.back.take())
    };
    if is_import(&state.data_dir(), &request.job)? {
        return device_bring::go_on(host, goes, request, back_asked, events);
    }
    let of = Of::Job(request.job.clone());
    let said = question.filter(|q| request.token.as_ref() == Some(&q.token) && q.of == of);
    let job = match device_job(&state.data_dir(), &request.job) {
        Ok(job) => job,
        // What this computer keeps of it says by itself where it was.
        Err(e) if goes == JobGoes::Back => {
            return crate::device_kept::put_back(host, request, said, e.into(), events);
        }
        Err(e) => return Err(e.into()),
    };
    let task = Task::of(&job);
    if goes == JobGoes::On && job.is_list_lost() {
        return Err(IpcError::DeviceListLost);
    }
    if goes == JobGoes::On && job.is_undoing() {
        return Err(IpcError::DeviceWasUndoing);
    }
    let (mut db, _) = state.require_library_db()?;
    let (device, storage_id) = storage_of(&db, &job.tag)?;
    let stored = db.device_storage(&storage_id)?;
    let answered = said.is_some();
    let asked = match said {
        Some(q) => q.asked,
        None => state.ask(&db, &storage_id)?,
    };
    let left = looks_as_left(asked.path(), &job);
    let says = left.says();
    let back = goes == JobGoes::Back;
    // Only the user says that it is this card, and nothing on it agrees: the
    // undo would find nothing, and the job would be over.
    let other = back && asked.proof() == WriteProof::Ask && left.of > 0 && left.there == 0;
    if other || (says == LeftSays::NotDoneHere && !(back && request.only_what_matches)) {
        return Ok(CopyAnswer::NotDoneHere {
            there: left.there,
            of: left.of,
        });
    }
    let sure = asked.proof() == WriteProof::Proven
        && says == LeftSays::Same
        && storage_id == job.tag.storage;
    let (games_there, to_undo) = match task {
        Task::Copy => {
            let (undone, whole) = job.undone();
            (there(&job, false), whole - undone)
        }
        _ => (outs_of(&job).0, outs_of(&job).0),
    };
    if !answered && (goes == JobGoes::Back || !sure) {
        let token = state.devices.copying.token();
        let question = CopyQuestion {
            nickname: device.nickname.clone(),
            face: asked.face().clone(),
            task,
            undo: back.then_some(games_there),
            pictures: match task {
                Task::Copy => there(&job, true),
                _ => 0,
            },
            only_covers: only_covers(&job),
            sure,
        };
        state.devices.copying.lock().question = Some(Question {
            token: token.clone(),
            of,
            asked,
        });
        return Ok(CopyAnswer::Ask { token, question });
    }
    // A yes to deleting them says nothing of the card, that said it itself.
    let said_yes = answered && !sure;
    let (kind, games, what) = match goes {
        JobGoes::On => (CopyKind::Copy, count(&job), Job::On(request.job.clone())),
        JobGoes::Back => {
            let (job, only) = (request.job.clone(), request.only_what_matches);
            (CopyKind::Undo, to_undo, Job::Back { job, only })
        }
    };
    let running = begin(host, &device, kind, task, games)?;
    let leave = state.accept(&mut db, asked, &stored, said_yes);
    let leave = leave.inspect_err(|_| forget_view(state))?;
    run(running, device, Doing::Writes(leave, what), events);
    Ok(CopyAnswer::Started)
}

/// Whether `job` brings games to the library. It has no list of the card.
fn is_import(data_dir: &Path, job: &str) -> Result<bool, IpcError> {
    let jobs = list_jobs(data_dir)?;
    Ok((jobs.iter()).any(|j| j.job == job && j.kind == JobKind::Bring))
}

pub(crate) fn forget_view(state: &AppState) {
    state.devices.copying.lock().view = None;
}

/// Nobody else writes from here on, and the next reads wait.
pub(crate) fn begin<H: StateHost + Clone>(
    host: &H,
    device: &Device,
    kind: CopyKind,
    task: Task,
    games: usize,
) -> Result<Running<H>, IpcError> {
    let state = host.state();
    let library = match task {
        // A fill that waits goes on with the library as it left it.
        Task::Bring => state.organize_guard()?,
        _ => state.copy_guard()?,
    };
    begin_with(host, device, kind, (task, games), library)
}

/// The same, with the library held from before.
pub(crate) fn begin_with<H: StateHost + Clone>(
    host: &H,
    device: &Device,
    kind: CopyKind,
    (task, games): (Task, usize),
    library: crate::jobs::OwnedManualWrite,
) -> Result<Running<H>, IpcError> {
    let state = host.state();
    let copying = &state.devices.copying;
    if copying.running.swap(true, Ordering::SeqCst) {
        return Err(IpcError::JobRunning);
    }
    let mut slot = copying.lock();
    slot.cancel = Arc::default();
    slot.view = Some(DeviceCopyView {
        id: device.id.clone(),
        nickname: device.nickname.clone(),
        kind,
        task,
        both: false,
        state: CopyState::Running,
        game: 0,
        games,
        title: String::new(),
        bytes: 0,
        total: 0,
        end: None,
        error: None,
    });
    drop(slot);
    Ok(Running {
        host: host.clone(),
        _library: library,
    })
}

pub(crate) fn run<H: StateHost + Clone>(
    running: Running<H>,
    device: Device,
    doing: Doing,
    events: &Arc<dyn DeviceEvents>,
) {
    let events = Arc::clone(events);
    let spawned = std::thread::Builder::new()
        .name("coverly-copy".into())
        .spawn(move || {
            let host = running.host.clone();
            let state = host.state();
            // Of one without its journal, nothing says what has to be read.
            let read_it = matches!(doing, Doing::Writes(_, Job::Kept(_)));
            let had_read = state.wait_for_reads(&device.id) || read_it;
            say(state, &*events, |_| {});
            tell(state, &*events);
            let ended = perform(state, &device, doing, &*events);
            let (end, error) = match ended {
                Ok(end) => (Some(end), None),
                Err(e) => {
                    log::warn!("copy to device {}: {}", device.id, code(&e));
                    (None, Some(e))
                }
            };
            let mut view = state.device_copy();
            if let Some(v) = &mut view {
                v.state = CopyState::Ended;
                (v.end, v.error) = (end, error);
            }
            state.devices.copying.lock().view = view.clone();
            // The app is free before it is told so.
            drop(running);
            if had_read {
                start(&host, &device.id, Work::Read { all: false }, &events);
            }
            tell(state, &*events);
            if let Some(view) = view {
                events.copy(view);
            }
        });
    if let Err(e) = spawned {
        log::warn!("the copy could not start: {e}");
    }
}

/// Changes what is told of the copy, and tells it.
pub(crate) fn say(
    state: &AppState,
    events: &dyn DeviceEvents,
    change: impl FnOnce(&mut DeviceCopyView),
) {
    let view = {
        let mut slot = state.devices.copying.lock();
        let Some(view) = &mut slot.view else { return };
        change(view);
        view.clone()
    };
    events.copy(view);
}

/// Tells how far a job got, a few times each second.
pub(crate) struct Teller<'a> {
    state: &'a AppState,
    events: &'a dyn DeviceEvents,
    last: Mutex<(usize, Option<Instant>)>,
}

impl<'a> Teller<'a> {
    pub fn new(state: &'a AppState, events: &'a dyn DeviceEvents) -> Teller<'a> {
        Teller {
            state,
            events,
            last: Mutex::new((0, None)),
        }
    }

    pub fn tell(&self, p: CopyProgress) {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let soon = last.1.is_some_and(|t| t.elapsed() < EVERY);
        if soon && last.0 == p.game && p.bytes < p.total {
            return;
        }
        *last = (p.game, Some(Instant::now()));
        say(self.state, self.events, |v| {
            (v.game, v.games, v.title) = (p.game, p.games, p.title);
            (v.bytes, v.total) = (p.bytes, p.total);
        });
    }
}

fn perform(
    state: &AppState,
    device: &Device,
    doing: Doing,
    events: &dyn DeviceEvents,
) -> Result<CopyEnd, IpcError> {
    match doing {
        Doing::Writes(leave, job) => write(state, device, leave, job, events),
        Doing::Brings(what) => device_bring::perform(state, device, what, events),
        Doing::Both(leave, plan) => device_bring::both(state, device, leave, *plan, events),
    }
}

/// A job that writes on the card, until it is read again.
pub(crate) fn write(
    state: &AppState,
    device: &Device,
    leave: WriteLeave,
    job: Job,
    events: &dyn DeviceEvents,
) -> Result<CopyEnd, IpcError> {
    let (mut db, _) = state.require_library_db()?;
    let cancel = state.devices.copying.cancel();
    let r = state.resolver();
    let (answers, forbidden) = (state.devices.answers(), state.forbidden_dirs());
    let roots = state.connected_roots(&db)?;
    let teller = Teller::new(state, events);
    let progress = |p: CopyProgress| teller.tell(p);
    let env = CopyEnv {
        write: WriteEnv {
            resolver: &*r,
            answers: &answers,
            forbidden: &forbidden,
        },
        library_dir: state.library_dir(),
        data_dir: &state.data_dir(),
        roots: &roots,
        cancel: &cancel,
        progress: &progress,
    };
    let stored = leave.storage().to_string();
    let data_dir = &*state.data_dir();
    let done = match &job {
        Job::Copy(plan) => Done::Copy(copy_games(&mut db, leave, plan, &env)?),
        Job::Remove(plan) => Done::Removed(remove_games_from(&mut db, leave, plan, &env)?),
        Job::Change(plan) => Done::Changed(change_games(&mut db, leave, plan, &env)?),
        Job::On(job) => match Task::of(&device_job(data_dir, job)?) {
            Task::Copy => Done::Copy(resume_copy(&mut db, leave, job, &env)?),
            Task::Remove => Done::Removed(resume_removal(&mut db, leave, job, &env)?),
            Task::Change => Done::Changed(resume_change(&mut db, leave, job, &env)?),
            // It writes nothing on a card.
            Task::Bring => return Err(DeviceError::NotTheSame.into()),
        },
        Job::Back { job, only } => {
            // How it was, to name its games when nothing of it is left.
            let before = device_job(data_dir, job)?;
            let done = match Task::of(&before) {
                Task::Copy => Done::Undo(undo_copy(&mut db, leave, job, *only, &env)?),
                _ => Done::PutBack(undo_removal(&mut db, leave, job, *only, &env)?),
            };
            return Ok(finish(
                state, device, &mut db, &stored, before, done, events,
            ));
        }
        Job::Kept(job) => {
            let undone = put_back_kept(&mut db, leave, job, &env)?;
            let mut end = CopyEnd {
                job: job.clone(),
                task: Task::Remove,
                of: undone.back.len() + undone.stays.len(),
                ..CopyEnd::default()
            };
            put_back_end(&mut end, &undone);
            return Ok(end);
        }
    };
    let job = match &done {
        Done::Copy(r) => &r.job,
        Done::Removed(r) => &r.job,
        Done::Changed(r) => &r.job,
        Done::Undo(_) | Done::PutBack(_) => unreachable!("an undo has returned"),
    };
    let after = device_job(data_dir, job)?;
    Ok(finish(state, device, &mut db, &stored, after, done, events))
}

fn not_copied(named: &[(String, CopyWhy)], title: impl Fn(&String) -> String) -> Vec<NotCopied> {
    let one = |(id, why): &(String, CopyWhy)| NotCopied {
        title: title(id),
        why: *why,
    };
    named.iter().map(one).collect()
}

/// What an undo of a job that took games off says.
fn put_back_end(end: &mut CopyEnd, u: &RemovalUndo) {
    log::info!("job {} undone: {} games are back", u.job, u.back.len());
    (end.done, end.not_back) = (u.back.clone(), u.stays.clone());
    end.lists_kept = not_copied(&u.lists_kept, String::clone);
    end.paused = u.paused.clone();
}

/// Checks and reads what the job touched. What it did is told all the same
/// when that cannot be done.
fn finish(
    state: &AppState,
    device: &Device,
    db: &mut LibraryDb,
    stored: &str,
    job: DeviceJob,
    done: Done,
    events: &dyn DeviceEvents,
) -> CopyEnd {
    // «Parar» was of the copy; another one ends this too.
    let cancel = Arc::new(AtomicBool::new(false));
    state.devices.copying.lock().cancel = Arc::clone(&cancel);
    say(state, events, |v| v.state = CopyState::Finishing);
    let task = Task::of(&job);
    let mut titles = job.titles();
    titles.extend(job.planned_outs.iter().map(|o| (&*o.id, &*o.title)));
    let title = |id: &String| titles.get(&**id).map_or(id.clone(), |t| t.to_string());
    let named = |ids: &[String]| ids.iter().map(title).collect::<Vec<String>>();
    let mut end = CopyEnd {
        job: job.job.clone(),
        task,
        of: count(&job),
        only_pictures: task == Task::Copy && job.is_of_pictures(),
        only_covers: only_covers(&job),
        ..CopyEnd::default()
    };
    match &done {
        Done::Copy(r) => {
            (end.pictures, end.pictures_left) = (r.pictures.len(), r.pictures_left);
            end.pictures_failed = not_copied(&r.pictures_failed, title);
            end.lists_failed = not_copied(&r.lists_failed, title);
            log::info!("copy {}: {} games, {} left", r.job, r.done.len(), r.left);
            (end.done, end.gone) = (named(&r.done), named(&r.gone));
            end.failed = not_copied(&r.failed, title);
            (end.left, end.paused) = (r.left, r.paused.clone());
        }
        Done::Removed(r) => {
            log::info!(
                "job {}: {} games removed, {} left",
                r.job,
                r.removed.len(),
                r.left
            );
            for g in &r.removed {
                end.done.push(g.title.clone());
                end.stayed.extend_from_slice(&g.stayed);
            }
            end.kept = r.removed.iter().filter(|g| g.kept).count();
            let not = |(id, why): &(String, _)| NotTaken {
                title: title(id),
                why: ChangeWhy::Out { why: *why },
            };
            end.not_taken = r.failed.iter().map(not).collect();
            end.lists_failed = not_copied(&r.lists_failed, title);
            (end.left, end.paused) = (r.left, r.paused.clone());
        }
        Done::Changed(r) => {
            log::info!(
                "job {}: {} games changed, {} left",
                r.job,
                r.changed.len(),
                r.left
            );
            for g in &r.changed {
                end.done.push(g.title.clone());
                end.stayed.extend_from_slice(&g.stayed);
            }
            end.kept = r.changed.iter().filter(|g| g.kept).count();
            let not = |(id, why): &(String, _)| NotTaken {
                title: title(id),
                why: *why,
            };
            end.not_taken = r.failed.iter().map(not).collect();
            end.change_pictures_failed = r.pictures_failed;
            end.lists_failed = not_copied(&r.lists_failed, title);
            (end.left, end.paused) = (r.left, r.paused.clone());
        }
        Done::PutBack(u) => {
            put_back_end(&mut end, u);
            end.of = outs_of(&job).0;
        }
        Done::Undo(u) => {
            (end.pictures, end.pictures_kept) = (u.pictures.len(), named(&u.pictures_kept));
            end.lists_kept = not_copied(&u.lists_kept, title);
            log::info!("copy {} undone: {} games", u.job, u.undone.len());
            (end.done, end.gone) = (named(&u.undone), named(&u.gone));
            let (undone, whole) = job.undone();
            end.of = whole - undone;
            (end.changed, end.only_copy) = (named(&u.changed), named(&u.only_copy));
            (end.waiting, end.in_use) = (named(&u.waiting), named(&u.in_use));
            (end.partly, end.paused) = (named(&u.partly), u.paused.clone());
        }
    }
    if let Some(Paused::Library { root_id }) = &end.paused {
        let roots = db.roots(&*state.resolver()).unwrap_or_default();
        let root = roots.into_iter().find(|r| &r.id == root_id);
        end.library = root.and_then(|r| r.label);
    }
    if end.paused != Some(Paused::Card) {
        let looked = with_finish_mut(state, db, &device.id, &cancel, stored, &job);
        match looked {
            Ok(look) => end.not_kept = look == SecondLook::Bad,
            Err(e) => log::info!("device {}: not read after: {}", device.id, code(&e)),
        }
    }
    // What a removal took off the card is not what the card did not keep.
    end.not_kept |= task != Task::Remove && end.paused == Some(Paused::CardFailed);
    let is_undo = matches!(done, Done::Undo(_) | Done::PutBack(_));
    let still = match is_undo {
        // One that was undone whole has no journal any more.
        true => device_job(&state.data_dir(), &job.job).map_or(vec![], |j| copied(&j)),
        false => end.done.clone(),
    };
    let known = (state.devices.lock().not_kept.get(&device.id)).is_some_and(|b| b.job == job.job);
    if is_undo && still.is_empty() {
        end.not_kept = false;
    }
    if end.not_kept || (is_undo && known && !still.is_empty()) {
        state.not_kept(&device.id, &job.job, still.clone());
    } else if (!is_undo && task != Task::Remove) || known {
        state.devices.lock().not_kept.remove(&device.id);
    }
    if end.not_kept {
        end.not_kept_games = still;
    }
    end
}

fn with_finish_mut(
    state: &AppState,
    db: &mut LibraryDb,
    id: &str,
    cancel: &AtomicBool,
    stored: &str,
    job: &DeviceJob,
) -> Result<SecondLook, IpcError> {
    // The environment reads the database of its own.
    let (other, _) = state.require_library_db()?;
    state.with_finish(&other, id, cancel, |env| {
        let done = finish_job(db, stored, job, env)?;
        if let Some(e) = &done.card_file {
            log::info!("device {id}: file of the card not written: {e}");
        }
        Ok(done.look)
    })
}
