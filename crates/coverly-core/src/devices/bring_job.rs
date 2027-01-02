//! Bringing the games of a [`BringPlan`] to the library (devices spec V36):
//! a job of its own for each location, that reads the card and never writes
//! on it. A game is in the library when all its files are.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use super::bring::{
    only_litter, plan_bring, BesideGame, BringLeg, BringPlan, BringQuery, BroughtGame, NotBrought,
    NotBroughtGame,
};
use super::bring_undo::is_gone;
use super::card_file::WriteEnv;
use super::copy::{act, Act, Step};
use super::evidence::Evidence;
use super::gather::{is_learned, only_track};
use super::journal::{paused_job, DeviceTag};
use super::kept::kept_games;
use super::lease::StorageLease;
use super::leave::{hold_to_read, OpenCard};
use super::may_go::{is_as, same_bytes, Came as Brought, MayGo, Places};
use super::pairs::{
    connected_roots, library_files, note_evidence, pair_games, pass_to, Noted, Rows, ToRead,
};
use super::read::{unix_now, ReadEnv};
use super::resume::storage_of;
use super::{real_file, DeviceError, NoWay, Spot};
use crate::dedupe::source::DatLookup;
use crate::library::import::{resumable_job, ImportCounts, ImportMode, ImportStatus};
use crate::library::job_disks::{check_job_places, confirm_claimed, job_disks, same_time};
use crate::library::moves::check_place;
use crate::library::snapshot::{scan_root, sync_checked};
use crate::library::{LibraryDb, LibraryDbError};
use crate::organize::apply::free_space;
use crate::organize::{ImportTag, OrganizeItem, OrganizePlan};
use crate::profiles::Profile;
use crate::scan::{NotYet, ScanOptions};
use crate::systems::SystemDb;
use crate::time::now_unix;
use crate::write::bring::{
    bring_jobs, bring_lines, is_undoing, saved_plan, BringLines, Came, CameFile,
};
use crate::write::{
    list_jobs, mtime_ns, name_key, new_group_id, put_asides_back, same_folder, Collision,
    Fingerprint, HeldDisks, JobDisks, JobKind, JobMeta, JobSummary, JournalTag, LocationTag,
    MoveOutcome, WriteError, Writer,
};

/// What the user saw and said yes to. It is planned again right before, and
/// nothing is done if it is not the same any more.
pub struct BringOrder<'a> {
    pub device: &'a str,
    /// Of the games of the card.
    pub games: &'a [String],
    pub also_incomplete: &'a HashSet<String>,
    pub other_name: &'a HashSet<String>,
    /// [`BringPlan::stamp`]
    pub stamp: &'a str,
}

/// What bringing needs besides the card.
pub struct BringEnv<'a> {
    pub write: WriteEnv<'a>,
    /// The folder of the library's database.
    pub library_dir: &'a Path,
    /// Where the journals are.
    pub data_dir: &'a Path,
    pub systems: &'a SystemDb,
    /// The one of the library.
    pub layout: &'a Profile,
    /// How its locations are scanned.
    pub scan: &'a ScanOptions,
    pub dats: &'a dyn DatLookup,
    pub cancel: &'a AtomicBool,
    pub progress: &'a dyn Fn(&BringProgress),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BringProgress {
    /// From 1.
    pub game: usize,
    pub games: usize,
    pub title: String,
    pub bytes: u64,
    pub total: u64,
}

/// Why it stopped before its end. It can go on from there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum BringPaused {
    /// The card is not there any more, or it is another one.
    Card,
    /// The disk of a location is not.
    Library {
        root_id: String,
    },
    Full {
        root_id: String,
    },
    /// Nothing can be written there.
    Denied {
        root_id: String,
    },
    /// The journal cannot grow.
    ComputerFull,
    /// The user stopped it.
    Stopped,
}

/// How the part of one location ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BroughtLeg {
    pub root_id: String,
    /// Both `None`: it did not start, because one before it stopped.
    pub import_id: Option<String>,
    pub job: Option<String>,
    pub status: ImportStatus,
    pub counts: ImportCounts,
}

/// A game that did not come whole, and what came of it is nowhere else now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OnlyCopy {
    pub id: String,
    pub title: String,
    /// From the folder of its location.
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BringReport {
    /// What its jobs have in common, when they are several.
    pub group: Option<String>,
    pub legs: Vec<BroughtLeg>,
    /// The ids on the card of the games that came whole.
    pub games: Vec<String>,
    /// The ones that were going to come and did not.
    pub left: Vec<NotBroughtGame>,
    pub only_copies: Vec<OnlyCopy>,
    pub paused: Option<BringPaused>,
    /// Games that a paused job did not bring yet.
    pub waiting: usize,
    /// Games of the locations that did not begin, because one before them
    /// stopped. Going on does not bring them: they are chosen again.
    pub not_begun: usize,
    /// They came, and the library could not be read again after it.
    pub unread: bool,
}

/// The plan of a job as it is kept beside its journal: the one of any import,
/// and which games of the card it is of.
#[derive(Serialize)]
struct Saved<'a> {
    #[serde(flatten)]
    plan: &'a OrganizePlan,
    bring: &'a SavedGames,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SavedGames {
    root_id: String,
    storage: String,
    games: Vec<BroughtGame>,
    /// How many go to the locations after this one.
    #[serde(default)]
    rest: usize,
}

pub(super) fn saved(data_dir: &Path, job: &str) -> Result<BringLeg, DeviceError> {
    saved_with_rest(data_dir, job).map(|(leg, _)| leg)
}

/// Also how many games went to the locations after its own.
fn saved_with_rest(data_dir: &Path, job: &str) -> Result<(BringLeg, usize), DeviceError> {
    #[derive(Deserialize)]
    struct Saved {
        #[serde(flatten)]
        plan: OrganizePlan,
        bring: SavedGames,
    }
    let text = saved_plan(data_dir, job).map_err(|_| DeviceError::ListLost)?;
    let saved: Saved = serde_json::from_slice(&text).map_err(|_| DeviceError::ListLost)?;
    let leg = BringLeg {
        root_id: saved.bring.root_id,
        plan: saved.plan,
        games: saved.bring.games,
    };
    Ok((leg, saved.bring.rest))
}

/// The folders of the connected locations, each with its disk held from
/// before anything is asked of it.
pub(super) struct Shelves {
    pub paths: HashMap<String, PathBuf>,
    held: HashMap<String, HeldDisks>,
}

