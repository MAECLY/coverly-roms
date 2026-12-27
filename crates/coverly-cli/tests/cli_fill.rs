//! `coverly fill` and `coverly undo` end to end, against a local mock
//! server (never the real network).

mod common;

use std::fs;

use assert_cmd::Command;
use coverly_core::consoles::testing as con;
use coverly_core::image::probe_dimensions;
use coverly_core::net::testing::{png_bytes, MockResponse, MockServer};
use predicates::prelude::*;
use predicates::str::contains;
use tempfile::TempDir;

const GBA: &str = "Nintendo - Game Boy Advance";

struct Fixture {
    lib: TempDir,
    cache: TempDir,
    data: TempDir,
    server: MockServer,
}

fn serve_gba(server: &MockServer) {
    server.serve_libretro_root(&[GBA]);
    server.serve_libretro_index(
        GBA,
        "Named_Boxarts",
        &["Golden Sun (USA, Europe).png", "Golden Sun (Japan).png"],
    );
    server.serve_libretro_image(
        GBA,
        "Named_Boxarts",
        "Golden Sun (USA, Europe).png",
        png_bytes(500, 700),
    );
    let crc = format!("{:08X}", crc32fast::hash(b"golden-sun-bytes"));
    server.serve_dat(
        "metadat/no-intro/Nintendo - Game Boy Advance.dat",
        &format!(
            "game (\n name \"Golden Sun (USA, Europe)\"\n rom ( name \"g.gba\" size 16 crc {crc} )\n)\n"
        ),
    );
}

fn fixture() -> Fixture {
    let lib = TempDir::new().unwrap();
    fs::create_dir_all(lib.path().join("anbernic")).unwrap();
    fs::create_dir_all(lib.path().join("ROMS/GBA")).unwrap();
    fs::write(
        lib.path().join("ROMS/GBA/001 Golden Sun.gba"),
        b"golden-sun-bytes",
    )
    .unwrap();
    let server = MockServer::start();
    serve_gba(&server);
    Fixture {
        lib,
        cache: TempDir::new().unwrap(),
        data: TempDir::new().unwrap(),
        server,
    }
}

fn fill_cmd() -> Command {
    let mut cmd = common::coverly();
    cmd.arg("fill");
    cmd
}

fn fill_opts(f: &Fixture, cmd: &mut Command) {
    cmd.arg("--cache-dir")
        .arg(f.cache.path())
        .arg("--data-dir")
        .arg(f.data.path())
        .arg("--libretro-url")
        .arg(f.server.base())
        .arg("--libretro-raw-url")
        .arg(f.server.url("/raw"))
        .arg("--database-url")
        .arg(f.server.base());
}

fn fill(f: &Fixture) -> Command {
    let mut cmd = fill_cmd();
    cmd.arg(f.lib.path());
    fill_opts(f, &mut cmd);
    cmd
}

fn cover(f: &Fixture) -> std::path::PathBuf {
    f.lib.path().join("ROMS/GBA/Imgs/001 Golden Sun.png")
}

#[test]
fn dry_run_is_the_default_and_writes_nothing() {
    let f = fixture();
    fill(&f)
        .assert()
        .success()
        .stdout(contains("Dry run"))
        .stdout(contains("GBA"));
    assert!(!cover(&f).exists());
    assert_eq!(
        f.server.hits(
            "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/Golden%20Sun%20(USA%2C%20Europe).png"
        ),
        0
    );
}

#[test]
fn apply_writes_a_resized_png_and_undo_removes_it() {
    let f = fixture();
    fill(&f)
        .arg("--apply")
        .assert()
        .success()
        .stdout(contains("filled 1"));
    let (w, h) = probe_dimensions(&fs::read(cover(&f)).unwrap()).unwrap();
    assert!(w <= 250 && h <= 360, "{w}x{h}");
    common::coverly()
        .args(["undo", "--data-dir"])
        .arg(f.data.path())
        .assert()
        .success()
        .stdout(contains("removed 1"));
    assert!(!cover(&f).exists());
}

