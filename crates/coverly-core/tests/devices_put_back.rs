//! Going on with a removal that stopped, and undoing one (devices spec V33,
//! V34): from the copy on the computer or from the library, wherever it has
//! the file now, and never over what has that name.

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

use std::collections::BTreeMap;
use std::io::ErrorKind;

use copying::{bytes, each_kind, once_at, Copying, File};
use coverly_core::devices::copy::{set_copy_cut, Act, Step};
use coverly_core::devices::journal::{device_job, paused_job};
use coverly_core::devices::put_back::{
    put_back_kept, resume_removal, undo_removal, BackWhy, RemovalUndo,
};
use coverly_core::devices::remove::RemovalReport;
use coverly_core::devices::resume::resume_copy;
use coverly_core::devices::undo::{close_job, undo_copy};
use coverly_core::devices::DeviceError;
use devices_fx::{noise, put, tree, T};
use removing::{contents, cut, kept, look, nothing_is_lost, plan, remove, rest, try_remove};

const LIST: &str = "roms/snes/gamelist.xml";
const OLD: &str = "<gameList>\n\t<game>\n\t\t<path>./A.sfc</path>\n\t\t<favorite>true</favorite>\n\t</game>\n\t<!-- mine -->\n\t<game>\n\t\t<path>./Only.sfc</path>\n\t\t<playcount>7</playcount>\n\t</game>\n</gameList>\n";

/// A card with a game of each kind that Coverly copied, one that only it has,
/// a save, a list of the console, and more games that stay.
fn full() -> Copying {
    let rest = rest();
    let mut there: Vec<File> = vec![
        ("roms/snes/Only.sfc", noise(800)),
        ("roms/snes/Only.srm", noise(80)),
        (LIST, OLD.as_bytes().to_vec()),
        ("prod.keys", noise(30)),
        ("system/configs/emulationstation/es_settings.cfg", noise(9)),
    ];
    there.extend(copying::borrowed(&rest));
    let mut c = Copying::of("batocera", "roms", &each_kind(), &there);
    c.copy();
    look(&mut c);
    c
}

fn try_go_on(c: &mut Copying) -> Result<RemovalReport, DeviceError> {
    let (job, leave) = (c.job_id(), c.leave());
    c.with(|db, env| resume_removal(db, leave, &job, env))
}

fn try_undo(c: &mut Copying) -> Result<RemovalUndo, DeviceError> {
    let (job, leave) = (c.job_id(), c.leave());
    c.with(|db, env| undo_removal(db, leave, &job, false, env))
}

fn undo(c: &mut Copying) -> RemovalUndo {
    try_undo(c).unwrap()
}

/// Every file is the one of `before`. With `in_order` also the list, and if
/// not, it has the same lines: a second undo puts its games after the others.
fn is_as_before(c: &Copying, before: &BTreeMap<String, Option<Vec<u8>>>, in_order: bool) {
    let now = files(c);
    let lines = |b: &Option<Vec<u8>>| {
        let text = String::from_utf8(b.clone().unwrap()).unwrap();
        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
        lines.sort();
        lines
    };
    let differs = |name: &&String| match (now.get(*name), before.get(*name)) {
        (Some(a), Some(b)) if **name == LIST && !in_order => lines(a) != lines(b),
        (a, b) => a != b,
    };
    let names: std::collections::BTreeSet<&String> = now.keys().chain(before.keys()).collect();
    let other: Vec<&String> = names.into_iter().filter(differs).collect();
    assert!(other.is_empty(), "not as before: {other:?}");
}

/// The files of the card with their bytes.
fn files(c: &Copying) -> BTreeMap<String, Option<Vec<u8>>> {
    let mut all = bytes(c);
    all.retain(|_, b| b.is_some());
    all
}

const STEPS: [Step; 19] = [
    Step::Folder,
    Step::Temp,
    Step::Part,
    Step::Written,
    Step::Flushed,
    Step::ReadBack,
    Step::Kept,
    Step::Manifest,
    Step::Opened,
    Step::Named,
    Step::SetAside,
    Step::LookedAgain,
    Step::Going,
    Step::Deleted,
    Step::Done,
    Step::Stored,
    Step::Ready,
    Step::Naming,
    Step::NamesFlushed,
];

