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

use copying::{each_kind, folder_game, Copying, File, CUE};
use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::gather::Again;
use coverly_core::devices::removal::{
    games_there, plan_removal, KeepWhy, NotOut, PlannedOut, RemovalPlan, RemovalQuery, StaysWhy,
    Sure,
};
use coverly_core::devices::DeviceError;
use devices_fx::{noise, put, set_date, tree, T};

/// Reads the card again, as when it is connected.
fn look(c: &mut Copying) {
    c.d = c.p.f.db.device(&c.d.id).unwrap();
    let d = c.d.clone();
    c.p.read(&d);
    c.p.gather(&d, Again::Changed);
}

fn ids(c: &Copying) -> Vec<String> {
    let mut query = (c.p.f.db.conn())
        .prepare("SELECT id FROM device_games WHERE missing_since IS NULL ORDER BY rel_path")
        .unwrap();
    let ids = query.query_map([], |r| r.get(0)).unwrap();
    ids.map(Result::unwrap).collect()
}

fn plan_as(c: &Copying, ids: &[String], only_known: bool) -> Result<RemovalPlan, DeviceError> {
    let q = RemovalQuery {
        systems: &c.p.systems,
        resolver: &c.p.f.fake,
        roots: &c.roots(),
        data_dir: &c.data(),
        only_known,
        cancel: &c.p.cancel,
    };
    let device = c.p.f.db.device(&c.d.id).unwrap();
    plan_removal(&c.p.f.db, &device, &c.card(), ids, &q)
}

/// The plan of all that is there. It writes nothing anywhere.
fn plan(c: &Copying) -> RemovalPlan {
    let before = (tree(&c.card()), tree(&c.data()));
    let plan = plan_as(c, &ids(c), false).unwrap();
    assert_eq!((tree(&c.card()), tree(&c.data())), before);
    plan
}

fn the_one(plan: &RemovalPlan) -> &PlannedOut {
    assert_eq!((plan.games.len(), plan.left.len()), (1, 0), "{plan:#?}");
    &plan.games[0]
}

fn rels(g: &PlannedOut) -> Vec<&str> {
    g.files.iter().map(|f| &*f.rel).collect()
}

/// A card with `there`, beside a library with `own`.
fn with(own: &[File], there: &[File]) -> Copying {
    let mut c = Copying::new(own, there);
    look(&mut c);
    c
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
