//! `coverly library tag` end to end (tanda C spec §7.3): list with counts,
//! rename, delete (asks; --yes without a terminal) and undo.

mod common;

use std::fs;
use std::path::PathBuf;

use assert_cmd::Command;
use predicates::str::contains;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    location: String,
}

impl Fx {
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        for rel in [
            "SFC/Chrono Trigger (USA).sfc",
            "SFC/Super Metroid (Japan).sfc",
        ] {
            let p = base.join("ROMS").join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, rel.as_bytes()).unwrap();
        }
        let mut f = Fx {
            _tmp: tmp,
            base,
            location: String::new(),
        };
        f.library(&["create", "--name", "Mi biblioteca", "--location"])
            .arg(f.base.join("ROMS"))
            .assert()
            .success();
        f.library(&["scan"]).assert().success();
        let out = f.library(&["status", "--json"]).output().unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        f.location = v["roots"][0]["id"].as_str().unwrap().to_string();
        f
    }

    fn library(&self, args: &[&str]) -> Command {
        let mut cmd = common::coverly();
        cmd.arg("library")
            .arg("--library-dir")
            .arg(self.base.join("app/library"))
            .args(args);
        cmd
    }

    fn tag_game(&self, rel: &str, name: &str) {
        self.library(&[
            "game",
            "tag",
            "--location",
            &self.location,
            "--path",
            rel,
            "--add",
            name,
        ])
        .assert()
        .success();
    }

    fn list(&self) -> serde_json::Value {
        let out = self.library(&["tag", "list", "--json"]).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

fn undo_id(stdout: &[u8]) -> String {
    let text = String::from_utf8_lossy(stdout);
    text.split("undo id ")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .unwrap_or_else(|| panic!("no undo id in {text}"))
        .to_string()
}

#[test]
fn tag_list_rename_delete_undo() {
    let f = Fx::new();
    f.library(&["tag", "list"])
        .assert()
        .success()
        .stdout(contains("no tags yet"));
    f.tag_game("SFC/Chrono Trigger (USA).sfc", "Difícil");
    f.tag_game("SFC/Super Metroid (Japan).sfc", "Difícil");
    f.tag_game("SFC/Super Metroid (Japan).sfc", "Con amigos");
    let v = f.list();
    assert_eq!(v[0]["name"], "Con amigos");
    assert_eq!(v[0]["games"], 1);
    assert_eq!(v[1]["name"], "Difícil");
    assert_eq!(v[1]["games"], 2);
    f.library(&["tags", "list"])
        .assert()
        .success()
        .stdout(contains("Difícil  (2 games)"));
    let out = f
        .library(&["tag", "rename", "difícil", "Muy difícil"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let undo = undo_id(&out.stdout);
    assert_eq!(f.list()[1]["name"], "Muy difícil");
    f.library(&["tag", "undo", &undo]).assert().success();
    assert_eq!(f.list()[1]["name"], "Difícil");
    f.library(&["tag", "rename", "Difícil", "con AMIGOS"])
        .assert()
        .code(2)
        .stderr(contains("tag-exists"));
    let out = f
        .library(&["tag", "delete", "Difícil", "--yes"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let undo = undo_id(&out.stdout);
    assert_eq!(f.list().as_array().unwrap().len(), 1);
    f.library(&["tag", "undo", &undo]).assert().success();
    assert_eq!(f.list()[1]["games"], 2, "members come back with the tag");
    f.library(&["tag", "undo", &undo])
        .assert()
        .code(2)
        .stderr(contains("undo-expired"));
    f.library(&["tag", "rename", "Nope", "X"])
        .assert()
        .code(2)
        .stderr(contains("unknown-tag"));
}

#[test]
fn tag_delete_needs_yes_without_tty() {
    let f = Fx::new();
    f.tag_game("SFC/Chrono Trigger (USA).sfc", "Difícil");
    f.library(&["tag", "delete", "Difícil"])
        .write_stdin("y\n")
        .assert()
        .code(2)
        .stderr(contains("--yes"));
    assert_eq!(f.list().as_array().unwrap().len(), 1, "nothing deleted");
}
