//! A listing of the games of a device that hides nothing (devices spec V11).

#[path = "devices_fx/mod.rs"]
mod devices_fx;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use coverly_core::devices::listing::{
    disagreements, list_places, ListScope, ListedFile, Listing, MAX_DEPTH,
};
use coverly_core::devices::DeviceError;
use coverly_core::library::snapshot::{scan_root, ScannedRoot};
use coverly_core::profiles::builtin_profiles;
use coverly_core::scan::ScanOptions;
use coverly_core::systems::SystemDb;
use devices_fx::{files, put, T};
use tempfile::TempDir;

const ALL: ListScope = ListScope {
    roms: "",
    enter: None,
    skip: &[],
};

fn list(root: &Path, scope: ListScope) -> Listing {
    list_places(root, &scope, &AtomicBool::new(false)).unwrap()
}

fn names(l: &Listing) -> Vec<&str> {
    l.files.keys().map(String::as_str).collect()
}

fn scan(root: &Path) -> ScannedRoot {
    let mut all = builtin_profiles().into_iter();
    let profile = all.find(|p| p.id == "batocera").unwrap();
    scan_root(
        root,
        &profile,
        &SystemDb::builtin(),
        &ScanOptions::default(),
    )
}

/// Closes a folder while it lives. `None` for a user no mode stops.
#[cfg(unix)]
struct Closed(std::path::PathBuf);

#[cfg(unix)]
impl Closed {
    fn new(dir: &Path) -> Option<Closed> {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dir).unwrap();
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o0)).unwrap();
        let closed = Closed(dir.to_path_buf());
        std::fs::read_dir(dir).is_err().then_some(closed)
    }
}

#[cfg(unix)]
impl Drop for Closed {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

#[test]
fn every_file_with_its_size() {
    let tmp = TempDir::new().unwrap();
    let r = tmp.path();
    put(r, "gba/a.gba", &[1; 10], T);
    put(r, "gba/sub/b.gba", &[1; 20], T + 60);
    put(r, "gba/._a.gba", &[1; 30], T);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(r.join("gba/a.gba"), r.join("gba/l.gba")).unwrap();
        std::os::unix::fs::symlink(r.join("gba"), r.join("again")).unwrap();
    }
    let l = list(r, ALL);
    let file = |size, at: u64| ListedFile {
        size,
        mtime_ns: at as i64 * 1_000_000_000,
    };
    let want = [
        ("gba/a.gba".to_string(), file(10, T)),
        ("gba/sub/b.gba".to_string(), file(20, T + 60)),
    ];
    assert_eq!(l.files, want.into());
    assert_eq!(l.dirs, ["gba", "gba/sub"].map(String::from).into());
    assert!(l.unread.is_empty());
    assert_eq!(list(r, ListScope { roms: "no", ..ALL }).unread, ["no"]);
}

#[cfg(unix)]
#[test]
fn a_folder_without_permission_is_unread() {
    let tmp = TempDir::new().unwrap();
    files(tmp.path(), &["roms/typex/Game/GAME.EXE"]);
    let Some(_closed) = Closed::new(&tmp.path().join("roms/typex/Game/SAVES")) else {
        return;
    };
    let roms = ListScope {
        roms: "roms",
        ..ALL
    };
    let l = list(tmp.path(), roms);
    assert_eq!(l.unread, ["roms/typex/Game/SAVES"]);
    assert_eq!(names(&l), ["roms/typex/Game/GAME.EXE"]);
}

#[cfg(unix)]
#[test]
fn a_closed_folder_outside_the_places_does_not_matter() {
    let tmp = TempDir::new().unwrap();
    files(tmp.path(), &["ROMs/gba/a.gba", "DCIM/IMG_0001.jpg"]);
    let _closed = Closed::new(&tmp.path().join("Android/data"));
    let roms = ListScope {
        roms: "ROMs",
        ..ALL
    };
    let l = list(tmp.path(), roms);
    assert!(l.unread.is_empty());
    assert_eq!(names(&l), ["ROMs/gba/a.gba"]);
    assert_eq!(l.dirs, ["ROMs/gba".to_string()].into());
}

