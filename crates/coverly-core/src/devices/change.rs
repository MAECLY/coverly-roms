//! Changing the version of a game that is on a card for the one of the
//! library (devices spec V30). If both fit, the new one is whole there before
//! the old one is set aside, and the old one is deleted last. If they do not,
//! the user is told, and the old one comes back if the copy fails.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::iter::once;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::copy::{
    journal_full, may_begin, out_of_the_index, store_again, Card, CopyEnv, CopyProgress, CopyWhy,
    Paused, Run, Stop,
};
use super::facts::stamp;
use super::journal::{
    device_job, paused_job, DeviceJob, DeviceJournal, DeviceTag, GameState, JobGame, OutState,
    OutStep, OutgoingGame,
};
use super::keep::Keeper;
use super::lease::StorageLease;
use super::leave::WriteLeave;
use super::lists::{art_in, edit_list, others, settle_begun, InList, Unlisted};
use super::plan::{plan_with, DevicePlan, InsteadOf, LeftOut, PlanQuery, PlannedGame};
use super::put_back::{restore_rows, Back, Off};
use super::removal::{plan_removal, NotOut, PlannedOut, RemovalQuery};
use super::remove::{forget_game, Halt, OutWhy, RemovalReport, Remover};
use super::resume::is_its_card;
use super::view::{matching, whole, Status};
use super::{Device, DeviceError};
use crate::gamelist::{add, swap_versions, Swapped};
use crate::library::LibraryDb;
use crate::organize::{cluster_size, SPACE_RESERVE};
use crate::write::name_key;

pub struct ChangeQuery<'a> {
    pub plan: PlanQuery<'a>,
    pub data_dir: &'a Path,
}

