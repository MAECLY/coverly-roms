//! Collections in the library database (tanda 3.3 spec K1, K2, K9, K10,
//! K13, K15): create, rename, delete and undo; names that clash; system
//! collections; members that survive a rename and a rescan; Vitrina shelves.

mod common;

use std::path::PathBuf;

use common::write;
use coverly_core::library::collections::{
    CollectionError, CollectionKind, CollectionPatch, CollectionSort, NewCollection, ShelfRow,
    SortDir, SortField, SystemKey,
};
use coverly_core::library::snapshot::{
    self, FileRole, GameKind, ScannedFile, ScannedGame, ScannedRoot,
};
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::volumes::testing::FakeResolver;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    card: PathBuf,
    db: LibraryDb,
    fake: FakeResolver,
    root: String,
}

fn fx() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    let card = base.join("Card");
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    fake.mount(&card, "uuid:CARD");
    std::fs::create_dir_all(card.join("R")).unwrap();
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[card.join("R")],
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    let root = db.roots(&fake).unwrap().remove(0).id;
    Fx {
        _tmp: tmp,
        card,
        db,
        fake,
        root,
    }
}

fn game(system: &str, rel: &str, size: u64, mtime: i64) -> ScannedGame {
    ScannedGame {
        system_id: system.to_string(),
        title: rel.rsplit('/').next().unwrap().to_string(),
        rel_path: rel.to_string(),
        kind: GameKind::Base,
        region: None,
        version: None,
        title_id: None,
        content_key: None,
        version_group: None,
        files: vec![ScannedFile {
            rel_path: rel.to_string(),
            role: FileRole::Rom,
            size,
            mtime_ns: mtime,
            crc32: None,
            version: None,
        }],
    }
}

fn sync(f: &mut Fx, games: Vec<ScannedGame>, now: i64) {
    snapshot::sync(
        &mut f.db,
        &f.root,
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

fn three_games(f: &mut Fx) -> Vec<String> {
    sync(
        f,
        vec![
            game("snes", "SFC/a.sfc", 10, 1),
            game("snes", "SFC/b.sfc", 20, 2),
            game("gba", "GBA/c.gba", 30, 3),
        ],
        100,
    );
    let map = f.db.game_ids_by_path(&f.root).unwrap();
    ["SFC/a.sfc", "SFC/b.sfc", "GBA/c.gba"]
        .iter()
        .map(|p| map[*p].0.clone())
        .collect()
}

fn manual(name: &str, games: Vec<String>) -> NewCollection {
    NewCollection {
        name: name.into(),
        kind: Some(CollectionKind::Manual),
        games,
        ..NewCollection::default()
    }
}

const RULE: &str = r#"{"v":1,"all":[{"field":"system","in":["snes"]}]}"#;

fn smart(name: &str) -> NewCollection {
    NewCollection {
        name: name.into(),
        kind: Some(CollectionKind::Smart),
        rule_json: Some(RULE.into()),
        ..NewCollection::default()
    }
}

#[test]
fn new_library_has_favorites_and_hidden() {
    let f = fx();
    let all = f.db.collections().unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].system_key, Some(SystemKey::Favorites));
    assert_eq!(all[1].system_key, Some(SystemKey::Hidden));
    assert_eq!(f.db.collection_by_name("@hidden").unwrap().id, all[1].id);
}

#[test]
fn create_rename_delete_and_undo() {
    let mut f = fx();
    let g = three_games(&mut f);
    let (c, undo) =
        f.db.create_collection(
            manual("RPG pendientes", vec![g[0].clone(), g[2].clone()]),
            200,
        )
        .unwrap();
    assert_eq!(c.members, vec![g[0].clone(), g[2].clone()]);
    // Undo a create removes it.
    f.db.undo_collection(undo).unwrap();
    assert!(matches!(
        f.db.collection(&c.id),
        Err(CollectionError::UnknownCollection)
    ));
    // The undo row is used once.
    assert!(matches!(
        f.db.undo_collection(undo),
        Err(CollectionError::UndoExpired)
    ));

    let (c, _) =
        f.db.create_collection(
            manual("RPG pendientes", vec![g[1].clone(), g[0].clone()]),
            210,
        )
        .unwrap();
    let (renamed, undo_rename) =
        f.db.update_collection(
            &c.id,
            CollectionPatch {
                name: Some("  Para terminar ".into()),
                ..CollectionPatch::default()
            },
            220,
        )
        .unwrap();
    assert_eq!(renamed.name, "Para terminar");
    f.db.undo_collection(undo_rename).unwrap();
    assert_eq!(f.db.collection(&c.id).unwrap().name, "RPG pendientes");

    let position = f.db.collection(&c.id).unwrap().position;
    let undo_delete = f.db.delete_collection(&c.id, 230).unwrap();
    assert!(f.db.collection(&c.id).is_err());
    f.db.undo_collection(undo_delete).unwrap();
    let back = f.db.collection(&c.id).unwrap();
    assert_eq!(back.name, "RPG pendientes");
    assert_eq!(back.members, vec![g[1].clone(), g[0].clone()]);
    assert_eq!(back.position, position);
}