#[test]
fn relative_root_is_journaled_absolute_so_undo_works_elsewhere() {
    let f = fixture();
    let mut cmd = fill_cmd();
    cmd.current_dir(f.lib.path().parent().unwrap())
        .arg(f.lib.path().file_name().unwrap())
        .arg("--apply");
    fill_opts(&f, &mut cmd);
    cmd.assert().success().stdout(contains("filled 1"));
    assert!(cover(&f).exists());
    let elsewhere = TempDir::new().unwrap();
    common::coverly()
        .current_dir(elsewhere.path())
        .args(["undo", "--data-dir"])
        .arg(f.data.path())
        .assert()
        .success()
        .stdout(contains("removed 1"));
    assert!(!cover(&f).exists());
}

#[test]
fn undo_list_shows_the_job() {
    let f = fixture();
    fill(&f).arg("--apply").assert().success();
    common::coverly()
        .args(["undo", "--list", "--data-dir"])
        .arg(f.data.path())
        .assert()
        .success()
        .stdout(contains("JOB"))
        .stdout(contains("done"));
}

#[test]
fn json_report_contains_the_plan() {
    let f = fixture();
    let out = f.cache.path().join("plan.json");
    fill(&f)
        .args(["--report", "json", "--output"])
        .arg(&out)
        .assert()
        .success();
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(v["mode"], "dry-run");
    assert_eq!(v["plan"]["totals"]["auto"], 1);
    assert_eq!(
        v["plan"]["items"][0]["chosen"]["name"],
        "Golden Sun (USA, Europe)"
    );
}

#[test]
fn scope_all_requires_backups() {
    let f = fixture();
    fill(&f)
        .args(["--scope", "all"])
        .assert()
        .code(2)
        .stderr(contains("--overwrite backup"));
}

#[test]
fn bad_regions_and_concurrency_are_usage_errors() {
    let f = fixture();
    fill(&f)
        .args(["--regions", "usa,mars"])
        .assert()
        .code(2)
        .stderr(contains("mars"));
    fill(&f).args(["--concurrency", "9"]).assert().code(2);
}

#[test]
fn rate_limit_exits_5() {
    let f = fixture();
    f.server.mock(
        "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/",
        MockResponse::status(429).header("Retry-After", "0"),
    );
    fill(&f).assert().code(5).stderr(contains("rate limited"));
}

#[test]
fn undo_with_no_jobs_fails() {
    let data = TempDir::new().unwrap();
    common::coverly()
        .args(["undo", "--data-dir"])
        .arg(data.path())
        .assert()
        .code(1)
        .stderr(contains("nothing to undo"));
}

#[test]
fn fill_never_touches_paths_outside_the_library() {
    let f = fixture();
    fill(&f).arg("--apply").assert().success();
    let outside: Vec<_> = fs::read_dir(f.lib.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(
        outside.iter().all(|n| n == "anbernic" || n == "ROMS"),
        "{outside:?}"
    );
}

#[test]
fn batocera_merges_the_gamelist_without_the_old_warning() {
    let lib = TempDir::new().unwrap();
    fs::create_dir_all(lib.path().join("roms/gba")).unwrap();
    fs::write(
        lib.path().join("roms/gba/Golden Sun.gba"),
        b"golden-sun-bytes",
    )
    .unwrap();
    let server = MockServer::start();
    serve_gba(&server);
    let f = Fixture {
        lib,
        cache: TempDir::new().unwrap(),
        data: TempDir::new().unwrap(),
        server,
    };
    fill(&f)
        .args(["--profile", "batocera", "--media", "cover", "--apply"])
        .assert()
        .success()
        .stderr(contains("gamelist.xml is not updated yet").not());
    let gamelist = fs::read_to_string(f.lib.path().join("roms/gba/gamelist.xml")).unwrap();
    assert!(
        gamelist.contains("<path>./Golden Sun.gba</path>"),
        "{gamelist}"
    );
    assert!(
        gamelist.contains("<thumbnail>./images/Golden Sun-image.png</thumbnail>"),
        "{gamelist}"
    );
}

const SGDB_FIX: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../coverly-core/tests/fixtures/steamgriddb/"
);

