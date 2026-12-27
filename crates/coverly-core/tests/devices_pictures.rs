//! The pictures that go with the games to a device (devices spec V18, V35):
//! where each frontend looks for them, and never over one that is there.

#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use copying::{png, Copying, File, CUE};
use coverly_core::dedupe::testing::FakeDats;
use coverly_core::devices::choice::{set_rule, take_all, ChoicePart, GameAnswer, Take};
use coverly_core::devices::plan::{DevicePlan, ItemOf, NoPictures, PlannedGame};
use coverly_core::devices::view::{decide_games, Decide, Decision, RowsQuery, Status};
use coverly_core::library::art_store::{self, KeptArt};
use coverly_core::profiles::Media;
use devices_fx::{noise, put, T};
use pair::pick_games;

/// A library with `own`, and a card with `there` of a console with `profile`,
/// whose games are in `roms`.
fn console(profile: &str, roms: &str, own: &[File], there: &[File]) -> Copying {
    Copying::of(profile, roms, own, there)
}

fn game(rel: &str) -> File<'_> {
    (rel, noise(3000 + rel.len()))
}

/// The cover of the game `stem` of `system`, as the library keeps it.
fn cover(system: &str, stem: &str) -> (String, Vec<u8>) {
    (format!("{system}/.media/{stem}.png"), png(40, 60))
}

fn with<'a>(mut games: Vec<File<'a>>, covers: &'a [(String, Vec<u8>)]) -> Vec<File<'a>> {
    games.extend(covers.iter().map(|(r, b)| (&**r, b.clone())));
    games
}

fn places(p: &DevicePlan) -> Vec<&str> {
    p.pictures.iter().map(|g| &*g.files[0].to).collect()
}

/// `anbernic-stock`, with one game and its cover.
fn one(there: &[File]) -> Copying {
    let covers = [cover("gba", "A")];
    console(
        "anbernic-stock",
        "ROMS",
        &with(vec![game("gba/A.gba")], &covers),
        there,
    )
}

#[test]
fn a_picture_follows_its_game() {
    let covers = [cover("gba", "A"), cover("gba", "B")];
    let own = with(
        vec![game("gba/A.gba"), game("gba/B.gba"), game("gba/C.gba")],
        &covers,
    );
    let p = console("anbernic-stock", "ROMS", &own, &[]).plan();
    assert_eq!((p.games.len(), p.pictures.len()), (3, 2));
    assert_eq!((p.art.covers, p.art.others, p.art.without), (2, 0, 1));
    let items = p.items();
    let is = |g: &PlannedGame| (g.title.clone(), g.of != ItemOf::Game);
    let order: Vec<(String, bool)> = items.iter().map(is).collect();
    let want = [
        ("A", false),
        ("A", true),
        ("B", false),
        ("B", true),
        ("C", false),
    ];
    assert_eq!(order, want.map(|(t, p)| (t.to_string(), p)));
    assert!(p.space.art > 0);
}

#[test]
fn each_frontend_has_its_place() {
    let table = [
        ("anbernic-stock", "ROMS", "", "ROMS/GBA/Imgs/A.png"),
        ("onion", "Roms", "", "Roms/GBA/Imgs/A.png"),
        ("minui", "Roms", "", "Roms/GBA/.media/A.png"),
        (
            "esde",
            "ROMs",
            "ES-DE/x",
            "ES-DE/downloaded_media/gba/covers/A.png",
        ),
        (
            "retroarch",
            "roms",
            "thumbnails/x",
            "thumbnails/Nintendo - Game Boy Advance/Named_Boxarts/A.png",
        ),
        ("batocera", "roms", "", "roms/gba/images/A-image.png"),
        ("knulli", "roms", "", "roms/gba/images/A-image.png"),
    ];
    for (profile, roms, mark, want) in table {
        let covers = [cover("gba", "A")];
        let there: Vec<File> = [mark]
            .iter()
            .filter(|m| !m.is_empty())
            .map(|m| (*m, vec![1]))
            .collect();
        let c = console(
            profile,
            roms,
            &with(vec![game("gba/A.gba")], &covers),
            &there,
        );
        let p = c.plan();
        assert_eq!(p.games.len(), 1, "{profile}: {:?}", p.left);
        let got = places(&p);
        assert_eq!(got.len(), 1, "{profile}");
        assert!(got[0].eq_ignore_ascii_case(want), "{profile}: {got:?}");
    }
}

