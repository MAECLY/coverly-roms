//! When Coverly writes its own file on a card, and what goes in it (devices
//! spec V10, V45, V46).

#[path = "devices_fx/computer.rs"]
mod computer;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use std::io::Read;
use std::path::{Path, PathBuf};

use computer::{games_in, Computer, VOLUME};
use coverly_core::devices::card_file::{look_at_card_file, CardState, How};
use coverly_core::devices::card_store::{peek, read_copies, CardFileError, DiskCard, Written};
use coverly_core::devices::evidence::Evidence;
use coverly_core::devices::gather::{Again, PROBES};
use coverly_core::devices::identity::StorageMatch;
use coverly_core::devices::kept::confirm_answer;
use coverly_core::devices::{CardWant, Lineage};
use devices_fx::{copy_tree, noise, put, tree, Entry, T};

const ANY_DAY: i64 = 1_000_000;

fn rom(i: usize) -> String {
    format!("roms/gba/Game {i:03}.gba")
}

fn card(n: usize) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().canonicalize().unwrap().join("PERSONAL-77/card");
    for i in 0..n {
        put(&path, &rom(i), &noise(300 + i), T);
    }
    std::fs::create_dir_all(path.join("roms")).unwrap();
    (tmp, path)
}

fn line(written: Result<Written, CardFileError>) -> Lineage {
    match written {
        Ok(Written::New { line, .. }) => line,
        other => panic!("{other:?}"),
    }
}

/// But for the folder of ours and the date of the root.
fn others(path: &Path) -> std::collections::BTreeMap<String, Entry> {
    let mut all = tree(path);
    all.retain(|k, _| !k.is_empty() && !k.starts_with(".coverly"));
    all
}

fn index(path: &Path) -> coverly_core::devices::card_format::CardIndex {
    let copies = read_copies(&DiskCard::to_read(path), None, ANY_DAY);
    copies.newest.unwrap().1
}

fn id(path: &Path) -> String {
    peek(path).id.unwrap().as_str().to_string()
}

#[test]
fn the_first_file_has_every_game_that_was_read() {
    let (_tmp, path) = card(5);
    let mut c = Computer::with(&path);
    c.compare();
    let before = others(&path);
    let line = line(c.update(How::Create));
    let index = index(&path);
    let paths: Vec<&str> = index.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, (0..5).map(rom).collect::<Vec<_>>());
    assert_eq!(
        index.files[2].items,
        [Evidence::Prefix {
            crc32: crc32fast::hash(&noise(302))
        }]
    );
    assert_eq!(others(&path), before);
    let s = c.stored();
    assert_eq!((s.card_id, s.card_index), (Some(id(&path)), Some(line)));
    let look = look_at_card_file(&path, &c.stored());
    assert_eq!(look.state, CardState::Ok);
    assert!(look.bytes > 300 && look.written_at.unwrap() > T as i64);
    // The same again writes nothing.
    c.compare();
    let before = tree(&path);
    assert_eq!(c.update(How::Update), Ok(Written::Same));
    assert_eq!(tree(&path), before);
}

#[test]
fn nothing_of_the_person_is_in_it() {
    let (_tmp, path) = card(3);
    let cue = b"FILE \"C:\\Users\\PERSONAL-77\\x.bin\" BINARY\n";
    put(&path, "roms/psx/Odd.cue", cue, T);
    put(&path, "roms/psx/Odd.bin", &noise(5_000), T);
    put(&path, "roms/ps3/G/PS3_GAME/USRDIR/EBOOT.BIN", b"x", T);
    put(&path, "roms/ps3/G/LICENCE-77.rap", b"licence", T);
    put(&path, "roms/gba/SAVE-77.sav", b"save", T);
    put(&path, "DCIM/PHOTO-77.jpg", b"photo", T);
    let mut c = Computer::with(&path);
    (c.f.db.conn())
        .execute("UPDATE libraries SET name = 'Biblioteca-77'", [])
        .unwrap();
    c.compare();
    let (at, day) = (c.known(&rom(0)).unwrap().0.at, 86_400);
    c.update(How::Create).unwrap();
    let mut text = String::new();
    for name in ["card", "index-a"] {
        let bytes = std::fs::read(path.join(format!(".coverly/{name}.coverly"))).unwrap();
        let cut = bytes.iter().position(|b| *b == b'\n').unwrap() + 1;
        text.push_str(&String::from_utf8_lossy(&bytes));
        let body = flate2::read::ZlibDecoder::new(&bytes[cut..]).read_to_string(&mut text);
        assert_eq!(body.is_ok(), name != "card");
    }
    assert!(text.contains("Game 001.gba") && text.contains("Odd.bin"));
    // Every name put there ends so, and no id or checksum does.
    assert!(!text.contains("-77"), "{text}");
    assert!(!text.contains(&at.to_string()) || at % day == 0);
    assert!(text.contains(&format!("\"d\":{}", at / day)));
}

