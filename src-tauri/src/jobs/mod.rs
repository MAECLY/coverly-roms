//! Fill jobs of the desktop app (spec §7 steps 3–9, §8 Jobs). At most one
//! job exists at a time: the dry run gathers on a worker thread
//! (`gathering` → `planned`), review decisions are recorded on the job,
//! `run` applies the decided plan on another thread (`applying` → `done`);
//! a rate limit, going offline or a full/read-only volume pauses it, and
//! resume continues into the same journal (D21); cancel stops it. The
//! webview follows it through [`JobEvents`].
//!
//! A job runs one part per library location (library A.2 D53/D54): the
//! parts are gathered and applied in order, each with its own session,
//! journal and drive, under one journal group, one review and one
//! summary.

pub mod view;

use coverly_core::write::JournalTag;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use coverly_core::art::{resolve_art, RomArt, SystemArt};
use coverly_core::cache::{Cache, CACHE_FILE};
use coverly_core::credentials::SourceKeys;
use coverly_core::fill::{Endpoints, FillEnv, FillSettings};
use coverly_core::gather::Scope;
use coverly_core::integrations::status::Origin;
use coverly_core::jobs::{ApplyOptions, ItemStatus, JobReport};
use coverly_core::matching::parse_region_order;
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::plan::{Decision, NoneReason, Plan, PlanAction, PlanItem};
use coverly_core::profiles::Media;
use coverly_core::progress::{Ending, PauseKind, Phase, ProgressEvent, ProgressSink, Tally};
use coverly_core::settings::Settings;
use coverly_core::sources::{SourceTrouble, TroubleKind};
use coverly_core::systems::SystemDb;
use coverly_core::write::OverwritePolicy;

use crate::error::IpcError;
use crate::integrations::board::{Asking, Observer};
use crate::library::refresh::{entry_index, rom_path, subset_scan};
use crate::library::Session;
use view::{
    candidates_of, DecisionIn, FillRequest, ItemFilter, JobItemView, JobLocationView,
    JobProgressEvent, JobProgressView, JobState, JobTotalsView, JobView, PartStateView,
    PauseLocationView, PauseView, PendingOf, PlanSummaryView,
};

/// Where fills keep their cache and journals, how they reach the network,
/// and the settings they run with: a snapshot taken when a job starts, kept
/// by the job for its dry run, its run and every resume.
#[derive(Clone, Debug)]
pub struct FillConfig {
    pub cache_dir: PathBuf,
    /// Journals and backups (the settings' backup location, D27).
    pub data_dir: PathBuf,
    pub endpoints: Endpoints,
    pub net: NetConfig,
    pub settings: Settings,
    /// Where manual identities live: the app's own data dir, so moving the
    /// backup location never forgets them (D32).
    pub overrides_dir: PathBuf,
    /// The library whose uploads and picks without URL fill pins too
    /// (tanda 3.3 §12.2); `None` outside the app (tests).
    pub library_dir: Option<PathBuf>,
    /// Source credentials read when the job started (never re-read by
    /// workers; redacted in `Debug`).
    pub keys: SourceKeys,
    /// Told what each run sees of the services; `None` outside the app.
    pub observer: Option<Observer>,
}

impl FillConfig {
    /// Reports what the gather of `plan` saw of its sources.
    pub fn saw(&self, plan: &Plan) {
        if let Some(observer) = &self.observer {
            observer.observe(&plan.seen(), Origin::Run);
        }
    }

    /// The real servers with the default network settings.
    pub fn new(cache_dir: PathBuf, data_dir: PathBuf) -> FillConfig {
        FillConfig {
            cache_dir,
            overrides_dir: data_dir.clone(),
            library_dir: None,
            data_dir,
            endpoints: Endpoints::default(),
            net: NetConfig::default(),
            settings: Settings::default(),
            keys: SourceKeys::default(),
            observer: None,
        }
    }
}

/// Where a job reports to (Tauri events in the app, a recorder in tests).
pub trait JobEvents: Send + Sync {
    /// Throttled progress (at most ~20 a second; first and last always).
    fn progress(&self, event: JobProgressEvent);
    /// The job changed state.
    fn changed(&self, view: JobView);
    /// Art was written for `ids` of library `generation` (sent before the
    /// final `changed`).
    fn written(&self, generation: u64, ids: Vec<u32>);
    /// A gather ended: which sources refused it and which answered
    /// (sent before the `changed` that shows the plan).
    fn gathered(&self, _troubles: &[SourceTrouble], _answered: &BTreeSet<String>) {}
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `f` with a fill environment on `cfg`: its own cache connection
/// and HTTP client. Each call has its own per-host politeness and 429
/// backoff state, so a candidate preview taken while a job applies does not
/// wait behind that job's rate limit. Accepted: previews are single
/// requests the user asks for one at a time, served from the art cache
/// once fetched; a 429 on one only fails that preview.
pub fn with_env<T>(
    cfg: &FillConfig,
    f: impl FnOnce(&FillEnv<'_>) -> Result<T, IpcError>,
) -> Result<T, IpcError> {
    let cache =
        Cache::open(&cfg.cache_dir.join(CACHE_FILE)).map_err(|e| IpcError::Io(e.to_string()))?;
    let http = PoliteHttp::new(UreqHttp::new(&cfg.net), &cfg.net);
    let asking = Asking::new(&http, cfg);
    let env = FillEnv {
        cache: &cache,
        http: &asking,
        endpoints: &cfg.endpoints,
        cache_dir: &cfg.cache_dir,
        data_dir: &cfg.data_dir,
        keys: &cfg.keys,
    };
    f(&env)
}

/// One location of a fill job (library A.2 D53): its own session, where
/// its entries start in the open library, its journal tag and its drive.
#[derive(Clone)]
pub struct PartSpec {
    pub session: Arc<Session>,
    /// The part's first global entry id.
    pub offset: u32,
    pub tag: JournalTag,
    /// The location's name (pauses and errors name the drive).
    pub label: String,
    /// The location's volume identity when the job started.
    pub volume_id: Option<String>,
    /// The library location id; `None` in folder mode.
    pub location_id: Option<String>,
    /// The session's own ids to fill; `None` = all of them.
    pub entry_ids: Option<Vec<u32>>,
}

/// A location left out of a fill because it is not connected (D53).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfflineSkip {
    pub id: String,
    pub label: String,
    /// How many of the chosen games are there.
    pub entries: usize,
}

/// Checks that a part can still write where it started; the app's check
/// (folder, drive, location gone). Run before each part starts.
pub type PlaceCheck = Arc<dyn Fn(&JobPlace) -> Result<(), IpcError> + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PartState {
    Pending,
    Gathered,
    Applying,
    Paused,
    Done,
    /// Done, and then the user accepted images it had left for review.
    Reviewed,
    Skipped,
}

struct JobPart {
    spec: PartSpec,
    settings: FillSettings,
    /// Global index of this part's first plan item.
    item_base: usize,
    /// The plan as gathered (decisions are applied when it runs).
    plan: Option<Plan>,
    /// Global entry id of each plan item.
    entry_ids: Vec<Option<u32>>,
    /// Review decisions by local item index.
    decisions: BTreeMap<usize, Decision>,
    /// Outcomes, aligned with `plan.items`.
    report: Option<JobReport>,
    /// The finished journals of its earlier runs.
    earlier: Vec<String>,
    /// The items this write set out to write: not what the search found
    /// nothing for, nor what an earlier write of the job did.
    writing: BTreeSet<usize>,
    state: PartState,
    /// Set when the part's drive left (D56): the core pauses before the
    /// next item.
    lost: Arc<AtomicBool>,
}

impl JobPart {
    fn place(&self) -> JobPlace {
        JobPlace {
            root: self.spec.session.root.clone(),
            label: self.spec.label.clone(),
            volume_id: self.spec.volume_id.clone(),
            location_id: self.spec.location_id.clone(),
            session: Arc::clone(&self.spec.session),
        }
    }