/// The card has another version of the game that the user wants: a cover is
/// of the version that it goes with.
#[test]
fn a_cover_never_goes_to_another_version() {
    let covers = [cover("gba", "Night (Japan)")];
    let (japan, usa) = (noise(500), noise(600));
    let own = with(vec![("gba/Night (Japan).gba", japan.clone())], &covers);
    let there = [("ROMS/GBA/Night (USA).gba", usa.clone())];
    let mut c = console("anbernic-stock", "ROMS", &own, &there);
    let dats = FakeDats::new()
        .with_crc("gba", crc32fast::hash(&japan), "Night (Japan)")
        .with_crc("gba", crc32fast::hash(&usa), "Night (USA)");
    let d = c.d.clone();
    c.p.check(&d, &dats);
    assert_eq!(c.p.only(&d).status, Status::OtherVersion);
    let ids = library_fx::ids(&c.p.f, &["gba/Night (Japan).gba"]);
    pick_games(&mut c.p.f.db, &d.id, &ids, true, &GameAnswer::default()).unwrap();
    // Not while it waits for a decision.
    let p = c.plan();
    assert_eq!((p.games.len(), places(&p)), (0, vec![]), "{:?}", p.left);

    let base = RowsQuery::default();
    let of = Decide::Games(&ids, &base);
    let done = decide_games(&c.p.f.db, &c.d.id, &c.p.offline, of, Decision::Both).unwrap();
    assert_eq!(done.done, 1);
    let p = c.plan();
    assert_eq!(p.games.len(), 1, "{:?}", p.left);
    assert_eq!(places(&p), ["ROMS/GBA/Imgs/Night (Japan).png"]);
}

/// muOS has one folder of pictures for each system, with a name of its own.
#[test]
fn muos_has_a_catalogue() {
    let covers = [cover("gba", "A")];
    let p = console("muos", "ROMS", &with(vec![game("gba/A.gba")], &covers), &[]).plan();
    assert_eq!(
        places(&p),
        ["MUOS/info/catalogue/Nintendo Game Boy Advance/box/A.png"]
    );
}

/// Of a game of several files, the picture is of the one that is shown.
#[test]
fn a_game_of_several_files_has_one_named_as_its_sheet() {
    let own = vec![
        ("psx/Disc.cue", CUE.into()),
        ("psx/Disc (Track 1).bin", noise(4704)),
        ("psx/Disc (Track 2).bin", noise(2352)),
    ];
    let covers = [cover("psx", "Disc")];
    let p = console("anbernic-stock", "ROMS", &with(own, &covers), &[]).plan();
    let sheet = &p.games[0].files.last().unwrap().to;
    let (dir, _) = sheet.rsplit_once('/').unwrap();
    assert_eq!(places(&p), [format!("{dir}/Imgs/Disc.png")]);
}

/// Whatever its format or the case of its name, it may be the user's.
#[test]
fn a_picture_that_is_there_stays() {
    for there in ["A.png", "a.PNG", "A.jpg", "A.webp"] {
        let rel = format!("ROMS/GBA/Imgs/{there}");
        let p = one(&[(&rel, vec![1, 2, 3])]).plan();
        assert_eq!(
            (p.games.len(), p.pictures.len(), p.art.taken),
            (1, 0, 1),
            "{there}"
        );
    }
}

