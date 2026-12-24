//! Identification by serial and by STFS prefix, after the hash (block 3.1,
//! tanda 2 N3, N4).

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use coverly_core::cache::Cache;
use coverly_core::consoles::{start_open_log, take_open_log, testing as con};
use coverly_core::disc::testing as disc;
use coverly_core::identify::dat::DatStore;
use coverly_core::identify::overrides::{ManualIdentity, Overrides};
use coverly_core::identify::{IdMethod, Identifier, IdentifyOptions, Identity, MatchMethod};
use coverly_core::net::testing::MockServer;
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::scan::RomEntry;
use coverly_core::systems::SystemDb;
use tempfile::TempDir;

/// The open log is one per process: tests that read ROMs take turns.
static TURN: Mutex<()> = Mutex::new(());

const PS2_DAT: &str = "metadat/redump/Sony - PlayStation 2.dat";
const WII_DAT: &str = "metadat/redump/Nintendo - Wii.dat";
const PS3_DAT: &str = "metadat/redump/Sony - PlayStation 3.dat";
const X360_DAT: &str = "metadat/no-intro/Microsoft - Xbox 360 (Digital).dat";

struct Fx {
    dir: TempDir,
    cache: Cache,
    server: MockServer,
    http: PoliteHttp<UreqHttp>,
    _turn: MutexGuard<'static, ()>,
}

impl Fx {
    /// A server with `dats`; every other DAT is missing (404).
    fn new(dats: &[(&str, &str)]) -> Fx {
        let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let server = MockServer::start();
        for (path, text) in dats {
            server.serve_dat(path, text);
        }
        let cfg = NetConfig {
            retries: 0,
            ..NetConfig::default()
        };
        Fx {
            dir: TempDir::new().unwrap(),
            cache: Cache::in_memory().unwrap(),
            server,
            http: PoliteHttp::new(UreqHttp::new(&cfg), &cfg),
            _turn: turn,
        }
    }

    fn file(&self, name: &str, bytes: &[u8]) -> RomEntry {
        let path = self.dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        self.rom(path, false)
    }

    fn rom(&self, path: PathBuf, is_dir: bool) -> RomEntry {
        let meta = fs::metadata(&path).unwrap();
        RomEntry {
            rel_dir: PathBuf::new(),
            stem: path.file_stem().unwrap().to_string_lossy().into_owned(),
            ext: path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default(),
            size: meta.len(),
            modified: meta.modified().unwrap(),
            companions: Vec::new(),
            is_dir,
            children: Vec::new(),
            role: None,
            version_group: None,
            revision: None,
            fixed_counts: None,
            is_demo: false,
            demo_of: None,
            orphan_of: None,
            path,
        }
    }

    fn identify(&self, rom: &RomEntry, system: &str, method: MatchMethod) -> Identity {
        self.identify_with(rom, system, method, &Overrides::default())
    }

    fn identify_with(
        &self,
        rom: &RomEntry,
        system: &str,
        method: MatchMethod,
        overrides: &Overrides,
    ) -> Identity {
        let dats = DatStore::new(&self.http, &self.cache, self.server.base());
        let opts = IdentifyOptions {
            method,
            ..IdentifyOptions::default()
        };
        Identifier::new(&self.cache, &dats, opts)
            .with_overrides(overrides)
            .identify(rom, SystemDb::builtin().get(system).unwrap(), false)
            .unwrap()
    }
}

/// `game` blocks from `(name, serial, crc)`.
fn dat(rows: &[(&str, &str, &str)]) -> String {
    rows.iter()
        .map(|(name, serial, crc)| {
            format!("game (\n name \"{name}\"\n serial \"{serial}\"\n rom ( name \"{name}.iso\" size 1 crc {crc} )\n)\n")
        })
        .collect()
}

fn facts(i: &Identity) -> (IdMethod, Option<&str>, f32) {
    (i.method, i.canonical.as_deref(), i.confidence)
}

