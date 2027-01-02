//! What the card and the library do not agree on, its answers, and both
//! directions in one go (devices spec §9.2, §19).

#[path = "devices_fx/both.rs"]
mod both;
#[path = "devices_fx/bringing.rs"]
mod bringing;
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

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use both::{both_while, kind, one, pairs, picks, run, run_with, shown, state, try_both};
use bringing::{job_of, there, try_undo};
use copying::{borrowed, once_at, Copying, File, CUE};
use coverly_core::consoles::testing::{nsp, ps3_sfo};
use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::both::{
    resolve_answers, Answer, Answers, BothPlan, Conflict, Shown, ThenBring,
};
use coverly_core::devices::bring::NotBrought;
use coverly_core::devices::bring_job::BringPaused;
use coverly_core::devices::choice::{take_all, GameAnswer};
use coverly_core::devices::copy::{Act, Step};
use coverly_core::devices::identity;
use coverly_core::devices::pairs::{check_game, pair_by_hand};
use coverly_core::devices::read::ReadEnv;
use coverly_core::devices::undo::undo_copy;
use coverly_core::devices::view::{DeviceRow, Status, Will};
use coverly_core::devices::DeviceError;
use coverly_core::library::LibraryDb;
use devices_fx::{noise, put, tree, zip_of, T};
use removing::{contents, look, nothing_is_lost};

const CHANGED: &str = "roms/snes/Changed.sfc";

/// A title of Switch.
fn title(id: &str, seed: usize) -> Vec<u8> {
    let ticket = format!("{id}0000000000000001.tik");
    nsp(&[(&*ticket, &[1; 704]), ("b.nca", &noise(4000 + seed))]).bytes()
}

fn cut_title() -> Vec<u8> {
    let mut all = title("0100000000020000", 7);
    all.truncate(all.len() - 900);
    all
}

/// Games that both sides have, so that the card is known again.
fn rest() -> Vec<(String, Vec<u8>)> {
    (0..15)
        .map(|n| (format!("gb/Rest {n}.gb"), noise(2000 + n)))
        .collect()
}

const V0: &str = "Ver [0100000000010000][v0].nsp";
const V1: &str = "Ver [0100000000010000][v65536].nsp";

/// The user wants the library's there, and not only because it was.
fn pick(c: &mut Copying, rels: &[&str]) {
    let all = c.p.f.db.game_ids_by_path(&c.p.f.root).unwrap();
    let ids: Vec<String> = rels.iter().map(|rel| all[*rel].0.clone()).collect();
    pair::pick_games(&mut c.p.f.db, &c.d.id, &ids, true, &GameAnswer::default()).unwrap();
}

fn rescan(c: &mut Copying) {
    library_fx::rescan(&mut c.p.f, 5);
}

/// A card and a library with one game of each kind of conflict.
fn world() -> Copying {
    let rest = rest();
    let mut own: Vec<File> = borrowed(&rest);
    let v0 = format!("switch/{V0}");
    own.extend([
        ("snes/Was.sfc", noise(710)),
        ("snes/Changed.sfc", noise(720)),
        ("snes/Twice.sfc", noise(730)),
        ("snes/Gone.sfc", noise(740)),
        ("snes/Unsure.sfc", noise(750)),
        ("gba/Fmt.zip", zip_of("Fmt.gba", &noise(3000))),
        (&*v0, title("0100000000010000", 1)),
    ]);
    let v1 = format!("roms/switch/{V1}");
    let card: Vec<File> = vec![
        ("roms/gba/Fmt.gba", noise(3000)),
        (&*v1, title("0100000000010000", 2)),
        ("roms/snes/Unsure.sfc", noise(1750)),
        ("roms/switch/Cut.nsp", cut_title()),
        ("roms/nes/New.nes", noise(1760)),
        ("roms/nes/a/Two.nes", noise(1770)),
        ("roms/nes/b/Two.nes", noise(1780)),
    ];
    let mut c = Copying::new(&own, &card);
    c.copy();
    // Only of a card that is known by itself is a game said to be gone.
    c.p.answers = identity::Answers::default();
    look(&mut c);
    std::fs::remove_file(c.p.root().join("snes/Was.sfc")).unwrap();
    put(&c.p.root(), "snes/Twice.sfc", &noise(1730), T + 9);
    rescan(&mut c);
    put(&c.card(), CHANGED, &noise(1720), T + 9);
    put(&c.card(), "roms/snes/Twice.sfc", &noise(2730), T + 9);
    std::fs::remove_file(c.card().join("roms/snes/Gone.sfc")).unwrap();
    look(&mut c);
    let id = there(&c)["roms/gba/Fmt.gba"].clone();
    let env = ReadEnv {
        resolver: &c.p.f.fake,
        systems: &c.p.systems,
        answers: &c.p.answers,
        cancel: &c.p.cancel,
    };
    check_game(&mut c.p.f.db, &id, &env, &NoDats, &mut |_, _| {}).unwrap();
    pick(
        &mut c,
        &["snes/Changed.sfc", "snes/Twice.sfc", "gba/Fmt.zip", &v0],
    );
    c
}

