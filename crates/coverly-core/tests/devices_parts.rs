//! What each game lacks on a device: its updates and DLC (devices spec
//! V14, V22, V24).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use coverly_core::consoles::testing::nsp;
use coverly_core::devices::choice::{load_rules, set_item, set_rule, ChoicePart, Take};
use coverly_core::devices::gather::Again;
use coverly_core::devices::parts::{game_parts, left_library, missing, Fit, GameParts};
use coverly_core::devices::store::{DevicePatch, SystemPatch};
use coverly_core::devices::Device;
use devices_fx::{noise, put, T};
use pair::Pair;

const BASE: &str = "switch/Game/Game [0100000000010000][v0].nsp";
const UPDATES: &str = "switch/Game/Updates";
const DLC: &str = "switch/Game/DLC";

fn title(version: u32) -> String {
    format!("Game [0100000000010800][v{version}].nsp")
}

fn dlc(n: usize) -> String {
    format!("Extra {n} [010000000001100{n}][v0].nsp")
}

fn body(seed: usize) -> Vec<u8> {
    nsp(&[("a.tik", &[1; 704]), ("b.nca", &noise(4000 + seed))]).bytes()
}

/// A library with a game, an update of each version and `dlc` DLC, and a
/// card with the game and `files`.
fn with(versions: &[u32], dlcs: usize, files: &[(&str, Vec<u8>)]) -> (Pair, Device, String) {
    let base = body(0);
    let mut own: Vec<(String, Vec<u8>)> = vec![(BASE.into(), base.clone())];
    own.extend((versions.iter()).map(|v| (format!("{UPDATES}/{}", title(*v)), update(*v))));
    own.extend((1..=dlcs).map(|n| (format!("{DLC}/{}", dlc(n)), body(200 + n))));
    let own: Vec<(&str, &[u8])> = own.iter().map(|(r, b)| (&**r, &**b)).collect();
    let mut p = Pair::new(&own);
    put(&p.path("console"), &format!("roms/{BASE}"), &base, T);
    for (rel, body) in files {
        put(&p.path("console"), &format!("roms/{rel}"), body, T);
    }
    let d = p.compared("console");
    let id = library_fx::ids(&p.f, &[BASE]).remove(0);
    (p, d, id)
}

fn update(version: u32) -> Vec<u8> {
    body(1000 + usize::try_from(version / 65536).unwrap())
}

fn parts(p: &Pair, d: &Device, id: &str) -> GameParts {
    let mut all = game_parts(&p.f.db, d, None).unwrap();
    let one = game_parts(&p.f.db, d, Some(&[id.to_string()])).unwrap();
    assert_eq!(one.get(id), all.get(id));
    all.remove(id).unwrap()
}

fn lacks(p: &Pair, d: &Device, id: &str) -> Vec<String> {
    let rules = load_rules(&p.f.db, &d.id).unwrap();
    (missing(&rules, "switch", id, &parts(p, d, id)).iter())
        .map(|i| i.rel.clone())
        .collect()
}

