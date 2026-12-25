//! The collections a device follows (devices spec V21).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use coverly_core::devices::choice::{pick_games, take_all, GameAnswer, Goes};
use coverly_core::devices::follow::{
    evaluate, follow, followed_collections, needs_art, Art, Followed,
};
use coverly_core::devices::view::{pick_filter, DeviceRow, DeviceRows, RowsQuery, Shown, Will};
use coverly_core::devices::{Device, DeviceError};
use coverly_core::library::collections::evaluate::disk_art;
use coverly_core::library::collections::{Collection, CollectionKind, NewCollection, SystemKey};
use devices_fx::{noise, put, tree, T};
use pair::{all, Pair};

const FILES: [&str; 3] = ["SFC/A.sfc", "SFC/B.sfc", "GBA/C.gba"];

/// Three games of the library, one of them on the card.
fn card() -> (Pair, Device, Vec<String>) {
    let bodies = [noise(500), noise(600), noise(700)];
    let files: Vec<(&str, &[u8])> = (FILES.into_iter().zip(&bodies))
        .map(|(rel, body)| (rel, &body[..]))
        .collect();
    let mut p = Pair::new(&files);
    put(&p.path("console"), "roms/gba/C.gba", &bodies[2], T);
    let d = p.compared("console");
    let ids = library_fx::ids(&p.f, &FILES);
    (p, d, ids)
}

fn list(p: &mut Pair, name: &str, games: &[String]) -> Collection {
    let new = NewCollection {
        name: name.into(),
        ..NewCollection::default()
    };
    let (c, _) = p.f.db.create_collection(new, 1).unwrap();
    if !games.is_empty() {
        p.f.db.add_members(&c.id, games, 1).unwrap();
    }
    c
}

