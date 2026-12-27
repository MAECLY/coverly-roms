//! The space that what goes on a device takes (devices spec V25, V27).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use coverly_core::cache::Cache;
use coverly_core::devices::choice::{set_rule, take_all, ChoicePart, GameAnswer, Take};
use coverly_core::devices::draft::on_device;
use coverly_core::devices::space::{Space, Versions};
use coverly_core::devices::store::DevicePatch;
use coverly_core::devices::view::{device_rows, DeviceRow, RowsQuery, Will};
use coverly_core::devices::Device;
use coverly_core::library::ForbiddenDirs;
use coverly_core::organize::{
    apply_organize, plan_organize, ApplyEnv, MetaProbe, OrganizeAction, OrganizeEnv,
    OrganizeOptions, TransferMode, SPACE_RESERVE,
};
use coverly_core::profiles::builtin_profiles;
use coverly_core::settings::Settings;
use coverly_core::systems::SystemDb;
use coverly_core::write::trash::FakeTrash;
use devices_fx::{noise, put, T};
use pair::{all, pick_games, Pair};

const BLOCK: u64 = 4096;

struct NoCloud;

impl MetaProbe for NoCloud {
    fn cloud_only(&self, _: &Path, _: &std::fs::Metadata) -> bool {
        false
    }
}

/// The card of a library with `files`, empty, with blocks of [`BLOCK`].
fn card(files: &[(&str, &[u8])]) -> (Pair, Device) {
    let mut p = Pair::new(files);
    let d = p.compared("console");
    blocks(&p, Some(BLOCK));
    take_all(&mut p.f.db, &d.id, true).unwrap();
    (p, d)
}

fn set(p: &Pair, what: &str) {
    let sql = format!("UPDATE device_storages SET {what}");
    p.f.db.conn().execute(&sql, []).unwrap();
}

fn blocks(p: &Pair, of: Option<u64>) {
    match of {
        Some(n) => set(p, &format!("cluster = {n}")),
        None => set(p, "cluster = NULL"),
    }
}

fn space(p: &Pair, d: &Device) -> Space {
    p.rows(d).space
}

fn copied(rows: &[DeviceRow]) -> Vec<&str> {
    (rows.iter().filter(|r| r.will == Will::Copy))
        .map(|r| &*r.library.as_ref().unwrap().rel_path)
        .collect()
}

/// What the files and folders below `dir` take on its disk.
fn used(dir: &Path) -> u64 {
    let mut sum = 0;
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let meta = e.metadata().unwrap();
        sum += match meta.is_dir() {
            true => BLOCK + used(&e.path()),
            false => meta.len().div_ceil(BLOCK) * BLOCK,
        };
    }
    sum
}

/// Against another part of Coverly that really copies: Organizar.
#[test]
fn the_figure_matches_a_real_copy() {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..240usize {
        let folder = ["gba", "snes", "nes"][i % 3];
        let ext = ["gba", "sfc", "nes"][i % 3];
        files.push((format!("{folder}/Game {i}.{ext}"), noise(1 + i * i * 9)));
    }
    for i in 0..30usize {
        let dir = format!("psx/Disc {i}");
        let cue =
            format!("FILE \"Disc {i}.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n");
        files.push((format!("{dir}/Disc {i}.cue"), cue.into_bytes()));
        files.push((format!("{dir}/Disc {i}.bin"), noise(300_000 + i * 7001)));
    }
    for i in 0..30usize {
        let dir = format!("switch/Title {i}");
        let id = format!("01000000000{:02X}", 16 + i);
        files.push((
            format!("{dir}/Title {i} [{id}000][v0].nsp"),
            noise(200_000 + i * 900),
        ));
        files.push((
            format!("{dir}/Updates/Title {i} [{id}800][v65536].nsp"),
            noise(100_000 + i),
        ));
        files.push((
            format!("{dir}/DLC/Title {i} More [{id}001][v0].nsp"),
            noise(3000 + i),
        ));
    }
    let own: Vec<(&str, &[u8])> = files.iter().map(|(r, b)| (&**r, &**b)).collect();
    let (p, d) = card(&own);
    let said = space(&p, &d);
    assert_eq!(said.games, 300);

    let target = p.path("copied");
    std::fs::create_dir_all(&target).unwrap();
    let (db, profiles) = (SystemDb::builtin(), builtin_profiles());
    let cache = Cache::in_memory().unwrap();
    let env = OrganizeEnv {
        db: &db,
        profiles: &profiles,
        cache: &cache,
        dats: None,
        probe: &NoCloud,
        online: None,
        titles: None,
        now: SystemTime::now(),
    };
    let opts = OrganizeOptions {
        layout: "batocera".into(),
        target: Some(target.clone()),
        mode: Some(TransferMode::Copy),
        descend_sorted: true,
        game_folders: Some(true),
        recent_secs: 0,
        ..OrganizeOptions::default()
    };
    let cancel = AtomicBool::new(false);
    let mut plan = plan_organize(&p.root(), &opts, &env, &|_| {}, &cancel).unwrap();
    // Made-up games are in no catalogue: the user says yes to each one.
    for item in &mut plan.items {
        if item.action == OrganizeAction::Review {
            item.action = OrganizeAction::Auto;
        }
    }
    let data = p.path("data");
    apply_organize(
        &plan,
        &ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: &data,
            progress: &|_| {},
            cancel: &cancel,
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        },
    )
    .unwrap();
    let real = used(&target);
    let off = said.adds.abs_diff(real) as f64 / real as f64;
    println!(
        "said {} and it took {real}: {:.3} %",
        said.adds,
        off * 100.0
    );
    assert!(off < 0.01);
    assert_eq!(said.need, said.adds + SPACE_RESERVE + 126 * BLOCK);
}

