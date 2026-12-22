//! RetroAchievements state per library game (tanda D spec T5–T7).

mod common;

use std::path::PathBuf;

use coverly_core::identify::rahash::{ra_console, RaConsole, RaHash};
use coverly_core::library::achievements::{resolve_game, RaState, ResSource, Resolution};
use coverly_core::library::snapshot::{
    self, FileRole, GameKind, ScannedFile, ScannedGame, ScannedRoot,
};
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::sources::retroachievements::{RaGame, RaProgress};
use coverly_core::volumes::testing::FakeResolver;
use tempfile::TempDir;

const H: &str = "0123456789abcdef0123456789abcdef";

fn game(id: u32, title: &str, achievements: u32, hashes: &[&str]) -> RaGame {
    RaGame {
        id,
        title: title.into(),
        achievements,
        points: achievements * 10,
        icon: None,
        hashes: hashes.iter().map(|h| h.to_string()).collect(),
    }
}

fn list() -> Vec<RaGame> {
    vec![
        game(1, "Super Mario Bros.", 23, &[H]),
        game(2, "Balloon Fight", 0, &["11111111111111111111111111111111"]),
        game(
            3,
            "Legend of Zelda, The",
            40,
            &["22222222222222222222222222222222"],
        ),
        game(4, "Tetris", 10, &[]),
        game(5, "Tetris", 12, &[]),
    ]
}

#[test]
fn resolution_cases() {
    let nes = Some(RaConsole(7));
    let l = list();
    let hashed = |h: &str| RaHash::Hashed(h.to_string());

    let r = resolve_game(Some(&hashed(H)), nes, &l, "super mario bros", None);
    assert_eq!(r.state, RaState::HasAchievements);
    assert_eq!(
        (r.ra_game_id, r.total, r.points_total),
        (Some(1), Some(23), Some(230))
    );
    assert_eq!(r.ra_hash.as_deref(), Some(H));
    assert_eq!(r.source, ResSource::Hash);

    let r = resolve_game(
        Some(&hashed("11111111111111111111111111111111")),
        nes,
        &l,
        "",
        None,
    );
    assert_eq!(r.state, RaState::NoAchievements);
    assert_eq!(r.ra_game_id, Some(2));

    // Unknown hash, a unique title among games with achievements.
    let other = hashed("ffffffffffffffffffffffffffffffff");
    let r = resolve_game(Some(&other), nes, &l, "legend of zelda", None);
    assert_eq!(r.state, RaState::UnsupportedVersion);
    assert_eq!(r.ra_game_id, Some(3));
    // Two titles match: not sure, so no achievements.
    let r = resolve_game(Some(&other), nes, &l, "tetris", None);
    assert_eq!(r.state, RaState::NoAchievements);
    assert_eq!(r.ra_game_id, None);
    // No title match at all.
    let r = resolve_game(Some(&other), nes, &l, "nothing like it", None);
    assert_eq!(r.state, RaState::NoAchievements);

    let r = resolve_game(Some(&hashed(H)), None, &l, "", None);
    assert_eq!(r.state, RaState::UnknownSystem);
    let r = resolve_game(Some(&RaHash::Unsupported), nes, &l, "", None);
    assert_eq!(r.state, RaState::Unsupported);
    let r = resolve_game(None, nes, &l, "", None);
    assert_eq!(r.state, RaState::NotHashed);

    // The person's own id wins over everything.
    let r = resolve_game(Some(&other), nes, &l, "tetris", Some(42));
    assert_eq!(r.state, RaState::HasAchievements);
    assert_eq!((r.ra_game_id, r.source), (Some(42), ResSource::User));
    let r = resolve_game(None, None, &l, "", Some(3));
    assert_eq!(r.ra_title.as_deref(), Some("Legend of Zelda, The"));
    assert_eq!(r.source, ResSource::User);

    for s in RaState::ALL {
        assert_eq!(RaState::parse(s.as_str()), Some(s));
    }
    assert_eq!(
        serde_json::to_string(&RaState::UnsupportedVersion).unwrap(),
        "\"unsupported-version\""
    );
}

struct Fx {
    _tmp: TempDir,
    db: LibraryDb,
    root: String,
}

fn file(rel: &str) -> ScannedFile {
    ScannedFile {
        rel_path: rel.to_string(),
        role: FileRole::Rom,
        size: 10,
        mtime_ns: 1,
        crc32: None,
        version: None,
    }
}

