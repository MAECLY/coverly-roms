//! Dump status against the DAT (tanda D spec T14–T17).

use coverly_core::cache::{Cache, DatRow};
use coverly_core::identify::dat::dat_sources;
use coverly_core::identify::hash::Digests;
use coverly_core::library::integrity::{
    is_stale, judge, DetailState, FileCheck, FileState, IntegrityReason as R, IntegrityRow,
    IntegrityStatus as S, Verdict, MAX_DETAIL,
};
use coverly_core::library::snapshot::FileRole;
use coverly_core::library::LibraryDb;
use coverly_core::systems::{System, SystemDb};

fn sys(id: &str) -> System {
    SystemDb::builtin().get(id).unwrap().clone()
}

fn dat_of(id: &str) -> String {
    dat_sources(&sys(id))[0].clone()
}

fn d(crc: &str, size: u64) -> Digests {
    Digests {
        crc32: crc.to_string(),
        md5: "00".repeat(16),
        sha1: "00".repeat(20),
        size,
    }
}

fn read(rel: &str, crc: &str, size: u64) -> FileCheck {
    FileCheck {
        rel_path: rel.to_string(),
        role: FileRole::Rom,
        size,
        mtime_ns: 1,
        full: Some(d(crc, size)),
        headerless: None,
        payload_sha1: None,
        state: FileState::Read,
    }
}

fn with_state(rel: &str, state: FileState) -> FileCheck {
    FileCheck {
        rel_path: rel.to_string(),
        role: FileRole::Rom,
        size: 10,
        mtime_ns: 1,
        full: None,
        headerless: None,
        payload_sha1: None,
        state,
    }
}

fn row(game: &str, rom: &str, crc: &str, size: u64) -> DatRow {
    DatRow {
        game: game.into(),
        rom_name: rom.into(),
        size: Some(size),
        crc32: Some(crc.into()),
        md5: None,
        sha1: None,
        serial: None,
    }
}

fn cache_with(system: &str, rows: &[DatRow]) -> Cache {
    let c = Cache::in_memory().unwrap();
    c.replace_dat(&dat_of(system), rows).unwrap();
    c
}

fn snes_cache() -> Cache {
    cache_with(
        "snes",
        &[
            row(
                "Super Mario World (USA)",
                "Super Mario World (USA).sfc",
                "B19ED489",
                524_288,
            ),
            row("F-Zero (USA)", "F-Zero (USA).sfc", "AA0E31DE", 524_288),
        ],
    )
}

#[test]
fn single_rom_matches() {
    let c = snes_cache();
    let v = judge(
        &sys("snes"),
        "Super Mario World (USA)",
        false,
        &[read("SFC/Super Mario World (USA).sfc", "B19ED489", 524_288)],
        &c,
    );
    assert_eq!((v.status, v.reason), (S::Good, R::DatMatch));
    assert_eq!(v.dat.as_deref(), Some(dat_of("snes").as_str()));
    assert_eq!(v.dat_game.as_deref(), Some("Super Mario World (USA)"));
    // Any name: the content decides.
    let v = judge(
        &sys("snes"),
        "mario",
        false,
        &[read("SFC/mario.sfc", "b19ed489", 524_288)],
        &c,
    );
    assert_eq!(v.status, S::Good);
}

#[test]
fn headered_snes_matches_headerless_dat() {
    let c = snes_cache();
    let mut f = read("SFC/Super Mario World (USA).smc", "DEADBEEF", 524_800);
    f.headerless = Some(d("B19ED489", 524_288));
    let v = judge(&sys("snes"), "Super Mario World (USA)", false, &[f], &c);
    assert_eq!((v.status, v.reason), (S::Good, R::DatMatch));
}

