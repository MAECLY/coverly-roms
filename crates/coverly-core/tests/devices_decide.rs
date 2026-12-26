//! What the user says of a game that is there in another version (devices
//! spec V24): neither answer takes anything off the card.

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::collections::HashMap;

use coverly_core::devices::choice::{take_all, GameAnswer, Goes};
use coverly_core::devices::gather::Again;
use coverly_core::devices::plan::{plan_sync, DevicePlan, PlanQuery};
use coverly_core::devices::view::{
    decide_games, pick_seen, Both, Decide, Decided, Decision, DeviceRow, RowsQuery, Shown, Todo,
    Will,
};
use coverly_core::devices::{Device, DeviceError};
use devices_fx::{noise, put, tree, T};
use pair::{all, pick_games, Pair};

/// The library's `lib` and the card's `there` are one game in two formats.
fn two_formats(lib: &str, there: &str) -> (Pair, Device, Vec<String>) {
    let mut p = Pair::new(&[(lib, &noise(500))]);
    put(&p.path("console"), there, &noise(500), T);
    let d = p.compared("console");
    let sql = "UPDATE device_games SET relation = 'other-format'";
    p.f.db.conn().execute(sql, []).unwrap();
    let ids = library_fx::ids(&p.f, &[lib]);
    pick(&mut p, &d, &ids);
    (p, d, ids)
}

const USA: &str = "snes/Night (USA).sfc";
const REV: &str = "snes/Night (USA) (Rev 1).sfc";

/// The card has a version, and the user wants the other.
fn two_versions() -> (Pair, Device, Vec<String>) {
    let mut p = Pair::new(&[(USA, &noise(500)), (REV, &noise(501))]);
    put(&p.path("console"), &format!("roms/{USA}"), &noise(500), T);
    let d = p.compared("console");
    let ids = library_fx::ids(&p.f, &[REV]);
    pick(&mut p, &d, &ids);
    (p, d, ids)
}

fn pick(p: &mut Pair, d: &Device, ids: &[String]) {
    pick_games(&mut p.f.db, &d.id, ids, true, &GameAnswer::default()).unwrap();
}

fn row(p: &Pair, d: &Device, id: &str) -> DeviceRow {
    let of = |r: &DeviceRow| r.library.as_ref().is_some_and(|l| l.id == id);
    p.rows(d).rows.into_iter().find(of).unwrap()
}

fn decide(p: &Pair, d: &Device, ids: &[String], how: Decision) -> Decided {
    let base = RowsQuery::default();
    decide_games(&p.f.db, &d.id, &p.offline, Decide::Games(ids, &base), how).unwrap()
}

fn plan(p: &Pair, d: &Device) -> DevicePlan {
    let roots = HashMap::from([(p.f.root.clone(), p.root())]);
    let q = PlanQuery {
        systems: &p.systems,
        resolver: &p.f.fake,
        roots: &roots,
        base: &all(),
        art: None,
        cancel: &p.cancel,
    };
    plan_sync(&p.f.db, d, &p.path("console"), &q).unwrap()
}

const DONE: Decided = Decided {
    done: 1,
    left: 0,
    seen: None,
};
const LEFT: Decided = Decided {
    done: 0,
    left: 1,
    seen: None,
};

#[test]
fn keeping_the_one_there_asks_no_more() {
    let (mut p, d, ids) = two_formats("gba/A.gba", "roms/gba/A (2).gba");
    assert_eq!(row(&p, &d, &ids[0]).will, Will::Decide);
    assert_eq!(decide(&p, &d, &ids, Decision::KeepTheirs), DONE);
    let r = row(&p, &d, &ids[0]);
    assert_eq!((r.goes, r.will, r.both), (Goes::AsIs, Will::Nothing, None));
    // Nor when all of the library goes.
    take_all(&mut p.f.db, &d.id, true).unwrap();
    assert_eq!(row(&p, &d, &ids[0]).will, Will::Nothing);
    // Choosing it again asks again.
    pick(&mut p, &d, &ids);
    assert_eq!(row(&p, &d, &ids[0]).will, Will::Decide);

    let (mut p, d, ids) = two_versions();
    assert_eq!(row(&p, &d, &ids[0]).will, Will::Decide);
    assert_eq!(decide(&p, &d, &ids, Decision::KeepTheirs), DONE);
    assert_eq!(row(&p, &d, &ids[0]).will, Will::Nothing);
    take_all(&mut p.f.db, &d.id, true).unwrap();
    assert_eq!(row(&p, &d, &ids[0]).will, Will::Nothing);
}

