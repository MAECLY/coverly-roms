//! A copy leaves only when the one that stays has every byte of it: cut
//! short, zeroed, rotten or missing keepers never cost the good copy.
#![cfg(unix)]

mod dedupe_fx;

use std::fs;
use std::path::{Path, PathBuf};

use coverly_core::consoles::testing as ct;
use coverly_core::dedupe::*;
use coverly_core::disc::testing as dt;
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::write::trash::{FakeTrash, TrashBackend};
use dedupe_fx::{fx_new, Fx};

/// Two whole copies: one still leaves.
#[test]
fn one_of_two_whole_copies_leaves() {
    let f = fx_new();
    let iso = big_iso(true);
    let kept = f.put("A", "PS1/Crash.bin", &iso);
    let extra = f.put("B", "PS1/Crash.bin", &iso);
    f.apply_all(&f.plan_with(&["A", "B"], false));
    assert!(kept.exists() != extra.exists());
}

/// Cleans every location; whether `whole`, the good copy, is still there.
fn check(name: &str, f: &Fx, disks: &[&str], whole: &Path) -> bool {
    let plan = f.plan_with(disks, false);
    let reports = f.apply_all(&plan);
    if !whole.exists() {
        println!("{name}: {reports:#?}");
    }
    whole.exists()
}

fn big_iso(raw: bool) -> Vec<u8> {
    let b = dt::IsoBuilder::new("PLAYSTATION").file(
        "SYSTEM.CNF;1",
        b"BOOT = cdrom:\\SCUS_945.70;1\r\nTCB = 4\r\nEVENT = 10\r\nSTACK = 801FFFF0\r\n",
    );
    let b = if raw {
        b.raw(true).licence(dt::PSX_LICENCE)
    } else {
        b
    };
    b.file("DATA.BIN;1", &vec![0x5A; 3_000_000]).build()
}

