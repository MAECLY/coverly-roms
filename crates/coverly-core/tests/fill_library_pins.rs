//! Fill keeps the library's uploads and picks without URL (tanda 3.3 spec
//! §12.2): they are pinned from the library database and written from its
//! art store, never from the network.

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use coverly_core::art::choices::{ArtChoice, ArtChoices, CHOICES_FILE};
use coverly_core::art::resolve_art;
use coverly_core::cache::Cache;
use coverly_core::credentials::SourceKeys;
use coverly_core::fill::{Endpoints, FillEnv, FillSettings};
use coverly_core::identify::MatchMethod;
use coverly_core::jobs::ApplyOptions;
use coverly_core::library::art_store::{keep, KeptArt};
use coverly_core::library::pins::LibraryPins;
use coverly_core::library::snapshot;
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::net::{Http, HttpRequest, HttpResponse, NetError};
use coverly_core::plan::{Plan, PlanAction};
use coverly_core::profiles::Media;
use coverly_core::progress::NoProgress;
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::sources::library::{parse_library_url, LibraryArtSource};
use coverly_core::sources::{ArtSource, Candidate, SourceError};
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;
use tempfile::TempDir;

/// An `Http` that fails the test if anything asks the network.
struct PanicHttp;

impl Http for PanicHttp {
    fn get(&self, req: &HttpRequest) -> Result<HttpResponse, NetError> {
        panic!("network request during a library pin fill: {}", req.url)
    }
}

const ROM: &str = "ROMS/GBA/Golden Sun.gba";
const LAYOUT: &str = "anbernic-stock";

struct Fx {
    _tmp: TempDir,
    lib: PathBuf,
    library_dir: PathBuf,
    data: PathBuf,
    cache_dir: PathBuf,
    game: String,
}