#[test]
fn wii_iso_is_identified_by_id6() {
    let fx = Fx::new(&[(
        WII_DAT,
        &dat(&[("Real Name (USA)", "RVL-RMGE-USA", "00000001")]),
    )]);
    let rom = fx.file("whatever.iso", &con::gc_disc("RMGE01", true).head_bytes());
    let id = fx.identify(&rom, "wii", MatchMethod::HashThenName);
    assert_eq!(
        facts(&id),
        (IdMethod::Serial, Some("Real Name (USA)"), 0.95)
    );
    assert_eq!(id.ids.serials, ["RMGE01"]);
    assert_eq!(id.parsed.title, "Real Name");
}

#[test]
fn ps3_folder_by_serial() {
    let fx = Fx::new(&[(
        PS3_DAT,
        &dat(&[("Folder Game (USA)", "BLUS-30443", "00000001")]),
    )]);
    let dir = fx.dir.path().join("x.ps3");
    con::ps3_jb(&dir, "BLUS30443", "DG");
    let id = fx.identify(&fx.rom(dir, true), "ps3", MatchMethod::HashThenName);
    assert_eq!(
        facts(&id),
        (IdMethod::Serial, Some("Folder Game (USA)"), 0.95)
    );
}

#[test]
fn stfs_by_name_prefix() {
    let text = "game (\n name \"Arcade Game (World)\"\n rom ( name \"58410889000D0000.bin\" size 1 crc 00000001 )\n)\n";
    let fx = Fx::new(&[(X360_DAT, text)]);
    let rom = fx.file("ABCDEF", &con::stfs(b"LIVE", 0x5841_0889, 0x000D_0000, &[]));
    let id = fx.identify(&rom, "xbox360", MatchMethod::HashThenName);
    assert_eq!(
        facts(&id),
        (IdMethod::Serial, Some("Arcade Game (World)"), 0.95)
    );
}

#[test]
fn two_add_ons_of_one_game_are_not_told_apart_by_their_prefix() {
    let row = |n: &str| {
        format!("game (\n name \"{n}\"\n rom ( name \"5841088900000002{n}.bin\" size 1 crc 00000001 )\n)\n")
    };
    let text = row("Game - Pack One (World)") + &row("Game - Pack Two (World)");
    let fx = Fx::new(&[(X360_DAT, &text)]);
    let rom = fx.file("ABCDEF", &con::stfs(b"LIVE", 0x5841_0889, 2, &[]));
    let id = fx.identify(&rom, "xbox360", MatchMethod::HashThenName);
    assert_eq!(facts(&id), (IdMethod::Name, None, 0.0));
}

#[test]
fn hash_wins_over_serial() {
    let iso = disc::ps2_iso();
    let text = format!(
        "{}game (\n name \"By Hash (USA)\"\n rom ( name \"h.iso\" size {} crc {:08X} )\n)\n",
        dat(&[("By Serial (USA)", "SLUS-20062", "00000001")]),
        iso.len(),
        crc32fast::hash(&iso)
    );
    let fx = Fx::new(&[(PS2_DAT, &text)]);
    let rom = fx.file("x.iso", &iso);
    let id = fx.identify(&rom, "ps2", MatchMethod::HashThenName);
    assert_eq!(facts(&id), (IdMethod::Hash, Some("By Hash (USA)"), 1.0));
    assert_eq!(id.ids.serials, ["SLUS-20062"], "the ids still travel");
}

#[test]
fn manual_wins_over_serial() {
    let fx = Fx::new(&[(PS2_DAT, &dat(&[("By Serial (USA)", "SLUS-20062", "1")]))]);
    let rom = fx.file("x.iso", &disc::ps2_iso());
    let mut o = Overrides::default();
    o.set(
        &rom.path,
        ManualIdentity {
            name: "Mine (Japan)".into(),
            source: "libretro".into(),
            set_at: 1,
        },
    );
    let id = fx.identify_with(&rom, "ps2", MatchMethod::HashThenName, &o);
    assert_eq!(facts(&id), (IdMethod::Manual, Some("Mine (Japan)"), 1.0));
    assert!(id.ids.is_empty(), "the file's ids would name another game");
}

