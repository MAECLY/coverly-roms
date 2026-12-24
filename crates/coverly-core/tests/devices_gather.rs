//! What is known of the files of a card, and how little is opened to know
//! it (devices spec V12, V15, V47).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use coverly_core::consoles::testing::nsp;
use coverly_core::consoles::{start_open_log, take_open_log};
use coverly_core::devices::evidence::{Evidence, FileEvidence};
use coverly_core::devices::gather::{gather_evidence, Again, Gathered, Passed, PROBES};
use coverly_core::devices::identity::Answers;
use coverly_core::devices::kept::store_read;
use coverly_core::devices::places::check_place;
use coverly_core::devices::read::{read_storage, ReadEnv};
use coverly_core::devices::store::NewDevice;
use coverly_core::devices::DeviceError;
use coverly_core::library::ForbiddenDirs;
use coverly_core::systems::SystemDb;
use devices_fx::{noise, put, set_date, tree, T};
use library_fx::{fx, Fx};

/// The open log is one for all the tests.
static LOG: Mutex<()> = Mutex::new(());

struct Card {
    f: Fx,
    path: PathBuf,
    storage: String,
    answers: Answers,
    systems: SystemDb,
    cancel: AtomicBool,
}

impl Card {
    /// `n` games of `gba`, stored as a device.
    fn new(n: usize) -> Card {
        let mut f = fx();
        let path = f.base.join("console");
        for i in 0..n {
            put(&path, &rom(i), &noise(300 + i), T);
        }
        std::fs::create_dir_all(path.join("roms")).unwrap();
        f.fake.mount(&path, "uuid:CONSOLE");
        let new = NewDevice {
            place: check_place(&f.db, &f.fake, &ForbiddenDirs::default(), &path).unwrap(),
            nickname: "Mi Anbernic".into(),
            icon: String::new(),
            profile_id: "batocera".into(),
            places: vec![coverly_core::devices::Place {
                role: coverly_core::devices::PlaceRole::Roms,
                emulator: String::new(),
                rel_path: "roms".into(),
                by_user: false,
            }],
            systems: Vec::new(),
            apart_ok: false,
            is_copy: false,
            card_want: coverly_core::devices::CardWant::Ask,
        };
        let device = f.db.add_device(&new, 1).unwrap();
        let mut answers = Answers::default();
        answers.say(&f.fake, &path, &device.storages[0]);
        Card {
            f,
            path,
            storage: device.storages[0].id.clone(),
            answers,
            systems: SystemDb::builtin(),
            cancel: AtomicBool::new(false),
        }
    }

    fn read(&mut self) {
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        };
        let read = read_storage(&self.f.db, &self.storage, &env, &mut |_| {}).unwrap();
        store_read(&mut self.f.db, &read, true, 2).unwrap();
        (self.answers)
            .settle(&self.f.db, &self.f.fake, &self.storage)
            .unwrap();
    }

    fn try_gather(
        &mut self,
        again: Again,
        seed: u64,
        progress: &mut dyn FnMut(usize, &Card2),
    ) -> Result<Gathered, DeviceError> {
        self.round(again, seed, &mut Passed::default(), progress)
    }

    fn round(
        &mut self,
        again: Again,
        seed: u64,
        passed: &mut Passed,
        progress: &mut dyn FnMut(usize, &Card2),
    ) -> Result<Gathered, DeviceError> {
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        };
        let side = Card2 {
            path: &self.path,
            cancel: &self.cancel,
        };
        gather_evidence(
            &mut self.f.db,
            &self.storage,
            again,
            seed,
            &env,
            passed,
            &mut |done, _| progress(done, &side),
        )
    }

    /// Eight rounds of one read that end after one file each.
    fn short_rounds(&mut self, seed: u64) -> Passed {
        let mut passed = Passed::default();
        for i in 0..8 {
            let round = self.round(Again::Changed, seed, &mut passed, &mut |_, c| {
                c.cancel.store(true, Ordering::Relaxed);
            });
            assert_eq!(round.unwrap().left == 0, i >= 5, "round {i}");
            self.cancel.store(false, Ordering::Relaxed);
        }
        passed
    }

    fn gather(&mut self, seed: u64) -> Gathered {
        self.try_gather(Again::Changed, seed, &mut |_, _| {})
            .unwrap()
    }

    /// Reads the card in a connection of its own; the files opened.
    fn connect(&mut self, seed: u64) -> Vec<PathBuf> {
        let _alone = LOG.lock().unwrap_or_else(PoisonError::into_inner);
        start_open_log();
        self.read();
        self.gather(seed);
        let console = self.path.clone();
        (take_open_log().into_iter())
            .filter(|p| p.starts_with(&console))
            .collect()
    }

    /// What is known of the file at `rel`.
    fn known(&self, rel: &str) -> Option<FileEvidence> {
        let json: Option<String> = (self.f.db.conn())
            .query_row(
                "SELECT evidence_json FROM device_files WHERE rel_path = ?1",
                [rel],
                |r| r.get(0),
            )
            .unwrap();
        json.map(|j| serde_json::from_str(&j).unwrap())
    }

    fn unknown(&self) -> i64 {
        (self.f.db.conn())
            .query_row(
                "SELECT count(*) FROM device_files WHERE evidence_json IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap()
    }
}

