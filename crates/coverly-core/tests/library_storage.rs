//! «Almacenamiento» (storage spec S5–S8, S23–S26): what fills each disk,
//! the main location, one rule per system and removing a location.

mod library_fx;

use std::path::{Path, PathBuf};

use coverly_core::library::sizes::{Part, PartSize};
use coverly_core::library::snapshot::{self, GameKind, ScannedRoot};
use coverly_core::library::storage::{LocationStorage, StorageView};
use coverly_core::library::{ForbiddenDirs, LibraryDb, LibraryDbError};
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
    // Two on one disk are told apart by their folder.
    assert_ne!(v.locations[1].label, v.locations[2].label);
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

impl Fx {
    fn sql(&mut self, sql: &str) {
        self.db.conn_mut().execute_batch(sql).unwrap();
    }

    fn order(&self) -> Vec<String> {
        self.db
            .roots(&self.fake)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect()
    }

    /// Records an import into location `to` (from location `from`).
    fn import(&mut self, to: &str, from: Option<&str>, status: &str) {
        let lib = self.db.library().unwrap().unwrap().id;
        let from = from.map_or("NULL".to_string(), |f| format!("'{f}'"));
        self.sql(&format!(
            "INSERT INTO imports (id, library_id, root_id, from_root, source_path, mode, status, started_at)
             VALUES ('i-{status}', '{lib}', '{to}', {from}, '/x', 'move', '{status}', 1)"
        ));
    }
}

#[test]
fn set_main_reorders_and_keeps_order_of_the_rest() {
    let mut f = fx(&["A", "B", "C", "D"]);
    let ids = f.order();
    f.db.set_main(&ids[2]).unwrap();
    let want: Vec<String> = [2, 0, 1, 3].map(|i: usize| ids[i].clone()).to_vec();
    assert_eq!(f.order(), want);
    f.db.set_main(&ids[2]).unwrap();
    assert_eq!(f.order(), want);
    assert!(matches!(
        f.db.set_main("nope"),
        Err(LibraryDbError::NotFound)
    ));
    assert_eq!(f.order(), want);
}

#[test]
fn rule_overrides_main() {
    let mut f = fx(&["A", "B"]);
    let ids = f.order();
    assert_eq!(f.db.target_for("ps2").unwrap().as_ref(), Some(&ids[0]));
    f.db.set_rule("ps2", &ids[1]).unwrap();
    assert_eq!(f.db.target_for("ps2").unwrap().as_ref(), Some(&ids[1]));
    assert_eq!(f.db.target_for("snes").unwrap().as_ref(), Some(&ids[0]));
    // One per system: a second one replaces it.
    f.db.set_rule("ps2", &ids[0]).unwrap();
    let rules = f.db.rules().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(
        (rules[0].system_id.as_str(), &rules[0].root_id),
        ("ps2", &ids[0])
    );
    f.db.clear_rule("ps2").unwrap();
    f.db.clear_rule("ps2").unwrap();
    assert!(f.db.rules().unwrap().is_empty());
}

#[test]
fn rule_for_unknown_system_or_location_is_refused() {
    let mut f = fx(&["A"]);
    let a = f.id(0);
    for (system, root) in [("ps2", "nope"), ("no-such-system", a.as_str())] {
        assert!(matches!(
            f.db.set_rule(system, root),
            Err(LibraryDbError::NotFound)
        ));
    }
    assert!(f.db.rules().unwrap().is_empty());
}

#[test]
fn removing_a_location_drops_its_rules() {
    let mut f = fx(&["A", "B"]);
    let ids = f.order();
    f.db.set_rule("ps2", &ids[1]).unwrap();
    f.db.set_rule("snes", &ids[0]).unwrap();
    let removed = f.db.remove_location(&ids[1], false).unwrap();
    assert_eq!(removed.games, 0);
    assert_eq!(f.order(), [ids[0].clone()]);
    assert_eq!(f.db.rules().unwrap().len(), 1);
    assert_eq!(f.db.target_for("ps2").unwrap().as_ref(), Some(&ids[0]));
}

#[test]
fn remove_with_games_needs_forget() {
    let mut f = fx(&["A", "B"]);
    f.sync(1, measured(&[("ps2", "PS2/a.iso", 10)]), 1);
    let ids = f.order();
    assert!(matches!(
        f.db.remove_location(&ids[1], false),
        Err(LibraryDbError::RootHasGames)
    ));
    assert_eq!(f.order(), ids);
    assert!(LibraryDb::backups(&f.base.join("db")).len() <= 1);
}

#[test]
fn remove_makes_a_backup_and_touches_no_file() {
    let mut f = fx(&["A", "B"]);
    let rom = f.base.join("B/ROMs/PS2/a.iso");
    std::fs::create_dir_all(rom.parent().unwrap()).unwrap();
    std::fs::write(&rom, b"0123456789").unwrap();
    let mtime = std::fs::metadata(&rom).unwrap().modified().unwrap();
    f.sync(0, measured(&[("ps2", "PS2/b.iso", 10)]), 1);
    f.sync(
        1,
        measured(&[("ps2", "PS2/a.iso", 10), ("ps2", "PS2/c.iso", 10)]),
        1,
    );
    let ids = f.order();
    let before = LibraryDb::backups(&f.base.join("db")).len();
    let removed = f.db.remove_location(&ids[1], true).unwrap();
    assert_eq!(removed.games, 2);
    let backups = LibraryDb::backups(&f.base.join("db"));
    assert_eq!(backups.len(), before + 1, "its own, not the daily one");
    assert!(backups
        .iter()
        .any(|b| Some(&b.name) == removed.backup.as_ref()));
    assert_eq!(f.view().games.len(), 1);
    assert_eq!(std::fs::read(&rom).unwrap(), b"0123456789");
    assert_eq!(std::fs::metadata(&rom).unwrap().modified().unwrap(), mtime);
    assert_eq!(std::fs::read_dir(f.base.join("B/ROMs")).unwrap().count(), 1);
}

