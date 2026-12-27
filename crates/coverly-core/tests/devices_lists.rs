//! The list of games of Batocera and Knulli, `gamelist.xml`: the one file of
//! the user's that a copy to a device changes. It only gets lines, there is a
//! copy of it on the computer first, and undoing takes out only those lines.

#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::fs;

use copying::{at_each, bytes, once_at, png, Copying, File};
use coverly_core::devices::copy::{set_copy_cut, Act, CopyWhy, Paused, Step};
use coverly_core::devices::resume::resume_copy;
use coverly_core::devices::undo::{undo_copy, DeviceUndo};
use coverly_core::organize::target::set_decomposes_override;
use devices_fx::noise;

const LIST: &str = "roms/gba/gamelist.xml";

/// As the console leaves it, with a favourite, hours played, a comment and
/// something that Coverly does not know.
const OLD: &str = "<?xml version=\"1.0\"?>\r\n<!-- mine -->\r\n<gameList>\r\n\t<folder><path>./hacks</path></folder>\r\n\t<game id=\"7\">\r\n\t\t<path>./Old.gba</path>\r\n\t\t<name>Old &amp; good</name>\r\n\t\t<image>./media/Old.png</image>\r\n\t\t<favorite>true</favorite>\r\n\t\t<playcount>12</playcount>\r\n\t</game>\r\n</gameList>\r\n";

/// Games `names` of GBA with their covers, and a card of Batocera with `list`.
fn console(names: &[&str], list: Option<&str>) -> Copying {
    console_with(names, list, &[])
}

/// The same, with some of the games there from the first day.
fn console_with(names: &[&str], list: Option<&str>, first: &[&str]) -> Copying {
    let own: Vec<(String, Vec<u8>)> = (names.iter())
        .flat_map(|n| {
            let game = (format!("gba/{n}.gba"), noise(3000 + n.len()));
            [game, (format!("gba/.media/{n}.png"), png(40, 60))]
        })
        .collect();
    let settings = "system/configs/emulationstation/es_settings.cfg";
    let mut there: Vec<File> = vec![("roms/gba/Old.gba", noise(77)), (settings, noise(9))];
    let first: Vec<(String, Vec<u8>)> = (first.iter())
        .map(|n| (format!("roms/gba/{n}.gba"), noise(3000 + n.len())))
        .collect();
    there.extend(copying::borrowed(&first));
    there.extend(list.map(|l| (LIST, l.as_bytes().to_vec())));
    Copying::of("batocera", "roms", &copying::borrowed(&own), &there)
}

fn list(c: &Copying) -> String {
    fs::read_to_string(c.card().join(LIST)).unwrap()
}

fn undo(c: &mut Copying) -> DeviceUndo {
    let (job, leave) = (c.job_id(), c.leave());
    c.with(|db, env| undo_copy(db, leave, &job, false, env))
        .unwrap()
}

fn go_on(c: &mut Copying) -> coverly_core::devices::copy::CopyReport {
    let (job, leave) = (c.job_id(), c.leave());
    c.with(|db, env| resume_copy(db, leave, &job, env)).unwrap()
}

/// Nothing with a name of Coverly's is left on the card.
fn is_clean(c: &Copying) -> bool {
    !c.there().iter().any(|n| n.contains(".coverly-"))
}

fn entry(name: &str, nl: &str) -> String {
    [
        "\t<game>".to_string(),
        format!("\t\t<path>./{name}.gba</path>"),
        format!("\t\t<name>{name}</name>"),
        format!("\t\t<thumbnail>./images/{name}-image.png</thumbnail>"),
        format!("\t\t<image>./images/{name}-image.png</image>"),
        "\t</game>".to_string(),
    ]
    .map(|l| format!("{l}{nl}"))
    .concat()
}

#[test]
fn every_other_byte_is_the_same() {
    let mut c = console(&["A", "B & C"], Some(OLD));
    let r = c.copy();
    assert_eq!((r.done.len(), r.pictures.len()), (2, 2), "{r:?}");
    assert_eq!(
        (r.lists.clone(), r.lists_failed.len()),
        (vec!["gba".to_string()], 0)
    );
    let ours = entry("A", "\r\n") + &entry("B &amp; C", "\r\n");
    let want = OLD.replace("</gameList>", &format!("{ours}</gameList>"));
    assert_eq!(list(&c), want);
    assert!(is_clean(&c), "{:?}", c.there());
}

