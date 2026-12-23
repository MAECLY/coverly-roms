//! A plan that refuses a taken target (storage spec S11): a move between
//! two locations never numbers a name, never replaces and never merges;
//! what finds its place taken stays where it was and says so.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use coverly_core::organize::apply::set_free_space_override;
use coverly_core::organize::{
    apply_organize, resume_organize, ApplyEnv, Companion, ItemKind, ItemStatus, OnTaken,
    OrganizeAction, OrganizeItem, OrganizePlan, OrganizeReport, SkipReason, SourceFp, TransferMode,
};
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::{set_copy_fault, CopyStage};
use tempfile::TempDir;

struct Env {
    _tmp: TempDir,
    a: PathBuf,
    b: PathBuf,
    data: PathBuf,
}

fn env() -> Env {
    let tmp = TempDir::new().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let (a, b, data) = (base.join("A"), base.join("B"), base.join("data"));
    for d in [&a, &b, &data] {
        fs::create_dir_all(d).unwrap();
    }
    Env {
        _tmp: tmp,
        a,
        b,
        data,
    }
}

fn put(root: &Path, rel: &str, bytes: &[u8]) -> PathBuf {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, bytes).unwrap();
    path
}

/// An item as a move plans it: every file keeps its relative path.
fn item(env: &Env, id: usize, kind: ItemKind, files: &[&str]) -> OrganizeItem {
    let fps = files
        .iter()
        .map(|f| SourceFp::of(&env.a.join(f)).unwrap())
        .collect::<Vec<_>>();
    OrganizeItem {
        size: fps.iter().map(|f| f.size).sum(),
        fps,
        sources: files.iter().map(PathBuf::from).collect(),
        target: Some(files[0].into()),
        set_targets: files[1..].iter().map(PathBuf::from).collect(),
        action: OrganizeAction::Auto,
        ..OrganizeItem::new(id, kind)
    }
}

fn plan(env: &Env, items: Vec<OrganizeItem>) -> OrganizePlan {
    OrganizePlan {
        items,
        on_taken: OnTaken::Refuse,
        ..OrganizePlan::new(&env.a, &env.b, TransferMode::Move)
    }
}

fn with_env<T>(env: &Env, f: impl FnOnce(&ApplyEnv) -> T) -> T {
    let cancel = AtomicBool::new(false);
    let trash = FakeTrash::new(env.data.join("trash"));
    f(&ApplyEnv {
        data_dir: &env.data,
        progress: &|_| {},
        cancel: &cancel,
        trash: &trash,
        tools: None,
        overrides_dir: None,
        tag: Default::default(),
        volume_lost: None,
    })
}

fn apply(env: &Env, plan: &OrganizePlan) -> OrganizeReport {
    with_env(env, |e| apply_organize(plan, e)).unwrap()
}