#[test]
fn undoing_leaves_the_card_as_it_was() {
    let mut c = full();
    let before = files(&c);
    let library = tree(&c.p.root());
    remove(&mut c);
    assert_ne!(files(&c), before);
    let undone = undo(&mut c);
    assert!(
        undone.stays.is_empty() && undone.paused.is_none(),
        "{undone:#?}"
    );
    assert_eq!(undone.back.len(), 4);
    is_as_before(&c, &before, true);
    assert_eq!(tree(&c.p.root()), library);
    // «Este no» is taken back too.
    assert_eq!(
        c.count("SELECT count(*) FROM device_picks WHERE take = 0"),
        0
    );
    // It is not undone twice.
    let job = c.data().join("jobs");
    assert!(std::fs::read_dir(job)
        .unwrap()
        .flatten()
        .any(|e| { e.file_name().to_string_lossy().ends_with(".undone.jsonl") }));
}

/// Wherever it was cut, going on ends as if there had been no cut.
#[test]
fn going_on_after_a_cut_ends_the_same() {
    let mut whole = full();
    let had = contents(&whole.card());
    remove(&mut whole);
    let end = files(&whole);
    let kept_then = kept(&whole).len();
    let mut cuts = 0;
    for step in STEPS {
        for n in 0.. {
            let mut c = full();
            let when = format!("{step:?} {n}");
            if !cut(&mut c, step, n) {
                break;
            }
            cuts += 1;
            let report = try_go_on(&mut c).unwrap();
            assert!(
                report.paused.is_none() && report.failed.is_empty(),
                "{when}: {report:#?}"
            );
            assert_eq!(files(&c), end, "{when}");
            assert_eq!(kept(&c).len(), kept_then, "{when}");
            assert_eq!(
                c.count("SELECT count(*) FROM device_picks WHERE take = 0"),
                3,
                "{when}"
            );
            assert!(
                paused_job(&c.data(), &c.storage()).unwrap().is_none(),
                "{when}"
            );
            nothing_is_lost(&c, &had, &when);
        }
    }
    assert!(cuts > 40, "only {cuts} cuts");
}

/// And undoing it, without going on, gives everything back.
#[test]
fn undoing_after_a_cut_gives_everything_back() {
    for step in STEPS {
        for n in 0.. {
            let mut c = full();
            let before = files(&c);
            let when = format!("{step:?} {n}");
            if !cut(&mut c, step, n) {
                break;
            }
            let undone = undo(&mut c);
            assert!(undone.stays.is_empty(), "{when}: {undone:#?}");
            println!("{when}");
            is_as_before(&c, &before, false);
        }
    }
}

/// The undo is cut too, and is done again.
#[test]
fn an_undo_that_is_cut_can_be_done_again() {
    for step in STEPS {
        for n in 0.. {
            let mut c = full();
            let (before, had) = (files(&c), contents(&c.card()));
            remove(&mut c);
            let when = format!("{step:?} {n}");
            set_copy_cut(Some((step, n)));
            let done = try_undo(&mut c);
            set_copy_cut(None);
            nothing_is_lost(&c, &had, &when);
            if done.is_ok() {
                break;
            }
            // It may have been cut after its last line.
            match try_undo(&mut c) {
                Ok(undone) => assert!(undone.stays.is_empty(), "{when}: {undone:#?}"),
                Err(e) => panic!("{when}: {e:?}"),
            }
            println!("{when}");
            is_as_before(&c, &before, false);
        }
    }
}

#[test]
fn an_error_in_an_undo_loses_nothing() {
    for step in STEPS {
        for n in 0.. {
            let mut c = full();
            let had = contents(&c.card());
            remove(&mut c);
            let failed = std::rc::Rc::new(std::cell::Cell::new(false));
            let now = failed.clone();
            let watching = once_at(step, n, move |_| {
                now.set(true);
                Act::Fail(ErrorKind::PermissionDenied.into())
            });
            let _ = try_undo(&mut c);
            drop(watching);
            nothing_is_lost(&c, &had, &format!("{step:?} {n}"));
            if !failed.get() {
                break;
            }
        }
    }
}

