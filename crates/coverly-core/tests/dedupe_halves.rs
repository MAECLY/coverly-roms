//! A game is never left in two halves by its duplicates: its discs, its
//! updates, its sheet, its save, or what another game links to.

mod dedupe_fx;

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use coverly_core::consoles::testing as ct;
use coverly_core::dedupe::*;
use coverly_core::disc::testing as dt;
use coverly_core::identify::sniff::fixtures as sniff;
use coverly_core::write::trash::{FakeTrash, TrashBackend, TrashError};
use coverly_core::write::Fingerprint;
use dedupe_fx::{fx_new, Fx};

fn disc(serial: &str, fill: u8) -> Vec<u8> {
    let cnf = format!("BOOT = cdrom:\\{serial};1\r\nTCB = 4\r\nEVENT = 10\r\nSTACK = 801FFFF0\r\n");
    dt::IsoBuilder::new("PLAYSTATION")
        .file("SYSTEM.CNF;1", cnf.as_bytes())
        .raw(true)
        .licence(dt::PSX_LICENCE)
        .file("DATA.BIN;1", &vec![fill; 60_000])
        .build()
}

fn cue(bin: &str) -> Vec<u8> {
    format!("FILE \"{bin}\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n").into_bytes()
}

fn put_disc(f: &Fx, disk: &str, n: u8) {
    let name = format!("PS1/G/G (Disc {n})");
    f.put(
        disk,
        &format!("{name}.cue"),
        &cue(&format!("G (Disc {n}).bin")),
    );
    f.put(
        disk,
        &format!("{name}.bin"),
        &disc(&format!("SLUS_00{n}.0{n}"), n),
    );
}

/// `act`, or why each group is only reported.
fn whys(p: &DedupePlan) -> Vec<String> {
    let word = |a: &GroupAction| match serde_json::to_value(a).unwrap() {
        serde_json::Value::String(word) => word,
        v => match v.pointer("/why/kind").or(v.get("why")).or(v.get("kind")) {
            Some(serde_json::Value::String(word)) => word.clone(),
            _ => v.to_string(),
        },
    };
    p.groups.iter().map(|g| word(&g.action)).collect()
}

#[test]
fn a_set_of_discs_is_not_split_between_two_folders() {
    let f = fx_new();
    for d in ["A", "B"] {
        put_disc(&f, d, 1);
        put_disc(&f, d, 2);
    }
    let whole = f.plan_with(false);
    assert_eq!(whys(&whole), ["act"; 2], "all of B leaves");

    // The save of the second disc makes the rules keep it in the other folder.
    f.put("B", "PS1/G/G (Disc 2).srm", &[7; 64]);
    let mut plan = f.plan_with(false);
    assert_eq!(whys(&plan), ["splits-set"; 2]);

    // Asked to keep both on B, they go together.
    let first = plan.groups.iter().find(|g| g.title.contains("Disc 1"));
    let (group, member) = {
        let g = first.unwrap();
        let on_b = |m: &&Member| {
            m.unit
                .primary
                .starts_with(f.at("B", "PS1/x").parent().unwrap())
        };
        (g.id, g.members.iter().find(on_b).unwrap().id)
    };
    set_keeper(&mut plan, group, member, &f.cache).unwrap();
    assert_eq!(whys(&plan), ["act"; 2]);

    // One of them left alone keeps the other.
    let other = plan.groups.iter().find(|g| g.id != group).unwrap().id;
    skip_group(&mut plan, other, true);
    assert!(plan.groups.iter().all(|g| g.action != GroupAction::Act));
    skip_group(&mut plan, other, false);
    assert_eq!(whys(&plan), ["act"; 2]);
}

#[test]
fn a_disc_that_the_other_place_lacks_keeps_the_set() {
    let f = fx_new();
    put_disc(&f, "A", 1);
    put_disc(&f, "B", 1);
    put_disc(&f, "B", 2);
    let plan = f.plan_with(false);
    assert_eq!(whys(&plan), ["splits-set"]);
}

fn package(title: &str, fill: u8) -> Vec<u8> {
    let ticket = format!("{title}000000000000000a.tik");
    ct::nsp(&[(&ticket, &[1; 704]), ("a.nca", &[fill; 5000])]).bytes()
}

#[test]
fn an_update_stays_with_its_own_game() {
    let f = fx_new();
    for (game, fill) in [("Game (USA)", 1), ("Game (Europe)", 2)] {
        let dir = format!("Switch/{game}");
        f.put(
            "A",
            &format!("{dir}/{game}.nsp"),
            &package("0100000000010000", fill),
        );
        f.put(
            "A",
            &format!("{dir}/Updates/Game [v65536].nsp"),
            &package("0100000000010800", 5),
        );
    }
    let plan = f.plan_with(false);
    let updates = plan.groups.iter().position(|g| {
        let first = &g.members[0].unit.primary;
        first.to_string_lossy().contains("Updates")
    });
    assert_eq!(whys(&plan)[updates.unwrap()], "other-game");

    // Twice in the folder of one game is a copy too many.
    f.put(
        "A",
        "Switch/Game (USA)/Updates/Game copy [v65536].nsp",
        &package("0100000000010800", 5),
    );
    fs::remove_dir_all(f.at("A", "Switch/Game (Europe)")).unwrap();
    assert_eq!(whys(&f.plan_with(false)), ["act"]);
}

