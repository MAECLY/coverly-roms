//! What goes on a device (devices spec V21 to V23, V48).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::sync::atomic::Ordering;

use coverly_core::consoles::testing::nsp;
use coverly_core::devices::choice::{
    item_goes, load_rules, resolve, set_item, set_rule, set_system_goes, set_system_rule, take_all,
    ChoicePart, From, GameAnswer, Goes, Picked, Resolved, Rules, Take,
};
use coverly_core::devices::gather::Again;
use coverly_core::devices::identity::Answers;
use coverly_core::devices::kept::store_read;
use coverly_core::devices::pairs::pair_by_hand;
use coverly_core::devices::read::read_storage;
use coverly_core::devices::store::DevicePatch;
use coverly_core::devices::view::{
    outcome, pick_filter, DeviceRow, RowsQuery, Shown, Status, Tally, Todo, Will,
};
use coverly_core::devices::{Device, DeviceError};
use coverly_core::library::snapshot::GameKind;
use devices_fx::{copy_tree, noise, put, tree, T};
use pair::{all, pick_games, Pair};

/// Three games in the library, a new card with nothing on it.
fn empty_card() -> (Pair, Device, Vec<String>) {
    let mut p = Pair::new(&[
        ("gba/A.gba", &noise(500)),
        ("gba/B.gba", &noise(600)),
        ("snes/C.sfc", &noise(700)),
    ]);
    let d = p.compared("console");
    let ids = library_fx::ids(&p.f, &["gba/A.gba", "gba/B.gba", "snes/C.sfc"]);
    (p, d, ids)
}

/// Of the games of [`empty_card`].
const SYSTEMS: [&str; 3] = ["gba", "gba", "snes"];

fn part(key: &str) -> ChoicePart {
    ChoicePart::parse(key).unwrap()
}

fn parts(said: &[(&str, Take)]) -> GameAnswer {
    GameAnswer {
        parts: said.iter().map(|(p, t)| (part(p), *t)).collect(),
        ..GameAnswer::default()
    }
}

fn count(p: &Pair, table: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {table}");
    p.f.db.conn().query_row(&sql, [], |r| r.get(0)).unwrap()
}

fn rules(p: &Pair, d: &Device) -> Rules {
    load_rules(&p.f.db, &d.id).unwrap()
}

#[test]
fn which_games_go() {
    let (mut p, d, ids) = empty_card();
    let demo = GameKind::Demo;
    let goes = |p: &Pair, i: usize, kind| rules(p, &d).goes(SYSTEMS[i], &ids[i], kind, false);
    let base = GameKind::Base;
    assert_eq!(goes(&p, 0, base), Goes::No);
    pick_games(&mut p.f.db, &d.id, &ids[..1], true, &GameAnswer::default()).unwrap();
    assert_eq!(goes(&p, 0, base), Goes::Picked);
    assert_eq!(goes(&p, 0, demo), Goes::Picked);
    assert_eq!(goes(&p, 1, base), Goes::No);
    take_all(&mut p.f.db, &d.id, true).unwrap();
    for (kind, want) in [
        (base, Goes::Everything),
        (GameKind::Folder, Goes::Everything),
        (demo, Goes::No),
        (GameKind::Unknown, Goes::No),
    ] {
        assert_eq!(goes(&p, 1, kind), want);
    }
    pick_games(
        &mut p.f.db,
        &d.id,
        &ids[1..2],
        false,
        &GameAnswer::default(),
    )
    .unwrap();
    assert_eq!(goes(&p, 1, base), Goes::Refused);
    take_all(&mut p.f.db, &d.id, false).unwrap();
    assert_eq!(goes(&p, 1, base), Goes::Refused);
    let nobody = take_all(&mut p.f.db, "nobody", true);
    assert!(matches!(nobody, Err(DeviceError::NotFound)));
}

#[test]
fn a_system_answers_between_the_device_and_the_game() {
    let (mut p, d, ids) = empty_card();
    let (db, dlc) = (&mut p.f.db, part("dlc"));
    set_system_rule(db, &d.id, "gba", &dlc, Some(Take::No)).unwrap();
    set_rule(db, &d.id, Some(&ids[1]), &dlc, Some(Take::All)).unwrap();
    let of = |p: &Pair, i: usize| {
        let r = resolve(&rules(p, &d), SYSTEMS[i], &ids[i], &dlc);
        (r.take, r.from)
    };
    assert_eq!(of(&p, 0), (Take::No, From::System));
    assert_eq!(of(&p, 1), (Take::All, From::Game));
    assert_eq!(of(&p, 2), (Take::All, From::Normal));
    // The device changes, and the system keeps what was said of it.
    set_rule(&mut p.f.db, &d.id, None, &dlc, Some(Take::No)).unwrap();
    set_rule(&mut p.f.db, &d.id, None, &dlc, None).unwrap();
    assert_eq!(of(&p, 0), (Take::No, From::System));
    // What the device says already is no answer of the system, and going back
    // deletes it.
    let updates = part("updates");
    let db = &mut p.f.db;
    set_system_rule(db, &d.id, "gba", &updates, Some(Take::Latest)).unwrap();
    set_system_rule(db, &d.id, "gba", &dlc, None).unwrap();
    assert_eq!(of(&p, 0), (Take::All, From::Normal));
    assert_eq!(count(&p, "device_rules"), 1, "only the game's");
    let bad = set_system_rule(&mut p.f.db, &d.id, "gba", &dlc, Some(Take::Latest));
    assert!(matches!(bad, Err(DeviceError::BadChoice)));
}

