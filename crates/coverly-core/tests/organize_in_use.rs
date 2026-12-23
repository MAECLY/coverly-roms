//! «Organise loose files» to another disk while a program has a file open:
//! it writes in it whenever it likes, so that file is never deleted,
//! whatever copy of it is elsewhere.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use coverly_core::cache::Cache;
use coverly_core::dedupe::testing::pin_mtime;
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::organize::{
    apply_organize, plan_organize, ApplyEnv, ItemStatus, MetaProbe, OrganizeEnv, OrganizeOptions,
    OrganizePlan, OrganizeReport, TransferMode,
};
use coverly_core::profiles::builtin_profiles;
use coverly_core::systems::SystemDb;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::{
    set_copy_fault, undo_job, Collision, CopyStage, JobKind, JobMeta, MoveOutcome, UndoReport,
    WriteError, Writer,
};
use tempfile::TempDir;

struct NoCloud;

impl MetaProbe for NoCloud {
    fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
        false
    }
}

thread_local! {
    /// What is opened, when, and by whom.
    static OPENS: RefCell<Option<(CopyStage, PathBuf)>> = const { RefCell::new(None) };
    static HELD: RefCell<Option<File>> = const { RefCell::new(None) };
}

/// The save as an emulator has it: open to read and to write.
fn open(path: &Path) -> File {
    let mut how = File::options();
    how.read(true).write(true).open(path).unwrap()
}

fn save(file: &mut File, bytes: &[u8]) {
    file.seek(SeekFrom::Start(0)).unwrap();
    file.write_all(bytes).unwrap();
}

/// Every file goes to another disk, and is opened when [`OPENS`] says.
fn across(stage: CopyStage, path: &Path) -> Option<io::Error> {
    let now = OPENS.with(|o| {
        let is_it = |(at, name): &mut (CopyStage, PathBuf)| {
            let end = name.to_string_lossy();
            *at == stage && path.to_string_lossy().ends_with(&*end)
        };
        o.borrow_mut().take_if(is_it).is_some()
    });
    if now {
        HELD.with(|h| *h.borrow_mut() = Some(open(path)));
    }
    (stage == CopyStage::Rename).then(|| io::Error::from(io::ErrorKind::CrossesDevices))
}

struct Fx {
    _tmp: TempDir,
    pile: PathBuf,
    card: PathBuf,
    data: PathBuf,
    plan: OrganizePlan,
}

/// A game and its save in a pile, to go to a card.
fn aurora() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let dirs = ["pile", "card", "data"].map(|d| base.join(d));
    dirs.iter().for_each(|d| fs::create_dir(d).unwrap());
    let [pile, card, data] = dirs;
    for (n, (name, bytes)) in [("Aurora.gba", &fx::gba()[..]), ("Aurora.sav", b"save 0001")]
        .into_iter()
        .enumerate()
    {
        fs::write(pile.join(name), bytes).unwrap();
        pin_mtime(&pile.join(name), n as u64);
    }
    let opts = OrganizeOptions {
        layout: "coverly-library".into(),
        target: Some(card.clone()),
        mode: Some(TransferMode::Move),
        offline: true,
        ..OrganizeOptions::default()
    };
    let (db, profiles, cache) = (
        SystemDb::builtin(),
        builtin_profiles(),
        Cache::in_memory().unwrap(),
    );
    let env = OrganizeEnv {
        db: &db,
        profiles: &profiles,
        cache: &cache,
        dats: None,
        probe: &NoCloud,
        online: None,
        titles: None,
        now: SystemTime::now(),
    };
    let plan = plan_organize(&pile, &opts, &env, &|_| {}, &AtomicBool::new(false)).unwrap();
    Fx {
        _tmp: tmp,
        pile,
        card,
        data,
        plan,
    }
}

impl Fx {
    fn apply(&self) -> OrganizeReport {
        let env = ApplyEnv {
            data_dir: &self.data,
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        };
        set_copy_fault(Some(across));
        let report = apply_organize(&self.plan, &env);
        set_copy_fault(None);
        report.unwrap()
    }
    fn undo(&self, job: &str) -> Result<UndoReport, WriteError> {
        set_copy_fault(Some(across));
        let report = undo_job(&self.data, job);
        set_copy_fault(None);
        report
    }
}

/// The files below `dir` by their name, with their first bytes.
fn names(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let (mut out, mut todo) = (BTreeMap::new(), vec![dir.to_path_buf()]);
    while let Some(dir) = todo.pop() {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                todo.push(e.path());
            } else {
                let mut bytes = fs::read(e.path()).unwrap();
                bytes.truncate(9);
                out.insert(e.file_name().to_string_lossy().into_owned(), bytes);
            }
        }
    }
    out
}

fn stays(f: &Fx, report: &OrganizeReport, mut file: File, whole: bool) {
    save(&mut file, b"save 0002");
    let here = names(&f.pile);
    assert_eq!(here.get("Aurora.sav").unwrap(), b"save 0002", "{report:#?}");
    assert_eq!(here.contains_key("Aurora.gba"), whole, "{report:#?}");
    let there = names(&f.card);
    assert_eq!(there.get("Aurora.sav").unwrap(), b"save 0001");
    assert!(there.contains_key("Aurora.gba"));
    assert_eq!(report.items[0].status, ItemStatus::CopiedNotRemoved);
    let said = serde_json::to_value(&report.items[0]).unwrap();
    let sav = f.pile.join("Aurora.sav");
    assert_eq!(said["in_use"], serde_json::json!([sav]), "{said:#}");
}

