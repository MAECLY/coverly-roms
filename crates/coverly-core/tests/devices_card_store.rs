//! Coverly's own file on a card, on the disk (devices spec V45, V46): two
//! copies in turns, nothing of anybody else touched, and a cut that costs
//! nothing.

mod devices_fx;

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use coverly_core::devices::card_format::{CardId, Identity, IndexEntry};
use coverly_core::devices::card_store::{
    delete_all, read_copies, set_read_hook, set_step_hook, write_identity, write_index,
    CardFileError, CardStore, DiskCard, Step, Written,
};
use coverly_core::devices::evidence::Evidence;
use coverly_core::devices::watch::StorageWatch;
use coverly_core::devices::Lineage;
use coverly_core::volumes::testing::FakeResolver;
use devices_fx::{files, noise, put, set_date, tree, Entry, T};

const TODAY: i64 = 20_000;
const MARK: [u8; 4] = [0x00, 0x05, 0x16, 0x07];

struct Card {
    _tmp: tempfile::TempDir,
    path: PathBuf,
    fake: FakeResolver,
    id: CardId,
}

fn card() -> Card {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("card");
    fs::create_dir(&path).unwrap();
    files(
        &path,
        &["Roms/GBA/A.gba", "Roms/GBA/B.gba", "DCIM/1.jpg", ".otra/x"],
    );
    let fake = FakeResolver::new([(&path, "uuid:X")]);
    Card {
        _tmp: tmp,
        path,
        fake,
        id: CardId::random(),
    }
}

/// `n` files, and `n` in what is said of them.
fn entries(n: u32) -> Vec<IndexEntry> {
    (0..n)
        .map(|i| IndexEntry {
            path: format!("Roms/GBA/{i}.gba"),
            size: 10,
            mtime_ns: 1,
            day: TODAY,
            system: "gba".into(),
            folder: None,
            items: vec![Evidence::Prefix { crc32: n }],
        })
        .collect()
}

impl Card {
    fn store(&self) -> DiskCard<'_> {
        DiskCard::to_write(
            &self.path,
            StorageWatch::of(&self.fake, &self.path).unwrap(),
        )
    }

    fn identity(&self) -> Identity {
        Identity {
            id: self.id.clone(),
            total: Some(1_000),
            fat32: Some(true),
            os: "macos".into(),
        }
    }

    fn write(&self, known: Option<&Lineage>, n: u32) -> Result<Written, CardFileError> {
        write_index(&mut self.store(), &self.id, known, &entries(n), TODAY)
    }

    fn line(&self, known: Option<&Lineage>, n: u32) -> Lineage {
        match self.write(known, n) {
            Ok(Written::New { line, .. }) => line,
            other => panic!("{other:?}"),
        }
    }

    fn copies(&self) -> coverly_core::devices::card_store::Copies {
        read_copies(&DiskCard::to_read(&self.path), Some(&self.id), TODAY)
    }

    fn own(&self, name: &str) -> PathBuf {
        self.path.join(".coverly").join(name)
    }
}

/// The hook is of the thread: none is left for the next test.
fn with_hook<R>(
    hook: impl FnMut(Step) -> std::io::Result<()> + 'static,
    f: impl FnOnce() -> R,
) -> R {
    set_step_hook(Some(Box::new(hook)));
    let out = f();
    set_step_hook(None);
    out
}

/// But for the date of the root, which a new name in it changes.
fn below(root: &Path) -> std::collections::BTreeMap<String, Entry> {
    let mut all = tree(root);
    all.remove("");
    all
}

#[test]
fn a_first_file_adds_one_folder_and_nothing_else() {
    let c = card();
    let before = below(&c.path);
    write_identity(&mut c.store(), &c.identity()).unwrap();
    c.line(None, 2);
    let mut after = below(&c.path);
    let own: Vec<String> = after
        .keys()
        .filter(|k| k.starts_with(".coverly"))
        .cloned()
        .collect();
    assert_eq!(
        own,
        [
            ".coverly",
            ".coverly/card.coverly",
            ".coverly/index-a.coverly"
        ]
    );
    after.retain(|k, _| !k.starts_with(".coverly"));
    assert_eq!(after, before);
    let read = c.copies();
    assert_eq!(read.newest.unwrap().1.files, entries(2));
    assert!(!read.both);
}

