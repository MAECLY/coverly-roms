//! «Comprobar la biblioteca» (tanda D spec T2, T13, T14): read-only, online
//! locations only, every file read once, memo on the second run.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use coverly_core::cache::{mtime_ns, Cache, DatRow};
use coverly_core::identify::dat::dat_sources;
use coverly_core::identify::hash::{hash_stream, HeaderRule};
use coverly_core::library::achievements::RaState;
use coverly_core::library::check::{
    ra_pass, run_check, run_check_hooked, CheckOptions, CheckScope, CheckSummary,
};
use coverly_core::library::integrity::{IntegrityReason, IntegrityStatus};
use coverly_core::library::snapshot::{
    self, FileRole, GameKind, ScannedFile, ScannedGame, ScannedRoot,
};
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::sources::retroachievements::RaGame;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    db: LibraryDb,
    fake: FakeResolver,
    cards: Vec<PathBuf>,
    roots: Vec<PathBuf>,
    root_ids: Vec<String>,
}

fn fx(n: usize) -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    let mut cards = Vec::new();
    let mut roots = Vec::new();
    for i in 0..n {
        let card = base.join(format!("Card{i}"));
        let ids: [&'static str; 2] = ["uuid:CARD0", "uuid:CARD1"];
        fake.mount(&card, ids[i]);
        let r = card.join("ROMS");
        std::fs::create_dir_all(&r).unwrap();
        cards.push(card);
        roots.push(r);
    }
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &roots,
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    let statuses = db.roots(&fake).unwrap();
    let root_ids = roots
        .iter()
        .map(|p| {
            statuses
                .iter()
                .find(|s| s.path.as_deref() == Some(p.as_path()))
                .unwrap()
                .id
                .clone()
        })
        .collect();
    Fx {
        _tmp: tmp,
        db,
        fake,
        cards,
        roots,
        root_ids,
    }
}

fn put(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

fn scanned_file(root: &Path, rel: &str, role: FileRole) -> ScannedFile {
    let m = std::fs::metadata(root.join(rel)).unwrap();
    ScannedFile {
        rel_path: rel.to_string(),
        role,
        size: m.len(),
        mtime_ns: mtime_ns(m.modified().unwrap()),
        crc32: None,
        version: None,
    }
}

fn scan(f: &mut Fx, i: usize, games: &[(&str, &str)]) {
    let root = f.roots[i].clone();
    let games = games
        .iter()
        .map(|(system, rel)| ScannedGame {
            system_id: system.to_string(),
            title: Path::new(rel).file_stem().unwrap().to_string_lossy().into(),
            rel_path: rel.to_string(),
            kind: GameKind::Base,
            region: None,
            version: None,
            title_id: None,
            content_key: None,
            version_group: None,
            files: vec![scanned_file(&root, rel, FileRole::Rom)],
        })
        .collect();
    let id = f.root_ids[i].clone();
    snapshot::sync(
        &mut f.db,
        &id,
        &ScannedRoot {
            games,
            readable: true,
            unread: Vec::new(),
            sizes: Default::default(),
        },
        100,
    )
    .unwrap();
}

fn opts() -> CheckOptions {
    CheckOptions {
        integrity: true,
        ra: false,
        download_dats: false,
    }
}

fn check(f: &mut Fx, cache: &Cache, o: CheckOptions) -> CheckSummary {
    run_check(
        &mut f.db,
        cache,
        None,
        &f.fake,
        &CheckScope::All,
        &o,
        &|_| {},
        &AtomicBool::new(false),
    )
    .unwrap()
}

fn crc_of(bytes: &[u8]) -> String {
    hash_stream(bytes, bytes.len() as u64, HeaderRule::Plain)
        .unwrap()
        .full
        .crc32
}

fn snes_dat(cache: &Cache, name: &str, bytes: &[u8]) {
    let sys = SystemDb::builtin();
    let dat = dat_sources(sys.get("snes").unwrap())[0].clone();
    cache
        .replace_dat(
            &dat,
            &[DatRow {
                game: name.into(),
                rom_name: format!("{name}.sfc"),
                size: Some(bytes.len() as u64),
                crc32: Some(crc_of(bytes)),
                md5: None,
                sha1: None,
                serial: None,
            }],
        )
        .unwrap();
}

fn game_id(f: &Fx, rel: &str) -> String {
    f.db.conn()
        .query_row("SELECT id FROM games WHERE rel_path = ?1", [rel], |r| {
            r.get(0)
        })
        .unwrap()
}

#[test]
fn checks_online_skips_offline() {
    let mut f = fx(2);
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
    put(&f.roots[1], "SFC/B (USA).sfc", b"bbbb");
    scan(&mut f, 0, &[("snes", "SFC/A (USA).sfc")]);
    scan(&mut f, 1, &[("snes", "SFC/B (USA).sfc")]);
    let card1 = f.cards[1].clone();
    f.fake.unmount(&card1);
    let cache = Cache::in_memory().unwrap();
    snes_dat(&cache, "A (USA)", b"aaaa");
    let s = check(&mut f, &cache, opts());
    assert_eq!((s.checked, s.offline_skipped, s.good), (1, 1, 1));
    let a =
        f.db.integrity(&game_id(&f, "SFC/A (USA).sfc"))
            .unwrap()
            .unwrap();
    assert_eq!(a.verdict.status, IntegrityStatus::Good);
    assert!(f
        .db
        .integrity(&game_id(&f, "SFC/B (USA).sfc"))
        .unwrap()
        .is_none());
}

/// Every path under `root` with its size and mtime.
fn listing(root: &Path) -> BTreeMap<PathBuf, (u64, i64)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = e.path();
            let m = std::fs::symlink_metadata(&p).unwrap();
            if m.is_dir() {
                stack.push(p.clone());
            }
            out.insert(p, (m.len(), mtime_ns(m.modified().unwrap())));
        }
    }
    out
}

