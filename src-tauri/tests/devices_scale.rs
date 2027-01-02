//! A device of twelve thousand games beside a library of as many (devices
//! spec §15). The ceilings are at least three times what the slowest CI
//! runner takes in a debug build, so that a busy one does not fail. Going
//! through all the games for each game would be 144 million steps, far over
//! them. `--release -- --nocapture` prints the figures. The card's own file
//! goes last: what it takes to write, and what a second computer reads.

mod common;

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime};

use common::{anbernic_tree, TWENTY_SYSTEMS};
use coverly_core::consoles::{start_open_log, take_open_log};
use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::answers::{answers, whole_space};
use coverly_core::devices::card_file::{update_card_file, How, WriteEnv};
use coverly_core::devices::card_format::{
    identity_bytes, index_bytes, CardId, Identity, IndexEntry,
};
use coverly_core::devices::card_store::Written;
use coverly_core::devices::choice::{
    load_rules, pick_games, resolve, take_all, ChoicePart, GameAnswer, Take,
};
use coverly_core::devices::draft::{choice, draft_space, on_device, take_draft, Draft, Which};
use coverly_core::devices::evidence::Evidence;
use coverly_core::devices::follow::{evaluate, follow, followed_collections, Art, Followed};
use coverly_core::devices::gather::{gather_evidence, Again, Passed, PROBES};
use coverly_core::devices::identity::Answers;
use coverly_core::devices::kept::{confirm_answer, store_read, Stored};
use coverly_core::devices::overview::{overview, Only, OverviewQuery};
use coverly_core::devices::pairs::pair_games;
use coverly_core::devices::places::check_place;
use coverly_core::devices::plan::{plan_sync, PlanQuery};
use coverly_core::devices::read::{read_storage, ReadEnv};
use coverly_core::devices::store::NewDevice;
use coverly_core::devices::view::{device_rows, outcome, pick_filter, RowsQuery, Shown, Status};
use coverly_core::devices::{CardWant, Place, PlaceRole};
use coverly_core::library::collections::evaluate::disk_art;
use coverly_core::library::collections::{CollectionKind, NewCollection};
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
    let systems = SystemDb::builtin();
    let layout = coverly_core::profiles::builtin_profiles()
        .into_iter()
        .find(|p| p.id == "anbernic-stock")
        .unwrap();
    let fake = FakeResolver::new([(library.as_path(), "uuid:LIBRARY")]);
    fake.mount(&card, "uuid:CARD");
    let forbidden = ForbiddenDirs::default();
    let known = [layout.id.clone()];
    let library_db = |name: &str| {
        let mut db = LibraryDb::open(&data.path().join(name)).unwrap();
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
        db
    };
    let mut db = library_db("db");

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
        card_want: CardWant::On,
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

    choosing(&mut db, &device.id);
    let art = |db: &LibraryDb| {
        let roots = db.roots(&fake).unwrap();
        disk_art(db, &roots, &layout, &systems).unwrap()
    };
    following(&mut db, &device.id, art);

    together(&mut db, &device.id);
    copying(&mut db, &systems, &fake, &library, &new, &forbidden);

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

    // Coverly's own file.
    confirm_answer(&mut db, &storage, Some((&fake, &card))).unwrap();
    answers.confirm(&fake, &card, &db.device_storage(&storage).unwrap());
    let write = WriteEnv {
        resolver: &fake,
        answers: &answers,
        forbidden: &forbidden,
    };
    let written = timed("write its file", Duration::from_secs(5), || {
        update_card_file(&mut db, &storage, How::Create, &write).unwrap()
    });
    let Written::New {
        bytes, left_out, ..
    } = written
    else {
        panic!("{written:?}");
    };
    eprintln!("12k device: one copy {bytes} bytes");
    assert!(bytes < 1_000_000 && left_out == 0, "{bytes} {left_out}");

    // Another computer, with the same library, gets the card.
    let mut db = library_db("other");
    let device = db.add_device(&new, 1).unwrap();
    let storage = device.storages[0].id.clone();
    let mut answers = Answers::default();
    answers.say(&fake, &card, &device.storages[0]);
    let env = ReadEnv {
        resolver: &fake,
        systems: &systems,
        answers: &answers,
        cancel: &cancel,
    };
    start_open_log();
    timed("read by another computer", Duration::from_secs(60), || {
        let read = read_storage(&db, &storage, &env, &mut |_| {}).unwrap();
        store_read(&mut db, &read, false, 3).unwrap();
        gather_evidence(
            &mut db,
            &storage,
            Again::Changed,
            3,
            &env,
            &mut Passed::default(),
            &mut |_, _| {},
        )
        .unwrap();
    });
    let opened: HashSet<_> = (take_open_log().into_iter())
        .filter(|p| p.starts_with(&card))
        .collect();
    let of_ours = (opened.iter())
        .filter(|p| p.starts_with(card.join(".coverly")))
        .count();
    assert_eq!(opened.len() - of_ours, PROBES);
    assert!((1..=3).contains(&of_ours), "{of_ours}");
}