impl Shelves {
    /// `card`: where what is copied comes from, when it is there.
    pub fn of(db: &LibraryDb, env: &BringEnv, card: Option<&Path>) -> Result<Shelves, DeviceError> {
        let paths: HashMap<String, PathBuf> = (db.roots(env.write.resolver)?.into_iter())
            .filter_map(|r| Some((r.id, r.path?)))
            .collect();
        let held = (paths.iter())
            .map(|(id, path)| (id.clone(), HeldDisks::of(path, card.unwrap_or(path))))
            .collect();
        Ok(Shelves { paths, held })
    }
}

/// Brings the games of `order` to the library. What stops it leaves the job
/// paused, with the games before whole.
pub fn bring_games(
    db: &mut LibraryDb,
    order: &BringOrder,
    env: &BringEnv,
) -> Result<BringReport, DeviceError> {
    let device = db.device(order.device)?;
    let storage = (device.storages.first())
        .ok_or(DeviceError::NotFound)?
        .id
        .clone();
    let _lease = StorageLease::take(env.library_dir, &storage)?;
    if let Some(job) = paused_job(env.data_dir, &storage)? {
        return Err(DeviceError::Busy { job });
    }
    let card = hold_to_read(db, &storage, &env.write)?;
    let shelves = Shelves::of(db, env, Some(&card.path))?;
    let query = BringQuery {
        systems: env.systems,
        resolver: env.write.resolver,
        layout: env.layout,
        also_incomplete: order.also_incomplete,
        other_name: order.other_name,
        cancel: env.cancel,
    };
    let plan = plan_bring(db, &device, &card.path, order.games, &query)?;
    if plan.stamp != order.stamp {
        return Err(DeviceError::ChoiceChanged);
    }
    if plan.is_empty() {
        return Err(DeviceError::BadChoice);
    }
    for leg in &plan.legs {
        is_elsewhere(&leg.plan.target_root, &card.path)?;
        has_room(leg, 0)?;
    }
    settle(db, env)?;

    let tag = DeviceTag::of(db, &storage)?;
    let mut report = BringReport {
        group: (plan.legs.len() > 1).then(new_group_id),
        ..BringReport::default()
    };
    let bar = Bar::of(env, &plan.legs);
    let run = Run {
        env,
        card: &card,
        shelves: &shelves,
        brought: names_of(&plan.legs),
        bar: &bar,
    };
    for (n, leg) in plan.legs.iter().enumerate() {
        if report.paused.is_some() {
            report.waiting += leg.games.len();
            report.not_begun += leg.games.len();
            report.legs.push(BroughtLeg {
                root_id: leg.root_id.clone(),
                import_id: None,
                job: None,
                status: ImportStatus::Planned,
                counts: ImportCounts::default(),
            });
            continue;
        }
        let rest = plan.legs[n + 1..].iter().map(|l| l.games.len()).sum();
        run.begin(db, &plan, (leg, rest), &tag, &mut report)?;
    }
    pair_again(db, &device.id, env, &mut report);
    Ok(report)
}

/// Goes on with `job`, an import that stopped, wherever its card is now. Only
/// its location: one that had not started is planned again.
pub fn resume_bring(
    db: &mut LibraryDb,
    job: &str,
    env: &BringEnv,
) -> Result<BringReport, DeviceError> {
    let (device, storage) = {
        let tag = bring_lines(env.data_dir, job)?.tag;
        its_storage(db, &tag)?
    };
    let _lease = StorageLease::take(env.library_dir, &storage)?;
    // Nobody else goes on with it from here.
    let mut lines = bring_lines(env.data_dir, job)?;
    if is_undoing(env.data_dir, job) {
        return Err(DeviceError::WasUndoing { job: job.into() });
    }
    if lines.complete {
        return Err(DeviceError::Ended { job: job.into() });
    }
    if let Some(other) = paused_job(env.data_dir, &storage)?.filter(|j| j != job) {
        return Err(DeviceError::Busy { job: other });
    }
    let card = hold_to_read(db, &storage, &env.write)?;
    let shelves = Shelves::of(db, env, Some(&card.path))?;
    let (mut leg, rest) = saved_with_rest(env.data_dir, job)?;
    if leg.plan.target_root != lines.root {
        return Err(DeviceError::ListLost);
    }
    let (root, disk) = find_location(db, env, job, &lines.root)?;
    lines.move_to(&root);
    leg.plan.target_root = root;
    is_elsewhere(&lines.root, &card.path)?;
    let came = lines.files.iter().filter_map(|f| match f.came {
        Came::Done(fp) => Some(fp.size),
        _ => None,
    });
    has_room(&leg, came.sum())?;
    settle(db, env)?;

    // Where the card is now, and not where the journal says it was.
    leg.plan.source_root.clone_from(&card.path);
    let import = lines.import.as_ref().map(|tag| tag.import_id.clone());
    let row = (import.as_ref())
        .map(|id| db.import(id))
        .transpose()?
        .filter(|row| row.job_id.as_deref().is_none_or(|j| j == job));
    let _import = (row.as_ref())
        .map(|row| db.reclaim_import(&row.id))
        .transpose()?;
    let import = row.as_ref().map(|row| &*row.id);
    let writer = match Writer::resume_bring(&lines.root, Some(&card.path), env.data_dir, job) {
        Ok(writer) => writer,
        Err(e) => {
            if let Some(row) = &row {
                let counts = row.counts.clone().unwrap_or_default();
                db.finish_import(&row.id, ImportStatus::Paused, &counts, now_unix())?;
            }
            return Err(e.into());
        }
    };
    if let Some(import) = import {
        db.set_import_job(import, job)?;
    }
    let mut report = BringReport {
        group: lines.group.clone(),
        // It had not ended, so none of them had begun.
        not_begun: rest,
        ..BringReport::default()
    };
    let legs = [leg];
    let bar = Bar::of(env, &legs);
    let run = Run {
        env,
        card: &card,
        shelves: &shelves,
        brought: names_of(&legs),
        bar: &bar,
    };
    disk.still_there()?;
    for (item, path) in names_back(job, &lines) {
        let game = legs[0].games.iter().find(|g| g.item == item);
        report.only_copies.push(OnlyCopy {
            id: game.map_or(String::new(), |g| g.id.clone()),
            title: game.map_or(String::new(), |g| g.title.clone()),
            files: vec![crate::library::snapshot::rel(&path, &lines.root)],
        });
    }
    run.go(db, &legs[0], writer, Some(&lines), import, &mut report)?;
    pair_again(db, &device, env, &mut report);
    Ok(report)
}

