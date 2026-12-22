//! The exact ids a game file carries, read once (block 3.1, tanda 2 §4.1).

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use coverly_core::cache::Cache;
use coverly_core::consoles::{start_open_log, take_open_log, testing as con, TitleKind};
use coverly_core::disc::testing as disc;
use coverly_core::identify::title_ids::{has_reader, read_title_ids, TitleIds};
use coverly_core::systems::{System, SystemDb};
use tempfile::TempDir;

/// The open log is one per process: tests that read it take turns.
static TURN: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

fn system(id: &str) -> System {
    SystemDb::builtin().get(id).unwrap().clone()
}

fn put(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.path().join(name);
    fs::write(&p, bytes).unwrap();
    p
}

fn read(path: &Path, id: &str) -> TitleIds {
    read_title_ids(path, &system(id), &Cache::in_memory().unwrap())
}

#[test]
fn xbe_gives_serial_and_title_id() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let p = put(&dir, "default.xbe", &con::xbe(0x4541_000D, "Test"));
    let ids = read(&p, "xbox");
    assert_eq!(ids.serials, ["EA-013"]);
    assert_eq!(ids.title_id.as_deref(), Some("4541000D"));
}

#[test]
fn stfs_gives_prefix() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let p = put(
        &dir,
        "game",
        &con::stfs(b"LIVE", 0x5841_0889, 0x000D_0000, &[]),
    );
    let ids = read(&p, "xbox360");
    assert_eq!(ids.stfs_prefix.as_deref(), Some("58410889000D0000"));
}

#[test]
fn ps2_iso_gives_serial() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let p = put(&dir, "Game.iso", &disc::ps2_iso());
    assert_eq!(read(&p, "ps2").serials, ["SLUS-20062"]);
}

fn ds_rom(code: &[u8; 4]) -> Vec<u8> {
    coverly_core::identify::sniff::fixtures::nds_with(|b| b[0x0C..0x10].copy_from_slice(code))
}

#[test]
fn ds_cartridge_gives_its_game_code_loose_or_zipped() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let p = put(&dir, "Game.nds", &ds_rom(b"ADME"));
    assert_eq!(read(&p, "nds").serials, ["ADME"]);
    let zip = dir.path().join("Game.zip");
    let mut z = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
    z.start_file("Game.nds", zip::write::SimpleFileOptions::default())
        .unwrap();
    std::io::Write::write_all(&mut z, &ds_rom(b"ADME")).unwrap();
    z.finish().unwrap();
    assert_eq!(read(&zip, "nds").serials, ["ADME"]);
}

#[test]
fn homebrew_or_broken_ds_header_gives_nothing() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let home = put(&dir, "h.nds", &ds_rom(b"####"));
    assert!(read(&home, "nds").is_empty());
    let mut bad = ds_rom(b"ADME");
    bad[0] ^= 1;
    let broken = put(&dir, "b.nds", &bad);
    assert!(read(&broken, "nds").is_empty());
}

#[test]
fn a_playlist_gives_its_serials_in_disc_order() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    put(
        &dir,
        "a.bin",
        &disc::psx_track(true, "cdrom:\\SLUS_008.62;1"),
    );
    put(
        &dir,
        "b.bin",
        &disc::psx_track(true, "cdrom:\\SLUS_008.63;1"),
    );
    let p = put(&dir, "Game.m3u", b"b.bin\na.bin\n");
    assert_eq!(read(&p, "psx").serials, ["SLUS-00863", "SLUS-00862"]);
}

#[test]
fn ps4_pkg_gives_content_id() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let cid = "UP9000-CUSA00001_00-SAMPLEGAME000000";
    let p = put(&dir, "g.pkg", &con::cnt_pkg(cid, 0x1A, 0, &[]).bytes());
    let ids = read(&p, "ps4");
    assert_eq!(ids.content_id.as_deref(), Some(cid));
    assert_eq!(ids.title_id.as_deref(), Some("CUSA00001"));
}

#[test]
fn folder_game_gives_its_serial_and_kind() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let game = dir.path().join("Game.ps3");
    con::ps3_jb(&game, "BLUS30443", "DG");
    let ids = read(&game, "ps3");
    assert_eq!(ids.serials, ["BLUS-30443"]);
    assert_eq!(ids.kind, TitleKind::Base);
}

