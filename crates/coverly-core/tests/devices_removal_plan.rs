//! What removing games from a card would do (devices spec V33): what goes,
//! what stays, and of what a copy is kept. It writes nothing.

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

use copying::{each_kind, folder_game, Copying, File, CUE};
use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::removal::{
    games_there, KeepWhy, NotOut, PlannedOut, RemovalPlan, StaysWhy, Sure,
};
use coverly_core::devices::DeviceError;
use devices_fx::{noise, put, set_date, T};
use removing::{ids, look, plan, plan_as, with};

fn the_one(plan: &RemovalPlan) -> &PlannedOut {
    assert_eq!((plan.games.len(), plan.left.len()), (1, 0), "{plan:#?}");
    &plan.games[0]
}

fn rels(g: &PlannedOut) -> Vec<&str> {
    g.files.iter().map(|f| &*f.rel).collect()
}

/// Why the file `rel` stays.
fn stays<'a>(g: &'a PlannedOut, rel: &str) -> Option<&'a StaysWhy> {
    g.stays.iter().find(|s| s.rel == rel).map(|s| &s.why)
}

#[test]
fn what_coverly_copied_goes_and_the_library_is_known_to_have_it() {
    let mut c = Copying::new(&each_kind(), &[]);
    c.copy();
    look(&mut c);
    let plan = plan(&c);
    assert_eq!((plan.games.len(), plan.left.len()), (3, 0), "{plan:#?}");
    assert_eq!(plan.keeps, 0, "{plan:#?}");
    assert_eq!(plan.counts.keep, 0);
    // The sheet is the last one of its game.
    let disc = plan.games.iter().find(|g| g.system == "psx").unwrap();
    assert_eq!(rels(disc).last(), Some(&"roms/psx/Disc.cue"));
    assert_eq!(disc.files.len(), 3);
    let folder = plan.games.iter().find(|g| g.is_folder).unwrap();
    assert_eq!(folder.files.len(), 3);
    assert_eq!(folder.dirs[0], folder.rel);
}

#[test]
fn a_game_that_only_the_card_has_is_kept() {
    let c = with(&[], &[("roms/snes/Only.sfc", noise(900))]);
    let plan = plan(&c);
    let why = KeepWhy::NotInLibrary;
    assert_eq!(the_one(&plan).sure, Sure::Keep { why });
    assert_eq!((plan.keeps, plan.frees), (900, 900));
    assert_eq!((plan.counts.keep, plan.counts.only), (1, 1));
}

/// Same name and size, and nobody has read them whole.
#[test]
fn one_that_may_be_the_same_is_compared() {
    let c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(900))],
    );
    let plan = plan(&c);
    let sure = the_one(&plan).sure;
    assert!(!matches!(sure, Sure::Keep { .. }), "{sure:?}");
    // It is said to be the same only if both were read whole.
    let whole = c.count("SELECT count(*) FROM device_games WHERE proof = 'full'") == 1;
    assert_eq!(sure == Sure::Same, whole);
    assert_eq!(plan.may_keep, if whole { 0 } else { 900 });
}

/// Neither is proof that two files are two.
#[test]
fn a_library_that_may_be_the_card_itself_is_no_copy() {
    for how in ["network", "weak", "same"] {
        let mut c = with(
            &[("snes/A.sfc", noise(900))],
            &[("roms/snes/A.sfc", noise(900))],
        );
        let at = match how {
            // The disk of the library, and then the same volume of the card.
            "network" => {
                c.p.f.fake.remote.lock().unwrap().insert("uuid:CARD".into());
                None
            }
            "weak" => Some("path:R"),
            _ => Some("uuid:console"),
        };
        if let Some(id) = at {
            let root = c.p.root();
            c.p.f.fake.mount(&root, id);
        }
        let plan = plan(&c);
        let why = KeepWhy::NotApart;
        assert_eq!(the_one(&plan).sure, Sure::Keep { why }, "{how}");
        assert_eq!(plan.counts.only, 0, "{how}");
        c.p.cancel = Default::default();
    }
}

