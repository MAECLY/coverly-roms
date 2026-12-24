//! Nothing outside a device is looked at through a link that is on it, and
//! what a link hides is never taken for gone (devices spec §8.3, V11).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use coverly_core::devices::detect::{probe, Marker, ProfileGuess};
use coverly_core::devices::gather::{gather_evidence, Again, Passed};
use coverly_core::devices::identity::{resolve_storage, Answers, StorageMatch};
use coverly_core::devices::kept::store_read;
use coverly_core::devices::listing::{list_places, ListScope, Listing};
use coverly_core::devices::places::{check_place, looks_like_library};
use coverly_core::devices::read::{read_storage, DeviceRead, ReadEnv};
use coverly_core::devices::store::{DevicePatch, NewDevice, SystemPatch};
use coverly_core::devices::{Device, DeviceError, Place, PlaceRole};
use coverly_core::library::ForbiddenDirs;
use coverly_core::systems::SystemDb;
use devices_fx::{copy_tree, files, noise, put, T};
use library_fx::{fx, rescan, Fx};
use tempfile::TempDir;

#[cfg(unix)]
fn link(to: &Path, at: &Path) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(to, at).unwrap();
}

/// A junction: anybody may make one, and it is what a folder link usually
/// is on Windows.
#[cfg(windows)]
fn link(to: &Path, at: &Path) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    // `mklink` takes `/` for an option.
    let plain = |p: &Path| p.to_string_lossy().replace('/', "\\");
    let done = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J", &plain(at), &plain(to)])
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
}

fn list(root: &Path, roms: &str, enter: Option<&[&str]>) -> Listing {
    let enter: Option<BTreeSet<String>> =
        enter.map(|names| names.iter().map(|n| n.to_string()).collect());
    let scope = ListScope {
        roms,
        enter: enter.as_ref(),
        skip: &[],
    };
    list_places(root, &scope, &AtomicBool::new(false)).unwrap()
}

/// A card, and a folder beside it that is none of its business.
fn card_and_outside() -> (TempDir, PathBuf, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let (card, outside) = (tmp.path().join("card"), tmp.path().join("outside"));
    files(&card, &["real/gba/a.gba"]);
    files(&outside, &["gba/secret.gba", "roms/gba/secret.gba"]);
    (tmp, card, outside)
}

#[test]
fn a_place_that_is_a_link_is_unread() {
    let (_tmp, card, outside) = card_and_outside();
    link(&outside, &card.join("roms"));
    let l = list(&card, "roms", None);
    assert!(l.files.is_empty(), "{l:?}");
    assert_eq!(l.unread, ["roms"]);
}

#[test]
fn a_place_below_a_link_is_unread() {
    let (_tmp, card, outside) = card_and_outside();
    link(&outside, &card.join("Data"));
    let l = list(&card, "Data/roms", None);
    assert!(l.files.is_empty(), "{l:?}");
    assert_eq!(l.unread, ["Data/roms"]);
}

/// One rule, without asking where it leads.
#[test]
fn a_link_to_the_same_card_is_unread_too() {
    let (_tmp, card, _) = card_and_outside();
    link(&card.join("real"), &card.join("roms"));
    let l = list(&card, "roms", None);
    assert!(l.files.is_empty(), "{l:?}");
    assert_eq!(l.unread, ["roms"]);
}

#[test]
fn a_named_folder_that_is_or_goes_through_a_link_is_unread() {
    let (_tmp, card, outside) = card_and_outside();
    link(&outside, &card.join("Data"));
    link(&outside.join("gba"), &card.join("gba"));
    let l = list(&card, "", Some(&["Data/gba", "gba", "real/gba"]));
    assert_eq!(l.files.keys().collect::<Vec<_>>(), ["real/gba/a.gba"]);
    assert_eq!(l.unread, ["Data/gba", "gba"]);
}