#[test]
fn thousands_of_small_files_count_whole_blocks() {
    let files: Vec<(String, Vec<u8>)> = (0..2000usize)
        .map(|i| (format!("nes/Small {i}.nes"), noise(20 + i % 7)))
        .collect();
    let own: Vec<(&str, &[u8])> = files.iter().map(|(r, b)| (&**r, &**b)).collect();
    let (p, d) = card(&own);
    // And the folder of its system.
    assert_eq!(space(&p, &d).adds, 2001 * BLOCK);
    blocks(&p, None);
    let said = space(&p, &d);
    assert_eq!((said.adds, said.sure), (2001 * 128 * 1024, false));
}

/// Another location of the library, with `files`.
fn second(p: &mut Pair, files: &[(&str, &[u8])]) -> String {
    let dir = p.f.card.join("Two");
    for (rel, body) in files {
        put(&dir, rel, body, T);
    }
    let root = (p.f.db)
        .add_root(&dir, &ForbiddenDirs::default(), &p.f.fake)
        .unwrap();
    let (first, folder) = (p.f.root.clone(), p.f.card.join("R"));
    let away = p.f.card.join("Away");
    std::fs::rename(&folder, &away).unwrap();
    std::fs::rename(&dir, &folder).unwrap();
    p.f.root = root.id.clone();
    library_fx::rescan(&mut p.f, 3);
    p.f.root = first;
    std::fs::rename(&folder, &dir).unwrap();
    std::fs::rename(&away, &folder).unwrap();
    root.id
}

#[test]
fn a_game_in_two_locations_goes_once() {
    let body = noise(5000);
    let (mut p, d) = card(&[("gba/A.gba", &body)]);
    let two = second(&mut p, &[("gba/A.gba", &body), ("gba/B.gba", &noise(100))]);
    let rows = p.rows(&d);
    assert_eq!((rows.total, rows.to_copy, rows.space.games), (3, 2, 2));
    // From the one that is connected.
    let root = p.f.root.clone();
    p.offline.insert(root);
    let from = |p: &Pair| -> bool {
        let rows = p.rows(&d).rows;
        let mut it = rows
            .iter()
            .filter(|r| r.will == Will::Copy && r.library_offline);
        it.next().is_some()
    };
    assert!(!from(&p));
    p.offline = [two].into();
    assert!(from(&p) && p.rows(&d).to_copy == 2);
    // When it is on the card, the other copy has nothing to do.
    put(&p.path("console"), "roms/gba/A.gba", &body, T);
    p.read(&d);
    p.gather(&d, coverly_core::devices::gather::Again::Changed);
    let rows = p.rows(&d);
    assert_eq!(copied(&rows.rows), ["gba/B.gba"]);
    let other = rows.rows.iter().find(|r| r.instead.is_some()).unwrap();
    assert_eq!(
        (other.will, other.instead.as_deref()),
        (Will::Nothing, Some("A"))
    );
}

