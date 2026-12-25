//! Which card is this, over folders (devices spec V7).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use std::path::{Path, PathBuf};

use coverly_core::cache::mtime_ns;
use coverly_core::devices::card_format::{CardId, Identity};
use coverly_core::devices::card_store::{write_identity, write_index, DiskCard, Written};
use coverly_core::devices::identity::{
    note_clones, resolve_storage, take_sample, Answers, StorageMatch,
};
use coverly_core::devices::kept::{confirm_answer, store_read};
use coverly_core::devices::places::check_copy_place;
use coverly_core::devices::read::{read_storage, ReadEnv};
use coverly_core::devices::store::NewDevice;
use coverly_core::devices::watch::StorageWatch;
use coverly_core::devices::{AskWhy, DeviceStorage, Lineage, Question, SampleFile};
use coverly_core::library::ForbiddenDirs;
use coverly_core::systems::SystemDb;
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

/// Another card in the same slot, between two looks at what is mounted.
#[test]
fn an_answer_is_not_for_another_card_in_the_slot() {
    let mut f = fx();
    let slot = card(&f, "slot", "x", 10);
    f.fake.mount(&slot, "guid:SLOT");
    f.fake.set_serial("guid:SLOT", 1);
    let first = store(&mut f, &slot, false);
    let mut answers = Answers::default();
    answers.say(&f.fake, &slot, &first);
    answers.confirm(&f.fake, &slot, &first);
    assert_eq!(find(&f, &first, &answers), sure(&slot));
    f.fake.set_serial("guid:SLOT", 2);
    answers.keep_mounted(&f.fake.mounted());
    let other = ask(AskWhy::OtherCard, &slot, &[&first]);
    assert_eq!(find(&f, &first, &answers), other);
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

const TODAY: i64 = 20_000;

/// Coverly's own file on the card at `path`, noted by `os`.
fn mark(f: &Fx, path: &Path, id: &CardId, os: &str) {
    let mut store = DiskCard::to_write(path, StorageWatch::of(&f.fake, path).unwrap());
    let total = f.fake.space(path).map(|s| s.total);
    let identity = Identity {
        id: id.clone(),
        total,
        fat32: Some(false),
        os: os.into(),
    };
    write_identity(&mut store, &identity).unwrap();
}

/// One more index, the one after `known`; `n` makes it another.
fn index(f: &Fx, path: &Path, id: &CardId, known: Option<&Lineage>, n: u32) -> Lineage {
    use coverly_core::devices::card_format::IndexEntry;
    use coverly_core::devices::evidence::Evidence;
    let mut store = DiskCard::to_write(path, StorageWatch::of(&f.fake, path).unwrap());
    let entry = IndexEntry {
        path: "Roms/GBA/none.gba".into(),
        size: 1,
        mtime_ns: 1,
        day: TODAY,
        system: "gba".into(),
        folder: None,
        items: vec![Evidence::Prefix { crc32: n }],
    };
    match write_index(&mut store, id, known, &[entry], TODAY).unwrap() {
        Written::New { line, .. } => line,
        Written::Same => panic!("the same"),
    }
}

/// What this computer remembers of it.
fn remember(f: &Fx, s: &DeviceStorage, id: &CardId, line: Option<&Lineage>) {
    f.db.conn()
        .execute(
            "UPDATE device_storages SET card_id = ?2, card_index = ?3 WHERE id = ?1",
            [
                Some(s.id.as_str()),
                Some(id.as_str()),
                line.map(|l| serde_json::to_string(l).unwrap()).as_deref(),
            ],
        )
        .unwrap();
}

/// A stored card with its file, on the volume `volume`.
fn marked(volume: &'static str) -> (Fx, PathBuf, DeviceStorage, CardId, Lineage) {
    let mut f = fx();
    let a = card(&f, "a", "x", 10);
    f.fake.mount(&a, volume);
    let s = store(&mut f, &a, false);
    let id = CardId::random();
    mark(&f, &a, &id, std::env::consts::OS);
    let line = index(&f, &a, &id, None, 1);
    remember(&f, &s, &id, Some(&line));
    (f, a, s, id, line)
}

/// A read of the card after «Es la misma», confirmed.
fn yes(f: &mut Fx, path: &Path, s: &DeviceStorage) {
    let mut answers = Answers::default();
    answers.say(&f.fake, path, s);
    let systems = SystemDb::builtin();
    let env = ReadEnv {
        resolver: &f.fake,
        systems: &systems,
        answers: &answers,
        cancel: &std::sync::atomic::AtomicBool::new(false),
    };
    let read = read_storage(&f.db, &s.id, &env, &mut |_| {}).unwrap();
    store_read(&mut f.db, &read, false, 2).unwrap();
    confirm_answer(&mut f.db, &s.id, Some((&f.fake, path))).unwrap();
}

#[test]
fn the_file_tells_apart_two_cards_with_the_same_games() {
    let mut f = fx();
    let (a, b) = (card(&f, "a", "x", 10), card(&f, "b", "x", 10));
    f.fake.mount(&a, "uuid:A");
    f.fake.mount(&b, "uuid:B");
    let (sa, sb) = (store(&mut f, &a, false), store(&mut f, &b, false));
    for (path, s) in [(&a, &sa), (&b, &sb)] {
        let id = CardId::random();
        mark(&f, path, &id, std::env::consts::OS);
        remember(&f, s, &id, None);
    }
    assert_eq!((look(&f, &sa), look(&f, &sb)), (sure(&a), sure(&b)));
    // Even when the id of the volume is the same in both.
    f.db.conn()
        .execute(
            "UPDATE device_storages SET volume_shared = 1, volume_id = 'uuid:A'",
            [],
        )
        .unwrap();
    f.fake.unmount(&b);
    assert_eq!(look(&f, &sa), sure(&a));
}

#[test]
fn a_file_copied_to_another_card_asks() {
    let (f, a, s, ..) = marked("uuid:A");
    let b = card(&f, "b", "y", 10);
    copy_tree(&a.join(".coverly"), &b.join(".coverly"));
    f.fake.unmount(&a);
    f.fake.mount(&b, "uuid:B");
    assert_eq!(look(&f, &s), ask(AskWhy::MaybeCopy, &b, &[&s]));
    // Without an id of its own, its size says it.
    f.db.conn()
        .execute(
            "UPDATE device_storages SET volume_weak = 1, disk_total = NULL",
            [],
        )
        .unwrap();
    f.fake.set_space("uuid:B", 5, 1);
    assert_eq!(look(&f, &s), ask(AskWhy::MaybeCopy, &b, &[&s]));
}

#[test]
fn a_restored_image_asks() {
    let (f, a, s, id, one) = marked("uuid:A");
    let two = index(&f, &a, &id, Some(&one), 2);
    let image = f.base.join("image");
    copy_tree(&a, &image);
    let three = index(&f, &a, &id, Some(&two), 3);
    remember(&f, &s, &id, Some(&three));
    assert_eq!(look(&f, &s), sure(&a));
    copy_tree(&image, &a);
    assert_eq!(look(&f, &s), ask(AskWhy::OlderCopy, &a, &[&s]));
}

#[test]
fn a_clone_that_moved_ahead_asks() {
    let (f, a, s, id, one) = marked("uuid:A");
    let two = index(&f, &a, &id, Some(&one), 2);
    // Another computer went on: it is the same card.
    assert_eq!(look(&f, &s), sure(&a));
    // This one went on with the card that is not here.
    let mine = Lineage {
        no: 2,
        sha1: "a".repeat(40),
        from: vec![(1, one.sha1.clone())],
    };
    remember(&f, &s, &id, Some(&mine));
    index(&f, &a, &id, Some(&two), 3);
    assert_eq!(look(&f, &s), ask(AskWhy::OtherBranch, &a, &[&s]));
}

#[test]
fn a_lost_write_asks_and_a_yes_ends_it() {
    let (mut f, a, s, id, one) = marked("uuid:A");
    let two = index(&f, &a, &id, Some(&one), 2);
    let three = index(&f, &a, &id, Some(&two), 3);
    let lost = Lineage {
        no: 4,
        sha1: "b".repeat(40),
        from: vec![(3, three.sha1.clone()), (2, two.sha1.clone())],
    };
    f.db.conn()
        .execute("UPDATE device_storages SET last_read_at = 1", [])
        .unwrap();
    remember(&f, &s, &id, Some(&lost));
    assert_eq!(look(&f, &s), ask(AskWhy::OlderCopy, &a, &[&s]));
    yes(&mut f, &a, &s);
    assert_eq!(f.db.device_storage(&s.id).unwrap().card_index, Some(three));
    assert_eq!(look(&f, &s), sure(&a));
}

#[test]
fn a_cut_write_asks_nothing() {
    let (mut f, a, s, id, one) = marked("uuid:A");
    let two = index(&f, &a, &id, Some(&one), 2);
    let three = index(&f, &a, &id, Some(&two), 3);
    remember(&f, &s, &id, Some(&three));
    put(&a, ".coverly/index-b.coverly", b"{\"cov", T);
    assert_eq!(look(&f, &s), sure(&a));
    // The one it wrote last is the damaged one.
    put(&a, ".coverly/index-a.coverly", b"{\"cov", T);
    index(&f, &a, &id, Some(&two), 3);
    assert_eq!(look(&f, &s), sure(&a));
    // What it remembers stays: the next one is written after it.
    let four = Lineage {
        no: 4,
        sha1: "b".repeat(40),
        from: vec![(3, three.sha1.clone())],
    };
    remember(&f, &s, &id, Some(&four));
    let answers = Answers::default();
    let systems = SystemDb::builtin();
    let env = ReadEnv {
        resolver: &f.fake,
        systems: &systems,
        answers: &answers,
        cancel: &std::sync::atomic::AtomicBool::new(false),
    };
    let read = read_storage(&f.db, &s.id, &env, &mut |_| {}).unwrap();
    store_read(&mut f.db, &read, false, 2).unwrap();
    assert_eq!(f.db.device_storage(&s.id).unwrap().card_index, Some(four));
}

#[test]
fn the_index_says_who_the_card_is() {
    let (f, a, s, ..) = marked("uuid:A");
    std::fs::remove_file(a.join(".coverly/card.coverly")).unwrap();
    // The id of the volume alone would ask.
    f.db.conn()
        .execute("UPDATE device_storages SET volume_shared = 1", [])
        .unwrap();
    assert_eq!(look(&f, &s), sure(&a));
    put(&a, ".coverly/card.coverly", b"", T);
    assert_eq!(look(&f, &s), sure(&a));
}

#[test]
fn without_its_file_the_other_clues_decide() {
    let (f, a, s, ..) = marked("uuid:A");
    std::fs::remove_dir_all(a.join(".coverly")).unwrap();
    assert_eq!(look(&f, &s), sure(&a));
}

#[test]
fn an_empty_card_with_its_file_is_known() {
    let mut f = fx();
    let a = card(&f, "a", "x", 0);
    f.fake.mount(&a, "uuid:A");
    let s = store(&mut f, &a, false);
    assert_eq!(look(&f, &s), ask(AskWhy::Empty, &a, &[&s]));
    let id = CardId::random();
    mark(&f, &a, &id, std::env::consts::OS);
    remember(&f, &s, &id, None);
    assert_eq!(look(&f, &s), sure(&a));
}

#[test]
fn two_clones_at_once_mark_the_card_id() {
    let (mut f, a, s, ..) = marked("path:a");
    let b = f.base.join("b");
    copy_tree(&a, &b);
    f.fake.mount(&b, "path:b");
    assert!(note_clones(&mut f.db, &f.fake).unwrap());
    assert!(!note_clones(&mut f.db, &f.fake).unwrap());
    for gone in [&a, &b] {
        f.fake.unmount(gone);
        let left = if gone == &a { &b } else { &a };
        assert_eq!(look(&f, &s), ask(AskWhy::SharedId, left, &[&s]));
        f.fake.mount(gone, "path:again");
    }
}

#[test]
fn a_size_noted_by_another_system_is_not_compared() {
    let (f, a, s, id, _) = marked("uuid:A");
    f.db.conn()
        .execute("UPDATE device_storages SET disk_total = NULL", [])
        .unwrap();
    std::fs::remove_file(a.join(".coverly/card.coverly")).unwrap();
    mark(&f, &a, &id, "another");
    f.fake.set_space("uuid:A", 5, 9_000_000);
    assert_eq!(look(&f, &s), sure(&a));
    std::fs::remove_file(a.join(".coverly/card.coverly")).unwrap();
    mark(&f, &a, &id, std::env::consts::OS);
    assert_eq!(look(&f, &s), sure(&a));
    f.fake.set_space("uuid:A", 7, 1);
    assert_eq!(look(&f, &s), ask(AskWhy::MaybeCopy, &a, &[&s]));
}

#[test]
fn looking_at_a_card_with_its_file_changes_nothing() {
    let (mut f, a, s, ..) = marked("uuid:A");
    let before = tree(&a);
    look(&f, &s);
    note_clones(&mut f.db, &f.fake).unwrap();
    assert_eq!(tree(&a), before);
}