#[test]
fn a_library_that_is_away_or_lost_its_file_has_no_copy() {
    let c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(900))],
    );
    let file = c.p.root().join("snes/A.sfc");
    // Another size: it is not that file any more.
    std::fs::write(&file, noise(901)).unwrap();
    let kept = |c: &Copying| the_one(&plan(c)).sure;
    assert!(matches!(kept(&c), Sure::Keep { .. }));
    std::fs::rename(c.p.root(), c.p.path("away")).unwrap();
    let why = KeepWhy::Offline;
    assert_eq!(kept(&c), Sure::Keep { why });
}

#[test]
fn saves_licences_and_bios_stay() {
    let beside = [
        "roms/snes/Only.srm",
        "roms/snes/Only.state1",
        "roms/snes/Only.txt",
    ];
    let mut there: Vec<File> = vec![("roms/snes/Only.sfc", noise(900))];
    there.extend(beside.iter().map(|rel| (*rel, noise(20))));
    there.push(("roms/snes/prod.keys", noise(30)));
    let c = with(&[], &there);
    let plan = plan(&c);
    let g = the_one(&plan);
    assert_eq!(rels(g), ["roms/snes/Only.sfc"]);
    assert_eq!(stays(g, beside[0]), Some(&StaysWhy::Save));
    assert_eq!(stays(g, beside[1]), Some(&StaysWhy::Save));
    assert_eq!(stays(g, beside[2]), Some(&StaysWhy::Unknown));
    assert!(!rels(g).iter().any(|r| r.ends_with(".keys")));
}

/// Two lists of discs that name the same one.
#[test]
fn a_file_that_another_game_uses_stays() {
    let c = with(
        &[],
        &[
            ("roms/psx/Disc.cue", CUE.into()),
            ("roms/psx/Disc (Track 1).bin", noise(4704)),
            ("roms/psx/Disc (Track 2).bin", noise(2352)),
            ("roms/psx/Other.cue", CUE.into()),
        ],
    );
    let users =
        c.count("SELECT count(*) FROM device_files WHERE rel_path = 'roms/psx/Disc (Track 1).bin'");
    for g in &plan(&c).games {
        let has = rels(g).contains(&"roms/psx/Disc (Track 1).bin");
        assert!(!(has && users > 1), "{g:#?}");
    }
}

#[test]
fn a_folder_with_files_that_nobody_knows_is_not_removed() {
    let mut c = Copying::new(&folder_game(), &[]);
    c.copy();
    let game = c.card().join("roms/ps3/Game.ps3");
    put(&game, "PS3_GAME/USRDIR/progress.dat", &noise(40), T);
    look(&mut c);
    let whole = plan(&c);
    assert!(whole.games.is_empty(), "{whole:#?}");
    let NotOut::UnknownFiles { count, names } = &whole.left[0].why else {
        panic!("{whole:#?}")
    };
    assert_eq!((*count, names.len()), (1, 1));
    assert!(names[0].ends_with("progress.dat"));

    // What is known goes if it is asked for, and the other one stays.
    let known = plan_as(&c, &ids(&c), true).unwrap();
    let g = the_one(&known);
    assert_eq!(g.files.len(), 3);
    assert!(!rels(g).iter().any(|r| r.ends_with("progress.dat")));
    let of = |s: &&coverly_core::devices::removal::Stays| s.why == StaysWhy::Unknown;
    assert_eq!(g.stays.iter().filter(of).count(), 1);
}

