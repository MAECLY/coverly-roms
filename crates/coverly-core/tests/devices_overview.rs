//! Every device in one table, as they were last read (devices spec §9.3).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use coverly_core::consoles::testing::nsp;
use coverly_core::devices::overview::{overview, Cell, Line, Only, Overview, OverviewQuery};
use coverly_core::devices::pairs::pair_by_hand;
use coverly_core::devices::store::{DevicePatch, SystemPatch};
use coverly_core::devices::view::Status;
use coverly_core::devices::Device;
use devices_fx::{noise, put, tree, zip_of, T};
use library_fx::rescan;
use pair::Pair;

fn of(p: &Pair) -> Overview {
    overview(&p.f.db).unwrap()
}

/// Each title with its cells.
fn cells(o: &Overview) -> Vec<(&str, Vec<Cell>)> {
    let of = |l: &'_ Line| l.cells.clone();
    o.rows.iter().map(|l| (&*l.title, of(l))).collect()
}

fn titles(o: &Overview, only: Only) -> Vec<String> {
    let q = OverviewQuery {
        only,
        ..OverviewQuery::default()
    };
    let page = o.page(&q, 0, 100);
    page.rows.into_iter().map(|l| l.title).collect()
}

fn turn_off(p: &mut Pair, d: &Device, system: &str) {
    let patch = DevicePatch {
        systems: vec![SystemPatch {
            system_id: system.into(),
            accepted: Some(false),
            ..SystemPatch::default()
        }],
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
}

/// `A`, `B` and `C` of `gba` and `D` of `nes`. One has `A` and `B`; Two has
/// `A`; Three was never read.
fn three() -> (Pair, [Device; 3]) {
    let mut p = Pair::new(&[
        ("gba/A.gba", &noise(500)),
        ("gba/B.gba", &noise(600)),
        ("gba/C.gba", &noise(700)),
        ("nes/D.nes", &noise(800)),
    ]);
    put(&p.path("One"), "roms/gba/A.gba", &noise(500), T);
    put(&p.path("One"), "roms/gba/B.gba", &noise(600), T);
    put(&p.path("Two"), "roms/gba/A.gba", &noise(500), T);
    put(&p.path("Three"), "roms/gba/C.gba", &noise(700), T);
    let (one, two) = (p.compared("One"), p.compared("Two"));
    let three = p.add("Three");
    (p, [one, two, three])
}

#[test]
fn each_game_says_where_it_is() {
    use Cell::{NeverRead, NotThere, Same};
    let (p, devices) = three();
    let before = tree(&p.f.base);
    let o = of(&p);
    assert_eq!(
        cells(&o),
        [
            ("A", vec![Same, Same, NeverRead]),
            ("B", vec![Same, NotThere, NeverRead]),
            ("C", vec![NotThere, NotThere, NeverRead]),
            ("D", vec![NotThere, NotThere, NeverRead]),
        ]
    );
    let of: Vec<_> = (o.devices.iter())
        .map(|d| (&*d.nickname, d.last_read_at, d.on.len(), d.maybe.len()))
        .collect();
    assert_eq!(
        of,
        [
            ("One", Some(2), 2, 0),
            ("Two", Some(2), 1, 0),
            ("Three", None, 0, 0)
        ]
    );
    assert_eq!(o.devices[2].id, devices[2].id);
    assert!(o.outdated.is_empty());
    // It looks at no card: they may be away.
    assert_eq!(tree(&p.f.base), before);
    std::fs::remove_dir_all(p.path("One")).unwrap();
    assert_eq!(overview(&p.f.db).unwrap().rows.len(), 4);
}

#[test]
fn a_filter_says_only_what_is_known() {
    let (p, [one, two, three]) = three();
    let o = of(&p);
    assert_eq!(titles(&o, Only::All), ["A", "B", "C", "D"]);
    assert_eq!(titles(&o, Only::In(one.id)), ["A", "B"]);
    assert_eq!(titles(&o, Only::In(two.id)), ["A"]);
    assert!(titles(&o, Only::In(three.id)).is_empty());
    assert!(titles(&o, Only::In("gone".into())).is_empty());
    // Three may have them: its column says that it was not read.
    assert_eq!(titles(&o, Only::Nowhere), ["C", "D"]);
    assert_eq!(titles(&o, Only::Different), ["B"]);
    assert!(titles(&o, Only::OnlyOnDevices).is_empty());
}

#[test]
fn nothing_is_nowhere_while_no_device_was_read() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500))]);
    p.add("One");
    let o = of(&p);
    assert_eq!(cells(&o), [("A", vec![Cell::NeverRead])]);
    assert!(titles(&o, Only::Nowhere).is_empty());
}

