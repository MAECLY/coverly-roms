//! Exact ids in art queries (block 3.1, tanda 2): those a game's headers
//! carry and those the library keeps reach every source.

mod common;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use coverly_core::art::choices::{ArtChoices, SgdbGameRef, CHOICES_FILE};
use coverly_core::art::resolve_art;
use coverly_core::cache::Cache;
use coverly_core::consoles::testing as con;
use coverly_core::credentials::{Secret, SourceKeys};
use coverly_core::fill::{Endpoints, FillEnv, FillSettings};
use coverly_core::gather::{gather, select_targets, GatherOptions, TargetFilter};
use coverly_core::identify::dat::DatStore;
use coverly_core::identify::title_ids::TitleIds;
use coverly_core::identify::{Identifier, IdentifyOptions, MatchMethod};
use coverly_core::library::snapshot;
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::metadata::source::{GameIdKind, SourceId};
use coverly_core::net::testing::MockServer;
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::profiles::Media;
use coverly_core::progress::NoProgress;
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::sources::{ArtQuery, ArtSource, Candidate, SourceError};
use coverly_core::systems::{System, SystemDb};
use coverly_core::volumes::OsVolumeResolver;
use tempfile::TempDir;

const LAYOUT: &str = "esde";

/// Remembers the ids it was asked with; offers nothing.
#[derive(Default)]
struct Ear(Mutex<Vec<Option<TitleIds>>>);

impl ArtSource for Ear {
    fn id(&self) -> &str {
        "ear"
    }
    fn candidates(&self, q: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        self.0.lock().unwrap().push(q.ids.cloned());
        Ok(Vec::new())
    }
    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }
    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>, SourceError> {
        Err(SourceError::NotFound(c.url.clone()))
    }
}

fn http() -> PoliteHttp<UreqHttp> {
    let cfg = NetConfig {
        retries: 0,
        ..NetConfig::default()
    };
    PoliteHttp::new(UreqHttp::new(&cfg), &cfg)
}

struct Fx {
    lib: PathBuf,
    library_dir: PathBuf,
    data: PathBuf,
    cache_dir: PathBuf,
    game: String,
    server: MockServer,
    cache: Cache,
    _tmp: TempDir,
}

/// One original Xbox game in a library with one location.
fn fx() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let lib = base.join("card");
    common::mkdir(&lib, "ES-DE");
    common::mkdir(&lib, "ROMs/xbox");
    std::fs::write(
        lib.join("ROMs/xbox/Some Game.iso"),
        con::xiso_at(0, &[("default.xbe", con::xbe(0x4541_000D, "Some Game"))]).bytes(),
    )
    .unwrap();
    let library_dir = base.join("app/library");
    let mut db = LibraryDb::open(&library_dir).unwrap();
    db.create_library(
        "Lib",
        LAYOUT,
        &[lib.join("ROMs")],
        &[LAYOUT.to_string()],
        &ForbiddenDirs::default(),
        &OsVolumeResolver,
    )
    .unwrap();
    let root = db.roots(&OsVolumeResolver).unwrap()[0].id.clone();
    let scanned = snapshot::scan_root(
        &lib.join("ROMs"),
        &common::profile(LAYOUT),
        &SystemDb::builtin(),
        &ScanOptions::default(),
    );
    snapshot::sync(&mut db, &root, &scanned, 100).unwrap();
    let ids = db.game_ids_by_path(&root).unwrap();
    let game = ids.values().next().expect("one game").0.clone();
    let server = MockServer::start();
    server.serve_json(
        "/sgdb/games/steam/292030",
        r#"{"success":true,"data":{"id":77,"name":"Right Game"}}"#,
    );
    std::fs::create_dir_all(base.join("data")).unwrap();
    std::fs::create_dir_all(base.join("cache")).unwrap();
    Fx {
        lib,
        library_dir,
        data: base.join("data"),
        cache_dir: base.join("cache"),
        game,
        server,
        cache: Cache::in_memory().unwrap(),
        _tmp: tmp,
    }
}

impl Fx {
    fn db(&self) -> LibraryDb {
        LibraryDb::open(&self.library_dir).unwrap()
    }

    fn rom(&self) -> PathBuf {
        self.lib.join("ROMs/xbox/Some Game.iso")
    }

