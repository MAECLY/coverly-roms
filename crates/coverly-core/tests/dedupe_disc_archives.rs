//! A game of a disc system in an archive against the same one loose.
#![cfg(unix)]

mod dedupe_fx;

use std::io::Write;
use std::path::PathBuf;

use coverly_core::dedupe::*;
use coverly_core::disc::testing as dt;
use dedupe_fx::{fx_new, Fx};
use zip::write::SimpleFileOptions;

const CUE: &[u8] = b"FILE \"Crash.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";

fn disc(raw: bool, byte: u8) -> Vec<u8> {
    let b = dt::IsoBuilder::new("PLAYSTATION").file(
        "SYSTEM.CNF;1",
        b"BOOT = cdrom:\\SCUS_945.70;1\r\nTCB = 4\r\nEVENT = 10\r\nSTACK = 801FFFF0\r\n",
    );
    let b = if raw {
        b.raw(true).licence(dt::PSX_LICENCE)
    } else {
        b
    };
    b.file("DATA.BIN;1", &vec![byte; 300_000]).build()
}

fn zipped(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        w.start_file(*name, SimpleFileOptions::default()).unwrap();
        w.write_all(bytes).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// Cleans the two locations; which of `files` are still there.
fn cleaned(f: &Fx, files: &[&PathBuf]) -> Vec<bool> {
    f.apply_all(&f.plan_with(&["A", "B"], false));
    files.iter().map(|p| p.exists()).collect()
}

#[test]
fn one_file_in_an_archive_is_the_loose_one_when_its_bytes_are() {
    for ext in ["iso", "bin"] {
        let f = fx_new();
        let image = disc(ext == "bin", 0x5A);
        let name = format!("Crash.{ext}");
        let loose = f.put("A", &format!("PS1/{name}"), &image);
        let zip = f.put("B", "PS1/Crash.zip", &zipped(&[(&name, &image)]));
        let there = cleaned(&f, &[&loose, &zip]);
        assert_eq!(there.iter().filter(|t| **t).count(), 1, "{ext} {there:?}");
    }
}

/// The same disc by its serial and its volume, and other bytes.
#[test]
fn a_disc_with_other_bytes_costs_none() {
    let f = fx_new();
    let loose = f.put("A", "PS1/Crash.iso", &disc(false, 0x5A));
    let other = disc(false, 0x5B);
    let zip = f.put("B", "PS1/Crash.zip", &zipped(&[("Crash.iso", &other)]));
    assert_eq!(cleaned(&f, &[&loose, &zip]), [true, true]);
}

#[test]
fn a_disc_with_its_sheet_in_an_archive_is_never_moved_for_the_loose_one() {
    let f = fx_new();
    let bin = disc(true, 0x5A);
    let cue = f.put("A", "PS1/Crash.cue", CUE);
    let track = f.put("A", "PS1/Crash.bin", &bin);
    let inside = zipped(&[("Crash.cue", CUE), ("Crash.bin", &bin)]);
    let zip = f.put("B", "PS1/Crash.zip", &inside);
    let plan = f.plan_with(&["A", "B"], false);
    assert_eq!(plan.groups.len(), 1);
    for g in &plan.groups {
        let why = ReportWhy::NotComparable;
        assert_eq!(g.action, GroupAction::ReportOnly { why });
    }
    assert_eq!(cleaned(&f, &[&cue, &track, &zip]), [true, true, true]);
}

#[test]
fn two_archives_with_the_same_bytes_are_copies() {
    let f = fx_new();
    let inside = zipped(&[("Crash.cue", CUE), ("Crash.bin", &disc(true, 0x5A))]);
    let one = f.put("A", "PS1/Crash.zip", &inside);
    let two = f.put("B", "PS1/Crash.zip", &inside);
    let there = cleaned(&f, &[&one, &two]);
    assert_eq!(there.iter().filter(|t| **t).count(), 1);
}

/// Every order of three.
const ORDERS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

/// The archive does not decide for the loose copies, and is told apart.
#[test]
fn an_archive_of_tracks_does_not_hold_back_the_loose_copies() {
    let bin = disc(true, 0x5A);
    let inside = zipped(&[("Crash.cue", CUE), ("Crash.bin", &bin)]);
    for order in ORDERS {
        for keep in [None, Some(0), Some(1)] {
            let mut f = fx_new();
            let at = |n: usize, name: &str| format!("PS1/{}/{name}", order[n]);
            let loose = [0, 1].map(|n| {
                f.put("A", &at(n, "Crash.bin"), &bin);
                f.put("A", &at(n, "Crash.cue"), CUE)
            });
            let zip = f.put("A", &at(2, "Crash.zip"), &inside);
            f.keep = keep.map(|n: usize| loose[n].clone()).into_iter().collect();
            let plan = f.plan_with(&["A"], false);
            let acts: Vec<_> = (plan.groups.iter())
                .filter(|g| g.action == GroupAction::Act)
                .collect();
            assert_eq!(
                (acts.len(), plan.totals.extras),
                (1, 1),
                "{order:?} {keep:?}"
            );
            assert!(acts[0].members.iter().all(|m| m.unit.primary != zip));
            let told = |g: &&DupGroup| g.members.iter().any(|m| m.unit.primary == zip);
            let told = plan.groups.iter().find(told).expect("the archive is told");
            assert_ne!(told.members[told.keeper].unit.primary, zip);
            let why = ReportWhy::NotComparable;
            assert_eq!(told.action, GroupAction::ReportOnly { why });

            f.apply_all(&plan);
            assert!(zip.exists());
            let left: Vec<bool> = loose.iter().map(|p| p.exists()).collect();
            assert!(left[0] != left[1], "{order:?} {left:?}");
            if let Some(n) = keep {
                assert!(left[n]);
            }
        }
    }
}

/// Neither does one with the track alone, beside another format of it.
#[test]
fn an_archive_of_one_file_does_not_hold_back_another_format() {
    let bin = disc(true, 0x5A);
    let inside = zipped(&[("Crash.bin", &bin)]);
    for order in ORDERS {
        let f = fx_new();
        let at = |n: usize, name: &str| format!("PS1/{}/{name}", order[n]);
        f.put("A", &at(0, "Crash.bin"), &bin);
        let cue = f.put("A", &at(0, "Crash.cue"), CUE);
        let alone = f.put("A", &at(1, "Crash.bin"), &bin);
        let without = f.plan_with(&["A"], false).totals.extras;
        assert_eq!(without, 1);
        f.put("A", &at(2, "Crash.zip"), &inside);
        let plan = f.plan_with(&["A"], false);
        assert!(plan.totals.extras >= without, "{order:?}");
        f.apply_all(&plan);
        assert!(cue.exists() != alone.exists(), "{order:?}");
    }
}

/// Nor the discs of a game that leave together.
#[test]
fn an_archive_does_not_split_a_set_of_discs() {
    for with_archive in [false, true] {
        let f = fx_new();
        let mut cues = Vec::new();
        for n in 1..=2u8 {
            let mut bin = disc(true, n);
            // Each disc has its serial.
            let at = bin.windows(11).position(|w| w == b"SCUS_945.70").unwrap();
            bin[at + 10] = b'0' + n;
            let name = format!("Game (Disc {n})");
            let cue = String::from_utf8_lossy(CUE).replace("Crash", &name);
            for folder in ["a", "b"] {
                f.put("A", &format!("PS1/{folder}/{name}.bin"), &bin);
                cues.push(f.put("A", &format!("PS1/{folder}/{name}.cue"), cue.as_bytes()));
            }
            if with_archive && n == 1 {
                let (cue_in, bin_in) = (format!("{name}.cue"), format!("{name}.bin"));
                let inside = zipped(&[(&*cue_in, cue.as_bytes()), (&*bin_in, &bin)]);
                f.put("A", &format!("PS1/b/{name}.zip"), &inside);
            }
        }
        f.apply_all(&f.plan_with(&["A"], false));
        let left = cues.iter().filter(|p| p.exists()).count();
        assert_eq!(left, 2, "with the archive: {with_archive}");
    }
}

/// The user picks the other copy: the archive is told beside that one.
#[test]
fn the_archive_follows_the_copy_that_stays() {
    let f = fx_new();
    let bin = disc(true, 0x5A);
    for folder in ["a", "b"] {
        f.put("A", &format!("PS1/{folder}/Crash.bin"), &bin);
        f.put("A", &format!("PS1/{folder}/Crash.cue"), CUE);
    }
    let inside = zipped(&[("Crash.cue", CUE), ("Crash.bin", &bin)]);
    let zip = f.put("A", "PS1/b/Crash.zip", &inside);
    let mut plan = f.plan_with(&["A"], false);
    let acts = |p: &DedupePlan| {
        let n = p.groups.iter().position(|g| g.action == GroupAction::Act);
        n.expect("the loose ones act")
    };
    for _ in 0..2 {
        let g = &plan.groups[acts(&plan)];
        let (id, other) = (g.id, 1 - g.keeper);
        set_keeper(&mut plan, id, other, &f.cache).unwrap();
        let stays = {
            let g = &plan.groups[acts(&plan)];
            g.members[g.keeper].unit.primary.clone()
        };
        let told = &plan.groups[1 - acts(&plan)];
        let shown: Vec<_> = told.members.iter().map(|m| &m.unit.primary).collect();
        assert_eq!(shown.len(), 2);
        assert!(shown.contains(&&zip) && shown.contains(&&stays));
    }
    f.apply_all(&plan);
    assert!(zip.exists());
}
