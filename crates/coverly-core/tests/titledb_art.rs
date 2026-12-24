//! Switch images by title id (sources tanda 2 §4.3): the addresses the
//! optional catalogue keeps, offered only while its images are on.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use coverly_core::catalog::{SwitchCatalog, TitleArt, TitleNames, CATALOG_FILE};
use coverly_core::identify::names::parse_name;
use coverly_core::identify::title_ids::TitleIds;
use coverly_core::net::{Http, HttpRequest, HttpResponse, NetError};
use coverly_core::profiles::Media;
use coverly_core::settings::SwitchCatalogSettings;
use coverly_core::sources::titledb::TitledbSource;
use coverly_core::sources::{ArtQuery, ArtSource, Candidate, SourceError};
use coverly_core::systems::SystemDb;

const TITLEDB: &str = include_str!("fixtures/catalog/titledb-small.json");
const QUEST: u64 = 0x0100_0000_00AA_0000;
const BIDI: u64 = 0x0100_0000_00CC_0000;
const CAFE: u64 = 0x0100_0000_00DD_0000;
const SHOP: &str = "https://img-eshop.cdn.nintendo.net/i/";

/// Answers the list and any eShop image; counts what was asked.
#[derive(Default)]
struct Fake {
    seen: Mutex<Vec<HttpRequest>>,
}

impl Http for Fake {
    fn get(&self, req: &HttpRequest) -> Result<HttpResponse, NetError> {
        self.seen.lock().unwrap().push(req.clone());
        let body = if req.url.ends_with("US.en.json") {
            TITLEDB.as_bytes().to_vec()
        } else if req.url.ends_with("banner.jpg") {
            b"image".to_vec()
        } else {
            return Ok(answer(404, Vec::new()));
        };
        Ok(answer(200, body))
    }
}

fn answer(status: u16, body: Vec<u8>) -> HttpResponse {
    HttpResponse {
        status,
        etag: None,
        last_modified: None,
        content_type: None,
        retry_after: None,
        body,
    }
}

impl Fake {
    fn asked(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

fn settings(icons: bool) -> SwitchCatalogSettings {
    SwitchCatalogSettings {
        enabled: true,
        icons,
        ..SwitchCatalogSettings::default()
    }
}

fn day(n: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_793_491_200 + n * 86_400)
}

fn ensure(cat: &SwitchCatalog, http: &Fake, icons: bool, now: SystemTime) {
    cat.ensure(
        http,
        &settings(icons),
        "en",
        now,
        &AtomicBool::new(false),
        None,
        &|_, _| {},
    );
}

fn catalogue(dir: &Path, http: &Fake, icons: bool) {
    let cat = SwitchCatalog::open(dir).unwrap();
    ensure(&cat, http, icons, day(0));
}

fn ask(source: &TitledbSource, tid: u64, media: Media) -> Vec<Candidate> {
    let systems = SystemDb::builtin();
    let rom = parse_name("Synthetic Quest", false);
    let ids = TitleIds {
        title_id: Some(format!("{tid:016X}")),
        ..TitleIds::default()
    };
    let q = ArtQuery {
        system: systems.get("switch").unwrap(),
        media,
        canonical: None,
        rom: &rom,
        stem: "Synthetic Quest",
        by_name: true,
        fuzzy: true,
        min_score: 65,
        max_candidates: 5,
        hash: None,
        size: 0,
        file_name: "Synthetic Quest.nsp",
        rom_path: None,
        ext_ids: &[],
        ids: Some(&ids),
        max_assets: 5,
        bezel: Default::default(),
    };
    source.candidates(&q).unwrap()
}

#[test]
fn banner_and_screenshots_are_kept_only_with_images_on() {
    let (off, on) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let http = Fake::default();
    catalogue(off.path(), &http, false);
    catalogue(on.path(), &http, true);
    let art = |d: &Path, tid| SwitchCatalog::open(d).unwrap().art_urls(tid);
    assert_eq!(art(off.path(), QUEST), TitleArt::default());
    let quest = art(on.path(), QUEST);
    assert!(quest.icon.unwrap().starts_with(SHOP));
    assert_eq!(quest.banner, Some(format!("{SHOP}banner.jpg")));
    let shots: Vec<String> = (1..=6).map(|n| format!("{SHOP}shot{n}.jpg")).collect();
    assert_eq!(quest.screenshots, shots, "six at most, no other host");
    // Turned off later: forgotten.
    let cat = SwitchCatalog::open(on.path()).unwrap();
    cat.apply_settings(&settings(false)).unwrap();
    assert_eq!(cat.art_urls(QUEST), TitleArt::default());
}

#[test]
fn url_outside_the_eshop_host_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let http = Fake::default();
    catalogue(dir.path(), &http, true);
    let cat = SwitchCatalog::open(dir.path()).unwrap();
    assert_eq!(cat.art_urls(BIDI), TitleArt::default());
    assert_eq!(cat.art_urls(CAFE), TitleArt::default(), "nulls are fine");
    let source = TitledbSource::new(&http, dir.path());
    let before = http.asked();
    let evil = Candidate {
        url: "https://example.com/x.jpg".into(),
        ..Candidate::default()
    };
    assert!(matches!(source.fetch(&evil), Err(SourceError::NotFound(_))));
    assert_eq!(http.asked(), before);
}

