//! `coverly library export` and `coverly library import FILE.coverly-library`
//! end to end on temp folders (tanda D spec T19–T24).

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
}

impl Fx {
    /// A library on `ROMS` holding one SNES game, scanned.
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let rom = base.join("ROMS/SFC/Chrono Test (USA).sfc");
        fs::create_dir_all(rom.parent().unwrap()).unwrap();
        fs::write(&rom, vec![7u8; 8192]).unwrap();
        let f = Fx { _tmp: tmp, base };
        f.at(
            "app/library",
            &["create", "--name", "Mi biblioteca", "--location"],
        )
        .arg(f.base.join("ROMS"))
        .assert()
        .success();
        f.at("app/library", &["scan"]).assert().success();
        f
    }

    /// `coverly library <args…> --library-dir <base>/<dir>`.
    fn at(&self, dir: &str, args: &[&str]) -> Command {
        let mut cmd = common::coverly();
        cmd.arg("library")
            .arg("--library-dir")
            .arg(self.base.join(dir))
            .args(args);
        cmd
    }

    fn file(&self) -> PathBuf {
        self.base.join("out/Mi biblioteca.coverly-library")
    }

    fn export(&self) -> PathBuf {
        fs::create_dir_all(self.base.join("out")).unwrap();
        self.at("app/library", &["export"])
            .arg(self.file())
            .assert()
            .success()
            .stdout(contains("exported 1 games"));
        self.file()
    }
}

/// Every file under `root` with its bytes.
fn bytes(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    if !root.exists() {
        return out;
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p.clone());
                out.insert(p, Vec::new());
            } else {
                out.insert(p.clone(), fs::read(&p).unwrap());
            }
        }
    }
    out
}

#[test]
fn export_writes_file_and_refuses_overwrite_without_force() {
    let f = Fx::new();
    let file = f.export();
    let first = fs::read(&file).unwrap();
    f.at("app/library", &["export"])
        .arg(&file)
        .assert()
        .code(2)
        .stderr(contains("--force"));
    assert_eq!(fs::read(&file).unwrap(), first);
    let out = f
        .at("app/library", &["export", "--force", "--no-art", "--json"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["games"], 1);
    assert_eq!(v["art"], 0);
    // Never inside a location.
    f.at("app/library", &["export"])
        .arg(f.base.join("ROMS/inside.coverly-library"))
        .assert()
        .code(2)
        .stderr(contains("forbidden-dir"));
    assert!(!f.base.join("ROMS/inside.coverly-library").exists());
}

#[test]
fn import_preview_writes_nothing() {
    let f = Fx::new();
    let file = f.export();
    // An empty library is a valid target.
    let empty = f.base.join("EMPTY");
    fs::create_dir_all(&empty).unwrap();
    f.at("other", &["create", "--name", "Vacía", "--location"])
        .arg(&empty)
        .assert()
        .success();
    let before = bytes(&f.base.join("other"));
    f.at("other", &["import"])
        .arg(&file)
        .assert()
        .success()
        .stdout(contains("«Mi biblioteca»"))
        .stdout(contains("1 games"))
        .stdout(contains("dry run: nothing changed"));
    assert_eq!(bytes(&f.base.join("other")), before);
    // No library folder at all: none is left behind.
    f.at("fresh", &["import", "--json"])
        .arg(&file)
        .assert()
        .success()
        .stdout(contains("\"applied\": false"));
    assert!(!f.base.join("fresh").exists());
}

#[test]
fn import_apply_into_empty_dir() {
    let f = Fx::new();
    let file = f.export();
    f.at("fresh", &["import", "--apply"])
        .arg(&file)
        .assert()
        .success()
        .stdout(contains("imported:"));
    f.at("fresh", &["status"])
        .assert()
        .success()
        .stdout(contains("Mi biblioteca"));
}

#[test]
fn import_into_non_empty_exit_2() {
    let f = Fx::new();
    let file = f.export();
    let before = bytes(&f.base.join("app/library"));
    f.at("app/library", &["import", "--apply"])
        .arg(&file)
        .assert()
        .code(2)
        .stderr(contains("library-not-empty"));
    assert_eq!(bytes(&f.base.join("app/library")).len(), before.len());
}

#[test]
fn backup_file_with_move_flag_exit_2() {
    let f = Fx::new();
    let file = f.export();
    for flag in [
        vec!["--move"],
        vec!["--location", "r-1"],
        vec!["--duplicates", "report"],
        vec!["--offline"],
    ] {
        f.at("fresh", &["import"])
            .arg(&file)
            .args(&flag)
            .assert()
            .code(2)
            .stderr(contains("for a folder import").and(contains(flag[0])));
    }
    assert!(!f.base.join("fresh").exists());
}

#[test]
fn folder_import_unchanged() {
    let f = Fx::new();
    let src = f.base.join("SRC/SFC");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("Other Test (USA).sfc"), vec![9u8; 8192]).unwrap();
    // A folder keeps meaning a folder import (a dry run by default).
    f.at("app/library", &["import"])
        .arg(f.base.join("SRC"))
        .assert()
        .success()
        .stdout(contains("dry run").or(contains("Dry run")));
    assert!(f.base.join("SRC/SFC/Other Test (USA).sfc").exists());
    f.at("app/library", &["import", "--json"])
        .arg(f.base.join("SRC"))
        .assert()
        .code(2);
}