    /// The plan with the review decisions applied.
    fn decided_plan(&self) -> Option<Plan> {
        let mut plan = self.plan.clone()?;
        plan.decide(&self.decisions);
        Some(plan)
    }

    /// Items accepted in the review after the part ran, not written yet.
    fn ready(&self) -> Vec<usize> {
        let Some(report) = &self.report else {
            return Vec::new();
        };
        let accepted = |n: &usize| {
            self.decisions
                .get(n)
                .is_some_and(|d| !matches!(d, Decision::Skip))
        };
        (0..report.items.len())
            .filter(|&n| report.items[n].status == ItemStatus::SkippedReview)
            .filter(accepted)
            .collect()
    }

    /// The outcome of each item; one that never ran is not attempted,
    /// unless its plan already said that nothing would be written.
    fn outcomes(&self) -> impl Iterator<Item = (&PlanItem, ItemStatus)> {
        let ran = self.report.as_ref().map(|r| &r.items);
        let items = self.plan.iter().flat_map(|p| &p.items).enumerate();
        items.map(move |(n, item)| {
            let status = match (ran.and_then(|r| r.get(n)), &item.action) {
                (Some(r), _) => r.status.clone(),
                (None, PlanAction::None { reason }) => reason.into(),
                (None, _) => ItemStatus::NotAttempted,
            };
            (item, status)
        })
    }

    fn items_len(&self) -> usize {
        self.plan.as_ref().map_or(0, |p| p.items.len())
    }

    fn view(&self) -> JobLocationView {
        JobLocationView {
            id: self.spec.location_id.clone(),
            label: self.spec.label.clone(),
            state: match self.state {
                PartState::Pending
                | PartState::Gathered
                | PartState::Applying
                | PartState::Reviewed => PartStateView::Pending,
                PartState::Paused => PartStateView::Paused,
                PartState::Done => PartStateView::Done,
                PartState::Skipped => PartStateView::Skipped,
            },
        }
    }

    fn pause_location(&self) -> Option<PauseLocationView> {
        self.spec.location_id.as_ref().map(|id| PauseLocationView {
            id: id.clone(),
            label: self.spec.label.clone(),
        })
    }
}

struct Job {
    id: u64,
    /// The open library's generation the job belongs to.
    generation: u64,
    /// The settings snapshot the job started with (data folder, network,
    /// output): the dry run, the run and every resume share it.
    cfg: Arc<FillConfig>,
    overwrite: OverwritePolicy,
    cancel: AtomicBool,
    /// Stops a gather without cancelling the job (a drive left, D56).
    halt: Arc<AtomicBool>,
    check: Option<PlaceCheck>,
    data: Mutex<JobData>,
}

struct JobData {
    state: JobState,
    progress: Option<JobProgressView>,
    paused: Option<PauseView>,
    parts: Vec<JobPart>,
    /// The part being gathered or applied (or the next one).
    cursor: usize,
    offline: Vec<OfflineSkip>,
    /// Parts left out before planning (their layout stores none of the
    /// chosen art).
    warnings: Vec<String>,
    error: Option<String>,
    /// How many times it ran again for images reviewed after it ended.
    rounds: u32,
}

impl JobData {
    /// Global item `n` → `(part, local index)`.
    fn route(&self, n: usize) -> Option<(usize, usize)> {
        self.parts.iter().enumerate().find_map(|(k, p)| {
            let len = p.items_len();
            (n >= p.item_base && n < p.item_base + len).then(|| (k, n - p.item_base))
        })
    }

    fn rebase(&mut self) {
        let mut base = 0;
        for p in &mut self.parts {
            p.item_base = base;
            base += p.items_len();
        }
    }

    /// Every part's outcomes in global order (parts not run yet as not
    /// attempted, or as their plan said); `None` before anything ran.
    fn report(&self) -> Option<JobReport> {
        if self.parts.iter().all(|p| p.report.is_none()) {
            return None;
        }
        let mut out = JobReport::default();
        for p in &self.parts {
            match &p.report {
                Some(r) => {
                    out.items.extend(r.items.iter().cloned());
                    out.warnings.extend(r.warnings.iter().cloned());
                    if out.job_id.is_none() {
                        out.job_id = r.job_id.clone();
                    }
                    if r.paused.is_some() {
                        out.paused = r.paused.clone();
                        out.pause_kind = r.pause_kind;
                    }
                    out.cancelled |= r.cancelled;
                }
                None => out.items.extend(p.outcomes().map(|(i, status)| {
                    coverly_core::jobs::ItemResult {
                        folder: i.folder.clone(),
                        rel_path: i.rel_path.clone(),
                        media: i.media,
                        target: i.target.clone(),
                        status,
                    }
                })),
            }
        }
        out.recount();
        Some(out)
    }
}

impl Job {
    fn running(&self) -> bool {
        matches!(
            lock(&self.data).state,
            JobState::Gathering | JobState::Applying
        )
    }

    fn view(&self) -> JobView {
        let d = lock(&self.data);
        let plans: Vec<&Plan> = d.parts.iter().filter_map(|p| p.plan.as_ref()).collect();
        let plan = (!plans.is_empty()).then(|| {
            let mut v = PlanSummaryView::merge(&plans, &d.offline);
            v.warnings.extend(d.warnings.iter().cloned());
            v
        });
        let result = d.parts.iter().any(|p| p.report.is_some()).then(|| {
            let mut totals = JobTotalsView::default();
            for (item, status) in d.parts.iter().flat_map(JobPart::outcomes) {
                totals.add(item, &status);
            }
            totals
        });
        JobView {
            id: self.id,
            generation: self.generation,
            state: d.state,
            progress: d.progress.clone(),
            paused: d.paused.clone(),
            plan,
            decided: d.parts.iter().map(|p| p.decisions.len()).sum(),
            skipped: d
                .parts
                .iter()
                .flat_map(|p| p.decisions.values())
                .filter(|c| matches!(c, Decision::Skip))
                .count(),
            ready: d.parts.iter().map(|p| p.ready().len()).sum(),
            journals: d
                .parts
                .iter()
                .flat_map(|p| {
                    let now = p.report.as_ref().and_then(|r| r.job_id.as_ref());
                    p.earlier.iter().chain(now).cloned()
                })
                .collect(),
            locations: d.parts.iter().map(JobPart::view).collect(),
            locations_written: d
                .parts
                .iter()
                .filter(|p| p.report.as_ref().is_some_and(|r| r.filled + r.replaced > 0))
                .filter_map(|p| p.spec.location_id.clone())
                .collect(),
            result,
            error: d.error.clone(),
        }
    }
}

/// The most endings one progress event carries: the drawing shows the last
/// few, and the counts say the rest.
const LANDED_MAX: usize = 32;

/// The most images written at once.
const APPLY_WORKERS: usize = 6;

/// The shortest time between two progress events, but for the first and
/// the last ones.
const PROGRESS_EVERY: Duration = Duration::from_millis(50);

/// Core progress → job state + throttled events. A job over several
/// locations shows one progress (D53): each part's count is offset by
/// what the parts before it counted (`base`), and the total adds what the
/// parts after it are expected to count (`rest`).
struct Bridge<'a> {
    job: &'a Job,
    events: &'a dyn JobEvents,
    base: usize,
    rest: usize,
    /// What the parts before this one came to, and what this one had
    /// already written when it was paused.
    before: Tally,
    /// The sources in trouble in the parts before this one.
    troubles: Vec<SourceTrouble>,
    told: Mutex<Told>,
}

