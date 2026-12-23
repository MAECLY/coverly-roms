//! Random moves and undos between three disks, with errors, the app killed
//! and disks that leave halfway, and other games of the same name, size and
//! date that take a free place, against a judge that reads the files: no
//! file is ever lost, and what the user said of a game is never on another.

mod move_fx;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use coverly_core::library::import::resumable_job;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::{list_jobs, set_copy_fault, undo_jobs_until_error, CopyStage};
use move_fx::{across, fx, tree, Fx};

const DISKS: [&str; 3] = ["A", "B", "C"];
const NAMES: [&str; 3] = ["Aurora", "Night", "Zelda"];

struct Rng(u64);

impl Rng {
    fn n(&mut self, max: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % max
    }
}

/// What goes wrong, and at which step.
enum Fault {
    Error(io::ErrorKind),
    Killed,
    Leaves(PathBuf, PathBuf),
}

struct Killed;

thread_local! {
    static FAULT: RefCell<Option<(usize, Fault)>> = const { RefCell::new(None) };
}

fn fault(stage: CopyStage, path: &Path) -> Option<io::Error> {
    let now = FAULT.with(|f| {
        let mut f = f.borrow_mut();
        match f.as_mut() {
            Some((0, _)) => f.take().map(|(_, fault)| fault),
            Some((n, _)) => {
                *n -= 1;
                None
            }
            None => None,
        }
    });
    match now {
        Some(Fault::Error(kind)) => Some(kind.into()),
        Some(Fault::Killed) => std::panic::panic_any(Killed),
        Some(Fault::Leaves(from, to)) => {
            // Windows moves no folder with a file open: the disk stays.
            if std::fs::rename(from, to).is_err() {
                return across(stage, path);
            }
            // ENXIO: device not configured.
            Some(io::Error::from_raw_os_error(6))
        }
        None => across(stage, path),
    }
}

struct World {
    f: Fx,
    r: Rng,
    now: i64,
    /// Every body ever written: none may be lost.
    bodies: Vec<Vec<u8>>,
    log: Vec<String>,
}

impl World {
    fn new(seed: u64) -> World {
        let mut w = World {
            f: fx(&DISKS),
            r: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            now: 100,
            bodies: Vec::new(),
            log: Vec::new(),
        };
        w.r.n(2);
        for _ in 0..3 {
            w.put_one();
        }
        w.open();
        w
    }

    /// A new game where its name is free: with a save or without, loose or
    /// in its folder. All have one size and one date.
    fn put_one(&mut self) {
        let (disk, name) = (DISKS[self.r.n(3)], NAMES[self.r.n(3)]);
        let own = self.r.n(2) == 0;
        let root = self.f.root(disk);
        let taken = |rel: String| root.join(rel).exists();
        if ["sfc", "srm"]
            .iter()
            .any(|e| taken(format!("SNES/{name}.{e}")))
            || taken(format!("SNES/{name}"))
            || !root.is_dir()
        {
            return;
        }
        let dir = if own {
            format!("SNES/{name}")
        } else {
            "SNES".into()
        };
        for ext in ["sfc", "srm"].iter().take(1 + self.r.n(2)) {
            let mut body = format!("body {:06};", self.bodies.len()).into_bytes();
            body.resize(1000, b'\n');
            let path = self.f.put(disk, &format!("{dir}/{name}.{ext}"), &body);
            std::fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
                .unwrap();
            self.log.push(format!(
                "put {disk}/{dir}/{name}.{ext} = {}",
                self.bodies.len()
            ));
            self.bodies.push(body);
        }
    }

    /// The app opens with every disk in: jobs are settled, all is read, and
    /// each new game gets a tag that names its body.
    fn open(&mut self) {
        for d in DISKS {
            if self.f.base.join(format!("{d}-away")).exists() {
                self.f.fake.unmount(&self.f.base.join(d));
                self.f.plug(d);
            }
        }
        self.now += 10;
        let data = self.f.data();
        self.f
            .db
            .settle_interrupted(&|i, j| resumable_job(&data, i, j))
            .unwrap();
        self.f.settle(self.now);
        for d in DISKS {
            self.f.rescan(d, self.now + 1);
        }
        for (row, _, body) in self.rows() {
            let tag = format!("of {}", String::from_utf8_lossy(&body[..11]));
            let known: i64 = self
                .f
                .db
                .conn()
                .query_row(
                    "SELECT (SELECT count(*) FROM game_tags WHERE game_id = ?1)
                          + (SELECT count(*) FROM tags WHERE id = ?2)",
                    [&row, &tag],
                    |r| r.get(0),
                )
                .unwrap();
            if known == 0 {
                let lib = self.f.db.library().unwrap().unwrap().id;
                self.f
                    .db
                    .conn_mut()
                    .execute_batch(&format!(
                        "INSERT INTO tags VALUES ('{tag}','{lib}','{tag}','{tag}',1,1);
                         INSERT INTO game_tags VALUES ('{row}','{tag}',1);"
                    ))
                    .unwrap();
            }
        }
    }

    /// The games the library shows: id, path, and what is in the file.
    fn rows(&self) -> Vec<(String, String, Vec<u8>)> {
        let mut out = Vec::new();
        for d in DISKS {
            for (rel, (id, _)) in self.f.db.game_ids_by_path(&self.f.id(d)).unwrap() {
                if let Ok(body) = std::fs::read(self.f.root(d).join(&rel)) {
                    out.push((id.clone(), format!("{d}/{rel}"), body));
                }
            }
        }
        out.sort();
        out
    }

