//! What goes with each game, for all or one by one (devices spec V48).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use coverly_core::consoles::testing::nsp;
use coverly_core::devices::answers::forget_answers;
use coverly_core::devices::choice::{
    load_rules, set_item, set_rule, take_all, ChoicePart, From, GameAnswer, Goes, Take,
};
use coverly_core::devices::draft::{
    choice, draft_space, on_device, take_draft, Choice, ChoiceGame, Draft, GameOn, Which,
};
use coverly_core::devices::store::{DevicePatch, SystemPatch};
use coverly_core::devices::view::{RowsQuery, Shown, Todo, Will};
use coverly_core::devices::{Device, DeviceError};
use devices_fx::{noise, put, T};
use pair::{all, Pair};

const FILES: [(&str, usize); 9] = [
    ("switch/New/New.nsp", 5000),
    ("switch/New/Updates/New v1.nsp", 1100),
    ("switch/New/DLC/Extra maps.nsp", 1200),
    ("switch/New/DLC/Music.nsp", 1300),
    ("switch/Old/Old.nsp", 6000),
    ("switch/Old/DLC/Costume.nsp", 1400),
    ("switch/Old/DLC/Stage.nsp", 1500),
    ("gba/Plain.gba", 700),
    ("wiiu/Wii/Wii.wua", 900),
];
const NEW: usize = 0;
const OLD: usize = 1;
const PLAIN: usize = 2;

fn body(rel: &str, n: usize) -> Vec<u8> {
    match rel.ends_with(".nsp") {
        true => nsp(&[("a.tik", &[1; 704][..]), ("b.nca", &noise(n)[..])]).bytes(),
        false => noise(n),
    }
}

/// `New` has an update and two DLC; `Old` is on the card with one of its
/// two DLC; `Plain` has nothing beside it.
fn panel() -> (Pair, Device, Vec<String>) {
    let bodies: Vec<Vec<u8>> = FILES.iter().map(|(rel, n)| body(rel, *n)).collect();
    let files: Vec<(&str, &[u8])> = (FILES.iter().zip(&bodies))
        .map(|((rel, _), b)| (*rel, &b[..]))
        .collect();
    let mut p = Pair::new(&files);
    let card = p.path("console");
    put(&card, "roms/switch/Old/Old.nsp", &bodies[4], T);
    put(&card, "roms/switch/Old/DLC/Costume.nsp", &bodies[5], T);
    let d = p.compared("console");
    let rels = [FILES[0].0, FILES[4].0, FILES[7].0];
    let ids = library_fx::ids(&p.f, &rels);
    (p, d, ids)
}

fn of(p: &Pair, d: &Device, ids: &[String]) -> Choice {
    let base = RowsQuery::default();
    choice(&p.f.db, &d.id, &p.offline, &base, Which::Games(ids)).unwrap()
}

fn items(g: &ChoiceGame) -> Vec<(&str, bool)> {
    (g.items.iter())
        .map(|i| (i.item.rel.as_str(), i.take))
        .collect()
}

fn take(p: &Pair, d: &Device, draft: &Draft) -> Result<usize, DeviceError> {
    let done = take_draft(&p.f.db, &d.id, &RowsQuery::default(), draft);
    done.map(|picked| picked.games)
}