#[test]
fn by_text_system_and_page() {
    let (p, _) = three();
    let o = of(&p);
    let q = OverviewQuery {
        system: Some("gba".into()),
        ..OverviewQuery::default()
    };
    let page = o.page(&q, 1, 1);
    assert_eq!((page.total, &*page.rows[0].title), (3, "B"));
    // The systems to choose from do not go with the one that was chosen.
    assert_eq!(page.systems, [("gba".into(), 3), ("nes".into(), 1)]);
    let q = OverviewQuery {
        text: " d ".into(),
        ..OverviewQuery::default()
    };
    let page = o.page(&q, 0, 9);
    assert_eq!((page.total, &*page.rows[0].title), (1, "D"));
    assert!(o.page(&q, 5, 9).rows.is_empty());
}

#[test]
fn a_system_that_is_off_is_not_said_to_be_missing() {
    let (mut p, [one, ..]) = three();
    turn_off(&mut p, &one, "gba");
    turn_off(&mut p, &one, "nes");
    let o = of(&p);
    let first: Vec<Cell> = o.rows.iter().map(|l| l.cells[0]).collect();
    // What is there is there all the same.
    assert_eq!(
        first,
        [Cell::Same, Cell::Same, Cell::SystemOff, Cell::SystemOff]
    );
}

#[test]
fn what_is_not_sure_is_neither_there_nor_missing() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(70_000))]);
    let mut other = noise(70_000);
    let last = other.len() - 1;
    other[last] ^= 1;
    other[10] ^= 1;
    put(&p.path("One"), "roms/gba/A.gba", &other, T);
    let one = p.compared("One");
    let o = of(&p);
    assert_eq!(cells(&o), [("A", vec![Cell::Unsure])]);
    assert!(titles(&o, Only::In(one.id)).is_empty());
    assert!(titles(&o, Only::Nowhere).is_empty());
    let d = &o.devices[0];
    assert_eq!((d.on.len(), d.maybe.len()), (0, 1));
}

#[test]
fn an_old_comparison_says_so() {
    let (mut p, [one, two, _]) = three();
    // Another game has its place, of a size that the card does not have.
    put(&p.root(), "gba/A.gba", &noise(5000), T + 60);
    put(&p.root(), "gba/New.gba", &noise(900), T);
    rescan(&mut p.f, 3);
    let o = of(&p);
    assert_eq!(o.outdated, [one.id.clone(), two.id]);
    let said = cells(&o);
    assert_eq!(said[0].1[..2], [Cell::CompareAgain; 2], "{said:?}");
    let new = said.iter().find(|(t, _)| *t == "New").unwrap();
    assert_eq!(new.1[0], Cell::CompareAgain);
    assert!(!titles(&o, Only::Nowhere).contains(&"New".to_string()));
    assert!(!titles(&o, Only::In(one.id)).contains(&"A".to_string()));
}

#[test]
fn games_of_no_library_are_never_joined_by_their_name() {
    let (mut p, [one, two, _]) = three();
    for (d, n) in [(&one, "One"), (&two, "Two")] {
        put(&p.path(n), "roms/gba/Hack.gba", &noise(1234), T);
        p.read(d);
        p.gather(d, coverly_core::devices::gather::Again::Changed);
    }
    let o = of(&p);
    let hacks: Vec<&Line> = o.rows.iter().filter(|l| l.title == "Hack").collect();
    assert_eq!(hacks.len(), 2);
    // After the games of the library, and nothing is said of the others.
    assert!(o.rows[4..].iter().all(|l| l.game.is_none()));
    use Cell::{Blank, OnlyDevice};
    assert_eq!(hacks[0].cells, [OnlyDevice, Blank, Blank]);
    assert_eq!(hacks[1].cells, [Blank, OnlyDevice, Blank]);
    assert_eq!(titles(&o, Only::OnlyOnDevices), ["Hack", "Hack"]);
    assert!(titles(&o, Only::In(two.id)).contains(&"Hack".to_string()));
    assert!(!titles(&o, Only::Nowhere).contains(&"Hack".to_string()));
    assert!(!titles(&o, Only::Different).contains(&"Hack".to_string()));
}

