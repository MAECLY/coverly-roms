//! Variant labels (tanda C spec C5, C6): from names, the DAT and the
//! ScreenScraper flags; the person's correction wins and reverts.

mod library_fx;

use std::collections::BTreeSet;

use coverly_core::library::snapshot::GameKind;
use coverly_core::library::variants::{
    resolve_variants, scan_variants, variants_of_name, Variant, VariantSource,
};
use library_fx::{fx, game, game_kind, ids, sync};

fn keys(set: &BTreeSet<Variant>) -> Vec<&'static str> {
    set.iter().map(|v| v.as_str()).collect()
}

#[test]
fn name_rules() {
    let cases: [(&str, &[&str]); 18] = [
        ("Game (USA) (Beta)", &["beta"]),
        ("Game (USA) (Beta 2)", &["beta"]),
        ("Game (Japan) (Proto)", &["prototype"]),
        ("Game (Europe) (Demo)", &["demo"]),
        ("Game (USA) (Sample)", &["demo"]),
        ("Game (USA) (Kiosk)", &["demo"]),
        ("Game (Japan) (Translated En)", &["translation"]),
        ("Game (USA) (Hack)", &["hack"]),
        ("Game (USA) (Unl)", &["unlicensed"]),
        ("Game (Asia) (Pirate)", &["unlicensed"]),
        ("[BIOS] PlayStation (USA) (v3.0)", &["not-game"]),
        ("Foo (Program)", &["not-game"]),
        ("Foo (Test Program)", &["not-game"]),
        ("Foo (Application)", &["not-game"]),
        ("Foo (Enhancement Chip)", &["not-game"]),
        ("Foo (USA) [f1]", &[]),
        ("Foo (Rev 1)", &[]),
        ("Foo (USA) (Beta) (Hack)", &["beta", "hack"]),
    ];
    for (name, want) in cases {
        assert_eq!(keys(&variants_of_name(name)), want.to_vec(), "{name}");
    }
    // The name of a retail game that ends in a non-group «Hack» word is retail.
    assert!(variants_of_name(".hack Infection (USA)").is_empty());
}

#[test]
fn scan_adds_demo_kind() {
    assert_eq!(
        keys(&scan_variants("GBA/Foo (USA).gba", "demo")),
        vec!["demo"]
    );
    assert!(scan_variants("GBA/Foo (USA).gba", "base").is_empty());
    assert_eq!(
        keys(&scan_variants("PS3/Foo (Beta)", "folder")),
        vec!["beta"]
    );
}

#[test]
fn wire_names_roundtrip() {
    for v in Variant::ALL {
        assert_eq!(Variant::parse(v.as_str()), Some(v));
        assert_eq!(
            serde_json::to_value(v).unwrap(),
            serde_json::json!(v.as_str())
        );
    }
    assert_eq!(Variant::parse("Hack"), None);
}

#[test]
fn resolution_order() {
    let scan: BTreeSet<Variant> = [Variant::Hack].into();
    let ss = (VariantSource::Screenscraper, vec![Variant::Translation]);
    let ni = (VariantSource::Nointro, vec![Variant::Beta]);
    let user = (VariantSource::User, vec![]);
    assert_eq!(
        resolve_variants(&[], &scan),
        (vec![Variant::Hack], VariantSource::Scan)
    );
    assert_eq!(
        resolve_variants(std::slice::from_ref(&ss), &scan),
        (vec![Variant::Translation], VariantSource::Screenscraper)
    );
    assert_eq!(
        resolve_variants(&[ss.clone(), ni.clone()], &scan),
        (vec![Variant::Beta], VariantSource::Nointro)
    );
    // An empty ScreenScraper answer is no opinion: the scan's labels stay.
    let beta: BTreeSet<Variant> = [Variant::Beta].into();
    let ss_empty = (VariantSource::Screenscraper, vec![]);
    assert_eq!(
        resolve_variants(std::slice::from_ref(&ss_empty), &beta),
        (vec![Variant::Beta], VariantSource::Scan)
    );
    // An empty DAT list is a matched clean dump and still wins.
    let ni_empty = (VariantSource::Nointro, vec![]);
    assert_eq!(
        resolve_variants(&[ss_empty, ni_empty], &beta),
        (vec![], VariantSource::Nointro)
    );
    // The person's empty list is «none by choice» and wins whole.
    assert_eq!(
        resolve_variants(&[ss, ni, user], &scan),
        (vec![], VariantSource::User)
    );
}

