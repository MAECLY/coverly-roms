//! Single mods that go beside a game on a device (devices spec V24, §19 B3).

#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::path::Path;

use copying::{borrowed, bytes, files_of, Copying};
use coverly_core::addons::testing::{bps, ips, ppf};
use coverly_core::devices::answers::{answers, forget_answers};
use coverly_core::devices::choice::{pick_games, set_item, set_rule, take_all};
use coverly_core::devices::choice::{ChoicePart, GameAnswer, Goes, Take};
use coverly_core::devices::draft::{on_device, GameOn};
use coverly_core::devices::follow::Followed;
use coverly_core::devices::gather::Again;
use coverly_core::devices::parts::Fit;
use coverly_core::devices::space::Versions;
use coverly_core::devices::template;
use coverly_core::devices::undo::undo_copy;
use coverly_core::devices::view::{device_rows, DeviceRow, DeviceRows, RowsQuery, Will};
use coverly_core::settings::Settings;
use devices_fx::{noise, put, zip_of, T};

const GAME: &str = "snes/Quest/Quest (USA).sfc";
const ES: &str = "Mods/Spanish.ips";
const EN: &str = "Mods/Other.bps";

type Own = Vec<(String, Vec<u8>)>;

fn own(more: &[(&str, Vec<u8>)]) -> Own {
    let mut all: Own = vec![(GAME.into(), noise(4096))];
    all.extend(
        more.iter()
            .map(|(r, b)| (format!("snes/Quest/{r}"), b.clone())),
    );
    all
}

fn two() -> Own {
    own(&[(ES, ips()), (EN, bps(4096, 7))])
}

fn base(c: &Copying) -> RowsQuery {
    let roots = c.roots();
    let of = roots.iter().map(|(id, p)| (id.as_str(), p.as_path()));
    RowsQuery {
        limit: 100,
        versions: Versions::of(&Settings::default(), of),
        ..RowsQuery::default()
    }
}

fn rows(c: &Copying) -> DeviceRows {
    device_rows(&c.p.f.db, &c.d.id, &c.p.offline, &base(c)).unwrap()
}

fn row(c: &Copying) -> DeviceRow {
    let mut rows = rows(c).rows;
    assert_eq!(rows.len(), 1, "{rows:#?}");
    rows.remove(0)
}

fn id(c: &Copying) -> String {
    library_fx::ids(&c.p.f, &[GAME]).remove(0)
}

fn sheet(c: &Copying) -> GameOn {
    on_device(&c.p.f.db, &c.d.id, &c.p.offline, &base(c), &id(c)).unwrap()
}

/// Of each mod: its path, whether it is ticked, why it stays, and whether it
/// is there.
fn mods(c: &Copying) -> Vec<(String, bool, Fit, Option<bool>)> {
    (sheet(c).items.into_iter())
        .filter(|i| i.item.part == ChoicePart::Mods)
        .map(|i| (i.item.rel, i.take, i.item.fit, i.item.on_device))
        .collect()
}

fn tick(c: &mut Copying, rel: &str, take: bool) {
    let (device, game) = (c.d.id.clone(), id(c));
    set_item(&mut c.p.f.db, &device, &game, rel, Some(take)).unwrap();
}

fn on_card(c: &Copying) -> Vec<String> {
    files_of(&c.card()).into_keys().collect()
}

fn undo(c: &mut Copying) {
    let (job, leave) = (c.job_id(), c.leave());
    c.with(|db, env| undo_copy(db, leave, &job, false, env).unwrap());
}

#[test]
fn none_goes_until_it_is_ticked() {
    let mut c = Copying::new(&borrowed(&two()), &[]);
    let all = |es, en| {
        [
            (EN.to_string(), en, Fit::Goes, Some(false)),
            (ES.to_string(), es, Fit::Goes, Some(false)),
        ]
    };
    assert_eq!(mods(&c), all(false, false));
    // An answer for all of them takes none: which one, only the user knows.
    let device = c.d.id.clone();
    set_rule(
        &mut c.p.f.db,
        &device,
        None,
        &ChoicePart::Mods,
        Some(Take::All),
    )
    .unwrap();
    assert_eq!(mods(&c), all(false, false));
    let before = rows(&c).space.adds;
    c.copy();
    assert_eq!(on_card(&c), ["roms/snes/Quest (USA).sfc"]);
    undo(&mut c);

    tick(&mut c, ES, true);
    assert_eq!(mods(&c), all(true, false));
    assert!(rows(&c).space.adds > before);
    assert_eq!(row(&c).brings.mods, 1);
    let report = c.copy();
    assert_eq!((report.done.len(), report.failed.len()), (1, 0));
    assert_eq!(
        on_card(&c),
        ["roms/snes/Quest (USA).ips", "roms/snes/Quest (USA).sfc"]
    );
    let copied = std::fs::read(c.card().join("roms/snes/Quest (USA).ips")).unwrap();
    assert_eq!(copied, ips());
}