fn emulator(p: &mut Pair, d: &Device, system: &str, id: &str) {
    let patch = DevicePatch {
        systems: vec![SystemPatch {
            system_id: system.into(),
            accepted: None,
            emulator: Some(id.into()),
            folder: None,
        }],
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
}

#[test]
fn an_update_and_two_dlc_are_missing() {
    let (mut p, d, id) = with(&[65536, 131_072], 2, &[]);
    let up = |v| format!("Updates/{}", title(v));
    let more = |n| format!("DLC/{}", dlc(n));
    assert_eq!(lacks(&p, &d, &id), [more(1), more(2), up(131_072)]);
    let all = parts(&p, &d, &id);
    assert!(all.sure_newest);
    let old = all.items.iter().find(|i| i.rel == up(65536)).unwrap();
    assert_eq!((old.newest, old.version.as_deref()), (false, Some("65536")));
    // What the user says of each.
    set_rule(
        &mut p.f.db,
        &d.id,
        None,
        &ChoicePart::Updates,
        Some(Take::All),
    )
    .unwrap();
    set_item(&mut p.f.db, &d.id, &id, &more(1), Some(false)).unwrap();
    assert_eq!(lacks(&p, &d, &id), [more(2), up(131_072), up(65536)]);
    set_rule(
        &mut p.f.db,
        &d.id,
        Some(&id),
        &ChoicePart::Dlc,
        Some(Take::No),
    )
    .unwrap();
    set_rule(
        &mut p.f.db,
        &d.id,
        Some(&id),
        &ChoicePart::Updates,
        Some(Take::No),
    )
    .unwrap();
    assert!(lacks(&p, &d, &id).is_empty());
}

#[test]
fn what_the_emulator_installs_is_never_missing() {
    let base = "wiiu/Game/Game.wua";
    let rel = "wiiu/Game/Updates/Game [v16].wua";
    let mut p = Pair::new(&[(base, &body(0)), (rel, &body(1))]);
    put(&p.path("console"), &format!("roms/{base}"), &body(0), T);
    let d = p.compared("console");
    let id = library_fx::ids(&p.f, &[base]).remove(0);
    let all = parts(&p, &d, &id);
    assert_eq!(all.items[0].fit, Fit::InstalledInEmulator);
    assert!(lacks(&p, &d, &id).is_empty());
}

#[test]
fn without_an_emulator_it_is_not_known() {
    let (mut p, d, id) = with(&[65536], 1, &[]);
    let patch = DevicePatch {
        profile_id: Some("anbernic-android".into()),
        ..DevicePatch::default()
    };
    let d = p.f.db.update_device(&d.id, &patch).unwrap();
    let fits = |p: &Pair| -> Vec<Fit> { parts(p, &d, &id).items.iter().map(|i| i.fit).collect() };
    assert_eq!(fits(&p), [Fit::NoEmulator, Fit::NoEmulator]);
    assert!(lacks(&p, &d, &id).is_empty());
    emulator(&mut p, &d, "switch", "yuzu-family");
    assert_eq!(fits(&p), [Fit::Goes, Fit::Goes]);
    assert_eq!(lacks(&p, &d, &id).len(), 2);
    // One that does not run the system says nothing of it.
    emulator(&mut p, &d, "switch", "dolphin");
    assert_eq!(fits(&p), [Fit::NoEmulator, Fit::NoEmulator]);
}

#[test]
fn an_unknown_id_is_not_known_and_not_missing() {
    // The emulator wants the DLC in a folder with the id of the game.
    let base = "ps4/Game/Some Folder/eboot.bin";
    let extra = "ps4/Game/DLC/EXTRA0000000000A/data.bin";
    let (body_a, body_b) = (noise(900), noise(901));
    let mut p = Pair::new(&[(base, &body_a), (extra, &body_b)]);
    let conn = p.f.db.conn();
    conn.execute("DELETE FROM games", []).unwrap();
    conn.execute_batch(
        "INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
           SELECT 'g', id, 'ps4', 'Game', 'ps4/Game/CUSA00900', 'folder', 1, 1 FROM roots;
         INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, last_seen_at)
           SELECT 'g', id, 'ps4/Game/DLC/EXTRA0000000000A', 'dlc', 10, 1, 1 FROM roots;",
    )
    .unwrap();
    let d = p.add("console");
    let all = parts(&p, &d, "g");
    assert_eq!(all.items[0].fit, Fit::NotKnown);
    assert!(lacks(&p, &d, "g").is_empty());
}

#[test]
fn the_same_update_under_another_name_is_there() {
    let rel = format!("{UPDATES}/zelda update.nsp");
    let (p, d, id) = with(&[65536], 0, &[(&rel, update(65536))]);
    assert_eq!(parts(&p, &d, &id).items[0].on_device, Some(true));
    assert!(lacks(&p, &d, &id).is_empty());
}

#[test]
fn a_newer_update_on_the_card_is_not_missing() {
    let newer = format!("{UPDATES}/{}", title(131_072));
    let (p, d, id) = with(&[65536], 0, &[(&newer, update(131_072))]);
    assert_eq!(parts(&p, &d, &id).items[0].on_device, Some(true));
    // An older one, or a newer one that was cut, is not enough.
    let (p, d, id) = with(
        &[131_072],
        0,
        &[(&format!("{UPDATES}/{}", title(65536)), update(65536))],
    );
    assert_eq!(lacks(&p, &d, &id).len(), 1);
    let cut = update(131_072)[..2000].to_vec();
    let (p, d, id) = with(&[65536], 0, &[(&newer, cut)]);
    assert_eq!(lacks(&p, &d, &id).len(), 1);
}

#[test]
fn versions_written_in_two_ways_are_not_compared() {
    for (own, there, want) in [
        ("Game [v1.2.0].nsp", "Game [v65536].nsp", None),
        ("Game [v131072].nsp", "Game [v1.0.1].nsp", None),
        ("Game [v1.2.0].nsp", "Game [v1.0.0].nsp", Some(false)),
        ("Game [v1.0.0].nsp", "Game [v1.2.0].nsp", Some(true)),
    ] {
        let rel = format!("{UPDATES}/{own}");
        let mut p = Pair::new(&[(BASE, &body(0)), (&rel, &body(1))]);
        put(&p.path("console"), &format!("roms/{BASE}"), &body(0), T);
        let on_card = format!("roms/{UPDATES}/{there}");
        put(&p.path("console"), &on_card, &body(2), T);
        let d = p.compared("console");
        let id = library_fx::ids(&p.f, &[BASE]).remove(0);
        assert_eq!(
            parts(&p, &d, &id).items[0].on_device,
            want,
            "{own}, {there}"
        );
        assert_eq!(lacks(&p, &d, &id).len(), usize::from(want == Some(false)));
    }
}

