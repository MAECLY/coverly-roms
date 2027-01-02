//! Devices from the app backend (devices spec): reads in the background,
//! cards that come and go, and what the user answers. Cards are folders on
//! fake volumes; no real one is looked at.

mod common;
#[path = "../../crates/coverly-core/tests/devices_fx/mod.rs"]
mod devices_fx;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use coverly_core::devices::card_file::CardState;
use coverly_core::devices::choice::{ChoicePart, Goes, Take};
use coverly_core::devices::compare::Proof;
use coverly_core::devices::draft::Draft;
use coverly_core::devices::view::{RowsQuery, Status, Todo, Will};
use coverly_core::devices::CardWant;
use coverly_core::library::export::ExportParts;
use coverly_core::library::LibraryDb;
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::volumes::watch::testing::{FakeWake, FakeWatcher};
use coverly_roms_lib::device_choice::ChoiceOf;
use coverly_roms_lib::device_follow::{follow_collections, look_again};
use coverly_roms_lib::devices::{
    self, AddDevice, Answer, CardFileAction, DeviceCard, DeviceChange, DeviceEvents,
    DeviceReadEvent, DeviceState, DevicesView, PickFilter, PickGames, Step,
};
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::locations::LocationMonitor;
use coverly_roms_lib::organize::view::{OrganizeJobView, OrganizeProgressEvent};
use coverly_roms_lib::organize::OrganizeEvents;
use coverly_roms_lib::state::AppState;
use devices_fx::{noise, put, tree, zip_of, T};
use tempfile::TempDir;

type Hook = Box<dyn Fn(&DeviceReadEvent) + Send>;

/// Keeps every event, and may act in the middle of a read.
#[derive(Default)]
struct Recorder {
    views: Mutex<Vec<DevicesView>>,
    reads: Mutex<Vec<DeviceReadEvent>>,
    hook: Mutex<Option<Hook>>,
}

impl DeviceEvents for Recorder {
    fn devices(&self, view: DevicesView) {
        self.views.lock().unwrap().push(view);
    }

    fn copy(&self, _: coverly_roms_lib::device_copy::DeviceCopyView) {}