#[test]
fn name_clash_ignores_case_and_unicode_form() {
    let mut f = fx();
    f.db.create_collection(manual("Pokémon", vec![]), 1)
        .unwrap();
    let nfd = "Poke\u{301}mon";
    assert!(matches!(
        f.db.create_collection(manual(nfd, vec![]), 2),
        Err(CollectionError::Exists)
    ));
    f.db.create_collection(manual("RPG", vec![]), 3).unwrap();
    assert!(matches!(
        f.db.create_collection(manual(" rpg ", vec![]), 4),
        Err(CollectionError::Exists)
    ));
    assert!(matches!(
        f.db.create_collection(manual("   ", vec![]), 5),
        Err(CollectionError::BadName)
    ));
    assert!(matches!(
        f.db.create_collection(manual(&"x".repeat(65), vec![]), 5),
        Err(CollectionError::BadName)
    ));
    assert!(matches!(
        f.db.create_collection(manual("a\u{7}b", vec![]), 5),
        Err(CollectionError::BadName)
    ));
    // 64 multi-byte characters are fine (counted in chars).
    f.db.create_collection(manual(&"é".repeat(64), vec![]), 6)
        .unwrap();
    // Found again by name in any case and form.
    assert_eq!(f.db.collection_by_name("pokémon").unwrap().name, "Pokémon");
    assert_eq!(f.db.collection_by_name(nfd).unwrap().name, "Pokémon");
}

#[test]
fn user_name_favorites_does_not_clash_with_system() {
    let mut f = fx();
    let (a, _) =
        f.db.create_collection(manual("favorites", vec![]), 1)
            .unwrap();
    let (b, _) =
        f.db.create_collection(manual("Favoritos", vec![]), 2)
            .unwrap();
    assert_ne!(a.id, b.id);
    assert_eq!(f.db.collection_by_name("favorites").unwrap().id, a.id);
    assert_eq!(
        f.db.collection_by_name("@favorites").unwrap().system_key,
        Some(SystemKey::Favorites)
    );
}

#[test]
fn system_collections_refuse_rename_delete_rule() {
    let mut f = fx();
    let fav = f.db.system_collection(SystemKey::Favorites).unwrap();
    assert!(matches!(
        f.db.update_collection(
            &fav.id,
            CollectionPatch {
                name: Some("Mine".into()),
                ..CollectionPatch::default()
            },
            1
        ),
        Err(CollectionError::SystemCollection)
    ));
    assert!(matches!(
        f.db.update_collection(
            &fav.id,
            CollectionPatch {
                rule_json: Some(RULE.into()),
                ..CollectionPatch::default()
            },
            1
        ),
        Err(CollectionError::SystemCollection)
    ));
    assert!(matches!(
        f.db.delete_collection(&fav.id, 1),
        Err(CollectionError::SystemCollection)
    ));
    assert!(matches!(
        f.db.convert_to_manual(&fav.id, &[], 1),
        Err(CollectionError::NotSmart)
    ));
    assert!(matches!(
        f.db.create_collection(
            NewCollection {
                name: "x".into(),
                kind: Some(CollectionKind::System),
                ..NewCollection::default()
            },
            1
        ),
        Err(CollectionError::SystemCollection)
    ));
}