#[test]
fn the_chosen_version_goes_and_the_newest_without_one() {
    let (a, b) = ("snes/Star (USA).sfc", "snes/Star (USA) (Rev 1).sfc");
    let (mut p, d) = card(&[(a, &noise(500)), (b, &noise(501))]);
    assert_eq!(copied(&p.rows(&d).rows), [b]);
    let mut settings = Settings::default();
    let root = p.root();
    settings.set_revision_default(&root, "snes:star (usa)", a);
    let roots = [(&*p.f.root, &*root)];
    let q = RowsQuery {
        versions: Versions::of(&settings, roots.into_iter()),
        ..all()
    };
    assert_eq!(copied(&p.page(&d, &q).rows), [a]);
    // The only one that was chosen goes, whichever it is.
    take_all(&mut p.f.db, &d.id, false).unwrap();
    let ids = library_fx::ids(&p.f, &[a, b]);
    let none = GameAnswer::default();
    pick_games(&mut p.f.db, &d.id, &ids[..1], true, &none).unwrap();
    assert_eq!(copied(&p.rows(&d).rows), [a]);
    // The other is there: changing it is not done by itself.
    put(&p.path("console"), &format!("roms/{b}"), &noise(501), T);
    p.read(&d);
    p.gather(&d, coverly_core::devices::gather::Again::Changed);
    let rows = p.rows(&d).rows;
    let row = rows
        .iter()
        .find(|r| r.library.as_ref().unwrap().id == ids[0]);
    let row = row.unwrap();
    assert_eq!(
        (row.will, row.instead.as_deref()),
        (Will::Decide, Some("Star (USA) (Rev 1)"))
    );
    // Its sheet says it too.
    let base = RowsQuery::default();
    let on = on_device(&p.f.db, &d.id, &p.offline, &base, &ids[0]).unwrap();
    assert_eq!(on.instead.as_deref(), Some("Star (USA) (Rev 1)"));
}

/// Every game of it is taken.
fn all_taken(files: &[(&str, &[u8])]) -> Vec<String> {
    let (p, d) = card(files);
    let rows = p.rows(&d);
    let mut out: Vec<String> = copied(&rows.rows).iter().map(|s| s.to_string()).collect();
    out.sort();
    out
}

#[test]
fn a_bad_dump_never_goes_before_a_good_one() {
    let (good, bad) = ("snes/Star (USA).sfc", "snes/Star (USA) [b1].sfc");
    let (a, b, c) = (noise(500), noise(501), noise(502));
    assert_eq!(all_taken(&[(good, &a), (bad, &b)]), [good]);
    let over = "snes/Star (USA) [o1].sfc";
    assert_eq!(all_taken(&[(over, &a), (bad, &b)]), [over]);
    // Not for being a later revision either.
    let later = "snes/Star (USA) (Rev 1) [b1].sfc";
    assert_eq!(all_taken(&[(good, &a), (later, &c)]), [good]);
}

#[test]
fn other_languages_are_another_game() {
    let (fr, es) = (
        "snes/Moon (Europe) (En,Fr,De).sfc",
        "snes/Moon (Europe) (Es,It).sfc",
    );
    let (a, b, c) = (noise(600), noise(601), noise(602));
    assert_eq!(all_taken(&[(fr, &a), (es, &b)]), [fr, es]);
    let later = "snes/Moon (Europe) (Es,It) (Rev 1).sfc";
    assert_eq!(all_taken(&[(fr, &a), (es, &b), (later, &c)]), [fr, later]);
}