/// The library has it in another folder, with another name.
#[test]
fn the_file_is_found_where_the_library_has_it_now() {
    let mut c = full();
    let before = files(&c);
    remove(&mut c);
    let root = c.p.root();
    std::fs::create_dir_all(root.join("snes/other")).unwrap();
    std::fs::rename(root.join("snes/A.sfc"), root.join("snes/other/B.sfc")).unwrap();
    library_fx::rescan(&mut c.p.f, 2);
    // As «Comprobar la biblioteca» leaves it.
    let crc = format!("{:08x}", crc32fast::hash(&noise(9000)));
    (c.p.f.db.conn())
        .execute(
            "UPDATE files SET crc32 = ?1 WHERE rel_path LIKE '%B.sfc'",
            [crc],
        )
        .unwrap();
    let undone = undo(&mut c);
    assert!(undone.stays.is_empty(), "{undone:#?}");
    is_as_before(&c, &before, true);
}

#[test]
fn a_disk_that_is_away_waits_and_one_without_it_is_said() {
    let mut c = full();
    let before = files(&c);
    remove(&mut c);
    let (root, away) = (c.p.root(), c.p.path("away"));
    std::fs::rename(&root, &away).unwrap();
    let undone = undo(&mut c);
    // The one that was kept is back, and the others wait for their disk.
    assert_eq!(undone.back.len(), 1, "{undone:#?}");
    assert_eq!(undone.stays.len(), 3);
    let waits = |w: &BackWhy| matches!(w, BackWhy::Away { root_id } if *root_id == c.p.f.root);
    assert!(undone.stays.iter().all(|g| waits(&g.why)), "{undone:#?}");

    // When it is back, the rest is too.
    std::fs::rename(&away, &root).unwrap();
    assert_eq!(undo(&mut c).back.len(), 3);
    is_as_before(&c, &before, false);

    let mut c = full();
    remove(&mut c);
    std::fs::remove_file(c.p.root().join("snes/A.sfc")).unwrap();
    let undone = undo(&mut c);
    assert_eq!(undone.back.len(), 3);
    assert_eq!(undone.stays[0].why, BackWhy::Nowhere);
}

/// The library has a file with that name and size, and it is another.
#[test]
fn what_is_not_the_same_is_not_put_back() {
    let mut c = full();
    remove(&mut c);
    copying::spoil(&c.p.root().join("snes/A.sfc"));
    let undone = undo(&mut c);
    assert_eq!(undone.stays[0].why, BackWhy::Nowhere);
    assert!(!c.card().join("roms/snes/A.sfc").exists());
}

#[test]
fn a_name_that_is_taken_keeps_what_it_has() {
    let mut c = full();
    remove(&mut c);
    let file = c.card().join("roms/psx/Disc (Track 1).bin");
    put(&c.card(), "roms/psx/Disc (Track 1).bin", b"mine", T);
    let undone = undo(&mut c);
    assert_eq!(undone.stays.len(), 1);
    assert_eq!(undone.stays[0].why, BackWhy::NameTaken);
    assert_eq!(std::fs::read(&file).unwrap(), b"mine");
    // Nobody sees half a game.
    assert!(!c.card().join("roms/psx/Disc.cue").exists());
}

/// The removal stopped with the files aside, and something took the name of
/// one. That file is only there, with a name that nobody looks for: the job
/// waits, and the next undo gives it back.
#[test]
fn a_file_that_is_still_aside_keeps_the_job_open() {
    let only = "roms/snes/Only.sfc";
    let mut c = full();
    let (before, had) = (files(&c), contents(&c.card()));
    let (plan, at) = (plan(&c), c.card().join(only));
    let watching = copying::at_each(move |step, _| match step {
        Step::SetAside if !at.exists() => Act::Kill,
        _ => Act::Go,
    });
    assert!(try_remove(&mut c, &plan).is_err());
    drop(watching);
    put(&c.card(), only, b"mine", T);
    let undone = undo(&mut c);
    assert_eq!(undone.stays.len(), 1, "{undone:#?}");
    assert_eq!(undone.stays[0].why, BackWhy::NameTaken);
    nothing_is_lost(&c, &had, "with its name taken");
    assert!(
        paused_job(&c.data(), &c.storage()).unwrap().is_some(),
        "the job ended with a file aside: {:?}",
        c.there()
    );
    std::fs::remove_file(c.card().join(only)).unwrap();
    assert!(undo(&mut c).stays.is_empty());
    is_as_before(&c, &before, false);
}