/// The game was there from the first day, with another name.
#[test]
fn a_game_that_is_there_gets_one_with_the_name_it_has_there() {
    let there = [("roms/snes/Mi juego.sfc", noise(4096))];
    let mut c = Copying::new(&borrowed(&two()), &there);
    take_all(&mut c.p.f.db, &c.d.id.clone(), false).unwrap();
    assert_eq!((row(&c).goes, row(&c).will), (Goes::AsIs, Will::Nothing));
    let before = bytes(&c);
    tick(&mut c, ES, true);
    let r = row(&c);
    assert_eq!(
        (r.goes, r.will, r.missing.len()),
        (Goes::AsIs, Will::Complete, 1)
    );
    assert_eq!(rows(&c).space.games, 1);
    c.copy();
    assert_eq!(
        on_card(&c),
        ["roms/snes/Mi juego.ips", "roms/snes/Mi juego.sfc"]
    );
    // It is known to be there, and nothing is left to do.
    assert_eq!(row(&c).will, Will::Nothing);
    assert!(c.plan().is_empty());
    let said = mods(&c);
    assert_eq!(said[1], (ES.into(), true, Fit::Goes, Some(true)));
    assert_eq!(said[0].2, Fit::OtherThere, "{said:?}");
    undo(&mut c);
    assert_eq!(bytes(&c), before);
    assert_eq!(row(&c).will, Will::Complete);
}

/// Removed there by hand, it is not said to be there.
#[test]
fn one_that_was_removed_there_is_seen() {
    let there = [("roms/snes/Quest.sfc", noise(4096))];
    let mut c = Copying::new(&borrowed(&two()), &there);
    tick(&mut c, ES, true);
    c.copy();
    std::fs::remove_file(c.card().join("roms/snes/Quest.ips")).unwrap();
    let d = c.d.clone();
    c.p.gather(&d, Again::Changed);
    // It is how the original comes back: it is not copied again by itself.
    assert_eq!((mods(&c)[1].1, mods(&c)[1].3), (false, Some(false)));
    assert_eq!(row(&c).will, Will::Nothing);
    assert!(c.plan().games.is_empty());
    tick(&mut c, ES, true);
    c.copy();
    assert_eq!(on_card(&c), ["roms/snes/Quest.ips", "roms/snes/Quest.sfc"]);
}

/// Both have the same name on the card.
#[test]
fn of_two_patches_of_one_kind_the_one_that_is_there_is_known() {
    let there = [("roms/snes/Quest.sfc", noise(4096))];
    let mut hard = ips();
    hard[10] ^= 1;
    let files = own(&[(ES, ips()), ("Mods/Hard.ips", hard)]);
    let mut c = Copying::new(&borrowed(&files), &there);
    tick(&mut c, ES, true);
    c.copy();
    let now = mods(&c);
    let of = |rel: &str| now.iter().find(|m| m.0 == rel).unwrap();
    assert_eq!(of(ES).3, Some(true));
    let other = of("Mods/Hard.ips");
    assert_eq!((other.2.key(), other.3), ("other-there", Some(false)));
}

#[test]
fn a_patch_of_the_user_is_not_touched() {
    let there = [
        ("roms/snes/Quest.sfc", noise(4096)),
        ("roms/snes/Quest.ups", noise(30)),
    ];
    let mut c = Copying::new(&borrowed(&two()), &there);
    let before = bytes(&c);
    tick(&mut c, ES, true);
    let plan = c.plan();
    assert!(plan.games.is_empty());
    assert_eq!(plan.left[0].why.key(), "name-taken");
    assert_eq!(bytes(&c), before);
}

/// The very file, put there by hand, is the mod.
#[test]
fn one_that_is_there_already_is_not_copied() {
    let there = [
        ("roms/snes/Quest.sfc", noise(4096)),
        ("roms/snes/Quest.ips", ips()),
    ];
    let mut c = Copying::new(&borrowed(&two()), &there);
    tick(&mut c, ES, true);
    let plan = c.plan();
    assert!(plan.games.is_empty() && plan.left.is_empty(), "{plan:?}");
}