/// Of the two games with one name, the one that gets it is the only device's.
fn ids_of(c: &Copying, of: Conflict) -> Vec<Shown> {
    let plan = both::both(c, &Answers::default());
    (plan.conflicts.into_iter())
        .filter(|s| s.conflict == of)
        .collect()
}

fn row_at(c: &Copying, rel: &str) -> DeviceRow {
    let rows = c.p.rows(&c.d).rows;
    let is = |r: &DeviceRow| {
        let sides = [&r.device, &r.library];
        sides.into_iter().flatten().any(|s| s.rel_path == rel)
    };
    rows.into_iter().find(is).unwrap_or_else(|| panic!("{rel}"))
}

/// What §9.2 offers for each kind.
fn table() -> HashMap<Conflict, Vec<Answer>> {
    use Answer::*;
    HashMap::from([
        (Conflict::OnlyDevice, vec![Leave, Bring]),
        (Conflict::WasInLibrary, vec![Leave, Bring, Remove]),
        (
            Conflict::Changed,
            vec![Leave, BringOtherName, PutBack, KeepTheirs],
        ),
        (
            Conflict::ChangedBoth,
            vec![Leave, BringOtherName, PutBack, KeepTheirs],
        ),
        (
            Conflict::OtherVersion,
            vec![Leave, Bring, PutBack, KeepTheirs, Both],
        ),
        (
            Conflict::OtherFormat,
            vec![Leave, PutBack, KeepTheirs, Both],
        ),
        (Conflict::Incomplete, vec![Leave, Bring]),
        (
            Conflict::GoneFromDevice,
            vec![Leave, CopyAgain, StopPicking],
        ),
        (Conflict::Unsure, vec![Leave, Pair]),
        (Conflict::NameTaken, vec![Leave, BringOtherName]),
    ])
}

#[test]
fn each_conflict_offers_what_it_may() {
    let c = world();
    let plan = both::both(&c, &Answers::default());
    for (conflict, offers) in table() {
        let found: Vec<&Shown> = (plan.conflicts.iter())
            .filter(|s| s.conflict == conflict)
            .collect();
        assert!(!found.is_empty(), "{conflict:?}: {:#?}", plan.conflicts);
        for s in found {
            assert_eq!(s.offers, offers, "{s:#?}");
            assert_eq!(s.answer, Answer::Leave);
        }
    }
    assert_eq!(table().len(), Conflict::ALL.len());
}

#[test]
fn without_answers_nothing_is_asked_of_either_side() {
    let mut c = world();
    let plan = both::both(&c, &Answers::default());
    assert!(plan.bring.is_empty() && plan.bring.left.is_empty());
    assert!(plan.copy.is_empty(), "{:#?}", plan.copy.games);
    assert_eq!(plan.copy.stamp, c.plan().stamp);
    assert_eq!(plan.stamp, both::both(&c, &Answers::default()).stamp);
    let before = state(&c);
    let done = run(&mut c, &Answers::default());
    assert_eq!(done.then, ThenBring::Nothing);
    assert!(done.copied.is_none() && state(&c) == before);
}

/// Every kind with every answer. The ones that are not offered are an error,
/// and nothing is written.
#[test]
fn an_answer_that_is_not_offered_is_an_error() {
    let c = world();
    for (conflict, offers) in table() {
        let id = ids_of(&c, conflict)[0].id.clone();
        for answer in Answer::ALL.iter().filter(|a| !offers.contains(a)) {
            for said in [kind(conflict, *answer), one(&id, *answer)] {
                let refused = try_both(&c, &said);
                assert!(
                    matches!(refused, Err(DeviceError::NotOffered { .. })),
                    "{conflict:?} {answer:?}: {refused:?}"
                );
            }
        }
    }
    let nobody = try_both(&c, &one("nobody", Answer::Leave));
    assert!(matches!(nobody, Err(DeviceError::NotOffered { .. })));
}

