//! What each format of disk does with names, dates, room and permissions.
//! Part of `devices_images.rs`, which has the disks.

use std::time::{Duration, SystemTime};

use coverly_core::write::name_key;

use crate::*;

/// The id of the game of the card at `rel`, which the system may give with
/// its accents written in another way.
fn id_of(card: &Card, rel: &str) -> String {
    let conn = card.c.p.f.db.conn();
    let mut query = conn
        .prepare("SELECT id, rel_path FROM device_games WHERE missing_since IS NULL")
        .unwrap();
    let all: Vec<(String, String)> = (query.query_map([], |r| Ok((r.get(0)?, r.get(1)?))))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    // Written the same, or else the only one like it.
    let same = all.iter().find(|(_, r)| r == rel);
    let like = || all.iter().find(|(_, r)| name_key(r) == name_key(rel));
    (same.or_else(like))
        .unwrap_or_else(|| panic!("{rel} is not in {all:#?}"))
        .0
        .clone()
}

/// What was not flushed, and what only the memory of the system knew, goes.
fn in_and_out(card: &Card) {
    let at = card.at();
    flush(&at);
    card.disk.pull();
    card.disk.put(&at);
}

/// Takes the game at `rel` off the card, only that one, and puts it back.
fn off_and_back(card: &mut Card, rel: &str, what: &str) {
    look(&mut card.c);
    let (before, had) = (card.tree(), contents(&card.at()));
    let plan = plan_as(&card.c, &[id_of(card, rel)], false).unwrap();
    assert_eq!(plan.games.len(), 1, "{what} {:#?}", plan.left);
    let report = try_remove(&mut card.c, &plan).unwrap();
    assert!(
        report.paused.is_none() && report.failed.is_empty(),
        "{what} {report:#?}"
    );
    nothing_is_lost(&card.c, &had, what);
    let mut left = before.clone();
    assert!(left.remove(rel).is_some(), "{what}");
    // A folder that had only that goes with it.
    let dir = rel.rsplit_once('/').unwrap().0;
    if !left.keys().any(|n| n.starts_with(&format!("{dir}/"))) {
        left.remove(dir);
    }
    same_tree(&card.tree(), &left, what);
    let undone = changing::undo(&mut card.c);
    assert!(
        undone.stays.is_empty() && undone.paused.is_none(),
        "{what} {undone:#?}"
    );
    same_tree(&card.tree(), &before, what);
}

type Tree = BTreeMap<String, Option<Vec<u8>>>;

/// It says only the names that differ.
fn same_tree(is: &Tree, wanted: &Tree, what: &str) {
    let apart = |a: &Tree, b: &Tree| -> Vec<String> {
        let odd = a.iter().filter(|(k, v)| b.get(*k) != Some(*v));
        odd.map(|(k, _)| k.clone()).collect()
    };
    let (more, less) = (apart(is, wanted), apart(wanted, is));
    assert!(
        more.is_empty() && less.is_empty(),
        "{what}: there is {more:?}, and it should be {less:?}"
    );
}