#[test]
fn same_name_wrong_hash_is_bad() {
    let c = snes_cache();
    let v = judge(
        &sys("snes"),
        "Super Mario World (USA)",
        false,
        &[read("SFC/Super Mario World (USA).sfc", "12345678", 524_288)],
        &c,
    );
    assert_eq!((v.status, v.reason), (S::Bad, R::DatMismatch));
    assert_eq!(v.dat_game.as_deref(), Some("Super Mario World (USA)"));
    assert_eq!(v.detail.len(), 1);
    assert_eq!(v.detail[0].state, DetailState::Mismatch);
    assert_eq!(v.detail[0].crc32.as_deref(), Some("12345678"));
    assert_eq!(v.detail[0].expected_crc32.as_deref(), Some("B19ED489"));
    // A file whose name is only its own (game title elsewhere) still names
    // the DAT game through the ROM name.
    let v = judge(
        &sys("snes"),
        "Whatever",
        false,
        &[read("SFC/F-Zero (USA).sfc", "12345678", 524_288)],
        &c,
    );
    assert_eq!((v.status, v.reason), (S::Bad, R::DatMismatch));
    assert_eq!(v.dat_game.as_deref(), Some("F-Zero (USA)"));
}

#[test]
fn hacks_and_translations_are_never_bad() {
    let c = snes_cache();
    for stem in [
        "Super Mario World (USA) [T-Spa]",
        "Super Mario World (USA) (Hack)",
        "Super Mario World (USA) [h1]",
    ] {
        let v = judge(
            &sys("snes"),
            stem,
            false,
            &[read(&format!("SFC/{stem}.sfc"), "12345678", 524_288)],
            &c,
        );
        assert_eq!((v.status, v.reason), (S::Unknown, R::NotInDat), "{stem}");
    }
    // Homebrew: neither the hash nor the name is in the DAT.
    let v = judge(
        &sys("snes"),
        "My Homebrew",
        false,
        &[read("SFC/My Homebrew.sfc", "12345678", 1000)],
        &c,
    );
    assert_eq!((v.status, v.reason), (S::Unknown, R::NotInDat));
}

#[test]
fn name_flag_b_is_bad() {
    let c = snes_cache();
    for stem in ["Super Mario World (USA) [b]", "F-Zero (USA) [o1]"] {
        let v = judge(
            &sys("snes"),
            stem,
            false,
            &[read(&format!("SFC/{stem}.sfc"), "12345678", 524_288)],
            &c,
        );
        assert_eq!((v.status, v.reason), (S::Bad, R::NameFlag), "{stem}");
    }
    // A [b] file whose content is in the DAT is good: the content decides.
    let v = judge(
        &sys("snes"),
        "Super Mario World (USA) [b]",
        false,
        &[read("SFC/x [b].sfc", "B19ED489", 524_288)],
        &c,
    );
    assert_eq!(v.status, S::Good);
}

fn psx_cache() -> Cache {
    cache_with(
        "psx",
        &[
            row("Game (USA)", "Game (USA).cue", "0000C0E0", 300),
            row("Game (USA)", "Game (USA) (Track 1).bin", "11111111", 1000),
            row("Game (USA)", "Game (USA) (Track 2).bin", "22222222", 2000),
            row("Other (USA)", "Other (USA).bin", "33333333", 3000),
        ],
    )
}

fn disc_files(track2: &str) -> Vec<FileCheck> {
    let mut cue = with_state("PS/Game (USA)/Game (USA).cue", FileState::NameOnly);
    cue.role = FileRole::Rom;
    let mut t1 = read("PS/Game (USA)/Game (USA) (Track 1).bin", "11111111", 1000);
    t1.role = FileRole::DiscMember;
    let mut t2 = read("PS/Game (USA)/Game (USA) (Track 2).bin", track2, 2000);
    t2.role = FileRole::DiscMember;
    vec![cue, t1, t2]
}