#[test]
fn both_only_when_every_name_is_free() {
    let (p, d, ids) = two_formats("gba/A.gba", "roms/gba/Sub/a.GBA");
    assert_eq!(row(&p, &d, &ids[0]).both, Some(Both::SameName));
    assert_eq!(decide(&p, &d, &ids, Decision::Both), LEFT);
    assert_eq!(row(&p, &d, &ids[0]).will, Will::Decide);
    let (p, d, ids) = two_formats("gba/A.gba", "roms/gba/A (2).gba");
    assert_eq!(row(&p, &d, &ids[0]).both, Some(Both::Yes));
    assert_eq!(decide(&p, &d, &ids, Decision::Both), DONE);
    // Of another system it is no matter.
    let (mut p, d, ids) = two_formats("gba/A.gba", "roms/gba/A (2).gba");
    put(&p.path("console"), "roms/gb/A.gba", &noise(9), T);
    p.read(&d);
    assert_ne!(row(&p, &d, &ids[0]).both, Some(Both::SameName));
}

#[test]
fn both_is_copied_and_the_old_one_stays_paired() {
    let (p, d, ids) = two_formats("gba/A.gba", "roms/gba/A (2).gba");
    let before = tree(&p.path("console"));
    decide(&p, &d, &ids, Decision::Both);
    let r = row(&p, &d, &ids[0]);
    assert_eq!((r.goes, r.will), (Goes::Picked, Will::Copy));
    assert_eq!(r.device.unwrap().rel_path, "roms/gba/A (2).gba");
    let rows = p.rows(&d);
    assert_eq!((rows.to_copy, rows.to_decide, rows.space.games), (1, 0, 1));
    let planned = plan(&p, &d);
    assert_eq!(planned.games.len(), 1, "{planned:#?}");
    assert_eq!(planned.games[0].files[0].to, "roms/gba/A.gba");
    assert_eq!(tree(&p.path("console")), before);

    let (mut p, d, ids) = two_versions();
    decide(&p, &d, &ids, Decision::Both);
    assert_eq!(row(&p, &d, &ids[0]).will, Will::Copy);
    assert_eq!(plan(&p, &d).games.len(), 1);
    // Once it is there, nothing is left to do.
    put(&p.path("console"), &format!("roms/{REV}"), &noise(501), T);
    p.read(&d);
    p.gather(&d, Again::Changed);
    let rows = p.rows(&d);
    assert!(rows.rows.iter().all(|r| r.will == Will::Nothing));
}

#[test]
fn one_that_may_be_the_same_is_checked_first() {
    let mut p = Pair::new(&[("gba/Name.gba", &noise(700))]);
    let there = "roms/gba/Name (Europe).gba";
    put(&p.path("console"), there, &noise(701)[1..], T);
    let d = p.compared("console");
    let ids = library_fx::ids(&p.f, &["gba/Name.gba"]);
    pick(&mut p, &d, &ids);
    assert_eq!(row(&p, &d, &ids[0]).both, Some(Both::CheckFirst));
    assert_eq!(decide(&p, &d, &ids, Decision::Both), LEFT);
    p.check(&d, &coverly_core::dedupe::source::NoDats);
    // They are not: now it can be said.
    assert_eq!(row(&p, &d, &ids[0]).both, Some(Both::Yes));
    assert_eq!(decide(&p, &d, &ids, Decision::Both), DONE);
    // What is there may stay without checking it.
    let (p, d, ids) = two_formats("gba/A.gba", "roms/gba/A.gba");
    assert_eq!(decide(&p, &d, &ids, Decision::KeepTheirs), DONE);
}

#[test]
fn a_whole_filter_is_decided_at_once() {
    let mut p = Pair::new(&[
        ("gba/A.gba", &noise(500)),
        ("gba/B.gba", &noise(600)),
        ("gba/C.gba", &noise(700)),
    ]);
    let card = p.path("console");
    put(&card, "roms/gba/A (2).gba", &noise(500), T);
    put(&card, "roms/gba/B.gba", &noise(600), T);
    put(&card, "roms/gba/C (2).gba", &noise(700), T);
    let d = p.compared("console");
    let sql = "UPDATE device_games SET relation = 'other-format'";
    p.f.db.conn().execute(sql, []).unwrap();
    let ids = library_fx::ids(&p.f, &["gba/A.gba", "gba/B.gba", "gba/C.gba"]);
    pick(&mut p, &d, &ids);
    let q = RowsQuery {
        todo: Some(Todo::ToDecide),
        ..all()
    };
    let of = |stamp: &str| {
        let shown = Shown {
            query: &q,
            stamp,
            except: &ids[2..],
        };
        let of = Decide::Filter(shown);
        decide_games(&p.f.db, &d.id, &p.offline, of, Decision::Both)
    };
    let stale = of("other");
    assert!(matches!(stale, Err(DeviceError::ChoiceChanged)));
    let seen = p.page(&d, &q);
    assert_eq!(seen.total, 3);
    let done = of(&seen.stamp).unwrap();
    assert_eq!((done.done, done.left), (1, 1));
    assert_eq!((p.rows(&d).to_copy, p.rows(&d).to_decide), (1, 2));
}

