//! The devices in a copy of the library (devices spec V43): what goes, what
//! does not, and what is believed of a file that anybody may have written.

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use coverly_core::devices::card_file::WriteEnv;
use coverly_core::devices::card_format::{CardId, Identity};
use coverly_core::devices::card_store::{write_identity, DiskCard};
use coverly_core::devices::identity::{note_clones, resolve_storage, Answers, StorageMatch};
use coverly_core::devices::journal::{paused_job, DeviceJournal, DeviceTag};
use coverly_core::devices::kept::{confirm_answer, is_unconfirmed, undo_answer};
use coverly_core::devices::leave::{ask_to_write, WriteProof};
use coverly_core::devices::overview::{overview, Cell};
use coverly_core::devices::plan::{PlannedFile, PlannedGame};
use coverly_core::devices::read::read_storage;
use coverly_core::devices::resume::storage_of;
use coverly_core::devices::store::{DevicePatch, SystemPatch};
use coverly_core::devices::watch::StorageWatch;
use coverly_core::devices::{AskWhy, Device, DeviceError, DeviceStorage};
use coverly_core::library::collections::NewCollection;
use coverly_core::library::export::{
    apply_import, inspect, undo_import, ExportError, ExportParts, ImportPreview, Manifest,
};
use coverly_core::library::{new_id, ForbiddenDirs, LibraryDb};
use devices_fx::{copy_tree, noise, put, tree, T};
use library_fx::Fx;
use pair::Pair;
use sha1::{Digest, Sha1};

const DEVICES: ExportParts = ExportParts {
    art: false,
    devices: true,
};
const NO_DEVICES: ExportParts = ExportParts {
    art: false,
    devices: false,
};

/// `A` to `E` in the library; the card One has `A`, `B`, `C` and one more.
fn one() -> (Pair, Device) {
    let games: Vec<(String, Vec<u8>)> = (["A", "B", "C", "D", "E"].iter().enumerate())
        .map(|(i, g)| (format!("gba/{g}.gba"), noise(500 + i)))
        .collect();
    let all: Vec<(&str, &[u8])> = games.iter().map(|(r, b)| (&**r, &**b)).collect();
    let mut p = Pair::new(&all);
    for (rel, body) in &all[..3] {
        put(&p.path("One"), &format!("roms/{rel}"), body, T);
    }
    put(&p.path("One"), "roms/gba/Solo.gba", &noise(900), T);
    let d = p.compared("One");
    (p, d)
}

fn sql(db: &LibraryDb, text: &str) {
    db.conn().execute_batch(text).unwrap();
}

fn number(db: &LibraryDb, text: &str) -> i64 {
    db.conn().query_row(text, [], |r| r.get(0)).unwrap()
}

fn rows(db: &LibraryDb, table: &str) -> i64 {
    number(db, &format!("SELECT count(*) FROM {table}"))
}

fn now() -> i64 {
    coverly_core::time::now_unix()
}

fn export(f: &Fx, parts: ExportParts) -> PathBuf {
    let dir = f.base.join("Exports");
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join("x.coverly-library");
    f.db.export_to(&to, parts, &ForbiddenDirs::default(), &[], false)
        .unwrap()
        .path
}

fn entry(file: &Path, name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
    let mut out = Vec::new();
    zip.by_name(name).unwrap().read_to_end(&mut out).unwrap();
    out
}

fn manifest(file: &Path) -> Manifest {
    serde_json::from_slice(&entry(file, "manifest.json")).unwrap()
}

/// `file` as somebody else may have made it: `text` was run on its database,
/// and its manifest says that it has `devices`.
fn by_hand(f: &Fx, file: &Path, text: &str, devices: Option<u64>) -> PathBuf {
    let db = f.base.join("edited.sqlite3");
    std::fs::write(&db, entry(file, "library.sqlite3")).unwrap();
    let mut manifest = manifest(file);
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(&format!("PRAGMA foreign_keys = OFF; {text}"))
            .unwrap();
        let version = conn.pragma_query_value(None, "user_version", |r| r.get(0));
        manifest.schema = version.unwrap();
    }
    let db = std::fs::read(&db).unwrap();
    manifest.db_sha1 = Sha1::digest(&db)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    manifest.devices = devices;
    let out = f.base.join("edited.coverly-library");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&out).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in [
        ("manifest.json", serde_json::to_vec(&manifest).unwrap()),
        ("library.sqlite3", db),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap();
    out
}

