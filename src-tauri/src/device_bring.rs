//! Bringing games of a device to the library, and both directions in one list
//! (devices spec §9 and V36): what would come, to do it, to go on with it and
//! to undo it. It runs as a copy does, in `device_copy.rs`, and the card is
//! only read.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use coverly_core::devices::both::{
    keep_answers, plan_both, then_bring, Answer, Answers, BothPlan, BothQuery, Conflict, Shown,
    ThenBring,
};
use coverly_core::devices::bring::{
    plan_bring, BringPlan, BringQuery, NotBrought, NotBroughtGame, Stays,
};
use coverly_core::devices::bring_job::{
    bring_games, how_far, resume_bring, titles_of, what_came, BringEnv, BringOrder, BringPaused,
    BringProgress, BringReport, OnlyCopy,
};
use coverly_core::devices::bring_undo::{still_in, undo_bring, BringUndo, StaysHere};
use coverly_core::devices::card_file::WriteEnv;
use coverly_core::devices::copy::{CopyProgress, Paused};
use coverly_core::devices::leave::WriteLeave;
use coverly_core::devices::plan::{plan_sync, DevicePlan, ItemOf};
use coverly_core::devices::resume::storage_of;
use coverly_core::devices::{Device, DeviceError};
use coverly_core::library::LibraryDb;
use coverly_core::organize::large_transfer_threshold;
use coverly_core::systems::SystemDb;
use coverly_core::write::{
    group_members, later_jobs, list_jobs, undo_jobs_until_error, JobKind, JobSummary, UndoReport,
    WriteError,
};
use serde::{Deserialize, Serialize};

use crate::device_copy::{
    begin, begin_with, forget_view, run, say, which_card, write, BackAsked, CopyAnswer, CopyEnd,
    CopyKind, CopyQuestion, CopyState, Doing, Job, JobGoes, JobRequest, List, ListOf, Of, Question,
    Task, Teller,
};
use crate::device_out::OutGames;
use crate::devices::{code, storage, DeviceEvents};
use crate::error::IpcError;
use crate::locations::StateHost;
use crate::state::AppState;

/// The games of a device to bring: the ones that are named, or every one of a
/// filter.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct BringGames {
    #[serde(flatten)]
    pub of: OutGames,
    /// The ones that come although they seem cut.
    pub also_incomplete: Vec<String>,
    /// The ones that come with another name if theirs is taken.
    pub other_name: Vec<String>,
}

/// The same, by their ids on the card.
#[derive(Clone, Debug, Default)]
pub(crate) struct Picked {
    games: Vec<String>,
    also_incomplete: HashSet<String>,
    other_name: HashSet<String>,
}

/// What the user said of what both sides do not agree on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct BothAnswers {
    pub of_kind: BTreeMap<Conflict, Answer>,
    pub of_game: HashMap<String, Answer>,
    /// What was on screen under each kind when it was answered. `None`: all.
    pub seen: Option<BTreeMap<Conflict, HashSet<String>>>,
}

/// A game that would come.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BringGame {
    /// On the card.
    pub id: String,
    pub title: String,
    pub system: String,
    pub root_id: String,
    /// Where it would be, from the folder of its location.
    pub to: String,
    pub files: usize,
    pub bytes: u64,
    /// Its name is taken, and that one is another.
    pub other_name: bool,
    /// It seems cut, and the user wants it.
    pub incomplete: bool,
    /// Only updates and DLC, of a game that the library has.
    pub is_parts: bool,
    /// Files with names of saves that stay and that it may need: it is a
    /// folder.
    pub may_need: usize,
}

/// A location of the library that would get games.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BringPlace {
    pub root_id: String,
    pub label: String,
    pub path: String,
    pub needed: u64,
    /// `None`: it cannot be told.
    pub free: Option<u64>,
}

/// What would come to the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BringList {
    pub games: Vec<BringGame>,
    pub bytes: u64,
    pub left: Vec<NotBroughtGame>,
    pub stays: Stays,
    pub places: Vec<BringPlace>,
    /// It is so much that it is asked twice.
    pub large: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BringView {
    /// To bring this list, and no other.
    pub token: String,
    pub plan: BringList,
}

/// Both directions, in the order they are done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BothView {
    pub token: String,
    pub copy: DevicePlan,
    pub bring: BringList,
    pub conflicts: Vec<Shown>,
    /// Games whose cover on the device is another one. They stay.
    pub other_covers: usize,
    /// Answers that are not among the ones of now, by the ids of their games.
    /// They do not count.
    pub dropped: Vec<String>,
    /// Which card it is, if something is copied to it and it does not say.
    pub question: Option<CopyQuestion>,
    /// What is copied is so much that it is asked twice.
    pub large: bool,
    /// Somebody tried its frontend on a console.
    pub tried: bool,
}

/// What the undo of a job that brought games would take out of the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BackQuestion {
    pub nickname: String,
    pub games: usize,
    /// Its card is not there. What is nowhere else waits for it.
    pub away: bool,
    /// The newer jobs over the same folders, which are undone first.
    pub later: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NotCame {
    pub title: String,
    pub why: NotBrought,
}

/// Why the second part of a list that goes both ways did not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotStarted {
    /// The copy did not get to its end.
    CopyStopped,
    /// The card or the library is not as it was shown.
    Changed,
    /// The user stopped it between both.
    Stopped,
}

/// A game that an undo leaves in the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeptBack {
    pub title: String,
    pub why: StaysHere,
}

