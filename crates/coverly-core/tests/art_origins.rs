//! Where a fill's images came from, kept in the library (sources tanda 2
//! §4.5): one row per written file, told apart by its content.

mod common;

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use coverly_core::art::resolve_art;
use coverly_core::cache::Cache;
use coverly_core::credentials::SourceKeys;
use coverly_core::fill::{Endpoints, FillEnv, FillSettings};
use coverly_core::gather::Scope;
use coverly_core::image::ProcessedImage;
use coverly_core::jobs::ApplyOptions;
use coverly_core::library::art_origins::{origin_of_file, ArtOrigin, FileOrigin};
use coverly_core::library::snapshot;
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::net::testing::{png_bytes, MockServer};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::profiles::{ImageFormat, Media};
use coverly_core::progress::NoProgress;
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::sources::Candidate;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;
use coverly_core::write::{undo_last, OverwritePolicy};
use tempfile::TempDir;

const LAYOUT: &str = "anbernic-stock";
const GBA: &str = "Nintendo - Game Boy Advance";
const BOX: &str = "Named_Boxarts";
const NAME: &str = "Golden Sun (USA, Europe).png";

struct Fx {
    _tmp: TempDir,
    lib: PathBuf,
    library_dir: PathBuf,
    base: PathBuf,
    server: MockServer,
}

/// Golden Sun on a card, with a library that knows it when `known`.
fn fx(known: bool) -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let lib = base.join("card");
    common::mkdir(&lib, "anbernic");
    common::write(&lib, "ROMS/GBA/Golden Sun.gba", "golden-sun-bytes");
    let library_dir = base.join("app/library");
    let mut db = LibraryDb::open(&library_dir).unwrap();
    db.create_library(
        "Mi biblioteca",
        LAYOUT,
        &[lib.join("ROMS")],
        &[LAYOUT.to_string()],
        &ForbiddenDirs::default(),
        &OsVolumeResolver,
    )
    .unwrap();
    if known {
        let root = db.roots(&OsVolumeResolver).unwrap()[0].id.clone();
        let scanned = snapshot::scan_root(
            &lib.join("ROMS"),
            &common::profile(LAYOUT),
            &SystemDb::builtin(),
            &ScanOptions::default(),
        );
        snapshot::sync(&mut db, &root, &scanned, 100).unwrap();
    }
    let server = MockServer::start();
    server.serve_libretro_root(&[GBA]);
    server.serve_libretro_index(GBA, BOX, &[NAME]);
    server.serve_libretro_image(GBA, BOX, NAME, png_bytes(500, 700));
    Fx {
        _tmp: tmp,
        lib,
        library_dir,
        base,
        server,
    }
}

impl Fx {
    fn cover(&self) -> PathBuf {
        self.lib.join("ROMS/GBA/Imgs/Golden Sun.png")
    }

    fn fill(&self) {
        let cfg = NetConfig {
            retries: 0,
            ..NetConfig::default()
        };
        let http = PoliteHttp::new(UreqHttp::new(&cfg), &cfg);
        // A new cache each time: a changed image is asked for again.
        let cache = Cache::in_memory().unwrap();
        let endpoints = Endpoints {
            libretro: self.server.base(),
            libretro_raw: self.server.url("/raw"),
            database: self.server.base(),
            ..Endpoints::default()
        };
        let keys = SourceKeys::default();
        let (cache_dir, data) = (self.base.join("cache"), self.base.join("data"));
        fs::create_dir_all(&cache_dir).unwrap();
        fs::create_dir_all(&data).unwrap();
        let env = FillEnv {
            cache: &cache,
            http: &http,
            endpoints: &endpoints,
            cache_dir: &cache_dir,
            data_dir: &data,
            keys: &keys,
        };
        let profile = common::profile(LAYOUT);
        let db = SystemDb::builtin();
        let scan = scan_library(&self.lib, &profile, &db, &ScanOptions::default());
        let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
        let settings = FillSettings {
            sources: vec!["libretro".into()],
            library_dir: Some(self.library_dir.clone()),
            scope: Scope::All,
            ..FillSettings::default()
        };
        let cancel = AtomicBool::new(false);
        let plan = env.plan(
            &self.lib,
            &profile,
            &db,
            &art,
            &settings,
            &NoProgress,
            &cancel,
        );
        let opts = ApplyOptions {
            overwrite: OverwritePolicy::Backup,
            include_review: true,
            ..ApplyOptions::default()
        };
        let report = env
            .apply(&plan, &profile, &opts, &NoProgress, &cancel)
            .unwrap();
        assert_eq!(report.filled + report.replaced, 1, "{report:?}");
    }

    fn rows(&self) -> Vec<ArtOrigin> {
        let db = LibraryDb::open(&self.library_dir).unwrap();
        let ids: Vec<String> = db
            .conn()
            .prepare("SELECT id FROM games")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        ids.iter()
            .flat_map(|g| db.art_origins(g).unwrap())
            .collect()
    }

    fn of_cover(&self) -> Option<FileOrigin> {
        origin_of_file(&self.rows(), Media::Cover, &self.cover())
    }
}