/// There is a copy of it on the computer before anything changes on the card.
#[test]
fn it_is_kept_on_the_computer_first() {
    let mut c = console(&["A"], Some(OLD));
    let kept = c.data().join("backups");
    let (seen, card) = (std::rc::Rc::new(std::cell::Cell::new(false)), c.card());
    let into = seen.clone();
    let _w = at_each(move |_, _| {
        let now = fs::read_to_string(card.join(LIST)).ok();
        if now.as_deref() != Some(OLD) {
            let has = devices_fx::tree(&kept).into_values().any(
                |e| matches!(e, devices_fx::Entry::File { bytes, .. } if bytes == OLD.as_bytes()),
            );
            assert!(has, "the list changed before it was kept");
            into.set(true);
        }
        Act::Go
    });
    c.copy();
    assert!(seen.get());
}

#[test]
fn a_favourite_survives_the_copy_and_the_undo() {
    let mut c = console(&["A"], Some(OLD));
    c.copy();
    assert!(list(&c).contains("<favorite>true</favorite>"));
    let u = undo(&mut c);
    assert_eq!((u.undone.len(), u.lists_kept.len()), (1, 0), "{u:?}");
    assert_eq!(list(&c), OLD);
    assert!(is_clean(&c));
}

/// A game with a picture of its own stays as it is, and gets no other; one
/// that names none gets ours, and nothing else of it changes.
#[test]
fn an_entry_that_was_there_is_not_changed() {
    let old = "<gameList>\n\t<game>\n\t\t<path>./A.gba</path>\n\t\t<image>./x/mine.png</image>\n\t</game>\n\t<game>\n\t\t<path>./B.gba</path>\n\t\t<image/>\n\t\t<favorite>true</favorite>\n\t</game>\n</gameList>\n";
    let mut c = console(&["A", "B"], Some(old));
    let p = c.plan();
    assert_eq!((p.games.len(), p.pictures.len(), p.art.taken), (2, 1, 1));
    c.copy();
    let cover = "./images/B-image.png";
    let want = old
        .replace("<image/>", &format!("<image>{cover}</image>"))
        .replace(
            "true</favorite>",
            &format!("true</favorite>\n\t\t<thumbnail>{cover}</thumbnail>"),
        );
    assert_eq!(list(&c), want);
    undo(&mut c);
    assert_eq!(list(&c), old);
}

/// At whatever moment the program dies, the old list or the new one is whole
/// on the card, with one name or the other, and going on puts it right.
#[test]
fn cut_at_each_step_leaves_a_whole_list() {
    use Step::*;
    let all = [
        Opened,
        Temp,
        Part,
        Written,
        Flushed,
        ReadBack,
        Ready,
        Named,
        NamesFlushed,
        Deleted,
        Done,
        Stored,
    ];
    let mut whole = console(&["A", "B"], Some(OLD));
    whole.copy();
    let (new, want) = (list(&whole), bytes(&whole));
    for step in all {
        for n in 0.. {
            let mut c = console(&["A", "B"], Some(OLD));
            if !c.cut(step, n) {
                assert!(n > 0 || step == Deleted, "{step:?} never happens");
                break;
            }
            let dir = c.card().join("roms/gba");
            let texts: Vec<String> = (fs::read_dir(dir).unwrap())
                .filter_map(|e| fs::read_to_string(e.unwrap().path()).ok())
                .collect();
            assert!(
                texts.iter().any(|t| *t == OLD || *t == new),
                "{step:?} {n}: no whole list"
            );
            go_on(&mut c);
            assert_eq!(bytes(&c), want, "{step:?} {n}");
            undo(&mut c);
            assert_eq!(list(&c), OLD, "{step:?} {n}: undone");
            assert!(is_clean(&c), "{step:?} {n}");
        }
    }
}