/// How the undo of a job that brought games went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BroughtBack {
    pub nickname: String,
    /// The games that left the library.
    pub gone: Vec<String>,
    pub kept: Vec<KeptBack>,
    /// Files that somebody moved or deleted before.
    pub not_there: usize,
    /// They stay until the card, or a disk of the library, is there.
    pub waits: Vec<String>,
    /// Of those, the card is what is not there.
    pub away: bool,
    pub unread: bool,
}

/// How the games came to the library, or left it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BringEnd {
    /// One for each location.
    pub jobs: Vec<String>,
    pub of: usize,
    pub done: Vec<String>,
    /// The ones that did not come, but for the ones that the library has.
    pub left: Vec<NotCame>,
    /// The ones that it has already: no failure.
    pub had: usize,
    /// They did not come whole, and what came is nowhere else now.
    pub only_copies: Vec<OnlyCopy>,
    /// The ones that a job that stopped did not bring yet.
    pub waiting: usize,
    /// Of those, the ones of a location that did not begin. Going on does not
    /// bring them.
    pub not_begun: usize,
    pub paused: Option<BringPaused>,
    /// The name of the location that stopped it.
    pub library: Option<String>,
    /// The library could not be read after it.
    pub unread: bool,
    pub not_started: Option<NotStarted>,
    /// Of a list that goes both ways: what was copied is told all the same.
    pub error: Option<IpcError>,
    /// Of an undo, and nothing else of this is.
    pub back: Option<BroughtBack>,
    /// The newer jobs that were undone whole with it.
    pub later: usize,
}

/// What a thread does without writing on the card.
pub(crate) enum Bring {
    Games(Box<BringPlan>, Picked),
    On(String),
    /// With the newer jobs that were told.
    Back(String, Vec<String>),
}

impl NotCame {
    /// Apart, how many the library has already.
    fn of<'a>(left: impl IntoIterator<Item = &'a NotBroughtGame>) -> (Vec<NotCame>, usize) {
        let has = |g: &&NotBroughtGame| {
            use NotBrought::{InLibrary, OtherFormat};
            matches!(g.why, InLibrary { .. } | OtherFormat { .. })
        };
        let (had, left): (Vec<_>, Vec<_>) = left.into_iter().partition(has);
        let one = |g: &NotBroughtGame| NotCame {
            title: g.title.clone(),
            why: g.why.clone(),
        };
        (left.into_iter().map(one).collect(), had.len())
    }
}

fn bytes_of(plan: &BringPlan) -> u64 {
    plan.games().map(|g| g.bytes).sum()
}

/// That it can begin: there is something, it fits, and it was asked twice if
/// it is a lot.
fn can_begin(plan: &BringPlan, large: bool) -> Result<(), IpcError> {
    let short = |s: &coverly_core::devices::bring::LocationSpace| {
        s.free.is_some_and(|free| free < s.needed)
    };
    if let Some(s) = plan.space.iter().find(|s| short(s)) {
        let free = s.free.unwrap_or_default();
        return Err(IpcError::NoSpace(format!("{}/{free}", s.needed)));
    }
    if bytes_of(plan) >= large_transfer_threshold() && !large {
        return Err(asked_twice());
    }
    Ok(())
}

fn asked_twice() -> IpcError {
    IpcError::BadRequest("a copy so large is asked twice".into())
}

impl AppState {
    /// What bringing those games of `id` would do. Nothing is written.
    pub fn plan_device_import(&self, id: &str, of: &BringGames) -> Result<BringView, IpcError> {
        let picked = Picked {
            games: self.out_games(id, &of.of)?,
            also_incomplete: of.also_incomplete.iter().cloned().collect(),
            other_name: of.other_name.iter().cloned().collect(),
        };
        self.list_bring(id, picked)
    }

    fn list_bring(&self, id: &str, picked: Picked) -> Result<BringView, IpcError> {
        let (db, device) = self.may_read(id)?;
        let plan = self.bring_plan(&db, &device, &picked)?;
        let view = BringView {
            token: self.devices.copying.token(),
            plan: self.bring_list(&db, &plan)?,
        };
        self.devices.copying.lock().list = Some(List {
            token: view.token.clone(),
            device: id.to_string(),
            stamp: plan.stamp,
            what: ListOf::Bring(picked),
        });
        Ok(view)
    }

    fn bring_plan(
        &self,
        db: &LibraryDb,
        device: &Device,
        picked: &Picked,
    ) -> Result<BringPlan, IpcError> {
        let card = self.ask_path(db, &storage(device)?.id)?;
        let library = db.library()?;
        let library = library.ok_or_else(|| IpcError::BadRequest("no library".into()))?;
        let query = BringQuery {
            systems: &SystemDb::builtin(),
            resolver: &*self.resolver(),
            layout: &self.library_layout(&library)?,
            also_incomplete: &picked.also_incomplete,
            other_name: &picked.other_name,
            cancel: &AtomicBool::new(false),
        };
        Ok(plan_bring(db, device, &card, &picked.games, &query)?)
    }

