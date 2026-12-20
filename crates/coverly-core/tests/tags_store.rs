//! Free tags per game (tanda C spec C1–C4, C13): create, rename, delete and
//! undo; names that fold case and Unicode form; bulk changes; limits;
//! offline games; tags that survive a rename and a rescan.

mod library_fx;

use coverly_core::library::tags::{TagError, MAX_TAGS_PER_GAME};
use library_fx::{fx, ids, rescan, three_games, write_file};

fn names(f: &library_fx::Fx, game: &str) -> Vec<String> {
    f.db.tags_of(game)
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect()
}

#[test]
fn create_list_rename_delete_and_undo() {
    let mut f = fx();
    let g = three_games(&mut f);
    let (t, u1) = f.db.create_tag("Difícil", 1).unwrap();
    assert!(u1 > 0);
    assert_eq!(f.db.tags().unwrap().len(), 1);
    let (_, u2) =
        f.db.tag_games(&g[..2], &["Difícil".into()], &[], &f.fake, 2)
            .unwrap();
    assert_eq!(names(&f, &g[0]), vec!["Difícil"]);
    let u3 = f.db.rename_tag(&t.id, "Duro", 3).unwrap();
    assert_eq!(names(&f, &g[1]), vec!["Duro"]);
    let u4 = f.db.delete_tag(&t.id, 4).unwrap();
    assert!(f.db.tags().unwrap().is_empty());
    assert!(names(&f, &g[0]).is_empty());
    // Undo the delete: the tag and its members come back.
    assert_eq!(f.db.undo_tag(u4).unwrap(), 0);
    assert_eq!(names(&f, &g[0]), vec!["Duro"]);
    assert_eq!(names(&f, &g[1]), vec!["Duro"]);
    // Undo the rename.
    f.db.undo_tag(u3).unwrap();
    assert_eq!(f.db.tag(&t.id).unwrap().name, "Difícil");
    // Undo the membership change.
    f.db.undo_tag(u2).unwrap();
    assert!(names(&f, &g[0]).is_empty());
    assert_eq!(f.db.tags().unwrap().len(), 1);
    // Undo the create.
    f.db.undo_tag(u1).unwrap();
    assert!(f.db.tags().unwrap().is_empty());
    // A row is used once.
    assert!(matches!(f.db.undo_tag(u1), Err(TagError::UndoExpired)));
}

#[test]
fn tag_names_fold_case_and_unicode() {
    let mut f = fx();
    let (a, _) = f.db.create_tag("Difícil", 1).unwrap();
    let (again, undo) = f.db.create_tag("difícil", 2).unwrap();
    assert_eq!(again.id, a.id);
    assert_eq!(again.name, "Difícil");
    assert_eq!(undo, 0);
    // NFD «Pokémon» is the NFC one.
    let (p, _) = f.db.create_tag("Pokémon", 3).unwrap();
    let nfd = "Poke\u{301}mon";
    let (p2, _) = f.db.create_tag(nfd, 4).unwrap();
    assert_eq!(p.id, p2.id);
    assert_eq!(f.db.tag_by_name(nfd).unwrap().unwrap().id, p.id);
    // A change of case of the same tag is allowed.
    f.db.rename_tag(&a.id, "DIFÍCIL", 5).unwrap();
    assert_eq!(f.db.tag(&a.id).unwrap().name, "DIFÍCIL");
    // Renaming onto another tag is refused (Q-C1).
    assert!(matches!(
        f.db.rename_tag(&a.id, "pokémon", 6),
        Err(TagError::Exists)
    ));
    assert_eq!(f.db.tags().unwrap().len(), 2);
}

#[test]
fn bad_names() {
    let mut f = fx();
    for bad in ["", "   ", &"x".repeat(41), "a\u{7}b", "tab\there"] {
        let e = f.db.create_tag(bad, 1).unwrap_err();
        assert_eq!(e.code(), "bad-tag-name", "{bad:?}");
    }
    // Forty characters (counted in chars, not bytes) are fine.
    f.db.create_tag(&"é".repeat(40), 1).unwrap();
}

