//! `coverly library game` end to end on temp folders (tanda B spec §7.5):
//! show, edit, ids and refresh of one game's sheet, never online.

mod common;

use std::fs;
use std::path::PathBuf;

use assert_cmd::Command;
use coverly_core::identify::sniff::fixtures as fx;
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use tempfile::TempDir;

const REL: &str = "GBA/Alpha (USA).gba";

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    location: String,
}

impl Fx {
    /// A library on `ROMS` holding one GBA game, scanned.
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let rom = base.join("ROMS").join(REL);
        fs::create_dir_all(rom.parent().unwrap()).unwrap();
        fs::write(&rom, fx::gba_tagged(1)).unwrap();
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

    /// `coverly library <args…> --library-dir <db>`.
    fn library(&self, args: &[&str]) -> Command {
        let mut cmd = common::coverly();
        cmd.arg("library")
            .arg("--library-dir")
            .arg(self.base.join("app/library"))
            .args(args);
        cmd
    }

    /// `coverly library game <verb> --location … --path … <args…>`.
    fn game(&self, verb: &str, args: &[&str]) -> Command {
        let mut cmd = self.library(&["game", verb, "--location", &self.location, "--path", REL]);
        cmd.args(args);
        cmd
    }

    fn refresh_offline(&self) {
        self.game("refresh", &["--offline", "--cache-dir"])
            .arg(self.base.join("cache"))
            .assert()
            .success();
    }

    fn json(&self) -> serde_json::Value {
        let out = self.game("show", &["--json"]).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

fn field<'a>(v: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    v["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["field"] == name && f["qualifier"] == "")
        .unwrap()
}

#[test]
fn show_has_achievement_and_integrity_blocks() {
    let f = Fx::new();
    f.game("show", &[])
        .assert()
        .success()
        .stdout(contains("achievements: not checked yet"))
        .stdout(contains("integrity: never checked"));
    let v = f.json();
    assert!(v["achievements"].is_null() && v["integrity"].is_null());
}

#[test]
fn show_prints_origin() {
    let f = Fx::new();
    f.refresh_offline();
    f.game("show", &[])
        .assert()
        .success()
        .stdout(contains("title: Alpha  [file name]"))
        .stdout(contains("connected"));
}

#[test]
fn edit_then_show_marks_edited() {
    let f = Fx::new();
    f.refresh_offline();
    f.game(
        "edit",
        &["--field", "developer", "--value", "Studio A, Studio B"],
    )
    .assert()
    .success()
    .stdout(contains("developer: Studio A, Studio B  [edited]"));
    f.game("edit", &["--field", "players", "--value", "1-4"])
        .assert()
        .success()
        .stdout(contains("players: 1-4  [edited]"));
    f.game(
        "edit",
        &[
            "--field",
            "genres",
            "--json-value",
            r#"{"kind":"list","items":["Puzzle"]}"#,
        ],
    )
    .assert()
    .success();
    let v = f.json();
    assert_eq!(field(&v, "genres")["edited"], true);
    assert_eq!(field(&v, "genres")["origin"], "user");
    // A value the field does not take is refused with its code.
    f.game("edit", &["--field", "players", "--value", "0"])
        .assert()
        .code(2)
        .stderr(contains("bad-field"));
}

#[test]
fn revert_restores_source() {
    let f = Fx::new();
    f.refresh_offline();
    f.game("edit", &["--field", "title", "--value", "My Alpha"])
        .assert()
        .success()
        .stdout(contains("title: My Alpha  [edited]"));
    f.game("edit", &["--field", "title", "--revert"])
        .assert()
        .success()
        .stdout(contains("title: Alpha  [file name]"));
}

#[test]
fn ids_set_and_revert() {
    let f = Fx::new();
    f.game("ids", &["--set", "wikidata=q42", "--set", "steam=620"])
        .assert()
        .success()
        .stdout(contains("wikidata=Q42 (edited)"))
        .stdout(contains("steam=620 (edited)"));
    f.game("ids", &["--revert", "steam"])
        .assert()
        .success()
        .stdout(contains("wikidata=Q42"))
        .stdout(contains("steam=").not());
    f.game("ids", &["--set", "wikidata=42"])
        .assert()
        .code(2)
        .stderr(contains("bad-ext-id"));
}

#[test]
fn refresh_offline_makes_no_request() {
    let f = Fx::new();
    // No network is reachable at all: an online gather would fail its
    // notes, an offline one never asks.
    f.game("refresh", &["--offline", "--cache-dir"])
        .arg(f.base.join("cache"))
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env("HTTP_PROXY", "http://127.0.0.1:9")
        .assert()
        .success();
    let v = f.json();
    assert!(v["gathered_at"].is_i64());
    assert!(
        v["refreshed_at"].is_null(),
        "an offline gather is no refresh"
    );
}

#[test]
fn offline_location_edit_exits_2() {
    let f = Fx::new();
    f.refresh_offline();
    let id = f.json()["game_id"].as_str().unwrap().to_string();
    fs::rename(f.base.join("ROMS"), f.base.join("away")).unwrap();
    f.library(&["game", "edit", "--game", &id, "--field", "title", "--clear"])
        .assert()
        .code(2)
        .stderr(contains("location-offline"));
    // Reading still works.
    f.library(&["game", "show", "--game", &id])
        .assert()
        .success()
        .stdout(contains("read-only"));
}

#[test]
fn json_output_matches_sheet_view_keys() {
    let f = Fx::new();
    f.refresh_offline();
    let v = f.json();
    for key in [
        "game_id",
        "editable",
        "fields",
        "ext_ids",
        "gathered_at",
        "refreshed_at",
        "notes",
        "kept_art",
    ] {
        assert!(v.get(key).is_some(), "no {key} in {v}");
    }
    assert_eq!(v["editable"], true);
    let title = field(&v, "title");
    assert_eq!(title["value"]["kind"], "text");
    assert_eq!(title["origin"], "scan");
    assert_eq!(v["ext_ids"].as_array().unwrap().len(), 7);
}

// ---- tanda C: tags, player state, variants ----

#[test]
fn game_tag_add_remove_json() {
    let f = Fx::new();
    let out = f
        .game(
            "tag",
            &["--add", "Difícil", "--add", "Con amigos", "--json"],
        )
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let names: Vec<&str> = v["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Con amigos", "Difícil"]);
    assert!(v["undo"].as_i64().unwrap() > 0);
    f.game("tag", &["--remove", "difícil"])
        .assert()
        .success()
        .stdout(contains("tags: Con amigos"));
    f.game("tag", &["--remove", "Nope"])
        .assert()
        .code(2)
        .stderr(contains("unknown-tag"));
    f.game("tag", &["--add", "  "])
        .assert()
        .code(2)
        .stderr(contains("bad-tag-name"));
}

