//! Copying to a device from the app backend (devices spec §11.4). Cards are
//! folders on fake volumes; no real one is written on.

mod common;
#[path = "../../crates/coverly-core/tests/devices_fx/mod.rs"]
mod devices_fx;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use coverly_core::devices::copy::Paused;
use coverly_core::devices::view::{Decision, RowsQuery, Will};
use coverly_core::library::LibraryDb;
use coverly_core::volumes::eject::EjectError;
use coverly_core::volumes::physical::Disks;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::device_copy::{
    apply_device_sync, go_on, CopyAnswer, CopyEnd, CopyKind, CopyPlan, CopyState, DeviceCopyView,
    JobGoes, JobRequest,
};
use coverly_roms_lib::devices::{
    self, AddDevice, Answer, DecideGames, DeviceCard, DeviceEvents, DeviceReadEvent, DeviceState,
    DevicesView, PickGames, Step,
};
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::state::AppState;
use devices_fx::{noise, put, tree, T};
use tempfile::TempDir;

/// The smallest picture there is.
const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 16, 80, 48, 248, 15, 0, 2,
    4, 1, 96, 141, 188, 187, 113, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

type Hook = Box<dyn Fn(&DeviceCopyView) + Send>;

#[derive(Default)]
struct Recorder {
    reads: Mutex<Vec<DeviceReadEvent>>,
    copies: Mutex<Vec<DeviceCopyView>>,
    hook: Mutex<Option<Hook>>,
}

impl DeviceEvents for Recorder {
    fn devices(&self, _: DevicesView) {}

    fn read(&self, event: DeviceReadEvent) {
        self.reads.lock().unwrap().push(event);
    }

    fn copy(&self, view: DeviceCopyView) {
        self.copies.lock().unwrap().push(view.clone());
        if let Some(hook) = &*self.hook.lock().unwrap() {
            hook(&view);
        }
    }
}

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    resolver: Arc<FakeResolver>,
    st: Arc<AppState>,
    rec: Arc<Recorder>,
    events: Arc<dyn DeviceEvents>,
    profile: String,
    id: String,
}

fn app(base: &Path, resolver: &Arc<FakeResolver>) -> Arc<AppState> {
    let config = FillConfig::new(base.join("cache"), base.join("data"));
    Arc::new(AppState::new(base.join("config"), config).with_volume_resolver(resolver.clone()))
}