/// The folder the user chose may be reached through one.
#[test]
fn the_card_itself_may_be_behind_a_link() {
    let (tmp, card, _) = card_and_outside();
    let way = tmp.path().join("shortcut");
    link(&card, &way);
    let l = list(&way, "real", None);
    assert_eq!(l.files.len(), 1);
    assert!(l.unread.is_empty());
}

#[test]
fn a_mark_behind_a_link_is_no_mark() {
    let (_tmp, card, outside) = card_and_outside();
    put(&outside, "es_settings.xml", b"<x/>", T);
    std::fs::create_dir_all(card.join("ES-DE")).unwrap();
    link(&outside, &card.join("ES-DE/settings"));
    let sure = |card: &Path| {
        matches!(
            probe(card, None).unwrap().guess,
            ProfileGuess::Sure {
                because: Marker::EsDe,
                ..
            }
        )
    };
    assert!(!sure(&card));
    std::fs::rename(card.join("ES-DE"), card.join("old")).unwrap();
    put(&card, "ES-DE/settings/es_settings.xml", b"<x/>", T);
    assert!(sure(&card));
}

/// A device whose games folder is `roms`, read once.
struct Card {
    f: Fx,
    path: PathBuf,
    outside: PathBuf,
    device: Device,
    answers: Answers,
}

fn device(roms: &str, rels: &[&str]) -> Card {
    let mut f = fx();
    // Below its volume, so that the way to it has a part of its own.
    let volume = f.base.join("volume");
    let path = volume.join("console");
    for (i, rel) in rels.iter().enumerate() {
        put(&path, rel, &noise(4_000 + i), T);
    }
    f.fake.mount(&volume, "uuid:CONSOLE");
    let new = NewDevice {
        place: check_place(&f.db, &f.fake, &ForbiddenDirs::default(), &path).unwrap(),
        nickname: "Mi Anbernic".into(),
        icon: String::new(),
        profile_id: "batocera".into(),
        places: vec![Place {
            role: PlaceRole::Roms,
            emulator: String::new(),
            rel_path: roms.into(),
            by_user: true,
        }],
        systems: Vec::new(),
        apart_ok: false,
        is_copy: false,
        card_want: coverly_core::devices::CardWant::Ask,
    };
    let device = f.db.add_device(&new, 1).unwrap();
    let mut answers = Answers::default();
    answers.say(&f.fake, &path, &device.storages[0]);
    let outside = f.base.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    Card {
        f,
        path,
        outside,
        device,
        answers,
    }
}

impl Card {
    fn id(&self) -> &str {
        &self.device.storages[0].id
    }

    fn read(&self) -> Result<DeviceRead, DeviceError> {
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &SystemDb::builtin(),
            answers: &self.answers,
            cancel: &AtomicBool::new(false),
        };
        read_storage(&self.f.db, self.id(), &env, &mut |_| {})
    }

    fn keep(&mut self) {
        let read = self.read().unwrap();
        store_read(&mut self.f.db, &read, false, 1).unwrap();
    }

    fn games(&self) -> Vec<String> {
        let read = self.read().unwrap();
        read.games.into_iter().map(|g| g.game.rel_path).collect()
    }

    fn skipped(&self) -> Vec<String> {
        self.read().unwrap().skipped_links
    }

    /// The folders not read, and the links among what stopped it.
    fn holes(&self) -> (Vec<String>, Vec<String>) {
        match self.read() {
            Err(DeviceError::Incomplete { folders, links }) => (folders, links),
            other => panic!("{other:?}"),
        }
    }

    /// `rel` goes out of the card, and a link to it takes its place.
    fn turn_into_a_link(&mut self, rel: &str) {
        let at = match rel {
            "" => self.path.clone(),
            rel => self.path.join(rel),
        };
        let to = self.outside.join(at.file_name().unwrap());
        std::fs::rename(&at, &to).unwrap();
        link(&to, &at);
        self.say();
    }

    /// The user says again that it is this card.
    fn say(&mut self) {
        let now = self.f.db.device_storage(self.id()).unwrap();
        self.answers.say(&self.f.fake, &self.path, &now);
    }
}

