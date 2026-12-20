//! Sheet facts for smart rules (tanda 3.3 spec K5): resolved like the
//! sheet, user edits win, «empty by choice» has no fact, earliest year.

use coverly_core::library::collections::GameFacts;
use coverly_core::library::LibraryDb;
use coverly_core::metadata::{FieldId, FieldRow, FieldValue, PartialDate, ResolvePrefs, SourceId};

const V2: &str = include_str!("fixtures/library/schema-v2.sql");

fn db() -> (tempfile::TempDir, LibraryDb) {
    let dir = tempfile::tempdir().unwrap();
    {
        let conn = rusqlite::Connection::open(LibraryDb::path_in(dir.path())).unwrap();
        conn.execute_batch(V2).unwrap();
        conn.execute_batch(
            "INSERT INTO libraries VALUES ('lib', 'L', 'coverly-library', 1, 1);
             INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
               VALUES ('r1', 'lib', 0, 'vol', 0, 'R', '/x/R', 1);
             INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
               VALUES ('g1', 'r1', 'snes', 'A', 'a.sfc', 'file', 1, 1),
                      ('g2', 'r1', 'snes', 'B', 'b.sfc', 'file', 1, 1),
                      ('g3', 'r1', 'snes', 'C', 'c.sfc', 'file', 1, 1);",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 2).unwrap();
    }
    let db = LibraryDb::open(dir.path()).unwrap();
    (dir, db)
}

fn list(items: &[&str]) -> FieldValue {
    FieldValue::List {
        items: items.iter().map(|s| s.to_string()).collect(),
    }
}

fn date(y: u16) -> FieldValue {
    FieldValue::Date {
        date: PartialDate::new(y, None, None).unwrap(),
    }
}

fn put(db: &mut LibraryDb, game: &str, source: SourceId, rows: Vec<(FieldId, &str, FieldValue)>) {
    let rows: Vec<FieldRow> = rows
        .into_iter()
        .map(|(f, q, v)| FieldRow::new(f, q, source, v, 10))
        .collect();
    db.replace_source_fields(game, source, &rows, 10).unwrap();
}

#[test]
fn resolves_genres_year_players_language() {
    let (_d, mut db) = db();
    put(
        &mut db,
        "g1",
        SourceId::Gametdb,
        vec![
            (FieldId::Genres, "", list(&["RPG", "Action"])),
            (FieldId::ReleaseDate, "us", date(1995)),
            (FieldId::Players, "", FieldValue::Players { min: 1, max: 2 }),
            (FieldId::Language, "", list(&["en", "fr"])),
        ],
    );
    let facts = db.game_facts(&ResolvePrefs::default()).unwrap();
    assert_eq!(
        facts["g1"],
        GameFacts {
            genres: vec!["RPG".into(), "Action".into()],
            year: Some(1995),
            players_max: Some(2),
            languages: vec!["en".into(), "fr".into()],
            ..GameFacts::default()
        }
    );
    let json = serde_json::to_value(&facts["g1"]).unwrap();
    assert_eq!(json["players"], 2);
}

#[test]
fn user_edit_wins() {
    let (_d, mut db) = db();
    put(
        &mut db,
        "g1",
        SourceId::Gametdb,
        vec![(FieldId::Genres, "", list(&["Action"]))],
    );
    db.set_user_field("g1", FieldId::Genres, "", Some(list(&["Puzzle"])), 20)
        .unwrap();
    let facts = db.game_facts(&ResolvePrefs::default()).unwrap();
    assert_eq!(facts["g1"].genres, vec!["Puzzle".to_string()]);
}

#[test]
fn empty_by_choice_has_no_fact() {
    let (_d, mut db) = db();
    put(
        &mut db,
        "g1",
        SourceId::Gametdb,
        vec![
            (FieldId::Genres, "", list(&["Action"])),
            (FieldId::Players, "", FieldValue::Players { min: 1, max: 4 }),
        ],
    );
    db.set_user_field("g1", FieldId::Genres, "", None, 20)
        .unwrap();
    let facts = db.game_facts(&ResolvePrefs::default()).unwrap();
    assert!(facts["g1"].genres.is_empty());
    assert_eq!(facts["g1"].players_max, Some(4));
}

#[test]
fn earliest_year_across_regions() {
    let (_d, mut db) = db();
    put(
        &mut db,
        "g2",
        SourceId::Gametdb,
        vec![
            (FieldId::ReleaseDate, "us", date(1996)),
            (FieldId::ReleaseDate, "jp", date(1994)),
            (FieldId::ReleaseDate, "eu", date(1997)),
        ],
    );
    let facts = db.game_facts(&ResolvePrefs::default()).unwrap();
    assert_eq!(facts["g2"].year, Some(1994));
}

#[test]
fn games_without_rows_are_absent() {
    let (_d, mut db) = db();
    put(
        &mut db,
        "g1",
        SourceId::Gametdb,
        vec![(FieldId::Genres, "", list(&["RPG"]))],
    );
    // A sheet row of another field does not make a fact.
    put(
        &mut db,
        "g2",
        SourceId::Gametdb,
        vec![(
            FieldId::Developer,
            "",
            FieldValue::Text { text: "X".into() },
        )],
    );
    let facts = db.game_facts(&ResolvePrefs::default()).unwrap();
    assert_eq!(facts.keys().collect::<Vec<_>>(), vec!["g1"]);
}

// ---- Tanda C: tags, variants, play (Task 10) ----

#[test]
fn facts_carry_tags_variants_play() {
    let (_d, db) = db();
    db.conn()
        .execute_batch(
            "UPDATE games SET rel_path = 'B (USA) (Hack).sfc' WHERE id = 'g2';
             INSERT INTO tags (id, library_id, name, name_norm, created_at, updated_at)
               VALUES ('t1', 'lib', 'Difícil', 'difícil', 1, 1);
             INSERT INTO game_tags (game_id, tag_id, added_at) VALUES ('g1', 't1', 1);
             INSERT INTO game_play (game_id, field, source, value, updated_at)
               VALUES ('g1', 'rating', 'user', '4', 1),
                      ('g1', 'last_played', 'esde', '1000', 1);",
        )
        .unwrap();
    let facts = db.game_facts(&ResolvePrefs::default()).unwrap();
    let g1 = &facts["g1"];
    assert_eq!(g1.tags, vec!["t1"]);
    let play = g1.play.as_ref().unwrap();
    assert_eq!(play.status, "played");
    assert_eq!(play.rating, Some(4));
    assert_eq!(play.last_played, Some(1000));
    let json = serde_json::to_value(g1).unwrap();
    assert_eq!(json["play"]["status"], "played");
    assert!(json["play"].get("play_time").is_none());
    assert!(json.get("variants").is_none());
    // The scan's variant for a game with no sheet rows.
    assert_eq!(facts["g2"].variants, vec!["hack"]);
}

#[test]
fn game_without_anything_is_absent() {
    let (_d, db) = db();
    let facts = db.game_facts(&ResolvePrefs::default()).unwrap();
    assert!(!facts.contains_key("g3"));
}

#[test]
fn facts_include_ra_and_integrity() {
    use coverly_core::identify::rahash::{RaConsole, RaHash};
    use coverly_core::library::achievements::resolve_game;
    use coverly_core::library::integrity::{IntegrityReason, IntegrityStatus, Verdict};
    use coverly_core::sources::retroachievements::{RaGame, RaProgress};
    let (_d, mut db) = db();
    db.conn()
        .execute_batch(
            "INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, last_seen_at, missing_since, changed_at)
               VALUES ('g1', 'r1', 'a.sfc', 'rom', 10, 5, 1, NULL, NULL),
                      ('g2', 'r1', 'b.sfc', 'rom', 10, 5, 1, NULL, 99),
                      ('g2', 'r1', 'b2.sfc', 'rom', 10, 5, 1, 50, NULL);",
        )
        .unwrap();
    let h = "0123456789abcdef0123456789abcdef";
    let list = vec![RaGame {
        id: 7,
        title: "A".into(),
        achievements: 10,
        points: 100,
        icon: None,
        hashes: vec![h.into()],
    }];
    let r = resolve_game(
        Some(&RaHash::Hashed(h.into())),
        Some(RaConsole(3)),
        &list,
        "a",
        None,
    );
    db.put_resolution("g1", &r, 10).unwrap();
    db.put_progress(
        "g1",
        &RaProgress {
            total: 10,
            points_total: 100,
            earned: 4,
            ..RaProgress::default()
        },
        11,
    )
    .unwrap();
    let good = Verdict {
        status: IntegrityStatus::Good,
        reason: IntegrityReason::DatMatch,
        dat: None,
        dat_game: None,
        detail: Vec::new(),
    };
    db.put_integrity("g1", &good, &[("a.sfc".into(), 10, 5)], 20)
        .unwrap();
    // g2's check is stale: a file changed after it.
    db.put_integrity("g2", &good, &[("b.sfc".into(), 10, 5)], 20)
        .unwrap();
    let facts = db.game_facts(&ResolvePrefs::default()).unwrap();
    let ra = facts["g1"].ra.as_ref().unwrap();
    assert_eq!(
        (ra.state.as_str(), ra.pending, ra.complete),
        ("has-achievements", true, false)
    );
    assert_eq!(ra.values(), ["has", "pending"]);
    let i1 = facts["g1"].integrity.as_ref().unwrap();
    assert_eq!((i1.status.as_deref(), i1.stale), (Some("good"), false));
    assert_eq!(i1.values(), ["good"]);
    let i2 = facts["g2"].integrity.as_ref().unwrap();
    assert!(i2.stale);
    assert_eq!((i2.missing, i2.changed), (1, 1));
    assert_eq!(i2.values(), ["unchecked", "missing", "changed"]);
    let json = serde_json::to_value(&facts["g1"]).unwrap();
    assert_eq!(json["ra"]["state"], "has-achievements");
    assert_eq!(json["integrity"]["status"], "good");
}

#[test]
fn facts_skip_absent() {
    let (_d, db) = db();
    let facts = db.game_facts(&ResolvePrefs::default()).unwrap();
    for f in facts.values() {
        assert!(f.ra.is_none() && f.integrity.is_none());
        let json = serde_json::to_value(f).unwrap();
        assert!(json.get("ra").is_none() && json.get("integrity").is_none());
    }
}
