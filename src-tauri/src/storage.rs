//! «Almacenamiento» (storage spec): the screen's figures and rules, games
//! moved between locations and space freed. A move or a reclaim is an
//! organise job (same journal, events, cancel, resume and undo); one over
//! several locations writes a journal per location under one group, run
//! in turn on one worker thread.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use coverly_core::art::choices::{ArtChoices, CHOICES_FILE};
use coverly_core::identify::overrides::{Overrides, OVERRIDES_FILE};
use coverly_core::jobs::ItemErrorKind;
use coverly_core::library::job_disks::confirm_claimed;
use coverly_core::library::moves::{
    check_job_disks, check_leg_places, check_place, job_disks, plan_move, settle_moved_games,
    MoveLeg, MoveRequest, MovedUnit, RefusedGame, SettledGame,
};
use coverly_core::library::reclaim::{reclaim_plans, set_aside_rels, suggest, ReclaimItem};
use coverly_core::library::storage::{LocationRule, Misplaced, Problems, StorageView};
use coverly_core::library::{location_label, snapshot, LibraryDb, LibraryDbError, RootStatus};
use coverly_core::organize::apply::{gate, large_transfer, LargeConfirm, LargeTransfer};
use coverly_core::organize::{
    apply_organize, ApplyEnv, ApplyError, ImportTag, ItemOutcome, ItemStatus, OrganizePlan,
    OrganizeProgress, OrganizeReport, SkipReason,
};
use coverly_core::profiles::Profile;
use coverly_core::scan::ScanOptions;
use coverly_core::settings::save_settings;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::VolumeResolver;
use coverly_core::write::trash::TrashBackend;
use coverly_core::write::{
    new_group_id, same_volume, HeldDisks, JobDisks, JobSummary, JournalTag, LocationTag,
};
use serde::Serialize;

use crate::error::IpcError;
use crate::library_db::{now_unix, rescan_root, ImportHook, LibraryHomeView};
use crate::organize::view::OrganizeJobView;
use crate::organize::{ApplyStart, OrganizeEvents, KEPT_PLANS};
use crate::state::{AppState, Prefs};

/// The whole screen: what core counts, and where new games go.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct StorageScreenView {
    #[serde(flatten)]
    pub storage: StorageView,
    pub rules: Vec<LocationRule>,
    pub misplaced: Vec<Misplaced>,
    /// Ids of the connected locations whose disk has no Trash (S29).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub without_trash: Vec<String>,
}

/// The games that leave one location.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MoveLegView {
    pub from: String,
    pub games: Vec<MovedUnit>,
}

/// What a move would do; the plan stays in the backend under `plan_id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MovePreviewView {
    pub plan_id: u64,
    pub to: String,
    pub legs: Vec<MoveLegView>,
    pub refused: Vec<RefusedGame>,
    /// Titles nobody asked for that share a folder with one of the games.
    pub along: Vec<String>,
    pub bytes: u64,
    pub free: Option<u64>,
    pub needed: u64,
    pub enough: bool,
    pub gamelist_systems: Vec<String>,
    /// The numbers `apply_move` wants confirmed, when it copies a lot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large: Option<LargeTransfer>,
}

/// A move as planned, waiting for its answer.
struct StoredMove {
    legs: Vec<MoveLeg>,
    needed: u64,
    free: Option<u64>,
    enough: bool,
}

/// The last move plans, oldest first.
#[derive(Default)]
pub(crate) struct MovePlans(Mutex<VecDeque<(u64, Arc<StoredMove>)>>);

impl MovePlans {
    fn store(&self, id: u64, plan: StoredMove) {
        let mut plans = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        plans.push_back((id, Arc::new(plan)));
        while plans.len() > KEPT_PLANS {
            plans.pop_front();
        }
    }