/// Two names that differ in the case or in how the accents are written are
/// two games where the format takes them for two, and one never goes for the
/// other.
#[test]
#[ignore = "needs disk images"]
fn names_that_look_alike() {
    const CASE: [&str; 2] = ["roms/gba/Two.gba", "roms/gba/TWO.gba"];
    const ACCENTS: [&str; 2] = ["roms/gba/Pok\u{e9}mon.gba", "roms/gba/Poke\u{301}mon.gba"];
    for kind in kinds() {
        let there: Vec<(&str, Vec<u8>)> = ([CASE, ACCENTS].concat().into_iter().enumerate())
            .map(|(i, rel)| (rel, noise(5000 + i)))
            .collect();
        let own = [("gba/two.gba", noise(7000))];
        let mut card = Card::with("alike", kind, &own, &there);
        in_and_out(&card);
        let like = |rel: &str| -> Vec<String> {
            let all = card.tree().into_keys();
            all.filter(|n| name_key(n) == name_key(rel)).collect()
        };
        let (case, accents) = (like(CASE[0]), like(ACCENTS[0]));
        let two = match kind {
            "fat32" | "exfat" | "ntfs" | "hfs+" | "apfs" => 1,
            _ => 2,
        };
        assert_eq!(case.len(), two, "{kind} {case:?}");
        if cfg!(not(target_os = "macos")) {
            assert_eq!(accents.len(), 2, "{kind} {accents:?}");
        }
        for rel in case.iter().chain(&accents) {
            off_and_back(&mut card, rel, &format!("{kind} {rel:?}"));
        }
        // In another case, it is never written over them nor beside them.
        let (plan, before) = (card.c.plan(), card.tree());
        assert!(plan.games.is_empty(), "{kind} {plan:#?}");
        assert_eq!(plan.left.len(), 1, "{kind} {plan:#?}");
        assert_eq!(card.tree(), before, "{kind}");
    }
}

/// `: * ? " < > |`, and a dot or a space at the end. Windows refuses them
/// everywhere, and FAT and exFAT also elsewhere.
#[test]
#[ignore = "needs disk images"]
fn names_that_windows_refuses() {
    const DISC: &str =
        "FILE \"Disc: 1.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
    for kind in kinds() {
        // A disk of Windows cannot have them in the library either.
        let own: Vec<File> = match cfg!(windows) {
            true => vec![("snes/What_.sfc", noise(3000))],
            false => vec![
                ("snes/What? A: \"Test\" <1>|2*.sfc", noise(3000)),
                ("psx/Disc: 1.cue", DISC.into()),
                ("psx/Disc: 1.bin", noise(4704)),
            ],
        };
        let mut card = Card::new("refused", kind, &own);
        let (before, plan) = (card.tree(), card.c.plan());
        assert_eq!(plan.games.len(), 1, "{kind} {plan:#?}");
        if cfg!(not(windows)) {
            // The list of its tracks names them: they cannot be renamed.
            let why = &plan.left[0].why;
            assert!(matches!(why, LeftOut::BadName { .. }), "{kind} {why:?}");
            let to = &plan.games[0].files[0].to;
            assert_eq!(to, "roms/snes/What_ A_ _Test_ _1__2_.sfc");
        }
        let wanted = card.wanted();
        let report = card.c.copy();
        assert_eq!((report.done.len(), report.paused), (1, None), "{kind}");
        in_and_out(&card);
        card.has(&wanted);
        assert!(card.undo().changed.is_empty(), "{kind}");
        assert_eq!(card.tree(), before, "{kind}");

        // The ones that the user put there with another system.
        let odd = [
            "roms/gba/Who? 1:2.gba",
            "roms/gba/\"A\" <B>|C*.gba",
            "roms/gba/Ends. /In it.gba",
        ];
        let mut got = Vec::new();
        for (i, rel) in odd.into_iter().enumerate() {
            let path = card.at().join(rel);
            let made = fs::create_dir_all(path.parent().unwrap())
                .and_then(|()| fs::write(&path, noise(6000 + i)));
            // Windows drops the end of that folder without a word.
            if made.is_ok() && card.tree().contains_key(rel) {
                got.push(rel);
            }
        }
        if has_owners(kind) {
            assert_eq!(got, odd, "{kind}");
        }
        eprintln!("{kind} has {} names that Windows refuses", got.len());
        in_and_out(&card);
        for rel in got {
            off_and_back(&mut card, rel, &format!("{kind} {rel:?}"));
        }
    }
}

fn dated(path: &Path, at: SystemTime) {
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(at).unwrap();
}

