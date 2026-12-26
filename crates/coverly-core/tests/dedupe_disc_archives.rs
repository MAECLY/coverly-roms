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
