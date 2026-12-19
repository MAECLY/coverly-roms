//! A drop import surveys only the dropped paths and their companions
//! (library A.2 D42, review F15).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use coverly_core::cache::Cache;
use coverly_core::dedupe::testing::pin_mtime;
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::organize::{
    apply_organize, plan_organize, ApplyEnv, MetaProbe, OrganizeEnv, OrganizeError,
    OrganizeOptions, OrganizePlan, TransferMode,
};
use coverly_core::profiles::builtin_profiles;
use coverly_core::systems::SystemDb;
use coverly_core::write::trash::FakeTrash;

struct NoCloud;

impl MetaProbe for NoCloud {
    fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
        false
    }
}

fn put(root: &Path, rel: &str, bytes: &[u8]) -> PathBuf {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, bytes).unwrap();
    pin_mtime(&p, 1);
    p
}

fn plan_only(
    pile: &Path,
    target: &Path,
    only: Vec<PathBuf>,
) -> Result<OrganizePlan, OrganizeError> {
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
    let opts = OrganizeOptions {
        layout: "coverly-library".into(),
        target: Some(target.to_path_buf()),
        flat: true,
        mode: Some(TransferMode::Copy),
        offline: true,
        only: Some(only),
        ..OrganizeOptions::default()
    };
    plan_organize(pile, &opts, &env, &|_| {}, &AtomicBool::new(false))
}

/// Every source path the plan mentions (items and their companions).
fn mentioned(plan: &OrganizePlan) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in &plan.items {
        for s in &item.sources {
            out.push(s.to_string_lossy().replace('\\', "/"));
        }
        for c in &item.companions {
            out.push(c.source.to_string_lossy().replace('\\', "/"));
        }
    }
    out.sort();
    out
}

fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for e in walkdir::WalkDir::new(dir).into_iter().flatten() {
        if e.file_type().is_file() {
            out.insert(
                e.path().strip_prefix(dir).unwrap().to_path_buf(),
                fs::read(e.path()).unwrap(),
            );
        }
    }
    out
}

#[test]
fn only_limits_items() {
    let tmp = tempfile::tempdir().unwrap();
    let pile = tmp.path().join("Downloads");
    let a = put(&pile, "Tetris (World).gb", &fx::gb_tagged(0x00, 61));
    put(&pile, "Other (World).gb", &fx::gb_tagged(0x00, 62));
    let target = tmp.path().join("lib");
    fs::create_dir_all(&target).unwrap();
    let plan = plan_only(&pile, &target, vec![a]).unwrap();
    assert_eq!(mentioned(&plan), ["Tetris (World).gb"]);
}

#[test]
fn only_brings_cue_tracks() {
    let tmp = tempfile::tempdir().unwrap();
    let pile = tmp.path().join("Downloads");
    let cue = put(
        &pile,
        "Game.cue",
        b"FILE \"track01.bin\" BINARY\n  TRACK 01 MODE1/2352\nFILE \"track02.bin\" BINARY\n  TRACK 02 AUDIO\n",
    );
    put(&pile, "track01.bin", &[0u8; 4096]);
    put(&pile, "track02.bin", &[1u8; 4096]);
    put(&pile, "Unrelated (World).gb", &fx::gb_tagged(0x00, 63));
    let target = tmp.path().join("lib");
    fs::create_dir_all(&target).unwrap();
    let plan = plan_only(&pile, &target, vec![cue]).unwrap();
    let seen = mentioned(&plan);
    assert!(seen.iter().any(|s| s == "Game.cue"), "{seen:?}");
    assert!(seen.iter().any(|s| s == "track01.bin"), "{seen:?}");
    assert!(seen.iter().any(|s| s == "track02.bin"), "{seen:?}");
    assert!(!seen.iter().any(|s| s.starts_with("Unrelated")), "{seen:?}");
}

#[test]
fn only_brings_split_archive_parts() {
    let tmp = tempfile::tempdir().unwrap();
    let pile = tmp.path().join("Downloads");
    let first = put(&pile, "Game.7z.001", &[7u8; 2048]);
    put(&pile, "Game.7z.002", &[8u8; 2048]);
    put(&pile, "Other.7z.001", &[9u8; 2048]);
    let target = tmp.path().join("lib");
    fs::create_dir_all(&target).unwrap();
    let plan = plan_only(&pile, &target, vec![first]).unwrap();
    let seen = mentioned(&plan);
    assert!(seen.iter().any(|s| s == "Game.7z.002"), "{seen:?}");
    assert!(!seen.iter().any(|s| s.starts_with("Other")), "{seen:?}");
}

#[test]
fn only_outside_source_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let pile = tmp.path().join("Downloads");
    put(&pile, "Tetris (World).gb", &fx::gb_tagged(0x00, 64));
    let outside = put(tmp.path(), "elsewhere/x.gb", &fx::gb_tagged(0x00, 65));
    let target = tmp.path().join("lib");
    fs::create_dir_all(&target).unwrap();
    assert!(matches!(
        plan_only(&pile, &target, vec![outside]),
        Err(OrganizeError::SourceMissing(_))
    ));
}

#[test]
fn copy_with_only_leaves_source_identical() {
    let tmp = tempfile::tempdir().unwrap();
    let pile = tmp.path().join("Downloads");
    let a = put(&pile, "Tetris (World).gb", &fx::gb_tagged(0x00, 66));
    put(&pile, "Other (World).gb", &fx::gb_tagged(0x00, 67));
    put(&pile, "notes.txt", b"mine");
    let target = tmp.path().join("lib");
    fs::create_dir_all(&target).unwrap();
    let before = tree(&pile);
    let plan = plan_only(&pile, &target, vec![a]).unwrap();
    let data = tmp.path().join("data");
    let report = apply_organize(
        &plan,
        &ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: &data,
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        },
    )
    .unwrap();
    assert!(report.job.is_some());
    assert_eq!(tree(&pile), before, "copy never writes to the source");
    let copied: Vec<PathBuf> = tree(&target).into_keys().collect();
    assert_eq!(copied.len(), 1, "{copied:?}");
    assert!(walkdir::WalkDir::new(tmp.path())
        .into_iter()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().starts_with("._")));
}

#[test]
fn only_never_brings_games_that_share_a_prefix() {
    let tmp = tempfile::tempdir().unwrap();
    let pile = tmp.path().join("Downloads");
    let three = put(
        &pile,
        "Super Mario Bros. 3 (USA).gb",
        &fx::gb_tagged(0x00, 70),
    );
    put(
        &pile,
        "Super Mario Bros. 2 (USA).gb",
        &fx::gb_tagged(0x00, 71),
    );
    let zelda = put(&pile, "Zelda.gb", &fx::gb_tagged(0x00, 72));
    put(&pile, "Zelda II (USA).gb", &fx::gb_tagged(0x00, 73));
    put(&pile, "Zelda (Japan).gb", &fx::gb_tagged(0x00, 74));
    let target = tmp.path().join("lib");
    fs::create_dir_all(&target).unwrap();
    let plan = plan_only(&pile, &target, vec![three, zelda]).unwrap();
    assert_eq!(
        mentioned(&plan),
        ["Super Mario Bros. 3 (USA).gb", "Zelda.gb"]
    );
}
