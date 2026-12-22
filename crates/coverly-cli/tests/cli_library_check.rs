//! `coverly library check` and `library game achievements|integrity` end
//! to end on temp folders (tanda D spec §7.3): read-only on the location,
//! cached DATs only, RetroAchievements only through a local mock server.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use coverly_core::cache::{Cache, DatRow, CACHE_FILE};
use coverly_core::identify::dat::dat_sources;
use coverly_core::identify::hash::{hash_stream, HeaderRule};
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::systems::SystemDb;
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use tempfile::TempDir;

const REL: &str = "SFC/Chrono Test (USA).sfc";
const ULID: &str = "00003EMFWR7XB8SDPEHB3K56ZQ";
const KEY: &str = "NotARealKey0123456789";

fn rom() -> Vec<u8> {
    (0..64 * 1024).map(|i| (i % 251) as u8).collect()
}

fn crc_of(bytes: &[u8]) -> String {
    hash_stream(bytes, bytes.len() as u64, HeaderRule::Plain)
        .unwrap()
        .full
        .crc32
}

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
}

impl Fx {
    /// A library on `ROMS` holding one SNES game, scanned, and the SNES
    /// DAT cached naming its bytes with `crc`.
    fn new(crc: &str) -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let rom_path = base.join("ROMS").join(REL);
        fs::create_dir_all(rom_path.parent().unwrap()).unwrap();
        fs::write(&rom_path, rom()).unwrap();
        let f = Fx { _tmp: tmp, base };
        f.library(&["create", "--name", "Mi biblioteca", "--location"])
            .arg(f.base.join("ROMS"))
            .assert()
            .success();
        f.library(&["scan"]).assert().success();
        fs::create_dir_all(f.base.join("cache")).unwrap();
        let cache = Cache::open(&f.base.join("cache").join(CACHE_FILE)).unwrap();
        let dat = dat_sources(SystemDb::builtin().get("snes").unwrap())[0].clone();
        cache
            .replace_dat(
                &dat,
                &[DatRow {
                    game: "Chrono Test (USA)".into(),
                    rom_name: "Chrono Test (USA).sfc".into(),
                    size: Some(rom().len() as u64),
                    crc32: Some(crc.into()),
                    md5: None,
                    sha1: None,
                    serial: None,
                }],
            )
            .unwrap();
        f
    }

    fn library(&self, args: &[&str]) -> Command {
        let mut cmd = common::coverly();
        cmd.arg("library")
            .arg("--library-dir")
            .arg(self.base.join("app/library"))
            .args(args);
        cmd
    }

    fn check(&self, args: &[&str]) -> Command {
        let mut cmd = self.library(&["check"]);
        cmd.args(args)
            .arg("--cache-dir")
            .arg(self.base.join("cache"));
        cmd
    }

    fn game_id(&self) -> String {
        let out = self.check(&["--offline", "--json"]).output().unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        v["games"][0]["id"].as_str().unwrap().to_string()
    }
}

/// Every file under `root` with its size and modification time.
fn tree(root: &Path) -> BTreeMap<PathBuf, (u64, std::time::SystemTime)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(&dir).unwrap() {
            let e = e.unwrap();
            let m = e.metadata().unwrap();
            if m.is_dir() {
                stack.push(e.path());
            }
            out.insert(e.path(), (m.len(), m.modified().unwrap()));
        }
    }
    out
}