fn wait_until(what: impl Fn() -> bool) {
    let since = Instant::now();
    while !what() {
        assert!(since.elapsed() < Duration::from_secs(30), "it never came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Fx {
    /// A library with `games` of SNES, all chosen for a card with twenty
    /// games of its own; `own_file`: with Coverly's file on it.
    fn new(games: usize, own_file: bool) -> Fx {
        Fx::with_stock(games, own_file, 20)
    }

    /// The same, with `stock` games on the card.
    fn with_stock(games: usize, own_file: bool, stock: usize) -> Fx {
        let mut f = Fx::empty();
        for i in 0..games {
            let name = format!("snes/Game {i:03}.sfc");
            put(&f.base.join("Library"), &name, &noise(200_000 + i), T);
        }
        for i in 0..stock {
            let name = format!("roms/gba/Stock {i:02}.gba");
            put(&f.card(), &name, &noise(700 + i), T);
        }
        put(&f.card(), "system/batocera.conf", b"", T);
        f.begin("batocera", own_file);
        f
    }

    /// Three games with a cover each: the first one is on the card, without
    /// it, and the others are chosen.
    fn with_covers() -> Fx {
        let mut f = Fx::empty();
        for i in 0..3 {
            let library = f.base.join("Library");
            put(&library, &format!("gba/Game {i}.gba"), &noise(5_000 + i), T);
            put(&library, &format!("gba/.media/Game {i}.png"), &PNG, T);
        }
        put(&f.card(), "Roms/GBA/Game 0.gba", &noise(5_000), T);
        for i in 0..20 {
            let name = format!("Roms/GBA/Stock {i:02}.gba");
            put(&f.card(), &name, &noise(700 + i), T);
        }
        fs::create_dir_all(f.card().join(".tmp_update")).unwrap();
        f.begin("onion", true);
        f
    }

    /// Two disks, with nothing on them yet.
    fn empty() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:HOME")]));
        for disk in ["Library", "Card"] {
            fs::create_dir_all(base.join(disk)).unwrap();
            let id = format!("uuid:{disk}");
            resolver.mount(&base.join(disk), &id);
            resolver.set_space(&id, 64_000_000_000, 32_000_000_000);
        }
        let st = app(&base, &resolver);
        let rec = Arc::new(Recorder::default());
        let events: Arc<dyn DeviceEvents> = rec.clone();
        Fx {
            _tmp: tmp,
            base,
            resolver,
            st,
            rec,
            events,
            profile: String::new(),
            id: String::new(),
        }
    }

    fn begin(&mut self, profile: &str, own_file: bool) {
        let library = self.base.join("Library").display().to_string();
        (self
            .st
            .create_library("Mi biblioteca", "coverly-library", &[library]))
        .unwrap();
        self.st.open_my_library(&mut |_| {}).unwrap();
        self.profile = profile.into();
        self.id = self.add(own_file);
        self.choose();
    }

    fn add(&self, own_file: bool) -> String {
        let path = self.card().display().to_string();
        let seen = self
            .st
            .probe_device(&path, Some(self.profile.clone()), vec![], vec![])
            .unwrap();
        let new = AddDevice {
            path,
            nickname: "Mi consola".into(),
            icon: "handheld".into(),
            profile_id: self.profile.clone(),
            places: seen.places,
            systems: vec![],
            is_copy: false,
            other_folder: false,
            other_card: false,
            card_file: own_file,
        };
        let before = self.reads();
        let view = devices::add_device(&self.st, &new, &self.events).unwrap();
        wait_until(|| self.reads() > before);
        view.devices[0].id.clone()
    }

    fn choose(&self) {
        let rows = self.rows();
        let game =
            |r: &coverly_core::devices::view::DeviceRow| Some(r.library.as_ref()?.id.clone());
        let lacks = |r: &&coverly_core::devices::view::DeviceRow| r.device.is_none();
        let games = rows.iter().filter(lacks).filter_map(game).collect();
        let request = PickGames {
            games,
            take: true,
            ..PickGames::default()
        };
        self.st.pick_device_games(&self.id, request).unwrap();
    }

    fn rows(&self) -> Vec<coverly_core::devices::view::DeviceRow> {
        let query = RowsQuery {
            limit: 500,
            ..RowsQuery::default()
        };
        self.st.device_comparison(&self.id, query).unwrap().rows
    }

    /// Each thing on a disk of its own, but for `on_card`.
    fn disks<'a>(&'a self, on_card: &'a [&str]) -> impl Fn(&Path) -> Option<Disks> + 'a {
        move |path| {
            let on = |name: &&str| path == self.base.join(name);
            let is_card = path == self.card() || on_card.iter().any(on);
            let disk = if is_card { "disk4" } else { "disk0" };
            Some(Disks::from([disk.to_string()]))
        }
    }

    fn card(&self) -> PathBuf {
        self.base.join("Card")
    }

    fn reads(&self) -> usize {
        let reads = self.rec.reads.lock().unwrap();
        reads.iter().filter(|e| e.finished).count()
    }

    fn device(&self) -> DeviceCard {
        self.st.list_devices().unwrap().devices.remove(0)
    }

    fn plan(&self) -> CopyPlan {
        self.st.plan_device_sync(&self.id, false).unwrap()
    }

    fn apply(&self, plan: &CopyPlan, yes: bool) -> Result<CopyAnswer, IpcError> {
        let (id, token) = (&self.id, &plan.token);
        apply_device_sync(&self.st, id, token, yes, false, &self.events)
    }

    /// The end of the copy that runs.
    fn end(&self) -> DeviceCopyView {
        let ended = || {
            self.st
                .device_copy()
                .filter(|v| v.state == CopyState::Ended)
        };
        wait_until(|| {
            let told = self.rec.copies.lock().unwrap();
            ended().is_some() && told.last() == ended().as_ref()
        });
        ended().unwrap()
    }

    fn copy(&self) -> CopyEnd {
        let plan = self.plan();
        let yes = plan.question.is_some();
        assert_eq!(self.apply(&plan, yes).unwrap(), CopyAnswer::Started);
        let view = self.end();
        assert_eq!(view.error, None);
        view.end.unwrap()
    }

    fn go(&self, goes: JobGoes, request: &JobRequest) -> Result<CopyAnswer, IpcError> {
        go_on(&self.st, goes, request, &self.events)
    }

    /// Says yes to its question, if it is asked.
    fn go_with_yes(&self, goes: JobGoes, job: &str) -> CopyEnd {
        let mut request = JobRequest {
            job: job.into(),
            ..JobRequest::default()
        };
        let mut answer = self.go(goes, &request).unwrap();
        if let CopyAnswer::Ask { token, .. } = &answer {
            request.token = Some(token.clone());
            answer = self.go(goes, &request).unwrap();
        }
        assert_eq!(answer, CopyAnswer::Started);
        let view = self.end();
        assert_eq!(view.error, None);
        view.end.unwrap()
    }

    fn during(&self, hook: impl Fn(&DeviceCopyView) + Send + 'static) {
        *self.rec.hook.lock().unwrap() = Some(Box::new(hook));
    }

    fn stop_at(&self, game: usize) {
        let st = Arc::clone(&self.st);
        self.during(move |v| {
            if v.state == CopyState::Running && v.game == game {
                st.stop_device_sync();
            }
        });
    }
}

fn names(card: &Path) -> Vec<String> {
    let all = tree(card).into_iter().map(|(name, ..)| name);
    all.filter(|n| !n.starts_with(".coverly")).collect()
}

#[test]
fn the_plan_shown_is_the_plan_applied() {
    let f = Fx::new(3, true);
    let plan = f.plan();
    let to: Vec<String> = (plan.plan.games.iter().flat_map(|g| &g.files))
        .map(|file| file.to.clone())
        .collect();
    assert_eq!(to.len(), 3);
    assert!(!plan.large);
    let before = names(&f.card());
    assert_eq!(f.apply(&plan, true).unwrap(), CopyAnswer::Started);
    let view = f.end();
    let end = view.end.unwrap();
    assert_eq!((view.kind, end.done.len(), end.of), (CopyKind::Copy, 3, 3));
    assert!(end.failed.is_empty() && end.paused.is_none() && !end.not_kept);
    let after = names(&f.card());
    let new: Vec<&String> = after.iter().filter(|n| !before.contains(n)).collect();
    assert!(to.iter().all(|t| new.contains(&t)), "{new:?}");
    // The table knows it without another read.
    assert!(f.rows().iter().all(|r| r.will == Will::Nothing));
    assert_eq!(f.device().job, None);
    assert!(f.plan().plan.games.is_empty());
}

#[test]
fn a_plan_that_expired_comes_back_new() {
    let f = Fx::new(3, true);
    let plan = f.plan();
    let before = names(&f.card());
    put(
        &f.base.join("Library"),
        "snes/Game 001.sfc",
        &noise(777),
        T + 60,
    );
    let Ok(CopyAnswer::Expired { plan: new }) = f.apply(&plan, true) else {
        panic!("the list had changed");
    };
    assert_ne!(new.plan.stamp, plan.plan.stamp);
    assert_eq!(names(&f.card()), before);
    // A list is good once, and only for its device.
    assert!(matches!(
        f.apply(&plan, true).unwrap(),
        CopyAnswer::Expired { .. }
    ));
}

#[test]
fn a_card_not_proven_is_asked_in_each_job() {
    let f = Fx::new(4, false);
    for n in 0..2 {
        if n == 1 {
            let more = "snes/Another.sfc";
            put(&f.base.join("Library"), more, &noise(5_000), T);
            f.st.open_my_library(&mut |_| {}).unwrap();
            f.choose();
        }
        let plan = f.plan();
        let question = plan.question.clone().expect("it is asked");
        assert_eq!(question.nickname, "Mi consola");
        assert_eq!(question.face.games.len(), 3);
        let before = names(&f.card());
        assert_eq!(f.apply(&plan, false), Err(IpcError::DeviceNeedsAnswer));
        assert_eq!(
            f.st.device_copy().filter(|v| v.state != CopyState::Ended),
            None
        );
        assert_eq!(names(&f.card()), before);
        f.copy();
    }
    // So is each undo.
    let job = f.st.device_copy().unwrap().end.unwrap().job;
    let request = JobRequest {
        job,
        ..JobRequest::default()
    };
    let CopyAnswer::Ask { question, .. } = f.go(JobGoes::Back, &request).unwrap() else {
        panic!("it is asked");
    };
    assert_eq!((question.undo, question.sure), (Some(1), false));
}

/// With Coverly's file on the card, after the first copy it is not asked.
#[test]
fn a_card_that_proves_itself_is_asked_once() {
    let f = Fx::new(2, true);
    assert!(f.plan().question.is_some());
    let end = f.copy();
    // An undo deletes: it is asked, and not which card it is.
    let mut request = JobRequest {
        job: end.job,
        ..JobRequest::default()
    };
    let there = names(&f.card());
    let Ok(CopyAnswer::Ask { token, question }) = f.go(JobGoes::Back, &request) else {
        panic!("it is asked");
    };
    assert_eq!((question.undo, question.sure), (Some(2), true));
    assert_eq!(names(&f.card()), there);
    request.token = Some(token);
    assert_eq!(f.go(JobGoes::Back, &request), Ok(CopyAnswer::Started));
    assert_eq!(f.end().end.unwrap().done.len(), 2);
    let plan = f.plan();
    assert_eq!((plan.question.clone(), plan.plan.games.len()), (None, 2));
    assert_eq!(f.apply(&plan, false), Ok(CopyAnswer::Started));
    f.end();
}

/// The app that opens again knows only what the journal says.
#[test]
fn quitting_in_the_middle_leaves_a_job_to_continue() {
    let mut f = Fx::new(6, true);
    f.stop_at(3);
    let end = f.copy();
    assert_eq!(end.paused, Some(Paused::Stopped));
    assert!(!end.done.is_empty() && end.left > 0);
    *f.rec.hook.lock().unwrap() = None;

    f.st = app(&f.base, &f.resolver);
    f.st.open_my_library(&mut |_| {}).unwrap();
    let waits = f.device().job.expect("a job that waits");
    assert_eq!((waits.done, waits.of), (end.done.len(), 6));
    assert_eq!(
        f.st.plan_device_sync(&f.id, false),
        Err(IpcError::DeviceJobWaiting)
    );
    let refused = f.st.forget_device(&f.id, false).unwrap_err();
    assert_eq!(refused, IpcError::DeviceJobWaiting);
    let on = f.go_with_yes(JobGoes::On, &waits.job);
    assert_eq!((on.done.len(), on.left, on.paused), (6, 0, None));
    assert_eq!(f.device().job, None);
    let undone = f.go_with_yes(JobGoes::Back, &waits.job);
    assert_eq!(undone.done.len(), 6);
    assert!(!names(&f.card()).iter().any(|n| n.contains("Game 0")));
}

#[test]
fn a_reading_waits_for_the_copy() {
    let f = Fx::new(5, true);
    let (st, id) = (Arc::clone(&f.st), f.id.clone());
    let (events, asked) = (Arc::clone(&f.events), AtomicBool::new(false));
    let refused = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&refused);
    f.during(move |v| {
        if v.game == 2 && !asked.swap(true, Ordering::SeqCst) {
            devices::read_device(&st, &id, false, &events).unwrap();
            let mut seen = seen.lock().unwrap();
            seen.push(st.forget_device(&id, true).unwrap_err());
            let eject = st.eject_with(&id, &|_| None, &|_| panic!("it copies"));
            seen.push(eject.unwrap_err());
            seen.push(st.plan_device_sync(&id, false).unwrap_err());
        }
    });
    let from = f.rec.reads.lock().unwrap().len();
    assert_eq!(f.copy().done.len(), 5);
    wait_until(|| {
        f.rec.reads.lock().unwrap()[from..]
            .iter()
            .any(|e| e.finished)
    });
    assert_eq!(*refused.lock().unwrap(), vec![IpcError::JobRunning; 3]);
    let reads = f.rec.reads.lock().unwrap();
    let steps: Vec<Step> = reads[from..].iter().map(|e| e.step).collect();
    assert_eq!(steps[0], Step::Waiting);
}

