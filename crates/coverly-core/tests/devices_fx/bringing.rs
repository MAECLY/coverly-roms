//! Bringing games from a card to the library.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use coverly_core::consoles::testing::ps3_sfo;
use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::bring::{
    plan_bring, twins_to_read, BringPlan, BringQuery, BroughtGame, NotBrought,
};
use coverly_core::devices::bring_job::{
    bring_games, not_yet, resume_bring, BringEnv, BringOrder, BringReport,
};
use coverly_core::devices::bring_undo::{undo_bring, BringUndo};
use coverly_core::devices::card_file::WriteEnv;
use coverly_core::devices::copy::{set_copy_cut, Act, Step};
use coverly_core::devices::gather::Again;
use coverly_core::devices::pairs::{check_files_with, check_game, pair_games};
use coverly_core::devices::read::ReadEnv;
use coverly_core::devices::DeviceError;
use coverly_core::library::snapshot::{scan_root, sync};
use coverly_core::library::ForbiddenDirs;
use coverly_core::profiles::{builtin_profiles, Profile};
use coverly_core::scan::ScanOptions;
use coverly_core::write::{list_jobs, set_journal_fault, JobSummary};

use crate::copying::{borrowed, Copying, File, CUE};
use crate::devices_fx::{noise, put, tree, T};

pub fn library_layout() -> Profile {
    (builtin_profiles().into_iter())
        .find(|p| p.id == "coverly-library")
        .unwrap()
}

/// What the user asked for besides the games.
#[derive(Clone, Default)]
pub struct Asked {
    pub also_incomplete: HashSet<String>,
    pub other_name: HashSet<String>,
}

/// Every game of the card that is there, by its path.
pub fn there(c: &Copying) -> BTreeMap<String, String> {
    let conn = c.p.f.db.conn();
    let mut query = conn
        .prepare("SELECT rel_path, id FROM device_games WHERE missing_since IS NULL")
        .unwrap();
    let all = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    all.map(Result::unwrap).collect()
}

pub fn plan_only(c: &Copying, games: &[String], asked: &Asked) -> Result<BringPlan, DeviceError> {
    let q = BringQuery {
        systems: &c.p.systems,
        resolver: &c.p.f.fake,
        layout: &library_layout(),
        also_incomplete: &asked.also_incomplete,
        other_name: &asked.other_name,
        cancel: &c.p.cancel,
    };
    let device = c.p.f.db.device(&c.d.id).unwrap();
    plan_bring(&c.p.f.db, &device, &c.card(), games, &q)
}

/// The same, with the proof that it wrote nothing.
pub fn plan_as(c: &Copying, games: &[String], asked: &Asked) -> BringPlan {
    let now = || {
        (
            tree(&c.card()),
            tree(&c.p.f.card),
            c.count("SELECT total_changes()"),
        )
    };
    let before = now();
    let plan = plan_only(c, games, asked).unwrap();
    assert!(before == now(), "a plan wrote something");
    plan
}

/// The plan of all that is on the card.
pub fn plan(c: &Copying) -> BringPlan {
    let ids: Vec<String> = there(c).into_values().collect();
    plan_as(c, &ids, &Asked::default())
}

/// Where each file of the card would go, from the folder of its location.
pub fn places(plan: &BringPlan) -> BTreeMap<String, String> {
    let text = |p: &PathBuf| p.to_str().unwrap().replace('\\', "/");
    (plan.legs.iter().flat_map(|l| &l.plan.items))
        .flat_map(|i| {
            let to = i.target.iter().chain(&i.set_targets);
            i.sources.iter().map(text).zip(to.map(text))
        })
        .collect()
}

/// The files of the only game that comes, in the order they are copied.
pub fn order(plan: &BringPlan) -> Vec<String> {
    let all: Vec<_> = plan.legs.iter().flat_map(|l| &l.plan.items).collect();
    assert_eq!(all.len(), 1, "{plan:#?}");
    let text = |p: &PathBuf| p.to_str().unwrap().replace('\\', "/");
    all[0].sources.iter().map(text).collect()
}

pub fn only(plan: &BringPlan) -> BroughtGame {
    let mut all = plan.games().cloned();
    let one = all.next().unwrap_or_else(|| panic!("{:#?}", plan.left));
    assert!(all.next().is_none());
    one
}

/// Why the only game that does not come stays.
pub fn why(plan: &BringPlan) -> NotBrought {
    assert_eq!(plan.left.len(), 1, "{plan:#?}");
    plan.left[0].why.clone()
}