    fn read(&self, event: DeviceReadEvent) {
        self.reads.lock().unwrap().push(event.clone());
        if let Some(hook) = &*self.hook.lock().unwrap() {
            hook(&event);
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
}

impl Fx {
    fn empty() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:HOME")]));
        let st = Fx::state(&base, &resolver);
        let rec = Arc::new(Recorder::default());
        let events: Arc<dyn DeviceEvents> = rec.clone();
        Fx {
            _tmp: tmp,
            base,
            resolver,
            st,
            rec,
            events,
        }
    }

    fn state(base: &Path, resolver: &Arc<FakeResolver>) -> Arc<AppState> {
        let config = FillConfig::new(base.join("cache"), base.join("data"));
        let st = AppState::new(base.join("config"), config);
        Arc::new(st.with_volume_resolver(resolver.clone()))
    }

    /// The program is closed and opened.
    fn restarted(mut self) -> Fx {
        self.st = Fx::state(&self.base, &self.resolver);
        self
    }

    /// A library with `A` and `B` of `GBA`, and a second empty location.
    fn new() -> Fx {
        let f = Fx::empty();
        f.put("Library", "GBA/A.gba", 500);
        f.put("Library", "GBA/B.gba", 600);
        fs::create_dir_all(f.path("Second")).unwrap();
        for disk in ["Library", "Second"] {
            let id = format!("uuid:{disk}");
            f.resolver.mount(&f.path(disk), &id);
            f.resolver.set_space(&id, 1_000_000_000, 900_000_000);
        }
        let library = f.path("Library").display().to_string();
        f.st.create_library("Mi biblioteca", "coverly-library", &[library])
            .unwrap();
        f.st.add_library_location(&f.path("Second").display().to_string())
            .unwrap();
        f.st.open_my_library(&mut |_| {}).unwrap();
        f
    }

    fn path(&self, disk: &str) -> PathBuf {
        self.base.join(disk)
    }

    fn put(&self, disk: &str, rel: &str, size: usize) {
        put(&self.path(disk), rel, &noise(size), T);
    }

    /// The card `name`, connected, with `n` games of its own.
    fn card(&self, name: &str, id: &str, n: usize) {
        for i in 0..n {
            self.put(name, &format!("roms/gba/Game {i:02}.gba"), 700 + i);
        }
        put(&self.path(name), "system/batocera.conf", b"", T);
        self.resolver.mount(&self.path(name), id);
    }

    fn request(&self, name: &str) -> AddDevice {
        let path = self.path(name).display().to_string();
        let seen = self
            .st
            .probe_device(&path, Some("batocera".into()), vec![], vec![])
            .unwrap();
        AddDevice {
            path,
            nickname: name.into(),
            icon: "handheld".into(),
            profile_id: "batocera".into(),
            places: seen.places,
            systems: vec![],
            is_copy: false,
            other_folder: false,
            other_card: false,
            card_file: false,
        }
    }

    /// Adds the card and waits for its read.
    fn add(&self, name: &str) -> String {
        self.add_with(name, |_| {})
    }

    fn add_with(&self, name: &str, change: impl Fn(&mut AddDevice)) -> String {
        let before = self.ended();
        let mut request = self.request(name);
        change(&mut request);
        let view = devices::add_device(&self.st, &request, &self.events).unwrap();
        self.wait_ended(before + 1);
        let card = view.devices.into_iter().find(|d| d.nickname == name);
        card.unwrap().id
    }

    fn read(&self, id: &str) -> Option<IpcError> {
        let before = self.ended();
        devices::read_device(&self.st, id, false, &self.events).unwrap();
        self.wait_ended(before + 1);
        self.last().error
    }

    fn act(&self, id: &str, action: CardFileAction) -> Result<DevicesView, IpcError> {
        devices::device_card_file(&self.st, id, action, &self.events)
    }

    /// The action, and the read that it starts.
    fn write(&self, id: &str, action: CardFileAction) {
        let before = self.ended();
        self.act(id, action).unwrap();
        self.wait_ended(before + 1);
        assert_eq!(self.last().error, None);
    }

    /// Adds the card with the tick of its file on.
    fn add_with_file(&self, name: &str) -> String {
        self.add_with(name, |r| r.card_file = true)
    }

    fn answer(&self, id: &str, answer: Answer) -> DevicesView {
        devices::answer_device(&self.st, id, answer, &self.events).unwrap()
    }

    fn device(&self, id: &str) -> DeviceCard {
        let view = self.st.list_devices().unwrap();
        view.devices.into_iter().find(|d| d.id == id).unwrap()
    }

    fn rows(&self, id: &str) -> devices_rows::Rows {
        let query = RowsQuery {
            limit: 100,
            ..RowsQuery::default()
        };
        self.st.device_comparison(id, query).unwrap()
    }

    /// Chooses every row of what is on screen, `stamp`.
    fn pick_shown(&self, id: &str, stamp: &str) -> Result<usize, IpcError> {
        let filter = PickFilter {
            query: RowsQuery {
                status: Some(Status::OnlyLibrary),
                ..RowsQuery::default()
            },
            stamp: stamp.into(),
            except: vec![],
        };
        let request = PickGames {
            filter: Some(filter),
            take: true,
            ..PickGames::default()
        };
        self.st.pick_device_games(id, request).map(|p| p.games)
    }

    fn only_library(&self, id: &str) -> devices_rows::Rows {
        let query = RowsQuery {
            status: Some(Status::OnlyLibrary),
            limit: 100,
            ..RowsQuery::default()
        };
        self.st.device_comparison(id, query).unwrap()
    }

    fn ended(&self) -> usize {
        let reads = self.rec.reads.lock().unwrap();
        reads.iter().filter(|e| e.finished).count()
    }

    fn last(&self) -> DeviceReadEvent {
        let reads = self.rec.reads.lock().unwrap();
        reads.iter().rfind(|e| e.finished).unwrap().clone()
    }

    fn wait_ended(&self, n: usize) {
        wait_until(|| self.ended() >= n);
    }

    /// Wakes the monitor and waits until it has seen the card leave. That
    /// it was told offline is not enough: a look from before may tell it,
    /// after it had looked at what was mounted.
    fn wait_seen_leaving(&self, wake: &FakeWake, id: &str) {
        wake.wake();
        wait_until(|| wake.is_done());
        wait_until(|| {
            let views = self.rec.views.lock().unwrap();
            let last = views
                .last()
                .and_then(|v| v.devices.iter().find(|d| d.id == id));
            last.is_some_and(|d| d.state == DeviceState::Offline)
        });
    }

    fn during(&self, hook: impl Fn(&DeviceReadEvent) + Send + 'static) {
        *self.rec.hook.lock().unwrap() = Some(Box::new(hook));
    }

    fn unplug(&self, name: &str) {
        self.resolver.unmount(&self.path(name));
        fs::rename(self.path(name), self.path(&format!("{name}-away"))).unwrap();
    }

    fn plug(&self, name: &str, id: &str) {
        fs::rename(self.path(&format!("{name}-away")), self.path(name)).unwrap();
        self.resolver.mount(&self.path(name), id);
    }

    fn monitor(&self) -> (LocationMonitor, FakeWake) {
        let watcher = FakeWatcher::new();
        let wake = watcher.handle();
        let monitor = LocationMonitor::start_with_devices(
            Arc::clone(&self.st),
            Box::new(watcher),
            Arc::new(|_| {}),
            Arc::clone(&self.events),
        );
        (monitor, wake)
    }
}

mod devices_rows {
    pub type Rows = coverly_core::devices::view::DeviceRows;
    pub type Side = coverly_core::devices::view::RowSide;
}

fn wait_until(what: impl Fn() -> bool) {
    let t = Instant::now();
    while !what() {
        assert!(t.elapsed() < Duration::from_secs(20), "timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn add_read_and_compare() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    f.put("Uno", "roms/gba/A.gba", 500);
    let id = f.add("Uno");
    let mut steps: Vec<Step> = Vec::new();
    for e in f.rec.reads.lock().unwrap().iter() {
        assert_eq!(e.id, id);
        if steps.last() != Some(&e.step) {
            steps.push(e.step);
        }
    }
    assert_eq!(steps, [Step::Listing, Step::Games, Step::Contents]);
    assert_eq!(f.last().error, None);
    let rows = f.rows(&id);
    assert_eq!(rows.counts[&Status::Same], 1);
    assert_eq!(rows.counts[&Status::OnlyLibrary], 1);
    assert_eq!(rows.counts[&Status::OnlyDevice], 4);
    let card = f.device(&id);
    assert_eq!((card.state, card.games), (DeviceState::Connected, 5));
    assert!(card.last_read_at.is_some() && card.connected_since.is_some());
    // The webview was told that it was being read, and that it ended.
    let views = f.rec.views.lock().unwrap();
    let states: Vec<DeviceState> = views.iter().map(|v| v.devices[0].state).collect();
    assert_eq!(states, [DeviceState::Reading, DeviceState::Connected]);
}

#[test]
fn a_card_that_returns_is_read_by_itself() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    let id = f.add("Uno");
    let (monitor, wake) = f.monitor();
    f.unplug("Uno");
    f.wait_seen_leaving(&wake, &id);
    assert_eq!(f.device(&id).state, DeviceState::Offline);
    f.put("Uno-away", "roms/gba/New.gba", 900);
    let before = tree(&f.path("Uno-away"));
    let reads = f.ended();
    f.plug("Uno", "uuid:UNO");
    wake.wake();
    f.wait_ended(reads + 1);
    assert_eq!(f.last().error, None);
    assert_eq!(f.device(&id).games, 5);
    assert_eq!(tree(&f.path("Uno")), before);
    monitor.stop();
}

#[test]
fn nothing_writes_on_the_card() {
    let f = Fx::new();
    f.card("Uno", "path:UNO", 4);
    f.put("Uno", "roms/gba/A.gba", 500);
    let before = (tree(&f.path("Uno")), tree(&f.path("Library")));
    let id = f.add("Uno");
    f.read(&id);
    f.st.stop_device_read(&id);
    f.answer(&id, Answer::Confirm);
    let row = |status| {
        let rows = f.rows(&id).rows;
        rows.into_iter().find(|r| r.status == status).unwrap()
    };
    let game = row(Status::Same).device.unwrap().id;
    let ended = f.ended();
    devices::check_device_game(&f.st, &id, &game, &f.events).unwrap();
    f.wait_ended(ended + 1);
    assert_eq!(f.last().error, None);
    assert_eq!(row(Status::Same).proof, Some(Proof::Full));
    f.st.pair_device_game(&game, None).unwrap();
    assert_eq!(f.rows(&id).counts.get(&Status::Same), None);
    f.st.forget_device(&id, false).unwrap();
    assert_eq!((tree(&f.path("Uno")), tree(&f.path("Library"))), before);
}

/// Two cards without an id of their own, with the same games, and only
/// the first connected.
fn a_twin(f: &Fx) -> String {
    f.card("Uno", "path:UNO", 5);
    let id = f.add("Uno");
    f.card("Dos", "path:DOS", 5);
    let request = f.request("Dos");
    let refused = devices::add_device(&f.st, &request, &f.events);
    assert_eq!(refused.unwrap_err(), IpcError::DeviceNeedsAnswer);
    f.add_with("Dos", |r| r.other_card = true);
    f.unplug("Dos");
    f.unplug("Uno");
    id
}

#[test]
fn an_answer_is_forgotten_with_the_card() {
    let f = Fx::new();
    let (monitor, wake) = f.monitor();
    let id = a_twin(&f);
    f.wait_seen_leaving(&wake, &id);
    for _ in 0..2 {
        f.plug("Uno", "path:UNO");
        wake.wake();
        let card = f.device(&id);
        assert_eq!(card.state, DeviceState::NeedsAnswer);
        assert_eq!(card.question.unwrap().options.len(), 2);
        let ended = f.ended();
        f.answer(&id, Answer::ItIs);
        f.wait_ended(ended + 1);
        assert_eq!(f.last().error, None);
        assert_eq!(f.device(&id).state, DeviceState::Connected);
        f.unplug("Uno");
        f.wait_seen_leaving(&wake, &id);
    }
    monitor.stop();
}

#[test]
fn a_no_is_kept_while_the_card_is_there() {
    let f = Fx::new();
    let id = a_twin(&f);
    f.plug("Uno", "path:UNO");
    f.answer(&id, Answer::ItIsAnother);
    assert_eq!(f.device(&id).state, DeviceState::Offline);
    assert_eq!(f.read(&id), Some(IpcError::DeviceNotConnected));
}

#[test]
fn many_missing_wait_for_a_yes() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 60);
    let id = f.add("Uno");
    for i in 0..12 {
        fs::remove_file(f.path("Uno").join(format!("roms/gba/Game {i:02}.gba"))).unwrap();
    }
    let many = IpcError::DeviceManyMissing {
        missing: 12,
        before: 60,
    };
    assert_eq!(f.read(&id), Some(many.clone()));
    assert_eq!(
        (f.device(&id).games, f.device(&id).problem),
        (60, Some(many))
    );
    let ended = f.ended();
    f.answer(&id, Answer::AcceptMissing);
    f.wait_ended(ended + 1);
    assert_eq!((f.device(&id).games, f.device(&id).problem), (48, None));
}

#[test]
fn stopping_keeps_the_last_read() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    let id = f.add("Uno");
    let before = f.rows(&id);
    f.put("Uno", "roms/gba/New.gba", 900);
    let (st, device) = (Arc::clone(&f.st), id.clone());
    f.during(move |e| {
        if e.step == Step::Games {
            st.stop_device_read(&device);
        }
    });
    assert_eq!(f.read(&id), None);
    assert_eq!(f.rows(&id), before);
    assert_eq!(f.device(&id).problem, None);
}

/// Holds an organise job until it is let go.
#[derive(Default)]
struct Held {
    go: AtomicBool,
    ended: AtomicBool,
}

impl OrganizeEvents for Held {
    fn progress(&self, _: OrganizeProgressEvent) {
        wait_until(|| self.go.load(Ordering::SeqCst));
    }

    fn changed(&self, _: OrganizeJobView) {
        self.ended.store(true, Ordering::SeqCst);
    }
}