fn both(rel: &str) -> (Vec<String>, Vec<String>) {
    (vec![rel.into()], vec![rel.into()])
}

#[test]
fn games_behind_a_new_link_are_not_gone() {
    for roms in ["roms", ""] {
        let gba = if roms.is_empty() { "gba" } else { "roms/gba" };
        let snes = gba.replace("gba", "snes");
        let rels = [
            format!("{gba}/a.gba"),
            format!("{gba}/b.gba"),
            format!("{snes}/c.sfc"),
        ];
        let mut c = device(roms, &rels.each_ref().map(String::as_str));
        c.keep();
        c.turn_into_a_link(gba);
        assert_eq!(c.holes(), both(gba), "{roms:?}");
    }
}

#[test]
fn a_games_folder_that_became_a_link_is_not_an_empty_card() {
    let mut c = device("roms", &["roms/gba/a.gba"]);
    c.keep();
    c.turn_into_a_link("roms");
    assert_eq!(c.holes(), both("roms"));
}

/// Some systems come with links from one name of a console to the other.
#[test]
fn a_link_that_hides_nothing_known_does_not_stop_the_read() {
    for (roms, dir) in [("roms", "roms/"), ("", "")] {
        let game = format!("{dir}megadrive/a.md");
        let mut c = device(roms, &[&game]);
        link(
            &c.path.join(format!("{dir}megadrive")),
            &c.path.join(format!("{dir}genesis")),
        );
        c.say();
        assert_eq!(c.games(), [game.as_str()]);
        c.keep();
        assert_eq!(c.games(), [game.as_str()]);
        // The other name of a folder that was read is not worth a word.
        assert_eq!(c.skipped(), [""; 0]);
    }
}

/// In the root of an Android device a link is known by the name that was
/// asked for, and not by its own; and a name may come back spelled in
/// another way.
#[test]
fn a_link_with_another_spelling_hides_games_too() {
    for name in ["Snes", "SNES", "snes"] {
        let game = format!("{name}/c.sfc");
        let mut c = device("", &["gba/a.gba", "gba/b.gba", &game]);
        std::fs::create_dir_all(c.path.join("Android")).unwrap();
        c.say();
        // Where capitals count, only the usual names are asked for.
        if !c.games().contains(&game) {
            continue;
        }
        c.keep();
        c.turn_into_a_link(name);
        assert_eq!(c.holes(), both(name));
    }
    for (old, new) in [
        ("roms/gba/Sub", "roms/gba/SUB"),
        ("roms/gba/Pok\u{e9}mon", "roms/gba/Poke\u{301}mon"),
    ] {
        let mut c = device("roms", &["roms/gba/a.gba", &format!("{old}/x.gba")]);
        c.say();
        c.keep();
        let to = c.outside.join("moved");
        std::fs::rename(c.path.join(old), &to).unwrap();
        link(&to, &c.path.join(new));
        c.say();
        assert_eq!(c.holes(), both(old), "{new}");
    }
}

/// The console shows those games: the read says that it did not look.
#[test]
fn a_link_of_the_first_read_is_told() {
    for (roms, dir) in [("roms", "roms/"), ("", "")] {
        let game = format!("{dir}snes/c.sfc");
        let mut c = device(roms, &[&game]);
        files(&c.outside, &["secret.gba", "sub/secret.sfc"]);
        std::fs::create_dir_all(c.path.join("own/gb")).unwrap();
        let at = |c: &Card, rel: &str| c.path.join(format!("{dir}{rel}"));
        link(&c.outside, &at(&c, "gba"));
        link(&c.path.join("own/gb"), &at(&c, "gb"));
        link(&c.outside.join("sub"), &at(&c, "snes/More"));
        // No games are there.
        link(&c.outside, &at(&c, "snes/images"));
        link(&c.outside, &at(&c, "saves"));
        link(&c.outside, &at(&c, ".hidden"));
        c.say();
        let want = ["gb", "gba", "snes/More"].map(|rel| format!("{dir}{rel}"));
        for _ in 0..2 {
            assert_eq!(c.games(), [game.as_str()]);
            assert_eq!(c.skipped(), want);
            c.keep();
            let stored = c.f.db.device_storage(c.id()).unwrap();
            assert_eq!(stored.skipped_links, want);
        }
    }
}