/// A card with `there` beside a library with `own`.
pub fn with(own: &[File], there: &[File]) -> Copying {
    Copying::new(own, there)
}

/// Another location of the library, `name`, on a disk of its own.
pub fn second_location(c: &mut Copying, name: &str) -> (String, PathBuf) {
    let path = c.p.path(name).join("R");
    std::fs::create_dir_all(&path).unwrap();
    c.p.f.fake.mount(&c.p.path(name), &format!("uuid:{name}"));
    let forbidden = ForbiddenDirs::default();
    let root =
        c.p.f
            .db
            .add_root(&path, &forbidden, &c.p.f.fake)
            .unwrap()
            .id;
    c.more_roots.insert(root.clone(), path.clone());
    (root, path)
}

/// Scans the location `root` at `path` as the app does.
pub fn rescan_at(c: &mut Copying, root: &str, path: &Path) {
    let scanned = coverly_core::library::snapshot::scan_root(
        path,
        &library_layout(),
        &c.p.systems,
        &coverly_core::scan::ScanOptions::default(),
    );
    coverly_core::library::snapshot::sync(&mut c.p.f.db, root, &scanned, 5).unwrap();
}

/// Reads both sides again.
pub fn look(c: &mut Copying) {
    crate::library_fx::rescan(&mut c.p.f, 4);
    let d = c.d.clone();
    c.p.read(&d);
    c.p.gather(&d, Again::Changed);
}

/// Writes a file in the library, and nobody has seen it yet.
pub fn in_library(c: &Copying, rel: &str, body: &[u8]) {
    put(&c.p.root(), rel, body, T);
}

/// A folder game of PS3 on the card, in the folder `name`.
pub fn ps3_game(name: &str) -> Vec<(String, Vec<u8>)> {
    let root = format!("roms/ps3/{name}/PS3_GAME");
    vec![
        (format!("{root}/PARAM.SFO"), ps3_sfo("BLUS30001", "DG")),
        (format!("{root}/USRDIR/EBOOT.BIN"), noise(5000)),
        (format!("{root}/USRDIR/data/level1.dat"), noise(3000)),
    ]
}

/// Reads every game of the card whole, with the one that it is in the
/// library.
pub fn check_all(c: &mut Copying) {
    for id in there(c).into_values() {
        let env = ReadEnv {
            resolver: &c.p.f.fake,
            systems: &c.p.systems,
            answers: &c.p.answers,
            cancel: &c.p.cancel,
        };
        check_game(&mut c.p.f.db, &id, &env, &NoDats, &mut |_, _| {}).unwrap();
    }
}

/// Reads whole the games of the card with no pair that the library may have,
/// with the ones that they may be.
pub fn check_twins(c: &mut Copying) {
    let device = c.p.f.db.device(&c.d.id).unwrap();
    for (id, library) in twins_to_read(&c.p.f.db, &device).unwrap() {
        let env = ReadEnv {
            resolver: &c.p.f.fake,
            systems: &c.p.systems,
            answers: &c.p.answers,
            cancel: &c.p.cancel,
        };
        check_files_with(&mut c.p.f.db, &id, &library, &env, &mut |_, _| {}).unwrap();
    }
    pair_games(&mut c.p.f.db, &c.d.id, &NoDats).unwrap();
}

/// What bringing does, with the scan that the app would do.
pub fn bring_env<R>(
    c: &mut Copying,
    f: impl FnOnce(&mut coverly_core::library::LibraryDb, &BringEnv) -> R,
) -> R {
    let (data, library_dir) = (c.data(), c.p.path("db"));
    let env = BringEnv {
        write: WriteEnv {
            resolver: &c.p.f.fake,
            answers: &c.p.answers,
            forbidden: &c.forbidden,
        },
        library_dir: &library_dir,
        data_dir: &data,
        systems: &c.p.systems,
        layout: &library_layout(),
        scan: &ScanOptions::default(),
        dats: &NoDats,
        cancel: &c.p.cancel,
        progress: &|_| {},
    };
    f(&mut c.p.f.db, &env)
}

/// Brings `plan`, as it was shown.
pub fn bring_plan(
    c: &mut Copying,
    plan: &BringPlan,
    games: &[String],
    asked: &Asked,
) -> Result<BringReport, DeviceError> {
    let (device, stamp) = (c.d.id.clone(), plan.stamp.clone());
    bring_env(c, |db, env| {
        let order = BringOrder {
            device: &device,
            games,
            also_incomplete: &asked.also_incomplete,
            other_name: &asked.other_name,
            stamp: &stamp,
        };
        bring_games(db, &order, env)
    })
}