#[test]
fn a_card_that_leaves_pauses_it() {
    let f = Fx::new(6, true);
    let (resolver, card) = (Arc::clone(&f.resolver), f.card());
    f.during(move |v| {
        if v.state == CopyState::Running && v.game == 4 && card.exists() {
            resolver.unmount(&card);
            fs::rename(&card, card.with_file_name("Away")).unwrap();
        }
    });
    let end = f.copy();
    assert_eq!(end.paused, Some(Paused::Card));
    assert!((3..=4).contains(&end.done.len()), "{end:?}");
    *f.rec.hook.lock().unwrap() = None;
    let request = JobRequest {
        job: end.job.clone(),
        ..JobRequest::default()
    };
    let away = f.go(JobGoes::On, &request);
    assert_eq!(away, Err(IpcError::DeviceNotConnected));
    fs::rename(f.base.join("Away"), f.card()).unwrap();
    f.resolver.mount(&f.card(), "uuid:Card");
    assert_eq!(f.go_with_yes(JobGoes::On, &end.job).done.len(), 6);
}

#[test]
fn a_job_of_another_card_is_only_closed_or_undone_where_it_matches() {
    let f = Fx::new(6, true);
    let end = f.copy();
    for i in 0..5 {
        let name = format!("roms/snes/Game {i:03}.sfc");
        fs::remove_file(f.card().join(name)).unwrap();
    }
    let mut request = JobRequest {
        job: end.job,
        ..JobRequest::default()
    };
    let not_here = CopyAnswer::NotDoneHere { there: 1, of: 6 };
    assert_eq!(f.go(JobGoes::Back, &request).unwrap(), not_here);
    request.only_what_matches = true;
    let CopyAnswer::Ask { token, .. } = f.go(JobGoes::Back, &request).unwrap() else {
        panic!("it is asked");
    };
    request.token = Some(token);
    assert_eq!(f.go(JobGoes::Back, &request), Ok(CopyAnswer::Started));
    let back = f.end().end.unwrap();
    assert_eq!((back.done.len(), back.gone.len()), (1, 5));
}