/// The device and the card of `tag` as they are known now. One whose device was forgotten and
/// added again is the same only if its disk says so.
pub(super) fn its_storage(
    db: &LibraryDb,
    tag: &DeviceTag,
) -> Result<(String, String), DeviceError> {
    let (device, id) = storage_of(db, tag)?;
    let now = db.device_storage(&id)?;
    match id == tag.storage || now.volume_serial == tag.serial {
        true => Ok((device.id, id)),
        false => Err(DeviceError::NotTheSame),
    }
}

/// Where the location of `job`, that was at `root`, is now: its disk, the one
/// that the job wrote on, may have come back at another path. It is held from
/// before it was asked about.
pub(super) fn find_location(
    db: &LibraryDb,
    env: &BringEnv,
    job: &str,
    root: &Path,
) -> Result<(PathBuf, HeldDisks), DeviceError> {
    let all = list_jobs(env.data_dir)?;
    let summary = (all.into_iter().find(|j| j.job == job)).ok_or(DeviceError::NotFound)?;
    // The card is asked about by its tag, and not by its path.
    let of_library = JobSummary {
        source_root: None,
        ..summary
    };
    let r = env.write.resolver;
    let held = HeldDisks::of(root, root);
    match check_job_places(db, r, &of_library) {
        Ok(()) => Ok((root.to_path_buf(), held)),
        Err(LibraryDbError::LocationMoved { path, .. }) => {
            let held = HeldDisks::of(&path, &path);
            check_job_places(db, r, &of_library.at(&path))?;
            Ok((path, held))
        }
        Err(e) => Err(e.into()),
    }
}

/// Gives the files that `job` was about to delete when it stopped their names
/// again. The ones whose name another file has by now, by their items: where
/// they are.
pub(super) fn names_back(job: &str, lines: &BringLines) -> Vec<(usize, PathBuf)> {
    let mut items: BTreeMap<usize, Vec<PathBuf>> = BTreeMap::new();
    for f in &lines.files {
        items.entry(f.item).or_default().push(f.target.clone());
    }
    (items.into_iter())
        .flat_map(|(item, files)| {
            let renamed = put_asides_back(job, &files);
            renamed.into_iter().map(move |path| (item, path))
        })
        .collect()
}

/// An import that a program left when it died would stop this one for ever.
pub(super) fn settle(db: &mut LibraryDb, env: &BringEnv) -> Result<(), DeviceError> {
    db.settle_interrupted(&|import, job| resumable_job(env.data_dir, import, job))?;
    Ok(())
}

/// The next comparison says it too, so that it fails is no matter.
fn pair_again(db: &mut LibraryDb, device: &str, env: &BringEnv, report: &mut BringReport) {
    report.unread |= pair_games(db, device, env.dats).is_err();
}

/// The location is not on the card by another route, a link or another mount
/// of it, nor the card in the location: what comes would be written on it.
fn is_elsewhere(root: &Path, card: &Path) -> Result<(), DeviceError> {
    let inside = |a: &Path, b: &Path| {
        let a = fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
        a.ancestors().any(|up| same_folder(up, b))
    };
    match inside(root, card) || inside(card, root) {
        true => Err(DeviceError::IsLibrary),
        false => Ok(()),
    }
}

/// Room for what is left of a leg, of which `came` bytes are there.
fn has_room(leg: &BringLeg, came: u64) -> Result<(), DeviceError> {
    let sum: u64 = leg.games.iter().map(|g| g.bytes).sum();
    let sum = sum.saturating_sub(came);
    let needed = sum.saturating_add(sum.div_ceil(100));
    match free_space(&leg.plan.target_root) {
        Some(free) if sum > 0 && free < needed => Err(DeviceError::NoSpace {
            root_id: leg.root_id.clone(),
            needed,
            free,
        }),
        _ => Ok(()),
    }
}

/// The places of an item, as absolute paths, each with its file of the card.
fn places_of(plan: &OrganizePlan, item: &OrganizeItem) -> Vec<(String, PathBuf)> {
    let to = item.target.iter().chain(&item.set_targets);
    (item.sources.iter().zip(to))
        .map(|(from, to)| {
            let from = from.to_string_lossy().replace('\\', "/");
            (from, plan.target_root.join(to))
        })
        .collect()
}

fn names_of(legs: &[BringLeg]) -> HashSet<String> {
    (legs.iter())
        .flat_map(|leg| leg.plan.items.iter().map(move |i| places_of(&leg.plan, i)))
        .flatten()
        .map(|(_, to)| name_key(&to.to_string_lossy()))
        .collect()
}

/// How far all of it is.
struct Bar<'a> {
    tell: &'a dyn Fn(&BringProgress),
    now: Cell<(usize, u64)>,
    games: usize,
    total: u64,
}

impl<'a> Bar<'a> {
    fn of(env: &BringEnv<'a>, legs: &[BringLeg]) -> Bar<'a> {
        let games = || legs.iter().flat_map(|l| &l.games);
        Bar {
            tell: env.progress,
            now: Cell::new((0, 0)),
            games: games().count(),
            total: games().map(|g| g.bytes).sum(),
        }
    }

    fn tell(&self, game: &BroughtGame) {
        let (n, bytes) = self.now.get();
        (self.tell)(&BringProgress {
            game: n,
            games: self.games,
            title: game.title.clone(),
            bytes,
            total: self.total,
        });
    }

    fn begins(&self, game: &BroughtGame) {
        let (n, bytes) = self.now.get();
        self.now.set((n + 1, bytes));
        self.tell(game);
    }

    fn more(&self, game: &BroughtGame, bytes: u64) {
        let (n, before) = self.now.get();
        self.now.set((n, before + bytes));
        self.tell(game);
    }
}

/// Why a game did not get to its end.
enum Halt {
    /// Only this game.
    Out(NotBrought),
    Pause(BringPaused),
    /// The program is killed: nothing else runs.
    Kill,
    Broke(DeviceError),
}

impl From<DeviceError> for Halt {
    fn from(e: DeviceError) -> Halt {
        match e {
            DeviceError::Cancelled => Halt::Pause(BringPaused::Stopped),
            e => Halt::Broke(e),
        }
    }
}

/// How the games of a leg ended.
#[derive(Default)]
struct Ended {
    came: Vec<String>,
    left: Vec<NotBroughtGame>,
    only: Vec<OnlyCopy>,
    paused: Option<BringPaused>,
    waiting: usize,
}

struct Run<'a> {
    env: &'a BringEnv<'a>,
    card: &'a OpenCard,
    shelves: &'a Shelves,
    /// The places of all that comes, by [`name_key`].
    brought: HashSet<String>,
    bar: &'a Bar<'a>,
}