    /// Plans covers with SteamGridDB only; the paths it asked.
    fn ask(&self) -> Vec<String> {
        let endpoints = Endpoints {
            steamgriddb: self.server.url("/sgdb"),
            database: self.server.base(),
            gametdb: self.server.base(),
            gametdb_art: self.server.base(),
            wikidata: self.server.base(),
            wikidata_sparql: self.server.base(),
            x360db: self.server.base(),
            ..Endpoints::default()
        };
        let keys = SourceKeys {
            steamgriddb: Some(Secret::new("sk-test")),
            ..SourceKeys::default()
        };
        let http = http();
        let env = FillEnv {
            cache: &self.cache,
            http: &http,
            endpoints: &endpoints,
            cache_dir: &self.cache_dir,
            data_dir: &self.data,
            keys: &keys,
        };
        let profile = common::profile(LAYOUT);
        let db = SystemDb::builtin();
        let scan = scan_library(&self.lib, &profile, &db, &ScanOptions::default());
        let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
        env.plan(
            &self.lib,
            &profile,
            &db,
            &art,
            &FillSettings {
                sources: vec!["steamgriddb".into()],
                match_method: MatchMethod::NameOnly,
                library_dir: Some(self.library_dir.clone()),
                ..FillSettings::default()
            },
            &NoProgress,
            &AtomicBool::new(false),
        );
        self.server
            .requests()
            .into_iter()
            .map(|r| r.path)
            .filter(|p| p.starts_with("/sgdb"))
            .collect()
    }
}

#[test]
fn query_carries_the_ids_of_the_identity() {
    let f = fx();
    let profile = common::profile(LAYOUT);
    let db = SystemDb::builtin();
    let scan = scan_library(&f.lib, &profile, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
    let targets = select_targets(
        &art,
        &TargetFilter {
            media: vec![Media::Cover],
            ..TargetFilter::default()
        },
    );
    let http = http();
    let dats = DatStore::new(&http, &f.cache, f.server.base());
    let identifier = Identifier::new(&f.cache, &dats, IdentifyOptions::default());
    let ear = Ear::default();
    gather(
        &targets,
        &db,
        &[&ear],
        &identifier,
        &f.cache,
        &GatherOptions::default(),
        &NoProgress,
        &AtomicBool::new(false),
    );
    let heard = ear.0.lock().unwrap().clone();
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].as_ref().unwrap().serials, ["EA-013"]);
}

#[test]
fn stored_steam_id_reaches_steamgriddb() {
    let f = fx();
    f.db()
        .replace_source_ext_ids(
            &f.game,
            SourceId::Screenscraper,
            &[(GameIdKind::Steam, "292030".into())],
            1,
        )
        .unwrap();
    let asked = f.ask();
    assert_eq!(asked[0], "/sgdb/games/steam/292030");
    assert!(
        !asked.iter().any(|p| p.contains("/search/")),
        "no title search: {asked:?}"
    );
}

#[test]
fn the_users_pick_comes_first() {
    let f = fx();
    f.db()
        .replace_source_ext_ids(
            &f.game,
            SourceId::Screenscraper,
            &[(GameIdKind::Steamgriddb, "77".into())],
            1,
        )
        .unwrap();
    let mut choices = ArtChoices::default();
    choices.set_sgdb_game(
        &f.rom(),
        Some(SgdbGameRef {
            id: 5,
            name: "Mine".into(),
            verified: false,
        }),
    );
    choices.save(&f.data.join(CHOICES_FILE)).unwrap();
    let asked = f.ask();
    assert!(asked[0].starts_with("/sgdb/grids/game/5"), "{asked:?}");
    assert!(!asked.iter().any(|p| p.contains("game/77")), "{asked:?}");
}

#[test]
fn blocked_kind_is_not_sent() {
    let f = fx();
    let mut db = f.db();
    let ids = [
        (GameIdKind::Steam, "292030".to_string()),
        (GameIdKind::Steamgriddb, "77".to_string()),
    ];
    db.replace_source_ext_ids(&f.game, SourceId::Screenscraper, &ids, 1)
        .unwrap();
    db.set_user_ext_id(&f.game, GameIdKind::Steamgriddb, None, 2)
        .unwrap();
    drop(db);
    let asked = f.ask();
    assert!(
        !asked
            .iter()
            .any(|p| p.contains("game/77") || p.contains("/games/steam/")),
        "{asked:?}"
    );
}

#[test]
fn a_new_id_asks_again_instead_of_using_the_cached_list() {
    let f = fx();
    f.ask();
    let before = f.server.requests().len();
    f.db()
        .replace_source_ext_ids(
            &f.game,
            SourceId::Screenscraper,
            &[(GameIdKind::Steamgriddb, "77".into())],
            1,
        )
        .unwrap();
    f.ask();
    let new: Vec<String> = f.server.requests()[before..]
        .iter()
        .map(|r| r.path.clone())
        .collect();
    assert!(new.iter().any(|p| p.contains("/grids/game/77")), "{new:?}");
}