#[test]
fn a_job_is_closed_with_its_card_away() {
    let f = Fx::new(5, true);
    f.stop_at(2);
    let end = f.copy();
    f.resolver.unmount(&f.card());
    let view = f.st.close_device_job(&end.job).unwrap();
    assert_eq!(view.devices[0].job, None);
    assert_eq!(f.st.device_copy(), None);
}

/// One that seems cut goes only if the user says so for it.
#[test]
fn a_cut_game_is_copied_if_the_user_says_so() {
    let f = Fx::new(2, true);
    let db = LibraryDb::open_existing(f.st.library_dir())
        .unwrap()
        .unwrap();
    // As if its container had said that there is more of it.
    let sql =
        "INSERT OR REPLACE INTO file_evidence (root_id, rel_path, size, mtime_ns, evidence_json)
               SELECT root_id, rel_path, size, mtime_ns, '[{\"kind\":\"whole\",\"yes\":false}]'
               FROM files WHERE rel_path = 'snes/Game 001.sfc'";
    assert_eq!(db.conn().execute(sql, []).unwrap(), 1);
    let plan = f.plan().plan;
    let left: Vec<(&str, &str)> = (plan.left.iter())
        .map(|l| (&*l.title, l.why.key()))
        .collect();
    assert_eq!(left, [("Game 001", "incomplete")]);
    let request = DecideGames {
        games: vec![plan.left[0].game.clone()],
        filter: None,
        seen: None,
        decision: Decision::Anyway,
    };
    assert_eq!(f.st.decide_device_games(&f.id, request).unwrap().done, 1);
    assert_eq!(f.plan().plan.games.len(), 2);
}