/// Brings all that the card has.
pub fn try_bring(c: &mut Copying) -> Result<BringReport, DeviceError> {
    let ids: Vec<String> = there(c).into_values().collect();
    let plan = plan_as(c, &ids, &Asked::default());
    bring_plan(c, &plan, &ids, &Asked::default())
}

/// The same, all of it and with nothing written on the card.
pub fn bring(c: &mut Copying) -> BringReport {
    let before = tree(&c.card());
    let report = try_bring(c).unwrap();
    assert_eq!(report.paused, None, "{report:?}");
    assert!(report.only_copies.is_empty(), "{report:?}");
    assert!(tree(&c.card()) == before, "something changed on the card");
    report
}

/// The only job of the import.
pub fn job_of(report: &BringReport) -> String {
    let jobs: Vec<_> = report.legs.iter().filter_map(|l| l.job.clone()).collect();
    assert_eq!(jobs.len(), 1, "{report:?}");
    jobs[0].clone()
}

/// The last job of the computer, when nothing told which one it is.
pub fn last_job(c: &Copying) -> JobSummary {
    list_jobs(&c.data()).unwrap().remove(0)
}

/// The games that the library lists, by their places.
pub fn listed(c: &Copying) -> Vec<String> {
    let conn = c.p.f.db.conn();
    let mut query = conn
        .prepare("SELECT rel_path FROM games WHERE missing_since IS NULL ORDER BY rel_path")
        .unwrap();
    let all = query.query_map([], |r| r.get(0)).unwrap();
    all.map(Result::unwrap).collect()
}

/// A scan of the first location that the user asks for.
pub fn rescan_by_hand(c: &mut Copying) {
    let (root, path) = (c.p.f.root.clone(), c.p.root());
    rescan_hidden(c, &root, &path);
}

pub fn rescan_hidden(c: &mut Copying, root: &str, path: &Path) {
    let opts = ScanOptions {
        not_yet: not_yet(&c.data(), root, path),
        ..ScanOptions::default()
    };
    let scanned = scan_root(path, &library_layout(), &c.p.systems, &opts);
    sync(&mut c.p.f.db, root, &scanned, 9).unwrap();
}

/// The files of the location, without what a system leaves.
pub fn own_files(root: &Path) -> Vec<String> {
    let all = crate::copying::files_of(root).into_keys();
    all.filter(|n| !n.contains(".DS_Store")).collect()
}

/// The card goes to another folder, as in another computer.
pub fn card_moves(c: &Copying, from: &str, to: &str) {
    let (from, to) = (c.p.path(from), c.p.path(to));
    std::fs::rename(&from, &to).unwrap();
    c.p.f.fake.unmount(&from);
    c.p.f.fake.mount(&to, "uuid:console");
}

thread_local! {
    static LINES: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// The journal takes `n` more lines, and no other until this is dropped.
pub struct FullJournal;

pub fn journal_full_after(n: usize) -> FullJournal {
    LINES.with(|l| l.set(Some(n)));
    set_journal_fault(Some(|| {
        LINES.with(|l| match l.get() {
            Some(0) => Some(std::io::ErrorKind::StorageFull.into()),
            Some(n) => {
                l.set(Some(n - 1));
                None
            }
            None => None,
        })
    }));
    FullJournal
}

impl Drop for FullJournal {
    fn drop(&mut self) {
        set_journal_fault(None);
    }
}

pub fn disc() -> Vec<File<'static>> {
    vec![
        ("roms/psx/Disc/Disc.cue", CUE.into()),
        ("roms/psx/Disc/Disc (Track 1).bin", noise(4704)),
        ("roms/psx/Disc/Disc (Track 2).bin", noise(2352)),
    ]
}

/// A game of one file, a disc and a folder game.
pub fn each() -> Vec<(String, Vec<u8>)> {
    let mut all = ps3_game("Big.ps3");
    all.extend(disc().into_iter().map(|(r, b)| (r.to_string(), b)));
    all.push(("roms/nes/Only.nes".into(), noise(700)));
    all
}

pub fn all_of_it() -> Copying {
    with(&[], &borrowed(&each()))
}

pub fn bodies(root: &Path) -> Vec<Vec<u8>> {
    let mut all: Vec<Vec<u8>> = (own_files(root).iter())
        .map(|f| std::fs::read(root.join(f)).unwrap())
        .collect();
    all.sort();
    all
}