/// A name in the root of a card that no system has may be anything.
#[test]
fn a_link_in_the_root_that_is_of_no_system_is_not_told() {
    let mut c = device("", &["snes/c.sfc"]);
    link(&c.outside, &c.path.join("PRIVATE"));
    c.say();
    assert_eq!(c.skipped(), [""; 0]);
}

/// Where it leads is read in the link itself, and not guessed.
#[cfg(unix)]
#[test]
fn a_relative_link_is_another_name_only_when_it_surely_is() {
    let mut c = device("roms", &["roms/snes/c.sfc", "roms/snes/sub/d.sfc"]);
    let at = |rel: &str| c.path.join("roms").join(rel);
    link(Path::new("snes"), &at("sfc"));
    link(Path::new("../c.sfc"), &at("snes/sub/again.sfc"));
    link(Path::new("snes/../snes"), &at("gba"));
    link(Path::new("../../outside"), &at("gb"));
    link(Path::new("nowhere"), &at("nes"));
    c.say();
    assert_eq!(c.skipped(), ["roms/gb", "roms/gba", "roms/nes"]);
}

#[test]
fn a_folder_pointed_at_by_hand_that_is_a_link_is_unread() {
    for (roms, rel) in [("roms", "roms/Mis juegos"), ("", "Mis juegos")] {
        let mut c = device(roms, &["roms/snes/c.sfc", "snes/c.sfc"]);
        files(&c.outside, &["secret.gba"]);
        link(&c.outside, &c.path.join(rel));
        c.say();
        let patch = DevicePatch {
            systems: vec![SystemPatch {
                system_id: "gba".into(),
                folder: Some("Mis juegos".into()),
                accepted: None,
                emulator: None,
            }],
            ..Default::default()
        };
        c.f.db.update_device(&c.device.id, &patch).unwrap();
        assert_eq!(c.holes(), both(rel));
    }
}

/// The probes of folder games read files two levels down: the one of Wii U
/// `code/app.xml`, without looking at what `code` is.
#[test]
fn a_folder_game_with_a_link_inside_is_not_opened() {
    let mut c = device(
        "roms",
        &[
            "roms/ps3/Real/PS3_GAME/PARAM.SFO",
            "roms/ps3/Linked/x.bin",
            "roms/wiiu/Real/code/app.xml",
            "roms/wiiu/Real/content/x.bin",
            "roms/wiiu/Linked/content/x.bin",
        ],
    );
    files(&c.outside, &["PARAM.SFO", "app.xml"]);
    link(&c.outside, &c.path.join("roms/ps3/Linked/PS3_GAME"));
    link(&c.outside, &c.path.join("roms/wiiu/Linked/code"));
    c.say();
    coverly_core::consoles::start_open_log();
    let read = c.read();
    let opened = coverly_core::consoles::take_open_log();
    assert!(read.is_ok(), "{read:?}");
    for system in ["ps3", "wiiu"] {
        let of = |game: &str| {
            let dir = c.path.join("roms").join(system).join(game);
            opened.iter().filter(|p| p.starts_with(&dir)).count()
        };
        assert_eq!(of("Linked"), 0, "{opened:?}");
        assert!(of("Real") > 0, "{system}: {opened:?}");
    }
}

/// It was a game whole, and now a part of it is behind a link.
#[test]
fn a_folder_game_that_lost_a_part_to_a_link_is_not_gone() {
    let mut c = device("roms", &["roms/snes/c.sfc", "roms/snes/d.sfc"]);
    let app = b"<app><title_id>0005000010101C00</title_id></app>";
    put(&c.path, "roms/wiiu/Game/code/app.xml", app, T);
    put(&c.path, "roms/wiiu/Game/content/x.bin", &noise(500), T);
    c.say();
    c.keep();
    assert!(c.games().contains(&"roms/wiiu/Game".to_string()));
    c.turn_into_a_link("roms/wiiu/Game/code");
    assert_eq!(c.holes(), both("roms/wiiu/Game/code"));
}