#[test]
fn smart_refuses_members_and_manual_order() {
    let mut f = fx();
    let g = three_games(&mut f);
    let (c, _) = f.db.create_collection(smart("SNES"), 1).unwrap();
    assert_eq!(c.kind, CollectionKind::Smart);
    assert!(c.members.is_empty());
    assert!(matches!(
        f.db.add_members(&c.id, &g[..1], 2),
        Err(CollectionError::NotManual)
    ));
    assert!(matches!(
        f.db.order_members(&c.id, &g[..1], 2),
        Err(CollectionError::NotManual)
    ));
    assert!(matches!(
        f.db.update_collection(
            &c.id,
            CollectionPatch {
                sort: Some(CollectionSort {
                    field: SortField::Manual,
                    dir: SortDir::Asc
                }),
                ..CollectionPatch::default()
            },
            2
        ),
        Err(CollectionError::NotManual)
    ));
    assert!(matches!(
        f.db.create_collection(
            NewCollection {
                name: "bad".into(),
                kind: Some(CollectionKind::Smart),
                rule_json: Some("{\"v\":9,\"all\":[]}".into()),
                ..NewCollection::default()
            },
            1
        ),
        Err(CollectionError::BadRule(_))
    ));
    // A manual collection has no rule to edit.
    let (m, _) = f.db.create_collection(manual("M", vec![]), 3).unwrap();
    assert!(matches!(
        f.db.update_collection(
            &m.id,
            CollectionPatch {
                rule_json: Some(RULE.into()),
                ..CollectionPatch::default()
            },
            4
        ),
        Err(CollectionError::NotSmart)
    ));
}

#[test]
fn convert_to_manual_keeps_given_ids_and_drops_rule() {
    let mut f = fx();
    let g = three_games(&mut f);
    let (c, _) = f.db.create_collection(smart("SNES"), 1).unwrap();
    let undo =
        f.db.convert_to_manual(&c.id, &[g[1].clone(), g[0].clone()], 2)
            .unwrap();
    let after = f.db.collection(&c.id).unwrap();
    assert_eq!(after.kind, CollectionKind::Manual);
    assert_eq!(after.rule_json, None);
    assert_eq!(after.members, vec![g[1].clone(), g[0].clone()]);
    f.db.undo_collection(undo).unwrap();
    let back = f.db.collection(&c.id).unwrap();
    assert_eq!(back.kind, CollectionKind::Smart);
    assert!(back.rule_json.is_some());
    assert!(back.members.is_empty());
}

#[test]
fn order_members_sets_positions() {
    let mut f = fx();
    let g = three_games(&mut f);
    let (c, _) = f.db.create_collection(manual("M", g.clone()), 1).unwrap();
    assert_eq!(c.members, g);
    f.db.order_members(&c.id, &[g[2].clone(), g[0].clone()], 2)
        .unwrap();
    // Unlisted members keep their place after the listed ones.
    assert_eq!(
        f.db.collection(&c.id).unwrap().members,
        vec![g[2].clone(), g[0].clone(), g[1].clone()]
    );
    // New members go after.
    let fav = f.db.system_collection(SystemKey::Favorites).unwrap();
    f.db.add_members(&fav.id, &[g[1].clone()], 3).unwrap();
    f.db.add_members(&fav.id, &[g[0].clone(), g[1].clone()], 4)
        .unwrap();
    assert_eq!(
        f.db.collection(&fav.id).unwrap().members,
        vec![g[1].clone(), g[0].clone()]
    );
}

#[test]
fn undo_keeps_fifty() {
    let mut f = fx();
    let (c, first) = f.db.create_collection(manual("M", vec![]), 1).unwrap();
    for i in 0..60 {
        f.db.update_collection(
            &c.id,
            CollectionPatch {
                name: Some(format!("M{i}")),
                ..CollectionPatch::default()
            },
            2 + i,
        )
        .unwrap();
    }
    let n: i64 =
        f.db.conn()
            .query_row("SELECT count(*) FROM collection_undo", [], |r| r.get(0))
            .unwrap();
    assert_eq!(n, 50);
    assert!(matches!(
        f.db.undo_collection(first),
        Err(CollectionError::UndoExpired)
    ));
}

#[test]
fn members_survive_rename_and_rescan() {
    let mut f = fx();
    let r = f.card.join("R");
    write(&r, "SFC/Chrono.sfc", "chrono-bytes");
    let scan = |db: &LibraryDb| -> ScannedRoot {
        let layout = coverly_core::profiles::builtin_profiles()
            .into_iter()
            .find(|p| p.id == "coverly-library")
            .unwrap();
        let _ = db;
        snapshot::scan_root(
            &r,
            &layout,
            &coverly_core::systems::SystemDb::builtin(),
            &coverly_core::scan::ScanOptions::default(),
        )
    };
    let first = scan(&f.db);
    snapshot::sync(&mut f.db, &f.root, &first, 100).unwrap();
    let id = f.db.game_ids_by_path(&f.root).unwrap()["SFC/Chrono.sfc"]
        .0
        .clone();
    let (c, _) =
        f.db.create_collection(manual("Mine", vec![id.clone()]), 1)
            .unwrap();
    std::fs::rename(
        r.join("SFC/Chrono.sfc"),
        r.join("SFC/Chrono Trigger (USA).sfc"),
    )
    .unwrap();
    let second = scan(&f.db);
    snapshot::sync(&mut f.db, &f.root, &second, 200).unwrap();
    let c = f.db.collection(&c.id).unwrap();
    assert_eq!(c.members, vec![id.clone()]);
    let map = f.db.game_ids_by_path(&f.root).unwrap();
    assert_eq!(map["SFC/Chrono Trigger (USA).sfc"].0, id);
    let _ = &f.fake;
}