#[test]
fn one_read_per_device_and_none_during_a_job() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    let id = f.add("Uno");
    let storage = f.st.library_storage().unwrap().storage;
    let game = storage.games.iter().find(|g| g.title.starts_with('A'));
    let second = storage.locations.iter().find(|l| !l.root.main).unwrap();
    let plan =
        f.st.plan_move(&[game.unwrap().id.clone()], &second.root.id)
            .unwrap();
    let held = Arc::new(Held::default());
    f.st.apply_move(plan.plan_id, None, held.clone()).unwrap();
    let from = f.rec.reads.lock().unwrap().len();
    let ended = f.ended();
    for _ in 0..3 {
        devices::read_device(&f.st, &id, false, &f.events).unwrap();
    }
    wait_until(|| f.rec.reads.lock().unwrap().len() > from + 1);
    let steps = |f: &Fx| -> Vec<Step> {
        let reads = f.rec.reads.lock().unwrap();
        reads[from..].iter().map(|e| e.step).collect()
    };
    assert!(steps(&f).iter().all(|s| *s == Step::Waiting));
    held.go.store(true, Ordering::SeqCst);
    f.wait_ended(ended + 1);
    assert!(held.ended.load(Ordering::SeqCst), "the job ended first");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(f.ended(), ended + 1, "three requests, one read");
}

#[test]
fn forgetting_stops_its_read() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    let id = f.add("Uno");
    let (st, device) = (Arc::clone(&f.st), id.clone());
    let done = AtomicBool::new(false);
    f.during(move |e| {
        if e.step == Step::Games && !done.swap(true, Ordering::SeqCst) {
            st.forget_device(&device, false).unwrap();
        }
    });
    assert_eq!(f.read(&id), None);
    assert_eq!(f.st.list_devices().unwrap().devices, []);
    let gone = f.st.device_comparison(&id, RowsQuery::default());
    assert!(gone.is_err());
    // The card can be added again.
    assert_eq!(f.st.list_devices().unwrap().volumes.len(), 1);
}

#[cfg(unix)]
#[test]
fn a_link_that_was_not_followed_is_told() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    let elsewhere = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), f.path("Uno").join("roms/snes")).unwrap();
    let id = f.add("Uno");
    let card = f.device(&id);
    assert_eq!(card.state, DeviceState::Connected);
    assert_eq!(card.skipped_links, ["roms/snes"]);
}

#[test]
fn a_corrected_folder_is_read_again() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    for i in 0..3 {
        f.put("Uno", &format!("roms/Mis juegos/{i}.gb"), 800 + i);
    }
    let id = f.add("Uno");
    assert_eq!(f.device(&id).unknown_folders, ["Mis juegos"]);
    let ended = f.ended();
    let mut change = DeviceChange::default();
    change
        .systems
        .push(coverly_core::devices::store::SystemPatch {
            system_id: "gb".into(),
            folder: Some("Mis juegos".into()),
            ..Default::default()
        });
    devices::update_device(&f.st, &id, change, &f.events).unwrap();
    f.wait_ended(ended + 1);
    let card = f.device(&id);
    assert_eq!((card.games, card.unknown_folders.len()), (7, 0));
    // A name reads nothing.
    let change = DeviceChange {
        nickname: Some("Mi consola".into()),
        ..Default::default()
    };
    let view = devices::update_device(&f.st, &id, change, &f.events).unwrap();
    assert_eq!(view.devices[0].nickname, "Mi consola");
    assert_eq!(view.devices[0].state, DeviceState::Connected);
}

#[test]
fn without_a_library_there_are_only_volumes() {
    let f = Fx::empty();
    f.card("Uno", "uuid:UNO", 4);
    let view = f.st.list_devices().unwrap();
    assert_eq!(view.devices, []);
    assert_eq!(view.volumes.len(), 1);
    assert_eq!(view.volumes[0].profile_id.as_deref(), Some("batocera"));
    let (monitor, wake) = f.monitor();
    wake.wake();
    wait_until(|| f.rec.views.lock().unwrap().len() >= 2);
    monitor.stop();
    assert!(!f.st.library_dir().exists(), "no database was made");
}

#[test]
fn boot_partitions_and_library_disks_are_told() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    put(&f.path("Boot"), "knulli-boot.conf", b"x", T);
    f.resolver.mount(&f.path("Boot"), "uuid:BOOT");
    let volumes = f.st.list_devices().unwrap().volumes;
    let told: Vec<(bool, bool, bool)> = (volumes.iter())
        .map(|v| (v.path.ends_with("Uno"), v.games_first, v.boot))
        .collect();
    assert_eq!(told, [(true, true, false), (false, false, true)]);
    let library = f.path("Library").display().to_string();
    let seen = f.st.probe_device(&library, None, vec![], vec![]).unwrap();
    assert_eq!(seen.refused.as_deref(), Some("library"));
    f.add("Uno");
    assert_eq!(f.st.list_devices().unwrap().volumes.len(), 1);
    let card = f.path("Uno").display().to_string();
    let seen = f.st.probe_device(&card, None, vec![], vec![]).unwrap();
    assert_eq!(seen.refused.as_deref(), Some("added"));
}

#[test]
fn a_folder_is_looked_at_before_it_is_added() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    f.put("Uno", "roms/Mis juegos/x.gb", 800);
    let path = f.path("Uno").display().to_string();
    let seen = f.st.probe_device(&path, None, vec![], vec![]).unwrap();
    assert_eq!(seen.profile_ids, ["batocera"]);
    assert_eq!((seen.games, seen.systems), (4, 1));
    assert_eq!(seen.unknown_folders, ["Mis juegos"]);
    assert_eq!(
        (seen.refused, seen.same_as, seen.same_profile),
        (None, None, 0)
    );
    assert_eq!(
        f.st.list_devices().unwrap().devices,
        [],
        "nothing is stored"
    );
}

#[cfg(unix)]
#[test]
fn paths_and_names_are_not_logged() {
    use coverly_core::settings::LogLevel;
    use std::os::unix::fs::PermissionsExt;
    let f = Fx::new();
    let dir = f.base.join("logs");
    coverly_roms_lib::logging::init(&dir, LogLevel::Debug);
    f.card("Zanahoria", "uuid:UNO", 4);
    f.resolver.set_space("uuid:UNO", 1_000_000_000, 500_000_000);
    f.put("Zanahoria", "roms/gb/Berenjena.gb", 900);
    let id = f.add("Zanahoria");
    let closed = f.path("Zanahoria").join("roms/gb");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    let failed = f.read(&id);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(failed, Some(IpcError::DeviceIncomplete { .. })));
    f.write(&id, CardFileAction::Create);
    f.resolver.set_space("uuid:UNO", 1_000_000_000, 1);
    f.put("Zanahoria", "roms/gba/Nabo.gba", 901);
    assert_eq!(f.read(&id), None);
    f.act(&id, CardFileAction::Delete).unwrap();
    let log = fs::read_to_string(dir.join("coverly.log")).unwrap();
    assert!(
        log.contains(&id) && log.contains("device-incomplete"),
        "{log}"
    );
    let base = f.base.display().to_string();
    for word in [
        "Zanahoria",
        "Berenjena",
        "Nabo",
        "roms/gb",
        ".coverly",
        &base,
    ] {
        assert!(!log.contains(word), "{word}: {log}");
    }
}

#[test]
fn a_changed_library_is_compared_again() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    f.put("Uno", "roms/gba/A.gba", 500);
    let id = f.add("Uno");
    let of = |title: &str| {
        let rows = f.rows(&id).rows;
        let has = |s: &Option<devices_rows::Side>| s.as_ref().is_some_and(|s| s.title == title);
        let found = rows
            .into_iter()
            .filter(|r| has(&r.library) || has(&r.device));
        found.collect::<Vec<_>>()
    };
    let game = of("A")[0].device.clone().unwrap().id;
    let ended = f.ended();
    devices::check_device_game(&f.st, &id, &game, &f.events).unwrap();
    f.wait_ended(ended + 1);
    assert_eq!(of("A")[0].proof, Some(Proof::Full));
    // A game is replaced in the library, and one that the card has, added.
    put(&f.path("Library"), "GBA/A.gba", &noise(950), T + 500_000);
    f.put("Library", "GBA/Game 00.gba", 700);
    f.st.open_my_library(&mut |_| {}).unwrap();
    let a = of("A");
    assert_eq!((a.len(), a[0].status), (1, Status::Unchecked));
    assert_eq!(a[0].proof, None);
    let added = of("Game 00");
    assert_eq!((added.len(), added[0].status), (1, Status::Unchecked));
    // And the next read says what they are.
    assert_eq!(f.read(&id), None);
    assert_eq!(of("A")[0].status, Status::Unsure);
    assert_eq!(of("Game 00")[0].status, Status::Same);
}

