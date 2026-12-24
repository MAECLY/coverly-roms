//! `coverly library move`, and `dedupe` and `audit` over the whole
//! library (storage spec §8), end to end on temp folders.

mod common;
#[path = "common/two.rs"]
mod two;

use std::fs;

use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::library::moves::{plan_move, MoveRequest};
use coverly_core::library::LibraryDb;
use coverly_core::organize::{apply_organize, ApplyEnv, ImportTag};
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;
use coverly_core::write::trash::FakeTrash;
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use two::{job_in, tree, Two};

fn stocked() -> Two {
    let t = Two::new();
    t.put("Uno", "GBA/Advance/Advance.gba", &fx::gba_tagged(1));
    t.put("Uno", "GBA/Advance/Advance.sav", &[5; 512]);
    t.put("Uno", "GBA/Wario/Wario.gba", &fx::gba_tagged(3));
    t.put("Uno", "GB/Tetris/Tetris.gb", &fx::gb(0));
    t.put("Dos", "GBA/Zeta/Zeta.gba", &fx::gba_tagged(2));
    t.scan();
    t
}

/// The id of the game titled `title` and the location it is in.
fn game(t: &Two, title: &str) -> (String, String) {
    let v = t.json(&["storage", "--by", "game", "--json"]);
    let games = v["games"].as_array().unwrap();
    let g = games
        .iter()
        .find(|g| g["title"] == title)
        .unwrap_or_else(|| panic!("{title} not in {games:?}"));
    let text = |k: &str| g[k].as_str().unwrap().to_string();
    (text("id"), text("root_id"))
}

