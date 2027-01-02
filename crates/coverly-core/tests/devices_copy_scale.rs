//! What copies to a device take on this computer's disk (devices plan C1a,
//! section 8). Ignored by default: they write several GB in the temporary
//! folder and mean something only in release:
//!
//! `cargo test --release -p coverly-core --features test-util
//!  --test devices_copy_scale -- --ignored --nocapture --test-threads=1`
#![cfg(unix)]

#[path = "devices_fx/bringing.rs"]
mod bringing;
#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::cell::Cell;
use std::fs::File;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use copying::{at_each, borrowed, png, small, Copying};
use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::copy::{Act, Step};
use coverly_core::devices::finish::{finish_job, FinishEnv};
use coverly_core::devices::read::ReadEnv;
use coverly_core::devices::resume::resume_copy;
use coverly_core::devices::undo::undo_copy;
use coverly_core::devices::view::{RowsQuery, Status};
use coverly_core::library::LibraryDb;
use devices_fx::noise;
use pair::all;

fn timed<T>(what: &str, f: impl FnOnce() -> T) -> (T, Duration) {
    let since = Instant::now();
    let out = f();
    let took = since.elapsed();
    println!("{what}: {took:.2?}");
    (out, took)
}

/// The most memory that this program has had, in bytes.
fn most_memory() -> u64 {
    // SAFETY: `rusage` is plain old data, and a valid out pointer.
    let mut use_: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: as above.
    assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut use_) }, 0);
    use_.ru_maxrss as u64 * if cfg!(target_os = "macos") { 1 } else { 1024 }
}

/// With 40 games of the card's own, so that it is known.
fn stock() -> Vec<(String, Vec<u8>)> {
    (0..40)
        .map(|i| (format!("roms/gba/Stock {i:02}.gba"), noise(700 + i)))
        .collect()
}

#[test]
#[ignore = "figures"]
fn twelve_thousand_small_games() {
    const N: usize = 12_000;
    let mut c = Copying::new(&borrowed(&small(N)), &borrowed(&stock()));
    let to = c.p.path("cp");
    let (_, cp) = timed("cp -R of 12,000 small files", || {
        let out = std::process::Command::new("cp")
            .arg("-R")
            .args([c.p.root(), to.clone()])
            .status()
            .unwrap();
        assert!(out.success());
    });
    let (plan, _) = timed("the plan", || c.plan());
    assert_eq!(plan.games.len(), N);
    // Killed with 11,900 of them done.
    let (cut, took) = timed("copying 11,900", || c.cut(Step::Stored, 11_899));
    assert!(cut);
    println!("  {:.1} times cp", took.as_secs_f64() / cp.as_secs_f64());
    let first: Rc<Cell<Option<Instant>>> = Rc::default();
    let into = first.clone();
    let w = at_each(move |step, _| {
        if step == Step::Opened && into.get().is_none() {
            into.set(Some(Instant::now()));
        }
        Act::Go
    });
    let job = c.job_id();
    let since = Instant::now();
    let leave = c.leave();
    let report = c.with(|db, env| resume_copy(db, leave, &job, env).unwrap());
    drop(w);
    let before = first.get().unwrap() - since;
    println!("continuing with 11,900 done, before the first copy: {before:.2?}");
    assert_eq!(report.done.len(), N);
    assert!(before < Duration::from_secs(5));
}

/// Each game with a cover of the size that the sources give.
#[test]
#[ignore = "figures"]
fn twelve_thousand_covers() {
    const N: usize = 12_000;
    let cover = png(400, 560);
    let mut own = small(N);
    own.extend((0..N).map(|i| (format!("snes/.media/Game {i:03}.png"), cover.clone())));
    let console = ("anbernic-stock", "roms");
    let mut c = Copying::of(console.0, console.1, &borrowed(&own), &borrowed(&stock()));
    let (plan, took) = timed("the plan, with 12,000 covers", || c.plan());
    assert_eq!((plan.games.len(), plan.pictures.len()), (N, N));
    assert!(took < Duration::from_secs(2), "{took:?}");
    // 500 games and their covers.
    let (cut, took) = timed("copying 500 games with their cover", || {
        c.cut(Step::Stored, 999)
    });
    assert!(cut);
    println!("  {:.1} ms each file", took.as_secs_f64());
}

