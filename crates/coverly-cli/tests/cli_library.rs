//! `coverly library` end to end on temp folders (library spec §7.3):
//! create, list, status, add-root, scan and import, never online.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use coverly_core::identify::sniff::fixtures as fx;
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
}

impl Fx {
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(base.join("ROMS")).unwrap();
        Fx { _tmp: tmp, base }
    }

    fn db(&self) -> PathBuf {
        self.base.join("app/library")
    }

    fn root(&self) -> PathBuf {
        self.base.join("ROMS")
    }

    /// `coverly library <args…> --library-dir <db>`.
    fn library(&self, args: &[&str]) -> Command {
        let mut cmd = common::coverly();
        cmd.arg("library")
            .arg("--library-dir")
            .arg(self.db())
            .args(args);
        cmd
    }

    /// `coverly library import <args…>` with private data and cache dirs.
    fn import(&self, args: &[&str]) -> Command {
        let mut cmd = self.library(&["import"]);
        cmd.args(args)
            .arg("--offline")
            .arg("--data-dir")
            .arg(self.base.join("data"))
            .arg("--cache-dir")
            .arg(self.base.join("cache"));
        cmd
    }

    fn create(&self) {
        self.library(&["create", "--name", "Mi biblioteca", "--root"])
            .arg(self.root())
            .assert()
            .success();
    }

    fn status(&self) -> serde_json::Value {
        let out = self.library(&["status", "--json"]).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

/// `coverly_core::library::MANY_PER_DISK_ENV`: every folder of these
/// tests is on one disk, so a test build can turn the disk rule off.
const MANY_PER_DISK_ENV: &str = "COVERLY_TEST_MANY_PER_DISK";

fn write_old(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
    let old = filetime::FileTime::from_unix_time(1_600_000_000, 0);
    filetime::set_file_mtime(path, old).unwrap();
}

fn pile(base: &Path) -> PathBuf {
    let pile = base.join("pile");
    write_old(&pile.join("Game A.gba"), &fx::gba_tagged(1));
    write_old(&pile.join("Game B.gb"), &fx::gb_tagged(0x00, 2));
    pile
}

#[test]
fn a_root_given_as_the_folder_around_roms_is_its_roms() {
    let f = Fx::new();
    write_old(&f.root().join("GBA/Alpha (USA).gba"), &fx::gba_tagged(1));
    f.library(&["create", "--name", "Mi biblioteca", "--root"])
        .arg(&f.base)
        .assert()
        .success();
    assert_eq!(
        f.status()["roots"][0]["path"],
        f.root().display().to_string()
    );
}

/// Sorted relative paths of every file under `root`.
fn files(root: &Path) -> Vec<String> {
    fn visit(root: &Path, dir: &Path, out: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                visit(root, &p, out);
            } else {
                out.push(p.strip_prefix(root).unwrap().to_string_lossy().into_owned());
            }
        }
    }
    let mut out = Vec::new();
    visit(root, root, &mut out);
    out.sort();
    out
}

#[test]
fn create_then_status_json() {
    let f = Fx::new();
    f.create();
    let v = f.status();
    assert_eq!(v["library"]["name"], "Mi biblioteca");
    assert_eq!(v["library"]["layout"], "coverly-library");
    let roots = v["roots"].as_array().unwrap();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0]["state"], "online");
    assert_eq!(roots[0]["main"], true);
    assert_eq!(roots[0]["games"], 0);
    assert_eq!(roots[0]["path"], f.root().to_string_lossy().as_ref());
    assert!(v["imports"].as_array().unwrap().is_empty());
    // Nothing was written into the root (D7).
    assert!(files(&f.root()).is_empty());
}

#[test]
fn create_twice_fails() {
    let f = Fx::new();
    f.create();
    let other = f.base.join("Other");
    fs::create_dir_all(&other).unwrap();
    f.library(&["create", "--name", "Otra", "--root"])
        .arg(&other)
        .assert()
        .failure()
        .stderr(contains("already"));
}

#[test]
fn status_without_a_library_says_so() {
    let f = Fx::new();
    f.library(&["status"])
        .assert()
        .failure()
        .stderr(contains("no library"));
    assert!(!f.db().exists(), "nothing created");
}

#[test]
fn list_shows_states() {
    let f = Fx::new();
    f.create();
    f.library(&["list"])
        .assert()
        .success()
        .stdout(contains("online"))
        .stdout(contains("main"));
}