/// FAT keeps one date for each two seconds, and no format all the
/// nanoseconds: a game is not another one for that, nor is it read again.
#[test]
#[ignore = "needs disk images"]
fn dates_that_the_format_rounds() {
    let odd = SystemTime::UNIX_EPOCH + Duration::new(devices_fx::T + 7, 987_654_321);
    for kind in kinds() {
        let mine = "roms/gba/Mine.gba";
        let mut card = Card::with("dates", kind, &each_kind(), &[(mine, noise(8000))]);
        dated(&card.at().join(mine), odd);
        for rel in ["snes/A.sfc", "psx/Disc.cue", "psx/Disc (Track 1).bin"] {
            dated(&card.c.p.root().join(rel), odd);
        }
        library_fx::rescan(&mut card.c.p.f, 2);
        in_and_out(&card);
        let (before, wanted) = (card.tree(), card.wanted());
        assert_eq!(card.c.copy().done.len(), 3, "{kind}");
        in_and_out(&card);
        card.has(&wanted);
        look(&mut card.c);
        let plan = card.c.plan();
        assert!(plan.games.is_empty(), "{kind} {plan:#?}");
        for (from, to) in &wanted {
            let date = |p: &Path| p.metadata().unwrap().modified().unwrap();
            let (from, to) = (date(from), date(to));
            let apart = from
                .duration_since(to)
                .or_else(|_| to.duration_since(from))
                .unwrap();
            assert!(apart <= Duration::from_secs(2), "{kind} {apart:?}");
        }
        let undone = card.undo();
        assert!(undone.changed.is_empty(), "{kind} {undone:#?}");
        assert_eq!(undone.undone.len(), 3, "{kind} {undone:#?}");
        assert_eq!(card.tree(), before, "{kind}");

        // One of the user comes back with the date it had there.
        let date = || card_date(&card.at().join(mine));
        let had = date();
        off_and_back(&mut card, mine, kind);
        in_and_out(&card);
        assert_eq!(card_date(&card.at().join(mine)), had, "{kind}");
    }
}

fn card_date(path: &Path) -> SystemTime {
    path.metadata().unwrap().modified().unwrap()
}

/// The room that is told is the one of the card, and falls with what is
/// written.
#[test]
#[ignore = "needs disk images"]
fn the_room_that_is_left() {
    const MORE: u64 = 8 << 20;
    for kind in kinds() {
        let card = Card::new("room", kind, &each_kind());
        let at = card.at();
        let least = FORMATS.iter().find(|(k, _)| *k == kind).unwrap().1;
        let size = u64::from(least) << 20;
        let space = || OsVolumeResolver.space(&at).unwrap();
        let before = space();
        assert!(before.total <= size, "{kind} {before:?}");
        assert!(before.total > size / 2, "{kind} {before:?}");
        assert!(before.free <= before.total, "{kind} {before:?}");
        let photo = at.join("photo.bin");
        let mut file = fs::File::create(&photo).unwrap();
        file.write_all(&noise(usize::try_from(MORE).unwrap()))
            .unwrap();
        file.sync_all().unwrap();
        drop(file);
        in_and_out(&card);
        let after = space();
        assert!(
            before.free - after.free >= MORE * 9 / 10,
            "{kind} {before:?} {after:?}"
        );
        assert_eq!(OsVolumeResolver.read_only(&at), Some(false), "{kind}");
    }
}

