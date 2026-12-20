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