#[test]
fn game_state_set_clear_revert() {
    let f = Fx::new();
    let out = f
        .game(
            "state",
            &[
                "--status",
                "completed",
                "--rating",
                "4",
                "--play-time",
                "12:40",
                "--last-played",
                "2026-12-02",
                "--utc-offset",
                "+00:00",
                "--notes",
                "Final boss left",
                "--json",
            ],
        )
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let field = |name: &str| {
        v["player"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["field"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(field("status")["value"], "completed");
    assert_eq!(field("status")["source"], "user");
    assert_eq!(field("rating")["value"], 4);
    assert_eq!(field("play_time")["value"], 45_600);
    assert_eq!(field("last_played")["value"], 1_796_169_600);
    assert_eq!(field("notes")["value"], "Final boss left");
    f.game("state", &["--clear", "rating"])
        .assert()
        .success()
        .stdout(contains("rating: (empty)  [edited]"));
    f.game("state", &["--revert", "rating", "--revert", "play-time"])
        .assert()
        .success()
        .stdout(contains("rating").not())
        .stdout(contains("status: completed  [edited]"));
}

#[test]
fn game_state_bad_values_exit_2() {
    let f = Fx::new();
    for args in [
        &["--rating", "6"][..],
        &["--rating", "0"],
        &["--status", "abandoned"],
        &["--play-time", "12:75"],
        &["--last-played", "2026-02-30"],
        &["--last-played", "2026-12-02", "--utc-offset", "+15:00"],
        &["--clear", "mood"],
    ] {
        f.game("state", args)
            .assert()
            .code(2)
            .stderr(contains("bad-play-value"));
    }
    let v = f.json();
    let status = v["player"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["field"] == "status")
        .unwrap()
        .clone();
    assert_eq!(status["value"], "not-played", "nothing written");
}

#[test]
fn game_variants_set_none_revert() {
    let f = Fx::new();
    f.game("variants", &[])
        .assert()
        .success()
        .stdout(contains("variants: (none)  [file name]"));
    f.game("variants", &["--set", "hack,translation"])
        .assert()
        .success()
        .stdout(contains("variants: translation, hack  [edited]"));
    f.game("variants", &["--none"])
        .assert()
        .success()
        .stdout(contains("variants: (none)  [edited]"));
    f.game("variants", &["--set", "retail"])
        .assert()
        .code(2)
        .stderr(contains("bad-variant"));
    f.game("variants", &["--revert"])
        .assert()
        .success()
        .stdout(contains("[file name]"));
}

#[test]
fn tanda_c_offline_exit_2() {
    let f = Fx::new();
    let id = f.json()["game_id"].as_str().unwrap().to_string();
    fs::rename(f.base.join("ROMS"), f.base.join("away")).unwrap();
    for args in [
        &["tag", "--add", "X"][..],
        &["state", "--rating", "3"],
        &["variants", "--none"],
    ] {
        f.library(&["game", args[0], "--game", &id])
            .args(&args[1..])
            .assert()
            .code(2)
            .stderr(contains("location-offline"));
    }
    f.library(&["game", "state", "--game", &id])
        .assert()
        .success();
}

#[test]
fn show_has_new_blocks() {
    let f = Fx::new();
    f.game("tag", &["--add", "Difícil"]).assert().success();
    f.game("show", &[])
        .assert()
        .success()
        .stdout(contains("tags: Difícil"))
        .stdout(contains("variants: (none)  [file name]"))
        .stdout(contains("player:\n  status: not-played"));
    let v = f.json();
    assert_eq!(v["tags"][0]["name"], "Difícil");
    assert_eq!(v["variants"]["source"], "scan");
    assert!(v["player"].is_array());
}
