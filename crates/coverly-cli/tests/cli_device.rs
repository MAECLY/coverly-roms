//! `coverly device` end to end, on folders that play the part of cards. The
//! volumes are the folders of a temporary one: no real one is looked at.

mod common;
#[path = "../../coverly-core/tests/devices_fx/mod.rs"]
mod devices_fx;

use std::path::PathBuf;

use assert_cmd::Command;
use coverly_core::addons::testing::{bps, ips};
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
fn the_system_of_a_folder_and_of_a_filter_in_any_case() {
    let c = Cards::new();
    for n in 1..=5 {
        c.put("RG", &format!("roms/Games/G{n}.gba"), 500 + n);
    }
    let path = c.path("RG");
    let path = path.to_str().unwrap();
    let folder = |system: &str| format!("{system}=Games");
    let add = |system: &str| {
        let folder = folder(system);
        c.device(&["add", path, "--profile", "batocera", "--folder", &folder])
    };
    add("nope").assert().code(2);
    (add(" GBA").assert().success()).stdout(contains("5 games of 1 systems"));
    let id = c.json(&["list"])["devices"][0]["id"].clone();
    let id = id.as_str().unwrap();
    // The same system, and not a second row of it.
    c.device(&["set", id, "--folder", &folder("Gba")])
        .assert()
        .success();
    let rows = |system: &str| c.json(&["compare", id, "--system", system])["rows"].clone();
    // Five on the card, and the two that only the library has.
    assert_eq!(rows("GBA").as_array().unwrap().len(), 7);
    assert_eq!(rows("GBA"), rows("gba"));
    (c.device(&["compare", id, "--system", "nope"]).assert()).code(2);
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

impl Cards {
    /// A whole package of Switch with one entry of `size`.
    fn nsp(&self, card: &str, rel: &str, size: usize) {
        let mut b = b"PFS0".to_vec();
        for n in [1u32, 16, 0] {
            b.extend(n.to_le_bytes());
        }
        b.extend(0u64.to_le_bytes());
        b.extend((size as u64).to_le_bytes());
        b.extend([0; 8]);
        b.extend(*b"a.nca\0\0\0\0\0\0\0\0\0\0\0");
        b.extend(noise(size));
        put(&self.path(card), rel, &b, T);
    }

    /// A card with `A` and four games of its own, and `B` and three games
    /// of Switch in the library: `Same`, that is on the card too, without
    /// the update and the DLC of the library, and `Aurora` and `Bravo`.
    fn choice(&self) -> String {
        self.card("Uno", 4);
        self.put("Uno", "roms/gba/A.gba", 500);
        for (name, size) in [("Same", 5000), ("Aurora", 5100), ("Bravo", 5200)] {
            self.nsp("Library", &format!("switch/{name}/{name}.nsp"), size);
        }
        self.nsp("Library", "switch/Same/Updates/Same [v65536].nsp", 3000);
        self.nsp("Library", "switch/Same/DLC/Extra.nsp", 2000);
        self.nsp("Library", "switch/Aurora/DLC/One.nsp", 2100);
        self.nsp("Library", "switch/Aurora/DLC/Two.nsp", 2200);
        self.nsp("Uno", "roms/switch/Same.nsp", 5000);
        self.run(&["library", "scan"]).assert().success();
        let id = self.add("Uno", &[]);
        self.device(&["set", &id, "--emulator", "switch=yuzu-family"])
            .assert()
            .success();
        self.json(&["compare", &id]);
        id
    }

    fn row(&self, id: &str, title: &str) -> Value {
        let view = self.json(&["compare", id, "--stored"]);
        let rows = view["rows"].as_array().unwrap();
        let has = |r: &&Value| r["library"]["title"] == title;
        rows.iter().find(has).unwrap().clone()
    }

    fn game(&self, id: &str, title: &str) -> String {
        self.row(id, title)["library"]["id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn will(&self, id: &str, title: &str) -> String {
        let r = self.row(id, title);
        format!(
            "{} {}",
            r["goes"].as_str().unwrap(),
            r["will"].as_str().unwrap()
        )
    }
}

#[test]
fn pick_by_game_system_and_search() {
    let c = Cards::new();
    let id = c.choice();
    let b = c.game(&id, "B");
    let done = c.json(&["pick", &id, "--game", &b, "--game", &b]);
    assert_eq!((&done["games"], &done["to_copy"]), (&1.into(), &1.into()));
    assert_eq!(c.will(&id, "B"), "picked copy");
    c.device(&["pick", &id, "--game", &b, "--no"])
        .assert()
        .success()
        .stdout(contains("1 game no longer chosen for Uno"));
    assert_eq!(c.will(&id, "B"), "no nothing");
    // A system with a search is both.
    let done = c.json(&["pick", &id, "--system", "switch", "--search", "aur"]);
    assert_eq!(done["games"], 1);
    assert_eq!(c.will(&id, "Aurora"), "picked copy");
    let done = c.json(&["pick", &id, "--system", "switch"]);
    assert_eq!(done["games"], 3);
    assert_eq!(c.will(&id, "Same"), "picked complete");
    (c.device(&["pick", &id, "--search", "zzz"])
        .assert()
        .success())
    .stdout(contains("nothing changed"));
    // It has to say which ones.
    c.device(&["pick", &id]).assert().code(2);
    c.device(&["pick", &id, "--game", &b, "--system", "gba"])
        .assert()
        .code(2);
}

#[test]
fn pick_with_its_parts_and_one_item() {
    let c = Cards::new();
    let id = c.choice();
    let aurora = c.game(&id, "Aurora");
    let take = |c: &Cards| {
        let rules = c.json(&["rules", &id, "--game", &aurora]);
        let of = |part: &str| {
            let parts = rules["parts"].as_array().unwrap();
            let p = parts.iter().find(|p| p["part"] == part).unwrap();
            format!(
                "{} {}",
                p["take"].as_str().unwrap(),
                p["from"].as_str().unwrap()
            )
        };
        (of("updates"), of("dlc"), rules["items"].clone())
    };
    let both = c.json(&["pick", &id, "--game", &aurora])["space"]["adds"].as_u64();
    let item = "DLC/One.nsp=no";
    c.device(&[
        "pick",
        &id,
        "--game",
        &aurora,
        "--updates",
        "all",
        "--item",
        item,
    ])
    .assert()
    .success();
    let (updates, dlc, items) = take(&c);
    assert_eq!((&*updates, &*dlc), ("all game", "all normal"));
    assert_eq!(
        items,
        serde_json::json!([{ "rel": "DLC/One.nsp", "take": false }])
    );
    let one = c.json(&["pick", &id, "--search", "zzz"])["space"]["adds"].as_u64();
    assert!(one < both, "{one:?} {both:?}");
    c.device(&["pick", &id, "--game", &aurora, "--item", "DLC/Three.nsp=no"])
        .assert()
        .code(2)
        .stderr(contains("DLC/One.nsp").and(contains("DLC/Two.nsp")));
    c.device(&["pick", &id, "--system", "switch", "--item", item])
        .assert()
        .code(2);
    c.device(&["pick", &id, "--system", "switch", "--no", "--dlc", "all"])
        .assert()
        .code(2);
}

#[test]
fn missing_takes_for_all_or_for_some() {
    let c = Cards::new();
    let id = c.choice();
    let v = c.json(&["missing", &id]);
    assert_eq!(v["games"].as_array().unwrap().len(), 1);
    assert_eq!(v["games"][0]["title"], "Same");
    assert_eq!(v["games"][0]["missing"].as_array().unwrap().len(), 2);
    (c.device(&["missing", &id]).assert().success())
        .stdout(contains("DLC/Extra.nsp").and(contains("--take updates,dlc")));
    // Another game is not touched, and only what is named goes.
    let b = c.game(&id, "B");
    let done = c.json(&["missing", &id, "--take", "dlc", "--game", &b]);
    assert_eq!(done["games"], 0);
    let done = c.json(&["missing", &id, "--take", "dlc"]);
    assert_eq!((&done["games"], &done["to_update"]), (&1.into(), &1.into()));
    let row = c.row(&id, "Same");
    assert_eq!(row["missing"].as_array().unwrap().len(), 1);
    assert_eq!(row["missing"][0]["part"], "dlc");
    // It is still not there: it is said, with what will happen.
    let v = c.json(&["missing", &id]);
    assert_eq!(v["games"][0]["will"], "complete");
    (c.device(&["missing", &id]).assert().success())
        .stdout(contains("DLC/Extra.nsp").and(contains("already chosen")));
    // Asking again does not change what was chosen.
    let done = c.json(&["missing", &id, "--take", "updates"]);
    assert_eq!(done["games"], 0);
    assert_eq!(c.row(&id, "Same")["missing"][0]["part"], "dlc");
    c.device(&["missing", &id, "--take", "art"])
        .assert()
        .code(2)
        .stderr(contains("covers"));
}

#[test]
fn rules_show_where_each_answer_comes_from() {
    let c = Cards::new();
    let id = c.choice();
    (c.device(&["rules", &id]).assert().success())
        .stdout(contains("Only the games that are chosen go").and(contains("Coverly")));
    (c.device(&["rules", &id, "--skip", "dlc", "--take", "cheats"])
        .assert()
        .success())
    .stdout(contains("the device").and(contains("does not count or copy them yet")));
    (c.device(&["rules", &id, "--take", "mods"]).assert().code(2)).stderr(contains("one by one"));
    let aurora = c.game(&id, "Aurora");
    let v = c.json(&["rules", &id, "--game", &aurora, "--take", "dlc"]);
    let parts = v["parts"].as_array().unwrap();
    let from = |name: &str| parts.iter().find(|p| p["part"] == name).unwrap()["from"].clone();
    assert_eq!(
        (from("dlc"), from("cheats")),
        ("game".into(), "device".into())
    );
    let v = c.json(&["rules", &id, "--games", "all"]);
    assert_eq!(
        (&v["all_games"], &v["with_own_answer"]),
        (&true.into(), &1.into())
    );
    assert_eq!(c.will(&id, "Bravo"), "everything copy");
    // Of what goes by itself, a «no» is kept.
    let bravo = c.game(&id, "Bravo");
    c.device(&["pick", &id, "--game", &bravo, "--no"])
        .assert()
        .success();
    assert_eq!(c.will(&id, "Bravo"), "refused nothing");
    c.json(&["rules", &id, "--games", "chosen"]);
    assert_eq!(c.will(&id, "Aurora"), "no nothing");
}

#[test]
fn a_mod_goes_when_it_is_said_by_its_name() {
    let c = Cards::new();
    c.put("Library", "snes/Quest/Quest.sfc", 4096);
    let lib = c.path("Library");
    put(&lib, "snes/Quest/Mods/Spanish.ips", &ips(), T);
    put(&lib, "snes/Quest/Mods/Other.bps", &bps(9999, 7), T);
    // As macOS hands it out of some disks.
    put(&lib, "snes/Quest/Mods/Espan\u{303}ol.ips", &ips(), T);
    let id = c.choice();
    let quest = c.game(&id, "Quest");
    (c.device(&["rules", &id, "--game", &quest])
        .assert()
        .success())
    .stdout(
        contains("Mods/Spanish.ips: no")
            .and(contains(
                "Mods/Other.bps: stays in the library, as it is for another version",
            ))
            .and(contains("the original no longer starts there")),
    );
    let pick = |item: &str| c.device(&["pick", &id, "--game", &quest, "--item", item]);
    (pick("Mods/Other.bps=yes").assert().code(2)).stderr(contains("another version"));
    (pick("Mods/None.ips=yes").assert().code(2)).stderr(contains("Mods/Spanish.ips"));
    pick("Mods/Espa\u{f1}ol.ips=no").assert().success();
    pick("Mods/Spanish.ips=yes").assert().success();
    let v = c.json(&["rules", &id, "--game", &quest]);
    let taken: Vec<_> = (v["mods"].as_array().unwrap().iter())
        .map(|m| (m["rel"].as_str().unwrap(), m["take"].as_bool().unwrap()))
        .collect();
    let want = [
        ("Mods/Espan\u{303}ol.ips", false),
        ("Mods/Other.bps", false),
        ("Mods/Spanish.ips", true),
    ];
    assert_eq!(taken, want);
    (c.device(&["sync", &id, "--yes-this-card", "--apply"])
        .assert())
    .success();
    assert_eq!(
        std::fs::read(c.path("Uno").join("roms/snes/Quest.ips")).unwrap(),
        ips()
    );
    (c.device(&["rules", &id, "--game", &quest])
        .assert()
        .success())
    .stdout(contains("Mods/Spanish.ips: on the device"));
}

/// As in its sheet: the game stays as it is, and gets only the mod.
#[test]
fn a_mod_does_not_choose_a_game_that_is_there() {
    let c = Cards::new();
    for (name, size) in [("Quest", 4096), ("Changed", 5000)] {
        c.put("Library", &format!("snes/{name}/{name}.sfc"), size);
        let lib = c.path("Library");
        put(&lib, &format!("snes/{name}/Mods/Spanish.ips"), &ips(), T);
        c.put("Uno", &format!("roms/snes/{name}.sfc"), size);
    }
    let id = c.choice();
    // It was the same, and is not any more.
    c.put("Uno", "roms/snes/Changed.sfc", 6000);
    c.json(&["compare", &id]);
    let pick = |game: &str, item: &str| {
        c.device(&["pick", &id, "--game", &c.game(&id, game), "--item", item])
    };
    assert_eq!(c.will(&id, "Quest"), "as-is nothing");
    (pick("Quest", "Mods/Spanish.ips=yes").assert().success())
        .stdout(contains("1 mod answered for"));
    assert_eq!(c.will(&id, "Quest"), "as-is complete");
    pick("Quest", "Mods/Spanish.ips=no").assert().success();
    assert_eq!(c.will(&id, "Quest"), "as-is nothing");
    (pick("Changed", "Mods/Spanish.ips=yes").assert().code(2))
        .stderr(contains("the game there is not the same as yours"));
    assert_eq!(c.will(&id, "Changed"), "as-is nothing");
}

#[test]
fn a_template_is_copied_at_once_and_says_so() {
    let c = Cards::new();
    let id = c.choice();
    let template = |args: &[&str]| {
        let mut all = vec!["template"];
        all.extend(args);
        c.device(&all)
    };
    (template(&["list"]).assert().success()).stdout(
        contains("minimal")
            .and(contains("small-card"))
            .and(contains("full")),
    );
    let aurora = c.game(&id, "Aurora");
    let will = c.will(&id, "Aurora");
    c.json(&["rules", &id, "--game", &aurora, "--skip", "dlc"]);
    (template(&["apply", &id, "small-card"]).assert().success()).stdout(
        contains("Uno says now what small-card does:")
            .and(contains("DLC: no, before all"))
            .and(contains("Kept: the answers of"))
            .and(contains("The games you chose are the same.").and(contains("emos").not())),
    );
    assert_eq!(c.will(&id, "Aurora"), will);
    (template(&["apply", &id, "SMALL card"]).assert().success())
        .stdout(contains("Uno already says what small-card does"));
    // Kept, copied by its name in any case, and forgotten.
    (template(&["save", &id, "Para el tren"]).assert().success())
        .stdout(contains("DLC: no").and(contains("Updates: the latest")));
    (template(&["save", &id, "para el TREN"]).assert().code(2)).stderr(contains("taken"));
    (template(&["apply", &id, "Completo"]).assert().success())
        .stdout(contains("are the same. Demos go now with their game."));
    (template(&["apply", &id, "minimal"]).assert().success()).stdout(contains(
        "are the same. Demos no longer go with their game.",
    ));
    c.json(&["template", "apply", &id, "small-card"]);
    let full = c.json(&["template", "apply", &id, "full", "--drop-exceptions"]);
    assert_eq!(
        (&full["exceptions_dropped"], &full["template"]["id"]),
        (&true.into(), &"full".into())
    );
    assert_eq!(
        full["changes"][0].to_string(),
        r#"{"after":"all","before":"no","part":"dlc"}"#
    );
    let v = c.json(&["rules", &id]);
    assert_eq!(v["with_own_answer"], 0);
    let back = c.json(&["template", "apply", &id, "para el tren"]);
    assert_eq!(back["template"]["name"], "Para el tren");
    let list = &c.json(&["template", "list"])["templates"];
    assert_eq!(list.as_array().unwrap().len(), 4);
    template(&["delete", "full"]).assert().code(2);
    (template(&["delete", "Para el tren"]).assert().success()).stdout(contains("No device"));
    (template(&["apply", &id, "Para el tren"]).assert().code(2)).stderr(contains("no template"));
}

#[test]
fn inherit_deletes_it() {
    let c = Cards::new();
    let id = c.choice();
    let aurora = c.game(&id, "Aurora");
    c.json(&[
        "pick",
        &id,
        "--game",
        &aurora,
        "--dlc",
        "none",
        "--item",
        "DLC/One.nsp=yes",
    ]);
    let v = c.json(&["rules", &id, "--game", &aurora, "--inherit", "dlc"]);
    assert_eq!(
        (&v["items"], &v["with_own_answer"]),
        (&serde_json::json!([]), &0.into())
    );
    c.json(&["rules", &id, "--take", "updates=all"]);
    let v = c.json(&["rules", &id, "--inherit", "updates"]);
    assert_eq!(
        (&v["parts"][0]["take"], &v["parts"][0]["from"]),
        (&"latest".into(), &"normal".into())
    );
}

#[test]
fn pick_missing_and_rules_leave_the_card_alone() {
    let c = Cards::new();
    let id = c.choice();
    c.device(&["card-file", &id, "--create", "--apply"])
        .assert()
        .success();
    let before = (tree(&c.path("Uno")), tree(&c.path("Library")));
    c.json(&["pick", &id, "--system", "switch", "--updates", "all"]);
    c.json(&["missing", &id, "--take", "updates,dlc"]);
    c.json(&["rules", &id, "--games", "all", "--skip", "art"]);
    assert_eq!((tree(&c.path("Uno")), tree(&c.path("Library"))), before);
    // And they work with the card away.
    c.unplug("Uno");
    c.json(&["pick", &id, "--search", "a", "--no"]);
    c.json(&["missing", &id]);
}

#[test]
fn an_unknown_game_is_a_usage_error_and_changes_nothing() {
    let c = Cards::new();
    let id = c.choice();
    let b = c.game(&id, "B");
    for args in [
        &["pick", &id, "--game", &b, "--game", "nope"][..],
        &["pick", &id, "--system", "nope"],
        &["missing", &id, "--take", "updates", "--game", "nope"],
        &["rules", &id, "--game", "nope", "--skip", "dlc"],
        &["rules", &id, "--games", "all", "--skip", "nope"],
        &["rules", &id, "--take", "dlc", "--skip", "dlc"],
        &["rules", &id, "--take", "dlc", "--skip", "saves"],
        &["rules", &id, "--take", "extras:Manual"],
        &["pick", &id, "--search", ""],
        &["pick", &id, "--system", "gba", "--search", " "],
    ] {
        c.device(args).assert().code(2);
    }
    c.device(&["pick", "nope", "--game", &b]).assert().code(2);
    assert_eq!(c.will(&id, "B"), "no nothing");
    let v = c.json(&["rules", &id]);
    assert_eq!(
        (&v["all_games"], &v["with_own_answer"]),
        (&false.into(), &0.into())
    );
    assert!(v["parts"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["from"] == "normal"));
}

#[test]
fn json_has_a_pinned_shape() {
    let c = Cards::new();
    let id = c.choice();
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    let done = c.json(&["pick", &id, "--search", "aurora"]);
    assert_eq!(
        keys(&done),
        [
            "collections",
            "device",
            "freed",
            "games",
            "held",
            "kept_own",
            "picked",
            "space",
            "to_copy",
            "to_decide",
            "to_update"
        ]
    );
    let space = [
        "adds",
        "art",
        "art_place",
        "free",
        "games",
        "need",
        "short_by",
        "sure",
        "systems",
        "total",
        "waiting",
    ];
    assert_eq!(keys(&done["space"]), space);
    let plan = c.json(&["sync", &id]);
    let all = [
        "art",
        "bad_lists",
        "by_ra",
        "console_unseen",
        "device",
        "games",
        "left",
        "lists",
        "never",
        "pictures",
        "space",
        "unsaved_lists",
        "written",
    ];
    assert_eq!(keys(&plan), all);
    let game = [
        "files",
        "game",
        "new_folder",
        "renamed",
        "system",
        "title",
        "warn",
    ];
    assert_eq!(keys(&plan["games"][0]), game);
    let file = ["from", "mtime_ns", "root_id", "size", "to"];
    assert_eq!(keys(&plan["games"][0]["files"][0]), file);
    assert_eq!(keys(&plan["space"]), space);
    assert_eq!(keys(&plan["never"]), ["bios", "licences", "saves"]);
    let picked = ["all_updates", "stays", "to_copy", "to_update", "waiting"];
    assert_eq!(keys(&done["picked"]), picked);
    let v = c.json(&["missing", &id]);
    assert_eq!(keys(&v), ["device", "games", "refused"]);
    assert_eq!(
        keys(&v["games"][0]),
        [
            "goes",
            "id",
            "missing",
            "stays",
            "system_id",
            "title",
            "will"
        ]
    );
    let v = c.json(&["rules", &id]);
    let all = [
        "all_games",
        "collections",
        "device",
        "game",
        "goes",
        "items",
        "mods",
        "mods_away",
        "parts",
        "prefer_ra",
        "system",
        "systems",
        "with_own_answer",
    ];
    assert_eq!(keys(&v), all);
    assert_eq!(keys(&v["parts"][0]), ["counted", "from", "part", "take"]);
}

#[test]
fn an_emulator_and_a_folder_are_kept_apart() {
    let c = Cards::new();
    let id = c.choice();
    // Its folder is said later, and the emulator stays.
    c.device(&["set", &id, "--folder", "switch=switch"])
        .assert()
        .success();
    assert_eq!(c.row(&id, "Same")["missing"].as_array().unwrap().len(), 2);
    c.device(&["set", &id, "--emulator", "switch=pcsx2"])
        .assert()
        .code(2)
        .stderr(contains("yuzu-family"));
}

#[test]
fn games_that_were_not_compared_are_said() {
    let c = Cards::new();
    c.card("Uno", 1);
    let id = c.add("Uno", &[]);
    (c.device(&["pick", &id, "--system", "gba"])
        .assert()
        .success())
    .stdout(
        contains("To copy: 2.")
            .and(contains("They take about"))
            .and(contains("3 games are not compared yet, so this may change")),
    );
}

#[test]
fn stopping_offers_again_what_was_lacking() {
    let c = Cards::new();
    let id = c.choice();
    let same = c.game(&id, "Same");
    c.json(&["pick", &id, "--game", &same]);
    c.json(&["pick", &id, "--game", &same, "--no"]);
    assert_eq!(c.will(&id, "Same"), "as-is nothing");
    let done = c.json(&["missing", &id, "--take", "updates,dlc"]);
    assert_eq!((&done["games"], &done["to_update"]), (&1.into(), &1.into()));
    // What was never chosen does not stop.
    let b = c.game(&id, "Bravo");
    (c.device(&["pick", &id, "--game", &b, "--no"])
        .assert()
        .success())
    .stdout(contains("no longer").not().and(contains("nothing changed")));
}

#[test]
fn a_refused_game_is_said_apart_from_the_ones_that_lack() {
    let c = Cards::new();
    let id = c.choice();
    c.json(&["rules", &id, "--games", "all"]);
    let same = c.game(&id, "Same");
    c.json(&["pick", &id, "--game", &same, "--no"]);
    assert_eq!(c.json(&["missing", &id])["refused"], 1);
    (c.device(&["missing", &id]).assert().success())
        .stdout(contains("You said no to 1 game that is there"));
}

#[test]
fn what_stays_in_the_library_is_said() {
    let c = Cards::new();
    let id = c.choice();
    // muOS has no Switch emulator that Coverly knows.
    c.device(&["set", &id, "--emulator", "switch=", "--profile", "muos"])
        .assert()
        .success();
    (c.device(&["pick", &id, "--system", "switch"])
        .assert()
        .success())
    .stdout(contains("Stays in the library: 1 update and 3 DLC").and(contains("--emulator")));
    (c.device(&["missing", &id]).assert().success())
        .stdout(contains("Stays in the library: 1 update and 1 DLC"));
}

#[test]
fn an_update_without_its_game_is_not_taken_by_a_system() {
    let c = Cards::new();
    c.nsp("Library", "switch/Gone/Updates/Gone [v65536].nsp", 3000);
    let id = c.choice();
    (c.device(&["pick", &id, "--system", "switch"])
        .assert()
        .success())
    .stdout(contains("3 games chosen").and(contains("without its game")));
}

#[test]
fn pick_follows_a_collection() {
    let c = Cards::new();
    let id = c.choice();
    let collection = |args: &[&str]| {
        let mut all = vec!["library", "collection"];
        all.extend(args);
        c.run(&all).assert().success();
    };
    let of = |system: &str| format!(r#"{{"v":1,"all":[{{"field":"system","in":["{system}"]}}]}}"#);
    collection(&["create", "De Switch", "--rule", &of("switch")]);
    c.device(&["pick", &id, "--collection", "de switch"])
        .assert()
        .success()
        .stdout(
            contains(
                "Uno follows De Switch (3 games). Its games go, also the ones that enter it later",
            )
            .and(contains("Nothing was written on the device.")),
        );
    assert_eq!(c.will(&id, "Aurora"), "collection copy");
    // It was there: it stays as it is.
    assert_eq!(c.will(&id, "Same"), "as-is nothing");
    // A «no» of one game wins, and is kept while it is followed.
    let aurora = c.game(&id, "Aurora");
    c.json(&["pick", &id, "--game", &aurora, "--no"]);
    assert_eq!(c.will(&id, "Aurora"), "refused nothing");
    let v = c.json(&["rules", &id]);
    assert_eq!(v["collections"][0]["name"], "De Switch");
    assert_eq!(v["collections"][0]["games"], 3);
    (c.device(&["rules", &id]).assert().success()).stdout(contains("Follows De Switch (3 games)."));
    let bravo = c.game(&id, "Bravo");
    (c.device(&["rules", &id, "--game", &bravo])
        .assert()
        .success())
    .stdout(contains("Bravo goes, by the collection De Switch."));
    // A second one is added, and one is left with --no.
    collection(&["create", "De GBA", "--rule", &of("gba")]);
    let v = c.json(&["pick", &id, "--collection", "De GBA"]);
    assert_eq!(v["collections"].as_array().unwrap().len(), 2);
    (c.device(&["pick", &id, "--collection", "De Switch", "--no"])
        .assert()
        .success())
    .stdout(contains(
        "Uno no longer follows De Switch. What is on the device stays there.",
    ));
    assert_eq!(c.will(&id, "Bravo"), "no nothing");
    assert_eq!(c.will(&id, "B"), "collection copy");
    // What goes with its games is said with `device rules`.
    for args in [
        &["pick", &id, "--collection", "De GBA", "--dlc", "none"][..],
        &["pick", &id, "--collection", "De GBA", "--system", "gba"],
        &["pick", &id, "--collection", "nope"],
        &["pick", &id, "--collection", "@hidden"],
    ] {
        c.device(args).assert().code(2);
    }
}

#[test]
fn a_collection_that_needs_a_disk_that_is_away_says_it() {
    let c = Cards::new();
    let id = c.choice();
    let rule = r#"{"v":1,"all":[{"field":"art","in":["missing-cover"]}]}"#;
    let args = [
        "library",
        "collection",
        "create",
        "Sin caratula",
        "--rule",
        rule,
    ];
    c.run(&args).assert().success();
    c.device(&["pick", &id, "--collection", "Sin caratula"])
        .assert()
        .success();
    assert_eq!(c.will(&id, "Bravo"), "collection copy");
    c.unplug("Library");
    (c.device(&["rules", &id]).assert().success()).stdout(contains(
        "Follows Sin caratula (0 games).\nWhether Sin caratula has 5 games is not known: their disk is not connected or could not be read.",
    ));
}

/// `B` is another version there with the same name, and `Comet` with a name
/// of its own. Both are chosen.
fn two_versions(c: &Cards) -> String {
    c.put("Library", "gba/Comet (USA).gba", 900);
    c.put("Uno", "roms/gba/Comet (Europe).gba", 950);
    c.put("Uno", "roms/gba/B.gba", 650);
    let id = c.choice();
    c.json(&["pick", &id, "--system", "gba"]);
    id
}

#[test]
fn sync_lists_and_writes_nothing() {
    let c = Cards::new();
    let id = c.choice();
    let nothing = c.device(&["sync", &id]).assert().success();
    nothing.stdout(contains("Nothing would be copied to Uno."));
    c.json(&["pick", &id, "--search", "aurora"]);
    let before = (tree(&c.path("Uno")), tree(&c.path("Library")));
    c.device(&["sync", &id]).assert().success().stdout(
        contains("roms/switch/Aurora.nsp")
            .and(contains("1 game would be copied to Uno: 3 files."))
            .and(contains("Nothing was written on the device")),
    );
    let plan = c.json(&["sync", &id]);
    assert_eq!(plan["games"].as_array().unwrap().len(), 1);
    assert_eq!(plan["written"], false);
    assert_eq!((tree(&c.path("Uno")), tree(&c.path("Library"))), before);
    // What is there is looked at now: it needs the card.
    c.unplug("Uno");
    c.device(&["sync", &id]).assert().code(3);
}

/// Batocera does not show the archives of PC-88.
#[test]
fn sync_takes_a_game_out_of_its_archive() {
    let c = Cards::new();
    let zip = |names: &[&str]| {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for name in names {
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file(*name, options).unwrap();
            std::io::Write::write_all(&mut zip, &noise(3000)).unwrap();
        }
        zip.finish().unwrap().into_inner()
    };
    let library = c.path("Library");
    put(&library, "pc88/One.zip", &zip(&["a.d88"]), T);
    put(&library, "pc88/Two.zip", &zip(&["a.d88", "b.d88"]), T);
    c.run(&["library", "scan"]).assert().success();
    let before = tree(&library);
    c.card("Uno", 4);
    let id = c.add("Uno", &[]);
    c.json(&["pick", &id, "--system", "pc88"]);
    c.device(&["sync", &id]).assert().success().stdout(
        contains("One: it is taken out of its archive, that the device does not open.")
            .and(contains("there is more than one file inside")),
    );
    c.applied(&id, &["--yes-this-card"]);
    let there = std::fs::read(c.path("Uno").join("roms/pc88/One.d88")).unwrap();
    assert!(there == noise(3000));
    assert_eq!(tree(&library), before);
    // Nor does it ask what to do with it the next time.
    let plan = c.json(&["sync", &id]);
    assert_eq!(plan["games"].as_array().unwrap().len(), 0);
    assert_eq!(plan["left"].as_array().unwrap().len(), 1, "{plan}");
}

/// Runs what may write on a card, with the journals beside the library.
impl Cards {
    fn writes(&self, args: &[&str]) -> Command {
        let mut cmd = self.run(args);
        cmd.arg("--data-dir").arg(self.base.join("app/data"));
        cmd
    }

    fn apply(&self, id: &str, more: &[&str]) -> Command {
        self.writes(&[&["device", "sync", id, "--apply"], more].concat())
    }

    /// The report of a copy that ends well.
    fn applied(&self, id: &str, more: &[&str]) -> Value {
        let out = (self.apply(id, &["--json"]).args(more)).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// `Uno`, with four games of its own, and `A` and `B` chosen for it.
    fn two_chosen(&self) -> String {
        self.card("Uno", 4);
        let id = self.add("Uno", &[]);
        self.json(&["pick", &id, "--system", "gba"]);
        id
    }

    /// Copies to `id` and is killed in the middle of its second game.
    fn killed(&self, id: &str) -> String {
        let args = ["device", "sync", id, "--apply", "--yes-this-card"];
        let mut child = common::coverly_child()
            .env("COVERLY_TEST_VOLUMES", self.base.join("volumes"))
            .args(args)
            .arg("--library-dir")
            .arg(self.base.join("app/library"))
            .arg("--cache-dir")
            .arg(self.base.join("app/cache"))
            .arg("--data-dir")
            .arg(self.base.join("app/data"))
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let games = self.path("Uno").join("roms/gba");
        let since = std::time::Instant::now();
        let writing = || {
            let files = std::fs::read_dir(&games).unwrap().flatten();
            files
                .filter(|e| e.file_name().to_string_lossy().starts_with(".coverly-"))
                .any(|e| e.metadata().is_ok_and(|m| m.len() > 1 << 20))
        };
        while !writing() {
            assert!(child.try_wait().unwrap().is_none(), "it ended before");
            assert!(since.elapsed().as_secs() < 60, "it never got there");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        child.kill().unwrap();
        child.wait().unwrap();
        self.last_job()
    }

    fn last_job(&self) -> String {
        let jobs = std::fs::read_dir(self.base.join("app/data/jobs")).unwrap();
        let names = jobs.map(|e| e.unwrap().file_name().into_string().unwrap());
        let mut jobs: Vec<String> = names
            .filter_map(|n| Some(n.strip_suffix(".jsonl")?.to_string()))
            .collect();
        jobs.sort();
        jobs.pop().unwrap()
    }
}

#[test]
fn without_apply_nothing_is_written() {
    let c = Cards::new();
    let id = c.two_chosen();
    let before = tree(&c.path("Uno"));
    (c.device(&["sync", &id]).assert().success())
        .stdout(contains("2 games would be copied to Uno").and(contains("use --apply")));
    for option in ["--yes-this-card", "--large", "--resume=x"] {
        c.device(&["sync", &id, option]).assert().code(2);
    }
    assert_eq!(tree(&c.path("Uno")), before);
    assert!(!c.base.join("app/data").exists());
}

#[test]
fn a_card_not_proven_needs_the_option_each_time() {
    let c = Cards::new();
    let id = c.two_chosen();
    let before = tree(&c.path("Uno"));
    let refused = |c: &Cards| {
        (c.apply(&id, &[]).assert().code(1)).stderr(
            contains("nothing was written")
                .and(contains(". It has "))
                .and(contains("if it is Uno, use --yes-this-card")),
        );
    };
    refused(&c);
    assert_eq!(tree(&c.path("Uno")), before);
    let done = c.applied(&id, &["--yes-this-card"]);
    assert_eq!(done["written"], true);
    assert_eq!(done["done"].as_array().unwrap().len(), 2);
    assert_eq!((&done["left"], &done["paused"]), (&0.into(), &Value::Null));
    assert_eq!(done["kept"], true);
    for name in ["A.gba", "B.gba"] {
        let read = |p: PathBuf| std::fs::read(p).unwrap();
        assert_eq!(
            read(c.path("Uno").join("roms/gba").join(name)),
            read(c.path("Library").join("gba").join(name))
        );
    }
    // That yes was of that command.
    c.put("Library", "gba/C.gba", 650);
    c.run(&["library", "scan"]).assert().success();
    c.json(&["compare", &id]);
    c.json(&["pick", &id, "--system", "gba"]);
    refused(&c);
    assert!(!c.path("Uno").join("roms/gba/C.gba").exists());
}

/// The program is killed while it writes.
#[test]
fn resume_and_undo_ask_again() {
    let c = Cards::new();
    c.put("Library", "gba/C.gba", 48 << 20);
    c.run(&["library", "scan"]).assert().success();
    let id = c.two_chosen();
    let before = others(&c, "Uno");
    let job = c.killed(&id);
    (c.apply(&id, &["--yes-this-card"]).assert().code(1))
        .stderr(contains(format!("--resume {job}")).and(contains("coverly undo --job")));
    let on = ["--resume", &job];
    (c.apply(&id, &on).assert().code(1)).stderr(contains("--yes-this-card"));
    assert!(!c.path("Uno").join("roms/gba/C.gba").exists());
    let done = c.applied(&id, &["--resume", &job, "--yes-this-card"]);
    assert_eq!(done["job"], job.as_str());
    assert_eq!(done["done"].as_array().unwrap().len(), 3);
    let undo = ["undo", "--job", &job];
    (c.writes(&undo).assert().code(1)).stderr(contains("--yes-this-card"));
    assert!(c.path("Uno").join("roms/gba/C.gba").exists());
    // The last job of the library is another thing.
    (c.writes(&["undo"]).assert().code(1)).stderr(contains("nothing to undo"));
    (c.writes(&[&undo[..], &["--yes-this-card"]].concat())
        .assert()
        .success())
    .stdout(contains("3 games removed from Uno"));
    let names = |t: std::collections::BTreeMap<String, devices_fx::Entry>| {
        t.into_keys().collect::<Vec<_>>()
    };
    assert_eq!(names(others(&c, "Uno")), names(before));
    (c.writes(&undo).assert().code(1)).stderr(contains("nothing to undo"));
    (c.writes(&["undo", "--list"]).assert().success())
        .stdout(contains("device").and(contains("undone")));
}

/// A card with so few games is asked in every command, so an undo needs a way
/// to answer.
#[test]
fn a_card_with_one_game_can_be_undone() {
    let c = Cards::new();
    c.card("Uno", 1);
    let id = c.add("Uno", &[]);
    let a = c.game(&id, "A");
    c.json(&["compare", &id, "--same-as", &id]);
    c.json(&["pick", &id, "--game", &a]);
    let before = others(&c, "Uno").into_keys().collect::<Vec<_>>();
    let same = ["--same-as", &id];
    c.applied(&id, &[&same[..], &["--yes-this-card"]].concat());
    let copied = tree(&c.path("Uno"));
    let job = c.last_job();
    let undo = |more: &[&str]| c.writes(&[&["undo", "--job", &job], more].concat());
    // Which card it is, and that it may be written on, are two questions.
    (undo(&["--yes-this-card"]).assert().code(1)).stderr(
        contains(format!("if it is Uno, use --same-as {id}")).and(contains("--not-same").not()),
    );
    (undo(&same).assert().code(1)).stderr(contains("--yes-this-card"));
    undo(&["--same-as", "nope", "--yes-this-card"])
        .assert()
        .code(2);
    assert_eq!(tree(&c.path("Uno")), copied);
    (undo(&["--same-as", &id, "--yes-this-card"])
        .assert()
        .success())
    .stdout(contains("1 game removed from Uno"));
    assert_eq!(others(&c, "Uno").into_keys().collect::<Vec<_>>(), before);
}

/// The answer is wrong: what is there now is another card.
#[test]
fn a_wrong_answer_undoes_nothing_on_another_card() {
    let c = Cards::new();
    c.card("Uno", 1);
    let id = c.add("Uno", &[]);
    let a = c.game(&id, "A");
    c.json(&["compare", &id, "--same-as", &id]);
    c.json(&["pick", &id, "--game", &a]);
    let yes = ["--same-as", &id, "--yes-this-card"];
    c.applied(&id, &yes);
    let job = c.last_job();
    let right = c.base.join("Right");
    std::fs::rename(c.path("Uno"), &right).unwrap();
    let undo = [&["undo", "--job", &job][..], &yes].concat();
    let only = [&undo[..], &["--only-what-matches"]].concat();
    // Its game has the name of the one that was copied, and is another.
    c.card("Uno", 1);
    c.put("Uno", "roms/gba/A.gba", 501);
    let before = tree(&c.path("Uno"));
    for undo in [&undo, &only] {
        (c.writes(undo).assert().code(1)).stderr(contains("it may be another card"));
        assert_eq!(tree(&c.path("Uno")), before);
    }
    // The right one can still be undone.
    c.unplug("Uno");
    std::fs::rename(&right, c.path("Uno")).unwrap();
    (c.writes(&undo).assert().success()).stdout(contains("1 game removed from Uno"));
}

/// The same, with nothing of the copy there.
#[test]
fn a_wrong_answer_on_a_card_without_the_copy_changes_nothing() {
    let c = Cards::new();
    c.card("Uno", 1);
    let id = c.add("Uno", &[]);
    c.json(&["compare", &id, "--same-as", &id]);
    c.json(&["pick", &id, "--system", "gba"]);
    let yes = ["--same-as", &id, "--yes-this-card"];
    c.applied(&id, &yes);
    let job = c.last_job();
    let right = c.base.join("Right");
    std::fs::rename(c.path("Uno"), &right).unwrap();
    c.card("Uno", 1);
    let before = tree(&c.path("Uno"));
    let undo = [&["undo", "--job", &job][..], &yes].concat();
    let only = [&undo[..], &["--only-what-matches"]].concat();
    for undo in [&undo, &only] {
        (c.writes(undo).assert().code(1)).stderr(contains("it may be another card"));
        assert_eq!(tree(&c.path("Uno")), before);
    }
    // It was not closed: the right one can still be undone.
    c.unplug("Uno");
    std::fs::rename(&right, c.path("Uno")).unwrap();
    (c.writes(&undo).assert().success()).stdout(contains("2 games removed from Uno"));
}

/// The id of another device is not an answer to whose copy it was.
#[test]
fn same_as_is_only_for_the_copy_of_that_device() {
    let c = Cards::new();
    let id = c.two_chosen();
    c.applied(&id, &["--yes-this-card"]);
    let job = c.last_job();
    c.card("Dos", 9);
    let other = c.add("Dos", &[]);
    let before = (tree(&c.path("Uno")), tree(&c.path("Dos")));
    let undo = |more: &[&str]| c.writes(&[&["undo"], more].concat());
    let wrong = ["--job", &job, "--same-as", &other, "--yes-this-card"];
    (undo(&wrong).assert().code(2)).stderr(contains("Uno").and(contains(&*id)));
    (undo(&["--job", "nope", "--same-as", &id]).assert().code(2))
        .stderr(contains("--same-as is only for a copy to a device"));
    // Without the job, there is none that it could be of.
    undo(&["--same-as", &id]).assert().code(2);
    assert_eq!((tree(&c.path("Uno")), tree(&c.path("Dos"))), before);
}

#[test]
fn the_other_program_is_working() {
    let c = Cards::new();
    let id = c.two_chosen();
    let before = tree(&c.path("Uno"));
    let dir = c.base.join("app/library");
    let storage = coverly_core::library::LibraryDb::open(&dir)
        .unwrap()
        .device(&id)
        .unwrap()
        .storages[0]
        .id
        .clone();
    let lease = coverly_core::devices::lease::StorageLease::take(&dir, &storage).unwrap();
    c.apply(&id, &["--yes-this-card"]).assert().code(1);
    assert_eq!(tree(&c.path("Uno")), before);
    drop(lease);
    c.applied(&id, &["--yes-this-card"]);
}

#[test]
fn it_never_removes_nor_changes() {
    let c = Cards::new();
    let id = two_versions(&c);
    c.put("Uno", "roms/gba/B.sav", 40);
    c.put("Uno", "prod.keys", 41);
    let before = others(&c, "Uno");
    let library = tree(&c.path("Library"));
    c.json(&["pick", &id, "--search", "aurora"]);
    c.applied(&id, &["--yes-this-card"]);
    let after = others(&c, "Uno");
    assert!(after.len() > before.len());
    for (name, entry) in &before {
        if matches!(entry, devices_fx::Entry::File { .. }) {
            assert_eq!(after.get(name), Some(entry), "{name}");
        }
    }
    assert_eq!(tree(&c.path("Library")), library);
}

#[test]
fn exit_codes() {
    let c = Cards::new();
    let id = c.two_chosen();
    let yes = "--yes-this-card";
    // Of another device, or of none.
    c.apply("nope", &[yes]).assert().code(2);
    c.apply(&id, &["--resume", "nope", yes]).assert().code(2);
    // A copy that large is asked twice.
    (c.apply(&id, &[yes])
        .env("COVERLY_TEST_LARGE_TRANSFER", "100")
        .assert()
        .code(1))
    .stderr(contains("--large"));
    let large = c
        .apply(&id, &[yes, "--large"])
        .env("COVERLY_TEST_LARGE_TRANSFER", "100")
        .assert();
    large.success().stdout(contains("Copied 2 games to Uno"));
    // There is nothing left to copy.
    (c.apply(&id, &[yes]).assert().success()).stdout(contains("Nothing would be copied"));
    let job = c.last_job();
    c.unplug("Uno");
    c.apply(&id, &[yes]).assert().code(3);
    let undo = ["undo", "--job", &job, yes];
    c.writes(&undo).assert().code(3);
    // Forgotten: it has to be added again.
    c.device(&["forget", &id]).assert().success();
    (c.writes(&undo).assert().code(3)).stderr(contains("coverly device add"));
}

#[test]
fn the_reasons_are_said() {
    let c = Cards::new();
    let id = two_versions(&c);
    // One that was copied by hand, and that the user took away there.
    c.json(&["pick", &id, "--search", "bravo"]);
    c.nsp("Uno", "roms/switch/Bravo.nsp", 5200);
    c.json(&["compare", &id]);
    std::fs::remove_file(c.path("Uno").join("roms/switch/Bravo.nsp")).unwrap();
    c.device(&["sync", &id]).assert().success().stdout(
        contains("Chosen, and not to be copied:")
            .and(contains("B (gba): what the device has is another version"))
            .and(contains("Bravo (switch): you removed it there")),
    );
    let plan = c.json(&["sync", &id]);
    let mut why: Vec<&str> = (plan["left"].as_array().unwrap().iter())
        .map(|l| l["why"]["kind"].as_str().unwrap())
        .collect();
    why.sort_unstable();
    assert_eq!(why, ["held", "to-decide", "to-decide"]);
    // It was chosen, so it is one that no longer goes.
    let no = ["pick", &id, "--search", "bravo", "--no"];
    let b = c.game(&id, "Bravo");
    let done = c.json(&["pick", &id, "--game", &b, "--no"]);
    assert_eq!((&done["games"], &done["freed"]), (&1.into(), &0.into()));
    (c.device(&no).assert().success()).stdout(contains("nothing changed"));
}

/// One that the user never chose is not «nothing changed» either.
#[test]
fn a_no_to_a_removed_one_says_what_it_did() {
    let c = Cards::new();
    let id = c.choice();
    let same = c.game(&id, "Same");
    std::fs::remove_file(c.path("Uno").join("roms/switch/Same.nsp")).unwrap();
    c.json(&["compare", &id]);
    assert_eq!(c.will(&id, "Same"), "no held");
    c.device(&["pick", &id, "--game", &same, "--no"])
        .assert()
        .success()
        .stdout(contains("1 game you removed there").and(contains("nothing changed").not()));
    assert_eq!(c.will(&id, "Same"), "no nothing");
}

#[test]
fn a_decision_is_said_of_one_or_of_all() {
    let c = Cards::new();
    let id = two_versions(&c);
    let before = tree(&c.path("Uno"));
    let both = c.device(&["pick", &id, "--search", "", "--both"]).assert();
    both.code(2);
    // They may be the same game, so they are read whole first.
    c.device(&["pick", &id, "--system", "gba", "--both"])
        .assert()
        .success()
        .stdout(contains("Nothing changed.").and(contains("compare --check")));
    c.json(&["compare", &id, "--check"]);
    // Only the one whose names are free.
    c.device(&["pick", &id, "--system", "gba", "--both"])
        .assert()
        .success()
        .stdout(
            contains("1 game: Uno will have both.").and(contains("It cannot be so for 1 game")),
        );
    let plan = c.json(&["sync", &id]);
    assert_eq!(
        plan["games"][0]["files"][0]["to"],
        "roms/gba/Comet (USA).gba"
    );
    let b = c.game(&id, "B");
    let done = c.json(&["pick", &id, "--game", &b, "--keep-theirs"]);
    assert_eq!((&done["games"], &done["to_decide"]), (&1.into(), &0.into()));
    assert_eq!(c.json(&["sync", &id])["left"], serde_json::json!([]));
    assert_eq!(tree(&c.path("Uno")), before);
    for args in [
        &["pick", &id, "--game", &b, "--both", "--keep-theirs"][..],
        &["pick", &id, "--game", &b, "--both", "--no"],
        &["pick", &id, "--game", &b, "--keep-theirs", "--dlc", "all"],
        &["pick", &id, "--game", "nope", "--both"],
        &["pick", &id, "--both"],
    ] {
        c.device(args).assert().code(2);
    }
}

/// The smallest picture there is.
const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 16, 80, 48, 248, 15, 0, 2,
    4, 1, 96, 141, 188, 187, 113, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

impl Cards {
    /// `Uno`, an Onion card with `A` on it, and `B` chosen: the library has a
    /// cover of both.
    fn with_covers(&self) -> String {
        self.put("Uno", "Roms/GBA/A.gba", 500);
        for i in 0..6 {
            self.put("Uno", &format!("Roms/GBA/Game {i:02}.gba"), 700 + i);
        }
        std::fs::create_dir_all(self.path("Uno").join(".tmp_update")).unwrap();
        for name in ["A", "B"] {
            put(
                &self.path("Library"),
                &format!("gba/.media/{name}.png"),
                &PNG,
                T,
            );
        }
        self.run(&["library", "scan"]).assert().success();
        let id = self.add("Uno", &["--profile", "onion"]);
        self.json(&["compare", &id]);
        self.json(&["pick", &id, "--search", "B"]);
        id
    }
}

#[test]
fn the_covers_go_with_the_games() {
    let c = Cards::new();
    let id = c.with_covers();
    let before = tree(&c.path("Uno"));
    (c.device(&["sync", &id]).assert().success()).stdout(
        contains("Pictures: 1 cover.")
            .and(contains("1 game there already without a cover"))
            .and(contains("--missing-covers")),
    );
    assert_eq!(tree(&c.path("Uno")), before);
    (c.apply(&id, &["--yes-this-card"]).assert().success())
        .stdout(contains("Copied 1 game and 1 picture to Uno"));
    let cover = |name: &str| c.path("Uno").join(format!("Roms/GBA/Imgs/{name}.png"));
    assert!(cover("B").is_file() && !cover("A").exists());
    let undo = ["undo", "--job", &c.last_job(), "--yes-this-card"];
    (c.writes(&undo).assert().success()).stdout(contains("1 game and 1 picture removed"));
    assert!(!cover("B").exists());
}

/// Batocera shows only the covers that its list of games names.
#[test]
fn a_console_with_a_list_gets_its_covers() {
    let c = Cards::new();
    let old = "<gameList>\n\t<game>\n\t\t<path>./Game 01.gba</path>\n\t\t<favorite>true</favorite>\n\t</game>\n</gameList>\n";
    for i in 0..6 {
        c.put("Uno", &format!("roms/gba/Game {i:02}.gba"), 700 + i);
    }
    let list = c.path("Uno").join("roms/gba/gamelist.xml");
    std::fs::write(&list, old).unwrap();
    put(&c.path("Library"), "gba/.media/B.png", &PNG, T);
    c.run(&["library", "scan"]).assert().success();
    let id = c.add("Uno", &["--profile", "batocera"]);
    c.json(&["compare", &id]);
    c.json(&["pick", &id, "--search", "B"]);
    (c.device(&["sync", &id]).assert().success()).stdout(
        contains("Pictures: 1 cover.")
            .and(contains("list of games (gamelist.xml) of gba"))
            .and(contains("Only the games are on this card")),
    );
    let done = c.applied(&id, &["--yes-this-card"]);
    assert_eq!(done["lists"], serde_json::json!(["gba"]));
    let new = std::fs::read_to_string(&list).unwrap();
    assert!(new.contains("./images/B-image.png") && new.contains("<favorite>true<"));
    let undo = ["undo", "--job", &c.last_job(), "--yes-this-card"];
    // Turned off without saving: the line stays until the next undo.
    let card = c.path("Uno");
    let unsaved = card.join("system/configs/emulationstation/recovery/gba/Game 01.xml");
    std::fs::create_dir_all(unsaved.parent().unwrap()).unwrap();
    std::fs::write(&unsaved, "<gameList/>").unwrap();
    (c.writes(&undo).assert().success()).stdout(contains("shut it down from its menu, and undo"));
    assert_eq!(std::fs::read_to_string(&list).unwrap(), new);
    (c.device(&["sync", &id]).assert().success()).stdout(
        contains("without saving its changes to the list of games of gba")
            .and(contains("Only the games").not()),
    );
    std::fs::remove_file(&unsaved).unwrap();
    c.writes(&undo).assert().success();
    assert_eq!(std::fs::read_to_string(&list).unwrap(), old);
    std::fs::write(&list, "<gameList><game>").unwrap();
    (c.device(&["sync", &id]).assert().success()).stdout(contains(
        "The list of games of gba on the device cannot be read",
    ));
}

#[test]
fn the_covers_that_lack_are_asked_for() {
    let c = Cards::new();
    let id = c.with_covers();
    c.json(&["pick", &id, "--search", "B", "--no"]);
    (c.device(&["sync", &id, "--missing-covers"])
        .assert()
        .success())
    .stdout(contains("only pictures").and(contains("Pictures: 1 cover.")));
    let done = c.applied(&id, &["--yes-this-card", "--missing-covers"]);
    assert_eq!(
        (&done["done"], &done["pictures"]),
        (&serde_json::json!([]), &1.into())
    );
    assert!(c.path("Uno").join("Roms/GBA/Imgs/A.png").is_file());
}

/// The undo began to delete the first game and was killed; the card has
/// another name now.
#[test]
fn an_undo_that_stopped_is_only_undone() {
    let c = Cards::new();
    c.put("Library", "gba/C.gba", 48 << 20);
    c.run(&["library", "scan"]).assert().success();
    let id = c.two_chosen();
    let before = others(&c, "Uno");
    let job = c.killed(&id);
    let journal = c.base.join(format!("app/data/jobs/{job}.jsonl"));
    let mut lines = std::fs::read_to_string(&journal).unwrap();
    let done = (lines.lines().find(|l| l.contains("\"game-done\""))).unwrap();
    let undoing = done.replace("\"game-done\"", "\"game-undoing\"");
    lines.truncate(lines.rfind('\n').unwrap() + 1);
    std::fs::write(&journal, format!("{lines}{undoing}\n")).unwrap();
    std::fs::rename(c.path("Uno"), c.path("Uno 1")).unwrap();
    let there = tree(&c.path("Uno 1"));
    let on = ["--resume", &job, "--yes-this-card"];
    (c.apply(&id, &on).assert().code(1)).stderr(contains(format!("coverly undo --job {job}")));
    assert_eq!(tree(&c.path("Uno 1")), there);
    // To forget it, the way that does not go on is not told.
    let forget = (c.writes(&["device", "forget", &id]).assert()).code(1);
    forget.stderr(contains(format!("coverly undo --job {job}")).and(contains("--resume").not()));
    // Its folders go with it, for a shell to take each as one word.
    let apart = c.base.join("my data");
    std::fs::rename(c.base.join("app/data"), &apart).unwrap();
    let mut forget = c.run(&["device", "forget", &id]);
    // The temporary folder is of whoever runs this.
    let path = apart.display().to_string();
    let word = match cfg!(windows) {
        true if path.contains(['$', '`']) => format!("'{}'", path.replace('\'', "''")),
        true => format!("\"{path}\""),
        false => format!("'{}'", path.replace('\'', r"'\''")),
    };
    let told = contains(format!(" --data-dir {word}`")).and(contains(" --library-dir "));
    (forget.arg("--data-dir").arg(&apart).assert().code(1)).stderr(told);
    std::fs::rename(&apart, c.base.join("app/data")).unwrap();
    let undo = ["undo", "--job", &job, "--yes-this-card"];
    c.writes(&undo).assert().success();
    let names = |card| others(&c, card).into_keys().collect::<Vec<_>>();
    assert_eq!(names("Uno 1"), before.into_keys().collect::<Vec<_>>());
}

#[test]
fn a_system_is_said_in_any_case() {
    let c = Cards::new();
    let id = c.choice();
    c.json(&["rules", &id, "--games", "all"]);
    let v = c.json(&["rules", &id, "--system", "SWITCH", "--games", "no"]);
    assert_eq!(
        (&v["system"], &v["goes"]),
        (&"switch".into(), &false.into())
    );
    assert_eq!(v["systems"], serde_json::json!(["switch"]));
    assert_eq!(c.will(&id, "Aurora"), "system-no nothing");
    // A «no» of its games is kept for when the system goes, and is told.
    let no = ["pick", &id, "--system", "Switch", "--no"];
    (c.device(&no).assert().success()).stdout(
        contains("will not go if their system does").and(contains("nothing changed").not()),
    );
    assert_eq!(c.will(&id, "Aurora"), "refused nothing");
    (c.device(&no).assert().success()).stdout(contains("nothing changed"));
}

#[test]
fn rules_of_a_system() {
    let c = Cards::new();
    let id = c.choice();
    let of = |v: &serde_json::Value, part: &str| {
        let parts = v["parts"].as_array().unwrap();
        let p = parts.iter().find(|p| p["part"] == part).unwrap();
        format!(
            "{} {}",
            p["take"].as_str().unwrap(),
            p["from"].as_str().unwrap()
        )
    };
    c.json(&["rules", &id, "--games", "all"]);
    let v = c.json(&["rules", &id, "--system", "switch", "--skip", "dlc"]);
    assert_eq!((&v["system"], &v["goes"]), (&"switch".into(), &true.into()));
    assert_eq!(of(&v, "dlc"), "no system");
    assert_eq!(of(&v, "updates"), "latest normal");
    let aurora = c.game(&id, "Aurora");
    let v = c.json(&["rules", &id, "--game", &aurora]);
    assert_eq!(of(&v, "dlc"), "no system");
    // Its games do not go, but for one that is chosen.
    assert_eq!(c.will(&id, "Aurora"), "everything copy");
    (c.device(&["rules", &id, "--system", "switch", "--games", "no"])
        .assert()
        .success())
    .stdout(contains("do not go").and(contains("the system")));
    assert_eq!(c.will(&id, "Aurora"), "system-no nothing");
    (c.device(&["rules", &id, "--game", &aurora])
        .assert()
        .success())
    .stdout(contains("its system does not go"));
    let v = c.json(&["rules", &id]);
    assert_eq!(v["systems"], serde_json::json!(["switch"]));
    (c.device(&["rules", &id]).assert().success())
        .stdout(contains("1 system with an answer of its own: switch"));
    let v = c.json(&["rules", &id, "--system", "switch", "--games", "inherit"]);
    assert_eq!(v["goes"], true);
    let v = c.json(&["rules", &id, "--system", "switch", "--inherit", "dlc"]);
    assert_eq!(of(&v, "dlc"), "all normal");
    assert_eq!(
        c.json(&["rules", &id])["systems"],
        serde_json::json!([] as [&str; 0])
    );
    for bad in [
        &["rules", &id, "--system", "nope", "--skip", "dlc"][..],
        &["rules", &id, "--system", "switch", "--games", "all"],
        &["rules", &id, "--system", "switch", "--game", &aurora],
        &["rules", &id, "--games", "no"],
    ] {
        c.device(bad).assert().code(2);
    }
}

/// To another computer, with `--devices` and without it.
#[test]
fn devices_go_in_a_library_copy_only_when_asked() {
    let mut c = Cards::new();
    c.card("Uno", 4);
    c.put("Uno", "roms/gba/A.gba", 500);
    let id = c.add("Uno", &[]);
    c.json(&["compare", &id]);
    let file = |name: &str| c.base.join(format!("{name}.coverly-library"));
    let (with, without) = (file("with"), file("without"));
    (c.run(&["library", "export", "--devices"]).arg(&with))
        .assert()
        .success()
        .stdout(contains("exported 2 games, 1 devices and 0 images"));
    (c.run(&["library", "export"]).arg(&without))
        .assert()
        .success()
        .stdout(contains("exported 2 games and 0 images"));

    c.app = "second";
    (c.run(&["library", "import"]).arg(&without))
        .assert()
        .success()
        .stdout(contains("your devices are not in this file"));
    (c.run(&["library", "import", "--apply"]).arg(&with))
        .assert()
        .success()
        .stdout(contains(
            "1 devices: when you connect each card, Coverly asks which one it is",
        ));
    let before = tree(&c.path("Uno"));
    let list = c.json(&["list"]);
    assert_eq!(list["devices"][0]["nickname"], "Uno");
    assert_eq!(list["devices"][0]["state"], "needs-answer");
    // What it had is there without the card.
    let stored = c.json(&["compare", &id, "--stored"]);
    assert_eq!(stored["counts"]["same"], 1);
    (c.device(&["compare", &id]).assert().code(1))
        .stderr(contains("came in a library copy").and(contains(format!("--same-as {id}"))));
    let read = c.json(&["compare", &id, "--same-as", &id]);
    assert_eq!(read["counts"]["same"], 1);
    assert_eq!(tree(&c.path("Uno")), before);

    // One without games keeps its devices, and says that they go aside.
    c.app = "third";
    (c.run(&["library", "import", "--apply"]).arg(&with))
        .assert()
        .success();
    let db = coverly_core::library::LibraryDb::open(&c.base.join("third/library")).unwrap();
    db.conn().execute("DELETE FROM games", []).unwrap();
    drop(db);
    let out = (c.run(&["library", "import", "--json"]).arg(&without))
        .output()
        .unwrap();
    let preview: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(preview["devices"], Value::Null);
    assert_eq!(preview["devices_here"], 1);
}