/// The same for an undo.
#[test]
fn an_undo_cut_at_each_step_leaves_a_whole_list() {
    use Step::*;
    for step in [Temp, Flushed, ReadBack, Named, Deleted, Done] {
        for n in 0.. {
            let mut c = console(&["A"], Some(OLD));
            c.copy();
            let new = list(&c);
            let (job, leave) = (c.job_id(), c.leave());
            set_copy_cut(Some((step, n)));
            let done = c.with(|db, env| undo_copy(db, leave, &job, false, env));
            set_copy_cut(None);
            if done.is_ok() {
                assert!(n > 0, "{step:?} never happens");
                break;
            }
            let dir = c.card().join("roms/gba");
            let whole = (fs::read_dir(dir).unwrap())
                .filter_map(|e| fs::read_to_string(e.unwrap().path()).ok())
                .any(|t| t == OLD || t == new);
            assert!(whole, "{step:?} {n}: no whole list");
            undo(&mut c);
            assert_eq!(list(&c), OLD, "{step:?} {n}");
            assert!(is_clean(&c), "{step:?} {n}: {:?}", c.there());
        }
    }
}

#[test]
fn a_list_that_changed_meanwhile_is_read_again() {
    let mut c = console(&["A"], Some(OLD));
    let newer = OLD.replace("<playcount>12<", "<playcount>13<");
    let (path, text) = (c.card().join(LIST), newer.clone());
    let done = std::cell::Cell::new(false);
    let _w = at_each(move |step, at| {
        // The new list is written, and has not its name.
        let is_list = fs::read(at).is_ok_and(|b| b.starts_with(b"<?xml"));
        if step == Step::ReadBack && is_list && !done.replace(true) {
            fs::write(&path, &text).unwrap();
        }
        Act::Go
    });
    let r = c.copy();
    assert_eq!(r.lists.len(), 1, "{r:?}");
    let ours = entry("A", "\r\n");
    assert_eq!(
        list(&c),
        newer.replace("</gameList>", &format!("{ours}</gameList>"))
    );
    drop(_w);
    undo(&mut c);
    assert_eq!(list(&c), newer);
}

/// Its covers would be seen by nobody: the games go alone, and it is said.
#[test]
fn a_damaged_list_is_left() {
    for bad in ["<gameList><game></gameList>", "", "<!DOCTYPE x><gameList/>"] {
        let mut c = console(&["A"], Some(bad));
        let p = c.plan();
        assert_eq!((p.games.len(), p.pictures.len()), (1, 0), "{bad:?}");
        assert_eq!(p.bad_lists, ["gba"], "{bad:?}");
        let r = c.copy();
        assert_eq!((r.done.len(), r.lists.len()), (1, 0));
        assert_eq!(list(&c), bad);
    }
}

/// The same when it broke after the preview.
#[test]
fn a_list_damaged_later_is_left_too() {
    let mut c = console(&["A"], Some(OLD));
    let plan = c.plan();
    fs::write(c.card().join(LIST), "<gameList><game></gameList>").unwrap();
    let r = c.try_copy_of(&plan).unwrap();
    assert_eq!((r.done.len(), r.paused.clone()), (1, None));
    assert_eq!(r.lists_failed, [("gba".to_string(), CopyWhy::BadList)]);
    assert_eq!(list(&c), "<gameList><game></gameList>");
    let u = undo(&mut c);
    assert_eq!((u.undone.len(), u.lists_kept.len()), (1, 0), "{u:?}");
    assert!(is_clean(&c));
}

/// It was played: what the console wrote in our lines is of the user.
#[test]
fn an_entry_the_console_wrote_in_stays() {
    let mut c = console(&["A", "B"], Some(OLD));
    c.copy();
    let name = "<name>A</name>";
    let played = list(&c).replace(name, &format!("{name}\r\n\t\t<playcount>1</playcount>"));
    fs::write(c.card().join(LIST), &played).unwrap();
    let u = undo(&mut c);
    assert_eq!(u.undone.len(), 2);
    assert_eq!(u.lists_kept, [("gba".to_string(), CopyWhy::Changed)]);
    assert_eq!(list(&c), played.replace(&entry("B", "\r\n"), ""));
}

/// The console writes the whole file again, with other spaces, each time.
#[test]
fn a_list_with_other_spaces_is_the_same_list() {
    let mut c = console(&["A"], Some(OLD));
    c.copy();
    let again = list(&c).replace("\r\n", "\n").replace('\t', "  ");
    fs::write(c.card().join(LIST), again).unwrap();
    let u = undo(&mut c);
    assert_eq!(u.lists_kept.len(), 0);
    assert_eq!(list(&c), OLD.replace("\r\n", "\n").replace('\t', "  "));
}