/// What the user says of one game does not make a filter that is ticked
/// another one. What came from anywhere else does.
#[test]
fn one_is_decided_while_the_filter_is_ticked() {
    let own = ["gba/A.gba", "gba/B.gba", "gba/C.gba", "gba/D.gba"];
    let bodies: Vec<Vec<u8>> = (0..4).map(|i| noise(500 + i)).collect();
    let files: Vec<(&str, &[u8])> = own
        .iter()
        .copied()
        .zip(bodies.iter().map(|b| &**b))
        .collect();
    let mut p = Pair::new(&files);
    for (rel, body) in &files {
        let there = format!("roms/{}", rel.replace(".gba", " (2).gba"));
        put(&p.path("console"), &there, body, T);
    }
    let d = p.compared("console");
    let sql = "UPDATE device_games SET relation = 'other-format'";
    p.f.db.conn().execute(sql, []).unwrap();
    let ids = library_fx::ids(&p.f, &own);
    pick(&mut p, &d, &ids);
    let q = RowsQuery {
        todo: Some(Todo::ToDecide),
        ..all()
    };
    let first = p.page(&d, &q).stamp;
    let say = |i: usize, stamp: &str| {
        let of = Decide::Seen(&ids[i..=i], all_of(&q, stamp));
        decide_games(&p.f.db, &d.id, &p.offline, of, Decision::KeepTheirs).unwrap()
    };
    let one = say(0, &first);
    assert_eq!((one.done, one.left), (1, 0));
    let second = one.seen.unwrap();
    assert_ne!(second, first);
    assert_eq!(p.page(&d, &q).stamp, second);
    // Another program decides one in between.
    assert_eq!(decide(&p, &d, &ids[1..2], Decision::KeepTheirs), DONE);
    assert_eq!(say(2, &second).seen, None);
    // And the same with a yes or a no.
    let none = GameAnswer::default();
    let third = p.page(&d, &q).stamp;
    let no = |stamp: &str| {
        let ids = &ids[3..];
        pick_seen(
            &p.f.db,
            &d.id,
            &p.offline,
            all_of(&q, stamp),
            ids,
            false,
            &none,
        )
        .unwrap()
    };
    assert_eq!(no(&second).seen, None);
    pick_games_again(&p, &d, &ids[3..]);
    assert_eq!(p.page(&d, &q).stamp, third);
    assert_eq!(no(&third).seen, Some(p.page(&d, &q).stamp));
}

fn all_of<'a>(query: &'a RowsQuery, stamp: &'a str) -> Shown<'a> {
    Shown {
        query,
        stamp,
        except: &[],
    }
}

fn pick_games_again(p: &Pair, d: &Device, ids: &[String]) {
    let q = all();
    let none = GameAnswer::default();
    pick_seen(&p.f.db, &d.id, &p.offline, all_of(&q, ""), ids, true, &none).unwrap();
}

/// A game that is only to be copied is not decided.
#[test]
fn only_what_waits_is_decided() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500))]);
    let d = p.compared("console");
    let ids = library_fx::ids(&p.f, &["gba/A.gba"]);
    pick(&mut p, &d, &ids);
    assert_eq!(decide(&p, &d, &ids, Decision::KeepTheirs), LEFT);
    assert_eq!(row(&p, &d, &ids[0]).will, Will::Copy);
}

/// The one of the library is cut: it is of no use beside the good one.
#[test]
fn a_broken_one_does_not_go_beside() {
    let (p, d, ids) = two_formats("gba/A.gba", "roms/gba/A (2).gba");
    let sql = "UPDATE device_games SET whole = 'no-library'";
    p.f.db.conn().execute(sql, []).unwrap();
    assert_eq!(row(&p, &d, &ids[0]).both, Some(Both::Broken));
    assert_eq!(decide(&p, &d, &ids, Decision::Both), LEFT);
    assert_eq!(decide(&p, &d, &ids, Decision::KeepTheirs), DONE);
}