/// What a progress callback may touch.
struct Card2<'a> {
    path: &'a PathBuf,
    cancel: &'a AtomicBool,
}

fn rom(i: usize) -> String {
    format!("roms/gba/Game {i:03}.gba")
}

fn prefix(bytes: &[u8]) -> Evidence {
    Evidence::Prefix {
        crc32: crc32fast::hash(bytes),
    }
}

#[test]
fn each_file_says_what_it_is() {
    let mut c = Card::new(3);
    c.read();
    assert_eq!(c.gather(1), Gathered { read: 3, left: 0 });
    let known = c.known(&rom(1)).unwrap();
    assert_eq!(known.items, [prefix(&noise(301))]);
    assert!(known.at > T as i64);
}

#[test]
fn the_second_read_opens_only_the_probes() {
    let mut c = Card::new(300);
    put(&c.path, "roms/psx/A.cue", b"FILE \"A.bin\" BINARY\n", T);
    put(&c.path, "roms/psx/A.bin", &noise(9000), T);
    let sfo = coverly_core::consoles::testing::ps3_sfo("BLES00001", "DG");
    put(&c.path, "roms/ps3/G/PS3_GAME/PARAM.SFO", &sfo, T);
    put(&c.path, "roms/ps3/G/PS3_GAME/USRDIR/EBOOT.BIN", b"x", T);
    let first = c.connect(1);
    assert!(first.len() >= 304, "{}", first.len());
    assert_eq!(c.connect(2).len(), PROBES);
    for i in 0..5 {
        put(&c.path, &rom(i), &noise(900 + i), T + 60);
    }
    let opened = c.connect(3);
    assert_eq!(opened.len(), PROBES + 5);
    for i in 0..5 {
        assert!(opened.contains(&c.path.join(rom(i))));
        assert_eq!(c.known(&rom(i)).unwrap().items, [prefix(&noise(900 + i))]);
    }
}

#[test]
fn a_probe_that_differs_reads_everything() {
    let mut c = Card::new(100);
    c.connect(1);
    for i in 0..100 {
        put(&c.path, &rom(i), &vec![7; 300 + i], T);
    }
    c.connect(2);
    assert_eq!(c.unknown(), 0);
    for i in 0..100 {
        let known = c.known(&rom(i)).unwrap();
        assert_eq!(known.items, [prefix(&vec![7; 300 + i])], "{i}");
    }
}

#[test]
fn reading_everything_again_ignores_what_is_stored() {
    let mut c = Card::new(50);
    c.connect(1);
    put(&c.path, &rom(7), &[7; 307], T);
    let all = c.try_gather(Again::All, 1, &mut |_, _| {}).unwrap();
    assert_eq!(all, Gathered { read: 50, left: 0 });
    assert_eq!(c.known(&rom(7)).unwrap().items, [prefix(&[7; 307])]);
}

/// The date of `n` files, `ago` seconds before now.
fn just_written(c: &Card, i: usize, ago: u64) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    set_date(&c.path.join(rom(i)), now.as_secs() - ago);
}

#[test]
fn a_doubtful_file_is_read_again() {
    let mut c = Card::new(60);
    just_written(&c, 0, 1);
    just_written(&c, 1, 60);
    c.connect(1);
    c.read();
    assert!(c.known(&rom(0)).is_none());
    assert!(c.known(&rom(1)).unwrap().settled);
}

#[test]
fn a_trip_does_not_read_the_card_again() {
    let mut c = Card::new(100);
    c.connect(1);
    for trip in 1..4 {
        for i in 0..100 {
            set_date(&c.path.join(rom(i)), T + trip * 5 * 3600);
        }
        assert_eq!(c.connect(1 + trip).len(), PROBES, "{trip}");
    }
}

#[test]
fn nothing_is_read_twice_in_one_connection() {
    let mut c = Card::new(50);
    c.connect(1);
    assert_eq!(c.gather(1).read, 0);
    assert_eq!(c.gather(2).read, PROBES);
    assert_eq!(c.gather(2).read, 0);
}