/// An item, and what an earlier run did of it.
struct One<'a> {
    leg: &'a BringLeg,
    item: &'a OrganizeItem,
    prior: &'a [&'a CameFile],
    /// The folders that the job made before.
    dirs: &'a HashSet<&'a Path>,
    resumed: bool,
}

impl Run<'_> {
    fn begin(
        &self,
        db: &mut LibraryDb,
        plan: &BringPlan,
        (leg, rest): (&BringLeg, usize),
        tag: &DeviceTag,
        report: &mut BringReport,
    ) -> Result<(), DeviceError> {
        let (env, r) = (self.env, self.env.write.resolver);
        let root = &leg.plan.target_root;
        check_place(db, r, &leg.root_id, root)?;
        let library = db.library()?.ok_or(DeviceError::NotFound)?.id;
        let disks = job_disks(r, root, Some(&self.card.path));
        let volume = r.identity(&self.card.path).map(|v| v.id);
        let (row, _lease) = db.claim_import(
            &leg.root_id,
            &self.card.path,
            volume.as_deref(),
            ImportMode::Copy,
            now_unix(),
        )?;
        confirm_claimed(db, r, &row.id, disks.as_ref(), &leg.plan)?;
        let games = SavedGames {
            root_id: leg.root_id.clone(),
            storage: plan.storage_id.clone(),
            games: leg.games.clone(),
            rest,
        };
        let saved = Saved {
            plan: &leg.plan,
            bring: &games,
        };
        let meta = JobMeta {
            kind: JobKind::Bring,
            source_root: Some(self.card.path.clone()),
            import: Some(ImportTag {
                library_id: library.clone(),
                import_id: row.id.clone(),
            }),
            tag: JournalTag {
                group: report.group.clone(),
                location: Some(LocationTag {
                    library_id: library,
                    root_id: leg.root_id.clone(),
                }),
                // The card is asked about by what its tag says.
                disks: disks.map(|d| JobDisks { source: None, ..d }),
                held: self.shelves.held.get(&leg.root_id).cloned(),
            },
            device: Some(tag.clone()),
            plan: Some(serde_json::to_vec(&saved).map_err(|_| DeviceError::ListLost)?),
            ..JobMeta::default()
        };
        let writer = match Writer::begin_with(root, env.data_dir, meta) {
            Ok(writer) => writer,
            Err(e) => {
                let none = ImportCounts::default();
                let _ = db.finish_import(&row.id, ImportStatus::Failed, &none, now_unix());
                return Err(e.into());
            }
        };
        db.set_import_job(&row.id, writer.job_id())?;
        self.go(db, leg, writer, None, Some(&row.id), report)
    }

    /// Brings what is missing of `leg`, and says how it ended in the library
    /// and in `report`.
    fn go(
        &self,
        db: &mut LibraryDb,
        leg: &BringLeg,
        mut writer: Writer,
        before: Option<&BringLines>,
        import: Option<&str>,
        report: &mut BringReport,
    ) -> Result<(), DeviceError> {
        let job = writer.job_id().to_string();
        let mut ended = match self.games(db, leg, &mut writer, before) {
            Ok(ended) => ended,
            Err(Halt::Broke(e)) => {
                if let Some(import) = import {
                    let none = ImportCounts::default();
                    db.finish_import(import, ImportStatus::Paused, &none, now_unix())?;
                }
                return Err(e);
            }
            // As when the program dies.
            Err(_) => return Err(DeviceError::Cancelled),
        };
        let mut kept = Some(job.clone());
        if ended.paused.is_none() {
            // One that goes on had them before, and ends.
            if writer.has_entries() || before.is_some() {
                if writer.finish().is_err() {
                    ended.paused = Some(BringPaused::ComputerFull);
                }
            } else {
                writer.discard()?;
                kept = None;
            }
        }
        let status = match ended.paused {
            Some(_) => ImportStatus::Paused,
            None if ended.came.is_empty() => ImportStatus::Failed,
            None => ImportStatus::Done,
        };
        let counts = ImportCounts {
            copied: ended.came.len(),
            failed: ended.left.len(),
            ..ImportCounts::default()
        };
        if let Some(import) = import {
            db.finish_import(import, status, &counts, now_unix())?;
        }
        report.unread |= self.look_again(db, leg, &job, &ended.came).is_err();
        report.legs.push(BroughtLeg {
            root_id: leg.root_id.clone(),
            import_id: import.map(str::to_string),
            job: kept,
            status,
            counts,
        });
        report.games.append(&mut ended.came);
        report.left.append(&mut ended.left);
        report.only_copies.append(&mut ended.only);
        report.paused = ended.paused;
        report.waiting += ended.waiting;
        Ok(())
    }

    fn games(
        &self,
        db: &LibraryDb,
        leg: &BringLeg,
        writer: &mut Writer,
        before: Option<&BringLines>,
    ) -> Result<Ended, Halt> {
        let mut prior: HashMap<usize, Vec<&CameFile>> = HashMap::new();
        let mut dirs = HashSet::new();
        // Nobody knows whether the last one was looked at after it came.
        let mut last = None;
        if let Some(before) = before {
            for f in &before.files {
                prior.entry(f.item).or_default().push(f);
                last = last.max(Some(f.item));
            }
            dirs = before.dirs.iter().map(PathBuf::as_path).collect();
        }
        let mut ended = Ended::default();
        for (n, (item, game)) in leg.plan.items.iter().zip(&leg.games).enumerate() {
            self.bar.begins(game);
            let one = One {
                leg,
                item,
                prior: prior.get(&item.id).map_or(&[], |p| &p[..]),
                dirs: &dirs,
                resumed: before.is_some(),
            };
            let out = |why: NotBrought| NotBroughtGame {
                id: game.id.clone(),
                title: game.title.clone(),
                system: game.system.clone(),
                why,
            };
            let done = match one.is_settled(last) {
                Some(Ok(())) => {
                    self.bar.more(game, game.bytes);
                    Ok(())
                }
                Some(Err(why)) => Err(Halt::Out(why)),
                None => self.game(db, writer, &one, game, &mut ended.only),
            };
            match done {
                Ok(()) => ended.came.push(game.id.clone()),
                Err(Halt::Out(why)) => ended.left.push(out(why)),
                Err(Halt::Pause(paused)) => {
                    ended.paused = Some(paused);
                    ended.waiting = leg.games.len() - n;
                    break;
                }
                Err(halt) => return Err(halt),
            }
        }
        Ok(ended)
    }

    /// That the card and the location are the ones it began with, and the
    /// user did not stop it. Asked before each thing.
    fn there(&self, writer: &Writer, leg: &BringLeg) -> Result<(), Halt> {
        if self.env.cancel.load(Ordering::Relaxed) {
            return Err(Halt::Pause(BringPaused::Stopped));
        }
        if !self.card.hold.still_there(self.env.write.resolver) {
            return Err(Halt::Pause(BringPaused::Card));
        }
        if writer.still_there().is_err() {
            let root_id = leg.root_id.clone();
            return Err(Halt::Pause(BringPaused::Library { root_id }));
        }
        Ok(())
    }

    fn at(&self, step: Step, path: &Path) -> Result<(), Halt> {
        match act(step, path) {
            Act::Go => Ok(()),
            Act::Kill => Err(Halt::Kill),
            Act::Fail(_) => Err(Halt::Out(NotBrought::Unreadable)),
        }
    }

    /// What an error of the writer stops.
    fn broke(&self, writer: &Writer, leg: &BringLeg, from: &str, e: WriteError) -> Halt {
        if let Err(halt) = self.there(writer, leg) {
            return halt;
        }
        let root_id = leg.root_id.clone();
        let file = from.rsplit('/').next().unwrap_or(from).to_string();
        match e {
            WriteError::DiskFull => Halt::Pause(BringPaused::Full { root_id }),
            WriteError::Denied(path) if path.starts_with(&self.card.path) => {
                Halt::Out(NotBrought::Unreadable)
            }
            WriteError::Denied(_) => Halt::Pause(BringPaused::Denied { root_id }),
            WriteError::NameInvalid(_) => Halt::Out(NotBrought::BadName { file }),
            WriteError::OutsideRoot(_) => Halt::Out(NotBrought::Link),
            WriteError::NotAFile(_) => Halt::Out(NotBrought::Changed),
            WriteError::Io(e) => match e.kind() {
                // Of a disk it is `DiskFull`: this is the one of the journal.
                ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
                    Halt::Pause(BringPaused::ComputerFull)
                }
                ErrorKind::NotFound => Halt::Out(NotBrought::NotThere),
                ErrorKind::FileTooLarge => Halt::Out(NotBrought::TooBig { file }),
                _ => Halt::Out(NotBrought::Unreadable),
            },
            _ => Halt::Out(NotBrought::Unreadable),
        }
    }

    /// Brings the files of a game that are missing, or takes back what came
    /// of it.
    fn game(
        &self,
        db: &LibraryDb,
        writer: &mut Writer,
        one: &One,
        game: &BroughtGame,
        only: &mut Vec<OnlyCopy>,
    ) -> Result<(), Halt> {
        let places = places_of(&one.leg.plan, one.item);
        self.at(Step::Opened, &places[0].1)?;
        self.there(writer, one.leg)?;
        let mut came: Vec<Brought> = one.came();
        // What is not there now and has files of the game is made by the job.
        let mut dirs = one.new_dirs(&places);
        dirs.extend(
            one.dirs
                .iter()
                .map(|d| d.to_path_buf())
                .filter(|d| places.iter().any(|(_, to)| to.starts_with(d))),
        );
        let why = match self.files(writer, one, game, &places, &mut came) {
            Ok(()) => return self.at(Step::Done, &places[0].1),
            Err(Halt::Out(why)) => why,
            Err(halt) => return Err(halt),
        };
        // Not that it was the card that left.
        self.there(writer, one.leg)?;
        let stayed = self.take_back(db, writer, one, &came)?;
        if stayed.is_empty() {
            writer.drop_empty_dirs(&dirs);
        } else {
            let root = &one.leg.plan.target_root;
            only.push(OnlyCopy {
                id: game.id.clone(),
                title: game.title.clone(),
                files: (stayed.iter())
                    .map(|p| crate::library::snapshot::rel(p, root))
                    .collect(),
            });
        }
        Err(Halt::Out(why))
    }

    fn files(
        &self,
        writer: &mut Writer,
        one: &One,
        game: &BroughtGame,
        places: &[(String, PathBuf)],
        came: &mut Vec<Brought>,
    ) -> Result<(), Halt> {
        let leg = one.leg;
        let item = Some(one.item.id);
        if let Some(own) = &one.item.own_folder {
            let own = leg.plan.target_root.join(own);
            let is_mine = one.dirs.contains(own.as_path());
            if !is_mine && fs::symlink_metadata(&own).is_ok() && !only_litter(&own) {
                return Err(Halt::Out(taken(&own, leg)));
            }
        }
        // All of them, before any other is copied.
        let mut seen = Vec::with_capacity(places.len());
        for (n, (from, _)) in places.iter().enumerate() {
            let now = self.look(writer, leg, from)?;
            let fp = one.item.fps[n];
            let same = match one.resumed {
                true => now.1 == fp.size && same_time(now.2, fp.mtime_ns),
                false => (now.1, now.2) == (fp.size, fp.mtime_ns),
            };
            let done = one.done(from);
            let same = same
                && match &done {
                    Some(fp) => is_as(&now.0, fp, self.env.cancel)?,
                    None => true,
                };
            if !same {
                self.there(writer, leg)?;
                return Err(Halt::Out(NotBrought::Changed));
            }
            seen.push(now);
        }
        let folders: HashSet<PathBuf> = (places.iter())
            .filter_map(|(_, to)| Some(to.parent()?.to_path_buf()))
            .collect();
        if one.resumed {
            writer.clean_temps(&folders.into_iter().collect::<Vec<_>>());
        }
        for ((from, to), (path, size, date)) in places.iter().zip(&seen) {
            self.there(writer, leg)?;
            let is_there = fs::symlink_metadata(to).is_ok();
            let begun = one.prior.iter().find(|f| f.from == *from);
            if let Some(f) = begun.filter(|_| is_there) {
                match (f.came, f.fp) {
                    (Came::Done(fp), _) => {
                        if !is_as(to, &fp, self.env.cancel)? {
                            return Err(Halt::Out(taken(to, leg)));
                        }
                    }
                    // It had its name when the program died, or was about to
                    // be deleted. Only if it is what the card has.
                    (Came::Begun, _) | (Came::Back, Some(_)) => {
                        let Some(fp) = same_bytes(to, path, self.env.cancel)? else {
                            self.there(writer, leg)?;
                            came.retain(|c| c.target != *to);
                            return Err(Halt::Out(taken(to, leg)));
                        };
                        (writer.it_came(to, path, fp, one.item.id))
                            .map_err(|e| self.broke(writer, leg, from, e))?;
                        came.retain(|c| c.target != *to);
                        came.push(Brought {
                            target: to.clone(),
                            from: from.clone(),
                            fp: Some(fp),
                        });
                    }
                    (Came::Back, None) => return Err(Halt::Out(taken(to, leg))),
                }
                self.bar.more(game, *size);
                continue;
            }
            came.retain(|c| c.target != *to);
            match writer.copy_file(path, to, Collision::Skip, item) {
                Ok(MoveOutcome::Copied { .. }) => {
                    came.push(Brought {
                        target: to.clone(),
                        from: from.clone(),
                        fp: writer.made(to),
                    });
                }
                Ok(_) => {
                    // It is of somebody: no undo looks at it.
                    (writer.goes_back(to, one.item.id))
                        .map_err(|e| self.broke(writer, leg, from, e))?;
                    return Err(Halt::Out(taken(to, leg)));
                }
                Err(e) => return Err(self.broke(writer, leg, from, e)),
            }
            self.at(Step::Written, to)?;
            // What was copied is what was going to be.
            let now = self.look(writer, leg, from)?;
            if (now.1, now.2) != (*size, *date) {
                return Err(Halt::Out(NotBrought::Changed));
            }
            self.bar.more(game, *size);
        }
        Ok(())
    }

    /// A file of the card as it is now.
    fn look(
        &self,
        writer: &Writer,
        leg: &BringLeg,
        from: &str,
    ) -> Result<(PathBuf, u64, i64), Halt> {
        let found = real_file(&self.card.path, from);
        if let Ok((path, meta)) = &found {
            if let Ok(date) = meta.modified() {
                return Ok((path.clone(), meta.len(), mtime_ns(date)));
            }
        }
        self.there(writer, leg)?;
        Err(Halt::Out(match found {
            Err(NoWay::Link) => NotBrought::Link,
            Err(NoWay::Io(e)) if e.kind() == ErrorKind::NotFound => NotBrought::NotThere,
            _ => NotBrought::Unreadable,
        }))
    }

    /// Deletes what came of a game, if all its bytes are somewhere else. What
    /// stays: all of it, if one is not.
    fn take_back(
        &self,
        db: &LibraryDb,
        writer: &mut Writer,
        one: &One,
        came: &[Brought],
    ) -> Result<Vec<PathBuf>, Halt> {
        let places = Places {
            resolver: self.env.write.resolver,
            card: Some((&self.card.path, &self.card.hold)),
            data_dir: self.env.data_dir,
            root: &one.leg.plan.target_root,
            roots: &self.shelves.paths,
            brought: &self.brought,
            cancel: self.env.cancel,
        };
        let job = writer.job_id().to_string();
        if let MayGo::Go(going) = places.may_go(db, came)? {
            for g in &going {
                self.at(Step::LookedAgain, &g.target)?;
                self.there(writer, one.leg)?;
                let from = (came.iter().find(|c| c.target == g.target))
                    .map_or(String::new(), |c| c.from.clone());
                if let Err(e) = take_one(writer, &places, g, &from, one.item.id, &job) {
                    return Err(self.broke(writer, one.leg, &from, e));
                }
                self.at(Step::Deleted, &g.target)?;
                if fs::symlink_metadata(&g.target).is_ok() {
                    break;
                }
            }
        }
        // One of somebody that has the name of one that had not come is not
        // in the list.
        Ok((came.iter().map(|c| c.target.clone()))
            .filter(|p| fs::symlink_metadata(p).is_ok())
            .collect())
    }

    /// Scans the location, without the games that are not whole, and notes
    /// what the copy knows of the bytes of both sides.
    fn look_again(
        &self,
        db: &mut LibraryDb,
        leg: &BringLeg,
        job: &str,
        came: &[String],
    ) -> Result<(), DeviceError> {
        let env = self.env;
        rescan(db, env, &leg.root_id)?;
        if came.is_empty() || !self.card.hold.still_there(env.write.resolver) {
            return Ok(());
        }
        // A discarded one has no journal, and nothing came of it.
        let lines = bring_lines(env.data_dir, job)?;
        let came: HashSet<&str> = came.iter().map(String::as_str).collect();
        let items: HashMap<usize, &BroughtGame> = (leg.games.iter())
            .filter(|g| came.contains(&*g.id))
            .map(|g| (g.item, g))
            .collect();
        let mut files: HashMap<&str, Vec<(&CameFile, Fingerprint)>> = HashMap::new();
        for f in &lines.files {
            if let (Some(game), Came::Done(fp)) = (items.get(&f.item), f.came) {
                files.entry(&game.id).or_default().push((f, fp));
            }
        }
        link(db, env, &self.card.path, leg, &files)
    }
}