#[test]
fn a_system_that_does_not_go() {
    let (mut p, d, ids) = empty_card();
    let goes = |p: &Pair, i: usize| rules(p, &d).goes(SYSTEMS[i], &ids[i], GameKind::Base, false);
    let no = GameAnswer::default();
    take_all(&mut p.f.db, &d.id, true).unwrap();
    set_system_goes(&mut p.f.db, &d.id, "gba", false).unwrap();
    set_system_goes(&mut p.f.db, &d.id, "gba", false).unwrap();
    assert_eq!(goes(&p, 0), Goes::SystemNo);
    assert_eq!(goes(&p, 2), Goes::Everything);
    // One that was chosen goes, and one that is there stays as it is.
    pick_games(&mut p.f.db, &d.id, &ids[..1], true, &no).unwrap();
    assert_eq!(goes(&p, 0), Goes::Picked);
    // No longer taking it says no by itself too: it does not come back
    // with its system.
    let out = pick_games(&mut p.f.db, &d.id, &ids[..2], false, &no).unwrap();
    assert_eq!(out.games, 1, "the other one did not go");
    set_system_goes(&mut p.f.db, &d.id, "gba", true).unwrap();
    assert_eq!([goes(&p, 0), goes(&p, 1)], [Goes::Refused; 2]);
    assert_eq!(count(&p, "device_rules"), 0);
    let nobody = set_system_goes(&mut p.f.db, "nobody", "gba", false);
    assert!(matches!(nobody, Err(DeviceError::NotFound)));
}

#[test]
fn a_system_is_kept_by_its_own_id() {
    let (mut p, d, ids) = empty_card();
    take_all(&mut p.f.db, &d.id, true).unwrap();
    let (db, dlc) = (&mut p.f.db, part("dlc"));
    set_system_goes(db, &d.id, " GBA", false).unwrap();
    set_system_rule(db, &d.id, "Gba", &dlc, Some(Take::No)).unwrap();
    let now = rules(&p, &d);
    assert_eq!(now.systems().into_iter().collect::<Vec<_>>(), ["gba"]);
    let goes = now.goes("gba", &ids[0], GameKind::Base, false);
    assert_eq!(goes, Goes::SystemNo);
    // One that nobody knows is not kept.
    let db = &mut p.f.db;
    let bad = set_system_goes(db, &d.id, "nope", false);
    assert!(matches!(bad, Err(DeviceError::BadChoice)));
    let bad = set_system_rule(db, &d.id, "nope", &dlc, Some(Take::No));
    assert!(matches!(bad, Err(DeviceError::BadChoice)));
    set_system_goes(db, &d.id, "GBA", true).unwrap();
    set_system_rule(db, &d.id, "GBA", &dlc, None).unwrap();
    assert_eq!(count(&p, "device_rules"), 0);
}

#[test]
fn a_no_that_only_counts_when_its_system_goes_is_told() {
    let (mut p, d, ids) = empty_card();
    let no = GameAnswer::default();
    take_all(&mut p.f.db, &d.id, true).unwrap();
    set_system_goes(&mut p.f.db, &d.id, "gba", false).unwrap();
    let out = pick_games(&mut p.f.db, &d.id, &ids, false, &no).unwrap();
    assert_eq!((out.games, out.refused), (1, 2));
    // Said again, it changes nothing.
    let out = pick_games(&mut p.f.db, &d.id, &ids, false, &no).unwrap();
    assert_eq!((out.games, out.refused), (0, 0));
}

#[test]
fn the_table_follows_a_system_that_does_not_go() {
    let (mut p, d, _) = empty_card();
    take_all(&mut p.f.db, &d.id, true).unwrap();
    let before = p.rows(&d).space.games;
    set_system_goes(&mut p.f.db, &d.id, "gba", false).unwrap();
    let now = p.rows(&d);
    let gone: Vec<_> = (now.rows.iter())
        .filter(|r| r.system_id == "gba")
        .map(|r| (r.goes, r.will))
        .collect();
    assert_eq!(gone, [(Goes::SystemNo, Will::Nothing); 2]);
    assert_eq!((before, now.space.games, now.to_copy), (3, 1, 1));
}

#[test]
fn what_goes_with_each() {
    let (mut p, d, ids) = empty_card();
    let normal = |take| Resolved {
        take,
        from: From::Normal,
    };
    for (key, take) in [
        ("updates", Take::Latest),
        ("dlc", Take::All),
        ("art", Take::All),
        ("demo", Take::No),
        ("mods", Take::No),
        ("cheats", Take::No),
        ("extras:soundtrack", Take::No),
        ("extras:user:Mapas", Take::No),
    ] {
        let got = resolve(&rules(&p, &d), "gba", &ids[0], &part(key));
        assert_eq!(got, normal(take), "{key}");
        assert_eq!(part(key).key(), key);
    }
    assert_eq!(ChoicePart::parse("saves"), None);
    assert_eq!(ChoicePart::parse("extras:"), None);

    set_rule(&mut p.f.db, &d.id, None, &part("dlc"), Some(Take::No)).unwrap();
    set_rule(
        &mut p.f.db,
        &d.id,
        Some(&ids[0]),
        &part("dlc"),
        Some(Take::All),
    )
    .unwrap();
    set_rule(
        &mut p.f.db,
        &d.id,
        Some(&ids[1]),
        &part("updates"),
        Some(Take::All),
    )
    .unwrap();
    let r = rules(&p, &d);
    let of = |i: usize, key| {
        let got = resolve(&r, "gba", &ids[i], &part(key));
        (got.take, got.from)
    };
    assert_eq!(of(0, "dlc"), (Take::All, From::Game));
    assert_eq!(of(1, "dlc"), (Take::No, From::Device));
    assert_eq!(of(1, "updates"), (Take::All, From::Game));
    assert_eq!(of(0, "updates"), (Take::Latest, From::Normal));

    let updates = part("updates");
    let old = |r: &Rules, i: usize| item_goes(r, "gba", &ids[i], &updates, "Updates/1.nsp", false);
    assert!(!old(&r, 0) && old(&r, 1));
    set_item(&mut p.f.db, &d.id, &ids[0], "Updates/1.nsp", Some(true)).unwrap();
    set_item(&mut p.f.db, &d.id, &ids[1], "Updates/1.nsp", Some(false)).unwrap();
    let r = rules(&p, &d);
    assert!(old(&r, 0) && !old(&r, 1));
    // The same name in other letters is the same item.
    set_item(&mut p.f.db, &d.id, &ids[0], "updates/1.NSP", None).unwrap();
    assert!(!old(&rules(&p, &d), 0));
    let odd = set_rule(&mut p.f.db, &d.id, None, &part("dlc"), Some(Take::Latest));
    assert!(matches!(odd, Err(DeviceError::BadChoice)));
}

