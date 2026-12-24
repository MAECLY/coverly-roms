//! A device against the library, as its table shows it (devices spec V12
//! to V14, V51).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use coverly_core::consoles::testing::nsp;
use coverly_core::dedupe::source::{DatLookup, NoDats};
use coverly_core::dedupe::testing::FakeDats;
use coverly_core::devices::compare::Proof;
use coverly_core::devices::gather::{gather_evidence, Again, Passed};
use coverly_core::devices::identity::Answers;
use coverly_core::devices::kept::store_read;
use coverly_core::devices::pairs::{check_game, pair_by_hand, pair_games};
use coverly_core::devices::places::check_place;
use coverly_core::devices::read::{read_storage, ReadEnv};
use coverly_core::devices::store::{DevicePatch, NewDevice, SystemPatch};
use coverly_core::devices::twins::read_twins;
use coverly_core::devices::view::{device_rows, DeviceRow, DeviceRows, RowsQuery, Status};
use coverly_core::devices::{Device, Place, PlaceRole};
use coverly_core::library::ForbiddenDirs;
use coverly_core::systems::SystemDb;
use devices_fx::{chd, copy_tree, noise, put, tree, zip_of, T};
use library_fx::{fx, Fx};

struct Pair {
    f: Fx,
    answers: Answers,
    systems: SystemDb,
    cancel: AtomicBool,
    offline: HashSet<String>,
}

impl Pair {
    /// A library with `files` (from its folder).
    fn new(files: &[(&str, &[u8])]) -> Pair {
        let mut f = fx();
        for (rel, body) in files {
            put(&f.card.join("R"), rel, body, T);
        }
        library_fx::rescan(&mut f, 1);
        Pair {
            f,
            answers: Answers::default(),
            systems: SystemDb::builtin(),
            cancel: AtomicBool::new(false),
            offline: HashSet::new(),
        }
    }

    fn root(&self) -> PathBuf {
        self.f.card.join("R")
    }

    fn path(&self, name: &str) -> PathBuf {
        self.f.base.join(name)
    }

    /// The card `name`, with what its folder has, as a device.
    fn add(&mut self, name: &str) -> Device {
        let path = self.path(name);
        std::fs::create_dir_all(path.join("roms")).unwrap();
        self.f.fake.mount(&path, &format!("uuid:{name}"));
        let new = NewDevice {
            place: check_place(&self.f.db, &self.f.fake, &ForbiddenDirs::default(), &path).unwrap(),
            nickname: name.into(),
            icon: String::new(),
            profile_id: "batocera".into(),
            places: vec![Place {
                role: PlaceRole::Roms,
                emulator: String::new(),
                rel_path: "roms".into(),
                by_user: false,
            }],
            systems: Vec::new(),
            apart_ok: false,
            is_copy: false,
            card_want: coverly_core::devices::CardWant::Ask,
        };
        let device = self.f.db.add_device(&new, 1).unwrap();
        (self.answers).say(&self.f.fake, &path, &device.storages[0]);
        device
    }

    fn env(&self) -> ReadEnv<'_> {
        ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        }
    }

    fn read(&mut self, d: &Device) {
        let id = &d.storages[0].id;
        let read = read_storage(&self.f.db, id, &self.env(), &mut |_| {}).unwrap();
        store_read(&mut self.f.db, &read, true, 2).unwrap();
    }

    fn gather(&mut self, d: &Device, again: Again) {
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        };
        let id = &d.storages[0].id;
        gather_evidence(
            &mut self.f.db,
            id,
            again,
            1,
            &env,
            &mut Passed::default(),
            &mut |_, _| {},
        )
        .unwrap();
        pair_games(&mut self.f.db, &d.id, &NoDats).unwrap();
    }

    /// Reads the loose files that an archive of the other side may hold.
    fn twins(&mut self, d: &Device) -> usize {
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        };
        let id = &d.storages[0].id;
        let mut passed = Passed::default();
        let read = read_twins(&mut self.f.db, id, &env, &mut passed, &mut |_, _| {}).unwrap();
        assert!(passed.unread.is_empty() && passed.unread_library.is_empty());
        pair_games(&mut self.f.db, &d.id, &NoDats).unwrap();
        read
    }

    /// The card `name` read, learned and compared.
    fn compared(&mut self, name: &str) -> Device {
        let d = self.add(name);
        self.read(&d);
        self.gather(&d, Again::Changed);
        d
    }

    fn check(&mut self, d: &Device, dats: &dyn DatLookup) {
        let id = self.rows(d).rows[0].device.clone().unwrap().id;
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &self.systems,
            answers: &self.answers,
            cancel: &self.cancel,
        };
        let mut last = (0, 0);
        check_game(&mut self.f.db, &id, &env, dats, &mut |n, of| last = (n, of)).unwrap();
        assert!(last.0 > 0 && last.0 == last.1, "{last:?}");
    }

    fn page(&self, d: &Device, q: &RowsQuery) -> DeviceRows {
        device_rows(&self.f.db, &d.id, &self.offline, q).unwrap()
    }

    fn rows(&self, d: &Device) -> DeviceRows {
        self.page(d, &all())
    }

    fn only(&self, d: &Device) -> DeviceRow {
        let mut rows = self.rows(d).rows;
        assert_eq!(rows.len(), 1, "{rows:#?}");
        rows.remove(0)
    }
}