#[test]
fn ejecting_lets_go_of_the_card_and_tells_a_refusal() {
    let f = Fx::new(1, false);
    assert!(f.plan().question.is_some());
    let mount = f.card();
    let mut out = Vec::new();
    for answer in [
        Ok(()),
        Err(EjectError::InUse {
            by: Some("Finder".into()),
        }),
        Err(EjectError::Unsupported),
    ] {
        out.push(f.st.eject_with(&f.id, &f.disks(&[]), &|at| {
            assert_eq!(at, mount);
            answer.clone()
        }));
    }
    let in_use = IpcError::DeviceInUse {
        by: Some("Finder".into()),
    };
    assert_eq!(out, [Ok(()), Err(in_use), Err(IpcError::DeviceNotEjected)]);
    f.resolver.unmount(&f.card());
    let away =
        f.st.eject_with(&f.id, &f.disks(&[]), &|_| panic!("not that one"));
    assert_eq!(away, Err(IpcError::DeviceNotConnected));
}

/// The system ejects the whole disk, not only the volume of the card.
#[test]
fn a_disk_with_something_else_of_ours_is_not_ejected() {
    let f = Fx::new(1, false);
    let stays = |why: &str| Err(IpcError::DeviceDiskStays { why: why.into() });
    let refused = |disks: &dyn Fn(&Path) -> Option<Disks>| {
        f.st.eject_with(&f.id, disks, &|_| panic!("it stays"))
    };
    assert_eq!(refused(&f.disks(&["Library"])), stays("library"));
    // Coverly's own data.
    assert_eq!(refused(&f.disks(&["data", "config"])), stays("system"));
    assert_eq!(refused(&|_| None), stays("unknown"));
    let library = f.base.join("Library");
    let lost = |p: &Path| (p != library).then(|| f.disks(&[])(p)).flatten();
    assert_eq!(refused(&lost), stays("unknown"));
}

/// The list of a copy that was cut is lost: it is undone, or closed.
#[test]
fn a_job_without_its_list_has_a_way_out() {
    for back in [true, false] {
        let f = Fx::new(5, true);
        let before = names(&f.card());
        f.stop_at(3);
        let end = f.copy();
        let list = format!("data/jobs/{}.plan.json", end.job);
        fs::write(f.base.join(list), b"").unwrap();
        let shown = f.st.list_devices().unwrap().devices[0].job.clone().unwrap();
        assert_eq!((shown.done, shown.of), (end.done.len(), 0));
        let request = JobRequest {
            job: end.job.clone(),
            ..JobRequest::default()
        };
        let on = f.go(JobGoes::On, &request);
        assert_eq!(on, Err(IpcError::DeviceListLost));
        if back {
            let undone = f.go_with_yes(JobGoes::Back, &end.job);
            assert_eq!(undone.done.len(), end.done.len());
            assert_eq!(names(&f.card()), before);
        } else {
            let there = names(&f.card());
            f.st.close_device_job(&end.job).unwrap();
            assert_eq!(names(&f.card()), there);
        }
        assert_eq!(f.st.list_devices().unwrap().devices[0].job, None);
        assert!(!f.plan().plan.games.is_empty());
    }
}

/// A library that is on a disk that leaves, and the job goes on when it is
/// back.
#[test]
fn a_library_disk_that_leaves_pauses_it() {
    let f = Fx::new(5, true);
    let (resolver, disk) = (Arc::clone(&f.resolver), f.base.join("Library"));
    f.during(move |v| {
        if v.state == CopyState::Running && v.game == 3 && disk.exists() {
            resolver.unmount(&disk);
            fs::rename(&disk, disk.with_file_name("Gone")).unwrap();
        }
    });
    let end = f.copy();
    assert!(
        matches!(end.paused, Some(Paused::Library { .. })),
        "{end:?}"
    );
    assert_eq!(end.library.as_deref(), Some("Library"));
    *f.rec.hook.lock().unwrap() = None;
    fs::rename(f.base.join("Gone"), f.base.join("Library")).unwrap();
    f.resolver.mount(&f.base.join("Library"), "uuid:Library");
    assert_eq!(f.go_with_yes(JobGoes::On, &end.job).done.len(), 5);
}