#[test]
fn only_one_patch_is_ticked() {
    let mut c = Copying::new(&borrowed(&two()), &[]);
    tick(&mut c, ES, true);
    tick(&mut c, EN, true);
    let ticked: Vec<bool> = mods(&c).iter().map(|m| m.1).collect();
    assert_eq!(ticked, [true, false]);
    tick(&mut c, EN, false);
    assert!(mods(&c).iter().all(|m| !m.1));
    assert!(!sheet(&c).own);
}

#[test]
fn a_chain_and_a_set_of_music_go_whole() {
    let mut pcm = b"MSU1".to_vec();
    pcm.extend([0; 60]);
    let more = [
        ("Mods/Hack.ips", ips()),
        ("Mods/Hack.ips1", ips()),
        ("Mods/Music/quest_msu.msu", noise(3)),
        ("Mods/Music/quest_msu-1.pcm", pcm.clone()),
        ("Mods/Music/quest_msu-2.pcm", pcm),
        ("Mods/Music/readme.txt", noise(9)),
    ];
    let mut c = Copying::new(&borrowed(&own(&more)), &[]);
    let rels: Vec<String> = mods(&c).into_iter().map(|m| m.0).collect();
    assert_eq!(rels, ["Mods/Hack.ips", "Mods/Music/quest_msu.msu"]);
    for rel in rels {
        tick(&mut c, &rel, true);
    }
    c.copy();
    assert_eq!(
        on_card(&c),
        [
            "roms/snes/Quest (USA)-1.pcm",
            "roms/snes/Quest (USA)-2.pcm",
            "roms/snes/Quest (USA).ips",
            "roms/snes/Quest (USA).ips1",
            "roms/snes/Quest (USA).msu",
            "roms/snes/Quest (USA).sfc",
        ]
    );
}

/// What each one that stays says.
#[test]
fn the_ones_without_a_place_say_why() {
    let more = [
        ("Mods/Other version.bps", bps(9999, 7)),
        ("Mods/HD/hires.txt", b"<ver>106\n<scale>2\n".to_vec()),
        ("Mods/HD/a.png", noise(20)),
        ("Mods/Spanish.ips", ips()),
        ("Mods/prod.keys", noise(5)),
    ];
    let c = Copying::new(&borrowed(&own(&more)), &[]);
    let said: Vec<(String, &str)> = (mods(&c).into_iter()).map(|m| (m.0, m.2.key())).collect();
    let said: Vec<(&str, &str)> = said.iter().map(|(r, k)| (&**r, *k)).collect();
    assert_eq!(
        said,
        [
            ("Mods/HD", "not-known"),
            ("Mods/Other version.bps", "other-rom"),
            ("Mods/Spanish.ips", "goes"),
        ]
    );
}

#[test]
fn a_packed_game_and_one_on_a_disc_get_none() {
    let packed = "snes/Quest/Quest.zip";
    let disc = "saturn/Disc/Disc.chd";
    let files = vec![
        (packed.to_string(), zip_of("Quest.sfc", &noise(4096))),
        (format!("snes/Quest/{ES}"), ips()),
        (disc.to_string(), noise(5000)),
        ("saturn/Disc/Mods/Fix.ips".to_string(), ips()),
    ];
    let c = Copying::new(&borrowed(&files), &[]);
    let ids = library_fx::ids(&c.p.f, &[packed, disc]);
    for (id, why) in ids.iter().zip(["in-archive", "not-on-discs"]) {
        let on = on_device(&c.p.f.db, &c.d.id, &c.p.offline, &base(&c), id).unwrap();
        assert_eq!((on.items.len(), on.items[0].item.fit.key()), (1, why));
    }
}

#[test]
fn a_location_that_is_away_offers_none() {
    let mut c = Copying::new(&borrowed(&two()), &[]);
    assert!(!sheet(&c).mods_away);
    tick(&mut c, ES, true);
    let root = c.p.f.root.clone();
    c.p.offline.insert(root);
    let on = sheet(&c);
    assert!(on.mods_away && on.items.is_empty());
    // It is still ticked, and is not said to be gone.
    assert!(on.gone.is_empty());
    assert!(!rows(&c).space.sure);
}