fn all() -> RowsQuery {
    RowsQuery {
        limit: 100,
        ..RowsQuery::default()
    }
}

fn statuses(rows: &DeviceRows) -> Vec<(&str, Status)> {
    (rows.rows.iter())
        .map(|r| {
            let side = r.device.as_ref().or(r.library.as_ref()).unwrap();
            (side.title.as_str(), r.status)
        })
        .collect()
}

#[test]
fn a_card_filled_from_the_library_is_up_to_date() {
    let mut p = Pair::new(&[
        ("gba/A.gba", &noise(500)),
        ("gba/B.gba", &noise(600)),
        ("gba/C.zip", &zip_of("C.gba", &noise(700))),
        ("nes/D.nes", &noise(800)),
        ("nes/E.nes", &noise(900)),
        ("snes/F.sfc", &noise(1000)),
    ]);
    copy_tree(&p.root(), &p.path("console/roms"));
    let before = (tree(&p.root()), tree(&p.path("console")));
    let d = p.compared("console");
    let rows = p.rows(&d);
    assert_eq!(rows.total, 6);
    assert_eq!(rows.counts, [(Status::Same, 6)].into());
    for r in &rows.rows {
        let zip = r.library.as_ref().unwrap().format == "zip";
        let want = if zip { Proof::Declared } else { Proof::Prefix };
        assert_eq!(r.proof, Some(want));
        assert!(r.read_at.unwrap() > T as i64);
    }
    assert_eq!((tree(&p.root()), tree(&p.path("console"))), before);
}

#[test]
fn a_cut_copy_is_not_up_to_date() {
    let title = "Game [0100000000010000][v0]";
    let good = nsp(&[("a.tik", &[1; 704]), ("b.nca", &noise(50_000))]).bytes();
    let cut = &good[..good.len() / 3];
    let rel = format!("switch/{title}.nsp");
    let mut p = Pair::new(&[(&rel, &good)]);
    put(&p.path("console"), &format!("roms/{rel}"), cut, T);
    let d = p.compared("console");
    let row = p.only(&d);
    assert_eq!(row.status, Status::Incomplete);
    assert!(row.device.unwrap().incomplete && !row.library.unwrap().incomplete);
    assert_eq!(p.rows(&d).counts, [(Status::Incomplete, 1)].into());

    let mut p = Pair::new(&[(&rel, cut)]);
    put(&p.path("console"), &format!("roms/{rel}"), cut, T);
    let d = p.compared("console");
    p.check(&d, &NoDats);
    let row = p.only(&d);
    assert_eq!(
        (row.status, row.proof),
        (Status::Incomplete, Some(Proof::Full))
    );
    assert!(row.device.unwrap().incomplete && row.library.unwrap().incomplete);
}

