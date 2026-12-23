// A job is undone or resumed on the disk it was done on (storage spec
// S20). A memory card without an identity is told by what is in it: FAT
// gives the first folders of every card the same numbers.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use coverly_core::library::job_disks::{check_job_disks, job_disks};
use coverly_core::library::LibraryDbError;
use coverly_core::volumes::testing::FakeResolver;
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

    /// Moves `games` from `from` to `to` in one job, and leaves it so.
    fn moved(&self, games: &[&str], from: &Path, to: &Path) -> JobSummary {
        let meta = JobMeta {
            kind: JobKind::Organize,
            source_root: Some(from.to_path_buf()),
            tag: JournalTag {
                disks: job_disks(&self.fake, to, Some(from)),
                ..JournalTag::default()
            },
            ..JobMeta::default()
        };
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