#[test]
fn a_disc_with_its_sheet_stays_over_the_bare_track() {
    let f = fx_new();
    f.put("A", "PS1/C.bin", &disc("SCUS_945.70", 3));
    f.put("B", "PS1/C.cue", &cue("C.bin"));
    f.put("B", "PS1/C.bin", &disc("SCUS_945.70", 3));
    let plan = f.plan_with(false);
    let g = &plan.groups[0];
    assert_eq!(g.action, GroupAction::Act);
    assert_eq!(g.members[g.keeper].unit.primary, f.at("B", "PS1/C.cue"));

    // The save makes the bare track stay: then nothing goes.
    f.put("A", "PS1/C.srm", &[7; 64]);
    let plan = f.plan_with(false);
    assert_eq!(whys(&plan), ["not-comparable"]);
}

#[test]
fn a_save_named_after_the_whole_file_counts() {
    let f = fx_new();
    f.put("A", "GBA/Aria (USA).gba", &sniff::gba_tagged(1));
    f.put("A", "GBA/Aria.gba", &sniff::gba_tagged(1));
    f.put("A", "GBA/Aria.gba.sav", &[7; 64]);
    let plan = f.plan_with(false);
    let g = &plan.groups[0];
    assert_eq!(g.members[g.keeper].unit.primary, f.at("A", "GBA/Aria.gba"));

    f.put("A", "GBA/Aria (USA).gba.sav", &[8; 64]);
    let plan = f.plan_with(true);
    assert!(matches!(
        plan.groups[0].action,
        GroupAction::Conflict { .. }
    ));
}

#[cfg(unix)]
#[test]
fn a_folder_another_game_links_into_stays() {
    let f = fx_new();
    for n in ["GA", "GB"] {
        let game = format!("PS3/{n}/PS3_GAME");
        f.put(
            "A",
            &format!("{game}/PARAM.SFO"),
            &ct::ps3_sfo("BLUS12345", "DG"),
        );
        f.put("A", &format!("{game}/USRDIR/EBOOT.BIN"), &[5; 9000]);
        f.put("A", &format!("{game}/USRDIR/data.psarc"), &[6; 9000]);
    }
    assert_eq!(whys(&f.plan_with(false)), ["act"]);
    f.put(
        "A",
        "PS3/GC/PS3_GAME/PARAM.SFO",
        &ct::ps3_sfo("BLUS99999", "DG"),
    );
    std::os::unix::fs::symlink(
        f.at("A", "PS3/GB/PS3_GAME/USRDIR/data.psarc"),
        f.at("A", "PS3/GC/data.psarc"),
    )
    .unwrap();
    assert!(f.plan_with(false).groups.is_empty());
}

/// A Trash that kills the job when it takes its second file.
struct Kills(FakeTrash, AtomicUsize);

impl TrashBackend for Kills {
    fn trash(&self, path: &Path) -> Result<Option<PathBuf>, TrashError> {
        assert!(self.1.fetch_sub(1, Ordering::SeqCst) > 0, "killed");
        self.0.trash(path)
    }

    fn find(&self, from: &Path, at: &str, fp: &Fingerprint) -> Option<PathBuf> {
        self.0.find(from, at, fp)
    }

    fn available(&self, _: &Path) -> bool {
        true
    }

    fn holds(&self, a: &Path, b: &Path) -> bool {
        self.0.holds(a, b)
    }
}

#[test]
fn a_disc_left_in_two_halves_is_said() {
    let f = fx_new();
    for d in ["A", "B"] {
        f.put(d, "PS1/C.cue", &cue("C.bin"));
        f.put(d, "PS1/C.bin", &disc("SCUS_945.70", 3));
    }
    fs::create_dir_all(f.base.join("data")).unwrap();
    let plan = f.plan_with(true);
    let trash = Kills(FakeTrash::new(f.base.join("trash")), 1.into());
    let died = catch_unwind(AssertUnwindSafe(|| {
        f.env(&trash, |e| {
            apply_dedupe(&plan, &DedupeDecisions::default(), e)
        })
    }));
    assert!(died.is_err());
    let job = coverly_core::write::list_jobs(&f.base.join("data")).unwrap()[0]
        .job
        .clone();
    fs::remove_file(f.at("A", "PS1/C.bin")).unwrap();
    let trash = FakeTrash::new(f.base.join("trash"));
    let report = f.env(&trash, |e| resume_dedupe(&job, e)).unwrap();
    assert!(
        matches!(report.outcomes[0].status, DedupeItemStatus::Failed { .. }),
        "{:?}",
        report.outcomes
    );
    assert!(f.at("B", "PS1/C.bin").is_file());
}