/// The three levels, against the slow simple way: every row, one by one.
#[test]
fn random_rules_match_a_slow_simple_version() {
    let (p, d, ids) = empty_card();
    let systems = ["gba", "gba", "snes"];
    let keys = ["updates", "dlc", "art", "mods"];
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut next = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        usize::try_from(x % n as u64).unwrap()
    };
    for round in 0..900 {
        let conn = p.f.db.conn();
        conn.execute("DELETE FROM device_rules", []).unwrap();
        // (system, game, part, take)
        let mut rows: Vec<(Option<&str>, Option<&str>, &str, i64)> = Vec::new();
        for _ in 0..next(14) {
            let (system, game) = match next(3) {
                0 => (None, None),
                1 => (Some(["gba", "snes"][next(2)]), None),
                _ => (None, Some(ids[next(3)].as_str())),
            };
            let key = keys[next(4)];
            let most = if key == "updates" { 3 } else { 2 };
            let take = i64::try_from(next(most)).unwrap();
            if !rows.iter().any(|r| (r.0, r.1, r.2) == (system, game, key)) {
                rows.push((system, game, key, take));
            }
        }
        for (system, game, key, take) in &rows {
            conn.execute(
                "INSERT INTO device_rules (device_id, system_id, game_id, part, take)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![d.id, system, game, key, take],
            )
            .unwrap();
        }
        let r = rules(&p, &d);
        for (i, game) in ids.iter().enumerate() {
            for key in keys {
                let find = |s: Option<&str>, g: Option<&str>| {
                    rows.iter().find(|r| (r.0, r.1, r.2) == (s, g, key))
                };
                let slow = if let Some(row) = find(None, Some(game)) {
                    (Some(row.3), From::Game)
                } else if let Some(row) = find(Some(systems[i]), None) {
                    (Some(row.3), From::System)
                } else if let Some(row) = find(None, None) {
                    (Some(row.3), From::Device)
                } else {
                    (None, From::Normal)
                };
                let take = match (key, slow.0) {
                    (_, Some(0)) | ("mods", None) => Take::No,
                    ("updates", Some(1) | None) => Take::Latest,
                    _ => Take::All,
                };
                let got = resolve(&r, systems[i], game, &part(key));
                assert_eq!(
                    (got.take, got.from),
                    (take, slow.1),
                    "{round} {key} {rows:?}"
                );
            }
        }
    }
}

#[test]
fn an_answer_equal_to_the_normal_stores_nothing() {
    let (mut p, d, ids) = empty_card();
    let same = parts(&[
        ("updates", Take::Latest),
        ("dlc", Take::All),
        ("art", Take::All),
    ]);
    pick_games(&mut p.f.db, &d.id, &ids, true, &same).unwrap();
    assert_eq!(
        (count(&p, "device_picks"), count(&p, "device_rules")),
        (3, 0)
    );
    let other = parts(&[("updates", Take::All), ("dlc", Take::All)]);
    pick_games(&mut p.f.db, &d.id, &ids, true, &other).unwrap();
    assert_eq!(count(&p, "device_rules"), 3);
    // The normal of this device, not the one of the start.
    set_rule(&mut p.f.db, &d.id, None, &part("art"), Some(Take::No)).unwrap();
    let art = parts(&[("art", Take::No)]);
    pick_games(&mut p.f.db, &d.id, &ids[..1], true, &art).unwrap();
    assert_eq!(count(&p, "device_rules"), 4);
}

#[test]
fn going_back_to_inherited_deletes_the_row() {
    let (mut p, d, ids) = empty_card();
    let game = Some(ids[0].as_str());
    set_rule(&mut p.f.db, &d.id, game, &part("dlc"), Some(Take::No)).unwrap();
    assert_eq!(count(&p, "device_rules"), 1);
    set_rule(&mut p.f.db, &d.id, game, &part("dlc"), None).unwrap();
    assert_eq!(count(&p, "device_rules"), 0);
    set_rule(&mut p.f.db, &d.id, game, &part("dlc"), Some(Take::No)).unwrap();
    set_rule(&mut p.f.db, &d.id, game, &part("dlc"), Some(Take::All)).unwrap();
    assert_eq!(count(&p, "device_rules"), 0);
}

#[test]
fn an_answer_for_many_leaves_the_ones_with_their_own() {
    let (mut p, d, ids) = empty_card();
    pick_games(
        &mut p.f.db,
        &d.id,
        &ids[..1],
        true,
        &parts(&[("dlc", Take::No)]),
    )
    .unwrap();
    set_item(&mut p.f.db, &d.id, &ids[1], "DLC/x.nsp", Some(false)).unwrap();
    let mut all = parts(&[("dlc", Take::All), ("updates", Take::No)]);
    let got = pick_games(&mut p.f.db, &d.id, &ids, true, &all).unwrap();
    assert_eq!((got.games, got.kept_own), (3, 2));
    let of = |p: &Pair, i: usize, key| resolve(&rules(p, &d), "gba", &ids[i], &part(key)).take;
    assert_eq!(
        (of(&p, 0, "dlc"), of(&p, 0, "updates")),
        (Take::No, Take::Latest)
    );
    assert_eq!(of(&p, 2, "updates"), Take::No);
    all.over_own = true;
    let got = pick_games(&mut p.f.db, &d.id, &ids, true, &all).unwrap();
    assert_eq!((got.games, got.kept_own), (3, 0));
    assert_eq!(
        (of(&p, 0, "dlc"), of(&p, 0, "updates")),
        (Take::All, Take::No)
    );
    assert_eq!(count(&p, "device_item_rules"), 0);
}