/// Why the old one has to go before the new one is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApartWhy {
    NoRoom,
    /// Both are a folder with the same name.
    SameFolder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Order {
    /// The card always has one of the two.
    Both,
    /// While it is copied, the game is not on the card.
    OldFirst { why: ApartWhy },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedChange {
    pub out: PlannedOut,
    pub new: PlannedGame,
    pub pictures: Vec<PlannedGame>,
    pub order: Order,
    /// Some consoles name the save after the whole name of the file.
    pub other_format: bool,
    /// How the list of the console names the new one, if it named the old one.
    pub listed: Option<InList>,
}

impl PlannedChange {
    /// What is copied, in its order.
    pub(super) fn items(&self) -> impl Iterator<Item = &PlannedGame> {
        once(&self.new).chain(&self.pictures)
    }

    fn new_files(&self) -> Vec<String> {
        self.new.files.iter().map(|f| f.to.clone()).collect()
    }
}

/// Why the version of a game does not change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum NotChanged {
    /// The library has no other version or format of it.
    NotAnother,
    /// The old one cannot go.
    Out { why: NotOut },
    /// The new one cannot be there.
    New { why: LeftOut },
    /// Not even without the old one.
    NoRoom { needs: u64, free: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NotChangedGame {
    pub id: String,
    pub title: String,
    pub system: String,
    pub why: NotChanged,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChangePlan {
    pub storage: String,
    pub changes: Vec<PlannedChange>,
    pub left: Vec<NotChangedGame>,
    /// The systems whose list of games stays as it is, and why.
    pub lists_stay: Vec<(String, CopyWhy)>,
    /// Changes when the card, the library or the choice does.
    pub stamp: String,
}

/// What changing the games `ids` of the card at `card` for the ones of the
/// library would do. It writes nothing.
pub fn plan_change(
    db: &LibraryDb,
    device: &Device,
    card: &Path,
    ids: &[String],
    q: &ChangeQuery,
) -> Result<ChangePlan, DeviceError> {
    let removal = plan_removal(
        db,
        device,
        card,
        ids,
        &RemovalQuery {
            systems: q.plan.systems,
            resolver: q.plan.resolver,
            roots: q.plan.roots,
            data_dir: q.data_dir,
            only_known: false,
            cancel: q.plan.cancel,
        },
    )?;
    let mut relations: HashMap<String, Option<String>> = HashMap::new();
    let mut query = (db.conn())
        .prepare_cached("SELECT id, relation FROM device_games WHERE storage_id = ?1")?;
    let mut rows = query.query([&removal.storage])?;
    while let Some(r) = rows.next()? {
        relations.insert(r.get(0)?, r.get(1)?);
    }
    let relation = |id: &str| relations.get(id).and_then(|r| r.as_deref());
    // What the console changed of what Coverly left is another one too.
    let changed: HashSet<String> = match removal.games.is_empty() {
        true => HashSet::new(),
        false => (matching(db, device, &HashSet::new(), &whole(q.plan.base))?
            .rows
            .into_iter())
        .filter(|r| r.status == Status::Changed)
        .filter_map(|r| Some(r.device?.id))
        .collect(),
    };

    let mut left: Vec<NotChangedGame> = (removal.left.into_iter())
        .map(|l| NotChangedGame {
            id: l.id,
            title: l.title,
            system: l.system,
            why: NotChanged::Out { why: l.why },
        })
        .collect();
    let not = |out: &PlannedOut, why| NotChangedGame {
        id: out.id.clone(),
        title: out.title.clone(),
        system: out.system.clone(),
        why,
    };
    let mut outs: Vec<(PlannedOut, String)> = Vec::new();
    for out in removal.games {
        let is_other = matches!(relation(&out.id), Some("other-version" | "other-format"))
            || changed.contains(&out.id);
        // Two old ones of one game: the second one has nothing to change for.
        let game = out
            .game
            .clone()
            .filter(|game| is_other && !outs.iter().any(|(_, g)| g == game));
        match game {
            Some(game) => outs.push((out, game)),
            None => left.push(not(&out, NotChanged::NotAnother)),
        }
    }

    let files = |out: &PlannedOut| -> Vec<String> {
        let files = out.files.iter().chain(&out.pictures);
        files.map(|f| name_key(&f.rel)).collect()
    };
    let mut freed: HashSet<String> = outs.iter().flat_map(|(out, _)| files(out)).collect();
    let plan_of = |games: HashSet<String>, freed: &HashSet<String>| {
        let instead = InsteadOf {
            games: &games,
            freed,
        };
        match games.is_empty() {
            true => Ok(None),
            false => plan_with(db, device, card, &q.plan, Some(&instead)).map(Some),
        }
    };
    let first = plan_of(outs.iter().map(|(_, g)| g.clone()).collect(), &freed)?;
    // A folder has its name until all that is in it went.
    let is_taken = |game: &str| {
        let of_game = first.iter().flat_map(|p| &p.left).find(|l| l.game == game);
        of_game.is_some_and(|l| matches!(l.why, LeftOut::NameTaken { .. }))
    };
    let folders: Vec<&(PlannedOut, String)> = (outs.iter())
        .filter(|(out, game)| out.is_folder && out.stays.is_empty() && is_taken(game))
        .collect();
    freed.extend(
        folders
            .iter()
            .flat_map(|(out, _)| &out.dirs)
            .map(|d| name_key(d)),
    );
    let second = plan_of(folders.iter().map(|(_, g)| g.clone()).collect(), &freed)?;

    let cluster = cluster_size(card).unwrap_or(1).max(1);
    let blocks = |sizes: &mut dyn Iterator<Item = u64>| -> u64 {
        sizes.map(|bytes| bytes.div_ceil(cluster) * cluster).sum()
    };
    let space = q.plan.resolver.space(card);
    let mut free = space.map(|s| s.free.saturating_sub(SPACE_RESERVE));
    let mut changes: Vec<PlannedChange> = Vec::new();
    for (out, game) in &outs {
        let planned = |plan: &Option<DevicePlan>| {
            let plan = plan.as_ref()?;
            let new = plan.games.iter().find(|g| g.game == *game)?.clone();
            let pictures = plan.pictures.iter().filter(|p| p.game == *game);
            Some((new, pictures.cloned().collect::<Vec<_>>()))
        };
        let (found, folder) = match planned(&first) {
            Some(found) => (Some(found), false),
            None => (planned(&second), true),
        };
        let Some((new, pictures)) = found else {
            let plans = second.iter().chain(&first);
            let why = plans.flat_map(|p| &p.left).find(|l| l.game == *game);
            let why = why.map_or(LeftOut::Missing, |l| l.why.clone());
            left.push(not(out, NotChanged::New { why }));
            continue;
        };
        let all = once(&new).chain(&pictures).flat_map(|g| &g.files);
        let needs = blocks(&mut all.map(|f| f.size));
        let gives = blocks(&mut out.files.iter().map(|f| f.size));
        let order = match free {
            Some(free) if free + gives < needs => {
                let free = free + gives;
                left.push(not(out, NotChanged::NoRoom { needs, free }));
                continue;
            }
            _ if folder => Order::OldFirst {
                why: ApartWhy::SameFolder,
            },
            Some(free) if free < needs => Order::OldFirst {
                why: ApartWhy::NoRoom,
            },
            _ => Order::Both,
        };
        free = free.map(|free| (free + gives).saturating_sub(needs));
        let main = (new.new_folder.as_ref()).or(new.files.last().map(|f| &f.to));
        let listed = out.in_list.as_ref().zip(main).and_then(|(of, main)| {
            let below = main.strip_prefix(&*of.dir)?.strip_prefix('/')?;
            let name = below.rsplit('/').next().unwrap_or(below);
            let stem = match &new.new_folder {
                Some(_) => name,
                None => name.rsplit_once('.').map_or(name, |(stem, _)| stem),
            };
            Some(InList {
                dir: of.dir.clone(),
                rom: format!("./{below}"),
                name: stem.to_string(),
            })
        });
        changes.push(PlannedChange {
            other_format: relation(&out.id) == Some("other-format"),
            out: out.clone(),
            new,
            pictures,
            order,
            listed,
        });
    }
    let stamps = first.iter().chain(&second).map(|p| p.stamp.clone());
    let orders = changes.iter().map(|c| format!("{:?}", c.order));
    let all: Vec<String> = once(removal.stamp).chain(stamps).chain(orders).collect();
    Ok(ChangePlan {
        storage: removal.storage,
        changes,
        left,
        lists_stay: removal.lists_stay,
        stamp: stamp(all.iter().map(String::as_str)),
    })
}

/// Why a game has the version that it had.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ChangeWhy {
    /// The old one could not go.
    Out {
        why: OutWhy,
    },
    /// The new one could not be copied.
    Copy {
        why: CopyWhy,
    },
    NoRoom,
}

impl ChangeWhy {
    pub fn key(self) -> String {
        match self {
            ChangeWhy::Out { why } => format!("out:{}", why.key()),
            ChangeWhy::Copy { why } => format!("copy:{}", why.key()),
            ChangeWhy::NoRoom => "no-room".into(),
        }
    }

    pub fn parse(key: &str) -> Option<ChangeWhy> {
        match key.split_once(':') {
            Some(("out", why)) => OutWhy::parse(why).map(|why| ChangeWhy::Out { why }),
            Some(("copy", why)) => CopyWhy::parse(why).map(|why| ChangeWhy::Copy { why }),
            _ => (key == "no-room").then_some(ChangeWhy::NoRoom),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChangedGame {
    /// Of the game that was on the card.
    pub id: String,
    pub title: String,
    pub system: String,
    /// Some file of the old one is kept on the computer.
    pub kept: bool,
    /// The files of the old one that could not be deleted.
    pub stayed: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ChangeReport {
    pub job: String,
    pub changed: Vec<ChangedGame>,
    /// By the id of the game on the card.
    pub failed: Vec<(String, ChangeWhy)>,
    /// Pictures of the new ones that could not be copied.
    pub pictures_failed: usize,
    pub paused: Option<Paused>,
    /// Games that a paused job did not get to its end with.
    pub left: usize,
    pub lists: Vec<String>,
    pub lists_failed: Vec<(String, CopyWhy)>,
}

/// What stops a change.
enum End {
    /// The old one is there as it was.
    Drop(ChangeWhy),
    /// The same, after it had gone: the journal says that already.
    CameBack(ChangeWhy),
    Stop(Stop),
}

impl From<Stop> for End {
    fn from(stop: Stop) -> End {
        match stop {
            Stop::Drop(why) => End::Drop(ChangeWhy::Copy { why }),
            Stop::Pause(Paused::Full) => End::Drop(ChangeWhy::NoRoom),
            stop => End::Stop(stop),
        }
    }
}

impl From<Halt> for End {
    fn from(halt: Halt) -> End {
        match halt {
            Halt::Drop(why) => End::Drop(ChangeWhy::Out { why }),
            Halt::Stop(stop) => End::Stop(stop),
        }
    }
}

/// What the two halves of a change use in turns.
struct Parts {
    journal: DeviceJournal,
    keeper: Keeper,
    temps: u32,
}

struct Changer<'a, 'e> {
    db: &'a mut LibraryDb,
    env: &'a CopyEnv<'e>,
    leave: &'a WriteLeave,
    changes: &'a [PlannedChange],
    planned: &'a [PlannedGame],
    /// `None` only while one of the halves has them.
    parts: Option<Parts>,
    rows_lack: bool,
    /// The changes that got to their end, for the lists of the console.
    swapped: Vec<usize>,
    /// The pictures that are there, by their place in the job.
    pictures: BTreeSet<usize>,
    report: ChangeReport,
}

/// Changes the versions of the games of `plan` on the card of `leave`.
pub fn change_games(
    db: &mut LibraryDb,
    leave: WriteLeave,
    plan: &ChangePlan,
    env: &CopyEnv,
) -> Result<ChangeReport, DeviceError> {
    if leave.storage() != plan.storage || plan.changes.is_empty() {
        return Err(DeviceError::BadChoice);
    }
    let _lease = StorageLease::take(env.library_dir, leave.storage())?;
    if let Some(job) = paused_job(env.data_dir, leave.storage())? {
        return Err(DeviceError::Busy { job });
    }
    let tag = DeviceTag::of(db, leave.storage())?;
    may_begin(&leave, env)?;
    leave_the_index(db, &leave, &plan.changes, env);
    let journal =
        DeviceJournal::begin_change(leave.path(), env.data_dir, tag.clone(), &plan.changes)?;
    let planned: Vec<PlannedGame> = (plan.changes.iter())
        .flat_map(|c| c.items().cloned())
        .collect();
    let said = env.write.answers.holding(leave.path());
    let mut changer = Changer {
        db,
        env,
        leave: &leave,
        changes: &plan.changes,
        planned: &planned,
        report: ChangeReport {
            job: journal.job().to_string(),
            ..ChangeReport::default()
        },
        parts: Some(Parts {
            keeper: Keeper::open(env.data_dir, tag, journal.job())?,
            journal,
            temps: 0,
        }),
        rows_lack: false,
        swapped: Vec::new(),
        pictures: BTreeSet::new(),
    };
    let todo: Vec<usize> = (0..plan.changes.len()).collect();
    changer.go(&todo)?;
    let report = changer.end(planned.len())?;
    if leave.watch(&env.write).still_there() {
        said.renew();
    }
    Ok(report)
}

fn leave_the_index(
    db: &mut LibraryDb,
    leave: &WriteLeave,
    changes: &[PlannedChange],
    env: &CopyEnv,
) {
    let old = changes.iter().flat_map(|c| &c.out.files).map(|f| &*f.rel);
    let new = (changes.iter()).flat_map(|c| &c.new.files).map(|f| &*f.to);
    out_of_the_index(db, leave.storage(), old.chain(new), env);
}

/// Goes on with a change of versions until its end, or until something stops
/// it again.
pub fn resume_change(
    db: &mut LibraryDb,
    leave: WriteLeave,
    job: &str,
    env: &CopyEnv,
) -> Result<ChangeReport, DeviceError> {
    let _lease = StorageLease::take(env.library_dir, leave.storage())?;
    let read = device_job(env.data_dir, job)?;
    if read.changes.is_empty() {
        return Err(DeviceError::BadChoice);
    }
    if read.is_undoing() {
        return Err(DeviceError::WasUndoing { job: job.into() });
    }
    is_its_card(db, &leave, &read, false)?;
    may_begin(&leave, env)?;
    leave_the_index(db, &leave, &read.changes, env);
    let said = env.write.answers.holding(leave.path());
    let mut changer = Changer {
        db,
        env,
        leave: &leave,
        changes: &read.changes,
        planned: &read.planned,
        parts: Some(Parts {
            journal: DeviceJournal::resume(leave.path(), env.data_dir, job)?,
            keeper: Keeper::open(env.data_dir, read.tag.clone(), job)?,
            temps: read.next_temp(),
        }),
        rows_lack: true,
        swapped: Vec::new(),
        pictures: BTreeSet::new(),
        report: ChangeReport {
            job: job.to_string(),
            ..ChangeReport::default()
        },
    };
    let mut todo = Vec::new();
    for n in 0..read.changes.len() {
        let stopped = match changer.again(&read, n) {
            Ok(true) => continue,
            Ok(false) => {
                todo.push(n);
                continue;
            }
            Err(End::Stop(Stop::Kill)) => return Err(DeviceError::Cancelled),
            Err(End::Stop(Stop::Pause(why))) => why,
            Err(_) => Paused::CardFailed,
        };
        changer.report.paused = Some(stopped);
        changer.report.left = read.changes.len() - n + todo.len();
        return Ok(changer.report);
    }
    for g in read.games.iter().filter(|g| g.is_list()) {
        let settled = changer.parted(|card, parts| settle_begun(card, &mut parts.journal, g));
        match settled {
            Ok(named) => {
                let system = g.open.as_ref().filter(|_| named).map(|o| o.system.clone());
                changer.report.lists.extend(system);
            }
            // The user's list is there with one name or another.
            Err(Stop::Drop(_)) => {}
            Err(Stop::Kill) => return Err(DeviceError::Cancelled),
            Err(Stop::Pause(why)) => {
                changer.report.paused = Some(why);
                return Ok(changer.report);
            }
        }
    }
    changer.go(&todo)?;
    let last = read.games.iter().map(|g| g.item + 1).max();
    let report = changer.end(last.unwrap_or(0).max(read.planned.len()))?;
    if leave.watch(&env.write).still_there() {
        said.renew();
    }
    Ok(report)
}

/// The place in the job of the first thing that change `n` copies.
pub(super) fn item_of(changes: &[PlannedChange], n: usize) -> usize {
    changes[..n].iter().map(|c| c.items().count()).sum()
}

const NO_PARTS: Stop = Stop::Pause(Paused::CardFailed);

/// Says how the change `n` of `games` goes.
fn saying<'p>(env: &CopyEnv<'p>, n: usize, games: usize, title: &'p str) -> impl Fn(u64, u64) + 'p {
    let progress = env.progress;
    move |bytes, total| {
        progress(CopyProgress {
            game: n + 1,
            games,
            title: title.to_string(),
            bytes,
            total,
        });
    }
}

impl Changer<'_, '_> {
    /// Lends the journal and the card.
    fn parted<R>(
        &mut self,
        f: impl FnOnce(&Card, &mut Parts) -> Result<R, Stop>,
    ) -> Result<R, Stop> {
        let card = Card {
            root: self.leave.path().to_path_buf(),
            watch: self.leave.watch(&self.env.write),
        };
        f(&card, self.parts.as_mut().ok_or(NO_PARTS)?)
    }

    /// Lends them to what copies. `freed`: the places of the old one.
    fn copying<R>(
        &mut self,
        freed: HashSet<String>,
        f: impl FnOnce(&mut Run) -> Result<R, Stop>,
    ) -> Result<R, Stop> {
        let Parts {
            journal,
            keeper,
            temps,
        } = self.parts.take().ok_or(NO_PARTS)?;
        let mut run = Run::new(self.db, self.env, self.leave, journal, self.planned, temps);
        run.freed = freed;
        let done = f(&mut run);
        let Run {
            journal,
            temps,
            rows_lack,
            ..
        } = run;
        self.rows_lack |= rows_lack;
        self.parts = Some(Parts {
            journal,
            keeper,
            temps,
        });
        done
    }

    /// Lends them to what removes.
    fn removing<R>(&mut self, f: impl FnOnce(&mut Remover) -> Result<R, Halt>) -> Result<R, Halt> {
        let Parts {
            journal,
            keeper,
            temps,
        } = self.parts.take().ok_or(NO_PARTS)?;
        let mut remover = Remover {
            db: self.db,
            env: self.env,
            storage: self.leave.storage().to_string(),
            card: Card {
                root: self.leave.path().to_path_buf(),
                watch: self.leave.watch(&self.env.write),
            },
            journal,
            keeper,
            said: self.env.write.answers.holding(self.leave.path()),
            temps,
            report: RemovalReport::default(),
        };
        let done = f(&mut remover);
        let Remover {
            journal,
            keeper,
            temps,
            ..
        } = remover;
        self.parts = Some(Parts {
            journal,
            keeper,
            temps,
        });
        done
    }

    fn go(&mut self, todo: &[usize]) -> Result<(), DeviceError> {
        for (at, &n) in todo.iter().enumerate() {
            let c = &self.changes[n];
            let done = match c.order {
                Order::Both => self.both(n, c),
                Order::OldFirst { .. } => self.old_first(n, c),
            };
            let done = done.and_then(|(open, stayed)| self.changed(n, &open, stayed, None));
            let why = match done {
                Ok(()) => continue,
                Err(End::CameBack(why)) => {
                    self.report.failed.push((c.out.id.clone(), why));
                    continue;
                }
                Err(End::Drop(why)) => match self.dropped(n, why) {
                    Ok(()) => continue,
                    Err(stop) => stop,
                },
                Err(End::Stop(stop)) => stop,
            };
            self.report.paused = match why {
                Stop::Kill => return Err(DeviceError::Cancelled),
                Stop::Pause(why) => Some(why),
                Stop::Drop(_) => Some(Paused::CardFailed),
            };
            self.report.left = todo.len() - at;
            break;
        }
        Ok(())
    }

    /// Notes that a change did not happen. The new one first: from then on the
    /// old one stays, whatever is cut.
    fn dropped(&mut self, n: usize, why: ChangeWhy) -> Result<(), Stop> {
        let item = item_of(self.changes, n);
        let step = OutStep::Dropped { why: why.key() };
        self.parted(|_, parts| {
            parts
                .journal
                .dropped(item, &why.key())
                .map_err(journal_full)?;
            parts.journal.out(n, step).map_err(journal_full)
        })?;
        let id = self.changes[n].out.id.clone();
        self.report.failed.push((id, why));
        Ok(())
    }

    /// The new one is whole there, with a temporary name, before the old one
    /// is set aside.
    fn both(&mut self, n: usize, c: &PlannedChange) -> Result<(OutgoingGame, Vec<String>), End> {
        let item = item_of(self.changes, n);
        let progress = saying(self.env, n, self.changes.len(), &c.new.title);
        let freed = c.out.files.iter().map(|f| name_key(&f.rel)).collect();
        let (open, ready) = self.copying(freed, |run| run.whole(item, &c.new, &progress))?;
        let old = self.removing(|r| {
            let (old, known) = r.get_ready(n, &c.out, Some(c.new_files()))?;
            r.aside(&old)?;
            Ok((old, known))
        });
        let (old, known) = match old {
            Ok(old) => old,
            Err(Halt::Stop(Stop::Kill)) => return Err(End::Stop(Stop::Kill)),
            Err(halt) => {
                // Without its card, it goes when the job goes on.
                let gone = self.copying(HashSet::new(), |run| run.take_back(item, &open, None));
                return Err(match (gone, halt) {
                    (Err(Stop::Kill), _) => End::Stop(Stop::Kill),
                    (Err(stop), Halt::Drop(_)) => End::Stop(stop),
                    (_, halt) => halt.into(),
                });
            }
        };
        match self.copying(HashSet::new(), |run| run.name(item, &open, &ready, &[])) {
            Ok(()) => {}
            // Nothing of it stayed.
            Err(Stop::Drop(why)) => {
                self.removing(|r| r.names_back(&old))
                    .map_err(|halt| match halt {
                        Halt::Drop(_) => End::Stop(NO_PARTS),
                        halt => halt.into(),
                    })?;
                return Err(End::Drop(ChangeWhy::Copy { why }));
            }
            Err(stop) => return Err(End::Stop(stop)),
        }
        let stayed = self.removing(|r| r.finish_off(n, &old, &known, &c.new_files()));
        Ok((old, stayed.map_err(after_the_new_one)?))
    }

    /// The old one goes first. The new one was read whole before that.
    fn old_first(
        &mut self,
        n: usize,
        c: &PlannedChange,
    ) -> Result<(OutgoingGame, Vec<String>), End> {
        self.copying(HashSet::new(), |run| run.read_library(&c.new))?;
        let (old, known) = self.removing(|r| {
            let (old, known) = r.get_ready(n, &c.out, Some(c.new_files()))?;
            r.aside(&old)?;
            Ok((old, known))
        })?;
        let stayed = self.removing(|r| r.finish_off(n, &old, &known, &[]));
        let stayed = stayed.map_err(after_the_new_one)?;
        self.new_one(n, c, &old, stayed, None)
    }

    /// Copies the new one once the old one went. If it cannot be, the old one
    /// comes back.
    fn new_one(
        &mut self,
        n: usize,
        c: &PlannedChange,
        old: &OutgoingGame,
        stayed: Vec<String>,
        begun: Option<&JobGame>,
    ) -> Result<(OutgoingGame, Vec<String>), End> {
        let item = item_of(self.changes, n);
        let progress = saying(self.env, n, self.changes.len(), &c.new.title);
        let copied = match stayed.is_empty() {
            true => self.copying(HashSet::new(), |run| {
                match begun.map_or(Ok(false), |begun| run.recover(begun))? {
                    true => Ok(()),
                    false => run.game(item, &c.new, &progress),
                }
            }),
            // It is still there, in part.
            false => Err(Stop::Drop(CopyWhy::NameTaken)),
        };
        let why = match copied.map_err(End::from) {
            Ok(()) => return Ok((old.clone(), stayed)),
            Err(End::Drop(why)) => why,
            Err(end) => return Err(end),
        };
        let noted =
            self.parted(|_, parts| (parts.journal.dropped(item, &why.key())).map_err(journal_full));
        noted.map_err(End::Stop)?;
        self.come_back(n, old, &stayed)?;
        Err(End::CameBack(why))
    }

    /// Puts the old one back where it was.
    fn come_back(&mut self, n: usize, old: &OutgoingGame, stayed: &[String]) -> Result<(), End> {
        let job = self.report.job.clone();
        let Parts {
            mut journal,
            keeper,
            temps,
        } = self.parts.take().ok_or(End::Stop(NO_PARTS))?;
        let card = Card {
            root: self.leave.path().to_path_buf(),
            watch: self.leave.watch(&self.env.write),
        };
        let back = Back {
            env: self.env,
            card: &card,
            job: &job,
            keeper: Some(keeper),
            moved: OnceCell::new(),
        };
        let mut done = back.game(self.db, old, stayed, Some((&mut journal, n)));
        if done.is_ok() {
            done = (journal.out(n, OutStep::Undone)).map_err(|e| Off::Stop(journal_full(e)));
        }
        self.parts = back.keeper.map(|keeper| Parts {
            journal,
            keeper,
            temps,
        });
        match done {
            Ok(()) => {
                // The next read finds the rest.
                let _ = restore_rows(self.db, self.leave.storage(), old);
                Ok(())
            }
            Err(Off::Stop(stop @ (Stop::Kill | Stop::Pause(_)))) => Err(End::Stop(stop)),
            Err(_) => Err(End::Stop(NO_PARTS)),
        }
    }

    /// The new one is there: its pictures, and what is told.
    fn changed(
        &mut self,
        n: usize,
        old: &OutgoingGame,
        stayed: Vec<String>,
        begun: Option<&DeviceJob>,
    ) -> Result<(), End> {
        let c = &self.changes[n];
        let first = item_of(self.changes, n) + 1;
        for (item, picture) in (first..).zip(&c.pictures) {
            let before = begun.and_then(|job| job.games.iter().find(|g| g.item == item));
            match before.map(|g| &g.state) {
                Some(GameState::Done) => {
                    self.pictures.insert(item);
                    continue;
                }
                Some(GameState::Dropped(_)) => {
                    self.report.pictures_failed += 1;
                    continue;
                }
                _ => {}
            }
            let done = self.copying(HashSet::new(), |run| {
                match before.map_or(Ok(false), |begun| run.recover(begun))? {
                    true => Ok(()),
                    false => run.game(item, picture, &|_, _| {}),
                }
            });
            let why = match done {
                Ok(()) => {
                    self.pictures.insert(item);
                    continue;
                }
                Err(Stop::Drop(why)) => why,
                Err(Stop::Pause(Paused::Full)) => CopyWhy::FolderFull,
                Err(stop) => return Err(End::Stop(stop)),
            };
            self.report.pictures_failed += 1;
            let noted = self
                .parted(|_, parts| (parts.journal.dropped(item, why.key())).map_err(journal_full));
            noted.map_err(End::Stop)?;
        }
        self.swapped.push(n);
        self.report.changed.push(ChangedGame {
            id: c.out.id.clone(),
            title: c.out.title.clone(),
            system: c.out.system.clone(),
            kept: old.is_kept(),
            stayed,
        });
        Ok(())
    }

    /// Looks at how change `n` was when the job stopped. `false`: nothing of
    /// it is done, and it begins again.
    fn again(&mut self, read: &DeviceJob, n: usize) -> Result<bool, End> {
        let c = &self.changes[n];
        let item = item_of(self.changes, n);
        let begun = read.games.iter().find(|g| g.item == item);
        let out = read.outs.iter().find(|o| o.item == n);
        let old = out.and_then(|o| Some((&o.state, o.open.as_ref()?, &*o.stayed)));

        if let Some(GameState::Dropped(why)) = begun.map(|g| &g.state) {
            let why = ChangeWhy::parse(why).unwrap_or(ChangeWhy::NoRoom);
            match old {
                Some((OutState::Open, open, _)) => {
                    self.names_back(open)?;
                    let step = OutStep::Dropped { why: why.key() };
                    let noted =
                        self.parted(|_, parts| parts.journal.out(n, step).map_err(journal_full));
                    noted.map_err(End::Stop)?;
                }
                Some((OutState::Done | OutState::Undoing, open, stayed)) => {
                    self.come_back(n, open, stayed)?;
                }
                Some((OutState::Undone, open, _)) => {
                    let _ = restore_rows(self.db, self.leave.storage(), open);
                }
                _ => {}
            }
            self.report.failed.push((c.out.id.clone(), why));
            return Ok(true);
        }
        let is_there = begun.is_some_and(|g| g.state == GameState::Done);
        match old {
            Some((state @ (OutState::Going | OutState::Done), open, stayed)) => {
                let stayed = match state {
                    OutState::Going => self.go_on(n, open, is_there)?,
                    _ => {
                        let _ = forget_game(self.db, self.leave.storage(), open, stayed);
                        stayed.to_vec()
                    }
                };
                let done = match is_there {
                    true => Ok((open.clone(), stayed)),
                    false => self.new_one(n, c, open, stayed, begun),
                };
                match done {
                    Ok((open, stayed)) => self.changed(n, &open, stayed, Some(read))?,
                    Err(End::CameBack(why)) => self.report.failed.push((c.out.id.clone(), why)),
                    Err(end) => return Err(end),
                }
                Ok(true)
            }
            Some((OutState::Open, open, _)) if is_there => {
                let going = self
                    .parted(|_, parts| parts.journal.out(n, OutStep::Going).map_err(journal_full));
                going.map_err(End::Stop)?;
                let stayed = self.go_on(n, open, is_there)?;
                self.changed(n, open, stayed, Some(read))?;
                Ok(true)
            }
            old => {
                if let Some(begun) = begun {
                    self.clear(begun)?;
                }
                if let Some((OutState::Open, open, _)) = old {
                    self.names_back(open)?;
                }
                Ok(false)
            }
        }
    }

    /// `is_there`: the new one has its names.
    fn go_on(&mut self, n: usize, open: &OutgoingGame, is_there: bool) -> Result<Vec<String>, End> {
        let new = open.replaced_by.as_deref().filter(|_| is_there);
        let new = new.unwrap_or_default();
        (self.removing(|r| r.go_on(n, open, new))).map_err(after_the_new_one)
    }

    fn names_back(&mut self, open: &OutgoingGame) -> Result<(), End> {
        (self.removing(|r| r.names_back(open))).map_err(after_the_new_one)
    }

    /// Takes away what there is of a new one that did not get to its end.
    fn clear(&mut self, begun: &JobGame) -> Result<(), End> {
        let Some(open) = &begun.open else {
            return Ok(());
        };
        let cleared = self.copying(HashSet::new(), |run| {
            run.card.asides_back(run.journal.job(), open);
            let named = begun.ready.as_deref().filter(|_| begun.may_have_names);
            run.take_back(begun.item, open, named)
        });
        cleared.map_err(End::Stop)
    }

    /// The lists of the console, and the end of the job. `first`: a number
    /// that nothing of the job has.
    fn end(mut self, first: usize) -> Result<ChangeReport, DeviceError> {
        let (planned, changes) = (self.planned, self.changes);
        let mut dirs: BTreeMap<&str, (&str, Vec<Swapped>)> = BTreeMap::new();
        for c in self.swapped.iter().map(|&n| &changes[n]) {
            if let (Some(old), Some(new)) = (&c.out.in_list, &c.listed) {
                let list = dirs.entry(&new.dir).or_insert((&c.out.system, Vec::new()));
                list.1.push(Swapped {
                    old: old.rom.clone(),
                    new: new.rom.clone(),
                    name: new.name.clone(),
                });
            }
        }
        let pictures: Vec<&PlannedGame> = self.pictures.iter().map(|&i| &planned[i]).collect();
        for of in pictures
            .iter()
            .filter_map(|p| Some((p.in_list.as_ref()?, &p.system)))
        {
            dirs.entry(&of.0.dir).or_insert((of.1, Vec::new()));
        }
        for (k, (dir, (system, games))) in dirs.into_iter().enumerate() {
            if self.report.paused.is_some() {
                break;
            }
            let of = Unlisted {
                item: first + k,
                system,
                dir,
                roms: &[],
            };
            let cancel = self.env.cancel;
            let data_dir = self.env.data_dir;
            let done = self.parted(|card, parts| {
                let art = art_in(card, dir, pictures.iter().copied());
                let olds: Vec<&str> = games.iter().map(|g| &*g.old).collect();
                let others = others(card, dir, &olds);
                let edit = |list: Option<&str>| {
                    let swapped = match list {
                        Some(list) => swap_versions(list, &games, &others)?,
                        None => None,
                    };
                    let with = match art.is_empty() {
                        true => None,
                        false => add(swapped.as_deref().or(list), &art)?,
                    };
                    Ok(with.or(swapped))
                };
                let (journal, temps) = (&mut parts.journal, &mut parts.temps);
                edit_list(card, journal, data_dir, &of, temps, cancel, &edit)
            });
            match done {
                Ok(true) => self.report.lists.push(system.to_string()),
                Ok(false) => {}
                Err(Stop::Drop(why)) => self.report.lists_failed.push((system.to_string(), why)),
                Err(Stop::Kill) => return Err(DeviceError::Cancelled),
                Err(Stop::Pause(why)) => self.report.paused = Some(why),
            }
        }
        let parts = self.parts.take().filter(|_| self.report.paused.is_none());
        if let Some(parts) = parts {
            parts.journal.finish()?;
        }
        if self.rows_lack {
            // They are made again from the journal the next time too.
            let _ = store_again(self.db, self.env.data_dir, &self.report.job);
        }
        Ok(self.report)
    }
}

/// Once the new one has its name, or the old one began to go, there is no way
/// back in the middle: the job waits.
fn after_the_new_one(halt: Halt) -> End {
    match halt {
        Halt::Drop(_) => End::Stop(NO_PARTS),
        Halt::Stop(stop) => End::Stop(stop),
    }
}