    /// `plan` as it is shown: without the files of each game.
    fn bring_list(&self, db: &LibraryDb, plan: &BringPlan) -> Result<BringList, IpcError> {
        let roots = db.roots(&*self.resolver())?;
        let games = plan.legs.iter().flat_map(|leg| {
            leg.games.iter().map(|g| BringGame {
                id: g.id.clone(),
                title: g.title.clone(),
                system: g.system.clone(),
                root_id: leg.root_id.clone(),
                to: g.to.clone(),
                files: g.files,
                bytes: g.bytes,
                other_name: g.other_name,
                incomplete: g.incomplete,
                is_parts: g.parts_of.is_some(),
                may_need: if g.is_folder { g.stays.saves } else { 0 },
            })
        });
        let places = plan.space.iter().map(|s| {
            let root = roots.iter().find(|r| r.id == s.root_id);
            BringPlace {
                root_id: s.root_id.clone(),
                label: root.map_or(String::new(), coverly_core::library::location_label),
                path: root.map_or(String::new(), |r| {
                    let path = r.path.as_ref().unwrap_or(&r.last_path);
                    path.display().to_string()
                }),
                needed: s.needed,
                free: s.free,
            }
        });
        let bytes = bytes_of(plan);
        Ok(BringList {
            games: games.collect(),
            bytes,
            left: plan.left.clone(),
            stays: plan.stays,
            places: places.collect(),
            large: bytes >= large_transfer_threshold(),
        })
    }

    /// What both directions would do with what the user said so far.
    pub fn plan_device_both(&self, id: &str, said: BothAnswers) -> Result<BothView, IpcError> {
        let (db, device) = self.may_read(id)?;
        let (plan, said, dropped) = self.both_plan(&db, &device, said)?;
        // A card that gets nothing is not asked about, and may be locked.
        let asked = match plan.copy.is_empty() {
            true => None,
            false => Some(self.ask(&db, &storage(&device)?.id)?),
        };
        let question = (asked.as_ref()).and_then(|a| which_card(&device, a, Task::Copy));
        let token = self.devices.copying.token();
        let view = BothView {
            token: token.clone(),
            bring: self.bring_list(&db, &plan.bring)?,
            conflicts: plan.conflicts,
            other_covers: plan.other_covers,
            dropped,
            question: question.clone(),
            large: plan.copy.space.adds >= large_transfer_threshold(),
            tried: self.is_tried(&device),
            copy: plan.copy,
        };
        let mut slot = self.devices.copying.lock();
        slot.list = Some(List {
            token: token.clone(),
            device: id.to_string(),
            stamp: plan.stamp,
            what: ListOf::Both(said),
        });
        slot.question = asked.filter(|_| question.is_some()).map(|asked| Question {
            token,
            of: Of::Device(id.to_string()),
            asked,
        });
        Ok(view)
    }

    /// The plan with the answers that are still among the ones of now, those
    /// answers, and the games of the others.
    fn both_plan(
        &self,
        db: &LibraryDb,
        device: &Device,
        mut said: BothAnswers,
    ) -> Result<(BothPlan, BothAnswers, Vec<String>), IpcError> {
        let card = self.ask_path(db, &storage(device)?.id)?;
        let library = db.library()?;
        let library = library.ok_or_else(|| IpcError::BadRequest("no library".into()))?;
        let layout = self.library_layout(&library)?;
        let none = HashSet::new();
        self.with_plan_query(db, device, false, |copy| {
            let bring = BringQuery {
                systems: copy.systems,
                resolver: copy.resolver,
                layout: &layout,
                also_incomplete: &none,
                other_name: &none,
                cancel: copy.cancel,
            };
            let query = BothQuery { copy, bring };
            let plan =
                |said: &BothAnswers| plan_both(db, device, &card, &said.as_answers(), &query);
            match plan(&said) {
                Ok(plan) => return Ok((plan, said, Vec::new())),
                Err(DeviceError::NotOffered { .. }) => {}
                Err(e) => return Err(e),
            }
            let now = plan(&BothAnswers::default())?.conflicts;
            let dropped = said.keep_offered(&now);
            Ok((plan(&said)?, said, dropped))
        })
    }

    /// Runs `f` with what bringing needs, and the journals of `data_dir`.
    fn with_bring_env<T>(
        &self,
        data_dir: &Path,
        cancel: &AtomicBool,
        progress: &dyn Fn(&BringProgress),
        f: impl FnOnce(&mut LibraryDb, &BringEnv) -> Result<T, DeviceError>,
    ) -> Result<Result<T, DeviceError>, IpcError> {
        let (mut db, library) = self.require_library_db()?;
        let layout = self.library_layout(&library)?;
        let (r, scan) = (self.resolver(), self.scan_options());
        let (answers, forbidden) = (self.devices.answers(), self.forbidden_dirs());
        Ok(self.with_dats(|dats| {
            let env = BringEnv {
                write: WriteEnv {
                    resolver: &*r,
                    answers: &answers,
                    forbidden: &forbidden,
                },
                library_dir: self.library_dir(),
                data_dir,
                systems: &SystemDb::builtin(),
                layout: &layout,
                scan: &scan,
                dats,
                cancel,
                progress,
            };
            f(&mut db, &env)
        }))
    }

    /// The plans that were made before the library got or lost files.
    pub(crate) fn forget_library_plans(&self) {
        self.organize().forget_all();
        self.dedupe().forget_all();
        self.moves.forget_all();
    }

