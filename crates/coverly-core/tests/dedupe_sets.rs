//! The discs of a game, and a game with its update, leave all together or
//! not at all, whatever is found out while they are being set aside, and
//! when a job goes on: with the copies in two folders of one location, and
//! in two locations.

mod dedupe_fx;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Error, ErrorKind, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use coverly_core::dedupe::*;
use coverly_core::disc::testing as dt;
use coverly_core::jobs::ItemErrorKind;
use coverly_core::write::trash::{FakeTrash, TrashBackend, TrashError};
use coverly_core::write::{
    list_jobs, set_copy_fault, undo_job_with, CopyStage, Fingerprint, WriteError,
};
use dedupe_fx::{fx_new, fx_of, is_sidecar, Fx};

fn disc(raw: bool, serial: &str, fill: u8) -> Vec<u8> {
    let cnf = format!("BOOT = cdrom:\\{serial};1\r\nTCB = 4\r\nEVENT = 10\r\nSTACK = 801FFFF0\r\n");
    let disc = dt::IsoBuilder::new("PLAYSTATION").file("SYSTEM.CNF;1", cnf.as_bytes());
    let disc = if raw {
        disc.raw(true).licence(dt::PSX_LICENCE)
    } else {
        disc
    };
    disc.file("DATA.BIN;1", &vec![fill; 60_000]).build()
}

fn cue(bin: &str) -> Vec<u8> {
    format!("FILE \"{bin}\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n").into_bytes()
}

/// How a set is: cue and bin or iso, one serial for its discs, to the
/// Trash, both copies in one location.
#[derive(Clone, Copy, Debug)]
struct How {
    raw: bool,
    one_serial: bool,
    trash: bool,
    one: bool,
}

impl How {
    fn fx(self) -> Fx {
        fx_of(self.one)
    }
}

/// The ways in which the set leaves when nothing is wrong.
fn ways_out() -> impl Iterator<Item = How> {
    every_way().filter(|how| !how.one_serial)
}

fn every_way() -> impl Iterator<Item = How> {
    (0..16).map(|n| How {
        raw: n & 1 > 0,
        one_serial: n & 2 > 0,
        trash: n & 4 > 0,
        one: n & 8 > 0,
    })
}

const DISCS: u8 = 3;
const ALL: [&str; 3] = ["A", "B", "C"];

/// The file with the data of a disc.
fn data(f: &Fx, how: How, place: &str, n: u8) -> PathBuf {
    let ext = if how.raw { "bin" } else { "iso" };
    f.at(place, &format!("PS1/FF/FF (Disc {n}).{ext}"))
}

fn serial(how: How, n: u8) -> String {
    format!("SCUS_941.6{}", if how.one_serial { 3 } else { 2 + n })
}

/// A set of three discs that stays in `A` and one like it in `B`.
fn sets(f: &Fx, how: How) {
    for place in ["A", "B"] {
        for n in 1..=DISCS {
            let name = format!("PS1/FF/FF (Disc {n})");
            let bytes = disc(how.raw, &serial(how, n), n);
            if how.raw {
                f.put(
                    place,
                    &format!("{name}.cue"),
                    &cue(&format!("FF (Disc {n}).bin")),
                );
                f.put(place, &format!("{name}.bin"), &bytes);
            } else {
                f.put(place, &format!("{name}.iso"), &bytes);
            }
        }
    }
}