#[test]
fn bulk_add_creates_missing_names_and_removes_by_id() {
    let mut f = fx();
    let g = three_games(&mut f);
    let (old, _) = f.db.create_tag("Viejo", 1).unwrap();
    f.db.tag_games(&g, &["Viejo".into()], &[], &f.fake, 2)
        .unwrap();
    let (added, _) =
        f.db.tag_games(
            &g[..2],
            &["Con Ana".into(), "con ana".into(), "Retro".into()],
            std::slice::from_ref(&old.id),
            &f.fake,
            3,
        )
        .unwrap();
    assert_eq!(added.len(), 2);
    assert_eq!(names(&f, &g[0]), vec!["Con Ana", "Retro"]);
    assert_eq!(names(&f, &g[2]), vec!["Viejo"]);
    let map = f.db.game_tags().unwrap();
    assert_eq!(map[&g[1]].len(), 2);
    assert_eq!(f.db.tag_counts().unwrap()[&old.id], 1);
    // Removing an unknown tag id is refused.
    assert!(matches!(
        f.db.tag_games(&g, &[], &["nope".into()], &f.fake, 4),
        Err(TagError::Unknown)
    ));
}

#[test]
fn thirty_three_tags_refused() {
    let mut f = fx();
    let g = three_games(&mut f);
    let many: Vec<String> = (0..MAX_TAGS_PER_GAME).map(|i| format!("t{i}")).collect();
    f.db.tag_games(&g[..1], &many, &[], &f.fake, 1).unwrap();
    let before = f.db.tags().unwrap().len();
    let e =
        f.db.tag_games(&g[..1], &["one more".into()], &[], &f.fake, 2)
            .unwrap_err();
    assert_eq!(e.code(), "too-many-tags");
    assert_eq!(f.db.tags().unwrap().len(), before);
    // An existing tag on the game is no change.
    f.db.tag_games(&g[..1], &["t0".into()], &[], &f.fake, 3)
        .unwrap();
}

#[test]
fn offline_game_refused() {
    let mut f = fx();
    let g = three_games(&mut f);
    f.fake.unmount(&f.card);
    match f.db.tag_games(&g[..1], &["X".into()], &[], &f.fake, 1) {
        Err(TagError::LocationOffline(v)) => assert!(!v.is_empty()),
        other => panic!("{other:?}"),
    }
    assert!(f.db.tags().unwrap().is_empty());
}

#[test]
fn undo_keeps_fifty() {
    let mut f = fx();
    let first = f.db.create_tag("t0", 1).unwrap().1;
    for i in 1..=50 {
        f.db.create_tag(&format!("t{i}"), 1).unwrap();
    }
    assert!(matches!(f.db.undo_tag(first), Err(TagError::UndoExpired)));
    let n: i64 =
        f.db.conn()
            .query_row("SELECT count(*) FROM tag_undo", [], |r| r.get(0))
            .unwrap();
    assert_eq!(n, 50);
}

#[test]
fn undo_skips_deleted_games() {
    let mut f = fx();
    let g = three_games(&mut f);
    let (t, _) = f.db.create_tag("A", 1).unwrap();
    f.db.tag_games(&g[..2], &["A".into()], &[], &f.fake, 2)
        .unwrap();
    let u = f.db.delete_tag(&t.id, 3).unwrap();
    f.db.conn()
        .execute("DELETE FROM games WHERE id = ?1", [&g[0]])
        .unwrap();
    assert_eq!(f.db.undo_tag(u).unwrap(), 1);
    assert_eq!(names(&f, &g[1]), vec!["A"]);
}

#[test]
fn tags_survive_rename_and_rescan() {
    let mut f = fx();
    let r = f.card.join("R");
    write_file(&r, "SFC/Chrono.sfc", "chrono-bytes");
    rescan(&mut f, 100);
    let id = ids(&f, &["SFC/Chrono.sfc"]).remove(0);
    f.db.tag_games(
        std::slice::from_ref(&id),
        &["Difícil".into()],
        &[],
        &f.fake,
        1,
    )
    .unwrap();
    std::fs::rename(
        r.join("SFC/Chrono.sfc"),
        r.join("SFC/Chrono Trigger (USA).sfc"),
    )
    .unwrap();
    rescan(&mut f, 200);
    assert_eq!(ids(&f, &["SFC/Chrono Trigger (USA).sfc"])[0], id);
    assert_eq!(names(&f, &id), vec!["Difícil"]);
}

#[test]
fn location_removal_cascades() {
    let mut f = fx();
    let g = three_games(&mut f);
    f.db.tag_games(&g, &["A".into()], &[], &f.fake, 1).unwrap();
    f.db.conn()
        .execute("DELETE FROM roots WHERE id = ?1", [&f.root])
        .unwrap();
    assert!(f.db.game_tags().unwrap().is_empty());
    // The tag itself stays in the library.
    assert_eq!(f.db.tags().unwrap().len(), 1);
}