    /// Undoes `jobs`, the newest first and each one its own way. The older
    /// imports wait for one that waits: their files are under its own.
    /// `out`: what was done, also before an error.
    pub(crate) fn undo_in_turn(
        &self,
        data_dir: &Path,
        jobs: &[JobSummary],
        cancel: &AtomicBool,
        progress: &dyn Fn(&BringProgress),
        out: &mut Undone,
    ) -> Result<(), IpcError> {
        // The jobs of an import, one for each location, go at once.
        let together = |a: &JobSummary, b: &JobSummary| match (a.kind, b.kind) {
            (JobKind::Bring, JobKind::Bring) => a.group.is_some() && a.group == b.group,
            (a, b) => a != JobKind::Bring && b != JobKind::Bring,
        };
        let parts: Vec<&[JobSummary]> = jobs.chunk_by(together).collect();
        for (n, same) in parts.iter().enumerate() {
            // One may have gone with a newer one.
            let now = list_jobs(data_dir)?;
            let left = |j: &&JobSummary| {
                !out.told.contains(&j.job) && now.iter().any(|k| k.job == j.job && !k.undone)
            };
            let same: Vec<JobSummary> = same.iter().filter(left).cloned().collect();
            let Some(first) = same.first() else { continue };
            if first.kind != JobKind::Bring {
                self.undo_files(data_dir, &same, out)?;
                continue;
            }
            let back = self.undo_import(data_dir, first, cancel, progress, out)?;
            let (away, waits) = (back.away, back.waits.join(", "));
            out.tell(&same, back);
            let older: Vec<&[JobSummary]> = parts[n + 1..].to_vec();
            if older.is_empty() || are_over(data_dir, &same)? {
                continue;
            }
            if older.iter().any(|same| same[0].kind != JobKind::Bring) {
                return Err(match away {
                    true => IpcError::DeviceNotConnected,
                    false => IpcError::UndoUnfinished(waits),
                });
            }
            for same in older {
                out.tell(same, all_wait(data_dir, same, away));
            }
            return Ok(());
        }
        Ok(())
    }

    /// Jobs that are not of a card.
    fn undo_files(
        &self,
        data_dir: &Path,
        jobs: &[JobSummary],
        out: &mut Undone,
    ) -> Result<(), IpcError> {
        // Every disk of every job, before any is undone.
        for j in jobs {
            self.check_job_places(j)?;
        }
        let ids: Vec<String> = jobs.iter().map(|j| j.job.clone()).collect();
        let (report, stopped) = undo_jobs_until_error(data_dir, &ids, self.trash());
        let is_done = |j: &JobSummary| report.iter().any(|r| r.job == j.job);
        let (undone, left): (Vec<JobSummary>, Vec<JobSummary>) =
            jobs.iter().cloned().partition(is_done);
        out.reports.extend(report);
        if stopped.is_some() {
            self.note_half_undone(&left);
        }
        self.note_undone(&undone);
        stopped.map_or(Ok(()), |e| Err(e.into()))
    }

    fn undo_import(
        &self,
        data_dir: &Path,
        job: &JobSummary,
        cancel: &AtomicBool,
        progress: &dyn Fn(&BringProgress),
        out: &mut Undone,
    ) -> Result<BroughtBack, IpcError> {
        let undo = || {
            self.with_bring_env(data_dir, cancel, progress, |db, env| {
                undo_bring(db, &job.job, env)
            })
        };
        let undone = match undo()? {
            // Its disk is somewhere else now, and newer jobs are there.
            Err(DeviceError::LaterJobs { jobs }) => {
                let told = |j: &JobSummary| out.may_undo.contains(&j.job);
                let all = list_jobs(data_dir)?;
                let mut later: Vec<JobSummary> = (all.into_iter())
                    .filter(|j| jobs.contains(&j.job) && !j.undone)
                    .collect();
                later.sort_by(|a, b| b.job.cmp(&a.job));
                if later.is_empty() || !later.iter().all(told) {
                    return Err(DeviceError::LaterJobs { jobs }.into());
                }
                for j in &later {
                    out.may_undo.remove(&j.job);
                }
                self.undo_in_turn(data_dir, &later, cancel, progress, out)?;
                if !are_over(data_dir, &later)? {
                    let members = group_members(data_dir, &job.job)?;
                    let away = out.brought.last().is_some_and(|b| b.away);
                    return Ok(all_wait(data_dir, &members, away));
                }
                undo()??
            }
            other => other?,
        };
        let tag = job.device.as_ref();
        log::info!("import {} undone: {} games", job.job, undone.gone.len());
        Ok(back_of(
            undone,
            tag.map_or("", |t| &t.nickname),
            self.is_away(job),
        ))
    }

    /// The card of `job` is not there now.
    fn is_away(&self, job: &JobSummary) -> bool {
        let path = || {
            let (db, _) = self.require_library_db()?;
            let tag = job.device.as_ref().ok_or(IpcError::DeviceNotConnected)?;
            let (_, id) = storage_of(&db, tag)?;
            self.ask_path(&db, &id)
        };
        path().is_err()
    }
}

/// What [`AppState::undo_in_turn`] did.
#[derive(Default)]
pub(crate) struct Undone {
    pub reports: Vec<UndoReport>,
    pub brought: Vec<BroughtBack>,
    /// The imports that `brought` tells of.
    pub(crate) told: HashSet<String>,
    /// The newer jobs that the user said yes to.
    pub may_undo: HashSet<String>,
}

impl Undone {
    fn tell(&mut self, jobs: &[JobSummary], back: BroughtBack) {
        self.told.extend(jobs.iter().map(|j| j.job.clone()));
        self.brought.push(back);
    }
}

/// Nothing of `jobs` is left to be undone later.
fn are_over(data_dir: &Path, jobs: &[JobSummary]) -> Result<bool, IpcError> {
    let now = list_jobs(data_dir)?;
    let over = |id: &str| (now.iter().find(|j| j.job == id)).is_none_or(|j| j.undone || j.settled);
    Ok(jobs.iter().all(|j| over(&j.job)))
}