#[test]
fn evidence_stops_when_the_card_changes() {
    let mut c = Card::new(100);
    c.read();
    let away = c.f.base.join("away");
    let swapped = c.try_gather(Again::Changed, 1, &mut |done, c| {
        if done == 70 {
            std::fs::rename(c.path, &away).unwrap();
            for i in 0..100 {
                put(c.path, &rom(i), &vec![7; 300 + i], T + 9000 + i as u64);
            }
        }
    });
    assert!(matches!(swapped, Err(DeviceError::Changed)), "{swapped:?}");
    assert_eq!(c.unknown(), 36);
    for i in 0..100 {
        if let Some(known) = c.known(&rom(i)) {
            assert_eq!(known.items, [prefix(&noise(300 + i))]);
        }
    }
}

#[test]
fn it_can_stop_and_go_on() {
    let mut c = Card::new(10);
    c.read();
    let some = c.try_gather(Again::Changed, 1, &mut |done, c| {
        c.cancel.store(done == 2, Ordering::Relaxed);
    });
    assert_eq!(some.unwrap(), Gathered { read: 2, left: 8 });
    assert_eq!(c.unknown(), 8);
    c.cancel.store(false, Ordering::Relaxed);
    let rest = c.gather(1);
    assert_eq!(rest, Gathered { read: 8, left: 0 });
}

#[test]
fn a_cut_file_is_noted() {
    let mut c = Card::new(0);
    let good = nsp(&[("a.tik", &[1; 704]), ("b.nca", &noise(50_000))]).bytes();
    put(&c.path, "roms/switch/Good.nsp", &good, T);
    put(&c.path, "roms/switch/Cut.nsp", &good[..good.len() / 3], T);
    c.connect(1);
    for (name, yes) in [("Good", true), ("Cut", false)] {
        let known = c.known(&format!("roms/switch/{name}.nsp")).unwrap();
        assert!(known.items.contains(&Evidence::Whole { yes }), "{known:?}");
    }
}

/// The library's files of the systems of the card, and no others.
#[test]
fn the_library_is_learned_too() {
    let mut c = Card::new(1);
    let root = c.f.card.join("R");
    put(&root, "gba/Mine.gba", &noise(500), T);
    put(&root, "nes/Other.nes", &noise(500), T);
    library_fx::rescan(&mut c.f, 1);
    c.read();
    let before = tree(&root);
    assert_eq!(c.gather(1), Gathered { read: 2, left: 0 });
    let rows: Vec<(String, String)> = (c.f.db.conn())
        .prepare("SELECT rel_path, evidence_json FROM file_evidence")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "gba/Mine.gba");
    let known: FileEvidence = serde_json::from_str(&rows[0].1).unwrap();
    assert_eq!(known.items, [prefix(&noise(500))]);
    assert_eq!(tree(&root), before);
    // It is learned once, and again when it changes.
    assert_eq!(c.gather(1).read, 0);
    put(&root, "gba/Mine.gba", &noise(501), T + 60);
    library_fx::rescan(&mut c.f, 2);
    assert_eq!(c.gather(1).read, 1);
}

#[test]
fn reading_changes_nothing() {
    let mut c = Card::new(5);
    let before = tree(&c.path);
    c.connect(1);
    c.connect(2);
    c.try_gather(Again::All, 2, &mut |_, _| {}).unwrap();
    assert_eq!(tree(&c.path), before);
}

/// Files that fail and use up a round each do not keep the rest waiting.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_does_not_stop_the_rest() {
    use std::os::unix::fs::PermissionsExt;
    let mut c = Card::new(4);
    for bad in ["roms/gba/0 bad.gba", "roms/gba/1 bad.gba"] {
        let path = put(&c.path, bad, &noise(200), T);
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o0)).unwrap();
    }
    c.read();
    let passed = c.short_rounds(1);
    assert_eq!(c.unknown(), 2);
    let told: Vec<String> = passed.unread.into_iter().collect();
    assert_eq!(told, ["roms/gba/0 bad.gba", "roms/gba/1 bad.gba"]);
    // The next read tries them again.
    let bad = c.path.join("roms/gba/0 bad.gba");
    std::fs::set_permissions(bad, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(c.gather(1), Gathered { read: 1, left: 0 });
}

/// Nor do the ones that are looked at again, however slow they are.
#[test]
fn slow_probes_do_not_stop_the_rest() {
    let mut c = Card::new(5);
    c.connect(1);
    put(&c.path, "roms/gba/New.gba", &noise(900), T);
    c.read();
    c.short_rounds(2);
    assert_eq!(c.unknown(), 0);
}