#[test]
fn refresh_never_touches_user() {
    let mut f = fx();
    sync(&mut f, vec![game("snes", "SFC/Foo (Hack).sfc", 1, 1)], 10);
    let g = ids(&f, &["SFC/Foo (Hack).sfc"]).remove(0);
    let (v, s, _) = f.db.game_variants(&g).unwrap();
    assert_eq!((v, s), (vec![Variant::Hack], VariantSource::Scan));
    f.db.set_user_variants(&g, &[Variant::Translation], &f.fake, 2)
        .unwrap();
    f.db.replace_source_variants(&g, VariantSource::Nointro, &[Variant::Beta], 3)
        .unwrap();
    let (v, s, others) = f.db.game_variants(&g).unwrap();
    assert_eq!((v, s), (vec![Variant::Translation], VariantSource::User));
    assert_eq!(others.len(), 3);
    // The person's and the scan rows cannot be written as a source.
    assert!(f
        .db
        .replace_source_variants(&g, VariantSource::User, &[], 4)
        .is_err());
}

#[test]
fn revert_returns_to_source() {
    let mut f = fx();
    sync(
        &mut f,
        vec![game_kind("gba", "GBA/Bar.gba", 1, 1, GameKind::Demo)],
        10,
    );
    let g = ids(&f, &["GBA/Bar.gba"]).remove(0);
    f.db.set_user_variants(&g, &[], &f.fake, 2).unwrap();
    assert_eq!(f.db.game_variants(&g).unwrap().0, Vec::<Variant>::new());
    f.db.revert_user_variants(&g, &f.fake).unwrap();
    let (v, s, _) = f.db.game_variants(&g).unwrap();
    assert_eq!((v, s), (vec![Variant::Demo], VariantSource::Scan));
}

#[test]
fn offline_edit_refused() {
    let mut f = fx();
    sync(&mut f, vec![game("snes", "SFC/a.sfc", 1, 1)], 10);
    let g = ids(&f, &["SFC/a.sfc"]).remove(0);
    f.fake.unmount(&f.card);
    let e =
        f.db.set_user_variants(&g, &[Variant::Hack], &f.fake, 2)
            .unwrap_err();
    assert_eq!(e.code(), "location-offline");
    assert!(f.db.variant_rows(&g).unwrap().is_empty());
}

// ---- Sources: ScreenScraper flags, DAT BIOS, gather (Task 4) ----

use coverly_core::cache::Cache;
use coverly_core::cache::DatRow;
use coverly_core::identify::dat::DatGame;
use coverly_core::metadata::gather::{gather_offline, store_gathered, GameKeys};
use coverly_core::sources::screenscraper::{parse_sheet, SsSheet};
use coverly_core::systems::SystemDb;

fn ss_fixture() -> serde_json::Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/screenscraper/jeuinfos-flags.json"
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn ss_flags_parse() {
    let v = ss_fixture();
    let sheet = parse_sheet(&v["response"]["jeu"]).unwrap();
    assert_eq!(sheet.variants, vec!["translation", "hack", "not-game"]);
    // No flags at all → none.
    let bare = serde_json::json!({ "id": "1", "rom": { "beta": "0" } });
    assert!(parse_sheet(&bare).unwrap().variants.is_empty());
    let bools = serde_json::json!({ "id": "1", "notgame": true, "rom": { "beta": true, "unl": "1", "proto": "true" } });
    assert_eq!(
        parse_sheet(&bools).unwrap().variants,
        vec!["beta", "prototype", "unlicensed", "not-game"]
    );
}

#[test]
fn old_cached_sheet_reads() {
    let old = r#"{"game_id":"3","names":[],"synopsis":[],"publisher":null,"developer":null,
        "players":null,"note":null,"dates":[],"genres":[],"series":null,
        "classifications":[],"regions":[],"languages":[]}"#;
    let sheet: SsSheet = serde_json::from_str(old).unwrap();
    assert!(sheet.variants.is_empty());
}

