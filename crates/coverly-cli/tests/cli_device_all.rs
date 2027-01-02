//! `coverly device all`, and where `library game show` says that a game is,
//! on folders that play the part of cards.

mod common;
#[path = "../../coverly-core/tests/devices_fx/mod.rs"]
mod devices_fx;

use std::path::PathBuf;

use assert_cmd::Command;
use coverly_core::library::LibraryDb;
use devices_fx::{noise, put, tree, T};
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use serde_json::{json, Value};
use tempfile::TempDir;

struct Cards {
    _tmp: TempDir,
    base: PathBuf,
}

impl Cards {
    /// A library with `A` and `B` of `gba` and `C` of `nes`.
    fn new() -> Cards {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let c = Cards { _tmp: tmp, base };
        c.put("Library", "gba/A.gba", 500);
        c.put("Library", "gba/B.gba", 600);
        c.put("Library", "nes/C.nes", 700);
        c.run(&["library", "create", "--name", "Mine"])
            .arg("--location")
            .arg(c.volume("Library"))
            .assert()
            .success();
        c.run(&["library", "scan"]).assert().success();
        c
    }

    fn volume(&self, name: &str) -> PathBuf {
        self.base.join("volumes").join(name)
    }

    fn put(&self, volume: &str, rel: &str, size: usize) {
        put(&self.volume(volume), rel, &noise(size), T);
    }

    fn run(&self, args: &[&str]) -> Command {
        let mut cmd = common::coverly();
        cmd.env("COVERLY_TEST_VOLUMES", self.base.join("volumes"))
            .args(args)
            .arg("--library-dir")
            .arg(self.base.join("app/library"));
        if args[0] == "device" {
            cmd.arg("--cache-dir").arg(self.base.join("app/cache"));
        }
        cmd
    }

    fn all(&self, args: &[&str]) -> Command {
        self.run(&[&["device", "all"], args].concat())
    }