fn taken() -> ItemStatus {
    ItemStatus::Skipped {
        reason: SkipReason::TargetTaken,
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    n.sort();
    n
}

#[test]
fn refuse_never_numbers_a_name() {
    let env = env();
    put(&env.a, "GBA/Aurora.gba", b"mine");
    put(&env.a, "PS/Two.cue", b"cue");
    put(&env.a, "PS/Two.bin", b"bin");
    put(&env.a, "PS3/Three/EBOOT.BIN", b"eboot");
    let plan = plan(
        &env,
        vec![
            item(&env, 0, ItemKind::File, &["GBA/Aurora.gba"]),
            item(&env, 1, ItemKind::Set, &["PS/Two.cue", "PS/Two.bin"]),
            item(&env, 2, ItemKind::Folder, &["PS3/Three"]),
        ],
    );
    // They appear once the plan is made, under another case.
    put(&env.b, "GBA/aurora.gba", b"theirs");
    put(&env.b, "PS/two.BIN", b"other");
    put(&env.b, "PS3/THREE/x", b"x");

    let report = apply(&env, &plan);
    let statuses: Vec<_> = report.items.iter().map(|o| o.status.clone()).collect();
    assert_eq!(statuses, [taken(), taken(), taken()]);
    assert_eq!(names(&env.b.join("GBA")), ["aurora.gba"]);
    assert_eq!(names(&env.b.join("PS")), ["two.BIN"]);
    assert_eq!(names(&env.b.join("PS3")), ["THREE"]);
    assert_eq!(names(&env.b.join("PS3/THREE")), ["x"]);
    assert_eq!(fs::read(env.b.join("GBA/aurora.gba")).unwrap(), b"theirs");
    for f in [
        "GBA/Aurora.gba",
        "PS/Two.cue",
        "PS/Two.bin",
        "PS3/Three/EBOOT.BIN",
    ] {
        assert!(env.a.join(f).is_file(), "{f} stays");
    }
}

#[test]
fn refuse_same_content_is_still_taken() {
    let env = env();
    put(&env.a, "GBA/Aurora.gba", b"same");
    put(&env.b, "GBA/Aurora.gba", b"same");
    let plan = plan(
        &env,
        vec![item(&env, 0, ItemKind::File, &["GBA/Aurora.gba"])],
    );
    let report = apply(&env, &plan);
    assert_eq!(report.items[0].status, taken());
    assert!(env.a.join("GBA/Aurora.gba").is_file());
}

#[test]
fn refuse_companion_taken_stays_and_is_reported() {
    let env = env();
    put(&env.a, "GBA/Aurora.gba", b"rom");
    let save = put(&env.a, "GBA/Aurora.sav", b"my save");
    put(&env.a, "GBA/Aurora.srm", b"free");
    put(&env.b, "GBA/Aurora.sav", b"their save");
    let mut it = item(&env, 0, ItemKind::File, &["GBA/Aurora.gba"]);
    for f in ["GBA/Aurora.sav", "GBA/Aurora.srm"] {
        it.companions.push(Companion {
            source: f.into(),
            target: f.into(),
            licence: false,
            child_art: false,
        });
    }
    let report = apply(&env, &plan(&env, vec![it]));
    assert_eq!(report.items[0].status, ItemStatus::Moved);
    assert_eq!(report.items[0].companions_left, std::slice::from_ref(&save));
    assert_eq!(fs::read(save).unwrap(), b"my save");
    assert_eq!(
        names(&env.b.join("GBA")),
        ["Aurora.gba", "Aurora.sav", "Aurora.srm"]
    );
    assert_eq!(
        fs::read(env.b.join("GBA/Aurora.sav")).unwrap(),
        b"their save"
    );
}

/// Every rename is across devices, and the second file verified fills the
/// disk: what is copied stays for the resume.
fn full_at_second(stage: CopyStage, path: &Path) -> Option<io::Error> {
    match stage {
        CopyStage::Rename => Some(io::Error::from(io::ErrorKind::CrossesDevices)),
        CopyStage::Verify if path.to_string_lossy().contains("b.bin") => {
            Some(io::Error::from(io::ErrorKind::StorageFull))
        }
        _ => None,
    }
}

fn across(stage: CopyStage, _: &Path) -> Option<io::Error> {
    (stage == CopyStage::Rename).then(|| io::Error::from(io::ErrorKind::CrossesDevices))
}

#[test]
fn resume_adopts_its_own_half_copied_folder() {
    let env = env();
    for (f, b) in [("a.bin", b"aaaa"), ("b.bin", b"bbbb"), ("c.bin", b"cccc")] {
        put(&env.a, &format!("PS3/Three/{f}"), b);
    }
    let plan = plan(&env, vec![item(&env, 0, ItemKind::Folder, &["PS3/Three"])]);
    set_copy_fault(Some(full_at_second));
    let first = apply(&env, &plan);
    let job = first.job.clone().unwrap();
    assert!(first.paused.is_some(), "{first:?}");
    assert_eq!(names(&env.a.join("PS3/Three")).len(), 3, "source whole");
    assert!(env.b.join("PS3/Three/a.bin").is_file());

    set_copy_fault(Some(across));
    let report = with_env(&env, |e| resume_organize(&job, e)).unwrap();
    set_copy_fault(None);
    assert_eq!(report.items[0].status, ItemStatus::Moved, "{report:?}");
    assert_eq!(names(&env.b.join("PS3")), ["Three"]);
    assert_eq!(names(&env.b.join("PS3/Three")), ["a.bin", "b.bin", "c.bin"]);
    assert!(!env.a.join("PS3/Three").exists());
}

/// The process dies (a panic nothing in the engine catches) when a source
/// is about to be deleted.
fn die_before_delete(stage: CopyStage, path: &Path) -> Option<io::Error> {
    match stage {
        CopyStage::Delete | CopyStage::Aside => panic!("killed"),
        other => across(other, path),
    }
}

#[test]
fn resume_finishes_its_own_copy_of_a_loose_file() {
    let env = env();
    put(&env.a, "GBA/Aurora.gba", b"rom");
    let plan = plan(
        &env,
        vec![item(&env, 0, ItemKind::File, &["GBA/Aurora.gba"])],
    );
    set_copy_fault(Some(die_before_delete));
    let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| apply(&env, &plan)));
    assert!(died.is_err());
    assert!(env.a.join("GBA/Aurora.gba").is_file());
    assert!(env.b.join("GBA/Aurora.gba").is_file());
    let job = coverly_core::write::list_jobs(&env.data).unwrap()[0]
        .job
        .clone();

    set_copy_fault(Some(across));
    let report = with_env(&env, |e| resume_organize(&job, e)).unwrap();
    set_copy_fault(None);
    assert_eq!(report.items[0].status, ItemStatus::Moved, "{report:?}");
    assert!(!env.a.join("GBA/Aurora.gba").exists());
    assert_eq!(names(&env.b.join("GBA")), ["Aurora.gba"]);
}