/// Every kind with every answer that it has: what each one changes, and that
/// no bytes are lost.
#[test]
fn each_answer_does_only_what_it_says() {
    for (conflict, offers) in table() {
        for answer in offers {
            let when = format!("{conflict:?} {answer:?}");
            let mut c = world();
            let s = ids_of(&c, conflict)[0].clone();
            let mut had = contents(&c.card());
            had.extend(contents(&c.p.root()));
            let (before, library) = (state(&c), tree(&c.p.root()));
            let done = run(&mut c, &one(&s.id, answer));
            nothing_is_lost(&c, &had, &when);
            let now = tree(&c.p.root());
            for (rel, entry) in &library {
                if matches!(entry, devices_fx::Entry::File { .. }) {
                    assert!(now.get(rel) == Some(entry), "{when}: {rel}");
                }
            }
            let new = now.keys().filter(|rel| !library.contains_key(*rel));
            let new = new.filter(|rel| c.p.root().join(rel).is_file()).count();
            match answer {
                Answer::Leave | Answer::PutBack | Answer::Remove | Answer::Pair => {
                    assert!(state(&c) == before, "{when}");
                }
                Answer::Bring | Answer::BringOtherName => {
                    assert_eq!(new, 1, "{when}: {done:#?}");
                    assert!(tree(&c.card()) == before.0[0], "{when}");
                }
                Answer::KeepTheirs => {
                    assert!(state(&c).0 == before.0, "{when}");
                    look(&mut c);
                    let id = s.library.clone().unwrap();
                    let mut rows = c.p.rows(&c.d).rows.into_iter();
                    let is_it = |r: &DeviceRow| r.library.as_ref().is_some_and(|l| l.id == id);
                    let row = rows.find(is_it).unwrap();
                    assert_eq!(row.will, Will::Nothing, "{when}");
                }
                Answer::Both | Answer::CopyAgain => {
                    let copied = done.copied.unwrap();
                    assert_eq!(copied.done.len(), 1, "{when}: {copied:#?}");
                    for (rel, entry) in &before.0[0] {
                        if matches!(entry, devices_fx::Entry::File { .. }) {
                            assert!(tree(&c.card()).get(rel) == Some(entry), "{when}: {rel}");
                        }
                    }
                    assert!(now == library, "{when}");
                }
                Answer::StopPicking => {
                    assert!(state(&c).0 == before.0, "{when}");
                    look(&mut c);
                    let plan = both::both(&c, &Answers::default());
                    assert!(
                        plan.conflicts.iter().all(|other| other.id != s.id),
                        "{when}"
                    );
                }
            }
        }
    }
}

fn many(n: usize) -> Copying {
    let rest = rest();
    let news: Vec<(String, Vec<u8>)> = (0..n)
        .map(|n| (format!("roms/nes/New {n}.nes"), noise(3000 + n)))
        .collect();
    let mut c = Copying::new(&borrowed(&rest), &borrowed(&news));
    c.copy();
    look(&mut c);
    c
}

#[test]
fn fifteen_at_once_and_one_on_its_own() {
    let c = many(15);
    let plan = both::both(&c, &kind(Conflict::OnlyDevice, Answer::Bring));
    assert_eq!(plan.bring.games().count(), 15);
    let apart = plan.conflicts[4].id.clone();
    for (of_all, of_one, comes) in [
        (Answer::Bring, Answer::Leave, 14),
        (Answer::Leave, Answer::Bring, 1),
    ] {
        let mut said = kind(Conflict::OnlyDevice, of_all);
        said.of_game.insert(apart.clone(), of_one);
        let plan = both::both(&c, &said);
        let ids: HashSet<&str> = plan.bring.games().map(|g| &*g.id).collect();
        assert_eq!(ids.len(), comes);
        assert_eq!(ids.contains(&*apart), of_one == Answer::Bring);
        // In the other order it is the same.
        let mut turned: Vec<Shown> = plan.conflicts.iter().rev().cloned().collect();
        let other = resolve_answers(&mut turned, &said).unwrap();
        let sorted = |mut v: Vec<String>| {
            v.sort();
            v
        };
        assert_eq!(sorted(other.bring), sorted(plan.answers.bring.clone()));
    }
}

/// Another connection to the library of `c`, that does not wait.
fn another(c: &Copying) -> rusqlite::Connection {
    let other = rusqlite::Connection::open(LibraryDb::path_in(&c.p.path("db"))).unwrap();
    other.busy_timeout(std::time::Duration::ZERO).unwrap();
    other
}