#[test]
fn a_new_list_goes_whole_if_nobody_touched_it() {
    let mut c = console(&["A"], None);
    let before = bytes(&c);
    c.copy();
    assert!(list(&c).contains("<path>./A.gba</path>"));
    undo(&mut c);
    assert_eq!(bytes(&c), before);
}

/// Its game is another one by now, so it stays, and so do its lines.
#[test]
fn a_game_that_stays_keeps_its_lines() {
    let mut c = console(&["A", "B"], Some(OLD));
    c.copy();
    copying::spoil(&c.card().join("roms/gba/A.gba"));
    let u = undo(&mut c);
    assert_eq!((u.undone.len(), u.changed.len()), (1, 1), "{u:?}");
    let want = OLD.replace("</gameList>", &(entry("A", "\r\n") + "</gameList>"));
    assert_eq!(list(&c), want);
}

/// A game that could not be copied is not in the list.
#[test]
fn only_what_got_there_is_listed() {
    let mut c = console(&["A", "B"], Some(OLD));
    let plan = c.plan();
    fs::remove_file(c.p.root().join("gba/A.gba")).unwrap();
    let r = c.try_copy_of(&plan).unwrap();
    assert_eq!((r.done.len(), r.failed.len(), r.lists.len()), (1, 1, 1));
    assert!(!list(&c).contains("A.gba"));
    assert!(list(&c).contains("B.gba"));
}

/// What stopped before the list is listed when it goes on, with all that was
/// copied before.
#[test]
fn it_is_written_when_the_copy_goes_on() {
    let mut c = console(&["A", "B"], Some(OLD));
    let w = once_at(Step::Ready, 3, |_| {
        Act::Fail(std::io::ErrorKind::Other.into())
    });
    let r = c.copy();
    drop(w);
    assert_eq!(r.paused, Some(Paused::CardFailed), "{r:?}");
    assert_eq!(list(&c), OLD);
    let r = go_on(&mut c);
    assert_eq!((r.lists.len(), r.paused), (1, None));
    for name in ["A", "B"] {
        assert!(list(&c).contains(&entry(name, "\r\n")), "{name}");
    }
}

/// The cable goes while the list has no name: it gets its own again, or it is
/// there with one of Coverly's until the copy goes on.
#[test]
fn a_write_that_fails_puts_the_old_one_back() {
    for n in 0..3 {
        let mut c = console(&["A"], Some(OLD));
        // The names of the game, its cover and then those of the list.
        let w = once_at(Step::Named, 2 + n, |_| {
            Act::Fail(std::io::ErrorKind::Other.into())
        });
        let r = c.copy();
        drop(w);
        assert!(c.card().join(LIST).exists(), "{n}: it has no name");
        if r.paused.is_some() {
            go_on(&mut c);
        }
        assert!(list(&c).contains("<playcount>12</playcount>"), "{n}");
        assert!(list(&c).contains("A.gba"), "{n}");
        assert!(is_clean(&c), "{n}: {:?}", c.there());
    }
}

/// A job of covers alone: the lines go with them, and the game stays.
#[test]
fn covers_of_games_that_were_there_are_listed_too() {
    let mut c = console_with(&["A"], Some(OLD), &["A"]);
    c.every_picture = true;
    let r = c.copy();
    assert_eq!(
        (r.done.len(), r.pictures.len(), r.lists.len()),
        (0, 1, 1),
        "{r:?}"
    );
    assert!(c.job().is_of_pictures());
    assert_eq!(c.job().count(), 1);
    assert!(list(&c).contains(&entry("A", "\r\n")));
    let u = undo(&mut c);
    assert_eq!(u.pictures.len(), 1);
    assert_eq!(list(&c), OLD);
}