    fn get(&self, id: u64) -> Result<Arc<StoredMove>, IpcError> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, p)| Arc::clone(p))
            .ok_or(IpcError::NoPlan)
    }

    /// Drops the plans with a leg from or to location `id`.
    fn forget_location(&self, id: &str) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(_, p)| !p.legs.iter().any(|l| l.from == id || l.to == id));
    }

    /// Drops every plan: the files they were made from change.
    pub(crate) fn forget_all(&self) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

/// The library as a worker thread needs it: where it is, how it is read,
/// and the user's files that follow a game when it changes location.
#[derive(Clone)]
pub(crate) struct LibraryHandle {
    pub library_dir: PathBuf,
    pub data_dir: PathBuf,
    pub overrides_dir: PathBuf,
    pub config_dir: PathBuf,
    pub resolver: Arc<dyn VolumeResolver>,
    pub choices_lock: Arc<Mutex<()>>,
    pub prefs: Arc<Mutex<Prefs>>,
    pub scan: ScanOptions,
}

impl LibraryHandle {
    pub fn open(&self) -> Result<LibraryDb, LibraryDbError> {
        LibraryDb::open_existing(&self.library_dir)?.ok_or(LibraryDbError::NotFound)
    }

    /// Makes the rows, the art choices, the manual identities and the
    /// default revisions follow the games every move left somewhere else
    /// (S16–S19). Run before any scan and after a run or an undo.
    pub fn settle(&self, db: &mut LibraryDb) -> Result<(), LibraryDbError> {
        let choices_at = self.overrides_dir.join(CHOICES_FILE);
        let ids_at = self.overrides_dir.join(OVERRIDES_FILE);
        let settled = {
            let _one = self
                .choices_lock
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let mut choices = ArtChoices::load_for_update(&choices_at);
            let mut ids = Overrides::load_for_update(&ids_at);
            let before = (choices.clone(), ids.clone());
            let mut follow = |choices: &mut ArtChoices, ids: &mut Overrides| {
                let r = &*self.resolver;
                settle_moved_games(db, &self.data_dir, r, choices, ids, now_unix())
            };
            let settled = follow(&mut choices, &mut ids)?;
            let io = |e: std::io::Error| LibraryDbError::Io(e.to_string());
            if choices != before.0 {
                choices.save(&choices_at).map_err(io)?;
            }
            if ids != before.1 {
                ids.save(&ids_at).map_err(io)?;
            }
            if settled.to_save {
                follow(&mut choices, &mut ids)?;
            }
            settled
        };
        if !settled.moved.is_empty() {
            log::info!("{} games changed location", settled.moved.len());
        }
        // A run that stopped after it wrote some rows did not get here.
        let followed: Vec<SettledGame> = settled.moved.into_iter().chain(settled.placed).collect();
        if !followed.is_empty() {
            self.follow_defaults(&db.roots(&*self.resolver)?, &followed);
        }
        Ok(())
    }

    /// A game that was its group's default revision stays so where it is
    /// now, unless that location already has its own (S19).
    fn follow_defaults(&self, roots: &[RootStatus], moved: &[SettledGame]) {
        let path = |id: &str| {
            let root = roots.iter().find(|r| r.id == id)?;
            Some(root.path.clone().unwrap_or_else(|| root.last_path.clone()))
        };
        let mut p = self.prefs.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = p.settings.clone();
        for m in moved {
            let (Some(from), Some(to)) = (path(&m.from_root), path(&m.to_root)) else {
                continue;
            };
            let groups: Vec<String> = next
                .revision_defaults_of(&from)
                .into_iter()
                .flatten()
                .filter(|(_, rel)| coverly_core::settings::same_rel(rel, &m.from))
                .map(|(group, _)| group.clone())
                .collect();
            for group in groups {
                if next.revision_default(&to, &group).is_none() {
                    next.set_revision_default(&to, &group, &m.to);
                }
            }
        }
        if next == p.settings {
            return;
        }
        match save_settings(&self.config_dir, &next) {
            Ok(()) => p.settings = next,
            Err(e) => log::warn!("default revisions not saved after a move: {e}"),
        }
    }
}

