//! «Almacenamiento» (storage spec S5–S8, S23–S26): what fills each disk,
//! the main location, one rule per system and removing a location.

mod library_fx;

use std::path::{Path, PathBuf};

use coverly_core::library::sizes::{Part, PartSize};
use coverly_core::library::snapshot::{self, GameKind, ScannedRoot};
use coverly_core::library::storage::{LocationStorage, StorageView};
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::volumes::DiskSpace;
use library_fx::{game, game_kind};
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    db: LibraryDb,
    fake: FakeResolver,
}

/// A library with one location per name of `disks`, each on its own fake
/// volume `uuid:<name>` of 1000 bytes with 300 free.
fn fx(disks: &[&str]) -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    let mut roots = Vec::new();
    for name in disks {
        let mount = base.join(name);
        let root = mount.join("ROMs");
        std::fs::create_dir_all(&root).unwrap();
        fake.mount(&mount, &format!("uuid:{name}"));
        fake.set_space(&format!("uuid:{name}"), 1000, 300);
        roots.push(root);
    }
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &roots,
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    Fx {
        _tmp: tmp,
        base,
        db,
        fake,
    }
}

impl Fx {
    fn id(&self, i: usize) -> String {
        self.db.roots(&self.fake).unwrap()[i].id.clone()
    }

    fn sync(&mut self, i: usize, scanned: ScannedRoot, now: i64) {
        let id = self.id(i);
        snapshot::sync(&mut self.db, &id, &scanned, now).unwrap();
    }

    fn view(&mut self) -> StorageView {
        self.db.storage_view(&self.fake).unwrap()
    }

    fn unplug(&self, name: &str) {
        self.fake.unmount(&self.base.join(name));
        std::fs::rename(self.base.join(name), self.base.join(format!("{name}-away"))).unwrap();
    }
}

fn part(part: Part, bytes: u64, shared: u64) -> PartSize {
    PartSize {
        part,
        bytes,
        files: 1,
        shared,
    }
}

/// Games of `bytes` each, measured as their base.
fn measured(games: &[(&str, &str, u64)]) -> ScannedRoot {
    let mut out = ScannedRoot {
        readable: true,
        ..ScannedRoot::default()
    };
    out.sizes.measured = true;
    for (system, rel, bytes) in games {
        out.games.push(game(system, rel, *bytes, 1));
        out.sizes
            .parts
            .insert(rel.to_string(), vec![part(Part::Base, *bytes, 0)]);
    }
    out
}

fn segments(l: &LocationStorage) -> (u64, Option<u64>, Option<DiskSpace>) {
    (l.games_bytes, l.other_bytes, l.disk)
}

#[test]
fn bar_adds_up() {
    let mut f = fx(&["A"]);
    f.sync(
        0,
        measured(&[("snes", "SFC/a.sfc", 150), ("gba", "GBA/b.gba", 50)]),
        1,
    );
    let v = f.view();
    let l = &v.locations[0];
    let disk = DiskSpace {
        total: 1000,
        free: 300,
    };
    assert_eq!(segments(l), (200, Some(500), Some(disk)));
    assert_eq!(l.games, 2);
    assert_eq!(
        l.parts,
        [part(Part::Base, 200, 0)].map(|p| PartSize { files: 2, ..p })
    );
    assert!(l.root.main);
    assert!(l.writable);
    assert!(l.disk_seen_at.is_some());
    // By system, too.
    let gba = v.systems.iter().find(|s| s.system_id == "gba").unwrap();
    assert_eq!((gba.games, gba.bytes), (1, 50));
}

/// A compressed or sparse disk may hold more than it says it uses.
#[test]
fn other_is_never_negative() {
    let mut f = fx(&["A"]);
    f.sync(0, measured(&[("snes", "SFC/a.sfc", 5000)]), 1);
    assert_eq!(f.view().locations[0].other_bytes, Some(0));
}

#[test]
fn offline_keeps_last_disk_and_games() {
    let mut f = fx(&["A", "B"]);
    f.sync(1, measured(&[("snes", "SFC/a.sfc", 100)]), 1);
    let before = f.view();
    f.unplug("B");
    // Whatever the disk says now, nobody can ask it.
    f.fake.set_space("uuid:B", 1, 1);
    let v = f.view();
    let (was, l) = (&before.locations[1], &v.locations[1]);
    assert_eq!(segments(l), segments(was));
    assert_eq!(l.disk_seen_at, was.disk_seen_at);
    assert_eq!(l.games, 1);
    assert!(!l.writable);
    assert_eq!(v.games.len(), 1);
    assert_eq!(v.games[0].root_id, l.root.id);
}

#[test]
fn never_seen_disk_has_no_bar() {
    let mut f = fx(&["A"]);
    f.unplug("A");
    let v = f.view();
    assert_eq!(segments(&v.locations[0]), (0, None, None));
}

/// Two games over one picture or one hard-linked file: each shows it, the
/// disk has it once.
#[test]
fn totals_count_shared_bytes_once() {
    let mut f = fx(&["A"]);
    let mut scan = measured(&[("snes", "SFC/a.sfc", 50), ("snes", "SFC/b.sfc", 50)]);
    scan.sizes
        .parts
        .insert("SFC/b.sfc".into(), vec![part(Part::Base, 50, 50)]);
    f.sync(0, scan, 1);
    let v = f.view();
    assert_eq!(v.locations[0].games_bytes, 50);
    assert_eq!(v.systems[0].bytes, 50);
    let sizes: Vec<u64> = v.games.iter().map(|g| g.bytes).collect();
    assert_eq!(sizes, [50, 50]);
}