/// Six devices as big as this one, in one table. The others are its rows
/// again; they are forgotten at the end.
fn together(db: &mut LibraryDb, device: &str) {
    // What goes on it was changed before.
    pair_games(db, device, &NoDats).unwrap();
    let storage = db.device(device).unwrap().storages[0].id.clone();
    let others: Vec<String> = (2..=6).map(|n| format!("device-{n}")).collect();
    for (n, other) in others.iter().enumerate() {
        again(db, "devices", &[("id", other)], ("id", device), &[]);
        let card = format!("card-{n}");
        let moved = [
            ("id", card.as_str()),
            ("device_id", other),
            ("volume_id", &card),
        ];
        let none = ["coverly_id", "card_id"];
        again(db, "device_storages", &moved, ("id", &storage), &none);
        let prefix = format!("{n}-");
        again(
            db,
            "device_games",
            &[("id", &format!("+{prefix}")), ("storage_id", &card)],
            ("storage_id", &storage),
            &[],
        );
        let files = [("device_game_id", format!("+{prefix}"))];
        let files: Vec<_> = files.iter().map(|(c, v)| (*c, v.as_str())).collect();
        let of = "device_game_id IN (SELECT id FROM device_games WHERE storage_id = ?1)";
        copy_rows(db, "device_files", &files, of, &storage, &["id"]);
    }
    let table = overview(db).unwrap();
    assert_eq!(table.outdated, others);
    timed("compare five again", Duration::from_secs(60), || {
        for other in &others {
            pair_games(db, other, &NoDats).unwrap();
        }
    });
    let table = timed("all the devices", Duration::from_secs(20), || {
        overview(db).unwrap()
    });
    assert!(table.outdated.is_empty());
    assert_eq!((table.devices.len(), table.rows.len()), (6, GAMES));
    for d in &table.devices {
        assert_eq!(d.on.len(), GAMES);
    }
    let q = |only: Only, text: &str| OverviewQuery {
        only,
        text: text.into(),
        ..OverviewQuery::default()
    };
    for (what, query, total) in [
        ("first page", q(Only::All, ""), GAMES),
        ("search", q(Only::All, "game 0012"), 200),
        ("nowhere", q(Only::Nowhere, ""), 0),
        ("different", q(Only::Different, ""), 0),
        ("in one", q(Only::In(others[4].clone()), ""), GAMES),
    ] {
        let page = timed(
            &format!("all the devices, {what}"),
            Duration::from_secs(1),
            || table.page(&query, 0, 500),
        );
        assert_eq!(page.total, total);
    }
    for other in &others {
        db.forget_device(other).unwrap();
    }
}

/// The rows of `table` of `of`, with other values in `set`; `+x`: with `x`
/// before the one it has. `none`: empty ones.
fn again(db: &LibraryDb, table: &str, set: &[(&str, &str)], of: (&str, &str), none: &[&str]) {
    copy_rows(db, table, set, &format!("{} = ?1", of.0), of.1, none);
}

