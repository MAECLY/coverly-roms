//! The app with a library and the card of a device, for the tests of what is
//! written on it. Cards are folders on fake volumes; no real one is used.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use coverly_core::devices::view::RowsQuery;
use coverly_core::volumes::physical::Disks;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::device_copy::{
    apply_device_sync, go_on, CopyAnswer, CopyEnd, CopyPlan, CopyState, DeviceCopyView, JobGoes,
    JobRequest,
};
use coverly_roms_lib::devices::{
    self, AddDevice, DeviceCard, DeviceEvents, DeviceReadEvent, DevicesView, PickGames,
};
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

use crate::devices_fx::{noise, put, tree, T};

/// The smallest picture there is.
pub const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 16, 80, 48, 248, 15, 0, 2,
    4, 1, 96, 141, 188, 187, 113, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

pub type Hook = Box<dyn Fn(&DeviceCopyView) + Send>;

#[derive(Default)]
pub struct Recorder {
    pub reads: Mutex<Vec<DeviceReadEvent>>,
    pub copies: Mutex<Vec<DeviceCopyView>>,
    pub hook: Mutex<Option<Hook>>,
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

pub struct Fx {
    pub _tmp: TempDir,
    pub base: PathBuf,
    pub resolver: Arc<FakeResolver>,
    pub st: Arc<AppState>,
    pub rec: Arc<Recorder>,
    pub events: Arc<dyn DeviceEvents>,
    pub profile: String,
    pub id: String,
}

pub fn app(base: &Path, resolver: &Arc<FakeResolver>) -> Arc<AppState> {
    let config = FillConfig::new(base.join("cache"), base.join("data"));
    Arc::new(AppState::new(base.join("config"), config).with_volume_resolver(resolver.clone()))
}

pub fn wait_until(what: impl Fn() -> bool) {
    let since = Instant::now();
    while !what() {
        assert!(since.elapsed() < Duration::from_secs(30), "it never came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Fx {
    /// A library with `games` of SNES, all chosen for a card with twenty
    /// games of its own; `own_file`: with Coverly's file on it.
    pub fn new(games: usize, own_file: bool) -> Fx {
        Fx::with_stock(games, own_file, 20)
    }

    /// The same, with `stock` games on the card.
    pub fn with_stock(games: usize, own_file: bool, stock: usize) -> Fx {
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
    pub fn with_covers() -> Fx {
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
    pub fn empty() -> Fx {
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

    pub fn begin(&mut self, profile: &str, own_file: bool) {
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

    pub fn add(&self, own_file: bool) -> String {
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

    pub fn choose(&self) {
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

    pub fn rows(&self) -> Vec<coverly_core::devices::view::DeviceRow> {
        let query = RowsQuery {
            limit: 500,
            ..RowsQuery::default()
        };
        self.st.device_comparison(&self.id, query).unwrap().rows
    }

    /// Each thing on a disk of its own, but for `on_card`.
    pub fn disks<'a>(&'a self, on_card: &'a [&str]) -> impl Fn(&Path) -> Option<Disks> + 'a {
        move |path| {
            let on = |name: &&str| path == self.base.join(name);
            let is_card = path == self.card() || on_card.iter().any(on);
            let disk = if is_card { "disk4" } else { "disk0" };
            Some(Disks::from([disk.to_string()]))
        }
    }

    pub fn card(&self) -> PathBuf {
        self.base.join("Card")
    }

    pub fn reads(&self) -> usize {
        let reads = self.rec.reads.lock().unwrap();
        reads.iter().filter(|e| e.finished).count()
    }

    pub fn device(&self) -> DeviceCard {
        self.st.list_devices().unwrap().devices.remove(0)
    }

    pub fn plan(&self) -> CopyPlan {
        self.st.plan_device_sync(&self.id, false).unwrap()
    }

    pub fn apply(&self, plan: &CopyPlan, yes: bool) -> Result<CopyAnswer, IpcError> {
        let (id, token) = (&self.id, &plan.token);
        apply_device_sync(&self.st, id, token, yes, false, &self.events)
    }

    /// The end of the copy that runs.
    pub fn end(&self) -> DeviceCopyView {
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

    pub fn copy(&self) -> CopyEnd {
        let plan = self.plan();
        let yes = plan.question.is_some();
        assert_eq!(self.apply(&plan, yes).unwrap(), CopyAnswer::Started);
        let view = self.end();
        assert_eq!(view.error, None);
        view.end.unwrap()
    }

    pub fn go(&self, goes: JobGoes, request: &JobRequest) -> Result<CopyAnswer, IpcError> {
        go_on(&self.st, goes, request, &self.events)
    }

    /// Says yes to its question, if it is asked.
    pub fn go_with_yes(&self, goes: JobGoes, job: &str) -> CopyEnd {
        let mut request = JobRequest {
            job: job.into(),
            ..JobRequest::default()
        };
        let mut answer = self.go(goes, &request).unwrap();
        if let CopyAnswer::Ask { token, .. } | CopyAnswer::AskBack { token, .. } = &answer {
            request.token = Some(token.clone());
            answer = self.go(goes, &request).unwrap();
        }
        assert_eq!(answer, CopyAnswer::Started);
        let view = self.end();
        assert_eq!(view.error, None);
        view.end.unwrap()
    }

    pub fn during(&self, hook: impl Fn(&DeviceCopyView) + Send + 'static) {
        *self.rec.hook.lock().unwrap() = Some(Box::new(hook));
    }

    pub fn stop_at(&self, game: usize) {
        let st = Arc::clone(&self.st);
        self.during(move |v| {
            if v.state == CopyState::Running && v.game == game {
                st.stop_device_sync();
            }
        });
    }
}

pub fn names(card: &Path) -> Vec<String> {
    let all = tree(card).into_iter().map(|(name, ..)| name);
    all.filter(|n| !n.starts_with(".coverly")).collect()
}