/// Each file that has its name again is saved with it, in one go or after a
/// cut: a pull right after that would leave it empty on Linux.
#[test]
fn what_has_its_name_again_is_saved() {
    for n in 0..4 {
        for undoes in [true, false] {
            let (mut c, unsaved) = (full(), copying::Unsaved::default());
            let (plan, root) = (plan(&c), c.card().canonicalize().unwrap());
            let watching = unsaved.watch(Some((Step::SetAside, n)));
            assert!(try_remove(&mut c, &plan).is_err());
            drop(watching);
            let watching = unsaved.watch(None);
            if !undoes {
                assert!(try_go_on(&mut c).unwrap().paused.is_none());
            }
            assert!(undo(&mut c).stays.is_empty());
            drop(watching);
            let (left, when) = (unsaved.left(&root), format!("{n}, undoes {undoes}"));
            assert!(left.is_empty(), "{when}: not saved: {left:#?}");
        }
    }
}

/// «Darlo por terminado» looks at no card: what is aside is not given back,
/// and the job can still be undone.
#[test]
fn a_removal_that_was_closed_gives_back_what_was_aside() {
    let mut c = full();
    let before = files(&c);
    assert!(cut(&mut c, Step::SetAside, 0));
    let job = c.job_id();
    close_job(&c.p.path("db"), &c.data(), &job).unwrap();
    assert!(paused_job(&c.data(), &c.storage()).unwrap().is_none());
    assert!(undo(&mut c).stays.is_empty());
    is_as_before(&c, &before, false);
}

/// One line that the console wrote in its list since stays.
#[test]
fn a_list_that_changed_gets_the_lines_back() {
    let mut c = full();
    remove(&mut c);
    let path = c.card().join(LIST);
    let now = std::fs::read_to_string(&path).unwrap();
    let new = "\t<game>\n\t\t<path>./New.sfc</path>\n\t</game>\n</gameList>";
    std::fs::write(&path, now.replace("</gameList>", new)).unwrap();
    undo(&mut c);
    let list = std::fs::read_to_string(&path).unwrap();
    for one in [
        "./New.sfc",
        "./A.sfc",
        "./Only.sfc",
        "<playcount>7</playcount>",
        "<!-- mine -->",
    ] {
        assert_eq!(list.matches(one).count(), 1, "{one}: {list}");
    }
}

/// A clone of the card still has the games: the job was not done there.
#[test]
fn a_clone_that_has_them_changes_nothing() {
    let mut c = full();
    let clone = c.p.path("clone");
    devices_fx::copy_tree(&c.card(), &clone);
    remove(&mut c);
    std::fs::remove_dir_all(c.card()).unwrap();
    std::fs::rename(&clone, c.card()).unwrap();
    let before = tree(&c.card());
    let refused = try_undo(&mut c);
    assert!(
        matches!(refused, Err(DeviceError::NotDoneHere { .. })),
        "{refused:?}"
    );
    assert_eq!(tree(&c.card()), before);
}

/// The journal is lost, and the manifest is enough for what was kept.
#[test]
fn the_manifest_alone_puts_back_what_was_kept() {
    let mut c = full();
    let job = remove(&mut c).job;
    std::fs::remove_dir_all(c.data().join("jobs")).unwrap();
    let leave = c.leave();
    let undone = c.with(|db, env| put_back_kept(db, leave, &job, env).unwrap());
    assert_eq!(undone.back.len(), 1, "{undone:#?}");
    let file = c.card().join("roms/snes/Only.sfc");
    assert_eq!(std::fs::read(file).unwrap(), noise(800));
    let list = std::fs::read_to_string(c.card().join(LIST)).unwrap();
    assert!(list.contains("<playcount>7</playcount>"));
}

/// What copies does not take a removal for one of its own.
#[test]
fn a_copy_neither_goes_on_nor_is_undone_as_one() {
    let mut c = full();
    assert!(cut(&mut c, Step::Going, 0));
    let job = c.job_id();
    let before = tree(&c.card());
    let leave = c.leave();
    let refused = c.with(|db, env| resume_copy(db, leave, &job, env));
    assert!(matches!(refused, Err(DeviceError::BadChoice)));
    let leave = c.leave();
    let refused = c.with(|db, env| undo_copy(db, leave, &job, false, env));
    assert!(matches!(refused, Err(DeviceError::BadChoice)));
    assert_eq!(tree(&c.card()), before);
    assert!(device_job(&c.data(), &job).is_ok());
    // And the other way round.
    let mut c = Copying::new(&each_kind(), &[]);
    c.copy();
    assert!(matches!(try_undo(&mut c), Err(DeviceError::BadChoice)));
    let plan = plan(&c);
    assert!(try_remove(&mut c, &plan).is_err() || !plan.games.is_empty());
}