#[test]
fn reading_writes_nothing() {
    let c = card();
    let before = tree(&c.path);
    let mut store = DiskCard::to_read(&c.path);
    assert!(c.copies().newest.is_none());
    assert_eq!(
        write_identity(&mut store, &c.identity()),
        Err(CardFileError::Off)
    );
    assert_eq!(delete_all(&mut store), Err(CardFileError::Off));
    assert_eq!(tree(&c.path), before);
}

#[test]
fn copies_take_turns() {
    let c = card();
    let one = c.line(None, 1);
    let a = fs::read(c.own("index-a.coverly")).unwrap();
    let two = c.line(Some(&one), 2);
    assert_eq!(fs::read(c.own("index-a.coverly")).unwrap(), a);
    let b = fs::read(c.own("index-b.coverly")).unwrap();
    let three = c.line(Some(&two), 3);
    assert_eq!(fs::read(c.own("index-b.coverly")).unwrap(), b);
    assert_ne!(fs::read(c.own("index-a.coverly")).unwrap(), a);
    assert_eq!((three.no, three.from.len()), (3, 2));
    let read = c.copies();
    assert!(read.both);
    assert_eq!(read.newest.unwrap().1.head.line, three);
}

#[test]
fn the_same_again_writes_nothing() {
    let c = card();
    let one = c.line(None, 2);
    let before = tree(&c.path);
    assert_eq!(c.write(Some(&one), 2), Ok(Written::Same));
    assert_eq!(tree(&c.path), before);
}

#[test]
fn a_cut_at_any_step_leaves_a_good_copy() {
    for at in [
        Step::Begin,
        Step::Deleted,
        Step::Half,
        Step::Written,
        Step::Saved,
    ] {
        let c = card();
        let one = c.line(None, 1);
        let two = c.line(Some(&one), 2);
        // Nothing that comes after the cut runs, as with no power.
        let cut = with_hook(
            move |step| {
                if step == at {
                    std::panic::resume_unwind(Box::new("cut"));
                }
                Ok(())
            },
            || catch_unwind(AssertUnwindSafe(|| c.write(Some(&two), 3))),
        );
        assert!(cut.is_err(), "{at:?}");
        let (_, newest) = c.copies().newest.unwrap();
        assert!(newest.head.line.no >= 2, "{at:?}");
        // And the next one mends it, when what is there is what is known.
        if newest.head.line == two {
            let three = c.line(Some(&two), 3);
            assert_eq!(three.no, 3, "{at:?}");
            assert!(c.copies().both, "{at:?}");
        }
    }
}

#[test]
fn a_full_card_is_left_as_it_was() {
    let c = card();
    let one = c.line(None, 1);
    c.fake.set_space("uuid:X", 1_000_000, 1_000);
    let before = tree(&c.path);
    assert_eq!(c.write(Some(&one), 2), Err(CardFileError::Full));
    assert_eq!(tree(&c.path), before);
}

#[test]
fn a_card_that_fills_up_halfway_keeps_a_copy() {
    let c = card();
    let one = c.line(None, 1);
    let two = c.line(Some(&one), 2);
    let done = with_hook(
        |step| match step {
            Step::Half => Err(std::io::ErrorKind::StorageFull.into()),
            _ => Ok(()),
        },
        || c.write(Some(&two), 3),
    );
    assert_eq!(done, Err(CardFileError::Full));
    assert!(!c.own("index-a.coverly").exists());
    assert_eq!(c.copies().newest.unwrap().1.head.line, two);
}

#[test]
fn a_locked_card_is_not_tried() {
    let c = card();
    c.fake.locked.lock().unwrap().insert("uuid:X".into());
    let before = tree(&c.path);
    assert_eq!(c.write(None, 1), Err(CardFileError::ReadOnly));
    assert_eq!(delete_all(&mut c.store()), Err(CardFileError::ReadOnly));
    assert_eq!(tree(&c.path), before);
}

#[test]
fn a_card_that_left_gets_nothing() {
    for at in [Step::Begin, Step::Deleted, Step::Half, Step::Written] {
        // Windows does not rename a folder with an open file in it, and the
        // new one is open from here on.
        if cfg!(windows) && matches!(at, Step::Half | Step::Written) {
            continue;
        }
        let c = card();
        let one = c.line(None, 1);
        let away = c.path.with_file_name("away");
        let (path, gone) = (c.path.clone(), away.clone());
        let done = with_hook(
            move |step| {
                if step == at {
                    // Another card in its place, with a folder of ours too.
                    fs::rename(&path, &gone).unwrap();
                    fs::create_dir_all(path.join(".coverly")).unwrap();
                }
                Ok(())
            },
            || c.write(Some(&one), 2),
        );
        assert_eq!(done, Err(CardFileError::Left), "{at:?}");
        let new: Vec<String> = below(&c.path).into_keys().collect();
        assert_eq!(new, [".coverly"], "{at:?}");
    }
}