#[test]
fn add_root_nested_refused() {
    let f = Fx::new();
    f.create();
    let inner = f.root().join("SFC");
    fs::create_dir_all(&inner).unwrap();
    f.library(&["add-root"])
        .arg(&inner)
        .assert()
        .code(2)
        .stderr(contains("nested"));
    let arcade = f.base.join("Arcade");
    fs::create_dir_all(&arcade).unwrap();
    f.library(&["add-root"])
        .env(MANY_PER_DISK_ENV, "1")
        .arg(&arcade)
        .assert()
        .success();
    assert_eq!(f.status()["roots"].as_array().unwrap().len(), 2);
}

/// One location per disk (storage spec S22): the refusal says which one
/// is there and how to import the folder into it.
#[test]
fn location_add_same_disk_says_import() {
    let f = Fx::new();
    f.create();
    let id = f.status()["roots"][0]["id"].as_str().unwrap().to_string();
    let other = f.base.join("Descargas");
    fs::create_dir_all(&other).unwrap();
    f.library(&["location", "add"])
        .arg(&other)
        .assert()
        .code(2)
        .stderr(contains("one location per disk"))
        .stderr(contains(f.root().to_string_lossy()))
        .stderr(contains(format!(
            "coverly library import \"{}\" --location {id}",
            other.display()
        )));
    assert_eq!(f.status()["roots"].as_array().unwrap().len(), 1);
}

#[test]
fn create_with_two_folders_of_one_disk_is_refused() {
    let f = Fx::new();
    let other = f.base.join("Otra");
    fs::create_dir_all(&other).unwrap();
    f.library(&["create", "--name", "Mi biblioteca", "--location"])
        .arg(f.root())
        .arg("--location")
        .arg(&other)
        .assert()
        .code(2)
        .stderr(contains("one location per disk"));
}

#[test]
fn scan_syncs_snapshot() {
    let f = Fx::new();
    write_old(&f.root().join("GBA/Game A.gba"), &fx::gba_tagged(1));
    write_old(&f.root().join("GB/Game B.gb"), &fx::gb_tagged(0x00, 2));
    f.create();
    let before: Vec<String> = files(&f.root());
    f.library(&["scan"]).assert().success();
    assert_eq!(files(&f.root()), before, "scan is read-only");
    let v = f.status();
    assert_eq!(v["roots"][0]["games"], 2);
    assert!(v["roots"][0]["last_scan_at"].is_i64());
}

#[test]
fn import_dry_run_writes_nothing() {
    let f = Fx::new();
    f.create();
    let pile = pile(&f.base);
    let before = files(&pile);
    f.import(&[]).arg(&pile).assert().success();
    assert_eq!(files(&pile), before);
    assert!(files(&f.root()).is_empty());
    assert!(!f.base.join("data/jobs").exists(), "no journal");
}

#[test]
fn import_apply_copies_and_prints_job() {
    let f = Fx::new();
    f.create();
    let pile = pile(&f.base);
    let before = files(&pile);
    let out = f.import(&["--apply"]).arg(&pile).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("job "), "{stdout}");
    assert_eq!(files(&pile), before, "copy leaves the source");
    let copied = files(&f.root());
    assert_eq!(copied.len(), 2, "{copied:?}");
    let v = f.status();
    let imports = v["imports"].as_array().unwrap();
    assert_eq!(imports.len(), 1);
    assert_eq!(imports[0]["mode"], "copy");
    assert_eq!(imports[0]["status"], "done");
    assert_eq!(imports[0]["counts"]["copied"], 2);
    assert_eq!(v["roots"][0]["games"], 2, "the root is rescanned");
}

#[test]
fn duplicates_set_aside_without_move_refused() {
    let f = Fx::new();
    f.create();
    let pile = pile(&f.base);
    f.import(&["--duplicates", "set-aside"])
        .arg(&pile)
        .assert()
        .code(2);
}

#[test]
fn import_of_the_library_itself_refused() {
    let f = Fx::new();
    f.create();
    f.import(&[])
        .arg(f.root())
        .assert()
        .code(2)
        .stderr(contains("part of the library"));
    f.import(&[])
        .arg(&f.base)
        .assert()
        .code(2)
        .stderr(contains("inside"));
}