#[test]
#[ignore = "figures"]
fn reading_again_what_fifty_touched() {
    let mut own = small(12_000);
    let mut there = stock();
    there.extend((own.iter()).map(|(name, bytes)| (format!("roms/{name}"), bytes.clone())));
    own.extend((0..50).map(|i| (format!("snes/More {i:02}.sfc"), noise(20_000 + i))));
    let mut c = Copying::new(&borrowed(&own), &borrowed(&there));
    assert_eq!(c.copy().done.len(), 50);
    let (job, storage) = (c.job(), c.storage());
    let (roots, data, library_dir) = (c.roots(), c.data(), c.p.path("db"));
    // It is known by itself, or it would not be read.
    let mut answers = c.p.answers.clone();
    (answers.settle(&c.p.f.db, &c.p.f.fake, &storage)).unwrap();
    c.p.answers = answers;
    let (done, took) = timed("reading again what a job of 50 touched", || {
        let env = FinishEnv {
            read: ReadEnv {
                resolver: &c.p.f.fake,
                systems: &c.p.systems,
                answers: &c.p.answers,
                cancel: &AtomicBool::new(false),
            },
            forbidden: &c.forbidden,
            dats: &NoDats,
            seed: 1,
            library_dir: &library_dir,
            data_dir: &data,
            roots: &roots,
        };
        finish_job(&mut c.p.f.db, &storage, &job, &env).unwrap()
    });
    assert!(done.read);
    assert!(took < Duration::from_secs(2), "{took:?}");
}

#[test]
#[ignore = "figures"]
fn undoing_a_thousand() {
    let mut c = Copying::new(&borrowed(&small(1000)), &borrowed(&stock()));
    assert_eq!(c.copy().done.len(), 1000);
    let (job, leave) = (c.job_id(), c.leave());
    let (undone, _) = timed("undoing 1,000", || {
        c.with(|db, env| undo_copy(db, leave, &job, false, env).unwrap())
    });
    assert_eq!(undone.undone.len(), 1000);
}

#[test]
#[ignore = "figures"]
fn one_big_file() {
    for gb in [2, 4] {
        let mut c = Copying::new(&[("snes/Big.sfc", noise(9000))], &borrowed(&stock()));
        let path = c.p.root().join("snes/Big.sfc");
        let file = File::options().write(true).open(path).unwrap();
        file.set_len(gb << 30).unwrap();
        drop(file);
        library_fx::rescan(&mut c.p.f, 2);
        let plan = c.plan();
        let before = most_memory();
        let (report, took) = timed(&format!("copying one of {gb} GB"), || {
            c.try_copy_of(&plan).unwrap()
        });
        assert_eq!(report.done.len(), 1);
        let grew = most_memory() - before;
        println!(
            "  {:.0} MB/s, read back too; memory grew {} KB",
            (gb << 30) as f64 / 1e6 / took.as_secs_f64(),
            grew >> 10
        );
        assert!(grew < 64 << 20, "{grew}");
    }
}

/// With each of them left by Coverly, and 500 changed on the console.
#[test]
#[ignore = "figures"]
fn twelve_thousand_rows_with_what_changed() {
    const N: usize = 12_000;
    let own = small(N);
    let there: Vec<(String, Vec<u8>)> = (own.iter().enumerate())
        .map(|(i, (name, bytes))| {
            let mut bytes = bytes.clone();
            if i % 24 == 0 {
                bytes.extend([7; 50]);
            }
            (format!("roms/{name}"), bytes)
        })
        .collect();
    let c = Copying::new(&borrowed(&own), &borrowed(&there));
    for _ in 0..3 {
        timed("a page, before anything was left", || {
            c.p.page(&c.d, &all())
        });
    }
    let sql = "INSERT INTO device_left (storage_id, rel_path, game_id, part, size, mtime_ns,
                 crc32, sha1, verified, job)
               SELECT g.storage_id, f.rel_path, g.game_id, 'rom', l.size, 1, '00000000', '', 1, 'j'
               FROM device_files f JOIN device_games g ON g.id = f.device_game_id
                 JOIN files l ON l.game_id = g.game_id";
    assert_eq!(c.p.f.db.conn().execute(sql, []).unwrap(), N);
    // Of the ones that are the same, the sums do not matter.
    let filter = |status| RowsQuery {
        status: Some(status),
        ..all()
    };
    for _ in 0..3 {
        let (rows, took) = timed("the changed ones", || {
            c.p.page(&c.d, &filter(Status::Changed))
        });
        assert_eq!(rows.total, N / 24);
        // The plan said 100 ms: a page is 80, and this adds some 50. It was
        // 95 s when SQLite chose the order of the tables.
        assert!(took < Duration::from_millis(250), "{took:?}");
    }
    let (_, took) = timed("the plan of a copy", || c.plan());
    assert!(took < Duration::from_secs(2), "{took:?}");
}