#[test]
fn not_taking_it_stores_a_no_only_when_something_takes_it() {
    let (mut p, d, ids) = empty_card();
    let none = GameAnswer::default();
    pick_games(&mut p.f.db, &d.id, &ids, true, &parts(&[("dlc", Take::No)])).unwrap();
    pick_games(&mut p.f.db, &d.id, &ids, false, &none).unwrap();
    assert_eq!(
        (count(&p, "device_picks"), count(&p, "device_rules")),
        (0, 0)
    );
    take_all(&mut p.f.db, &d.id, true).unwrap();
    pick_games(&mut p.f.db, &d.id, &ids[..1], false, &none).unwrap();
    assert_eq!(count(&p, "device_picks WHERE take = 0"), 1);
}

#[test]
fn a_pick_is_not_an_exception_and_an_explicit_no_is() {
    let (mut p, d, ids) = empty_card();
    let none = GameAnswer::default();
    pick_games(&mut p.f.db, &d.id, &ids, true, &none).unwrap();
    assert_eq!(rules(&p, &d).exceptions().len(), 0);
    take_all(&mut p.f.db, &d.id, true).unwrap();
    pick_games(&mut p.f.db, &d.id, &ids[..1], false, &none).unwrap();
    set_item(&mut p.f.db, &d.id, &ids[1], "DLC/x", Some(false)).unwrap();
    set_rule(
        &mut p.f.db,
        &d.id,
        Some(&ids[2]),
        &part("mods"),
        Some(Take::All),
    )
    .unwrap();
    assert_eq!(rules(&p, &d).exceptions().len(), 3);
    // The normal of the device leaves them as they are.
    set_rule(&mut p.f.db, &d.id, None, &part("mods"), Some(Take::All)).unwrap();
    assert_eq!(rules(&p, &d).exceptions().len(), 3);
}

/// A card with the games of the library but one. There are enough others for
/// it to be the same card when some go.
fn full_card() -> (Pair, Device, Vec<String>) {
    let others: Vec<(String, Vec<u8>)> = (0..OTHERS)
        .map(|i| (format!("nes/Other {i}.nes"), noise(1000 + i)))
        .collect();
    let mut files: Vec<(&str, &[u8])> = (others.iter())
        .map(|(rel, body)| (rel.as_str(), body.as_slice()))
        .collect();
    let own = [noise(500), noise(600), noise(700), noise(900)];
    let rels = ["gba/A.gba", "gba/B.gba", "snes/C.sfc", "snes/Other.sfc"];
    files.extend(
        rels.iter()
            .zip(&own)
            .map(|(rel, body)| (*rel, body.as_slice())),
    );
    let mut p = Pair::new(&files);
    copy_tree(&p.root(), &p.path("console/roms"));
    std::fs::remove_file(p.path("console/roms/snes/Other.sfc")).unwrap();
    let d = p.compared("console");
    let ids = library_fx::ids(&p.f, &rels);
    (p, d, ids)
}

const OTHERS: usize = 20;

fn row(p: &Pair, d: &Device, id: &str) -> DeviceRow {
    let rows = p.rows(d).rows;
    let is = |r: &DeviceRow| r.library.as_ref().is_some_and(|l| l.id == id);
    rows.into_iter().find(is).unwrap()
}

fn goes(p: &Pair, d: &Device, id: &str) -> Goes {
    let there = row(p, d, id).device.is_some();
    rules(p, d).goes("gba", id, GameKind::Base, there)
}

fn picks(p: &Pair) -> Vec<(String, i64, i64)> {
    let sql = "SELECT game_id, take, as_is FROM device_picks ORDER BY game_id";
    let mut q = p.f.db.conn().prepare(sql).unwrap();
    let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)));
    rows.unwrap().map(Result::unwrap).collect()
}

#[test]
fn the_first_read_picks_what_is_on_both_sides_as_is() {
    let (p, d, ids) = full_card();
    let as_is = count(&p, "device_picks WHERE take = 1 AND as_is = 1");
    assert_eq!(as_is, 3 + OTHERS as i64);
    assert_eq!(goes(&p, &d, &ids[0]), Goes::AsIs);
    assert_eq!(goes(&p, &d, &ids[3]), Goes::No);
}

#[test]
fn an_unsure_pair_is_not_picked() {
    let mut p = Pair::new(&[("gba/Game.gba", &noise(500))]);
    // The same name with other content.
    put(&p.path("console"), "roms/gba/Game.gba", &noise(501)[1..], T);
    let d = p.compared("console");
    assert_eq!(p.only(&d).status, Status::Unsure);
    assert_eq!(count(&p, "device_picks"), 0);
}

#[test]
fn what_was_there_is_not_asked_for_when_it_goes() {
    let (mut p, d, ids) = full_card();
    std::fs::remove_file(p.path("console/roms/gba/A.gba")).unwrap();
    p.read(&d);
    p.gather(&d, Again::Changed);
    assert_eq!(goes(&p, &d, &ids[0]), Goes::No);
    assert_eq!(goes(&p, &d, &ids[1]), Goes::AsIs);
    // One that the user chose is asked for again.
    let none = GameAnswer::default();
    pick_games(&mut p.f.db, &d.id, &ids[1..2], true, &none).unwrap();
    std::fs::remove_file(p.path("console/roms/gba/B.gba")).unwrap();
    p.read(&d);
    p.gather(&d, Again::Changed);
    assert_eq!(goes(&p, &d, &ids[1]), Goes::Picked);
}

