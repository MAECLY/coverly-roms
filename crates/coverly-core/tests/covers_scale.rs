//! Opening a very large card whose pictures are where an earlier version
//! wrote them, and moving them: 12,000 games with three each (devices spec
//! V18). Ignored by default: `cargo test --release -p coverly-core
//! --features test-util --test covers_scale -- --ignored --nocapture`.

mod common;

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use coverly_core::art::misplaced::{move_covers, plan_covers};
use coverly_core::art::resolve_art;
use coverly_core::profiles::{fit_to_root, Media};
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::systems::SystemDb;
use coverly_core::write::{undo_job, JournalTag};
use tempfile::TempDir;

use common::{profile, write};

fn times(games: usize) -> [Duration; 4] {
    let (card, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    for i in 0..games {
        write(card.path(), &format!("ROMs/a2600/Game {i:05}.a26"), "x");
        for kind in ["covers", "screenshots", "titlescreens"] {
            let to = format!("downloaded_media/a2600/{kind}/Game {i:05}.png");
            write(card.path(), &to, "picture");
        }
    }
    let db = SystemDb::builtin();
    let open = || {
        let at = Instant::now();
        let p = fit_to_root(&profile("esde"), card.path(), &db);
        let scan = scan_library(card.path(), &p, &db, &ScanOptions::default());
        let art = resolve_art(&scan, &p, &db, &Media::ALL);
        (art, at.elapsed())
    };
    let _ = open();
    let (art, opening) = open();
    let at = Instant::now();
    let plan = plan_covers(card.path(), &art);
    let planning = at.elapsed();
    assert_eq!(plan.moves.len(), 3 * games);
    let at = Instant::now();
    let done = move_covers(
        card.path(),
        data.path(),
        &plan,
        JournalTag::default(),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    let moving = at.elapsed();
    assert_eq!((done.moved, done.left.len()), (3 * games, 0));
    let at = Instant::now();
    undo_job(data.path(), &done.job.unwrap()).unwrap();
    let undoing = at.elapsed();
    eprintln!(
        "{games} games: open {opening:?}, plan {planning:?}, move {moving:?}, undo {undoing:?}"
    );
    [opening, planning, moving, undoing]
}

/// Each picture is written down on the disk before it moves, as in every
/// other job: that is what the time goes in, and it grows with their number.
/// The undo looks at the whole folder for each one, as every undo of a move
/// does, so with this many in one folder it takes longer than that.
#[test]
#[ignore = "12,000 games"]
fn a_large_card_opens_plans_and_moves_in_time() {
    let [_, _, small, _] = times(1_000);
    let [opening, planning, large, _] = times(12_000);
    assert!(opening < Duration::from_secs(2), "{opening:?}");
    assert!(planning < Duration::from_secs(1), "{planning:?}");
    assert!(large < small * 24, "{small:?}, {large:?}");
}