#[test]
fn an_update_without_its_game_has_its_size_and_its_emulator() {
    let up = "switch/Game/Updates/Game [0100000000010800][v65536].nsp";
    let (mut p, d) = card(&[(up, &noise(900_000)), ("gba/A.gba", &noise(500))]);
    let id = library_fx::ids(&p.f, &[up]);
    pick_games(&mut p.f.db, &d.id, &id, true, &GameAnswer::default()).unwrap();
    let with = space(&p, &d);
    assert!(with.adds > 900_000 && with.sure);
    // Without an emulator nobody knows where it goes.
    let patch = DevicePatch {
        profile_id: Some("muos".into()),
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
    assert!(space(&p, &d).adds < 900_000);
}

#[test]
fn what_was_not_compared_yet_counts_and_is_not_sure() {
    let mut p = Pair::new(&[("gba/A.gba", &noise(500)), ("gba/B.gba", &noise(5000))]);
    put(&p.path("console"), "roms/gba/A.gba", &noise(500), T);
    // Read, and not one file opened.
    let d = p.add("console");
    p.read(&d);
    blocks(&p, Some(BLOCK));
    let ids = library_fx::ids(&p.f, &["gba/B.gba"]);
    pick_games(&mut p.f.db, &d.id, &ids, true, &GameAnswer::default()).unwrap();
    let rows = p.rows(&d);
    assert_eq!(copied(&rows.rows), ["gba/B.gba"]);
    assert_eq!((rows.space.games, rows.space.sure), (1, false));
    assert!(rows.space.adds >= 5000);
    p.gather(&d, coverly_core::devices::gather::Again::Changed);
    let after = space(&p, &d);
    assert_eq!((after.games, after.sure), (1, true));
}

/// A console gets the disc, whose size the library does not know yet: the
/// one of the archive is not given for it.
#[test]
fn the_size_of_a_disc_in_an_archive_is_about() {
    let body = devices_fx::zip_of("A.iso", &vec![0; 2048 * 1000]);
    assert!(body.len() < 100_000);
    let (p, d) = card(&[("ps2/A.zip", &body)]);
    let said = space(&p, &d);
    assert_eq!((said.games, said.sure), (1, false));
}

/// What is known of the archives of a card is not looked at again.
#[test]
fn an_archive_of_a_card_that_did_not_change_is_not_opened_again() {
    let body = devices_fx::zip_of("A.iso", &noise(4096));
    let mut p = Pair::new(&[("ps2/B.iso", &noise(2048))]);
    put(&p.path("console"), "roms/ps2/A.zip", &body, T);
    for n in 1..9 {
        let rel = format!("roms/ps2/Other {n}.iso");
        put(&p.path("console"), &rel, &noise(4096 + n), T);
    }
    let d = p.compared("console");
    let there = |p: &Pair| {
        let mut rows = p.rows(&d).rows.into_iter().filter_map(|r| r.device);
        rows.any(|g| g.rel_path.ends_with("A.zip"))
    };
    assert!(there(&p));
    // The same size and date, and nothing that opens.
    put(
        &p.path("console"),
        "roms/ps2/A.zip",
        &vec![7; body.len()],
        T,
    );
    p.read(&d);
    assert!(there(&p));
    put(
        &p.path("console"),
        "roms/ps2/A.zip",
        &vec![7; body.len()],
        T + 60,
    );
    p.read(&d);
    assert!(!there(&p));
}

#[test]
fn unknown_free_space_is_said() {
    let (p, d) = card(&[("gba/A.gba", &noise(5000))]);
    set(&p, "disk_free = NULL, disk_total = NULL");
    let said = space(&p, &d);
    assert_eq!((said.free, said.total, said.short_by), (None, None, 0));
}

fn covers(p: &Pair, files: u64, bytes: u64) {
    let sql = format!("INSERT INTO game_parts (game_id, part, bytes, files) SELECT id, 'art', {bytes}, {files} FROM games");
    p.f.db.conn().execute("DELETE FROM game_parts", []).unwrap();
    p.f.db.conn().execute(&sql, []).unwrap();
}

#[test]
fn an_unknown_place_of_art_takes_nothing() {
    let (mut p, d) = card(&[("gba/A.gba", &noise(5000))]);
    covers(&p, 1, 90_000);
    set(&p, "art_place = 'card'");
    assert_eq!(space(&p, &d).art, 22 * BLOCK);
    // A video of the library is no cover.
    covers(&p, 1, 90_000_000);
    assert_eq!(space(&p, &d).art, 512 * 1024);
    for place in ["'internal'", "'unknown'", "NULL"] {
        set(&p, &format!("art_place = {place}"));
        assert_eq!(space(&p, &d).art, 0, "{place}");
    }
    set(&p, "art_place = 'card'");
    set_rule(&mut p.f.db, &d.id, None, &ChoicePart::Art, Some(Take::No)).unwrap();
    assert_eq!(space(&p, &d).art, 0);
}

#[test]
fn it_says_how_much_is_missing_and_what_takes_the_most() {
    let (p, d) = card(&[
        ("gba/A.gba", &noise(5000)),
        ("snes/B.sfc", &noise(90_000)),
        ("nes/C.nes", &noise(10)),
        ("nds/D.nds", &noise(20_000)),
    ]);
    set(&p, "disk_free = 1000000");
    let said = space(&p, &d);
    assert_eq!(said.short_by, said.need - 1_000_000);
    let names: Vec<&str> = said.systems.iter().map(|(s, _)| &**s).collect();
    assert_eq!(names, ["snes", "nds", "gba", "nes"]);
    set(&p, "disk_free = 999000000");
    assert_eq!(space(&p, &d).short_by, 0);
}

#[test]
fn a_disc_shared_by_two_playlists_counts_once() {
    let disc = noise(1_000_000);
    let (p, d) = card(&[
        ("psx/Set/One.m3u", b"Disc.chd\n"),
        ("psx/Set/Two.m3u", b"Disc.chd\nDisc.chd\n"),
        ("psx/Set/Disc.chd", &disc),
    ]);
    let rows = p.rows(&d);
    assert_eq!(rows.to_copy, 2, "{:#?}", rows.rows);
    let one = 1_000_000u64.div_ceil(BLOCK) * BLOCK;
    assert!(rows.space.adds >= one && rows.space.adds < one + 10 * BLOCK);
}

#[test]
fn a_game_in_a_disk_that_is_away_counts() {
    let (mut p, d) = card(&[("gba/A.gba", &noise(5000))]);
    let before = space(&p, &d);
    let root = p.f.root.clone();
    p.offline.insert(root);
    let rows = device_rows(&p.f.db, &d.id, &p.offline, &all()).unwrap();
    assert_eq!(rows.space, before);
    assert!(rows.rows[0].library_offline && rows.rows[0].will == Will::Copy);
}
