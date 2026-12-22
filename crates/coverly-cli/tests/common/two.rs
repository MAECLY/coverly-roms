//! A library with two locations in temp folders, for the storage and move
//! commands. Both are on one disk, so the one-per-disk rule is off.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;
use tempfile::TempDir;

pub struct Two {
    _tmp: TempDir,
    pub base: PathBuf,
}

impl Two {
    /// Locations `Uno` (the main one) and `Dos`, still empty.
    pub fn new() -> Two {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let two = Two { _tmp: tmp, base };
        for name in ["Uno", "Dos"] {
            fs::create_dir_all(two.root(name)).unwrap();
        }
        two.library(&["create", "--name", "Mi biblioteca"])
            .arg("--location")
            .arg(two.root("Uno"))
            .arg("--location")
            .arg(two.root("Dos"))
            .assert()
            .success();
        two
    }

    pub fn root(&self, name: &str) -> PathBuf {
        self.base.join(name)
    }

    pub fn put(&self, name: &str, rel: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root(name).join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        let old = filetime::FileTime::from_unix_time(1_600_000_000, 0);
        filetime::set_file_mtime(&path, old).unwrap();
        path
    }

    pub fn data(&self) -> PathBuf {
        self.base.join("app")
    }

    pub fn db(&self) -> PathBuf {
        self.data().join("library")
    }

    /// `coverly library <args…>` on this library.
    pub fn library(&self, args: &[&str]) -> Command {
        let mut cmd = crate::common::coverly();
        cmd.env("COVERLY_TEST_MANY_PER_DISK", "1")
            .arg("library")
            .arg("--library-dir")
            .arg(self.db())
            .args(args);
        cmd
    }

    /// The same, for the commands that keep a journal.
    pub fn job(&self, args: &[&str]) -> Command {
        let mut cmd = self.library(args);
        cmd.arg("--data-dir").arg(self.data());
        cmd
    }

    pub fn undo(&self, job: &str) -> Command {
        let mut cmd = crate::common::coverly();
        cmd.args(["undo", "--job", job, "--library-dir"])
            .arg(self.db())
            .arg("--data-dir")
            .arg(self.data());
        cmd
    }

    pub fn scan(&self) {
        self.library(&["scan"]).assert().success();
    }

    pub fn json(&self, args: &[&str]) -> Value {
        let out = self.library(args).output().unwrap();
        serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
    }

    pub fn id(&self, name: &str) -> String {
        let v = self.json(&["status", "--json"]);
        let path = self.root(name);
        let roots = v["roots"].as_array().unwrap();
        let root = roots
            .iter()
            .find(|r| r["path"].as_str().map(Path::new) == Some(&path));
        root.unwrap()["id"].as_str().unwrap().to_string()
    }

    /// Takes the disk of `name` away, or brings it back.
    pub fn unplug(&self, name: &str) {
        fs::rename(self.root(name), self.base.join(format!("{name}-away"))).unwrap();
    }

    pub fn plug(&self, name: &str) {
        fs::rename(self.base.join(format!("{name}-away")), self.root(name)).unwrap();
    }
}

/// Every file below `dir` with its bytes.
pub fn tree(dir: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else {
                out.insert(p.clone(), fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// The job id a report prints as `(job ID)` or `--job ID`.
pub fn job_in(stdout: &[u8]) -> String {
    let text = String::from_utf8_lossy(stdout);
    let rest = text
        .split("--job ")
        .nth(1)
        .unwrap_or_else(|| panic!("no job in {text}"));
    rest.chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}