#[test]
fn only_the_named_folders_are_entered() {
    let tmp = TempDir::new().unwrap();
    files(tmp.path(), &["gba/a.gba", "DCIM/IMG_0001.jpg", "notes.txt"]);
    let enter = BTreeSet::from(["gba".to_string()]);
    let only = ListScope {
        enter: Some(&enter),
        ..ALL
    };
    let l = list(tmp.path(), only);
    assert_eq!(names(&l), ["gba/a.gba"]);
    assert_eq!(l.dirs.len(), 1);
}

/// Why the listing exists: a scan says nothing of what it could not read
/// inside a game's folder.
#[cfg(unix)]
#[test]
fn the_scan_alone_would_not_notice() {
    let tmp = TempDir::new().unwrap();
    files(tmp.path(), &["typex/Game/GAME.EXE"]);
    let Some(_closed) = Closed::new(&tmp.path().join("typex/Game/SAVES")) else {
        return;
    };
    let scanned = scan(tmp.path());
    assert_eq!(scanned.games.len(), 1);
    assert!(scanned.unread.is_empty());
    let l = list(tmp.path(), ALL);
    assert!(disagreements(&l, &scanned).is_empty());
    assert_eq!(l.unread, ["typex/Game/SAVES"]);
}

#[test]
fn a_folder_game_must_have_all_its_files() {
    let tmp = TempDir::new().unwrap();
    files(
        tmp.path(),
        &["typex/Game/GAME.EXE", "typex/Game/DATA/1.DAT", "gba/a.gba"],
    );
    let mut scanned = scan(tmp.path());
    let l = list(tmp.path(), ALL);
    assert!(disagreements(&l, &scanned).is_empty());
    let game = scanned.games.iter_mut().find(|g| g.system_id == "typex");
    game.unwrap().files.pop();
    assert_eq!(disagreements(&l, &scanned), ["typex/Game"]);
}

/// An update that is a folder is one entry of its game.
#[test]
fn a_folder_inside_a_game_is_not_a_hole() {
    let tmp = TempDir::new().unwrap();
    files(
        tmp.path(),
        &[
            "typex/Game/GAME.EXE",
            "typex/Game/Up/a.bin",
            "typex/Game/Up/b",
        ],
    );
    let mut scanned = scan(tmp.path());
    let files = &mut scanned.games[0].files;
    files.retain(|f| f.rel_path == "typex/Game/GAME.EXE");
    let mut update = files[0].clone();
    update.rel_path = "typex/Game/Up".into();
    files.push(update);
    assert!(disagreements(&list(tmp.path(), ALL), &scanned).is_empty());
}

#[test]
fn a_file_of_unknown_size_is_not_zero() {
    let tmp = TempDir::new().unwrap();
    put(tmp.path(), "gba/a.gba", &[1; 10], T);
    let mut scanned = scan(tmp.path());
    scanned.games[0].files[0].size = 0;
    let l = list(tmp.path(), ALL);
    assert_eq!(disagreements(&l, &scanned), ["gba"]);
}

#[test]
fn limits_stop_a_hostile_card() {
    let tmp = TempDir::new().unwrap();
    let deep = |n: usize| vec!["d"; n].join("/");
    files(tmp.path(), &[&format!("{}/a.gba", deep(MAX_DEPTH + 2))]);
    let l = list(tmp.path(), ALL);
    assert_eq!(l.unread, [deep(MAX_DEPTH + 1)]);
    assert!(l.files.is_empty());
}

#[test]
fn cancel_stops() {
    let tmp = TempDir::new().unwrap();
    files(tmp.path(), &["gba/a.gba"]);
    let stopped = list_places(tmp.path(), &ALL, &AtomicBool::new(true));
    assert!(matches!(stopped, Err(DeviceError::Cancelled)));
}

#[test]
fn skipped_folders_are_not_entered() {
    let tmp = TempDir::new().unwrap();
    files(tmp.path(), &["gba/a.gba", "Saves/a.srm", ".coverly/x"]);
    #[cfg(unix)]
    let _closed = [".coverly", "Saves"].map(|d| Closed::new(&tmp.path().join(d)));
    let skip = ["saves", ".coverly"].map(String::from);
    let l = list(tmp.path(), ListScope { skip: &skip, ..ALL });
    assert_eq!(names(&l), ["gba/a.gba"]);
    assert!(l.unread.is_empty());
}