/// A console saves in the folder of the game, and many saves never change
/// their size.
#[test]
fn a_file_that_changed_with_the_same_size_is_unknown() {
    let file = "roms/ps3/Game.ps3/PS3_GAME/USRDIR/EBOOT.BIN";
    let saved: Vec<u8> = noise(900).iter().map(|b| b ^ 0x5a).collect();
    // Coverly copied it, or the user did.
    for by_coverly in [true, false] {
        let mut c = copied_by(by_coverly, if by_coverly { &[] } else { &saved });
        if by_coverly {
            put(&c.card(), file, &saved, T + 60);
        }
        look(&mut c);
        pair(&c);
        let whole = plan(&c);
        assert!(
            whole.games.is_empty(),
            "by Coverly {by_coverly}: {whole:#?}"
        );
        let of = |why: &NotOut| matches!(why, NotOut::UnknownFiles { count: 1, .. });
        assert!(of(&whole.left[0].why), "{whole:#?}");
        let known = plan_as(&c, &ids(&c), true).unwrap();
        assert_eq!(stays(the_one(&known), file), Some(&StaysWhy::Unknown));
        assert_eq!(the_one(&known).files.len(), 2);
    }
}

/// Another date alone says nothing: the bytes are read.
#[test]
fn a_file_with_another_date_and_the_same_bytes_goes() {
    for by_coverly in [true, false] {
        let mut c = copied_by(by_coverly, &[]);
        for (rel, bytes) in folder_game() {
            put(&c.card(), &format!("roms/{rel}"), &bytes, T + 3600);
        }
        look(&mut c);
        pair(&c);
        assert_eq!(the_one(&plan(&c)).files.len(), 3, "{by_coverly}");
    }
}

/// A folder game that is on the card too, with another `eboot` if it is not
/// empty.
fn copied_by(coverly: bool, eboot: &[u8]) -> Copying {
    if coverly {
        let mut c = Copying::new(&folder_game(), &[]);
        c.copy();
        return c;
    }
    let there: Vec<(String, Vec<u8>)> = (folder_game().into_iter())
        .map(|(rel, bytes)| {
            let other = rel.ends_with("EBOOT.BIN") && !eboot.is_empty();
            (
                format!("roms/{rel}"),
                if other { eboot.to_vec() } else { bytes },
            )
        })
        .collect();
    Copying::new(&folder_game(), &copying::borrowed(&there))
}

/// The library's game of that name is the one of the card, and nobody has
/// read both whole.
fn pair(c: &Copying) {
    let sql = "UPDATE device_games SET game_id = (SELECT id FROM games LIMIT 1),
                 relation = 'same', proof = 'title'";
    assert_eq!(c.p.f.db.conn().execute(sql, []).unwrap(), 1);
}

/// The console wrote in a file that Coverly left, and its size is another.
#[test]
fn a_file_of_the_game_that_the_console_changed_is_unknown() {
    let mut c = Copying::new(&folder_game(), &[]);
    c.copy();
    let file = "roms/ps3/Game.ps3/PS3_GAME/USRDIR/EBOOT.BIN";
    put(&c.card(), file, &noise(901), T);
    look(&mut c);
    let plan = plan(&c);
    assert!(matches!(
        plan.left[0].why,
        NotOut::UnknownFiles { count: 1, .. }
    ));
}

#[test]
fn the_computer_needs_room_for_what_is_kept() {
    let c = with(
        &[("nes/B.nes", noise(500))],
        &[
            ("roms/snes/Only.sfc", noise(900)),
            ("roms/nes/B.nes", noise(500)),
        ],
    );
    c.p.f.fake.set_space("uuid:DISK", 1 << 40, 64 << 20);
    let plan = plan(&c);
    let [left] = &plan.left[..] else {
        panic!("{plan:#?}")
    };
    assert_eq!(left.why, NotOut::NoRoomToKeep { bytes: 900 });
    // The one that the library may have is still tried.
    assert_eq!(plan.games.len(), 1);
}