/// The answers that are kept in the library, all at once.
fn kept_answers() -> Answers {
    Answers {
        of_kind: [
            (Conflict::GoneFromDevice, Answer::CopyAgain),
            (Conflict::Changed, Answer::KeepTheirs),
            (Conflict::ChangedBoth, Answer::KeepTheirs),
            (Conflict::OtherVersion, Answer::Both),
            (Conflict::OtherFormat, Answer::KeepTheirs),
        ]
        .into(),
        ..Answers::default()
    }
}

/// The app may be writing while the preview is made, and the other way round.
#[test]
fn a_preview_neither_waits_for_others_nor_stops_them() {
    let c = world();
    let said = kept_answers();
    // Of the disk, something else may take some meanwhile.
    let shown = |p: BothPlan| (p.stamp, p.copy.games, p.conflicts, p.answers);
    let alone = shown(both::both(&c, &said));
    assert!(!alone.3.copy_again.is_empty() && !alone.3.both.is_empty());

    // Another one holds the lock all the time.
    let other = another(&c);
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let plan = both_while(&c, &said, &|| {}).unwrap();
    other.execute_batch("COMMIT").unwrap();
    assert_eq!(shown(plan), alone);

    // Another one writes at every step of it, and is never kept waiting.
    let other = std::sync::Mutex::new(other);
    let times = AtomicUsize::new(0);
    let plan = both_while(&c, &said, &|| {
        let n = times.fetch_add(1, Ordering::Relaxed);
        let sql = "INSERT OR REPLACE INTO meta (key, value) VALUES ('test', ?1)";
        other.lock().unwrap().execute(sql, [n.to_string()]).unwrap();
    })
    .unwrap();
    assert!(times.load(Ordering::Relaxed) > 1);
    assert_eq!(shown(plan), alone);

    // Nothing of it is left for what comes after, and it can be made again.
    assert!(both::both(&c, &Answers::default()).answers.both.is_empty());
    assert_eq!(shown(both::both(&c, &said)), alone);
}

/// One that cannot come does not stop the others of its kind.
#[test]
fn an_answer_of_a_kind_is_for_the_ones_that_offer_it() {
    let rest = rest();
    let card = [
        ("roms/nes/New.nes".to_string(), noise(3000)),
        ("roms/dos/GO/GO.EXE".to_string(), noise(3001)),
        ("roms/dos/GO/GO.DAT".to_string(), noise(3002)),
    ];
    let mut c = Copying::new(&borrowed(&rest), &borrowed(&card));
    c.copy();
    look(&mut c);
    let plan = both::both(&c, &kind(Conflict::OnlyDevice, Answer::Bring));
    let titles: Vec<&str> = plan.bring.games().map(|g| &*g.title).collect();
    assert_eq!(titles, ["New"]);
    let left = plan.conflicts.iter().find(|s| s.title == "GO").unwrap();
    assert_eq!(left.answer, Answer::Leave);
    let why = NotBrought::OtherFiles { files: 1 };
    assert_eq!(left.not_brought, Some(why));
    // Said of that one, it is an error.
    let refused = try_both(&c, &one(&left.id, Answer::Bring));
    assert!(matches!(refused, Err(DeviceError::NotOffered { game }) if game == "GO"));
    let none = try_both(&c, &kind(Conflict::OnlyDevice, Answer::PutBack));
    assert!(matches!(none, Err(DeviceError::NotOffered { .. })));
}

/// «The same with the others» is for the ones that were on screen.
#[test]
fn one_that_appears_later_has_no_answer() {
    let mut c = many(3);
    let first = both::both(&c, &Answers::default());
    let said = Answers {
        seen: Some(BTreeMap::from([(
            Conflict::OnlyDevice,
            first.conflicts.iter().map(|s| s.id.clone()).collect(),
        )])),
        ..kind(Conflict::OnlyDevice, Answer::Bring)
    };
    let before = both::both(&c, &said);
    assert_eq!(before.bring.games().count(), 3);
    put(&c.card(), "roms/nes/Later.nes", &noise(5000), T);
    look(&mut c);
    let after = both::both(&c, &said);
    assert_eq!(after.conflicts.len(), 4);
    assert_eq!(after.bring.games().count(), 3);
    assert_ne!(after.stamp, before.stamp);
}