/// Deletes one file that may go. The journal says it before, and that it is
/// there again if it stayed.
pub(super) fn take_one(
    writer: &mut Writer,
    places: &Places,
    going: &super::may_go::Going,
    from: &str,
    item: usize,
    job: &str,
) -> Result<bool, WriteError> {
    let source = writer.source_root().join(from);
    writer.it_came(&going.target, &source, going.fp, item)?;
    writer.goes_back(&going.target, item)?;
    let gone = match places.take(going, job) {
        Ok(gone) => gone,
        Err(e) if e.kind() == ErrorKind::NotFound => true,
        Err(_) => false,
    };
    if !gone {
        writer.it_came(&going.target, &source, going.fp, item)?;
    }
    Ok(gone)
}

fn taken(path: &Path, leg: &BringLeg) -> NotBrought {
    let path = crate::library::snapshot::rel(path, &leg.plan.target_root);
    NotBrought::NameTaken { path }
}

impl One<'_> {
    /// What it is when an earlier run got past it. `None`: there is something
    /// to do or to look at.
    fn is_settled(&self, last: Option<usize>) -> Option<Result<(), NotBrought>> {
        if self.prior.is_empty() || last == Some(self.item.id) {
            return None;
        }
        let places = places_of(&self.leg.plan, self.item);
        if !places.iter().all(|(from, _)| self.done(from).is_some()) {
            return None;
        }
        // The user may have moved or deleted it since: it is not brought again.
        let is_there = |f: &&CameFile| fs::symlink_metadata(&f.target).is_ok();
        Some(match self.prior.iter().all(is_there) {
            true => Ok(()),
            false => Err(NotBrought::NotThere),
        })
    }

    fn done(&self, from: &str) -> Option<Fingerprint> {
        self.prior.iter().find_map(|f| match f.came {
            Came::Done(fp) if f.from == from => Some(fp),
            _ => None,
        })
    }

    /// What an earlier run may have left.
    fn came(&self) -> Vec<Brought> {
        (self.prior.iter())
            .filter_map(|f| {
                let fp = match f.came {
                    Came::Done(fp) => Some(fp),
                    Came::Begun => None,
                    Came::Back => Some(f.fp?),
                };
                Some(Brought {
                    target: f.target.clone(),
                    from: f.from.clone(),
                    fp,
                })
            })
            .collect()
    }

    /// The folders of its files that are not there.
    fn new_dirs(&self, places: &[(String, PathBuf)]) -> Vec<PathBuf> {
        let root = &self.leg.plan.target_root;
        let mut out = HashSet::new();
        for (_, to) in places {
            let mut up = to.parent();
            while let Some(dir) = up.filter(|d| d.starts_with(root) && *d != root) {
                if fs::symlink_metadata(dir).is_ok() || !out.insert(dir.to_path_buf()) {
                    break;
                }
                up = dir.parent();
            }
        }
        out.into_iter().collect()
    }
}

