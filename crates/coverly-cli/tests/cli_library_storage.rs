//! `coverly library storage`, the location commands and `reclaim`
//! (storage spec §8), end to end on temp folders.

mod common;
#[path = "common/two.rs"]
mod two;

use std::fs;

use coverly_core::identify::sniff::fixtures as fx;
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use two::{job_in, tree, Two};

fn stocked() -> Two {
    let t = Two::new();
    t.put("Uno", "GBA/Advance/Advance.gba", &fx::gba_tagged(1));
    t.put("Uno", "GBA/Advance/Extras/map.pdf", &[7; 5000]);
    t.put("Uno", "GB/Tetris/Tetris.gb", &fx::gb(0));
    t.put("Dos", "GBA/Zeta/Zeta.gba", &fx::gba_tagged(2));
    t.scan();
    t
}

fn text(t: &Two, args: &[&str]) -> String {
    let out = t.library(args).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn storage_table_and_json_agree() {
    let t = stocked();
    let v = t.json(&["storage", "--json"]);
    let locations = v["locations"].as_array().unwrap();
    assert_eq!(locations.len(), 2);
    assert_eq!(locations[0]["games"], 2);
    assert_eq!(locations[0]["root"]["id"], t.id("Uno"));
    assert_eq!(v["games"].as_array().unwrap().len(), 3);
    let table = text(&t, &["storage"]);
    let line = table.lines().find(|l| l.contains(&t.id("Uno"))).unwrap();
    assert!(line.contains("online") && line.contains("main"), "{line}");
    assert!(table.contains("FREE"), "{table}");
    // The parts of each location: what the games take and what is extra.
    assert!(table.contains("extras 5.0 kB"), "{table}");
    let by_system = text(&t, &["storage", "--by", "system"]);
    assert_eq!(by_system.lines().filter(|l| l.contains("gba")).count(), 2);
}

#[test]
fn storage_sort_filter_and_limit() {
    let t = stocked();
    let titles = |args: &[&str]| -> Vec<String> {
        let mut all = vec!["storage", "--by", "game", "--json"];
        all.extend(args);
        t.json(&all)["games"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["title"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(titles(&[])[0], "Advance", "biggest first");
    assert_eq!(titles(&["--limit", "1"]), ["Advance"]);
    assert_eq!(titles(&["--sort", "title"]), ["Advance", "Tetris", "Zeta"]);
    assert_eq!(titles(&["--system", "gb"]), ["Tetris"]);
    assert_eq!(titles(&["--location", &t.id("Dos")]), ["Zeta"]);
    let table = text(&t, &["storage", "--by", "game", "--limit", "1"]);
    assert!(table.contains("Advance") && !table.contains("Tetris"));
    assert!(table.contains("2 more"), "{table}");
    t.library(&["storage", "--location", "nope"])
        .assert()
        .code(2);
}

#[test]
fn offline_location_is_listed_with_its_date() {
    let t = stocked();
    let id = t.id("Dos");
    t.unplug("Dos");
    let table = text(&t, &["storage"]);
    let line = table.lines().find(|l| l.contains(&id)).unwrap();
    assert!(!line.contains("online"), "{line}");
    // Its games and size stay, with the day the disk was last seen.
    assert!(line.contains("  1  ") && line.contains("20"), "{line}");
}

#[test]
fn main_location_and_rules() {
    let t = stocked();
    let (one, two) = (t.id("Uno"), t.id("Dos"));
    t.library(&["location", "main", &two]).assert().success();
    assert_eq!(
        t.json(&["status", "--json"])["roots"][0]["id"],
        two.as_str()
    );
    t.library(&["location", "main", &one]).assert().success();
    t.library(&["location", "rule", "list"])
        .assert()
        .success()
        .stdout(contains("No rules"));
    t.library(&["location", "rule", "set", "gba", &two])
        .assert()
        .success()
        // One GBA game is elsewhere: said, with the command that moves it.
        .stdout(contains("1 game"))
        .stdout(contains(format!(
            "coverly library move --from {one} --system gba --to {two}"
        )));
    assert!(text(&t, &["location", "rule", "list"]).contains(&two));
    t.library(&["location", "rule", "set", "nintendo-99", &two])
        .assert()
        .code(2);
    t.library(&["location", "rule", "remove", "gba"])
        .assert()
        .success();
    assert!(!text(&t, &["location", "rule", "list"]).contains(&two));
}

#[test]
fn verify_exits_1_and_names_the_files() {
    let t = stocked();
    let id = t.id("Uno");
    t.library(&["location", "verify", &id])
        .assert()
        .success()
        .stdout(contains("as the library knows them"));
    fs::remove_file(t.root("Uno").join("GB/Tetris/Tetris.gb")).unwrap();
    t.library(&["location", "verify", &id])
        .assert()
        .code(1)
        .stdout(contains("missing").and(contains("GB/Tetris/Tetris.gb")));
    let v = t.json(&["location", "verify", &id, "--json"]);
    assert_eq!(v["missing"][0]["rel_path"], "GB/Tetris/Tetris.gb");
    t.unplug("Uno");
    t.library(&["location", "verify", &id]).assert().code(3);
}

#[test]
fn remove_needs_forget_games() {
    let t = stocked();
    let id = t.id("Dos");
    let before = tree(&t.root("Dos"));
    t.library(&["location", "remove", &id])
        .assert()
        .code(2)
        .stderr(contains("1 game").and(contains("--forget-games")));
    t.library(&["location", "remove", &id, "--forget-games"])
        .assert()
        .success()
        .stdout(contains("backup"));
    assert_eq!(tree(&t.root("Dos")), before);
    assert_eq!(
        t.json(&["status", "--json"])["roots"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

fn with_old_updates() -> Two {
    let t = Two::new();
    t.put("Uno", "Switch/Game/Game.nsp", b"base game");
    for v in ["v65536", "v131072"] {
        t.put(
            "Uno",
            &format!("Switch/Game/Updates/Game [{v}].nsp"),
            &coverly_core::consoles::testing::nsp(&[("a.nca", v.as_bytes())]).bytes(),
        );
    }
    t.scan();
    t
}

#[test]
fn reclaim_is_a_dry_run_by_default() {
    let t = with_old_updates();
    let before = tree(&t.root("Uno"));
    t.job(&["reclaim"])
        .assert()
        .success()
        .stdout(contains("Game [v65536].nsp").and(contains("Game [v131072].nsp")))
        .stdout(contains("--apply"));
    assert_eq!(tree(&t.root("Uno")), before);
    let out = t.job(&["reclaim", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["items"][0]["kind"], "old-update");
    t.job(&["reclaim", "--demos"])
        .assert()
        .success()
        .stdout(contains("Nothing to free"));
}

#[test]
fn reclaim_apply_then_undo() {
    let t = with_old_updates();
    let before = tree(&t.root("Uno"));
    let out = t.job(&["reclaim", "--apply"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8_lossy(&out.stdout);
    // In the quarantine of the same disk nothing is freed yet.
    assert!(said.contains("same disk"), "{said}");
    let root = t.root("Uno");
    assert!(root
        .join("_Duplicados/Switch/Game/Updates/Game [v65536].nsp")
        .exists());
    assert!(root.join("Switch/Game/Updates/Game [v131072].nsp").exists());
    // What the user set aside is not a missing file.
    let id = t.id("Uno");
    t.library(&["location", "verify", &id]).assert().success();
    t.undo(&job_in(&out.stdout)).assert().success();
    assert_eq!(tree(&root), before);
}

#[test]
fn hostile_names_stay_on_one_line() {
    if cfg!(windows) {
        return;
    }
    let t = Two::new();
    let name = "Bad\nTOTAL\u{1b}[2J";
    t.put("Uno", &format!("GBA/{name}/{name}.gba"), &fx::gba_tagged(1));
    t.scan();
    let table = text(&t, &["storage", "--by", "game"]);
    assert!(!table.contains('\u{1b}'), "{table:?}");
    assert!(!table.lines().any(|l| l.starts_with("TOTAL")), "{table}");
}