#[test]
fn no_wish_no_write() {
    let (_tmp, path) = card(3);
    let mut c = Computer::with(&path);
    c.compare();
    let before = tree(&path);
    for want in [CardWant::Ask, CardWant::Off] {
        c.f.db.set_card_want(&c.storage, want).unwrap();
        for how in [How::Update, How::Create] {
            assert_eq!(c.update(how), Err(CardFileError::Off));
        }
    }
    assert_eq!(tree(&path), before);
}

#[test]
fn an_unconfirmed_answer_does_not_write() {
    let (_tmp, path) = card(20);
    let mut c = Computer::with(&path);
    c.compare();
    c.unplug();
    c.f.fake.mount(&path, "uuid:ANOTHER");
    let before = tree(&path);
    assert_eq!(c.update(How::Create), Err(CardFileError::Unconfirmed));
    let storage = c.stored();
    c.answers.say(&c.f.fake, &path, &storage);
    c.compare();
    assert_eq!(c.update(How::Create), Err(CardFileError::Unconfirmed));
    c.answers.confirm(&c.f.fake, &path, &storage);
    assert_eq!(c.update(How::Create), Err(CardFileError::Unconfirmed));
    assert_eq!(tree(&path), before);
    confirm_answer(&mut c.f.db, &storage.id, Some((&c.f.fake, &path))).unwrap();
    line(c.update(How::Create));
}

#[test]
fn a_file_the_user_deleted_does_not_come_back() {
    let (_tmp, path) = card(3);
    let mut c = Computer::with(&path);
    c.compare();
    let one = line(c.update(How::Create));
    let was = id(&path);
    std::fs::remove_dir_all(path.join(".coverly")).unwrap();
    c.compare();
    assert_eq!(c.update(How::Update), Err(CardFileError::Gone));
    let look = look_at_card_file(&path, &c.stored());
    assert_eq!((look.state, look.bytes), (CardState::Gone, 0));
    let two = line(c.update(How::Create));
    assert_eq!((id(&path), two.no), (was, 2));
    assert!(two.comes_from(&one));
}

#[test]
fn a_copy_gets_its_own_id() {
    let (_tmp, a) = card(20);
    let mut c = Computer::with(&a);
    c.compare();
    line(c.update(How::Create));
    let was = id(&a);
    let b = a.with_file_name("copy");
    copy_tree(&a, &b);
    c.unplug();
    c.f.fake.mount(&b, VOLUME);
    let first = (c.path.clone(), c.device.clone(), c.storage.clone());
    (c.device, c.storage) = c.add(&b, "La copia", true);
    c.path = b.clone();
    let added = c.stored();
    c.answers.confirm(&c.f.fake, &b, &added);
    c.compare();
    assert_eq!(line(c.update(How::Create)).no, 1);
    assert_ne!(id(&b), was);
    assert_eq!(index(&b).head.card.as_str(), id(&b));
    assert_eq!(id(&a), was);
    // With either one connected, it is known.
    c.unplug();
    c.f.fake.mount(&b, VOLUME);
    assert_eq!(
        c.find(),
        StorageMatch::Sure {
            path: b.clone(),
            answered: false
        }
    );
    c.unplug();
    (c.path, c.device, c.storage) = first;
    c.f.fake.mount(&a, VOLUME);
    assert_eq!(
        c.find(),
        StorageMatch::Sure {
            path: a.clone(),
            answered: false
        }
    );
}

#[test]
fn the_file_of_another_computer_is_kept() {
    let (_tmp, path) = card(20);
    let mut one = Computer::with(&path);
    one.compare();
    let first = line(one.update(How::Create));
    let was = id(&path);
    put(&path, &rom(50), &noise(77), T + 60);
    let mut two = Computer::with(&path);
    two.compare();
    let second = line(two.update(How::Create));
    assert_eq!((id(&path), second.no), (was, 2));
    assert!(second.comes_from(&first));
}

