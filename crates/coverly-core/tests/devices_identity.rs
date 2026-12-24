//! Which card is this, over folders (devices spec V7).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use std::path::{Path, PathBuf};

use coverly_core::cache::mtime_ns;
use coverly_core::devices::identity::{
    note_clones, resolve_storage, take_sample, Answers, StorageMatch,
};
use coverly_core::devices::places::check_copy_place;
use coverly_core::devices::store::NewDevice;
use coverly_core::devices::{AskWhy, DeviceStorage, Question, SampleFile};
use coverly_core::library::ForbiddenDirs;
use coverly_core::volumes::VolumeResolver;
use devices_fx::{copy_tree, put, tree, T};
use library_fx::{fx, Fx};

/// `n` games of `who` in a card of its own.
fn card(f: &Fx, folder: &str, who: &str, n: usize) -> PathBuf {
    let p = f.base.join(folder);
    std::fs::create_dir_all(&p).unwrap();
    for i in 0..n {
        put(&p, &format!("Roms/GBA/{who} {i}.gba"), &vec![7; 50 + i], T);
    }
    p
}

fn sample_of(root: &Path) -> Vec<SampleFile> {
    let mut out: Vec<_> = tree(root)
        .into_iter()
        .filter(|(rel, _)| rel.ends_with(".gba"))
        .map(|(rel_path, _)| {
            let m = std::fs::metadata(root.join(&rel_path)).unwrap();
            SampleFile {
                rel_path,
                size: m.len(),
                mtime_ns: mtime_ns(m.modified().unwrap()),
            }
        })
        .collect();
    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    out
}

/// Stores the card at `path`, with a sample of its games.
fn store(f: &mut Fx, path: &Path, is_copy: bool) -> DeviceStorage {
    let place = check_copy_place(&f.db, &f.fake, &ForbiddenDirs::default(), path).unwrap();
    let new = NewDevice {
        place,
        nickname: "Mi Anbernic".into(),
        icon: String::new(),
        profile_id: "anbernic-stock".into(),
        places: Vec::new(),
        systems: Vec::new(),
        apart_ok: false,
        is_copy,
        card_want: coverly_core::devices::CardWant::Ask,
    };
    let id = f.db.add_device(&new, 1).unwrap().storages[0].id.clone();
    let sample = serde_json::to_string(&sample_of(path)).unwrap();
    f.db.conn()
        .execute(
            "UPDATE device_storages SET sample_json = ?2 WHERE id = ?1",
            [&id, &sample],
        )
        .unwrap();
    f.db.device_storage(&id).unwrap()
}

fn find(f: &Fx, s: &DeviceStorage, answers: &Answers) -> StorageMatch {
    resolve_storage(&f.db, &f.fake, &s.id, answers).unwrap()
}

fn look(f: &Fx, s: &DeviceStorage) -> StorageMatch {
    find(f, s, &Answers::default())
}

fn sure(path: &Path) -> StorageMatch {
    StorageMatch::Sure {
        path: path.to_path_buf(),
        answered: false,
    }
}

fn ask(why: AskWhy, path: &Path, options: &[&DeviceStorage]) -> StorageMatch {
    StorageMatch::Ask(Question {
        why,
        path: path.to_path_buf(),
        options: options.iter().map(|s| s.id.clone()).collect(),
    })
}

#[test]
fn a_card_is_known_at_another_path() {
    let mut f = fx();
    let a = card(&f, "rg", "a", 10);
    f.fake.mount(&a, "path:card");
    let s = store(&mut f, &a, false);
    assert_eq!(look(&f, &s), sure(&a));
    f.fake.unmount(&a);
    let there = f.base.join("rg 1");
    std::fs::rename(&a, &there).unwrap();
    f.fake.mount(&there, "path:card 1");
    assert_eq!(look(&f, &s), sure(&there));
}

#[test]
fn a_twin_with_its_own_id_asks() {
    let mut f = fx();
    let a = card(&f, "a", "x", 10);
    f.fake.mount(&a, "uuid:A");
    let s = store(&mut f, &a, false);
    let b = f.base.join("b");
    copy_tree(&a, &b);
    f.fake.unmount(&a);
    f.fake.mount(&b, "uuid:B");
    assert_eq!(look(&f, &s), ask(AskWhy::OtherCard, &b, &[&s]));
    f.fake.mount(&a, "uuid:A");
    assert_eq!(look(&f, &s), sure(&a));
}

#[test]
fn two_cards_with_the_same_games_ask() {
    let mut f = fx();
    let (a, b) = (card(&f, "a", "x", 10), card(&f, "b", "x", 10));
    f.fake.mount(&a, "path:a");
    f.fake.mount(&b, "path:b");
    let (sa, sb) = (store(&mut f, &a, false), store(&mut f, &b, false));
    f.fake.unmount(&a);
    for s in [&sa, &sb] {
        assert_eq!(look(&f, s), ask(AskWhy::Alike, &b, &[&sa, &sb]));
    }
}