/// What a [`Bridge`] knows, sent or not yet.
#[derive(Default)]
struct Told {
    last: Option<Instant>,
    /// The core's total for this part, once it started.
    started: usize,
    /// How many images of this part are over: several are written at once,
    /// and the one that begins says nothing about the others.
    over: usize,
    tally: Tally,
    /// Not sent yet.
    landed: VecDeque<Ending>,
    troubles: Vec<SourceTrouble>,
}

impl<'a> Bridge<'a> {
    fn spanning(
        job: &'a Job,
        events: &'a dyn JobEvents,
        (base, rest): (usize, usize),
        before: Tally,
        troubles: Vec<SourceTrouble>,
    ) -> Bridge<'a> {
        Bridge {
            job,
            events,
            base,
            rest,
            before,
            told: Mutex::new(Told {
                troubles: troubles.clone(),
                ..Told::default()
            }),
            troubles,
        }
    }

    /// The core's total for this part (0 when it never started).
    fn counted(&self) -> usize {
        lock(&self.told).started
    }

    /// What the parts up to this one came to.
    fn tally(&self) -> Tally {
        self.before + lock(&self.told).tally
    }

    /// The sources in trouble up to this part.
    fn troubles(&self) -> Vec<SourceTrouble> {
        lock(&self.told).troubles.clone()
    }

    /// Notes where the job is; the webview hears of it when `now`, or when
    /// it has not heard for [`PROGRESS_EVERY`]. `told` stays locked until it
    /// is sent, so that several workers are heard in order.
    fn tell(&self, told: &mut Told, view: JobProgressView, now: bool) {
        lock(&self.job.data).progress = Some(view.clone());
        let due = now || told.last.is_none_or(|t| t.elapsed() >= PROGRESS_EVERY);
        if !due {
            return;
        }
        told.last = Some(Instant::now());
        let event = JobProgressEvent {
            job: self.job.id,
            phase: view.phase,
            done: view.done,
            total: view.total,
            label: view.label,
            asking: view.asking,
            tally: self.before + told.tally,
            landed: told.landed.drain(..).collect(),
            troubles: told.troubles.clone(),
        };
        self.events.progress(event);
    }

    /// Says again where the job was, with what is new since.
    fn again(&self, told: &mut Told) {
        let view = lock(&self.job.data).progress.clone();
        if let Some(view) = view {
            self.tell(told, view, true);
        }
    }

    fn at(&self, phase: Phase, done: usize, total: usize, label: String) -> JobProgressView {
        JobProgressView {
            phase,
            done: self.base + done,
            total: self.base + total + self.rest,
            label,
            asking: None,
        }
    }
}

impl ProgressSink for Bridge<'_> {
    fn event(&self, e: ProgressEvent) {
        let told = &mut *lock(&self.told);
        match e {
            ProgressEvent::Started { phase, total } => {
                told.started = total;
                self.tell(told, self.at(phase, 0, total, String::new()), true);
            }
            ProgressEvent::Asking { source } => {
                let mut view = self.at(Phase::Gather, 0, 0, String::new());
                view.asking = source;
                self.tell(told, view, true);
            }
            ProgressEvent::Item {
                phase,
                done,
                total,
                label,
            } => {
                let over = match phase {
                    Phase::Gather => done,
                    Phase::Apply => told.over,
                };
                let edge = done == 0 || done + 1 >= total;
                self.tell(told, self.at(phase, over, total, label), edge);
            }
            ProgressEvent::Ended {
                phase,
                done,
                total,
                ending,
                before,
            } => {
                if let Some(before) = before {
                    told.tally.uncount(before);
                }
                told.tally.count(ending);
                if told.landed.len() == LANDED_MAX {
                    told.landed.pop_front();
                }
                told.landed.push_back(ending);
                // Workers may say so out of order: those heard are counted.
                told.over += 1;
                let done = match phase {
                    Phase::Gather => done,
                    Phase::Apply => told.over,
                };
                // The next item begins at once and tells it, with its name;
                // near the end there may be none.
                let mut d = lock(&self.job.data);
                if let Some(p) = d.progress.as_mut() {
                    p.done = self.base + done;
                }
                drop(d);
                let left = total.saturating_sub(done);
                if phase == Phase::Apply && left < APPLY_WORKERS {
                    self.again(told);
                }
            }
            ProgressEvent::Troubles(now) => told.troubles = joined(&self.troubles, now),
            ProgressEvent::Settled(tally) => {
                let changed = std::mem::replace(&mut told.tally, tally) != tally;
                if changed {
                    self.again(told);
                }
            }
            ProgressEvent::Finished { .. } => self.again(told),
            ProgressEvent::Warning(_) => {}
        }
    }
}

/// `now`, and the sources in `before` it says nothing of.
fn joined(before: &[SourceTrouble], now: Vec<SourceTrouble>) -> Vec<SourceTrouble> {
    let mut all = now;
    for t in before {
        if !all.iter().any(|x| x.source == t.source) {
            all.push(t.clone());
        }
    }
    all
}

/// How many items a part's gather is expected to count before it starts:
/// one per chosen game (the core counts the games missing art, at most
/// that).
fn gather_weight(p: &JobPart) -> usize {
    match &p.spec.entry_ids {
        Some(ids) => ids.len(),
        None => p.spec.session.entries.len(),
    }
}

/// The items a part's first write sets out to write: its decided `auto`
/// ones.
fn to_write(p: &JobPart) -> BTreeSet<usize> {
    p.decided_plan().map_or_else(BTreeSet::new, |plan| {
        let items = plan.items.iter().enumerate();
        items
            .filter(|(_, i)| matches!(i.action, PlanAction::Auto { .. }))
            .map(|(n, _)| n)
            .collect()
    })
}

/// The job's fill settings: the snapshot's matching and sources, with the
/// wizard's media, scope, strategy and regions (empty = the settings' order).
fn settings_for(
    session: &Session,
    req: &FillRequest,
    cfg: &FillConfig,
) -> Result<FillSettings, IpcError> {
    let mut media: Vec<Media> = Vec::new();
    for &m in &req.media {
        if session.profile.slot(m).is_some() && !media.contains(&m) {
            media.push(m);
        }
    }
    if media.is_empty() {
        return Err(IpcError::BadRequest(
            "this layout cannot store the chosen art".into(),
        ));
    }
    let base = cfg.settings.fill_settings();
    let mut regions = parse_region_order(&req.regions.join(",")).map_err(IpcError::BadRequest)?;
    if regions.is_empty() {
        regions = base.regions.clone();
    }
    Ok(FillSettings {
        media,
        scope: if req.overwrite == OverwritePolicy::Backup {
            Scope::All
        } else {
            Scope::Missing
        },
        strategy: req.strategy,
        regions,
        overrides_dir: Some(cfg.overrides_dir.clone()),
        library_dir: cfg.library_dir.clone(),
        refresh_sources: req.refresh_sources.clone(),
        ..base
    })
}

fn pause_view(phase: Phase, why: Option<&String>, kind: Option<PauseKind>) -> Option<PauseView> {
    why.map(|detail| PauseView {
        phase,
        kind: kind.unwrap_or(PauseKind::Offline),
        detail: detail.clone(),
        location: None,
    })
}

/// Images by ROM (absolute path).
type Wanted = BTreeMap<PathBuf, BTreeSet<Media>>;

/// Whether `item` has no image and one of `sources` gave no answer about it.
fn waits_for(item: &PlanItem, sources: &[String]) -> bool {
    match &item.action {
        PlanAction::None {
            reason:
                NoneReason::NotSearched { sources: who, .. } | NoneReason::OnlyWithKey { sources: who },
        } => who.iter().any(|s| sources.contains(s)),
        _ => false,
    }
}