/// The `A` of `gba` is not the `A` of `nes`.
#[test]
fn nor_with_a_game_of_the_library_that_it_is_not() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500))]);
    put(&p.path("One"), "roms/nes/A.nes", &noise(900), T);
    p.compared("One");
    let o = of(&p);
    assert_eq!(
        cells(&o),
        [("A", vec![Cell::NotThere]), ("A", vec![Cell::OnlyDevice])]
    );
    assert_eq!(o.rows[1].game, None);
}

#[test]
fn two_cards_of_a_device_are_one_column() {
    let (p, [one, two, _]) = three();
    let sql = |s: &str, a: &[&str]| {
        (p.f.db.conn())
            .execute(s, rusqlite::params_from_iter(a))
            .unwrap();
    };
    let card = &*two.storages[0].id;
    let moves = "UPDATE device_storages SET device_id = ?1, position = 1, last_read_at = 1
                 WHERE id = ?2";
    sql(moves, &[&one.id, card]);
    sql("DELETE FROM devices WHERE id = ?1", &[&two.id]);
    let o = of(&p);
    assert_eq!(o.devices.len(), 2);
    assert_eq!(o.rows[0].cells, [Cell::Same, Cell::NeverRead]);
    assert_eq!(o.rows.len(), 4);
    // Once, and with the date of the one that was read first.
    assert_eq!(
        (o.devices[0].on.len(), o.devices[0].last_read_at),
        (2, Some(1))
    );
    // What one card does not have may be in the one that was not read.
    let never = "UPDATE device_storages SET last_read_at = NULL WHERE id = ?1";
    sql(never, &[card]);
    let o = of(&p);
    assert_eq!(o.rows[1].cells[0], Cell::Same);
    assert_eq!(o.rows[2].cells[0], Cell::NeverRead);
    assert_eq!(o.devices[0].last_read_at, None);
}

#[test]
fn no_device_and_no_library() {
    let p = Pair::new(&[("gba/A.gba", &noise(500))]);
    let o = of(&p);
    assert_eq!(cells(&o), [("A", Vec::new())]);
    assert!(titles(&o, Only::Nowhere).is_empty());
    let tmp = tempfile::tempdir().unwrap();
    let db = coverly_core::library::LibraryDb::open(tmp.path()).unwrap();
    assert!(overview(&db).unwrap().rows.is_empty());
}

#[test]
fn a_game_that_left_the_library_is_only_on_the_device() {
    let (mut p, _) = three();
    std::fs::remove_file(p.root().join("gba/B.gba")).unwrap();
    rescan(&mut p.f, 3);
    let ids: Vec<String> =
        p.f.db
            .devices()
            .unwrap()
            .into_iter()
            .map(|d| d.id)
            .collect();
    for id in &ids[..2] {
        let dats = coverly_core::dedupe::source::NoDats;
        coverly_core::devices::pairs::pair_games(&mut p.f.db, id, &dats).unwrap();
    }
    let o = of(&p);
    let b: Vec<&Line> = o.rows.iter().filter(|l| l.title == "B").collect();
    assert_eq!(b.len(), 1);
    assert!(b[0].game.is_none());
    assert_eq!(b[0].cells[0], Cell::OnlyDevice);
}

fn column(o: &Overview, key: &str) -> serde_json::Value {
    serde_json::to_value(&o.devices[0]).unwrap()[key].clone()
}

fn first(o: &Overview) -> &'static str {
    o.rows[0].cells[0].as_str()
}

/// The pair is by name only, and the one of the device ends too soon.
#[test]
fn a_cut_one_that_is_not_sure_only_may_be_there() {
    let title = "Game [0100000000010000][v0]";
    let good = nsp(&[("a.tik", &[1; 704]), ("b.nca", &noise(50_000))]).bytes();
    let rel = format!("switch/{title}.nsp");
    let mut p = Pair::new(&[(&rel, &good)]);
    let cut = &good[..good.len() / 3];
    put(&p.path("One"), &format!("roms/{rel}"), cut, T);
    let one = p.compared("One");
    // Its own table says the same as before.
    assert_eq!(p.only(&one).status, Status::Incomplete);
    let o = of(&p);
    assert_eq!(first(&o), "unsure");
    assert!(titles(&o, Only::In(one.id.clone())).is_empty());
    assert!(titles(&o, Only::Nowhere).is_empty());
    assert_eq!((o.devices[0].on.len(), o.devices[0].maybe.len()), (0, 1));

    // Known to be that game, and cut there.
    let id = p.only(&one).device.unwrap().id;
    let sql = "UPDATE device_games SET relation = 'same' WHERE id = ?1";
    p.f.db.conn().execute(sql, [&id]).unwrap();
    let o = of(&p);
    assert_eq!(first(&o), "incomplete");
    assert_eq!(titles(&o, Only::In(one.id)).len(), 1);
}