/// One of two systems says nothing of the other, and each has its own list.
#[test]
fn each_system_has_its_list() {
    let own: Vec<(String, Vec<u8>)> = ["gba/A.gba", "snes/B.sfc"]
        .iter()
        .flat_map(|g| {
            let (dir, name) = g.split_once('/').unwrap();
            let stem = name.split('.').next().unwrap();
            [
                (g.to_string(), noise(2000 + name.len())),
                (format!("{dir}/.media/{stem}.png"), png(30, 30)),
            ]
        })
        .collect();
    let mut c = Copying::of("knulli", "roms", &copying::borrowed(&own), &[]);
    let r = c.copy();
    assert_eq!(r.lists, ["gba", "snes"], "{r:?}");
    for (dir, rom) in [("gba", "A.gba"), ("snes", "B.sfc")] {
        let text = fs::read_to_string(c.card().join(format!("roms/{dir}/gamelist.xml"))).unwrap();
        assert!(text.contains(rom), "{text}");
        assert_eq!(text.matches("<game>").count(), 1);
    }
}

/// A game that is copied without a picture needs no line.
#[test]
fn a_console_without_covers_keeps_its_list() {
    let own = [("gba/A.gba", noise(900))];
    let mut c = Copying::of("batocera", "roms", &own, &[(LIST, OLD.into())]);
    let r = c.copy();
    assert_eq!((r.done.len(), r.lists.len()), (1, 0));
    assert_eq!(list(&c), OLD);
}

/// Each copy takes out its own lines, whichever is undone first.
#[test]
fn two_copies_are_undone_in_any_order() {
    let mut c = console(&["A", "B"], Some(OLD));
    let mut first = c.plan();
    let b = first.games.iter().position(|g| g.title == "B").unwrap();
    let id = first.games.remove(b).game;
    first.pictures.retain(|p| p.game != id);
    c.try_copy_of(&first).unwrap();
    let one = c.job_id();
    c.d = c.p.f.db.device(&c.d.id).unwrap();
    let mut second = c.plan();
    second.games.retain(|g| g.game == id);
    second.pictures.retain(|p| p.game == id);
    c.try_copy_of(&second).unwrap();
    assert_ne!(c.job_id(), one);
    let leave = c.leave();
    c.with(|db, env| undo_copy(db, leave, &one, false, env))
        .unwrap();
    let want = OLD.replace("</gameList>", &(entry("B", "\r\n") + "</gameList>"));
    assert_eq!(list(&c), want);
    undo(&mut c);
    assert_eq!(list(&c), OLD);
}

/// Killed while the list had no name, and the console was used like that: it
/// made another. That one stays, and the user's is beside it.
#[test]
fn the_list_of_the_user_is_never_lost() {
    let mut c = console(&["A"], Some(OLD));
    // The names of the game and of its cover come first.
    assert!(c.cut(Step::Named, 2));
    assert!(!c.card().join(LIST).exists());
    let other = "<gameList>\n</gameList>\n";
    fs::write(c.card().join(LIST), other).unwrap();
    let r = go_on(&mut c);
    assert_eq!(r.lists_failed, [("gba".to_string(), CopyWhy::Changed)]);
    assert_eq!(list(&c), other);
    let beside = c.card().join("roms/gba/gamelist.old.xml");
    assert_eq!(fs::read_to_string(beside).unwrap(), OLD);
    assert!(is_clean(&c));
}

/// The same at the last moment, when it has already another name.
#[test]
fn what_is_written_at_the_last_moment_is_kept() {
    let mut c = console(&["A"], Some(OLD));
    let newer = OLD.replace("<playcount>12<", "<playcount>13<");
    let text = newer.clone();
    let w = once_at(Step::Named, 2, move |aside| {
        fs::write(aside, &text).unwrap();
        Act::Go
    });
    let r = c.copy();
    drop(w);
    assert_eq!(r.lists.len(), 1, "{r:?}");
    let ours = entry("A", "\r\n");
    assert_eq!(
        list(&c),
        newer.replace("</gameList>", &format!("{ours}</gameList>"))
    );
    assert!(is_clean(&c));
}

/// It got a picture of its own after the preview.
#[test]
fn a_picture_chosen_meanwhile_stays() {
    let mut c = console(&["A"], None);
    let plan = c.plan();
    let own =
        "<gameList>\n\t<game><path>./A.gba</path><image>./x/mine.png</image></game>\n</gameList>\n";
    fs::write(c.card().join(LIST), own).unwrap();
    let r = c.try_copy_of(&plan).unwrap();
    assert_eq!((r.lists.len(), r.lists_failed.len()), (0, 0), "{r:?}");
    assert_eq!(list(&c), own);
}