/// Scans a location as it is now, without what is not whole.
pub(super) fn rescan(db: &mut LibraryDb, env: &BringEnv, root_id: &str) -> Result<(), DeviceError> {
    let root = db.resolve_root(root_id, env.write.resolver)?;
    let Some(path) = &root.path else {
        return Err(DeviceError::NotConnected);
    };
    let opts = ScanOptions {
        not_yet: not_yet(env.data_dir, root_id, path),
        ..env.scan.clone()
    };
    let scanned = scan_root(path, env.layout, env.systems, &opts);
    sync_checked(db, &root, &scanned, env.write.resolver, now_unix())?;
    Ok(())
}

/// After this many games [`link`] writes what it has.
const LINKED_AT_ONCE: usize = 64;

/// What [`link`] has of some games, to be written at once.
#[derive(Default)]
struct Linked {
    games: usize,
    /// With the games of the card that have the file.
    files: Vec<(Noted, Vec<String>)>,
    /// A game of the card, the one it was beside, and the one it is now.
    passed: Vec<(String, BesideGame, String)>,
}

impl Linked {
    fn write(&mut self, db: &LibraryDb) -> Result<(), DeviceError> {
        let now = std::mem::take(self);
        if now.files.is_empty() && now.passed.is_empty() {
            return Ok(());
        }
        let tx = Transaction::new_unchecked(db.conn(), TransactionBehavior::Immediate)?;
        for (id, beside, new) in &now.passed {
            pass_to(&tx, id, beside, new)?;
        }
        for (noted, games) in &now.files {
            noted.store(&tx, &Rows::Games(games))?;
        }
        tx.commit()?;
        Ok(())
    }
}