#[test]
fn undo_marks_import_undone() {
    let f = Fx::new();
    f.create();
    let pile = pile(&f.base);
    f.import(&["--apply"]).arg(&pile).assert().success();
    let job = f.status()["imports"][0]["job"]
        .as_str()
        .unwrap()
        .to_string();
    let mut undo = common::coverly();
    undo.args(["undo", "--job", &job, "--data-dir"])
        .arg(f.base.join("data"))
        .arg("--library-dir")
        .arg(f.db())
        .assert()
        .success();
    assert!(files(&f.root()).is_empty());
    assert_eq!(f.status()["imports"][0]["status"], "undone");
}

#[test]
fn location_subcommands_list_add_and_refuse_update_path_when_connected() {
    let f = Fx::new();
    f.create();
    let ext = f.base.join("Ext");
    write_old(&ext.join("GBA/Game C.gba"), &fx::gba_tagged(3));
    f.library(&["location", "add"])
        .env(MANY_PER_DISK_ENV, "1")
        .arg(&ext)
        .assert()
        .success()
        .stdout(contains("online"));
    let out = f.library(&["location", "list"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let listed = String::from_utf8_lossy(&out.stdout);
    assert!(listed.contains("main"), "{listed}");
    assert_eq!(f.status()["roots"].as_array().unwrap().len(), 2);
    let id = f.status()["roots"][1]["id"].as_str().unwrap().to_string();
    // A connected location keeps its path.
    f.library(&["location", "update-path", &id])
        .arg(&ext)
        .assert()
        .code(2)
        .stderr(contains("already connected"));
    f.library(&["location", "remove", &id]).assert().success();
    assert_eq!(f.status()["roots"].as_array().unwrap().len(), 1);
    // The tanda A spelling still works.
    f.library(&["add-root"])
        .env(MANY_PER_DISK_ENV, "1")
        .arg(&ext)
        .assert()
        .success();
    assert_eq!(f.status()["roots"].as_array().unwrap().len(), 2);
}

#[cfg(unix)]
#[test]
fn organize_resume_of_an_import_records_it_in_the_library() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fx::new();
    f.create();
    let pile = pile(&f.base);
    let set_mode = |mode| {
        fs::set_permissions(f.root(), fs::Permissions::from_mode(mode)).unwrap();
    };
    set_mode(0o555);
    let out = f.import(&["--apply"]).arg(&pile).output().unwrap();
    set_mode(0o755);
    assert!(!out.status.success(), "{out:?}");
    let v = f.status();
    assert_eq!(v["imports"][0]["status"], "paused", "{v}");
    let job = v["imports"][0]["job"].as_str().unwrap().to_string();
    let mut resume = common::coverly();
    resume
        .args(["organize", "--resume", &job, "--data-dir"])
        .arg(f.base.join("data"))
        .arg("--cache-dir")
        .arg(f.base.join("cache"))
        .arg("--library-dir")
        .arg(f.db())
        .arg(&pile)
        .assert()
        .success();
    let v = f.status();
    assert_eq!(v["imports"][0]["status"], "done", "{v}");
    assert_eq!(v["roots"][0]["games"], 2, "the location is rescanned");
}

/// Without --location an import follows the rules (storage spec S25) and
/// says how to bring in the rest; a location given by hand takes all.
#[test]
fn import_prints_the_command_for_the_other_location() {
    let f = Fx::new();
    f.create();
    let other = f.base.join("Otra");
    fs::create_dir_all(&other).unwrap();
    f.library(&["location", "add"])
        .env(MANY_PER_DISK_ENV, "1")
        .arg(&other)
        .assert()
        .success();
    let status = f.status();
    let id = |i: usize| status["roots"][i]["id"].as_str().unwrap().to_string();
    coverly_core::library::LibraryDb::open_existing(&f.db())
        .unwrap()
        .unwrap()
        .set_rule("gba", &id(1))
        .unwrap();
    let pile = pile(&f.base);
    let command = format!(
        "coverly library import \"{}\" --location {} --ruled-only",
        pile.display(),
        id(1)
    );
    f.import(&["--location", &id(0)])
        .arg(&pile)
        .assert()
        .success()
        .stdout(contains("--ruled-only").not());
    f.import(&["--apply"])
        .arg(&pile)
        .assert()
        .success()
        .stdout(contains(format!("{command} --apply")));
    let here = files(&f.root());
    assert!(
        here.len() == 1 && here[0].ends_with("Game B.gb"),
        "{here:?}"
    );
    f.import(&["--apply", "--ruled-only", "--location", &id(1)])
        .arg(&pile)
        .assert()
        .success();
    let there = files(&other);
    assert!(
        there.len() == 1 && there[0].ends_with("Game A.gba"),
        "{there:?}"
    );
}