fn scanned(rel: &str) -> ScannedGame {
    ScannedGame {
        system_id: "nes".into(),
        title: "Super Mario Bros".into(),
        rel_path: rel.into(),
        kind: GameKind::Base,
        region: None,
        version: None,
        title_id: None,
        content_key: None,
        version_group: None,
        files: vec![file(rel)],
    }
}

fn sync(f: &mut Fx, games: Vec<ScannedGame>, now: i64) {
    let root = f.root.clone();
    snapshot::sync(
        &mut f.db,
        &root,
        &ScannedRoot {
            games,
            readable: true,
            unread: Vec::new(),
            sizes: Default::default(),
        },
        now,
    )
    .unwrap();
}

fn fx() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    let card = base.join("Card");
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    fake.mount(&card, "uuid:CARD");
    let p: PathBuf = card.join("R0");
    std::fs::create_dir_all(&p).unwrap();
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[p],
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    let root = db.roots(&fake).unwrap()[0].id.clone();
    let mut f = Fx {
        _tmp: tmp,
        db,
        root,
    };
    sync(&mut f, vec![scanned("FC/Super Mario Bros.nes")], 100);
    f
}

fn gid(f: &Fx) -> String {
    f.db.conn()
        .query_row("SELECT id FROM games LIMIT 1", [], |r| r.get(0))
        .unwrap()
}

fn resolution(id: u32) -> Resolution {
    resolve_game(
        Some(&RaHash::Hashed(H.into())),
        Some(RaConsole(7)),
        &[game(id, "Super Mario Bros.", 23, &[H])],
        "",
        None,
    )
}

fn progress(earned: u32) -> RaProgress {
    RaProgress {
        total: 23,
        points_total: 230,
        earned,
        points_earned: earned * 10,
        earned_hardcore: earned / 2,
        points_earned_hardcore: earned * 5,
    }
}

#[test]
fn put_and_read_back() {
    let mut f = fx();
    let g = gid(&f);
    assert!(f.db.achievements(&g).unwrap().is_none());
    assert!(
        !f.db.put_progress(&g, &progress(3), 5).unwrap(),
        "no row yet"
    );
    f.db.put_resolution(&g, &resolution(1), 200).unwrap();
    assert!(f.db.put_progress(&g, &progress(12), 300).unwrap());
    f.db.put_last_unlock(&g, "That Was Easy", "250336", 290)
        .unwrap();
    let row = f.db.achievements(&g).unwrap().unwrap();
    assert_eq!(row.state, Some(RaState::HasAchievements));
    assert_eq!(row.ra_hash.as_deref(), Some(H));
    assert_eq!(
        (row.ra_game_id, row.total, row.earned),
        (Some(1), Some(23), Some(12))
    );
    assert_eq!(
        (row.earned_hardcore, row.points_earned),
        (Some(6), Some(120))
    );
    assert_eq!(row.last_unlock_title.as_deref(), Some("That Was Easy"));
    assert_eq!((row.resolved_at, row.progress_at), (200, Some(300)));
    assert!(row.pending() && !row.complete());
    let all = f.db.all_achievements().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[&g], row);
    // Same RA game again: the progress stays.
    f.db.put_resolution(&g, &resolution(1), 400).unwrap();
    assert_eq!(f.db.achievements(&g).unwrap().unwrap().earned, Some(12));
    // Another RA game: the old progress is not this game's.
    f.db.put_resolution(&g, &resolution(9), 500).unwrap();
    let row = f.db.achievements(&g).unwrap().unwrap();
    assert_eq!(
        (row.ra_game_id, row.earned, row.last_unlock_at),
        (Some(9), None, None)
    );
}

#[test]
fn progress_never_exceeds_total() {
    let mut f = fx();
    let g = gid(&f);
    f.db.put_resolution(&g, &resolution(1), 1).unwrap();
    f.db.put_progress(
        &g,
        &RaProgress {
            total: 10,
            points_total: 50,
            earned: 99,
            points_earned: 999,
            earned_hardcore: 11,
            points_earned_hardcore: 51,
        },
        2,
    )
    .unwrap();
    let row = f.db.achievements(&g).unwrap().unwrap();
    assert_eq!(
        (
            row.earned,
            row.points_earned,
            row.earned_hardcore,
            row.points_earned_hardcore
        ),
        (Some(10), Some(50), Some(10), Some(50))
    );
    assert!(row.complete() && !row.pending());
}

