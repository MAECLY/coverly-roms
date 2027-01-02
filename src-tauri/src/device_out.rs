//! Taking games off a device, or changing them for the version of the
//! library (devices spec §11.6): what would be done, and to do it. It runs as
//! a copy does, in `device_copy.rs`.

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use coverly_core::devices::change::{plan_change, ChangePlan, ChangeQuery};
use coverly_core::devices::leave::Asked;
use coverly_core::devices::removal::{games_there, plan_removal, RemovalPlan, RemovalQuery};
use coverly_core::devices::view::{device_rows, RowsQuery};
use coverly_core::devices::Device;
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;
use serde::{Deserialize, Serialize};

use crate::device_copy::{
    begin, forget_view, run, which_card, CopyAnswer, CopyKind, CopyQuestion, Doing, Job, List,
    ListOf, Of, Question, Task,
};
use crate::devices::{storage, DeviceEvents};
use crate::error::IpcError;
use crate::locations::StateHost;
use crate::state::AppState;

/// The games to take off a device: the ones that are named, by their ids
/// there or in the library, or every one of a filter.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct OutGames {
    /// Without a filter.
    pub games: Vec<String>,
    pub filter: Option<RowsQuery>,
    /// The ones of the filter that were left out by hand, by their ids on the
    /// device.
    pub except: Vec<String>,
    /// Of a folder with files that nobody knows, what is known goes.
    pub only_known: bool,
}

/// What a list takes off the card: its games by their ids there.
#[derive(Clone, Debug)]
pub(crate) enum Out {
    Remove {
        games: Vec<String>,
        only_known: bool,
    },
    Change {
        games: Vec<String>,
    },
}

/// What would be removed, and what it needs before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RemovalView {
    /// To remove this list, and no other.
    pub token: String,
    pub plan: RemovalPlan,
    /// `None`: the card says by itself which one it is.
    pub question: Option<CopyQuestion>,
}

/// The same, of the versions that would change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChangeView {
    pub token: String,
    pub plan: ChangePlan,
    pub question: Option<CopyQuestion>,
}

/// Both lists are made, shown and applied in the same way.
pub(crate) trait OutPlan: Sized {
    const TASK: Task;
    fn stamp(&self) -> &str;
    /// How many games it would touch.
    fn games(&self) -> usize;
    fn job(self) -> Job;
    fn make(
        state: &AppState,
        db: &LibraryDb,
        device: &Device,
        asked: &Asked,
        out: &Out,
    ) -> Result<Self, IpcError>;
}

impl OutPlan for RemovalPlan {
    const TASK: Task = Task::Remove;

    fn stamp(&self) -> &str {
        &self.stamp
    }

    fn games(&self) -> usize {
        self.games.len()
    }

    fn job(self) -> Job {
        Job::Remove(Box::new(self))
    }

    fn make(
        state: &AppState,
        db: &LibraryDb,
        device: &Device,
        asked: &Asked,
        out: &Out,
    ) -> Result<Self, IpcError> {
        let Out::Remove { games, only_known } = out else {
            return Err(other_list());
        };
        let query = RemovalQuery {
            systems: &SystemDb::builtin(),
            resolver: &*state.resolver(),
            roots: &state.connected_roots(db)?,
            data_dir: &state.data_dir(),
            only_known: *only_known,
            cancel: &AtomicBool::new(false),
        };
        Ok(plan_removal(db, device, asked.path(), games, &query)?)
    }
}

impl OutPlan for ChangePlan {
    const TASK: Task = Task::Change;

    fn stamp(&self) -> &str {
        &self.stamp
    }

    fn games(&self) -> usize {
        self.changes.len()
    }

    fn job(self) -> Job {
        Job::Change(Box::new(self))
    }

    fn make(
        state: &AppState,
        db: &LibraryDb,
        device: &Device,
        asked: &Asked,
        out: &Out,
    ) -> Result<Self, IpcError> {
        let Out::Change { games } = out else {
            return Err(other_list());
        };
        state.with_plan_query(db, device, false, |plan| {
            let query = ChangeQuery {
                plan,
                data_dir: &state.data_dir(),
            };
            plan_change(db, device, asked.path(), games, &query)
        })
    }
}

fn other_list() -> IpcError {
    IpcError::BadRequest("that list is of something else".into())
}

/// A list of a device, and what it needs before it is done.
struct Made<P> {
    token: String,
    plan: P,
    question: Option<CopyQuestion>,
}

impl From<Made<RemovalPlan>> for RemovalView {
    fn from(m: Made<RemovalPlan>) -> Self {
        RemovalView {
            token: m.token,
            plan: m.plan,
            question: m.question,
        }
    }
}

impl From<Made<ChangePlan>> for ChangeView {
    fn from(m: Made<ChangePlan>) -> Self {
        ChangeView {
            token: m.token,
            plan: m.plan,
            question: m.question,
        }
    }
}

impl AppState {
    /// Where the journals are, also the ones of the devices: the user may
    /// have said another folder for them.
    pub(crate) fn data_dir(&self) -> std::path::PathBuf {
        self.fill_config().data_dir.clone()
    }

