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