#[test]
fn a_tick_stays_when_all_is_answered() {
    let mut c = Copying::new(&borrowed(&two()), &[]);
    tick(&mut c, ES, true);
    let (device, game) = (c.d.id.clone(), id(&c));
    template::apply(&c.p.f.db, &device, "full", true).unwrap();
    assert!(mods(&c)[1].1);
    // It is no answer apart from the device's, that would go back to it.
    assert!(!sheet(&c).own);
    assert!(answers(&c.p.f.db, &device).unwrap().own.is_empty());
    forget_answers(&c.p.f.db, &device, &game).unwrap();
    assert!(mods(&c)[1].1);
    let answer = GameAnswer {
        parts: vec![(ChoicePart::Dlc, Take::No)],
        over_own: true,
        ..GameAnswer::default()
    };
    let games = [game];
    let none = Followed::default();
    let done = pick_games(&mut c.p.f.db, &device, &games, true, &answer, &none).unwrap();
    assert_eq!((done.games, done.kept_own), (1, 0));
    assert!(mods(&c)[1].1);
    pick_games(
        &mut c.p.f.db,
        &device,
        &games,
        false,
        &GameAnswer::default(),
        &none,
    )
    .unwrap();
    assert!(!mods(&c)[1].1);
}

/// Two locations or a card with another system folder: the library is read
/// and nothing of it changes.
#[test]
fn the_library_stays_as_it_was() {
    let mut c = Copying::new(&borrowed(&two()), &[]);
    let before = devices_fx::tree(&c.p.root());
    tick(&mut c, ES, true);
    c.copy();
    undo(&mut c);
    assert_eq!(devices_fx::tree(&c.p.root()), before);
    put(Path::new(&c.p.root()), "snes/Quest/Mods/New.ips", &ips(), T);
    assert_eq!(mods(&c).len(), 3);
}

/// DuckStation applies the one that is called like the sheet.
#[test]
fn a_disc_gets_its_patch_beside_the_sheet() {
    let cue = b"FILE \"Disc.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
    let files = vec![
        ("psx/Disc/Disc.cue".to_string(), cue.to_vec()),
        ("psx/Disc/Disc.bin".to_string(), noise(2352 * 4)),
        ("psx/Disc/Mods/Spanish.ppf".to_string(), ppf(3)),
    ];
    let mut c = Copying::new(&borrowed(&files), &[]);
    let game = library_fx::ids(&c.p.f, &["psx/Disc/Disc.cue"]).remove(0);
    let device = c.d.id.clone();
    let rel = "Mods/Spanish.ppf";
    set_item(&mut c.p.f.db, &device, &game, rel, Some(true)).unwrap();
    let plan = c.plan();
    let last = plan.games[0].files.last().unwrap();
    assert!(last.to.ends_with(".cue"), "{plan:?}");
    c.copy();
    let there = on_card(&c);
    let sheet = there.iter().find(|n| n.ends_with(".cue")).unwrap();
    assert!(there.contains(&sheet.replace(".cue", ".ppf")), "{there:?}");
    assert_eq!(there.len(), 3);
}

fn remove_there(c: &mut Copying, rel: &str) {
    std::fs::remove_file(c.card().join(rel)).unwrap();
    gather(c);
}

fn gather(c: &mut Copying) {
    let d = c.d.clone();
    c.p.gather(&d, Again::Changed);
}

fn hard() -> Vec<u8> {
    let mut hard = ips();
    hard[10] ^= 1;
    hard
}

/// The old one was removed there to make room for the new one.
#[test]
fn a_newer_patch_that_was_ticked_goes_when_the_old_one_is_removed() {
    let there = [("roms/snes/Quest.sfc", noise(4096))];
    for name in ["Mods/Spanish v2.ips", ES] {
        let mut c = Copying::new(&borrowed(&own(&[(ES, ips())])), &there);
        tick(&mut c, ES, true);
        c.copy();
        let folder = c.p.root().join("snes/Quest");
        std::fs::remove_file(folder.join(ES)).unwrap();
        std::fs::write(folder.join(name), hard()).unwrap();
        tick(&mut c, name, true);
        assert_eq!(c.plan().left[0].why.key(), "name-taken", "{name}");
        remove_there(&mut c, "roms/snes/Quest.ips");
        let now = mods(&c);
        assert_eq!(now, [(name.into(), true, Fit::Goes, Some(false))]);
        c.copy();
        let copied = std::fs::read(c.card().join("roms/snes/Quest.ips")).unwrap();
        assert_eq!(copied, hard(), "{name}");
        // And this one stays away too when it is removed.
        remove_there(&mut c, "roms/snes/Quest.ips");
        assert!(!mods(&c)[0].1 && c.plan().is_empty(), "{name}");
    }
}

