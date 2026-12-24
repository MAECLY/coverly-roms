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

fn whys(p: &DedupePlan) -> Vec<&GroupAction> {
    p.groups.iter().map(|g| &g.action).collect()
}

fn why(w: ReportWhy) -> GroupAction {
    GroupAction::ReportOnly { why: w }
}

#[test]
fn a_set_of_discs_is_not_split_between_two_disks() {
    let f = fx_new();
    for d in ["A", "B"] {
        put_disc(&f, d, 1);
        put_disc(&f, d, 2);
    }
    let whole = f.plan_with(&["A", "B"], false);
    assert_eq!(whys(&whole), [&GroupAction::Act; 2], "all of B leaves");

    // The save of the second disc makes the rules keep it on the other disk.
    f.put("B", "PS1/G/G (Disc 2).srm", &[7; 64]);
    let mut plan = f.plan_with(&["A", "B"], false);
    assert_eq!(whys(&plan), [&why(ReportWhy::SplitsSet); 2]);

    // Asked to keep both on B, they go together.
    let first = plan.groups.iter().find(|g| g.title.contains("Disc 1"));
    let (group, member) = {
        let g = first.unwrap();
        let on_b = |m: &&Member| m.unit.primary.starts_with(f.base.join("B"));
        (g.id, g.members.iter().find(on_b).unwrap().id)
    };
    set_keeper(&mut plan, group, member, &f.cache).unwrap();
    assert_eq!(whys(&plan), [&GroupAction::Act; 2]);

    // One of them left alone keeps the other.
    let other = plan.groups.iter().find(|g| g.id != group).unwrap().id;
    skip_group(&mut plan, other, true);
    assert!(plan.groups.iter().all(|g| g.action != GroupAction::Act));
    skip_group(&mut plan, other, false);
    assert_eq!(whys(&plan), [&GroupAction::Act; 2]);
}

#[test]
fn a_disc_that_the_other_place_lacks_keeps_the_set() {
    let f = fx_new();
    put_disc(&f, "A", 1);
    put_disc(&f, "B", 1);
    put_disc(&f, "B", 2);
    let plan = f.plan_with(&["A", "B"], false);
    assert_eq!(whys(&plan), [&why(ReportWhy::SplitsSet)]);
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
    let plan = f.plan_with(&["A"], false);
    let updates = plan.groups.iter().filter(|g| {
        let first = &g.members[0].unit.primary;
        first.to_string_lossy().contains("Updates")
    });
    let actions: Vec<_> = updates.map(|g| g.action.clone()).collect();
    assert_eq!(actions, [why(ReportWhy::OtherGame)]);

    // Twice in the folder of one game is a copy too many.
    f.put(
        "A",
        "Switch/Game (USA)/Updates/Game copy [v65536].nsp",
        &package("0100000000010800", 5),
    );
    fs::remove_dir_all(f.at("A", "Switch/Game (Europe)")).unwrap();
    assert_eq!(whys(&f.plan_with(&["A"], false)), [&GroupAction::Act]);
}

#[test]
fn a_disc_with_its_sheet_stays_over_the_bare_track() {
    let f = fx_new();
    f.put("A", "PS1/C.bin", &disc("SCUS_945.70", 3));
    f.put("B", "PS1/C.cue", &cue("C.bin"));
    f.put("B", "PS1/C.bin", &disc("SCUS_945.70", 3));
    let plan = f.plan_with(&["A", "B"], false);
    let g = &plan.groups[0];
    assert_eq!(g.action, GroupAction::Act);
    assert_eq!(g.members[g.keeper].unit.primary, f.at("B", "PS1/C.cue"));

    // The save makes the bare track stay: then nothing goes.
    f.put("A", "PS1/C.srm", &[7; 64]);
    let plan = f.plan_with(&["A", "B"], false);
    assert_eq!(whys(&plan), [&why(ReportWhy::NotComparable)]);
}