/// Does `f` as a user who may read the card and not write on it. `data`: what
/// is not the card, and is that user's.
#[cfg(unix)]
fn as_another_user<R>(card: &Path, data: &Path, f: impl FnOnce() -> R) -> R {
    use std::os::unix::fs::PermissionsExt;

    fn each(dir: &Path, skip: &Path, f: &dyn Fn(&Path)) {
        if dir == skip {
            return;
        }
        if dir.is_dir() {
            for e in fs::read_dir(dir).unwrap() {
                each(&e.unwrap().path(), skip, f);
            }
        }
        f(dir);
    }
    // SAFETY: it reads a number of this process.
    let is_root = unsafe { libc::geteuid() } == 0;
    #[cfg(target_os = "linux")]
    if is_root {
        // Only this thread, and only what it does with files.
        struct Back;
        impl Drop for Back {
            fn drop(&mut self) {
                // SAFETY: they take a number, and change only this thread.
                unsafe {
                    libc::setfsgid(0);
                    libc::setfsuid(0);
                }
            }
        }
        let user: u32 = (std::env::var("SUDO_UID").ok())
            .and_then(|u| u.parse().ok())
            .unwrap_or(65_534);
        let own = |p: &Path| std::os::unix::fs::lchown(p, Some(user), Some(user)).unwrap();
        each(data, card, &own);
        let _back = Back;
        // SAFETY: as above.
        unsafe {
            libc::setfsgid(user);
            libc::setfsuid(user);
        }
        assert!(fs::write(card.join("roms/no.txt"), b"no").is_err());
        return f();
    }
    assert!(!is_root, "not as root");
    let _ = data;
    let mode = |file: u32, dir: u32| {
        move |p: &Path| {
            let mode = if p.is_dir() { dir } else { file };
            fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    let roms = card.join("roms");
    each(&roms, Path::new(""), &mode(0o444, 0o555));
    fs::set_permissions(card, fs::Permissions::from_mode(0o555)).unwrap();
    assert!(fs::write(roms.join("no.txt"), b"no").is_err());
    let done = f();
    fs::set_permissions(card, fs::Permissions::from_mode(0o755)).unwrap();
    each(&roms, Path::new(""), &mode(0o644, 0o755));
    done
}

/// A card whose files are of another user: nothing of it changes, nothing is
/// lost, and it is said that it cannot be written. With leave, it goes on.
#[cfg(unix)]
#[test]
#[ignore = "needs disk images"]
fn files_of_another_user() {
    for kind in kinds().into_iter().filter(|k| has_owners(k)) {
        let mine = "roms/gba/Mine.gba";
        let mut card = Card::with("owner", kind, &each_kind(), &[(mine, noise(8000))]);
        let (at, base) = (card.at(), card.c.p.f.base.clone());
        let (before, had) = (card.tree(), contents(&at));
        let plan = card.c.plan();
        match as_another_user(&at, &base, || card.c.try_copy_of(&plan)) {
            Ok(report) => assert_eq!(report.paused, Some(Paused::ReadOnly), "{kind}"),
            Err(e) => assert!(matches!(e, DeviceError::ReadOnly), "{kind} {e:?}"),
        }
        assert_eq!(card.tree(), before, "{kind}");
        // It can be finished with: nothing was written.
        if card.c.data().join("jobs").is_dir() {
            card.undo();
        }

        look(&mut card.c);
        let plan = plan_as(&card.c, &[id_of(&card, mine)], false).unwrap();
        let out = as_another_user(&at, &base, || try_remove(&mut card.c, &plan));
        assert_eq!(card.tree(), before, "{kind}");
        nothing_is_lost(&card.c, &had, kind);
        match out {
            Err(e) => assert!(matches!(e, DeviceError::ReadOnly), "{kind} {e:?}"),
            Ok(report) => {
                assert_eq!(report.paused, Some(Paused::ReadOnly), "{kind} {report:#?}");
                let end = go_on_removing(&mut card);
                assert!(
                    end.paused.is_none() && end.failed.is_empty(),
                    "{kind} {end:#?}"
                );
                nothing_is_lost(&card.c, &had, kind);
                assert!(!card.tree().contains_key(mine), "{kind}");
                changing::undo(&mut card.c);
                assert_eq!(card.tree(), before, "{kind}");
            }
        }
    }
}

#[cfg(unix)]
fn go_on_removing(card: &mut Card) -> coverly_core::devices::remove::RemovalReport {
    let (job, leave) = (card.c.job_id(), card.c.leave());
    (card.c)
        .with(|db, env| resume_removal(db, leave, &job, env))
        .unwrap()
}
