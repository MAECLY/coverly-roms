//! `coverly library play` end to end (tanda C spec §7.3): a dry run writes
//! nothing, --apply writes and prints the undo id, undo takes it back,
//! name-only matches need a flag, the files read are never changed and a
//! key file is refused by its name.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    location: String,
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../coverly-core/tests/fixtures/play")
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

/// Every file under `dir` with its bytes.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.insert(p.clone(), fs::read(&p).unwrap());
            }
        }
    }
    out
}

impl Fx {
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        for rel in [
            "SFC/Chrono Trigger (USA).sfc",
            "SFC/Super Metroid (Japan, USA) (En,Ja).sfc",
        ] {
            let p = base.join("ROMS").join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, rel.as_bytes()).unwrap();
        }
        copy_dir(&fixtures(), &base.join("play"));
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

    fn play(&self, rel: &str, from: &str, args: &[&str]) -> Command {
        let mut cmd = self.library(&["play", "import"]);
        cmd.arg(self.base.join("play").join(rel))
            .args(["--from", from, "--utc-offset", "+00:00"])
            .args(args);
        cmd
    }

    fn player(&self, rel: &str) -> serde_json::Value {
        let out = self
            .library(&[
                "game",
                "state",
                "--location",
                &self.location,
                "--path",
                rel,
                "--json",
            ])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        v["player"].clone()
    }
}

fn field(player: &serde_json::Value, name: &str) -> serde_json::Value {
    player
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["field"] == name)
        .unwrap()
        .clone()
}

#[test]
fn play_import_dry_run_writes_nothing() {
    let f = Fx::new();
    let lib = snapshot(&f.base.join("app/library"));
    let files = snapshot(&f.base.join("play"));
    f.play("esde", "esde", &[])
        .assert()
        .success()
        .stdout(contains("Chrono Trigger (USA)"))
        .stdout(contains("[path]"))
        .stdout(contains("dry run: nothing was written"));
    assert_eq!(snapshot(&f.base.join("app/library")), lib);
    assert_eq!(snapshot(&f.base.join("play")), files);
}

#[test]
fn play_import_apply_and_undo() {
    let f = Fx::new();
    let files = snapshot(&f.base.join("play"));
    let out = f.play("esde", "esde", &["--apply"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let undo = text
        .split("undo id ")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .unwrap()
        .to_string();
    let p = f.player("SFC/Chrono Trigger (USA).sfc");
    assert_eq!(field(&p, "status")["value"], "played");
    assert_eq!(field(&p, "status")["source"], "esde");
    assert_eq!(field(&p, "play_count")["value"], 9);
    // 2026-12-02 21:15:09 at +00:00.
    assert_eq!(field(&p, "last_played")["value"], 1_796_246_109);
    f.library(&["play", "undo", &undo]).assert().success();
    let p = f.player("SFC/Chrono Trigger (USA).sfc");
    assert_eq!(field(&p, "status")["value"], "not-played");
    f.library(&["play", "undo", &undo])
        .assert()
        .code(2)
        .stderr(contains("undo-expired"));
    assert_eq!(snapshot(&f.base.join("play")), files);
}

#[test]
fn name_matches_need_flag() {
    let f = Fx::new();
    // Runtime logs only carry a name: matched by name, left out by default.
    f.play("logs", "retroarch-logs", &["--apply"])
        .assert()
        .success()
        .stdout(contains("[name only]"))
        .stdout(contains("--include-name-matches"))
        .stdout(contains("imported 0 games"));
    f.play(
        "logs",
        "retroarch-logs",
        &["--apply", "--include-name-matches"],
    )
    .assert()
    .success()
    .stdout(contains("imported 0 games").not());
    let p = f.player("SFC/Chrono Trigger (USA).sfc");
    assert_eq!(field(&p, "play_time")["source"], "retroarch");
}

#[test]
fn utc_offset_flag_parses_and_bad_value_exits_2() {
    let f = Fx::new();
    let out = f
        .library(&["play", "import"])
        .arg(f.base.join("play/esde"))
        .args(["--from", "esde", "--utc-offset", "-05:30", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let chrono = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["label"] == "Chrono Trigger")
        .unwrap()
        .clone();
    assert_eq!(chrono["last_played"], 1_796_246_109 + 5 * 3600 + 1800);
    f.library(&["play", "import"])
        .arg(f.base.join("play/esde"))
        .args(["--from", "esde", "--utc-offset", "+15:00"])
        .assert()
        .code(2)
        .stderr(contains("bad-play-value"));
    f.library(&["play", "import"])
        .arg(f.base.join("play/esde"))
        .args(["--from", "launchbox"])
        .assert()
        .code(2);
}

#[test]
fn key_file_path_refused() {
    let f = Fx::new();
    let keys = f.base.join("prod.keys");
    // Never opened: a directory with the name would fail differently.
    f.library(&["play", "import"])
        .arg(&keys)
        .args(["--from", "esde"])
        .assert()
        .code(2)
        .stderr(contains("import-format"));
    assert!(!keys.exists());
}