#[test]
fn nothing_written_in_location() {
    let mut f = fx(1);
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
    put(&f.roots[0], "SFC/Z (USA).sfc", b"zzzz");
    put(&f.roots[0], "Switch/prod.keys", b"secret");
    scan(
        &mut f,
        0,
        &[("snes", "SFC/A (USA).sfc"), ("snes", "SFC/Z (USA).sfc")],
    );
    let before = listing(&f.cards[0]);
    let cache = Cache::in_memory().unwrap();
    snes_dat(&cache, "A (USA)", b"aaaa");
    let mut o = opts();
    o.ra = true;
    check(&mut f, &cache, o);
    let after = listing(&f.cards[0]);
    assert_eq!(before, after);
    assert!(after
        .keys()
        .all(|p| !p.file_name().unwrap().to_string_lossy().starts_with("._")));
}

#[test]
fn second_run_uses_memo() {
    let mut f = fx(1);
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
    scan(&mut f, 0, &[("snes", "SFC/A (USA).sfc")]);
    let cache = Cache::in_memory().unwrap();
    snes_dat(&cache, "A (USA)", b"aaaa");
    let mut o = opts();
    o.ra = true;
    let reads = Mutex::new(0usize);
    let run = |f: &mut Fx| {
        run_check_hooked(
            &mut f.db,
            &cache,
            None,
            &f.fake,
            &CheckScope::All,
            &o,
            &|_| {},
            &AtomicBool::new(false),
            &|_| *reads.lock().unwrap() += 1,
        )
        .unwrap()
    };
    let first = run(&mut f);
    assert_eq!((first.good, first.ra_hashed), (1, 1));
    assert_eq!(*reads.lock().unwrap(), 1);
    let second = run(&mut f);
    assert_eq!((second.good, second.ra_hashed), (1, 0));
    assert_eq!(*reads.lock().unwrap(), 1, "no file read the second time");
}

