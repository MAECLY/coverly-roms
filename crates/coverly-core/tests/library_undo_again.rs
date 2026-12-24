//! An undo that could not end, or a job that was stopped, and then the user
//! put a file back by hand: undoing again finds everything the job took at
//! its place, as on a copy of the disk made before the job. The right disk is
//! told by when those files came, and a copy of it is still refused.
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use coverly_core::library::job_disks::{check_job_disks, job_disks};
use coverly_core::library::LibraryDbError;
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::write::{
    list_jobs, set_copy_fault, undo_job, Collision, CopyStage, JobKind, JobMeta, JobSummary,
    JournalTag, WriteError, Writer,
};
use tempfile::TempDir;

const GAMES: [&str; 5] = ["Alpha", "Bravo", "Carlos", "Delta", "Echo"];
/// Two more stay in the library.
const STAY: [&str; 3] = ["Xeno", "Yoga", "Zulu"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Library {
    /// On a disk with an identity.
    Named,
    /// On one without, told by the number it got when it was formatted.
    Serial,
    /// On one with neither: told by its folder.
    Plain,
}

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    fake: FakeResolver,
    games: Vec<&'static str>,
}

fn across(stage: CopyStage, _: &Path) -> Option<std::io::Error> {
    (stage == CopyStage::Rename).then(|| std::io::ErrorKind::CrossesDevices.into())
}

impl Fx {
    /// `n` games to set aside in a library, and the copy of it that was made
    /// before.
    fn new(library: Library, n: usize) -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let fake = FakeResolver::new([(base.as_path(), "uuid:MAC")]);
        let f = Fx {
            _tmp: tmp,
            base,
            fake,
            games: GAMES[..n].to_vec(),
        };
        for dir in [f.library(), f.copy()] {
            for game in f.games.iter().chain(&STAY) {
                put(&dir.join(rel(game)), game.as_bytes());
            }
        }
        fs::create_dir_all(f.aside()).unwrap();
        f.fake.mount(&f.aside(), "uuid:CARD");
        let id = match library {
            Library::Named => "uuid:LIB".to_string(),
            _ => format!("path:{}", f.library().display()),
        };
        f.fake.mount(&f.library(), &id);
        if library == Library::Serial {
            f.fake.set_serial(&id, 7);
        }
        f
    }

    fn library(&self) -> PathBuf {
        self.base.join("lib")
    }

    fn copy(&self) -> PathBuf {
        self.base.join("copy")
    }

    /// The quarantine, on another disk.
    fn aside(&self) -> PathBuf {
        self.base.join("card")
    }

    /// Sets the games aside, and is stopped before its end unless `ends`.
    fn set_aside(&self, ends: bool) {
        let meta = JobMeta {
            kind: JobKind::Dedupe,
            source_root: Some(self.library()),
            tag: JournalTag {
                disks: job_disks(&self.fake, &self.aside(), Some(&self.library())),
                ..JournalTag::default()
            },
            ..JobMeta::default()
        };
        set_copy_fault(Some(across));
        let mut w = Writer::begin_with(&self.aside(), &self.data(), meta).unwrap();
        for (n, g) in self.games.iter().enumerate() {
            let (from, to) = (self.library().join(rel(g)), self.aside().join(rel(g)));
            w.move_file(&from, &to, Collision::Skip, Some(n)).unwrap();
        }
        if ends {
            w.finish().unwrap();
        } else {
            drop(w);
        }
    }

    fn data(&self) -> PathBuf {
        self.base.join("data")
    }

    fn job(&self) -> JobSummary {
        list_jobs(&self.data()).unwrap().remove(0)
    }

    fn undo(&self) -> Result<(), WriteError> {
        set_copy_fault(Some(across));
        undo_job(&self.data(), &self.job().job).map(drop)
    }

    /// Undoes it with the last game open: that one stays aside.
    fn undo_with_one_open(&self) {
        let last = self.aside().join(rel(self.games.last().unwrap()));
        let open = File::options().read(true).write(true).open(last).unwrap();
        let out = self.undo();
        assert!(matches!(out, Err(WriteError::Unfinished { .. })), "{out:?}");
        drop(open);
    }

    /// Every game still aside is copied back by hand, or another file gets
    /// its name.
    fn by_hand(&self, other: bool) {
        for game in &self.games {
            let place = self.library().join(rel(game));
            if !place.exists() {
                let bytes = if other { b"OTHER" } else { game.as_bytes() };
                put(&place, bytes);
            }
        }
    }

    /// `dir` is mounted where the library was.
    fn swap(&self, dir: &Path) {
        fs::rename(self.library(), self.base.join("lib-away")).unwrap();
        fs::rename(dir, self.library()).unwrap();
    }

    fn is_it(&self) -> bool {
        match check_job_disks(None, &self.fake, &self.job()) {
            Ok(()) => true,
            Err(LibraryDbError::DiskUnconfirmed { path }) => {
                assert_eq!(path, self.library());
                false
            }
            Err(e) => panic!("{e}"),
        }
    }
}