/// Of an import that waits for a newer one, which waits too.
fn all_wait(data_dir: &Path, jobs: &[JobSummary], away: bool) -> BroughtBack {
    let tag = jobs.iter().find_map(|j| j.device.as_ref());
    let waits = jobs
        .iter()
        .flat_map(|j| still_in(data_dir, &j.job).into_values());
    BroughtBack {
        nickname: tag.map_or(String::new(), |t| t.nickname.clone()),
        waits: waits.collect(),
        away,
        ..BroughtBack::default()
    }
}

impl BroughtBack {
    /// Of several imports that were undone at once, all of it.
    fn join(&mut self, other: BroughtBack) {
        self.nickname = other.nickname;
        self.gone.extend(other.gone);
        self.kept.extend(other.kept);
        self.not_there += other.not_there;
        self.waits.extend(other.waits);
        self.away |= other.away;
        self.unread |= other.unread;
    }
}

fn back_of(u: BringUndo, nickname: &str, away: bool) -> BroughtBack {
    let kept = u.kept.into_iter().map(|k| KeptBack {
        title: k.title,
        why: k.why,
    });
    BroughtBack {
        nickname: nickname.to_string(),
        gone: u.gone,
        kept: kept.collect(),
        not_there: u.not_there.len(),
        away: away && !u.waits.is_empty(),
        waits: u.waits,
        unread: u.unread,
    }
}

/// `job` with the others of its group, and every newer job over their folders,
/// each list with the newest first. What is over one of the newer ones counts
/// too when that one brought games, for it is not undone without them.
pub(crate) fn with_later(
    data_dir: &Path,
    job: &str,
) -> Result<(Vec<JobSummary>, Vec<JobSummary>), WriteError> {
    let members = group_members(data_dir, job)?;
    let mut later: Vec<JobSummary> = Vec::new();
    let mut look: Vec<String> = members.iter().map(|m| m.job.clone()).collect();
    while let Some(id) = look.pop() {
        for j in later_jobs(data_dir, &id)? {
            if members.iter().chain(&later).any(|k| k.job == j.job) {
                continue;
            }
            if j.kind != JobKind::Bring {
                later.push(j);
                continue;
            }
            // It is undone in all its locations, and the newer ones of each
            // go before it.
            for part in group_members(data_dir, &j.job)? {
                look.push(part.job.clone());
                later.push(part);
            }
        }
    }
    later.sort_by(|a, b| b.job.cmp(&a.job));
    Ok((members, later))
}

impl BothAnswers {
    fn as_answers(&self) -> Answers {
        Answers {
            of_kind: self.of_kind.clone(),
            of_game: self.of_game.clone(),
            seen: self.seen.clone(),
        }
    }

    /// Keeps the answers that `now` offers. The games of the others. One that
    /// is still there is left: the answer of its kind was not said of it.
    fn keep_offered(&mut self, now: &[Shown]) -> Vec<String> {
        let by_id: HashMap<&str, &Shown> = now.iter().map(|s| (&*s.id, s)).collect();
        let offers =
            |id: &String, a: &Answer| (by_id.get(&**id)).is_some_and(|s| s.offers.contains(a));
        let (kept, others): (HashMap<_, _>, HashMap<_, _>) = std::mem::take(&mut self.of_game)
            .into_iter()
            .partition(|(id, a)| offers(id, a));
        self.of_game = kept;
        // Only the games that it was said of count.
        let said = self.as_answers();
        self.of_kind.retain(|kind, a| {
            let mut of = (now.iter()).filter(|s| s.conflict == *kind && said.was_seen(s));
            of.any(|s| s.offers.contains(a))
        });
        let mut dropped: Vec<String> = others.into_keys().collect();
        let there = dropped.iter().filter(|id| by_id.contains_key(&***id));
        (self.of_game).extend(there.map(|id| (id.clone(), Answer::Leave)));
        dropped.sort();
        dropped
    }
}

/// The list `token` of `id`, that is no longer on screen.
fn take_list(
    state: &AppState,
    id: &str,
    token: &str,
) -> Result<(List, Option<Question>), IpcError> {
    if state.devices.copying.is_running() || state.devices.lock().is_reading(id) {
        return Err(IpcError::JobRunning);
    }
    let (list, question) = {
        let mut slot = state.devices.copying.lock();
        (slot.list.take(), slot.question.take())
    };
    // Nothing says which games they were: they are chosen again.
    let list = list.filter(|l| l.token == token && l.device == id);
    let list = list.ok_or(IpcError::DeviceChoiceChanged)?;
    Ok((list, question.filter(|q| q.token == token)))
}

/// Brings the list `token` of `id`, if it is still the one of now.
pub fn apply_device_import<H: StateHost + Clone>(
    host: &H,
    id: &str,
    token: &str,
    large: bool,
    events: &Arc<dyn DeviceEvents>,
) -> Result<CopyAnswer<BringView>, IpcError> {
    let state = host.state();
    // Before the list is taken: refused, it is still good.
    let held = state.organize_guard()?;
    let (list, _) = take_list(state, id, token)?;
    let ListOf::Bring(picked) = list.what else {
        return Err(IpcError::DeviceChoiceChanged);
    };
    let (db, _) = state.require_library_db()?;
    let device = db.device(id)?;
    let plan = state.bring_plan(&db, &device, &picked)?;
    if plan.stamp != list.stamp {
        let plan = Box::new(state.list_bring(id, picked)?);
        return Ok(CopyAnswer::Expired { plan });
    }
    if plan.is_empty() {
        return Err(IpcError::BadRequest("that list has no games".into()));
    }
    can_begin(&plan, large)?;
    let games = plan.games().count();
    let running = begin_with(host, &device, CopyKind::Copy, (Task::Bring, games), held)?;
    let what = Bring::Games(Box::new(plan), picked);
    run(running, device, Doing::Brings(what), events);
    Ok(CopyAnswer::Started)
}