#[test]
fn two_games_that_share_a_picture_get_one() {
    // RetroArch looks for both as `A_B`.
    let covers = [cover("gba", "A&B"), cover("gba", "A_B")];
    let own = with(
        vec![game("gba/A&B.gba"), ("gba/A_B.gba", noise(5000))],
        &covers,
    );
    let p = console("retroarch", "roms", &own, &[("thumbnails/x", vec![1])]).plan();
    assert_eq!(p.games.len(), 2, "{:?}", p.left);
    assert_eq!((p.pictures.len(), p.art.taken), (1, 0));
}

#[test]
fn the_chosen_one_goes_before_the_one_in_the_folder() {
    let mut c = one(&[]);
    let (dir, chosen) = (c.p.path("db"), png(30, 30));
    let sha1 = art_store::keep(&dir, &chosen, "png").unwrap();
    let id = library_fx::ids(&c.p.f, &["gba/A.gba"]).remove(0);
    let art = KeptArt::stored(Media::Cover, &sha1, "png", "upload");
    c.p.f.db.choose_art(&id, &art, 1).unwrap();
    let from = |p: &DevicePlan| {
        (
            p.pictures[0].files[0].root_id.clone(),
            p.pictures[0].files[0].size,
        )
    };
    assert_eq!(from(&c.plan()), (String::new(), chosen.len() as u64));
    // One that is not kept any more falls back.
    std::fs::remove_file(art_store::path_of(&dir, &sha1, "png").unwrap()).unwrap();
    assert_eq!(from(&c.plan()).0, c.p.f.root);
}

/// A game that was on the card from the first day is only offered.
#[test]
fn one_of_the_first_day_is_only_offered() {
    let a = game("gba/A.gba");
    let mut c = one(&[("ROMS/GBA/A.gba", a.1.clone())]);
    let p = c.plan();
    assert_eq!((p.games.len(), p.pictures.len()), (0, 0));
    assert_eq!(p.art.offered, 1);
    c.every_picture = true;
    let p = c.plan();
    assert_eq!(
        (places(&p), p.art.offered),
        (vec!["ROMS/GBA/Imgs/A.png"], 0)
    );
    assert_ne!(p.stamp, String::new());
    // One that has its cover lacks nothing.
    put(&c.card(), "ROMS/GBA/Imgs/A.png", &[1], T);
    let p = c.plan();
    assert_eq!((p.pictures.len(), p.art.offered, p.art.taken), (0, 0, 0));
}

/// The user asked for this game by its name, so it gets what it lacks.
#[test]
fn a_chosen_game_that_is_there_gets_what_it_lacks() {
    let a = game("gba/A.gba");
    let mut c = one(&[("ROMS/GBA/A.gba", a.1.clone())]);
    let id = library_fx::ids(&c.p.f, &["gba/A.gba"]);
    take_all(&mut c.p.f.db, &c.d.id, false).unwrap();
    pair::pick_games(&mut c.p.f.db, &c.d.id, &id, true, &Default::default()).unwrap();
    let p = c.plan();
    assert_eq!(
        (places(&p), p.art.offered),
        (vec!["ROMS/GBA/Imgs/A.png"], 0)
    );
}

#[test]
fn some_consoles_get_none_and_it_is_said() {
    let table = [
        ("esde", "ROMs", NoPictures::Memory),
        ("retroarch", "roms", NoPictures::Memory),
    ];
    for (profile, roms, why) in table {
        let covers = [cover("gba", "A")];
        let p = console(profile, roms, &with(vec![game("gba/A.gba")], &covers), &[]).plan();
        assert_eq!((p.games.len(), p.pictures.len()), (1, 0), "{profile}");
        assert_eq!(p.art.none, Some(why), "{profile}");
    }
}

#[test]
fn no_to_art_is_no() {
    let mut c = one(&[]);
    set_rule(
        &mut c.p.f.db,
        &c.d.id,
        None,
        &ChoicePart::Art,
        Some(Take::No),
    )
    .unwrap();
    let p = c.plan();
    assert_eq!((p.games.len(), p.pictures.len(), p.art.without), (1, 0, 0));
}
