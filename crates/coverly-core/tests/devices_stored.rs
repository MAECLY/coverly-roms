//! What stays of the last complete read (devices spec V7, V11).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use coverly_core::devices::card_format::CardId;
use coverly_core::devices::identity::Answers;
use coverly_core::devices::kept::{confirm_answer, restore_sure, store_read, undo_answer, Stored};
use coverly_core::devices::places::check_place;
use coverly_core::devices::read::{read_storage, DeviceRead, ReadEnv, ReadGame, TakenCard};
use coverly_core::devices::store::NewDevice;
use coverly_core::devices::{Device, DeviceError, Lineage, SampleFile};
use coverly_core::library::snapshot::{FileRole, GameKind, ScannedFile, ScannedGame};
use coverly_core::library::{ForbiddenDirs, LibraryDb, LibraryDbError};
use coverly_core::systems::SystemDb;
use devices_fx::files;
use library_fx::{fx, Fx};

fn device(f: &mut Fx) -> Device {
    let path = f.base.join("console");
    std::fs::create_dir_all(&path).unwrap();
    f.fake.mount(&path, "uuid:CONSOLE");
    let new = NewDevice {
        place: check_place(&f.db, &f.fake, &ForbiddenDirs::default(), &path).unwrap(),
        nickname: "Mi Anbernic".into(),
        icon: String::new(),
        profile_id: "batocera".into(),
        places: Vec::new(),
        systems: Vec::new(),
        apart_ok: false,
        is_copy: false,
        card_want: coverly_core::devices::CardWant::Ask,
    };
    f.db.add_device(&new, 1).unwrap()
}

fn game(system: &str, i: usize) -> ReadGame {
    let rel_path = format!("roms/{system}/Game {i:03}.rom");
    ReadGame {
        game: ScannedGame {
            system_id: system.into(),
            title: format!("Game {i:03}"),
            rel_path: rel_path.clone(),
            kind: GameKind::Base,
            region: None,
            version: None,
            title_id: None,
            content_key: None,
            version_group: None,
            files: vec![ScannedFile {
                rel_path,
                role: FileRole::Rom,
                size: 100,
                mtime_ns: 5,
                crc32: None,
                version: None,
            }],
        },
        odd_sheet: false,
    }
}

struct Kept {
    f: Fx,
    device: Device,
}

impl Kept {
    fn new() -> Kept {
        let mut f = fx();
        let device = device(&mut f);
        Kept { f, device }
    }

    fn storage(&self) -> &str {
        &self.device.storages[0].id
    }

    fn read(&self, games: Vec<ReadGame>, answered: bool) -> DeviceRead {
        DeviceRead {
            only: None,
            storage_id: self.storage().into(),
            path: PathBuf::from("/card"),
            answered,
            games,
            unknown_folders: Vec::new(),
            skipped_links: Vec::new(),
            space: None,
            fat32: None,
            cluster: None,
            art_place: None,
            android: false,
            at: 1,
            shift: Some(0),
            learned: BTreeMap::new(),
            card: None,
        }
    }

    /// Stores the first `n` games of `gba`.
    fn store(&mut self, n: usize, answered: bool, accept: bool) -> Stored {
        let games = (0..n).map(|i| game("gba", i)).collect();
        self.put(games, answered, accept)
    }

    fn put(&mut self, games: Vec<ReadGame>, answered: bool, accept: bool) -> Stored {
        let read = self.read(games, answered);
        store_read(&mut self.f.db, &read, accept, 2).unwrap()
    }

    fn count(&self, what: &str) -> i64 {
        let sql = format!("SELECT count(*) FROM device_games WHERE {what}");
        (self.f.db.conn())
            .query_row(&sql, [], |r| r.get(0))
            .unwrap()
    }