/// Brings the one of `rel` beside the library's `own`, and looks at all that
/// must be true after it. The place of the new one.
fn beside(c: &mut Copying, rel: &str, own: &[&str], answer: Answer) -> String {
    let id = there(c)[rel].clone();
    let old = row_at(c, rel).library.unwrap().id;
    let (card, library) = (tree(&c.card()), tree(&c.p.root()));
    let done = run(c, &one(&id, answer));
    let brought = done.brought.unwrap();
    assert_eq!(brought.games, std::slice::from_ref(&id), "{brought:#?}");
    assert!(tree(&c.card()) == card, "{rel}");
    let now = tree(&c.p.root());
    for rel in own {
        assert!(now[*rel] == library[*rel], "{rel}");
    }
    // The card's is the one that came, now and after looking again.
    for again in [false, true] {
        if again {
            look(c);
        }
        let row = row_at(c, rel);
        let side = row.library.clone().unwrap();
        assert_ne!(side.id, old, "{again}: {row:#?}");
        assert_eq!((row.status, row.will), (Status::Same, Will::Nothing));
        // Nothing of either is offered again.
        let plan = both::both(c, &Answers::default());
        assert!(plan.copy.is_empty(), "{again}: {:#?}", plan.copy.games);
        let of_it = |s: &&Shown| s.id == id || s.library.as_deref() == Some(&*old);
        assert_eq!(plan.conflicts.iter().find(of_it), None, "{again}");
    }
    row_at(c, rel).library.unwrap().rel_path
}

fn changed(size: usize) -> Copying {
    let rest = rest();
    let mut own = borrowed(&rest);
    own.push(("snes/Changed.sfc", noise(720)));
    let mut c = removing::copied(&own);
    put(&c.card(), CHANGED, &noise(size), T + 9);
    look(&mut c);
    c
}

#[test]
fn a_changed_game_comes_beside_the_library_s() {
    for every in [true, false] {
        let mut c = changed(1720);
        take_all(&mut c.p.f.db, &c.d.id, every).unwrap();
        let to = beside(
            &mut c,
            CHANGED,
            &["snes/Changed.sfc"],
            Answer::BringOtherName,
        );
        assert!(to.contains("(console)"), "{to}");
        let bytes = std::fs::read(c.p.root().join(&to)).unwrap();
        assert!(bytes == noise(1720), "{to}");
    }
}

#[test]
fn a_changed_folder_game_comes_beside_the_library_s() {
    let rest = rest();
    let mut own = borrowed(&rest);
    let boot = "ps3/Game/PS3_GAME/USRDIR/EBOOT.BIN";
    own.push(("ps3/Game/PS3_GAME/PARAM.SFO", ps3_sfo("BLES00001", "DG")));
    own.push((boot, noise(900)));
    let mut c = removing::copied(&own);
    let game = there(&c).into_keys().find(|r| r.contains("ps3")).unwrap();
    put(
        &c.card(),
        &format!("{game}/PS3_GAME/USRDIR/EBOOT.BIN"),
        &noise(1900),
        T + 9,
    );
    look(&mut c);
    let to = beside(&mut c, &game, &[boot], Answer::BringOtherName);
    assert!(to.contains("(console)"), "{to}");
}

#[test]
fn another_version_comes_beside_the_library_s() {
    let mut c = world();
    let (own, rel) = (format!("switch/{V0}"), format!("roms/switch/{V1}"));
    // The one of the library was chosen: it is not any more.
    let to = beside(&mut c, &rel, &[&own], Answer::Bring);
    assert!(to.ends_with(V1), "{to}");
}

#[test]
fn another_version_with_the_same_name_gets_another() {
    let rest = rest();
    let mut own = borrowed(&rest);
    let name = "Ver [0100000000010000].nsp";
    let stem = name.strip_suffix(".nsp").unwrap();
    let (ours, rel) = (
        format!("switch/{stem}/{name}"),
        format!("roms/switch/{name}"),
    );
    own.push((&ours, title("0100000000010000", 1)));
    let mut c = Copying::new(&own, &[(&rel, title("0100000000010000", 2))]);
    c.copy();
    look(&mut c);
    let sql = "UPDATE device_games SET relation = 'other-version' WHERE rel_path = ?1";
    assert_eq!(c.p.f.db.conn().execute(sql, [&rel]).unwrap(), 1);
    let s = shown(&both::both(&c, &Answers::default()), Conflict::OtherVersion);
    assert!(s.offers.contains(&Answer::BringOtherName), "{s:#?}");
    assert!(!s.offers.contains(&Answer::Bring), "{s:#?}");
    let to = beside(&mut c, &rel, &[&ours], Answer::BringOtherName);
    assert!(to.contains("(console)"), "{to}");
}