/// SteamGridDB under `/sgdb` on `server`: search, grids and one CDN image.
fn serve_sgdb(server: &MockServer) {
    use coverly_core::sources::steamgriddb::{grids_path, search_path, SgdbConfig};
    let sg = SgdbConfig {
        base: server.url("/sgdb"),
        ..SgdbConfig::default()
    };
    let f = |n: &str| fs::read_to_string(format!("{SGDB_FIX}{n}")).unwrap();
    server.serve_json(
        &format!("/sgdb{}", search_path("Golden Sun")),
        &f("search_golden_sun.json"),
    );
    server.serve_json(
        &format!("/sgdb{}", grids_path(5248, &sg)),
        &f("grids_5248.json"),
    );
    server.mock(
        "/cdn/grid/80211.png",
        MockResponse::ok(png_bytes(600, 900)).header("Content-Type", "image/png"),
    );
}

#[test]
fn sources_flag_and_env_key_let_popularity_pick_by_votes() {
    let f = fixture();
    serve_sgdb(&f.server);
    let out = fill(&f)
        .arg("--sources")
        .arg("libretro,steamgriddb")
        .arg("--strategy")
        .arg("popularity")
        .arg("--steamgriddb-url")
        .arg(f.server.url("/sgdb"))
        .arg("--report")
        .arg("json")
        .env("COVERLY_SGDB_KEY", "sk-test")
        .assert()
        .success()
        .stdout(contains("\"source\": \"steamgriddb\"").and(contains("\"why\": \"votes\"")))
        .get_output()
        .clone();
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!all.contains("sk-test"), "the key is never printed");
    let auth: Vec<_> = f
        .server
        .requests()
        .into_iter()
        .filter(|r| r.path.starts_with("/sgdb"))
        .collect();
    assert!(!auth.is_empty());
}

#[test]
fn without_a_key_the_cli_warns_and_still_uses_libretro() {
    let f = fixture();
    serve_sgdb(&f.server);
    fill(&f)
        .arg("--sources")
        .arg("libretro,steamgriddb")
        .arg("--steamgriddb-url")
        .arg(f.server.url("/sgdb"))
        .arg("--apply")
        .env_remove("COVERLY_SGDB_KEY")
        .assert()
        .success()
        .stderr(contains("warning: steamgriddb: no API key stored; skipped"))
        // A mock endpoint: saved keys are never sent there.
        .stderr(contains(
            "note: saved keys are not sent to a custom endpoint",
        ))
        .stdout(contains("filled 1"));
    assert!(f
        .server
        .requests()
        .iter()
        .all(|r| !r.path.starts_with("/sgdb")));
}

#[test]
fn an_unknown_source_is_refused() {
    let f = fixture();
    fill(&f)
        .arg("--sources")
        .arg("libretro,nope")
        .assert()
        .code(2)
        .stderr(contains("unknown source `nope`"))
        .stderr(contains("coverly integrations set steamgriddb"));
}

#[test]
fn with_the_keychain_off_a_missing_key_says_so_once() {
    let f = fixture();
    let out = fill(&f)
        .arg("--sources")
        .arg("libretro,steamgriddb")
        .env_remove("COVERLY_SGDB_KEY")
        .assert()
        .get_output()
        .clone();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(err.matches("note: keychain: off").count(), 1, "{err}");
}

#[test]
fn fill_help_names_the_key_variable() {
    fill_cmd().arg("--help").assert().success().stdout(
        contains("COVERLY_SGDB_KEY")
            .and(contains("coverly integrations set steamgriddb"))
            .and(contains("system keychain"))
            .and(contains("--sources")),
    );
}