#[test]
fn evidence_is_not_read_through_a_link() {
    let mut c = device("roms", &["roms/gba/a.gba", "roms/snes/c.sfc"]);
    c.keep();
    c.turn_into_a_link("roms/gba");
    let id = c.id().to_string();
    let env = ReadEnv {
        resolver: &c.f.fake,
        systems: &SystemDb::builtin(),
        answers: &c.answers,
        cancel: &AtomicBool::new(false),
    };
    // The one of `snes` only; the other stays unknown.
    let mut passed = Passed::default();
    match gather_evidence(
        &mut c.f.db,
        &id,
        Again::Changed,
        7,
        &env,
        &mut passed,
        &mut |_, _| {},
    ) {
        Ok(done) => {
            assert_eq!((done.read, done.left), (1, 0));
            assert_eq!(Vec::from_iter(passed.unread), ["roms/gba/a.gba"]);
        }
        Err(e) => assert!(matches!(e, DeviceError::Changed), "{e:?}"),
    }
}

/// The way to a device had no links when it was added.
#[test]
fn a_device_moved_behind_a_link_is_not_connected() {
    let mut c = device("roms", &["roms/gba/a.gba"]);
    c.keep();
    c.turn_into_a_link("");
    let found = resolve_storage(&c.f.db, &c.f.fake, c.id(), &c.answers).unwrap();
    assert_eq!(found, StorageMatch::Offline);
}

#[test]
fn the_library_is_not_looked_for_through_a_link() {
    let mut f = fx();
    let location = f.card.join("R");
    for i in 0..6 {
        put(&location, &format!("SFC/{i}.sfc"), &noise(900 + i), T);
    }
    f.fake.unmount(&f.card);
    f.fake.mount(&f.card, "uuid:NAS");
    f.fake.remote.lock().unwrap().insert("uuid:NAS".into());
    f.db.conn()
        .execute("UPDATE roots SET volume_id = 'uuid:NAS'", [])
        .unwrap();
    rescan(&mut f, 1);
    let card = f.base.join("other");
    copy_tree(&location, &card.join("roms"));
    let seen = |f: &Fx, card: &Path| looks_like_library(&f.db, &f.fake, card, "roms").unwrap();
    let linked = f.base.join("linked");
    link(&location, &linked.join("roms"));
    for path in [&card, &linked] {
        f.fake.mount(path, &format!("path:{}", path.display()));
    }
    assert!(seen(&f, &card).is_some());
    assert!(seen(&f, &linked).is_none());
}

/// Legal in a name everywhere but on Windows.
#[cfg(unix)]
#[test]
fn odd_names_are_read_where_they_are_legal() {
    let mut c = device("roms", &["roms/gba/a\\b.gba", "roms/gba/C:/x: y.gba"]);
    assert_eq!(c.games().len(), 2);
    c.keep();
    assert_eq!(c.games(), ["roms/gba/a\\b.gba", "roms/gba/C:/x: y.gba"]);
}

/// Each piece is legal for the check of the whole path, and leads out when
/// it is joined.
#[cfg(windows)]
#[test]
fn pieces_that_lead_out_of_the_card_are_refused() {
    let (_tmp, card, _) = card_and_outside();
    let stop = AtomicBool::new(false);
    for rel in [
        "a/C:/x",
        "a/C:",
        r"a/\Windows",
        r"a/\\server\share",
        r"a\b",
        "a/b:c",
    ] {
        let scope = ListScope {
            roms: rel,
            enter: None,
            skip: &[],
        };
        let l = list_places(&card, &scope, &stop);
        assert!(matches!(l, Err(DeviceError::BadFolder(_))), "{rel}: {l:?}");
    }
}