#[test]
fn a_disc_with_tracks_and_no_folder_is_not_offered() {
    let rest = rest();
    let mut own = borrowed(&rest);
    own.extend([
        ("psx/Disc.cue", CUE.as_bytes().to_vec()),
        ("psx/Disc (Track 1).bin", noise(3000)),
        ("psx/Disc (Track 2).bin", noise(2000)),
    ]);
    let mut c = removing::copied(&own);
    let all = there(&c);
    let track = copying::files_of(&c.card());
    let track = track.keys().find(|r| r.ends_with("(Track 1).bin")).unwrap();
    put(&c.card(), track, &noise(4000), T + 9);
    look(&mut c);
    let plan = both::both(&c, &Answers::default());
    let s = shown(&plan, Conflict::Changed);
    assert!(
        !s.offers.contains(&Answer::BringOtherName),
        "{all:?} {s:#?}"
    );
    assert!(matches!(s.not_brought, Some(NotBrought::NameTaken { .. })));
}

#[test]
fn one_that_was_paired_by_hand_passes_to_the_new_one() {
    let mut c = changed(1720);
    let lib = c.p.f.db.game_ids_by_path(&c.p.f.root).unwrap();
    let id = there(&c)[CHANGED].clone();
    pair_by_hand(&mut c.p.f.db, &id, Some(&lib["snes/Changed.sfc"].0)).unwrap();
    look(&mut c);
    assert_eq!(row_at(&c, CHANGED).status, Status::Changed);
    beside(
        &mut c,
        CHANGED,
        &["snes/Changed.sfc"],
        Answer::BringOtherName,
    );
}

/// Undone, the card's game is beside the library's as it was, and what the
/// user had said of it too.
#[test]
fn undoing_one_that_came_beside_gives_the_pair_back() {
    for (by_hand, chosen) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut c = changed(1720);
        let lib = c.p.f.db.game_ids_by_path(&c.p.f.root).unwrap();
        let id = there(&c)[CHANGED].clone();
        if by_hand {
            pair_by_hand(&mut c.p.f.db, &id, Some(&lib["snes/Changed.sfc"].0)).unwrap();
            look(&mut c);
        }
        if chosen {
            pick(&mut c, &["snes/Changed.sfc"]);
        }
        look(&mut c);
        let before = (picks(&c), pairs(&c), tree(&c.p.root()));
        let done = run(&mut c, &one(&id, Answer::BringOtherName));
        let brought = done.brought.unwrap();
        assert_eq!(brought.games.len(), 1);
        let job = job_of(&brought);
        let undone = try_undo(&mut c, &job).unwrap();
        assert_eq!(undone.gone.len(), 1, "{undone:#?}");
        look(&mut c);
        assert_eq!(picks(&c), before.0, "{by_hand} {chosen}");
        assert_eq!(pairs(&c), before.1, "{by_hand} {chosen}");
        let files = |t: &std::collections::BTreeMap<String, devices_fx::Entry>| {
            t.keys().cloned().collect::<Vec<_>>()
        };
        assert_eq!(files(&tree(&c.p.root())), files(&before.2));
    }
}

/// What the user says between the import and its undo is theirs.
#[test]
fn undoing_does_not_take_back_a_later_choice() {
    let mut c = changed(1720);
    let id = there(&c)[CHANGED].clone();
    let done = run(&mut c, &one(&id, Answer::BringOtherName));
    pick(&mut c, &["snes/Changed.sfc"]);
    let job = job_of(&done.brought.unwrap());
    try_undo(&mut c, &job).unwrap();
    look(&mut c);
    assert_eq!(row_at(&c, CHANGED).will, Will::Decide);
}

/// Killed anywhere, and gone on: the card's game is the one that came, and the
/// library's is not copied over it.
#[test]
fn a_cut_import_beside_another_ends_the_same() {
    use coverly_core::devices::copy::set_copy_cut;
    // A scan of an older version sees what this one hides.
    let all = [Step::Opened, Step::Written, Step::Done].map(|s| [(s, false), (s, true)]);
    for (step, older) in all.into_iter().flatten() {
        let mut c = changed(1720);
        let id = there(&c)[CHANGED].clone();
        let said = one(&id, Answer::BringOtherName);
        let plan = both::both(&c, &said);
        let asked = bringing::Asked {
            other_name: plan.answers.other_name.clone(),
            ..Default::default()
        };
        set_copy_cut(Some((step, 0)));
        let cut = bringing::bring_plan(&mut c, &plan.bring, &plan.answers.bring, &asked);
        set_copy_cut(None);
        assert!(cut.is_err(), "{step:?}");
        // The app reads and compares again when it opens.
        match older {
            true => rescan(&mut c),
            false => bringing::rescan_by_hand(&mut c),
        }
        look(&mut c);
        bringing::resume(&mut c);
        look(&mut c);
        let row = row_at(&c, CHANGED);
        assert_eq!((row.status, row.will), (Status::Same, Will::Nothing));
        let plan = both::both(&c, &Answers::default());
        assert!(plan.copy.is_empty(), "{step:?}: {:#?}", plan.copy.games);
        assert!(plan.conflicts.is_empty(), "{step:?}: {:#?}", plan.conflicts);
    }
}