#[test]
fn a_missing_track_is_incomplete() {
    let cue = b"FILE \"G (Track 1).bin\" BINARY\nFILE \"G (Track 2).bin\" BINARY\n";
    let (one, two) = (noise(5000), noise(6000));
    let mut p = Pair::new(&[
        ("psx/G.cue", cue),
        ("psx/G (Track 1).bin", &one),
        ("psx/G (Track 2).bin", &two),
    ]);
    put(&p.path("console"), "roms/psx/G.cue", cue, T);
    put(&p.path("console"), "roms/psx/G (Track 1).bin", &one, T);
    let d = p.compared("console");
    let row = p.only(&d);
    assert_eq!(row.status, Status::Incomplete);
    assert!(row.odd_sheet && row.device.unwrap().incomplete);
}

#[test]
fn a_replaced_twin_is_found_when_all_is_read() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500))]);
    put(&p.path("console"), "roms/gba/A.gba", &noise(500), T);
    let d = p.compared("console");
    assert_eq!(p.only(&d).status, Status::Same);
    put(&p.path("console"), "roms/gba/A.gba", &[7; 500], T);
    p.read(&d);
    p.gather(&d, Again::All);
    assert_eq!(p.only(&d).status, Status::Unsure);
}

#[test]
fn a_library_crc_counts() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500))]);
    put(&p.path("console"), "roms/gba/A.gba", &noise(500), T);
    let d = p.compared("console");
    let crc = format!("{:08X}", crc32fast::hash(&noise(500)));
    (p.f.db.conn())
        .execute("UPDATE files SET crc32 = ?1", [&crc])
        .unwrap();
    // Only the card is read.
    p.f.fake.unmount(&p.f.card);
    p.check(&d, &NoDats);
    let row = p.only(&d);
    assert_eq!((row.status, row.proof), (Status::Same, Some(Proof::Full)));
}

#[test]
fn catalogue_names_give_other_version() {
    let (usa, europe) = (noise(500), noise(600));
    let mut p = Pair::new(&[("gba/A (USA).gba", &usa)]);
    put(&p.path("console"), "roms/gba/A (Europe).gba", &europe, T);
    let d = p.compared("console");
    assert_eq!(p.only(&d).status, Status::Unsure);
    let dats = FakeDats::new()
        .with_crc("gba", crc32fast::hash(&usa), "A (USA)")
        .with_crc("gba", crc32fast::hash(&europe), "A (Europe)");
    p.check(&d, &dats);
    let row = p.only(&d);
    assert_eq!((row.status, row.whole), (Status::OtherVersion, true));
}

#[test]
fn checking_reads_both_whole() {
    let body = noise(200_000);
    let mut p = Pair::new(&[("gba/A.gba", &body)]);
    put(&p.path("console"), "roms/gba/A.gba", &body, T);
    let d = p.compared("console");
    p.check(&d, &NoDats);
    let row = p.only(&d);
    assert_eq!((row.proof, row.whole), (Some(Proof::Full), false));
    let dats = FakeDats::new().with_crc("gba", crc32fast::hash(&body), "A (USA)");
    p.check(&d, &dats);
    assert!(p.only(&d).whole);

    let mut other = body.clone();
    *other.last_mut().unwrap() ^= 1;
    let mut p = Pair::new(&[("gba/A.gba", &body)]);
    put(&p.path("console"), "roms/gba/A.gba", &other, T);
    let d = p.compared("console");
    assert_eq!(p.only(&d).status, Status::Same);
    p.check(&d, &NoDats);
    assert_eq!(p.only(&d).status, Status::Unsure);
}

#[test]
fn offline_library_uses_stored_facts() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500))]);
    put(&p.path("console"), "roms/gba/A.gba", &noise(500), T);
    let d = p.compared("console");
    p.f.fake.unmount(&p.f.card);
    p.offline.insert(p.f.root.clone());
    p.read(&d);
    p.gather(&d, Again::Changed);
    let row = p.only(&d);
    assert_eq!((row.status, row.library_offline), (Status::Same, true));

    let mut p = Pair::new(&[("gba/A.gba", &noise(500))]);
    put(&p.path("console"), "roms/gba/A.gba", &noise(500), T);
    p.f.fake.unmount(&p.f.card);
    let d = p.compared("console");
    assert_eq!(p.only(&d).status, Status::Unchecked);
}

