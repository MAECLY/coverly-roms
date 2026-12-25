//! `coverly covers`: the pictures a frontend does not see, and moving them
//! to the folder it reads.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use predicates::prelude::*;
use predicates::str::contains;
use tempfile::TempDir;

fn put(root: &Path, rel: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, rel).unwrap();
}

/// An ES-DE card as 0.6.0 filled it.
fn card() -> TempDir {
    let lib = TempDir::new().unwrap();
    for f in [
        "ROMs/a2600/Pong.a26",
        "ROMs/a2600/Pitfall.a26",
        "ROMs/snes/Zelda.sfc",
        "downloaded_media/a2600/covers/Pong.png",
        "downloaded_media/a2600/covers/Pitfall.png",
        "downloaded_media/snes/covers/Zelda.png",
    ] {
        put(lib.path(), f);
    }
    lib
}

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                out.insert(e.path(), Vec::new());
                dirs.push(e.path());
            } else {
                out.insert(e.path(), fs::read(e.path()).unwrap());
            }
        }
    }
    out
}

fn covers(root: &Path, data: &Path) -> Command {
    let mut cmd = common::coverly();
    cmd.arg("covers").arg(root).arg("--data-dir").arg(data);
    cmd
}

#[test]
fn it_only_says_what_it_would_move() {
    let (lib, data) = (card(), TempDir::new().unwrap());
    let before = tree(lib.path());
    covers(lib.path(), data.path())
        .assert()
        .success()
        .stdout(contains("a2600").and(contains("downloaded_media/atari2600/covers")))
        .stdout(contains("2 pictures").and(contains("--apply")));
    let out = covers(lib.path(), data.path())
        .arg("--json")
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["profile"], "esde");
    assert_eq!(v["applied"], false);
    assert_eq!(v["moves"].as_array().unwrap().len(), 2);
    let first = &v["moves"][0];
    assert_eq!(first["to"], "downloaded_media/atari2600/covers/Pitfall.png");
    assert_eq!(first["from"], "downloaded_media/a2600/covers/Pitfall.png");
    assert_eq!(tree(lib.path()), before);
    assert!(!data.path().join("jobs").exists());
}

#[test]
fn with_apply_they_move_and_undo_returns_them() {
    let (lib, data) = (card(), TempDir::new().unwrap());
    let before = tree(lib.path());
    covers(lib.path(), data.path())
        .arg("--apply")
        .assert()
        .success()
        .stdout(contains("Moved 2 pictures").and(contains("coverly undo")));
    let new = "downloaded_media/atari2600/covers/Pong.png";
    assert!(lib.path().join(new).is_file());
    assert!(!lib.path().join("downloaded_media/a2600").exists());
    let undo = |args: &[&str]| {
        let mut cmd = common::coverly();
        cmd.arg("undo")
            .arg("--data-dir")
            .arg(data.path())
            .args(args);
        cmd
    };
    undo(&["--list"])
        .assert()
        .success()
        .stdout(contains("covers"));
    undo(&[])
        .assert()
        .success()
        .stdout(contains("Undid covers job").and(contains("moved back 2 pictures\n")));
    assert_eq!(tree(lib.path()), before);
}

/// muOS shows a cover at its own size: a large one is reduced as it moves.
#[test]
fn on_muos_it_says_that_large_covers_are_reduced() {
    let (lib, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    put(lib.path(), "ROMS/snes/Zelda.sfc");
    put(lib.path(), "MUOS/info/catalogue/snes/box/Zelda.png");
    covers(lib.path(), data.path())
        .assert()
        .success()
        .stdout(contains("Nintendo SNES - SFC/box").and(contains("reduced to 250x360")));
    covers(lib.path(), data.path())
        .arg("--json")
        .assert()
        .success()
        .stdout(contains("max_size"));
}

#[test]
fn what_stays_is_said_with_its_reason() {
    let data = TempDir::new().unwrap();
    let lib = TempDir::new().unwrap();
    for f in [
        "ROMS/NGP/Sonic.ngp",
        "ROMS/NGPC/Sonic.ngc",
        "MUOS/info/catalogue/ngp/box/Sonic.png",
        "MUOS/info/catalogue/ngpc/box/Sonic.png",
    ] {
        put(lib.path(), f);
    }
    covers(lib.path(), data.path())
        .assert()
        .success()
        .stdout(contains("1 stays").and(contains("two games want that name")));
}

#[test]
fn nothing_to_move_is_code_0() {
    let (lib, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    put(lib.path(), "ROMs/snes/Zelda.sfc");
    put(lib.path(), "downloaded_media/snes/covers/Zelda.png");
    for apply in [false, true] {
        let mut cmd = covers(lib.path(), data.path());
        if apply {
            cmd.arg("--apply");
        }
        cmd.assert()
            .success()
            .stdout(contains("Every picture is where ES-DE looks"));
    }
    assert!(!data.path().join("jobs").exists());
}

#[test]
fn fill_mentions_them_and_downloads_none() {
    let (lib, data) = (card(), TempDir::new().unwrap());
    let server = coverly_core::net::testing::MockServer::start();
    server.serve_libretro_root(&[]);
    let before = tree(lib.path());
    let url = server.url("");
    let mut cmd = common::coverly();
    cmd.arg("fill")
        .arg(lib.path())
        .args(["--apply", "--sources", "libretro", "--media", "cover"])
        .args(["--libretro-url", &url, "--libretro-raw-url", &url])
        .args(["--database-url", &url])
        .arg("--data-dir")
        .arg(data.path())
        .arg("--cache-dir")
        .arg(data.path().join("cache"));
    cmd.assert().success().stderr(
        contains("2 pictures are where ES-DE doesn't look").and(contains("coverly covers")),
    );
    assert_eq!(tree(lib.path()), before);
}

#[cfg(unix)]
#[test]
fn names_with_control_characters_are_safe() {
    let (lib, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let name = "Po\u{1b}[2Jng\nfake";
    put(lib.path(), &format!("ROMs/a2600/{name}.a26"));
    put(
        lib.path(),
        &format!("downloaded_media/a2600/covers/{name}.png"),
    );
    let out = covers(lib.path(), data.path()).output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        !text.contains('\u{1b}') && !text.contains("\nfake"),
        "{text}"
    );
}
