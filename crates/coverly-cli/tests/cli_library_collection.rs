//! `coverly library collection` end to end on temp folders (tanda 3.3
//! spec §7.3): every subcommand, @favorites, a dry-run import that writes
//! nothing, --apply, and the exit codes.

mod common;

use std::fs;
use std::path::PathBuf;

use assert_cmd::Command;
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use tempfile::TempDir;

const CHRONO: &str = "SFC/Chrono Trigger (USA).sfc";
const METROID: &str = "SFC/Super Metroid (Japan).sfc";
const FUSION: &str = "GBA/Metroid Fusion (Europe).gba";

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    location: String,
}

impl Fx {
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        for (rel, body) in [(CHRONO, "chrono"), (METROID, "metroid"), (FUSION, "fusion")] {
            let p = base.join("ROMS").join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        fs::create_dir_all(base.join("ROMS/SFC/.media")).unwrap();
        fs::write(base.join("ROMS/SFC/.media/Chrono Trigger (USA).png"), "png").unwrap();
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

    fn db_dir(&self) -> PathBuf {
        self.base.join("app/library")
    }

    fn library(&self, args: &[&str]) -> Command {
        let mut cmd = common::coverly();
        cmd.arg("library")
            .arg("--library-dir")
            .arg(self.db_dir())
            .args(args);
        cmd
    }

    fn coll(&self, args: &[&str]) -> Command {
        let mut cmd = self.library(&["collection"]);
        cmd.args(args);
        cmd
    }

    fn add(&self, name: &str, rels: &[&str]) -> Command {
        let mut cmd = self.coll(&["add", name, "--location", &self.location]);
        for r in rels {
            cmd.arg("--path").arg(r);
        }
        cmd
    }

    fn list_json(&self) -> serde_json::Value {
        let out = self.coll(&["list", "--json"]).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn show_json(&self, name: &str) -> serde_json::Value {
        let out = self.coll(&["show", name, "--json"]).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

fn titles(v: &serde_json::Value) -> Vec<String> {
    v["games"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["title"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn create_add_show_list() {
    let f = Fx::new();
    f.coll(&["create", "RPG pendientes", "--icon", "trophy"])
        .assert()
        .success()
        .stdout(contains("created RPG pendientes (manual"));
    f.add("rpg pendientes", &[CHRONO, FUSION])
        .assert()
        .success()
        .stdout(contains("added 2 games to RPG pendientes"));
    f.coll(&["show", "RPG PENDIENTES"])
        .assert()
        .success()
        .stdout(contains("Chrono Trigger (USA)  snes"))
        .stdout(contains("Metroid Fusion (Europe)  gba"));
    let v = f.show_json("RPG pendientes");
    assert_eq!(
        titles(&v),
        vec!["Chrono Trigger (USA)", "Metroid Fusion (Europe)"]
    );
    let list = f.list_json();
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["", "", "RPG pendientes"]);
    assert_eq!(list[2]["games"], 2);
    assert_eq!(list[2]["icon"], "trophy");
    f.coll(&["list"])
        .assert()
        .success()
        .stdout(contains("Favorites  system  0 games"))
        .stdout(contains("RPG pendientes  manual  2 games"));
}

#[test]
fn smart_from_rule_file_lists_matches() {
    let f = Fx::new();
    let rule = f.base.join("rule.json");
    fs::write(
        &rule,
        r#"{"v":1,"all":[{"field":"system","in":["snes"]},{"field":"art","in":["missing-cover"]}]}"#,
    )
    .unwrap();
    f.coll(&["create", "Sin portada de SNES", "--rule-file"])
        .arg(&rule)
        .assert()
        .success()
        .stdout(contains("smart"));
    let v = f.show_json("sin portada de snes");
    assert_eq!(titles(&v), vec!["Super Metroid (Japan)"]);
    // A rule from another version is refused.
    f.coll(&["create", "Bad", "--rule", r#"{"v":7,"all":[]}"#])
        .assert()
        .code(2)
        .stderr(contains("bad-rule"));
}

#[test]
fn favorites_selector() {
    let f = Fx::new();
    f.add("@favorites", &[METROID]).assert().success();
    let v = f.show_json("@favorites");
    assert_eq!(titles(&v), vec!["Super Metroid (Japan)"]);
    // Hidden games leave other collections unless asked for.
    f.add("@hidden", &[METROID]).assert().success();
    assert!(titles(&f.show_json("@favorites")).is_empty());
    let out = f
        .coll(&["show", "@favorites", "--json", "--include-hidden"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(titles(&v), vec!["Super Metroid (Japan)"]);
    assert_eq!(
        titles(&f.show_json("@hidden")),
        vec!["Super Metroid (Japan)"]
    );
}

#[test]
fn rename_delete_and_system_refusals() {
    let f = Fx::new();
    f.coll(&["create", "A"]).assert().success();
    f.coll(&["rename", "a", "B"])
        .assert()
        .success()
        .stdout(contains("renamed to B"));
    f.coll(&["create", "b"])
        .assert()
        .code(2)
        .stderr(contains("collection-exists"));
    f.coll(&["rename", "@favorites", "Mine"])
        .assert()
        .code(2)
        .stderr(contains("system-collection"));
    f.coll(&["delete", "@hidden", "--yes"])
        .assert()
        .code(2)
        .stderr(contains("system-collection"));
    f.coll(&["delete", "nope", "--yes"])
        .assert()
        .code(2)
        .stderr(contains("unknown-collection"));
    // Without a terminal, delete asks for --yes and deletes nothing.
    f.coll(&["delete", "B"])
        .assert()
        .code(2)
        .stderr(contains("--yes"));
    assert!(f
        .list_json()
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["name"] == "B"));
    f.coll(&["delete", "B", "--yes"])
        .assert()
        .success()
        .stdout(contains("deleted B; undo id"))
        .stdout(contains("coverly library collection undo"));
}

/// The undo id a change printed («…; undo id N (…)»).
fn undo_id(stdout: &[u8]) -> String {
    let text = String::from_utf8_lossy(stdout);
    let after = text.split("undo id ").nth(1).expect("an undo id");
    after
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
}

#[test]
fn undo_brings_back_a_deleted_collection() {
    let f = Fx::new();
    f.coll(&["create", "RPG"]).assert().success();
    f.add("RPG", &[METROID, CHRONO]).assert().success();
    let out = f.coll(&["delete", "RPG", "--yes"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let id = undo_id(&out.stdout);
    assert!(f.coll(&["show", "RPG"]).output().unwrap().status.code() == Some(2));
    f.coll(&["undo", &id])
        .assert()
        .success()
        .stdout(contains("undone: RPG"));
    // Its members are back (shown in its sort, by name).
    assert_eq!(
        titles(&f.show_json("RPG")),
        vec!["Chrono Trigger (USA)", "Super Metroid (Japan)"]
    );
    // An undo id is used once.
    f.coll(&["undo", &id])
        .assert()
        .code(2)
        .stderr(contains("undo-expired"));
    // A member change undoes too.
    let out = f
        .coll(&["remove", "RPG", "--location", &f.location, "--path", CHRONO])
        .output()
        .unwrap();
    let id = undo_id(&out.stdout);
    f.coll(&["undo", &id]).assert().success();
    assert_eq!(
        titles(&f.show_json("RPG")),
        vec!["Chrono Trigger (USA)", "Super Metroid (Japan)"]
    );
}

#[test]
fn export_keeps_existing_files_and_hidden_members() {
    let f = Fx::new();
    f.coll(&["create", "RPG"]).assert().success();
    f.add("RPG", &[CHRONO, METROID]).assert().success();
    // Hidden is a view filter: the export still carries the game.
    f.add("@hidden", &[METROID]).assert().success();
    let out = f.base.join("out");
    fs::create_dir_all(&out).unwrap();
    let mine = out.join("custom-RPG.cfg");
    fs::write(&mine, "my own ES-DE list\n").unwrap();
    f.coll(&["export", "RPG", "--format", "esde", "--out"])
        .arg(&out)
        .assert()
        .success()
        .stdout(contains("custom-RPG (2).cfg"))
        .stdout(contains("1 file was already there and kept"))
        .stdout(contains("2 games exported"));
    assert_eq!(fs::read_to_string(&mine).unwrap(), "my own ES-DE list\n");
    let written = fs::read_to_string(out.join("custom-RPG (2).cfg")).unwrap();
    assert!(written.contains("Super Metroid (Japan).sfc"), "{written}");
    // A second JSON export keeps the first.
    for _ in 0..2 {
        f.coll(&["export", "RPG", "--format", "json", "--out"])
            .arg(&out)
            .assert()
            .success();
    }
    assert!(out.join("coverly-collections.json").exists());
    assert!(out.join("coverly-collections (2).json").exists());
    // --force replaces.
    f.coll(&["export", "RPG", "--format", "esde", "--force", "--out"])
        .arg(&out)
        .assert()
        .success()
        .stdout(contains("already there").not());
    assert!(fs::read_to_string(&mine)
        .unwrap()
        .contains("Chrono Trigger"));
    assert!(!out.join("custom-RPG (3).cfg").exists());
}

#[test]
fn remove_prints_undo_id() {
    let f = Fx::new();
    f.coll(&["create", "A"]).assert().success();
    f.add("A", &[CHRONO, METROID]).assert().success();
    let mut cmd = f.coll(&["remove", "A", "--location", &f.location, "--path", CHRONO]);
    cmd.assert()
        .success()
        .stdout(contains("removed 1 game from A; undo id"));
    assert_eq!(titles(&f.show_json("A")), vec!["Super Metroid (Japan)"]);
    // A game id works too, and an unknown path is refused.
    f.coll(&[
        "add",
        "A",
        "--location",
        &f.location,
        "--path",
        "SFC/None.sfc",
    ])
    .assert()
    .code(2)
    .stderr(contains("unknown-game"));
}

#[test]
fn export_esde_and_retroarch_files() {
    let f = Fx::new();
    f.coll(&["create", "RPG pendientes"]).assert().success();
    f.add("RPG pendientes", &[CHRONO, FUSION])
        .assert()
        .success();
    let out = f.base.join("out");
    fs::create_dir_all(&out).unwrap();
    f.coll(&["export", "RPG pendientes", "--format", "esde", "--out"])
        .arg(&out)
        .assert()
        .success()
        .stdout(contains("2 games exported"));
    assert_eq!(
        fs::read_to_string(out.join("custom-RPG pendientes.cfg")).unwrap(),
        "%ROMPATH%/snes/Chrono Trigger (USA).sfc\n%ROMPATH%/gba/Metroid Fusion (Europe).gba\n"
    );
    f.coll(&[
        "export",
        "RPG pendientes",
        "--format",
        "retroarch",
        "--rom-path",
        "/roms",
        "--out",
    ])
    .arg(out.join("rpg.lpl"))
    .assert()
    .success();
    let lpl: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("rpg.lpl")).unwrap()).unwrap();
    assert_eq!(lpl["items"][0]["path"], format!("/roms/{CHRONO}"));
    f.coll(&[
        "export",
        "RPG pendientes",
        "@favorites",
        "--format",
        "json",
        "--out",
    ])
    .arg(out.join("all.json"))
    .assert()
    .success();
    let json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("all.json")).unwrap()).unwrap();
    assert_eq!(json["collections"].as_array().unwrap().len(), 2);
    // Never inside a location.
    f.coll(&["export", "RPG pendientes", "--format", "esde", "--out"])
        .arg(f.base.join("ROMS/SFC"))
        .assert()
        .code(2)
        .stderr(contains("forbidden-dir"));
    assert!(!f.base.join("ROMS/SFC/custom-RPG pendientes.cfg").exists());
}

fn mtime(p: &std::path::Path) -> std::time::SystemTime {
    fs::metadata(p).unwrap().modified().unwrap()
}

#[test]
fn import_dry_run_writes_nothing() {
    let f = Fx::new();
    let cfg = f.base.join("custom-Para la Anbernic.cfg");
    fs::write(
        &cfg,
        "%ROMPATH%/snes/Chrono Trigger (USA).sfc\n%ROMPATH%/snes/Missing.sfc\n",
    )
    .unwrap();
    let db = f.db_dir().join("library.sqlite3");
    let before = mtime(&db);
    let rows_before = f.list_json();
    std::thread::sleep(std::time::Duration::from_millis(20));
    f.coll(&["import"])
        .arg(&cfg)
        .args(["--format", "esde"])
        .assert()
        .success()
        .stdout(contains(
            "Para la Anbernic → Para la Anbernic: 1 found, 1 not found",
        ))
        .stdout(contains("+ Chrono Trigger (USA)  (by path)"))
        .stdout(contains("dry run: nothing was written"));
    assert_eq!(mtime(&db), before);
    assert_eq!(f.list_json(), rows_before);
    let out = f
        .coll(&["import"])
        .arg(&cfg)
        .args(["--format", "esde", "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v[0]["items"][0]["method"], "path");
    assert_eq!(v[0]["items"][1]["game_id"], serde_json::Value::Null);
}

#[test]
fn import_apply_skips_name_matches_without_flag() {
    let f = Fx::new();
    let lpl = f.base.join("content_favorites.lpl");
    fs::write(
        &lpl,
        r#"{"version":"1.5","items":[
            {"path":"/elsewhere/snes/Super Metroid (Japan).sfc","label":"Super Metroid (Japan)","db_name":"Nintendo - Super Nintendo Entertainment System.lpl"}
        ]}"#,
    )
    .unwrap();
    f.coll(&["import"])
        .arg(&lpl)
        .args(["--format", "retroarch-favorites", "--apply"])
        .assert()
        .success()
        .stdout(contains("imported 0 games into Favorites"));
    assert!(titles(&f.show_json("@favorites")).is_empty());
    f.coll(&["import"])
        .arg(&lpl)
        .args([
            "--format",
            "retroarch-favorites",
            "--apply",
            "--include-name-matches",
        ])
        .assert()
        .success()
        .stdout(contains("imported 1 game into Favorites"));
    assert_eq!(
        titles(&f.show_json("@favorites")),
        vec!["Super Metroid (Japan)"]
    );
    // A clashing list name is suffixed.
    f.coll(&["create", "rpg"]).assert().success();
    let cfg = f.base.join("custom-RPG.cfg");
    fs::write(&cfg, "%ROMPATH%/snes/Chrono Trigger (USA).sfc\n").unwrap();
    f.coll(&["import"])
        .arg(&cfg)
        .args(["--format", "esde", "--apply"])
        .assert()
        .success()
        .stdout(contains("will be imported as «RPG (2)»"))
        .stdout(contains("imported 1 game into RPG (2)"));
}

#[test]
fn offline_location_add_refused() {
    let f = Fx::new();
    f.coll(&["create", "A"]).assert().success();
    let out = f.show_json("@favorites");
    assert!(out["games"].as_array().unwrap().is_empty());
    let id = {
        let out = f
            .library(&[
                "game",
                "show",
                "--location",
                &f.location,
                "--path",
                CHRONO,
                "--json",
            ])
            .output()
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        v["game_id"].as_str().unwrap().to_string()
    };
    fs::rename(f.base.join("ROMS"), f.base.join("away")).unwrap();
    f.coll(&["add", "A", "--game", &id])
        .assert()
        .code(2)
        .stderr(contains("location-offline"));
    // Renaming a collection holding offline games is fine.
    f.coll(&["rename", "A", "B"]).assert().success();
}

#[test]
fn no_library_exit_2() {
    let tmp = TempDir::new().unwrap();
    common::coverly()
        .args(["library", "--library-dir"])
        .arg(tmp.path().join("none"))
        .args(["collection", "list"])
        .assert()
        .code(2)
        .stderr(contains("no-library"));
    fs::create_dir_all(tmp.path().join("empty")).unwrap();
    // A database without a library.
    coverly_core::library::LibraryDb::open(&tmp.path().join("empty")).unwrap();
    common::coverly()
        .args(["library", "--library-dir"])
        .arg(tmp.path().join("empty"))
        .args(["collection", "list"])
        .assert()
        .code(2)
        .stderr(contains("no-library"));
}

#[test]
fn import_smart_list_says_rule_imported() {
    let f = Fx::new();
    f.coll(&[
        "create",
        "Super Nintendo",
        "--rule",
        r#"{"v":1,"all":[{"field":"system","in":["snes"]}]}"#,
    ])
    .assert()
    .success();
    let out = f.base.join("out");
    fs::create_dir_all(&out).unwrap();
    f.coll(&["export", "Super Nintendo", "--format", "json", "--out"])
        .arg(out.join("smart.json"))
        .assert()
        .success();
    f.coll(&["import", "--format", "json", "--apply"])
        .arg(out.join("smart.json"))
        .assert()
        .success()
        .stdout(contains("imported the rule of Super Nintendo (2)"))
        .stdout(contains("imported 0 games").not());
}
