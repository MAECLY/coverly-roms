//! `coverly device` end to end, on folders that play the part of cards. The
//! volumes are the folders of a temporary one: no real one is looked at.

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

struct Cards {
    _tmp: TempDir,
    base: PathBuf,
}

impl Cards {
    /// A library with `A` and `B` of `gba`, in the volume `Library`.
    fn new() -> Cards {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let cards = Cards { _tmp: tmp, base };
        cards.put("Library", "gba/A.gba", 500);
        cards.put("Library", "gba/B.gba", 600);
        cards
            .run(&["library", "create", "--name", "Mi biblioteca"])
            .arg("--location")
            .arg(cards.path("Library"))
            .assert()
            .success();
        cards.run(&["library", "scan"]).assert().success();
        cards
    }

    fn path(&self, card: &str) -> PathBuf {
        self.base.join("volumes").join(card)
    }

    fn put(&self, card: &str, rel: &str, size: usize) {
        put(&self.path(card), rel, &noise(size), T);
    }

    /// The card `name` with `n` games of its own size.
    fn card(&self, name: &str, n: usize) {
        for i in 0..n {
            self.put(name, &format!("roms/gba/Game {i:02}.gba"), 700 + i);
        }
        std::fs::create_dir_all(self.path(name).join("system")).unwrap();
        std::fs::write(self.path(name).join("system/batocera.conf"), "").unwrap();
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

    fn device(&self, args: &[&str]) -> Command {
        let mut all = vec!["device"];
        all.extend(args);
        self.run(&all)
    }

    fn json(&self, args: &[&str]) -> Value {
        let out = self.device(args).arg("--json").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// Adds `name`, and its id.
    fn add(&self, name: &str, more: &[&str]) -> String {
        let path = self.path(name);
        let mut args = vec!["add", path.to_str().unwrap(), "--name", name];
        args.extend(more);
        let added = self.json(&args);
        added["device"]["id"].as_str().unwrap().to_string()
    }

    fn unplug(&self, name: &str) {
        std::fs::rename(self.path(name), self.base.join(name)).unwrap();
    }
}

#[test]
fn add_list_compare_forget() {
    let c = Cards::new();
    c.card("Uno", 4);
    c.put("Uno", "roms/gba/A.gba", 500);
    let before = (tree(&c.path("Uno")), tree(&c.path("Library")));
    let id = c.add("Uno", &[]);
    let list = c.json(&["list"]);
    assert_eq!(list["devices"][0]["state"], "connected");
    let v = c.json(&["compare", &id]);
    assert_eq!(v["counts"]["same"], 1);
    assert_eq!(v["counts"]["only-library"], 1);
    assert_eq!(v["counts"]["only-device"], 4);
    assert_eq!(v["rows"][0]["status"], "same");
    assert_eq!(v["rows"][0]["proof"], "prefix");
    let only = c.json(&["compare", &id, "--status", "only-library"]);
    assert_eq!(only["rows"].as_array().unwrap().len(), 1);
    (c.device(&["compare", &id]).assert().success())
        .stdout(contains("same size and start").and(contains("4 only-device")));
    c.device(&["compare", &id, "--status", "nope"])
        .assert()
        .code(2);
    c.device(&["forget", &id]).assert().success();
    assert_eq!(c.json(&["list"])["devices"], Value::Array(vec![]));
    assert_eq!((tree(&c.path("Uno")), tree(&c.path("Library"))), before);
}

/// What is behind a link is not missing: it was not looked at.
#[cfg(unix)]
#[test]
fn links_that_were_not_followed_are_named() {
    let c = Cards::new();
    c.card("Uno", 4);
    std::fs::create_dir_all(c.base.join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(c.base.join("elsewhere"), c.path("Uno").join("roms/snes")).unwrap();
    let path = c.path("Uno");
    let added = c.json(&["add", path.to_str().unwrap(), "--name", "Uno"]);
    assert_eq!(added["skipped_links"], serde_json::json!(["roms/snes"]));
    let id = added["device"]["id"].as_str().unwrap();
    for more in [&[][..], &["--stored"]] {
        let args = [&["compare", id], more].concat();
        assert_eq!(
            c.json(&args)["skipped_links"],
            serde_json::json!(["roms/snes"])
        );
        let out = c.device(&args).output().unwrap();
        let all = [out.stdout, out.stderr].concat();
        let all = String::from_utf8_lossy(&all);
        assert!(out.status.success(), "{all}");
        assert!(
            all.contains("they are links") && all.contains("  roms/snes\n"),
            "{all}"
        );
        assert!(!all.contains("elsewhere"), "{all}");
    }
}

#[test]
fn folders_can_be_pointed_at() {
    let c = Cards::new();
    for i in 0..4 {
        c.put("RG", &format!("Roms/GBA/{i}.gba"), 700 + i);
        c.put("RG", &format!("Roms/Mis juegos de PS1/{i}.chd"), 700 + i);
    }
    let path = c.path("RG");
    let path = path.to_str().unwrap();
    let android = ["add", path, "--profile", "anbernic-android"];
    (c.device(&android).assert().success())
        .stdout(contains("4 games of 1 systems").and(contains("Mis juegos de PS1")));
    let id = c.json(&["list"])["devices"][0]["id"].clone();
    let id = id.as_str().unwrap();
    let psx = "psx=Mis juegos de PS1";
    c.device(&["set", id, "--folder", psx]).assert().success();
    let systems = &c.json(&["compare", id])["systems"];
    assert_eq!(systems.to_string(), r#"[["gba",6],["psx",4]]"#);
    c.device(&["forget", id]).assert().success();
    let mut with = android.to_vec();
    with.extend(["--folder", psx]);
    (c.device(&with).assert().success()).stdout(contains("8 games of 2 systems"));
    c.device(&["set", id, "--folder", "psx"]).assert().code(2);
}

#[test]
fn a_twin_card_names_its_options() {
    let c = Cards::new();
    c.card("Uno", 5);
    c.card("Dos", 5);
    c.add("Uno", &[]);
    (c.device(&["add", c.path("Dos").to_str().unwrap()]).assert())
        .code(1)
        .stderr(contains("--same-as").and(contains("--not-same")));
    c.add("Dos", &["--not-same"]);
    assert_eq!(c.json(&["list"])["devices"].as_array().unwrap().len(), 2);
}

#[test]
fn nothing_outside_the_games_is_printed() {
    let c = Cards::new();
    for i in 0..4 {
        c.put("Tel", &format!("ROMs/gba/{i}.gba"), 700 + i);
    }
    c.put("Tel", "DCIM/IMG_0001.jpg", 10);
    c.put("Tel", "Android/data/secret/x", 10);
    let close = |mode: u32| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let closed = c.path("Tel").join("Android/data");
            std::fs::set_permissions(closed, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        #[cfg(not(unix))]
        let _ = mode;
    };
    close(0);
    let path = c.path("Tel");
    let path = path.to_str().unwrap();
    let mut said = Vec::new();
    let mut run = |args: &[&str]| {
        let out = c.device(args).output().unwrap();
        said.push(String::from_utf8(out.stdout).unwrap());
        said.push(String::from_utf8(out.stderr).unwrap());
    };
    run(&["add", path]);
    run(&["add", path, "--profile", "esde"]);
    let id = c.json(&["list"])["devices"][0]["id"].clone();
    let id = id.as_str().unwrap();
    run(&["compare", id]);
    run(&["compare", id, "--json"]);
    run(&["list", "--json"]);
    close(0o755);
    let said = said.join("\n");
    assert!(said.contains("4 games"), "{said}");
    for name in ["DCIM", "IMG_0001", "Android/data", "secret"] {
        assert!(!said.contains(name), "{name}: {said}");
    }
}

#[test]
fn an_unknown_frontend_is_refused_with_the_list() {
    let c = Cards::new();
    c.put("X", "stuff/x.bin", 10);
    let path = c.path("X");
    let path = path.to_str().unwrap();
    for args in [vec!["add", path], vec!["add", path, "--profile", "nope"]] {
        (c.device(&args).assert())
            .code(2)
            .stderr(contains("--profile").and(contains("anbernic-android")));
    }
}

#[test]
fn a_library_folder_is_refused() {
    let c = Cards::new();
    (c.device(&["add", c.path("Library").to_str().unwrap()])
        .assert())
    .code(1)
    .stderr(contains("is in your library"));
}

#[test]
fn an_unplugged_device_exits_with_3() {
    let c = Cards::new();
    c.card("Uno", 4);
    let id = c.add("Uno", &[]);
    c.unplug("Uno");
    c.device(&["compare", &id]).assert().code(3);
    (c.device(&["compare", &id, "--stored"]).assert().success())
        .stdout(contains("as it was read on 20").and(contains("Game 03")));
}

#[test]
fn a_doubt_names_the_option() {
    let c = Cards::new();
    c.card("Uno", 5);
    c.card("Dos", 5);
    let one = c.add("Uno", &[]);
    let two = c.add("Dos", &["--not-same"]);
    c.unplug("Dos");
    let doubt = || {
        (c.device(&["compare", &one]).assert().code(1))
            .stderr(contains(format!("--same-as {one}")).and(contains(format!("--same-as {two}"))));
    };
    doubt();
    c.device(&["compare", &one, "--same-as", &one])
        .assert()
        .success();
    c.device(&["compare", &one, "--same-as", &two])
        .assert()
        .code(3);
    c.device(&["compare", &one, "--not-same"]).assert().code(3);
    doubt();
}

#[test]
fn many_missing_needs_a_yes() {
    let c = Cards::new();
    c.card("Uno", 60);
    let id = c.add("Uno", &[]);
    // Few enough to know the card, and many to be gone.
    for i in 0..12 {
        let rel = format!("roms/gba/Game {i:02}.gba");
        std::fs::remove_file(c.path("Uno").join(rel)).unwrap();
    }
    (c.device(&["compare", &id]).assert().code(1))
        .stderr(contains("12 of its 60 games").and(contains("--accept-missing")));
    c.device(&["compare", &id, "--accept-missing"])
        .assert()
        .success();
}

#[test]
fn check_reads_whole() {
    let c = Cards::new();
    c.card("Uno", 4);
    c.put("Uno", "roms/gba/A.gba", 500);
    let id = c.add("Uno", &[]);
    let v = c.json(&["compare", &id, "--check"]);
    assert_eq!(v["rows"][0]["proof"], "full");
}

#[test]
fn pair_and_split() {
    let c = Cards::new();
    c.card("Uno", 4);
    let id = c.add("Uno", &[]);
    let v = c.json(&["compare", &id]);
    let of = |side: &str| {
        let rows = v["rows"].as_array().unwrap();
        let row = rows.iter().find(|r| !r[side].is_null()).unwrap();
        row[side]["id"].as_str().unwrap().to_string()
    };
    let (game, library) = (of("device"), of("library"));
    c.device(&["pair", &id, &game, &library]).assert().success();
    let v = c.json(&["compare", &id, "--stored"]);
    assert_eq!(v["counts"]["unsure"], 1);
    c.device(&["split", &id, &game]).assert().success();
    let v = c.json(&["compare", &id, "--stored"]);
    assert!(v["counts"]["unsure"].is_null());
    c.device(&["split", &id, "nope"]).assert().code(2);
}

#[cfg(unix)]
#[test]
fn texts_have_no_control_characters() {
    let c = Cards::new();
    c.card("Uno", 4);
    c.put("Uno", "roms/gba/Evil\x1b[2J.gba", 900);
    c.put("Uno", "roms/Odd\x1b[2J/x.bin", 900);
    let id = c.add("Uno", &[]);
    let out = c.device(&["compare", &id]).output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("Evil") && text.contains("Odd"), "{text}");
    assert!(!text.contains('\x1b'));
}