/// An upload kept by the library (no link to fetch again) is pinned by
/// `coverly fill` and written from the library's store (tanda 3.3 §12.2).
#[test]
fn fill_uses_library_upload_pin() {
    use coverly_core::library::art_store::{keep, KeptArt};
    use coverly_core::library::LibraryDb;
    use coverly_core::profiles::Media;
    use coverly_core::volumes::OsVolumeResolver;

    let f = fixture();
    let library_dir = f.data.path().join("library");
    let lib_cmd = |args: &[&str]| {
        let mut cmd = common::coverly();
        cmd.arg("library")
            .arg("--library-dir")
            .arg(&library_dir)
            .args(args);
        cmd
    };
    lib_cmd(&["create", "--name", "Mi biblioteca", "--location"])
        .arg(f.lib.path().join("ROMS"))
        .assert()
        .success();
    lib_cmd(&["scan"]).assert().success();
    let mut db = LibraryDb::open_existing(&library_dir).unwrap().unwrap();
    let root = db.roots(&OsVolumeResolver).unwrap()[0].id.clone();
    let ids = db.game_ids_by_path(&root).unwrap();
    let (game, _) = ids
        .iter()
        .find(|(rel, _)| rel.ends_with("001 Golden Sun.gba"))
        .map(|(_, v)| v.clone())
        .expect("the library scan found the game");
    // A square upload, unlike the 5:7 libretro box art the server has.
    let sha1 = keep(&library_dir, &png_bytes(300, 300), "png").unwrap();
    db.choose_art(
        &game,
        &KeptArt::stored(Media::Cover, &sha1, "png", "upload"),
        1_000,
    )
    .unwrap();
    drop(db);
    fill(&f)
        .arg("--apply")
        .assert()
        .success()
        .stdout(contains("filled 1"));
    let (w, h) = probe_dimensions(&fs::read(cover(&f)).unwrap()).unwrap();
    assert_eq!(w, h, "the upload was written, not the libretro art");
    assert_eq!(
        f.server.hits(
            "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/Golden%20Sun%20(USA%2C%20Europe).png"
        ),
        0
    );
}

