//! What a device says, and who says another thing (devices spec §11.5).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use coverly_core::devices::answers::{answers, forget_answers, whole_space, SystemAnswers};
use coverly_core::devices::choice::{
    forget_system, set_item, set_rule, set_system_goes, set_system_rule, take_all, ChoicePart,
    From, GameAnswer, Goes, Take,
};
use coverly_core::devices::store::{DevicePatch, SystemPatch};
use coverly_core::devices::view::RowsQuery;
use coverly_core::devices::Device;
use devices_fx::{noise, put, T};
use pair::{pick_games, Pair};

/// A is on the card; B and the one of Switch, with an update, are not.
fn fixture() -> (Pair, Device, Vec<String>) {
    let mut p = Pair::new(&[
        ("gba/A.gba", &noise(500)),
        ("gba/B.gba", &noise(600)),
        ("switch/Game/Game.nsp", &noise(900)),
        ("switch/Game/Updates/Game v2.nsp", &noise(700)),
    ]);
    put(&p.path("console"), "roms/gba/A.gba", &noise(500), T);
    let d = p.compared("console");
    let rels = ["gba/A.gba", "gba/B.gba", "switch/Game/Game.nsp"];
    let ids = library_fx::ids(&p.f, &rels);
    (p, d, ids)
}

fn goes(p: &Pair, d: &Device, id: &str) -> Goes {
    let rows = p.rows(d).rows;
    let of = |r: &&coverly_core::devices::view::DeviceRow| {
        r.library.as_ref().is_some_and(|l| l.id == id)
    };
    rows.iter().find(of).unwrap().goes
}

#[test]
fn each_part_is_said_with_its_origin() {
    let (mut p, d, _) = fixture();
    set_rule(&mut p.f.db, &d.id, None, &ChoicePart::Dlc, Some(Take::No)).unwrap();
    let extra = ChoicePart::Extras("manuals".into());
    set_rule(&mut p.f.db, &d.id, None, &extra, Some(Take::All)).unwrap();
    let got = answers(&p.f.db, &d.id).unwrap();
    assert!(!got.take_all);
    let of = |key: &str| {
        let found = got.parts.iter().find(|(p, _)| p.key() == key);
        found.map(|(_, r)| (r.take, r.from)).unwrap()
    };
    assert_eq!(of("updates"), (Take::Latest, From::Normal));
    assert_eq!(of("dlc"), (Take::No, From::Device));
    assert_eq!(of("extras:manuals"), (Take::All, From::Device));
    for key in ["art", "demo", "cheats", "extras:soundtrack", "extras:root"] {
        assert_eq!(of(key).1, From::Normal, "{key}");
    }
    // They are ticked in each game.
    assert!(got.parts.iter().all(|(p, _)| *p != ChoicePart::Mods));
}

#[test]
fn changing_the_device_leaves_the_exceptions_and_lists_them() {
    let (mut p, d, ids) = fixture();
    let db = &mut p.f.db;
    set_item(db, &d.id, &ids[2], "Updates/Game v2.nsp", Some(false)).unwrap();
    set_rule(db, &d.id, Some(&ids[1]), &ChoicePart::Dlc, Some(Take::No)).unwrap();
    set_rule(db, &d.id, None, &ChoicePart::Updates, Some(Take::All)).unwrap();
    pick_games(db, &d.id, &ids[1..2], true, &GameAnswer::default()).unwrap();
    let got = answers(&p.f.db, &d.id).unwrap();
    let own: Vec<_> = (got.own.iter())
        .map(|o| (&*o.title, o.refused, o.parts.clone(), o.items))
        .collect();
    let dlc = vec![(ChoicePart::Dlc, Take::No)];
    // Being chosen is no answer of its own.
    assert_eq!(own, [("B", false, dlc, 0), ("Game", false, vec![], 1)]);
}

#[test]
fn a_game_goes_back_to_what_the_device_says() {
    let (mut p, d, ids) = fixture();
    take_all(&mut p.f.db, &d.id, true).unwrap();
    let no = GameAnswer::default();
    pick_games(&mut p.f.db, &d.id, &ids[..2], false, &no).unwrap();
    set_item(
        &mut p.f.db,
        &d.id,
        &ids[2],
        "Updates/Game v2.nsp",
        Some(false),
    )
    .unwrap();
    assert_eq!(answers(&p.f.db, &d.id).unwrap().own.len(), 3);
    for id in &ids {
        forget_answers(&p.f.db, &d.id, id).unwrap();
    }
    assert!(answers(&p.f.db, &d.id).unwrap().own.is_empty());
    // The one that is there stays as it is, as it did at the start.
    let now: Vec<Goes> = ids.iter().map(|id| goes(&p, &d, id)).collect();
    assert_eq!(now, [Goes::AsIs, Goes::Everything, Goes::Everything]);
}

