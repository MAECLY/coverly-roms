//! Who may be written on (devices spec V7, V8): what the user said of a card
//! lets it be read, and no more.

#[path = "devices_fx/computer.rs"]
mod computer;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use std::path::{Path, PathBuf};

use computer::{Computer, VOLUME};
use coverly_core::devices::card_file::{How, WriteEnv};
use coverly_core::devices::identity::{note_clones, StorageMatch};
use coverly_core::devices::leave::{ask_to_write, Asked, WriteLeave, WriteProof};
use coverly_core::devices::{CardWant, DeviceError, NotAllowedWhy};
use coverly_core::library::ForbiddenDirs;
use devices_fx::{copy_tree, noise, put, tree, T};
use tempfile::TempDir;

/// `n` games of a maker, and `own` of the user's, on a new card.
fn card(n: usize, own: usize) -> (TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().canonicalize().unwrap().join("CONSOLE");
    for i in 0..n {
        put(
            &path,
            &format!("roms/gba/Stock {i:02}.gba"),
            &noise(300 + i),
            T,
        );
    }
    for i in 0..own {
        put(
            &path,
            &format!("roms/gba/Zelda {i}.gba"),
            &noise(900 + i),
            T,
        );
    }
    (tmp, path)
}

fn ask(c: &Computer) -> Result<Asked, DeviceError> {
    let env = WriteEnv {
        resolver: &c.f.fake,
        answers: &c.answers,
        forbidden: &ForbiddenDirs::default(),
    };
    ask_to_write(&c.f.db, &c.storage, &env)
}

fn accept(c: &mut Computer, asked: Asked, yes: bool) -> Result<WriteLeave, DeviceError> {
    let env = WriteEnv {
        resolver: &c.f.fake,
        answers: &c.answers,
        forbidden: &ForbiddenDirs::default(),
    };
    asked.accept(&mut c.f.db, &env, yes)
}

fn proof(c: &Computer) -> WriteProof {
    ask(c).unwrap().proof()
}

fn yes(c: &mut Computer) -> WriteLeave {
    let asked = ask(c).unwrap();
    accept(c, asked, true).unwrap()
}

/// A card that was read, copied to once, and has Coverly's file.
fn used() -> (TempDir, Computer) {
    let (tmp, path) = card(20, 0);
    let mut c = Computer::with(&path);
    c.compare();
    c.update(How::Create).unwrap();
    yes(&mut c);
    (tmp, c)
}

/// Another card from the same box, in the place of the first one.
fn swap(path: &Path, other: &Path) {
    std::fs::rename(path, path.with_file_name("away")).unwrap();
    std::fs::rename(other, path).unwrap();
}

fn is_ask_again(r: &Result<WriteLeave, DeviceError>) -> bool {
    matches!(r, Err(DeviceError::AskAgain))
}

#[test]
fn the_first_copy_is_always_asked() {
    let (_tmp, path) = card(20, 0);
    let mut c = Computer::with(&path);
    c.compare();
    c.update(How::Create).unwrap();
    let known = StorageMatch::Sure {
        path,
        answered: false,
    };
    assert_eq!(c.find(), known);
    let asked = ask(&c).unwrap();
    assert_eq!(asked.proof(), WriteProof::Ask);
    let refused = accept(&mut c, asked, false);
    assert!(is_ask_again(&refused), "{refused:?}");
    assert_eq!(c.stored().accepted_at, None);
    yes(&mut c);
    assert!(c.stored().accepted_at.is_some());
}

#[test]
fn a_known_card_with_its_file_is_proof() {
    let (_tmp, mut c) = used();
    let asked = ask(&c).unwrap();
    assert_eq!(asked.proof(), WriteProof::Proven);
    let leave = accept(&mut c, asked, false).unwrap();
    assert_eq!((leave.path(), leave.storage()), (&*c.path, &*c.storage));
}

/// The volume id and every game are the same: only the file is not.
#[test]
fn two_factory_cards_are_told_apart_by_the_file() {
    let (_tmp, path) = card(20, 0);
    let twin = path.with_file_name("twin");
    copy_tree(&path, &twin);
    let mut c = Computer::with(&path);
    c.compare();
    yes(&mut c);
    // Without the file nothing tells them apart, and it is asked.
    assert_eq!(proof(&c), WriteProof::Ask);
    c.update(How::Create).unwrap();
    assert_eq!(proof(&c), WriteProof::Proven);
    c.unplug();
    swap(&path, &twin);
    c.f.fake.mount(&path, VOLUME);
    let known = StorageMatch::Sure {
        path: path.clone(),
        answered: false,
    };
    assert_eq!(c.find(), known);
    assert_eq!(proof(&c), WriteProof::Ask);

    // And the twin with a file of its own, of another computer.
    let mut other = Computer::with(&path);
    other.compare();
    other.update(How::Create).unwrap();
    let asked = ask(&c);
    assert!(
        matches!(asked, Err(DeviceError::NeedsAnswer(_))),
        "{asked:?}"
    );
}