/// Which patch it was cannot be seen until its location is back.
#[test]
fn a_patch_removed_with_the_location_away_is_settled_later() {
    let there = [("roms/snes/Quest.sfc", noise(4096))];
    let mut c = Copying::new(&borrowed(&two()), &there);
    tick(&mut c, ES, true);
    c.copy();
    let (root, away) = (c.p.root(), c.p.root().with_extension("away"));
    std::fs::rename(&root, &away).unwrap();
    remove_there(&mut c, "roms/snes/Quest.ips");
    let ticks = "SELECT COUNT(*) FROM device_item_rules WHERE take = 1";
    assert_eq!(c.count(ticks), 1);
    std::fs::rename(&away, &root).unwrap();
    gather(&mut c);
    assert_eq!(c.count(ticks), 0);
    assert!(c.plan().is_empty());
}

/// The card lists the accents apart from their letters, as macOS does with
/// FAT and exFAT.
#[cfg(target_os = "macos")]
#[test]
fn a_name_with_accents_is_the_same_however_the_card_lists_it() {
    const NFC: &str = "snes/A\u{f1}il/Pok\u{e9}mon A\u{f1}il.sfc";
    let es = NFC.replace("Pok\u{e9}mon A\u{f1}il.sfc", ES);
    let files = [(NFC, noise(4096)), (&*es, ips())];
    let mut c = Copying::new(&files, &[]);
    let game = library_fx::ids(&c.p.f, &[NFC]).remove(0);
    let device = c.d.id.clone();
    set_item(&mut c.p.f.db, &device, &game, ES, Some(true)).unwrap();
    c.copy();
    let dir = c.card().join("roms/snes");
    for ext in ["sfc", "ips"] {
        let from = dir.join(format!("Pok\u{e9}mon A\u{f1}il.{ext}"));
        std::fs::rename(from, dir.join(format!("Poke\u{301}mon An\u{303}il.{ext}"))).unwrap();
    }
    c.p.read(&c.d.clone());
    gather(&mut c);
    let listed = "SELECT COUNT(*) FROM device_games WHERE rel_path LIKE '%Poke\u{301}mon%'";
    assert_eq!(c.count(listed), 1);
    let on = on_device(&c.p.f.db, &device, &c.p.offline, &base(&c), &game).unwrap();
    assert_eq!(on.items[0].item.on_device, Some(true), "{on:?}");
    assert_eq!(on.will, Will::Nothing);
    undo(&mut c);
    assert!(on_card(&c).is_empty());
    // It was Coverly who removed it: it is still chosen.
    c.p.read(&c.d.clone());
    let r = rows(&c).rows.remove(0);
    assert_eq!((r.will, r.held_since), (Will::Copy, None));
    assert_eq!(c.count("SELECT COUNT(*) FROM device_left"), 0);
}

/// It stays as it is, and is not the game that the patch is for.
#[test]
fn a_game_that_stays_and_is_another_gets_none_and_says_so() {
    for relation in ["unsure", "other-version", "other-format"] {
        let there = [("roms/snes/Quest.sfc", noise(4096))];
        let mut c = Copying::new(&borrowed(&own(&[(ES, ips())])), &there);
        take_all(&mut c.p.f.db, &c.d.id.clone(), false).unwrap();
        assert_eq!(mods(&c)[0].2, Fit::Goes);
        let sql = format!("UPDATE device_games SET relation = '{relation}'");
        c.p.f.db.conn().execute(&sql, []).unwrap();
        let r = row(&c);
        assert_eq!((r.goes, r.status.as_str()), (Goes::AsIs, relation));
        assert_eq!(mods(&c)[0].2.key(), "not-same");
        tick(&mut c, ES, true);
        assert!(c.plan().is_empty());
        assert_eq!(mods(&c)[0].2, Fit::NotSame);
        // Chosen, it waits for a decision and says that.
        let (device, id) = (c.d.id.clone(), id(&c));
        let none = GameAnswer::default();
        pick_games(
            &mut c.p.f.db,
            &device,
            &[id],
            true,
            &none,
            &Followed::default(),
        )
        .unwrap();
        assert_eq!((row(&c).will, mods(&c)[0].2), (Will::Decide, Fit::Goes));
    }
}