#[test]
fn move_previews_then_applies_then_undoes() {
    let t = stocked();
    let (one, two) = (t.id("Uno"), t.id("Dos"));
    let (id, _) = game(&t, "Advance");
    t.library(&["game", "tag", "--game", &id, "--add", "Favorito"])
        .assert()
        .success();
    let (a, b) = (tree(&t.root("Uno")), tree(&t.root("Dos")));

    t.job(&["move", "--game", &id, "--to", &two])
        .assert()
        .success()
        .stdout(contains("Advance").and(contains("--apply")));
    assert_eq!(
        (tree(&t.root("Uno")), tree(&t.root("Dos"))),
        (a.clone(), b.clone())
    );

    let out = t
        .job(&["move", "--game", &id, "--to", &two, "--apply"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let left = tree(&t.root("Uno").join("GBA/Advance"));
    assert!(left.is_empty(), "{:?}", left.keys());
    assert!(!t.root("Uno").join("GBA/Advance").exists());
    assert_eq!(
        fs::read(t.root("Dos").join("GBA/Advance/Advance.sav")).unwrap(),
        [5; 512]
    );
    assert_eq!(game(&t, "Advance"), (id.clone(), two.clone()));
    let tagged = || {
        let out = t
            .library(&["game", "show", "--game", &id])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).contains("Favorito")
    };
    assert!(tagged(), "the tag follows");
    // The next scan finds it where it is.
    t.scan();
    assert_eq!(game(&t, "Advance"), (id.clone(), two));

    t.undo(&job_in(&out.stdout)).assert().success();
    assert_eq!((tree(&t.root("Uno")), tree(&t.root("Dos"))), (a, b));
    assert_eq!(game(&t, "Advance"), (id.clone(), one));
    assert!(tagged());
}

#[test]
fn move_from_with_system() {
    let t = stocked();
    let (one, two) = (t.id("Uno"), t.id("Dos"));
    let out = t
        .job(&[
            "move", "--from", &one, "--system", "gba", "--to", &two, "--apply", "--json",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["moved"], 2, "{v}");
    assert_eq!(v["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(game(&t, "Tetris").1, one);
    assert_eq!(game(&t, "Wario").1, two);
}

#[test]
fn move_says_what_stays_and_why() {
    let t = stocked();
    let two = t.id("Dos");
    // Something else is already at that path.
    t.put("Dos", "GBA/Advance/Advance.gba", b"other");
    let (id, _) = game(&t, "Advance");
    let before = tree(&t.root("Uno"));
    t.job(&["move", "--game", &id, "--to", &two, "--apply"])
        .assert()
        .code(1)
        .stdout(contains("already at").and(contains("GBA/Advance")));
    assert_eq!(tree(&t.base.join("Uno")), before);
    t.job(&["move", "--game", "nope", "--to", &two])
        .assert()
        .code(2);
    t.job(&["move", "--to", &two]).assert().code(2);
}

#[test]
fn move_to_offline_exits_3() {
    let t = stocked();
    let two = t.id("Dos");
    let (id, _) = game(&t, "Advance");
    t.unplug("Dos");
    t.job(&["move", "--game", &id, "--to", &two, "--apply"])
        .assert()
        .code(3);
    assert!(t.root("Uno").join("GBA/Advance/Advance.gba").exists());
}

/// Applies a move with the core and stops there, as a crash would: the
/// files are at the destination and the library does not know.
fn crashed_move(t: &Two, id: &str, to: &str) {
    let mut db = LibraryDb::open_existing(&t.db()).unwrap().unwrap();
    let layout = coverly_core::profiles::builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap();
    let preview = plan_move(
        &db,
        &OsVolumeResolver,
        &layout,
        &SystemDb::builtin(),
        &[],
        &t.data(),
        &MoveRequest {
            games: vec![id.to_string()],
            to: to.to_string(),
        },
    )
    .unwrap();
    let leg = &preview.legs[0];
    let library_id = db.library().unwrap().unwrap().id;
    let (row, _lease) = db.claim_move(leg, 1_700_000_000).unwrap();
    let mut plan = leg.plan.clone();
    plan.import = Some(ImportTag {
        library_id,
        import_id: row.id,
    });
    let trash = FakeTrash::new(t.base.join("trash"));
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let env = ApplyEnv {
        volume_lost: None,
        tag: Default::default(),
        overrides_dir: None,
        data_dir: &t.data(),
        progress: &|_| {},
        cancel: &cancel,
        trash: &trash,
        tools: None,
    };
    apply_organize(&plan, &env).unwrap();
}

#[test]
fn scan_settles_before_syncing() {
    let t = stocked();
    let two = t.id("Dos");
    let (id, _) = game(&t, "Advance");
    crashed_move(&t, &id, &two);
    t.job(&["scan"]).assert().success();
    assert_eq!(game(&t, "Advance"), (id, two));
}

#[cfg(unix)]
#[test]
fn move_resume_continues_a_paused_move() {
    use std::os::unix::fs::PermissionsExt;
    let t = stocked();
    let (one, two) = (t.id("Uno"), t.id("Dos"));
    let (id, _) = game(&t, "Advance");
    let gba = t.root("Dos").join("GBA");
    let mode = |m| fs::set_permissions(&gba, fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let out = t
        .job(&["move", "--game", &id, "--to", &two, "--apply"])
        .output()
        .unwrap();
    mode(0o755);
    assert_eq!(out.status.code(), Some(5), "{out:?}");
    assert_eq!(game(&t, "Advance"), (id.clone(), one));
    let said = String::from_utf8_lossy(&out.stderr);
    let job = said.split("--resume ").nth(1).unwrap();
    let job = job.split('`').next().unwrap();
    t.job(&["move", "--resume", job]).assert().success();
    assert_eq!(game(&t, "Advance"), (id, two));
}

fn shared_game() -> Two {
    let t = Two::new();
    t.put("Uno", "GBA/Wario/Wario.gba", &fx::gba_tagged(1));
    t.put("Dos", "GBA/Wario Land/Wario Land.gba", &fx::gba_tagged(1));
    t.put("Dos", "GBA/Zeta/Zeta.gba", &fx::gba_tagged(2));
    t.scan();
    t
}

fn dedupe(t: &Two, args: &[&str]) -> assert_cmd::Command {
    let mut cmd = common::coverly();
    cmd.args(["dedupe", "--library", "--offline", "--library-dir"])
        .arg(t.db())
        .arg("--data-dir")
        .arg(t.data())
        .arg("--cache-dir")
        .arg(t.base.join("cache"))
        .args(args);
    cmd
}

#[test]
fn dedupe_library_applies_and_undoes() {
    let t = shared_game();
    let (a, b) = (tree(&t.root("Uno")), tree(&t.root("Dos")));
    dedupe(&t, &[]).assert().success().stdout(
        contains("Uno")
            .and(contains("Dos"))
            .and(contains("Dry run")),
    );
    assert_eq!(
        (tree(&t.root("Uno")), tree(&t.root("Dos"))),
        (a.clone(), b.clone())
    );
    let out = dedupe(&t, &["--apply"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    // The tie keeps the main location's copy.
    assert_eq!(tree(&t.root("Uno")), a);
    assert!(!t.root("Dos").join("GBA/Wario Land/Wario Land.gba").exists());
    // The library knows at once.
    let v = t.json(&["storage", "--by", "game", "--json"]);
    assert_eq!(v["games"].as_array().unwrap().len(), 2);
    t.undo(&job_in(&out.stdout)).assert().success();
    assert_eq!(tree(&t.root("Dos")), b);
}

#[test]
fn dedupe_library_names_the_locations_left_out() {
    let t = shared_game();
    t.unplug("Dos");
    dedupe(&t, &[])
        .assert()
        .success()
        .stderr(contains("Dos").and(contains("not included")));
}

fn audit(t: &Two, args: &[&str]) -> assert_cmd::Command {
    let mut cmd = common::coverly();
    cmd.args(["audit", "--library", "--library-dir"])
        .arg(t.db())
        .args(args);
    cmd
}

#[test]
fn audit_library_has_location_column() {
    let t = shared_game();
    let out = audit(&t, &["--format", "csv"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let csv = String::from_utf8(out.stdout).unwrap();
    let mut lines = csv.lines();
    assert!(lines.next().unwrap().starts_with("location,system,"));
    assert_eq!(lines.count(), 3);
    let out = audit(&t, &["--format", "json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["locations"].as_array().unwrap().len(), 2);
    assert_eq!(v["locations"][0]["id"], t.id("Uno"));
    audit(&t, &[]).assert().success().stdout(contains("TOTAL"));
    t.unplug("Dos");
    let out = audit(&t, &["--format", "json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["not_included"].as_array().unwrap().len(), 1);
}

#[test]
fn root_and_library_together_is_usage_error() {
    let t = shared_game();
    dedupe(&t, &[]).arg(t.root("Uno")).assert().code(2);
    audit(&t, &[]).arg(t.root("Uno")).assert().code(2);
    common::coverly().arg("dedupe").assert().code(2);
    common::coverly().arg("audit").assert().code(2);
}

/// Another disk is mounted at the path of `name`: the library knows the
/// location by a volume that is not there now.
fn swap(t: &Two, name: &str) {
    let id = t.id(name);
    let db = LibraryDb::open_existing(&t.db()).unwrap().unwrap();
    let changed = db
        .conn()
        .execute(
            "UPDATE roots SET volume_id = 'uuid:00000000-0000-0000-0000-00000000AWAY' WHERE id = ?1",
            [&id],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

#[test]
fn undo_on_another_disk_is_refused() {
    let t = stocked();
    let two = t.id("Dos");
    let (id, _) = game(&t, "Advance");
    let out = t
        .job(&["move", "--game", &id, "--to", &two, "--apply"])
        .output()
        .unwrap();
    let job = job_in(&out.stdout);
    swap(&t, "Dos");
    let before = tree(&t.root("Uno"));
    let there = tree(&t.root("Dos"));
    let mut last = common::coverly();
    last.args(["undo", "--library-dir"])
        .arg(t.db())
        .arg("--data-dir")
        .arg(t.data());
    for mut cmd in [t.undo(&job), last] {
        cmd.assert().code(3).stderr(contains("not connected"));
        assert_eq!(tree(&t.root("Uno")), before);
        assert_eq!(tree(&t.root("Dos")), there);
    }
    let jobs = fs::read_dir(t.data().join("jobs")).unwrap();
    let undone = jobs
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".undone."));
    assert_eq!(undone.count(), 0);
}

/// Once the library does not have the location, the disk the journal names
/// decides; a journal that names none says nothing.
#[test]
fn undo_of_a_removed_location_needs_the_disk_of_the_journal() {
    let t = stocked();
    let two = t.id("Dos");
    let (id, _) = game(&t, "Advance");
    let out = t
        .job(&["move", "--game", &id, "--to", &two, "--apply"])
        .output()
        .unwrap();
    let job = job_in(&out.stdout);
    t.library(&["location", "remove", &two, "--forget-games"])
        .assert()
        .success();
    let journal = t.data().join("jobs").join(format!("{job}.jsonl"));
    let text = fs::read_to_string(&journal).unwrap();
    let (header, rest) = text.split_once('\n').unwrap();
    let ours: serde_json::Value = serde_json::from_str(header).unwrap();
    let mut other = ours.clone();
    other["disks"]["root"]["id"] = "uuid:00000000-0000-0000-0000-00000000AWAY".into();
    let mut none = ours.clone();
    none.as_object_mut().unwrap().remove("disks").unwrap();
    let there = tree(&t.root("Dos"));
    for header in [other, none] {
        fs::write(&journal, format!("{header}\n{rest}")).unwrap();
        t.undo(&job)
            .assert()
            .code(3)
            .stderr(contains("nothing was changed").and(contains("library move")));
        assert_eq!(tree(&t.root("Dos")), there);
    }
    fs::write(&journal, format!("{ours}\n{rest}")).unwrap();
    t.undo(&job).assert().success();
    assert!(t.root("Uno").join("GBA/Advance/Advance.gba").exists());
}

#[cfg(unix)]
#[test]
fn resume_on_another_disk_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let t = stocked();
    let two = t.id("Dos");
    let (id, _) = game(&t, "Advance");
    let gba = t.root("Dos").join("GBA");
    let mode = |m| fs::set_permissions(&gba, fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let out = t
        .job(&["move", "--game", &id, "--to", &two, "--apply"])
        .output()
        .unwrap();
    mode(0o755);
    let said = String::from_utf8_lossy(&out.stderr);
    let job = said.split("--resume ").nth(1).unwrap();
    let job = job.split('`').next().unwrap().to_string();
    swap(&t, "Dos");
    let (a, b) = (tree(&t.root("Uno")), tree(&t.root("Dos")));
    t.job(&["move", "--resume", &job]).assert().code(3);
    // The same job through the command that made its journal.
    let mut organize = common::coverly();
    organize
        .args(["organize", "--resume", &job, "--library-dir"])
        .arg(t.db())
        .arg("--data-dir")
        .arg(t.data())
        .arg(t.root("Uno"))
        .assert()
        .code(3);
    assert_eq!((tree(&t.root("Uno")), tree(&t.root("Dos"))), (a, b));
}

#[test]
fn dedupe_resume_on_another_disk_is_refused() {
    let t = shared_game();
    let out = dedupe(&t, &["--apply"]).output().unwrap();
    let job = job_in(&out.stdout);
    swap(&t, "Dos");
    let before = tree(&t.root("Dos"));
    dedupe(&t, &["--resume", &job]).assert().code(3);
    t.undo(&job).assert().code(3);
    assert_eq!(tree(&t.root("Dos")), before);
}

/// One folder added under two names is not two copies of its games.
#[cfg(unix)]
#[test]
fn one_folder_under_two_names_keeps_its_games() {
    let t = Two::new();
    fs::remove_dir(t.root("Dos")).unwrap();
    std::os::unix::fs::symlink(t.root("Uno"), t.root("Dos")).unwrap();
    t.put("Uno", "GBA/Wario/Wario.gba", &fx::gba_tagged(1));
    t.scan();
    let before = tree(&t.root("Uno"));
    dedupe(&t, &[])
        .assert()
        .success()
        .stdout(contains("one file seen in two places"));
    dedupe(&t, &["--apply"]).assert().success();
    assert_eq!(tree(&t.root("Uno")), before);
}