#[test]
fn cue_all_tracks_match() {
    let c = psx_cache();
    let v = judge(
        &sys("psx"),
        "Game (USA)",
        false,
        &disc_files("22222222"),
        &c,
    );
    assert_eq!((v.status, v.reason), (S::Good, R::DatMatch));
    assert_eq!(v.dat_game.as_deref(), Some("Game (USA)"));
}

#[test]
fn cue_one_track_differs_is_bad_with_detail() {
    let c = psx_cache();
    let v = judge(
        &sys("psx"),
        "Game (USA)",
        false,
        &disc_files("99999999"),
        &c,
    );
    assert_eq!((v.status, v.reason), (S::Bad, R::DatMismatch));
    assert_eq!(v.detail.len(), 1);
    assert!(v.detail[0].rel_path.ends_with("(Track 2).bin"));
    assert_eq!(v.detail[0].expected_crc32.as_deref(), Some("22222222"));
}

#[test]
fn cue_track_missing_is_missing_file() {
    let c = psx_cache();
    let mut files = disc_files("22222222");
    files[2].state = FileState::Missing;
    files[2].full = None;
    let v = judge(&sys("psx"), "Game (USA)", false, &files, &c);
    assert_eq!((v.status, v.reason), (S::Bad, R::MissingFile));
    assert_eq!(v.detail.len(), 1);
    assert_eq!(v.detail[0].state, DetailState::Missing);
}

#[test]
fn no_dat_is_unknown() {
    let c = Cache::in_memory().unwrap();
    let v = judge(
        &sys("snes"),
        "Super Mario World (USA)",
        false,
        &[read("SFC/Super Mario World (USA).sfc", "B19ED489", 524_288)],
        &c,
    );
    assert_eq!((v.status, v.reason), (S::Unknown, R::NoDat));
}

#[test]
fn name_only_and_too_large() {
    let c = psx_cache();
    let v = judge(
        &sys("psx"),
        "Game (USA)",
        false,
        &[with_state("PS/Game (USA).chd", FileState::NameOnly)],
        &c,
    );
    assert_eq!((v.status, v.reason), (S::Unknown, R::NameOnly));
    let v = judge(
        &sys("psx"),
        "Game (USA)",
        false,
        &[with_state("PS/Game (USA).bin", FileState::TooLarge)],
        &c,
    );
    assert_eq!((v.status, v.reason), (S::Unknown, R::TooLarge));
    let v = judge(
        &sys("psx"),
        "Game (USA)",
        false,
        &[with_state("PS/Game (USA).bin", FileState::Unreadable)],
        &c,
    );
    assert_eq!((v.status, v.reason), (S::Unknown, R::Unreadable));
}

#[test]
fn arcade_and_folder_unknown() {
    let c = Cache::in_memory().unwrap();
    let v = judge(
        &sys("mame"),
        "pacman",
        false,
        &[read("MAME/pacman.zip", "1", 1)],
        &c,
    );
    assert_eq!((v.status, v.reason), (S::Unknown, R::Arcade));
    let v = judge(&sys("snes"), "x", true, &[], &c);
    assert_eq!((v.status, v.reason), (S::Unknown, R::Folder));
}

#[test]
fn key_files_skipped() {
    let c = snes_cache();
    let mut keys = with_state("SFC/Game/prod.keys", FileState::Missing);
    keys.role = FileRole::Rom;
    let lic = with_state("SFC/Game/title.keys", FileState::Missing);
    let v = judge(
        &sys("snes"),
        "Super Mario World (USA)",
        false,
        &[
            read("SFC/Game/Super Mario World (USA).sfc", "B19ED489", 524_288),
            keys,
            lic,
        ],
        &c,
    );
    assert_eq!(v.status, S::Good);
    let text = serde_json::to_string(&v).unwrap();
    assert!(!text.contains("keys"), "{text}");
}

fn stamp() -> Vec<(String, u64, i64)> {
    vec![("a.sfc".into(), 10, 5), ("b.sfc".into(), 20, 6)]
}