fn look(f: &Fx, file: &Path, to: &Path) -> Result<ImportPreview, ExportError> {
    inspect(file, to, &f.fake, now())
}

/// The library of `file`, in a new folder.
fn import(f: &Fx, file: &Path, name: &str) -> LibraryDb {
    let to = f.base.join(name);
    let preview = look(f, file, &to).unwrap();
    apply_import(&to, &preview, &f.fake, &ForbiddenDirs::default(), now()).unwrap();
    LibraryDb::open(&to).unwrap()
}

/// The devices of `p` as they are after going to another library, which is
/// now the one of `p`.
fn moved(p: &mut Pair) {
    let file = export(&p.f, DEVICES);
    p.f.db = import(&p.f, &file, "New");
    p.answers = Answers::default();
}

fn storage(db: &LibraryDb) -> DeviceStorage {
    db.devices().unwrap().remove(0).storages.remove(0)
}

fn find(p: &Pair, id: &str) -> StorageMatch {
    resolve_storage(&p.f.db, &p.f.fake, id, &p.answers).unwrap()
}

/// Why it asks, where, and about how many.
fn asks(found: StorageMatch) -> (AskWhy, PathBuf, Vec<String>) {
    match found {
        StorageMatch::Ask(q) => (q.why, q.path, q.options),
        other => panic!("{other:?}"),
    }
}

fn has(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|w| w == what)
}

// ---------------------------------------------------------------- what goes

/// Everything that a row may say of a volume, a disk or a computer. The
/// numbers are texts once they are in the file.
const MARKS: &str = "UPDATE devices SET nickname = 'Consola-77';
  UPDATE device_storages SET volume_id = 'uuid:VOLUMEN-77', volume_serial = 0x51525354,
    volume_label = 'ETIQUETA-77', last_path = '/Volumes/PERSONAL-77', disk_total = 0x4A4B4C4D4E4F,
    disk_free = 0x4A4B4C4D4E50, cluster = 0x4A4B4C4D4E51, last_seen_at = 0x55565758595A,
    accepted_at = 0x55565758595B, said_json = '[\"Dicho-77\"]',
    card_index = '{\"no\":1,\"sha1\":\"INDICE-77\",\"from\":[]}', links_json = '[\"Enlace-77\"]',
    folders_json = '[\"Carpeta-77\"]';
  INSERT INTO device_left SELECT s.id, 'roms/Dejado-77', NULL, 'base', 1, 1, '', '', 1, 'j'
    FROM device_storages s;
  INSERT INTO device_templates SELECT '3f0c9f0e-1111-4222-8333-444455556666', id, 'Plantilla-77',
    '[]' FROM libraries;";

/// What is only of the computer that saw the card.
const NEVER: [&str; 11] = [
    "VOLUMEN-77",
    "QRST",
    "ETIQUETA-77",
    "PERSONAL-77",
    "JKLMN",
    "UVWXY",
    "Dicho-77",
    "INDICE-77",
    "Enlace-77",
    "Carpeta-77",
    "Dejado-77",
];

#[test]
fn nothing_of_a_volume_nor_of_the_computer_goes() {
    let (p, _) = one();
    sql(&p.f.db, MARKS);
    let here = std::fs::read(export(&p.f, NO_DEVICES)).unwrap();
    assert!(!has(&here, b"\"devices\""));
    for parts in [NO_DEVICES, DEVICES] {
        let file = export(&p.f, parts);
        let all = [
            entry(&file, "manifest.json"),
            entry(&file, "library.sqlite3"),
        ]
        .concat();
        for text in NEVER {
            assert!(!has(&all, text.as_bytes()), "{text} {parts:?}");
        }
        for text in ["Consola-77", "Plantilla-77", "Solo.gba"] {
            assert_eq!(has(&all, text.as_bytes()), parts.devices, "{text}");
        }
        assert_eq!(manifest(&file).devices, parts.devices.then_some(1));
    }
    // The marks are found when they are there: what was looked for is right.
    let live = p.f.base.join("live.sqlite3");
    sql(&p.f.db, &format!("VACUUM INTO '{}'", live.display()));
    let live = std::fs::read(live).unwrap();
    for text in NEVER {
        assert!(has(&live, text.as_bytes()), "{text}");
    }
}

