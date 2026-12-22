//! An import sends each system to its location (storage spec S25): what a
//! rule names elsewhere stays in the pile with a reason, and a second
//! import takes exactly that.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use coverly_core::cache::Cache;
use coverly_core::dedupe::testing::pin_mtime;
use coverly_core::dedupe::Relation;
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::library::import::{self, ImportMode};
use coverly_core::library::Library;
use coverly_core::organize::plan::{
    apply_rules, rule_legs, GameLink, GameRole, ImportRules, ItemKind,
};
use coverly_core::organize::{
    plan_organize, LeftReason, MetaProbe, OrganizeAction, OrganizeEnv, OrganizeItem,
    OrganizeOptions, OrganizePlan,
};
use coverly_core::profiles::builtin_profiles;
use coverly_core::settings::OrganizeDedupeMode;
use coverly_core::systems::SystemDb;
use tempfile::TempDir;

struct NoCloud;

impl MetaProbe for NoCloud {
    fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
        false
    }
}

fn put(root: &Path, rel: &str, bytes: &[u8], n: u64) -> PathBuf {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, bytes).unwrap();
    pin_mtime(&p, n);
    p
}

fn library() -> Library {
    Library {
        id: "lib-1".into(),
        name: "Mi biblioteca".into(),
        layout: "coverly-library".into(),
        created_at: 0,
    }
}

fn plan(source: &Path, opts: &OrganizeOptions) -> OrganizePlan {
    let db = SystemDb::builtin();
    let profiles = builtin_profiles();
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
    plan_organize(source, opts, &env, &|_| {}, &AtomicBool::new(false)).unwrap()
}

/// A SNES game with its save, the same game again, and a GBA game; the
/// library's location `A` is empty.
struct Fx {
    _tmp: TempDir,
    pile: PathBuf,
    lib: PathBuf,
}

fn pile() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let pile = base.join("pile");
    let zelda = fx::snes(fx::SnesMap::Lo, false);
    put(&pile, "Zelda (USA).sfc", &zelda, 1);
    put(&pile, "Zelda (USA).srm", &[0x5A; 2048], 2);
    put(&pile, "Metroid (USA).gba", &fx::gba_tagged(7), 3);
    let lib = base.join("ROMS");
    fs::create_dir_all(&lib).unwrap();
    Fx {
        _tmp: tmp,
        pile,
        lib,
    }
}

fn rules(here: &str, by: &[(&str, &str)], only_here: bool) -> ImportRules {
    ImportRules {
        here: here.into(),
        by_system: by
            .iter()
            .map(|(s, r)| (s.to_string(), r.to_string()))
            .collect::<BTreeMap<_, _>>(),
        only_here,
    }
}

fn plan_with(f: &Fx, mode: ImportMode, rules: Option<ImportRules>) -> OrganizePlan {
    let base = OrganizeOptions {
        offline: true,
        download_dats: false,
        duplicates: OrganizeDedupeMode::SetAside,
        rules,
        ..OrganizeOptions::default()
    };
    plan(&f.pile, &import::preset(base, &library(), &f.lib, mode))
}

fn item<'a>(p: &'a OrganizePlan, name: &str) -> &'a OrganizeItem {
    p.items
        .iter()
        .find(|i| i.sources[0] == Path::new(name))
        .unwrap()
}

fn elsewhere(root: &str) -> OrganizeAction {
    OrganizeAction::Left {
        reason: LeftReason::OtherLocation {
            root_id: Some(root.into()),
        },
    }
}

#[test]
fn items_of_a_ruled_system_stay_with_the_reason() {
    let f = pile();
    let p = plan_with(
        &f,
        ImportMode::Copy,
        Some(rules("A", &[("snes", "B")], false)),
    );
    let zelda = item(&p, "Zelda (USA).sfc");
    assert_eq!(zelda.action, elsewhere("B"));
    assert_eq!(zelda.target, None);
    assert!(item(&p, "Metroid (USA).gba").moves_in());
}

