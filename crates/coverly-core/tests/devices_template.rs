//! Templates of what goes on a device (devices spec V26).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use coverly_core::devices::answers::answers;
use coverly_core::devices::choice::{
    load_rules, set_item, set_rule, set_system_goes, set_system_rule, ChoicePart, GameAnswer, Take,
};
use coverly_core::devices::template::{
    apply, delete, offers, save, template, templates, Exceptions,
};
use coverly_core::devices::{Device, DeviceError};
use coverly_core::library::LibraryDb;
use devices_fx::{noise, put, T};
use pair::{pick_games, Pair};

const FOUR: [ChoicePart; 4] = [
    ChoicePart::Updates,
    ChoicePart::Dlc,
    ChoicePart::Art,
    ChoicePart::Demo,
];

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

/// What the device says of the four parts.
fn says(db: &LibraryDb, d: &Device) -> [Take; 4] {
    let got = answers(db, &d.id).unwrap().parts;
    FOUR.map(|p| got.iter().find(|(q, _)| *q == p).unwrap().1.take)
}

/// Every answer, as it is stored.
fn stored(db: &LibraryDb, sql: &str) -> Vec<String> {
    let mut q = db.conn().prepare(sql).unwrap();
    let rows = q.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

const PICKS: &str = "SELECT game_id || take || as_is || beside FROM device_picks ORDER BY 1";
const RULES: &str = "SELECT COALESCE(system_id, '') || '/' || CASE WHEN game_id IS NULL THEN ''
    ELSE 'game' END || '/' || part || '=' || take FROM device_rules ORDER BY 1";
const ITEMS: &str = "SELECT item FROM device_item_rules";

#[test]
fn each_one_of_coverly_says_its_four_parts() {
    let (p, d, _) = fixture();
    use Take::{All, Latest, No};
    for (id, takes) in [
        ("minimal", [No, No, No, No]),
        ("small-card", [Latest, No, All, No]),
        ("full", [Latest, All, All, All]),
    ] {
        apply(&p.f.db, &d.id, id, false).unwrap();
        assert_eq!(says(&p.f.db, &d), takes, "{id}");
    }
}

#[test]
fn it_says_what_changes_and_nothing_else() {
    let (mut p, d, _) = fixture();
    set_rule(&mut p.f.db, &d.id, None, &ChoicePart::Mods, Some(Take::All)).unwrap();
    let all = offers(&p.f.db, &d.id).unwrap();
    let of = |id: &str| {
        let offer = all.templates.iter().find(|o| o.template.id == id).unwrap();
        let changes = offer.changes.iter();
        changes
            .map(|c| (c.part.key(), c.before, c.after))
            .collect::<Vec<_>>()
    };
    let dlc = ("dlc".to_string(), Take::All, Take::No);
    assert_eq!(of("small-card"), [dlc]);
    assert_eq!(of("full"), [("demo".to_string(), Take::No, Take::All)]);
    // Looking changes nothing, and a part that it does not name stays.
    assert_eq!(stored(&p.f.db, RULES), ["//mods=1"]);
    let done = apply(&p.f.db, &d.id, "small-card", false).unwrap();
    assert_eq!(done.changes.len(), 1);
    assert_eq!(stored(&p.f.db, RULES), ["//dlc=0", "//mods=1"]);
    // Again, there is nothing left to change.
    let again = apply(&p.f.db, &d.id, "small-card", false).unwrap();
    assert!(again.changes.is_empty());
}

/// Answers of every kind: of a system, a game and an item; a «no» of a
/// system and of a game.
fn with_exceptions() -> (Pair, Device) {
    let (mut p, d, ids) = fixture();
    let db = &mut p.f.db;
    set_item(db, &d.id, &ids[2], "Updates/Game v2.nsp", Some(false)).unwrap();
    set_rule(db, &d.id, Some(&ids[1]), &ChoicePart::Dlc, Some(Take::No)).unwrap();
    let mods = Some(Take::All);
    set_rule(db, &d.id, Some(&ids[1]), &ChoicePart::Mods, mods).unwrap();
    set_system_rule(db, &d.id, "gba", &ChoicePart::Art, Some(Take::No)).unwrap();
    set_system_rule(db, &d.id, "nes", &ChoicePart::Mods, mods).unwrap();
    set_system_goes(db, &d.id, "switch", false).unwrap();
    let no = GameAnswer::default();
    pick_games(db, &d.id, &ids[..1], false, &no).unwrap();
    pick_games(db, &d.id, &ids[2..], true, &no).unwrap();
    (p, d)
}

#[test]
fn it_keeps_the_exceptions_and_which_games_go() {
    let (p, d) = with_exceptions();
    let (picks, rules) = (stored(&p.f.db, PICKS), stored(&p.f.db, RULES));
    let done = apply(&p.f.db, &d.id, "minimal", false).unwrap();
    let kept = Exceptions {
        systems: vec!["gba".into()],
        games: 2,
    };
    assert_eq!(done.exceptions, kept);
    assert_eq!(offers(&p.f.db, &d.id).unwrap().exceptions, kept);
    assert_eq!(stored(&p.f.db, PICKS), picks);
    assert_eq!(stored(&p.f.db, ITEMS).len(), 1);
    let now = stored(&p.f.db, RULES);
    assert!(rules.iter().all(|r| now.contains(r)), "{now:?}");
}

#[test]
fn without_the_exceptions_the_same_games_go() {
    let (p, d) = with_exceptions();
    let picks = stored(&p.f.db, PICKS);
    let done = apply(&p.f.db, &d.id, "small-card", true).unwrap();
    assert_eq!(done.exceptions.games, 2);
    assert_eq!(stored(&p.f.db, PICKS), picks);
    // The «no» of a system, and what a template does not name.
    let left = ["//dlc=0", "/game/mods=1", "nes//mods=1", "switch//games=0"];
    assert_eq!(stored(&p.f.db, RULES), left);
    assert!(stored(&p.f.db, ITEMS).is_empty());
    let none = offers(&p.f.db, &d.id).unwrap().exceptions;
    assert_eq!(none, Exceptions::default());
}

#[test]
fn another_device_keeps_what_it_says() {
    let (mut p, d) = with_exceptions();
    put(&p.path("other"), "roms/gba/B.gba", &noise(600), T);
    let other = p.compared("other");
    set_system_rule(
        &mut p.f.db,
        &other.id,
        "gba",
        &ChoicePart::Dlc,
        Some(Take::No),
    )
    .unwrap();
    apply(&p.f.db, &d.id, "minimal", true).unwrap();
    let rules = load_rules(&p.f.db, &other.id).unwrap();
    assert!(rules.system_says("gba"));
    assert_eq!(says(&p.f.db, &other)[1], Take::All);
}

#[test]
fn one_that_is_saved_is_a_copy() {
    let (mut p, d, _) = fixture();
    let db = &mut p.f.db;
    set_rule(db, &d.id, None, &ChoicePart::Updates, Some(Take::All)).unwrap();
    let new = save(db, &d.id, "  Para el tren ").unwrap();
    assert_eq!((&*new.name, new.built_in), ("Para el tren", false));
    assert_eq!(templates(db).unwrap().len(), 4);
    // What the device says later is not in it.
    apply(db, &d.id, "minimal", false).unwrap();
    assert_eq!(template(db, "PARA el tren").unwrap().unwrap(), new);
    apply(db, &d.id, &new.id, false).unwrap();
    assert_eq!(says(db, &d)[0], Take::All);
    // Nor does the device lose anything with it.
    assert_eq!(delete(db, &new.id).unwrap(), "Para el tren");
    assert_eq!(says(db, &d)[0], Take::All);
    let gone = apply(db, &d.id, &new.id, false);
    assert!(matches!(gone, Err(DeviceError::NoTemplate)));
}

#[test]
fn a_name_is_said_once_and_the_ones_of_coverly_stay() {
    let (p, d, _) = fixture();
    let db = &p.f.db;
    save(db, &d.id, "Viaje").unwrap();
    let coverly = ["Minimal", "small card", "small-card", "FULL"];
    // As the app calls them in Spanish, also with the accent apart.
    let spanish = ["mínimo", "MI\u{301}NIMO", "Poca Tarjeta", "completo"];
    for taken in ["viaje"].iter().chain(&coverly).chain(&spanish) {
        let again = save(db, &d.id, taken);
        assert!(matches!(again, Err(DeviceError::NameTaken)), "{taken}");
    }
    assert_eq!(
        template(db, "Poca tarjeta").unwrap().unwrap().id,
        "small-card"
    );
    assert!(matches!(save(db, &d.id, " "), Err(DeviceError::BadName)));
    assert!(matches!(save(db, "x", "Y"), Err(DeviceError::NotFound)));
    let full = delete(db, "full");
    assert!(matches!(full, Err(DeviceError::NoTemplate)));
    assert_eq!(templates(db).unwrap().len(), 4);
}

#[test]
fn a_row_that_makes_no_sense_changes_nothing() {
    let (p, d, _) = fixture();
    let put = |id: &str, json: &str| {
        let sql = "INSERT INTO device_templates SELECT ?1, id, ?1, ?2 FROM libraries";
        p.f.db.conn().execute(sql, [id, json]).unwrap();
    };
    put("broken", "{");
    put(
        "odd",
        r#"[["dlc","latest"],["mods","all"],["updates","all"]]"#,
    );
    for id in ["broken", "odd"] {
        apply(&p.f.db, &d.id, id, false).unwrap();
    }
    assert_eq!(stored(&p.f.db, RULES), ["//updates=2"]);
}
