//! Collection membership without the app (tanda 3.3 spec K4–K6): what the
//! CLI lists for manual, smart and system collections.

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use common::write;
use coverly_core::library::collections::evaluate::{disk_art, members_of, EvalCtx};
use coverly_core::library::collections::{
    ArtFacts, CollectionKind, CollectionPatch, CollectionSort, GameFacts, NewCollection, SortDir,
    SortField, SystemKey,
};
use coverly_core::library::snapshot;
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::profiles::{builtin_profiles, Media};
use coverly_core::scan::ScanOptions;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    card: PathBuf,
    usb: PathBuf,
    db: LibraryDb,
    fake: FakeResolver,
    roots: Vec<String>,
}

fn fx() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    let card = base.join("Card");
    let usb = base.join("Usb");
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    fake.mount(&card, "uuid:CARD");
    fake.mount(&usb, "uuid:USB");
    let r = card.join("R");
    let u = usb.join("U");
    write(&r, "SFC/Chrono Trigger (USA).sfc", "chrono");
    write(&r, "SFC/.media/Chrono Trigger (USA).png", "png");
    write(&r, "SFC/Super Metroid (Japan).sfc", "metroid");
    write(&r, "GBA/Metroid Fusion (Europe).gba", "fusion");
    write(&u, "SFC/Earthbound (USA).sfc", "earth");
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[r.clone(), u.clone()],
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    let roots: Vec<String> = db.roots(&fake).unwrap().into_iter().map(|r| r.id).collect();
    let layout = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap();
    let systems = SystemDb::builtin();
    for (id, path) in roots.iter().zip([&r, &u]) {
        let scanned = snapshot::scan_root(path, &layout, &systems, &ScanOptions::default());
        snapshot::sync(&mut db, id, &scanned, 100).unwrap();
    }
    Fx {
        _tmp: tmp,
        card,
        usb,
        db,
        fake,
        roots,
    }
}

fn id(f: &Fx, root: usize, rel: &str) -> String {
    f.db.game_ids_by_path(&f.roots[root]).unwrap()[rel]
        .0
        .clone()
}

fn no_art(_: &str) -> Option<ArtFacts> {
    Some(ArtFacts::default())
}

#[test]
fn manual_lists_members_in_order_without_hidden() {
    let mut f = fx();
    let chrono = id(&f, 0, "SFC/Chrono Trigger (USA).sfc");
    let metroid = id(&f, 0, "SFC/Super Metroid (Japan).sfc");
    let fusion = id(&f, 0, "GBA/Metroid Fusion (Europe).gba");
    let (c, _) =
        f.db.create_collection(
            NewCollection {
                name: "M".into(),
                games: vec![metroid.clone(), chrono.clone(), fusion.clone()],
                ..NewCollection::default()
            },
            1,
        )
        .unwrap();
    f.db.update_collection(
        &c.id,
        CollectionPatch {
            sort: Some(CollectionSort {
                field: SortField::Manual,
                dir: SortDir::Asc,
            }),
            ..CollectionPatch::default()
        },
        2,
    )
    .unwrap();
    let hidden = f.db.system_collection(SystemKey::Hidden).unwrap();
    f.db.add_members(&hidden.id, std::slice::from_ref(&chrono), 3)
        .unwrap();
    let roots = f.db.roots(&f.fake).unwrap();
    let facts = BTreeMap::new();
    let c = f.db.collection(&c.id).unwrap();
    let ctx = EvalCtx {
        roots: &roots,
        facts: &facts,
        art: &no_art,
        include_hidden: false,
    };
    let m = members_of(&f.db, &c, &ctx).unwrap();
    assert_eq!(m.members, vec![metroid.clone(), fusion.clone()]);
    let ctx = EvalCtx {
        include_hidden: true,
        ..ctx
    };
    let m = members_of(&f.db, &c, &ctx).unwrap();
    assert_eq!(m.members, vec![metroid, chrono, fusion]);
}

#[test]
fn smart_uses_facts_and_favorites() {
    let mut f = fx();
    let chrono = id(&f, 0, "SFC/Chrono Trigger (USA).sfc");
    let metroid = id(&f, 0, "SFC/Super Metroid (Japan).sfc");
    let earth = id(&f, 1, "SFC/Earthbound (USA).sfc");
    let (c, _) = f
        .db
        .create_collection(
            NewCollection {
                name: "RPG SNES".into(),
                kind: Some(CollectionKind::Smart),
                rule_json: Some(
                    r#"{"v":1,"all":[{"field":"system","in":["snes"]},{"field":"genre","in":["rpg"]}]}"#
                        .into(),
                ),
                ..NewCollection::default()
            },
            1,
        )
        .unwrap();
    let mut facts = BTreeMap::new();
    for g in [&chrono, &earth] {
        facts.insert(
            g.clone(),
            GameFacts {
                genres: vec!["RPG".into()],
                ..GameFacts::default()
            },
        );
    }
    facts.insert(
        metroid.clone(),
        GameFacts {
            genres: vec!["Action".into()],
            ..GameFacts::default()
        },
    );
    let roots = f.db.roots(&f.fake).unwrap();
    let ctx = EvalCtx {
        roots: &roots,
        facts: &facts,
        art: &no_art,
        include_hidden: false,
    };
    let m = members_of(&f.db, &c, &ctx).unwrap();
    // Sorted by name: Chrono Trigger, Earthbound.
    assert_eq!(m.members, vec![chrono.clone(), earth.clone()]);

    let (fav_rule, _) = f
        .db
        .create_collection(
            NewCollection {
                name: "Fav USA".into(),
                kind: Some(CollectionKind::Smart),
                rule_json: Some(
                    r#"{"v":1,"all":[{"field":"favorite","is":true},{"field":"region","in":["usa"]}]}"#
                        .into(),
                ),
                ..NewCollection::default()
            },
            1,
        )
        .unwrap();
    let fav = f.db.system_collection(SystemKey::Favorites).unwrap();
    f.db.add_members(&fav.id, &[earth.clone(), metroid.clone()], 2)
        .unwrap();
    let m = members_of(&f.db, &fav_rule, &ctx).unwrap();
    assert_eq!(m.members, vec![earth]);
}