    /// Runs `job` with something that may go wrong in it.
    fn risky(&mut self, what: String, job: impl FnOnce(&mut Fx, i64) -> String) {
        let at = self.r.n(14);
        let fault_is = match self.r.n(10) {
            0..=2 => None,
            3..=5 => Some(Fault::Killed),
            6 => Some(Fault::Error(io::ErrorKind::PermissionDenied)),
            7 => Some(Fault::Error(io::ErrorKind::StorageFull)),
            _ => {
                let d = DISKS[self.r.n(3)];
                let away = self.f.base.join(format!("{d}-away"));
                Some(Fault::Leaves(self.f.base.join(d), away))
            }
        };
        let name = match &fault_is {
            None => "nothing".to_string(),
            Some(Fault::Error(kind)) => format!("{kind:?} at {at}"),
            Some(Fault::Killed) => format!("killed at {at}"),
            Some(Fault::Leaves(d, _)) => format!("{} leaves at {at}", d.display()),
        };
        self.now += 10;
        FAULT.with(|f| *f.borrow_mut() = fault_is.map(|fault| (at, fault)));
        set_copy_fault(Some(fault));
        let (f, now) = (&mut self.f, self.now);
        let out = catch_unwind(AssertUnwindSafe(|| job(f, now)));
        set_copy_fault(None);
        let done = FAULT.with(|f| f.borrow_mut().take()).is_none();
        let out = match out {
            Ok(said) => said,
            Err(e) if e.is::<Killed>() => "died".into(),
            Err(e) => std::panic::resume_unwind(e),
        };
        self.log
            .push(format!("{what} [{name}, reached {done}]: {out}"));
        self.open();
    }

    fn step(&mut self) {
        let jobs: Vec<String> = list_jobs(&self.f.data())
            .unwrap()
            .into_iter()
            .filter(|j| !j.undone)
            .map(|j| j.job)
            .collect();
        let rows = self.rows();
        match self.r.n(10) {
            0..=1 => self.put_one(),
            2..=4 if !jobs.is_empty() => {
                // The newest ones, together, or any other.
                let some: Vec<String> = match self.r.n(3) {
                    0 => vec![jobs[self.r.n(jobs.len())].clone()],
                    n => jobs.into_iter().take(n).collect(),
                };
                self.risky(format!("undo {some:?}"), |f, now| undo(f, &some, now));
            }
            _ if !rows.is_empty() => {
                let (id, at, _) = rows[self.r.n(rows.len())].clone();
                let to = DISKS[self.r.n(3)];
                let plan = match self.r.n(2) {
                    0 => self.f.plan(&[&id], to),
                    _ => self.f.plan_unaware(&id, to),
                };
                let Ok(plan) = plan else {
                    return;
                };
                let Some(leg) = plan.legs.into_iter().next() else {
                    return;
                };
                self.risky(format!("move {at} to {to}"), |f, now| {
                    format!(
                        "{:?}",
                        f.apply(&leg, now).map(|r| (r.job, r.moved, r.paused))
                    )
                });
            }
            _ => {}
        }
    }

    fn judge(&self) -> Vec<String> {
        let mut bad = Vec::new();
        let there: BTreeSet<Vec<u8>> = DISKS
            .iter()
            .flat_map(|d| tree(&self.f.root(d)))
            .filter(|(rel, _)| !rel.contains(".coverly-"))
            .map(|(_, body)| body)
            .collect();
        for body in &self.bodies {
            if !there.contains(body) {
                bad.push(format!("{} is lost", String::from_utf8_lossy(&body[..11])));
            }
        }
        for (id, at, body) in self.rows() {
            let mut q = self
                .f
                .db
                .conn()
                .prepare("SELECT tag_id FROM game_tags WHERE game_id = ?1")
                .unwrap();
            for tag in q.query_map([&id], |r| r.get::<_, String>(0)).unwrap() {
                let (tag, own) = (tag.unwrap(), String::from_utf8_lossy(&body[..11]));
                if tag != format!("of {own}") {
                    bad.push(format!("{at} is {own} and has the tag {tag}"));
                }
            }
        }
        bad
    }
}

fn undo(f: &mut Fx, jobs: &[String], now: i64) -> String {
    let trash = FakeTrash::new(f.base.join("trash"));
    let (reports, stop) = undo_jobs_until_error(&f.data(), jobs, &trash);
    for r in &reports {
        f.db.mark_undone(&r.job, now).unwrap();
    }
    format!("{} undone, {stop:?}", reports.len())
}

/// SEED and SECS look for more.
#[test]
fn random_moves() {
    let env = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let first = env("SEED").unwrap_or(1);
    let count = if env("SEED").is_some() { 1 << 40 } else { 24 };
    let end = Instant::now() + Duration::from_secs(env("SECS").unwrap_or(60));
    std::panic::set_hook(Box::new(|info| {
        if !info.payload().is::<Killed>() {
            eprintln!("{info}");
        }
    }));
    let mut rounds = 0;
    for seed in first..first + count {
        if Instant::now() > end {
            break;
        }
        let mut w = World::new(seed);
        for _ in 0..10 {
            w.step();
            let bad = w.judge();
            assert!(
                bad.is_empty(),
                "seed {seed}\n  {}\n  BAD {}",
                w.log.join("\n  "),
                bad.join("\n  BAD ")
            );
        }
        rounds += 1;
    }
    println!("{rounds} rounds from seed {first}");
}