/// Runs a job phase; a panic becomes an error, so the job ends `failed`
/// instead of staying `gathering`/`applying` (and `busy`) forever.
fn guarded<T>(f: impl FnOnce() -> Result<T, IpcError>) -> Result<T, IpcError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(IpcError::Io("the fill job stopped unexpectedly".into())))
}

/// Adds the unselected ROMs of each selected folder to `art`, with no art
/// states so they are never targets. The core decides per folder whether
/// its ROMs are numbered (`001 Name`) from every stem of the folder; a
/// selection must not change that decision, or a selected ROM would match
/// worse than in a whole-library fill.
fn add_folder_peers(session: &Session, wanted: &[u32], art: &mut [SystemArt]) {
    let selected: BTreeSet<u32> = wanted.iter().copied().collect();
    for (id, entry) in session.entries.iter().enumerate() {
        if selected.contains(&(id as u32)) {
            continue;
        }
        let dir = &session.systems[entry.system as usize].dir;
        if let Some(system) = art.iter_mut().find(|s| &s.scan.dir == dir) {
            system.roms.push(RomArt {
                rom: entry.rom.clone(),
                art: BTreeMap::new(),
            });
        }
    }
}

/// How many of the items this write set out to write are over in part `p`,
/// and what they came to.
fn written_by(p: &JobPart) -> (usize, Tally) {
    let (mut over, mut tally) = (0, Tally::default());
    for item in p.report.iter().flat_map(|r| {
        let at = |n: &usize| r.items.get(*n);
        p.writing.iter().filter_map(at)
    }) {
        if let Some(ending) = item.status.ending() {
            over += 1;
            tally.count(ending);
        }
    }
    (over, tally)
}

/// How a part's gather ended.
enum Gathered {
    Planned,
    Paused,
    Cancelled,
}

/// Gathers the parts from the cursor on, in order (D54).
fn spawn_gather(job: Arc<Job>, events: Arc<dyn JobEvents>) {
    std::thread::spawn(move || {
        let ended = guarded(|| {
            with_env(&job.cfg, |env| {
                let db = SystemDb::builtin();
                let (from, n, mut base, mut tally, mut troubles) = {
                    let d = lock(&job.data);
                    // Parts gathered before a pause count as gathered.
                    let before = || {
                        d.parts[..d.cursor.min(d.parts.len())]
                            .iter()
                            .filter(|p| p.state != PartState::Skipped)
                    };
                    let tally = before()
                        .filter_map(|p| p.plan.as_ref())
                        .fold(Tally::default(), |t, plan| t + plan.tally());
                    let base = before().map(gather_weight).sum::<usize>();
                    let troubles = before()
                        .filter_map(|p| p.plan.as_ref())
                        .fold(Vec::new(), |t, plan| joined(&t, plan.troubles.clone()));
                    (d.cursor, d.parts.len(), base, tally, troubles)
                };
                for k in from..n {
                    let (spec, settings, lost, rest) = {
                        let mut guard = lock(&job.data);
                        let d = &mut *guard;
                        if matches!(d.parts[k].state, PartState::Skipped | PartState::Done) {
                            continue;
                        }
                        let rest = d.parts[k + 1..]
                            .iter()
                            .filter(|p| !matches!(p.state, PartState::Skipped | PartState::Done))
                            .map(gather_weight)
                            .sum::<usize>();
                        let p = &mut d.parts[k];
                        p.plan = None;
                        p.decisions.clear();
                        p.report = None;
                        p.earlier.clear();
                        p.writing.clear();
                        p.entry_ids.clear();
                        p.state = PartState::Pending;
                        d.cursor = k;
                        (
                            p.spec.clone(),
                            p.settings.clone(),
                            Arc::clone(&p.lost),
                            rest,
                        )
                    };
                    let session = &spec.session;
                    let ids: Vec<u32> = match &spec.entry_ids {
                        Some(ids) => ids.clone(),
                        None => (0..session.entries.len() as u32).collect(),
                    };
                    let (scan, wanted) = subset_scan(session, &ids);
                    let mut art = resolve_art(&scan, &session.profile, &db, &settings.media);
                    add_folder_peers(session, &wanted, &mut art);
                    let root = std::path::absolute(&session.root)
                        .map_err(|e| IpcError::Io(e.to_string()))?;
                    let at = (base, rest);
                    let sink = Bridge::spanning(&job, events.as_ref(), at, tally, troubles);
                    let plan = env.plan(
                        &root,
                        &session.profile,
                        &db,
                        &art,
                        &settings,
                        &sink,
                        &job.halt,
                    );
                    base += sink.counted();
                    tally = sink.tally();
                    troubles = sink.troubles();
                    // Also of a run that was stopped.
                    job.cfg.saw(&plan);
                    if job.cancel.load(Ordering::SeqCst) {
                        return Ok(Gathered::Cancelled);
                    }
                    let mut d = lock(&job.data);
                    if lost.load(Ordering::SeqCst) {
                        // The drive left while gathering: the gather pauses
                        // (it is gathered again on resume).
                        let location = d.parts[k].pause_location();
                        d.paused = Some(PauseView {
                            phase: Phase::Gather,
                            kind: PauseKind::Volume,
                            detail: format!("the drive of {} was disconnected", spec.label),
                            location,
                        });
                        d.parts[k].state = PartState::Paused;
                        return Ok(Gathered::Paused);
                    }
                    drop(d);
                    events.gathered(&plan.troubles, &plan.answered);
                    let mut d = lock(&job.data);
                    let index = entry_index(session);
                    let p = &mut d.parts[k];
                    p.entry_ids = plan
                        .items
                        .iter()
                        .map(|i| {
                            rom_path(session, &i.folder, &i.rel_path)
                                .and_then(|path| index.get(&path).copied())
                                .map(|local| local + spec.offset)
                        })
                        .collect();
                    let paused = pause_view(Phase::Gather, plan.paused.as_ref(), plan.pause_kind);
                    p.plan = Some(plan);
                    p.state = PartState::Gathered;
                    d.rebase();
                    if paused.is_some() {
                        d.parts[k].state = PartState::Paused;
                        d.paused = paused;
                        return Ok(Gathered::Paused);
                    }
                }
                Ok(Gathered::Planned)
            })
        });
        {
            let mut d = lock(&job.data);
            d.progress = None;
            match ended {
                Err(e) => {
                    d.state = JobState::Failed;
                    d.error = Some(e.to_string());
                }
                Ok(Gathered::Cancelled) => {
                    d.state = JobState::Cancelled;
                    d.paused = None;
                }
                Ok(Gathered::Paused) => d.state = JobState::Paused,
                Ok(Gathered::Planned) => {
                    d.paused = None;
                    d.cursor = 0;
                    d.state = JobState::Planned;
                }
            }
        }
        events.changed(job.view());
    });
}

/// How the apply of the parts ended.
enum Applied {
    Done,
    Paused,
    Cancelled,
    Failed(IpcError),
}