/// The longest time in a row that nobody else can write in the library.
#[test]
#[ignore = "figures"]
fn an_import_does_not_keep_others_waiting() {
    const N: usize = 1_500;
    let there: Vec<(String, Vec<u8>)> = (small(N).into_iter())
        .map(|(name, bytes)| (format!("roms/{name}"), bytes))
        .collect();
    let mut c = Copying::new(&[], &borrowed(&there));
    let file = LibraryDb::path_in(&c.p.path("db"));
    let over = AtomicBool::new(false);
    let (began, begins) = std::sync::mpsc::channel();
    let longest = std::thread::scope(|s| {
        let other = s.spawn(|| {
            let db = rusqlite::Connection::open(file).unwrap();
            db.busy_timeout(Duration::ZERO).unwrap();
            db.execute_batch("BEGIN IMMEDIATE; ROLLBACK").unwrap();
            began.send(()).unwrap();
            let (mut longest, mut free) = (Duration::ZERO, Instant::now());
            while !over.load(Ordering::Relaxed) {
                if db.execute_batch("BEGIN IMMEDIATE; ROLLBACK").is_ok() {
                    longest = longest.max(free.elapsed());
                    free = Instant::now();
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            // Also the wait that it is in now.
            longest.max(free.elapsed())
        });
        begins.recv().unwrap();
        let report = bringing::bring(&mut c);
        over.store(true, Ordering::Relaxed);
        assert_eq!(report.games.len(), N);
        other.join().unwrap()
    });
    println!("others waited at most {longest:.2?}");
    assert!(longest < Duration::from_secs(1), "{longest:?}");
    let unread: i64 = c.count(
        "SELECT (SELECT count(*) FROM device_files WHERE evidence_json NOT LIKE '%full%')
              + (SELECT count(*) FROM files) - (SELECT count(*) FROM file_evidence
                                                WHERE evidence_json LIKE '%full%')",
    );
    assert_eq!(unread, 0);
}

/// Cartridges of one size: every one could be any other.
#[test]
#[ignore = "figures"]
fn the_plan_of_an_import_with_all_of_one_size() {
    const N: usize = 1_500;
    let of = |from: usize, dir: &str| -> Vec<(String, Vec<u8>)> {
        (from..from + N)
            .map(|i| {
                let mut bytes = noise(1024);
                bytes[..8].copy_from_slice(&(i as u64).to_le_bytes());
                (format!("{dir}/Game {i:04}.gba"), bytes)
            })
            .collect()
    };
    let (own, there) = (of(0, "gba"), of(N, "roms/gba"));
    let c = Copying::new(&borrowed(&own), &borrowed(&there));
    timed("the plan of the import", || bringing::plan(&c));
}

#[test]
#[ignore = "figures"]
fn a_thousand_games_brought() {
    const N: usize = 1_000;
    let there: Vec<(String, Vec<u8>)> = (small(N).into_iter())
        .map(|(name, bytes)| (format!("roms/{name}"), bytes))
        .collect();
    let mut c = Copying::new(&[], &borrowed(&there));
    let (plan, _) = timed("the plan of the import", || bringing::plan(&c));
    assert_eq!(plan.games().count(), N);
    let (report, _) = timed("bringing 1,000 files", || bringing::bring(&mut c));
    assert_eq!(report.games.len(), N);
    let (undone, _) = timed("undoing it", || bringing::undo(&mut c));
    assert!(undone.waits.is_empty() && undone.kept.is_empty());
}