#[test]
fn removing_a_root_drops_its_members() {
    let mut f = fx();
    let g = three_games(&mut f);
    let (c, _) = f.db.create_collection(manual("M", g.clone()), 1).unwrap();
    assert_eq!(f.db.location_collection_count(&f.root).unwrap(), 1);
    f.db.conn()
        .execute("DELETE FROM roots WHERE id = ?1", [&f.root])
        .unwrap();
    assert!(f.db.collection(&c.id).unwrap().members.is_empty());
}

#[test]
fn pin_adds_and_unpin_removes_shelf() {
    let mut f = fx();
    let (c, _) = f.db.create_collection(manual("M", vec![]), 1).unwrap();
    let keys = |db: &LibraryDb| -> Vec<String> {
        db.shelves().unwrap().into_iter().map(|s| s.key).collect()
    };
    assert_eq!(
        keys(&f.db),
        vec!["continue", "recent", "favorites", "missing-cover"]
    );
    f.db.update_collection(
        &c.id,
        CollectionPatch {
            pinned: Some(true),
            ..CollectionPatch::default()
        },
        2,
    )
    .unwrap();
    assert_eq!(
        keys(&f.db),
        vec![
            "continue".to_string(),
            "recent".into(),
            "favorites".into(),
            "missing-cover".into(),
            format!("c:{}", c.id)
        ]
    );
    f.db.update_collection(
        &c.id,
        CollectionPatch {
            pinned: Some(false),
            ..CollectionPatch::default()
        },
        3,
    )
    .unwrap();
    assert_eq!(
        keys(&f.db),
        vec!["continue", "recent", "favorites", "missing-cover"]
    );
}

#[test]
fn pinned_before_first_showcase_keeps_builtins_first() {
    let mut f = fx();
    let (c, _) = f.db.create_collection(manual("M", vec![]), 1).unwrap();
    f.db.update_collection(
        &c.id,
        CollectionPatch {
            pinned: Some(true),
            ..CollectionPatch::default()
        },
        2,
    )
    .unwrap();
    let keys: Vec<String> = f.db.shelves().unwrap().into_iter().map(|s| s.key).collect();
    assert_eq!(
        keys[..4],
        ["continue", "recent", "favorites", "missing-cover"]
    );
    assert_eq!(keys[4], format!("c:{}", c.id));
}

#[test]
fn unknown_game_is_refused() {
    let mut f = fx();
    assert!(matches!(
        f.db.create_collection(manual("M", vec!["nope".into()]), 1),
        Err(CollectionError::UnknownGame(id)) if id == "nope"
    ));
    let (c, _) = f.db.create_collection(manual("M", vec![]), 1).unwrap();
    assert!(matches!(
        f.db.add_members(&c.id, &["nope".into()], 2),
        Err(CollectionError::UnknownGame(_))
    ));
}

#[test]
fn offline_location_refuses_membership_check() {
    let mut f = fx();
    let g = three_games(&mut f);
    f.db.check_games_online(&g, &f.fake).unwrap();
    f.fake.unmount(&f.card);
    match f.db.check_games_online(&g[..1], &f.fake) {
        Err(CollectionError::LocationOffline(label)) => assert!(!label.is_empty()),
        other => panic!("{other:?}"),
    }
}

// ---- Vitrina shelves (Task 6) ----

fn shelf(key: &str, field: SortField, dir: SortDir) -> ShelfRow {
    ShelfRow {
        key: key.into(),
        collection_id: None,
        sort: CollectionSort { field, dir },
        position: 0,
    }
}

