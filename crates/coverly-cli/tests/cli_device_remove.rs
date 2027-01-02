//! `coverly device remove`, `change` and `kept` end to end, on folders that
//! play the part of cards. No real volume is looked at.

mod common;
#[path = "../../coverly-core/tests/devices_fx/mod.rs"]
mod devices_fx;

use std::path::PathBuf;

use assert_cmd::Command;
use devices_fx::{noise, put, tree, T};
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use serde_json::Value;
use tempfile::TempDir;

/// A library, and the card `Uno` with four games of its own.
struct Cards {
    _tmp: TempDir,
    base: PathBuf,
    id: String,
}

fn zip(name: &str, size: usize) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file(name, options).unwrap();
    std::io::Write::write_all(&mut zip, &noise(size)).unwrap();
    zip.finish().unwrap().into_inner()
}

const YES: &str = "--yes-this-card";

impl Cards {
    /// The library has `A`, `Bolt` and `Comet (USA)`. The card has `A`, the
    /// same, `Bolt` in a zip, and `Comet (Europe)`, that no catalogue knows.
    fn new() -> Cards {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let mut c = Cards {
            _tmp: tmp,
            base,
            id: String::new(),
        };
        c.put("Library", "gba/A.gba", 500);
        c.put("Library", "gba/Bolt.gba", 3000);
        c.put("Library", "gba/Comet (USA).gba", 900);
        for i in 0..4 {
            c.put("Uno", &format!("roms/gba/Game {i:02}.gba"), 700 + i);
        }
        c.put("Uno", "roms/gba/A.gba", 500);
        c.put("Uno", "roms/gba/A.srm", 64);
        put(&c.card(), "roms/gba/Bolt.zip", &zip("Bolt.gba", 3000), T);
        c.put("Uno", "roms/gba/Comet (Europe).gba", 950);
        std::fs::create_dir_all(c.card().join("system")).unwrap();
        std::fs::write(c.card().join("system/batocera.conf"), "").unwrap();
        (c.run(&["library", "create", "--name", "Mi biblioteca"]))
            .arg("--location")
            .arg(c.volume("Library"))
            .assert()
            .success();
        c.run(&["library", "scan"]).assert().success();
        let card = c.card();
        let added = c.json(&["add", card.to_str().unwrap(), "--name", "Uno"]);
        c.id = added["device"]["id"].as_str().unwrap().into();
        c.json(&["compare", &c.id.clone()]);
        c
    }

    fn volume(&self, name: &str) -> PathBuf {
        self.base.join("volumes").join(name)
    }