#[test]
fn a_job_of_a_device_is_undone_from_its_card() {
    let f = Fx::new(5, true);
    let before = names(&f.card());
    f.stop_at(3);
    let end = f.copy();
    let line = f.st.job_history().unwrap().remove(0);
    let device = line.device.unwrap();
    assert_eq!((&*device.nickname, device.of), ("Mi consola", 5));
    assert_eq!(device.games, end.done.len());
    assert_eq!(device.id.as_deref(), Some(&*f.id));
    assert!(!line.complete && !line.undone);
    f.during(|_| {});
    f.go_with_yes(JobGoes::Back, &line.job);
    assert_eq!(names(&f.card()), before);
    assert!(f.st.job_history().unwrap()[0].undone);
}

/// Coverly asks which card it is each time that it opens, with so few games.
#[test]
fn a_card_with_one_or_two_games_can_be_undone() {
    for known in [1, 2] {
        let mut f = Fx::with_stock(1, false, known);
        let before = names(&f.card());
        assert_eq!(f.copy().done.len(), 1);
        let job = f.st.job_history().unwrap().remove(0).job;

        f.st = app(&f.base, &f.resolver);
        f.st.open_my_library(&mut |_| {}).unwrap();
        let request = JobRequest {
            job: job.clone(),
            ..JobRequest::default()
        };
        if f.device().state == DeviceState::NeedsAnswer {
            let copied = names(&f.card());
            let refused = f.go(JobGoes::Back, &request);
            assert_eq!(refused, Err(IpcError::DeviceNeedsAnswer));
            assert_eq!(names(&f.card()), copied);
            devices::answer_device(&f.st, &f.id, Answer::ItIs, &f.events).unwrap();
        } else {
            assert_eq!(known, 2, "three files are enough");
        }
        // It is still asked before it deletes.
        assert!(matches!(
            f.go(JobGoes::Back, &request).unwrap(),
            CopyAnswer::Ask { .. }
        ));
        assert_eq!(f.go_with_yes(JobGoes::Back, &job).done.len(), 1);
        assert_eq!(names(&f.card()), before);
    }
}

/// The mock answers the same (`mockDeviceCopy.test.ts`): change both.
#[test]
fn an_undo_that_stops_is_told_as_an_undo() {
    let f = Fx::new(6, true);
    let before = names(&f.card());
    f.stop_at(5);
    let copied = f.copy();
    let left = copied.done.len();
    assert!(left > 2 && left < 6, "{copied:?}");
    let card = f.device().job.unwrap();
    assert_eq!((card.undoing, card.done, card.of), (false, left, 6));

    f.stop_at(2);
    let end = f.go_with_yes(JobGoes::Back, &copied.job);
    assert_eq!(end.paused, Some(Paused::Stopped));
    let gone = end.done.len();
    assert!(gone > 0 && gone < left, "{end:?}");
    // Of the games that were copied, and not of the ones that were to be.
    assert_eq!(end.of, left);
    let card = f.device().job.unwrap();
    assert_eq!((card.undoing, card.done, card.of), (true, gone, left));
    let request = JobRequest {
        job: copied.job.clone(),
        ..JobRequest::default()
    };
    let on = f.go(JobGoes::On, &request);
    assert_eq!(on, Err(IpcError::DeviceWasUndoing));
    let line = f.st.job_history().unwrap().remove(0);
    let device = line.device.unwrap();
    assert!(!line.complete && !line.undone && device.undoing);
    assert_eq!((device.games, device.of), (gone, left));

    f.during(|_| {});
    let end = f.go_with_yes(JobGoes::Back, &copied.job);
    assert_eq!((end.paused, end.done.len()), (None, left - gone));
    assert_eq!(end.of, left - gone);
    assert_eq!(names(&f.card()), before);
    assert_eq!(f.device().job, None);
}

/// One that ended with games that stay is over: it does not wait.
#[test]
fn an_undo_that_keeps_games_does_not_wait() {
    let f = Fx::new(5, true);
    let job = f.copy().job;
    fs::write(f.card().join("roms/snes/Game 000.sfc"), b"mine now").unwrap();
    let end = f.go_with_yes(JobGoes::Back, &job);
    assert_eq!((end.done.len(), end.changed.len()), (4, 1));
    assert_eq!((end.paused, f.device().job), (None, None));
    let line = f.st.job_history().unwrap().remove(0);
    assert!(line.complete && !line.undone && !line.device.unwrap().undoing);
}