#[test]
fn a_file_of_another_system_gives_nothing() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let p = put(&dir, "default.xbe", &con::xbe(0x4541_000D, "Test"));
    assert!(read(&p, "xbox360").is_empty());
}

#[test]
fn second_read_opens_nothing() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let cache = Cache::in_memory().unwrap();
    let p = put(&dir, "default.xbe", &con::xbe(0x4541_000D, "Test"));
    let folder = dir.path().join("Game.ps3");
    con::ps3_jb(&folder, "BLUS30443", "DG");
    let first = read_title_ids(&p, &system("xbox"), &cache);
    let first_dir = read_title_ids(&folder, &system("ps3"), &cache);
    start_open_log();
    let second = read_title_ids(&p, &system("xbox"), &cache);
    let second_dir = read_title_ids(&folder, &system("ps3"), &cache);
    assert_eq!(take_open_log(), Vec::<PathBuf>::new());
    assert_eq!((second, second_dir), (first, first_dir));
}

#[test]
fn a_file_without_ids_is_remembered_too() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let cache = Cache::in_memory().unwrap();
    let p = put(&dir, "Game.iso", &[0u8; 4096]);
    assert!(read_title_ids(&p, &system("ps2"), &cache).is_empty());
    start_open_log();
    read_title_ids(&p, &system("ps2"), &cache);
    assert_eq!(take_open_log(), Vec::<PathBuf>::new());
}

#[test]
fn changed_mtime_reads_again() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let cache = Cache::in_memory().unwrap();
    let p = put(&dir, "default.xbe", &con::xbe(0x4541_000D, "Test"));
    read_title_ids(&p, &system("xbox"), &cache);
    fs::write(&p, con::xbe(0x4D53_0004, "Test")).unwrap();
    fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(SystemTime::now() + Duration::from_secs(60))
        .unwrap();
    assert_eq!(
        read_title_ids(&p, &system("xbox"), &cache).serials,
        ["MS-004"]
    );
}

#[test]
fn key_material_is_never_opened() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let tik = put(&dir, "title.tik", &con::xbe(0x4541_000D, "Test"));
    let rap = put(&dir, "x.rap", &con::xbe(0x4541_000D, "Test"));
    start_open_log();
    let ids = [read(&tik, "switch"), read(&rap, "ps3")];
    assert_eq!(take_open_log(), Vec::<PathBuf>::new());
    assert!(ids.iter().all(TitleIds::is_empty));
}

#[test]
fn a_missing_file_is_empty_and_not_memoised() {
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let cache = Cache::in_memory().unwrap();
    let p = dir.path().join("default.xbe");
    assert!(read_title_ids(&p, &system("xbox"), &cache).is_empty());
    fs::write(&p, con::xbe(0x4541_000D, "Test")).unwrap();
    assert_eq!(
        read_title_ids(&p, &system("xbox"), &cache).serials,
        ["EA-013"]
    );
}

#[cfg(unix)]
#[test]
fn unreadable_file_is_empty_and_not_memoised() {
    use std::os::unix::fs::PermissionsExt;
    let _t = turn();
    let dir = TempDir::new().unwrap();
    let cache = Cache::in_memory().unwrap();
    let p = put(&dir, "default.xbe", &con::xbe(0x4541_000D, "Test"));
    let mode = |m| fs::set_permissions(&p, fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if fs::File::open(&p).is_ok() {
        return; // root reads anything
    }
    assert!(read_title_ids(&p, &system("xbox"), &cache).is_empty());
    mode(0o644);
    assert_eq!(
        read_title_ids(&p, &system("xbox"), &cache).serials,
        ["EA-013"]
    );
}

#[test]
fn only_systems_with_ids_in_their_headers_have_a_reader() {
    for id in [
        "xbox", "xbox360", "ps2", "psx", "ps4", "switch", "3ds", "wii",
    ] {
        assert!(has_reader(&system(id)), "{id}");
    }
    for id in ["snes", "gba", "mame"] {
        assert!(!has_reader(&system(id)), "{id}");
    }
}