fn count(p: &Pair, table: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {table}");
    p.f.db.conn().query_row(&sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn the_panel_has_what_may_go_with_each_game() {
    let (mut p, d, ids) = panel();
    let got = of(&p, &d, &ids);
    // In the order of the table.
    let titles: Vec<&str> = got.games.iter().map(|g| &*g.title).collect();
    assert_eq!(titles, ["New", "Old", "Plain"]);
    let [new, old, plain] = &got.games[..] else {
        panic!()
    };
    let size = body(FILES[0].0, FILES[0].1).len() as u64;
    assert_eq!((new.bytes, new.there, new.goes), (size, false, Goes::No));
    let all_of_new = [
        ("DLC/Extra maps.nsp", true),
        ("DLC/Music.nsp", true),
        ("Updates/New v1.nsp", true),
    ];
    assert_eq!(items(new), all_of_new);
    assert!(!new.own && new.sure_newest);
    // What the card has is not offered, nor is the game itself counted.
    assert_eq!((old.bytes, old.there, old.goes), (0, true, Goes::AsIs));
    assert_eq!(items(old), [("DLC/Stage.nsp", true)]);
    assert_eq!((plain.bytes, plain.items.len()), (700, 0));
    let normal: Vec<_> = got.normal.iter().map(|(p, r)| (p.key(), r.take)).collect();
    let said = [
        ("updates", Take::Latest),
        ("dlc", Take::All),
        ("art", Take::All),
    ];
    assert_eq!(normal, said.map(|(k, t)| (k.to_string(), t)));

    // As things are now, with who said it.
    set_rule(
        &mut p.f.db,
        &d.id,
        None,
        &ChoicePart::Updates,
        Some(Take::No),
    )
    .unwrap();
    set_item(&mut p.f.db, &d.id, &ids[NEW], "DLC/Music.nsp", Some(false)).unwrap();
    let got = of(&p, &d, &ids[..1]);
    let left = [
        ("DLC/Extra maps.nsp", true),
        ("DLC/Music.nsp", false),
        ("Updates/New v1.nsp", false),
    ];
    assert_eq!(items(&got.games[0]), left);
    assert!(got.games[0].own);
    assert_eq!(got.normal[0].1.from, From::Device);

    let nobody = [String::from("nope")];
    let base = RowsQuery::default();
    let gone = choice(&p.f.db, &d.id, &p.offline, &base, Which::Games(&nobody));
    assert!(matches!(gone, Err(DeviceError::ChoiceChanged)));
}

#[test]
fn the_panel_of_a_filter_is_the_one_on_screen() {
    let (p, d, ids) = panel();
    let q = RowsQuery {
        todo: Some(Todo::Lacking),
        ..all()
    };
    let stamp = p.page(&d, &q).stamp;
    let of = |stamp: &str, except: &[String]| {
        let shown = Shown {
            query: &q,
            stamp,
            except,
        };
        choice(&p.f.db, &d.id, &p.offline, &q, Which::Filter(shown))
    };
    let got = of(&stamp, &[]).unwrap();
    let found: Vec<&String> = got.games.iter().map(|g| &g.id).collect();
    assert_eq!(found, [&ids[OLD]]);
    assert!(of(&stamp, &ids).unwrap().games.is_empty());
    assert!(matches!(of("old", &[]), Err(DeviceError::ChoiceChanged)));
}

#[test]
fn what_stays_in_the_library_is_apart() {
    let mut p = Pair::new(&[
        ("wiiu/Game/Game.wua", &noise(900)),
        ("wiiu/Game/Updates/Game [v16].wua", &noise(901)),
    ]);
    let d = p.compared("console");
    let ids = library_fx::ids(&p.f, &["wiiu/Game/Game.wua"]);
    let got = of(&p, &d, &ids);
    assert_eq!((got.games[0].items.len(), got.games[0].stays.len()), (0, 1));
    assert_eq!(got.games[0].bytes, 900);
}

#[test]
fn a_draft_is_stored_whole() {
    let (mut p, d, ids) = panel();
    let no_dlc = vec![(ChoicePart::Dlc, Take::No)];
    // `Old` was answered before, and keeps it.
    set_item(&mut p.f.db, &d.id, &ids[OLD], "DLC/Stage.nsp", Some(true)).unwrap();
    let draft = Draft {
        games: ids.clone(),
        all: no_dlc.clone(),
        own: vec![(
            ids[NEW].clone(),
            GameAnswer {
                parts: no_dlc,
                items: vec![("DLC/Music.nsp".into(), true)],
                ..GameAnswer::default()
            },
        )],
        ..Draft::default()
    };
    assert_eq!(take(&p, &d, &draft).unwrap(), 3);
    let got = of(&p, &d, &ids);
    let left = [
        ("DLC/Extra maps.nsp", false),
        ("DLC/Music.nsp", true),
        ("Updates/New v1.nsp", true),
    ];
    assert_eq!(items(&got.games[NEW]), left);
    assert_eq!(items(&got.games[OLD]), [("DLC/Stage.nsp", true)]);
    assert!(got.games.iter().all(|g| g.goes == Goes::Picked));
    // Said again of one alone, it takes the place of what was said.
    let draft = Draft {
        games: vec![ids[NEW].clone()],
        own: vec![(
            ids[NEW].clone(),
            GameAnswer {
                parts: vec![(ChoicePart::Dlc, Take::All)],
                ..GameAnswer::default()
            },
        )],
        ..Draft::default()
    };
    take(&p, &d, &draft).unwrap();
    let new = &of(&p, &d, &ids[..1]).games[0];
    assert!(items(new).iter().all(|(_, take)| *take));
    assert!(!new.own);
}

#[test]
fn for_the_next_ones_changes_the_device_and_no_game() {
    let (p, d, ids) = panel();
    let draft = Draft {
        games: ids.clone(),
        all: vec![(ChoicePart::Dlc, Take::No)],
        next: true,
        ..Draft::default()
    };
    take(&p, &d, &draft).unwrap();
    assert_eq!(count(&p, "device_rules"), 1);
    let rules = load_rules(&p.f.db, &d.id).unwrap();
    assert!(rules.exceptions().is_empty());
    let got = of(&p, &d, &ids);
    assert_eq!(
        (got.normal[1].1.take, got.normal[1].1.from),
        (Take::No, From::Device)
    );
}

#[test]
fn a_draft_with_a_game_that_left_stores_nothing() {
    let (p, d, ids) = panel();
    let mut games = ids.clone();
    games.push("nope".into());
    let draft = Draft {
        games,
        all: vec![(ChoicePart::Dlc, Take::No)],
        next: true,
        ..Draft::default()
    };
    assert!(matches!(
        take(&p, &d, &draft),
        Err(DeviceError::ChoiceChanged)
    ));
    // One that is not taken cannot be answered either.
    let draft = Draft {
        games: vec![ids[PLAIN].clone()],
        own: vec![(ids[NEW].clone(), GameAnswer::default())],
        ..Draft::default()
    };
    assert!(matches!(take(&p, &d, &draft), Err(DeviceError::BadChoice)));
    assert_eq!(count(&p, "device_rules"), 0);
    // The one that was there, and no other.
    assert_eq!(count(&p, "device_picks"), 1);
}

#[test]
fn the_space_of_a_draft_is_the_one_it_will_have() {
    let (p, d, ids) = panel();
    let base = RowsQuery::default();
    let space = |draft: &Draft| draft_space(&p.f.db, &d.id, &p.offline, &base, draft).unwrap();
    let nothing = p.rows(&d).space;
    assert_eq!(space(&Draft::default()), nothing);
    let draft = Draft {
        games: ids[..2].to_vec(),
        all: vec![(ChoicePart::Dlc, Take::No)],
        next: true,
        ..Draft::default()
    };
    let before = (count(&p, "device_picks"), count(&p, "device_rules"));
    let then = space(&draft);
    let now = (count(&p, "device_picks"), count(&p, "device_rules"));
    assert_eq!(now, before);
    assert_eq!(p.rows(&d).space, nothing);
    assert!(then.adds > nothing.adds, "{then:?} {nothing:?}");
    take(&p, &d, &draft).unwrap();
    assert_eq!(p.rows(&d).space, then);
}

#[test]
fn an_answer_for_all_leaves_the_last_one_with_its_own() {
    let (mut p, d, ids) = panel();
    set_item(&mut p.f.db, &d.id, &ids[NEW], "DLC/Music.nsp", Some(false)).unwrap();
    // Without the one that is answered here, only `New` is left for all.
    let draft = Draft {
        games: ids[..2].to_vec(),
        all: vec![(ChoicePart::Dlc, Take::No)],
        own: vec![(ids[OLD].clone(), GameAnswer::default())],
        ..Draft::default()
    };
    let done = take_draft(&p.f.db, &d.id, &RowsQuery::default(), &draft).unwrap();
    assert_eq!((done.games, done.kept_own), (2, 1));
    let new = [
        ("DLC/Extra maps.nsp", true),
        ("DLC/Music.nsp", false),
        ("Updates/New v1.nsp", true),
    ];
    assert_eq!(items(&of(&p, &d, &ids[..1]).games[0]), new);
}

#[test]
fn a_system_that_is_off_is_counted_and_not_shown() {
    let (mut p, d, ids) = panel();
    let patch = DevicePatch {
        systems: vec![SystemPatch {
            system_id: "gba".into(),
            accepted: Some(false),
            ..SystemPatch::default()
        }],
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
    let got = of(&p, &d, &ids);
    assert_eq!((got.games.len(), got.off), (2, 1));
}

#[test]
fn an_update_without_its_game_has_nothing_to_untick() {
    let rel = "switch/Game/Updates/Game [0100000000010800][v65536].nsp";
    let bytes = body(rel, 800);
    let mut p = Pair::new(&[(rel, &bytes)]);
    let d = p.compared("console");
    let id: String = (p.f.db.conn())
        .query_row("SELECT id FROM games WHERE kind = 'unknown'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let game = &of(&p, &d, &[id]).games[0];
    assert_eq!((game.items.len(), game.bytes), (0, bytes.len() as u64));
}

/// What a collection or the whole library takes goes on for the same
/// reason when only what goes with it is answered.
#[test]
fn an_answer_with_keep_picks_nothing_by_hand() {
    let (mut p, d, ids) = panel();
    take_all(&mut p.f.db, &d.id, true).unwrap();
    let draft = Draft {
        games: ids.clone(),
        all: vec![(ChoicePart::Dlc, Take::No)],
        keep: true,
        ..Draft::default()
    };
    take(&p, &d, &draft).unwrap();
    let got = of(&p, &d, &ids);
    let goes: Vec<Goes> = got.games.iter().map(|g| g.goes).collect();
    // The one that was there was taken as it is, and now is wanted.
    assert_eq!(goes, [Goes::Everything, Goes::Picked, Goes::Everything]);
    assert!(got.games.iter().flat_map(|g| &g.items).all(|i| {
        let dlc = i.item.part == ChoicePart::Dlc;
        i.take != dlc
    }));
}

fn sheet(p: &Pair, d: &Device, id: &str) -> GameOn {
    on_device(&p.f.db, &d.id, &p.offline, &RowsQuery::default(), id).unwrap()
}

#[test]
fn the_sheet_of_a_game_says_what_goes_and_why() {
    let (mut p, d, ids) = panel();
    let new = sheet(&p, &d, &ids[NEW]);
    assert_eq!((new.goes, new.will), (Some(Goes::No), Will::Nothing));
    assert!(!new.there && !new.own && new.gone.is_empty());
    let from: Vec<_> = new.parts.iter().map(|(_, r)| (r.take, r.from)).collect();
    let normal = |t| (t, From::Normal);
    assert_eq!(
        from,
        [normal(Take::Latest), normal(Take::All), normal(Take::All)]
    );
    assert_eq!(new.items.len(), 3);

    // Of the one that is there, what it has already is told apart.
    let old = sheet(&p, &d, &ids[OLD]);
    assert_eq!((old.goes, old.there), (Some(Goes::AsIs), true));
    let has: Vec<_> = (old.items.iter())
        .map(|i| (i.item.rel.as_str(), i.item.on_device))
        .collect();
    assert_eq!(
        has,
        [
            ("DLC/Costume.nsp", Some(true)),
            ("DLC/Stage.nsp", Some(false))
        ]
    );

    take_all(&mut p.f.db, &d.id, true).unwrap();
    let new = sheet(&p, &d, &ids[NEW]);
    assert_eq!((new.goes, new.will), (Some(Goes::Everything), Will::Copy));
}

#[test]
fn an_item_that_left_the_library_is_said_until_it_is_forgotten() {
    let (mut p, d, ids) = panel();
    let id = &ids[NEW];
    for rel in ["DLC/Music.nsp", "DLC/Not there.nsp"] {
        set_item(&mut p.f.db, &d.id, id, rel, Some(false)).unwrap();
    }
    let new = sheet(&p, &d, id);
    assert_eq!(new.gone, ["DLC/Not there.nsp"]);
    assert!(new.own);
    let off: Vec<_> = new.items.iter().filter(|i| !i.take).collect();
    assert_eq!(off.len(), 1);
    assert_eq!(off[0].item.rel, "DLC/Music.nsp");
    forget_answers(&p.f.db, &d.id, id).unwrap();
    let new = sheet(&p, &d, id);
    assert!(new.gone.is_empty() && !new.own);
}

#[test]
fn a_game_of_a_system_that_is_off_says_so() {
    let (mut p, d, ids) = panel();
    let patch = DevicePatch {
        systems: vec![SystemPatch {
            system_id: "gba".into(),
            accepted: Some(false),
            ..SystemPatch::default()
        }],
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
    assert_eq!(sheet(&p, &d, &ids[PLAIN]).goes, None);
    let base = RowsQuery::default();
    let none = on_device(&p.f.db, &d.id, &p.offline, &base, "nobody");
    assert!(matches!(none, Err(DeviceError::ChoiceChanged)));
}