/// The console saves the whole list its own way: an apostrophe as it is, and
/// what is empty in short.
#[test]
fn a_list_that_the_console_saved_is_the_same_list() {
    let old = OLD.replace("</game>", "\t<desc></desc>\r\n\t</game>");
    let name = "Kirby's Dream & more";
    let mut c = console(&[name], Some(&old));
    c.copy();
    let text = list(&c);
    assert!(
        text.contains("<name>Kirby's Dream &amp; more</name>"),
        "{text}"
    );
    let saved = |t: &str| {
        t.replace("\r\n", "\n")
            .replace("<desc></desc>", "<desc />")
            .replace("&apos;", "'")
    };
    fs::write(c.card().join(LIST), saved(&text)).unwrap();
    let u = undo(&mut c);
    assert_eq!((u.undone.len(), u.lists_kept.len()), (1, 0), "{u:?}");
    assert_eq!(list(&c), saved(&old));
}

/// The same in an entry of the user's that only got its picture.
#[test]
fn a_filled_entry_that_the_console_saved_is_as_it_was() {
    let old = "<gameList>\n\t<game>\n\t\t<path>./Kirby&apos;s.gba</path>\n\t\t<image></image>\n\t\t<desc></desc>\n\t</game>\n</gameList>\n";
    let mut c = console(&["Kirby's"], Some(old));
    c.copy();
    let saved = list(&c)
        .replace("&apos;", "'")
        .replace("<desc></desc>", "<desc />");
    assert!(saved.contains("images/Kirby's-image.png"), "{saved}");
    fs::write(c.card().join(LIST), saved).unwrap();
    let u = undo(&mut c);
    assert_eq!(u.lists_kept.len(), 0, "{u:?}");
    assert_eq!(list(&c), old);
}

/// What the console did not save of a game of `system`, as it leaves it when
/// the power goes.
fn power_cut(c: &Copying, system: &str) -> std::path::PathBuf {
    let dir = c.card().join(RECOVERY).join(system).join("hacks");
    fs::create_dir_all(&dir).unwrap();
    let text = format!(
        "<gameList parentHash=\"{}\"><game><path>./Old.gba</path><favorite>true</favorite></game></gameList>",
        OLD.len()
    );
    fs::write(dir.join("Old.xml"), text).unwrap();
    dir
}

const RECOVERY: &str = "system/configs/emulationstation/recovery";

fn unsaved() -> Vec<(String, CopyWhy)> {
    vec![("gba".to_string(), CopyWhy::UnsavedList)]
}

/// It would drop what it did not save if its list changed: the games go
/// alone, and their covers when it was shut down properly.
#[test]
fn a_list_that_the_console_did_not_save_is_left() {
    let mut c = console(&["A"], Some(OLD));
    let dir = power_cut(&c, "gba");
    let p = c.plan();
    assert_eq!((p.games.len(), p.pictures.len(), p.lists.len()), (1, 0, 0));
    assert_eq!((p.unsaved_lists.len(), p.bad_lists.len()), (1, 0));
    let r = c.copy();
    assert_eq!((r.done.len(), r.pictures.len(), r.lists.len()), (1, 0, 0));
    assert_eq!(list(&c), OLD);
    assert!(dir.join("Old.xml").exists());

    fs::remove_file(dir.join("Old.xml")).unwrap();
    let d = c.p.f.db.device(&c.d.id).unwrap();
    c.p.read(&d);
    c.p.gather(&d, coverly_core::devices::gather::Again::Changed);
    c.d = c.p.f.db.device(&d.id).unwrap();
    // «Copy missing covers»: the game was there already.
    c.every_picture = true;
    let p = c.plan();
    assert_eq!((p.pictures.len(), p.lists.len()), (1, 1), "{p:?}");
    assert_eq!((p.unsaved_lists.len(), p.console_unseen), (0, false));
}

/// Of another system, or what macOS leaves beside a file.
#[test]
fn what_is_not_of_that_list_does_not_stop_it() {
    let mut c = console(&["A"], Some(OLD));
    power_cut(&c, "snes");
    let dir = c.card().join(RECOVERY).join("gba");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("._Old.xml"), "x").unwrap();
    assert_eq!(c.copy().lists, ["gba"]);
}