/// Applies the parts from the cursor on, one after another (D54): each
/// part's place is checked before it starts; a paused part resumes into
/// its own journal.
fn spawn_apply(job: Arc<Job>, events: Arc<dyn JobEvents>) {
    std::thread::spawn(move || {
        let ended = loop {
            let (k, place, todo, resumed, spec, lost, base, rest, tally) = {
                let mut d = lock(&job.data);
                let k = d.cursor;
                let round = d.rounds;
                let Some(p) = d.parts.get_mut(k) else {
                    break Applied::Done;
                };
                if matches!(p.state, PartState::Done | PartState::Skipped) {
                    d.cursor += 1;
                    continue;
                }
                let Some(plan) = p.decided_plan() else {
                    // Nothing was planned for it (an empty part).
                    d.parts[k].state = PartState::Done;
                    d.cursor += 1;
                    continue;
                };
                let ready = p.ready();
                if p.state == PartState::Reviewed {
                    // Its journal is finished: these go into a new one.
                    let done = p.report.as_mut().and_then(|r| r.job_id.take());
                    p.earlier.extend(done);
                }
                let (todo, resumed) = match &p.report {
                    Some(r) if matches!(p.state, PartState::Paused | PartState::Reviewed) => {
                        let mut indices = r.resumable_items();
                        indices.extend(ready);
                        indices.sort_unstable();
                        indices.dedup();
                        (plan.subset(&indices), Some((indices, r.job_id.clone())))
                    }
                    _ => (plan, None),
                };
                let mut spec = p.spec.clone();
                if round > 0 {
                    // Undone on its own, like any later job.
                    let group = spec.tag.group.take();
                    spec.tag.group = group.map(|g| format!("{g}-{round}"));
                }
                let p = &d.parts[k];
                // One progress over every part (D53): what is over in this
                // one and in those before it counts as done, also in a part
                // left out half way.
                let (base, tally) = d.parts[..=k]
                    .iter()
                    .map(written_by)
                    .fold((0, Tally::default()), |(n, t), (m, u)| (n + m, t + u));
                let rest = d.parts[k + 1..]
                    .iter()
                    .filter(|q| q.state != PartState::Skipped)
                    .map(|q| q.writing.len())
                    .sum::<usize>();
                (
                    k,
                    p.place(),
                    todo,
                    resumed,
                    spec,
                    Arc::clone(&p.lost),
                    base,
                    rest,
                    tally,
                )
            };
            if let Some(check) = &job.check {
                if let Err(e) = check(&place) {
                    // The drive is not there: the part pauses before
                    // anything is written to it.
                    let mut d = lock(&job.data);
                    let location = d.parts[k].pause_location();
                    d.parts[k].state = PartState::Paused;
                    d.paused = Some(PauseView {
                        phase: Phase::Apply,
                        kind: PauseKind::Volume,
                        detail: e.to_string(),
                        location,
                    });
                    break Applied::Paused;
                }
            }
            lock(&job.data).parts[k].state = PartState::Applying;
            let applied = guarded(|| {
                let cfg = &job.cfg;
                with_env(cfg, |env| {
                    let root = std::path::absolute(&spec.session.root)
                        .map_err(|e| IpcError::Io(e.to_string()))?;
                    let opts = ApplyOptions {
                        overwrite: job.overwrite,
                        // Only auto items and accepted/picked review items (D20).
                        include_review: false,
                        concurrency: cfg.net.concurrency.clamp(1, APPLY_WORKERS),
                        resume_job: resumed.as_ref().and_then(|(_, journal)| journal.clone()),
                        tag: spec.tag.clone(),
                        volume_lost: Some(Arc::clone(&lost)),
                        ..cfg.settings.apply_options(&root)
                    };
                    let at = (base, rest);
                    let sink = Bridge::spanning(&job, events.as_ref(), at, tally, Vec::new());
                    env.apply(&todo, &spec.session.profile, &opts, &sink, &job.cancel)
                        .map_err(IpcError::from)
                })
            });
            let report = match applied {
                Err(e) => break Applied::Failed(e),
                Ok(r) => r,
            };
            let mut touched = Vec::new();
            let outcome = {
                let mut guard = lock(&job.data);
                let d = &mut *guard;
                let p = &mut d.parts[k];
                for (j, item) in report.items.iter().enumerate() {
                    if matches!(
                        item.status,
                        ItemStatus::Filled { .. } | ItemStatus::Replaced { .. }
                    ) {
                        let n = resumed.as_ref().map_or(j, |(indices, _)| indices[j]);
                        if let Some(Some(id)) = p.entry_ids.get(n) {
                            touched.push(*id);
                        }
                    }
                }
                let merged = match (&resumed, p.report.take()) {
                    (Some((indices, _)), Some(mut first)) => {
                        first.merge_resumed(indices, report);
                        first
                    }
                    _ => report,
                };
                let paused = pause_view(Phase::Apply, merged.paused.as_ref(), merged.pause_kind);
                let cancelled = merged.cancelled;
                p.report = Some(merged);
                if cancelled {
                    p.state = PartState::Paused;
                    Some(Applied::Cancelled)
                } else if let Some(mut paused) = paused {
                    p.state = PartState::Paused;
                    if paused.kind == PauseKind::Volume {
                        paused.location = p.pause_location();
                    }
                    d.paused = Some(paused);
                    Some(Applied::Paused)
                } else {
                    p.state = PartState::Done;
                    d.cursor += 1;
                    None
                }
            };
            if !touched.is_empty() {
                events.written(job.generation, touched);
            }
            if let Some(end) = outcome {
                break end;
            }
        };
        {
            let mut d = lock(&job.data);
            d.progress = None;
            match ended {
                Applied::Done => {
                    d.paused = None;
                    d.state = JobState::Done;
                }
                Applied::Paused => d.state = JobState::Paused,
                Applied::Cancelled => {
                    d.paused = None;
                    d.state = JobState::Cancelled;
                }
                Applied::Failed(e) => {
                    d.state = JobState::Failed;
                    d.error = Some(e.to_string());
                }
            }
        }
        let view = job.view();
        if let Some(t) = &view.result {
            log::info!(
                "fill job {} {:?}: {} filled, {} replaced, {} without art, {} failed",
                view.id,
                view.state,
                t.filled,
                t.replaced,
                t.no_art,
                t.failed
            );
        }
        events.changed(view);
    });
}

/// Where a fill job's session sits in the open library and how its
/// journal is tagged.
#[derive(Clone, Debug, Default)]
pub struct JobScope {
    pub offset: u32,
    pub tag: JournalTag,
    /// The location's name (errors name the drive to connect).
    pub label: String,
    /// The location's volume identity when the job started: a run or a
    /// resume refuses another drive at the same path.
    pub volume_id: Option<String>,
}

/// The part a fill job writes next, for the rebind checks (A.2 §29).
pub struct NextPart {
    pub session: Arc<Session>,
    /// Its journal, once it wrote.
    pub journal: Option<String>,
    /// The job's data folder.
    pub data_dir: PathBuf,
}

/// Where a fill job writes: checked again before it runs or resumes
/// (library A.2: a drive may have gone or been swapped meanwhile).
#[derive(Clone, Debug)]
pub struct JobPlace {
    pub root: std::path::PathBuf,
    pub label: String,
    pub volume_id: Option<String>,
    /// The location id, when the job runs on a library location.
    pub location_id: Option<String>,
    /// The games the plan was made for.
    pub session: Arc<Session>,
}

/// The one fill job of the app.
#[derive(Default)]
pub struct JobManager {
    seq: AtomicU64,
    current: Mutex<Option<Arc<Job>>>,
    /// A manual write (drawer change, local image, removal, undo, an
    /// organise apply) runs.
    manual: Arc<AtomicBool>,
}

/// A manual write in progress; dropping it ends it.
#[must_use]
pub struct ManualWrite<'a>(&'a AtomicBool);

impl Drop for ManualWrite<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// A manual write a worker thread holds (an organise apply); dropping it
/// ends it, like [`ManualWrite`].
#[must_use]
pub struct OwnedManualWrite(Arc<AtomicBool>);

impl Drop for OwnedManualWrite {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl JobManager {
    /// Marks a manual write in progress until the guard drops, so the
    /// library never has two writers: refused while a job gathers or
    /// applies or another manual write runs, and `start`, `run` and
    /// `resume` are refused while it is held. The check and the mark are
    /// made under the locks those take.
    pub fn begin_manual(&self) -> Result<ManualWrite<'_>, IpcError> {
        self.mark_manual()?;
        Ok(ManualWrite(&self.manual))
    }