    fn value(mut cmd: Command) -> Value {
        let out = cmd.arg("--json").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// The card `volume`, called `name`, read or not.
    fn add(&self, volume: &str, name: &str, read: bool) -> String {
        std::fs::create_dir_all(self.volume(volume).join("roms")).unwrap();
        put(&self.volume(volume), "system/batocera.conf", b"", T);
        let path = self.volume(volume);
        let mut cmd = self.run(&["device", "add", path.to_str().unwrap(), "--name", name]);
        cmd.args(["--other-folder", "--not-same"]);
        let id = Cards::value(cmd)["device"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        if read {
            self.compare(&id);
        } else {
            // As one whose first read was stopped.
            let db = LibraryDb::open(&self.base.join("app/library")).unwrap();
            let sql = "UPDATE device_storages SET last_read_at = NULL WHERE device_id = ?1";
            db.conn().execute(sql, [&id]).unwrap();
            let sql = "DELETE FROM device_games WHERE storage_id IN
                       (SELECT id FROM device_storages WHERE device_id = ?1)";
            db.conn().execute(sql, [&id]).unwrap();
        }
        id
    }

    /// So few files do not say which card it is.
    fn compare(&self, id: &str) {
        Cards::value(self.run(&["device", "compare", id, "--same-as", id]));
    }

    fn titles(&self, args: &[&str]) -> Vec<String> {
        let v = Cards::value(self.all(args));
        (v["rows"].as_array().unwrap().iter())
            .map(|r| r["title"].as_str().unwrap().to_string())
            .collect()
    }
}

/// Uno has `A`, and `Hack` of its own; Dos was never read.
fn two() -> (Cards, String, String) {
    let c = Cards::new();
    c.put("Uno", "roms/gba/A.gba", 500);
    c.put("Uno", "roms/gba/Hack.gba", 900);
    c.put("Dos", "roms/gba/B.gba", 600);
    let (uno, dos) = (c.add("Uno", "Uno", true), c.add("Dos", "Dos", false));
    (c, uno, dos)
}

#[test]
fn one_table_with_a_column_for_each() {
    let (c, uno, dos) = two();
    let before = tree(&c.base.join("volumes"));
    let v = Cards::value(c.all(&[]));
    assert_eq!(v["devices"][0]["id"], *uno);
    assert!(v["devices"][0]["last_read_at"].is_i64());
    assert_eq!(v["devices"][1]["id"], *dos);
    assert!(v["devices"][1]["last_read_at"].is_null());
    assert_eq!(v["rows"][0]["cells"], json!(["same", "never-read"]));
    assert_eq!(v["total"], 4);
    let text = contains("GAME")
        .and(contains("Uno"))
        .and(contains("never read"))
        .and(contains("not-there"))
        .and(contains("4 games"));
    c.all(&[]).assert().success().stdout(text);
    assert_eq!(tree(&c.base.join("volumes")), before);
    // It needs no card.
    std::fs::rename(c.volume("Uno"), c.base.join("away")).unwrap();
    assert_eq!(c.titles(&[]), ["A", "B", "C", "Hack"]);
}

#[test]
fn each_filter() {
    let (c, uno, _) = two();
    assert_eq!(c.titles(&["--in", &uno]), ["A", "Hack"]);
    assert_eq!(c.titles(&["--nowhere"]), ["B", "C"]);
    assert_eq!(c.titles(&["--only-on-devices"]), ["Hack"]);
    assert!(c.titles(&["--different"]).is_empty());
    assert_eq!(c.titles(&["--system", "NES"]), ["C"]);
    assert_eq!(c.titles(&["--search", "hac"]), ["Hack"]);
    assert_eq!(c.titles(&["--limit", "2"]), ["A", "B"]);
    (c.all(&["--limit", "2"]).assert().success()).stdout(contains("2 of 4 games"));
    // What it cannot know.
    (c.all(&["--nowhere"]).assert().success()).stdout(contains("Dos was never read"));
    for wrong in [
        &["--nowhere", "--different"][..],
        &["--in", "nope"],
        &["--system", "nope"],
        &["--in", &uno, "--nowhere"],
    ] {
        c.all(wrong).assert().code(2);
    }
}

#[test]
fn what_may_be_there_is_said() {
    let c = Cards::new();
    let mut other = noise(70_000);
    c.put("Library", "gba/Big.gba", 70_000);
    c.run(&["library", "scan"]).assert().success();
    other[10] ^= 1;
    put(&c.volume("Uno"), "roms/gba/Big.gba", &other, T);
    c.add("Uno", "Uno", true);
    assert_eq!(c.titles(&["--nowhere"]), ["A", "B", "C"]);
    (c.all(&["--nowhere"]).assert().success()).stdout(contains("1 game may be on Uno"));
}

#[test]
fn a_change_of_the_library_is_compared_again() {
    let (c, uno, _) = two();
    // `A` goes: what was said of it no longer holds, and no card is needed.
    std::fs::remove_file(c.volume("Library").join("gba/A.gba")).unwrap();
    c.put("Library", "gba/New.gba", 1200);
    c.run(&["library", "scan"]).assert().success();
    assert_eq!(c.titles(&["--only-on-devices"]), ["A", "Hack"]);
    // Nobody read the new one yet, so it may be one of the card's.
    assert!(!c.titles(&["--nowhere"]).contains(&"New".to_string()));
    (c.all(&["--nowhere"]).assert().success()).stdout(contains("may be on Uno"));
    c.compare(&uno);
    assert!(c.titles(&["--nowhere"]).contains(&"New".to_string()));
}

#[test]
fn without_devices() {
    let c = Cards::new();
    (c.all(&[]).assert().success()).stdout(contains("No devices"));
    assert_eq!(Cards::value(c.all(&[]))["devices"], json!([]));
}

#[test]
fn a_name_cannot_move_the_cursor() {
    let (c, uno, _) = two();
    c.put("Uno", "roms/gba/Bad\u{9b}2Jname.gba", 950);
    let set = ["device", "set", &uno, "--name", "U\u{9b}2Jno"];
    // Either it is not taken, or it is not printed.
    c.run(&set).output().unwrap();
    c.compare(&uno);
    c.all(&[]).assert().success().stdout(contains("2Jname"));
    let out = c.all(&[]).output().unwrap();
    assert!(!String::from_utf8(out.stdout).unwrap().contains('\u{9b}'));
}

#[test]
fn the_sheet_of_a_game_says_where_it_is() {
    let (c, ..) = two();
    let rows = Cards::value(c.all(&[]))["rows"].clone();
    let id = |title: &str| {
        let row = (rows.as_array().unwrap().iter()).find(|r| r["title"] == title);
        row.unwrap()["game"].as_str().unwrap().to_string()
    };
    let show = |title: &str| c.run(&["library", "game", "show", "--game", &id(title)]);
    (show("A").assert().success()).stdout(contains("On: Uno"));
    (show("C").assert().success()).stdout(contains("On: ").not());
    let v = Cards::value(show("A"));
    assert_eq!(v["devices"]["on"][0]["nickname"], "Uno");
    assert_eq!(v["devices"]["maybe"], json!([]));
}

/// What a filter leaves out because nobody knows is told, in both outputs.
#[test]
fn a_device_that_was_never_read_is_not_empty() {
    let (c, uno, dos) = two();
    let text = contains("No games to show").and(contains("Dos was never read"));
    c.all(&["--in", &dos]).assert().success().stdout(text);
    (c.all(&["--in", &uno]).assert().success()).stdout(contains("Dos").count(1));
    let v = Cards::value(c.all(&["--nowhere"]));
    assert_eq!(
        v["not_known"],
        json!([{
            "id": dos, "nickname": "Dos", "never_read": true, "maybe": 0, "unsettled": 0
        }])
    );
}

#[test]
fn what_is_known_of_a_device_says_what_may_be_there() {
    let c = Cards::new();
    let mut other = noise(70_000);
    c.put("Library", "gba/Big.gba", 70_000);
    c.run(&["library", "scan"]).assert().success();
    other[10] ^= 1;
    put(&c.volume("Uno"), "roms/gba/Big.gba", &other, T);
    let uno = c.add("Uno", "Uno", true);
    let text = contains("No games to show").and(contains("1 game may be on Uno"));
    c.all(&["--in", &uno]).assert().success().stdout(text);
    let v = Cards::value(c.all(&["--nowhere"]));
    assert_eq!(v["not_known"][0]["maybe"], 1);
}

/// A loose file of the size of one that is in a zip may be that one.
#[test]
fn a_game_that_the_library_may_have_is_left_out_and_told() {
    let (c, uno, _) = two();
    let mut loose = noise(5_000);
    loose[9] ^= 1;
    put(&c.volume("Uno"), "roms/gba/Loose.gba", &loose, T);
    c.compare(&uno);
    // It comes to the library after the card was read.
    let zip = devices_fx::zip_of("Zip.gba", &noise(5_000));
    put(&c.volume("Library"), "gba/Zip.zip", &zip, T);
    c.run(&["library", "scan"]).assert().success();
    assert!(c.titles(&["--only-on-devices"]).is_empty());
    let text = contains("The library may have 2 games of Uno.");
    (c.all(&["--only-on-devices"]).assert().success()).stdout(text);
    // A script cannot take the list for complete.
    let v = Cards::value(c.all(&["--only-on-devices"]));
    let uno_json = (v["not_known"].as_array().unwrap().iter()).find(|d| d["id"] == *uno);
    assert_eq!(uno_json.unwrap()["unsettled"], 2);
    assert_eq!(c.titles(&["--in", &uno]), ["A", "Hack", "Loose"]);
}

/// With one device read and another not, nothing is different for certain.
#[test]
fn what_is_different_says_what_is_not_known() {
    let (c, ..) = two();
    let text = contains("No games to show").and(contains("Dos was never read"));
    (c.all(&["--different"]).assert().success()).stdout(text);
}

/// The sheet does not need that somebody saw the table first.
#[test]
fn the_sheet_compares_again_by_itself() {
    let (c, ..) = two();
    let rows = Cards::value(c.all(&[]))["rows"].clone();
    let a = rows[0]["game"].as_str().unwrap();
    // As after a change of the library: what was said is not of these games.
    let db = LibraryDb::open(&c.base.join("app/library")).unwrap();
    let sql = "UPDATE device_games SET facts = NULL";
    assert_eq!(db.conn().execute(sql, []).unwrap(), 2);
    drop(db);
    let mut show = c.run(&["library", "game", "show", "--game", a]);
    show.arg("--cache-dir").arg(c.base.join("app/cache"));
    let v = Cards::value(show);
    assert_eq!(v["devices"]["on"][0]["nickname"], "Uno");
    assert_eq!(v["devices"]["maybe"], json!([]));
}

#[test]
fn the_folders_of_no_system_are_told() {
    let c = Cards::new();
    c.put("Uno", "roms/gba/A.gba", 500);
    c.put("Uno", "roms/Mis juegos/B.gba", 600);
    c.add("Uno", "Uno", true);
    for args in [&[][..], &["--nowhere"]] {
        let text =
            contains("Not read on Uno because no system has them").and(contains("Mis juegos"));
        c.all(args).assert().success().stdout(text);
    }
    let v = Cards::value(c.all(&[]));
    assert_eq!(v["devices"][0]["unknown_folders"], json!(["Mis juegos"]));
}

#[cfg(unix)]
#[test]
fn links_are_told() {
    let c = Cards::new();
    c.put("elsewhere", "A.gba", 500);
    c.put("Uno", "roms/nes/B.nes", 600);
    std::os::unix::fs::symlink(c.volume("elsewhere"), c.volume("Uno").join("roms/gba")).unwrap();
    c.add("Uno", "Uno", true);
    for args in [&[][..], &["--nowhere"]] {
        let text = contains("Not read on Uno because they are links").and(contains("roms/gba"));
        c.all(args).assert().success().stdout(text);
    }
    let v = Cards::value(c.all(&[]));
    assert_eq!(v["devices"][0]["skipped_links"], json!(["roms/gba"]));
}