/// With nothing of it on the card, there is no job to close any more.
#[test]
fn an_undo_that_finds_nothing_is_over() {
    let f = Fx::new(4, true);
    let job = f.copy().job;
    for i in 0..4 {
        let name = format!("roms/snes/Game {i:03}.sfc");
        fs::remove_file(f.card().join(name)).unwrap();
    }
    let mut request = JobRequest {
        job: job.clone(),
        only_what_matches: true,
        ..JobRequest::default()
    };
    let CopyAnswer::Ask { token, .. } = f.go(JobGoes::Back, &request).unwrap() else {
        panic!("it is asked");
    };
    request.token = Some(token);
    assert_eq!(f.go(JobGoes::Back, &request), Ok(CopyAnswer::Started));
    let end = f.end().end.unwrap();
    assert_eq!((end.done.len(), end.gone.len(), end.paused), (0, 4, None));
    assert_eq!(f.device().job, None);
    let none = Some(IpcError::NothingToUndo);
    assert_eq!(f.st.close_device_job(&job).err(), none);
    assert_eq!(f.go(JobGoes::Back, &request).err(), none);
}

/// What the card did not keep is told of the games that it still has.
#[test]
fn after_an_undo_the_bad_card_names_what_it_still_has() {
    let f = Fx::new(4, true);
    let card = f.card();
    f.during(move |v| {
        let file = card.join("roms/snes/Game 000.sfc");
        if v.state == CopyState::Finishing && v.kind == CopyKind::Copy {
            let size = fs::metadata(&file).unwrap().len() as usize;
            fs::write(&file, vec![7; size]).unwrap();
        }
    });
    let end = f.copy();
    assert!(end.not_kept);
    assert_eq!(end.not_kept_games, end.done);
    assert_eq!(f.device().not_kept.len(), 4);
    let history = || f.st.job_history().unwrap().remove(0).device.unwrap();
    assert!(history().not_kept);

    let end = f.go_with_yes(JobGoes::Back, &end.job);
    assert_eq!((end.done.len(), end.changed.len()), (3, 1));
    assert_eq!(f.device().not_kept, end.changed);
    assert!(end.not_kept);
    assert_eq!(end.not_kept_games, end.changed);

    // With the last one gone there is nothing to be told.
    fs::remove_file(f.card().join("roms/snes/Game 000.sfc")).unwrap();
    let mut request = JobRequest {
        job: end.job,
        only_what_matches: true,
        ..JobRequest::default()
    };
    if let CopyAnswer::Ask { token, .. } = f.go(JobGoes::Back, &request).unwrap() {
        request.token = Some(token);
        f.go(JobGoes::Back, &request).unwrap();
    }
    let end = f.end().end.unwrap();
    assert!(!end.not_kept);
    assert_eq!(f.device().not_kept, Vec::<String>::new());
}

/// It is on the card, and not in the library's list of devices.
#[test]
fn one_of_a_forgotten_device_can_be_undone() {
    let mut f = Fx::new(5, true);
    let before = names(&f.card());
    let job = f.copy().job;
    f.st.forget_device(&f.id, false).unwrap();
    let device = f.st.job_history().unwrap().remove(0).device.unwrap();
    assert_eq!((&*device.nickname, device.id), ("Mi consola", None));
    let request = JobRequest {
        job: job.clone(),
        ..JobRequest::default()
    };
    let refused = f.go(JobGoes::Back, &request).unwrap_err();
    assert_eq!(refused, IpcError::DeviceNotConnected);
    f.id = f.add(false);
    let device = f.st.job_history().unwrap().remove(0).device.unwrap();
    assert_eq!(device.id.as_deref(), Some(&*f.id));
    f.go_with_yes(JobGoes::Back, &job);
    assert_eq!(names(&f.card()), before);
}

#[test]
fn the_last_undo_of_the_library_skips_it() {
    let f = Fx::new(3, true);
    f.copy();
    let after = names(&f.card());
    let open = f.st.open_my_library(&mut |_| {}).unwrap();
    let refused = f.st.undo_last_job(open.generation).unwrap_err();
    assert_eq!(refused, IpcError::NothingToUndo);
    assert_eq!(names(&f.card()), after);
}

/// The covers of the games that go; the one that lacks, only if it is asked
/// for.
#[test]
fn the_covers_are_told_apart_from_the_games() {
    let f = Fx::with_covers();
    let before = names(&f.card());
    let plan = f.plan();
    let art = &plan.plan.art;
    assert_eq!((plan.plan.games.len(), art.covers, art.offered), (2, 2, 1));
    let end = f.copy();
    assert_eq!((end.done.len(), end.of, end.pictures), (2, 2, 2));
    assert!(!end.only_pictures && end.pictures_failed.is_empty());
    let history = f.st.job_history().unwrap().remove(0);
    let device = history.device.unwrap();
    assert_eq!((history.entries, device.games, device.of), (2, 2, 2));
    let undone = f.go_with_yes(JobGoes::Back, &end.job);
    assert_eq!((undone.done.len(), undone.pictures), (2, 2));
    assert_eq!(names(&f.card()), before);
}

