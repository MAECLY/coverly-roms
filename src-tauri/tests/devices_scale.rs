//! A device of twelve thousand games beside a library of as many (devices
//! spec §15). The ceilings are at least three times what the slowest CI
//! runner takes in a debug build, so that a busy one does not fail. Going
//! through all the games for each game would be 144 million steps, far over
//! them. `--release -- --nocapture` prints the figures.

mod common;

use std::collections::HashSet;
use std::fs::{self, File};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime};

use common::{anbernic_tree, TWENTY_SYSTEMS};
use coverly_core::consoles::{start_open_log, take_open_log};
use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::gather::{gather_evidence, Again, Passed, PROBES};
use coverly_core::devices::identity::Answers;
use coverly_core::devices::kept::{store_read, Stored};
use coverly_core::devices::pairs::pair_games;
use coverly_core::devices::places::check_place;
use coverly_core::devices::read::{read_storage, ReadEnv};
use coverly_core::devices::store::NewDevice;
use coverly_core::devices::view::{device_rows, RowsQuery, Status};
use coverly_core::devices::{Place, PlaceRole};
use coverly_core::library::{snapshot, ForbiddenDirs, LibraryDb};
use coverly_core::scan::ScanOptions;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use tempfile::TempDir;

const GAMES: usize = 12_000;

/// Every game with bytes of its own, the same on both sides, and a date
/// that is not of just now.
fn distinct(root: &Path) {
    let date = SystemTime::UNIX_EPOCH + Duration::from_secs(1_704_110_400);
    for folder in TWENTY_SYSTEMS {
        for entry in fs::read_dir(root.join("ROMS").join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                fs::write(&path, format!("{folder}/{name}").repeat(8)).unwrap();
                let file = File::options().write(true).open(&path).unwrap();
                file.set_modified(date).unwrap();
            }
        }
    }
}

fn timed<T>(what: &str, most: Duration, f: impl FnOnce() -> T) -> T {
    let at = Instant::now();
    let out = f();
    let took = at.elapsed();
    eprintln!("12k device: {what} {took:?}");
    assert!(took < most, "{what} took {took:?}");
    out
}

#[test]
fn a_device_of_twelve_thousand_games() {
    let (library, card) = (
        anbernic_tree(&TWENTY_SYSTEMS, 600, 2),
        anbernic_tree(&TWENTY_SYSTEMS, 600, 2),
    );
    let (library, card) = (
        library.path().canonicalize().unwrap(),
        card.path().canonicalize().unwrap(),
    );
    distinct(&library);
    distinct(&card);
    // A location of the library is its folder of games.
    let library = library.join("ROMS");
    let data = TempDir::new().unwrap();
    let mut db = LibraryDb::open(&data.path().join("db")).unwrap();
    let systems = SystemDb::builtin();
    let layout = coverly_core::profiles::builtin_profiles()
        .into_iter()
        .find(|p| p.id == "anbernic-stock")
        .unwrap();
    let fake = FakeResolver::new([(library.as_path(), "uuid:LIBRARY")]);
    fake.mount(&card, "uuid:CARD");
    let forbidden = ForbiddenDirs::default();
    let known = [layout.id.clone()];
    db.create_library(
        "Library",
        &layout.id,
        std::slice::from_ref(&library),
        &known,
        &forbidden,
        &fake,
    )
    .unwrap();
    let root = db.roots(&fake).unwrap()[0].id.clone();
    let scanned = snapshot::scan_root(&library, &layout, &systems, &ScanOptions::default());
    assert_eq!(scanned.games.len(), GAMES);
    snapshot::sync(&mut db, &root, &scanned, 1).unwrap();

    let new = NewDevice {
        place: check_place(&db, &fake, &forbidden, &card).unwrap(),
        nickname: "Mi Anbernic".into(),
        icon: String::new(),
        profile_id: layout.id.clone(),
        places: vec![Place {
            role: PlaceRole::Roms,
            emulator: String::new(),
            rel_path: "ROMS".into(),
            by_user: false,
        }],
        systems: Vec::new(),
        apart_ok: true,
        is_copy: false,
        card_want: coverly_core::devices::CardWant::Ask,
    };
    let device = db.add_device(&new, 1).unwrap();
    let storage = device.storages[0].id.clone();
    let mut answers = Answers::default();
    answers.say(&fake, &card, &device.storages[0]);
    let cancel = AtomicBool::new(false);

    // The first read: it learns every file.
    let env = ReadEnv {
        resolver: &fake,
        systems: &systems,
        answers: &answers,
        cancel: &cancel,
    };
    let read = timed("first listing", Duration::from_secs(60), || {
        read_storage(&db, &storage, &env, &mut |_| {}).unwrap()
    });
    assert_eq!(read.games.len(), GAMES);
    let stored = timed("store_read", Duration::from_secs(15), || {
        store_read(&mut db, &read, false, 2).unwrap()
    });
    assert!(matches!(stored, Stored::Done { games: GAMES, .. }));
    timed("first contents", Duration::from_secs(120), || {
        gather_evidence(
            &mut db,
            &storage,
            Again::Changed,
            1,
            &env,
            &mut Passed::default(),
            &mut |_, _| {},
        )
        .unwrap()
    });
    timed("pair_games", Duration::from_secs(5), || {
        pair_games(&mut db, &device.id, &NoDats).unwrap();
    });

    let offline = HashSet::new();
    let all = RowsQuery {
        limit: 200,
        ..RowsQuery::default()
    };
    let page = timed("open", Duration::from_millis(1800), || {
        device_rows(&db, &device.id, &offline, &all).unwrap()
    });
    assert_eq!((page.total, page.rows.len()), (GAMES, 200));
    assert_eq!(page.counts.get(&Status::Same), Some(&GAMES));
    let some = RowsQuery {
        status: Some(Status::Same),
        text: "game 0012".into(),
        ..all
    };
    let page = timed("device_rows, filtered", Duration::from_millis(1600), || {
        device_rows(&db, &device.id, &offline, &some).unwrap()
    });
    assert_eq!(page.total, 200);

    // Connected again, and nothing changed.
    start_open_log();
    timed("read again", Duration::from_secs(30), || {
        let read = read_storage(&db, &storage, &env, &mut |_| {}).unwrap();
        store_read(&mut db, &read, false, 3).unwrap();
        gather_evidence(
            &mut db,
            &storage,
            Again::Changed,
            2,
            &env,
            &mut Passed::default(),
            &mut |_, _| {},
        )
        .unwrap();
    });
    let opened = take_open_log();
    let of_card = opened.iter().filter(|p| p.starts_with(&card)).count();
    assert_eq!((of_card, opened.len()), (PROBES, PROBES));
}