#[test]
fn whole_against_partial() {
    let mut bad = vec![];
    // a PS2/PSX iso cut in half in the main location
    for (sys, ext) in [("PS1", "iso"), ("PS1", "bin")] {
        let f = fx_new();
        let iso = big_iso(ext == "bin");
        f.put("A", &format!("{sys}/Crash.{ext}"), &iso[..iso.len() / 3]);
        let w = f.put("B", &format!("{sys}/Crash.{ext}"), &iso);
        if !check(&format!("cut {ext} {sys}"), &f, &["A", "B"], &w) {
            bad.push(format!("cut {ext}"));
        }
    }
    // cue whose bin is cut
    {
        let f = fx_new();
        let iso = big_iso(true);
        let cue = "FILE \"Crash.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
        f.put("A", "PS1/Crash.cue", cue.as_bytes());
        f.put("A", "PS1/Crash.bin", &iso[..iso.len() / 3]);
        f.put("B", "PS1/Crash.cue", cue.as_bytes());
        let w = f.put("B", "PS1/Crash.bin", &iso);
        if !check("cue, bin cut", &f, &["A", "B"], &w) {
            bad.push("cue cut".into());
        }
    }
    // cue with track 2 missing
    {
        let f = fx_new();
        let iso = big_iso(true);
        let cue = "FILE \"Crash (Track 1).bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\nFILE \"Crash (Track 2).bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n";
        f.put("A", "PS1/Crash.cue", cue.as_bytes());
        f.put("A", "PS1/Crash (Track 1).bin", &iso);
        f.put("B", "PS1/Crash.cue", cue.as_bytes());
        f.put("B", "PS1/Crash (Track 1).bin", &iso);
        let w = f.put("B", "PS1/Crash (Track 2).bin", &vec![3u8; 2352 * 100]);
        if !check("cue, track 2 missing", &f, &["A", "B"], &w) {
            bad.push("cue missing track".into());
        }
    }
    // the same in one folder
    {
        let f = fx_new();
        let iso = big_iso(false);
        f.put("A", "PS1/Crash.iso", &iso[..iso.len() / 3]);
        let w = f.put("A", "PS1/Crash copy.iso", &iso);
        if !check("one location, cut iso older", &f, &["A"], &w) {
            bad.push("one loc".into());
        }
    }
    // cut iso against a whole cso / pbp: another format
    {
        let f = fx_new();
        let raw = big_iso(true);
        let pbp = dt::pbp_of(&raw);
        f.put("A", "PS1/Crash.pbp", &pbp[..pbp.len() / 2]);
        let w = f.put("B", "PS1/Crash.pbp", &pbp);
        if !check("pbp cut", &f, &["A", "B"], &w) {
            bad.push("pbp".into());
        }
    }
    // Title ids
    let tid = 0x0004_0000_0012_3400u64;
    let mut cia = ct::cia(tid, false, true).bytes();
    cia.extend(vec![7u8; 2_000_000]);
    let mut ncsd = ct::ncsd("CTR-P-ABCE", tid, true).head_bytes();
    ncsd.extend(vec![7u8; 2_000_000]);
    let nsp = ct::nsp(&[
        ("0100000000010000000000000000000a.tik", &[1u8; 704]),
        ("a.nca", &[5u8; 900_000]),
    ])
    .bytes();
    for (sys, ext, b, cut) in [
        ("3DS", "cia", &cia, 1_000_000),
        ("3DS", "3ds", &ncsd, 1_000_000),
        ("Switch", "nsp", &nsp, 500_000),
    ] {
        let f = fx_new();
        f.put("A", &format!("{sys}/Game.{ext}"), &b[..b.len() - cut]);
        let w = f.put("B", &format!("{sys}/Game.{ext}"), b);
        if !check(&format!("{ext} cut"), &f, &["A", "B"], &w) {
            bad.push(ext.into());
        }
    }
    // PS3 folder with half its files
    {
        let f = fx_new();
        ct::ps3_jb(&f.at("A", "PS3/Game"), "BLUS30001", "DG");
        ct::ps3_jb(&f.at("B", "PS3/Game"), "BLUS30001", "DG");
        let w = f.put("B", "PS3/Game/PS3_GAME/USRDIR/data.psarc", &[1u8; 500_000]);
        if !check("ps3 folder half copied", &f, &["A", "B"], &w) {
            bad.push("ps3 folder".into());
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn zip_with_damaged_data_against_loose() {
    use std::io::Write;
    let f = fx_new();
    let rom = fx::gba_tagged(5);
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("Game.gba", o).unwrap();
    z.write_all(&rom).unwrap();
    let mut b = z.finish().unwrap().into_inner();
    let at = b.len() / 2;
    b[at] ^= 0xff;
    f.put("A", "GBA/Game.zip", &b);
    let w = f.put("B", "GBA/Game.gba", &rom);
    assert!(check("zip damaged", &f, &["A", "B"], &w));
}

fn disc(serial: &str, fill: u8) -> Vec<u8> {
    dt::IsoBuilder::new("PLAYSTATION")
        .file(
            "SYSTEM.CNF;1",
            format!("BOOT = cdrom:\\{serial};1\r\nTCB = 4\r\nEVENT = 10\r\nSTACK = 801FFFF0\r\n")
                .as_bytes(),
        )
        .raw(true)
        .licence(dt::PSX_LICENCE)
        .file("DATA.BIN;1", &vec![fill; 300_000])
        .build()
}
fn cue2(a: &str, b: &str) -> String {
    format!("FILE \"{a}\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\nFILE \"{b}\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n")
}
fn cue1(a: &str) -> String {
    format!("FILE \"{a}\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n")
}

/// Two discs that share an audio track are one unit; the other location has one of them.
#[test]
fn shared_track_unit_against_one_of_its_discs() {
    let f = fx_new();
    let audio = vec![9u8; 2352 * 50];
    f.put(
        "A",
        "PS1/Alpha.cue",
        cue2("Alpha.bin", "audio.bin").as_bytes(),
    );
    f.put("A", "PS1/Alpha.bin", &disc("SCUS_945.70", 1));
    f.put("A", "PS1/audio.bin", &audio);
    f.put(
        "B",
        "PS1/Alpha.cue",
        cue2("Alpha.bin", "audio.bin").as_bytes(),
    );
    f.put("B", "PS1/Alpha.bin", &disc("SCUS_945.70", 1));
    f.put(
        "B",
        "PS1/Beta.cue",
        cue2("Beta.bin", "audio.bin").as_bytes(),
    );
    let only = f.put("B", "PS1/Beta.bin", &disc("SCUS_111.11", 2));
    f.put("B", "PS1/audio.bin", &audio);
    assert!(
        check("shared track", &f, &["A", "B"], &only),
        "Beta is only in the quarantine"
    );
}

#[test]
fn two_playlists_sharing_discs() {
    let f = fx_new();
    for (d, extra) in [("A", false), ("B", true)] {
        for (n, s) in [(1, "SCUS_100.01"), (2, "SCUS_100.02")] {
            f.put(
                d,
                &format!("PS1/G (Disc {n}).cue"),
                cue1(&format!("G (Disc {n}).bin")).as_bytes(),
            );
            f.put(d, &format!("PS1/G (Disc {n}).bin"), &disc(s, n));
        }
        f.put(d, "PS1/G.m3u", b"G (Disc 1).cue\nG (Disc 2).cue\n");
        if extra {
            f.put(d, "PS1/G (Disc 3).cue", cue1("G (Disc 3).bin").as_bytes());
            f.put(d, "PS1/G (Disc 3).bin", &disc("SCUS_100.03", 3));
            f.put(
                d,
                "PS1/Z full.m3u",
                b"G (Disc 1).cue\nG (Disc 2).cue\nG (Disc 3).cue\n",
            );
        }
    }
    assert!(
        check(
            "two playlists",
            &f,
            &["A", "B"],
            &f.at("B", "PS1/G (Disc 3).bin")
        ),
        "disc 3 only in the quarantine"
    );
}

/// Same size, all zeros after the head: what a tool that sets the size first leaves.
#[test]
fn preallocated_copy() {
    let mut bad = vec![];
    let iso = big_iso(true);
    let mut z = iso.clone();
    let half = z.len() / 3;
    z[half..].fill(0);
    let f = fx_new();
    f.put("A", "PS1/Crash.bin", &z);
    let w = f.put("B", "PS1/Crash.bin", &iso);
    if !check("zeros psx", &f, &["A", "B"], &w) {
        bad.push("psx");
    }
    let f = fx_new();
    ct::ps3_jb(&f.at("A", "PS3/Game"), "BLUS30001", "DG");
    ct::ps3_jb(&f.at("B", "PS3/Game"), "BLUS30001", "DG");
    f.put("A", "PS3/Game/PS3_GAME/USRDIR/data.psarc", &[0u8; 500_000]);
    let w = f.put("B", "PS3/Game/PS3_GAME/USRDIR/data.psarc", &[1u8; 500_000]);
    if !check("zeros ps3", &f, &["A", "B"], &w) {
        bad.push("ps3");
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// The Trash call during which the disk of the extra leaves.
struct Unplug {
    root: PathBuf,
    away: PathBuf,
    ok: FakeTrash,
    after: usize,
}
impl std::fmt::Debug for Unplug {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Unplug")
    }
}
impl TrashBackend for Unplug {
    fn trash(&self, p: &Path) -> Result<Option<PathBuf>, coverly_core::write::trash::TrashError> {
        if self.ok.trashed() < self.after {
            return self.ok.trash(p);
        }
        fs::rename(&self.root, &self.away).unwrap();
        Err(coverly_core::write::trash::TrashError::Io(
            std::io::Error::other("gone"),
        ))
    }
    fn find(&self, _: &Path, _: &str, _: &coverly_core::write::Fingerprint) -> Option<PathBuf> {
        None
    }
    fn available(&self, _: &Path) -> bool {
        true
    }
    fn holds(&self, _: &Path, _: &Path) -> bool {
        false
    }
}

#[test]
fn resume_after_unplug_with_the_keeper_gone() {
    let f = fx_new();
    f.put("A", "GBA/Aaa.gba", &fx::gba_tagged(3));
    f.put("B", "GBA/Aaa.gba", &fx::gba_tagged(3));
    let keep = f.put("A", "GBA/Game.gba", &fx::gba_tagged(1));
    let extra = f.put("B", "GBA/Game.gba", &fx::gba_tagged(1));
    let p = f.plan_with(&["A", "B"], true);
    let part = &split_by_location(&p)[0].1;
    let un = Unplug {
        root: f.base.join("B"),
        away: f.base.join("away"),
        ok: FakeTrash::new(f.base.join("trash")),
        after: 1,
    };
    let r = f.env(&un, |e| {
        apply_dedupe(part, &DedupeDecisions::default(), e).unwrap()
    });
    assert!(r.paused.is_some());
    fs::rename(f.base.join("away"), f.base.join("B")).unwrap();
    assert!(extra.exists());
    fs::remove_file(&keep).unwrap(); // or changed: the user tidied up meanwhile
    let t = FakeTrash::new(f.base.join("trash"));
    f.env(&t, |e| resume_dedupe(r.job.as_ref().unwrap(), e).unwrap());
    assert!(extra.exists(), "the only copy went to the Trash");
}

/// The data track alone, as an ISO, against the whole disc with its music.
#[test]
fn iso_without_the_audio_tracks() {
    let f = fx_new();
    f.put("A", "PS1/Crash.iso", &big_iso(false));
    f.put(
        "B",
        "PS1/Crash.cue",
        cue2("Crash (Track 1).bin", "Crash (Track 2).bin").as_bytes(),
    );
    f.put("B", "PS1/Crash (Track 1).bin", &big_iso(true));
    let w = f.put("B", "PS1/Crash (Track 2).bin", &vec![3u8; 2352 * 100]);
    assert!(
        check("iso without audio", &f, &["A", "B"], &w),
        "the music is only in the quarantine"
    );
}

/// The kept copy rots after it was hashed: same size and time.
#[test]
fn keeper_rotten_since_it_was_read() {
    let f = fx_new();
    let k = f.put("A", "GBA/Game.gba", &fx::gba_tagged(1));
    let w = f.put("B", "GBA/Game.gba", &fx::gba_tagged(1));
    f.plan_with(&["A", "B"], false); // an earlier look fills the cache
    let m = fs::metadata(&k).unwrap().modified().unwrap();
    let mut b = fs::read(&k).unwrap();
    b[40_000..].fill(0xEE);
    fs::write(&k, b).unwrap();
    fs::File::options()
        .write(true)
        .open(&k)
        .unwrap()
        .set_modified(m)
        .unwrap();
    assert!(
        check("rot", &f, &["A", "B"], &w),
        "only a rotten copy stays"
    );
}

/// Cleans `A` and undoes it: what was there is there again, whatever the
/// names look like. Run with `TMPDIR` on a FAT32 or a case-sensitive disk
/// to try those too.
fn there_and_back(files: &[(&str, u8)]) {
    use coverly_core::write::undo_job_with;
    let f = fx_new();
    for (rel, tag) in files {
        f.put("A", rel, &fx::gba_tagged(*tag));
    }
    let read = || -> Vec<_> {
        files
            .iter()
            .map(|(rel, _)| fs::read(f.at("A", rel)).ok())
            .collect()
    };
    let before = read();
    let reports = f.apply_all(&f.plan_with(&["A"], false));
    let done = |r: &DedupeReport| {
        r.outcomes
            .iter()
            .all(|o| matches!(o.status, DedupeItemStatus::Quarantined { .. }))
    };
    assert!(reports.iter().all(done), "{reports:#?}");
    let job = reports[0].job.as_ref().expect("a copy leaves");
    assert_ne!(read(), before);
    let trash = FakeTrash::new(f.base.join("trash"));
    let undo = undo_job_with(&f.base.join("data"), job, &trash).unwrap();
    assert_eq!(read(), before, "{undo:#?}");
}

#[test]
fn a_name_with_an_accent_leaves_and_comes_back() {
    there_and_back(&[("GBA/Azul.gba", 1), ("GBA/Pokémon Azul.gba", 1)]);
    there_and_back(&[("GBA/Azul.gba", 1), ("GBA/Poke\u{301}mon Azul.gba", 1)]);
}

/// On a disk that tells upper from lower case, another game may have the
/// name of the copy but for that.
#[test]
fn a_name_that_differs_in_case_does_not_keep_the_copy_away() {
    let f = fx_new();
    f.put("A", "x", b"");
    if f.at("A", "X").exists() {
        return;
    }
    there_and_back(&[
        ("GBA/Best.gba", 1),
        ("GBA/Game.gba", 1),
        ("GBA/GAME.gba", 2),
    ]);
}

/// Sound and video have no error correction, and a PBP is played by its
/// table of contents: what is wrong there does not show in the data.
#[test]
fn a_disc_hurt_outside_its_data_does_not_stay_alone() {
    let data = big_iso(true);
    let mut music = data.clone();
    music.extend((0..2352 * 30u32).map(|n| (n * 7 % 251) as u8));
    let hurt = {
        let mut m = music.clone();
        let at = data.len() + 2352 * 9 + 2100;
        m[at..at + 64].iter_mut().for_each(|b| *b ^= 0x5A);
        m
    };
    let contents = {
        let mut p = dt::pbp_of(&music);
        let at = p.windows(8).position(|w| w == b"PSISOIMG").unwrap() + 0x800;
        p[at..at + 40].fill(0);
        p
    };
    let pbp = dt::pbp_of;
    for (name, a, bad, b, good) in [
        ("bin", "C.bin", hurt.clone(), "C.bin", music.clone()),
        ("pbp", "C.pbp", pbp(&hurt), "C.pbp", pbp(&music)),
        ("bin, pbp", "C.bin", hurt.clone(), "C.pbp", pbp(&music)),
        ("pbp, bin", "C.pbp", pbp(&hurt), "C.bin", music.clone()),
        ("contents", "C.pbp", contents.clone(), "C.pbp", pbp(&music)),
        ("contents, bin", "C.pbp", contents, "C.bin", music.clone()),
    ] {
        let f = fx_new();
        f.put("A", &format!("PS1/{a}"), &bad);
        let w = f.put("B", &format!("PS1/{b}"), &good);
        assert!(check(name, &f, &["A", "B"], &w), "{name}");
    }
    // Whole ones are still told to be one disc.
    for (a, b) in [("C.bin", "C.pbp"), ("C.pbp", "C.bin")] {
        let f = fx_new();
        let of = |name: &str| {
            if name.ends_with("pbp") {
                pbp(&music)
            } else {
                music.clone()
            }
        };
        let one = f.put("A", &format!("PS1/{a}"), &of(a));
        let two = f.put("B", &format!("PS1/{b}"), &of(b));
        f.apply_all(&f.plan_with(&["A", "B"], false));
        assert!(one.exists() != two.exists(), "{a} {b}");
    }
}

/// The comparison runs no program the user turned off, nor one that is in
/// the library.
#[test]
fn the_plan_says_which_programs_may_read_the_copies() {
    use coverly_core::settings::ExternalTools;
    let mut f = fx_new();
    f.put("A", "GBA/X.gba", &fx::gba_tagged(1));
    f.put("B", "GBA/X.gba", &fx::gba_tagged(1));
    let plan = f.plan_with(&["A", "B"], false);
    let outside = plan.tools_outside.unwrap();
    assert!(outside.contains(&f.base.join("A")) && outside.contains(&f.base.join("B")));
    f.settings.organize.external_tools = ExternalTools::Off;
    let plan = f.plan_with(&["A", "B"], false);
    assert_eq!(plan.tools_outside, None);
    // A plan saved before does not say: none runs.
    let old: DedupePlan = serde_json::from_value(serde_json::to_value(&plan).unwrap()).unwrap();
    assert_eq!(old.tools_outside, None);
}
