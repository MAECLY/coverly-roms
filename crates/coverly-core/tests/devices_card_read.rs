//! What a card's own file saves the second computer, and what it cannot
//! make it believe (devices spec V46, V47).

#[path = "devices_fx/computer.rs"]
mod computer;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use computer::{games_in, opened, Computer, VOLUME};
use coverly_core::consoles::testing::ps3_sfo;
use coverly_core::devices::card_format::{CardId, IndexEntry};
use coverly_core::devices::card_store::{write_index, DiskCard, Written};
use coverly_core::devices::evidence::Evidence;
use coverly_core::devices::gather::{Again, PROBES};
use coverly_core::devices::identity::{Answers, StorageMatch};
use coverly_core::devices::kept::index_entries;
use coverly_core::devices::watch::StorageWatch;
use coverly_core::devices::{AskWhy, DeviceError, Lineage};
use devices_fx::{noise, put, set_date, tree, T};

const TODAY: i64 = 30_000;

fn rom(i: usize) -> String {
    format!("roms/gba/Game {i:03}.gba")
}

fn card(n: usize) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().canonicalize().unwrap().join("card");
    for i in 0..n {
        put(&path, &rom(i), &noise(300 + i), T);
    }
    std::fs::create_dir_all(path.join("roms")).unwrap();
    (tmp, path)
}

/// Writes these entries on the card, after `known`.
fn write(path: &Path, known: Option<&Lineage>, files: &[IndexEntry]) -> Lineage {
    let fake = coverly_core::volumes::testing::FakeResolver::new([(path, VOLUME)]);
    let mut store = DiskCard::to_write(path, StorageWatch::of(&fake, path).unwrap());
    let id = CardId::parse(&"7".repeat(32)).unwrap();
    match write_index(&mut store, &id, known, files, TODAY).unwrap() {
        Written::New { line, .. } => line,
        Written::Same => panic!("the same"),
    }
}

/// The card compared by a first computer, and what it says of it.
fn first(path: &Path) -> (Computer, Vec<IndexEntry>) {
    let mut c = Computer::with(path);
    c.compare();
    let entries = index_entries(&c.f.db, &c.storage).unwrap();
    (c, entries)
}

#[test]
fn a_second_computer_opens_the_probes_and_no_more() {
    let (_tmp, path) = card(200);
    for i in 0..10 {
        let cue = format!("FILE \"D{i}.bin\" BINARY\n");
        put(&path, &format!("roms/psx/D{i}.cue"), cue.as_bytes(), T);
        put(&path, &format!("roms/psx/D{i}.bin"), &noise(9_000 + i), T);
    }
    for i in 0..5 {
        let dir = format!("roms/ps3/G{i}/PS3_GAME");
        let sfo = ps3_sfo(&format!("BLES0000{i}"), "DG");
        put(&path, &format!("{dir}/PARAM.SFO"), &sfo, T);
        put(&path, &format!("{dir}/USRDIR/EBOOT.BIN"), &noise(50 + i), T);
    }
    let (one, entries) = first(&path);
    write(&path, None, &entries);
    let mut two = Computer::with(&path);
    let all = two.compare();
    assert_eq!(games_in(&all), PROBES, "{all:?}");
    let own: BTreeSet<&String> = all.iter().filter(|p| p.starts_with(".coverly")).collect();
    assert!(own.len() <= 3, "{own:?}");
    assert_eq!(two.statuses(), one.statuses());
    assert_eq!(two.statuses().len(), 215);
    assert_eq!(
        two.count("SELECT count(*) FROM device_files WHERE evidence_json IS NULL"),
        0
    );
    // A probe is read here; the rest is what the card says.
    let told = two.count("SELECT count(*) FROM device_files WHERE evidence_from = 'card'");
    let known = two.count("SELECT count(*) FROM device_files");
    assert_eq!(told, known - PROBES as i64);
}