/// The folder of a device that is on a disk of the computer is a path of the
/// computer, with the name of its user. The one inside a card is not.
#[test]
fn the_folder_of_a_device_on_the_computers_disk_does_not_go() {
    let (p, _) = one();
    let at = |last: &Path, rel: &str| {
        let text = "UPDATE device_storages SET last_path = ?1, rel_path = ?2";
        let last = last.to_str().unwrap();
        p.f.db.conn().execute(text, [last, rel]).unwrap();
        let file = export(&p.f, DEVICES);
        let db = entry(&file, "library.sqlite3");
        (has(&db, b"Ana-77"), has(&db, rel.as_bytes()))
    };
    let here = p.f.base.join("Ana-77").join("One");
    assert_eq!(at(&here, "Ana-77/One"), (false, false));
    // What is not known to be inside a card does not go either.
    assert_eq!(at(Path::new("/other/place"), "Ana-77/One"), (false, false));
    let card = Path::new("/elsewhere/CARD").join("Ana-77").join("ROMS");
    assert_eq!(at(&card, "Ana-77/ROMS"), (true, true));
    // It came in a file, which had only what goes.
    assert_eq!(at(Path::new(""), "Ana-77/ROMS"), (true, true));
}

/// A device that the user forgot stays in the free pages of the library.
#[test]
fn a_forgotten_device_is_in_no_file() {
    let (mut p, d) = one();
    sql(&p.f.db, MARKS);
    p.f.db.forget_device(&d.id).unwrap();
    for parts in [NO_DEVICES, DEVICES] {
        let file = export(&p.f, parts);
        let db = entry(&file, "library.sqlite3");
        for text in NEVER.iter().chain(&["Consola-77", "Solo.gba"]) {
            assert!(!has(&db, text.as_bytes()), "{text} {parts:?}");
        }
    }
}