/// «Duplicados» set the library's file aside after the removal, outside of
/// any location: its journal says where.
#[test]
fn a_file_among_the_duplicates_set_aside_is_found() {
    let mut c = full();
    let before = files(&c);
    let removal = remove(&mut c).job;
    let (from, aside) = (c.p.root().join("snes/A.sfc"), c.p.path("Dups"));
    std::fs::create_dir_all(&aside).unwrap();
    let to = aside.join("A.sfc");
    std::fs::rename(&from, &to).unwrap();
    let job = coverly_core::write::Writer::begin(&aside, &c.data()).unwrap();
    let journal = c.data().join("jobs").join(job.finish().unwrap() + ".jsonl");
    let line = serde_json::json!({
        "type": "entry",
        "target": to,
        "op": { "kind": "moved", "from": from, "via": "rename" },
        "fp": { "size": 9000, "mtime_ns": 0 },
    });
    let text = std::fs::read_to_string(&journal).unwrap();
    let (header, done) = text.split_once('\n').unwrap();
    std::fs::write(&journal, format!("{header}\n{line}\n{done}")).unwrap();
    // The library forgot it.
    (c.p.f.db.conn())
        .execute("DELETE FROM files WHERE rel_path LIKE '%A.sfc'", [])
        .unwrap();
    let leave = c.leave();
    let undone = c.with(|db, env| undo_removal(db, leave, &removal, false, env).unwrap());
    assert!(undone.stays.is_empty(), "{undone:#?}");
    is_as_before(&c, &before, true);
}

/// Another removal kept those bytes, and it is the only place left.
#[test]
fn what_another_job_keeps_is_found() {
    let mut c = full();
    remove(&mut c);
    let first = c.job_id();
    let other = c
        .data()
        .join("devices-kept")
        .join(&c.d.id)
        .join("20270101T000000-0001");
    let own = c.data().join("devices-kept").join(&c.d.id).join(&first);
    std::fs::rename(own, other).unwrap();
    let undone = undo(&mut c);
    assert!(undone.stays.is_empty(), "{undone:#?}");
    let file = c.card().join("roms/snes/Only.sfc");
    assert_eq!(std::fs::read(file).unwrap(), noise(800));
}

/// The device was forgotten, and the same card was added again.
#[test]
fn a_forgotten_device_added_again_gets_its_games_back() {
    let mut c = full();
    let before = files(&c);
    remove(&mut c);
    c.p.f.db.forget_device(&c.d.id).unwrap();
    c.p.f.fake.unmount(&c.card());
    c.d = c.p.add("console");
    let d = c.d.clone();
    c.p.read(&d);
    let undone = undo(&mut c);
    assert!(undone.stays.is_empty(), "{undone:#?}");
    is_as_before(&c, &before, true);
}

/// The cover that Coverly had put there, and what it knew of all that.
#[test]
fn the_cover_and_what_coverly_knew_come_back() {
    let own: Vec<File> = vec![
        ("gba/A.gba", noise(3000)),
        ("gba/.media/A.png", copying::png(40, 60)),
    ];
    let there: Vec<File> = vec![
        ("roms/gba/Mine.gba", noise(77)),
        ("system/configs/emulationstation/es_settings.cfg", noise(9)),
    ];
    let mut c = Copying::of("batocera", "roms", &own, &there);
    c.copy();
    look(&mut c);
    let (before, cover) = (files(&c), "roms/gba/images/A-image.png");
    let left = "SELECT count(*) FROM device_left WHERE verified = 1";
    let (rows, picks) = (
        c.count(left),
        "SELECT count(*) FROM device_picks WHERE take = 1",
    );
    let wanted = c.count(picks);
    assert!(before.contains_key(cover) && rows > 1);
    let sql = "SELECT id FROM device_games WHERE rel_path = 'roms/gba/A.gba'";
    let id: String = c.p.f.db.conn().query_row(sql, [], |r| r.get(0)).unwrap();
    let plan = removing::plan_as(&c, &[id], false).unwrap();
    try_remove(&mut c, &plan).unwrap();
    assert!(!files(&c).contains_key(cover));
    let undone = undo(&mut c);
    assert!(undone.stays.is_empty(), "{undone:#?}");
    is_as_before(&c, &before, true);
    assert_eq!((c.count(left), c.count(picks)), (rows, wanted));
}