/// What happens to the library once the files of a leg are where they go.
pub(crate) enum LegEnd {
    /// A move or an import: its row, the rows of its games, both scans.
    Import(Box<ImportHook>),
    /// Files set aside in one location: it is read again.
    SetAside {
        lib: Box<LibraryHandle>,
        root_id: String,
        layout: Box<Profile>,
    },
}

impl LegEnd {
    pub fn finish(
        &self,
        plan: &OrganizePlan,
        outcome: &Result<OrganizeReport, ApplyError>,
        in_library: usize,
    ) {
        let (lib, root_id, layout) = match self {
            LegEnd::Import(hook) => return hook.finish(outcome, in_library),
            LegEnd::SetAside {
                lib,
                root_id,
                layout,
            } => (lib, root_id, layout),
        };
        let gone = outcome
            .as_ref()
            .map_or_else(|_| Vec::new(), |r| set_aside_rels(plan, r));
        let done = lib.open().and_then(|mut db| {
            rescan_root(
                &mut db,
                root_id,
                layout,
                &lib.scan,
                &lib.data_dir,
                &*lib.resolver,
            )?;
            db.forget_set_aside(root_id, &gone)
        });
        if let Err(e) = done {
            log::warn!("location {root_id}: not read again after freeing space: {e}");
        }
    }
}

/// One journal of a storage job.
enum Leg {
    Move(MoveLeg),
    SetAside { root_id: String, plan: OrganizePlan },
}

impl Leg {
    fn plan(&self) -> &OrganizePlan {
        match self {
            Leg::Move(l) => &l.plan,
            Leg::SetAside { plan, .. } => plan,
        }
    }

    /// The location its journal writes to.
    fn root_id(&self) -> &str {
        match self {
            Leg::Move(l) => &l.to,
            Leg::SetAside { root_id, .. } => root_id,
        }
    }
}

/// The legs of a storage job and what running them needs.
struct Group {
    legs: Vec<Leg>,
    lib: LibraryHandle,
    library_id: String,
    layout: Profile,
    group: Option<String>,
    trash: Arc<dyn TrashBackend>,
}

/// A leg about to run: its plan, what happens once it ends and the disks it
/// was checked with.
struct Begun {
    plan: OrganizePlan,
    end: LegEnd,
    disks: Option<JobDisks>,
    held: Option<HeldDisks>,
}

impl Group {
    /// Claims leg `n` (S15): a move is recorded before its first file. The
    /// disks are looked at now, not when the plan was made: one swapped
    /// since would take, or lose, the games.
    fn begin(&self, db: &mut LibraryDb, n: usize) -> Result<Begun, LibraryDbError> {
        let r = &*self.lib.resolver;
        let whole = self.legs[n].plan();
        let source = matches!(self.legs[n], Leg::Move(_)).then_some(&*whole.source_root);
        let held = Some(HeldDisks::of(&whole.target_root, &whole.source_root));
        let disks = job_disks(r, &whole.target_root, source);
        match &self.legs[n] {
            Leg::Move(leg) => {
                check_leg_places(db, r, leg)?;
                let (row, lease) = db.claim_move(leg, now_unix())?;
                let mut plan = leg.plan.clone();
                plan.import = Some(ImportTag {
                    library_id: self.library_id.clone(),
                    import_id: row.id.clone(),
                });
                confirm_claimed(db, r, &row.id, disks.as_ref(), &plan)?;
                let hook = ImportHook {
                    lib: self.lib.clone(),
                    import_id: row.id,
                    root_id: leg.to.clone(),
                    from_root: Some(leg.from.clone()),
                    layout: self.layout.clone(),
                    _lease: Some(lease),
                };
                Ok(Begun {
                    plan,
                    end: LegEnd::Import(Box::new(hook)),
                    disks,
                    held,
                })
            }
            Leg::SetAside { root_id, plan } => {
                check_place(db, r, root_id, &plan.target_root)?;
                Ok(Begun {
                    plan: plan.clone(),
                    end: LegEnd::SetAside {
                        lib: Box::new(self.lib.clone()),
                        root_id: root_id.clone(),
                        layout: Box::new(self.layout.clone()),
                    },
                    disks,
                    held,
                })
            }
        }
    }

