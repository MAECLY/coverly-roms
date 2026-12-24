// A job is undone or resumed on the disk it was done on (storage spec
// S20). A memory card without an identity is told by what is in it: FAT
// gives the first folders of every card the same numbers.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use coverly_core::dedupe::apply::trash_file;
use coverly_core::library::job_disks::{
    check_job_disks, job_disks, organize_disks, still_the_disks,
};
use coverly_core::library::LibraryDbError;
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::{
    list_jobs, set_copy_fault, Collision, CopyStage, DiskId, JobDisks, JobKind, JobMeta,
    JobSummary, JournalTag, Writer,
};
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    fake: FakeResolver,
}

const NAMES: [&str; 5] = ["Alpha", "Bravo", "Carlos", "Delta", "Echo"];

impl Fx {
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(base.join("card")).unwrap();
        fs::create_dir_all(base.join("mac")).unwrap();
        let fake = FakeResolver::new([(base.as_path(), "uuid:MAC")]);
        let f = Fx {
            _tmp: tmp,
            base,
            fake,
        };
        f.fake
            .mount(&f.card(), &format!("path:{}", f.card().display()));
        f
    }

    fn card(&self) -> PathBuf {
        self.base.join("card")
    }

    fn mac(&self) -> PathBuf {
        self.base.join("mac")
    }

    fn put(&self, dir: &Path, game: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(format!("GBA/{game}/{game}.gba"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        at(&path, 1_577_836_800);
        path
    }

    /// Another card in the same slot: the folder, its number and its date
    /// are the ones of the first, as FAT and a factory image make them.
    fn swap(&self, games: &[(&str, &[u8])]) {
        for e in fs::read_dir(self.card()).unwrap().flatten() {
            fs::remove_dir_all(e.path()).unwrap();
        }
        for (game, bytes) in games {
            self.put(&self.card(), game, bytes);
        }
    }

    fn meta(&self, kind: JobKind, from: &Path, to: &Path, extra: &[PathBuf]) -> JobMeta {
        JobMeta {
            kind,
            source_root: Some(from.to_path_buf()),
            extra_roots: extra.to_vec(),
            tag: JournalTag {
                disks: job_disks(&self.fake, to, Some(from)),
                ..JournalTag::default()
            },
            ..JobMeta::default()
        }
    }

    /// Moves `games` from `from` to `to` in one job, and leaves it so.
    fn moved(&self, games: &[&str], from: &Path, to: &Path) -> JobSummary {
        self.job_of(JobKind::Organize, games, from, to, &[])
    }

    fn job_of(
        &self,
        kind: JobKind,
        games: &[&str],
        from: &Path,
        to: &Path,
        extra: &[PathBuf],
    ) -> JobSummary {
        let meta = self.meta(kind, from, to, extra);
        let data = self.base.join("data");
        let mut w = Writer::begin_with(to, &data, meta).unwrap();
        set_copy_fault(Some(|s, _| {
            (s == CopyStage::Rename)
                .then(|| std::io::Error::from(std::io::ErrorKind::CrossesDevices))
        }));
        for (n, g) in games.iter().enumerate() {
            let rel = format!("GBA/{g}/{g}.gba");
            w.move_file(&from.join(&rel), &to.join(&rel), Collision::Skip, Some(n))
                .unwrap();
        }
        set_copy_fault(None);
        w.finish().unwrap();
        self.job()
    }

    fn job(&self) -> JobSummary {
        list_jobs(&self.base.join("data")).unwrap().remove(0)
    }

    /// The job, on a card whose folder has no date, as the root of one.
    fn timeless(&self) -> JobSummary {
        let mut job = self.job();
        let disks = job.disks.as_mut().unwrap();
        for d in disks.root.iter_mut().chain(&mut disks.source) {
            d.born = None;
        }
        job
    }

    fn is_it(&self, job: &JobSummary) -> bool {
        match check_job_disks(None, &self.fake, job) {
            Ok(()) => true,
            Err(LibraryDbError::DiskUnconfirmed { path }) => {
                assert_eq!(path, self.card());
                false
            }
            Err(e) => panic!("{e}"),
        }
    }
}

fn at(path: &Path, secs: u64) {
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

fn weak(job: &JobSummary) -> &DiskId {
    let disks: &JobDisks = job.disks.as_ref().unwrap();
    disks
        .root
        .iter()
        .chain(&disks.source)
        .find(|d| d.weak)
        .unwrap()
}

#[test]
fn another_card_with_the_same_folder_number_is_not_the_disk() {
    let f = Fx::new();
    for g in NAMES {
        f.put(&f.card(), g, g.as_bytes());
    }
    f.put(&f.mac(), "Advance", &[1; 600]);
    let job = f.moved(&["Advance"], &f.mac(), &f.card());
    assert!(f.is_it(&job));
    let folder = weak(&job).folder;

    // Another card, with a game of the same name, size and time.
    f.swap(&[("Xeno", b"x"), ("Zulu", b"z"), ("Advance", &[2; 600])]);
    assert_eq!(
        folder,
        job_disks(&f.fake, &f.card(), None)
            .unwrap()
            .root
            .unwrap()
            .folder
    );
    assert!(!f.is_it(&job));

    // The first one again, its files under other numbers.
    let mut games: BTreeMap<&str, &[u8]> = NAMES.map(|g| (g, g.as_bytes())).into();
    games.insert("Advance", &[1; 600]);
    f.swap(&games.into_iter().collect::<Vec<_>>());
    assert!(f.is_it(&job));
}

/// Two cards of one factory image have most of their games in common: the
/// bytes of what the job left there tell them apart.
#[test]
fn what_the_job_left_tells_two_alike_cards_apart() {
    let f = Fx::new();
    let stock: Vec<(&str, &[u8])> = NAMES.map(|g| (g, g.as_bytes())).into();
    f.swap(&stock);
    f.put(&f.mac(), "Advance", &[1; 600]);
    let job = f.moved(&["Advance"], &f.mac(), &f.card());
    let with = |bytes: &'static [u8]| [stock.clone(), vec![("Advance", bytes)]].concat();
    f.swap(&with(&[2; 600]));
    assert!(!f.is_it(&job));
    f.swap(&with(&[1; 600]));
    assert!(f.is_it(&job));
}

#[test]
fn an_empty_card_is_known_by_what_the_job_left() {
    let f = Fx::new();
    f.put(&f.mac(), "Advance", &[1; 600]);
    let job = f.moved(&["Advance"], &f.mac(), &f.card());
    assert!(weak(&job).files.is_empty());
    assert!(f.is_it(&job));
    f.swap(&[("Advance", &[2; 600])]);
    assert!(!f.is_it(&job));
    // A third card, empty: its undo would find nothing and end.
    f.swap(&[]);
    assert!(!f.is_it(&job));
    f.swap(&[("Advance", &[1; 600])]);
    assert!(f.is_it(&job));
}

/// What a job takes from a card does not make it another one.
#[test]
fn a_card_a_job_emptied_is_still_the_disk() {
    let f = Fx::new();
    for g in NAMES {
        f.put(&f.card(), g, g.as_bytes());
    }
    let job = f.moved(&NAMES[..3], &f.card(), &f.mac());
    assert_eq!(weak(&job).files.len(), 2);
    assert!(f.is_it(&job));
    let job = f.moved(&NAMES[3..], &f.card(), &f.mac());
    assert!(weak(&job).files.is_empty());
    assert!(f.is_it(&job));
    // Its folders are there and no file: other games are another card.
    f.swap(&[("Xeno", b"x")]);
    let mut other = f.job();
    // Not even the date of the folder says, as at the root of a card.
    other.disks.as_mut().unwrap().source.as_mut().unwrap().born = None;
    assert!(!f.is_it(&other));
}

/// FAT keeps the time on the clock: it reads an hour off after a change.
#[test]
fn the_clock_of_the_wall_does_not_make_it_another() {
    let f = Fx::new();
    for g in NAMES {
        f.put(&f.card(), g, g.as_bytes());
    }
    f.put(&f.mac(), "Advance", &[1; 600]);
    let job = f.moved(&["Advance"], &f.mac(), &f.card());
    for (hours, same) in [(1, true), (-9, true), (500, false)] {
        for g in NAMES {
            let path = f.card().join(format!("GBA/{g}/{g}.gba"));
            at(&path, (1_577_836_800 + hours * 3600) as u64);
        }
        assert_eq!(f.is_it(&job), same, "{hours}");
    }
}

/// Every disk made from one image has its identity: the one the job used
/// is told by what the job did.
#[test]
fn a_copy_of_the_card_is_not_the_disk() {
    let cards = NAMES.map(|n| (n, &b"a game"[..]));
    for weak in [false, true] {
        for to_card in [true, false] {
            let f = Fx::new();
            if !weak {
                f.fake.mount(&f.card(), "uuid:CARD");
            }
            for (game, bytes) in cards {
                f.put(&f.card(), game, bytes);
            }
            f.put(&f.mac(), "Zulu", b"another");
            let job = match to_card {
                true => f.moved(&["Zulu"], &f.mac(), &f.card()),
                false => f.moved(&["Alpha"], &f.card(), &f.mac()),
            };
            assert!(f.is_it(&job), "{weak} {to_card}");
            f.swap(&cards);
            assert!(!f.is_it(&job), "{weak} {to_card}");
        }
    }
}

/// Loose files put in order on a card without an identity: they are looked
/// for where the job put them, or no undo of it could ever run.
#[test]
fn a_card_whose_files_the_job_put_in_order_is_still_the_disk() {
    for games in [&NAMES[..], &NAMES[..1]] {
        let f = Fx::new();
        let tidy = |g: &str| f.card().join(format!("GBA/{g}/{g}.gba"));
        for g in games {
            let loose = f.card().join(format!("{g}.gba"));
            fs::write(&loose, g.as_bytes()).unwrap();
            at(&loose, 1_577_836_800);
        }
        let meta = JobMeta {
            kind: JobKind::Organize,
            source_root: Some(f.card()),
            tag: JournalTag {
                disks: job_disks(&f.fake, &f.card(), Some(&f.card())),
                ..JournalTag::default()
            },
            ..JobMeta::default()
        };
        let mut w = Writer::begin_with(&f.card(), &f.base.join("data"), meta).unwrap();
        for (n, g) in games.iter().enumerate() {
            w.move_file(
                &f.card().join(format!("{g}.gba")),
                &tidy(g),
                Collision::Skip,
                Some(n),
            )
            .unwrap();
        }
        w.finish().unwrap();
        let job = f.job();
        assert!(f.is_it(&job), "{games:?}");
        // The card alone in the Mac, after one like it: it has a number now.
        f.fake.mount(&f.card(), "uuid:CARD");
        assert!(f.is_it(&job), "{games:?}");
        f.swap(&[("Xeno", b"x"), ("Zulu", b"z")]);
        assert!(!f.is_it(&job), "{games:?}");
    }
}

/// The files of a folder are only deleted once all of them are copied: a
/// move stopped half way has lines of finished copies and every original in
/// its place, as a copy of the disk would.
#[test]
fn a_folder_stopped_half_way_is_still_on_its_disks() {
    let f = Fx::new();
    let mac = f.base.join("mac");
    for n in 0..3 {
        let track = mac.join(format!("PS/Aurora/track {n}.bin"));
        fs::create_dir_all(track.parent().unwrap()).unwrap();
        fs::write(track, [n; 4000]).unwrap();
    }
    f.fake.mount(&f.card(), "uuid:CARD");
    f.put(&f.card(), "Alpha", b"a");
    let meta = JobMeta {
        kind: JobKind::Organize,
        source_root: Some(mac.clone()),
        tag: JournalTag {
            disks: job_disks(&f.fake, &f.card(), Some(&mac)),
            ..JournalTag::default()
        },
        ..JobMeta::default()
    };
    let mut w = Writer::begin_with(&f.card(), &f.base.join("data"), meta).unwrap();
    set_copy_fault(Some(|s, p| match s {
        CopyStage::Rename => Some(std::io::ErrorKind::CrossesDevices.into()),
        CopyStage::Verify if p.ends_with("track 2.bin") => {
            Some(std::io::ErrorKind::StorageFull.into())
        }
        _ => None,
    }));
    let to = f.card().join("PS/Aurora");
    let r = w.move_dir(
        &mac.join("PS/Aurora"),
        &to,
        Collision::Skip,
        Some(0),
        &mut |_| {},
    );
    set_copy_fault(None);
    assert!(r.is_err());
    drop(w);
    let job = f.job();
    assert!(job.trace.took.is_empty() && !job.trace.made.is_empty());
    assert!(f.is_it(&job));
    fs::remove_dir_all(&to).unwrap();
    assert!(!f.is_it(&job), "nothing that the job left is there");
}

/// A job that also writes in the data folder of an emulator, on a card of
/// its own: with that card away or another one there, it is not undone.
#[test]
fn the_card_of_an_emulator_is_asked_for_too() {
    let f = Fx::new();
    let mac = f.base.join("mac");
    let lib = f.base.join("lib");
    fs::create_dir_all(&lib).unwrap();
    let mod_ = mac.join("romfs/a.bin");
    fs::create_dir_all(mod_.parent().unwrap()).unwrap();
    fs::write(&mod_, b"a mod").unwrap();
    f.fake.mount(&f.card(), "uuid:EMU");
    let data = f.card().join("azahar");
    fs::create_dir_all(&data).unwrap();
    let data = data.canonicalize().unwrap();
    let meta = JobMeta {
        kind: JobKind::Organize,
        source_root: Some(mac.clone()),
        extra_roots: vec![data.clone()],
        tag: JournalTag {
            disks: organize_disks(&f.fake, &lib, Some(&mac), &[&data]),
            ..JournalTag::default()
        },
        ..JobMeta::default()
    };
    let mut w = Writer::begin_with(&lib, &f.base.join("data"), meta).unwrap();
    let there = data.join("load/mods/a.bin");
    w.move_file(&mod_, &there, Collision::Skip, Some(0))
        .unwrap();
    w.finish().unwrap();
    let job = f.job();
    let check = |job: &JobSummary| check_job_disks(None, &f.fake, job);
    check(&job).unwrap();
    let refused = |r: Result<(), LibraryDbError>| match r {
        Err(LibraryDbError::DiskUnconfirmed { path }) => assert_eq!(path, data),
        other => panic!("{other:?}"),
    };
    f.fake.mount(&f.card(), "uuid:OTHER");
    refused(check(&job));
    f.fake.mount(&f.card(), "uuid:EMU");
    // Away: the undo itself does not take what is there for undone either.
    fs::rename(&data, f.base.join("away")).unwrap();
    refused(check(&job));
    let trash = coverly_core::write::trash::FakeTrash::new(f.base.join("trash"));
    let r = coverly_core::write::undo_job_with(&f.base.join("data"), &job.job, &trash);
    assert!(r.is_err());
    fs::rename(f.base.join("away"), &data).unwrap();
    coverly_core::write::undo_job_with(&f.base.join("data"), &job.job, &trash).unwrap();
    assert_eq!(fs::read(&mod_).unwrap(), b"a mod");
}

/// A card without an identity and the computer: whatever the job took from
/// the card is in the computer as it was left, which says nothing of the
/// card. Another one in its place would be given files that are not its own.
#[test]
fn what_is_on_another_disk_does_not_say_which_card_it_is() {
    for kind in [JobKind::Organize, JobKind::Dedupe] {
        for games in 1..=NAMES.len() {
            for taken in 1..=games {
                let f = Fx::new();
                for g in &NAMES[..games] {
                    f.put(&f.card(), g, g.as_bytes());
                }
                let job = f.job_of(kind, &NAMES[..taken], &f.card(), &f.mac(), &[]);
                let why = format!("{kind:?}, {taken} of {games}");
                assert!(f.is_it(&job), "{why}");
                f.swap(&[("Xeno", b"x")]);
                assert!(!f.is_it(&f.timeless()), "{why}");
            }
        }
    }
}

/// Files of a card put in order, and one of them in the data folder of an
/// emulator in the computer.
#[test]
fn the_folder_of_an_emulator_does_not_say_which_card_it_is() {
    for games in 1..=NAMES.len() {
        let f = Fx::new();
        for g in &NAMES[..games] {
            f.put(&f.card(), g, g.as_bytes());
        }
        let data = f.mac().join("azahar");
        fs::create_dir_all(&data).unwrap();
        let meta = JobMeta {
            kind: JobKind::Organize,
            source_root: Some(f.card()),
            extra_roots: vec![data.clone()],
            tag: JournalTag {
                disks: organize_disks(&f.fake, &f.card(), Some(&f.card()), &[&data]),
                ..JournalTag::default()
            },
            ..JobMeta::default()
        };
        let mut w = Writer::begin_with(&f.card(), &f.base.join("data"), meta).unwrap();
        set_copy_fault(Some(|s, _| {
            (s == CopyStage::Rename)
                .then(|| std::io::Error::from(std::io::ErrorKind::CrossesDevices))
        }));
        w.move_file(
            &f.card().join("GBA/Alpha/Alpha.gba"),
            &data.join("Alpha.gba"),
            Collision::Skip,
            Some(0),
        )
        .unwrap();
        set_copy_fault(None);
        w.finish().unwrap();
        assert!(f.is_it(&f.job()), "{games}");
        f.swap(&[("Xeno", b"x")]);
        assert!(!f.is_it(&f.timeless()), "{games}");
    }
}

/// Of a few games, one that the user deletes is much of what a card is
/// known by. What the job set aside there, in its Trash too, is on no other.
#[test]
fn a_small_card_is_known_by_what_the_job_set_aside_there() {
    for trash in [false, true] {
        let f = Fx::new();
        for g in &NAMES[..2] {
            f.put(&f.card(), g, g.as_bytes());
        }
        let from = f.card().join("GBA/Alpha/Alpha.gba");
        let meta = f.meta(JobKind::Dedupe, &f.card(), &f.card(), &[]);
        let mut w = Writer::begin_with(&f.card(), &f.base.join("data"), meta).unwrap();
        let bin = FakeTrash::new(f.card().join(".Trashes"));
        if trash {
            trash_file(&mut w, &bin, &from, Some(0)).unwrap();
        } else {
            let to = f.card().join("_Duplicados/GBA/Alpha/Alpha.gba");
            w.move_file(&from, &to, Collision::Skip, Some(0)).unwrap();
        }
        w.finish().unwrap();
        fs::remove_file(f.card().join("GBA/Bravo/Bravo.gba")).unwrap();
        assert!(f.is_it(&f.timeless()), "{trash}");
        f.swap(&[("Xeno", b"x")]);
        assert!(!f.is_it(&f.timeless()), "{trash}");
    }
}

/// The Trash of the computer is as it was left whatever card is in.
#[test]
fn the_trash_of_another_disk_does_not_say_which_card_it_is() {
    let f = Fx::new();
    f.put(&f.card(), "Alpha", b"a");
    let from = f.card().join("GBA/Alpha/Alpha.gba");
    let meta = f.meta(JobKind::Dedupe, &f.card(), &f.card(), &[]);
    let mut w = Writer::begin_with(&f.card(), &f.base.join("data"), meta).unwrap();
    let bin = FakeTrash::new(f.mac().join("trash"));
    trash_file(&mut w, &bin, &from, Some(0)).unwrap();
    w.finish().unwrap();
    f.swap(&[("Xeno", b"x")]);
    assert!(!f.is_it(&f.timeless()));
}

/// Windows may name the slot and not the card: the number a card got when it
/// was formatted tells them apart, and is enough for one with no other name.
#[test]
fn the_number_of_a_card_tells_it_from_another_in_its_slot() {
    for id in ["guid:SLOT", "path:/card"] {
        let f = Fx::new();
        f.fake.unmount(&f.card());
        f.fake.mount(&f.card(), id);
        f.fake.set_serial(id, 1);
        for g in &NAMES[..2] {
            f.put(&f.card(), g, g.as_bytes());
        }
        let job = f.moved(&["Alpha"], &f.card(), &f.mac());
        fs::remove_file(f.card().join("GBA/Bravo/Bravo.gba")).unwrap();
        assert!(f.is_it(&f.timeless()), "{id}");
        f.fake.set_serial(id, 2);
        assert!(!f.is_it(&job), "{id}");
        let disks = job.disks.as_ref().unwrap();
        assert!(still_the_disks(&f.fake, disks, &f.mac(), &f.card()).is_err());
    }
}