#[test]
fn default_shelves_seeded_once() {
    let mut f = fx();
    let s = f.db.shelves().unwrap();
    assert_eq!(s.len(), 4);
    // «Seguir jugando» first (tanda C C18), then «Añadidos recientemente»
    // as before.
    assert_eq!(s[0].key, "continue");
    assert_eq!(s[0].sort.field, SortField::LastPlayed);
    assert_eq!(s[1].key, "recent");
    assert_eq!(s[1].sort.field, SortField::Added);
    assert_eq!(s[1].sort.dir, SortDir::Desc);
    // Removing every shelf is respected: nothing comes back by itself.
    f.db.set_shelves(&[], 1).unwrap();
    assert!(f.db.shelves().unwrap().is_empty());
}

#[test]
fn set_shelves_reorders_and_unpins_removed() {
    let mut f = fx();
    let (c, _) = f.db.create_collection(manual("M", vec![]), 1).unwrap();
    let (d, _) = f.db.create_collection(manual("N", vec![]), 1).unwrap();
    // Adding a collection's shelf pins it.
    f.db.set_shelves(
        &[
            shelf(&format!("c:{}", c.id), SortField::Manual, SortDir::Asc),
            shelf("favorites", SortField::Name, SortDir::Desc),
            shelf(&format!("c:{}", d.id), SortField::Name, SortDir::Asc),
        ],
        2,
    )
    .unwrap();
    assert!(f.db.collection(&c.id).unwrap().pinned);
    let s = f.db.shelves().unwrap();
    assert_eq!(s[0].collection_id.as_deref(), Some(c.id.as_str()));
    assert_eq!(s[1].key, "favorites");
    assert_eq!(s[1].sort.dir, SortDir::Desc);
    f.db.set_shelves(&[shelf("favorites", SortField::Name, SortDir::Asc)], 3)
        .unwrap();
    assert!(!f.db.collection(&c.id).unwrap().pinned);
    assert!(!f.db.collection(&d.id).unwrap().pinned);
}

#[test]
fn bad_shelf_key_refused() {
    let mut f = fx();
    for key in ["nope", "c:missing", "c:"] {
        assert!(
            matches!(
                f.db.set_shelves(&[shelf(key, SortField::Name, SortDir::Asc)], 1),
                Err(CollectionError::BadShelf)
            ),
            "{key}"
        );
    }
    let fav = f.db.system_collection(SystemKey::Favorites).unwrap();
    assert!(matches!(
        f.db.set_shelves(
            &[shelf(
                &format!("c:{}", fav.id),
                SortField::Name,
                SortDir::Asc
            )],
            1
        ),
        Err(CollectionError::BadShelf)
    ));
    assert!(matches!(
        f.db.set_shelves(
            &[
                shelf("recent", SortField::Name, SortDir::Asc),
                shelf("recent", SortField::Name, SortDir::Asc)
            ],
            1
        ),
        Err(CollectionError::BadShelf)
    ));
}

#[test]
fn manual_sort_only_for_manual_collection_shelf() {
    let mut f = fx();
    let (s, _) = f.db.create_collection(smart("S"), 1).unwrap();
    assert!(matches!(
        f.db.set_shelves(
            &[shelf(
                &format!("c:{}", s.id),
                SortField::Manual,
                SortDir::Asc
            )],
            1
        ),
        Err(CollectionError::BadShelf)
    ));
    assert!(matches!(
        f.db.set_shelves(&[shelf("recent", SortField::Manual, SortDir::Asc)], 1),
        Err(CollectionError::BadShelf)
    ));
}

#[test]
fn undo_restores_shelves() {
    let mut f = fx();
    let (c, _) = f.db.create_collection(manual("M", vec![]), 1).unwrap();
    f.db.update_collection(
        &c.id,
        CollectionPatch {
            pinned: Some(true),
            ..CollectionPatch::default()
        },
        2,
    )
    .unwrap();
    let before = f.db.shelves().unwrap();
    let undo = f.db.set_shelves(&[], 3).unwrap();
    assert!(!f.db.collection(&c.id).unwrap().pinned);
    f.db.undo_collection(undo).unwrap();
    assert_eq!(f.db.shelves().unwrap(), before);
    assert!(f.db.collection(&c.id).unwrap().pinned);
}