    fn tag(&self, n: usize, disks: Option<JobDisks>, held: Option<HeldDisks>) -> JournalTag {
        JournalTag {
            group: self.group.clone(),
            location: Some(LocationTag {
                library_id: self.library_id.clone(),
                root_id: self.legs[n].root_id().to_string(),
            }),
            disks,
            held,
        }
    }

    /// Runs the legs in turn. A pause, a cancel or a leg that cannot start
    /// stops the rest, which the report lists as skipped: a resume goes on
    /// with the paused leg only.
    fn run(&self, first: Begun, env: &ApplyEnv) -> Result<OrganizeReport, ApplyError> {
        let total: usize = self.legs.iter().map(|l| l.plan().items.len()).sum();
        let mut out = OrganizeReport::default();
        let mut first = Some(first);
        let mut base = 0;
        for n in 0..self.legs.len() {
            let begun = match first.take() {
                Some(begun) => Ok(begun),
                None => self.lib.open().and_then(|mut db| self.begin(&mut db, n)),
            };
            let Begun {
                plan,
                end,
                disks,
                held,
            } = match begun {
                Ok(begun) => begun,
                Err(e) => {
                    log::warn!("storage job: location {n} not started: {e}");
                    failed(&mut out, self.legs[n].plan(), not_begun(&e), &e.to_string());
                    self.skip_from(&mut out, n + 1);
                    break;
                }
            };
            let progress = |p: OrganizeProgress| {
                (env.progress)(OrganizeProgress {
                    done: base + p.done,
                    total: if p.total == 0 { 0 } else { total },
                    ..p
                });
            };
            let outcome = apply_organize(
                &plan,
                &ApplyEnv {
                    tag: self.tag(n, disks, held),
                    progress: &progress,
                    trash: &*self.trash,
                    ..*env
                },
            );
            end.finish(&plan, &outcome, 0);
            base += plan.items.len();
            match outcome {
                Ok(report) => {
                    let stop = report.paused.is_some() || was_cancelled(&report);
                    absorb(&mut out, report);
                    if stop {
                        self.skip_from(&mut out, n + 1);
                        break;
                    }
                }
                Err(e) if out.items.is_empty() => return Err(e),
                Err(e) => {
                    failed(&mut out, &plan, kind_of(&e), &e.to_string());
                    self.skip_from(&mut out, n + 1);
                    break;
                }
            }
        }
        Ok(out)
    }

    fn skip_from(&self, out: &mut OrganizeReport, n: usize) {
        for item in self.legs[n..].iter().flat_map(|l| &l.plan().items) {
            out.skipped += 1;
            out.items.push(outcome(
                item.id,
                ItemStatus::Skipped {
                    reason: SkipReason::Cancelled,
                },
            ));
        }
    }
}

fn outcome(item: usize, status: ItemStatus) -> ItemOutcome {
    ItemOutcome {
        item,
        status,
        targets: Vec::new(),
        licences_left: Vec::new(),
        companions_left: Vec::new(),
        in_use: Vec::new(),
    }
}

fn failed(out: &mut OrganizeReport, plan: &OrganizePlan, kind: ItemErrorKind, detail: &str) {
    for item in &plan.items {
        out.failed += 1;
        out.items.push(outcome(
            item.id,
            ItemStatus::Failed {
                kind,
                detail: detail.to_string(),
            },
        ));
    }
}

/// Why a leg could not start, as its items tell it.
fn not_begun(e: &LibraryDbError) -> ItemErrorKind {
    match e {
        LibraryDbError::LocationOffline { .. }
        | LibraryDbError::LocationMoved { .. }
        | LibraryDbError::DiskUnconfirmed { .. } => ItemErrorKind::VolumeGone,
        LibraryDbError::LocationReadOnly { .. } => ItemErrorKind::WriteDenied,
        _ => ItemErrorKind::Io,
    }
}