/// What the copy needs to say «lo quitaste» (V29).
#[test]
fn the_row_of_what_left_keeps_its_game_and_date() {
    let (mut p, d, ids) = full_card();
    // The card is recognised by itself: nobody has to say which one it is.
    p.answers = Answers::default();
    std::fs::remove_file(p.path("console/roms/gba/A.gba")).unwrap();
    for _ in 0..3 {
        p.read(&d);
        p.gather(&d, Again::Changed);
    }
    let sql = "SELECT p.as_is, g.missing_since FROM device_picks p JOIN device_games g
        ON g.game_id = p.game_id WHERE p.game_id = ?1";
    let conn = p.f.db.conn();
    let left: (i64, Option<i64>) = conn
        .query_row(sql, [&ids[0]], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert_eq!(left, (1, Some(2)));
    // Back on the card, it is as it was.
    let body = std::fs::read(p.root().join("gba/A.gba")).unwrap();
    put(&p.path("console"), "roms/gba/A.gba", &body, T);
    p.read(&d);
    p.gather(&d, Again::Changed);
    assert_eq!(goes(&p, &d, &ids[0]), Goes::AsIs);
}

#[test]
fn a_cut_read_changes_no_pick() {
    let (mut p, d, _) = full_card();
    let before = picks(&p);
    std::fs::remove_dir_all(p.path("console/roms/gba")).unwrap();
    p.cancel.store(true, Ordering::Relaxed);
    let id = &d.storages[0].id;
    let read = read_storage(&p.f.db, id, &p.env(), &mut |_| {});
    assert!(matches!(read, Err(DeviceError::Cancelled)));
    p.cancel.store(false, Ordering::Relaxed);
    assert_eq!(picks(&p), before);
    // Nor one that waits for an answer about what is gone.
    let read = read_storage(&p.f.db, id, &p.env(), &mut |_| {}).unwrap();
    store_read(&mut p.f.db, &read, false, 3).unwrap();
    assert_eq!(picks(&p), before);
}

#[cfg(unix)]
#[test]
fn a_read_with_a_closed_folder_changes_no_pick() {
    use std::os::unix::fs::PermissionsExt;
    let (p, d, ids) = full_card();
    let before = picks(&p);
    let folder = p.path("console/roms/gba");
    let mode = |m| std::fs::set_permissions(&folder, PermissionsExt::from_mode(m)).unwrap();
    mode(0o000);
    let read = read_storage(&p.f.db, &d.storages[0].id, &p.env(), &mut |_| {});
    mode(0o755);
    assert!(matches!(read, Err(DeviceError::Incomplete { .. })));
    assert_eq!(picks(&p), before);
    assert_eq!(goes(&p, &d, &ids[0]), Goes::AsIs);
}

#[test]
fn splitting_a_pair_removes_what_was_there() {
    let (mut p, d, ids) = full_card();
    let game = row(&p, &d, &ids[0]).device.unwrap().id;
    pair_by_hand(&mut p.f.db, &game, None).unwrap();
    p.gather(&d, Again::Changed);
    assert!(picks(&p).iter().all(|(id, ..)| *id != ids[0]));
    assert_eq!(goes(&p, &d, &ids[0]), Goes::No);
    // One the user chose stays chosen.
    let none = GameAnswer::default();
    pick_games(&mut p.f.db, &d.id, &ids[1..2], true, &none).unwrap();
    let game = row(&p, &d, &ids[1]).device.unwrap().id;
    pair_by_hand(&mut p.f.db, &game, None).unwrap();
    assert_eq!(goes(&p, &d, &ids[1]), Goes::Picked);
}

#[test]
fn a_no_survives_the_next_read() {
    let (mut p, d, ids) = full_card();
    take_all(&mut p.f.db, &d.id, true).unwrap();
    let none = GameAnswer::default();
    pick_games(&mut p.f.db, &d.id, &ids[..1], false, &none).unwrap();
    p.read(&d);
    p.gather(&d, Again::Changed);
    assert_eq!(goes(&p, &d, &ids[0]), Goes::Refused);
}

#[test]
fn picking_an_as_is_game_clears_it() {
    let (mut p, d, ids) = full_card();
    let none = GameAnswer::default();
    pick_games(&mut p.f.db, &d.id, &ids[..1], true, &none).unwrap();
    p.read(&d);
    p.gather(&d, Again::Changed);
    assert_eq!(goes(&p, &d, &ids[0]), Goes::Picked);
}

#[test]
fn stopping_a_game_that_is_there_leaves_it_as_it_was() {
    let (mut p, d, ids) = mixed_card();
    let stop = |p: &mut Pair| {
        let none = GameAnswer::default();
        pick_games(&mut p.f.db, &d.id, &ids[1..3], false, &none).unwrap()
    };
    // Neither was chosen: nothing stops.
    assert_eq!(stop(&mut p).games, 0);
    assert_eq!(goes(&p, &d, &ids[2]), Goes::AsIs);
    pick(&mut p, &d, &ids[1..3]);
    assert_eq!(stop(&mut p).games, 2);
    // It is there, and what it lacks is offered again.
    assert_eq!(goes(&p, &d, &ids[2]), Goes::AsIs);
    assert_eq!(p.rows(&d).lacking, 1);
    assert_eq!(goes(&p, &d, &ids[1]), Goes::No);
}

#[test]
fn a_choice_that_cannot_be_leaves_everything_as_it_was() {
    let (mut p, d, ids) = empty_card();
    let none = GameAnswer::default();
    let games = [ids[0].clone(), "nobody".into()];
    let err = pick_games(&mut p.f.db, &d.id, &games, true, &none);
    assert!(matches!(err, Err(DeviceError::NotFound)));
    let odd = GameAnswer {
        items: vec![("DLC/x".into(), true)],
        ..GameAnswer::default()
    };
    let err = pick_games(&mut p.f.db, &d.id, &ids, true, &odd);
    assert!(matches!(err, Err(DeviceError::BadChoice)));
    let odd = parts(&[("mods", Take::Latest)]);
    let err = pick_games(&mut p.f.db, &d.id, &ids, true, &odd);
    assert!(matches!(err, Err(DeviceError::BadChoice)));
    assert_eq!(count(&p, "device_picks"), 0);
}

#[test]
fn forgetting_a_device_takes_its_choice() {
    let (mut p, d, ids) = empty_card();
    let mut answer = parts(&[("dlc", Take::No)]);
    answer.items = vec![("DLC/a.nsp".into(), true)];
    pick_games(&mut p.f.db, &d.id, &ids[..1], true, &answer).unwrap();
    let tables = ["device_picks", "device_rules", "device_item_rules"];
    let rows = |p: &Pair| tables.map(|t| count(p, t));
    assert_eq!(rows(&p), [1, 1, 1]);
    p.f.db.forget_device(&d.id).unwrap();
    assert_eq!(rows(&p), [0, 0, 0]);
}

#[test]
fn picking_ten_thousand_is_one_transaction() {
    let (mut p, d, _) = empty_card();
    let conn = p.f.db.conn();
    conn.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10000)
         INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
         SELECT 'many' || i, (SELECT id FROM roots), 'gba', 'M' || i, 'gba/M' || i, 'base', 1, 1 FROM n",
    )
    .unwrap();
    let mut games: Vec<String> = (1..=10_000).map(|i| format!("many{i}")).collect();
    let answer = parts(&[("dlc", Take::No)]);
    games.push("nobody".into());
    assert!(pick_games(&mut p.f.db, &d.id, &games, true, &answer).is_err());
    let rows = |p: &Pair| (count(p, "device_picks"), count(p, "device_rules"));
    assert_eq!(rows(&p), (0, 0));
    games.pop();
    let start = std::time::Instant::now();
    let got = pick_games(&mut p.f.db, &d.id, &games, true, &answer).unwrap();
    assert_eq!((got.games, rows(&p)), (10_000, (10_000, 10_000)));
    assert!(start.elapsed().as_secs() < 10);
}