#[test]
fn resume_never_deletes_a_source_that_changed_since_its_copy() {
    let env = env();
    let rom = put(&env.a, "GBA/Aurora.gba", b"rom");
    let plan = plan(
        &env,
        vec![item(&env, 0, ItemKind::File, &["GBA/Aurora.gba"])],
    );
    set_copy_fault(Some(die_before_delete));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| apply(&env, &plan)));
    // Same size and time, other bytes: only reading them tells.
    let time = filetime::FileTime::from_last_modification_time(&fs::metadata(&rom).unwrap());
    fs::write(&rom, b"mor").unwrap();
    filetime::set_file_mtime(&rom, time).unwrap();
    let job = coverly_core::write::list_jobs(&env.data).unwrap()[0]
        .job
        .clone();

    set_copy_fault(Some(across));
    let report = with_env(&env, |e| resume_organize(&job, e)).unwrap();
    set_copy_fault(None);
    assert_eq!(report.items[0].status, taken(), "{report:?}");
    assert_eq!(fs::read(rom).unwrap(), b"mor");
}

#[test]
fn old_plan_json_reads_as_rename() {
    let env = env();
    let refuse = plan(&env, Vec::new());
    let rename = OrganizePlan {
        on_taken: OnTaken::Rename,
        ..refuse.clone()
    };
    let json = serde_json::to_value(&rename).unwrap();
    assert!(json.get("on_taken").is_none());
    let back: OrganizePlan = serde_json::from_value(json).unwrap();
    assert_eq!(back.on_taken, OnTaken::Rename);
    let json = serde_json::to_value(&refuse).unwrap();
    assert_eq!(json["on_taken"], "refuse");
}

#[test]
fn a_resume_asks_no_room_for_what_it_already_copied() {
    // Two real volumes are needed for the space check to count a move;
    // copy mode counts on one.
    let env = env();
    for (f, b) in [("a.bin", vec![1u8; 4000]), ("b.bin", vec![2u8; 4000])] {
        put(&env.a, &format!("PS3/Three/{f}"), &b);
    }
    let mut p = plan(&env, vec![item(&env, 0, ItemKind::Folder, &["PS3/Three"])]);
    p.mode = TransferMode::Copy;
    set_copy_fault(Some(full_at_second));
    let first = apply(&env, &p);
    let job = first.job.clone().unwrap();
    set_copy_fault(None);
    // Room for the file that is missing, not for both.
    set_free_space_override(Some(|_| Some(5000)));
    let report = with_env(&env, |e| resume_organize(&job, e));
    set_free_space_override(None);
    assert_eq!(report.unwrap().items[0].status, ItemStatus::Copied);
}
