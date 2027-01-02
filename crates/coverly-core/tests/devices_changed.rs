//! What the console changed of what Coverly left there, and what the library
//! does not have any more (devices spec V13, §9.2).

#[path = "devices_fx/changing.rs"]
mod changing;
#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;
#[path = "devices_fx/removing.rs"]
mod removing;

use changing::{plan_of, try_change, undo};
use copying::{borrowed, small, Copying, File};
use coverly_core::consoles::testing::ps3_sfo;
use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::change::NotChanged;
use coverly_core::devices::choice::{GameAnswer, Goes};
use coverly_core::devices::view::{
    decide_games, Decide, Decision, DeviceRow, RowsQuery, Status, Todo, Will,
};
use coverly_core::devices::Device;
use devices_fx::{noise, put, set_date, zip_of, T};
use removing::{contents, copied, kept, look, nothing_is_lost};

const OWN: &str = "snes/Game.sfc";
const THERE: &str = "roms/snes/Game.sfc";
/// More than what is read of a file to know it.
const BIG: usize = 200_000;

/// Other bytes of the same size.
fn others(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().map(|b| b ^ 0x5a).collect()
}

/// A game that Coverly copied, with enough beside it to know the card.
fn one(size: usize) -> Copying {
    let rest: Vec<(String, Vec<u8>)> = (0..12)
        .map(|n| (format!("gb/Rest {n}.gb"), noise(2000 + n)))
        .collect();
    let mut own: Vec<File> = borrowed(&rest);
    own.push((OWN, noise(size)));
    copied(&own)
}

fn on_card(c: &Copying, rel: &str, bytes: &[u8]) {
    put(&c.card(), rel, bytes, T + 1000);
}

fn in_library(c: &mut Copying, rel: &str, bytes: &[u8]) {
    put(&c.p.root(), rel, bytes, T + 2000);
    library_fx::rescan(&mut c.p.f, 5);
}

fn page(c: &Copying, q: RowsQuery) -> coverly_core::devices::view::DeviceRows {
    c.p.page(&c.d, &RowsQuery { limit: 100, ..q })
}

/// The row of the game of the card, or of the library, at `rel`.
fn row_at(c: &Copying, rel: &str) -> DeviceRow {
    let rows = page(c, RowsQuery::default()).rows;
    let is = |r: &DeviceRow| {
        let sides = [&r.device, &r.library];
        sides.into_iter().flatten().any(|s| s.rel_path == rel)
    };
    rows.into_iter().find(is).unwrap()
}

fn row(c: &Copying) -> DeviceRow {
    row_at(c, THERE)
}

#[test]
fn a_game_that_the_console_changed_says_so() {
    for new in [noise(900), others(&noise(700))] {
        let mut c = one(700);
        assert_eq!(row(&c).status, Status::Same);
        on_card(&c, THERE, &new);
        look(&mut c);
        let r = row(&c);
        assert_eq!((r.status, r.changed_both), (Status::Changed, false));
        assert!(!r.was_in_library);
        // What is there stays as it is until the user says so.
        assert_eq!((r.goes, r.will), (Goes::AsIs, Will::Nothing));
        pick(&mut c, THERE);
        assert_eq!(row(&c).will, Will::Decide);
    }
}

/// The user wants the library's there.
fn pick(c: &mut Copying, rel: &str) {
    let id = row_at(c, rel).library.unwrap().id;
    pair::pick_games(&mut c.p.f.db, &c.d.id, &[id], true, &GameAnswer::default()).unwrap();
}

/// Nobody read it yet: a date, or a size, is no proof.
#[test]
fn what_was_not_read_is_not_said_to_have_changed() {
    for new in [noise(900), others(&noise(700)), noise(700)] {
        let mut c = one(700);
        on_card(&c, THERE, &new);
        let d: Device = c.d.clone();
        c.p.read(&d);
        assert_eq!(row(&c).status, Status::Unchecked);
    }
}

#[test]
fn another_date_alone_is_no_change() {
    let mut c = one(700);
    set_date(&c.card().join(THERE), T + 1000);
    look(&mut c);
    assert_eq!(row(&c).status, Status::Same);
}

/// Only its start was read, and the library's was never read whole: which of
/// the two changed is not known.
#[test]
fn a_big_one_is_told_when_the_library_s_is_known() {
    let mut c = one(BIG);
    on_card(&c, THERE, &others(&noise(BIG)));
    look(&mut c);
    assert_eq!(row(&c).status, Status::Unsure);
    let sum = format!("{:08x}", crc32fast::hash(&noise(BIG)));
    let known = "UPDATE files SET crc32 = ?1 WHERE rel_path = ?2";
    assert_eq!(c.p.f.db.conn().execute(known, [&*sum, OWN]).unwrap(), 1);
    look(&mut c);
    let r = row(&c);
    assert_eq!((r.status, r.changed_both), (Status::Changed, false));
}