/// Notes the checksum that the copy got of each file, on the card and in the
/// library, if both are still as they were then. `files`: by the id of its
/// game on the card. The files are looked at with nobody waiting, and what was
/// seen is written for some games at a time.
fn link(
    db: &mut LibraryDb,
    env: &BringEnv,
    card: &Path,
    leg: &BringLeg,
    files: &HashMap<&str, Vec<(&CameFile, Fingerprint)>>,
) -> Result<(), DeviceError> {
    // Its device may have been forgotten since, and its games with it.
    let Some(storage) = storage_of_games(db, files)? else {
        return Ok(());
    };
    let read = ReadEnv {
        resolver: env.write.resolver,
        systems: env.systems,
        answers: env.write.answers,
        cancel: env.cancel,
    };
    let in_library = game_of_file(db, &leg.root_id)?;
    let mut roots = connected_roots(db, &read)?;
    roots.retain(|id, _| *id == leg.root_id);
    let root = &leg.plan.target_root;
    let now = unix_now();
    let note = |system: &str, t: ToRead, fp: &Fingerprint| -> Result<Option<Noted>, DeviceError> {
        let (Some(crc32), true) = (
            fp.crc32,
            t.size == fp.size && same_time(t.mtime_ns, fp.mtime_ns),
        ) else {
            return Ok(None);
        };
        let full = Evidence::Full {
            crc32,
            read_at: now,
        };
        match note_evidence(system, t, full) {
            // It changed since: it is read when it is compared.
            Err(DeviceError::Changed | DeviceError::Io(_)) => Ok(None),
            other => other.map(Some),
        }
    };
    let kept = kept_games(db, &storage)?;
    let mut games_of: HashMap<&str, Vec<String>> = HashMap::new();
    for g in &kept {
        for f in &g.files {
            games_of.entry(&f.rel_path).or_default().push(g.id.clone());
        }
    }
    let beside: HashMap<&str, &BesideGame> = (leg.games.iter())
        .filter_map(|b| Some((&*b.id, b.beside.as_ref()?)))
        .collect();
    let mut linked = Linked::default();
    for g in &kept {
        let Some(files) = files.get(&*g.id) else {
            continue;
        };
        let single = only_track(&g.system_id, g.files.iter().map(|f| &*f.rel_path));
        for f in g.files.iter().filter(|f| is_learned(&f.rel_path)) {
            let Some((_, fp)) = files.iter().find(|(c, _)| c.from == f.rel_path) else {
                continue;
            };
            let t = ToRead {
                at: Spot::card(card, &f.rel_path)?,
                rel_path: f.rel_path.clone(),
                root: None,
                size: f.size,
                mtime_ns: f.mtime_ns,
                known: f.evidence.clone(),
                only_track: single,
            };
            if let Some(noted) = note(&g.system_id, t, fp)? {
                let games = games_of.get(&*f.rel_path).cloned().unwrap_or_default();
                linked.files.push((noted, games));
            }
        }
        let places: HashMap<String, &Fingerprint> = (files.iter())
            .map(|(c, fp)| (crate::library::snapshot::rel(&c.target, root), fp))
            .collect();
        let ids: HashSet<&String> = (places.keys().filter_map(|rel| in_library.get(rel))).collect();
        if let (Some(beside), 1) = (beside.get(&*g.id), ids.len()) {
            for new in &ids {
                let passed = (g.id.clone(), (*beside).clone(), (*new).clone());
                linked.passed.push(passed);
            }
        }
        for id in ids {
            let mut all = library_files(db, id, &roots)?;
            let single = only_track(&g.system_id, all.iter().map(|t| &*t.rel_path));
            all.iter_mut().for_each(|t| t.only_track = single);
            for t in all {
                let Some(fp) = places.get(&t.rel_path) else {
                    continue;
                };
                if let Some(noted) = note(&g.system_id, t, fp)? {
                    linked.files.push((noted, Vec::new()));
                }
            }
        }
        linked.games += 1;
        if linked.games >= LINKED_AT_ONCE {
            linked.write(db)?;
        }
    }
    linked.write(db)
}