#[test]
fn an_index_from_another_time_zone() {
    let (_tmp, path) = card(100);
    let (_, entries) = first(&path);
    write(&path, None, &entries);
    for i in 0..100 {
        set_date(&path.join(rom(i)), T + 5 * 3_600);
    }
    let mut two = Computer::with(&path);
    assert_eq!(games_in(&two.compare()), PROBES);
}

#[test]
fn an_index_that_lies_is_dropped_whole() {
    let (_tmp, path) = card(100);
    let (one, mut entries) = first(&path);
    for e in &mut entries {
        e.items = vec![Evidence::Prefix { crc32: 1 }];
    }
    write(&path, None, &entries);
    let mut two = Computer::with(&path);
    assert!(games_in(&two.compare()) >= 100);
    for i in 0..100 {
        let (known, from_card) = two.known(&rom(i)).unwrap();
        assert_eq!(known.items, one.known(&rom(i)).unwrap().0.items);
        assert!(!from_card);
    }
    // And it is not believed the next time either.
    assert_eq!(games_in(&two.compare()), PROBES);
}

/// A newer index says nothing of a file that this computer knows: it was
/// changed by the one that wrote it, whatever its date says.
#[test]
fn what_another_computer_did_not_confirm_is_read_again() {
    let (_tmp, path) = card(3);
    let (mut c, mut entries) = first(&path);
    let line = write(&path, None, &entries);
    c.compare();
    assert_eq!(c.stored().card_index, Some(line.clone()));
    entries.retain(|e| e.path != rom(1));
    entries[1].items = vec![Evidence::Prefix { crc32: 1 }];
    let line = write(&path, Some(&line), &entries);
    let systems = &c.systems;
    let env = coverly_core::devices::read::ReadEnv {
        resolver: &c.f.fake,
        systems,
        answers: &c.answers,
        cancel: &c.cancel,
    };
    let read =
        coverly_core::devices::read::read_storage(&c.f.db, &c.storage, &env, &mut |_| {}).unwrap();
    coverly_core::devices::kept::store_read(&mut c.f.db, &read, true, 3).unwrap();
    let known: Vec<bool> = (0..3).map(|i| c.known(&rom(i)).is_some()).collect();
    assert_eq!(known, [true, false, false]);
    assert_eq!(c.stored().card_index, Some(line));
}

#[test]
fn an_entry_of_another_system_is_not_taken() {
    let (_tmp, path) = card(3);
    let (_, mut entries) = first(&path);
    entries[0].system = "snes".into();
    entries[1].folder = Some("roms/gba".into());
    entries[2].size += 1;
    write(&path, None, &entries);
    let mut two = Computer::with(&path);
    assert_eq!(games_in(&two.compare()), 3);
}

#[test]
fn paths_of_the_index_open_nothing() {
    let (tmp, path) = card(3);
    put(tmp.path(), "out.gba", b"secret", T);
    put(&path, "DCIM/1.gba", b"photo", T);
    let (_, mut entries) = first(&path);
    for path in ["roms/gba/none.gba", "DCIM/1.gba"] {
        entries.push(IndexEntry {
            path: path.into(),
            ..entries[0].clone()
        });
    }
    write(&path, None, &entries);
    let mut two = Computer::with(&path);
    let all = two.compare();
    assert!(!all.iter().any(|p| p.contains("none") || p.contains("DCIM")));
    assert_eq!(two.count("SELECT count(*) FROM device_files"), 3);
}

#[test]
fn it_is_dropped_when_everything_is_read_again() {
    let (_tmp, path) = card(60);
    let (_, entries) = first(&path);
    write(&path, None, &entries);
    let mut two = Computer::with(&path);
    let all = opened(&path, || two.try_read(Again::All, 1).unwrap());
    assert_eq!(games_in(&all), 60);
    let told = two.count("SELECT count(*) FROM device_files WHERE evidence_from = 'card'");
    assert_eq!(told, 0);
}