#[test]
fn another_card_in_the_same_reader_gets_nothing() {
    let c = card();
    c.fake.set_serial("uuid:X", 1);
    let mut store = c.store();
    c.fake.set_serial("uuid:X", 2);
    assert_eq!(
        write_identity(&mut store, &c.identity()),
        Err(CardFileError::Left)
    );
    assert!(!c.path.join(".coverly").exists());
}

#[test]
fn another_computers_index_is_not_written_over() {
    let c = card();
    let one = c.line(None, 1);
    let two = c.line(Some(&one), 2);
    let other = c.line(Some(&two), 3);
    let before = tree(&c.path);
    assert_eq!(c.write(Some(&two), 4), Err(CardFileError::Moved));
    assert_eq!(c.write(None, 4), Err(CardFileError::Moved));
    assert_eq!(tree(&c.path), before);
    c.line(Some(&other), 4);
}

#[test]
fn numbers_go_on_after_the_file_is_deleted() {
    let c = card();
    let one = c.line(None, 1);
    let two = c.line(Some(&one), 2);
    assert_eq!(delete_all(&mut c.store()), Ok(true));
    let three = c.line(Some(&two), 2);
    assert_eq!((three.no, &three.from[0]), (3, &(2, two.sha1)));
}

#[test]
fn an_older_copy_that_is_left_is_written_after_the_known_one() {
    let c = card();
    let one = c.line(None, 1);
    let two = c.line(Some(&one), 2);
    put(&c.path, ".coverly/index-b.coverly", b"", T);
    let three = c.line(Some(&two), 3);
    assert_eq!(three.no, 3);
    assert_eq!(c.copies().newest.unwrap().1.head.line, three);
}

#[test]
fn an_index_of_another_card_does_not_count() {
    let c = card();
    let one = c.line(None, 1);
    c.line(Some(&one), 2);
    let new = Card {
        id: CardId::random(),
        ..c
    };
    assert!(new.copies().newest.is_none());
    assert_eq!(new.line(None, 1).no, 1);
    assert!(new.copies().newest.is_some());
}

#[test]
fn files_that_are_not_ours_stay() {
    let refused = |c: &Card| {
        let before = tree(&c.path);
        assert_eq!(c.write(None, 1), Err(CardFileError::Foreign));
        assert_eq!(tree(&c.path), before);
    };
    let c = card();
    put(&c.path, ".coverly", b"notes", T);
    refused(&c);
    assert_eq!(delete_all(&mut c.store()), Ok(false));
    assert!(c.path.join(".coverly").is_file());

    let c = card();
    put(&c.path, ".coverly/index-a.coverly", b"hola", T);
    refused(&c);
    assert_eq!(delete_all(&mut c.store()), Ok(false));
    assert!(c.own("index-a.coverly").exists());

    let c = card();
    fs::create_dir_all(c.own("index-a.coverly")).unwrap();
    refused(&c);
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    let c = card();
    let out = c.path.with_file_name("out");
    fs::create_dir(&out).unwrap();
    std::os::unix::fs::symlink(&out, c.path.join(".coverly")).unwrap();
    assert_eq!(c.write(None, 1), Err(CardFileError::Foreign));
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);

    let c = card();
    let out = put(c.path.parent().unwrap(), "out.txt", b"", T);
    fs::create_dir(c.path.join(".coverly")).unwrap();
    std::os::unix::fs::symlink(&out, c.own("index-a.coverly")).unwrap();
    assert_eq!(c.write(None, 1), Err(CardFileError::Foreign));
    assert_eq!(fs::read(&out).unwrap(), b"");
}

/// Another name of a file of ours is written over by a new file, never
/// through it.
#[test]
fn another_name_of_the_file_keeps_its_bytes() {
    let c = card();
    let one = c.line(None, 1);
    let two = c.line(Some(&one), 2);
    let kept = c.path.join("Roms/kept.bin");
    fs::hard_link(c.own("index-a.coverly"), &kept).unwrap();
    let bytes = fs::read(&kept).unwrap();
    c.line(Some(&two), 3);
    assert_eq!(fs::read(&kept).unwrap(), bytes);
}