fn kind_of(e: &ApplyError) -> ItemErrorKind {
    match e {
        ApplyError::NoSpace { .. } => ItemErrorKind::DiskFull,
        ApplyError::Write(w) => w.into(),
        _ => ItemErrorKind::Io,
    }
}

fn was_cancelled(r: &OrganizeReport) -> bool {
    r.items.iter().any(|i| {
        i.status
            == ItemStatus::Skipped {
                reason: SkipReason::Cancelled,
            }
    })
}

/// Adds the report of the next leg; the job is the last one that wrote.
fn absorb(out: &mut OrganizeReport, leg: OrganizeReport) {
    out.job = leg.job.or(out.job.take());
    out.moved += leg.moved;
    out.copied += leg.copied;
    out.extracted += leg.extracted;
    out.skipped += leg.skipped;
    out.failed += leg.failed;
    out.set_aside += leg.set_aside;
    out.items.extend(leg.items);
    out.paused = leg.paused;
    out.pause_reason = leg.pause_reason;
    out.resumable_items = leg.resumable_items;
    out.extras_saved.extend(leg.extras_saved);
    out.extras_unwritten.extend(leg.extras_unwritten);
}

/// Gives every item of the job its own id, so one report can list them.
fn number_items<'a>(plans: impl Iterator<Item = &'a mut OrganizePlan>) -> Vec<usize> {
    let mut next = 0;
    let mut offsets = Vec::new();
    for plan in plans {
        offsets.push(next);
        for item in &mut plan.items {
            item.id += next;
        }
        next += plan.items.len();
    }
    offsets
}

/// The legs that copy to another disk as one plan, for the large-transfer
/// question; `None` when every leg is a rename.
fn copies(legs: &[MoveLeg]) -> Option<OrganizePlan> {
    let mut all: Option<OrganizePlan> = None;
    for leg in legs {
        if same_volume(&leg.plan.source_root, &leg.plan.target_root) {
            continue;
        }
        match &mut all {
            Some(plan) => plan.items.extend(leg.plan.items.iter().cloned()),
            None => all = Some(leg.plan.clone()),
        }
    }
    all
}

impl AppState {
    fn screen(&self, db: &mut LibraryDb) -> Result<StorageScreenView, IpcError> {
        let storage = db.storage_view(&*self.resolver())?;
        let trash = self.trash_backend();
        let without_trash = storage
            .locations
            .iter()
            .filter(|l| l.root.path.as_ref().is_some_and(|p| !trash.available(p)))
            .map(|l| l.root.id.clone())
            .collect();
        Ok(StorageScreenView {
            storage,
            rules: db.rules()?,
            misplaced: db.misplaced()?,
            without_trash,
        })
    }