#[test]
fn a_damaged_or_newer_file_only_reads_more() {
    for bytes in [&b"{\"coverly\":1,\"ca"[..], b"{\"coverly\":2}\n", b"hola"] {
        let (_tmp, path) = card(60);
        for name in ["card", "index-a", "index-b"] {
            put(&path, &format!(".coverly/{name}.coverly"), bytes, T);
        }
        let before = tree(&path);
        let mut c = Computer::with(&path);
        assert_eq!(games_in(&c.compare()), 60);
        assert_eq!(c.stored().card_id, None);
        assert_eq!(tree(&path), before);
    }
}

#[test]
fn an_index_waits_for_the_answer() {
    let (_tmp, path) = card(60);
    let (mut c, entries) = first(&path);
    let line = write(&path, None, &entries);
    c.compare();
    write(&path, Some(&line), &entries[..50]);
    c.f.fake.unmount(&path);
    c.f.fake.mount(&path, "uuid:ANOTHER");
    c.answers = Answers::default();
    match c.try_read(Again::Changed, 9) {
        Err(DeviceError::NeedsAnswer(q)) => assert_eq!(q.why, AskWhy::MaybeCopy),
        other => panic!("{other:?}"),
    }
    let storage = c.stored();
    c.answers.say(&c.f.fake, &path, &storage);
    assert!(matches!(
        c.find(),
        StorageMatch::Sure { answered: true, .. }
    ));
    // The ten that the newer index does not have, and the probes.
    assert_eq!(games_in(&c.compare()), PROBES + 10);
    assert_eq!(
        c.stored().card_index,
        Some(line),
        "not until it is confirmed"
    );
    // The index of the card of the answer is not taken twice.
    assert_eq!(games_in(&c.compare()), PROBES);
}

#[test]
fn reading_writes_nothing_on_the_card() {
    let (_tmp, path) = card(40);
    let (mut c, entries) = first(&path);
    let line = write(&path, None, &entries);
    c.compare();
    put(&path, &rom(3), &noise(77), T + 60);
    write(&path, Some(&line), &entries[..30]);
    let before = tree(&path);
    c.compare();
    Computer::with(&path).compare();
    assert_eq!(tree(&path), before);
}

/// Every byte of it was read by another computer and not by this one, so
/// a look at its first bytes does not make it this one's (spec V47).
#[test]
fn a_whole_checksum_of_another_computer_stays_its_own() {
    let (_tmp, path) = card(5);
    let (_, mut entries) = first(&path);
    let crc32 = crc32fast::hash(&noise(302));
    let full = |crc32| Evidence::Full { crc32, read_at: 0 };
    entries[2].items.push(full(crc32));
    // And one that is not even right.
    entries[3].items.push(full(77));
    write(&path, None, &entries);
    let mut two = Computer::with(&path);
    for _ in 0..3 {
        two.compare();
        assert!(!two.known(&rom(1)).unwrap().1);
        let (known, from_card) = two.known(&rom(2)).unwrap();
        assert!(from_card && known.items.contains(&full(crc32)));
        assert!(two.known(&rom(3)).unwrap().1);
    }
    // «Comprobar del todo» reads it here.
    let id: String = (two.f.db.conn())
        .query_row(
            "SELECT device_game_id FROM device_files WHERE rel_path = ?1",
            [rom(3)],
            |r| r.get(0),
        )
        .unwrap();
    let env = coverly_core::devices::read::ReadEnv {
        resolver: &two.f.fake,
        systems: &two.systems,
        answers: &two.answers,
        cancel: &two.cancel,
    };
    coverly_core::devices::pairs::check_files(&mut two.f.db, &id, &env, &mut |_, _| {}).unwrap();
    let (known, from_card) = two.known(&rom(3)).unwrap();
    let right = crc32fast::hash(&noise(303));
    assert!(!from_card);
    assert!(
        (known.items.iter()).any(|e| matches!(e, Evidence::Full { crc32, .. } if *crc32 == right))
    );
    assert!(!known.items.contains(&full(77)));
}