#[test]
fn a_device_goes_with_its_games_and_its_choice() {
    let (mut p, d) = one();
    let games = library_fx::ids(&p.f, &["gba/A.gba", "gba/D.gba"]);
    let patch = DevicePatch {
        systems: vec![SystemPatch {
            system_id: "nes".into(),
            accepted: Some(false),
            folder: Some("FC".into()),
            ..SystemPatch::default()
        }],
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
    let new = NewCollection {
        name: "Verano".into(),
        games: games.clone(),
        ..NewCollection::default()
    };
    let followed = p.f.db.create_collection(new, 5).unwrap().0.id;
    let (device, card) = (&d.id, &d.storages[0].id);
    let id = CardId::random();
    sql(
        &p.f.db,
        &format!(
            "INSERT INTO device_picks (device_id, game_id, take) VALUES ('{device}', '{g}', 1);
             INSERT INTO device_rules (device_id, game_id, part, take)
               VALUES ('{device}', '{g}', 'dlc', 0);
             INSERT INTO device_item_rules VALUES ('{device}', '{g}', 'DLC/One.nsp', 1);
             INSERT INTO device_collections VALUES ('{device}', '{followed}');
             INSERT INTO device_held VALUES ('{card}', '{g}', 3);
             UPDATE devices SET take_all = 1, prefer_ra = 1;
             UPDATE device_storages SET card_id = '{id}', card_file = 'on';",
            g = games[1],
            id = id.as_str(),
        ),
    );
    sql(
        &p.f.db,
        "INSERT INTO device_templates
           SELECT '3f0c9f0e-1111-4222-8333-444455556666', id, 'Poca', '[]' FROM libraries;",
    );
    let same = [
        "SELECT * FROM devices",
        "SELECT id, device_id, rel_path, sample_json, last_read_at, paired_from, card_id, fat32,
           art_place, android FROM device_storages",
        "SELECT * FROM device_places",
        "SELECT * FROM device_systems",
        "SELECT * FROM device_games",
        "SELECT * FROM device_files",
        "SELECT * FROM device_held",
        "SELECT * FROM device_picks",
        "SELECT * FROM device_rules",
        "SELECT * FROM device_item_rules",
        "SELECT * FROM device_collections",
        "SELECT * FROM device_templates",
        "SELECT * FROM file_evidence",
    ];
    let dump = |db: &LibraryDb| -> Vec<Vec<String>> {
        let of = |text: &&str| {
            let mut query = db.conn().prepare(text).unwrap();
            let n = query.column_count();
            let rows = query.query_map([], |r| {
                let all: Vec<_> = (0..n)
                    .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
                    .collect();
                Ok(all.join("|"))
            });
            rows.unwrap().collect::<Result<Vec<_>, _>>().unwrap()
        };
        same.iter().map(of).collect()
    };
    let before = dump(&p.f.db);
    assert!(before.iter().all(|rows| !rows.is_empty()));
    let there = overview(&p.f.db).unwrap();
    moved(&mut p);
    assert_eq!(dump(&p.f.db), before);
    let s = storage(&p.f.db);
    assert_eq!(
        (&*s.volume_id, s.volume_weak, s.card_want.as_str()),
        ("", true, "ask")
    );
    // What was compared still holds. What is in the folders of no system is
    // not known there, so nothing is said not to be on it.
    let now = overview(&p.f.db).unwrap();
    assert_eq!(now.rows.len(), there.rows.len());
    for (then, now) in there.rows.iter().zip(&now.rows) {
        let cell = match then.cells[0] {
            Cell::NotThere => Cell::CompareAgain,
            cell => cell,
        };
        assert_eq!((&now.title, now.cells[0]), (&then.title, cell));
    }
    let same = now.rows.iter().filter(|l| l.cells[0] == Cell::Same);
    assert_eq!(same.count(), 3);
    assert!(there.rows.iter().any(|l| l.cells[0] == Cell::NotThere));
}

/// What was read after an answer may be of another card.
#[test]
fn a_card_that_waits_for_a_yes_goes_as_it_was() {
    let (mut p, d) = one();
    for rel in ["A", "B", "C", "Solo"] {
        std::fs::remove_file(p.path("One").join(format!("roms/gba/{rel}.gba"))).unwrap();
    }
    put(&p.path("One"), "roms/gba/Otra-77.gba", &noise(70), T);
    (p.answers).say(&p.f.fake, &p.path("One"), &storage(&p.f.db));
    p.read(&d);
    let id = &d.storages[0].id;
    assert!(is_unconfirmed(&p.f.db, id).unwrap());
    let file = export(&p.f, DEVICES);
    assert!(!has(&entry(&file, "library.sqlite3"), b"Otra-77"));
    // The library that is here still waits for it.
    assert!(is_unconfirmed(&p.f.db, id).unwrap());
    let new = import(&p.f, &file, "New");
    assert!(!is_unconfirmed(&new, id).unwrap());
    assert_eq!(new.device_game_count(&d.id).unwrap(), 4);
    assert_eq!(storage(&new).sample.len(), 4);

    // And if nobody can say how it was, as one that was never read.
    sql(
        &p.f.db,
        "UPDATE device_storages SET before_json = 'Roto-77'",
    );
    let file = export(&p.f, DEVICES);
    let new = import(&p.f, &file, "Other");
    assert_eq!(new.device_game_count(&d.id).unwrap(), 0);
    assert_eq!(storage(&new).last_read_at, None);
}

#[test]
fn the_size_counts_the_devices_only_when_they_go() {
    let (p, _) = one();
    let (with, without) = (
        p.f.db.export_size(DEVICES).unwrap(),
        p.f.db.export_size(NO_DEVICES).unwrap(),
    );
    assert!(with > without && without > 0, "{with} {without}");
}

// ------------------------------------------------- what an import believes

#[test]
fn devices_that_are_not_announced_are_taken_out() {
    let (p, _) = one();
    sql(&p.f.db, MARKS);
    let file = export(&p.f, DEVICES);
    // Nothing in the file says that one row hangs from another.
    let loose = "CREATE TABLE loose AS SELECT * FROM device_files; DROP TABLE device_files;
      ALTER TABLE loose RENAME TO device_files;
      UPDATE device_storages SET rel_path = '../../etc';";
    let out = by_hand(&p.f, &file, loose, None);
    let to = p.f.base.join("New");
    assert_eq!(look(&p.f, &out, &to).unwrap().devices, None);
    let new = import(&p.f, &out, "New");
    for table in [
        "devices",
        "device_storages",
        "device_places",
        "device_games",
        "device_files",
        "device_templates",
        "file_evidence",
    ] {
        assert_eq!(rows(&new, table), 0, "{table}");
    }
    assert_eq!(rows(&new, "games"), 5);
}

/// The file may say that its card is a known one, and was written on.
#[test]
fn an_import_takes_out_what_a_file_should_not_have() {
    let (mut p, _) = one();
    let file = export(&p.f, DEVICES);
    let text = MARKS.replace("UPDATE devices SET nickname = 'Consola-77';", "")
        + "UPDATE device_storages SET volume_weak = 0, card_file = 'on', before_json = '{}';";
    let out = by_hand(&p.f, &file, &text, Some(1));
    p.f.db = import(&p.f, &out, "New");
    let s = storage(&p.f.db);
    assert_eq!((&*s.volume_id, s.volume_weak), ("", true));
    assert_eq!((s.volume_serial, s.volume_label), (None, None));
    assert_eq!(s.last_path, PathBuf::new());
    assert_eq!((s.disk_total, s.disk_free, s.cluster), (None, None, None));
    assert_eq!((s.last_seen_at, s.accepted_at), (None, None));
    assert_eq!((s.card_want.as_str(), s.card_index), ("ask", None));
    assert_eq!((s.skipped_links, s.unknown_folders), (vec![], None));
    let json =
        "SELECT count(*) FROM device_storages WHERE before_json IS NULL AND said_json IS NULL";
    assert_eq!(number(&p.f.db, json), 1);
    assert_eq!(rows(&p.f.db, "device_left"), 0);
}

/// A row in each table, for what is checked of it.
const A_ROW_IN_EACH: &str = "
  INSERT INTO device_systems SELECT id, 'nes', 0, NULL, 'FC' FROM devices;
  INSERT OR REPLACE INTO device_picks (device_id, game_id, take)
    SELECT d.id, g.id, 1 FROM devices d, games g LIMIT 1;
  INSERT INTO device_rules (device_id, game_id, part, take)
    SELECT d.id, g.id, 'dlc', 0 FROM devices d, games g LIMIT 1;
  INSERT INTO device_item_rules SELECT d.id, g.id, 'DLC/One.nsp', 1 FROM devices d, games g LIMIT 1;
  INSERT INTO device_held SELECT s.id, g.id, 3 FROM device_storages s, games g LIMIT 1;
  INSERT INTO device_templates
    SELECT '3f0c9f0e-1111-4222-8333-444455556666', id, 'Poca', '[]' FROM libraries;";

/// The copy with a row in each table and then `text` is not taken, for `why`.
fn refused(p: &Pair, file: &Path, why: &str, text: &str) {
    let to = p.f.base.join("New");
    let out = by_hand(&p.f, file, &format!("{A_ROW_IN_EACH} {text}"), Some(1));
    let err = look(&p.f, &out, &to).err();
    let err = err.unwrap_or_else(|| panic!("it was taken: {text}"));
    assert_eq!(err.code(), "import-format", "{text}");
    assert!(err.to_string().contains(why), "{err}: {text}");
    let left = std::fs::read_dir(&to).map_or(0, |d| d.count());
    assert_eq!(left, 0, "{text}");
}

const LEAVES: &str = "a path leaves its device";

#[test]
fn a_path_that_leaves_its_device_refuses_the_file() {
    let (p, _) = one();
    let file = export(&p.f, DEVICES);
    let good = by_hand(&p.f, &file, A_ROW_IN_EACH, Some(1));
    look(&p.f, &good, &p.f.base.join("Good")).unwrap();
    for (table, column) in [
        ("device_storages", "rel_path"),
        ("device_places", "rel_path"),
        ("device_systems", "folder"),
        ("device_games", "rel_path"),
        ("device_files", "rel_path"),
        ("device_item_rules", "item"),
        ("file_evidence", "rel_path"),
    ] {
        for rel in ["../x", "a/../../x", "/etc", "a/./b"] {
            let text = format!(
                "UPDATE {table} SET {column} = '{rel}'
                 WHERE rowid = (SELECT max(rowid) FROM {table});"
            );
            refused(&p, &file, LEAVES, &text);
        }
    }
    for (table, column) in [("device_games", "rel_path"), ("device_systems", "folder")] {
        refused(
            &p,
            &file,
            LEAVES,
            &format!(
                "UPDATE {table} SET {column} = '' WHERE rowid = (SELECT max(rowid) FROM {table});"
            ),
        );
    }
    let sample = |rel: &str| {
        format!(
            "UPDATE device_storages SET sample_json =
               '[{{\"rel_path\":\"{rel}\",\"size\":1,\"mtime_ns\":1}}]';"
        )
    };
    refused(&p, &file, LEAVES, &sample("../../x"));
    refused(&p, &file, LEAVES, &sample("/etc/passwd"));
}

#[test]
fn a_row_that_is_not_as_coverly_writes_it_refuses_the_file() {
    let (p, _) = one();
    let file = export(&p.f, DEVICES);
    let long = vec![r#"{"rel_path":"a","size":1,"mtime_ns":1}"#; 65].join(",");
    let all_ids = "UPDATE devices SET id = '../x'; UPDATE device_storages SET device_id = '../x';
      UPDATE device_systems SET device_id = '../x'; UPDATE device_picks SET device_id = '../x';
      UPDATE device_rules SET device_id = '../x'; UPDATE device_item_rules SET device_id = '../x';";
    let id = "an id that is not Coverly's";
    let broken = "broken references";
    for (why, text) in [
        // They name folders, locks and journals.
        (id, all_ids),
        (
            id,
            "UPDATE device_storages SET id = 'x'; UPDATE device_games SET storage_id = 'x';
             UPDATE device_places SET storage_id = 'x'; UPDATE device_held SET storage_id = 'x';",
        ),
        (id, "UPDATE device_templates SET id = 'full';"),
        (id, "UPDATE device_storages SET card_id = '../x';"),
        // What hangs from nothing.
        (
            broken,
            "UPDATE device_storages SET device_id = '3f0c9f0e-1111-4222-8333-444455556666';",
        ),
        (broken, "UPDATE file_evidence SET root_id = 'x';"),
        (
            "has no card",
            "DELETE FROM device_storages; DELETE FROM device_places; DELETE FROM device_games;
             DELETE FROM device_files; DELETE FROM device_held;",
        ),
        // The same in a table that does not say what it hangs from.
        (
            "a device has broken references",
            "CREATE TABLE loose AS SELECT * FROM device_held; DROP TABLE device_held;
             ALTER TABLE loose RENAME TO device_held; UPDATE device_held SET game_id = 'x';",
        ),
        // Two with one id.
        (
            id,
            "CREATE TABLE loose AS SELECT * FROM device_templates; DROP TABLE device_templates;
             ALTER TABLE loose RENAME TO device_templates;
             INSERT INTO device_templates SELECT * FROM device_templates;",
        ),
        // What cannot be read as what it is.
        (
            "not one of its own",
            "UPDATE device_storages SET last_read_at = 'yesterday';",
        ),
        (
            "not one of its own",
            "UPDATE device_games SET title = x'00';",
        ),
        ("sample", "UPDATE device_storages SET sample_json = 'x';"),
        (
            "sample",
            &format!("UPDATE device_storages SET sample_json = '[{long}]';"),
        ),
        (
            "a name that cannot be one",
            "UPDATE devices SET nickname = 'a' || char(27) || '[2J';",
        ),
        (
            "a name that cannot be one",
            "UPDATE devices SET nickname = '';",
        ),
        // More of them than it says.
        (
            "not the manifest's",
            "INSERT INTO devices SELECT '3f0c9f0e-1111-4222-8333-444455556666', library_id, 9,
               'Two', icon, profile_id, 1, 0, 0 FROM devices;",
        ),
        (
            "too old to have devices",
            "ALTER TABLE device_storages DROP COLUMN folders_json; PRAGMA user_version = 13;",
        ),
    ] {
        refused(&p, &file, why, text);
    }
}

// --------------------------------------------------- which card it is, then

#[test]
fn an_imported_card_is_asked_about_until_the_user_says_it() {
    let (mut p, _) = one();
    let path = p.path("One");
    // Nothing changed on this computer, and it was sure of it.
    p.answers = Answers::default();
    let id = storage(&p.f.db).id;
    assert!(matches!(find(&p, &id), StorageMatch::Sure { .. }));
    let before = tree(&path);
    moved(&mut p);
    let question = (AskWhy::Imported, path.clone(), vec![id.clone()]);
    assert_eq!(asks(find(&p, &id)), question);
    let env = WriteEnv {
        resolver: &p.f.fake,
        answers: &p.answers,
        forbidden: &ForbiddenDirs::default(),
    };
    let asked = ask_to_write(&p.f.db, &id, &env).unwrap_err();
    assert!(matches!(asked, DeviceError::NeedsAnswer(_)));
    assert!(read_storage(&p.f.db, &id, &p.env(), &mut |_| {}).is_err());
    assert_eq!(tree(&path), before);
    // To be alone in the computer is no proof either.
    note_clones(&mut p.f.db, &p.f.fake).unwrap();
    assert_eq!(asks(find(&p, &id)), question);

    let s = storage(&p.f.db);
    p.answers.say(&p.f.fake, &path, &s);
    assert!(matches!(
        find(&p, &id),
        StorageMatch::Sure { answered: true, .. }
    ));
    let d = p.f.db.devices().unwrap().remove(0);
    p.read(&d);
    assert!(storage(&p.f.db).is_imported());
    // What was said is only of this time, until it is confirmed.
    p.answers = Answers::default();
    assert_eq!(asks(find(&p, &id)).0, AskWhy::Imported);
    p.answers.say(&p.f.fake, &path, &s);
    confirm_answer(&mut p.f.db, &id, Some((&p.f.fake, &path))).unwrap();
    assert_eq!(storage(&p.f.db).volume_id, "uuid:One");
    p.answers = Answers::default();
    let sure = StorageMatch::Sure {
        path,
        answered: false,
    };
    assert_eq!(find(&p, &id), sure);
}

/// Its own file says it on any other card.
#[test]
fn coverlys_file_does_not_say_it_either() {
    let (mut p, d) = one();
    let path = p.path("One");
    let id = CardId::random();
    let mut card = DiskCard::to_write(&path, StorageWatch::of(&p.f.fake, &path).unwrap());
    let identity = Identity {
        id: id.clone(),
        total: None,
        fat32: Some(false),
        os: std::env::consts::OS.into(),
    };
    write_identity(&mut card, &identity).unwrap();
    let text = format!("UPDATE device_storages SET card_id = '{}'", id.as_str());
    sql(&p.f.db, &text);
    moved(&mut p);
    let card = &d.storages[0].id;
    assert_eq!(asks(find(&p, card)).0, AskWhy::Imported);
    // Nor when none of its games is there.
    std::fs::remove_dir_all(path.join("roms")).unwrap();
    assert_eq!(asks(find(&p, card)).0, AskWhy::Imported);
}

#[test]
fn a_no_is_for_that_card_only() {
    let (mut p, d) = one();
    let (path, twin) = (p.path("One"), p.path("Twin"));
    copy_tree(&path, &twin);
    p.f.fake.mount(&twin, "uuid:TWIN");
    moved(&mut p);
    let id = &d.storages[0].id;
    let s = storage(&p.f.db);
    let (_, first, _) = asks(find(&p, id));
    p.answers.deny(&p.f.fake, &first, &s);
    let (why, second, _) = asks(find(&p, id));
    assert_eq!(why, AskWhy::Imported);
    assert_ne!(first, second);
    p.answers.deny(&p.f.fake, &second, &s);
    assert_eq!(find(&p, id), StorageMatch::Offline);
}

/// There is no volume to say that it is that card with other games, as there
/// was where it was added.
#[test]
fn an_imported_card_that_changed_is_asked_about_too() {
    let (mut p, d) = one();
    moved(&mut p);
    let (id, path) = (&d.storages[0].id, p.path("One"));
    std::fs::remove_file(path.join("roms/gba/Solo.gba")).unwrap();
    assert_eq!(asks(find(&p, id)).0, AskWhy::Imported);
    // Unless it is the card of another one.
    let twin = p.path("Twin");
    copy_tree(&path, &twin);
    put(&twin, "roms/gba/Otra.gba", &noise(70), T);
    let other = p.compared("Twin");
    std::fs::remove_dir_all(&path).unwrap();
    assert_eq!(find(&p, id), StorageMatch::Offline);
    p.answers = Answers::default();
    let found = find(&p, &other.storages[0].id);
    assert!(matches!(found, StorageMatch::Sure { .. }), "{found:?}");
}

/// Neither is known: the question names both.
#[test]
fn two_imported_cards_with_the_same_games_are_asked_about() {
    let (mut p, _) = one();
    copy_tree(&p.path("One"), &p.path("Two"));
    p.compared("Two");
    moved(&mut p);
    let ids: Vec<String> = (p.f.db.devices().unwrap().iter())
        .map(|d| d.storages[0].id.clone())
        .collect();
    for id in &ids {
        let (why, _, mut options) = asks(find(&p, id));
        options.sort();
        let mut all = ids.clone();
        all.sort();
        assert_eq!((why, options), (AskWhy::Imported, all));
    }
}

/// «It was not this one» leaves it as it came.
#[test]
fn an_answer_that_was_wrong_goes_back_to_the_question() {
    let (mut p, d) = one();
    moved(&mut p);
    let (id, path) = (&d.storages[0].id, p.path("One"));
    p.answers.say(&p.f.fake, &path, &storage(&p.f.db));
    p.read(&d);
    undo_answer(&mut p.f.db, id).unwrap();
    p.answers = Answers::default();
    assert_eq!(asks(find(&p, id)).0, AskWhy::Imported);
}

/// The yes may come before the card was read.
#[test]
fn the_yes_to_write_says_which_card_it_is() {
    let (mut p, d) = one();
    moved(&mut p);
    let (id, path) = (&d.storages[0].id, p.path("One"));
    p.answers.say(&p.f.fake, &path, &storage(&p.f.db));
    let forbidden = ForbiddenDirs::default();
    let env = WriteEnv {
        resolver: &p.f.fake,
        answers: &p.answers,
        forbidden: &forbidden,
    };
    let asked = ask_to_write(&p.f.db, id, &env).unwrap();
    assert_eq!(asked.proof(), WriteProof::Ask);
    asked.accept(&mut p.f.db, &env, true).unwrap();
    assert_eq!(storage(&p.f.db).volume_id, "uuid:One");
}

fn planned() -> PlannedGame {
    PlannedGame {
        in_list: None,
        of: Default::default(),
        game: "game".into(),
        title: "Game".into(),
        system: "gba".into(),
        files: vec![PlannedFile {
            root_id: "root".into(),
            from: "gba/D.gba".into(),
            to: "roms/gba/D.gba".into(),
            size: 10,
            mtime_ns: 1,
            entry: None,
        }],
        new_folder: None,
        renamed: None,
        warn: Vec::new(),
    }
}

/// On the computer that made the file the history is still there.
#[test]
fn a_job_halfway_finds_its_card_and_it_is_asked_about_first() {
    let (mut p, d) = one();
    let (id, path, data) = (&d.storages[0].id, p.path("One"), p.path("data"));
    let tag = DeviceTag::of(&p.f.db, id).unwrap();
    let job = DeviceJournal::begin(&path, &data, tag.clone(), None, &[planned()]).unwrap();
    let name = job.job().to_string();
    drop(job);
    let file = export(&p.f, DEVICES);
    for entry_name in ["manifest.json", "library.sqlite3"] {
        assert!(!has(&entry(&file, entry_name), name.as_bytes()));
    }
    p.f.db = import(&p.f, &file, "New");
    p.answers = Answers::default();
    assert_eq!(paused_job(&data, id).unwrap(), Some(name));
    assert_eq!(storage_of(&p.f.db, &tag).unwrap().1, *id);
    assert_eq!(asks(find(&p, id)).0, AskWhy::Imported);
}

/// Two that nobody knows the volume of are not one.
#[test]
fn no_volume_is_not_the_same_volume() {
    let (mut p, d) = one();
    moved(&mut p);
    let mut tag = DeviceTag::of(&p.f.db, &d.storages[0].id).unwrap();
    assert!(tag.volume_id.is_empty());
    (tag.storage, tag.device) = (new_id(), new_id());
    let found = storage_of(&p.f.db, &tag);
    assert!(matches!(found, Err(DeviceError::NotConnected)), "{found:?}");
}

// --------------------------------------------- the devices that were here

#[test]
fn the_ones_that_were_here_are_set_aside_and_come_back() {
    let (p, _) = one();
    let file = export(&p.f, DEVICES);
    // A library without games that has a device.
    let mut other = Pair::new(&[]);
    put(&other.path("Otra"), "roms/gba/Z.gba", &noise(40), T);
    other.compared("Otra");
    let to = other.f.base.join("db");
    let preview = look(&other.f, &file, &to).unwrap();
    assert_eq!((preview.devices, preview.devices_here), (Some(1), 1));
    drop(std::mem::replace(
        &mut other.f.db,
        LibraryDb::open(&other.f.base.join("none")).unwrap(),
    ));
    let forbidden = ForbiddenDirs::default();
    let done = apply_import(&to, &preview, &other.f.fake, &forbidden, now()).unwrap();
    let name = |dir: &Path| {
        let db = LibraryDb::open(dir).unwrap();
        db.devices().unwrap().remove(0).nickname
    };
    assert_eq!(name(&to), "One");
    undo_import(&to, &done.aside.unwrap(), now()).unwrap();
    assert_eq!(name(&to), "Otra");
    assert_eq!(
        storage(&LibraryDb::open(&to).unwrap()).volume_id,
        "uuid:Otra"
    );
}

#[test]
fn a_device_added_since_the_preview_is_not_set_aside_unsaid() {
    let (p, _) = one();
    let file = export(&p.f, NO_DEVICES);
    let mut other = Pair::new(&[]);
    let to = other.f.base.join("db");
    let preview = look(&other.f, &file, &to).unwrap();
    assert_eq!((preview.devices, preview.devices_here), (None, 0));
    other.add("Otra");
    let forbidden = ForbiddenDirs::default();
    let err = apply_import(&to, &preview, &other.f.fake, &forbidden, now()).unwrap_err();
    assert!(matches!(err, ExportError::Expired), "{err}");
    assert_eq!(other.f.db.devices().unwrap().len(), 1);
}