#[test]
fn two_stored_twins_with_ids_are_told_apart() {
    let mut f = fx();
    let (a, b) = (card(&f, "a", "x", 10), card(&f, "b", "x", 10));
    f.fake.mount(&a, "uuid:A");
    f.fake.mount(&b, "uuid:B");
    let (sa, sb) = (store(&mut f, &a, false), store(&mut f, &b, false));
    f.fake.unmount(&a);
    assert_eq!(look(&f, &sb), sure(&b));
    assert_eq!(look(&f, &sa), StorageMatch::Offline);
}

/// On Windows the id may be the one of the slot, the same for both.
#[test]
fn two_cards_in_one_slot_are_told_apart_by_their_number() {
    let mut f = fx();
    let slot = card(&f, "slot", "x", 10);
    f.fake.mount(&slot, "guid:SLOT");
    f.fake.set_serial("guid:SLOT", 1);
    let first = store(&mut f, &slot, false);
    f.fake.set_serial("guid:SLOT", 2);
    assert_eq!(look(&f, &first), ask(AskWhy::OtherCard, &slot, &[&first]));
    let second = store(&mut f, &slot, false);
    assert_eq!(look(&f, &second), sure(&slot));
    assert_eq!(look(&f, &first), StorageMatch::Offline);
}

#[test]
fn one_clone_connected_asks() {
    let mut f = fx();
    let (a, b) = (card(&f, "a", "x", 10), card(&f, "b", "x", 10));
    f.fake.mount(&a, "uuid:X");
    let sa = store(&mut f, &a, false);
    f.fake.unmount(&a);
    f.fake.mount(&b, "uuid:X");
    let sb = store(&mut f, &b, true);
    for s in [&sa, &sb] {
        assert_eq!(look(&f, s), ask(AskWhy::SharedId, &b, &[&sa, &sb]));
    }
}

#[test]
fn two_mounted_clones_mark_the_id() {
    let mut f = fx();
    let (a, b) = (card(&f, "a", "x", 10), card(&f, "b", "x", 10));
    f.fake.mount(&a, "uuid:X");
    let s = store(&mut f, &a, false);
    assert!(!note_clones(&mut f.db, &f.fake).unwrap());
    f.fake.mount(&b, "uuid:X");
    assert!(note_clones(&mut f.db, &f.fake).unwrap());
    assert!(!note_clones(&mut f.db, &f.fake).unwrap());
    f.fake.unmount(&a);
    assert_eq!(look(&f, &s), ask(AskWhy::SharedId, &b, &[&s]));
}

#[test]
fn two_empty_cards_ask() {
    let mut f = fx();
    let a = card(&f, "a", "x", 0);
    f.fake.mount(&a, "path:a");
    let s = store(&mut f, &a, false);
    f.fake.unmount(&a);
    std::fs::remove_dir(&a).unwrap();
    card(&f, "a", "x", 0);
    f.fake.mount(&a, "path:a");
    assert_eq!(look(&f, &s), ask(AskWhy::Empty, &a, &[&s]));
}

/// Two folders of one disk are two devices, and neither is asked for.
#[test]
fn two_folders_of_one_disk_are_two_devices() {
    let mut f = fx();
    let (a, b) = (card(&f, "disk/a", "x", 10), card(&f, "disk/b", "x", 10));
    f.fake.mount(&f.base.join("disk"), "uuid:D");
    let (sa, sb) = (store(&mut f, &a, false), store(&mut f, &b, false));
    assert_eq!(look(&f, &sa), sure(&a));
    assert_eq!(look(&f, &sb), sure(&b));
    let mut answers = Answers::default();
    answers.say(&f.fake, &a, &sa);
    assert_eq!(find(&f, &sb, &answers), sure(&b));
}

#[test]
fn a_disk_of_another_size_is_another() {
    let mut f = fx();
    let a = card(&f, "a", "x", 10);
    f.fake.mount(&a, "path:a");
    f.fake.set_space("path:a", 64_000, 1);
    let s = store(&mut f, &a, false);
    assert_eq!(look(&f, &s), sure(&a));
    f.fake.set_space("path:a", 32_000, 1);
    assert_eq!(look(&f, &s), StorageMatch::Offline);
}

/// A stored twin: which of the two it is, only the user knows.
fn asked() -> (Fx, PathBuf, DeviceStorage, DeviceStorage) {
    let mut f = fx();
    let (a, b) = (card(&f, "a", "x", 10), card(&f, "b", "x", 10));
    f.fake.mount(&a, "path:a");
    f.fake.mount(&b, "path:b");
    let (sa, sb) = (store(&mut f, &a, false), store(&mut f, &b, false));
    f.fake.unmount(&b);
    (f, a, sa, sb)
}

fn unplug_and_back(f: &Fx, card: &Path, id: &str, answers: &mut Answers) {
    f.fake.unmount(card);
    answers.keep_mounted(&f.fake.mounted());
    f.fake.mount(card, id);
}

#[test]
fn an_answer_lasts_while_it_is_mounted() {
    let (f, a, sa, sb) = asked();
    let mut answers = Answers::default();
    answers.say(&f.fake, &a, &sa);
    let yes = StorageMatch::Sure {
        path: a.clone(),
        answered: true,
    };
    answers.keep_mounted(&f.fake.mounted());
    assert_eq!(find(&f, &sa, &answers), yes);
    assert_eq!(find(&f, &sb, &answers), StorageMatch::Offline);
    unplug_and_back(&f, &a, "path:a", &mut answers);
    let again = ask(AskWhy::Alike, &a, &[&sa, &sb]);
    assert_eq!(find(&f, &sa, &answers), again);
}