#[test]
fn counts_match_after_rules() {
    let f = pile();
    let all = plan_with(&f, ImportMode::Copy, None);
    let p = plan_with(
        &f,
        ImportMode::Copy,
        Some(rules("A", &[("snes", "B")], false)),
    );
    let zelda = item(&all, "Zelda (USA).sfc").size;
    assert_eq!((all.counts.roms, p.counts.roms), (2, 1));
    assert_eq!(p.counts.left, all.counts.left + 1);
    assert_eq!(p.counts.systems, 1);
    assert_eq!(p.counts.bytes, all.counts.bytes - zelda);
    let legs = rule_legs(&p);
    assert_eq!(legs.len(), 1);
    assert_eq!(
        (legs[0].root_id.as_str(), legs[0].items, legs[0].bytes),
        ("B", 1, zelda)
    );
    assert_eq!(legs[0].systems, ["snes"]);
}

#[test]
fn rule_to_here_and_no_rule_change_nothing() {
    let f = pile();
    let all = plan_with(&f, ImportMode::Copy, None);
    for by in [&[("snes", "A")][..], &[("ps2", "B")], &[]] {
        let p = plan_with(&f, ImportMode::Copy, Some(rules("A", by, false)));
        assert_eq!((&p.items, &p.counts), (&all.items, &all.counts));
        assert!(rule_legs(&p).is_empty());
    }
}

#[test]
fn the_second_import_takes_only_what_the_first_left() {
    let f = pile();
    let by = &[("snes", "B")];
    let first = plan_with(&f, ImportMode::Copy, Some(rules("A", by, false)));
    let second = plan_with(&f, ImportMode::Copy, Some(rules("B", by, true)));
    for i in &second.items {
        let other = first.items.iter().find(|o| o.sources == i.sources).unwrap();
        assert!(!(i.moves_in() && other.moves_in()), "{i:?} goes twice");
    }
    assert!(item(&second, "Zelda (USA).sfc").moves_in());
    assert_eq!(
        item(&second, "Metroid (USA).gba").action,
        OrganizeAction::Left {
            reason: LeftReason::OtherLocation { root_id: None }
        }
    );
    // Nothing to offer for the rest: it has no rule.
    assert!(rule_legs(&second).is_empty());
}

#[test]
fn updates_follow_their_game() {
    let f = pile();
    let mut base = OrganizeItem::new(0, ItemKind::File);
    base.system_id = Some("switch".into());
    base.action = OrganizeAction::Auto;
    let mut dlc = OrganizeItem::new(1, ItemKind::File);
    dlc.action = OrganizeAction::Auto;
    dlc.game = Some(GameLink {
        of: Some(0),
        ..GameLink::new(GameRole::Dlc)
    });
    let mut items = vec![base, dlc];
    apply_rules(&mut items, &rules("A", &[("switch", "B")], false), &f.lib);
    assert_eq!(items[1].action, elsewhere("B"));
}

#[test]
fn a_copy_set_aside_follows_the_pile_copy_it_repeats() {
    let f = pile();
    put(
        &f.pile,
        "more/Zelda (USA).sfc",
        &fx::snes(fx::SnesMap::Lo, false),
        9,
    );
    let all = plan_with(&f, ImportMode::Move, None);
    let aside: Vec<_> = all.items.iter().filter(|i| i.is_set_aside()).collect();
    assert_eq!(aside.len(), 1, "{:?}", all.items);
    let name = aside[0].sources[0].to_string_lossy().into_owned();
    let r = Some(rules("A", &[("snes", "B")], false));
    let p = plan_with(&f, ImportMode::Move, r.clone());
    assert_eq!(item(&p, &name).action, elsewhere("B"), "its game leaves");
    assert_eq!(p.counts.set_aside, 0);
    // The library here has the game: the copy is set aside as before.
    let kept = item(&all, "Metroid (USA).gba").folder.clone().unwrap();
    put(
        &f.lib,
        &format!("{kept}/Metroid (USA).gba"),
        &fx::gba_tagged(7),
        3,
    );
    let r = Some(rules("A", &[("gba", "B")], false));
    let p = plan_with(&f, ImportMode::Move, r);
    let metroid = item(&p, "Metroid (USA).gba");
    assert!(
        matches!(
            &metroid.action,
            OrganizeAction::SetAside {
                relation: Relation::Exact,
                ..
            }
        ),
        "{metroid:?}"
    );
}
