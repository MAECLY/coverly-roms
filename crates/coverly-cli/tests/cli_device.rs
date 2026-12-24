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
    /// The folder of the app: one per computer.
    app: &'static str,
}

impl Cards {
    /// A library with `A` and `B` of `gba`, in the volume `Library`.
    fn new() -> Cards {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let cards = Cards {
            _tmp: tmp,
            base,
            app: "app",
        };
        cards.put("Library", "gba/A.gba", 500);
        cards.put("Library", "gba/B.gba", 600);
        cards.library();
        cards
    }

    fn library(&self) {
        self.run(&["library", "create", "--name", "Mi biblioteca"])
            .arg("--location")
            .arg(self.path("Library"))
            .assert()
            .success();
        self.run(&["library", "scan"]).assert().success();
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
            .arg(self.base.join(self.app).join("library"));
        if args[0] == "device" {
            cmd.arg("--cache-dir")
                .arg(self.base.join(self.app).join("cache"));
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

/// But for Coverly's own folder and the date of the root.
fn others(c: &Cards, card: &str) -> std::collections::BTreeMap<String, devices_fx::Entry> {
    let mut all = tree(&c.path(card));
    all.retain(|k, _| !k.is_empty() && !k.starts_with(".coverly"));
    all
}

#[test]
fn a_card_file_is_written_only_with_apply() {
    let c = Cards::new();
    c.card("Uno", 5);
    let path = c.path("Uno");
    let before = tree(&path);
    (c.device(&["add", path.to_str().unwrap()])
        .assert()
        .success())
    .stdout(contains("card-file").and(contains("--create --apply")));
    let id = c.json(&["list"])["devices"][0]["id"].clone();
    let id = id.as_str().unwrap();
    let shown = c.json(&["card-file", id]);
    assert_eq!(
        (&shown["want"], &shown["state"]),
        (&"ask".into(), &"absent".into())
    );
    (c.device(&["card-file", id, "--create"]).assert().success()).stdout(
        contains(".coverly")
            .and(contains("index-a.coverly"))
            .and(contains("--apply")),
    );
    assert_eq!(tree(&path), before);
    (c.device(&["card-file", id, "--update", "--apply"])
        .assert()
        .code(1))
    .stderr(contains("--create"));
    assert_eq!(tree(&path), before);
    c.device(&["card-file", id, "--create", "--apply"])
        .assert()
        .success();
    assert!(path.join(".coverly/index-a.coverly").is_file());
    assert_eq!(others(&c, "Uno").len() + 1, before.len());
    let shown = c.json(&["card-file", id]);
    assert_eq!(
        (&shown["want"], &shown["state"]),
        (&"on".into(), &"ok".into())
    );
    c.device(&["card-file", id, "--create", "--delete"])
        .assert()
        .code(2);
}

#[test]
fn comparing_writes_only_if_it_is_named() {
    let c = Cards::new();
    c.card("Uno", 5);
    let id = c.add("Uno", &[]);
    c.device(&["card-file", &id, "--create", "--apply"])
        .assert()
        .success();
    c.put("Uno", "roms/gba/New.gba", 950);
    let before = tree(&c.path("Uno"));
    c.device(&["compare", &id]).assert().success();
    assert_eq!(tree(&c.path("Uno")), before);
    c.device(&["compare", &id, "--update-card-file"])
        .assert()
        .success();
    let after = tree(&c.path("Uno"));
    assert_ne!(after, before);
    c.device(&["compare", &id, "--stored", "--update-card-file"])
        .assert()
        .code(2);
    // Turned off, the table is shown all the same.
    c.device(&["card-file", &id, "--off"]).assert().success();
    (c.device(&["compare", &id, "--update-card-file"])
        .assert()
        .code(1))
    .stdout(contains("6 only-device"))
    .stderr(contains("off for this card"));
    assert_eq!(tree(&c.path("Uno")), after);
}

#[test]
fn a_second_library_knows_the_card() {
    let mut c = Cards::new();
    // More than what is read again at random.
    c.card("Uno", 80);
    for i in 0..40 {
        let rel = format!("gba/Game {i:02}.gba");
        put(&c.path("Library"), &rel, &noise(700 + i), T + 500_000);
    }
    c.run(&["library", "scan"]).assert().success();
    let one = c.add("Uno", &[]);
    c.device(&["card-file", &one, "--create", "--apply"])
        .assert()
        .success();
    let table = |c: &Cards, id: &str| c.json(&["compare", id])["counts"].clone();
    let first = (
        c.json(&["card-file", &one])["card_id"].clone(),
        table(&c, &one),
    );
    assert!(first.0.is_string());
    let before = tree(&c.path("Uno"));
    c.app = "other";
    c.library();
    let two = c.add("Uno", &[]);
    let second = (
        c.json(&["card-file", &two])["card_id"].clone(),
        table(&c, &two),
    );
    assert_eq!(first, second);
    let text = c.device(&["compare", &two]).output().unwrap();
    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    assert!(text.contains("as the card's own file says"), "{text}");
    assert_eq!(tree(&c.path("Uno")), before);
}

#[test]
fn delete_puts_the_card_back() {
    let c = Cards::new();
    c.card("Uno", 5);
    let before = others(&c, "Uno");
    let id = c.add("Uno", &[]);
    c.device(&["card-file", &id, "--create", "--apply"])
        .assert()
        .success();
    let with = tree(&c.path("Uno"));
    (c.device(&["card-file", &id, "--delete"]).assert().success()).stdout(contains("--apply"));
    assert_eq!(tree(&c.path("Uno")), with);
    c.device(&["card-file", &id, "--delete", "--apply"])
        .assert()
        .success();
    assert!(!c.path("Uno").join(".coverly").exists());
    assert_eq!(others(&c, "Uno"), before);
    assert_eq!(c.json(&["card-file", &id])["want"], "off");
}

#[test]
fn a_card_that_is_not_there_is_code_3() {
    let c = Cards::new();
    c.card("Uno", 5);
    let id = c.add("Uno", &[]);
    c.unplug("Uno");
    for action in ["--create", "--update", "--delete"] {
        for more in [&[][..], &["--apply"]] {
            let args = [&["card-file", &id, action], more].concat();
            c.device(&args).assert().code(3);
        }
    }
    assert_eq!(c.json(&["card-file", &id])["state"], Value::Null);
}

#[test]
fn a_doubt_names_its_answers() {
    let c = Cards::new();
    c.card("Uno", 20);
    let id = c.add("Uno", &[]);
    let create = ["card-file", &id, "--create", "--apply"];
    c.device(&create).assert().success();
    c.put("Uno", "roms/gba/New.gba", 950);
    c.device(&create).assert().success();
    let own = ["index-a", "index-b"].map(|n| c.path("Uno").join(format!(".coverly/{n}.coverly")));
    let image = own.clone().map(|f| std::fs::read(f).unwrap());
    c.put("Uno", "roms/gba/Newer.gba", 951);
    c.device(&create).assert().success();
    // The card goes back to an image of before.
    for (file, was) in own.iter().zip(image) {
        std::fs::write(file, was).unwrap();
    }
    let before = tree(&c.path("Uno"));
    (c.device(&["compare", &id]).assert().code(1)).stderr(
        contains("older than the last one seen")
            .and(contains(format!("--same-as {id}")))
            .and(contains("--not-same")),
    );
    c.device(&create).assert().code(1);
    // An answer to look at it is not one to write on it.
    c.device(&["compare", &id, "--same-as", &id])
        .assert()
        .success();
    c.device(&["card-file", &id, "--update", "--same-as", &id])
        .assert()
        .success();
    assert_eq!(tree(&c.path("Uno")), before);
    let same = ["card-file", &id, "--update", "--same-as", &id, "--apply"];
    c.device(&same).assert().success();
    assert_ne!(tree(&c.path("Uno")), before);
    c.device(&["compare", &id]).assert().success();
}