/// The column is of the device: what the library has cut is not told there.
#[test]
fn a_cut_of_the_library_is_not_told_of_the_device() {
    let good = nsp(&[("a.tik", &[1; 704]), ("b.nca", &noise(50_000))]).bytes();
    let rel = "switch/Game [0100000000010000][v0].nsp";
    let mut p = Pair::new(&[(rel, &good[..good.len() / 3])]);
    put(&p.path("One"), &format!("roms/{rel}"), &good, T);
    let one = p.compared("One");
    let row = p.only(&one);
    assert_eq!(row.status, Status::Incomplete);
    assert!(row.library.unwrap().incomplete && !row.device.unwrap().incomplete);
    assert_eq!(first(&of(&p)), "unsure");
    let sql = "UPDATE device_games SET relation = 'other-version'";
    p.f.db.conn().execute(sql, []).unwrap();
    assert_eq!(first(&of(&p)), "other-version");
}

/// Nobody knows whether the library has it, and it is there for certain.
#[test]
fn a_game_without_a_pair_is_on_its_device() {
    let mut p = Pair::new(&[("gba/Zip.zip", &zip_of("Zip.gba", &noise(5_000)))]);
    let mut other = noise(5_000);
    *other.last_mut().unwrap() ^= 1;
    put(&p.path("One"), "roms/gba/Hack.gba", &other, T);
    put(&p.path("One"), "roms/gba/Sure.gba", &noise(900_000), T);
    let one = p.compared("One");
    let o = of(&p);
    assert_eq!(titles(&o, Only::In(one.id.clone())), ["Hack", "Sure"]);
    assert_eq!(titles(&o, Only::OnlyOnDevices), ["Sure"]);
    assert_eq!(column(&o, "unsettled"), 1);
    // Read whole, it is another game.
    p.twins(&one);
    let o = of(&p);
    assert_eq!(titles(&o, Only::OnlyOnDevices), ["Hack", "Sure"]);
    assert_eq!(column(&o, "unsettled"), 0);
}

#[test]
fn what_the_user_paired_is_there() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500)), ("gba/B.gba", &noise(600))]);
    put(&p.path("One"), "roms/gba/Another.gba", &noise(900), T);
    put(&p.path("Two"), "roms/gba/A.gba", &noise(500), T);
    let (one, two) = (p.compared("One"), p.compared("Two"));
    let ids = library_fx::ids(&p.f, &["gba/A.gba"]);
    let rows = p.rows(&one).rows;
    let there = (rows.iter().find_map(|r| r.device.as_ref())).unwrap();
    pair_by_hand(&mut p.f.db, &there.id, Some(&ids[0])).unwrap();
    let paired = p.rows(&one).rows.into_iter().find(|r| r.by_user).unwrap();
    assert!(matches!(paired.status, Status::Unsure | Status::Unchecked));
    let o = of(&p);
    assert_eq!(o.rows[0].cells[0].as_str(), "by-user");
    assert_eq!(titles(&o, Only::In(one.id)), ["A"]);
    assert_eq!(titles(&o, Only::In(two.id)), ["A"]);
    assert_eq!((o.devices[0].on.len(), o.devices[0].maybe.len()), (1, 0));
    // It says nothing of the bytes: nobody knows that they are different.
    assert!(titles(&o, Only::Different).is_empty());
}

#[test]
fn a_doubt_stays_with_its_system_off() {
    let mut p = Pair::new(&[("gba/Zip.zip", &zip_of("Zip.gba", &noise(5_000)))]);
    put(&p.path("One"), "roms/gba/Loose.gba", &noise(5_000), T);
    let one = p.compared("One");
    turn_off(&mut p, &one, "gba");
    let o = of(&p);
    assert_eq!(first(&o), "compare-again");
    assert!(titles(&o, Only::Nowhere).is_empty());
    assert_eq!(o.devices[0].maybe.len(), 1);
    assert_eq!(column(&o, "off"), serde_json::json!(["gba"]));
}