#[test]
fn v1_catalogue_is_rebuilt_on_the_next_update() {
    let dir = tempfile::tempdir().unwrap();
    let http = Fake::default();
    catalogue(dir.path(), &http, true);
    let conn = rusqlite::Connection::open(dir.path().join(CATALOG_FILE)).unwrap();
    conn.execute_batch(
        "ALTER TABLE titledb DROP COLUMN banner_url;
         ALTER TABLE titledb DROP COLUMN screenshots;
         PRAGMA user_version = 1;",
    )
    .unwrap();
    drop(conn);
    let cat = SwitchCatalog::open(dir.path()).unwrap();
    assert!(cat.title(QUEST).is_some(), "the names stay");
    assert_eq!(cat.art_urls(QUEST).banner, None);
    // Not due for a week, but the images are missing: read once.
    let before = http.asked();
    ensure(&cat, &http, true, day(1));
    assert_eq!(http.asked(), before + 1);
    assert!(cat.art_urls(QUEST).banner.is_some());
    ensure(&cat, &http, true, day(1));
    assert_eq!(http.asked(), before + 1);
}

#[test]
fn each_slot_gets_its_image_without_a_request() {
    let dir = tempfile::tempdir().unwrap();
    let http = Fake::default();
    catalogue(dir.path(), &http, true);
    let mut source = TitledbSource::new(&http, dir.path());
    source.set_on(true);
    let before = http.asked();
    let icon = ask(&source, QUEST, Media::Icon);
    assert_eq!(icon.len(), 1);
    assert_eq!(ask(&source, QUEST, Media::CoverSquare)[0].url, icon[0].url);
    let wide = ask(&source, QUEST, Media::CoverWide);
    assert_eq!(wide[0].url, format!("{SHOP}banner.jpg"));
    assert_eq!(ask(&source, QUEST, Media::Screenshot).len(), 6);
    assert!(ask(&source, QUEST, Media::Cover).is_empty());
    assert_eq!(http.asked(), before);
    assert_eq!(source.fetch(&wide[0]).unwrap(), b"image");
}

#[test]
fn update_title_id_uses_its_base() {
    let dir = tempfile::tempdir().unwrap();
    let http = Fake::default();
    catalogue(dir.path(), &http, true);
    let mut source = TitledbSource::new(&http, dir.path());
    source.set_on(true);
    let base = ask(&source, QUEST, Media::Icon);
    assert_eq!(ask(&source, QUEST | 0x800, Media::Icon), base);
}

#[test]
fn off_catalogue_gives_no_candidate() {
    let dir = tempfile::tempdir().unwrap();
    let http = Fake::default();
    catalogue(dir.path(), &http, true);
    let source = TitledbSource::new(&http, dir.path());
    assert!(ask(&source, QUEST, Media::Icon).is_empty());
    // On without a catalogue: none, and no file is created.
    let empty = tempfile::tempdir().unwrap();
    let mut source = TitledbSource::new(&http, empty.path());
    source.set_on(true);
    assert!(ask(&source, QUEST, Media::Icon).is_empty());
    assert!(!empty.path().join(CATALOG_FILE).exists());
}