/// Does both parts of the list `token` of `id`, if it is still the one of now.
pub fn apply_device_both<H: StateHost + Clone>(
    host: &H,
    id: &str,
    token: &str,
    said_yes: bool,
    large: bool,
    events: &Arc<dyn DeviceEvents>,
) -> Result<CopyAnswer<BothView>, IpcError> {
    let state = host.state();
    // Before the list is taken: refused, it is still good.
    let held = state.organize_guard()?;
    let (list, question) = take_list(state, id, token)?;
    let ListOf::Both(said) = list.what else {
        return Err(IpcError::DeviceChoiceChanged);
    };
    let (mut db, _) = state.require_library_db()?;
    let device = db.device(id)?;
    let stored = storage(&device)?.clone();
    let (plan, said, _) = state.both_plan(&db, &device, said)?;
    let expired = |said| {
        let plan = Box::new(state.plan_device_both(id, said)?);
        Ok(CopyAnswer::Expired { plan })
    };
    if plan.stamp != list.stamp {
        drop(question);
        return expired(said);
    }
    // All that can be told before, before anything is written on either side.
    let space = &plan.copy.space;
    if space.short_by > 0 {
        return Err(IpcError::BadRequest("that list cannot be copied".into()));
    }
    if space.adds >= large_transfer_threshold() && !large {
        return Err(asked_twice());
    }
    can_begin(&plan.bring, large)?;
    let asked = match (plan.copy.is_empty(), question) {
        (true, _) => None,
        (false, Some(q)) => Some(q.asked),
        (false, None) => Some(state.ask(&db, &stored.id)?),
    };
    let mut items = plan.copy.items();
    items.retain(|g| g.of != ItemOf::List);
    let (task, games) = match asked {
        Some(_) => (Task::Copy, items.chunk_by(|a, b| a.game == b.game).count()),
        None => (Task::Bring, plan.bring.games().count()),
    };
    // Both write in the library, or on what it has: as one that brings.
    let running = begin_with(host, &device, CopyKind::Copy, (Task::Bring, games), held)?;
    if let Some(view) = &mut state.devices.copying.lock().view {
        (view.task, view.both) = (task, true);
    }
    let start = || -> Result<(Option<WriteLeave>, bool), IpcError> {
        let leave = match asked {
            Some(asked) => Some(state.accept(&mut db, asked, &stored, said_yes)?),
            None => None,
        };
        let (_, base) = state.query_for_device(&db, id)?;
        keep_answers(&mut db, id, &plan, &base.followed)?;
        let card = state.ask_path(&db, &stored.id)?;
        let now =
            state.with_plan_query(&db, &device, false, |q| plan_sync(&db, &device, &card, &q))?;
        Ok((leave, now.stamp == plan.copy.stamp))
    };
    let (leave, same) = start().inspect_err(|_| forget_view(state))?;
    if !same {
        drop(leave);
        forget_view(state);
        drop(running);
        return expired(said);
    }
    if leave.is_none() && plan.bring.is_empty() {
        // Only answers, and they are kept.
        forget_view(state);
        return Ok(CopyAnswer::Kept);
    }
    run(running, device, Doing::Both(leave, Box::new(plan)), events);
    Ok(CopyAnswer::Started)
}

/// Goes on with a job that brings games, or asks about undoing it and then
/// does it.
pub(crate) fn go_on<H: StateHost + Clone>(
    host: &H,
    goes: JobGoes,
    request: &JobRequest,
    said: Option<BackAsked>,
    events: &Arc<dyn DeviceEvents>,
) -> Result<CopyAnswer, IpcError> {
    let state = host.state();
    let data_dir = state.data_dir();
    let (db, _) = state.require_library_db()?;
    let job = (list_jobs(&data_dir)?.into_iter())
        .find(|j| j.job == request.job && !j.undone)
        .ok_or(WriteError::NothingToUndo)?;
    let far = how_far(&data_dir, &job.job);
    let tag = job.device.as_ref().ok_or(IpcError::DeviceListLost)?;
    let known = storage_of(&db, tag);
    let (job, is_over) = (job.job.clone(), job.complete);
    if goes == JobGoes::On {
        let far = far.ok_or(IpcError::DeviceListLost)?;
        if far.undoing {
            return Err(IpcError::DeviceWasUndoing);
        }
        if is_over {
            return Err(DeviceError::Ended { job }.into());
        }
        let (device, id) = known?;
        state.ask_path(&db, &id)?;
        let running = begin(host, &device, CopyKind::Copy, Task::Bring, far.of)?;
        run(running, device, Doing::Brings(Bring::On(job)), events);
        return Ok(CopyAnswer::Started);
    }
    let path = match &known {
        Ok((_, id)) => state.ask_path(&db, id),
        Err(_) => Err(IpcError::DeviceNotConnected),
    };
    let away = match path {
        Ok(_) => false,
        Err(IpcError::DeviceNotConnected) => true,
        Err(e) => return Err(e),
    };
    let (members, later) = with_later(&data_dir, &job)?;
    let later: Vec<String> = later.into_iter().map(|j| j.job).collect();
    let said = said
        .filter(|s| s.job == job && request.token.as_ref() == Some(&s.token) && s.later == later);
    // The games of all of its locations go.
    let fars = members.iter().filter_map(|m| how_far(&data_dir, &m.job));
    let games = fars.map(|f| if f.undoing { f.of - f.done } else { f.done });
    let games: usize = games.sum();
    if said.is_none() {
        let token = state.devices.copying.token();
        state.devices.copying.lock().back = Some(BackAsked {
            token: token.clone(),
            job,
            later: later.clone(),
        });
        let question = BackQuestion {
            nickname: tag.nickname.clone(),
            games,
            away,
            later,
        };
        return Ok(CopyAnswer::AskBack { token, question });
    }
    let device = match known {
        Ok((device, _)) => device,
        // It was forgotten: only its name is told.
        Err(_) => Device {
            id: String::new(),
            nickname: tag.nickname.clone(),
            icon: String::new(),
            profile_id: String::new(),
            added_at: 0,
            storages: Vec::new(),
        },
    };
    let running = begin(host, &device, CopyKind::Undo, Task::Bring, games)?;
    run(
        running,
        device,
        Doing::Brings(Bring::Back(job, later)),
        events,
    );
    Ok(CopyAnswer::Started)
}

