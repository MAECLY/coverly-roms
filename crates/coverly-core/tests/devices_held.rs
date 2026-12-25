//! What was removed on the console is not copied again unasked (devices spec
//! V29).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use coverly_core::devices::choice::{take_all, GameAnswer, Goes};
use coverly_core::devices::draft::{choice, on_device, take_draft, Draft, Which};
use coverly_core::devices::follow::{evaluate, follow, followed_collections};
use coverly_core::devices::gather::Again;
use coverly_core::devices::identity::Answers;
use coverly_core::devices::kept::{store_read, Stored};
use coverly_core::devices::read::read_storage;
use coverly_core::devices::view::{pick_filter, DeviceRow, RowsQuery, Shown, Todo, Will};
use coverly_core::devices::Device;
use devices_fx::{copy_tree, noise, put, T};
use pair::{all, pick_games, Pair};

const FILLER: usize = 20;

/// A card that had all the library but `new`, recognised by itself, from
/// which the user removed `gone`.
fn removed(files: &[&str], new: &[&str], gone: &[&str]) -> (Pair, Device) {
    let bodies: Vec<(String, Vec<u8>)> = (files.iter().map(|f| f.to_string()))
        .chain((0..FILLER).map(|i| format!("nes/Other {i}.nes")))
        .enumerate()
        .map(|(i, rel)| (rel, noise(1000 + i)))
        .collect();
    let all: Vec<(&str, &[u8])> = (bodies.iter()).map(|(r, b)| (&**r, &**b)).collect();
    let mut p = Pair::new(&all);
    copy_tree(&p.root(), &p.path("console/roms"));
    for rel in new {
        std::fs::remove_file(p.path("console/roms").join(rel)).unwrap();
    }
    let d = p.compared("console");
    p.answers = Answers::default();
    for rel in gone {
        std::fs::remove_file(p.path("console/roms").join(rel)).unwrap();
    }
    again(&mut p, &d);
    (p, d)
}

fn again(p: &mut Pair, d: &Device) {
    p.read(d);
    p.gather(d, Again::Changed);
}

fn put_back(p: &Pair, rel: &str, at: &str) {
    let body = std::fs::read(p.root().join(rel)).unwrap();
    put(&p.path("console/roms"), at, &body, T);
}

fn row(p: &Pair, d: &Device, title: &str) -> DeviceRow {
    let of = |r: &DeviceRow| r.library.as_ref().is_some_and(|l| l.title == title);
    let mut rows = p.rows(d).rows;
    rows.remove(rows.iter().position(of).unwrap())
}