#[test]
fn an_unread_file_is_not_missing() {
    let (mut p, d, id) = with(&[65536], 0, &[]);
    assert_eq!(lacks(&p, &d, &id).len(), 1);
    // It is listed, and nothing of it was read.
    let rel = format!("roms/{UPDATES}/other name.nsp");
    put(&p.path("console"), &rel, &update(131_072), T);
    p.read(&d);
    assert_eq!(parts(&p, &d, &id).items[0].on_device, None);
    assert!(lacks(&p, &d, &id).is_empty());
    p.gather(&d, Again::Changed);
    assert_eq!(parts(&p, &d, &id).items[0].on_device, Some(false));
}

#[test]
fn updates_without_a_version_all_go_and_it_says_so() {
    let mut p = Pair::new(&[
        (BASE, &body(0)),
        (&format!("{UPDATES}/one.nsp"), &body(1)),
        (&format!("{UPDATES}/{}", title(65536)), &body(2)),
    ]);
    put(&p.path("console"), &format!("roms/{BASE}"), &body(0), T);
    let d = p.compared("console");
    let id = library_fx::ids(&p.f, &[BASE]).remove(0);
    let all = parts(&p, &d, &id);
    assert!(!all.sure_newest && all.items.iter().all(|i| i.newest));
    assert_eq!(lacks(&p, &d, &id).len(), 2);
}

#[test]
fn an_item_that_left_the_library_is_kept_and_said() {
    let (mut p, d, id) = with(&[65536], 1, &[]);
    let item = format!("DLC/{}", dlc(1));
    set_item(&mut p.f.db, &d.id, &id, &item, Some(false)).unwrap();
    let left = |p: &Pair| {
        let all = game_parts(&p.f.db, &d, None).unwrap();
        left_library(&load_rules(&p.f.db, &d.id).unwrap(), &id, all.get(&id))
    };
    assert!(left(&p).is_empty());
    std::fs::remove_file(p.root().join(format!("switch/Game/{item}"))).unwrap();
    library_fx::rescan(&mut p.f, 9);
    assert_eq!(left(&p), [(item, false)]);
}

#[test]
fn an_item_survives_a_move_to_another_location() {
    let (mut p, d, id) = with(&[65536], 1, &[]);
    let item = format!("DLC/{}", dlc(1));
    set_item(&mut p.f.db, &d.id, &id, &item, Some(false)).unwrap();
    // The folder of the system has another name there.
    let sql = "UPDATE files SET rel_path = 'Disk/Switch' || substr(rel_path, 7);
        UPDATE games SET rel_path = 'Disk/Switch' || substr(rel_path, 7);";
    p.f.db.conn().execute_batch(sql).unwrap();
    assert_eq!(lacks(&p, &d, &id), [format!("Updates/{}", title(65536))]);
}

#[test]
fn licences_and_saves_are_not_items() {
    let mut p = Pair::new(&[
        (BASE, &body(0)),
        (&format!("{UPDATES}/{}", title(65536)), &body(1)),
        ("switch/Game/Updates/Game.tik", b"-"),
        ("switch/Game/Updates/title.keys", b"-"),
        ("switch/Game/Saves/slot.sav", b"-"),
    ]);
    let d = p.compared("console");
    let id = library_fx::ids(&p.f, &[BASE]).remove(0);
    let rels: Vec<String> = (parts(&p, &d, &id).items.into_iter())
        .map(|i| i.rel)
        .collect();
    assert_eq!(rels, [format!("Updates/{}", title(65536))]);
}

/// Out of the folder of its game: only what is in it says what it is of.
#[test]
fn an_update_beside_the_games_is_known_by_its_title() {
    let own = |v: u32| {
        let ticket = "01000000000108000000000000000005.tik";
        let seed = usize::try_from(v / 65536).unwrap();
        nsp(&[(ticket, &[1; 704]), ("b.nca", &noise(4000 + seed))]).bytes()
    };
    let rel = format!("{UPDATES}/{}", title(65536));
    for (there, want) in [(131_072, true), (65536, true), (0, false)] {
        let mut p = Pair::new(&[(BASE, &body(0)), (&rel, &own(65536))]);
        let card = p.path("console");
        put(&card, &format!("roms/{BASE}"), &body(0), T);
        put(
            &card,
            &format!("roms/switch/Loose [v{there}].nsp"),
            &own(there),
            T,
        );
        let d = p.compared("console");
        let id = library_fx::ids(&p.f, &[BASE]).remove(0);
        let has = parts(&p, &d, &id).items[0].on_device;
        assert_eq!(has, Some(want), "{there}");
    }
}