    fn way_back(&self) -> bool {
        let sql = "SELECT before_json IS NOT NULL FROM device_storages";
        self.f.db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn sample(&self) -> Vec<SampleFile> {
        self.f.db.device_storage(self.storage()).unwrap().sample
    }

    fn dump(&self) -> Vec<String> {
        dump(&self.f.db, "device_games", "rel_path")
            .into_iter()
            .chain(dump(&self.f.db, "device_files", "rel_path"))
            .collect()
    }
}

/// Every value of a table but the ids of `device_files`.
fn dump(db: &LibraryDb, table: &str, order: &str) -> Vec<String> {
    let sql = format!("SELECT * FROM {table} ORDER BY {order}");
    let mut q = db.conn().prepare(&sql).unwrap();
    let from = usize::from(table == "device_files");
    let n = q.column_count();
    q.query_map([], |r| {
        let values = (from..n).map(|i| format!("{:?}", r.get_ref(i).unwrap()));
        Ok(values.collect::<Vec<_>>().join(" "))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

#[test]
fn many_missing_asks_before_concluding() {
    let mut k = Kept::new();
    k.store(100, false, false);
    let asks = Stored::ManyMissing {
        missing: 21,
        before: 100,
    };
    assert_eq!(k.store(79, false, false), asks);
    assert_eq!(k.count("missing_since IS NOT NULL"), 0);
    let done = Stored::Done {
        games: 79,
        missing: 21,
    };
    assert_eq!(k.store(79, false, true), done);
    assert_eq!(k.count("missing_since IS NOT NULL"), 21);
    // They are not counted again.
    let done = Stored::Done {
        games: 79,
        missing: 0,
    };
    assert_eq!(k.store(79, false, false), done);
}

#[test]
fn few_missing_do_not_ask() {
    for (before, now) in [(100, 81), (12, 3)] {
        let mut k = Kept::new();
        k.store(before, false, false);
        let done = Stored::Done {
            games: now,
            missing: before - now,
        };
        assert_eq!(k.store(now, false, false), done);
    }
}

#[test]
fn a_whole_system_gone_asks() {
    let mut k = Kept::new();
    let psx: Vec<_> = (0..190).map(|i| game("psx", i)).collect();
    let mut all = psx.clone();
    all.extend((0..10).map(|i| game("gba", i)));
    k.put(all, false, false);
    let asks = Stored::ManyMissing {
        missing: 10,
        before: 200,
    };
    assert_eq!(k.put(psx, false, false), asks);
}

#[test]
fn an_answered_read_marks_nothing_as_missing() {
    let mut k = Kept::new();
    k.store(100, false, false);
    let sample = k.sample();
    let done = Stored::Done {
        games: 95,
        missing: 0,
    };
    assert_eq!(k.store(95, true, false), done);
    assert_eq!(k.count("missing_since IS NULL"), 95);
    assert_eq!(k.count("missing_since IS NOT NULL"), 0);
    assert!(k.way_back());
    assert_eq!(k.sample(), sample);
}

#[test]
fn it_was_not_this_card() {
    let mut k = Kept::new();
    k.store(20, false, false);
    k.store(18, false, false);
    let (rows, sample) = (k.dump(), k.sample());
    k.put((50..60).map(|i| game("psx", i)).collect(), true, false);
    // A second answer does not lose the way to the last sure one.
    k.put((70..75).map(|i| game("psx", i)).collect(), true, false);
    assert_ne!(k.dump(), rows);
    let id = k.storage().to_string();
    undo_answer(&mut k.f.db, &id).unwrap();
    assert_eq!((k.dump(), k.sample()), (rows, sample));
    assert!(!k.way_back());
}

#[test]
fn a_sure_read_drops_the_way_back() {
    let mut k = Kept::new();
    k.store(20, false, false);
    k.store(20, true, false);
    assert!(k.way_back());
    k.store(20, false, false);
    assert!(!k.way_back());
    // Confirmed, it is known by what it has now.
    k.store(12, true, false);
    let id = k.storage().to_string();
    assert_eq!(k.sample().len(), 20);
    confirm_answer(&mut k.f.db, &id, None).unwrap();
    assert!(!k.way_back());
    assert_eq!(k.sample().len(), 12);
    // The first read of a card has nothing before it.
    let mut k = Kept::new();
    k.store(20, true, false);
    assert!(!k.way_back());
    assert_eq!(k.sample().len(), 20);
}

/// The answer may have been right: what the user split since then stays, but
/// not what was said of files that this card does not have.
#[test]
fn a_sure_read_goes_back_and_keeps_what_the_user_said() {
    let mut k = Kept::new();
    k.store(20, false, false);
    let ids = |k: &Kept| {
        let mut q = (k.f.db.conn())
            .prepare("SELECT id FROM device_games ORDER BY rel_path")
            .unwrap();
        let ids = q.query_map([], |r| r.get::<_, String>(0)).unwrap();
        ids.map(Result::unwrap).collect::<Vec<_>>()
    };
    let before = ids(&k);
    let mut other = game("gba", 1);
    other.game.files[0].size += 1;
    k.put(vec![game("gba", 0), other, game("psx", 9)], true, false);
    let sql = "UPDATE device_games SET by_user = 1";
    assert_eq!(k.f.db.conn().execute(sql, []).unwrap(), 3);
    let done = Stored::Done {
        games: 20,
        missing: 0,
    };
    assert_eq!(k.store(20, false, false), done);
    assert!(!k.way_back());
    assert_eq!(ids(&k), before);
    assert_eq!(k.count("by_user = 1"), 1);
    assert_eq!(k.count("by_user = 1 AND title = 'Game 000'"), 1);
}

/// With the read that they are of, and not with a read of some folders.
#[test]
fn the_folders_of_no_system_stay_with_their_read() {
    let mut k = Kept::new();
    let put = |k: &mut Kept, folder: &str, answered: bool, only: bool| {
        let mut read = k.read((0..20).map(|i| game("gba", i)).collect(), answered);
        read.unknown_folders = vec![folder.to_string()];
        read.only = only.then(|| vec!["gba".to_string()]);
        store_read(&mut k.f.db, &read, false, 2).unwrap();
        (k.f.db.device_storage(k.storage()).unwrap()).unknown_folders
    };
    let of = |name: &str| Some(vec![name.to_string()]);
    assert_eq!(
        k.f.db.device_storage(k.storage()).unwrap().unknown_folders,
        None
    );
    assert_eq!(put(&mut k, "Mis juegos", false, false), of("Mis juegos"));
    assert_eq!(put(&mut k, "Partial", false, true), of("Mis juegos"));
    assert_eq!(put(&mut k, "Other card", true, false), of("Other card"));
    let id = k.storage().to_string();
    restore_sure(&mut k.f.db, &id).unwrap();
    let back = k.f.db.device_storage(&id).unwrap();
    assert_eq!(back.unknown_folders, of("Mis juegos"));
}

#[test]
fn the_sample_is_made_from_the_games() {
    let mut k = Kept::new();
    k.store(100, false, false);
    assert_eq!(k.sample().len(), 64);
    let mut disc = game("psx", 1);
    disc.game.files[0].rel_path = "roms/psx/a.cue".into();
    let mut track = disc.game.files[0].clone();
    track.rel_path = "roms/psx/a.bin".into();
    disc.game.files.push(track);
    k.put(vec![disc], false, true);
    let names: Vec<String> = k.sample().into_iter().map(|f| f.rel_path).collect();
    assert_eq!(names, ["roms/psx/a.bin"]);
}

#[test]
fn games_keep_their_id_and_first_date() {
    let mut k = Kept::new();
    k.store(3, false, false);
    let of = |k: &Kept| dump(&k.f.db, "device_games", "rel_path");
    let before = of(&k);
    let read = k.read((0..3).map(|i| game("gba", i)).collect(), false);
    store_read(&mut k.f.db, &read, false, 99).unwrap();
    assert_eq!(of(&k), before);
}

#[test]
fn a_read_is_one_transaction() {
    let mut k = Kept::new();
    let path: String = (k.f.db.conn())
        .query_row("SELECT file FROM pragma_database_list", [], |r| r.get(0))
        .unwrap();
    let lock = rusqlite::Connection::open(path).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    (k.f.db.conn())
        .busy_timeout(Duration::from_millis(50))
        .unwrap();
    let read = k.read((0..5).map(|i| game("gba", i)).collect(), false);
    let stored = store_read(&mut k.f.db, &read, false, 2);
    assert!(
        matches!(stored, Err(DeviceError::Db(LibraryDbError::Busy))),
        "{stored:?}"
    );
    lock.execute_batch("ROLLBACK").unwrap();
    assert_eq!(k.count("1"), 0);
}

#[test]
fn a_pair_made_by_hand_survives() {
    let mut k = Kept::new();
    k.store(2, false, false);
    library_fx::sync(
        &mut k.f,
        vec![library_fx::game("gba", "gba/a.gba", 1, 1)],
        1,
    );
    let id = library_fx::ids(&k.f, &["gba/a.gba"])[0].clone();
    (k.f.db.conn())
        .execute(
            "UPDATE device_games SET game_id = ?1, by_user = 1, relation = 'unsure'
             WHERE title = 'Game 000'",
            [&id],
        )
        .unwrap();
    k.store(2, false, false);
    let found: (String, bool) = (k.f.db.conn())
        .query_row(
            "SELECT game_id, by_user FROM device_games WHERE title = 'Game 000'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(found, (id, true));
}

#[test]
fn only_games_are_stored() {
    let mut f = fx();
    let path = f.base.join("console");
    files(
        &path,
        &[
            "DCIM/IMG_0001.jpg",
            "Documents/contrato.pdf",
            "ROMS/GBA/A.gba",
            "ROMS/GBA/A.sav",
            "ROMS/GBA/notas.txt",
        ],
    );
    let device = device(&mut f);
    let storage = &device.storages[0];
    f.db.conn()
        .execute("UPDATE device_places SET rel_path = 'ROMS'", [])
        .unwrap();
    let mut answers = Answers::default();
    answers.say(&f.fake, &path, storage);
    let systems = SystemDb::builtin();
    let env = ReadEnv {
        resolver: &f.fake,
        systems: &systems,
        answers: &answers,
        cancel: &AtomicBool::new(false),
    };
    let read = read_storage(&f.db, &storage.id, &env, &mut |_| {}).unwrap();
    store_read(&mut f.db, &read, false, 2).unwrap();
    let all: String = [
        ("devices", "id"),
        ("device_storages", "id"),
        ("device_places", "rel_path"),
        ("device_systems", "system_id"),
        ("device_games", "rel_path"),
        ("device_files", "rel_path"),
    ]
    .iter()
    .flat_map(|(table, order)| dump(&f.db, table, order))
    .collect();
    let text = |s: &str| {
        let bytes: Vec<String> = s.bytes().map(|b| b.to_string()).collect();
        all.contains(s) || all.contains(&bytes.join(", "))
    };
    assert!(text("A.gba"));
    for name in ["IMG_0001", "DCIM", "contrato", "A.sav", "notas"] {
        assert!(!text(name), "{name}");
    }
}

/// Who the card is, and which index it had, wait for the user too.
#[test]
fn it_was_not_this_card_gives_back_its_id_and_index() {
    let mut k = Kept::new();
    let taken = |no: u64| TakenCard {
        id: CardId::parse(&no.to_string().repeat(32)).unwrap(),
        line: Some(Lineage {
            no,
            sha1: no.to_string().repeat(40),
            from: Vec::new(),
        }),
        files: None,
    };
    let store = |k: &mut Kept, no: u64, answered: bool| {
        let read = DeviceRead {
            card: Some(taken(no)),
            ..k.read((0..5).map(|i| game("gba", i)).collect(), answered)
        };
        store_read(&mut k.f.db, &read, true, 2).unwrap();
        let s = k.f.db.device_storage(k.storage()).unwrap();
        (s.card_id.unwrap(), s.card_index.unwrap().no)
    };
    let own = ("1".repeat(32), 1);
    assert_eq!(store(&mut k, 1, true), own, "the first one says who it is");
    assert_eq!(store(&mut k, 2, true), own);
    let storage = k.storage().to_string();
    undo_answer(&mut k.f.db, &storage).unwrap();
    assert_eq!(store(&mut k, 3, true), own);
    confirm_answer(&mut k.f.db, &storage, None).unwrap();
    let s = k.f.db.device_storage(&storage).unwrap();
    assert_eq!(
        (s.card_id.unwrap(), s.card_index.unwrap().no),
        ("3".repeat(32), 3)
    );
    assert_eq!(store(&mut k, 4, false), ("4".repeat(32), 4));
}