fn copy_rows(
    db: &LibraryDb,
    table: &str,
    set: &[(&str, &str)],
    of: &str,
    value: &str,
    none: &[&str],
) {
    let conn = db.conn();
    let mut info = conn
        .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .unwrap();
    let columns: Vec<String> = (info.query_map([], |r| r.get(0)).unwrap())
        .map(Result::unwrap)
        .collect();
    let values: Vec<String> = (columns.iter())
        .map(|c| match set.iter().find(|(name, _)| name == c) {
            _ if none.contains(&c.as_str()) => "NULL".into(),
            Some((_, v)) => match v.strip_prefix('+') {
                Some(v) => format!("'{v}' || {c}"),
                None => format!("'{v}'"),
            },
            None => c.clone(),
        })
        .collect();
    let sql = format!(
        "INSERT INTO {table} ({}) SELECT {} FROM {table} WHERE {of}",
        columns.join(", "),
        values.join(", ")
    );
    conn.execute(&sql, [value]).unwrap();
}

/// What copying the whole library to an empty card would write. The
/// device that is added for it is forgotten.
fn copying(
    db: &mut LibraryDb,
    systems: &SystemDb,
    fake: &FakeResolver,
    library: &Path,
    like: &NewDevice,
    forbidden: &ForbiddenDirs,
) {
    let empty = TempDir::new().unwrap();
    let card = empty.path().canonicalize().unwrap();
    fs::create_dir_all(card.join("ROMS")).unwrap();
    fake.mount(&card, "uuid:EMPTY");
    let new = NewDevice {
        place: check_place(db, fake, forbidden, &card).unwrap(),
        ..like.clone()
    };
    let device = db.add_device(&new, 1).unwrap();
    take_all(db, &device.id, true).unwrap();
    pair_games(db, &device.id, &NoDats).unwrap();
    let device = db.device(&device.id).unwrap();
    let root = db.roots(fake).unwrap()[0].id.clone();
    let roots = HashMap::from([(root, library.to_path_buf())]);
    let query = PlanQuery {
        systems,
        resolver: fake,
        roots: &roots,
        base: &RowsQuery::default(),
        art: None,
        cancel: &AtomicBool::new(false),
    };
    let plan = timed("the plan of a copy", Duration::from_secs(30), || {
        plan_sync(db, &device, &card, &query).unwrap()
    });
    assert_eq!((plan.games.len(), plan.left.len()), (GAMES, 0));
    assert_eq!(fs::read_dir(card.join("ROMS")).unwrap().count(), 0);
    db.forget_device(&device.id).unwrap();
}