#[cfg(unix)]
#[test]
fn files_that_cannot_be_read_are_told() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    f.put("Uno", "roms/gba/0 bad.gba", 500);
    let bad = [("Uno", "roms/gba/0 bad.gba"), ("Library", "GBA/A.gba")];
    let mode = |mode| {
        for (disk, rel) in bad {
            let mode = fs::Permissions::from_mode(mode);
            fs::set_permissions(f.path(disk).join(rel), mode).unwrap();
        }
    };
    mode(0o0);
    let id = f.add("Uno");
    assert_eq!(f.last().error, None);
    let card = f.device(&id);
    assert_eq!(card.unread_files, ["roms/gba/0 bad.gba"]);
    assert_eq!(card.unread_library, ["GBA/A.gba"]);
    assert_eq!(f.rows(&id).counts[&Status::Unchecked], 2);
    // The next read has another try.
    mode(0o644);
    assert_eq!(f.read(&id), None);
    let card = f.device(&id);
    assert_eq!(card.unread_files.len() + card.unread_library.len(), 0);
    assert_eq!(f.rows(&id).counts.get(&Status::Unchecked), None);
}

/// A device whose card `Uno` has 20 games, one paired by hand, and then
/// `other` games of another card that the user took for it. No card is
/// connected.
fn a_wrong_answer(f: &Fx, wake: &FakeWake, other: usize) -> (String, devices_rows::Rows) {
    f.card("Uno", "uuid:UNO", 20);
    let id = f.add("Uno");
    let rows = f.rows(&id).rows;
    let game = rows.iter().find_map(|r| r.device.clone()).unwrap().id;
    let library = rows.iter().find_map(|r| r.library.clone()).unwrap().id;
    f.st.pair_device_game(&game, Some(&library)).unwrap();
    let before = f.rows(&id);
    assert_eq!(before.rows.iter().filter(|r| r.by_user).count(), 1);
    f.unplug("Uno");
    f.wait_seen_leaving(wake, &id);
    for i in 0..other {
        f.put("Dos", &format!("roms/gba/Other {i:02}.gba"), 2000 + i);
    }
    put(&f.path("Dos"), "system/batocera.conf", b"", T);
    f.resolver.mount(&f.path("Dos"), "uuid:UNO");
    wake.wake();
    wait_until(|| f.device(&id).state == DeviceState::NeedsAnswer);
    let ended = f.ended();
    f.answer(&id, Answer::ItIs);
    f.wait_ended(ended + 1);
    let card = f.device(&id);
    assert_eq!((card.games, card.answered), (other, true));
    f.unplug("Dos");
    f.wait_seen_leaving(wake, &id);
    (id, before)
}

#[test]
fn the_right_card_has_its_games_after_a_wrong_answer() {
    for other in [30, 8] {
        let f = Fx::new();
        let (monitor, wake) = f.monitor();
        let (id, before) = a_wrong_answer(&f, &wake, other);
        let ended = f.ended();
        f.plug("Uno", "uuid:UNO");
        wake.wake();
        f.wait_ended(ended + 1);
        let card = f.device(&id);
        assert_eq!((card.problem, card.answered), (None, false));
        assert_eq!(card.games, 20);
        let plain = |rows: devices_rows::Rows| {
            let rows = rows.rows.into_iter();
            rows.map(|r| (r.status, r.by_user, r.library, r.device))
                .collect::<Vec<_>>()
        };
        assert_eq!(plain(f.rows(&id)), plain(before));
        monitor.stop();
    }
}

/// A loose ROM and the archive that holds it are one game in the first read.
#[test]
fn a_loose_rom_and_its_archive_are_one_game() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    // The library has `A.gba`, of 500 bytes.
    let zip = zip_of("Other name.gba", &noise(500));
    put(&f.path("Uno"), "roms/gba/Other name.zip", &zip, T);
    let id = f.add("Uno");
    let rows = f.rows(&id);
    let found = |s: Status| rows.counts.get(&s).copied().unwrap_or_default();
    assert_eq!(
        (found(Status::OtherFormat), found(Status::Unchecked)),
        (1, 0)
    );
}

/// While the right card is read, and when that read does not end, the table
/// has its games and not the ones of the other card.
#[test]
fn the_other_cards_games_are_not_shown_while_the_right_one_is_read() {
    let f = Fx::new();
    let (monitor, wake) = f.monitor();
    let (id, before) = a_wrong_answer(&f, &wake, 30);
    let titles = |rows: devices_rows::Rows| -> Vec<String> {
        let sides = rows.rows.into_iter().filter_map(|r| r.device);
        sides.map(|s| s.title).collect()
    };
    let (st, device) = (Arc::clone(&f.st), id.clone());
    let seen = Arc::new(std::sync::Mutex::new(None));
    let there = Arc::clone(&seen);
    f.during(move |e| {
        if e.step == Step::Listing {
            let query = RowsQuery {
                limit: 100,
                ..RowsQuery::default()
            };
            let rows = st.device_comparison(&device, query).unwrap();
            let games = st.list_devices().unwrap().devices[0].games;
            *there.lock().unwrap() = Some((games, titles(rows)));
            st.stop_device_read(&device);
        }
    });
    let ended = f.ended();
    f.plug("Uno", "uuid:UNO");
    wake.wake();
    f.wait_ended(ended + 1);
    f.during(|_| {});
    let want = titles(before);
    assert_eq!(seen.lock().unwrap().take(), Some((20, want.clone())));
    assert_eq!(titles(f.rows(&id)), want);
    monitor.stop();
}

/// The answer was right: of two pairs made by hand, the last one stays.
#[test]
fn the_newest_pair_made_by_hand_stays() {
    let f = Fx::new();
    let (monitor, wake) = f.monitor();
    f.card("Uno", "uuid:UNO", 20);
    let id = f.add("Uno");
    let game = |title: &str| {
        let sides = f.rows(&id).rows.into_iter().filter_map(|r| r.device);
        sides.into_iter().find(|s| s.title == title).unwrap().id
    };
    let library = |title: &str| {
        let sides = f.rows(&id).rows.into_iter().filter_map(|r| r.library);
        sides.into_iter().find(|s| s.title == title).unwrap().id
    };
    let pairs = || {
        let rows = f.rows(&id).rows.into_iter().filter(|r| r.by_user);
        let titles = rows.map(|r| (r.library.unwrap().title, r.device.unwrap().title));
        let mut titles: Vec<_> = titles.collect();
        titles.sort();
        titles
    };
    let pair = |lib: &str, own: &str| {
        f.st.pair_device_game(&game(own), Some(&library(lib)))
            .unwrap();
    };
    let out = || {
        f.unplug("Uno");
        f.wait_seen_leaving(&wake, &id);
    };
    pair("A", "Game 00");
    out();
    f.plug("Uno", "uuid:NEW");
    wake.wake();
    wait_until(|| f.device(&id).state == DeviceState::NeedsAnswer);
    let ended = f.ended();
    f.answer(&id, Answer::ItIs);
    f.wait_ended(ended + 1);
    pair("A", "Game 05");
    pair("B", "Game 07");
    let want = [("A", "Game 05"), ("B", "Game 07")].map(|(l, d)| (l.to_string(), d.to_string()));
    assert_eq!(pairs(), want);
    out();
    f.plug("Uno", "uuid:UNO");
    wake.wake();
    f.wait_ended(ended + 2);
    assert_eq!(pairs(), want);
    monitor.stop();
}

#[test]
fn it_was_not_this_card_is_not_said_of_the_right_one() {
    let f = Fx::new();
    let (monitor, wake) = f.monitor();
    let (id, _) = a_wrong_answer(&f, &wake, 30);
    // The right card comes back, and its read does not end.
    let (st, device) = (Arc::clone(&f.st), id.clone());
    f.during(move |e| {
        if e.step == Step::Listing {
            st.stop_device_read(&device);
        }
    });
    let ended = f.ended();
    f.plug("Uno", "uuid:UNO");
    wake.wake();
    f.wait_ended(ended + 1);
    f.during(|_| {});
    assert!(!f.device(&id).answered, "it was recognised by itself");
    f.answer(&id, Answer::ItWasNot);
    f.wait_ended(ended + 2);
    let card = f.device(&id);
    assert_eq!((card.state, card.games), (DeviceState::Connected, 20));
    monitor.stop();
}

type Tree = std::collections::BTreeMap<String, devices_fx::Entry>;

/// But for Coverly's own folder and the date of the root.
fn others(tree: Tree) -> Tree {
    let ours = |k: &String| k.is_empty() || k.starts_with(".coverly");
    tree.into_iter().filter(|(k, _)| !ours(k)).collect()
}