#[test]
fn art_clause_reads_disk_and_marks_offline_unknown() {
    let mut f = fx();
    let chrono = id(&f, 0, "SFC/Chrono Trigger (USA).sfc");
    let metroid = id(&f, 0, "SFC/Super Metroid (Japan).sfc");
    let earth = id(&f, 1, "SFC/Earthbound (USA).sfc");
    let (c, _) = f
        .db
        .create_collection(
            NewCollection {
                name: "Sin portada de SNES".into(),
                kind: Some(CollectionKind::Smart),
                rule_json: Some(
                    r#"{"v":1,"all":[{"field":"system","in":["snes"]},{"field":"art","in":["missing-cover"]}]}"#
                        .into(),
                ),
                ..NewCollection::default()
            },
            1,
        )
        .unwrap();
    f.fake.unmount(&f.usb);
    let roots = f.db.roots(&f.fake).unwrap();
    let layout = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap();
    let art = disk_art(&f.db, &roots, &layout, &SystemDb::builtin()).unwrap();
    assert!(!art[&chrono].cover_missing);
    assert!(art[&metroid].cover_missing);
    // The library layout stores backgrounds, and neither game has one.
    assert!(art[&metroid].missing.contains(&Media::Background));
    assert!(!art.contains_key(&earth));
    let facts = BTreeMap::new();
    let lookup = |g: &str| art.get(g).cloned();
    let ctx = EvalCtx {
        roots: &roots,
        facts: &facts,
        art: &lookup,
        include_hidden: false,
    };
    let m = members_of(&f.db, &c, &ctx).unwrap();
    assert_eq!(m.members, vec![metroid]);
    assert_eq!(m.unknown, vec![earth]);
    let _ = &f.card;
}

#[test]
fn hidden_collection_lists_hidden() {
    let mut f = fx();
    let chrono = id(&f, 0, "SFC/Chrono Trigger (USA).sfc");
    let hidden = f.db.system_collection(SystemKey::Hidden).unwrap();
    f.db.add_members(&hidden.id, std::slice::from_ref(&chrono), 1)
        .unwrap();
    let hidden = f.db.collection(&hidden.id).unwrap();
    let roots = f.db.roots(&f.fake).unwrap();
    let facts = BTreeMap::new();
    let ctx = EvalCtx {
        roots: &roots,
        facts: &facts,
        art: &no_art,
        include_hidden: false,
    };
    assert_eq!(
        members_of(&f.db, &hidden, &ctx).unwrap().members,
        vec![chrono]
    );
}

#[test]
fn last_played_sort_never_played_last() {
    let mut f = fx();
    let chrono = id(&f, 0, "SFC/Chrono Trigger (USA).sfc");
    let metroid = id(&f, 0, "SFC/Super Metroid (Japan).sfc");
    let fusion = id(&f, 0, "GBA/Metroid Fusion (Europe).gba");
    let (c, _) =
        f.db.create_collection(
            NewCollection {
                name: "M".into(),
                games: vec![metroid.clone(), chrono.clone(), fusion.clone()],
                ..NewCollection::default()
            },
            1,
        )
        .unwrap();
    let mut facts = BTreeMap::new();
    let played = |t: i64| GameFacts {
        play: Some(coverly_core::library::collections::PlayFacts {
            status: "played".into(),
            last_played: Some(t),
            ..Default::default()
        }),
        ..GameFacts::default()
    };
    facts.insert(chrono.clone(), played(200));
    facts.insert(fusion.clone(), played(100));
    let roots = f.db.roots(&f.fake).unwrap();
    for (dir, want) in [
        (
            SortDir::Desc,
            vec![chrono.clone(), fusion.clone(), metroid.clone()],
        ),
        (
            SortDir::Asc,
            vec![fusion.clone(), chrono.clone(), metroid.clone()],
        ),
    ] {
        f.db.update_collection(
            &c.id,
            CollectionPatch {
                sort: Some(CollectionSort {
                    field: SortField::LastPlayed,
                    dir,
                }),
                ..CollectionPatch::default()
            },
            2,
        )
        .unwrap();
        let c = f.db.collection(&c.id).unwrap();
        let ctx = EvalCtx {
            roots: &roots,
            facts: &facts,
            art: &no_art,
            include_hidden: false,
        };
        assert_eq!(
            members_of(&f.db, &c, &ctx).unwrap().members,
            want,
            "{dir:?}"
        );
    }
}