#[test]
fn stale_stamp_reads_unchecked() {
    let row = IntegrityRow {
        verdict: Verdict {
            status: S::Good,
            reason: R::DatMatch,
            dat: None,
            dat_game: None,
            detail: Vec::new(),
        },
        stamp: stamp(),
        checked_at: 100,
    };
    let same = vec![
        ("a.sfc".to_string(), 10, 5, None),
        ("b.sfc".to_string(), 20, 6, Some(50)),
    ];
    assert!(!is_stale(&row, &same));
    let mut finder = same.clone();
    finder.push(("PS3/Game/.DS_Store".into(), 6148, 9, Some(i64::MAX)));
    assert!(!is_stale(&row, &finder), "Finder's file is not the game's");
    let mut resized = same.clone();
    resized[0].1 = 11;
    assert!(is_stale(&row, &resized));
    let mut touched = same.clone();
    touched[1].2 = 7;
    assert!(is_stale(&row, &touched));
    let mut marked = same.clone();
    marked[0].3 = Some(150);
    assert!(is_stale(&row, &marked));
    let mut added = same.clone();
    added.push(("c.sfc".into(), 1, 1, None));
    assert!(is_stale(&row, &added));
    assert!(is_stale(&row, &same[..1]));
}

fn db_with_files() -> (tempfile::TempDir, LibraryDb) {
    let dir = tempfile::tempdir().unwrap();
    let db = LibraryDb::open(dir.path()).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO libraries VALUES ('lib', 'B', 'coverly-library', 1, 1);
             INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
               VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/x', 1);
             INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at, missing_since)
               VALUES ('g1', 'r1', 'psx', 'Game', 'PS/Game.cue', 'base', 1, 1, NULL),
                      ('g2', 'r1', 'snes', 'Fine', 'SFC/Fine.sfc', 'base', 1, 1, NULL);
             INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, last_seen_at, missing_since, changed_at)
               VALUES ('g1', 'r1', 'PS/Game.cue', 'rom', 1, 1, 1, NULL, NULL),
                      ('g1', 'r1', 'PS/Game (Track 1).bin', 'disc-member', 1, 1, 1, 9, NULL),
                      ('g1', 'r1', 'PS/Game (Track 2).bin', 'disc-member', 1, 1, 1, NULL, 8),
                      ('g1', 'r1', 'PS/Game (Track 3).bin', 'disc-member', 1, 1, 1, NULL, 8),
                      ('g2', 'r1', 'SFC/Fine.sfc', 'rom', 1, 1, 1, NULL, NULL);",
        )
        .unwrap();
    (dir, db)
}

#[test]
fn file_marks_count_missing_and_changed() {
    let (_d, db) = db_with_files();
    let marks = db.file_marks().unwrap();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks["g1"], (1, 2));
}

#[test]
fn put_and_read_integrity() {
    let (_d, mut db) = db_with_files();
    let v = Verdict {
        status: S::Bad,
        reason: R::DatMismatch,
        dat: Some("d.dat".into()),
        dat_game: Some("Game".into()),
        detail: Vec::new(),
    };
    db.put_integrity("g1", &v, &stamp(), 77).unwrap();
    let row = db.integrity("g1").unwrap().unwrap();
    assert_eq!(row.verdict, v);
    assert_eq!(row.stamp, stamp());
    assert_eq!(row.checked_at, 77);
    assert_eq!(db.all_integrity().unwrap().len(), 1);
    assert!(db.integrity("g2").unwrap().is_none());
}