/// Before the background read there is a table already.
#[test]
fn what_was_not_read_yet_says_so() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500)), ("nes/B.nes", &noise(500))]);
    put(&p.path("console"), "roms/gba/A.gba", &noise(500), T);
    put(&p.path("console"), "roms/snes/C.sfc", &noise(500), T);
    let d = p.add("console");
    p.read(&d);
    pair_games(&mut p.f.db, &d.id, &NoDats).unwrap();
    assert_eq!(
        statuses(&p.rows(&d)),
        [
            ("A", Status::Unchecked),
            ("B", Status::OnlyLibrary),
            ("C", Status::OnlyDevice)
        ]
    );
}

#[test]
fn a_game_on_the_other_card_says_so() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500)), ("gba/B.gba", &noise(600))]);
    put(&p.path("One"), "roms/gba/B.gba", &noise(600), T);
    put(&p.path("Two"), "roms/gba/A.gba", &noise(500), T);
    let one = p.compared("One");
    p.compared("Two");
    let rows = p.rows(&one).rows;
    assert_eq!(rows[0].status, Status::OnlyLibrary);
    assert_eq!(rows[0].also_on, ["Two"]);
    assert_eq!(rows[1].status, Status::Same);
    assert!(rows[1].also_on.is_empty());
}

#[test]
fn rows_by_page() {
    let mut p = Pair::new(&[
        ("gba/Ábaco.gba", &noise(900)),
        ("gba/Bola.gba", &noise(100)),
        ("gba/cero.gba", &noise(500)),
        ("nes/Dado.nes", &noise(700)),
        ("nes/Eco.nes", &noise(300)),
    ]);
    copy_tree(&p.root().join("gba"), &p.path("console/roms/gba"));
    let d = p.compared("console");
    let titles = |q: RowsQuery| -> Vec<String> {
        let rows = p.page(&d, &q);
        let of = |r: &DeviceRow| r.library.as_ref().unwrap().title.clone();
        rows.rows.iter().map(of).collect()
    };
    assert_eq!(titles(all()), ["Ábaco", "Bola", "cero", "Dado", "Eco"]);
    let by_size = RowsQuery {
        by_size: true,
        ..all()
    };
    assert_eq!(titles(by_size), ["Ábaco", "Dado", "cero", "Eco", "Bola"]);
    let text = RowsQuery {
        text: "ABA".into(),
        ..all()
    };
    assert_eq!(titles(text), ["Ábaco"]);
    let page = RowsQuery {
        limit: 2,
        offset: 2,
        ..all()
    };
    assert_eq!(titles(page.clone()), ["cero", "Dado"]);
    let page = p.page(&d, &page);
    assert_eq!(page.total, 5);
    let counts = [(Status::Same, 3), (Status::OnlyLibrary, 2)];
    assert_eq!(page.counts, counts.into());
    assert_eq!(page.systems, [("gba".into(), 3), ("nes".into(), 2)]);
    let one = RowsQuery {
        status: Some(Status::OnlyLibrary),
        system: Some("nes".into()),
        ..all()
    };
    let one = p.page(&d, &one);
    assert_eq!((one.rows.len(), one.total), (2, 2));
    assert_eq!(one.systems.len(), 2);
}

#[test]
fn a_system_that_is_off_is_not_compared() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500)), ("nes/B.nes", b"nes")]);
    copy_tree(&p.root().join("nes"), &p.path("console").join("roms/nes"));
    let d = p.compared("console");
    assert_eq!(p.rows(&d).total, 2);
    let mut turn = |accepted| {
        let patch = DevicePatch {
            systems: vec![SystemPatch {
                system_id: "gba".into(),
                accepted,
                emulator: None,
                folder: None,
            }],
            ..DevicePatch::default()
        };
        p.f.db.update_device(&d.id, &patch).unwrap();
        let rows = p.rows(&d);
        (rows.total, rows.counts.values().sum(), rows.systems.len())
    };
    assert_eq!(turn(Some(false)), (1, 1, 1));
    assert_eq!(turn(None), (2, 2, 2));
}