#[test]
fn with_the_file_off_it_is_asked_each_time() {
    let (_tmp, mut c) = used();
    for want in [CardWant::Off, CardWant::Ask] {
        c.f.db.set_card_want(&c.storage, want).unwrap();
        for _ in 0..2 {
            assert_eq!(proof(&c), WriteProof::Ask);
            yes(&mut c);
        }
    }
}

#[test]
fn a_file_that_cannot_be_read_asks() {
    let (_tmp, c) = used();
    for file in std::fs::read_dir(c.path.join(".coverly")).unwrap() {
        std::fs::write(file.unwrap().path(), b"nothing").unwrap();
    }
    assert_eq!(proof(&c), WriteProof::Ask);
    std::fs::remove_dir_all(c.path.join(".coverly")).unwrap();
    assert_eq!(proof(&c), WriteProof::Ask);
}

#[test]
fn an_answer_is_never_proof() {
    let (_tmp, mut c) = used();
    c.unplug();
    c.f.fake.mount(&c.path, "uuid:ANOTHER");
    assert!(matches!(ask(&c), Err(DeviceError::NeedsAnswer(_))));
    let storage = c.stored();
    c.answers.say(&c.f.fake, &c.path, &storage);
    assert_eq!(proof(&c), WriteProof::Ask);
    c.answers.confirm(&c.f.fake, &c.path, &storage);
    assert_eq!(proof(&c), WriteProof::Ask);
    let asked = ask(&c).unwrap();
    assert!(is_ask_again(&accept(&mut c, asked, false)));
}

/// The yes before writing is also the one that a read was waiting for.
#[test]
fn a_yes_confirms_what_was_read_after_an_answer() {
    let (_tmp, mut c) = used();
    c.unplug();
    c.f.fake.mount(&c.path, "uuid:ANOTHER");
    let storage = c.stored();
    c.answers.say(&c.f.fake, &c.path, &storage);
    c.compare();
    let waits = "SELECT before_json IS NOT NULL FROM device_storages";
    assert_eq!(c.count(waits), 1);
    yes(&mut c);
    assert_eq!(c.count(waits), 0);
    assert_eq!(c.stored().volume_id, "uuid:ANOTHER");
}

#[test]
fn a_volume_without_an_id_is_asked_each_job() {
    let (_tmp, path) = card(20, 0);
    let mut c = Computer::with(&path);
    c.unplug();
    c.f.fake.mount(&path, "path:x");
    c.f.db.forget_device(&c.device).unwrap();
    (c.device, c.storage) = c.add(&path, "Sin id", false);
    c.compare();
    c.update(How::Create).unwrap();
    for _ in 0..2 {
        yes(&mut c);
        assert_eq!(proof(&c), WriteProof::Ask);
    }
}

#[test]
fn an_id_seen_twice_is_asked() {
    let (_tmp, mut c) = used();
    let twin = c.path.with_file_name("twin");
    std::fs::create_dir(&twin).unwrap();
    c.f.fake.mount(&twin, VOLUME);
    assert!(note_clones(&mut c.f.db, &c.f.fake).unwrap());
    c.f.fake.unmount(&twin);
    assert_eq!(proof(&c), WriteProof::Ask);
}

/// 63 of 64 games are the same, and so is the id: nobody saw the change.
#[test]
fn a_swap_behind_the_question_refuses_the_yes() {
    for proven in [false, true] {
        let (_tmp, path) = card(64, 0);
        let mut c = Computer::with(&path);
        c.compare();
        if proven {
            c.update(How::Create).unwrap();
            yes(&mut c);
        }
        let twin = path.with_file_name("twin");
        copy_tree(&path, &twin);
        std::fs::remove_file(twin.join("roms/gba/Stock 07.gba")).unwrap();
        let asked = ask(&c).unwrap();
        assert_eq!(asked.proof() == WriteProof::Proven, proven);
        let before = c.stored();
        swap(&path, &twin);
        let there = tree(&path);
        let said = accept(&mut c, asked, true);
        assert!(is_ask_again(&said), "{said:?}");
        assert_eq!((tree(&path), c.stored()), (there, before));
    }
}

#[test]
fn a_swap_while_nothing_looked_is_seen() {
    let (_tmp, mut c) = used();
    let twin = c.path.with_file_name("twin");
    copy_tree(&c.path, &twin);
    let leave = yes(&mut c);
    let env = WriteEnv {
        resolver: &c.f.fake,
        answers: &c.answers,
        forbidden: &ForbiddenDirs::default(),
    };
    let watch = leave.watch(&env);
    assert!(watch.still_there());
    swap(&c.path, &twin);
    assert!(!watch.still_there());
}

/// The type cannot be copied: a second job asks again.
#[test]
fn a_yes_is_good_for_one_job() {
    let (_tmp, path) = card(20, 0);
    let mut c = Computer::with(&path);
    c.compare();
    drop(yes(&mut c));
    let asked = ask(&c).unwrap();
    assert!(is_ask_again(&accept(&mut c, asked, false)));
}