#[test]
fn detail_capped_at_64() {
    let rows: Vec<DatRow> = (0..100)
        .map(|i| {
            row(
                "Big (USA)",
                &format!("Big (USA) (Track {i}).bin"),
                "AAAAAAAA",
                10,
            )
        })
        .collect();
    let c = cache_with("psx", &rows);
    let files: Vec<FileCheck> = (0..100)
        .map(|i| read(&format!("PS/Big (USA) (Track {i}).bin"), "BBBBBBBB", 10))
        .collect();
    let v = judge(&sys("psx"), "Big (USA)", false, &files, &c);
    assert_eq!(v.status, S::Bad);
    assert_eq!(v.detail.len(), MAX_DETAIL);
    let missing: Vec<FileCheck> = (0..100)
        .map(|i| with_state(&format!("PS/m{i}.bin"), FileState::Missing))
        .collect();
    let v = judge(&sys("psx"), "Big (USA)", false, &missing, &c);
    assert_eq!(v.detail.len(), MAX_DETAIL);
}

/// Found with real data: libretro's PlayStation DAT lists only the first
/// track of a disc. The tracks it does not list are neither good nor bad.
#[test]
fn a_dat_that_lists_only_the_first_track_proves_only_that_one() {
    let first_only = cache_with(
        "psx",
        &[row(
            "Game (USA)",
            "Game (USA) (Track 1).bin",
            "11111111",
            1000,
        )],
    );
    let v = judge(
        &sys("psx"),
        "Game (USA)",
        false,
        &disc_files("99999999"),
        &first_only,
    );
    assert_eq!((v.status, v.reason), (S::Unknown, R::DatPartial));
    assert_eq!(v.dat_game.as_deref(), Some("Game (USA)"));
    assert!(v.detail.is_empty());
    // The listed track differs: bad, and only that track is named.
    let other = cache_with(
        "psx",
        &[row(
            "Game (USA)",
            "Game (USA) (Track 1).bin",
            "77777777",
            1000,
        )],
    );
    let v = judge(
        &sys("psx"),
        "Game (USA)",
        false,
        &disc_files("22222222"),
        &other,
    );
    assert_eq!((v.status, v.reason), (S::Bad, R::DatMismatch));
    assert_eq!(v.detail.len(), 1);
    assert!(v.detail[0].rel_path.ends_with("(Track 1).bin"));
    assert_eq!(v.detail[0].expected_crc32.as_deref(), Some("77777777"));
}

// ---- multi-disc games (.m3u) ----

fn two_disc_cache() -> Cache {
    cache_with(
        "psx",
        &[
            row("G (Disc 1)", "G (Disc 1) (Track 1).bin", "11111111", 1000),
            row("G (Disc 1)", "G (Disc 1) (Track 2).bin", "12121212", 100),
            row("G (Disc 2)", "G (Disc 2).bin", "22222222", 2000),
        ],
    )
}

/// The playlist, both sheets and every track; `disc2` is the CRC of the
/// second disc.
fn playlist(disc2: &str) -> Vec<FileCheck> {
    let mut m3u = with_state("PS/G.m3u", FileState::NameOnly);
    m3u.role = FileRole::Rom;
    let mut files = vec![m3u];
    for cue in ["PS/G (Disc 1).cue", "PS/G (Disc 2).cue"] {
        files.push(with_state(cue, FileState::NameOnly));
    }
    files.push(read("PS/G (Disc 1) (Track 1).bin", "11111111", 1000));
    files.push(read("PS/G (Disc 1) (Track 2).bin", "12121212", 100));
    files.push(read("PS/G (Disc 2).bin", disc2, 2000));
    for f in &mut files[1..] {
        f.role = FileRole::DiscMember;
    }
    files
}