#[test]
fn a_pair_by_hand() {
    let mut p = Pair::new(&[("gba/One.gba", &noise(500))]);
    put(&p.path("console"), "roms/gba/Uno.gba", &noise(600), T);
    let d = p.compared("console");
    assert_eq!(p.rows(&d).total, 2);
    let library = library_fx::ids(&p.f, &["gba/One.gba"])[0].clone();
    let there = |p: &Pair| {
        (p.rows(&d).rows.into_iter())
            .find_map(|r| r.device)
            .unwrap()
    };
    let id = there(&p).id;
    pair_by_hand(&mut p.f.db, &id, Some(&library)).unwrap();
    p.gather(&d, Again::Changed);
    let row = p.only(&d);
    assert_eq!((row.status, row.by_user), (Status::Unsure, true));
    pair_by_hand(&mut p.f.db, &id, None).unwrap();
    p.read(&d);
    p.gather(&d, Again::Changed);
    assert_eq!(
        statuses(&p.rows(&d)),
        [("One", Status::OnlyLibrary), ("Uno", Status::OnlyDevice)]
    );
    assert!(pair_by_hand(&mut p.f.db, &id, Some("nothing")).is_err());
}

#[test]
fn duplicated_library_games_are_only_library() {
    let mut p = Pair::new(&[
        ("gba/A.gba", &noise(500)),
        ("gba/Copies/A.gba", &noise(500)),
    ]);
    put(&p.path("console"), "roms/gba/A.gba", &noise(500), T);
    let d = p.compared("console");
    let counts = [(Status::Same, 1), (Status::OnlyLibrary, 1)];
    assert_eq!(p.rows(&d).counts, counts.into());
}

#[test]
fn an_archive_that_was_read_is_not_unchecked() {
    let mut p = Pair::new(&[
        ("gba/Both.zip", &zip_of("Both.gba", &noise(700))),
        ("gba/Library.zip", &zip_of("Library.gba", &noise(710))),
        ("psx/Library.chd", &chd(1, 900)),
    ]);
    let card = p.path("console");
    let zip = zip_of("Both.gba", &noise(701));
    put(&card, "roms/gba/Both.zip", &zip, T);
    let zip = zip_of("Device.gba", &noise(720));
    put(&card, "roms/gba/Device.zip", &zip, T);
    put(&card, "roms/psx/Device.chd", &chd(2, 950), T);
    let d = p.compared("console");
    let rows = p.rows(&d);
    let mut seen = statuses(&rows);
    seen.sort_unstable();
    let want = [
        ("Both", Status::Unsure),
        ("Device", Status::OnlyDevice),
        ("Device", Status::OnlyDevice),
        ("Library", Status::OnlyLibrary),
        ("Library", Status::OnlyLibrary),
    ];
    assert_eq!(seen, want);
}

#[test]
fn what_a_system_leaves_in_a_folder_is_not_of_the_game() {
    let sfo = coverly_core::consoles::testing::ps3_sfo("BLES00001", "DG");
    let mut p = Pair::new(&[
        ("ps3/Hero/PS3_GAME/PARAM.SFO", &sfo),
        ("ps3/Hero/PS3_GAME/USRDIR/EBOOT.BIN", &noise(4000)),
        ("ps3/Hero/PS3_DISC.SFB", &noise(200)),
    ]);
    let card = p.path("console").join("roms");
    copy_tree(&p.root(), &card);
    let d = p.compared("console");
    let clean = p.only(&d);
    assert_eq!(clean.status, Status::Same, "{clean:#?}");
    for junk in [
        ".DS_Store",
        "Thumbs.db",
        "PS3_GAME/desktop.ini",
        "PS3_GAME/._PARAM.SFO",
    ] {
        put(&card.join("ps3/Hero"), junk, b"of a system", T);
        let other = p.root().join("ps3/Hero/PS3_GAME/USRDIR");
        put(&other, junk, b"other", T);
    }
    library_fx::rescan(&mut p.f, 2);
    p.read(&d);
    p.gather(&d, Again::Changed);
    let now = p.only(&d);
    assert_eq!((now.status, now.proof), (clean.status, clean.proof));
    assert_eq!((now.library, now.device), (clean.library, clean.device));
}