    /// «Almacenamiento» (S5–S8): read from the database and each disk's
    /// size; nothing is listed.
    pub fn library_storage(&self) -> Result<StorageScreenView, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        self.settle_imports(&mut db);
        self.screen(&mut db)
    }

    pub fn set_main_location(&self, id: &str) -> Result<StorageScreenView, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        db.set_main(id)?;
        self.bump_library_rev();
        self.screen(&mut db)
    }

    /// New games of `system` go to location `id` (S25).
    pub fn set_location_rule(&self, system: &str, id: &str) -> Result<StorageScreenView, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        if SystemDb::builtin().get(system).is_none() {
            return Err(IpcError::BadRequest(format!("unknown system {system}")));
        }
        db.set_rule(system, id)?;
        self.screen(&mut db)
    }

    pub fn clear_location_rule(&self, system: &str) -> Result<StorageScreenView, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        db.clear_rule(system)?;
        self.screen(&mut db)
    }

    /// «Entendido» on a disk with two locations from before the rule (S23).
    pub fn dismiss_disk_notice(&self, volume_id: &str) -> Result<StorageScreenView, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        db.dismiss_disk_notice(volume_id)?;
        self.screen(&mut db)
    }

    /// Takes a location out of the library (S26); no file is touched.
    /// `root-has-games` unless `forget_games`.
    pub fn remove_library_location(
        &self,
        id: &str,
        forget_games: bool,
    ) -> Result<LibraryHomeView, IpcError> {
        if self.writes_running() {
            return Err(IpcError::JobRunning);
        }
        let (mut db, _) = self.require_library_db()?;
        self.settle_imports(&mut db);
        let removed = db.remove_location(id, forget_games)?;
        log::info!(
            "location {id} removed: {} games forgotten, backup {:?}",
            removed.games,
            removed.backup
        );
        self.bump_library_rev();
        self.home_of(&mut db)
    }

    /// «Verificar» (S27): the location is read again; what the library
    /// knows and is not there, or is there with other bytes.
    pub fn location_problems(&self, id: &str) -> Result<Problems, IpcError> {
        if self.writes_running() {
            return Err(IpcError::JobRunning);
        }
        let (mut db, library) = self.require_library_db()?;
        let layout = self.library_layout(&library)?;
        self.settle_imports(&mut db);
        let root = db.require_online(id, &*self.resolver())?;
        let scan = self.scan_options();
        let outcome = rescan_root(
            &mut db,
            id,
            &layout,
            &scan,
            &self.fill_config().data_dir,
            &*self.resolver(),
        )?;
        if outcome == snapshot::SyncOutcome::Skipped {
            return Err(IpcError::LocationOffline {
                volume: location_label(&root),
            });
        }
        self.reconcile_after_sync(&mut db, &root, &outcome);
        Ok(db.location_problems(id)?)
    }

    /// What moving `games` to location `to` would do (S9–S13). Nothing is
    /// written; the plan is kept for `apply_move`.
    pub fn plan_move(&self, games: &[String], to: &str) -> Result<MovePreviewView, IpcError> {
        let (mut db, library) = self.require_library_db()?;
        let layout = self.library_layout(&library)?;
        self.settle_imports(&mut db);
        let mut preview = plan_move(
            &db,
            &*self.resolver(),
            &layout,
            &SystemDb::builtin(),
            &self.settings().organize.companion_exts,
            &self.fill_config().data_dir,
            &MoveRequest {
                games: games.to_vec(),
                to: to.to_string(),
            },
        )?;
        let offsets = number_items(preview.legs.iter_mut().map(|l| &mut l.plan));
        for (leg, offset) in preview.legs.iter_mut().zip(offsets) {
            for g in &mut leg.games {
                g.item += offset;
            }
        }
        let plan_id = self.organize_manager().next_id();
        let view = MovePreviewView {
            plan_id,
            to: to.to_string(),
            legs: preview
                .legs
                .iter()
                .map(|l| MoveLegView {
                    from: l.from.clone(),
                    games: l.games.clone(),
                })
                .collect(),
            refused: preview.refused,
            along: preview.along,
            bytes: preview.bytes,
            free: preview.free,
            needed: preview.needed,
            enough: preview.enough,
            gamelist_systems: preview.gamelist_systems,
            large: copies(&preview.legs).as_ref().and_then(large_transfer),
        };
        self.move_plans().store(
            plan_id,
            StoredMove {
                legs: preview.legs,
                needed: preview.needed,
                free: preview.free,
                enough: preview.enough,
            },
        );
        Ok(view)
    }

    /// Moves the games of plan `plan_id`: copied, verified, and only then
    /// removed where they were. `large-transfer` unless `confirm` carries
    /// the numbers of a large one.
    pub fn apply_move(
        &self,
        plan_id: u64,
        confirm: Option<&LargeConfirm>,
        events: Arc<dyn OrganizeEvents>,
    ) -> Result<OrganizeJobView, IpcError> {
        let stored = self.move_plans().get(plan_id)?;
        if stored.legs.is_empty() {
            return Err(IpcError::BadRequest("no game of this plan can move".into()));
        }
        if !stored.enough {
            return Err(IpcError::NoSpace(format!(
                "{}/{}",
                stored.needed,
                stored.free.unwrap_or(0)
            )));
        }
        if let Some(plan) = copies(&stored.legs) {
            gate(&plan, confirm)?;
        }
        let legs = stored.legs.iter().cloned().map(Leg::Move).collect();
        self.start_storage_job(plan_id, legs, events)
    }

    /// Old updates and demos that could go (S28).
    pub fn reclaim_suggestions(&self) -> Result<Vec<ReclaimItem>, IpcError> {
        let (mut db, _) = self.require_library_db()?;
        self.settle_imports(&mut db);
        Ok(suggest(&db, &*self.resolver())?)
    }

    /// Sets the suggestions `ids` aside: to the Trash, or to each
    /// location's own folder for duplicates (S29).
    pub fn apply_reclaim(
        &self,
        ids: &[String],
        trash: bool,
        events: Arc<dyn OrganizeEvents>,
    ) -> Result<OrganizeJobView, IpcError> {
        let (db, _) = self.require_library_db()?;
        let settings = self.settings();
        let quarantine = settings
            .dedupe
            .quarantine_name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or(coverly_core::dedupe::DEFAULT_QUARANTINE_NAME);
        let mut plans = reclaim_plans(&db, &*self.resolver(), ids, trash, quarantine)?;
        if plans.is_empty() {
            return Err(IpcError::BadRequest(
                "nothing of it is as the last scan saw it".into(),
            ));
        }
        number_items(plans.iter_mut().map(|(_, p)| p));
        let legs = plans
            .into_iter()
            .map(|(root_id, plan)| Leg::SetAside { root_id, plan })
            .collect();
        self.start_storage_job(self.organize_manager().next_id(), legs, events)
    }

    /// Starts `legs` as the one organise apply of the app.
    fn start_storage_job(
        &self,
        plan_id: u64,
        legs: Vec<Leg>,
        events: Arc<dyn OrganizeEvents>,
    ) -> Result<OrganizeJobView, IpcError> {
        let cfg = self.fill_config();
        let mut roots: Vec<PathBuf> = Vec::new();
        for leg in &legs {
            for root in [&leg.plan().source_root, &leg.plan().target_root] {
                if !roots.contains(root) {
                    roots.push(root.clone());
                }
            }
        }
        let dirs: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
        crate::state::check_organize_data_dir(&cfg, &dirs)?;
        let guard = self.organize_guard()?;
        std::fs::create_dir_all(&cfg.data_dir).map_err(|e| IpcError::Io(e.to_string()))?;
        let (mut db, library) = self.require_library_db()?;
        let layout = self.library_layout(&library)?;
        self.settle_imports(&mut db);
        let target_root = legs[0].plan().target_root.display().to_string();
        let group = Group {
            group: (legs.len() > 1).then(new_group_id),
            legs,
            lib: self.library_handle(),
            library_id: library.id,
            layout,
            trash: self.trash_backend(),
        };
        // The first claim is made here, so «another import is running» is
        // the answer of the command and not the end of a job.
        let first = group.begin(&mut db, 0)?;
        drop(db);
        self.organize_manager().forget_all();
        self.move_plans().forget_all();
        log::info!(
            "storage job {plan_id}: {} items in {} locations",
            group
                .legs
                .iter()
                .map(|l| l.plan().items.len())
                .sum::<usize>(),
            group.legs.len()
        );
        let start = ApplyStart {
            plan_id,
            job: None,
            target_root,
            layout: group.layout.id.clone(),
            roots,
            data_dir: cfg.data_dir.clone(),
            overrides_dir: cfg.overrides_dir.clone(),
            external_tools: false,
        };
        Ok(self
            .organize_manager()
            .spawn_apply(start, guard, events, move |env| group.run(first, env)))
    }

    /// What ends a resumed job that set files aside in location `at`;
    /// `None` when it is not a location of this library any more.
    pub(crate) fn set_aside_end(&self, at: &LocationTag) -> Option<LegEnd> {
        let (_, library) = self.require_library_db().ok()?;
        let layout = self.library_layout(&library).ok()?;
        (library.id == at.library_id).then(|| LegEnd::SetAside {
            lib: Box::new(self.library_handle()),
            root_id: at.root_id.clone(),
            layout: Box::new(layout),
        })
    }

    /// The disks job `job` wrote in or took from are connected, where its
    /// journal says, whether or not the library still has the locations: a resume or an undo anywhere else would write to
    /// another disk mounted there, or to a folder that is not a disk.
    pub(crate) fn check_job_places(&self, job: &JobSummary) -> Result<(), IpcError> {
        let db = self.open_library_db().ok().flatten();
        Ok(check_job_disks(db.as_ref(), &*self.resolver(), job)?)
    }

    /// Drops the plans that read or write location `id`: its drive left,
    /// and what comes back at that path may be another one.
    pub(crate) fn forget_plans_of(&self, id: &str) {
        self.move_plans().forget_location(id);
        self.dedupe().forget_location(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coverly_core::organize::{ItemKind, OrganizeAction, OrganizeItem, TransferMode};

    /// A leg of one game of `size` bytes between two disks.
    fn leg(from: &str, size: u64) -> MoveLeg {
        let mut plan = OrganizePlan::new(Path::new(from), Path::new("/z"), TransferMode::Move);
        plan.items.push(OrganizeItem {
            size,
            sources: vec!["GB/a.gb".into()],
            target: Some("GB/a.gb".into()),
            action: OrganizeAction::Auto,
            ..OrganizeItem::new(0, ItemKind::File)
        });
        MoveLeg {
            from: from.into(),
            to: "z".into(),
            plan,
            games: Vec::new(),
        }
    }

    #[test]
    fn items_of_several_locations_get_their_own_ids() {
        let mut legs = [leg("/a", 1), leg("/b", 1)];
        assert_eq!(number_items(legs.iter_mut().map(|l| &mut l.plan)), [0, 1]);
        assert_eq!(legs[1].plan.items[0].id, 1);
    }

    #[test]
    fn a_leg_that_cannot_start_fails_its_items_and_skips_the_rest() {
        let mut out = OrganizeReport::default();
        failed(&mut out, &leg("/a", 1).plan, ItemErrorKind::Io, "why");
        assert_eq!((out.failed, out.items.len()), (1, 1));
    }

    /// `/dev` is a disk of its own on every Unix.
    #[cfg(unix)]
    #[test]
    fn apply_without_the_shown_numbers_is_large_transfer() {
        struct Quiet;
        impl OrganizeEvents for Quiet {
            fn progress(&self, _: crate::organize::view::OrganizeProgressEvent) {}
        }
        let tmp = tempfile::TempDir::new().unwrap();
        let st = AppState::new(
            tmp.path().join("config"),
            crate::jobs::FillConfig::new(tmp.path().join("cache"), tmp.path().join("data")),
        );
        let big = 10_000_000_000;
        // The rename inside one disk is not counted.
        let mut legs = vec![leg("/dev", big), leg("/", big)];
        number_items(legs.iter_mut().map(|l| &mut l.plan));
        st.move_plans().store(
            7,
            StoredMove {
                legs,
                needed: big,
                free: None,
                enough: true,
            },
        );
        let asked = st.apply_move(7, None, Arc::new(Quiet)).unwrap_err();
        let IpcError::LargeTransfer { bytes, huge, .. } = asked else {
            panic!("{asked:?}");
        };
        assert_eq!((bytes, huge.len()), (big, 1));
        let low = LargeConfirm {
            bytes: 1,
            items: vec![huge[0].item],
        };
        assert!(matches!(
            st.apply_move(7, Some(&low), Arc::new(Quiet)),
            Err(IpcError::LargeTransfer { .. })
        ));
        // With the numbers it goes past the question (there is no library).
        let shown = LargeConfirm { bytes, ..low };
        assert!(matches!(
            st.apply_move(7, Some(&shown), Arc::new(Quiet)),
            Err(IpcError::BadRequest(_))
        ));
    }
}