/// The card did not keep what was written: it gets no name, and the next
/// undo puts it there.
#[test]
fn what_the_card_did_not_keep_is_not_put_back() {
    let mut c = full();
    let before = files(&c);
    remove(&mut c);
    let watching = once_at(Step::Flushed, 0, |path| {
        copying::spoil(path);
        Act::Go
    });
    let undone = undo(&mut c);
    drop(watching);
    assert_eq!(undone.stays.len(), 1, "{undone:#?}");
    assert_eq!(undone.stays[0].why, BackWhy::CardRefused);
    assert!(!c.there().iter().any(|n| n.contains(".coverly-")));
    assert_eq!(undo(&mut c).back.len(), 1);
    is_as_before(&c, &before, false);
}

/// The job stopped with a game aside, and something wrote in it before it
/// went on.
#[test]
fn going_on_does_not_delete_what_changed_since() {
    let mut c = full();
    assert!(cut(&mut c, Step::Going, 0));
    let aside = c.there().into_iter().find(|n| n.contains(".coverly-"));
    let aside = c.card().join(aside.unwrap());
    std::fs::write(aside, b"what was written since").unwrap();
    let report = try_go_on(&mut c).unwrap();
    assert!(report.failed.is_empty() && report.paused.is_none());
    let stayed: Vec<&String> = report.removed.iter().flat_map(|g| &g.stayed).collect();
    assert_eq!(stayed.len(), 1, "{report:#?}");
    let now = std::fs::read(c.card().join(stayed[0])).unwrap();
    assert_eq!(now, b"what was written since");
}

#[test]
fn a_card_without_room_gets_nothing() {
    let mut c = full();
    remove(&mut c);
    let before = tree(&c.card());
    c.p.f.fake.set_space("uuid:console", 1 << 30, 1000);
    let undone = undo(&mut c);
    assert_eq!(
        undone.paused,
        Some(coverly_core::devices::copy::Paused::Full)
    );
    assert!(undone.back.is_empty());
    assert_eq!(tree(&c.card()), before);
}

/// «Continuar» would take off again what the user is putting back.
#[test]
fn an_undo_that_stopped_is_not_gone_on_with() {
    let mut c = full();
    let before = files(&c);
    assert!(cut(&mut c, Step::Stored, 1));
    set_copy_cut(Some((Step::Done, 0)));
    assert!(try_undo(&mut c).is_err());
    set_copy_cut(None);
    let refused = try_go_on(&mut c);
    assert!(
        matches!(refused, Err(DeviceError::WasUndoing { .. })),
        "{refused:?}"
    );
    undo(&mut c);
    is_as_before(&c, &before, false);
}

/// Something takes the name of the sheet while the tracks are written.
#[test]
fn a_name_taken_in_the_middle_leaves_no_half_game() {
    let mut c = full();
    remove(&mut c);
    let cue = c.card().join("roms/psx/Disc.cue");
    let to = cue.clone();
    let watching = copying::at_each(move |step, path| {
        if step == Step::ReadBack && path.to_string_lossy().contains("psx") {
            std::fs::write(&to, b"mine").unwrap();
        }
        Act::Go
    });
    let undone = undo(&mut c);
    drop(watching);
    assert_eq!(undone.stays[0].why, BackWhy::NameTaken, "{undone:#?}");
    assert_eq!(std::fs::read(&cue).unwrap(), b"mine");
    let there = c.there();
    let of_disc = there
        .iter()
        .filter(|n| n.contains("Track") || n.contains(".coverly-"));
    assert_eq!(of_disc.count(), 0, "{there:#?}");
}

/// The list names only the games that are there.
#[test]
fn a_game_that_stays_off_gets_no_line() {
    let mut c = full();
    remove(&mut c);
    std::fs::remove_file(c.p.root().join("snes/A.sfc")).unwrap();
    assert_eq!(undo(&mut c).stays.len(), 1);
    let list = std::fs::read_to_string(c.card().join(LIST)).unwrap();
    assert!(
        list.contains("./Only.sfc") && !list.contains("./A.sfc"),
        "{list}"
    );
}