#[test]
fn adding_with_the_tick_writes_one_folder() {
    // The second has no id of its own.
    for id in ["uuid:UNO", "path:UNO"] {
        let f = Fx::new();
        f.card("Uno", id, 20);
        let (card, library) = (tree(&f.path("Uno")), tree(&f.path("Library")));
        let device = f.add_with_file("Uno");
        assert_eq!(f.last().error, None);
        assert!(f.path("Uno").join(".coverly/index-a.coverly").is_file());
        assert_eq!(others(tree(&f.path("Uno"))), others(card));
        assert_eq!(tree(&f.path("Library")), library);
        let file = f.device(&device).card_file;
        assert_eq!((file.want, file.state), (CardWant::On, Some(CardState::Ok)));
        assert!(file.bytes.unwrap() > 0 && file.written_at.is_some());
        assert_eq!(file.problem, None);
        // Pressed again, with and without news.
        f.put("Uno", "roms/gba/New.gba", 950);
        let before = tree(&f.path("Uno"));
        assert_eq!(f.read(&device), None);
        let after = tree(&f.path("Uno"));
        assert_ne!(after, before, "{id}");
        assert_eq!(others(after), others(before));
    }
}

#[test]
fn without_the_tick_nothing_is_written() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 20);
    let before = tree(&f.path("Uno"));
    let id = f.add("Uno");
    f.read(&id);
    assert_eq!(f.device(&id).card_file.want, CardWant::Off);
    assert_eq!(tree(&f.path("Uno")), before);
    // And later it can be asked for.
    f.write(&id, CardFileAction::Create);
    assert_eq!(f.device(&id).card_file.state, Some(CardState::Ok));
}

#[test]
fn connecting_never_writes() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 20);
    let id = f.add_with_file("Uno");
    let (monitor, wake) = f.monitor();
    f.unplug("Uno");
    f.wait_seen_leaving(&wake, &id);
    assert_eq!(f.device(&id).card_file.state, None);
    f.put("Uno-away", "roms/gba/New.gba", 950);
    let (before, reads) = (tree(&f.path("Uno-away")), f.ended());
    f.plug("Uno", "uuid:UNO");
    wake.wake();
    f.wait_ended(reads + 1);
    assert_eq!(f.device(&id).games, 21);
    assert_eq!(tree(&f.path("Uno")), before);
    monitor.stop();
}

#[test]
fn comparing_updates_it() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 20);
    let id = f.add_with_file("Uno");
    f.put("Uno", "roms/gba/New.gba", 950);
    let before = tree(&f.path("Uno"));
    assert_eq!(f.read(&id), None);
    let after = tree(&f.path("Uno"));
    assert_ne!(after, before);
    assert_eq!(f.read(&id), None);
    assert_eq!(tree(&f.path("Uno")), after);
}

#[test]
fn comparing_during_the_read_by_itself_updates_it() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 20);
    let id = f.add_with_file("Uno");
    f.put("Uno", "roms/gba/New.gba", 950);
    let before = tree(&f.path("Uno"));
    // A corrected folder is read by itself, and writes nothing.
    let (st, events, device) = (f.st.clone(), f.events.clone(), id.clone());
    let pressed = AtomicBool::new(false);
    f.during(move |e| {
        if e.step == Step::Contents && !e.finished && !pressed.swap(true, Ordering::Relaxed) {
            devices::read_device(&st, &device, false, &events).unwrap();
        }
    });
    let reads = f.ended();
    let change = DeviceChange {
        profile_id: Some("batocera".into()),
        ..DeviceChange::default()
    };
    devices::update_device(&f.st, &id, change, &f.events).unwrap();
    f.wait_ended(reads + 1);
    assert_ne!(tree(&f.path("Uno")), before);
    assert_eq!(f.ended(), reads + 1);
}

#[test]
fn a_stopped_read_writes_nothing() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 20);
    let id = f.add_with_file("Uno");
    f.put("Uno", "roms/gba/New.gba", 950);
    let before = tree(&f.path("Uno"));
    let (st, device) = (f.st.clone(), id.clone());
    f.during(move |e| {
        if e.step == Step::Contents {
            st.stop_device_read(&device);
        }
    });
    assert_eq!(f.read(&id), None);
    assert_eq!(tree(&f.path("Uno")), before);
    // The next one by itself does not write what that one had to.
    *f.rec.hook.lock().unwrap() = None;
    let reads = f.ended();
    let change = DeviceChange {
        profile_id: Some("batocera".into()),
        ..DeviceChange::default()
    };
    devices::update_device(&f.st, &id, change, &f.events).unwrap();
    f.wait_ended(reads + 1);
    assert_eq!(tree(&f.path("Uno")), before);
}

#[test]
fn a_correction_during_the_first_read_keeps_the_tick() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 20);
    let (st, events) = (f.st.clone(), f.events.clone());
    let done = AtomicBool::new(false);
    f.during(move |e| {
        if e.step == Step::Contents && !e.finished && !done.swap(true, Ordering::SeqCst) {
            let change = DeviceChange {
                profile_id: Some("batocera".into()),
                ..DeviceChange::default()
            };
            devices::update_device(&st, &e.id, change, &events).unwrap();
        }
    });
    let id = f.add_with_file("Uno");
    f.wait_ended(2);
    assert_eq!(f.device(&id).card_file.state, Some(CardState::Ok));
}

#[test]
fn many_missing_write_nothing() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 60);
    let id = f.add_with_file("Uno");
    let gone = f.path("Uno").join("roms/gba");
    fs::rename(&gone, f.path("gone")).unwrap();
    f.put("Uno", "roms/gba/Game 00.gba", 700);
    let before = tree(&f.path("Uno"));
    assert!(f.read(&id).is_some());
    assert_eq!(tree(&f.path("Uno")), before);
}

#[test]
fn a_device_of_before_is_asked() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 20);
    let id = f.add("Uno");
    let mut db = LibraryDb::open(f.st.library_dir()).unwrap();
    let storage = db.device(&id).unwrap().storages[0].id.clone();
    db.set_card_want(&storage, CardWant::Ask).unwrap();
    let before = tree(&f.path("Uno"));
    assert_eq!(f.read(&id), None);
    assert_eq!(f.device(&id).card_file.want, CardWant::Ask);
    assert_eq!(tree(&f.path("Uno")), before);
    f.act(&id, CardFileAction::Off).unwrap();
    assert_eq!(f.device(&id).card_file.want, CardWant::Off);
    assert_eq!(tree(&f.path("Uno")), before);
    f.write(&id, CardFileAction::Create);
    let file = f.device(&id).card_file;
    assert_eq!((file.want, file.state), (CardWant::On, Some(CardState::Ok)));
}

#[test]
fn a_full_card_is_a_notice() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 20);
    f.resolver.set_space("uuid:UNO", 1_000_000_000, 1);
    let before = tree(&f.path("Uno"));
    let id = f.add_with_file("Uno");
    assert_eq!(f.last().error, None);
    let card = f.device(&id);
    assert_eq!((card.games, card.problem), (20, None));
    assert_eq!(card.card_file.problem.as_deref(), Some("full"));
    assert_eq!(tree(&f.path("Uno")), before);
    f.resolver.set_space("uuid:UNO", 1_000_000_000, 500_000_000);
    f.write(&id, CardFileAction::Update);
    assert_eq!(f.device(&id).card_file.problem, None);
}

#[test]
fn deleting_and_forgetting_with_the_tick() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 20);
    let before = others(tree(&f.path("Uno")));
    let own = f.path("Uno").join(".coverly");
    let id = f.add_with_file("Uno");
    f.act(&id, CardFileAction::Delete).unwrap();
    assert!(!own.exists());
    assert_eq!(f.device(&id).card_file.want, CardWant::Off);
    assert_eq!(f.read(&id), None);
    assert!(!own.exists());
    f.write(&id, CardFileAction::Create);
    let with = tree(&f.path("Uno"));
    f.st.forget_device(&id, false).unwrap();
    assert_eq!(tree(&f.path("Uno")), with);
    let id = f.add_with_file("Uno");
    let view = f.st.forget_device(&id, true).unwrap();
    assert!(view.devices.is_empty() && !own.exists());
    assert_eq!(others(tree(&f.path("Uno"))), before);
}