fn dat_row(game: &str, crc: &str) -> DatRow {
    DatRow {
        game: game.into(),
        rom_name: format!("{game}.sfc"),
        size: Some(1),
        crc32: Some(crc.into()),
        md5: None,
        sha1: None,
        serial: None,
    }
}

fn dat_game(name: &str, crc: &str, bios: bool) -> DatGame {
    DatGame {
        name: name.into(),
        roms: vec![dat_row(name, crc)],
        cloneof: None,
        region: None,
        is_bios: bios,
        meta: Default::default(),
    }
}

fn snes_dat() -> String {
    let systems = SystemDb::builtin();
    coverly_core::identify::dat::dat_sources(systems.get("snes").unwrap()).remove(0)
}

#[test]
fn dat_bios_lookup() {
    let cache = Cache::in_memory().unwrap();
    cache
        .replace_dat_games(
            "x.dat",
            &[
                dat_game("Sufami Turbo (Japan)", "00000001", true),
                dat_game("Game (USA)", "00000002", false),
            ],
        )
        .unwrap();
    assert!(cache
        .dat_game_is_bios("x.dat", "Sufami Turbo (Japan)")
        .unwrap());
    assert!(!cache.dat_game_is_bios("x.dat", "Game (USA)").unwrap());
    assert!(!cache.dat_game_is_bios("x.dat", "Unknown").unwrap());
    assert!(!cache.dat_game_is_bios("y.dat", "Game (USA)").unwrap());
}

#[test]
fn gather_stores_nointro_variants() {
    let cache = Cache::in_memory().unwrap();
    cache
        .replace_dat_games(
            &snes_dat(),
            &[dat_game("Sufami Turbo (Japan)", "00000001", true)],
        )
        .unwrap();
    let systems = SystemDb::builtin();
    let mut f = fx();
    sync(
        &mut f,
        vec![
            game("snes", "SFC/x.sfc", 1, 1),
            game("snes", "SFC/y.sfc", 1, 1),
        ],
        10,
    );
    let g = ids(&f, &["SFC/x.sfc", "SFC/y.sfc"]);
    let beta = GameKeys {
        system_id: "snes".into(),
        canonical: Some("Foo (USA) (Beta)".into()),
        file_name: "x.sfc".into(),
        file_title: "x".into(),
        ..GameKeys::default()
    };
    let got = gather_offline(&beta, &systems, &cache, None, None, 20);
    store_gathered(&mut f.db, &g[0], &got, 20, false).unwrap();
    assert_eq!(
        f.db.variant_rows(&g[0]).unwrap(),
        vec![(VariantSource::Nointro, vec![Variant::Beta])]
    );
    let bios = GameKeys {
        system_id: "snes".into(),
        canonical: Some("Sufami Turbo (Japan)".into()),
        file_name: "y.sfc".into(),
        file_title: "y".into(),
        ..GameKeys::default()
    };
    let got = gather_offline(&bios, &systems, &cache, None, None, 20);
    store_gathered(&mut f.db, &g[1], &got, 20, false).unwrap();
    assert_eq!(f.db.game_variants(&g[1]).unwrap().0, vec![Variant::NotGame]);
}

#[test]
fn gather_without_canonical_writes_no_nointro_row() {
    let cache = Cache::in_memory().unwrap();
    let systems = SystemDb::builtin();
    let mut f = fx();
    sync(&mut f, vec![game("snes", "SFC/Foo (Hack).sfc", 1, 1)], 10);
    let g = ids(&f, &["SFC/Foo (Hack).sfc"]).remove(0);
    let keys = GameKeys {
        system_id: "snes".into(),
        canonical: None,
        file_name: "Foo (Hack).sfc".into(),
        file_title: "Foo".into(),
        ..GameKeys::default()
    };
    let got = gather_offline(&keys, &systems, &cache, None, None, 20);
    store_gathered(&mut f.db, &g, &got, 20, false).unwrap();
    assert!(f.db.variant_rows(&g).unwrap().is_empty());
    // The scan still labels it.
    assert_eq!(f.db.game_variants(&g).unwrap().0, vec![Variant::Hack]);
}