/// The same bar as the one of a copy.
fn as_copy(p: &BringProgress) -> CopyProgress {
    CopyProgress {
        game: p.game,
        games: p.games,
        title: p.title.clone(),
        bytes: p.bytes,
        total: p.total,
    }
}

pub(crate) fn perform(
    state: &AppState,
    device: &Device,
    what: Bring,
    events: &dyn DeviceEvents,
) -> Result<CopyEnd, IpcError> {
    let teller = Teller::new(state, events);
    let progress = |p: &BringProgress| teller.tell(as_copy(p));
    let cancel = state.devices.copying.cancel();
    let data_dir = state.data_dir();
    state.forget_library_plans();
    let end = match what {
        Bring::Games(plan, picked) => {
            let order = BringOrder {
                device: &device.id,
                games: &picked.games,
                also_incomplete: &picked.also_incomplete,
                other_name: &picked.other_name,
                stamp: &plan.stamp,
            };
            let report = state.with_bring_env(&data_dir, &cancel, &progress, |db, env| {
                bring_games(db, &order, env)
            })??;
            let titles = plan.games().map(|g| (g.id.clone(), g.title.clone()));
            let mut end = end_of(state, &report, &titles.collect(), &plan.left);
            end.of = plan.games().count();
            end
        }
        Bring::On(job) => {
            let report = state.with_bring_env(&data_dir, &cancel, &progress, |db, env| {
                resume_bring(db, &job, env)
            })??;
            let mut end = end_of(state, &report, &titles_of(&data_dir, &job), &[]);
            end.of = how_far(&data_dir, &job).map_or(0, |f| f.of) + report.not_begun;
            end
        }
        Bring::Back(job, later) => undo_and_tell(state, job, later, &cancel, &progress)?,
    };
    say(state, events, |v| v.state = CopyState::Finishing);
    Ok(CopyEnd {
        job: end.jobs.last().cloned().unwrap_or_default(),
        task: Task::Bring,
        bring: Some(Box::new(end)),
        ..CopyEnd::default()
    })
}

/// Undoes `job` after the newer ones, and joins what was done of them all.
fn undo_and_tell(
    state: &AppState,
    job: String,
    later: Vec<String>,
    cancel: &AtomicBool,
    progress: &dyn Fn(&BringProgress),
) -> Result<BringEnd, IpcError> {
    let data_dir = state.data_dir();
    let (members, newer) = with_later(&data_dir, &job)?;
    let jobs: Vec<JobSummary> = newer.into_iter().chain(members).collect();
    let before: Vec<(&str, BTreeMap<usize, String>)> = (jobs.iter())
        .filter(|j| j.kind == JobKind::Bring)
        .map(|j| (&*j.job, still_in(&data_dir, &j.job)))
        .collect();
    let mut out = Undone {
        may_undo: later.iter().cloned().collect(),
        ..Undone::default()
    };
    let stopped = match state.undo_in_turn(&data_dir, &jobs, cancel, progress, &mut out) {
        Ok(()) => false,
        Err(IpcError::Cancelled) => true,
        Err(e) => return Err(e),
    };
    let mut back = BroughtBack::default();
    for one in out.brought {
        back.join(one);
    }
    // Nothing tells of the one that it stopped at, but its journal.
    let mut left = 0;
    for (job, was) in before.iter().filter(|(job, _)| !out.told.contains(*job)) {
        let now = still_in(&data_dir, job);
        left += now.len();
        let gone = was.iter().filter(|(item, _)| !now.contains_key(item));
        back.gone.extend(gone.map(|(_, title)| title.clone()));
    }
    let now = list_jobs(&data_dir)?;
    let is_undone = |id: &&String| now.iter().all(|j| j.job != **id || j.undone);
    Ok(BringEnd {
        jobs: vec![job],
        of: back.gone.len() + back.kept.len() + back.waits.len() + left,
        later: later.iter().filter(is_undone).count(),
        paused: stopped.then_some(BringPaused::Stopped),
        back: Some(back),
        ..BringEnd::default()
    })
}