/// A game is said to be on one side only when nothing unread of the other
/// may be it (V13).
#[test]
fn a_game_alone_waits_for_what_may_be_it() {
    let mut p = Pair::new(&[
        ("gba/A.gba", &noise(500)),
        ("gba/B.gba", &noise(600)),
        ("gba/Only library.gba", &noise(650)),
    ]);
    let card = p.path("console");
    put(&card, "roms/gba/A.gba", &noise(500), T);
    put(&card, "roms/gba/B.gba", &noise(600), T);
    put(&card, "roms/gba/Zelda.gba", &noise(5_000), T);
    put(&card, "roms/gba/Only card.gba", &noise(5_100), T);
    let d = p.compared("console");
    let of = |p: &Pair, title: &str| -> DeviceRow {
        let rows = p.rows(&d).rows.into_iter();
        let named = |r: &DeviceRow| (r.library.iter().chain(&r.device)).any(|s| s.title == title);
        rows.into_iter().find(named).unwrap()
    };
    assert_eq!(of(&p, "Zelda").status, Status::OnlyDevice);

    // Renamed, and added with another name, while the card is away.
    std::fs::rename(p.root().join("gba/B.gba"), p.root().join("gba/Renamed.gba")).unwrap();
    put(&p.root(), "gba/The Minish Cap.gba", &noise(5_000), T);
    library_fx::rescan(&mut p.f, 3);
    pair_games(&mut p.f.db, &d.id, &NoDats).unwrap();
    for (title, file) in [
        ("B", "gba/Renamed.gba"),
        ("Zelda", "gba/The Minish Cap.gba"),
    ] {
        let row = of(&p, title);
        assert_eq!(row.status, Status::Unchecked, "{title}");
        assert_eq!(row.unread_library.as_deref(), Some(file));
        assert_eq!(row.unread_device, None);
    }
    // No unread file has their size.
    assert_eq!(of(&p, "Only card").status, Status::OnlyDevice);
    assert_eq!(of(&p, "Only library").status, Status::OnlyLibrary);
    p.gather(&d, Again::Changed);
    assert_eq!(of(&p, "Zelda").status, Status::Same);
    assert_eq!(of(&p, "B").status, Status::Same);
}

/// One file that cannot be read leaves in doubt only what may be it.
#[cfg(unix)]
#[test]
fn an_unreadable_twin_is_a_doubt() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: PathBuf, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let mut p = Pair::new(&[
        ("gba/Minish.gba", &noise(5_000)),
        ("gba/Fusion.gba", &noise(5_100)),
        ("gba/Other.gba", &noise(5_200)),
        ("snes/Zip.zip", &zip_of("Zip.sfc", &noise(700))),
    ]);
    let card = p.path("console");
    put(&card, "roms/gba/Zelda.gba", &noise(5_000), T);
    put(&card, "roms/gba/Metroid.gba", &noise(5_100), T);
    put(&card, "roms/gba/Mine.gba", &noise(5_300), T);
    put(&card, "roms/snes/Raw.sfc", &noise(700), T);
    let shut = [
        card.join("roms/gba/Zelda.gba"),
        p.root().join("gba/Fusion.gba"),
        p.root().join("snes/Zip.zip"),
    ];
    shut.iter().for_each(|f| mode(f.clone(), 0));
    let d = p.compared("console");
    shut.iter().for_each(|f| mode(f.clone(), 0o644));
    let rows = p.rows(&d).rows;
    let seen = |title: &str| {
        let named = |r: &&DeviceRow| (r.library.iter().chain(&r.device)).any(|s| s.title == title);
        let r = rows.iter().find(named).unwrap();
        let file = |f: &Option<String>| f.clone().unwrap_or_default();
        (r.status, file(&r.unread_library), file(&r.unread_device))
    };
    let unchecked = |l: &str, d: &str| (Status::Unchecked, l.to_string(), d.to_string());
    assert_eq!(seen("Minish"), unchecked("", "roms/gba/Zelda.gba"));
    assert_eq!(seen("Zelda"), unchecked("", "roms/gba/Zelda.gba"));
    assert_eq!(seen("Metroid"), unchecked("gba/Fusion.gba", ""));
    assert_eq!(seen("Raw"), unchecked("snes/Zip.zip", ""));
    assert_eq!(seen("Other").0, Status::OnlyLibrary);
    assert_eq!(seen("Mine").0, Status::OnlyDevice);
}