// --- What the rows say (V14, V21, V48) ---

/// A card where two games are the same, one may be, and others of the
/// library are not there.
fn mixed_card() -> (Pair, Device, Vec<String>) {
    let title = |v: u32| format!("switch/Game/Updates/Game [0100000000010800][v{v}].nsp");
    let base = "switch/Game/Game [0100000000010000][v0].nsp";
    let pack = |n: usize| nsp(&[("a.tik", &[1; 704]), ("b.nca", &noise(4000 + n))]).bytes();
    let up = title(65536);
    let mut p = Pair::new(&[
        (base, &pack(0)),
        (&up, &pack(1)),
        ("gba/A.gba", &noise(500)),
        ("gba/B.gba", &noise(600)),
        ("gba/D (Demo).gba", &noise(650)),
        ("gba/D.gba", &noise(660)),
        ("gba/Name.gba", &noise(700)),
    ]);
    let card = p.path("console");
    put(&card, &format!("roms/{base}"), &pack(0), T);
    put(&card, "roms/gba/A.gba", &noise(500), T);
    put(&card, "roms/gba/Name.gba", &noise(701)[1..], T);
    let d = p.compared("console");
    let rels = [
        "gba/A.gba",
        "gba/B.gba",
        base,
        "gba/Name.gba",
        "gba/D.gba",
        "gba/D (Demo).gba",
    ];
    let ids = library_fx::ids(&p.f, &rels);
    (p, d, ids)
}

fn will(p: &Pair, d: &Device, id: &str) -> (Goes, Will) {
    let row = row(p, d, id);
    (row.goes, row.will)
}

fn pick(p: &mut Pair, d: &Device, ids: &[String]) {
    pick_games(&mut p.f.db, &d.id, ids, true, &GameAnswer::default()).unwrap();
}

#[test]
fn only_chosen_games_are_to_copy() {
    let (mut p, d, ids) = mixed_card();
    let rows = p.rows(&d);
    assert_eq!((rows.to_copy, rows.to_update, rows.space.need), (0, 0, 0));
    pick(&mut p, &d, &ids[1..2]);
    assert_eq!(will(&p, &d, &ids[1]), (Goes::Picked, Will::Copy));
    let rows = p.rows(&d);
    assert_eq!((rows.to_copy, rows.space.games), (1, 1));
    let q = RowsQuery {
        todo: Some(Todo::ToCopy),
        ..all()
    };
    assert_eq!(p.page(&d, &q).total, 1);
    let q = RowsQuery {
        chosen: true,
        ..all()
    };
    // And the two that were there.
    assert_eq!(p.page(&d, &q).total, 3);
}

#[test]
fn a_game_that_was_there_is_lacking_and_not_to_update() {
    let (mut p, d, ids) = mixed_card();
    let rows = p.rows(&d);
    assert_eq!((rows.lacking, rows.to_update, rows.space.games), (1, 0, 0));
    assert_eq!(will(&p, &d, &ids[2]), (Goes::AsIs, Will::Nothing));
    assert_eq!(row(&p, &d, &ids[2]).missing.len(), 1);
    pick(&mut p, &d, &ids[2..3]);
    assert_eq!(will(&p, &d, &ids[2]), (Goes::Picked, Will::Complete));
    let rows = p.rows(&d);
    assert_eq!((rows.lacking, rows.to_update, rows.space.games), (0, 1, 1));
}