/// The same when it is there after the preview, up to the last moment.
#[test]
fn it_is_looked_for_again_before_the_list_changes() {
    let mut c = console(&["A"], Some(OLD));
    let card = c.card();
    let w = at_each(move |step, at| {
        if step == Step::Ready && at.ends_with(card.file_name().unwrap()) {
            let dir = card.join(RECOVERY).join("GBA");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("Old.xml"), "<gameList/>").unwrap();
        }
        Act::Go
    });
    let r = c.copy();
    drop(w);
    assert_eq!(r.lists_failed, unsaved(), "{r:?}");
    assert_eq!((r.done.len(), r.paused.clone()), (1, None));
    assert_eq!(list(&c), OLD);
    assert!(is_clean(&c), "{:?}", c.there());
}

/// The lines stay until it was shut down properly, and then they go with
/// another undo.
#[test]
fn an_undo_waits_for_the_console_to_save() {
    for old in [Some(OLD), None] {
        let mut c = console(&["A"], old);
        c.copy();
        let new = list(&c);
        let dir = power_cut(&c, "gba");
        let u = undo(&mut c);
        assert_eq!((u.undone.len(), u.lists_kept.clone()), (1, unsaved()));
        assert_eq!(list(&c), new);
        assert!(is_clean(&c));

        fs::remove_file(dir.join("Old.xml")).unwrap();
        let u = undo(&mut c);
        assert_eq!((u.undone.len(), u.lists_kept.len()), (0, 0), "{u:?}");
        match old {
            Some(old) => assert_eq!(list(&c), old),
            None => assert!(!c.card().join(LIST).exists()),
        }
    }
}

/// With only the games on the card, nobody knows what the console did not
/// save: it is said before anything is copied.
#[test]
fn a_card_with_only_games_is_told() {
    let own = [("gba/A.gba", noise(900)), ("gba/.media/A.png", png(40, 60))];
    let c = Copying::of("batocera", "roms", &own, &[(LIST, OLD.into())]);
    let before = c.plan();
    assert!(before.console_unseen);
    fs::create_dir_all(c.card().join("system/configs/emulationstation")).unwrap();
    let after = c.plan();
    assert!(!after.console_unseen);
    assert_ne!(before.stamp, after.stamp);
    // Nor when no list changes.
    let c = Copying::of("batocera", "roms", &own[..1], &[]);
    assert!(!c.plan().console_unseen);
}

/// The copy of the list that was kept on the computer was deleted.
#[test]
fn an_undo_without_its_backup_says_so() {
    let mut c = console(&["A"], Some(OLD));
    c.copy();
    let new = list(&c);
    fs::remove_dir_all(c.data().join("backups")).unwrap();
    let u = undo(&mut c);
    assert_eq!(u.lists_kept, [("gba".to_string(), CopyWhy::NoBackup)]);
    assert_eq!(list(&c), new);
}

/// macOS gives the names of a FAT card decomposed, and the console looks for
/// them as they are on the card.
#[test]
fn names_with_accents_are_listed_as_the_card_has_them() {
    let (apart, whole) = ("Poke\u{301}mon", "Pok\u{e9}mon");
    for (fat, want, other) in [(true, whole, apart), (false, apart, whole)] {
        set_decomposes_override(Some(fat));
        let mut c = console(&[apart], Some(OLD));
        c.copy();
        let text = list(&c);
        for line in [
            format!("<path>./{want}.gba</path>"),
            format!("<name>{want}</name>"),
            format!("<image>./images/{want}-image.png</image>"),
        ] {
            assert!(text.contains(&line), "{fat}: {text}");
        }
        assert!(!text.contains(other), "{fat}: {text}");
        let u = undo(&mut c);
        assert_eq!((u.lists_kept.len(), list(&c)), (0, OLD.to_string()));
        set_decomposes_override(None);
    }
}

/// Also when it is only an attribute.
#[test]
fn an_attribute_the_console_wrote_stays() {
    let old = "<gameList>\n\t<game id=\"7\">\n\t\t<path>./A.gba</path>\n\t</game>\n</gameList>\n";
    let mut c = console(&["A"], Some(old));
    c.copy();
    let new = list(&c).replace("id=\"7\"", "id=\"8\"");
    fs::write(c.card().join(LIST), &new).unwrap();
    let u = undo(&mut c);
    assert_eq!(u.lists_kept, [("gba".to_string(), CopyWhy::Changed)]);
    assert_eq!(list(&c), new);
}
