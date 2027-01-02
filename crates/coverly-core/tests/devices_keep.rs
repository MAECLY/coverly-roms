//! What is kept on the computer of what leaves a card (devices spec V33): a
//! file is whole before the manifest names it, and nothing goes by itself.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use coverly_core::devices::copy::{set_copy_cut, set_copy_hook, Act, Step};
use coverly_core::devices::journal::{device_job, DeviceJournal, DeviceTag};
use coverly_core::devices::keep::{
    empty_kept, list_kept, Elsewhere, KeepFail, Keeper, KeptJob, NewKept,
};
use coverly_core::devices::DeviceError;
use coverly_core::library::new_id;
use coverly_core::write::{list_jobs, prune_jobs_at};
use tempfile::TempDir;

struct Place {
    _tmp: TempDir,
    base: PathBuf,
    tag: DeviceTag,
    roots: HashMap<String, PathBuf>,
}

impl Place {
    fn new() -> Place {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        for dir in ["card", "lib", "data", "db"] {
            std::fs::create_dir(base.join(dir)).unwrap();
        }
        let roots = HashMap::from([("root".to_string(), base.join("lib"))]);
        let tag = DeviceTag {
            device: new_id(),
            storage: new_id(),
            library: new_id(),
            nickname: "Mi consola".into(),
            volume_id: "uuid:CARD".into(),
            volume_weak: false,
            serial: None,
            label: None,
            rel_path: String::new(),
            card_id: None,
        };
        Place {
            _tmp: tmp,
            base,
            tag,
            roots,
        }
    }

    fn data(&self) -> PathBuf {
        self.base.join("data")
    }

    fn begin(&self) -> DeviceJournal {
        let card = self.base.join("card");
        DeviceJournal::begin(&card, &self.data(), self.tag.clone(), None, &[]).unwrap()
    }