/// What goes on the device, with an update and a DLC of each game: forty
/// thousand files, and an answer for each game. The library is as it was
/// after it.
fn choosing(db: &mut LibraryDb, device: &str) {
    let more = "INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, last_seen_at)
          SELECT id, root_id, rel_path || '/Updates/' || id || ' [v65536].bin', 'update', 1000, 1, 1
            FROM games;
        INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, last_seen_at)
          SELECT id, root_id, rel_path || '/DLC/' || id || '.bin', 'dlc', 2000, 1, 1 FROM games;";
    db.conn().execute_batch(more).unwrap();
    pair_games(db, device, &NoDats).unwrap();
    let offline = HashSet::new();
    let some = RowsQuery {
        text: "game 0".into(),
        limit: 200,
        ..RowsQuery::default()
    };
    let all = RowsQuery {
        limit: 200,
        ..RowsQuery::default()
    };
    let page = device_rows(db, device, &offline, &all).unwrap();
    assert_eq!((page.lacking, page.space.games), (GAMES, 0));
    panel(db, device, &page.stamp);
    let answer = GameAnswer {
        parts: vec![(ChoicePart::Dlc, Take::No)],
        ..GameAnswer::default()
    };
    let picked = timed("choose all of a filter", Duration::from_secs(9), || {
        let shown = Shown {
            query: &all,
            stamp: &page.stamp,
            except: &[],
        };
        pick_filter(db, device, &offline, shown, true, &answer).unwrap()
    });
    assert_eq!(picked.games, GAMES);
    let page = timed("open, all chosen", Duration::from_secs(4), || {
        device_rows(db, device, &offline, &all).unwrap()
    });
    assert_eq!((page.to_update, page.space.games), (GAMES, GAMES));
    timed("search, all chosen", Duration::from_secs(4), || {
        device_rows(db, device, &offline, &some).unwrap()
    });
    let ids: Vec<String> = (page.rows.iter())
        .filter_map(|r| Some(r.library.as_ref()?.id.clone()))
        .collect();
    timed("one tick and its space", Duration::from_secs(4), || {
        pick_games(
            db,
            device,
            &ids[..1],
            false,
            &GameAnswer::default(),
            &Followed::default(),
        )
        .unwrap();
        device_rows(db, device, &offline, &all).unwrap()
    });
    let rules = load_rules(db, device).unwrap();
    let systems: Vec<String> = (0..20).map(|n| format!("system {n}")).collect();
    let every = [
        "updates",
        "dlc",
        "demo",
        "mods",
        "cheats",
        "art",
        "extras:root",
    ];
    let every = every.map(|p| ChoicePart::parse(p).unwrap());
    timed("resolve every part", Duration::from_secs(2), || {
        let yes = (0..GAMES)
            .flat_map(|i| every.iter().map(move |p| (i, p)))
            .filter(|(i, p)| resolve(&rules, &systems[i % 20], &ids[i % 200], p).take != Take::No);
        assert!(yes.count() > GAMES);
    });
    // As in an ordinary library: one game of each twenty has an update.
    db.conn()
        .execute_batch(
            "DELETE FROM files WHERE role IN ('update', 'dlc') AND
               game_id NOT IN (SELECT id FROM games ORDER BY id LIMIT 600)",
        )
        .unwrap();
    timed("the same, 600 with updates", Duration::from_secs(4), || {
        device_rows(db, device, &offline, &some).unwrap()
    });
    let back = "DELETE FROM files WHERE role IN ('update', 'dlc');
        DELETE FROM device_picks; DELETE FROM device_rules;";
    db.conn().execute_batch(back).unwrap();
}

/// The panel of every game (B2b): what it is of, the space of what is said
/// there, and storing it. The choice is as it was after it.
fn panel(db: &mut LibraryDb, device: &str, stamp: &str) {
    let most = Duration::from_secs(9);
    let offline = HashSet::new();
    let base = RowsQuery::default();
    let shown = Shown {
        query: &base,
        stamp,
        except: &[],
    };
    let panel = timed("the panel of all", most, || {
        choice(db, device, &offline, &base, Which::Filter(shown)).unwrap()
    });
    assert_eq!(panel.games.len(), GAMES);
    let draft = Draft {
        games: panel.games.iter().map(|g| g.id.clone()).collect(),
        all: vec![(ChoicePart::Dlc, Take::No)],
        ..Draft::default()
    };
    let space = timed("the space of a draft", most, || {
        draft_space(db, device, &offline, &base, &draft).unwrap()
    });
    // The most that has to be compared: every other game goes already.
    let none = GameAnswer::default();
    pick_games(db, device, &draft.games, true, &none, &Followed::default()).unwrap();
    let one = Draft {
        games: draft.games[..1].to_vec(),
        // Each one lacks an update.
        all: vec![(ChoicePart::Updates, Take::No)],
        ..draft.clone()
    };
    let beyond = timed("the space of a draft, and all the others", most, || {
        draft_space(db, device, &offline, &base, &one).unwrap()
    });
    assert_eq!(beyond.others, GAMES - 1);
    db.conn().execute_batch("DELETE FROM device_picks").unwrap();
    let mut picked = timed("store a draft", most, || {
        take_draft(db, device, &base, &draft).unwrap()
    });
    timed("what will happen to them", most, || {
        outcome(db, device, &offline, &base, &mut picked).unwrap();
    });
    assert_eq!((picked.to_update, space.space.games), (GAMES, GAMES));
    let apart = Draft {
        own: (draft.games.iter())
            .map(|id| {
                let parts = vec![(ChoicePart::Dlc, Take::No)];
                let answer = GameAnswer {
                    parts,
                    ..GameAnswer::default()
                };
                (id.clone(), answer)
            })
            .collect(),
        ..draft.clone()
    };
    timed("store a draft, each one apart", most, || {
        take_draft(db, device, &base, &apart).unwrap()
    });
    let said = timed("what a device says, 12,000 apart", most, || {
        answers(db, device).unwrap()
    });
    assert_eq!(said.own.len(), GAMES);
    timed("the sheet of a game", most, || {
        on_device(db, device, &offline, &base, &draft.games[0]).unwrap()
    });
    timed("the space of the whole library", most, || {
        whole_space(db, device, &offline, &base).unwrap()
    });
    let back = "DELETE FROM device_picks; DELETE FROM device_rules;";
    db.conn().execute_batch(back).unwrap();
}

