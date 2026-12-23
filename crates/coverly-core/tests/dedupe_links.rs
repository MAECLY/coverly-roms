//! Links between folders and games of one library: what looks like two
//! copies may be one, and what a copy takes with it may be what the other
//! one uses.
#![cfg(unix)]

mod dedupe_fx;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use coverly_core::dedupe::*;
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::undo_job_with;
use dedupe_fx::{fx_new, Fx};

const CUE: &[u8] = b"FILE \"Final.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
const M3U: &[u8] = b"discs/Final.cue\n";

fn ln(to: PathBuf, link: PathBuf) {
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    symlink(to, link).unwrap();
}

/// The real files, and what every path outside the quarantine reads as.
type Look = (BTreeMap<PathBuf, Vec<u8>>, BTreeSet<Vec<u8>>);

fn look(f: &Fx) -> Look {
    let (mut files, mut read) = (BTreeMap::new(), BTreeSet::new());
    let mut todo = vec![(f.root(), true)];
    while let Some((dir, real)) = todo.pop() {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let real = real && !e.file_type().unwrap().is_symlink();
            if e.path().is_dir() {
                todo.push((e.path(), real));
                continue;
            }
            let Ok(bytes) = fs::read(e.path()) else {
                continue;
            };
            if !e.path().to_string_lossy().contains("_Duplicados") {
                read.insert(bytes.clone());
            }
            if real {
                files.insert(e.path(), bytes);
            }
        }
    }
    (files, read)
}

fn is_aside(o: &DedupeOutcome) -> bool {
    matches!(
        o.status,
        DedupeItemStatus::Quarantined { .. } | DedupeItemStatus::Trashed { .. }
    )
}

/// Whatever is linked to whatever, everything that could be read still can
/// after the job, and its undo puts every file back.
fn nothing_is_lost(name: &str, setup: impl Fn(&Fx)) -> usize {
    let mut acted = 0;
    for follow in [true, false] {
        for trash in [false, true] {
            let what = format!("{name}: follow {follow}, trash {trash}");
            let mut f = fx_new();
            f.follow = follow;
            setup(&f);
            let before = look(&f);
            let report = f.apply(&f.plan_with(trash));
            acted += report.outcomes.iter().filter(|o| is_aside(o)).count();
            let lost: Vec<_> = before.1.difference(&look(&f).1).cloned().collect();
            assert!(lost.is_empty(), "{what}: {} gone", lost.len());
            if let Some(job) = report.job {
                let bin = FakeTrash::new(f.base.join("trash"));
                undo_job_with(&f.base.join("data"), &job, &bin).unwrap();
            }
            assert!(before == look(&f), "{what}: not undone");
        }
    }
    acted
}

#[test]
fn a_game_seen_through_a_link_is_not_a_copy() {
    for (to, link) in [
        ("GBA/Wario", "GBA/Wario Land"),
        ("GBA/Wario", "GBA/more/Wario"),
        ("GBA", "Game Boy Advance"),
    ] {
        let acted = nothing_is_lost(link, |f| {
            f.put("A", "GBA/Wario/Wario.gba", &fx::gba());
            f.put("A", "GBA/x.gba", &fx::gba_tagged(9));
            ln(f.at("A", to), f.at("A", link));
        });
        assert_eq!(acted, 0, "{link}");
    }
}

#[test]
fn a_set_with_discs_behind_a_link_keeps_them() {
    nothing_is_lost("discs", |f| {
        f.put("A", "PS1/Final.m3u", M3U);
        f.put("B", "PS1/Final.m3u", M3U);
        f.put("B", "PS1/discs/Final.cue", CUE);
        f.put("B", "PS1/discs/Final.bin", &[7; 4704]);
        ln(f.at("B", "PS1/discs"), f.at("A", "PS1/discs"));
    });
}

#[test]
fn a_save_or_a_cover_two_copies_share_through_a_link_stays() {
    for (dir, file, bytes) in [
        ("GBA", "Wario.sav", &[7u8; 512][..]),
        ("GBA/.media", "Wario.png", b"png-only"),
    ] {
        for (real, link) in [("A", "B"), ("B", "A")] {
            nothing_is_lost(&format!("{file} of {real}, a link to the file"), |f| {
                f.put("A", "GBA/Wario.gba", &fx::gba());
                f.put("B", "GBA/Wario.gba", &fx::gba());
                let rel = format!("{dir}/{file}");
                f.put(real, &rel, bytes);
                ln(f.at(real, &rel), f.at(link, &rel));
            });
        }
    }
    for (real, link) in [("A", "B"), ("B", "A")] {
        nothing_is_lost("a link to the folder of the covers", |f| {
            f.put("A", "GBA/Wario.gba", &fx::gba());
            f.put("B", "GBA/Wario.gba", &fx::gba());
            f.put(real, "GBA/.media/Wario.png", b"png-only");
            ln(f.at(real, "GBA/.media"), f.at(link, "GBA/.media"));
        });
    }
}

#[test]
fn a_disc_hard_linked_with_the_one_that_stays_frees_nothing() {
    let f = fx_new();
    f.put("A", "PS1/Final.cue", CUE);
    let bin = f.put("A", "PS1/Final.bin", &[7; 47040]);
    f.put("B", "PS1/Final.cue", CUE);
    if fs::hard_link(bin, f.at("B", "PS1/Final.bin")).is_err() {
        return; // FAT has none.
    }
    let plan = f.plan_with(false);
    assert_eq!((plan.totals.extras, plan.totals.bytes), (0, 0));
}

/// The copy became another name of the one that stays after the plan: only
/// a copy is set aside, never the same file.
#[test]
fn a_link_made_since_the_plan_keeps_the_only_copy() {
    let f = fx_new();
    f.put("A", "GBA/Wario.gba", &fx::gba());
    f.put("B", "GBA/Wario.gba", &fx::gba());
    let (a, b) = (f.at("A", "GBA/Wario.gba"), f.at("B", "GBA/Wario.gba"));
    for p in [&a, &b] {
        coverly_core::dedupe::testing::pin_mtime(p, 500);
    }
    let plan = f.plan_with(false);
    // The folder of the copy is now a link to the folder of the one kept.
    fs::remove_dir_all(b.parent().unwrap()).unwrap();
    ln(
        a.parent().unwrap().to_path_buf(),
        b.parent().unwrap().to_path_buf(),
    );
    let report = f.apply(&plan);
    assert!(!report.outcomes.iter().any(is_aside), "{report:#?}");
    assert!(a.is_file());
}

#[test]
fn two_real_copies_are_still_set_aside() {
    let acted = nothing_is_lost("two folders", |f| {
        for d in ["A", "B"] {
            f.put(d, "GBA/Wario.gba", &fx::gba());
            f.put(d, "PS1/Final.cue", CUE);
            f.put(d, "PS1/Final.bin", &[7; 4704]);
        }
    });
    assert_eq!(acted, 8);
}