#[test]
fn an_index_that_was_not_read_is_not_written_over() {
    let (_tmp, path) = card(20);
    let mut one = Computer::with(&path);
    one.compare();
    line(one.update(How::Create));
    let mut two = Computer::with(&path);
    two.compare();
    put(&path, &rom(50), &noise(77), T + 60);
    one.compare();
    line(one.update(How::Update));
    let before = tree(&path);
    assert_eq!(two.update(How::Create), Err(CardFileError::Moved));
    assert_eq!(tree(&path), before);
}

#[test]
fn two_computers_take_turns() {
    let (_tmp, path) = card(60);
    let mut computers = [Computer::with(&path), Computer::with(&path)];
    for turn in 0..6 {
        let c = &mut computers[turn % 2];
        if turn > 1 {
            c.f.fake.mount(&path, VOLUME);
            let found = c.find();
            assert!(
                matches!(
                    found,
                    StorageMatch::Sure {
                        answered: false,
                        ..
                    }
                ),
                "{turn}: {found:?}"
            );
        }
        put(&path, &rom(100 + turn), &noise(900 + turn), T + turn as u64);
        let opened = games_in(&c.compare());
        // The first of all reads everything.
        assert!(turn == 0 || opened <= PROBES + 1, "{turn}: {opened}");
        assert_eq!(line(c.update(How::Update)).no, turn as u64 + 1);
        c.unplug();
    }
}

#[test]
fn made_again_the_other_computer_still_knows_it() {
    let (_tmp, path) = card(20);
    let mut one = Computer::with(&path);
    one.compare();
    line(one.update(How::Create));
    let mut two = Computer::with(&path);
    two.compare();
    two.unplug();
    assert_eq!(one.delete_file(), Ok(true));
    assert_eq!(one.stored().card_want, CardWant::Off);
    one.f.db.set_card_want(&one.storage, CardWant::On).unwrap();
    one.compare();
    line(one.update(How::Create));
    two.f.fake.mount(&path, VOLUME);
    assert_eq!(
        two.find(),
        StorageMatch::Sure {
            path: path.clone(),
            answered: false
        }
    );
}

#[test]
fn a_failure_changes_nothing_stored() {
    let (_tmp, path) = card(20);
    let mut c = Computer::with(&path);
    c.compare();
    line(c.update(How::Create));
    let before = c.stored();
    put(&path, &rom(50), &noise(77), T + 60);
    c.compare();
    let files = tree(&path);
    let total = coverly_core::volumes::disk_space(&path).unwrap().total;
    c.f.fake.set_space(VOLUME, total, 1);
    assert_eq!(c.update(How::Update), Err(CardFileError::Full));
    assert_eq!(tree(&path), files);
    assert_eq!(c.stored().card_index, before.card_index);
    assert_eq!(games_in(&c.compare()), 21);
    c.f.fake.set_space(VOLUME, total, 10_000_000);
    line(c.update(How::Update));
}

#[test]
fn deleting_goes_through_the_gate_too() {
    let (_tmp, path) = card(20);
    let before = others(&path);
    let mut c = Computer::with(&path);
    c.compare();
    line(c.update(How::Create));
    // Another card, with a file of its own, at the same path.
    let away = path.with_file_name("away");
    std::fs::rename(&path, &away).unwrap();
    copy_tree(&away.join(".coverly"), &path.join(".coverly"));
    put(&path, "roms/gba/Other.gba", b"other", T);
    c.unplug();
    c.f.fake.mount(&path, "uuid:ANOTHER");
    let there = tree(&path);
    assert_eq!(c.delete_file(), Err(CardFileError::Unconfirmed));
    std::fs::remove_dir_all(path.join(".coverly")).unwrap();
    assert_eq!(c.delete_file(), Err(CardFileError::Left));
    assert_ne!(tree(&path), there);
    std::fs::remove_dir_all(&path).unwrap();
    std::fs::rename(&away, &path).unwrap();
    c.unplug();
    c.f.fake.mount(&path, VOLUME);
    assert_eq!(c.delete_file(), Ok(true));
    assert!(!path.join(".coverly").exists());
    assert_eq!(others(&path), before);
}