#[test]
fn an_unplugged_location_can_be_removed() {
    let mut f = fx(&["A", "B"]);
    f.sync(1, measured(&[("ps2", "PS2/a.iso", 10)]), 1);
    let ids = f.order();
    f.unplug("B");
    assert_eq!(f.db.remove_location(&ids[1], true).unwrap().games, 1);
}

#[test]
fn remove_refused_while_an_import_or_paused_move_uses_it() {
    for status in ["applying", "paused"] {
        let mut f = fx(&["A", "B", "C"]);
        let ids = f.order();
        f.import(&ids[1], Some(&ids[0]), status);
        for id in &ids[..2] {
            assert!(
                matches!(
                    f.db.remove_location(id, true),
                    Err(LibraryDbError::LocationBusy { .. })
                ),
                "{status}"
            );
        }
        f.db.remove_location(&ids[2], true).unwrap();
        f.sql("UPDATE imports SET status = 'done'");
        f.db.remove_location(&ids[0], true).unwrap();
    }
}

#[test]
fn problems_list_missing_and_changed() {
    let mut f = fx(&["A", "B"]);
    f.sync(
        0,
        measured(&[
            ("ps2", "PS2/a.iso", 10),
            ("ps2", "PS2/b.iso", 10),
            ("ps2", "PS2/c.iso", 10),
        ]),
        100,
    );
    f.sync(1, measured(&[("ps2", "PS2/z.iso", 10)]), 100);
    f.sync(1, measured(&[]), 200);
    let a = f.id(0);
    assert!(f.db.location_problems(&a).unwrap().is_empty());
    f.sync(
        0,
        measured(&[("ps2", "PS2/a.iso", 11), ("ps2", "PS2/c.iso", 10)]),
        200,
    );
    let p = f.db.location_problems(&a).unwrap();
    assert_eq!(p.changed.len(), 1);
    assert_eq!(p.changed[0].rel_path, "PS2/a.iso");
    assert_eq!(
        (p.changed[0].since, p.changed[0].title.as_str()),
        (200, "a")
    );
    assert_eq!(p.missing.len(), 1);
    assert_eq!(p.missing[0].rel_path, "PS2/b.iso");
    // Its content was checked since: the change is known.
    f.sql(
        "INSERT INTO game_integrity (game_id, status, reason, stamp, checked_at)
         SELECT id, 'good', 'dat-match', '[]', 300 FROM games WHERE rel_path = 'PS2/a.iso'",
    );
    assert!(f.db.location_problems(&a).unwrap().changed.is_empty());
    assert!(matches!(
        f.db.location_problems("nope"),
        Err(LibraryDbError::NotFound)
    ));
}

#[test]
fn misplaced_counts_present_games_only() {
    let mut f = fx(&["A", "B"]);
    let ids = f.order();
    f.sync(
        0,
        measured(&[
            ("ps2", "PS2/a.iso", 10),
            ("ps2", "PS2/gone.iso", 10),
            ("snes", "SFC/s.sfc", 10),
        ]),
        1,
    );
    f.sync(
        0,
        measured(&[("ps2", "PS2/a.iso", 10), ("snes", "SFC/s.sfc", 10)]),
        2,
    );
    f.sync(1, measured(&[("ps2", "PS2/there.iso", 10)]), 2);
    assert!(f.db.misplaced().unwrap().is_empty());
    f.db.set_rule("ps2", &ids[1]).unwrap();
    f.db.set_rule("gba", &ids[1]).unwrap();
    let m = f.db.misplaced().unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!((m[0].system_id.as_str(), &m[0].to), ("ps2", &ids[1]));
    assert_eq!(m[0].games.len(), 1);
}

/// Finder's and Explorer's own files come and go: they are not a game's.
#[test]
fn system_litter_is_never_missing_nor_changed() {
    let mut f = fx(&["A"]);
    let litter = [".DS_Store", "content/._a.bin", "content/Thumbs.db"];
    let with = |names: &[&str]| {
        let mut s = measured(&[("wiiu", "WIIU/Game", 10)]);
        let base = s.games[0].files[0].clone();
        for n in names {
            let mut file = base.clone();
            file.rel_path = format!("WIIU/Game/{n}");
            s.games[0].files.push(file);
        }
        s
    };
    f.sync(0, with(&litter), 100);
    let count = "SELECT count(*) FROM files";
    let files = |f: &Fx| -> i64 { f.db.conn().query_row(count, [], |r| r.get(0)).unwrap() };
    assert_eq!(files(&f), 1);
    // Recorded by an earlier version.
    f.sql(
        "INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, last_seen_at)
         SELECT game_id, root_id, 'WIIU/Game/.DS_Store', role, 1, 1, 1 FROM files",
    );
    f.sync(0, with(&[]), 200);
    assert!(f.db.location_problems(&f.id(0)).unwrap().is_empty());
    assert_eq!(files(&f), 1);
}