    fn on_card(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.base.join("card").join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn keep(&self, job: &str, name: &str, elsewhere: Option<Elsewhere>) -> Result<(), KeepFail> {
        let mut keeper = Keeper::open(&self.data(), self.tag.clone(), job).unwrap();
        let from = self.base.join("card").join(name);
        let new = NewKept {
            place: name.into(),
            title: format!("Game {name}"),
            system: "snes".into(),
            game: None,
            item: 0,
            list_entry: None,
            elsewhere,
        };
        keeper.add(&from, new, &AtomicBool::new(false)).map(|_| ())
    }

    fn listed(&self) -> Vec<KeptJob> {
        list_kept(&self.data(), &self.roots).unwrap()
    }

    fn dir(&self, job: &str) -> PathBuf {
        self.data()
            .join("devices-kept")
            .join(&self.tag.device)
            .join(job)
    }

    fn empty(&self, job: &str, also_only: bool) -> Result<usize, DeviceError> {
        let jobs = [job.to_string()];
        let done = empty_kept(
            &self.base.join("db"),
            &self.data(),
            &self.roots,
            &jobs,
            also_only,
        )?;
        Ok(done.files)
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = (std::fs::read_dir(dir).into_iter().flatten().flatten())
        .map(|e| e.file_name().into_string().unwrap())
        .collect();
    out.sort();
    out
}

#[test]
fn a_kept_file_is_whole_and_the_manifest_is_enough_to_know_it() {
    let p = Place::new();
    let job = p.begin().finish().unwrap();
    p.on_card("A.sfc", b"the only one");
    p.keep(&job, "A.sfc", None).unwrap();
    let [kept] = &p.listed()[..] else { panic!() };
    assert_eq!((&*kept.job, kept.tag.as_ref()), (&*job, Some(&p.tag)));
    let [file] = &kept.files[..] else { panic!() };
    assert_eq!((&*file.place, file.size), ("A.sfc", 12));
    assert_eq!(
        std::fs::read(p.dir(&job).join(&file.name)).unwrap(),
        b"the only one"
    );
    assert!(kept.lost.is_empty() && kept.unnamed.is_empty() && !kept.unreadable);
    // The card is only read.
    assert_eq!(names(&p.base.join("card")), ["A.sfc"]);
}

/// Two files with the same name in two folders of the card, and one again.
#[test]
fn no_file_takes_the_place_of_another() {
    let p = Place::new();
    let job = p.begin().finish().unwrap();
    std::fs::create_dir(p.base.join("card/x")).unwrap();
    p.on_card("A.sfc", b"one");
    p.on_card("x/A.sfc", b"another");
    p.keep(&job, "A.sfc", None).unwrap();
    p.keep(&job, "x/A.sfc", None).unwrap();
    p.keep(&job, "A.sfc", None).unwrap();
    let kept = p.listed().remove(0);
    let read = |n: usize| std::fs::read(p.dir(&job).join(&kept.files[n].name)).unwrap();
    assert_eq!(kept.files.len(), 2, "the same file is kept once");
    assert_eq!((read(0), read(1)), (b"one".to_vec(), b"another".to_vec()));
}

const STEPS: [Step; 8] = [
    Step::Temp,
    Step::Part,
    Step::Written,
    Step::Flushed,
    Step::ReadBack,
    Step::Named,
    Step::Kept,
    Step::Manifest,
];

/// Killed at any step, what the manifest names is whole, and what it does not
/// name is listed. Doing it again ends it.
#[test]
fn a_cut_leaves_nothing_that_is_named_and_not_whole() {
    for step in STEPS {
        let p = Place::new();
        let job = p.begin().finish().unwrap();
        p.on_card("A.sfc", b"the only one");
        set_copy_cut(Some((step, 0)));
        let cut = p.keep(&job, "A.sfc", None);
        set_copy_cut(None);
        assert!(matches!(cut, Err(KeepFail::Kill)), "{step:?}");
        for kept in p.listed() {
            for f in &kept.files {
                let bytes = std::fs::read(p.dir(&job).join(&f.name)).unwrap();
                assert_eq!(bytes, b"the only one", "{step:?}");
            }
            let whole = kept.files.len() + kept.unnamed.len();
            let named = matches!(step, Step::Named | Step::Kept | Step::Manifest);
            assert_eq!(whole > 0, named, "{step:?}");
        }
        p.keep(&job, "A.sfc", None).unwrap();
        let kept = p.listed().remove(0);
        assert_eq!(kept.files.len(), 1, "{step:?}");
        assert!(kept.lost.is_empty(), "{step:?}");
        assert!(
            !names(&p.dir(&job)).iter().any(|n| n.ends_with(".tmp")),
            "{step:?}"
        );
    }
}

/// The computer's errors are the computer's, and nothing is named.
#[test]
fn an_error_of_the_computer_keeps_nothing() {
    for step in STEPS.into_iter().filter(|s| *s != Step::Manifest) {
        let p = Place::new();
        let job = p.begin().finish().unwrap();
        p.on_card("A.sfc", b"the only one");
        set_copy_hook(Some(Box::new(move |s, _| match s == step {
            true => Act::Fail(ErrorKind::StorageFull.into()),
            false => Act::Go,
        })));
        let failed = p.keep(&job, "A.sfc", None);
        set_copy_hook(None);
        assert!(matches!(failed, Err(KeepFail::Computer(_))), "{step:?}");
        let named: usize = p.listed().iter().map(|k| k.files.len()).sum();
        assert_eq!(named, 0, "{step:?}");
    }
}

/// The disk of the computer says that it wrote, and has something else.
#[test]
fn what_does_not_come_back_as_it_was_is_not_kept() {
    let p = Place::new();
    let job = p.begin().finish().unwrap();
    p.on_card("A.sfc", b"the only one");
    let done = Rc::new(Cell::new(false));
    let once = done.clone();
    set_copy_hook(Some(Box::new(move |s, path| {
        if s == Step::Flushed && !once.replace(true) {
            std::fs::write(path, b"THE only one").unwrap();
        }
        Act::Go
    })));
    let failed = p.keep(&job, "A.sfc", None);
    set_copy_hook(None);
    assert!(done.get() && matches!(failed, Err(KeepFail::NotKept)));
    assert!(p.listed().iter().all(|k| k.files.is_empty()));
}

#[test]
fn what_no_manifest_names_is_listed_and_one_that_is_broken_hides_nothing() {
    let p = Place::new();
    let job = p.begin().finish().unwrap();
    p.on_card("A.sfc", b"the only one");
    p.keep(&job, "A.sfc", None).unwrap();
    std::fs::write(p.dir(&job).join("9-stray.sfc"), b"stray").unwrap();
    let kept = p.listed().remove(0);
    assert_eq!(kept.unnamed, [("9-stray.sfc".to_string(), 5)]);

    std::fs::write(p.dir(&job).join("manifest.json"), b"{").unwrap();
    let kept = p.listed().remove(0);
    assert!(kept.unreadable && kept.files.is_empty());
    assert_eq!(kept.unnamed.len(), 2);
    // Nor is it written over.
    assert!(Keeper::open(&p.data(), p.tag.clone(), &job).is_err());

    // One that names a file that is not there says so.
    let p = Place::new();
    let job = p.begin().finish().unwrap();
    p.on_card("A.sfc", b"the only one");
    p.keep(&job, "A.sfc", None).unwrap();
    let name = p.listed()[0].files[0].name.clone();
    std::fs::remove_file(p.dir(&job).join(name)).unwrap();
    let kept = p.listed().remove(0);
    assert!(kept.files.is_empty());
    assert_eq!(kept.lost.len(), 1);
}

/// A manifest is a file that anybody may have written.
#[test]
fn a_manifest_leads_nowhere_else() {
    let p = Place::new();
    let job = p.begin().finish().unwrap();
    p.on_card("A.sfc", b"the only one");
    p.keep(&job, "A.sfc", None).unwrap();
    let outside = p.data().join("mine.sfc");
    std::fs::write(&outside, b"the only one").unwrap();
    let manifest = p.dir(&job).join("manifest.json");
    let name = p.listed()[0].files[0].name.clone();
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, text.replace(&name, "../../../mine.sfc")).unwrap();
    assert!(p.listed()[0].files.is_empty());
    p.empty(&job, true).unwrap();
    assert!(outside.is_file());
}

fn copy_in_library(p: &Place) -> Elsewhere {
    let path = p.base.join("lib/A.sfc");
    std::fs::write(&path, b"the same").unwrap();
    let date = path.metadata().unwrap().modified().unwrap();
    let since = date.duration_since(SystemTime::UNIX_EPOCH).unwrap();
    Elsewhere {
        root_id: "root".into(),
        rel_path: "A.sfc".into(),
        size: 8,
        mtime_ns: since.as_nanos() as i64,
    }
}

#[test]
fn the_only_copies_go_only_when_they_are_asked_for() {
    let p = Place::new();
    let job = p.begin().finish().unwrap();
    p.on_card("A.sfc", b"the same");
    p.on_card("B.sfc", b"the only one");
    let elsewhere = copy_in_library(&p);
    p.keep(&job, "A.sfc", Some(elsewhere)).unwrap();
    p.keep(&job, "B.sfc", None).unwrap();
    let only = |p: &Place| {
        let files = p.listed().remove(0).files;
        files.iter().map(|f| f.only_copy).collect::<Vec<_>>()
    };
    assert_eq!(only(&p), [false, true]);
    assert_eq!(p.empty(&job, false).unwrap(), 1);
    assert_eq!(only(&p), [true]);
    assert_eq!(p.empty(&job, true).unwrap(), 1);
    assert!(p.listed().is_empty());
    assert!(!p.dir(&job).exists());
}

/// It had another copy when it was kept, and it does not now.
#[test]
fn a_copy_that_the_library_lost_since_is_an_only_one() {
    for away in [true, false] {
        let mut p = Place::new();
        let job = p.begin().finish().unwrap();
        p.on_card("A.sfc", b"the same");
        let elsewhere = copy_in_library(&p);
        p.keep(&job, "A.sfc", Some(elsewhere)).unwrap();
        match away {
            true => p.roots.clear(),
            false => std::fs::remove_file(p.base.join("lib/A.sfc")).unwrap(),
        }
        assert!(p.listed()[0].files[0].only_copy);
        assert_eq!(p.empty(&job, false).unwrap(), 0);
        assert_eq!(p.listed()[0].files.len(), 1);
    }
}

#[test]
fn nothing_is_emptied_while_its_job_waits() {
    let p = Place::new();
    let journal = p.begin();
    let job = journal.job().to_string();
    p.on_card("A.sfc", b"the only one");
    p.keep(&job, "A.sfc", None).unwrap();
    assert!(p.listed()[0].paused);
    let refused = p.empty(&job, true);
    assert!(matches!(refused, Err(DeviceError::Busy { job: j }) if j == job));
    assert_eq!(p.listed()[0].files.len(), 1);
    journal.finish().unwrap();
    assert_eq!(p.empty(&job, true).unwrap(), 1);
}

/// The journal of a job with kept files knows more than its manifest.
#[test]
fn a_job_with_kept_files_keeps_its_journal() {
    let p = Place::new();
    let job = p.begin().finish().unwrap();
    p.on_card("A.sfc", b"the only one");
    p.keep(&job, "A.sfc", None).unwrap();
    for _ in 0..11 {
        p.begin().finish().unwrap();
    }
    let later = SystemTime::now() + Duration::from_secs(400 * 86_400);
    prune_jobs_at(&p.data(), 10, 90, later).unwrap();
    assert_eq!(list_jobs(&p.data()).unwrap().len(), 11);
    assert!(device_job(&p.data(), &job).is_ok());
    p.empty(&job, true).unwrap();
    prune_jobs_at(&p.data(), 10, 90, later).unwrap();
    assert!(device_job(&p.data(), &job).is_err());
}