/// How many games each method identified, once per game whatever the
/// number of images asked for (sources tanda 2 §8).
#[test]
fn the_summary_counts_the_games_of_each_method() {
    let f = fixture();
    fs::write(f.lib.path().join("ROMS/GBA/Nobody Knows.gba"), b"homebrew").unwrap();
    fs::create_dir_all(f.lib.path().join("ROMS/WII")).unwrap();
    fs::write(
        f.lib.path().join("ROMS/WII/whatever.iso"),
        con::gc_disc("RMGE01", true).head_bytes(),
    )
    .unwrap();
    f.server.serve_dat(
        "metadat/redump/Nintendo - Wii.dat",
        "game (\n name \"Real Name (USA)\"\n serial \"RVL-RMGE-USA\"\n rom ( name \"r.iso\" size 1 crc 00000001 )\n)\n",
    );
    fill(&f)
        .assert()
        .success()
        .stdout(contains("identified: 1 hash, 1 serial, 1 name\n"));
    let out = fill(&f).args(["--report", "json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        v["identified"],
        serde_json::json!({ "hash": 1, "serial": 1, "name": 1 })
    );
}

/// The same place as the app: `fit_to_root` decides it for both.
#[test]
fn es_de_art_goes_into_its_own_folder() {
    let f = fixture();
    std::fs::create_dir_all(f.lib.path().join("ES-DE/gamelists")).unwrap();
    fill(&f)
        .args(["--profile", "esde", "--apply"])
        .assert()
        .success();
    let media = f.lib.path().join("ES-DE/downloaded_media/gba/covers");
    assert!(media.join("001 Golden Sun.png").is_file());
    assert!(!f.lib.path().join("downloaded_media").exists());
}

#[test]
fn the_box_types_are_accepted_by_a_layout_that_stores_them() {
    let f = fixture();
    let mut cmd = fill_cmd();
    fill_opts(&f, &mut cmd);
    cmd.args([
        "--profile",
        "esde",
        "--media",
        "box-back,bezel",
        "--report",
        "json",
    ])
    .arg(f.lib.path());
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{out:?}");
    // The stock card's layout has one image per game: it says so.
    fill(&f)
        .args(["--media", "box-back"])
        .assert()
        .code(2)
        .stderr(contains("cannot store the requested media"));
}

/// libretro down (an empty root, 2026-12-22): said as such, and the same
/// command later finds the cover.
#[test]
fn an_outage_of_libretro_says_so_and_the_same_command_works_later() {
    let f = fixture();
    f.server
        .mock("/", MockResponse::ok(b"<html>Index of /</html>".to_vec()));
    fill(&f)
        .arg("--apply")
        .assert()
        .code(5)
        .stderr(contains(
            "warning: libretro is not responding right now; try again later",
        ))
        .stdout(contains("is not available on libretro").not());
    assert!(!cover(&f).exists());
    serve_gba(&f.server);
    fill(&f)
        .arg("--apply")
        .assert()
        .success()
        .stdout(contains("filled 1"));
}

/// A 5xx everywhere while the root list is still fresh is the same outage.
#[test]
fn a_server_error_of_libretro_is_said_as_an_outage() {
    let f = fixture();
    let index = "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/";
    // The first run keeps the root, and its folder fails alone.
    f.server.mock(index, MockResponse::status(503));
    fill(&f).assert().code(5);
    f.server.mock("/", MockResponse::status(503));
    fill(&f)
        .arg("--apply")
        .assert()
        .code(5)
        .stderr(contains(
            "warning: libretro is not responding right now; try again later",
        ))
        .stdout(contains("HTTP 503").not());
    serve_gba(&f.server);
    fill(&f)
        .arg("--apply")
        .assert()
        .success()
        .stdout(contains("filled 1"));
}

/// libretro's root without its folders, as in the outage of 2026-12.
fn outage(server: &MockServer) {
    server.serve_libretro_root(&[]);
    for dir in ["Named_Boxarts", "Named_Snaps", "Named_Titles"] {
        server.mock(
            &format!("/Nintendo%20-%20Game%20Boy%20Advance/{dir}/"),
            MockResponse::status(404),
        );
    }
}

#[test]
fn nobody_to_ask_is_exit_5_and_says_who() {
    let f = fixture();
    outage(&f.server);
    for apply in [false, true] {
        let mut cmd = fill(&f);
        cmd.args(["--sources", "libretro,steamgriddb"])
            .env_remove("COVERLY_SGDB_KEY");
        if apply {
            cmd.arg("--apply");
        }
        cmd.assert()
            .code(5)
            .stdout(contains("NOT SEARCHED"))
            .stdout(contains("not searched in libretro, steamgriddb"))
            .stderr(contains(
                "error: could not search: libretro is not responding, steamgriddb has no key; \
                 nothing was written.",
            ));
    }
}

#[test]
fn a_missing_key_alone_is_exit_5_when_only_that_source_was_asked() {
    let f = fixture();
    fill(&f)
        .args(["--sources", "steamgriddb"])
        .env_remove("COVERLY_SGDB_KEY")
        .assert()
        .code(5)
        .stderr(contains("could not search: steamgriddb has no key"));
}

#[test]
fn art_nobody_has_is_not_a_failed_search() {
    let f = fixture();
    f.server
        .serve_libretro_index(GBA, "Named_Boxarts", &["Other Game (USA).png"]);
    fill(&f)
        .args(["--sources", "libretro", "--apply"])
        .assert()
        .success()
        .stdout(contains("NOT SEARCHED").not())
        .stdout(contains("Job -: filled 0, no art 1"));
}