/// Every file under the library with its bytes.
fn tree(f: &Fx) -> BTreeMap<PathBuf, Vec<u8>> {
    let places = f.places(&ALL).into_iter().map(|p| f.base.join(p));
    let mut todo: Vec<PathBuf> = places.filter(|p| p.is_dir()).collect();
    let mut out = BTreeMap::new();
    while let Some(dir) = todo.pop() {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else {
                out.insert(p.clone(), fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// Writes 64 other bytes in the middle, and the time it had.
fn damage(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    let time = fs::metadata(path).unwrap().modified().unwrap();
    let at = bytes.len() / 2;
    bytes[at..at + 64].iter_mut().for_each(|b| *b ^= 0x55);
    fs::write(path, bytes).unwrap();
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

fn grow(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    bytes.push(0);
    fs::write(path, bytes).unwrap();
}

fn acting(plan: &DedupePlan) -> usize {
    let act = plan.groups.iter().filter(|g| g.action == GroupAction::Act);
    act.map(|g| g.members.len() - 1).sum()
}

fn left(report: &DedupeReport) -> usize {
    let gone = |o: &&DedupeOutcome| {
        matches!(
            o.status,
            DedupeItemStatus::Quarantined { .. } | DedupeItemStatus::Trashed { .. }
        )
    };
    report.outcomes.iter().filter(gone).count()
}

fn bin(f: &Fx) -> FakeTrash {
    FakeTrash::new(f.base.join("trash"))
}

/// Applies the plan, location by location, into one report. Only one of
/// them writes anything.
fn apply(f: &Fx, plan: &DedupePlan) -> DedupeReport {
    let mut all = DedupeReport::default();
    for (_, part) in split_by_location(plan) {
        let report = apply_part(f, &part);
        assert!(all.job.is_none() || report.job.is_none());
        all.job = all.job.or(report.job);
        all.paused = all.paused.or(report.paused);
        all.resumable.extend(report.resumable);
        all.outcomes.extend(report.outcomes);
    }
    all
}

fn apply_part(f: &Fx, part: &DedupePlan) -> DedupeReport {
    f.env(&Bin(bin(f)), |e| {
        apply_dedupe(part, &DedupeDecisions::default(), e).unwrap()
    })
}

fn resume(f: &Fx, job: &str) -> DedupeReport {
    f.env(&Bin(bin(f)), |e| resume_dedupe(job, e).unwrap())
}

type Hook = Box<dyn FnMut(&Path) -> Option<Error>>;

thread_local! {
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
}

fn ask(path: &Path) -> Option<Error> {
    // Not of what goes back.
    let hook = HOOK.with(|h| h.borrow_mut().take());
    let mut hook = hook?;
    let out = hook(path);
    HOOK.with(|h| *h.borrow_mut() = Some(hook));
    out
}

/// Asks the hook before each file it takes.
struct Bin(FakeTrash);

impl TrashBackend for Bin {
    fn trash(&self, path: &Path) -> Result<Option<PathBuf>, TrashError> {
        if let Some(why) = ask(path) {
            return Err(match why.kind() {
                ErrorKind::StorageFull => TrashError::Io(why),
                _ => TrashError::Refused {
                    path: path.to_path_buf(),
                    detail: why.to_string(),
                },
            });
        }
        self.0.trash(path)
    }
    fn find(&self, of: &Path, name: &str, fp: &Fingerprint) -> Option<PathBuf> {
        self.0.find(of, name, fp)
    }
    fn available(&self, path: &Path) -> bool {
        self.0.available(path)
    }
    fn holds(&self, of: &Path, at: &Path) -> bool {
        self.0.holds(of, at)
    }
}

/// Runs `job`, asking `hook` before each file leaves.
fn during<T>(hook: impl FnMut(&Path) -> Option<Error> + 'static, job: impl FnOnce() -> T) -> T {
    HOOK.with(|h| *h.borrow_mut() = Some(Box::new(hook)));
    set_copy_fault(Some(|stage, path| {
        let leaves = stage == CopyStage::Rename && !path.to_string_lossy().contains("_Duplicados");
        leaves.then(|| ask(path)).flatten()
    }));
    let out = catch_unwind(AssertUnwindSafe(job));
    set_copy_fault(None);
    HOOK.with(|h| *h.borrow_mut() = None);
    out.unwrap_or_else(|e| std::panic::resume_unwind(e))
}

#[test]
fn a_set_leaves_whole() {
    for how in every_way() {
        let f = how.fx();
        sets(&f, how);
        let before = tree(&f);
        let plan = f.plan_with(&["A", "B"], how.trash);
        let report = apply(&f, &plan);
        if how.one_serial {
            // One group for all the discs, and none has another one in it.
            assert_eq!(tree(&f), before, "{how:?} {report:#?}");
            continue;
        }
        assert_eq!(acting(&plan), 3, "{how:?}");
        assert_eq!(left(&report), 3, "{how:?} {report:#?}");
        for n in 1..=DISCS {
            assert!(data(&f, how, "A", n).is_file());
            assert!(!data(&f, how, "B", n).exists());
        }
        let job = report.job.unwrap();
        undo_job_with(&f.base.join("data"), &job, &bin(&f)).unwrap();
        assert_eq!(tree(&f), before, "{how:?}");
    }
}

/// What a disc can turn out to be when it is about to leave.
const TROUBLE: [&str; 6] = [
    "damaged where it stays",
    "cut short where it stays",
    "gone where it stays",
    "changed",
    "gone",
    "played",
];

fn trouble(f: &Fx, how: How, what: &str, n: u8) {
    let (stays, leaves) = (data(f, how, "A", n), data(f, how, "B", n));
    match what {
        "damaged where it stays" => damage(&stays),
        "cut short where it stays" => {
            let bytes = fs::read(&stays).unwrap();
            fs::write(&stays, &bytes[..bytes.len() / 2]).unwrap();
        }
        "gone where it stays" => fs::remove_file(&stays).unwrap(),
        "changed" => grow(&leaves),
        "gone" => fs::remove_file(&leaves).unwrap(),
        _ => fs::write(leaves.with_extension("srm"), [7; 8192]).unwrap(),
    }
}

#[test]
fn a_set_stays_whole_when_one_disc_is_refused() {
    for how in every_way() {
        for what in TROUBLE {
            for n in 1..=DISCS {
                let f = how.fx();
                sets(&f, how);
                let plan = f.plan_with(&["A", "B"], how.trash);
                trouble(&f, how, what, n);
                let before = tree(&f);
                let report = apply(&f, &plan);
                assert_eq!(tree(&f), before, "{how:?} disc {n} {what} {report:#?}");
                assert_eq!(left(&report), 0);
                let said = format!("{report:?}");
                if !how.one_serial {
                    assert_eq!(said.matches("SetStays").count(), 2, "{said}");
                }
                // Nothing happened: there is no job.
                assert_eq!(report.job, None);
            }
        }
    }
}

/// The disc that stays was bad before the list was made.
#[test]
fn a_set_stays_whole_beside_a_bad_one() {
    for how in every_way() {
        for what in &TROUBLE[..2] {
            let f = how.fx();
            sets(&f, how);
            trouble(&f, how, what, 2);
            let before = tree(&f);
            let report = apply(&f, &f.plan_with(&["A", "B"], how.trash));
            assert_eq!(tree(&f), before, "{how:?} {what} {report:#?}");
        }
    }
}

#[test]
fn a_game_stays_with_the_update_that_can_not_leave() {
    use coverly_core::consoles::testing as ct;
    let nsp = |tik: &str, n: u8| ct::nsp(&[(tik, &[1u8; 704]), ("a.nca", &vec![n; 5000])]).bytes();
    let update = nsp("0100000000010800000000000000000a.tik", 5);
    let base = nsp("0100000000010000000000000000000a.tik", 7);
    let ways = [false, true].map(|trash| [(trash, false), (trash, true)]);
    for (trash, one) in ways.into_iter().flatten() {
        let f = fx_of(one);
        for place in ["A", "B"] {
            f.put(place, "Switch/O [0100000000010000][v0].nsp", &base);
            f.put(place, "Switch/O [0100000000010800][v65536].nsp", &update);
        }
        let plan = f.plan_with(&["A", "B"], trash);
        assert_eq!(acting(&plan), 2);
        damage(&f.at("A", "Switch/O [0100000000010800][v65536].nsp"));
        let before = tree(&f);
        let report = apply(&f, &plan);
        assert_eq!(tree(&f), before, "{report:#?}");
        // And both leave when nothing is wrong.
        let f = fx_of(one);
        for place in ["A", "B"] {
            f.put(place, "Switch/O [0100000000010000][v0].nsp", &base);
            f.put(place, "Switch/O [0100000000010800][v65536].nsp", &update);
        }
        assert_eq!(left(&apply(&f, &f.plan_with(&["A", "B"], trash))), 2);
    }
}

/// Something is found out once the first disc left: it comes back.
#[test]
fn a_disc_comes_back_to_the_one_that_can_not_follow() {
    // To the same disk, and to another one.
    let ways = ways_out().flat_map(|how| [(how, false), (how, true)]);
    for (how, copied) in ways.filter(|(how, copied)| !(how.trash && *copied)) {
        for what in ["changed", "gone where it stays", "played", "refused"] {
            for n in 2..=DISCS {
                let f = how.fx();
                sets(&f, how);
                let plan = f.plan_with(&["A", "B"], how.trash);
                let (stays, leaves) = (data(&f, how, "A", n), data(&f, how, "B", n));
                let before = tree(&f);
                let last = leaves.clone();
                let mut first = true;
                let hook = move |path: &Path| {
                    let copied = copied.then(|| Error::from(ErrorKind::CrossesDevices));
                    if what == "refused" {
                        return if path == last {
                            Some(Error::other("no"))
                        } else {
                            copied
                        };
                    }
                    if std::mem::take(&mut first) {
                        match what {
                            "changed" => grow(&last),
                            "played" => fs::write(last.with_extension("srm"), [7; 900]).unwrap(),
                            _ => fs::remove_file(&stays).unwrap(),
                        }
                    }
                    copied
                };
                let report = during(hook, || apply(&f, &plan));
                let after = tree(&f);
                let why = format!("{how:?} disc {n} {what} {report:#?}");
                assert_eq!(left(&report), 0, "{why}");
                for path in before.keys().filter(|p| p.starts_with(f.at("B", "PS1/FF"))) {
                    let same = after.get(path) == before.get(path);
                    assert!(same || (what == "changed" && *path == leaves), "{why}");
                }
                // Undoing the job that did nothing does nothing.
                if let Some(job) = report.job {
                    undo_job_with(&f.base.join("data"), &job, &bin(&f)).unwrap();
                    assert_eq!(tree(&f), after, "{why}");
                }
            }
        }
    }
}

/// The disc as an emulator has it: open to read and to write.
fn open(path: &Path) -> fs::File {
    let mut how = fs::File::options();
    how.read(true).write(true).open(path).unwrap()
}

/// Every file moves to another disk.
fn across(_: &Path) -> Option<Error> {
    Some(Error::from(ErrorKind::CrossesDevices))
}

fn is_aside(f: &Fx, path: &Path) -> bool {
    let mut places = ALL.iter().map(|d| f.base.join(d).join("_Duplicados"));
    places.any(|q| path.starts_with(q))
}

/// The files of the games in the quarantine, not the lists of the jobs.
fn aside(f: &Fx) -> Vec<PathBuf> {
    let there = tree(f).into_keys();
    there
        .filter(|p| is_aside(f, p))
        .filter(|p| p.extension().is_none_or(|e| e != "txt"))
        .collect()
}

/// Every file of the library but the quarantine.
fn games(f: &Fx) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = tree(f);
    all.retain(|p, _| !is_aside(f, p));
    all
}

/// A program has a disc open, since before the job or from when the disc is
/// about to be copied: its original stays, and so does the game.
#[test]
fn a_set_stays_whole_when_a_program_has_a_disc_open() {
    for how in ways_out().filter(|how| !how.trash) {
        for (n, late) in (1..=DISCS).flat_map(|n| [(n, false), (n, true)]) {
            let f = how.fx();
            sets(&f, how);
            let plan = f.plan_with(&["A", "B"], false);
            let before = tree(&f);
            let played = data(&f, how, "B", n);
            let time = fs::metadata(&played).unwrap().modified().unwrap();
            let held = Rc::new(RefCell::new((!late).then(|| open(&played))));
            let (mine, disc) = (held.clone(), played.clone());
            let hook = move |path: &Path| {
                if path == disc && mine.borrow().is_none() {
                    *mine.borrow_mut() = Some(open(&disc));
                }
                across(path)
            };
            let report = during(hook, || apply(&f, &plan));
            let why = format!("{how:?} disc {n} late {late} {report:#?}");
            assert_eq!(games(&f), before, "{why}");
            assert!(aside(&f).is_empty(), "{:?} {why}", aside(&f));
            assert_eq!(left(&report), 0, "{why}");
            assert_eq!(why.matches("InUse").count(), 1, "{why}");
            assert_eq!(why.matches("SetStays").count(), 2, "{why}");
            let of_it = report.outcomes.iter().find(|o| {
                let g = plan.groups.iter().find(|g| g.id == o.group).unwrap();
                g.members[o.member].unit.files.contains(&played)
            });
            assert!(format!("{of_it:?}").contains("InUse"), "{why}");
            // What it writes now is in the game.
            let mut file = held.borrow_mut().take().unwrap();
            file.write_all(b"played").unwrap();
            assert!(fs::read(&played).unwrap().starts_with(b"played"));
            drop(file);
            if n == 2 {
                // Undoing the job that did nothing does nothing.
                let now = games(&f);
                let undo = || undo_job_with(&f.base.join("data"), &report.job.unwrap(), &bin(&f));
                during(across, undo).unwrap();
                assert_eq!(games(&f), now);
            } else {
                // Closed, and as it was: nothing is in the way of the set.
                fs::write(&played, &before[&played]).unwrap();
                open(&played).set_modified(time).unwrap();
                let report = during(across, || apply(&f, &f.plan_with(&["A", "B"], false)));
                assert_eq!(left(&report), 3, "{report:#?}");
            }
        }
    }
}

/// The job was killed before the last disc left, and goes on while a program
/// has that one open: the ones that left come back.
#[test]
fn a_job_that_goes_on_brings_the_set_back_to_a_disc_that_is_open() {
    for how in ways_out().filter(|how| !how.trash) {
        let f = how.fx();
        sets(&f, how);
        let plan = f.plan_with(&["A", "B"], false);
        let before = tree(&f);
        let last = data(&f, how, "B", DISCS);
        let disc = last.clone();
        let kill = move |path: &Path| {
            assert!(path != disc, "killed");
            across(path)
        };
        let died = catch_unwind(AssertUnwindSafe(|| during(kill, || apply(&f, &plan))));
        assert!(died.is_err());
        assert!(!data(&f, how, "B", 1).exists());
        let _held = open(&last);
        let job = list_jobs(&f.base.join("data")).unwrap()[0].job.clone();
        let report = during(across, || resume(&f, &job));
        assert_eq!(games(&f), before, "{how:?} {report:#?}");
        assert!(aside(&f).is_empty(), "{how:?} {report:#?}");
        assert_eq!(left(&report), 0, "{how:?} {report:#?}");
        assert_eq!(format!("{report:?}").matches("InUse").count(), 1);
    }
}

/// A set is played from the quarantine when its job is undone: it stays
/// there whole, the open disc is named, and once it is closed another undo
/// brings the set back.
#[test]
fn an_undo_leaves_a_set_whole_where_a_disc_is_open() {
    for how in ways_out().filter(|how| !how.trash) {
        for n in 1..=DISCS {
            let f = how.fx();
            sets(&f, how);
            let before = games(&f);
            let plan = f.plan_with(&["A", "B"], false);
            let report = during(across, || apply(&f, &plan));
            assert_eq!(left(&report), 3, "{report:#?}");
            let there = aside(&f);
            let name = data(&f, how, "B", n);
            let played = there.iter().find(|p| p.file_name() == name.file_name());
            let played = played.unwrap().clone();
            let held = open(&played);
            let job = report.job.unwrap();
            let undo = || undo_job_with(&f.base.join("data"), &job, &bin(&f));
            let undone = during(across, undo);
            assert_eq!(aside(&f), there, "{how:?} disc {n} {undone:#?}");
            assert!((1..=DISCS).all(|n| !data(&f, how, "B", n).exists()));
            let Err(WriteError::Unfinished { left, open, .. }) = undone else {
                panic!("{how:?} disc {n} {undone:#?}");
            };
            assert_eq!(open, [played], "{how:?} disc {n}");
            let mut named: Vec<PathBuf> = left.into_iter().map(|(path, _)| path).collect();
            named.retain(|p| !is_sidecar(p));
            named.sort();
            assert_eq!(named, there, "{how:?} disc {n}");
            drop(held);
            let undone = during(across, undo).unwrap();
            assert_eq!(games(&f), before, "{how:?} disc {n} {undone:#?}");
            assert!(aside(&f).is_empty(), "{how:?} disc {n} {undone:#?}");
        }
    }
}

/// A full disk stops the job with the set whole, and it goes on later.
#[test]
fn a_full_disk_does_not_split_a_set() {
    for how in ways_out() {
        let f = how.fx();
        sets(&f, how);
        let plan = f.plan_with(&["A", "B"], how.trash);
        let before = tree(&f);
        let last = data(&f, how, "B", 3);
        let full = move |path: &Path| (path == last).then(|| Error::from(ErrorKind::StorageFull));
        let report = during(full, || apply(&f, &plan));
        if !how.trash {
            assert_eq!(report.paused, Some(ItemErrorKind::DiskFull), "{how:?}");
            assert_eq!(report.resumable.len(), 3, "{how:?}");
        }
        for (path, bytes) in &before {
            assert_eq!(
                fs::read(path).ok().as_ref(),
                Some(bytes),
                "{how:?} {report:#?}"
            );
        }
        if report.paused.is_some() {
            let report = resume(&f, &report.job.unwrap());
            assert_eq!(left(&report), 3, "{how:?} {report:#?}");
            assert!(!data(&f, how, "B", 1).exists());
        }
    }
}

/// A job killed before the last disc left. The disc that turned out bad
/// later may be of the ones that left, or of the others.
#[test]
fn a_job_that_goes_on_finishes_the_set_or_brings_it_back() {
    for how in ways_out() {
        for what in [""].into_iter().chain(TROUBLE) {
            for n in 1..=DISCS {
                // The journal can't tell a disc deleted by hand from one
                // that left.
                if what == "gone" {
                    continue;
                }
                let gone_already = n < DISCS && !what.contains("stays");
                if gone_already || (what.is_empty() && n > 1) {
                    continue;
                }
                let f = how.fx();
                sets(&f, how);
                let plan = f.plan_with(&["A", "B"], how.trash);
                let last = data(&f, how, "B", 3);
                let mut before = tree(&f);
                let kill = move |path: &Path| {
                    assert!(path != last, "killed");
                    None
                };
                let died = catch_unwind(AssertUnwindSafe(|| during(kill, || apply(&f, &plan))));
                assert!(died.is_err());
                set_copy_fault(None);
                assert!(!data(&f, how, "B", 1).exists());
                if !what.is_empty() {
                    trouble(&f, how, what, n);
                }
                let job = list_jobs(&f.base.join("data")).unwrap()[0].job.clone();
                let report = resume(&f, &job);
                let why = format!("{how:?} disc {n} {what} {report:#?}");
                before.retain(|p, _| p.starts_with(f.at("B", "PS1/FF")));
                if what.is_empty() {
                    assert_eq!(left(&report), 3, "{why}");
                    assert!(before.keys().all(|p| !p.exists()), "{why}");
                    continue;
                }
                assert_eq!(left(&report), 0, "{why}");
                let theirs = data(&f, how, "B", n);
                for (path, bytes) in &before {
                    let same = fs::read(path).ok().as_ref() == Some(bytes);
                    let known = *path == theirs && ["changed", "gone"].contains(&what);
                    assert!(same || known, "{why} {}", path.display());
                }
            }
        }
    }
}

/// A list read back from disk, with one of its groups left out after.
#[test]
fn a_set_stays_when_one_of_its_groups_is_left_out() {
    let how = How {
        raw: true,
        one_serial: false,
        trash: false,
        one: false,
    };
    let f = how.fx();
    sets(&f, how);
    let text = serde_json::to_string(&f.plan_with(&["A", "B"], false)).unwrap();
    let mut plan: DedupePlan = serde_json::from_str(&text).unwrap();
    let id = plan.groups[1].id;
    skip_group(&mut plan, id, true);
    let before = tree(&f);
    let report = apply(&f, &plan);
    assert_eq!(tree(&f), before, "{report:#?}");
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

/// Sets in several folders and locations under several names, some without a disc, some
/// with a bad one, and copies the user picked: a game that had all its
/// good discs in one folder still has them in one. `SEED`, `SECS`.
#[test]
fn random_sets_stay_whole() {
    let env = |name: &str, or: u64| {
        let set = std::env::var(name).ok().and_then(|v| v.parse().ok());
        set.unwrap_or(or)
    };
    let (seed, secs) = (env("SEED", 1), env("SECS", 5));
    let end = Instant::now() + Duration::from_secs(secs);
    let (mut rounds, mut acted) = (0, 0);
    for s in seed.. {
        // A slow computer does some too: not every one has a set that leaves.
        if Instant::now() > end && rounds >= 40 {
            break;
        }
        rounds += 1;
        acted += random_set(s);
    }
    println!("seed {seed}: {rounds} rounds, {acted} copies left");
    assert!(acted > 0);
}

fn random_set(seed: u64) -> usize {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    for _ in 0..5 {
        r.below(3);
    }
    let mut f = fx_new();
    f.settings.dedupe.one_game_one_rom = r.chance(20);
    let discs = 2 + r.below(2) as u8;
    let one_serial = r.chance(30);
    let mut log = vec![format!("seed {seed}, one serial {one_serial}")];
    // The good discs of each set that has them all, and every file by the
    // folder of its set: two names of a disc in one folder are one disc.
    let mut whole: Vec<(PathBuf, Vec<Vec<u8>>)> = Vec::new();
    let mut files: Vec<(PathBuf, PathBuf)> = Vec::new();
    let disks = 1 + r.below(3);
    for _ in 0..2 + r.below(3) {
        let disk = ALL[r.below(disks)];
        let dir = ["", "FF/", "x/FF/", "bk/", "x/", "y/FF/"][r.below(6)];
        let folder = f.at(disk, "PS1").join(dir);
        let name = ["FF", "FF (USA)", "Final F"][r.below(3)];
        let (raw, form, own) = (r.chance(50), r.below(9), r.chance(15));
        let mut set = Vec::new();
        for n in 1..=discs {
            if r.chance(6) {
                continue;
            }
            let file = match form {
                0 => format!("{name} (Disc {n})"),
                1 => format!("{name} CD{n}"),
                2 => format!("{name} [Disc {n}]"),
                3 => format!("{name} (Disc {n} of {discs})"),
                4 => format!("{name} (USA) (Disc {n}) (v1.{n})"),
                5 => format!("{name} - Disk {n}"),
                6 => format!("{name}_{n}"),
                7 => format!("{name} ({n})"),
                _ => format!("{name} ({n} of {discs})"),
            };
            let sub = if own {
                format!("{dir}{name} Disc {n}/")
            } else {
                dir.to_string()
            };
            let at = f.at(disk, &format!("PS1/{sub}{file}.bin"));
            if at.exists() || at.with_extension("iso").exists() {
                continue;
            }
            let k = if one_serial { 1 } else { n };
            let mut bytes = disc(raw, &format!("SCUS_941.6{}", 2 + k), n);
            let good = bytes.clone();
            let bad = r.chance(8);
            if bad {
                let at = bytes.len() / 2;
                bytes[at..at + 64].iter_mut().for_each(|b| *b ^= 0x55);
            }
            let path = if raw {
                let sheet = cue(&format!("{file}.bin"));
                f.put(disk, &format!("PS1/{sub}{file}.cue"), &sheet);
                f.put(disk, &format!("PS1/{sub}{file}.bin"), &bytes)
            } else {
                f.put(disk, &format!("PS1/{sub}{file}.iso"), &bytes)
            };
            log.push(format!("{} bad {bad}", path.display()));
            files.push((folder.clone(), path));
            set.push(good);
        }
        if set.len() == discs as usize {
            whole.push((folder, set));
        }
    }
    let is_whole = |(dir, set): &&(PathBuf, Vec<Vec<u8>>)| {
        set.iter().all(|good| {
            let mut there = files.iter().filter(|(d, _)| d == dir);
            there.any(|(_, p)| fs::read(p).is_ok_and(|b| b == *good))
        })
    };
    let had = whole.iter().filter(is_whole).count();
    let trash = r.chance(50);
    for disk in &ALL[..disks] {
        fs::create_dir_all(f.base.join(disk)).unwrap();
    }
    let mut plan = f.plan_with(&ALL[..disks], trash);
    for g in plan.groups.clone() {
        if g.action == GroupAction::Act && r.chance(25) {
            let _ = set_keeper(&mut plan, g.id, r.below(g.members.len()), &f.cache);
        } else if r.chance(8) {
            skip_group(&mut plan, g.id, true);
        }
    }
    let before = tree(&f);
    let kill_at = r.chance(40).then(|| r.below(6));
    let copied = r.chance(30);
    // A program has one of the files open while they go to another disk.
    let in_use = (copied && !trash && !files.is_empty() && r.chance(40))
        .then(|| open(&files[r.below(files.len())].1));
    let taken = Rc::new(Cell::new(0));
    let hook = || {
        let taken = Rc::clone(&taken);
        move |_: &Path| {
            let n = taken.replace(taken.get() + 1);
            assert!(Some(n) != kill_at, "killed");
            (copied && !trash).then(|| Error::from(ErrorKind::CrossesDevices))
        }
    };
    let why = |then: &str| format!("{then}: {}\n{:#?}", log.join("\n"), plan.groups);
    let still = || had == 0 || whole.iter().filter(is_whole).count() > 0;
    let mut reports = Vec::new();
    for (_, part) in split_by_location(&plan) {
        let run = || during(hook(), || apply_part(&f, &part));
        let ran = catch_unwind(AssertUnwindSafe(run));
        assert!(still(), "{}", why("applied or killed"));
        reports.push(ran.unwrap_or_else(|_| {
            assert!(kill_at.is_some(), "{}", why("panicked"));
            let jobs = list_jobs(&f.base.join("data")).unwrap();
            let job = jobs.iter().find(|j| !j.complete).unwrap();
            resume(&f, &job.job)
        }));
        assert!(still(), "{}\n{reports:#?}", why("ended"));
    }
    // A set that left did so whole, whatever was bad or killed.
    for set in &plan.together {
        let gone = |id: &&(u64, usize)| {
            let g = plan.groups.iter().find(|g| g.id == id.0).unwrap();
            !g.members[id.1].unit.primary.exists()
        };
        let n = set.iter().filter(gone).count();
        assert!(n == 0 || n == set.len(), "{}\n{reports:#?}", why("split"));
    }
    drop(in_use);
    for job in reports.iter().rev().filter_map(|r| r.job.as_ref()) {
        undo_job_with(&f.base.join("data"), job, &bin(&f)).unwrap();
    }
    let mut now = tree(&f);
    now.retain(|p, _| !is_aside(&f, p));
    assert_eq!(
        now.keys().collect::<Vec<_>>(),
        before.keys().collect::<Vec<_>>()
    );
    reports.iter().map(left).sum()
}
