//! The optional keeper rule «Preferir la versión compatible con
//! RetroAchievements» (tanda D spec T12): off by default, decides only with
//! a memoised hash and a cached console list, never hashes or asks.

use std::path::PathBuf;

use coverly_core::cache::{Cache, RaHashRow};
use coverly_core::dedupe::keeper::{choose, region_order, Candidate, ContainerOrder};
use coverly_core::dedupe::plan::ra_compatible_of;
use coverly_core::dedupe::units::Unit;
use coverly_core::dedupe::{KeepReason, Relation, UnitKind};
use coverly_core::identify::names::Region;
use coverly_core::identify::rahash::RA_HASH_VERSION;
use coverly_core::settings::{DedupeSettings, KeepRule, RuleToggle};
use coverly_core::sources::retroachievements::RaGame;

fn unit(id: usize, file: &str, mtime_ns: i64) -> Unit {
    let primary = PathBuf::from("/Card/SFC").join(file);
    Unit {
        id,
        system: "snes".into(),
        primary: primary.clone(),
        files: vec![primary.clone()],
        kind: UnitKind::Single,
        size: 1024,
        payload_size: Some(1024),
        mtime_ns,
        file_id: None,
        patches: Vec::new(),
        rel_dir: PathBuf::new(),
        stem: primary.file_stem().unwrap().to_string_lossy().into_owned(),
        ext: "sfc".into(),
        in_library: true,
        tree_digest: None,
        tree_title: None,
        role: None,
        holds_children: false,
    }
}

fn cand(member: usize, unit: &Unit, ra: Option<bool>) -> Candidate<'_> {
    Candidate {
        member,
        unit,
        saves: &[],
        played: None,
        tags: None,
        dat_name: None,
        has_cover: false,
        relation: Relation::Exact,
        headered_functional: None,
        console_version: None,
        region: None,
        ra_compatible: ra,
    }
}

fn regions() -> Vec<Region> {
    region_order(&["usa", "europe", "japan"].map(String::from))
}

fn pick(cands: &[Candidate], rules: &[RuleToggle]) -> (usize, KeepReason) {
    let (k, reason, _, _) = choose(
        cands,
        rules,
        &regions(),
        &ContainerOrder::none("anbernic-stock"),
        None,
        None,
    );
    (k, reason)
}

fn rules_with_ra(on: bool) -> Vec<RuleToggle> {
    DedupeSettings::default()
        .keep_rules
        .into_iter()
        .map(|t| RuleToggle {
            rule: t.rule,
            on: if t.rule == KeepRule::RaCompatible {
                on
            } else {
                t.on
            },
        })
        .collect()
}

#[test]
fn off_by_default_changes_nothing() {
    let a = unit(0, "Game.sfc", 10);
    let b = unit(1, "Game (1).sfc", 5);
    let defaults = DedupeSettings::default().keep_rules;
    assert!(
        !defaults
            .iter()
            .find(|t| t.rule == KeepRule::RaCompatible)
            .unwrap()
            .on
    );
    let without = pick(&[cand(0, &a, None), cand(1, &b, None)], &defaults);
    let with_facts = pick(
        &[cand(0, &a, Some(false)), cand(1, &b, Some(true))],
        &defaults,
    );
    assert_eq!(without, with_facts, "the rule is off: facts change nothing");
}

#[test]
fn on_prefers_compatible() {
    let a = unit(0, "Game.sfc", 10);
    let b = unit(1, "Game (1).sfc", 5);
    let (k, reason) = pick(
        &[cand(0, &a, Some(false)), cand(1, &b, Some(true))],
        &rules_with_ra(true),
    );
    assert_eq!((k, reason), (1, KeepReason::RaCompatible));
}

#[test]
fn unknown_never_decides() {
    let a = unit(0, "Game.sfc", 10);
    let b = unit(1, "Game (1).sfc", 5);
    let base = pick(
        &[cand(0, &a, None), cand(1, &b, None)],
        &rules_with_ra(true),
    );
    for (x, y) in [(None, Some(true)), (Some(true), None), (Some(false), None)] {
        let got = pick(&[cand(0, &a, x), cand(1, &b, y)], &rules_with_ra(true));
        assert_eq!(got, base, "{x:?} vs {y:?}");
        assert_ne!(got.1, KeepReason::RaCompatible);
    }
}

#[test]
fn no_hashing_or_requests_during_plan() {
    let cache = Cache::in_memory().unwrap();
    // Files that do not even exist: nothing is read; only the memo counts.
    let units = vec![
        unit(0, "A.sfc", 1),
        unit(1, "B.sfc", 2),
        unit(2, "C.sfc", 3),
    ];
    let memo = |u: &Unit, hash: &str| RaHashRow {
        volume_uuid: "vol".into(),
        path: u.primary.clone(),
        size: u.size,
        mtime_ns: u.mtime_ns,
        console: 3,
        version: RA_HASH_VERSION,
        hash: Some(hash.into()),
        outcome: "hashed".into(),
    };
    cache
        .put_ra_hash(&memo(&units[0], &"a".repeat(32)))
        .unwrap();
    cache
        .put_ra_hash(&memo(&units[1], &"b".repeat(32)))
        .unwrap();
    // No console list cached yet: nothing is known.
    assert_eq!(
        ra_compatible_of(&units, &cache, Some("vol")),
        [None, None, None]
    );
    cache
        .put_json(
            "ra-gamelist",
            "3",
            &vec![RaGame {
                id: 1,
                title: "A".into(),
                achievements: 3,
                points: 30,
                icon: None,
                hashes: vec!["a".repeat(32)],
            }],
            None,
        )
        .unwrap();
    assert_eq!(
        ra_compatible_of(&units, &cache, Some("vol")),
        [Some(true), Some(false), None],
        "C has no memo and stays unknown"
    );
    // Without a volume the cache is kept out.
    assert_eq!(ra_compatible_of(&units, &cache, None), [None, None, None]);
}