#[test]
fn serial_with_two_titles_identifies_nothing() {
    let fx = Fx::new(&[(
        PS2_DAT,
        &dat(&[
            ("One Game (USA)", "SLUS-20062", "00000001"),
            ("Another Game (USA)", "SLUS-20062", "00000002"),
        ]),
    )]);
    let rom = fx.file("x.iso", &disc::ps2_iso());
    let id = fx.identify(&rom, "ps2", MatchMethod::HashThenName);
    assert_eq!(facts(&id), (IdMethod::Name, None, 0.0));
}

#[test]
fn same_title_picks_file_region_then_disc() {
    let fx = Fx::new(&[(
        PS2_DAT,
        &dat(&[
            ("One Game (Europe) (Disc 1)", "SLUS-20062", "00000001"),
            ("One Game (USA) (Disc 1)", "SLUS-20062", "00000002"),
            ("One Game (USA) (Disc 2)", "SLUS-20062", "00000003"),
        ]),
    )]);
    let pick = |name: &str| {
        let rom = fx.file(name, &disc::ps2_iso());
        fx.identify(&rom, "ps2", MatchMethod::HashThenName)
            .canonical
            .unwrap()
    };
    assert_eq!(pick("x (USA) (Disc 2).iso"), "One Game (USA) (Disc 2)");
    assert_eq!(pick("x (USA).iso"), "One Game (USA) (Disc 1)");
    assert_eq!(pick("x.iso"), "One Game (Europe) (Disc 1)");
}

#[test]
fn a_hack_is_not_named_like_the_original() {
    let fx = Fx::new(&[(PS2_DAT, &dat(&[("One Game (USA)", "SLUS-20062", "1")]))]);
    let rom = fx.file("Other Game (Hack).iso", &disc::ps2_iso());
    let id = fx.identify(&rom, "ps2", MatchMethod::HashThenName);
    assert_eq!(facts(&id), (IdMethod::Name, None, 0.0));
    assert_eq!(id.ids.serials, ["SLUS-20062"]);
}

#[test]
fn an_update_is_not_named_like_its_game() {
    let fx = Fx::new(&[(
        PS3_DAT,
        &dat(&[("Folder Game (USA)", "BLUS-30443", "00000001")]),
    )]);
    let dir = fx.dir.path().join("BLUS30443");
    con::ps3_hdd(&dir, "BLUS30443", "GD");
    let id = fx.identify(&fx.rom(dir, true), "ps3", MatchMethod::HashThenName);
    assert_eq!(facts(&id), (IdMethod::Name, None, 0.0));
}

#[test]
fn hash_only_and_name_only_never_use_serials() {
    let fx = Fx::new(&[(PS2_DAT, &dat(&[("By Serial (USA)", "SLUS-20062", "1")]))]);
    let rom = fx.file("x.iso", &disc::ps2_iso());
    let id = fx.identify(&rom, "ps2", MatchMethod::HashOnly);
    assert_eq!((id.method, id.canonical), (IdMethod::Unknown, None));
    start_open_log();
    let id = fx.identify(&rom, "ps2", MatchMethod::NameOnly);
    let log = take_open_log();
    assert_eq!((id.method, id.canonical), (IdMethod::Name, None));
    assert_eq!(log, Vec::<PathBuf>::new());
}

#[test]
fn a_system_without_a_reader_is_never_opened_for_ids() {
    let fx = Fx::new(&[]);
    let rom = fx.file("x.sfc", b"cartridge");
    let id = fx.identify(&rom, "snes", MatchMethod::HashThenName);
    assert_eq!(id.method, IdMethod::Name);
    assert!(id.ids.is_empty());
}