fn rel(game: &str) -> PathBuf {
    ["GBA", game, &format!("{game}.gba")].iter().collect()
}

/// A file with the date every copy of it keeps.
fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
    let date = SystemTime::UNIX_EPOCH + Duration::from_secs(1_577_836_800);
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(date).unwrap();
}

const LIBRARIES: [Library; 3] = [Library::Named, Library::Serial, Library::Plain];

#[test]
fn an_undo_goes_on_after_a_file_was_put_back_by_hand() {
    for library in LIBRARIES {
        for (n, other) in [(1, false), (1, true), (5, false), (5, true)] {
            let what = format!("{library:?}, {n} games, another file {other}");
            let f = Fx::new(library, n);
            f.set_aside(true);
            f.undo_with_one_open();
            assert!(f.is_it(), "{what}: before");
            f.by_hand(other);
            assert!(f.is_it(), "{what}");
            f.undo().unwrap();
            let last = f.games.last().unwrap();
            let there = fs::read(f.library().join(rel(last))).unwrap();
            let expect = if other { b"OTHER" } else { last.as_bytes() };
            assert_eq!(there, expect, "{what}");
            // Nothing is lost: the one whose place is taken stays aside.
            assert_eq!(f.aside().join(rel(last)).exists(), other, "{what}");
        }
    }
}

#[test]
fn a_stopped_job_is_undone_after_a_file_was_put_back_by_hand() {
    for library in LIBRARIES {
        for other in [false, true] {
            let what = format!("{library:?}, another file {other}");
            let f = Fx::new(library, 2);
            f.set_aside(false);
            assert!(f.is_it(), "{what}: before");
            f.by_hand(other);
            assert!(f.is_it(), "{what}");
            f.undo().unwrap();
        }
    }
}

/// The quarantine is in the library. A file that is renamed back keeps its
/// times on a FAT card, so none seems to have come since; but the disk has
/// what the job left there, and a copy made before does not.
#[test]
fn what_is_still_in_the_quarantine_tells_the_disk() {
    for library in LIBRARIES {
        let f = Fx::new(library, 2);
        let quarantine = |g: &str| f.library().join(".aside").join(rel(g));
        let meta = JobMeta {
            kind: JobKind::Dedupe,
            tag: JournalTag {
                disks: job_disks(&f.fake, &f.library(), None),
                ..JournalTag::default()
            },
            ..JobMeta::default()
        };
        let mut w = Writer::begin_with(&f.library(), &f.data(), meta).unwrap();
        for (n, g) in f.games.iter().enumerate() {
            let from = f.library().join(rel(g));
            w.move_file(&from, &quarantine(g), Collision::Skip, Some(n))
                .unwrap();
        }
        w.finish().unwrap();
        f.by_hand(false);
        assert!(!f.is_it(), "{library:?}: no undo began");
        let since = format!("jobs/{}.undoing", f.job().job);
        fs::write(f.data().join(since), "2999-01-01T00:00:00Z").unwrap();
        assert!(f.is_it(), "{library:?}");
        f.swap(&f.copy());
        assert!(!f.is_it(), "{library:?}: a copy");
    }
}

/// The copy has every file the job took, and none came to it since.
#[test]
fn a_copy_of_the_disk_is_refused_after_an_undo_that_did_not_end() {
    let made: Vec<_> = (0..12)
        .map(|n| (LIBRARIES[n % 3], n / 3 % 2 == 0, n / 6 == 0))
        .map(|(library, ends, undone)| (Fx::new(library, 2), library, ends, undone))
        .collect();
    // The copies are of a while ago, not of the two seconds a FAT card takes
    // for one moment.
    std::thread::sleep(Duration::from_millis(3100));
    for (f, library, ends, undone) in made {
        f.set_aside(ends);
        if undone {
            f.undo_with_one_open();
        }
        f.swap(&f.copy());
        // One that was browsed since: its folders have a new file.
        put(&f.library().join("GBA/Alpha/.DS_Store"), b"seen");
        assert!(!f.is_it(), "{library:?}, ended {ends}, undone {undone}");
    }
}

/// A card with neither identity nor number, written again from a backup: its
/// files are all new, and it is not the one the job used.
#[test]
fn a_card_restored_from_a_backup_is_refused() {
    for ends in [true, false] {
        let f = Fx::new(Library::Plain, 2);
        f.set_aside(ends);
        f.undo_with_one_open();
        let restored = f.base.join("restored");
        for game in f.games.iter().chain(&STAY) {
            put(&restored.join(rel(game)), game.as_bytes());
        }
        f.swap(&restored);
        assert!(!f.is_it(), "ended {ends}");
    }
}