/// Three followed collections, one with a rule about art.
fn following(db: &mut LibraryDb, device: &str, art: impl Fn(&LibraryDb) -> Art) {
    let most = Duration::from_secs(20);
    let games: Vec<String> = (db.game_listings().unwrap().into_iter())
        .map(|g| g.id)
        .collect();
    let mut ids = Vec::new();
    for (name, half) in ["one", "two"].into_iter().zip(games.chunks(GAMES / 2)) {
        let new = NewCollection {
            name: name.into(),
            ..NewCollection::default()
        };
        let c = db.create_collection(new, 1).unwrap().0;
        db.add_members(&c.id, &half[..4000], 1).unwrap();
        ids.push(c.id);
    }
    let rule = r#"{"v":1,"all":[{"field":"art","in":["missing-cover"]}]}"#;
    let new = NewCollection {
        name: "three".into(),
        kind: Some(CollectionKind::Smart),
        rule_json: Some(rule.into()),
        ..NewCollection::default()
    };
    ids.push(db.create_collection(new, 1).unwrap().0.id);
    follow(db, device, &ids).unwrap();
    timed("whether tags or states changed", most, || {
        db.facts_mark().unwrap()
    });
    let art = timed("the art of the library", most, || art(db));
    let followed = timed("three collections", most, || {
        let all = followed_collections(db, device).unwrap();
        evaluate(db, &all, Some(&art)).unwrap()
    });
    let query = RowsQuery {
        followed,
        limit: 200,
        ..RowsQuery::default()
    };
    let page = timed("open, with them", most, || {
        device_rows(db, device, &HashSet::new(), &query).unwrap()
    });
    assert!(page.chosen >= 8000, "{}", page.chosen);
    follow(db, device, &[]).unwrap();
}

/// What the window promises: 4 MB at most, for the largest card.
#[test]
fn the_file_of_forty_thousand_games_fits_in_four_megabytes() {
    let mut mix = 0x9E37_79B9_u32;
    let mut next = move || {
        mix ^= mix << 13;
        mix ^= mix >> 17;
        mix ^= mix << 5;
        mix
    };
    let files: Vec<IndexEntry> = (0..40_000)
        .map(|i| {
            let system = TWENTY_SYSTEMS[i % TWENTY_SYSTEMS.len()];
            let word = |n: u32| {
                [
                    "Aurora", "Bright", "Copper", "Dragon", "Ember", "Forest", "Garden", "Harbor",
                    "Island", "Jungle", "Kingdom", "Lantern", "Meadow", "Night", "Orbit", "Planet",
                ][n as usize % 16]
            };
            let (a, b, c) = (word(next()), word(next()), word(next()));
            IndexEntry {
                path: format!("ROMS/{system}/{a} {b} - The {c} {i} (USA, Europe) (Rev 1).zip"),
                size: u64::from(next()),
                mtime_ns: 1_700_000_000_000_000_000 + i64::from(next()) * 1_000_000_000,
                day: 20_000,
                system: system.to_lowercase(),
                folder: None,
                items: vec![
                    Evidence::Listed {
                        crc32: next(),
                        size: u64::from(next()),
                    },
                    Evidence::Whole { yes: true },
                ],
            }
        })
        .collect();
    let id = CardId::random();
    let (index, _, left_out) = index_bytes(&id, None, &files);
    let identity = identity_bytes(&Identity {
        id,
        total: Some(512_000_000_000),
        fat32: Some(true),
        os: "windows".into(),
    });
    let all = 2 * index.len() + identity.len();
    eprintln!("40k games: {all} bytes, {left_out} left out");
    assert!(all < 4_000_000, "{all}");
}