/// A library read before this version: its games have no parts yet.
#[test]
fn unmeasured_game_reports_the_sum_of_its_files() {
    let mut f = fx(&["A"]);
    let scan = ScannedRoot {
        games: vec![game("snes", "SFC/a.sfc", 70, 1)],
        readable: true,
        ..ScannedRoot::default()
    };
    f.sync(0, scan, 1);
    let v = f.view();
    assert_eq!(v.games[0].bytes, 70);
    assert!(!v.games[0].measured);
    assert!(v.games[0].parts.is_empty());
    assert_eq!(v.locations[0].games_bytes, 70);
    assert_eq!(v.locations[0].unmeasured, 1);
}

#[test]
fn missing_games_are_left_out_and_demos_say_so() {
    let mut f = fx(&["A"]);
    let mut scan = measured(&[("snes", "SFC/a.sfc", 10)]);
    scan.games
        .push(game_kind("snes", "SFC/a (Demo).sfc", 5, 1, GameKind::Demo));
    scan.sizes
        .parts
        .insert("SFC/a (Demo).sfc".into(), vec![part(Part::Demo, 5, 0)]);
    f.sync(0, scan, 1);
    let v = f.view();
    assert_eq!(v.locations[0].games_bytes, 15);
    let demo = v.games.iter().find(|g| g.kind == GameKind::Demo).unwrap();
    assert_eq!(demo.bytes, 5);
    f.sync(0, measured(&[("snes", "SFC/a.sfc", 10)]), 2);
    let v = f.view();
    assert_eq!(v.games.len(), 1);
    assert_eq!(v.locations[0].games_bytes, 10);
}

/// Two locations of one disk, as a library from before the rule may have.
fn two_on_one_disk(weak: bool) -> Fx {
    let mut f = fx(&["A"]);
    let mount = f.base.join("P");
    f.fake
        .mount(&mount, if weak { "path:/net" } else { "uuid:P" });
    for name in ["One", "Two"] {
        let dir = mount.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        f.db.add_root(&dir, &ForbiddenDirs::default(), &f.fake)
            .unwrap();
    }
    f
}

#[test]
fn two_locations_of_one_disk_make_one_notice_until_dismissed() {
    let mut f = two_on_one_disk(false);
    let (one, two) = (f.id(1), f.id(2));
    let v = f.view();
    assert_eq!(v.notices.len(), 1);
    assert_eq!(v.notices[0].volume_id, "uuid:P");
    assert_eq!(v.notices[0].roots, [one.clone(), two.clone()]);
    assert_eq!(v.locations[1].shares_disk_with, [two]);
    assert_eq!(v.locations[2].shares_disk_with, [one]);
    f.db.dismiss_disk_notice("uuid:P").unwrap();
    assert!(f.view().notices.is_empty());
    // Dismissed for good, also after opening the library again.
    drop(std::mem::replace(
        &mut f.db,
        LibraryDb::open(&f.base.join("other")).unwrap(),
    ));
    f.db = LibraryDb::open(&f.base.join("db")).unwrap();
    assert!(f.view().notices.is_empty());
}

/// The other games of the disk are not «other files» of this location.
#[test]
fn a_shared_disk_counts_both_locations_games() {
    let mut f = two_on_one_disk(false);
    f.fake.set_space("uuid:P", 1000, 300);
    f.sync(1, measured(&[("snes", "SFC/a.sfc", 100)]), 1);
    f.sync(2, measured(&[("snes", "SFC/b.sfc", 50)]), 1);
    let v = f.view();
    assert_eq!(v.locations[1].games_bytes, 100);
    assert_eq!(v.locations[1].other_bytes, Some(550));
    assert_eq!(v.locations[2].other_bytes, Some(550));
}

#[test]
fn weak_volumes_make_no_notice() {
    assert!(two_on_one_disk(true).view().notices.is_empty());
}

#[test]
fn twelve_thousand_games_are_fast() {
    let mut f = fx(&["A"]);
    let rels: Vec<String> = (0..12_000).map(|i| format!("SFC/g{i:05}.sfc")).collect();
    let games: Vec<(&str, &str, u64)> = rels.iter().map(|r| ("snes", r.as_str(), 10)).collect();
    f.sync(0, measured(&games), 1);
    let started = std::time::Instant::now();
    let v = f.view();
    let took = started.elapsed();
    eprintln!("storage view of 12k games: {took:?}");
    assert_eq!(v.games.len(), 12_000);
    let limit = if cfg!(debug_assertions) { 2000 } else { 300 };
    assert!(took < std::time::Duration::from_millis(limit), "{took:?}");
}

#[test]
fn disk_space_of_a_real_folder() {
    let tmp = TempDir::new().unwrap();
    let space = coverly_core::volumes::disk_space(tmp.path()).unwrap();
    assert!(space.total > 0 && space.free <= space.total, "{space:?}");
    // A folder that is not there answers for its nearest parent.
    let below = coverly_core::volumes::disk_space(&tmp.path().join("a/b")).unwrap();
    assert_eq!(below.total, space.total);
    assert!(coverly_core::volumes::disk_space(Path::new("")).is_none());
}