#[test]
fn clear_progress_keeps_hash_and_id() {
    let mut f = fx();
    let g = gid(&f);
    f.db.put_resolution(&g, &resolution(1), 1).unwrap();
    f.db.put_progress(&g, &progress(5), 2).unwrap();
    f.db.put_last_unlock(&g, "T", "1", 2).unwrap();
    assert_eq!(f.db.clear_progress().unwrap(), 1);
    let row = f.db.achievements(&g).unwrap().unwrap();
    assert_eq!(row.ra_hash.as_deref(), Some(H));
    assert_eq!((row.ra_game_id, row.total), (Some(1), Some(23)));
    assert_eq!(row.state, Some(RaState::HasAchievements));
    assert_eq!(
        (row.earned, row.progress_at, row.last_unlock_title),
        (None, None, None)
    );
    assert_eq!(f.db.clear_progress().unwrap(), 0);
}

#[test]
fn rows_survive_rename_and_rescan() {
    let mut f = fx();
    let g = gid(&f);
    f.db.put_resolution(&g, &resolution(1), 1).unwrap();
    f.db.put_progress(&g, &progress(5), 2).unwrap();
    // A rescan that finds the same game keeps its id and its row.
    sync(&mut f, vec![scanned("FC/Super Mario Bros.nes")], 200);
    assert_eq!(gid(&f), g);
    assert_eq!(f.db.achievements(&g).unwrap().unwrap().earned, Some(5));
    // A rename inside the library keeps the id too.
    f.db.conn()
        .execute(
            "UPDATE games SET rel_path = 'FC/Mario.nes' WHERE id = ?1",
            [&g],
        )
        .unwrap();
    assert_eq!(f.db.achievements(&g).unwrap().unwrap().ra_game_id, Some(1));
    // The row follows the game when the game goes.
    f.db.conn().execute("DELETE FROM games", []).unwrap();
    assert!(f.db.achievements(&g).unwrap().is_none());
}

#[test]
fn compatible_keeps_five() {
    let mut f = fx();
    let g = gid(&f);
    let mut r = resolution(1);
    r.state = RaState::UnsupportedVersion;
    r.compatible = (0..3).map(|i| format!("v{i}.nes")).collect();
    f.db.put_resolution(&g, &r, 1).unwrap();
    assert_eq!(f.db.achievements(&g).unwrap().unwrap().compatible.len(), 3);
    let names: Vec<String> = (0..9).map(|i| format!("Game (Rev {i}).nes")).collect();
    assert!(f.db.put_compatible(&g, &names).unwrap());
    let row = f.db.achievements(&g).unwrap().unwrap();
    assert_eq!(row.compatible, names[..5]);
    f.db.put_compatible(&g, &[]).unwrap();
    assert!(f
        .db
        .achievements(&g)
        .unwrap()
        .unwrap()
        .compatible
        .is_empty());
}

#[test]
fn an_article_at_the_end_of_the_name_still_matches() {
    for (ours, theirs) in [
        ("Addams Family, The", "Addams Family, The"),
        ("The Addams Family", "Addams Family, The"),
        ("Addams Family, The", "The Addams Family"),
    ] {
        let r = resolve_game(
            Some(&RaHash::Hashed("f".repeat(32))),
            ra_console("snes"),
            &[game(9, theirs, 5, &[])],
            &coverly_core::identify::names::compare_key(ours),
            None,
        );
        assert_eq!(r.state, RaState::UnsupportedVersion, "{ours} / {theirs}");
        assert_eq!(r.ra_game_id, Some(9));
    }
}

/// A rescan resolves the same unsupported version again: the names stay.
#[test]
fn compatible_names_survive_the_same_resolution() {
    let mut f = fx();
    let id = gid(&f);
    let unsupported = Resolution {
        state: RaState::UnsupportedVersion,
        ..resolution(7)
    };
    f.db.put_resolution(&id, &unsupported, 10).unwrap();
    f.db.put_compatible(&id, &["Metroid (World)".to_string()])
        .unwrap();
    f.db.put_resolution(&id, &unsupported, 20).unwrap();
    let names = |f: &Fx| f.db.achievements(&id).unwrap().unwrap().compatible;
    assert_eq!(names(&f), ["Metroid (World)"]);
    // Another game, or another state: they no longer apply.
    let other = Resolution {
        ra_game_id: Some(8),
        ..unsupported.clone()
    };
    f.db.put_resolution(&id, &other, 30).unwrap();
    assert!(names(&f).is_empty());
    f.db.put_compatible(&id, &["X".to_string()]).unwrap();
    f.db.put_resolution(&id, &resolution(8), 40).unwrap();
    assert!(names(&f).is_empty());
}