#[test]
fn check_prints_summary_and_json() {
    let f = Fx::new(&crc_of(&rom()));
    f.check(&["--offline"])
        .assert()
        .success()
        .stdout(contains("checked 1 games: 1 good, 0 bad, 0 unknown"));
    let out = f.check(&["--offline", "--json"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["summary"]["good"], 1);
    assert_eq!(v["games"][0]["title"], "Chrono Test (USA)");
    assert_eq!(v["games"][0]["integrity"]["status"], "good");
    assert_eq!(v["games"][0]["integrity"]["reason"], "dat-match");
    assert!(v["games"][0]["achievements"].is_null());
}

#[test]
fn check_never_writes_in_location() {
    let f = Fx::new("deadbeef");
    let roms = f.base.join("ROMS");
    let before = tree(&roms);
    f.check(&["--offline"])
        .assert()
        .success()
        .stdout(contains("1 bad"));
    assert_eq!(tree(&roms), before);
}

#[test]
fn check_ra_without_account_exit_2() {
    let f = Fx::new(&crc_of(&rom()));
    f.check(&["--ra", "--offline"])
        .assert()
        .code(2)
        .stderr(contains("no-ra-account"));
    // Refused before any file was read: no verdict stored.
    let out = f.library(&["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let location = v["roots"][0]["id"].as_str().unwrap().to_string();
    let out = f
        .library(&[
            "game",
            "integrity",
            "--location",
            &location,
            "--path",
            REL,
            "--json",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v["integrity"].is_null());
}

#[test]
fn game_integrity_and_achievements_blocks() {
    let f = Fx::new("deadbeef");
    let id = f.game_id();
    f.library(&["game", "integrity", "--game", &id])
        .assert()
        .success()
        .stdout(contains("integrity: bad (dat-mismatch)"))
        .stdout(contains("the DAT says"));
    let out = f
        .library(&["game", "integrity", "--game", &id, "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["integrity"]["status"], "bad");
    assert_eq!(v["integrity"]["files"][0]["state"], "mismatch");
    f.library(&["game", "achievements", "--game", &id])
        .assert()
        .success()
        .stdout(contains("achievements: not checked yet"));
    f.library(&[
        "game",
        "achievements",
        "--game",
        &id,
        "--refresh",
        "--cache-dir",
    ])
    .arg(f.base.join("cache"))
    .assert()
    .code(2)
    .stderr(contains("no-ra-account"));
    f.library(&["game", "show", "--game", &id])
        .assert()
        .success()
        .stdout(contains("achievements: not checked yet"))
        .stdout(contains("integrity: bad"));
}

#[test]
fn achievements_refresh_through_the_mock() {
    let f = Fx::new(&crc_of(&rom()));
    let id = f.game_id();
    let server = MockServer::start();
    let console = coverly_core::identify::rahash::ra_console("snes").unwrap();
    let hash = coverly_core::identify::rahash::hash_buffer(
        coverly_core::identify::rahash::algo_of(console, "sfc").unwrap(),
        &rom(),
    )
    .hash()
    .unwrap()
    .to_string();
    let list = serde_json::json!([{
        "Title": "Chrono Test", "ID": 2, "ConsoleID": 3, "ImageIcon": "/Images/000002.png",
        "NumAchievements": 22, "Points": 320, "Hashes": [hash]
    }]);
    server.mock_prefix(
        "/API/API_GetGameList.php",
        MockResponse::ok(list.to_string()),
    );
    server.mock_prefix(
        "/API/API_GetUserProgress.php",
        MockResponse::ok(
            r#"{"2":{"NumPossibleAchievements":22,"PossibleScore":320,"NumAchieved":12,
            "ScoreAchieved":150,"NumAchievedHardcore":8,"ScoreAchievedHardcore":90}}"#,
        ),
    );
    server.mock_prefix(
        "/API/API_GetGameInfoAndUserProgress.php",
        MockResponse::ok(r#"{"ID":2,"Title":"Chrono Test","Achievements":{}}"#),
    );
    let out = f
        .library(&[
            "game",
            "achievements",
            "--game",
            &id,
            "--refresh",
            "--json",
            "--ra-url",
        ])
        .arg(server.url("/API/"))
        .arg("--cache-dir")
        .arg(f.base.join("cache"))
        .env("COVERLY_RA_USER", ULID)
        .env("COVERLY_RA_KEY", KEY)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["achievements"]["state"], "has-achievements");
    assert_eq!(v["achievements"]["earned"], 12);
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!all.contains(KEY));
}

#[test]
fn cli_ra_errors_print_no_key() {
    let f = Fx::new(&crc_of(&rom()));
    let id = f.game_id();
    let server = MockServer::start();
    server.mock_prefix("/API/", MockResponse::status(401));
    let out = f
        .library(&[
            "game",
            "achievements",
            "--game",
            &id,
            "--refresh",
            "--ra-url",
        ])
        .arg(server.url("/API/"))
        .arg("--cache-dir")
        .arg(f.base.join("cache"))
        .env("COVERLY_RA_USER", ULID)
        .env("COVERLY_RA_KEY", KEY)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let mut test = common::coverly();
    let tested = test
        .args(["integrations", "test", "retroachievements", "--ra-url"])
        .arg(server.url("/API/"))
        .env("COVERLY_RA_USER", ULID)
        .env("COVERLY_RA_KEY", KEY)
        .output()
        .unwrap();
    assert_eq!(tested.status.code(), Some(1), "{tested:?}");
    assert!(String::from_utf8_lossy(&tested.stdout).contains("invalid"));
    for o in [&out, &tested] {
        for s in [&o.stdout, &o.stderr] {
            assert!(!String::from_utf8_lossy(s).contains(KEY));
        }
    }
    assert!(!server.requests().is_empty());
    // Without an account the test says «missing» and asks nothing.
    let quiet = MockServer::start();
    common::coverly()
        .args(["integrations", "test", "retroachievements", "--ra-url"])
        .arg(quiet.url("/API/"))
        .assert()
        .code(1)
        .stdout(contains("missing").and(contains(KEY).not()));
    assert!(quiet.requests().is_empty());
}

/// `--offline` promises no request: a plain user name (whose id would be
/// asked for) is no reason to make one.
#[test]
fn check_ra_offline_makes_no_request() {
    let f = Fx::new(&crc_of(&rom()));
    let server = MockServer::start();
    f.check(&["--ra", "--offline", "--ra-url", &server.url("/API/")])
        .env("COVERLY_RA_USER", "someone")
        .env("COVERLY_RA_KEY", KEY)
        .assert()
        .success()
        .stdout(contains("1 RetroAchievements hashes computed"));
    assert!(server.requests().is_empty());
}

/// With the network: the console's list and the person's progress of
/// every game with achievements, after its file was hashed.
#[test]
fn check_ra_reads_lists_and_progress() {
    use coverly_core::identify::rahash::{algo_of, hash_buffer, ra_console};
    let f = Fx::new(&crc_of(&rom()));
    let server = MockServer::start();
    let algo = algo_of(ra_console("snes").unwrap(), "sfc").unwrap();
    let hash = hash_buffer(algo, &rom()).hash().unwrap().to_string();
    server.mock_prefix(
        "/API/API_GetGameList.php",
        MockResponse::ok(
            serde_json::json!([{ "Title": "Chrono Test", "ID": 2, "ConsoleID": 3,
                "NumAchievements": 5, "Points": 50, "Hashes": [hash] }])
            .to_string(),
        ),
    );
    server.mock_prefix(
        "/API/API_GetUserProgress.php",
        MockResponse::ok(
            r#"{"2":{"NumPossibleAchievements":5,"PossibleScore":50,"NumAchieved":3,
                "ScoreAchieved":30,"NumAchievedHardcore":1,"ScoreAchievedHardcore":10}}"#,
        ),
    );
    let run = |server: &MockServer| {
        f.check(&["--ra", "--json", "--ra-url", &server.url("/API/")])
            .args(["--no-integrity"])
            .env("COVERLY_RA_USER", ULID)
            .env("COVERLY_RA_KEY", KEY)
            .output()
            .unwrap()
    };
    let out = run(&server);
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let a = &v["games"][0]["achievements"];
    assert_eq!(a["state"], "has-achievements");
    assert_eq!((&a["total"], &a["earned"]), (&5.into(), &3.into()));
    assert_eq!(server.requests().len(), 2);
}

/// A refused key: what was hashed is kept and printed, and the exit code
/// says the rest is missing.
#[test]
fn check_ra_with_a_refused_key_keeps_the_hashes() {
    let f = Fx::new(&crc_of(&rom()));
    let server = MockServer::start();
    server.mock_prefix("/API/", MockResponse::status(401));
    f.check(&["--ra", "--ra-url", &server.url("/API/")])
        .env("COVERLY_RA_USER", ULID)
        .env("COVERLY_RA_KEY", KEY)
        .assert()
        .code(1)
        .stdout(contains("checked 1 games"))
        .stderr(contains("refused the user or the key").and(contains(KEY).not()));
}