/// A game to copy and one to bring.
fn two_ways() -> Copying {
    let mut c = many(1);
    put(&c.p.root(), "snes/Ours.sfc", &noise(4100), T);
    rescan(&mut c);
    look(&mut c);
    c
}

fn bring_all() -> Answers {
    kind(Conflict::OnlyDevice, Answer::Bring)
}

const OURS: &str = "roms/snes/Ours.sfc";

fn has_new(c: &Copying) -> bool {
    contents(&c.p.root()).contains(&noise(3000))
}

#[test]
fn both_directions_end_with_both_sides_the_same() {
    let mut c = two_ways();
    let done = run(&mut c, &bring_all());
    assert_eq!(done.copied.unwrap().done.len(), 1);
    assert_eq!(done.brought.unwrap().games.len(), 1);
    assert!(c.card().join(OURS).exists() && has_new(&c));
    look(&mut c);
    // What just came is not copied back.
    let plan = both::both(&c, &Answers::default());
    assert!(plan.copy.is_empty(), "{:#?}", plan.copy.games);
    assert!(plan.conflicts.is_empty(), "{:#?}", plan.conflicts);
}

#[test]
fn with_nothing_for_one_of_the_sides() {
    let mut c = many(1);
    let done = run(&mut c, &bring_all());
    assert!(done.copied.is_none() && has_new(&c));
    let mut c = two_ways();
    let done = run(&mut c, &Answers::default());
    assert_eq!(done.copied.unwrap().done.len(), 1);
    assert_eq!(done.then, ThenBring::Nothing);
    assert!(!has_new(&c));
}

/// A copy that stops, for the card or for its room, brings nothing.
#[test]
fn a_copy_that_pauses_brings_nothing() {
    let mut c = two_ways();
    let (card, away) = (c.card(), c.p.path("away"));
    let library = tree(&c.p.root());
    let done = run_with(&mut c, &bring_all(), |c, plan| {
        let (from, to) = (card.clone(), away.clone());
        // After the file is closed: Windows does not rename the folder of an open
        // one.
        let w = once_at(Step::Flushed, 0, move |_| {
            std::fs::rename(&from, &to).unwrap();
            Act::Go
        });
        let report = c.try_copy_of(&plan.copy).unwrap();
        drop(w);
        std::fs::rename(&away, &card).unwrap();
        Some(report)
    });
    assert!(done.copied.unwrap().paused.is_some());
    assert_eq!(done.then, ThenBring::CopyStopped);
    assert!(tree(&c.p.root()) == library);
}

/// Nobody ran the copy that was in the preview.
#[test]
fn a_copy_that_never_was_brings_nothing() {
    let mut c = two_ways();
    let done = run_with(&mut c, &bring_all(), |_, _| None);
    assert_eq!(done.then, ThenBring::CopyStopped);
    assert!(!has_new(&c));
}

#[test]
fn the_library_or_the_card_changes_between_both() {
    type Change = fn(&mut Copying);
    let changes: [(&str, Change); 2] = [
        ("the place is taken", |c| {
            let plan = both::both(c, &kind(Conflict::OnlyDevice, Answer::Bring));
            let to = plan.bring.games().next().unwrap().to.clone();
            put(&c.p.root(), &to, b"another", T);
        }),
        ("the game is another", |c| {
            put(&c.card(), "roms/nes/New 0.nes", &noise(3500), T + 9);
        }),
    ];
    for (what, change) in changes {
        let mut c = two_ways();
        let done = run_with(&mut c, &bring_all(), |c, plan| {
            let report = c.try_copy_of(&plan.copy).unwrap();
            change(c);
            Some(report)
        });
        assert_eq!(done.then, ThenBring::Changed, "{what}");
        assert!(!has_new(&c), "{what}");
    }
}