fn held(p: &Pair) -> i64 {
    let sql = "SELECT count(*) FROM device_held";
    p.f.db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

fn id(p: &Pair, rel: &str) -> Vec<String> {
    library_fx::ids(&p.f, &[rel])
}

fn take(p: &mut Pair, d: &Device, rel: &str, yes: bool) {
    let ids = id(p, rel);
    pick_games(&mut p.f.db, &d.id, &ids, yes, &GameAnswer::default()).unwrap();
}

#[test]
fn a_game_that_was_there_before_coverly_is_held() {
    let (p, d) = removed(&["gba/A.gba", "gba/B.gba"], &[], &["gba/A.gba"]);
    let a = row(&p, &d, "A");
    assert_eq!((a.will, a.held_since), (Will::Held, Some(2)));
    let b = row(&p, &d, "B");
    assert_eq!((b.will, b.held_since), (Will::Nothing, None));
    let rows = p.page(&d, &all());
    assert_eq!((rows.held, rows.to_copy, rows.space.games), (1, 0, 0));
}

#[test]
fn with_the_whole_library_and_with_a_collection_too() {
    let (mut p, d) = removed(
        &["gba/A.gba", "gba/New.gba"],
        &["gba/New.gba"],
        &["gba/A.gba"],
    );
    take_all(&mut p.f.db, &d.id, true).unwrap();
    assert_eq!(row(&p, &d, "A").goes, Goes::Everything);
    assert_eq!(row(&p, &d, "A").will, Will::Held);
    assert_eq!(row(&p, &d, "New").will, Will::Copy);
    take_all(&mut p.f.db, &d.id, false).unwrap();

    let a = id(&p, "gba/A.gba").remove(0);
    let sql = format!(
        "INSERT INTO collections (id, library_id, kind, name, name_norm, position, created_at, updated_at)
           SELECT 'c', id, 'manual', 'C', 'c', 0, 1, 1 FROM libraries;
         INSERT INTO collection_members VALUES ('c', '{a}', 1, 1);"
    );
    p.f.db.conn().execute_batch(&sql).unwrap();
    follow(&mut p.f.db, &d.id, &["c".to_string()]).unwrap();
    let collections = followed_collections(&p.f.db, &d.id).unwrap();
    let q = RowsQuery {
        followed: evaluate(&p.f.db, &collections, None).unwrap(),
        ..all()
    };
    let rows = p.page(&d, &q);
    let of = |r: &&DeviceRow| r.library.as_ref().is_some_and(|l| l.id == a);
    let row = rows.rows.iter().find(of).unwrap();
    assert_eq!((row.goes, row.will), (Goes::Collection, Will::Held));
}

const USA: &str = "snes/Night (USA).sfc";
const REV: &str = "snes/Night (USA) (Rev 1).sfc";

#[test]
fn the_other_version_is_not_offered_instead() {
    let (mut p, d) = removed(&[USA, REV], &[REV], &[USA]);
    take_all(&mut p.f.db, &d.id, true).unwrap();
    assert_eq!(row(&p, &d, "Night (USA)").will, Will::Held);
    let other = row(&p, &d, "Night (USA) (Rev 1)");
    assert_eq!((other.will, other.held_since), (Will::Nothing, Some(2)));
    assert_eq!(other.instead.as_deref(), Some("Night (USA)"));
    assert_eq!(p.rows(&d).to_copy, 0);
    let game = &id(&p, REV)[0];
    let on = on_device(&p.f.db, &d.id, &p.offline, &all(), game).unwrap();
    assert_eq!((on.instead, on.held_since), (other.instead, Some(2)));
}

#[test]
fn one_picked_by_hand_goes() {
    let (mut p, d) = removed(&[USA, REV], &[REV], &[USA]);
    take(&mut p, &d, REV, true);
    assert_eq!(row(&p, &d, "Night (USA) (Rev 1)").will, Will::Copy);
    // And the one that was removed, when it is asked for.
    let (mut p, d) = removed(&["gba/A.gba"], &[], &["gba/A.gba"]);
    take(&mut p, &d, "gba/A.gba", true);
    assert_eq!((row(&p, &d, "A").will, held(&p)), (Will::Copy, 0));
}

#[test]
fn an_answered_or_cut_read_holds_nothing() {
    let (mut p, d) = removed(&["gba/A.gba"], &[], &[]);
    std::fs::remove_file(p.path("console/roms/gba/A.gba")).unwrap();
    p.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    let storage = d.storages[0].id.clone();
    assert!(read_storage(&p.f.db, &storage, &p.env(), &mut |_| {}).is_err());
    p.cancel.store(false, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(held(&p), 0);

    let path = p.path("console");
    p.f.fake.unmount(&path);
    p.f.fake.mount(&path, "uuid:ANOTHER");
    let stored = p.f.db.device_storage(&storage).unwrap();
    p.answers.say(&p.f.fake, &path, &stored);
    again(&mut p, &d);
    assert_eq!(held(&p), 0);
}

/// An answer may be of another card: what it has frees nothing either.
#[test]
fn an_answered_read_frees_nothing() {
    let (mut p, d) = removed(&["gba/A.gba"], &[], &["gba/A.gba"]);
    let path = p.path("console");
    p.f.fake.unmount(&path);
    p.f.fake.mount(&path, "uuid:ANOTHER");
    put_back(&p, "gba/A.gba", "gba/A.gba");
    let stored = p.f.db.device_storage(&d.storages[0].id).unwrap();
    p.answers.say(&p.f.fake, &path, &stored);
    again(&mut p, &d);
    assert_eq!(held(&p), 1);
}

#[test]
fn many_missing_hold_nothing_until_answered() {
    let (mut p, d) = removed(&["gba/A.gba"], &[], &[]);
    // The sample is still there: it is that card, without a whole system.
    let mut read = read_storage(&p.f.db, &d.storages[0].id, &p.env(), &mut |_| {}).unwrap();
    read.games.retain(|g| g.game.system_id != "nes");
    let asks = store_read(&mut p.f.db, &read, false, 3).unwrap();
    assert!(matches!(asks, Stored::ManyMissing { .. }));
    assert_eq!((held(&p), p.rows(&d).to_copy), (0, 0));
    store_read(&mut p.f.db, &read, true, 3).unwrap();
    assert_eq!(held(&p), FILLER as i64);
}

#[test]
fn it_is_let_go_when_it_is_there_again() {
    // At its place, and at another one.
    for at in ["gba/A.gba", "gba/Mine/Other name.gba"] {
        let (mut p, d) = removed(&["gba/A.gba"], &[], &["gba/A.gba"]);
        assert_eq!(held(&p), 1);
        put_back(&p, "gba/A.gba", at);
        again(&mut p, &d);
        assert_eq!(
            (held(&p), row(&p, &d, "A").will),
            (0, Will::Nothing),
            "{at}"
        );
    }
}

#[test]
fn one_that_changed_its_place_is_not_removed() {
    let (mut p, d) = removed(&["gba/A.gba"], &[], &[]);
    std::fs::remove_file(p.path("console/roms/gba/A.gba")).unwrap();
    put_back(&p, "gba/A.gba", "gba/Mine/A.gba");
    again(&mut p, &d);
    assert_eq!(held(&p), 0);
}

#[test]
fn take_no_more_leaves_a_no_only_if_something_would_take_it() {
    for (everything, no) in [(false, 0), (true, 1)] {
        let (mut p, d) = removed(&["gba/A.gba"], &[], &["gba/A.gba"]);
        take_all(&mut p.f.db, &d.id, everything).unwrap();
        take(&mut p, &d, "gba/A.gba", false);
        let sql = "SELECT count(*) FROM device_picks WHERE take = 0";
        let n: i64 = p.f.db.conn().query_row(sql, [], |r| r.get(0)).unwrap();
        assert_eq!((n, held(&p)), (no, 0));
        assert_eq!(row(&p, &d, "A").will, Will::Nothing);
    }
}

/// One that was chosen went; the other only was not to be asked about.
#[test]
fn a_no_says_how_many_were_let_go() {
    let none = GameAnswer::default();
    for (chosen, games, freed) in [(false, 0, 1), (true, 1, 0)] {
        let (mut p, d) = removed(&["gba/A.gba"], &[], &[]);
        if chosen {
            take(&mut p, &d, "gba/A.gba", true);
        }
        std::fs::remove_file(p.path("console/roms/gba/A.gba")).unwrap();
        again(&mut p, &d);
        let a = row(&p, &d, "A");
        assert_eq!((a.goes == Goes::Picked, a.will), (chosen, Will::Held));
        let ids = id(&p, "gba/A.gba");
        let out = pick_games(&mut p.f.db, &d.id, &ids, false, &none).unwrap();
        assert_eq!((out.games, out.freed), (games, freed));
        // A second time there is nothing.
        let out = pick_games(&mut p.f.db, &d.id, &ids, false, &none).unwrap();
        assert_eq!((out.games, out.freed), (0, 0));
    }
}

/// Taking everything that is on screen is not asking for what was removed.
#[test]
fn a_whole_filter_leaves_it_out_unless_it_is_the_filter() {
    let (p, d) = removed(
        &["gba/A.gba", "gba/New.gba"],
        &["gba/New.gba"],
        &["gba/A.gba"],
    );
    let of_gba = RowsQuery {
        system: Some("gba".into()),
        ..all()
    };
    let only = RowsQuery {
        todo: Some(Todo::Held),
        ..all()
    };
    for (q, taken, left) in [(&of_gba, "New", 1), (&only, "A", 0)] {
        let page = p.page(&d, q);
        assert_eq!(page.takeable, 1, "{taken}");
        let shown = Shown {
            query: q,
            stamp: &page.stamp,
            except: &[],
        };
        let panel = choice(&p.f.db, &d.id, &p.offline, q, Which::Filter(shown)).unwrap();
        let titles: Vec<&str> = panel.games.iter().map(|g| &*g.title).collect();
        assert_eq!(titles, [taken]);
        let none = GameAnswer::default();
        pick_filter(&p.f.db, &d.id, &p.offline, shown, true, &none).unwrap();
        assert_eq!((row(&p, &d, taken).will, held(&p)), (Will::Copy, left));
    }
}

/// Another version, removed to make room for this one, or a copy that was
/// cut, removed to get a good one.
#[test]
fn only_a_whole_copy_of_the_same_game_is_held() {
    let (mut p, d) = removed(&["gba/A.gba"], &[], &[]);
    let sql = "UPDATE device_games SET relation = ?1, whole = ?2 WHERE rel_path LIKE '%/A.gba'";
    for (relation, whole, n) in [
        ("other-version", Some("yes"), 0),
        ("other-format", Some("yes"), 0),
        ("unsure", None, 0),
        ("same", Some("no-device"), 0),
        ("same", Some("no-both"), 0),
        ("same", Some("no-library"), 1),
        ("same", Some("yes"), 1),
        // Nobody can tell of most discs.
        ("same", None, 1),
    ] {
        put_back(&p, "gba/A.gba", "gba/A.gba");
        again(&mut p, &d);
        let conn = p.f.db.conn();
        conn.execute(sql, (relation, whole)).unwrap();
        std::fs::remove_file(p.path("console/roms/gba/A.gba")).unwrap();
        again(&mut p, &d);
        assert_eq!(held(&p), n, "{relation} {whole:?}");
    }
}

/// A playlist that the user adds on the card makes one game of the discs.
#[test]
fn discs_that_are_now_of_a_playlist_are_not_removed() {
    let discs = ["psx/Duo (Disc 1).chd", "psx/Duo (Disc 2).chd"];
    let (mut p, d) = removed(&discs, &[], &[]);
    let list = b"Duo (Disc 1).chd\nDuo (Disc 2).chd\n";
    put(&p.path("console/roms"), "psx/Duo.m3u", list, T);
    again(&mut p, &d);
    assert_eq!(held(&p), 0);
}

/// What goes with it can be said, and it stays removed.
#[test]
fn answering_its_parts_does_not_ask_for_it() {
    let (p, d) = removed(&["gba/A.gba"], &[], &["gba/A.gba"]);
    for (keep, left) in [(true, 1), (false, 0)] {
        let draft = Draft {
            games: id(&p, "gba/A.gba"),
            keep,
            ..Draft::default()
        };
        take_draft(&p.f.db, &d.id, &all(), &draft).unwrap();
        assert_eq!(held(&p), left);
    }
}