#[test]
fn other_versions_and_formats_wait_for_a_decision() {
    for relation in ["other-version", "other-format"] {
        let (mut p, d, ids) = full_card();
        let sql = format!("UPDATE device_games SET relation = '{relation}'");
        p.f.db.conn().execute(&sql, []).unwrap();
        assert_eq!(row(&p, &d, &ids[0]).status.as_str(), relation);
        assert_eq!(will(&p, &d, &ids[0]), (Goes::AsIs, Will::Nothing));
        pick(&mut p, &d, &ids[..1]);
        assert_eq!(will(&p, &d, &ids[0]), (Goes::Picked, Will::Decide));
        let rows = p.rows(&d);
        assert_eq!((rows.space.games, rows.space.waiting), (0, 1));
        assert_eq!(rows.to_decide, 1);
        let q = RowsQuery {
            todo: Some(Todo::ToDecide),
            ..all()
        };
        assert_eq!(p.page(&d, &q).total, 1);
    }
}

#[test]
fn accepting_what_another_format_lacks_waits_and_is_not_done() {
    let (mut p, d, ids) = mixed_card();
    let sql = "UPDATE device_games SET relation = 'other-format' WHERE game_id = ?1";
    p.f.db.conn().execute(sql, [&ids[2]]).unwrap();
    assert_eq!(p.rows(&d).lacking, 1);
    let none = GameAnswer::default();
    // One to copy, one to decide.
    let mut got = pick_games(&mut p.f.db, &d.id, &ids[1..3], true, &none).unwrap();
    outcome(&p.f.db, &d.id, &p.offline, &RowsQuery::default(), &mut got).unwrap();
    assert_eq!((got.games, got.to_copy, got.to_update), (2, 1, 0));
    assert_eq!(got.waiting, 1);
    let rows = p.rows(&d);
    assert_eq!((rows.lacking, rows.to_decide), (0, 1));
}