#[test]
fn forgetting_stops_if_the_file_cannot_go() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 20);
    let id = f.add_with_file("Uno");
    f.resolver.locked.lock().unwrap().insert("uuid:UNO".into());
    let before = tree(&f.path("Uno"));
    let failed = f.st.forget_device(&id, true);
    let why = IpcError::DeviceCardFile {
        why: "read-only".into(),
    };
    assert_eq!(failed.unwrap_err(), why);
    assert_eq!(f.act(&id, CardFileAction::Delete).unwrap_err(), why);
    assert_eq!(f.device(&id).games, 20);
    assert_eq!(tree(&f.path("Uno")), before);
}

#[test]
fn an_answer_is_confirmed_before_writing() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 20);
    let id = f.add_with_file("Uno");
    f.unplug("Uno");
    // Another card in its place, with a few of its games.
    f.card("Uno", "uuid:UNO", 5);
    f.monitor().0.stop();
    let reads = f.ended();
    assert_eq!(f.device(&id).state, DeviceState::NeedsAnswer);
    f.answer(&id, Answer::ItIs);
    f.wait_ended(reads + 1);
    if f.last().error.is_some() {
        f.answer(&id, Answer::AcceptMissing);
        f.wait_ended(reads + 2);
    }
    let before = tree(&f.path("Uno"));
    let card = f.device(&id);
    assert!(card.answered);
    assert_eq!(card.card_file.examples.len(), 3);
    f.write(&id, CardFileAction::Create);
    assert_eq!(tree(&f.path("Uno")), before);
    f.answer(&id, Answer::Confirm);
    f.write(&id, CardFileAction::Create);
    let card = f.device(&id);
    assert_eq!(card.card_file.state, Some(CardState::Ok));
    assert!(card.card_file.examples.is_empty());
}

#[test]
fn the_window_knows_what_a_card_has() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 5);
    let probe = |f: &Fx| {
        let path = f.path("Uno").display().to_string();
        f.st.probe_device(&path, None, vec![], vec![]).unwrap()
    };
    let seen = probe(&f);
    assert_eq!((seen.card_file, seen.read_only), (CardState::Absent, false));
    f.resolver.locked.lock().unwrap().insert("uuid:UNO".into());
    assert!(probe(&f).read_only);
    f.put("Uno", ".coverly/card.coverly", 40);
    assert_eq!(probe(&f).card_file, CardState::Foreign);
}

/// Which of `A` and `B` the device takes for a collection.
fn followed(f: &Fx, id: &str) -> String {
    let rows = f.rows(id);
    let takes = |title: &str| {
        let row = (rows.rows.iter())
            .find(|r| r.library.as_ref().is_some_and(|l| l.title == title))
            .unwrap();
        row.goes == Goes::Collection
    };
    ["A", "B"].into_iter().filter(|t| takes(t)).collect()
}

/// A new collection, by its id.
fn collection(f: &Fx, kind: &str, rule: Option<serde_json::Value>) -> String {
    let made =
        f.st.create_collection("Tren", kind, rule.as_ref(), None, None, vec![]);
    let view = made.unwrap().view;
    let c = view.collections.iter().find(|c| c.name == "Tren");
    c.unwrap().id.clone()
}

fn is_pending(f: &Fx, id: &str) -> bool {
    (f.rows(id).followed.collections().iter()).any(|c| c.pending)
}

#[test]
fn a_tick_does_not_evaluate_again() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    let id = f.add("Uno");
    let rule = r#"{"v":1,"all":[{"field":"art","in":["missing-cover"]}]}"#;
    let c = collection(&f, "smart", Some(serde_json::from_str(rule).unwrap()));
    let before = f.st.list_devices().unwrap().looks;
    follow_collections(&f.st, &id, &[c], &f.events).unwrap();
    // The disks are looked at apart, and the table is told when it ends.
    wait_until(|| {
        let views = f.rec.views.lock().unwrap();
        views.last().is_some_and(|v| v.looks > before)
    });
    assert!(!is_pending(&f, &id));
    assert_eq!(followed(&f, &id), "AB");

    // A has a cover now. No tick, page or filter looks for it.
    f.put("Library", "GBA/.media/A.png", 90);
    let looks = f.st.list_devices().unwrap().looks;
    let stop = PickGames {
        games: vec![named(&f.rows(&id), "B")],
        ..PickGames::default()
    };
    f.st.pick_device_games(&id, stop).unwrap();
    assert_eq!(followed(&f, &id), "A");
    assert_eq!(f.st.list_devices().unwrap().looks, looks);
    // Opening the table does.
    look_again(&f.st, &id, &f.events).unwrap();
    wait_until(|| f.st.list_devices().unwrap().looks > looks);
    assert_eq!(followed(&f, &id), "");
    // And a read, which may take long to come back to.
    fs::remove_file(f.path("Library").join("GBA/.media/A.png")).unwrap();
    let looks = f.st.list_devices().unwrap().looks;
    assert_eq!(f.read(&id), None);
    wait_until(|| f.st.list_devices().unwrap().looks > looks);
    assert_eq!(followed(&f, &id), "A");
}

/// One game is said something of while a whole filter is ticked: the filter is
/// the one that a collection makes, as the table shows it.
#[test]
fn a_ticked_filter_goes_on_after_one_of_its_games() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    let id = f.add("Uno");
    let c = collection(&f, "manual", None);
    let rows = f.rows(&id);
    let (a, b) = (named(&rows, "A"), named(&rows, "B"));
    (f.st.set_collection_members(&c, &[a.clone(), b], &[])).unwrap();
    follow_collections(&f.st, &id, &[c], &f.events).unwrap();
    let query = RowsQuery {
        todo: Some(Todo::ToCopy),
        limit: 100,
        ..RowsQuery::default()
    };
    let stamp = || f.st.device_comparison(&id, query.clone()).unwrap().stamp;
    let first = stamp();
    let no = |stamp: &str| {
        let seen = PickFilter {
            query: query.clone(),
            stamp: stamp.into(),
            except: vec![],
        };
        let request = PickGames {
            games: vec![a.clone()],
            seen: Some(seen),
            ..PickGames::default()
        };
        f.st.pick_device_games(&id, request).unwrap().seen
    };
    assert_eq!(no("other"), None);
    f.st.forget_device_answers(&id, &a).unwrap();
    assert_eq!(stamp(), first);
    let now = no(&first);
    assert_ne!(stamp(), first);
    assert_eq!(now, Some(stamp()));
}

#[test]
fn a_collection_that_changes_is_known_at_once() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    let id = f.add("Uno");
    let c = collection(&f, "manual", None);
    follow_collections(&f.st, &id, std::slice::from_ref(&c), &f.events).unwrap();
    assert_eq!(followed(&f, &id), "");
    let rows = f.rows(&id);
    let (a, b) = (named(&rows, "A"), named(&rows, "B"));
    let set = |add: &[String], remove: &[String]| {
        f.st.set_collection_members(&c, add, remove).unwrap();
    };
    set(&[a.clone(), b], &[]);
    assert_eq!(followed(&f, &id), "AB");
    set(&[], &[a]);
    assert_eq!(followed(&f, &id), "B");
    // No rule needs the disks, so nobody looks at them.
    look_again(&f.st, &id, &f.events).unwrap();
    assert_eq!(f.st.list_devices().unwrap().looks, 0);
    f.st.delete_collection(&c).unwrap();
    assert_eq!(followed(&f, &id), "");
    assert!(f.rows(&id).followed.collections().is_empty());
}

/// A tag, the state or the rating of a game is no change of the collection,
/// and no location was read: it is known at the next question all the same,
/// and a «no» said then is kept.
#[test]
fn a_rule_about_the_sheet_follows_what_the_sheet_says() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    let id = f.add("Uno");
    let rows = f.rows(&id);
    let (a, b) = (named(&rows, "A"), named(&rows, "B"));
    let tag = |game: &str, add: &[String], remove: &[String]| {
        let games = [game.to_string()];
        f.st.tag_games(&games, add, remove).unwrap()
    };
    let trip = ["viaje".to_string()];
    tag(&b, &trip, &[]);
    let trip_id = f.st.library_tags().unwrap()[0].id.clone();
    let follows = |field: &str, value: &str| {
        let rule = serde_json::json!({"v": 1, "all": [{"field": field, "in": [value]}]});
        let made =
            f.st.create_collection(field, "smart", Some(&rule), None, None, vec![]);
        let all = made.unwrap().view.collections;
        let c = all.iter().find(|c| c.name == field).unwrap().id.clone();
        follow_collections(&f.st, &id, &[c], &f.events).unwrap();
    };
    follows("tag", &trip_id);
    assert_eq!(followed(&f, &id), "B");
    tag(&a, &trip, &[]);
    assert_eq!(followed(&f, &id), "AB");
    let stop = PickGames {
        games: vec![a.clone()],
        ..PickGames::default()
    };
    // Tagged and refused with no table opened in between.
    tag(&a, &[], std::slice::from_ref(&trip_id));
    assert_eq!(followed(&f, &id), "B");
    tag(&a, &trip, &[]);
    f.st.pick_device_games(&id, stop).unwrap();
    assert_eq!(followed(&f, &id), "B");
    let on = f.st.game_on_devices(&a).unwrap();
    assert_eq!(on[0].on.goes, Some(Goes::Refused));
    // The state of a game too, also when it is said twice in a second.
    follows("status", "played");
    assert_eq!(followed(&f, &id), "");
    for (state, taken) in [("played", "B"), ("completed", ""), ("played", "B")] {
        let state = serde_json::json!(state);
        let set = f.st.set_player_field(&b, "status", Some(&state), "set");
        set.unwrap();
        assert_eq!(followed(&f, &id), taken);
    }
}