/// Stops at the time `n` of `step`, with the card out.
pub fn pulled(c: &mut Copying, step: Step, n: usize) -> BringReport {
    let (card, away) = (c.card(), c.p.path("away"));
    let w = crate::copying::once_at(step, n, move |_| {
        std::fs::rename(&card, &away).unwrap();
        Act::Go
    });
    let report = try_bring(c).unwrap();
    drop(w);
    report
}

/// The program is killed at the time `n` of `step`. `false`: it never was.
pub fn killed(c: &mut Copying, step: Step, n: usize) -> bool {
    set_copy_cut(Some((step, n)));
    let done = try_bring(c);
    set_copy_cut(None);
    done.is_err()
}

pub fn try_resume(c: &mut Copying, job: &str) -> Result<BringReport, DeviceError> {
    bring_env(c, |db, env| resume_bring(db, job, env))
}

/// Goes on with the last job, and ends it.
pub fn resume(c: &mut Copying) -> BringReport {
    let job = last_job(c).job;
    let report = try_resume(c, &job).unwrap();
    assert_eq!(report.paused, None, "{report:?}");
    report
}

/// The card, that is in the folder `from` now, is connected in `to`.
pub fn plugged(c: &Copying, from: &str, to: &str) {
    std::fs::rename(c.p.path(from), c.p.path(to)).unwrap();
    c.p.f.fake.unmount(&c.card());
    c.p.f.fake.unmount(&c.p.path(from));
    c.p.f.fake.mount(&c.p.path(to), "uuid:console");
}

/// The last `n` lines of the journal of `job` were never written.
pub fn forget_lines(c: &Copying, job: &str, n: usize) {
    let path = c.data().join("jobs").join(format!("{job}.jsonl"));
    let text = std::fs::read_to_string(&path).unwrap();
    let all: Vec<&str> = text.lines().collect();
    let kept = all[..all.len() - n].join("\n") + "\n";
    std::fs::write(&path, kept).unwrap();
}

pub fn try_undo(c: &mut Copying, job: &str) -> Result<BringUndo, DeviceError> {
    bring_env(c, |db, env| undo_bring(db, job, env))
}

/// Undoes the last job.
pub fn undo(c: &mut Copying) -> BringUndo {
    let job = last_job(c).job;
    try_undo(c, &job).unwrap()
}

/// The undo of `job` is killed when its file number `n` has the name that it
/// gets right before it is deleted. Where it was; `None`: there are fewer.
pub fn undo_killed_aside(c: &mut Copying, job: &str, n: usize) -> Option<PathBuf> {
    killed_aside(c, job, n, try_undo)
}

/// The same of anything that deletes files of `job`.
pub fn killed_aside<R>(
    c: &mut Copying,
    job: &str,
    n: usize,
    f: impl FnOnce(&mut Copying, &str) -> R,
) -> Option<PathBuf> {
    let was = c.p.path("was");
    let at = std::rc::Rc::new(std::cell::RefCell::new(None));
    let (told, keeps) = (at.clone(), was.clone());
    let seen = std::cell::Cell::new(0);
    let w = crate::copying::at_each(move |step, path| {
        if step == Step::LookedAgain {
            std::fs::copy(path, &keeps).unwrap();
            let date = std::fs::metadata(path).unwrap().modified().unwrap();
            let file = std::fs::File::options().write(true).open(&keeps).unwrap();
            file.set_modified(date).unwrap();
        }
        if step != Step::Deleted || seen.replace(seen.get() + 1) != n {
            return Act::Go;
        }
        *told.borrow_mut() = Some(path.to_path_buf());
        Act::Kill
    });
    f(c, job);
    drop(w);
    let target: Option<PathBuf> = at.borrow_mut().take();
    if let Some(target) = &target {
        let name = target.file_name().unwrap().to_str().unwrap();
        let aside = target.with_file_name(format!(".coverly-{job}-aside-{name}"));
        std::fs::rename(&was, aside).unwrap();
    }
    target
}

/// The disk of the library comes back at the folder `to`, and another one is
/// where it was.
pub fn library_moves(c: &mut Copying, to: &str) {
    let (from, to) = (c.p.f.card.clone(), c.p.path(to));
    std::fs::rename(&from, &to).unwrap();
    c.p.f.fake.unmount(&from);
    c.p.f.fake.mount(&to, "uuid:CARD");
    std::fs::create_dir_all(from.join("R")).unwrap();
    c.p.f.fake.mount(&from, "uuid:decoy");
    c.p.f.card = to;
}