#[test]
fn cancel_keeps_finished_games() {
    let mut f = fx(1);
    for n in ["A", "B", "C"] {
        put(&f.roots[0], &format!("SFC/{n}.sfc"), n.as_bytes());
    }
    scan(
        &mut f,
        0,
        &[
            ("snes", "SFC/A.sfc"),
            ("snes", "SFC/B.sfc"),
            ("snes", "SFC/C.sfc"),
        ],
    );
    let cache = Cache::in_memory().unwrap();
    let cancel = AtomicBool::new(false);
    let s = run_check(
        &mut f.db,
        &cache,
        None,
        &f.fake,
        &CheckScope::All,
        &opts(),
        &|p| {
            if p.done == 1 {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        },
        &cancel,
    )
    .unwrap();
    assert!(s.cancelled);
    assert!(s.checked >= 1 && s.checked < 3, "{s:?}");
    assert_eq!(f.db.all_integrity().unwrap().len(), s.checked);
}

#[test]
fn file_changed_while_reading_is_unreadable() {
    let mut f = fx(1);
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
    scan(&mut f, 0, &[("snes", "SFC/A (USA).sfc")]);
    let cache = Cache::in_memory().unwrap();
    snes_dat(&cache, "A (USA)", b"aaaa");
    let s = run_check_hooked(
        &mut f.db,
        &cache,
        None,
        &f.fake,
        &CheckScope::All,
        &opts(),
        &|_| {},
        &AtomicBool::new(false),
        &|p| std::fs::write(p, b"aaaaa-grown").unwrap(),
    )
    .unwrap();
    assert_eq!(s.unknown, 1);
    let row =
        f.db.integrity(&game_id(&f, "SFC/A (USA).sfc"))
            .unwrap()
            .unwrap();
    assert_eq!(row.verdict.reason, IntegrityReason::Unreadable);
    // Nothing memoised for it: the next run reads it again and judges it.
    let s = check(&mut f, &cache, opts());
    // Same name as the DAT game, another content: bad.
    assert_eq!(s.bad, 1, "the grown file is no longer the DAT's");
    let crc: Option<String> =
        f.db.conn()
            .query_row("SELECT crc32 FROM files", [], |r| r.get(0))
            .unwrap();
    assert_eq!(crc, Some(crc_of(b"aaaaa-grown")));
}

#[test]
fn ra_pass_hashes_only_small_cartridges() {
    let mut f = fx(1);
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
    put(&f.roots[0], "PS/Game.iso", b"not really a disc");
    scan(
        &mut f,
        0,
        &[("snes", "SFC/A (USA).sfc"), ("psx", "PS/Game.iso")],
    );
    let cache = Cache::in_memory().unwrap();
    let ids = vec![game_id(&f, "SFC/A (USA).sfc"), game_id(&f, "PS/Game.iso")];
    let n = ra_pass(&mut f.db, &cache, &f.fake, &ids, &AtomicBool::new(false)).unwrap();
    assert_eq!(n, 1, "the disc is left for «Comprobar»");
    let n = ra_pass(&mut f.db, &cache, &f.fake, &ids, &AtomicBool::new(false)).unwrap();
    assert_eq!(n, 0, "memo hit");
    // With the console list cached, the game is resolved (no request).
    let hash = coverly_core::identify::rahash::hash_buffer(
        coverly_core::identify::rahash::RaAlgo::Snes,
        b"aaaa",
    );
    cache
        .put_json(
            "ra-gamelist",
            "3",
            &vec![RaGame {
                id: 77,
                title: "A".into(),
                achievements: 5,
                points: 50,
                icon: None,
                hashes: vec![hash.hash().unwrap().to_string()],
            }],
            None,
        )
        .unwrap();
    ra_pass(&mut f.db, &cache, &f.fake, &ids, &AtomicBool::new(false)).unwrap();
    let row = f.db.achievements(&ids[0]).unwrap().unwrap();
    assert_eq!(row.state, Some(RaState::HasAchievements));
    assert_eq!(row.ra_game_id, Some(77));
}

#[test]
fn without_dats_and_offline_is_unknown_no_dat() {
    let mut f = fx(1);
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
    scan(&mut f, 0, &[("snes", "SFC/A (USA).sfc")]);
    let cache = Cache::in_memory().unwrap();
    let mut o = opts();
    o.download_dats = true;
    let s = check(&mut f, &cache, o);
    assert_eq!(s.unknown, 1);
    let row =
        f.db.integrity(&game_id(&f, "SFC/A (USA).sfc"))
            .unwrap()
            .unwrap();
    assert_eq!(row.verdict.reason, IntegrityReason::NoDat);
}

#[test]
fn crc_written_and_changed_at_cleared() {
    let mut f = fx(1);
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
    scan(&mut f, 0, &[("snes", "SFC/A (USA).sfc")]);
    std::thread::sleep(std::time::Duration::from_millis(20));
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaab");
    scan(&mut f, 0, &[("snes", "SFC/A (USA).sfc")]);
    let changed: Option<i64> =
        f.db.conn()
            .query_row("SELECT changed_at FROM files", [], |r| r.get(0))
            .unwrap();
    assert!(changed.is_some(), "the rescan marked it changed");
    let cache = Cache::in_memory().unwrap();
    check(&mut f, &cache, opts());
    let (crc, changed): (Option<String>, Option<i64>) =
        f.db.conn()
            .query_row("SELECT crc32, changed_at FROM files", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
    assert_eq!(crc, Some(crc_of(b"aaab")));
    assert_eq!(changed, None);
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        w.start_file(
            *name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        w.write_all(bytes).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn verdict(f: &Fx, rel: &str) -> (IntegrityStatus, IntegrityReason) {
    let v = f.db.integrity(&game_id(f, rel)).unwrap().unwrap().verdict;
    (v.status, v.reason)
}

/// Found with real data: the check hashed the container, so no zipped game
/// matched, and a well-named one was called bad.
#[test]
fn a_zipped_game_is_judged_by_what_it_holds() {
    let mut f = fx(1);
    let rel = "SFC/A (USA).zip";
    put(
        &f.roots[0],
        rel,
        &zip_of(&[("whatever.sfc", b"aaaa aaaa aaaa aaaa")]),
    );
    scan(&mut f, 0, &[("snes", rel)]);
    let cache = Cache::in_memory().unwrap();
    snes_dat(&cache, "A (USA)", b"aaaa aaaa aaaa aaaa");
    let reads = Mutex::new(0usize);
    for run in 1..=2 {
        let s = run_check_hooked(
            &mut f.db,
            &cache,
            None,
            &f.fake,
            &CheckScope::All,
            &opts(),
            &|_| {},
            &AtomicBool::new(false),
            &|_| *reads.lock().unwrap() += 1,
        )
        .unwrap();
        assert_eq!((s.good, s.bad), (1, 0), "run {run}");
    }
    assert_eq!(*reads.lock().unwrap(), 1, "the second run uses the memo");
    assert_eq!(
        verdict(&f, rel),
        (IntegrityStatus::Good, IntegrityReason::DatMatch)
    );
    // The memo of the zip itself belongs to the identification, which
    // would take a container hash for the game's.
    let abs = f.roots[0].join(rel);
    let m = std::fs::metadata(&abs).unwrap();
    assert_eq!(
        cache
            .quick_id(&abs, m.len(), mtime_ns(m.modified().unwrap()))
            .unwrap(),
        None
    );
}

/// No catalogue has the sum of a compressed disc: it is not a bad one.
#[test]
fn a_compressed_disc_in_a_zip_is_known_by_its_name() {
    let mut f = fx(1);
    let rel = "PSP/A (USA).zip";
    put(
        &f.roots[0],
        rel,
        &zip_of(&[("A (USA).cso", b"a compressed disc")]),
    );
    scan(&mut f, 0, &[("psp", rel)]);
    let cache = Cache::in_memory().unwrap();
    let s = check(&mut f, &cache, opts());
    assert_eq!((s.good, s.bad), (0, 0));
    let (_, reason) = verdict(&f, rel);
    assert_eq!(reason, IntegrityReason::NameOnly);
}

#[test]
fn a_zipped_headered_game_matches_the_headerless_dat() {
    let mut f = fx(1);
    let rel = "SFC/H (USA).zip";
    let game: Vec<u8> = (0..32_768u32).map(|i| (i % 251) as u8).collect();
    let mut headered = vec![0u8; 512];
    headered.extend_from_slice(&game);
    put(&f.roots[0], rel, &zip_of(&[("h.smc", &headered)]));
    scan(&mut f, 0, &[("snes", rel)]);
    let cache = Cache::in_memory().unwrap();
    snes_dat(&cache, "H (USA)", &game);
    assert_eq!(check(&mut f, &cache, opts()).good, 1);
    assert_eq!(check(&mut f, &cache, opts()).good, 1, "from the memo too");
}

#[test]
fn a_zip_with_other_content_is_bad_and_a_broken_one_unreadable() {
    let mut f = fx(1);
    let game = b"the right bytes, the right bytes";
    put(
        &f.roots[0],
        "SFC/A (USA).zip",
        &zip_of(&[("a.sfc", b"other bytes")]),
    );
    // The central directory still says the right CRC; the data does not.
    let mut broken = zip_of(&[("b.sfc", game)]);
    let at = 30 + "b.sfc".len() + 4;
    broken[at] ^= 0xff;
    put(&f.roots[0], "SFC/B (USA).zip", &broken);
    put(
        &f.roots[0],
        "SFC/C (USA).zip",
        &zip_of(&[("c1.sfc", b"1"), ("c2.sfc", b"2")]),
    );
    scan(
        &mut f,
        0,
        &[
            ("snes", "SFC/A (USA).zip"),
            ("snes", "SFC/B (USA).zip"),
            ("snes", "SFC/C (USA).zip"),
        ],
    );
    let cache = Cache::in_memory().unwrap();
    snes_dat(&cache, "A (USA)", game);
    check(&mut f, &cache, opts());
    assert_eq!(
        verdict(&f, "SFC/A (USA).zip"),
        (IntegrityStatus::Bad, IntegrityReason::DatMismatch)
    );
    assert_eq!(
        verdict(&f, "SFC/B (USA).zip"),
        (IntegrityStatus::Unknown, IntegrityReason::Unreadable)
    );
    // Several files: nothing says which one is the game.
    assert_eq!(
        verdict(&f, "SFC/C (USA).zip"),
        (IntegrityStatus::Unknown, IntegrityReason::NameOnly)
    );
}

#[test]
fn a_file_gone_since_the_scan_is_missing() {
    let mut f = fx(1);
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
    scan(&mut f, 0, &[("snes", "SFC/A (USA).sfc")]);
    let cache = Cache::in_memory().unwrap();
    snes_dat(&cache, "A (USA)", b"aaaa");
    std::fs::remove_file(f.roots[0].join("SFC/A (USA).sfc")).unwrap();
    assert_eq!(check(&mut f, &cache, opts()).bad, 1);
    assert_eq!(
        verdict(&f, "SFC/A (USA).sfc"),
        (IntegrityStatus::Bad, IntegrityReason::MissingFile)
    );
    assert!(!stale(&f, "SFC/A (USA).sfc"), "just checked");
    // A scan knows it is missing (a track of a disc: the game stays).
    f.db.conn()
        .execute("UPDATE files SET missing_since = 5", [])
        .unwrap();
    assert_eq!(check(&mut f, &cache, opts()).bad, 1);
    assert!(!stale(&f, "SFC/A (USA).sfc"));
    // It came back: the verdict no longer does.
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
    scan(&mut f, 0, &[("snes", "SFC/A (USA).sfc")]);
    assert!(stale(&f, "SFC/A (USA).sfc"));
}

/// Whether the stored verdict is out of date, as the sheet asks it: with
/// the files that are present.
fn stale(f: &Fx, rel: &str) -> bool {
    let id = game_id(f, rel);
    let row = f.db.integrity(&id).unwrap().unwrap();
    let present: Vec<_> =
        f.db.file_lines(&id)
            .unwrap()
            .into_iter()
            .filter(|l| !l.4)
            .map(|(p, s, m, c, _)| (p, s, m, c))
            .collect();
    coverly_core::library::integrity::is_stale(&row, &present)
}

/// A disc whose second track went away: bad, and «Defectuoso» finds it.
#[test]
fn a_game_with_a_missing_file_is_bad_in_the_facts() {
    let mut f = fx(1);
    put(&f.roots[0], "PS/G.bin", b"one");
    put(&f.roots[0], "PS/G (Track 2).bin", b"two");
    scan(&mut f, 0, &[("psx", "PS/G.bin")]);
    let id = game_id(&f, "PS/G.bin");
    f.db.conn()
        .execute(
            "INSERT INTO files (root_id, rel_path, game_id, role, size, mtime_ns, missing_since,
                 last_seen_at)
             VALUES (?1, 'PS/G (Track 2).bin', ?2, 'disc-member', 3, 1, 5, 1)",
            rusqlite::params![f.root_ids[0], id],
        )
        .unwrap();
    let cache = Cache::in_memory().unwrap();
    assert_eq!(check(&mut f, &cache, opts()).bad, 1);
    let facts =
        f.db.game_facts(&coverly_core::metadata::resolve::ResolvePrefs::default())
            .unwrap();
    let i = facts[&id].integrity.as_ref().unwrap();
    assert_eq!(i.status.as_deref(), Some("bad"));
    assert!(!i.stale);
    assert_eq!(i.missing, 1);
    assert_eq!(i.values(), ["bad", "missing"]);
}

/// A database from elsewhere may hold any text: nothing outside the
/// location is opened, and only regular files are.
#[test]
fn paths_that_leave_the_location_are_never_read() {
    let mut f = fx(1);
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
    put(&f.cards[0], "outside.sfc", b"secret");
    scan(&mut f, 0, &[("snes", "SFC/A (USA).sfc")]);
    let cache = Cache::in_memory().unwrap();
    let absolute = f.cards[0].join("outside.sfc").display().to_string();
    for rel in ["../outside.sfc", absolute.as_str(), "/dev/zero"] {
        f.db.conn()
            .execute_batch(&format!(
                "UPDATE games SET rel_path = '{rel}'; UPDATE files SET rel_path = '{rel}', crc32 = NULL;"
            ))
            .unwrap();
        for ra in [false, true] {
            let o = CheckOptions {
                integrity: !ra,
                ra,
                download_dats: false,
            };
            assert_eq!(check(&mut f, &cache, o).checked, 1);
        }
        let ids = vec![game_id(&f, rel)];
        ra_pass(&mut f.db, &cache, &f.fake, &ids, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            verdict(&f, rel),
            (IntegrityStatus::Unknown, IntegrityReason::Unreadable)
        );
        let crc: Option<String> =
            f.db.conn()
                .query_row("SELECT crc32 FROM files", [], |r| r.get(0))
                .unwrap();
        assert_eq!(crc, None);
        let hash = f.db.achievements(&ids[0]).unwrap().unwrap().ra_hash;
        assert_eq!(hash, None);
    }
}

/// A device inside the location (a link to one) is not a file to read.
#[cfg(unix)]
#[test]
fn a_link_to_a_device_is_unreadable() {
    let mut f = fx(1);
    put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
    scan(&mut f, 0, &[("snes", "SFC/A (USA).sfc")]);
    let p = f.roots[0].join("SFC/A (USA).sfc");
    std::fs::remove_file(&p).unwrap();
    std::os::unix::fs::symlink("/dev/zero", &p).unwrap();
    let cache = Cache::in_memory().unwrap();
    let mut o = opts();
    o.ra = true;
    check(&mut f, &cache, o);
    assert_eq!(
        verdict(&f, "SFC/A (USA).sfc"),
        (IntegrityStatus::Unknown, IntegrityReason::Unreadable)
    );
}

// ---- achievements: lists, progress, and what stays ----

mod ra {
    use super::*;
    use coverly_core::credentials::Secret;
    use coverly_core::identify::rahash::{hash_buffer, RaAlgo};
    use coverly_core::library::check::{ra_sync, refresh_achievements, RefreshError};
    use coverly_core::net::testing::{MockResponse, MockServer};
    use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
    use coverly_core::sources::retroachievements::{RaAccount, RaClient, RaError};

    fn http() -> PoliteHttp<UreqHttp> {
        let net = NetConfig {
            retries: 0,
            min_interval: std::time::Duration::ZERO,
            ..NetConfig::default()
        };
        PoliteHttp::new(UreqHttp::new(&net), &net)
    }

    fn account() -> RaAccount {
        RaAccount {
            ulid: Secret::new("00003EMFWR7XB8SDPEHB3K56ZQ"),
            key: Secret::new("NotARealKey"),
        }
    }

    fn hash(b: &[u8]) -> String {
        hash_buffer(RaAlgo::Snes, b).hash().unwrap().to_string()
    }

    fn list(server: &MockServer, bytes: &[u8]) {
        server.mock_prefix(
            "/API/API_GetGameList.php",
            MockResponse::ok(
                serde_json::json!([{
                    "Title": "A", "ID": 2, "ConsoleID": 3, "NumAchievements": 5,
                    "Points": 50, "Hashes": [hash(bytes)]
                }])
                .to_string(),
            ),
        );
    }

    fn progress(server: &MockServer) {
        server.mock_prefix(
            "/API/API_GetUserProgress.php",
            MockResponse::ok(
                r#"{"2":{"NumPossibleAchievements":5,"PossibleScore":50,"NumAchieved":5,
                    "ScoreAchieved":50,"NumAchievedHardcore":1,"ScoreAchievedHardcore":10}}"#,
            ),
        );
    }

    fn one_game() -> (Fx, String) {
        let mut f = fx(1);
        put(&f.roots[0], "SFC/A (USA).sfc", b"aaaa");
        scan(&mut f, 0, &[("snes", "SFC/A (USA).sfc")]);
        let id = game_id(&f, "SFC/A (USA).sfc");
        (f, id)
    }

    fn ra_only() -> CheckOptions {
        CheckOptions {
            integrity: false,
            ra: true,
            download_dats: false,
        }
    }

    #[test]
    fn a_check_then_a_sync_leave_state_and_progress() {
        let (mut f, id) = one_game();
        let cache = Cache::in_memory().unwrap();
        check(&mut f, &cache, ra_only());
        // No list yet: the hash waits, and says so.
        let row = f.db.achievements(&id).unwrap().unwrap();
        assert_eq!(row.state, Some(RaState::NotHashed));
        assert_eq!(row.ra_hash, Some(hash(b"aaaa")));

        let server = MockServer::start();
        list(&server, b"aaaa");
        progress(&server);
        let (http, account) = (http(), account());
        let client = RaClient::new(&http, &cache, Some(&account)).with_base(server.url("/API/"));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let r = ra_sync(&mut f.db, &client, &CheckScope::All, true, now, &|| false).unwrap();
        assert_eq!((r.resolved, r.progress, r.error), (1, 1, None));
        let row = f.db.achievements(&id).unwrap().unwrap();
        assert_eq!(row.state, Some(RaState::HasAchievements));
        assert!(row.complete() && !row.pending());
        assert_eq!(server.requests().len(), 2);
        // Fresh: nothing is asked again.
        ra_sync(
            &mut f.db,
            &client,
            &CheckScope::All,
            true,
            now + 60,
            &|| false,
        )
        .unwrap();
        assert_eq!(server.requests().len(), 2);
        // Seven hours later: a scan leaves it, a check asks again.
        let later = now + 7 * 3600;
        ra_sync(&mut f.db, &client, &CheckScope::All, false, later, &|| {
            false
        })
        .unwrap();
        assert_eq!(server.requests().len(), 2);
        ra_sync(&mut f.db, &client, &CheckScope::All, true, later, &|| false).unwrap();
        assert_eq!(server.requests().len(), 3);
        // A stop before the first request.
        f.db.clear_progress().unwrap();
        let r = ra_sync(&mut f.db, &client, &CheckScope::All, true, now, &|| true).unwrap();
        assert_eq!(r.progress, 0);
        assert_eq!(server.requests().len(), 3);
    }

    #[test]
    fn a_refused_key_keeps_what_is_stored() {
        let (mut f, id) = one_game();
        let cache = Cache::in_memory().unwrap();
        check(&mut f, &cache, ra_only());
        let server = MockServer::start();
        server.mock_prefix("/API/", MockResponse::status(401));
        let (http, account) = (http(), account());
        let client = RaClient::new(&http, &cache, Some(&account)).with_base(server.url("/API/"));
        let r = ra_sync(&mut f.db, &client, &CheckScope::All, true, 1000, &|| false).unwrap();
        assert_eq!(r.error, Some(RaError::BadKey));
        assert!(f.db.achievements(&id).unwrap().unwrap().ra_hash.is_some());
    }

    /// The file cannot be read now: the achievements earned stay.
    #[test]
    fn an_unreadable_file_keeps_the_progress() {
        let (mut f, id) = one_game();
        let cache = Cache::in_memory().unwrap();
        let server = MockServer::start();
        list(&server, b"aaaa");
        progress(&server);
        let (http, account) = (http(), account());
        let client = RaClient::new(&http, &cache, Some(&account)).with_base(server.url("/API/"));
        check(&mut f, &cache, ra_only());
        ra_sync(&mut f.db, &client, &CheckScope::All, true, 1000, &|| false).unwrap();
        let before = f.db.achievements(&id).unwrap().unwrap();
        assert_eq!(before.earned, Some(5));
        std::fs::remove_file(f.roots[0].join("SFC/A (USA).sfc")).unwrap();
        // Another stamp than the memo's, as after a scan saw it change.
        f.db.conn()
            .execute("UPDATE files SET mtime_ns = mtime_ns + 1", [])
            .unwrap();
        for integrity in [false, true] {
            let mut o = ra_only();
            o.integrity = integrity;
            check(&mut f, &cache, o);
            let after = f.db.achievements(&id).unwrap().unwrap();
            assert_eq!(after.state, Some(RaState::HasAchievements));
            assert_eq!(after.ra_hash, before.ra_hash);
            assert_eq!(after.earned, Some(5));
        }
        // «Actualizar logros» uses the stored hash.
        let _ = refresh_achievements(&mut f.db, &cache, &client, &f.fake, &id, 2000);
        let after = f.db.achievements(&id).unwrap().unwrap();
        assert_eq!(
            (after.state, after.earned),
            (Some(RaState::HasAchievements), Some(5))
        );
    }

    #[test]
    fn a_missing_file_never_hashed_is_said_as_it_is() {
        let (mut f, id) = one_game();
        std::fs::remove_file(f.roots[0].join("SFC/A (USA).sfc")).unwrap();
        let cache = Cache::in_memory().unwrap();
        let (http, account) = (http(), account());
        let client = RaClient::new(&http, &cache, Some(&account));
        assert!(matches!(
            refresh_achievements(&mut f.db, &cache, &client, &f.fake, &id, 1),
            Err(RefreshError::Unreadable(_))
        ));
        assert!(f.db.achievements(&id).unwrap().is_none());
    }
}