fn named(rows: &devices_rows::Rows, title: &str) -> String {
    let of =
        |r: &coverly_core::devices::view::DeviceRow| r.library.clone().filter(|l| l.title == title);
    rows.rows.iter().find_map(of).unwrap().id
}

#[test]
fn choosing_writes_nothing_on_the_card() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    f.put("Uno", "roms/gba/A.gba", 500);
    let id = f.add_with_file("Uno");
    let before = (tree(&f.path("Uno")), tree(&f.path("Library")));
    let seen = f.only_library(&id);
    assert_eq!((seen.total, seen.to_copy), (1, 0));
    assert_eq!(f.pick_shown(&id, &seen.stamp).unwrap(), 1);
    let rows = f.rows(&id);
    assert_eq!((rows.to_copy, rows.space.games), (1, 1));
    assert!(rows.space.adds > 0 && rows.space.short_by == 0);
    let of_b = named(&rows, "B");
    let b = (rows.rows.iter()).find(|r| r.library.as_ref().is_some_and(|l| l.id == of_b));
    assert_eq!(
        b.map(|r| (r.goes, r.will)),
        Some((Goes::Picked, Will::Copy))
    );
    let stop = PickGames {
        games: vec![of_b],
        ..PickGames::default()
    };
    f.st.pick_device_games(&id, stop).unwrap();
    assert_eq!(f.rows(&id).to_copy, 0);

    // The panel: looking and trying store nothing, and adding only a choice.
    let of = ChoiceOf {
        games: vec![named(&rows, "B")],
        ..ChoiceOf::default()
    };
    let panel = f.st.device_choice(&id, of).unwrap();
    assert_eq!((panel.games.len(), panel.games[0].goes), (1, Goes::No));
    let seen = f.only_library(&id);
    let of = ChoiceOf {
        filter: Some(PickFilter {
            query: RowsQuery {
                status: Some(Status::OnlyLibrary),
                ..RowsQuery::default()
            },
            stamp: seen.stamp,
            except: Vec::new(),
        }),
        ..ChoiceOf::default()
    };
    assert_eq!(f.st.device_choice(&id, of).unwrap().games, panel.games);
    let draft = Draft {
        games: vec![panel.games[0].id.clone()],
        all: vec![(ChoicePart::Dlc, Take::No)],
        next: true,
        ..Draft::default()
    };
    let space = f.st.device_draft_space(&id, &draft).unwrap();
    assert_eq!((space.space.games, f.rows(&id).to_copy), (1, 0));
    let picked = f.st.take_device_draft(&id, &draft).unwrap();
    assert_eq!((picked.games, picked.to_copy), (1, 1));
    let rows = f.rows(&id);
    assert_eq!((rows.space, rows.to_copy), (space.space, 1));

    // «Qué se lleva».
    let whole = f.st.whole_library_space(&id).unwrap();
    f.st.take_whole_library(&id, true).unwrap();
    assert_eq!(f.rows(&id).space, whole);
    let game = panel.games[0].id.as_str();
    let part = ChoicePart::Dlc;
    f.st.set_device_rule(&id, Some(game), &part, Some(Take::All))
        .unwrap();
    let said = f.st.device_answers(&id).unwrap();
    assert_eq!((said.take_all, said.own.len()), (true, 1));
    let sheet = f.st.game_on_devices(game).unwrap();
    assert_eq!((sheet.len(), sheet[0].on.own), (1, true));
    f.st.set_device_item(&id, game, "DLC/None.nsp", Some(true))
        .unwrap();
    let sheet = f.st.game_on_devices(game).unwrap();
    assert_eq!(sheet[0].on.gone, ["DLC/None.nsp"]);
    f.st.forget_device_answers(&id, game).unwrap();
    f.st.set_device_rule(&id, None, &part, None).unwrap();
    f.st.take_whole_library(&id, false).unwrap();
    let said = f.st.device_answers(&id).unwrap();
    assert!(!said.take_all && said.own.is_empty());
    assert_eq!((tree(&f.path("Uno")), tree(&f.path("Library"))), before);
}

/// The card is read by itself between looking and choosing: one game more;
/// and one that enters for one that leaves, so there are as many.
#[test]
fn a_filter_that_changed_is_not_taken() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    f.put("Uno", "roms/gba/A.gba", 500);
    let id = f.add("Uno");
    let seen = f.only_library(&id);
    assert_eq!(seen.total, 1);

    // A goes from the card, and B is put on it.
    fs::remove_file(f.path("Uno").join("roms/gba/A.gba")).unwrap();
    f.put("Uno", "roms/gba/B.gba", 600);
    assert_eq!(f.read(&id), None);
    let now = f.only_library(&id);
    assert_eq!(now.total, seen.total);
    let refused = f.pick_shown(&id, &seen.stamp);
    assert_eq!(refused, Err(IpcError::DeviceChoiceChanged));

    // B goes too: one more than what was seen last.
    fs::remove_file(f.path("Uno").join("roms/gba/B.gba")).unwrap();
    assert_eq!(f.read(&id), None);
    assert_eq!(f.only_library(&id).total, 2);
    let refused = f.pick_shown(&id, &now.stamp);
    assert_eq!(refused, Err(IpcError::DeviceChoiceChanged));
    assert!(f.rows(&id).rows.iter().all(|r| r.goes != Goes::Picked));
    // As it is now, it can be taken; but both were removed there, and only
    // asking for them by name does it.
    let now = f.only_library(&id);
    assert_eq!((now.held, now.takeable), (2, 0));
    assert_eq!(f.pick_shown(&id, &now.stamp), Ok(0));
}

#[test]
fn choosing_works_with_the_card_away() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    let id = f.add("Uno");
    f.unplug("Uno");
    // The disk of the library too.
    f.unplug("Library");
    let seen = f.only_library(&id);
    assert_eq!(f.pick_shown(&id, &seen.stamp), Ok(2));
    let rows = f.rows(&id);
    assert_eq!((rows.to_copy, rows.space.games), (2, 2));
    f.plug("Library", "uuid:Library");
    f.plug("Uno", "uuid:UNO");
    assert_eq!(f.read(&id), None);
    assert_eq!(f.rows(&id).to_copy, 2);
}