#[test]
fn fill_records_the_origin_of_each_image() {
    let f = fx(true);
    f.fill();
    let rows = f.rows();
    assert_eq!(rows.len(), 1);
    let o = &rows[0];
    assert_eq!((o.source.as_str(), o.format.as_str()), ("libretro", "png"));
    assert!(o.url.as_deref().unwrap().contains("Named_Boxarts"));
    let file = fs::read(f.cover()).unwrap();
    assert_eq!(o.bytes, file.len() as u64);
    assert_eq!(coverly_core::image::probe_dimensions(&file), Some(o.size));
    assert_eq!(f.of_cover(), Some(FileOrigin::Known(o.clone())));
}

#[test]
fn undo_goes_back_to_the_origin_of_the_image_it_restores() {
    let f = fx(true);
    f.fill();
    let first = f.rows()[0].clone();
    f.server
        .serve_libretro_image(GBA, BOX, NAME, png_bytes(300, 500));
    f.fill();
    assert_eq!(f.rows().len(), 2);
    assert_ne!(f.of_cover(), Some(FileOrigin::Known(first.clone())));
    undo_last(&f.base.join("data")).unwrap();
    assert_eq!(f.of_cover(), Some(FileOrigin::Known(first)));
    undo_last(&f.base.join("data")).unwrap();
    assert_eq!(f.of_cover(), None, "no file, no origin");
}

#[test]
fn edited_file_loses_its_origin() {
    let f = fx(true);
    f.fill();
    let mut bytes = fs::read(f.cover()).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    fs::write(f.cover(), &bytes).unwrap();
    assert_eq!(f.of_cover(), Some(FileOrigin::Changed), "same size");
    fs::write(f.cover(), b"other").unwrap();
    assert_eq!(f.of_cover(), Some(FileOrigin::Changed));
    assert_eq!(origin_of_file(&f.rows(), Media::Logo, &f.cover()), None);
}

/// What this thread logged: a fill records on the thread that called it.
struct Lines;

thread_local! {
    static LINES: RefCell<Vec<(log::Level, String)>> = const { RefCell::new(Vec::new()) };
}

impl log::Log for Lines {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, r: &log::Record) {
        LINES.with_borrow_mut(|l| l.push((r.level(), r.args().to_string())));
    }

    fn flush(&self) {}
}

#[test]
fn origins_that_cannot_be_recorded_are_logged_and_the_images_stay() {
    log::set_logger(&Lines).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    let f = fx(true);
    let db = LibraryDb::open(&f.library_dir).unwrap();
    db.conn().pragma_update(None, "user_version", 9999).unwrap();
    drop(db);
    f.fill();
    assert!(f.cover().is_file());
    let lines = LINES.take();
    let warned: Vec<&String> = lines
        .iter()
        .filter(|(level, _)| *level == log::Level::Warn)
        .map(|(_, line)| line)
        .collect();
    assert_eq!(warned.len(), 1, "{lines:?}");
    assert!(warned[0].contains("schema 9999"), "{warned:?}");
    let base = f.base.display().to_string();
    assert!(lines.iter().all(|(_, l)| !l.contains(&base)), "{lines:?}");
}

#[test]
fn fill_outside_the_library_records_nothing() {
    let f = fx(false);
    f.fill();
    assert!(f.rows().is_empty());
}

#[test]
fn old_origins_of_a_slot_are_dropped() {
    let f = fx(true);
    f.fill();
    let mut db = LibraryDb::open(&f.library_dir).unwrap();
    let game: String = db
        .conn()
        .query_row("SELECT id FROM games", [], |r| r.get(0))
        .unwrap();
    let base = f.rows()[0].clone();
    let rows: Vec<_> = (1..=10)
        .map(|n| {
            let o = ArtOrigin {
                sha1: format!("{n:040x}"),
                written_at: base.written_at + n,
                ..base.clone()
            };
            (game.clone(), o)
        })
        .collect();
    db.set_art_origins(&rows).unwrap();
    let kept = db.art_origins(&game).unwrap();
    assert_eq!(kept.len(), 4);
    assert_eq!(kept[0].sha1, format!("{:040x}", 10));
}

#[test]
fn no_credential_in_a_stored_url() {
    let img = ProcessedImage {
        bytes: vec![1, 2, 3],
        width: 1,
        height: 1,
    };
    let of = |url: &str| {
        let c = Candidate {
            source: "screenscraper".into(),
            url: url.into(),
            ..Candidate::default()
        };
        ArtOrigin::of(&c, Media::Cover, ImageFormat::Jpg, &img)
    };
    let clean = "https://api.screenscraper.fr/api2/mediaJeu.php?systemeid=1&jeuid=2&media=box-2D";
    assert_eq!(of(clean).url.as_deref(), Some(clean));
    assert_eq!(
        of(&format!("{clean}#&maxwidth=300")).url.as_deref(),
        Some(clean)
    );
    for secret in ["devpassword=a", "SSID=me", "sspassword=b", "key=c"] {
        assert_eq!(of(&format!("{clean}&{secret}")).url, None, "{secret}");
    }
    assert_eq!(of("/Volumes/Card/game.xbe").url, None);
}