/// The card leaves once the copy is over: the import stops before it begins.
#[test]
fn the_card_leaves_between_both() {
    let mut c = two_ways();
    let plan = both::both(&c, &bring_all());
    c.try_copy_of(&plan.copy).unwrap();
    let library = tree(&c.p.root());
    std::fs::rename(c.card(), c.p.path("away")).unwrap();
    c.p.f.fake.unmount(&c.card());
    let asked = bringing::Asked::default();
    let refused = bringing::bring_plan(&mut c, &plan.bring, &plan.answers.bring, &asked);
    assert!(
        match &refused {
            Err(_) => true,
            Ok(report) => report.paused == Some(BringPaused::Card) && report.games.is_empty(),
        },
        "{refused:?}"
    );
    assert!(tree(&c.p.root()) == library);
}

/// Each one is undone on its own, in any order.
#[test]
fn undoing_only_one_of_both_leaves_the_other() {
    for copy_first in [true, false] {
        let mut c = two_ways();
        let done = run(&mut c, &bring_all());
        let copy = done.copied.unwrap().job;
        let bring = job_of(&done.brought.unwrap());
        assert_ne!(copy, bring);
        for n in 0..2 {
            if (n == 0) == copy_first {
                let leave = c.leave();
                c.with(|db, env| undo_copy(db, leave, &copy, false, env))
                    .unwrap();
                assert!(!c.card().join(OURS).exists());
                assert_eq!(has_new(&c), copy_first);
                assert!(contents(&c.p.root()).contains(&noise(4100)));
            } else {
                let undone = try_undo(&mut c, &bring).unwrap();
                assert_eq!(undone.gone.len(), 1, "{undone:#?}");
                assert!(!has_new(&c));
                assert_eq!(c.card().join(OURS).exists(), !copy_first);
                assert!(contents(&c.card()).contains(&noise(3000)));
            }
        }
    }
}

#[test]
fn a_cover_of_the_console_is_only_told() {
    let rest = rest();
    let mut own = borrowed(&rest);
    own.push(("gba/Covers/A.png", copying::png(20, 30)));
    own.push(("gba/A.gba", noise(500)));
    let mut c = Copying::of("anbernic-stock", "ROMS", &own, &[]);
    c.every_picture = true;
    c.copy();
    look(&mut c);
    assert_eq!(both::both(&c, &Answers::default()).other_covers, 0);
    let game = there(&c)
        .into_keys()
        .find(|r| r.ends_with("A.gba"))
        .unwrap();
    let dir = game.rsplit_once('/').unwrap().0;
    let theirs = format!("{dir}/Imgs/A.png");
    std::fs::remove_file(c.card().join(&theirs)).ok();
    c.p.f
        .db
        .conn()
        .execute("DELETE FROM device_left WHERE part = 'art'", [])
        .unwrap();
    put(&c.card(), &theirs, &copying::png(21, 31), T);
    look(&mut c);
    let before = tree(&c.card());
    assert_eq!(both::both(&c, &Answers::default()).other_covers, 1);
    run(&mut c, &Answers::default());
    assert!(tree(&c.card()) == before);
}

/// The user's case: a game made on console A gets to console B through the
/// library, with a conflict of each kind around it.
#[test]
fn a_game_of_one_console_gets_to_another() {
    let mut c = world();
    let mut had = contents(&c.card());
    had.extend(contents(&c.p.root()));
    let (card, library) = (tree(&c.card()), tree(&c.p.root()));
    let id = there(&c)["roms/nes/New.nes"].clone();
    let done = run(&mut c, &one(&id, Answer::Bring));
    assert_eq!(done.brought.unwrap().games, [id]);
    assert!(tree(&c.card()) == card);
    let now = tree(&c.p.root());
    for (rel, entry) in library {
        if matches!(entry, devices_fx::Entry::File { .. }) {
            assert!(now[&rel] == entry, "{rel}");
        }
    }

    let b = c.p.compared("other");
    take_all(&mut c.p.f.db, &b.id, true).unwrap();
    let a = std::mem::replace(&mut c.d, b);
    let on_b = {
        let (from, to) = (c.card(), c.p.path("a-away"));
        std::fs::rename(&from, &to).unwrap();
        std::fs::rename(c.p.path("other"), &from).unwrap();
        c.p.f.fake.unmount(&c.p.path("other"));
        c.p.f.fake.mount(&from, "uuid:other");
        (c.p.answers).say(&c.p.f.fake, &from, &c.d.storages[0]);
        let report = c.copy();
        assert!(report.failed.is_empty(), "{report:#?}");
        contents(&c.card())
    };
    assert!(on_b.contains(&noise(1760)), "{a:?}");
    had.retain(|b| !contents(&c.p.path("a-away")).contains(b));
    nothing_is_lost(&c, &had, "at the end");
}