#[test]
fn a_game_with_its_save_open_stays_too() {
    let f = aurora();
    let file = open(&f.pile.join("Aurora.sav"));
    let report = f.apply();
    stays(&f, &report, file, true);
}

/// The save is opened while the game is already going.
#[test]
fn a_save_opened_at_the_last_moment_stays() {
    for stage in [CopyStage::Delete, CopyStage::Aside] {
        let f = aurora();
        OPENS.with(|o| *o.borrow_mut() = Some((stage, "Aurora.sav".into())));
        let report = f.apply();
        let file = HELD.with(|h| h.borrow_mut().take()).unwrap();
        stays(&f, &report, file, false);
    }
}

/// By another program, as it is in a house.
#[cfg(unix)]
#[test]
fn a_save_another_program_has_open_stays() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    let f = aurora();
    let script = "exec 3<>\"$0\"; echo open; read go; printf 'save 0002' >&3";
    let mut emulator = Command::new("/bin/sh")
        .args(["-c", script])
        .arg(f.pile.join("Aurora.sav"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = String::new();
    let mut out = BufReader::new(emulator.stdout.take().unwrap());
    out.read_line(&mut said).unwrap();
    let report = f.apply();
    emulator.stdin.take().unwrap().write_all(b"go\n").unwrap();
    assert!(emulator.wait().unwrap().success());
    let here = names(&f.pile);
    assert_eq!(
        here.get("Aurora.sav").map(Vec::as_slice),
        Some(&b"save 0002"[..]),
        "{report:#?}"
    );
}

/// Reading a file does not make it stay for ever: once closed it goes.
#[test]
fn a_file_closed_in_time_goes() {
    let f = aurora();
    let reader = open(&f.pile.join("Aurora.sav"));
    let closes = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        drop(reader);
    });
    let report = f.apply();
    closes.join().unwrap();
    assert_eq!(report.items[0].status, ItemStatus::Moved);
    assert!(names(&f.pile).is_empty());
}

/// What the undo left behind, and which of it is open.
fn waiting(undone: Result<UndoReport, WriteError>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let Err(WriteError::Unfinished { left, open, .. }) = undone else {
        panic!("{undone:#?}");
    };
    (left.into_iter().map(|(path, _)| path).collect(), open)
}

/// It is being played where it is now: the undo leaves it there, whole, and
/// says which file to close. Undoing the job again brings it back.
#[test]
fn an_undo_leaves_a_game_that_is_open() {
    for saves in [false, true] {
        let f = aurora();
        let report = f.apply();
        assert_eq!(report.items[0].status, ItemStatus::Moved);
        let sav = report.items[0].targets.iter();
        let sav = sav.clone().find(|p| p.ends_with("Aurora.sav")).unwrap();
        let mut file = open(sav);
        let job = report.job.as_deref().unwrap();
        let undone = f.undo(job);
        let said = undone.as_ref().unwrap_err().to_string();
        assert!(said.contains("close it"), "{said}");
        let (left, open) = waiting(undone);
        assert!(names(&f.pile).is_empty());
        assert_eq!((left.len(), &open[..]), (2, std::slice::from_ref(sav)));
        if saves {
            save(&mut file, b"save 0002");
        }
        drop(file);
        let undone = f.undo(job).unwrap();
        assert!(names(&f.pile).contains_key("Aurora.gba"), "{undone:#?}");
        if saves {
            // Written since: it is not what the job moved.
            assert_eq!(names(&f.card).get("Aurora.sav").unwrap(), b"save 0002");
            assert_eq!(undone.skipped_modified, std::slice::from_ref(sav));
        } else {
            assert_eq!(names(&f.pile).get("Aurora.sav").unwrap(), b"save 0001");
            assert!(names(&f.card).is_empty(), "{undone:#?}");
        }
    }
}

fn one_file_undone(copy: bool) {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let [pile, card, data] = ["pile", "card", "data"].map(|d| base.join(d));
    for dir in [&pile, &card, &data] {
        fs::create_dir(dir).unwrap();
    }
    let (from, to) = (pile.join("Aurora.sav"), card.join("Aurora.sav"));
    fs::write(&from, b"save 0001").unwrap();
    let meta = JobMeta {
        kind: JobKind::Organize,
        source_root: Some(pile),
        ..JobMeta::default()
    };
    set_copy_fault(Some(across));
    let mut w = Writer::begin_with(&card, &data, meta).unwrap();
    if copy {
        w.copy_file(&from, &to, Collision::Skip, Some(0)).unwrap();
    } else {
        let done = w.move_file(&from, &to, Collision::Skip, Some(0)).unwrap();
        assert!(matches!(done, MoveOutcome::Moved { .. }));
    }
    let job = w.finish().unwrap();
    let file = open(&to);
    let (left, held) = waiting(undo_job(&data, &job));
    assert_eq!(
        (&left[..], &held[..]),
        (&[to.clone()][..], &[to.clone()][..])
    );
    assert_eq!(fs::read(&to).unwrap(), b"save 0001");
    assert_eq!(from.exists(), copy, "no second copy is left behind");
    drop(file);
    undo_job(&data, &job).unwrap();
    set_copy_fault(None);
    assert!(from.exists() && !to.exists());
}

#[test]
fn an_undo_leaves_a_moved_file_that_is_open() {
    one_file_undone(false);
}

#[test]
fn an_undo_leaves_a_copy_that_is_open() {
    one_file_undone(true);
}