/// A cut may leave the size of the new file over old bytes of the card.
#[test]
fn a_copy_of_old_bytes_is_mended_beside_a_good_one() {
    let c = card();
    let one = c.line(None, 1);
    let two = c.line(Some(&one), 2);
    put(&c.path, ".coverly/index-a.coverly", &noise(300), T);
    c.line(Some(&two), 3);
    assert!(c.copies().both);
}

/// The file of that date gives errors, until it is another one.
fn with_bad_sectors<R>(f: impl FnOnce() -> R) -> R {
    set_read_hook(Some(Box::new(|path| {
        let date = fs::metadata(path)?.modified()?;
        let is_bad = date == SystemTime::UNIX_EPOCH + Duration::from_secs(T);
        match is_bad {
            true => Err(std::io::Error::other("bad sector")),
            false => Ok(()),
        }
    })));
    let out = f();
    set_read_hook(None);
    out
}

#[test]
fn a_copy_that_cannot_be_read_is_replaced_beside_a_good_one() {
    for bad in ["index-a.coverly", "index-b.coverly"] {
        let c = card();
        let one = c.line(None, 1);
        let mut last = c.line(Some(&one), 2);
        // The one that is left whole is the newest.
        if bad == "index-b.coverly" {
            last = c.line(Some(&last), 3);
        }
        set_date(&c.path.join(".coverly").join(bad), T);
        with_bad_sectors(|| {
            assert!(!c.copies().both, "{bad}");
            c.line(Some(&last), 4);
            assert!(c.copies().both, "{bad}");
        });
    }
}

/// With no whole one beside it, nothing says whose it is.
#[test]
fn a_copy_that_cannot_be_read_stays_if_it_is_alone() {
    let c = card();
    c.line(None, 1);
    let path = c.path.join(".coverly/index-a.coverly");
    set_date(&path, T);
    let before = fs::read(&path).unwrap();
    let said = with_bad_sectors(|| c.write(None, 2));
    assert_eq!(said, Err(CardFileError::Failed));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn a_newer_file_stays() {
    let c = card();
    let newer = b"{\"coverly\":2,\"new\":true}\nabc";
    put(&c.path, ".coverly/card.coverly", newer, T);
    put(&c.path, ".coverly/index-b.coverly", newer, T);
    let before = tree(&c.path);
    assert_eq!(c.write(None, 1), Err(CardFileError::Newer));
    assert_eq!(
        write_identity(&mut c.store(), &c.identity()),
        Err(CardFileError::Newer)
    );
    assert!(c.copies().newer);
    assert_eq!(delete_all(&mut c.store()), Err(CardFileError::Newer));
    assert_eq!(tree(&c.path), before);
}

#[test]
fn deleting_leaves_the_card_as_it_was() {
    let c = card();
    let before = below(&c.path);
    assert_eq!(delete_all(&mut c.store()), Ok(true));
    write_identity(&mut c.store(), &c.identity()).unwrap();
    let one = c.line(None, 1);
    c.line(Some(&one), 2);
    assert_eq!(delete_all(&mut c.store()), Ok(true));
    assert_eq!(below(&c.path), before);
}

#[test]
fn deleting_leaves_what_others_put_there() {
    let c = card();
    c.line(None, 1);
    put(&c.path, ".coverly/notas.txt", b"mine", T);
    assert_eq!(delete_all(&mut c.store()), Ok(false));
    let left: Vec<String> = (below(&c.path).into_keys())
        .filter(|k| k.starts_with(".coverly"))
        .collect();
    assert_eq!(left, [".coverly", ".coverly/notas.txt"]);
}

#[test]
fn the_twins_of_macos_go() {
    let c = card();
    let one = c.line(None, 1);
    let twin = [&MARK[..], &[0; 100]].concat();
    for rel in [
        ".coverly/._card.coverly",
        ".coverly/._index-a.coverly",
        "._.coverly",
        "Roms/GBA/._A.gba",
    ] {
        put(&c.path, rel, &twin, T);
    }
    put(&c.path, ".coverly/._index-b.coverly", b"not one", T);
    c.line(Some(&one), 2);
    let twins: Vec<String> = (below(&c.path).into_keys())
        .filter(|k| k.contains("._"))
        .collect();
    assert_eq!(twins, [".coverly/._index-b.coverly", "Roms/GBA/._A.gba"]);
}

#[test]
fn what_is_free_is_asked_of_the_card() {
    let c = card();
    c.fake.set_space("uuid:X", 10, 7);
    assert_eq!(c.store().free(), Some(7));
}