#[test]
fn playlist_is_judged_disc_by_disc() {
    let c = two_disc_cache();
    let good = judge(&sys("psx"), "G", false, &playlist("22222222"), &c);
    assert_eq!((good.status, good.reason), (S::Good, R::DatMatch));
    assert_eq!(good.dat_game.as_deref(), Some("G (Disc 1) + G (Disc 2)"));

    let bad = judge(&sys("psx"), "G", false, &playlist("99999999"), &c);
    assert_eq!((bad.status, bad.reason), (S::Bad, R::DatMismatch));
    assert_eq!(bad.dat_game.as_deref(), Some("G (Disc 2)"));
    assert_eq!(bad.detail.len(), 1);
    assert_eq!(bad.detail[0].rel_path, "PS/G (Disc 2).bin");
    assert_eq!(bad.detail[0].expected_crc32.as_deref(), Some("22222222"));

    // Disc 1 again under the name of disc 2.
    let mut twice = playlist("22222222");
    twice.truncate(5);
    twice.push(read("PS/G (Disc 2) (Track 1).bin", "11111111", 1000));
    twice.push(read("PS/G (Disc 2).bin", "12121212", 100));
    let v = judge(&sys("psx"), "G", false, &twice, &c);
    assert_eq!((v.status, v.reason), (S::Bad, R::DatMismatch));

    // A hack of a two-disc game is never bad by its name.
    let hack = judge(&sys("psx"), "G (Hack)", false, &playlist("99999999"), &c);
    assert_eq!(hack.status, S::Unknown);
}

#[test]
fn playlist_with_an_unlisted_or_unseen_disc_is_unknown() {
    let only_first = cache_with(
        "psx",
        &[
            row("G (Disc 1)", "G (Disc 1) (Track 1).bin", "11111111", 1000),
            row("G (Disc 1)", "G (Disc 1) (Track 2).bin", "12121212", 100),
        ],
    );
    let v = judge(&sys("psx"), "G", false, &playlist("22222222"), &only_first);
    assert_eq!((v.status, v.reason), (S::Unknown, R::NotInDat));
    // The second sheet names no file the library knows.
    let mut unseen = playlist("22222222");
    unseen.truncate(5);
    let v = judge(&sys("psx"), "G", false, &unseen, &two_disc_cache());
    assert_eq!((v.status, v.reason), (S::Unknown, R::NameOnly));
}

/// Without a playlist too: a file named like a ROM of another DAT game is
/// not «one the DAT does not list».
#[test]
fn a_file_the_dat_lists_elsewhere_is_not_partial() {
    let files = vec![
        read("PS/G (Disc 1) (Track 1).bin", "11111111", 1000),
        read("PS/G (Disc 1) (Track 2).bin", "12121212", 100),
        read("PS/G (Disc 2).bin", "99999999", 2000),
    ];
    let v = judge(&sys("psx"), "G", false, &files, &two_disc_cache());
    assert_ne!(v.reason, R::DatPartial);
}

#[test]
fn a_little_endian_n64_image_matches_the_big_endian_row() {
    use coverly_core::identify::hash::{hash_stream, HeaderRule};
    let mut z64 = vec![0x80, 0x37, 0x12, 0x40];
    z64.extend((0..4092u32).map(|i| (i % 253) as u8));
    let n64: Vec<u8> = z64
        .chunks(4)
        .flat_map(|w| [w[3], w[2], w[1], w[0]])
        .collect();
    let hash = |b: &[u8]| hash_stream(b, b.len() as u64, HeaderRule::N64).unwrap();
    let want = hash(&z64).full;
    let mut dat = row("Game (USA)", "Game (USA).z64", &want.crc32, 4096);
    dat.sha1 = Some(want.sha1.clone());
    let c = cache_with("n64", &[dat]);
    let check = |bytes: &[u8]| {
        let h = hash(bytes);
        let mut f = read("N64/Game (USA).n64", &h.full.crc32, 4096);
        f.full = Some(h.full);
        f.headerless = h.headerless;
        f.payload_sha1 = h.payload_sha1;
        judge(&sys("n64"), "Game (USA)", false, &[f], &c)
    };
    let v = check(&n64);
    assert_eq!((v.status, v.reason), (S::Good, R::DatMatch));
    let mut damaged = n64.clone();
    damaged[2000] ^= 1;
    let v = check(&damaged);
    assert_eq!((v.status, v.reason), (S::Bad, R::DatMismatch));
}