fn added_dates(f: &Fx, id: &str) -> Vec<(String, i64)> {
    let mut st =
        f.db.conn()
            .prepare(
                "SELECT game_id, added_at FROM collection_members WHERE collection_id = ?1
             ORDER BY game_id",
            )
            .unwrap();
    st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn rename_and_undo_keep_when_members_were_added() {
    let mut f = fx();
    let g = three_games(&mut f);
    let (c, _) =
        f.db.create_collection(manual("RPG", vec![g[0].clone()]), 100)
            .unwrap();
    f.db.add_members(&c.id, std::slice::from_ref(&g[1]), 150)
        .unwrap();
    let dates = added_dates(&f, &c.id);
    let mut when: Vec<i64> = dates.iter().map(|d| d.1).collect();
    when.sort_unstable();
    assert_eq!(when, vec![100, 150]);
    // A rename rewrites the row but not when its games joined.
    let (_, undo_rename) =
        f.db.update_collection(
            &c.id,
            CollectionPatch {
                name: Some("Otro".into()),
                ..CollectionPatch::default()
            },
            300,
        )
        .unwrap();
    assert_eq!(added_dates(&f, &c.id), dates);
    f.db.undo_collection(undo_rename).unwrap();
    assert_eq!(added_dates(&f, &c.id), dates);
    // Undoing a removal and a delete gives back the original dates.
    let undo_remove =
        f.db.remove_members(&c.id, std::slice::from_ref(&g[0]), 400)
            .unwrap();
    f.db.undo_collection(undo_remove).unwrap();
    assert_eq!(added_dates(&f, &c.id), dates);
    let undo_delete = f.db.delete_collection(&c.id, 500).unwrap();
    f.db.undo_collection(undo_delete).unwrap();
    assert_eq!(added_dates(&f, &c.id), dates);
}

// ---- «Seguir jugando» (tanda C Task 10) ----

#[test]
fn continue_shelf_seeded_first_for_new_library() {
    let mut f = fx();
    assert!(!f.db.ensure_continue_shelf(1).unwrap());
    let s = f.db.shelves().unwrap();
    assert_eq!(s[0].key, "continue");
    assert_eq!(s[0].sort.dir, SortDir::Desc);
}

/// A library whose Vitrina was seeded by a 3.3 build: three shelves, no
/// meta key for «Seguir jugando».
fn old_showcase(f: &mut Fx) {
    f.db.shelves().unwrap();
    f.db.conn()
        .execute_batch(
            "DELETE FROM showcase_shelves WHERE key = 'continue';
             UPDATE showcase_shelves SET position = position - 1;
             DELETE FROM meta WHERE key = 'continue_shelf_added_at';",
        )
        .unwrap();
}

#[test]
fn continue_shelf_added_once_to_existing() {
    let mut f = fx();
    old_showcase(&mut f);
    let (c, _) = f.db.create_collection(manual("M", vec![]), 1).unwrap();
    f.db.update_collection(
        &c.id,
        CollectionPatch {
            pinned: Some(true),
            ..CollectionPatch::default()
        },
        2,
    )
    .unwrap();
    let keys = |db: &LibraryDb| -> Vec<String> {
        db.shelves().unwrap().into_iter().map(|s| s.key).collect()
    };
    assert_eq!(keys(&f.db)[0], "recent");
    assert!(f.db.ensure_continue_shelf(5).unwrap());
    let k = keys(&f.db);
    assert_eq!(k[..4], ["continue", "recent", "favorites", "missing-cover"]);
    assert_eq!(k[4], format!("c:{}", c.id));
    assert!(!f.db.ensure_continue_shelf(6).unwrap());
    // Removed by the person: never re-added.
    let rest: Vec<ShelfRow> = f.db.shelves().unwrap().into_iter().skip(1).collect();
    f.db.set_shelves(&rest, 7).unwrap();
    assert!(!f.db.ensure_continue_shelf(8).unwrap());
    assert!(!keys(&f.db).contains(&"continue".to_string()));
}

#[test]
fn continue_shelf_refuses_manual_sort() {
    let mut f = fx();
    assert!(matches!(
        f.db.set_shelves(&[shelf("continue", SortField::Manual, SortDir::Asc)], 1),
        Err(CollectionError::BadShelf)
    ));
    f.db.set_shelves(
        &[shelf("continue", SortField::LastPlayed, SortDir::Desc)],
        2,
    )
    .unwrap();
}

#[test]
fn recent_shelf_unchanged() {
    let mut f = fx();
    let s = f.db.shelves().unwrap();
    let recent = s.iter().position(|r| r.key == "recent").unwrap();
    let favorites = s.iter().position(|r| r.key == "favorites").unwrap();
    assert!(recent < favorites);
    assert_eq!(s[recent].sort.field, SortField::Added);
    assert_eq!(s[recent].sort.dir, SortDir::Desc);
    let _ = f.db.ensure_continue_shelf(1).unwrap();
    let s = f.db.shelves().unwrap();
    assert_eq!(s[1].key, "recent");
}