    /// What removing those games of `id` would do. Nothing is written.
    pub fn plan_device_removal(&self, id: &str, of: OutGames) -> Result<RemovalView, IpcError> {
        let games = self.out_games(id, &of)?;
        let only_known = of.only_known;
        Ok(self.list_out(id, Out::Remove { games, only_known })?.into())
    }

    /// What changing those games of `id` for the library's would do.
    pub fn plan_device_change(&self, id: &str, games: &[String]) -> Result<ChangeView, IpcError> {
        let of = OutGames {
            games: games.to_vec(),
            ..OutGames::default()
        };
        let games = self.out_games(id, &of)?;
        Ok(self.list_out(id, Out::Change { games })?.into())
    }

    /// The ids on the device of the games that were said.
    pub(crate) fn out_games(&self, id: &str, of: &OutGames) -> Result<Vec<String>, IpcError> {
        let (db, _) = self.require_library_db()?;
        let device = db.device(id)?;
        let stored = &storage(&device)?.id;
        let mut found: Vec<String> = Vec::new();
        if let Some(filter) = &of.filter {
            let (offline, base) = self.query_for_device(&db, id)?;
            let query = RowsQuery {
                there: true,
                offset: 0,
                limit: usize::MAX,
                versions: base.versions,
                followed: base.followed,
                ..filter.clone()
            };
            let except: HashSet<&String> = of.except.iter().collect();
            let rows = device_rows(&db, id, &offline, &query)?.rows.into_iter();
            let ids = rows.filter_map(|r| Some(r.device?.id));
            found.extend(ids.filter(|game| !except.contains(game)));
        } else {
            for game in &of.games {
                found.extend(games_there(&db, stored, game)?);
            }
        }
        let mut seen = HashSet::new();
        found.retain(|game| seen.insert(game.clone()));
        Ok(found)
    }

    fn list_out<P: OutPlan>(&self, id: &str, out: Out) -> Result<Made<P>, IpcError> {
        let (db, device, asked) = self.may_list(id)?;
        let plan = P::make(self, &db, &device, &asked, &out)?;
        let token = self.devices.copying.token();
        let question = which_card(&device, &asked, P::TASK);
        let mut slot = self.devices.copying.lock();
        slot.list = Some(List {
            token: token.clone(),
            device: id.to_string(),
            stamp: plan.stamp().to_string(),
            what: ListOf::Out(out),
        });
        // One that proves itself is held from the button on.
        slot.question = question.is_some().then(|| Question {
            token: token.clone(),
            of: Of::Device(id.to_string()),
            asked,
        });
        drop(slot);
        Ok(Made {
            token,
            plan,
            question,
        })
    }
}

pub fn apply_device_removal<H: StateHost + Clone>(
    host: &H,
    id: &str,
    token: &str,
    said_yes: bool,
    events: &Arc<dyn DeviceEvents>,
) -> Result<CopyAnswer<RemovalView>, IpcError> {
    apply::<H, RemovalPlan, _>(host, id, token, said_yes, events)
}

pub fn apply_device_change<H: StateHost + Clone>(
    host: &H,
    id: &str,
    token: &str,
    said_yes: bool,
    events: &Arc<dyn DeviceEvents>,
) -> Result<CopyAnswer<ChangeView>, IpcError> {
    apply::<H, ChangePlan, _>(host, id, token, said_yes, events)
}

/// Does the list `token` of `id`, if it is still the one of now.
fn apply<H, P, V>(
    host: &H,
    id: &str,
    token: &str,
    said_yes: bool,
    events: &Arc<dyn DeviceEvents>,
) -> Result<CopyAnswer<V>, IpcError>
where
    H: StateHost + Clone,
    P: OutPlan,
    V: From<Made<P>>,
{
    let state = host.state();
    if state.devices.copying.is_running() {
        return Err(IpcError::JobRunning);
    }
    let (list, question) = {
        let mut slot = state.devices.copying.lock();
        (slot.list.take(), slot.question.take())
    };
    // Nothing says which games they were: they are chosen again.
    let gone = || IpcError::DeviceChoiceChanged;
    let list = list.filter(|l| l.token == token && l.device == id);
    let List { stamp, what, .. } = list.ok_or_else(gone)?;
    let ListOf::Out(out) = what else {
        return Err(gone());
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
    let plan = P::make(state, &db, &device, &asked, &out)?;
    if plan.stamp() != stamp {
        drop(asked);
        let plan = Box::new(state.list_out::<P>(id, out)?.into());
        return Ok(CopyAnswer::Expired { plan });
    }
    if plan.games() == 0 {
        return Err(IpcError::BadRequest("that list has no games".into()));
    }
    let running = begin(host, &device, CopyKind::Copy, P::TASK, plan.games())?;
    let leave = state.accept(&mut db, asked, &stored, said_yes);
    let leave = leave.inspect_err(|_| forget_view(state))?;
    run(running, device, Doing::Writes(leave, plan.job()), events);
    Ok(CopyAnswer::Started)
}