#[test]
fn a_save_named_after_the_whole_file_counts() {
    let f = fx_new();
    f.put("A", "GBA/Aria (USA).gba", &sniff::gba_tagged(1));
    f.put("A", "GBA/Aria.gba", &sniff::gba_tagged(1));
    f.put("A", "GBA/Aria.gba.sav", &[7; 64]);
    let plan = f.plan_with(&["A"], false);
    let g = &plan.groups[0];
    assert_eq!(g.members[g.keeper].unit.primary, f.at("A", "GBA/Aria.gba"));

    f.put("A", "GBA/Aria (USA).gba.sav", &[8; 64]);
    let plan = f.plan_with(&["A"], true);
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
    assert_eq!(whys(&f.plan_with(&["A"], false)), [&GroupAction::Act]);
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
    assert!(f.plan_with(&["A"], false).groups.is_empty());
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
    let plan = f.plan_with(&["A", "B"], true);
    let part = split_by_location(&plan).remove(0).1;
    let trash = Kills(FakeTrash::new(f.base.join("trash")), 1.into());
    let died = catch_unwind(AssertUnwindSafe(|| {
        f.env(&trash, |e| {
            apply_dedupe(&part, &DedupeDecisions::default(), e)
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

fn put_named(f: &Fx, disk: &str, at: &str, n: u8) {
    let name = Path::new(at).file_name().unwrap().to_string_lossy();
    f.put(disk, &format!("PS1/{at}.cue"), &cue(&format!("{name}.bin")));
    f.put(
        disk,
        &format!("PS1/{at}.bin"),
        &disc(&format!("SLUS_00{n}.0{n}"), n),
    );
}

/// Every way people number the discs of a game.
#[test]
fn a_set_is_a_set_however_its_discs_are_numbered() {
    for (one, two) in [
        ("FF7 CD1", "FF7 CD2"),
        ("FF7 (CD1)", "FF7 (CD2)"),
        ("FF7 (Disc1)", "FF7 (Disc2)"),
        ("FF7 - Disc 1", "FF7 - Disc 2"),
        ("FF7 [Disc 1]", "FF7 [Disc 2]"),
        ("RE2 (USA) (Disc 1) (Leon)", "RE2 (USA) (Disc 2) (Claire)"),
        ("FF7_1", "FF7_2"),
        ("FF7", "FF7 (Disc 2)"),
        ("FF7 CD1/FF7 CD1", "FF7 CD2/FF7 CD2"),
        ("Disc 1/FF7", "Disc 2/FF7"),
        ("[SLUS-00700] FF7 (Disc 1)", "[SLUS-00701] FF7 (Disc 2)"),
        ("SCUS-94163 - FF7 (Disc 1)", "SCUS-94164 - FF7 (Disc 2)"),
        ("SLUS_007.00.FF7", "SLUS_007.01.FF7"),
        ("SLUS-00700 FF7/FF7", "SLUS-00701 FF7/FF7"),
        ("FF7 (Disc One)", "FF7 (Disc Two)"),
        ("FF7 (Disco Uno)", "FF7 (Disco Dos)"),
        ("FF7 (Disc I)", "FF7 (Disc II)"),
        ("FF7 (Disk 1A)", "FF7 (Disk 1B)"),
        ("FF7 [1of2]", "FF7 [2of2]"),
        ("FF7 Disc1of3", "FF7 Disc2of3"),
        ("FF7 (Arcade Disc)", "FF7 (Simulation Disc)"),
        ("FF7 D1", "FF7 D2"),
        ("FF7-D1 (USA)", "FF7-D2 (USA)"),
        ("ff7d1", "ff7d2"),
        ("FF7 D1/ff7", "FF7 D2/ff7"),
        ("FF7 - 1", "FF7 - 2"),
        ("FF7 (1)", "FF7 (2)"),
        ("1 - FF7", "2 - FF7"),
        ("FF7 1-2", "FF7 2-2"),
    ] {
        let f = fx_new();
        put_named(&f, "A", one, 1);
        put_named(&f, "B", one, 1);
        put_named(&f, "B", two, 2);
        let plan = f.plan_with(&["A", "B"], false);
        assert_eq!(whys(&plan), [&why(ReportWhy::SplitsSet)], "{one}");

        // With the whole set in both, the save of one disc keeps it whole.
        put_named(&f, "A", two, 2);
        let plan = f.plan_with(&["A", "B"], false);
        assert_eq!(whys(&plan), [&GroupAction::Act; 2], "{one}");
        f.put("B", &format!("PS1/{two}.srm"), &[7; 64]);
        let plan = f.plan_with(&["A", "B"], false);
        assert_eq!(whys(&plan), [&why(ReportWhy::SplitsSet); 2], "{one}");
    }
}

#[test]
fn the_sides_of_a_disk_and_the_second_disc_of_nintendont_stay() {
    let d64 = |n: u8| vec![n; 174_848];
    for (one, two) in [
        (
            "C64/M (1988)(L)(Disk 1 of 2 Side A).d64",
            "C64/M (1988)(L)(Disk 1 of 2 Side B).d64",
        ),
        ("C64/M (Side A).d64", "C64/M (Side B).d64"),
        ("C64/M Disk1.d64", "C64/M Disk2.d64"),
        ("C64/M_A.d64", "C64/M_B.d64"),
    ] {
        let f = fx_new();
        f.put("A", one, &d64(1));
        f.put("B", one, &d64(1));
        f.put("B", two, &d64(2));
        let plan = f.plan_with(&["A", "B"], false);
        assert_eq!(whys(&plan), [&why(ReportWhy::SplitsSet)], "{one}");
    }
    let gc = |n: u8| {
        let mut b = ct::gc_header("G4BE08", false);
        b.resize(0x8000, 0);
        b.extend(vec![n; 40_000]);
        b
    };
    let f = fx_new();
    f.put("A", "GameCube/RE4 [G4BE08]/game.iso", &gc(1));
    f.put("B", "GameCube/RE4 [G4BE08]/game.iso", &gc(1));
    f.put("B", "GameCube/RE4 [G4BE08]/disc2.iso", &gc(2));
    let plan = f.plan_with(&["A", "B"], false);
    assert_eq!(whys(&plan), [&why(ReportWhy::SplitsSet)]);
}

/// The same music in two games is a track of each.
#[test]
fn a_track_without_its_sheet_stays_with_its_disc() {
    let f = fx_new();
    for (game, serial, n) in [
        ("Rayman (USA)", "SLUS_000.05", 1),
        ("Rayman (Europe)", "SLES_000.49", 2),
    ] {
        f.put("A", &format!("PS1/{game} (Track 1).bin"), &disc(serial, n));
        f.put("A", &format!("PS1/{game} (Track 2).bin"), &[7; 23_520]);
    }
    let plan = f.plan_with(&["A"], false);
    assert_eq!(whys(&plan), [&why(ReportWhy::SplitsSet)]);
}

/// A game and what was bought for it, in one folder with all the others or
/// in a plain folder of its own.
#[test]
fn a_game_does_not_leave_its_update_behind() {
    let base = package("0100000000010000", 7);
    let added = [
        ("Game [0100000000010800][v65536].nsp", "0100000000010800", 5),
        ("Game DLC [0100000000011001][v0].nsp", "0100000000011001", 6),
    ];
    for dir in ["Switch", "Switch/Game"] {
        let f = fx_new();
        f.put("A", "Switch/Game.nsp", &base);
        f.put("B", &format!("{dir}/Game.nsp"), &base);
        assert_eq!(whys(&f.plan_with(&["A", "B"], false)), [&GroupAction::Act]);
        for (name, title, fill) in added {
            f.put("B", &format!("{dir}/{name}"), &package(title, fill));
        }
        let plan = f.plan_with(&["A", "B"], false);
        assert_eq!(whys(&plan), [&why(ReportWhy::HasChildren)], "{dir}");
        // All of it is in the other place too.
        for (name, title, fill) in added {
            f.put("A", &format!("Switch/{name}"), &package(title, fill));
        }
        let plan = f.plan_with(&["A", "B"], false);
        assert_eq!(whys(&plan), [&GroupAction::Act; 3], "{dir}");
    }

    let cia = |title| ct::cia(title, false, false).bytes();
    let f = fx_new();
    f.put("A", "3DS/Y.cia", &cia(0x0004_0000_0005_5E00));
    f.put("B", "3DS/Y.cia", &cia(0x0004_0000_0005_5E00));
    f.put("B", "3DS/Y (Update).cia", &cia(0x0004_000E_0005_5E00));
    let plan = f.plan_with(&["A", "B"], false);
    assert_eq!(whys(&plan), [&why(ReportWhy::HasChildren)]);
}

/// What a game needs beside it: the copy that stays has it too, or the
/// other one does not leave.
#[test]
fn a_game_stays_with_the_files_it_needs_beside_it() {
    let wii = {
        let mut b = ct::gc_header("RSBE01", true);
        b.resize(0x8000, 0);
        ct::wbfs(&b).head_bytes()
    };
    let mds = [&b"MEDIA DESCRIPTOR\x01\x05"[..], &[3; 500]].concat();
    let rom: Vec<u8> = (0..131_072u32).map(|n| (n * 7 % 251) as u8).collect();
    for (system, main, bytes, sides) in [
        ("Wii/B [RSBE01]", "RSBE01.wbfs", &wii, vec!["RSBE01.wbf1"]),
        ("Saturn", "P.mds", &mds, vec!["P.mdf"]),
        ("PS1", "M.bin", &disc("SCES_003.11", 4), vec!["M.sbi"]),
        ("PS1", "S.bin", &disc("SCES_003.11", 4), vec!["S.sub"]),
        ("PS1", "L.bin", &disc("SCES_003.11", 4), vec!["L.lsd"]),
        ("PS1", "T.bin", &disc("SCES_003.11", 4), vec!["T.toc"]),
        ("PS3", "G.iso", &vec![3; 80_000], vec!["G.dkey"]),
        ("SNES", "Z.sfc", &rom, vec!["Z.msu", "Z-1.pcm"]),
    ] {
        let f = fx_new();
        f.put("A", &format!("{system}/{main}"), bytes);
        f.put("B", &format!("{system}/{main}"), bytes);
        let at = |side: &str| format!("{system}/{side}");
        for side in &sides {
            f.put("B", &at(side), &[8; 900]);
        }
        let plan = f.plan_with(&["A", "B"], false);
        assert_eq!(whys(&plan), [&why(ReportWhy::NotComparable)], "{main}");

        // Both have it: it leaves with its game, if it is the same.
        for side in &sides {
            f.put("A", &at(side), &[8; 900]);
        }
        let plan = f.plan_with(&["A", "B"], false);
        assert_eq!(whys(&plan), [&GroupAction::Act], "{main}");
        let last = sides.last().unwrap();
        // A key is never read.
        if !last.ends_with("key") {
            f.put("A", &at(last), &[9; 900]);
            f.apply_all(&plan);
            assert!(f.at("B", &format!("{system}/{main}")).exists(), "{main}");
            f.put("A", &at(last), &[8; 900]);
        }
        f.apply_all(&plan);
        assert!(!f.at("B", &format!("{system}/{main}")).exists(), "{main}");
        for side in &sides {
            assert!(!f.at("B", &at(side)).exists(), "{side}");
        }
    }
}

/// Where emulators and front ends keep the saves of a game.
#[test]
fn a_save_in_any_save_folder_counts() {
    for at in [
        "saves/Aria.srm",
        "Saves/mGBA/Aria.srm",
        "Saves/CurrentProfile/saves/mGBA/Aria.srm",
        "saves/gba/mGBA/Aria.srm",
        "RetroArch/saves/Aria.srm",
        "MUOS/save/file/mGBA/Aria.srm",
        "GBA/Saves/Aria.sav",
        "GBA/New/saves/Aria.sav",
        "memcards/Aria_1.mcd",
    ] {
        let f = fx_new();
        f.put("A", "GBA/Aria (USA).gba", &sniff::gba_tagged(1));
        f.put("A", "GBA/New/Aria.gba", &sniff::gba_tagged(1));
        f.put("A", at, &[7; 600]);
        let plan = f.plan_with(&["A"], false);
        let g = &plan.groups[0];
        let kept = &g.members[g.keeper].unit.primary;
        assert_eq!(*kept, f.at("A", "GBA/New/Aria.gba"), "{at}");
    }
    // The save of another system's game is none of this one's.
    let f = fx_new();
    f.put("A", "GBA/Aria (USA).gba", &sniff::gba_tagged(1));
    f.put("A", "GBA/New/Aria.gba", &sniff::gba_tagged(1));
    f.put("A", "NDS/Aria.nds", &[9; 5000]);
    f.put("A", "NDS/saves/Aria.sav", &[7; 600]);
    let plan = f.plan_with(&["A"], false);
    let g = &plan.groups[0];
    let kept = &g.members[g.keeper];
    assert_eq!(kept.unit.primary, f.at("A", "GBA/Aria (USA).gba"));
}

/// macOS writes an accent in two characters, other systems in one.
#[test]
fn a_save_whose_accents_are_written_otherwise_counts() {
    let (one, two) = ("Pok\u{e9}mon", "Poke\u{301}mon");
    for (rom, save) in [(one, two), (two, one)] {
        let f = fx_new();
        f.put("A", "GBA/Other.gba", &sniff::gba_tagged(1));
        let played = f.put("B", &format!("GBA/{rom}.gba"), &sniff::gba_tagged(1));
        f.put("B", &format!("GBA/{save}.sav"), &[7; 600]);
        let plan = f.plan_with(&["A", "B"], false);
        let g = &plan.groups[0];
        assert_eq!(g.members[g.keeper].unit.primary, played);
        f.put("A", "GBA/Other.sav", &[8; 600]);
        let plan = f.plan_with(&["A", "B"], false);
        assert!(matches!(
            plan.groups[0].action,
            GroupAction::Conflict { .. }
        ));
    }
}

/// What was compared before a job stopped is compared again: the copy that
/// stays may have gone bad since, with its size and its time.
#[test]
fn a_resumed_disc_is_compared_again() {
    for trash in [true, false] {
        let f = fx_new();
        let good = disc("SCUS_945.70", 3);
        f.put("A", "PS1/C.cue", &cue("C.bin"));
        let kept = f.put("A", "PS1/C.bin", &good);
        f.put("B", "PS1/D.cue", &cue("D.bin"));
        let last = f.put("B", "PS1/D.bin", &good);
        fs::create_dir_all(f.base.join("data")).unwrap();
        let plan = f.plan_with(&["A", "B"], trash);
        let part = split_by_location(&plan).remove(0).1;
        let bin = FakeTrash::new(f.base.join("trash"));
        let report = f.env(&bin, |e| {
            apply_dedupe(&part, &DedupeDecisions::default(), e).unwrap()
        });
        // It stopped before the last file: as if it never left.
        let job = report.job.unwrap();
        let journal = f.base.join(format!("data/jobs/{job}.jsonl"));
        let text = fs::read_to_string(&journal).unwrap();
        let first = text.find("D.bin").unwrap();
        let line = text[..first].rfind('\n').unwrap() + 1;
        fs::write(&journal, &text[..line]).unwrap();
        let gone = &report.outcomes[0].files[1];
        fs::rename(gone, &last).unwrap();

        let time = fs::metadata(&kept).unwrap().modified().unwrap();
        let mut rotten = good.clone();
        rotten[70_000..70_016].fill(0xEE);
        fs::write(&kept, &rotten).unwrap();
        let file = fs::File::options().write(true).open(&kept).unwrap();
        file.set_modified(time).unwrap();

        let report = f.env(&bin, |e| resume_dedupe(&job, e)).unwrap();
        let status = &report.outcomes[0].status;
        assert!(
            matches!(status, DedupeItemStatus::Failed { .. }),
            "{status:?}"
        );
        assert!(last.is_file(), "trash {trash}");

        // Whole again, the rest goes too.
        fs::write(&kept, &good).unwrap();
        file.set_modified(time).unwrap();
        f.env(&bin, |e| resume_dedupe(&job, e)).unwrap();
        assert!(!last.exists(), "trash {trash}");
    }
}

#[test]
fn a_game_played_since_the_plan_stays() {
    let f = fx_new();
    f.put("A", "GBA/Aria (USA).gba", &sniff::gba_tagged(1));
    let played = f.put("B", "GBA/Aria.gba", &sniff::gba_tagged(1));
    let plan = f.plan_with(&["A", "B"], false);
    let save = f.put("B", "GBA/Aria.sav", &[7; 600]);
    let reports = f.apply_all(&plan);
    assert_eq!(
        reports[0].outcomes[0].status,
        DedupeItemStatus::Skipped {
            reason: DedupeSkip::ChangedSincePlan
        }
    );
    assert!(played.is_file() && save.is_file());
    // The next look keeps the one that was played.
    let plan = f.plan_with(&["A", "B"], false);
    let g = &plan.groups[0];
    assert_eq!(g.members[g.keeper].unit.primary, played);
}

/// A number is also of a sequel, or of a copy the system made: those are
/// set aside as ever, and only when all of them is in what stays.
#[test]
fn sequels_and_numbered_copies_are_no_discs() {
    // Two games, each with its copy elsewhere under another name.
    for (one, two) in [
        ("Crash 1", "Crash 2"),
        ("Crash Bandicoot", "Crash Bandicoot 2"),
        ("Crash II", "Crash III"),
        ("SCUS_941.63.Crash", "SCUS_941.64.Spyro"),
    ] {
        let f = fx_new();
        put_named(&f, "A", "First (USA)", 1);
        put_named(&f, "A", "Second (USA)", 2);
        put_named(&f, "B", one, 1);
        put_named(&f, "B", two, 2);
        let plan = f.plan_with(&["A", "B"], false);
        assert_eq!(whys(&plan), [&GroupAction::Act; 2], "{one}");
        let reports = f.apply_all(&plan);
        assert_eq!(reports[0].outcomes.len(), 2);
        assert!(f.at("A", "PS1/First (USA).cue").is_file(), "{one}");
        assert!(f.at("A", "PS1/Second (USA).cue").is_file(), "{one}");
    }
    // Copies of one game, in its folder and in another one.
    for dir in ["", "x/"] {
        let f = fx_new();
        put_named(&f, "A", "FF7", 1);
        fs::create_dir_all(f.base.join("B")).unwrap();
        put_named(&f, "A", &format!("{dir}FF7 (1)"), 1);
        put_named(&f, "A", &format!("{dir}FF7 (2)"), 1);
        assert_eq!(
            whys(&f.plan_with(&["A", "B"], false)),
            [&GroupAction::Act],
            "{dir}"
        );
    }
    // A cartridge has no discs.
    let f = fx_new();
    for (n, name) in [(1, "One"), (2, "Two")] {
        let rom = sniff::gba_tagged(n);
        f.put("A", &format!("GBA/{name}.gba"), &rom);
        f.put("B", &format!("GBA/Zelda ({n}).gba"), &rom);
    }
    assert_eq!(
        whys(&f.plan_with(&["A", "B"], false)),
        [&GroupAction::Act; 2]
    );
}