/// The game that each file of a location is of.
fn game_of_file(db: &LibraryDb, root_id: &str) -> Result<HashMap<String, String>, DeviceError> {
    let mut query = db.conn().prepare(
        "SELECT rel_path, game_id FROM files WHERE root_id = ?1 AND missing_since IS NULL",
    )?;
    let all = query.query_map([root_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(all.collect::<rusqlite::Result<_>>()?)
}

/// The card that those games are of.
fn storage_of_games(
    db: &LibraryDb,
    files: &HashMap<&str, Vec<(&CameFile, Fingerprint)>>,
) -> Result<Option<String>, DeviceError> {
    let Some(id) = files.keys().next() else {
        return Ok(None);
    };
    let sql = "SELECT storage_id FROM device_games WHERE id = ?1";
    let found = db.conn().query_row(sql, [id], |r| r.get(0)).optional()?;
    Ok(found)
}

/// How far an import from a card got, by its journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BringFar {
    /// Games that came whole; or taken back, of an undo that stopped.
    pub done: usize,
    pub of: usize,
    /// Of an import that did not end, the games of the locations after it.
    /// None of them had begun.
    pub rest: usize,
    pub undoing: bool,
}

/// `None`: it is no import from a card, or its list cannot be read.
pub fn how_far(data_dir: &Path, job: &str) -> Option<BringFar> {
    let lines = bring_lines(data_dir, job).ok()?;
    let (leg, rest) = saved_with_rest(data_dir, job).ok()?;
    let undoing = is_undoing(data_dir, job);
    let is_done = |item: &&OrganizeItem| match undoing {
        true => {
            let mut files = lines.files.iter().filter(|f| f.item == item.id).peekable();
            files.peek().is_some() && files.all(|f| f.came == Came::Back)
        }
        false => came_whole(&lines, item),
    };
    Some(BringFar {
        done: leg.plan.items.iter().filter(is_done).count(),
        of: leg.games.len(),
        rest: if lines.complete || undoing { 0 } else { rest },
        undoing,
    })
}

fn came_whole(lines: &BringLines, item: &OrganizeItem) -> bool {
    let came = |f: &&CameFile| f.item == item.id && matches!(f.came, Came::Done(_));
    lines.files.iter().filter(came).count() == item.sources.len()
}

/// The titles of the games of `job` that came whole, by its journal.
pub fn what_came(data_dir: &Path, job: &str) -> Vec<String> {
    let (Ok(lines), Ok(leg)) = (bring_lines(data_dir, job), saved(data_dir, job)) else {
        return Vec::new();
    };
    let whole = |g: &&BroughtGame| {
        let mut items = leg.plan.items.iter().filter(|i| i.id == g.item);
        items.any(|i| came_whole(&lines, i))
    };
    let came = leg.games.iter().filter(whole);
    came.map(|g| g.title.clone()).collect()
}

/// The titles of the games that `job` brings, by their ids on the card. None
/// when its list cannot be read.
pub fn titles_of(data_dir: &Path, job: &str) -> HashMap<String, String> {
    let leg = saved(data_dir, job).ok();
    let games = leg.into_iter().flat_map(|l| l.games);
    games.map(|g| (g.id, g.title)).collect()
}

/// What a scan of the location `root_id`, at `path`, must not see: the games
/// that an import did not finish to bring, or that its undo did not finish to
/// take away. Of one that ended, the half of a game that had to stay, until
/// somebody makes it whole.
pub fn not_yet(data_dir: &Path, root_id: &str, path: &Path) -> NotYet {
    unfinished(data_dir, Some((root_id, path)))
}

/// The same of every location, each where it was: for a scan of a folder that
/// may be one of them.
pub fn not_yet_anywhere(data_dir: &Path) -> NotYet {
    unfinished(data_dir, None)
}

fn unfinished(data_dir: &Path, of: Option<(&str, &Path)>) -> NotYet {
    let mut out = Vec::new();
    for job in bring_jobs(data_dir).unwrap_or_default() {
        let Ok(lines) = bring_lines(data_dir, &job) else {
            continue;
        };
        let location = lines.location.as_ref().map(|l| &*l.root_id);
        let path = match of {
            Some((id, path)) if location == Some(id) => path,
            Some(_) => continue,
            None => &*lines.root,
        };
        let now = |p: &Path| Some(path.join(p.strip_prefix(&lines.root).ok()?));
        let Ok(leg) = saved(data_dir, &job) else {
            // Which ones are whole cannot be told.
            if !lines.complete {
                out.extend(lines.files.iter().filter_map(|f| now(&f.target)));
            }
            continue;
        };
        let mut files: HashMap<usize, Vec<&CameFile>> = HashMap::new();
        for f in &lines.files {
            files.entry(f.item).or_default().push(f);
        }
        for item in &leg.plan.items {
            let Some(files) = files.get(&item.id) else {
                continue;
            };
            let done = files.iter().filter(|f| matches!(f.came, Came::Done(_)));
            let back = files.iter().filter(|f| f.came == Came::Back);
            if done.count() == item.sources.len() || back.count() == files.len() {
                continue;
            }
            let to = item.target.iter().chain(&item.set_targets);
            let lacks = || to.map(|to| path.join(to)).any(|to| is_gone(&to));
            let as_it_came = |f: &&CameFile| match f.came {
                Came::Done(fp) => now(&f.target).is_some_and(|p| seems(&p, &fp)),
                _ => false,
            };
            if lines.complete && !(lacks() && files.iter().any(as_it_came)) {
                continue;
            }
            match &item.own_folder {
                Some(own) => out.push(path.join(own)),
                None => out.extend(files.iter().filter_map(|f| now(&f.target))),
            }
        }
    }
    out.into_iter().collect()
}

/// The file at `path` has the size and the date of `fp`.
fn seems(path: &Path, fp: &Fingerprint) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.len() == fp.size && (m.modified()).is_ok_and(|t| same_time(mtime_ns(t), fp.mtime_ns))
    })
}