fn upload_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(500, 700, image::Rgba([20, 160, 90, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// A library at `lib` (one location, the anbernic layout) whose Golden Sun
/// has an uploaded cover chosen at `chosen_at`.
fn fx(chosen_at: i64) -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let lib = base.join("card");
    common::mkdir(&lib, "anbernic");
    common::write(&lib, ROM, "golden-sun-bytes");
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
    let root = db.roots(&OsVolumeResolver).unwrap()[0].id.clone();
    let profile = common::profile(LAYOUT);
    let scanned = snapshot::scan_root(
        &lib.join("ROMS"),
        &profile,
        &SystemDb::builtin(),
        &ScanOptions::default(),
    );
    snapshot::sync(&mut db, &root, &scanned, 100).unwrap();
    let ids = db.game_ids_by_path(&root).unwrap();
    let game = ids
        .iter()
        .find(|(rel, _)| rel.ends_with("Golden Sun.gba"))
        .map(|(_, (id, _))| id.clone())
        .expect("the scan found Golden Sun");
    let sha1 = keep(&library_dir, &upload_png(), "png").unwrap();
    let mut art = KeptArt::stored(Media::Cover, &sha1, "png", "upload");
    art.chosen_at = Some(chosen_at);
    db.choose_art(&game, &art, chosen_at).unwrap();
    drop(db);
    Fx {
        lib,
        library_dir,
        data: base.join("data"),
        cache_dir: base.join("cache"),
        game,
        _tmp: tmp,
    }
}

impl Fx {
    fn rom(&self) -> PathBuf {
        self.lib.join(ROM)
    }

    fn cover(&self) -> PathBuf {
        self.lib.join("ROMS/GBA/Imgs/Golden Sun.png")
    }

    fn pin_json(&self, chosen_at: i64) {
        let mut choices = ArtChoices::default();
        choices.pin(
            &self.rom(),
            Media::Cover,
            ArtChoice {
                source: "libretro".into(),
                asset_id: None,
                url: "https://thumbnails.libretro.com/x/Named_Boxarts/Golden%20Sun.png".into(),
                style: None,
                size: None,
                animated: false,
                author: None,
                language: None,
                sha1: None,
                ext: None,
                chosen_at,
                previous: None,
                job: None,
            },
        );
        std::fs::create_dir_all(&self.data).unwrap();
        choices.save(&self.data.join(CHOICES_FILE)).unwrap();
    }

    fn run(&self, apply: bool) -> Plan {
        let cache = Cache::in_memory().unwrap();
        let endpoints = Endpoints::default();
        let keys = SourceKeys::default();
        std::fs::create_dir_all(&self.data).unwrap();
        std::fs::create_dir_all(&self.cache_dir).unwrap();
        let env = FillEnv {
            cache: &cache,
            http: &PanicHttp,
            endpoints: &endpoints,
            cache_dir: &self.cache_dir,
            data_dir: &self.data,
            keys: &keys,
        };
        let profile = common::profile(LAYOUT);
        let db = SystemDb::builtin();
        let scan = scan_library(&self.lib, &profile, &db, &ScanOptions::default());
        let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
        let settings = FillSettings {
            sources: Vec::new(),
            match_method: MatchMethod::NameOnly,
            library_dir: Some(self.library_dir.clone()),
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
        if apply {
            let report = env
                .apply(
                    &plan,
                    &profile,
                    &ApplyOptions::default(),
                    &NoProgress,
                    &cancel,
                )
                .unwrap();
            assert_eq!(report.filled, 1, "{report:?}");
        }
        plan
    }
}

fn chosen_source(plan: &Plan) -> String {
    let item = plan
        .items
        .iter()
        .find(|i| i.rel_path.ends_with("Golden Sun.gba"))
        .expect("an item for Golden Sun");
    match &item.action {
        PlanAction::Auto { chosen, .. } => chosen.source.clone(),
        other => panic!("not pinned: {other:?}"),
    }
}

#[test]
fn upload_pin_fills_missing_cover_offline() {
    let f = fx(1_000);
    let plan = f.run(true);
    assert_eq!(chosen_source(&plan), "library");
    let written = image::open(f.cover()).unwrap().to_rgba8();
    let (w, h) = written.dimensions();
    // The layout's box keeps the 5:7 upload's shape.
    assert!(w <= 500 && h <= 700 && w > 0, "{w}x{h}");
    assert_eq!((f64::from(w) / f64::from(h) * 10.0).round(), 7.0);
    let px = written.get_pixel(w / 2, h / 2);
    assert_eq!(&px.0[..3], &[20, 160, 90]);
    assert!(!f.game.is_empty());
}

#[test]
fn older_json_pin_loses_to_newer_upload() {
    let f = fx(2_000);
    f.pin_json(1_000);
    assert_eq!(chosen_source(&f.run(false)), "library");
}

#[test]
fn newer_json_pin_wins() {
    let f = fx(1_000);
    f.pin_json(2_000);
    assert_eq!(chosen_source(&f.run(false)), "libretro");
}

#[test]
fn rom_outside_library_has_no_library_pin() {
    let f = fx(1_000);
    let pins = LibraryPins::load(&f.library_dir, &f.lib, &OsVolumeResolver);
    assert!(pins.pin(&f.rom(), Media::Cover).is_some());
    assert!(pins.pin(&f.rom(), Media::Screenshot).is_none());
    let elsewhere = TempDir::new().unwrap();
    common::write(elsewhere.path(), ROM, "golden-sun-bytes");
    let other = LibraryPins::load(&f.library_dir, elsewhere.path(), &OsVolumeResolver);
    assert!(other.is_empty());
    assert!(other
        .pin(&elsewhere.path().join(ROM), Media::Cover)
        .is_none());
    // No library at all: nothing, and nothing created.
    let none = elsewhere.path().join("no-library");
    assert!(LibraryPins::load(&none, &f.lib, &OsVolumeResolver).is_empty());
    assert!(!none.exists());
    // A folder inside the location still finds its games.
    let inside = LibraryPins::load(&f.library_dir, &f.lib.join("ROMS/GBA"), &OsVolumeResolver);
    assert!(inside.pin(&f.rom(), Media::Cover).is_some());
}

fn fetch(dir: &Path, url: &str) -> Result<Vec<u8>, SourceError> {
    LibraryArtSource::new(dir.to_path_buf()).fetch(&Candidate {
        url: url.into(),
        ..Candidate::default()
    })
}

#[test]
fn hostile_library_urls_are_not_found() {
    let f = fx(1_000);
    let sha1 = keep(&f.library_dir, &upload_png(), "png").unwrap();
    assert!(fetch(&f.library_dir, &format!("library:{sha1}.png")).is_ok());
    // A file beside the store that a walk out of it could reach.
    std::fs::write(f.library_dir.join("x.png"), "secret").unwrap();
    for url in [
        "library:../x.png".to_string(),
        "library:../../library.db".to_string(),
        format!("library:{}.png", sha1.to_uppercase()),
        format!("library:{sha1}.exe"),
        format!("library:{}.png", &sha1[..39]),
        format!("library:{sha1}.png/../x"),
        format!("library:/{sha1}.png"),
        format!("https://example.com/{sha1}.png"),
    ] {
        assert!(
            matches!(fetch(&f.library_dir, &url), Err(SourceError::NotFound(_))),
            "{url}"
        );
        assert!(parse_library_url(&url).is_none(), "{url}");
    }
}