    /// [`Self::begin_manual`] for a write that outlives the call (it runs
    /// on a worker thread that drops the guard when it ends).
    pub fn begin_manual_owned(&self) -> Result<OwnedManualWrite, IpcError> {
        self.mark_manual()?;
        Ok(OwnedManualWrite(Arc::clone(&self.manual)))
    }

    /// Whether the job is paused (it resumes into its journal: nothing
    /// else may move the files under it meanwhile).
    pub fn paused(&self) -> bool {
        lock(&self.current)
            .as_ref()
            .is_some_and(|j| lock(&j.data).state == JobState::Paused)
    }

    fn mark_manual(&self) -> Result<(), IpcError> {
        let slot = lock(&self.current);
        let data = slot.as_ref().map(|j| lock(&j.data));
        let running = data
            .as_ref()
            .is_some_and(|d| matches!(d.state, JobState::Gathering | JobState::Applying));
        if running
            || self
                .manual
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
        {
            return Err(IpcError::JobRunning);
        }
        Ok(())
    }

    fn manual_running(&self) -> bool {
        self.manual.load(Ordering::SeqCst)
    }

    /// Whether something holds the library's writes: a job gathering,
    /// applying or paused, or a manual write (the Extras panel shows its
    /// listing as view only meanwhile).
    pub fn occupied(&self) -> bool {
        self.busy() || self.paused() || self.manual_running()
    }

    /// Whether the job is gathering or applying.
    pub fn busy(&self) -> bool {
        lock(&self.current).as_ref().is_some_and(|j| j.running())
    }

    pub fn current(&self) -> Option<JobView> {
        lock(&self.current).as_ref().map(|j| j.view())
    }

    fn job(&self, id: u64) -> Result<Arc<Job>, IpcError> {
        match lock(&self.current).as_ref() {
            None => Err(IpcError::NoJob),
            Some(j) if j.id != id => Err(IpcError::StaleJob),
            Some(j) => Ok(Arc::clone(j)),
        }
    }

    /// Starts the dry run of `req` over `session`. Refused while another
    /// job gathers or applies; a stopped job is replaced.
    pub fn start(
        &self,
        generation: u64,
        cfg: Arc<FillConfig>,
        session: Arc<Session>,
        req: &FillRequest,
        events: Arc<dyn JobEvents>,
    ) -> Result<JobView, IpcError> {
        self.start_in(generation, JobScope::default(), cfg, session, req, events)
    }

    /// [`Self::start`] on one location of the open library: `scope` says
    /// where its entries start and how its journal is tagged;
    /// `req.entry_ids`, if any, are the session's own ids.
    pub fn start_in(
        &self,
        generation: u64,
        scope: JobScope,
        cfg: Arc<FillConfig>,
        session: Arc<Session>,
        req: &FillRequest,
        events: Arc<dyn JobEvents>,
    ) -> Result<JobView, IpcError> {
        let location_id = scope.tag.location.as_ref().map(|l| l.root_id.clone());
        let part = PartSpec {
            session,
            offset: scope.offset,
            tag: scope.tag,
            label: scope.label,
            volume_id: scope.volume_id,
            location_id,
            entry_ids: req.entry_ids.clone(),
        };
        self.start_parts(generation, cfg, vec![part], Vec::new(), None, req, events)
    }

    /// Starts one job over `parts`, run in order under one review, one
    /// progress and one summary (library A.2 D53/D54); `offline` names the
    /// locations left out. A part whose layout stores none of the chosen
    /// art is left out with a plan warning; when every part is, its error
    /// is returned. `check` runs before each part starts.
    #[allow(clippy::too_many_arguments)]
    pub fn start_parts(
        &self,
        generation: u64,
        cfg: Arc<FillConfig>,
        parts: Vec<PartSpec>,
        offline: Vec<OfflineSkip>,
        check: Option<PlaceCheck>,
        req: &FillRequest,
        events: Arc<dyn JobEvents>,
    ) -> Result<JobView, IpcError> {
        let only = match &req.pending {
            Some(p) => Some(self.pending(p)?),
            None => None,
        };
        let mut built = Vec::new();
        let mut warnings = Vec::new();
        let mut first_err = None;
        for spec in parts {
            match settings_for(&spec.session, req, &cfg) {
                Ok(settings) => built.push(JobPart {
                    spec,
                    settings: FillSettings {
                        only: only.clone(),
                        ..settings
                    },
                    item_base: 0,
                    plan: None,
                    entry_ids: Vec::new(),
                    decisions: BTreeMap::new(),
                    report: None,
                    earlier: Vec::new(),
                    writing: BTreeSet::new(),
                    state: PartState::Pending,
                    lost: Arc::new(AtomicBool::new(false)),
                }),
                Err(e) => {
                    warnings.push(format!("{}: {e}", spec.label));
                    first_err.get_or_insert(e);
                }
            }
        }
        if built.is_empty() {
            return Err(first_err.unwrap_or_else(|| IpcError::BadRequest("nothing to fill".into())));
        }
        let job = {
            let mut slot = lock(&self.current);
            if self.manual_running() || slot.as_ref().is_some_and(|j| j.running()) {
                return Err(IpcError::JobRunning);
            }
            let job = Arc::new(Job {
                id: self.seq.fetch_add(1, Ordering::SeqCst) + 1,
                generation,
                cfg,
                overwrite: req.overwrite,
                cancel: AtomicBool::new(false),
                halt: Arc::new(AtomicBool::new(false)),
                check,
                data: Mutex::new(JobData {
                    state: JobState::Gathering,
                    progress: None,
                    paused: None,
                    parts: built,
                    cursor: 0,
                    offline,
                    warnings,
                    error: None,
                    rounds: 0,
                }),
            });
            *slot = Some(Arc::clone(&job));
            job
        };
        spawn_gather(Arc::clone(&job), events);
        Ok(job.view())
    }

    pub fn items(&self, job: u64, filter: ItemFilter) -> Result<Vec<JobItemView>, IpcError> {
        let job = self.job(job)?;
        let d = lock(&job.data);
        let mut out = Vec::new();
        for p in &d.parts {
            let Some(plan) = &p.plan else { continue };
            let outcome = |n: usize| {
                p.report
                    .as_ref()
                    .and_then(|r| r.items.get(n))
                    .map(|r| &r.status)
            };
            out.extend(
                plan.items
                    .iter()
                    .enumerate()
                    .filter(|(n, item)| match filter {
                        ItemFilter::All => true,
                        ItemFilter::Auto => matches!(item.action, PlanAction::Auto { .. }),
                        ItemFilter::Review => matches!(item.action, PlanAction::Review { .. }),
                        ItemFilter::Failed => {
                            matches!(outcome(*n), Some(ItemStatus::Failed { .. }))
                        }
                    })
                    .map(|(n, item)| {
                        JobItemView::new(
                            p.item_base + n,
                            item,
                            p.entry_ids.get(n).copied().flatten(),
                            p.decisions.get(&n).copied(),
                            outcome(n),
                        )
                    }),
            );
        }
        Ok(out)
    }

    /// The images fill `of.job` left behind, by ROM.
    fn pending(&self, of: &PendingOf) -> Result<Wanted, IpcError> {
        let job = self.job(of.job)?;
        let d = lock(&job.data);
        let mut out = Wanted::new();
        for item in d.parts.iter().flat_map(|p| &p.plan).flat_map(|p| &p.items) {
            if of.sources.is_empty() || waits_for(item, &of.sources) {
                out.entry(item.system_dir.join(&item.rel_path))
                    .or_default()
                    .insert(item.media);
            }
        }
        if out.is_empty() {
            return Err(IpcError::BadRequest("nothing is pending".into()));
        }
        Ok(out)
    }