#[cfg(unix)]
#[test]
fn the_links_that_were_not_read_are_told() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500))]);
    put(&p.path("One"), "roms/nes/B.nes", &noise(600), T);
    put(&p.path("elsewhere"), "A.gba", &noise(500), T);
    let to = p.path("One/roms/gba");
    std::os::unix::fs::symlink(p.path("elsewhere"), to).unwrap();
    p.compared("One");
    let links = serde_json::json!(["roms/gba"]);
    assert_eq!(column(&of(&p), "skipped_links"), links);
}

/// An update without its game in the library, and with it on the card: it is
/// there, as a part of the game.
#[test]
fn an_update_beside_its_game_on_the_card() {
    let (base, update) = ("0100000000010000", "0100000000010800");
    let file = |id: &str, n: usize| {
        let ticket = format!("{id}0000000000000001.tik");
        nsp(&[(&*ticket, &[1; 704]), ("b.nca", &noise(4000 + n))]).bytes()
    };
    let (b, u) = (
        format!("switch/Game/Game [{base}][v0].nsp"),
        format!("switch/Game/Updates/Game [{update}][v65536].nsp"),
    );
    let mut p = Pair::new(&[(&u, &file(update, 2))]);
    put(&p.path("One"), &format!("roms/{b}"), &file(base, 1), T);
    put(&p.path("One"), &format!("roms/{u}"), &file(update, 2), T);
    p.compared("One");
    // Nobody compared it with what is beside the game.
    let o = of(&p);
    assert_eq!(
        (o.rows[0].game.is_some(), first(&o)),
        (true, "compare-again")
    );
    assert!(titles(&o, Only::Nowhere).is_empty());
}

/// What is in a folder that no system claims was not read.
#[test]
fn the_folders_of_no_system_are_told() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500))]);
    put(&p.path("One"), "roms/gba/A.gba", &noise(500), T);
    put(&p.path("One"), "roms/Mis juegos/B.gba", &noise(600), T);
    let one = p.compared("One");
    let folders = |p: &Pair| column(&of(p), "unknown_folders");
    assert_eq!(folders(&p), serde_json::json!(["Mis juegos"]));
    // The next read says what there is then.
    std::fs::remove_dir_all(p.path("One/roms/Mis juegos")).unwrap();
    p.read(&one);
    assert_eq!(folders(&p), serde_json::json!([]));
}

/// A read of before did not keep them: what it lacks may be in one of them.
#[test]
fn without_its_folders_nothing_is_said_to_be_missing() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500)), ("nes/B.nes", &noise(600))]);
    put(&p.path("One"), "roms/gba/A.gba", &noise(500), T);
    let one = p.compared("One");
    let sql = "UPDATE device_storages SET folders_json = NULL";
    p.f.db.conn().execute(sql, []).unwrap();
    let o = of(&p);
    assert_eq!(
        cells(&o),
        [("A", vec![Cell::Same]), ("B", vec![Cell::CompareAgain])]
    );
    assert!(titles(&o, Only::Nowhere).is_empty());
    assert_eq!(o.devices[0].maybe.len(), 1);
    p.read(&one);
    assert_eq!(titles(&of(&p), Only::Nowhere), ["B"]);
}

/// Two games with one title and one system, on one device.
#[test]
fn the_lines_of_a_device_have_an_id_that_stays() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500))]);
    put(&p.path("One"), "roms/gba/x/Hack.gba", &noise(700), T);
    put(&p.path("One"), "roms/gba/y/Hack.gba", &noise(800), T);
    let one = p.compared("One");
    let ids = |p: &Pair| -> Vec<Option<String>> {
        let rows = serde_json::to_value(of(p).rows).unwrap();
        (rows.as_array().unwrap().iter())
            .map(|r| r["device_game"].as_str().map(str::to_string))
            .collect()
    };
    let before = ids(&p);
    assert_eq!(before.len(), 3);
    assert!(before[0].is_none() && before[1].is_some() && before[2].is_some());
    assert_ne!(before[1], before[2]);
    p.read(&one);
    assert_eq!(ids(&p), before);
}