fn smart(p: &mut Pair, name: &str, clause: &str) -> Collection {
    let new = NewCollection {
        name: name.into(),
        kind: Some(CollectionKind::Smart),
        rule_json: Some(format!(r#"{{"v":1,"all":[{clause}]}}"#)),
        ..NewCollection::default()
    };
    p.f.db.create_collection(new, 1).unwrap().0
}

/// What the disks of the library have now.
fn art(p: &Pair) -> Art {
    let layout = coverly_core::profiles::builtin_profiles();
    let layout = layout.iter().find(|l| l.id == "coverly-library").unwrap();
    let roots = p.f.db.roots(&p.f.fake).unwrap();
    disk_art(&p.f.db, &roots, layout, &p.systems).unwrap()
}

fn members(p: &Pair, d: &Device, art: Option<&Art>) -> Followed {
    let collections = followed_collections(&p.f.db, &d.id).unwrap();
    evaluate(&p.f.db, &collections, art).unwrap()
}

/// The table, with what the followed collections hold now.
fn query(p: &Pair, d: &Device) -> RowsQuery {
    RowsQuery {
        followed: members(p, d, Some(&art(p))),
        ..all()
    }
}

fn rows(p: &Pair, d: &Device) -> DeviceRows {
    p.page(d, &query(p, d))
}

fn row(rows: &DeviceRows, id: &str) -> DeviceRow {
    let is = |r: &&DeviceRow| r.library.as_ref().is_some_and(|l| l.id == id);
    rows.rows.iter().find(is).unwrap().clone()
}

fn say(rows: &DeviceRows, ids: &[String]) -> Vec<(Goes, Will)> {
    (ids.iter().map(|id| row(rows, id)))
        .map(|r| (r.goes, r.will))
        .collect()
}

#[test]
fn a_member_goes_and_a_no_wins() {
    let (mut p, d, ids) = card();
    let c = list(&mut p, "Para el tren", &ids);
    follow(&mut p.f.db, &d.id, std::slice::from_ref(&c.id)).unwrap();
    let now = rows(&p, &d);
    let taken = (Goes::Collection, Will::Copy);
    // The one that was there stays as it is.
    let kept = (Goes::AsIs, Will::Nothing);
    assert_eq!(say(&now, &ids), [taken, taken, kept]);
    assert_eq!((now.chosen, now.to_copy, now.space.games), (2, 2, 2));
    assert_eq!(row(&now, &ids[0]).collection.as_deref(), Some(&*c.id));
    assert_eq!(row(&now, &ids[2]).collection, None);
    // «No» is written, as the collection would take it.
    let q = query(&p, &d);
    let none = GameAnswer::default();
    let got = pick_games(&mut p.f.db, &d.id, &ids[..1], false, &none, &q.followed).unwrap();
    assert_eq!(got.games, 1);
    let no = (Goes::Refused, Will::Nothing);
    assert_eq!(say(&rows(&p, &d), &ids), [no, taken, kept]);
    // The same by a filter, of the games it showed.
    let gone = RowsQuery {
        text: "B".into(),
        ..query(&p, &d)
    };
    let shown = Shown {
        query: &gone,
        stamp: &p.page(&d, &gone).stamp,
        except: &[],
    };
    pick_filter(&p.f.db, &d.id, &p.offline, shown, false, &none).unwrap();
    assert_eq!(say(&rows(&p, &d), &ids), [no, no, kept]);
    // Without the collection, a «no» keeps saying no.
    follow(&mut p.f.db, &d.id, &[]).unwrap();
    assert!(followed_collections(&p.f.db, &d.id).unwrap().is_empty());
    take_all(&mut p.f.db, &d.id, true).unwrap();
    assert_eq!(say(&rows(&p, &d), &ids[..1]), [no]);
}

#[test]
fn a_game_that_enters_later_is_to_copy() {
    let (mut p, d, ids) = card();
    let c = smart(&mut p, "SNES", r#"{"field":"system","in":["snes"]}"#);
    follow(&mut p.f.db, &d.id, std::slice::from_ref(&c.id)).unwrap();
    assert_eq!(rows(&p, &d).to_copy, 2);
    put(&p.root(), "SFC/D.sfc", &noise(800), T);
    library_fx::rescan(&mut p.f, 2);
    let now = rows(&p, &d);
    let id = library_fx::ids(&p.f, &["SFC/D.sfc"]);
    assert_eq!(say(&now, &id), [(Goes::Collection, Will::Copy)]);
    assert_eq!(now.to_copy, 3);
    assert_eq!(row(&now, &ids[2]).goes, Goes::AsIs);
}

#[test]
fn a_game_that_leaves_is_no_longer_chosen_and_nothing_is_removed() {
    let (mut p, d, ids) = card();
    let c = list(&mut p, "Para el tren", &ids);
    follow(&mut p.f.db, &d.id, std::slice::from_ref(&c.id)).unwrap();
    // It was copied, and the console was read again.
    put(&p.path("console"), "roms/snes/A.sfc", &noise(500), T);
    p.read(&d);
    p.gather(&d, coverly_core::devices::gather::Again::Changed);
    let taken = rows(&p, &d);
    assert_eq!(row(&taken, &ids[1]).goes, Goes::Collection);
    let before = tree(&p.path("console"));
    p.f.db.remove_members(&c.id, &ids, 2).unwrap();
    let now = rows(&p, &d);
    assert_eq!((now.to_copy, now.chosen), (0, 0));
    assert_eq!(row(&now, &ids[1]).goes, Goes::No);
    // It is still there, and stays as it is.
    let left = row(&now, &ids[0]);
    assert_eq!((left.goes, left.will), (Goes::AsIs, Will::Nothing));
    assert!(left.device.is_some());
    assert_eq!(tree(&p.path("console")), before);
}

#[test]
fn a_rule_about_art_of_a_disk_that_is_away_is_said() {
    let (mut p, d, ids) = card();
    let rule = r#"{"field":"art","in":["missing-cover"]}"#;
    let c = smart(&mut p, "Sin carátula", rule);
    let snes = smart(&mut p, "SNES", r#"{"field":"system","in":["snes"]}"#);
    let both = [c.id.clone(), snes.id.clone()];
    follow(&mut p.f.db, &d.id, &both).unwrap();
    assert!(needs_art(std::slice::from_ref(&c)) && !needs_art(&[snes]));
    let says = |f: &Followed| -> Vec<(usize, usize, bool)> {
        (f.collections().iter())
            .map(|c| (c.games, c.unknown, c.pending))
            .collect()
    };
    let page = |p: &Pair, followed: &Followed| {
        let q = RowsQuery {
            followed: followed.clone(),
            ..all()
        };
        p.page(&d, &q)
    };
    // The disk was not looked at yet: only the other one takes games.
    let waits = members(&p, &d, None);
    assert_eq!(says(&waits), [(0, 0, true), (2, 0, false)]);
    let rows = page(&p, &waits);
    assert_eq!((rows.to_copy, rows.space.sure), (2, false));
    assert!(rows.followed.collections()[0].pending);
    // It was. A game that two collections have is of the first one.
    let seen = members(&p, &d, Some(&art(&p)));
    assert_eq!(says(&seen), [(3, 0, false), (2, 0, false)]);
    assert!(!seen.is_unsure());
    assert_eq!(seen.takes(&ids[0]), Some(&*c.id));
    // With the disk away nobody knows, and nothing is guessed.
    follow(&mut p.f.db, &d.id, &both[..1]).unwrap();
    p.f.fake.unmount(&p.f.card);
    let away = members(&p, &d, Some(&art(&p)));
    assert_eq!(says(&away), [(0, 3, false)]);
    let rows = page(&p, &away);
    assert_eq!((rows.to_copy, rows.space.sure), (0, false));
    // «No» is written all the same: the collection may have it.
    let none = GameAnswer::default();
    pick_games(&mut p.f.db, &d.id, &ids[..1], false, &none, &away).unwrap();
    p.f.fake.mount(&p.f.card, "uuid:CARD");
    let now = query(&p, &d);
    let now = p.page(&d, &now);
    assert_eq!(row(&now, &ids[0]).goes, Goes::Refused);
    assert_eq!(row(&now, &ids[1]).goes, Goes::Collection);
}

#[test]
fn hidden_games_do_not_enter() {
    let (mut p, d, ids) = card();
    let c = list(&mut p, "Para el tren", &ids);
    let hidden = p.f.db.system_collection(SystemKey::Hidden).unwrap();
    p.f.db.add_members(&hidden.id, &ids[..1], 1).unwrap();
    follow(&mut p.f.db, &d.id, std::slice::from_ref(&c.id)).unwrap();
    let now = rows(&p, &d);
    assert_eq!(row(&now, &ids[0]).goes, Goes::No);
    assert_eq!(row(&now, &ids[1]).goes, Goes::Collection);
    // The hidden games themselves are not a list to take.
    let all = [c.id, hidden.id];
    let got = follow(&mut p.f.db, &d.id, &all);
    assert!(matches!(got, Err(DeviceError::BadChoice)));
    // Favorites are.
    let favorites = p.f.db.system_collection(SystemKey::Favorites).unwrap();
    follow(&mut p.f.db, &d.id, &[favorites.id]).unwrap();
}

#[test]
fn a_deleted_collection_is_no_longer_followed() {
    let (mut p, d, ids) = card();
    let c = list(&mut p, "Para el tren", &ids);
    follow(&mut p.f.db, &d.id, std::slice::from_ref(&c.id)).unwrap();
    assert_eq!(followed_collections(&p.f.db, &d.id).unwrap()[0].id, c.id);
    p.f.db.delete_collection(&c.id, 2).unwrap();
    assert!(followed_collections(&p.f.db, &d.id).unwrap().is_empty());
    assert_eq!(rows(&p, &d).to_copy, 0);
    let got = follow(&mut p.f.db, &d.id, std::slice::from_ref(&c.id));
    assert!(matches!(got, Err(DeviceError::BadChoice)));
    let got = follow(&mut p.f.db, "nope", &[]);
    assert!(matches!(got, Err(DeviceError::NotFound)));
}

#[test]
fn an_update_without_its_game_is_not_taken_by_a_collection() {
    let up = "switch/Game/Updates/Game [0100000000010800][v65536].nsp";
    let mut p = Pair::new(&[(up, &noise(900)), ("SFC/A.sfc", &noise(500))]);
    let d = p.compared("console");
    let ids = library_fx::ids(&p.f, &[up, "SFC/A.sfc"]);
    let c = list(&mut p, "Todo", &ids);
    follow(&mut p.f.db, &d.id, &[c.id]).unwrap();
    let now = rows(&p, &d);
    assert_eq!(row(&now, &ids[0]).goes, Goes::No);
    assert_eq!(row(&now, &ids[1]).goes, Goes::Collection);
}