/// The same ROM loose on one side and in an archive on the other, whatever
/// their names are (V13). Only the loose files of that size are read whole.
#[test]
fn a_loose_rom_is_the_one_in_an_archive() {
    let rom = noise(300_000);
    let zip = zip_of("Emerald (USA).gba", &rom);
    let mut other = rom.clone();
    *other.last_mut().unwrap() ^= 1;
    for packed_in_library in [true, false] {
        let zipped: (&str, &[u8]) = ("gba/Emerald (USA).zip", &zip);
        let loose: (&str, &[u8]) = ("gba/Esmeralda.gba", &rom);
        let (lib, own) = match packed_in_library {
            true => (zipped, loose),
            false => (loose, zipped),
        };
        // Beside them, one of that size that is another game, and one of
        // another size.
        let mut p = Pair::new(&[lib, ("gba/Both.gba", &noise(900))]);
        let card = p.path("console");
        put(&card, &format!("roms/{}", own.0), own.1, T);
        put(&card, "roms/gba/Both.gba", &noise(900), T);
        put(&card, "roms/gba/Another.gba", &noise(950), T);
        let side = if packed_in_library {
            card.join("roms")
        } else {
            p.root()
        };
        put(&side, "gba/Zzz.gba", &other, T);
        library_fx::rescan(&mut p.f, 2);
        let d = p.add("console");
        p.read(&d);
        p.gather(&d, Again::Changed);
        // Until it is read whole, nobody says that they are alone.
        let of = |p: &Pair, title: &str| -> DeviceRow {
            let named =
                |r: &DeviceRow| (r.library.iter().chain(&r.device)).any(|s| s.title == title);
            p.rows(&d).rows.into_iter().find(named).unwrap()
        };
        for title in ["Esmeralda", "Emerald (USA)"] {
            let row = of(&p, title);
            assert_eq!(row.status, Status::Unchecked, "{title}");
            let file = row.unread_library.or(row.unread_device).unwrap();
            assert!(file.ends_with("gba/Esmeralda.gba"), "{file}");
        }
        assert_eq!(p.twins(&d), 1);
        let row = of(&p, "Esmeralda");
        assert_eq!(row.status, Status::OtherFormat);
        assert!(row.library.is_some() && row.device.is_some());
        // The archive has its pair: the other one has nothing to wait for.
        let alone = match packed_in_library {
            true => Status::OnlyDevice,
            false => Status::OnlyLibrary,
        };
        assert_eq!(of(&p, "Zzz").status, alone);
        assert_eq!(of(&p, "Another").status, Status::OnlyDevice);
        assert_eq!(p.twins(&d), 0);
    }
}

/// One that has the size and is not it is alone after it was read, and is
/// not read again.
#[test]
fn a_loose_rom_of_that_size_that_is_another_game() {
    let mut p = Pair::new(&[("gba/Zip.zip", &zip_of("Zip.gba", &noise(5_000)))]);
    let mut other = noise(5_000);
    *other.last_mut().unwrap() ^= 1;
    put(&p.path("console"), "roms/gba/Other.gba", &other, T);
    let d = p.compared("console");
    assert_eq!(p.rows(&d).counts, [(Status::Unchecked, 2)].into());
    assert_eq!(p.twins(&d), 1);
    let alone = [(Status::OnlyLibrary, 1), (Status::OnlyDevice, 1)];
    assert_eq!(p.rows(&d).counts, alone.into());
    p.read(&d);
    p.gather(&d, Again::Changed);
    assert_eq!((p.twins(&d), p.rows(&d).counts), (0, alone.into()));
}

#[test]
fn a_row_says_that_the_card_told_it() {
    let body = noise(200_000);
    let mut p = Pair::new(&[("gba/A.gba", &body)]);
    put(&p.path("console"), "roms/gba/A.gba", &body, T);
    let d = p.compared("console");
    assert!(!p.only(&d).from_card);
    (p.f.db.conn())
        .execute("UPDATE device_files SET evidence_from = 'card'", [])
        .unwrap();
    let row = p.only(&d);
    assert_eq!((row.from_card, row.status), (true, Status::Same));
    p.check(&d, &NoDats);
    assert!(!p.only(&d).from_card);
}
