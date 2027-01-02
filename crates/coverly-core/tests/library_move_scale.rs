//! Moving a very large batch (storage spec S8, 12,000 games): planning,
//! settling and undoing look at each folder once and count each location
//! once, however many games there are.

mod move_fx;

use std::time::{Duration, Instant};

use move_fx::{fx, Fx};

/// `n` games in one system folder, loose or each in its own folder.
fn stocked(n: usize, own_folder: bool) -> (Fx, Vec<String>) {
    let mut f = fx(&["A", "B"]);
    for i in 0..n {
        let rel = if own_folder {
            format!("SNES/Game {i:05}/Game {i:05}.sfc")
        } else {
            format!("SNES/Game {i:05}.sfc")
        };
        f.put("A", &rel, &(i as u64).to_le_bytes());
    }
    f.rescan("A", 1);
    let map = f.db.game_ids_by_path(&f.id("A")).unwrap();
    let ids = map.into_values().map(|v| v.0.clone()).collect();
    (f, ids)
}

/// Plans, settles and settles again after an undo; the time of each.
fn times(n: usize, own_folder: bool) -> [Duration; 3] {
    let (mut f, ids) = stocked(n, own_folder);
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let at = Instant::now();
    let mut p = f.plan(&ids, "B").unwrap();
    let plan = at.elapsed();
    assert_eq!((p.refused.len(), p.legs[0].games.len()), (0, n));
    let at = Instant::now();
    f.apply(&p.legs.remove(0), 100).unwrap();
    let apply = at.elapsed();
    let at = Instant::now();
    assert_eq!(f.settle(101).moved.len(), n);
    let settle = at.elapsed();
    f.undo(110);
    let at = Instant::now();
    assert_eq!(f.settle(111).moved.len(), n);
    let back = at.elapsed();
    eprintln!(
        "{n} games, own folder {own_folder}: plan {plan:?}, move {apply:?}, settle {settle:?}, after undo {back:?}"
    );
    [plan, settle, back]
}

/// Four times the games take about four times as long, not sixteen. A busy
/// machine can make one measure look worse than it is: only then it measures
/// again, up to three rounds, and the fastest time of each step counts.
#[test]
fn a_large_move_grows_with_its_games() {
    for own_folder in [false, true] {
        let (mut small, mut large) = ([Duration::MAX; 3], [Duration::MAX; 3]);
        for round in 1.. {
            small = fastest(small, times(500, own_folder));
            large = fastest(large, times(2000, own_folder));
            if grows_with_its_games(small, large) {
                break;
            }
            let found = format!("round {round}: {small:?} for 500, {large:?} for 2,000");
            assert!(round < 3, "{found}");
            eprintln!("over the limit, {found}");
        }
    }
}

fn fastest(a: [Duration; 3], b: [Duration; 3]) -> [Duration; 3] {
    [0, 1, 2].map(|i| a[i].min(b[i]))
}

/// No step takes ten times as long with four times the games.
fn grows_with_its_games(small: [Duration; 3], large: [Duration; 3]) -> bool {
    let most = small.map(|a| a.max(Duration::from_millis(100)) * 10);
    large.iter().zip(most).all(|(b, most)| *b < most)
}

/// `cargo test --release -- --ignored`: the numbers for 12,000 games.
#[test]
#[ignore = "measures; run in release"]
fn twelve_thousand() {
    for own_folder in [false, true] {
        times(3000, own_folder);
        times(12_000, own_folder);
    }
}