#[test]
fn a_system_without_an_emulator_can_be_told() {
    let (mut p, d, _) = fixture();
    let patch = DevicePatch {
        profile_id: Some("muos".into()),
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
    let got = answers(&p.f.db, &d.id).unwrap().emulators;
    assert_eq!(got.len(), 1);
    assert_eq!((&*got[0].system_id, got[0].games), ("switch", 1));
    assert!(got[0].said.is_none() && !got[0].may_be.is_empty());
    let patch = DevicePatch {
        systems: vec![SystemPatch {
            system_id: "switch".into(),
            emulator: Some(got[0].may_be[0].0.into()),
            ..SystemPatch::default()
        }],
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
    // It is still there, to correct it, and nothing waits for it.
    let now = answers(&p.f.db, &d.id).unwrap().emulators;
    assert_eq!(now[0].said.as_deref(), Some(got[0].may_be[0].0));
    assert_eq!(now[0].games, 0);
}

#[test]
fn the_space_of_the_whole_library_is_the_one_it_will_have() {
    let (mut p, d, _) = fixture();
    let base = RowsQuery::default();
    let then = whole_space(&p.f.db, &d.id, &p.offline, &base).unwrap();
    assert!(!answers(&p.f.db, &d.id).unwrap().take_all);
    assert_eq!((then.games, p.rows(&d).space.games), (2, 0));
    take_all(&mut p.f.db, &d.id, true).unwrap();
    assert_eq!(p.rows(&d).space, then);
}

fn system(p: &Pair, d: &Device, id: &str) -> Option<SystemAnswers> {
    let all = answers(&p.f.db, &d.id).unwrap().systems;
    all.into_iter().find(|s| s.system_id == id)
}

#[test]
fn each_system_answers_with_its_origin() {
    let (mut p, d, _) = fixture();
    let db = &mut p.f.db;
    set_rule(db, &d.id, None, &ChoicePart::Art, Some(Take::No)).unwrap();
    set_system_rule(db, &d.id, "switch", &ChoicePart::Dlc, Some(Take::No)).unwrap();
    let gba = system(&p, &d, "gba").unwrap();
    assert_eq!((gba.games, gba.goes), (2, true));
    assert!(gba.own.is_empty());
    let switch = system(&p, &d, "switch").unwrap();
    let of = |s: &SystemAnswers, part: ChoicePart| {
        let found = s.parts.iter().find(|x| x.part == part).unwrap();
        (found.says.take, found.says.from, found.games)
    };
    assert_eq!(of(&switch, ChoicePart::Dlc), (Take::No, From::System, 0));
    assert_eq!(
        of(&switch, ChoicePart::Updates),
        (Take::Latest, From::Normal, 1)
    );
    assert_eq!(of(&gba, ChoicePart::Updates).2, 0);
    assert_eq!(of(&gba, ChoicePart::Art), (Take::No, From::Device, 2));
    assert_eq!(switch.own, [(ChoicePart::Dlc, Take::No)]);
}

#[test]
fn a_part_that_a_system_cannot_use_says_why() {
    let (mut p, d, _) = fixture();
    let why = |p: &Pair| {
        let s = system(p, &d, "switch").unwrap();
        let part = s.parts.into_iter().find(|x| x.part == ChoicePart::Updates);
        part.unwrap().why
    };
    assert_eq!(why(&p), None, "it goes beside the game");
    let patch = DevicePatch {
        profile_id: Some("muos".into()),
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
    assert_eq!(why(&p), Some("no-emulator"));
}

#[test]
fn a_system_is_listed_until_it_goes_back() {
    let (mut p, d, _) = fixture();
    let db = &mut p.f.db;
    set_system_goes(db, &d.id, "gba", false).unwrap();
    // One whose games left the library can still be taken away.
    set_system_goes(db, &d.id, "psp", false).unwrap();
    assert!(!system(&p, &d, "gba").unwrap().goes);
    let psp = system(&p, &d, "psp").unwrap();
    assert_eq!((psp.games, psp.goes), (0, false));
    for id in ["gba", "psp"] {
        forget_system(&p.f.db, &d.id, id).unwrap();
    }
    assert!(system(&p, &d, "gba").unwrap().goes);
    assert!(system(&p, &d, "psp").is_none());
    // One that is turned off there is not asked about.
    let patch = DevicePatch {
        systems: vec![SystemPatch {
            system_id: "gba".into(),
            accepted: Some(false),
            ..SystemPatch::default()
        }],
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
    assert!(system(&p, &d, "gba").is_none());
}

#[test]
fn the_space_is_known_for_every_system() {
    let (mut p, d, _) = fixture();
    take_all(&mut p.f.db, &d.id, true).unwrap();
    let space = p.rows(&d).space;
    let mut ids: Vec<&str> = space.systems.iter().map(|(s, _)| &**s).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["gba", "switch"]);
    let sum: u64 = space.systems.iter().map(|(_, n)| n).sum();
    assert_eq!(sum, space.adds + space.art);
}