#[test]
fn a_question_older_than_ten_minutes_is_made_again() {
    let (_tmp, mut c) = used();
    let mut asked = ask(&c).unwrap();
    asked.age(9 * 60);
    accept(&mut c, asked, true).unwrap();
    for secs in [11 * 60, -60] {
        let mut asked = ask(&c).unwrap();
        asked.age(secs);
        assert!(is_ask_again(&accept(&mut c, asked, true)), "{secs}");
    }
}

#[test]
fn the_three_games_are_the_ones_on_the_card_now() {
    let (_tmp, path) = card(20, 4);
    let twin = path.with_file_name("twin");
    copy_tree(&path, &twin);
    for i in 0..4 {
        std::fs::remove_file(twin.join(format!("roms/gba/Zelda {i}.gba"))).unwrap();
    }
    let mut c = Computer::with(&path);
    c.f.fake.set_space(VOLUME, 64_000, 18_000);
    c.compare();
    // Another device has the games of the maker too.
    c.f.fake.mount(&twin, "uuid:OTHER");
    let first = (c.device.clone(), c.storage.clone());
    (c.device, c.storage) = c.add(&twin, "Otra", false);
    c.compare();
    (c.device, c.storage) = first;
    std::fs::remove_file(path.join("roms/gba/Zelda 1.gba")).unwrap();
    let asked = ask(&c).unwrap();
    let face = asked.face();
    assert_eq!(face.games, ["Zelda 0", "Zelda 2", "Zelda 3"]);
    assert_eq!((face.total, face.free), (Some(64_000), Some(18_000)));
    assert_eq!(face.name.as_deref(), Some("CONSOLE"));
}

#[test]
fn the_library_and_a_boot_partition_are_refused() {
    let (_tmp, c) = used();
    put(&c.path, "knulli-boot.conf", b"x", T);
    let boot = DeviceError::NotAllowed(NotAllowedWhy::Boot).to_string();
    let asked = ask(&c).unwrap_err();
    assert!(
        matches!(asked, DeviceError::NotAllowed(NotAllowedWhy::Boot)),
        "{boot}"
    );

    let (_tmp, mut c) = used();
    let as_library = "UPDATE roots SET volume_id = 'uuid:CONSOLE', rel_path = ''";
    c.f.db.conn_mut().execute(as_library, []).unwrap();
    assert!(matches!(ask(&c), Err(DeviceError::IsLibrary)));
}

#[test]
fn a_read_only_card_says_so() {
    let (_tmp, mut c) = used();
    let asked = ask(&c).unwrap();
    c.f.fake.locked.lock().unwrap().insert(VOLUME.into());
    assert!(matches!(ask(&c), Err(DeviceError::ReadOnly)));
    let late = accept(&mut c, asked, true);
    assert!(matches!(late, Err(DeviceError::ReadOnly)), "{late:?}");
}

#[test]
fn asking_writes_nothing_on_the_card() {
    let (_tmp, mut c) = used();
    let before = tree(&c.path);
    yes(&mut c);
    assert_eq!(tree(&c.path), before);
}

/// Its id and its file say which one it is, and nothing else does.
#[test]
fn a_card_without_games_to_know_it_by_is_asked() {
    let (_tmp, c) = used();
    let sql = "UPDATE device_storages SET sample_json = '[]'";
    c.f.db.conn().execute(sql, []).unwrap();
    let known = StorageMatch::Sure {
        path: c.path.clone(),
        answered: false,
    };
    assert_eq!(c.find(), known);
    assert_eq!(proof(&c), WriteProof::Ask);
}

/// What was read after an answer can still be undone.
#[test]
fn a_read_that_nobody_confirmed_is_asked() {
    let (_tmp, c) = used();
    assert_eq!(proof(&c), WriteProof::Proven);
    let sql = "UPDATE device_storages SET before_json = '{}'";
    c.f.db.conn().execute(sql, []).unwrap();
    assert_eq!(proof(&c), WriteProof::Ask);
}

/// The same disk, and the device is now in another folder of it.
#[test]
fn a_device_that_changed_its_folder_behind_the_question_gets_nothing() {
    let (_tmp, mut c) = used();
    let asked = ask(&c).unwrap();
    let other = c.path.join("other");
    copy_tree(&c.path.join("roms"), &other.join("roms"));
    let sql = "UPDATE device_storages SET rel_path = 'other', last_path = ?1";
    let conn = c.f.db.conn();
    conn.execute(sql, [other.to_string_lossy()]).unwrap();
    let storage = c.stored();
    c.answers.say(&c.f.fake, &other, &storage);
    assert!(matches!(c.find(), StorageMatch::Sure { path, .. } if path == other));
    let refused = accept(&mut c, asked, true);
    assert!(matches!(refused, Err(DeviceError::NotConnected)));
}