#[test]
fn a_copy_of_covers_alone_is_counted_by_them() {
    let f = Fx::with_covers();
    f.copy();
    assert!(f.plan().plan.is_empty());
    let plan = f.st.plan_device_sync(&f.id, true).unwrap();
    assert_eq!((plan.plan.games.len(), plan.plan.art.covers), (0, 1));
    assert_eq!(f.apply(&plan, true).unwrap(), CopyAnswer::Started);
    let end = f.end().end.unwrap();
    assert_eq!((end.done.len(), end.of, end.pictures), (0, 1, 1));
    assert!(end.only_pictures);
    let cover = f.card().join("Roms/GBA/Imgs/Game 0.png");
    assert!(cover.is_file());
    let device = f.st.job_history().unwrap().remove(0).device.unwrap();
    assert!(device.pictures && device.games == 1);
    let request = JobRequest {
        job: end.job.clone(),
        ..JobRequest::default()
    };
    let CopyAnswer::Ask { question, .. } = f.go(JobGoes::Back, &request).unwrap() else {
        panic!("an undo is asked");
    };
    assert!(question.pictures == 1 && question.undo == Some(0));
    f.go_with_yes(JobGoes::Back, &end.job);
    assert!(!cover.exists() && f.card().join("Roms/GBA/Game 0.gba").is_file());
}

#[test]
fn a_copy_that_stops_at_its_covers_says_how_many_are_left() {
    let f = Fx::with_covers();
    let last = f.card().join("Roms/GBA/Game 2.gba");
    let st = Arc::clone(&f.st);
    f.during(move |v| {
        if v.state == CopyState::Running && last.is_file() {
            st.stop_device_sync();
        }
    });
    let end = f.copy();
    assert_eq!((end.done.len(), end.left, end.pictures_left), (2, 0, 1));
    *f.rec.hook.lock().unwrap() = None;
    let waits = f.device().job.expect("a job that waits");
    assert_eq!((waits.done, waits.of, waits.pictures_left), (2, 2, 1));
    let on = f.go_with_yes(JobGoes::On, &waits.job);
    assert_eq!((on.pictures_left, on.paused), (0, None));
    assert_eq!(f.device().job, None);
}

/// The cover makes a folder at the root of a card that was empty: it is not
/// asked about again, and what was copied is looked at.
#[test]
fn the_first_cover_of_an_empty_card_does_not_make_it_another() {
    let mut f = Fx::empty();
    let library = f.base.join("Library");
    put(&library, "gba/Game 0.gba", &noise(5_000), T);
    put(&library, "gba/.media/Game 0.png", &PNG, T);
    fs::create_dir_all(f.card().join("ROMS")).unwrap();
    f.begin("muos", false);
    let plan = f.plan();
    assert_eq!(f.apply(&plan, true).unwrap(), CopyAnswer::Started);
    let end = f.end().end.unwrap();
    assert_eq!((end.done.len(), end.pictures), (1, 1));
    assert!(f.card().join("MUOS").is_dir());
    assert_eq!(f.device().state, devices::DeviceState::Connected);
}

/// The user's answer is all that says that it is this card, and nothing on it
/// agrees: the undo would find nothing, and the copy would be over.
#[test]
fn an_undo_on_a_card_with_nothing_of_the_copy_keeps_it() {
    let mut f = Fx::with_stock(1, false, 1);
    f.copy();
    let job = f.st.job_history().unwrap().remove(0).job;
    let copied = f.card().join("roms/snes/Game 000.sfc");
    let aside = f.base.join("aside.sfc");
    fs::rename(&copied, &aside).unwrap();

    f.st = app(&f.base, &f.resolver);
    f.st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(f.device().state, DeviceState::NeedsAnswer);
    devices::answer_device(&f.st, &f.id, Answer::ItIs, &f.events).unwrap();
    for only_what_matches in [false, true] {
        let request = JobRequest {
            job: job.clone(),
            only_what_matches,
            ..JobRequest::default()
        };
        let not_here = CopyAnswer::NotDoneHere { there: 0, of: 1 };
        assert_eq!(f.go(JobGoes::Back, &request).unwrap(), not_here);
    }
    // On its own card it is undone.
    fs::rename(&aside, &copied).unwrap();
    if f.device().state == DeviceState::NeedsAnswer {
        devices::answer_device(&f.st, &f.id, Answer::ItIs, &f.events).unwrap();
    }
    assert_eq!(f.go_with_yes(JobGoes::Back, &job).done.len(), 1);
    assert!(!copied.exists());
}