    /// Asks `source` now whether it can answer about what job `job` left
    /// waiting for it, and why not when that is known. Nothing changes in
    /// the job.
    pub fn source_answers(
        &self,
        cfg: &FillConfig,
        job: u64,
        source: &str,
    ) -> Result<Result<(), Option<TroubleKind>>, IpcError> {
        let job = self.job(job)?;
        let (settings, units) = {
            let d = lock(&job.data);
            let mine = [source.to_string()];
            let units: BTreeSet<(String, Media)> = d
                .parts
                .iter()
                .flat_map(|p| &p.plan)
                .flat_map(|p| &p.items)
                .filter(|i| waits_for(i, &mine))
                .map(|i| (i.system_id.clone(), i.media))
                .collect();
            (d.parts.first().map(|p| p.settings.clone()), units)
        };
        let settings = settings.ok_or(IpcError::NoJob)?;
        with_env(cfg, |env| {
            Ok(env.can_answer(&settings, source, &units, &SystemDb::builtin()))
        })
    }

    /// Records review decisions: before the job runs, or once it is done
    /// on the images it left for review.
    pub fn decide(&self, job: u64, decisions: &[DecisionIn]) -> Result<JobView, IpcError> {
        let job = self.job(job)?;
        {
            let mut d = lock(&job.data);
            if self.manual_running() {
                return Err(IpcError::JobRunning);
            }
            let after = d.state == JobState::Done;
            if d.state != JobState::Planned && !after {
                return Err(IpcError::BadRequest(
                    "decisions are taken before the job runs".into(),
                ));
            }
            let mut routed = Vec::new();
            for x in decisions {
                let (k, n) = d
                    .route(x.index as usize)
                    .ok_or_else(|| IpcError::BadRequest(format!("no item {}", x.index)))?;
                let item = d.parts[k]
                    .plan
                    .as_ref()
                    .and_then(|p| p.items.get(n))
                    .ok_or_else(|| IpcError::BadRequest(format!("no item {}", x.index)))?;
                // Decisions the plan would drop silently (a `none` item, a
                // pick past the last candidate) are refused instead.
                let candidates = candidates_of(item).len();
                if candidates == 0 {
                    return Err(IpcError::BadRequest(format!(
                        "item {} has nothing to decide",
                        x.index
                    )));
                }
                let open = |r: &JobReport| {
                    matches!(
                        r.items.get(n).map(|i| &i.status),
                        Some(ItemStatus::SkippedReview | ItemStatus::Skipped)
                    )
                };
                if after && !d.parts[k].report.as_ref().is_some_and(open) {
                    return Err(IpcError::BadRequest(format!(
                        "item {} is already done",
                        x.index
                    )));
                }
                if let Decision::Pick { candidate } = x.decision {
                    if candidate >= candidates {
                        return Err(IpcError::BadRequest(format!(
                            "no candidate {candidate} for item {}",
                            x.index
                        )));
                    }
                }
                routed.push((k, n, x.decision));
            }
            for (k, n, decision) in routed {
                let p = &mut d.parts[k];
                p.decisions.insert(n, decision);
                if !after {
                    continue;
                }
                if let Some(r) = &mut p.report {
                    r.items[n].status = match decision {
                        Decision::Skip => ItemStatus::Skipped,
                        _ => ItemStatus::SkippedReview,
                    };
                    r.recount();
                }
                p.state = match p.ready().is_empty() {
                    true => PartState::Done,
                    false => PartState::Reviewed,
                };
            }
            if after {
                d.cursor = 0;
            }
        }
        Ok(job.view())
    }

    /// Where job `job` writes next: the first part at or after its cursor
    /// that is neither done nor left out (see [`JobPlace`]).
    pub fn place(&self, job: u64) -> Result<JobPlace, IpcError> {
        let job = self.job(job)?;
        let d = lock(&job.data);
        d.parts
            .iter()
            .skip(d.cursor)
            .find(|p| !matches!(p.state, PartState::Done | PartState::Skipped))
            .map(JobPart::place)
            .ok_or(IpcError::NoJob)
    }

    /// Where every part not done or skipped yet writes: `(part, place)`.
    pub fn places(&self, job: u64) -> Result<Vec<(usize, JobPlace)>, IpcError> {
        let job = self.job(job)?;
        let d = lock(&job.data);
        Ok(d.parts
            .iter()
            .enumerate()
            .filter(|(_, p)| !matches!(p.state, PartState::Done | PartState::Skipped))
            .map(|(k, p)| (k, p.place()))
            .collect())
    }

    /// Applies the decided plan on a worker thread, with the settings
    /// snapshot the job started with. A plan that writes nothing does not
    /// run: it would end as a finished job that did nothing. A finished job
    /// runs again for the images accepted in a later review.
    pub fn run(&self, job: u64, events: Arc<dyn JobEvents>) -> Result<JobView, IpcError> {
        let job = self.job(job)?;
        {
            let mut d = lock(&job.data);
            if self.manual_running() {
                return Err(IpcError::JobRunning);
            }
            let again = d.state == JobState::Done;
            if d.state != JobState::Planned && !again {
                return Err(IpcError::BadRequest("the job is not ready to run".into()));
            }
            if d.parts.iter().all(|p| p.plan.is_none()) {
                return Err(IpcError::NoJob);
            }
            let left = |p: &JobPart| match again {
                true => p.ready().into_iter().collect(),
                false => to_write(p),
            };
            let writing: Vec<BTreeSet<usize>> = d.parts.iter().map(left).collect();
            if writing.iter().all(BTreeSet::is_empty) {
                return Err(IpcError::NothingToWrite);
            }
            for (p, mut items) in d.parts.iter_mut().zip(writing) {
                if p.state == PartState::Reviewed {
                    let left = p.report.iter().flat_map(JobReport::resumable_items);
                    items.extend(left);
                }
                p.writing = items;
            }
            d.rounds += u32::from(again);
            d.cursor = 0;
            d.state = JobState::Applying;
        }
        spawn_apply(Arc::clone(&job), events);
        Ok(job.view())
    }

    /// Continues a paused job: the dry run again from the paused part, or
    /// the items not done yet into the paused part's journal (in the data
    /// folder the job started with), then the parts after it.
    pub fn resume(&self, job: u64, events: Arc<dyn JobEvents>) -> Result<JobView, IpcError> {
        let job = self.job(job)?;
        let mut d = lock(&job.data);
        if self.manual_running() {
            return Err(IpcError::JobRunning);
        }
        if d.state != JobState::Paused {
            return Err(IpcError::BadRequest("the job is not paused".into()));
        }
        let phase = d.paused.as_ref().map_or(Phase::Apply, |p| p.phase);
        job.halt.store(false, Ordering::SeqCst);
        let k = d.cursor;
        if let Some(p) = d.parts.get(k) {
            p.lost.store(false, Ordering::SeqCst);
        }
        d.paused = None;
        if phase == Phase::Gather {
            d.state = JobState::Gathering;
            drop(d);
            spawn_gather(Arc::clone(&job), events);
        } else {
            d.state = JobState::Applying;
            drop(d);
            spawn_apply(Arc::clone(&job), events);
        }
        Ok(job.view())
    }