#[test]
fn a_no_lasts_as_long() {
    let (f, a, sa, sb) = asked();
    let mut answers = Answers::default();
    answers.deny(&f.fake, &a, &sa);
    assert_eq!(find(&f, &sa, &answers), StorageMatch::Offline);
    // What is left is the other one, because the user said so.
    assert_eq!(
        find(&f, &sb, &answers),
        StorageMatch::Sure {
            path: a.clone(),
            answered: true
        }
    );
    unplug_and_back(&f, &a, "path:a", &mut answers);
    let again = ask(AskWhy::Alike, &a, &[&sa, &sb]);
    assert_eq!(find(&f, &sa, &answers), again);
}

#[test]
fn an_answer_is_dropped_when_the_content_changes() {
    let (f, a, sa, sb) = asked();
    let mut answers = Answers::default();
    answers.say(&f.fake, &a, &sa);
    // Another card at its path, with half of the games.
    for i in 0..5 {
        std::fs::remove_file(a.join(format!("Roms/GBA/x {i}.gba"))).unwrap();
        put(&a, &format!("Roms/GBA/y {i}.gba"), b"other", T);
    }
    assert_eq!(find(&f, &sa, &answers), StorageMatch::Offline);
    copy_tree(&f.base.join("b"), &a);
    assert!(matches!(
        find(&f, &sa, &answers),
        StorageMatch::Sure { answered: true, .. }
    ));
    for i in 0..2 {
        std::fs::remove_file(a.join(format!("Roms/GBA/x {i}.gba"))).unwrap();
    }
    let again = ask(AskWhy::Alike, &a, &[&sa, &sb]);
    assert_eq!(find(&f, &sa, &answers), again);
}

#[test]
fn sample_matches_across_unicode_forms() {
    const NFC: &str = "Pok\u{e9}mon";
    const NFD: &str = "Poke\u{301}mon";
    for (stored, there) in [(NFC, NFD), (NFD, NFC)] {
        let mut f = fx();
        let a = card(&f, "a", there, 10);
        f.fake.mount(&a, "path:a");
        let mut s = store(&mut f, &a, false);
        for file in &mut s.sample {
            let n = file.rel_path.rsplit(' ').next().unwrap().to_string();
            file.rel_path = format!("Roms/GBA/{stored} {n}");
        }
        f.db.conn()
            .execute(
                "UPDATE device_storages SET sample_json = ?1",
                [serde_json::to_string(&s.sample).unwrap()],
            )
            .unwrap();
        assert_eq!(look(&f, &s), sure(&a), "{stored:?}");
    }
}

#[test]
fn fat_dates_and_time_zones_do_not_matter() {
    let mut f = fx();
    let a = card(&f, "a", "x", 10);
    f.fake.mount(&a, "path:a");
    let date = |s: &[SampleFile], at| {
        s.iter()
            .for_each(|file| devices_fx::set_date(&a.join(&file.rel_path), at))
    };
    // FAT keeps the even second before.
    date(&sample_of(&a), T + 1);
    let s = store(&mut f, &a, false);
    for shift in [0, 5 * 3600 + 1800] {
        date(&s.sample, T + shift);
        assert_eq!(look(&f, &s), sure(&a), "{shift}");
    }
}

#[test]
fn the_sample_prefers_what_tells_cards_apart() {
    let mut f = fx();
    let b = card(&f, "b", "common", 64);
    f.fake.mount(&b, "uuid:B");
    let other = store(&mut f, &b, false);
    let a = card(&f, "a", "common", 100);
    for i in 0..10 {
        put(&a, &format!("Roms/GBA/own {i}.gba"), &[1; 9], T);
    }
    let sample = take_sample(&sample_of(&a), &[&other]);
    assert_eq!(sample.len(), 64);
    let own = sample.iter().filter(|s| s.rel_path.contains("own"));
    assert_eq!(own.count(), 10);
    let few = take_sample(&sample_of(&a)[..5], &[&other]);
    assert_eq!(few.len(), 5);
}

#[test]
fn the_answer_is_offline_when_nothing_matches() {
    let mut f = fx();
    let a = card(&f, "a", "x", 10);
    f.fake.mount(&a, "path:a");
    let s = store(&mut f, &a, false);
    f.fake.unmount(&a);
    let b = card(&f, "b", "y", 30);
    f.fake.mount(&b, "path:b");
    assert_eq!(look(&f, &s), StorageMatch::Offline);
}

#[test]
fn looking_changes_nothing() {
    let (mut f, a, sa, _) = asked();
    let before = tree(&a);
    let mut answers = Answers::default();
    look(&f, &sa);
    answers.say(&f.fake, &a, &sa);
    find(&f, &sa, &answers);
    note_clones(&mut f.db, &f.fake).unwrap();
    assert_eq!(tree(&a), before);
}
