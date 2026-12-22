//! Sizes per part (storage spec S2–S6): what each game takes, split into
//! its parts, measured from metadata while the location is scanned.

mod library_fx;

use std::collections::BTreeMap;
use std::path::Path;

use coverly_core::library::sizes::{Part, PartSize};
use coverly_core::library::snapshot::{self, ScannedRoot};
use coverly_core::profiles::builtin_profiles;
use coverly_core::scan::ScanOptions;
use coverly_core::systems::SystemDb;
use library_fx::{fx, ids, Fx};

fn write(root: &Path, rel: &str, bytes: usize) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, vec![b'x'; bytes]).unwrap();
}

fn scan(f: &Fx) -> ScannedRoot {
    let layout = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap();
    snapshot::scan_root(
        &f.card.join("R"),
        &layout,
        &SystemDb::builtin(),
        &ScanOptions::default(),
    )
}

fn rescan(f: &mut Fx, now: i64) {
    let scanned = scan(f);
    snapshot::sync(&mut f.db, &f.root, &scanned, now).unwrap();
}

/// `(bytes, files, shared)` of each part of the game at `rel`.
fn parts(f: &Fx, rel: &str) -> BTreeMap<Part, (u64, u32, u64)> {
    let id = ids(f, &[rel]).remove(0);
    f.db.game_parts(&id)
        .unwrap()
        .into_iter()
        .map(
            |PartSize {
                 part,
                 bytes,
                 files,
                 shared,
             }| (part, (bytes, files, shared)),
        )
        .collect()
}

#[test]
fn folder_game_splits_every_part() {
    let mut f = fx();
    let r = f.card.join("R");
    for (rel, n) in [
        ("switch/G/G.nsp", 100),
        ("switch/G/Updates/G [v65536].nsp", 20),
        ("switch/G/DLC/G DLC.nsp", 10),
        ("switch/G/Mods/m.txt", 5),
        ("switch/G/Cheats/c.txt", 3),
        ("switch/G/Extras/e.pdf", 7),
        ("switch/G/Saves/s.bin", 9),
        ("switch/G/title.tik", 2),
    ] {
        write(&r, rel, n);
    }
    rescan(&mut f, 1);
    let p = parts(&f, "switch/G/G.nsp");
    assert_eq!(
        p[&Part::Base],
        (102, 2, 0),
        "the ROM and its licence by size"
    );
    assert_eq!(p[&Part::Updates], (20, 1, 0));
    assert_eq!(p[&Part::Dlc], (10, 1, 0));
    assert_eq!(p[&Part::Mods], (5, 1, 0));
    assert_eq!(p[&Part::Cheats], (3, 1, 0));
    assert_eq!(p[&Part::Extras], (7, 1, 0));
    // Saves come with block 5: no part holds their nine bytes.
    let total: u64 = p.values().map(|v| v.0).sum();
    assert_eq!(total, 147);
}

/// A game that is a folder (a PS3 disc folder) counts its own `Updates/`
/// as updates, not as the game.
#[test]
fn folder_kind_game_does_not_count_updates_as_base() {
    let mut f = fx();
    let r = f.card.join("R");
    let rel = "PS3/Demons Souls [BLUS30443]";
    coverly_core::consoles::testing::ps3_jb(&r.join(rel), "BLUS30443", "DG");
    rescan(&mut f, 1);
    let alone = parts(&f, rel)[&Part::Base];
    assert!(alone.0 > 0);
    write(&r, &format!("{rel}/Updates/BLUS30443 v1.04.pkg"), 1000);
    write(&r, &format!("{rel}/Saves/s.bin"), 9);
    rescan(&mut f, 2);
    let p = parts(&f, rel);
    assert_eq!(p[&Part::Base], alone);
    assert_eq!(p[&Part::Updates], (1000, 1, 0));
    assert_eq!(p.values().map(|v| v.0).sum::<u64>(), alone.0 + 1000);
}

#[test]
fn demo_is_its_own_row_and_knows_its_full_game() {
    let mut f = fx();
    let r = f.card.join("R");
    write(&r, "snes/Aurora.sfc", 50);
    write(&r, "snes/Aurora (Demo).sfc", 8);
    rescan(&mut f, 1);
    assert_eq!(parts(&f, "snes/Aurora.sfc")[&Part::Base], (50, 1, 0));
    let demo = parts(&f, "snes/Aurora (Demo).sfc");
    assert_eq!(demo.keys().collect::<Vec<_>>(), [&Part::Demo]);
    assert_eq!(demo[&Part::Demo], (8, 1, 0));
    let of: Option<String> =
        f.db.conn()
            .query_row(
                "SELECT demo_of FROM games WHERE rel_path = 'snes/Aurora (Demo).sfc'",
                [],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(of, Some(ids(&f, &["snes/Aurora.sfc"]).remove(0)));
}

/// Two games of one name (another extension) use one picture: both show
/// it, the total counts it once.
#[test]
fn art_of_two_games_counts_shared_once() {
    let mut f = fx();
    let r = f.card.join("R");
    write(&r, "snes/Twin.sfc", 10);
    write(&r, "snes/Twin.smc", 10);
    write(&r, "snes/.media/Twin.png", 6);
    rescan(&mut f, 1);
    let a = parts(&f, "snes/Twin.sfc")[&Part::Art];
    let b = parts(&f, "snes/Twin.smc")[&Part::Art];
    assert_eq!(a, (6, 1, 0));
    assert_eq!(b, (6, 1, 6), "every byte is the first game's already");
}

#[cfg(unix)]
#[test]
fn hard_link_counts_once_in_totals() {
    let mut f = fx();
    let r = f.card.join("R");
    write(&r, "snes/A.sfc", 50);
    std::fs::hard_link(r.join("snes/A.sfc"), r.join("snes/B.sfc")).unwrap();
    rescan(&mut f, 1);
    assert_eq!(parts(&f, "snes/A.sfc")[&Part::Base], (50, 1, 0));
    assert_eq!(parts(&f, "snes/B.sfc")[&Part::Base], (50, 1, 50));
    let keys: i64 =
        f.db.conn()
            .query_row(
                "SELECT count(DISTINCT link_key) FROM files WHERE link_key IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(keys, 1);
}

#[test]
fn sync_without_sizes_keeps_parts_and_rescan_replaces_them() {
    let mut f = fx();
    let r = f.card.join("R");
    write(&r, "snes/A.sfc", 50);
    rescan(&mut f, 1);
    let mut plain = scan(&f);
    plain.sizes = Default::default();
    snapshot::sync(&mut f.db, &f.root, &plain, 2).unwrap();
    assert_eq!(parts(&f, "snes/A.sfc")[&Part::Base], (50, 1, 0));
    write(&r, "snes/A.sfc", 70);
    rescan(&mut f, 3);
    assert_eq!(parts(&f, "snes/A.sfc")[&Part::Base], (70, 1, 0));
}

#[test]
fn appledouble_files_never_count() {
    let mut f = fx();
    let r = f.card.join("R");
    write(&r, "switch/G/G.nsp", 100);
    write(&r, "switch/G/Extras/e.pdf", 7);
    write(&r, "switch/G/Extras/._e.pdf", 4096);
    write(&r, "switch/G/._title.tik", 4096);
    rescan(&mut f, 1);
    let p = parts(&f, "switch/G/G.nsp");
    assert_eq!(p[&Part::Base], (100, 1, 0));
    assert_eq!(p[&Part::Extras], (7, 1, 0));
}