    /// «Continuar sin {disco}» (D54): a job paused because a location's
    /// drive is not there leaves that part as it is (its journal stays
    /// undoable) and goes on with the next one; after the last part the
    /// job is done.
    pub fn skip_location(&self, job: u64, events: Arc<dyn JobEvents>) -> Result<JobView, IpcError> {
        let job = self.job(job)?;
        let mut d = lock(&job.data);
        if self.manual_running() {
            return Err(IpcError::JobRunning);
        }
        let on_location = d
            .paused
            .as_ref()
            .is_some_and(|p| p.kind == PauseKind::Volume && p.location.is_some());
        if d.state != JobState::Paused || !on_location {
            return Err(IpcError::BadRequest(
                "only a job paused on a missing drive can go on without it".into(),
            ));
        }
        let phase = d.paused.as_ref().map_or(Phase::Apply, |p| p.phase);
        job.halt.store(false, Ordering::SeqCst);
        let k = d.cursor;
        d.parts[k].state = PartState::Skipped;
        d.parts[k].lost.store(false, Ordering::SeqCst);
        d.paused = None;
        d.cursor = k + 1;
        let more = d.parts[k + 1..]
            .iter()
            .any(|p| !matches!(p.state, PartState::Done | PartState::Skipped));
        if phase == Phase::Gather {
            if more {
                d.state = JobState::Gathering;
                drop(d);
                spawn_gather(Arc::clone(&job), events);
            } else if d.parts.iter().any(|p| p.plan.is_some()) {
                d.cursor = 0;
                d.state = JobState::Planned;
                drop(d);
                events.changed(job.view());
            } else {
                d.state = JobState::Cancelled;
                drop(d);
                events.changed(job.view());
            }
        } else if more {
            d.state = JobState::Applying;
            drop(d);
            spawn_apply(Arc::clone(&job), events);
        } else {
            d.state = JobState::Done;
            drop(d);
            events.changed(job.view());
        }
        Ok(job.view())
    }

    /// Flags the running job's current part when its location's drive
    /// left (D56): `location_id` when both are known, else `root`
    /// compared by path component. A pending part is not flagged (its own
    /// start check pauses it). True when something was flagged.
    pub fn location_lost(&self, location_id: Option<&str>, root: &std::path::Path) -> bool {
        let Some(job) = lock(&self.current).clone() else {
            return false;
        };
        let d = lock(&job.data);
        if !matches!(d.state, JobState::Gathering | JobState::Applying) {
            return false;
        }
        let Some(p) = d.parts.get(d.cursor) else {
            return false;
        };
        let hit = match (location_id, p.spec.location_id.as_deref()) {
            (Some(a), Some(b)) => a == b,
            _ => {
                let here = std::path::absolute(&p.spec.session.root)
                    .unwrap_or_else(|_| p.spec.session.root.clone());
                let gone = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
                here.starts_with(&gone)
            }
        };
        if hit {
            p.lost.store(true, Ordering::SeqCst);
            job.halt.store(true, Ordering::SeqCst);
        }
        hit
    }

    /// The part job `job` writes next: its session, the journal it writes
    /// into (once it wrote) and the job's data folder (library A.2 §29).
    pub fn next_part(&self, job: u64) -> Result<NextPart, IpcError> {
        let job = self.job(job)?;
        let d = lock(&job.data);
        let p = d
            .parts
            .iter()
            .skip(d.cursor)
            .find(|p| !matches!(p.state, PartState::Done | PartState::Skipped))
            .ok_or(IpcError::NoJob)?;
        Ok(NextPart {
            session: Arc::clone(&p.spec.session),
            journal: p.report.as_ref().and_then(|r| r.job_id.clone()),
            data_dir: job.cfg.data_dir.clone(),
        })
    }

    /// Moves the part job `job` writes next onto `live`, the same
    /// location's session at the path its drive came back at (library
    /// A.2 §29): its journal first (atomic, in the data folder), then its
    /// session, plan and partial report. Only a paused or planned job,
    /// with no manual write running; the caller has checked the drive and
    /// a sample of its files.
    pub fn rebind(&self, job: u64, live: &Session) -> Result<(), IpcError> {
        let job = self.job(job)?;
        let mut guard = lock(&job.data);
        if self.manual_running() {
            return Err(IpcError::JobRunning);
        }
        if !matches!(guard.state, JobState::Paused | JobState::Planned) {
            return Err(IpcError::BadRequest("the job is not paused".into()));
        }
        let d = &mut *guard;
        let k = (d.cursor..d.parts.len())
            .find(|&k| !matches!(d.parts[k].state, PartState::Done | PartState::Skipped))
            .ok_or(IpcError::NoJob)?;
        let p = &mut d.parts[k];
        let old = Arc::clone(&p.spec.session);
        let absolute =
            |r: &std::path::Path| std::path::absolute(r).map_err(|e| IpcError::Io(e.to_string()));
        let (from, to) = (absolute(&old.root)?, absolute(&live.root)?);
        if let Some(journal) = p.report.as_ref().and_then(|r| r.job_id.clone()) {
            coverly_core::write::rebase_journal(&job.cfg.data_dir, &journal, &from, &to)?;
        }
        let pairs = [
            (old.root_canon.clone(), live.root_canon.clone()),
            (from, to),
            (old.root.clone(), live.root.clone()),
        ];
        let move_path = |p: &mut PathBuf| {
            for (from, to) in &pairs {
                if let Some(new) = coverly_core::write::rebased_path(p, from, to) {
                    *p = new;
                    return;
                }
            }
        };
        if let Some(plan) = &mut p.plan {
            move_path(&mut plan.root);
            for item in &mut plan.items {
                move_path(&mut item.target);
                move_path(&mut item.system_dir);
            }
        }
        if let Some(report) = &mut p.report {
            for item in &mut report.items {
                move_path(&mut item.target);
                if let ItemStatus::Replaced { path, .. } = &mut item.status {
                    move_path(path);
                }
            }
        }
        p.spec.session = Arc::new(old.rebased(live));
        log::info!(
            "fill job {}: «{}» rebound to {}",
            job.id,
            p.spec.label,
            live.root.display()
        );
        Ok(())
    }

    /// Stops a running job (its thread ends it as `cancelled`) or ends a
    /// planned or paused one.
    pub fn cancel(&self, job: u64) -> Result<JobView, IpcError> {
        let job = self.job(job)?;
        job.cancel.store(true, Ordering::SeqCst);
        job.halt.store(true, Ordering::SeqCst);
        {
            let mut d = lock(&job.data);
            if matches!(d.state, JobState::Planned | JobState::Paused) {
                d.state = JobState::Cancelled;
                d.paused = None;
            }
        }
        Ok(job.view())
    }

    /// Candidate `candidate` of item `index`, re-encoded as it would be written.
    pub fn candidate_image(
        &self,
        cfg: &FillConfig,
        job: u64,
        index: u32,
        candidate: u32,
    ) -> Result<Vec<u8>, IpcError> {
        let job = self.job(job)?;
        let (c, session) = {
            let d = lock(&job.data);
            let (k, n) = d
                .route(index as usize)
                .ok_or_else(|| IpcError::BadRequest(format!("no item {index}")))?;
            let p = &d.parts[k];
            let item = p
                .plan
                .as_ref()
                .and_then(|plan| plan.items.get(n))
                .ok_or_else(|| IpcError::BadRequest(format!("no item {index}")))?;
            let c = candidates_of(item)
                .get(candidate as usize)
                .map(|c| (*c).clone())
                .ok_or_else(|| IpcError::BadRequest(format!("no candidate {candidate}")))?;
            (c, Arc::clone(&p.spec.session))
        };
        let opts = cfg.settings.manual_options();
        with_env(cfg, |env| {
            Ok(env.candidate_image(&session.profile, &c, &opts)?.bytes)
        })
    }

    /// The outcomes so far, every part's in global order (for exports).
    pub fn report(&self, job: u64) -> Result<JobReport, IpcError> {
        let job = self.job(job)?;
        let d = lock(&job.data);
        d.report()
            .ok_or_else(|| IpcError::BadRequest("the job has not run yet".into()))
    }
}

#[cfg(test)]
mod tests;