#[test]
fn one_read_whole_is_told_too() {
    let mut c = one(BIG);
    // Past what is read by itself.
    let mut new = noise(BIG);
    new[BIG - 10] ^= 1;
    on_card(&c, THERE, &new);
    look(&mut c);
    assert_eq!(row(&c).status, Status::Same);
    let id = row(&c).device.unwrap().id;
    let env = c.p.env();
    let sides = coverly_core::devices::pairs::check_game;
    let mut db = coverly_core::library::LibraryDb::open(&c.p.path("db")).unwrap();
    sides(&mut db, &id, &env, &NoDats, &mut |_, _| {}).unwrap();
    assert_eq!(row(&c).status, Status::Changed);
}

#[test]
fn a_change_of_the_library_alone_is_not_of_the_console() {
    let mut c = one(700);
    in_library(&mut c, OWN, &noise(950));
    look(&mut c);
    assert_eq!(row(&c).status, Status::Unsure);
}

#[test]
fn both_changed() {
    let mut c = one(700);
    on_card(&c, THERE, &noise(900));
    in_library(&mut c, OWN, &noise(950));
    look(&mut c);
    let r = row(&c);
    assert_eq!((r.status, r.changed_both), (Status::Changed, true));

    // To the same.
    on_card(&c, THERE, &noise(950));
    look(&mut c);
    assert_eq!(row(&c).status, Status::Same);
}

/// What is not proven of what was left says nothing.
#[test]
fn a_copy_that_was_not_checked_proves_nothing() {
    let mut c = one(700);
    (c.p.f.db.conn())
        .execute("UPDATE device_left SET verified = 0", [])
        .unwrap();
    on_card(&c, THERE, &noise(900));
    look(&mut c);
    assert_eq!(row(&c).status, Status::Unsure);
}

/// One that the user put there is another copy, and nobody changed it.
#[test]
fn what_coverly_did_not_leave_did_not_change() {
    let mut c = removing::with(&[(OWN, noise(700))], &[(THERE, noise(900))]);
    look(&mut c);
    assert_eq!(row(&c).status, Status::Unsure);
}

#[test]
fn one_that_coverly_unpacked_is_as_it_was_left() {
    let zip = zip_of("Game.d88", &noise(3000));
    let mut c = Copying::of("esde", "ROMs", &[("pc88/Game.zip", zip)], &[]);
    c.copy();
    look(&mut c);
    c.p.twins(&c.d.clone());
    let at = "ROMs/pc88/Game.d88";
    assert!(matches!(
        row_at(&c, at).status,
        Status::Same | Status::OtherFormat
    ));
    assert_eq!(row_at(&c, at).will, Will::Nothing);
    on_card(&c, at, &noise(3100));
    look(&mut c);
    let r = row_at(&c, at);
    assert_eq!((r.status, r.changed_both), (Status::Changed, false));
}

/// Playing is not changing the game.
#[test]
fn a_save_in_a_folder_game_is_no_change() {
    const EBOOT: &str = "roms/ps3/Game.ps3/PS3_GAME/USRDIR/EBOOT.BIN";
    const SAVE: &str = "PS3_GAME/USRDIR/savedata/auto.sav";
    let own = || {
        vec![
            ("ps3/Game/PS3_GAME/PARAM.SFO", ps3_sfo("BLES00001", "DG")),
            ("ps3/Game/PS3_GAME/USRDIR/EBOOT.BIN", noise(900)),
            ("ps3/Game/PS3_GAME/USRDIR/savedata/auto.sav", noise(50)),
        ]
    };
    let game = "roms/ps3/Game.ps3";
    let mut c = copied(&own());
    assert_eq!(row_at(&c, game).status, Status::Same);
    on_card(&c, &format!("{game}/{SAVE}"), &noise(80));
    look(&mut c);
    assert_ne!(row_at(&c, game).status, Status::Changed);

    on_card(&c, EBOOT, &noise(950));
    look(&mut c);
    assert_eq!(row_at(&c, game).status, Status::Changed);
}

#[test]
fn with_the_library_away_it_is_known_all_the_same() {
    let mut c = one(700);
    on_card(&c, THERE, &noise(900));
    look(&mut c);
    c.p.offline.insert(c.p.f.root.clone());
    let r = row(&c);
    assert!(r.library_offline);
    assert_eq!((r.status, r.changed_both), (Status::Changed, false));
}