fn end_of(
    state: &AppState,
    report: &BringReport,
    titles: &HashMap<String, String>,
    planned: &[NotBroughtGame],
) -> BringEnd {
    let title = |id: &String| titles.get(id).unwrap_or(id).clone();
    let (left, had) = NotCame::of(report.left.iter().chain(planned));
    let library = match &report.paused {
        Some(
            BringPaused::Library { root_id }
            | BringPaused::Full { root_id }
            | BringPaused::Denied { root_id },
        ) => state.location_label(root_id),
        _ => None,
    };
    log::info!(
        "import: {} games, {} not, {} waiting",
        report.games.len(),
        left.len(),
        report.waiting
    );
    BringEnd {
        jobs: (report.legs.iter()).filter_map(|l| l.job.clone()).collect(),
        done: report.games.iter().map(title).collect(),
        left,
        had,
        only_copies: report.only_copies.clone(),
        waiting: report.waiting,
        not_begun: report.not_begun,
        paused: report.paused.clone(),
        library,
        unread: report.unread,
        ..BringEnd::default()
    }
}

/// The copy, and then what comes, as it was shown.
pub(crate) fn both(
    state: &AppState,
    device: &Device,
    leave: Option<WriteLeave>,
    plan: BothPlan,
    events: &dyn DeviceEvents,
) -> Result<CopyEnd, IpcError> {
    let copied = match leave {
        Some(leave) => {
            let job = Job::Copy(Box::new(plan.copy.clone()));
            Some(write(state, device, leave, job, events)?)
        }
        None => None,
    };
    let of = plan.bring.games().count();
    let data_dir = state.data_dir();
    let imports = || -> Vec<String> {
        let jobs = list_jobs(&data_dir).unwrap_or_default();
        let of_cards = jobs.into_iter().filter(|j| j.kind == JobKind::Bring);
        of_cards.map(|j| j.job).collect()
    };
    let before = imports();
    let second = bring_after(state, device, &plan, copied.as_ref(), events);
    let bring = match second {
        Ok(Some(end)) => Some(end),
        Ok(None) => None,
        // What was copied is told all the same.
        Err(e) if copied.is_some() => {
            log::warn!("import after a copy to {}: {}", device.id, code(&e));
            // And what came until then.
            let jobs: Vec<String> = (imports().into_iter().rev())
                .filter(|j| !before.contains(j))
                .collect();
            let came = jobs.iter().flat_map(|j| what_came(&data_dir, j));
            Some(Box::new(BringEnd {
                of,
                done: came.collect(),
                jobs,
                error: Some(e),
                ..BringEnd::default()
            }))
        }
        Err(e) => return Err(e),
    };
    Ok(match copied {
        Some(end) => CopyEnd { bring, ..end },
        None => CopyEnd {
            job: (bring.as_ref())
                .and_then(|b| b.jobs.last().cloned())
                .unwrap_or_default(),
            task: Task::Bring,
            bring,
            ..CopyEnd::default()
        },
    })
}

/// `None`: there was nothing to bring.
fn bring_after(
    state: &AppState,
    device: &Device,
    plan: &BothPlan,
    copied: Option<&CopyEnd>,
    events: &dyn DeviceEvents,
) -> Result<Option<Box<BringEnd>>, IpcError> {
    let of = plan.bring.games().count();
    let not = |why| {
        Some(Box::new(BringEnd {
            of,
            not_started: Some(why),
            ..BringEnd::default()
        }))
    };
    if plan.bring.is_empty() {
        return Ok(None);
    }
    if let Some(end) = copied {
        if end.paused.is_some() || end.not_kept {
            return Ok(not(match end.paused {
                Some(Paused::Stopped) => NotStarted::Stopped,
                _ => NotStarted::CopyStopped,
            }));
        }
    }
    if state.devices.copying.cancel().load(Ordering::Relaxed) {
        return Ok(not(NotStarted::Stopped));
    }
    say(state, events, |v| {
        (v.task, v.state) = (Task::Bring, CopyState::Running);
        (v.game, v.games, v.bytes, v.total) = (0, of, 0, 0);
        v.title = String::new();
    });
    let (db, library) = state.require_library_db()?;
    // As the copy left it.
    let fresh = db.device(&device.id)?;
    let card = state.ask_path(&db, &storage(&fresh)?.id)?;
    let none = HashSet::new();
    let query = BringQuery {
        systems: &SystemDb::builtin(),
        resolver: &*state.resolver(),
        layout: &state.library_layout(&library)?,
        also_incomplete: &none,
        other_name: &none,
        cancel: &state.devices.copying.cancel(),
    };
    // What stopped it was told above.
    let report = coverly_core::devices::copy::CopyReport::default();
    let then = then_bring(&db, &fresh, &card, plan, copied.map(|_| &report), &query)?;
    let now = match then {
        ThenBring::Go { plan } => plan,
        ThenBring::Nothing => return Ok(None),
        ThenBring::CopyStopped => return Ok(not(NotStarted::CopyStopped)),
        ThenBring::Changed => return Ok(not(NotStarted::Changed)),
    };
    drop(db);
    let picked = Picked {
        games: plan.answers.bring.clone(),
        also_incomplete: plan.answers.also_incomplete.clone(),
        other_name: plan.answers.other_name.clone(),
    };
    let end = perform(state, &fresh, Bring::Games(now, picked), events)?;
    Ok(end.bring)
}