fn profile(p: &mut Pair, d: &Device, id: &str) {
    let patch = DevicePatch {
        profile_id: Some(id.into()),
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
}

#[test]
fn what_stays_in_the_library_is_said_with_its_reason() {
    let one = Tally {
        updates: 1,
        ..Tally::default()
    };
    let left = |p: &Pair, d: &Device| p.rows(d).stays.into_iter().collect::<Vec<_>>();
    let (mut p, d, ids) = mixed_card();
    let rows = p.rows(&d);
    assert_eq!((rows.brings, rows.stays.len()), (one, 0));
    profile(&mut p, &d, "muos");
    assert_eq!(left(&p, &d), [("no-emulator", one)]);
    assert_eq!(p.rows(&d).brings, Tally::default());
    assert_eq!(p.rows(&d).lacking, 0);
    assert_eq!(row(&p, &d, &ids[2]).stays.len(), 1);
    // What is not wanted does not stay either.
    let no = Some(Take::No);
    set_rule(&mut p.f.db, &d.id, None, &ChoicePart::Updates, no).unwrap();
    assert!(left(&p, &d).is_empty());
    // A game that is not there yet, and an emulator that installs it.
    let mut p = Pair::new(&[
        ("wiiu/Game/Game.wua", &noise(900)),
        ("wiiu/Game/Updates/Game [v16].wua", &noise(901)),
    ]);
    let d = p.compared("console");
    assert_eq!(left(&p, &d), [("installed-in-emulator", one)]);
}

#[test]
fn all_the_updates_go_when_the_newest_is_not_known() {
    let (a, b) = ("switch/Game/Updates/one.nsp", "switch/Game/Updates/two.nsp");
    let mut p = Pair::new(&[
        ("switch/Game/Game.nsp", &noise(900)),
        (a, &noise(500)),
        (b, &noise(600)),
    ]);
    let d = p.compared("console");
    let rows = p.rows(&d);
    assert_eq!((rows.all_updates, rows.brings.updates), (1, 2));
    assert!(rows.rows[0].all_updates);
    set_rule(
        &mut p.f.db,
        &d.id,
        None,
        &ChoicePart::Updates,
        Some(Take::All),
    )
    .unwrap();
    assert_eq!(p.rows(&d).all_updates, 0);
}

#[test]
fn a_filter_leaves_out_an_update_without_its_game() {
    let up_nx = "switch/Game/Updates/Game [0100000000010800][v65536].nsp";
    let mut p = Pair::new(&[(up_nx, &noise(900)), ("gba/A.gba", &noise(500))]);
    let d = p.compared("console");
    let rows = p.rows(&d);
    assert_eq!((rows.total, rows.takeable), (2, 1));
    let got = filter(&p, &d, &all(), &rows.stamp, true).unwrap();
    assert_eq!(got.games, 1);
    let ids = library_fx::ids(&p.f, &[up_nx, "gba/A.gba"]);
    assert_eq!(will(&p, &d, &ids[0]), (Goes::No, Will::Nothing));
    assert!(row(&p, &d, &ids[0]).alone);
    // By hand it goes.
    pick(&mut p, &d, &ids[..1]);
    assert_eq!(will(&p, &d, &ids[0]), (Goes::Picked, Will::Copy));
    profile(&mut p, &d, "muos");
    assert_eq!(will(&p, &d, &ids[0]), (Goes::Picked, Will::Nothing));
    assert_eq!(row(&p, &d, &ids[0]).stays.len(), 1);
}

#[test]
fn an_unsure_row_is_neither() {
    let (mut p, d, ids) = mixed_card();
    assert_eq!(row(&p, &d, &ids[3]).status, Status::Unsure);
    assert_eq!(will(&p, &d, &ids[3]), (Goes::No, Will::Nothing));
    pick(&mut p, &d, &ids[3..4]);
    assert_eq!(will(&p, &d, &ids[3]), (Goes::Picked, Will::Decide));
    let rows = p.rows(&d);
    assert_eq!((rows.to_copy, rows.to_update), (0, 0));
}

#[test]
fn a_demo_is_not_taken_by_everything() {
    let (mut p, d, ids) = mixed_card();
    take_all(&mut p.f.db, &d.id, true).unwrap();
    assert_eq!(will(&p, &d, &ids[4]), (Goes::Everything, Will::Copy));
    assert_eq!(will(&p, &d, &ids[5]), (Goes::No, Will::Nothing));
    // With its game, if the user takes demos.
    set_rule(&mut p.f.db, &d.id, None, &ChoicePart::Demo, Some(Take::All)).unwrap();
    assert_eq!(will(&p, &d, &ids[5]), (Goes::WithItsGame, Will::Copy));
    // A «no» to the demo alone does nothing, and does not say it did.
    let none = GameAnswer::default();
    let got = pick_games(&mut p.f.db, &d.id, &ids[5..6], false, &none).unwrap();
    assert_eq!(got.games, 0);
    pick_games(
        &mut p.f.db,
        &d.id,
        &ids[4..5],
        false,
        &GameAnswer::default(),
    )
    .unwrap();
    assert_eq!(will(&p, &d, &ids[5]), (Goes::No, Will::Nothing));
}

fn filter(
    p: &Pair,
    d: &Device,
    q: &RowsQuery,
    seen: &str,
    take: bool,
) -> Result<Picked, DeviceError> {
    let none = GameAnswer::default();
    let shown = Shown {
        query: q,
        stamp: seen,
        except: &[],
    };
    pick_filter(&p.f.db, &d.id, &p.offline, shown, take, &none)
}

fn of_gba() -> RowsQuery {
    RowsQuery {
        system: Some("gba".into()),
        limit: 2,
        ..RowsQuery::default()
    }
}

#[test]
fn a_filter_takes_every_row_and_not_a_page() {
    let (p, d, ids) = mixed_card();
    let page = p.page(&d, &of_gba());
    assert_eq!((page.rows.len(), page.total), (2, 5));
    assert_eq!(
        filter(&p, &d, &of_gba(), &page.stamp, true).unwrap().games,
        5
    );
    assert_eq!(will(&p, &d, &ids[1]), (Goes::Picked, Will::Copy));
    assert_eq!(count(&p, "device_picks WHERE as_is = 0"), 5);
    // The page and the order are not part of it.
    let other = RowsQuery {
        offset: 2,
        by_size: true,
        ..of_gba()
    };
    assert_eq!(p.page(&d, &other).stamp, page.stamp);
    filter(&p, &d, &of_gba(), &page.stamp, false).unwrap();
    assert_eq!(count(&p, "device_picks WHERE as_is = 0"), 0);
}

#[test]
fn some_are_left_out_of_a_filter() {
    let (mut p, d, ids) = mixed_card();
    let page = p.page(&d, &of_gba());
    assert_eq!((page.takeable, page.chosen), (5, 0));
    let shown = Shown {
        query: &of_gba(),
        stamp: &page.stamp,
        except: &ids[1..2],
    };
    let none = GameAnswer::default();
    let picked = pick_filter(&p.f.db, &d.id, &p.offline, shown, true, &none).unwrap();
    assert_eq!(picked.games, 4);
    assert_eq!(will(&p, &d, &ids[1]), (Goes::No, Will::Nothing));
    let now = p.page(&d, &of_gba());
    assert_eq!((now.takeable, now.chosen), (5, 4));
    let each = |p: &Pair| p.page(&d, &of_gba()).with_each;
    let normal = [
        (ChoicePart::Updates, Take::Latest),
        (ChoicePart::Dlc, Take::All),
        (ChoicePart::Art, Take::All),
    ];
    assert_eq!(each(&p), normal);
    set_rule(&mut p.f.db, &d.id, None, &ChoicePart::Dlc, Some(Take::No)).unwrap();
    assert_eq!(each(&p), [normal[0].clone(), normal[2].clone()]);
}

#[test]
fn a_filter_that_changed_is_refused() {
    let (mut p, d, _) = mixed_card();
    let seen = p.page(&d, &of_gba());
    put(&p.root(), "gba/New.gba", &noise(990), T);
    library_fx::rescan(&mut p.f, 7);
    let refused = |p: &Pair, seen: &str| {
        let got = filter(p, &d, &of_gba(), seen, true);
        assert!(matches!(got, Err(DeviceError::ChoiceChanged)));
        assert_eq!(count(p, "device_picks WHERE as_is = 0"), 0);
    };
    refused(&p, &seen.stamp);
    // One goes and another comes: there are as many as before.
    let seen = p.page(&d, &of_gba());
    std::fs::remove_file(p.root().join("gba/New.gba")).unwrap();
    put(&p.root(), "gba/Newer.gba", &noise(991), T);
    library_fx::rescan(&mut p.f, 8);
    let now = p.page(&d, &of_gba());
    assert_eq!(now.total, seen.total);
    refused(&p, &seen.stamp);
    assert_eq!(
        filter(&p, &d, &of_gba(), &now.stamp, true).unwrap().games,
        now.total
    );
}

#[test]
fn choosing_changes_nothing_on_the_card() {
    let (mut p, d, ids) = mixed_card();
    let before = (tree(&p.path("console")), tree(&p.root()));
    let answer = parts(&[("dlc", Take::No)]);
    pick_games(&mut p.f.db, &d.id, &ids[1..2], true, &answer).unwrap();
    set_rule(&mut p.f.db, &d.id, None, &part("mods"), Some(Take::All)).unwrap();
    set_item(&mut p.f.db, &d.id, &ids[2], "Updates/x", Some(false)).unwrap();
    take_all(&mut p.f.db, &d.id, true).unwrap();
    let rows = p.rows(&d);
    assert!(rows.space.need > 0);
    filter(&p, &d, &all(), &rows.stamp, true).unwrap();
    filter(&p, &d, &all(), &rows.stamp, false).unwrap();
    assert_eq!((tree(&p.path("console")), tree(&p.root())), before);
}