#[test]
fn every_device_in_one_table() {
    use coverly_core::devices::overview::{Cell, Only, OverviewQuery};
    let f = Fx::new();
    let ask = |only: Only, token| {
        let q = OverviewQuery {
            only,
            ..OverviewQuery::default()
        };
        f.st.devices_overview(&q, 0, 9999, token).unwrap()
    };
    // The last thread that closes the database empties its journal, and the
    // table is built again after that.
    let journal = f.st.library_dir().join("library.sqlite3-wal");
    let quiet = || wait_until(|| fs::metadata(&journal).map_or(0, |m| m.len()) == 0);
    assert!(f.st.games_on_devices().unwrap().devices.is_empty());
    f.put("Uno", "roms/gba/A.gba", 500);
    f.card("Uno", "uuid:UNO", 4);
    let uno = f.add("Uno");
    f.put("Dos", "roms/gba/B.gba", 600);
    f.card("Dos", "uuid:DOS", 0);
    f.add_with("Dos", |r| r.other_card = true);
    f.resolver.unmount(&f.path("Uno"));
    quiet();

    let all = ask(Only::All, None);
    let heads: Vec<_> = all.devices.iter().map(|d| &*d.nickname).collect();
    assert_eq!(heads, ["Uno", "Dos"]);
    assert_eq!((all.total, all.rows.len()), (6, 6));
    assert_eq!(all.rows[0].cells, [Cell::Same, Cell::NotThere]);
    assert_eq!(all.rows[1].cells, [Cell::NotThere, Cell::Same]);
    assert_eq!(ask(Only::In(uno.clone()), None).total, 5);

    // The same table for its filters, its pages and the library.
    assert_eq!(ask(Only::Nowhere, Some(all.token)).token, all.token);
    let on = f.st.games_on_devices().unwrap();
    let a = all.rows[0].game.clone().unwrap();
    assert_eq!((on.devices[0].read, &on.devices[0].on), (true, &vec![a]));
    assert_eq!(ask(Only::All, None).token, all.token);

    // The library changed: it is built again, and what is known of the cards
    // is compared with it, without them.
    fs::remove_file(f.path("Library").join("GBA/A.gba")).unwrap();
    f.st.open_my_library(&mut |_| {}).unwrap();
    quiet();
    let now = ask(Only::OnlyOnDevices, None);
    assert_ne!(now.token, all.token);
    assert_eq!(now.total, 5);
    assert!(f.st.games_on_devices().unwrap().devices[0].on.is_empty());
    // A page of the old table is of the new one, and its number says so.
    assert_eq!(ask(Only::All, Some(all.token)).token, now.token);

    // One that is forgotten is not there any more.
    f.st.forget_device(&uno, false).unwrap();
    assert_eq!(ask(Only::All, None).devices.len(), 1);
    assert_eq!(ask(Only::In(uno), None).total, 0);
}

/// Another program has the library for longer than Coverly waits: what was
/// not compared again is tried the next time, and the pages stay.
#[test]
fn a_table_that_could_not_be_compared_again_is_not_up_to_date() {
    use coverly_core::devices::overview::{Only, OverviewQuery};
    let f = Fx::new();
    f.put("Uno", "roms/gba/A.gba", 500);
    f.card("Uno", "uuid:UNO", 4);
    f.add("Uno");
    fs::remove_file(f.path("Library").join("GBA/A.gba")).unwrap();
    f.st.open_my_library(&mut |_| {}).unwrap();
    let ask = |token| {
        let q = OverviewQuery {
            only: Only::OnlyOnDevices,
            ..OverviewQuery::default()
        };
        f.st.devices_overview(&q, 0, 9, token).unwrap()
    };
    let other = LibraryDb::open(f.st.library_dir()).unwrap();
    other.conn().execute_batch("BEGIN IMMEDIATE").unwrap();
    let old = ask(None);
    assert_eq!((old.total, old.devices[0].unsettled), (4, 1));
    other.conn().execute_batch("ROLLBACK").unwrap();
    assert_eq!(ask(Some(old.token)).token, old.token);
    let now = ask(None);
    assert_ne!(now.token, old.token);
    assert_eq!((now.total, now.devices[0].unsettled), (5, 0));
    assert_eq!(ask(None).token, now.token);
}

/// The read compares it when it ends: until then the table is not built for
/// each question, and if it was stopped it is compared then.
#[test]
fn a_device_that_is_being_read_does_not_build_the_table_each_time() {
    use coverly_core::devices::overview::OverviewQuery;
    let f = Fx::new();
    f.put("Uno", "roms/gba/A.gba", 500);
    f.card("Uno", "uuid:UNO", 4);
    let id = f.add("Uno");
    fs::remove_file(f.path("Library").join("GBA/A.gba")).unwrap();
    f.st.open_my_library(&mut |_| {}).unwrap();
    let ask = |st: &AppState| {
        let view = st.devices_overview(&OverviewQuery::default(), 0, 9, None);
        let view = view.unwrap();
        (view.token, view.devices[0].unsettled)
    };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (st, device, told) = (Arc::clone(&f.st), id.clone(), Arc::clone(&seen));
    f.during(move |e| {
        if e.step == Step::Listing && !e.finished {
            told.lock().unwrap().extend([ask(&st), ask(&st)]);
            st.stop_device_read(&device);
        }
    });
    f.read(&id);
    f.during(|_| {});
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen[0], seen[1]);
    assert_eq!(seen[0].1, 1);
    wait_until(|| ask(&f.st).1 == 0);
    assert_ne!(ask(&f.st).0, seen[0].0);
}

/// Opening the library checks all of it, which a filter cannot wait for.
#[test]
fn the_kept_table_comes_before_the_library() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    f.add("Uno");
    let on = f.st.games_on_devices().unwrap();
    assert_eq!(on.devices.len(), 1);
    // Of the same size and date, and no library at all.
    let file = LibraryDb::path_in(f.st.library_dir());
    let meta = fs::metadata(&file).unwrap();
    fs::write(&file, vec![0xff; usize::try_from(meta.len()).unwrap()]).unwrap();
    (fs::File::options().write(true).open(&file).unwrap())
        .set_modified(meta.modified().unwrap())
        .unwrap();
    assert_eq!(f.st.games_on_devices().unwrap(), on);
}

/// They are of the last read, whoever asks and whenever.
#[test]
fn the_folders_of_no_system_outlive_the_program() {
    let f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    f.put("Uno", "roms/Mis juegos/1.gb", 800);
    f.put("Uno", "roms/Homebrew/1.gb", 900);
    let id = f.add("Uno");
    let on = f.st.games_on_devices().unwrap();
    assert_eq!(on.devices[0].unknown_folders, ["Homebrew", "Mis juegos"]);
    let f = f.restarted();
    assert_eq!(f.device(&id).unknown_folders, ["Homebrew", "Mis juegos"]);
    // One that was said, and will be read when the card is back.
    f.resolver.unmount(&f.path("Uno"));
    let change = DeviceChange {
        systems: vec![coverly_core::devices::store::SystemPatch {
            system_id: "gb".into(),
            folder: Some("Mis juegos".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    devices::update_device(&f.st, &id, change, &f.events).unwrap();
    assert_eq!(f.device(&id).unknown_folders, ["Homebrew"]);
}

/// To another computer and back: the cards are asked about, and what is said
/// of them is not kept for the devices of another library.
#[test]
fn imported_devices_ask_which_card_is_theirs() {
    let mut f = Fx::new();
    f.card("Uno", "uuid:UNO", 4);
    f.put("Uno", "roms/gba/A.gba", 500);
    let id = f.add("Uno");
    let file = f.base.join("x.coverly-library");
    let parts = ExportParts {
        art: false,
        devices: true,
    };
    let done = f.st.export_library(&file, parts, false).unwrap();
    assert_eq!(done.devices, Some(1));

    f.st = Fx::state(&f.base.join("other"), &f.resolver);
    let empty = f.path("Second").display().to_string();
    (f.st)
        .create_library("Nueva", "coverly-library", &[empty])
        .unwrap();
    let import = || {
        let preview = f.st.inspect_library_import(&file).unwrap();
        assert_eq!((preview.devices, preview.devices_here), (Some(1), 0));
        f.st.apply_library_import(&preview.token).unwrap();
        let card = f.device(&id);
        assert_eq!(card.state, DeviceState::NeedsAnswer);
        let question = card.question.unwrap();
        assert_eq!((&*question.why, question.options.len()), ("imported", 1));
        assert_eq!(question.options[0].last_seen_at, None);
    };
    let before = tree(&f.path("Uno"));
    import();
    let ended = f.ended();
    f.answer(&id, Answer::ItIs);
    f.wait_ended(ended + 1);
    assert_eq!(f.last().error, None);
    assert_eq!(f.device(&id).state, DeviceState::Connected);
    // A read has the database open: it ends before another takes its place.
    let ended = f.ended();
    f.during(|_| std::thread::sleep(Duration::from_millis(100)));
    devices::read_device(&f.st, &id, false, &f.events).unwrap();
    f.st.undo_library_import().unwrap();
    assert_eq!(f.ended(), ended + 1);
    f.during(|_| {});
    assert!(f.st.list_devices().unwrap().devices.is_empty());
    import();

    // And once it is confirmed it is known when the program opens.
    let ended = f.ended();
    f.answer(&id, Answer::ItIs);
    f.wait_ended(ended + 1);
    f.answer(&id, Answer::Confirm);
    assert_eq!(tree(&f.path("Uno")), before);
    f.st = Fx::state(&f.base.join("other"), &f.resolver);
    assert_eq!(f.device(&id).state, DeviceState::Connected);
}