#[test]
fn a_newer_or_foreign_file_stops_it() {
    for (bytes, why) in [
        (&b"{\"coverly\":2}\n"[..], CardFileError::Newer),
        (b"hola", CardFileError::Foreign),
    ] {
        let (_tmp, path) = card(3);
        put(&path, ".coverly/card.coverly", bytes, T);
        let mut c = Computer::with(&path);
        c.compare();
        let before = tree(&path);
        assert_eq!(c.update(How::Create), Err(why));
        assert_eq!(c.delete_file(), Err(why));
        assert_eq!(tree(&path), before);
    }
}

#[test]
fn a_boot_partition_or_a_library_gets_none() {
    let (_tmp, path) = card(3);
    let mut c = Computer::with(&path);
    c.compare();
    put(&path, "knulli-boot.conf", b"", T);
    let before = tree(&path);
    assert_eq!(c.update(How::Create), Err(CardFileError::NotAllowed));
    assert_eq!(tree(&path), before);
    std::fs::remove_file(path.join("knulli-boot.conf")).unwrap();
    (c.f.db.conn())
        .execute(
            "UPDATE roots SET volume_id = ?1, volume_weak = 0, rel_path = 'roms'",
            [VOLUME],
        )
        .unwrap();
    assert_eq!(c.update(How::Create), Err(CardFileError::NotAllowed));
    assert!(!path.join(".coverly").exists());
}

#[test]
fn a_doubtful_file_is_not_told() {
    let (_tmp, path) = card(4);
    std::fs::write(path.join(rom(0)), noise(300)).unwrap();
    let mut c = Computer::with(&path);
    c.try_read(Again::Changed, 1).unwrap();
    c.update(How::Create).unwrap();
    let files = index(&path).files;
    assert_eq!(
        files.iter().map(|f| f.path.clone()).collect::<Vec<_>>(),
        [rom(1), rom(2), rom(3)]
    );
}

/// Two cards with the same games: the one that is connected is not the
/// known one, and it is added. All of it while it stays connected.
#[test]
fn another_card_keeps_its_file_while_it_is_connected() {
    for is_copy in [false, true] {
        let (_tmp, a) = card(20);
        let mut c = Computer::with(&a);
        c.compare();
        line(c.update(How::Create));
        let b = a.with_file_name("other");
        copy_tree(&a, &b);
        if !is_copy {
            std::fs::remove_dir_all(b.join(".coverly")).unwrap();
        }
        c.unplug();
        c.f.fake.mount(&b, "uuid:ANOTHER");
        let first = c.stored();
        c.answers.deny(&c.f.fake, &b, &first);
        (c.device, c.storage) = c.add(&b, "La otra", is_copy);
        c.path = b.clone();
        let added = c.stored();
        c.answers.confirm(&c.f.fake, &b, &added);
        c.compare();
        line(c.update(How::Create));
        // Later, still connected.
        std::fs::remove_file(b.join(rom(3))).unwrap();
        put(&b, &rom(50), &noise(77), T + 60);
        c.compare();
        assert_eq!(
            c.count("SELECT count(*) FROM device_games WHERE missing_since > 0"),
            1
        );
        line(c.update(How::Update));
        assert_eq!(c.delete_file(), Ok(true));
    }
}

/// Known by elimination: the other one was denied, and nobody said yes.
#[test]
fn a_card_left_by_a_no_can_be_confirmed() {
    let (_tmp, a) = card(20);
    let mut c = Computer::with(&a);
    c.compare();
    let b = a.with_file_name("other");
    copy_tree(&a, &b);
    let first = c.stored();
    c.unplug();
    c.f.fake.mount(&b, "uuid:ANOTHER");
    (c.device, c.storage) = c.add(&b, "La otra", false);
    c.path = b.clone();
    c.compare();
    c.unplug();
    c.f.fake.mount(&b, VOLUME);
    c.answers.deny(&c.f.fake, &b, &first);
    let second = c.stored();
    if !matches!(c.find(), StorageMatch::Sure { .. }) {
        c.answers.say(&c.f.fake, &b, &second);
    }
    c.compare();
    let before = tree(&b);
    assert_eq!(c.update(How::Create), Err(CardFileError::Unconfirmed));
    assert_eq!(tree(&b), before);
    confirm_answer(&mut c.f.db, &second.id, Some((&c.f.fake, &b))).unwrap();
    c.answers.confirm(&c.f.fake, &b, &second);
    line(c.update(How::Create));
    c.compare();
    line_or_same(c.update(How::Update));
}

fn line_or_same(written: Result<Written, CardFileError>) {
    assert!(written.is_ok(), "{written:?}");
}