#[test]
fn a_game_that_moved_in_the_library_is_still_there() {
    let mut c = one(700);
    std::fs::create_dir_all(c.p.root().join("snes/Sub")).unwrap();
    std::fs::rename(c.p.root().join(OWN), c.p.root().join("snes/Sub/Game.sfc")).unwrap();
    library_fx::rescan(&mut c.p.f, 5);
    look(&mut c);
    let r = row(&c);
    assert_eq!((r.status, r.was_in_library), (Status::Same, false));
}

#[test]
fn one_that_the_library_has_no_more() {
    let mut c = one(700);
    std::fs::remove_file(c.p.root().join(OWN)).unwrap();
    library_fx::rescan(&mut c.p.f, 5);
    look(&mut c);
    let r = row(&c);
    assert_eq!((r.status, r.was_in_library), (Status::OnlyDevice, true));

    // What is there now is not that one.
    on_card(&c, THERE, &noise(900));
    look(&mut c);
    let r = row(&c);
    assert_eq!((r.status, r.was_in_library), (Status::OnlyDevice, false));
}

#[test]
fn one_that_was_never_in_the_library() {
    let c = removing::with(&[], &[(THERE, noise(900))]);
    let r = row(&c);
    assert_eq!((r.status, r.was_in_library), (Status::OnlyDevice, false));
}

#[test]
fn it_is_counted_and_filtered() {
    let mut c = copied(&borrowed(&small(6)));
    for n in 0..2 {
        on_card(&c, &format!("roms/snes/Game 00{n}.sfc"), &noise(5000 + n));
    }
    look(&mut c);
    for n in 0..2 {
        pick(&mut c, &format!("roms/snes/Game 00{n}.sfc"));
    }
    let all = page(&c, RowsQuery::default());
    assert_eq!(all.counts.get(&Status::Changed), Some(&2));
    assert_eq!(all.counts.values().sum::<usize>(), all.total);
    assert_eq!(all.to_decide, 2);
    let only = page(
        &c,
        RowsQuery {
            status: Some(Status::Changed),
            ..RowsQuery::default()
        },
    );
    assert_eq!(only.total, 2);
    assert_eq!(Status::parse("changed"), Some(Status::Changed));
}

/// The library's comes back to the card, and the one of the console is kept
/// before anything is written there.
#[test]
fn putting_back_the_library_s_keeps_the_changed_one() {
    let mut c = one(700);
    on_card(&c, THERE, &noise(900));
    look(&mut c);
    let had = contents(&c.card());
    let plan = plan_of(&c);
    let changed: Vec<&str> = plan.changes.iter().map(|g| &*g.out.title).collect();
    assert_eq!(changed, ["Game"], "{:?}", plan.left);
    let done = try_change(&mut c, &plan).unwrap();
    assert_eq!(done.changed.len(), 1, "{done:?}");
    assert!(done.changed[0].kept);
    assert_eq!(std::fs::read(c.card().join(THERE)).unwrap(), noise(700));
    assert_eq!(kept(&c).len(), 1);
    nothing_is_lost(&c, &had, "after it");
    look(&mut c);
    assert_eq!(row(&c).status, Status::Same);

    undo(&mut c);
    assert_eq!(std::fs::read(c.card().join(THERE)).unwrap(), noise(900));
}

/// The others of the card have nothing to change for.
#[test]
fn one_that_only_may_be_another_does_not_change() {
    let mut c = removing::with(&[(OWN, noise(700))], &[(THERE, noise(900))]);
    look(&mut c);
    let plan = plan_of(&c);
    assert!(plan.changes.is_empty());
    assert_eq!(plan.left[0].why, NotChanged::NotAnother);
}

#[test]
fn keeping_the_console_s_ends_the_question() {
    let mut c = one(700);
    on_card(&c, THERE, &noise(900));
    look(&mut c);
    pick(&mut c, THERE);
    let id = row(&c).library.unwrap().id;
    let of = [id];
    let decide = Decide::Games(&of, &RowsQuery::default());
    let offline = c.p.offline.clone();
    let out = decide_games(&c.p.f.db, &c.d.id, &offline, decide, Decision::KeepTheirs).unwrap();
    assert_eq!((out.done, out.left), (1, 0));
    let r = row(&c);
    assert_eq!((r.status, r.will), (Status::Changed, Will::Nothing));
    let asked = RowsQuery {
        todo: Some(Todo::ToDecide),
        ..RowsQuery::default()
    };
    assert_eq!(page(&c, asked).total, 0);
}