    fn card(&self) -> PathBuf {
        self.volume("Uno")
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

    fn json(&self, args: &[&str]) -> Value {
        let out = (self.run(&[&["device"], args].concat()).arg("--json"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// With the journals beside the library.
    fn writes(&self, args: &[&str]) -> Command {
        let mut cmd = self.run(args);
        cmd.arg("--data-dir").arg(self.base.join("app/data"));
        cmd
    }

    fn written(&self, args: &[&str]) -> Value {
        let out = self.writes(args).arg("--json").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// The id of the game of the card whose file is `name`.
    fn game(&self, name: &str) -> String {
        let rows = self.json(&["compare", &self.id, "--stored"]);
        let rows = rows["rows"].as_array().unwrap().clone();
        let is = |r: &&Value| {
            let rel = r["device"]["rel_path"].as_str();
            rel.is_some_and(|rel| rel.ends_with(name))
        };
        let row = rows.iter().find(is).unwrap_or_else(|| panic!("{rows:#?}"));
        row["device"]["id"].as_str().unwrap().into()
    }

    fn names(&self) -> Vec<String> {
        let all = tree(&self.card()).into_keys();
        all.filter(|n| n.starts_with("roms/gba/")).collect()
    }

    fn undo(&self, job: &str) -> Command {
        self.writes(&["undo", "--job", job, YES])
    }
}

#[test]
fn a_game_is_removed_only_with_apply_and_comes_back() {
    let c = Cards::new();
    let (a, before) = (c.game("/A.gba"), c.names());
    let args = ["device", "remove", &c.id, "--game", &a];
    let shown = c.writes(&args).assert().success();
    shown.stdout(
        contains("1 game would be removed from Uno")
            .and(contains("roms/gba/A.srm"))
            .and(contains("use --apply")),
    );
    assert_eq!(c.names(), before);
    let apply = [&args[..], &["--apply"]].concat();
    (c.writes(&apply).assert().code(1)).stderr(contains(YES));
    assert_eq!(c.names(), before);
    let done = c.written(&[&apply[..], &[YES]].concat());
    assert_eq!(done["removed"].as_array().unwrap().len(), 1, "{done:#}");
    assert_eq!(done["written"], true);
    // Its save stays.
    let there = c.names();
    assert!(!there.contains(&"roms/gba/A.gba".to_string()), "{there:?}");
    assert!(there.contains(&"roms/gba/A.srm".to_string()), "{there:?}");
    let job = done["job"].as_str().unwrap();
    (c.undo(job).assert().success()).stdout(contains("1 game back on Uno"));
    assert_eq!(c.names(), before);
}

#[test]
fn what_only_the_card_has_is_kept_first_and_listed() {
    let c = Cards::new();
    let (own, a) = (c.game("Game 00.gba"), c.game("/A.gba"));
    let args = ["device", "remove", &c.id, "--game", &own, "--game", &a];
    (c.writes(&args).assert().success()).stdout(contains("copied to this computer first"));
    let done = c.written(&[&args[..], &["--apply", YES]].concat());
    assert_eq!(done["removed"].as_array().unwrap().len(), 2, "{done:#}");
    let kept = c.written(&["device", "kept"]);
    let files = kept["jobs"][0]["files"].as_array().unwrap().clone();
    let only = |f: &Value| (f["title"].clone(), f["only_copy"].clone());
    let mut only: Vec<_> = files.iter().map(only).collect();
    only.sort_by_key(|(title, _)| title.to_string());
    // The library is on the same disk here, so its copy is not one apart.
    let named = [("A", false), ("Game 00", true)];
    assert_eq!(only, named.map(|(t, only)| (t.into(), only.into())));
    // Emptying never takes the only copy by itself, nor without a yes.
    (c.writes(&["device", "kept", "--empty"]).assert().success())
        .stdout(contains("no other copy").and(contains("--also-only-copies")));
    let empty = ["device", "kept", "--empty", "--apply"];
    assert_eq!(c.written(&empty)["deleted"]["files"], 1);
    let job = done["job"].as_str().unwrap();
    c.undo(job).assert().success();
    assert!(c.names().contains(&"roms/gba/Game 00.gba".to_string()));
}

#[test]
fn a_version_is_changed_and_comes_back() {
    let c = Cards::new();
    // What a zip has is compared with a loose file once both were read.
    c.json(&["compare", &c.id, "--check"]);
    let (old, before) = (c.game("Bolt.zip"), c.names());
    let args = ["device", "change", &c.id, "--game", &old];
    (c.writes(&args).assert().success()).stdout(
        contains("roms/gba/Bolt.gba")
            .and(contains("stays there until the new one is whole"))
            .and(contains("it is another format"))
            .and(contains("use --apply")),
    );
    assert_eq!(c.names(), before);
    let done = c.written(&[&args[..], &["--apply", YES]].concat());
    assert_eq!(done["changed"].as_array().unwrap().len(), 1, "{done:#}");
    let there = c.names();
    assert!(there.contains(&"roms/gba/Bolt.gba".to_string()));
    assert!(!there.contains(&"roms/gba/Bolt.zip".to_string()));
    (c.undo(done["job"].as_str().unwrap()).assert().success())
        .stdout(contains("1 game back on Uno"));
    assert_eq!(c.names(), before);
}

/// Its path on the card, its id there and the one of the library are the same
/// game, that is said once.
#[test]
fn a_game_is_said_in_three_ways() {
    let c = Cards::new();
    let rows = c.json(&["compare", &c.id, "--stored"]);
    let a = (rows["rows"].as_array().unwrap().iter())
        .find(|r| r["status"] == "same")
        .unwrap();
    let text = |v: &Value| v.as_str().unwrap().to_string();
    let path = text(&a["device"]["rel_path"]);
    let (there, library) = (text(&a["device"]["id"]), text(&a["library"]["id"]));
    let (g, id) = ("--game", &c.id);
    let args = ["device", "remove", id, g, &path, g, &there, g, &library];
    let plan = c.written(&args);
    assert_eq!(plan["games"].as_array().unwrap().len(), 1, "{plan:#}");
    assert_eq!(plan["games"][0]["title"], "A");
}

/// macOS hands out the names of a FAT with their accents apart, and the user
/// types them together.
#[test]
fn a_path_is_found_however_its_accents_are_written() {
    let c = Cards::new();
    c.put("Uno", "roms/gba/Poke\u{301}mon Mine.gba", 610);
    c.json(&["compare", &c.id]);
    for what in ["remove", "change"] {
        for name in ["Pok\u{e9}mon Mine", "Poke\u{301}mon Mine"] {
            let path = format!("roms/gba/{name}.gba");
            let args = ["device", what, &c.id, "--game", &path];
            let plan = c.written(&args);
            let list = if what == "remove" { "games" } else { "left" };
            assert_eq!(plan[list].as_array().unwrap().len(), 1, "{plan:#}");
        }
    }
}

/// On a Linux card they can be two files. Which one it is cannot be seen.
#[test]
fn two_paths_that_look_the_same_ask_for_the_id() {
    let c = Cards::new();
    c.put("Uno", "roms/gba/Poke\u{301}mon.gba", 610);
    c.put("Uno", "roms/gba/Pok\u{e9}mon.gba", 620);
    let there = std::fs::read_dir(c.card().join("roms/gba")).unwrap();
    let like = |n: &str| n.starts_with("Pok");
    let two = there.filter(|e| like(&e.as_ref().unwrap().file_name().to_string_lossy()));
    // The disk of a Mac takes them for one.
    if two.count() < 2 {
        if cfg!(target_os = "linux") {
            panic!("two files were written, and there is one");
        }
        return;
    }
    c.json(&["compare", &c.id]);
    let before = c.names();
    for name in ["Poke\u{301}mon", "Pok\u{e9}mon"] {
        let path = format!("roms/gba/{name}.gba");
        let args = ["device", "remove", &c.id, "--game", &path, "--apply", YES];
        (c.writes(&args).assert().code(2))
            .stderr(contains("2 games of the device have the path").and(contains("its id")));
    }
    assert_eq!(c.names(), before);
}

#[test]
fn reasons_and_wrong_ids_are_said() {
    let c = Cards::new();
    let a = c.game("/A.gba");
    let comet = c.game("Comet (Europe).gba");
    // One is the same, and of the other it is not known until both are read.
    for (game, why, other) in [
        (&a, "the same one as in the library", "--check"),
        (&comet, "compare --check", "read whole"),
    ] {
        let args = ["device", "change", &c.id, "--game", game];
        (c.writes(&args).assert().success()).stdout(contains(why).and(contains(other).not()));
        // It was asked for and is not done.
        let apply = [&args[..], &["--apply", YES]].concat();
        (c.writes(&apply).assert().code(1))
            .stderr(contains("1 game not changed"))
            .stdout(contains("use --apply").not());
    }
    // One goes, and the other cannot.
    let zip = c.game("Bolt.zip");
    c.json(&["compare", &c.id, "--check"]);
    // What was just done is not asked for again.
    (c.writes(&["device", "change", &c.id, "--game", &comet])
        .assert()
        .success())
    .stdout(contains("both were read whole").and(contains("--check").not()));
    let own = c.game("Game 00.gba");
    (c.writes(&["device", "change", &c.id, "--game", &own])
        .assert()
        .success())
    .stdout(contains("no game of the library").and(contains("--check").not()));
    let args = ["device", "change", &c.id, "--game", &zip, "--game", &a];
    (c.writes(&[&args[..], &["--apply", YES]].concat())
        .assert()
        .code(1))
    .stdout(
        contains("Changed the version of 1 game").and(contains("the same one as in the library")),
    );
    for what in ["remove", "change"] {
        // One bad id, and nothing is done to the other.
        let bad = ["device", what, &c.id, "--game", &a, "--game", "nope"];
        c.writes(&bad).assert().code(2).stderr(contains("nope"));
        c.writes(&["device", what, &c.id]).assert().code(2);
    }
    std::fs::rename(c.card(), c.base.join("away")).unwrap();
    for what in ["remove", "change"] {
        let args = ["device", what, &c.id, "--game", &a];
        c.writes(&args).assert().code(3);
    }
}

/// Without its journal, what is kept goes back by its own list.
#[test]
fn what_is_kept_comes_back_without_the_journal() {
    let c = Cards::new();
    let own = c.game("Game 00.gba");
    let args = ["device", "remove", &c.id, "--game", &own, "--apply", YES];
    let job = c.written(&args)["job"].as_str().unwrap().to_string();
    std::fs::remove_dir_all(c.base.join("app/data/jobs")).unwrap();
    (c.undo(&job).assert().success()).stdout(contains("1 game back on Uno"));
    assert!(c.names().contains(&"roms/gba/Game 00.gba".to_string()));
}

#[test]
fn the_retroachievements_rule_is_said() {
    let c = Cards::new();
    let rules = |more: &[&str]| c.json(&[&["rules", &*c.id], more].concat());
    assert_eq!(rules(&[])["prefer_ra"], false);
    assert_eq!(rules(&["--prefer-ra", "yes"])["prefer_ra"], true);
    (c.run(&["device", "rules", &c.id]).assert().success())
        .stdout(contains("compatible with RetroAchievements"));
    assert_eq!(rules(&["--prefer-ra", "no"])["prefer_ra"], false);
}

/// The program is killed while it copies a game to the computer.
#[test]
fn a_removal_that_was_cut_goes_on_or_back() {
    for back in [false, true] {
        let c = Cards::new();
        c.put("Uno", "roms/gba/Long.gba", 48 << 20);
        c.json(&["compare", &c.id]);
        let before = c.names();
        let games = [c.game("Game 00.gba"), c.game("Long.gba")];
        let mut child = common::coverly_child()
            .env("COVERLY_TEST_VOLUMES", c.base.join("volumes"))
            .args(["device", "remove", &c.id, "--apply", YES])
            .args(["--game", &games[0], "--game", &games[1]])
            .arg("--library-dir")
            .arg(c.base.join("app/library"))
            .arg("--cache-dir")
            .arg(c.base.join("app/cache"))
            .arg("--data-dir")
            .arg(c.base.join("app/data"))
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let since = std::time::Instant::now();
        while !tree_sizes(&c.base.join("app/data/devices-kept")).any(|size| size > 1 << 20) {
            assert!(child.try_wait().unwrap().is_none(), "it ended before");
            assert!(since.elapsed().as_secs() < 60, "it never got there");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        child.kill().unwrap();
        child.wait().unwrap();
        let jobs = std::fs::read_dir(c.base.join("app/data/jobs")).unwrap();
        let names = jobs.map(|e| e.unwrap().file_name().into_string().unwrap());
        let mut jobs = names.filter_map(|n| Some(n.strip_suffix(".jsonl")?.to_string()));
        let job = jobs.next().unwrap();
        // The game that was being copied is still there, and nothing else starts.
        assert!(c.card().join("roms/gba/Long.gba").exists());
        let a = c.game("/A.gba");
        let other = ["device", "remove", &c.id, "--game", &a, "--apply", YES];
        (c.writes(&other).assert().code(1)).stderr(contains(format!("--resume {job}")));
        // Forgotten, nothing would know its card any more.
        let forget = ["device", "forget", &c.id];
        let sync = format!("device sync {} --apply --resume {job}", c.id);
        (c.writes(&forget).assert().code(1)).stderr(contains(sync));
        assert_eq!(c.json(&["list"])["devices"][0]["id"], c.id);
        if back {
            c.undo(&job).assert().success();
            assert_eq!(c.names(), before);
            c.writes(&forget).assert().success();
            continue;
        }
        let on = ["device", "sync", &c.id, "--apply", "--resume", &job, YES];
        let done = c.written(&on);
        assert_eq!(done["job"], job.as_str());
        assert_eq!(done["removed"].as_array().unwrap().len(), 2, "{done:#}");
        assert!(!c.card().join("roms/gba/Long.gba").exists());
        (c.undo(&job).assert().success()).stdout(contains("2 games back on Uno"));
        assert_eq!(c.names(), before);
    }
}

/// The sizes of the files under `dir`.
fn tree_sizes(dir: &std::path::Path) -> impl Iterator<Item = u64> {
    let mut sizes = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(m) if m.is_dir() => dirs.push(entry.path()),
                Ok(m) => sizes.push(m.len()),
                Err(_) => {}
            }
        }
    }
    sizes.into_iter()
}

#[test]
fn sync_names_the_versions_that_go_for_retroachievements() {
    let c = Cards::new();
    c.put("Library", "gba/Star (USA).gba", 1200);
    c.put("Library", "gba/Star (USA) (Rev 1).gba", 1300);
    c.run(&["library", "scan"]).assert().success();
    c.json(&["compare", &c.id]);
    c.json(&["rules", &c.id, "--games", "all", "--prefer-ra", "yes"]);
    let db = coverly_core::library::LibraryDb::open(&c.base.join("app/library")).unwrap();
    let known = "INSERT INTO game_achievements (game_id, state, resolved_at)
                 SELECT id, 'has-achievements', 1 FROM games WHERE title = 'Star (USA)'";
    assert_eq!(db.conn().execute(known, []).unwrap(), 1);
    drop(db);
    let plan = c.json(&["sync", &c.id]);
    assert_eq!(plan["by_ra"][0]["title"], "Star (USA)", "{plan:#}");
    (c.run(&["device", "sync", &c.id]).assert().success())
        .stdout(contains("Star (USA) (gba), instead of Star (USA) (Rev 1)"));
}