#[test]
fn one_that_left_or_that_nobody_knows_is_said() {
    let c = with(&[], &[("roms/snes/Only.sfc", noise(900))]);
    let refused = plan_as(&c, &["other".into()], false);
    assert!(matches!(refused, Err(DeviceError::ChoiceChanged)));
    let before = plan(&c).stamp;
    std::fs::remove_file(c.card().join("roms/snes/Only.sfc")).unwrap();
    let after = plan(&c);
    assert_eq!(after.left[0].why, NotOut::NotThere);
    assert_ne!(after.stamp, before);
}

#[test]
fn a_game_is_named_by_either_side() {
    let mut c = Copying::new(&[("snes/A.sfc", noise(900))], &[]);
    c.copy();
    look(&mut c);
    let there = ids(&c);
    let game: String = (c.p.f.db.conn())
        .query_row("SELECT id FROM games", [], |r| r.get(0))
        .unwrap();
    let storage = c.storage();
    for id in [&there[0], &game] {
        assert_eq!(games_there(&c.p.f.db, &storage, id).unwrap(), there);
    }
    assert!(games_there(&c.p.f.db, &storage, "no").unwrap().is_empty());
}

/// Both were read whole. A new date on either side, and they are read again.
#[test]
fn what_changed_since_it_was_read_is_compared_again() {
    for side in ["none", "card", "library"] {
        let mut c = Copying::new(&[("snes/A.sfc", noise(900))], &[]);
        c.copy();
        look(&mut c);
        // A copy alone is known by its first bytes until it is checked.
        assert_eq!(the_one(&plan(&c)).sure, Sure::Compare);
        let d = c.d.clone();
        c.p.check(&d, &NoDats);
        match side {
            "card" => set_date(&c.card().join("roms/snes/A.sfc"), T + 60),
            "library" => set_date(&c.p.root().join("snes/A.sfc"), T + 60),
            _ => {}
        }
        let expected = match side {
            "none" => Sure::Same,
            _ => Sure::Compare,
        };
        assert_eq!(the_one(&plan(&c)).sure, expected, "{side}");
    }
}

/// They stay in the folder of a game too, and are no reason to keep it all.
#[test]
fn a_licence_or_a_bios_in_a_folder_stays_there() {
    let mut c = Copying::new(&folder_game(), &[]);
    c.copy();
    let of = "roms/ps3/Game.ps3/PS3_GAME/USRDIR";
    let (licence, bios) = (format!("{of}/game.rap"), format!("{of}/scph1001.bin"));
    put(&c.card(), &licence, &noise(16), T);
    put(&c.card(), &bios, &noise(17), T);
    look(&mut c);
    let plan = plan(&c);
    let g = the_one(&plan);
    assert_eq!(g.files.len(), 3);
    assert_eq!(stays(g, &licence), Some(&StaysWhy::Licence));
    assert_eq!(stays(g, &bios), Some(&StaysWhy::Bios));
}

/// The one of the library has the same bytes, and is not whole.
#[test]
fn a_library_game_that_is_cut_is_no_copy() {
    let mut c = Copying::new(&[("snes/A.sfc", noise(900))], &[]);
    c.copy();
    look(&mut c);
    for whole in ["no-library", "no-both"] {
        let sql = "UPDATE device_games SET whole = ?1";
        c.p.f.db.conn().execute(sql, [whole]).unwrap();
        let plan = plan(&c);
        let why = KeepWhy::Incomplete;
        assert_eq!(the_one(&plan).sure, Sure::Keep { why });
        assert!(the_one(&plan).library_cut);
    }
}

/// It has another name somewhere: that may be the library's.
#[cfg(unix)]
#[test]
fn a_file_with_another_name_is_not_removed() {
    let c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(900))],
    );
    let other = c.p.path("another name");
    std::fs::hard_link(c.card().join("roms/snes/A.sfc"), other).unwrap();
    let plan = plan(&c);
    assert!(plan.games.is_empty());
    assert_eq!(plan.left[0].why, NotOut::MayBeLibrary);
}
