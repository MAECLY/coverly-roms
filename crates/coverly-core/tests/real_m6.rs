//! Real SteamGridDB / ScreenScraper checks, run by hand once Miguel
//! provides credentials (never committed):
//!
//! ```text
//! COVERLY_SGDB_KEY=… cargo test -p coverly-core --test real_m6 -- --ignored --nocapture
//! COVERLY_SS_DEVID=… COVERLY_SS_DEVPASSWORD=… cargo test -p coverly-core --test real_m6 -- --ignored --nocapture
//! ```
//! Without them every test prints why it skipped and passes.

use coverly_core::cache::Cache;
use coverly_core::credentials::{DevCredentials, Secret, SourceKeys};
use coverly_core::identify::names::parse_name;
use coverly_core::net::{Http, HttpRequest};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::profiles::Media;
use coverly_core::sources::screenscraper::{ScreenScraperSource, SsConfig};
use coverly_core::sources::steamgriddb::{
    check_key, games_path, SgdbConfig, SteamGridDbSource, COVER_DIMENSIONS, ICON_DIMENSIONS,
    SQUARE_DIMENSIONS, STEAMGRIDDB_BASE, WIDE_DIMENSIONS,
};
use coverly_core::sources::{ArtQuery, ArtSource, ExtId, ExtIdKind, KeyCheck};
use coverly_core::systems::SystemDb;

fn http() -> PoliteHttp<UreqHttp> {
    let net = NetConfig::default();
    PoliteHttp::new(UreqHttp::new(&net), &net)
}

#[test]
#[ignore = "real SteamGridDB; needs COVERLY_SGDB_KEY"]
fn real_m6_steamgriddb_key_finds_voted_covers() {
    let keys = SourceKeys::from_env(|n| std::env::var(n).ok());
    let Some(key) = keys.steamgriddb else {
        eprintln!("skipped: COVERLY_SGDB_KEY is not set");
        return;
    };
    let http = http();
    assert_eq!(check_key(&http, STEAMGRIDDB_BASE, Some(&key)), KeyCheck::Ok);
    assert_eq!(
        check_key(
            &http,
            STEAMGRIDDB_BASE,
            Some(&Secret::new("definitely-not-a-key"))
        ),
        KeyCheck::Invalid
    );
    let cache = Cache::in_memory().unwrap();
    let src = SteamGridDbSource::new(&http, &cache, Some(key), SgdbConfig::default());
    let db = SystemDb::builtin();
    for (system, title) in [
        ("snes", "Super Mario World (USA)"),
        ("gba", "Golden Sun (USA, Europe)"),
        ("psx", "Crash Bandicoot (USA)"),
    ] {
        let rom = parse_name(title, false);
        let c = src
            .candidates(&ArtQuery {
                system: db.get(system).unwrap(),
                media: Media::Cover,
                canonical: None,
                rom: &rom,
                stem: title,
                by_name: true,
                fuzzy: true,
                min_score: 65,
                max_candidates: 5,
                hash: None,
                size: 0,
                file_name: title,
                rom_path: None,
                ext_ids: &[],
                ids: None,
                max_assets: 5,
                bezel: Default::default(),
            })
            .unwrap();
        eprintln!(
            "{title}: {} covers, best {:?} {:?}",
            c.len(),
            c.first().and_then(|c| c.votes),
            c.first().and_then(|c| c.origin.clone())
        );
        if let Some(first) = c.first() {
            // Live since at least 2026-12-18 every image has 0 votes,
            // which reads as «no votes» (`votes: None`).
            assert!(first.url.starts_with("https://"));
            assert!(!src.fetch(first).unwrap().is_empty());
        }
    }
}

#[test]
#[ignore = "real ScreenScraper; needs a build with COVERLY_SS_DEVID/COVERLY_SS_DEVPASSWORD"]
fn real_m6_screenscraper_dev_credentials_find_box_art() {
    let Some(dev) = DevCredentials::from_build() else {
        eprintln!("skipped: this build has no ScreenScraper dev credentials");
        return;
    };
    let keys = SourceKeys::from_env(|n| std::env::var(n).ok());
    let http = http();
    let cache = Cache::in_memory().unwrap();
    let src = ScreenScraperSource::new(
        &http,
        &cache,
        dev,
        keys.screenscraper_user,
        SsConfig::default(),
    );
    let db = SystemDb::builtin();
    let stem = "Sonic The Hedgehog (USA, Europe)";
    let rom = parse_name(stem, false);
    let c = src
        .candidates(&ArtQuery {
            system: db.get("megadrive").unwrap(),
            media: Media::Cover,
            canonical: None,
            rom: &rom,
            stem,
            by_name: true,
            fuzzy: true,
            min_score: 65,
            max_candidates: 5,
            hash: None,
            size: 0,
            file_name: "Sonic The Hedgehog (USA, Europe).md",
            rom_path: None,
            ext_ids: &[],
            ids: None,
            max_assets: 5,
            bezel: Default::default(),
        })
        .unwrap();
    eprintln!("{} covers; threads {}", c.len(), src.threads());
    assert!(!c.is_empty());
    assert!(c.iter().all(|c| !c.url.contains("devpassword")));
}

#[test]
#[ignore = "real SteamGridDB; needs COVERLY_SGDB_KEY"]
fn every_family_has_variants() {
    // Art slots spec §4.1: one request per family for three known games;
    // prints counts and styles only, never the key.
    let keys = SourceKeys::from_env(|n| std::env::var(n).ok());
    let Some(key) = keys.steamgriddb else {
        eprintln!("skipped: COVERLY_SGDB_KEY is not set");
        return;
    };
    let http = http();
    let cache = Cache::in_memory().unwrap();
    let mut cfg = SgdbConfig::default();
    cfg.styles.logos.clear();
    let src = SteamGridDbSource::new(&http, &cache, Some(key), cfg);
    let db = SystemDb::builtin();
    for (system, title) in [
        ("snes", "Super Mario World (USA)"),
        ("gba", "Golden Sun (USA, Europe)"),
        ("psx", "Crash Bandicoot (USA)"),
    ] {
        let rom = parse_name(title, false);
        for media in [
            Media::CoverWide,
            Media::CoverSquare,
            Media::Background,
            Media::Logo,
            Media::Icon,
        ] {
            let c = src
                .candidates(&ArtQuery {
                    system: db.get(system).unwrap(),
                    media,
                    canonical: None,
                    rom: &rom,
                    stem: title,
                    by_name: true,
                    fuzzy: true,
                    min_score: 65,
                    max_candidates: 5,
                    hash: None,
                    size: 0,
                    file_name: title,
                    rom_path: None,
                    ext_ids: &[],
                    ids: None,
                    max_assets: 50,
                    bezel: Default::default(),
                })
                .unwrap();
            let styles: std::collections::BTreeSet<&str> =
                c.iter().filter_map(|c| c.style.as_deref()).collect();
            eprintln!("{title} {media:?}: {} images, styles {styles:?}", c.len());
            assert!(c
                .iter()
                .all(|c| c.media == media && c.url.starts_with("https://")));
        }
    }
}

/// Super Mario World on SteamGridDB (checked live on 2026-12-18).
const SMW: u64 = 36886;

fn live_key() -> Option<Secret> {
    let key = SourceKeys::from_env(|n| std::env::var(n).ok()).steamgriddb;
    if key.is_none() {
        eprintln!("skipped: COVERLY_SGDB_KEY is not set");
    }
    key
}

#[test]
#[ignore = "real SteamGridDB; needs COVERLY_SGDB_KEY"]
fn live_every_type_size_style_and_filter() {
    // Art follow-ups item 1: one page per type of one game, then one
    // request each for a style, animated images and the content filters
    // (about ten requests). Prints counts only, never the key.
    let Some(key) = live_key() else { return };
    let http = http();
    let cache = Cache::in_memory().unwrap();
    let src = SteamGridDbSource::new(&http, &cache, Some(key.clone()), SgdbConfig::default());
    for (media, dims) in [
        (Media::Cover, &COVER_DIMENSIONS[..]),
        (Media::CoverWide, &WIDE_DIMENSIONS[..]),
        (Media::CoverSquare, &SQUARE_DIMENSIONS[..]),
        (Media::Background, &[][..]),
        (Media::Logo, &[][..]),
        (Media::Icon, &ICON_DIMENSIONS[..]),
    ] {
        let c = src.page(SMW, media, 0, None).unwrap();
        let voted = c.iter().filter(|c| c.votes.is_some()).count();
        eprintln!("{media:?}: {} images, {voted} with votes", c.len());
        assert!(!c.is_empty(), "{media:?}");
        for x in &c {
            assert!(x.url.starts_with("https://cdn2.steamgriddb.com/"));
            let (w, h) = x.size.expect("live answers carry the size");
            let shown = if media == Media::Icon {
                w.to_string()
            } else {
                format!("{w}x{h}")
            };
            assert!(dims.is_empty() || dims.contains(&shown.as_str()), "{shown}");
            if media == Media::Background {
                // Heroes are 1920x620, 3840x1240 or 1600x650 (about 3:1).
                assert!(w > h * 2, "{w}x{h}");
            }
            assert!(!x.animated && x.thumb_url.is_some());
        }
    }
    // A style asked as a filter (the gallery's chip) returns only it.
    let material = src
        .page(SMW, Media::Background, 0, Some("material"))
        .unwrap();
    eprintln!("Background material: {}", material.len());
    assert!(material
        .iter()
        .all(|c| c.style.as_deref() == Some("material")));
    // Animated: originals are WebP or APNG; their thumbnails are videos
    // (`.webm`), never used.
    let anim_cfg = SgdbConfig {
        animated: true,
        ..SgdbConfig::default()
    };
    let anim_src = SteamGridDbSource::new(&http, &cache, Some(key.clone()), anim_cfg);
    let anim: Vec<_> = anim_src
        .page(SMW, Media::Cover, 0, None)
        .unwrap()
        .into_iter()
        .filter(|c| c.animated)
        .collect();
    eprintln!("Cover animated: {}", anim.len());
    assert!(!anim.is_empty());
    assert!(anim.iter().all(|c| c.thumb_url.is_none()));
    // nsfw/humor/epilepsy `any` is accepted (more or as many images).
    let any_cfg = SgdbConfig {
        nsfw: true,
        humor: true,
        epilepsy: true,
        ..SgdbConfig::default()
    };
    let any_src = SteamGridDbSource::new(&http, &cache, Some(key), any_cfg);
    let any = any_src.page(SMW, Media::Cover, 0, None).unwrap();
    eprintln!("Cover with nsfw/humor/epilepsy any: {}", any.len());
    assert!(!any.is_empty());
}

#[test]
#[ignore = "real SteamGridDB; needs COVERLY_SGDB_KEY"]
fn live_search_tie_break_fields_and_platform_ids() {
    let Some(key) = live_key() else { return };
    let http = http();
    let cache = Cache::in_memory().unwrap();
    let src = SteamGridDbSource::new(&http, &cache, Some(key.clone()), SgdbConfig::default());
    // Search by name: `verified` and `release_date` come with the games.
    let games = src.games("Super Mario World").unwrap();
    eprintln!("search: {} games", games.len());
    let smw = games.iter().find(|g| g.id == SMW).expect("found by name");
    assert!(smw.verified);
    assert_eq!(smw.year, Some(1990));
    // By platform id: Steam app 220 is Half-Life 2.
    let hl2 = src
        .resolve(&ExtId {
            kind: ExtIdKind::Steam,
            value: "220".into(),
        })
        .unwrap()
        .expect("steam/220 is known");
    eprintln!("steam/220 → game {} {}", hl2.id, hl2.name);
    assert_eq!(hl2.name, "Half-Life 2");
    assert!(!src.page(hl2.id, Media::Logo, 0, None).unwrap().is_empty());
    // eShop: the platform is in the API's enum and in games' `types`, but
    // no id format is documented and neither a Switch title id nor an
    // nsuId resolves, so Coverly never sends it (spec §4.1).
    let url = format!(
        "{STEAMGRIDDB_BASE}{}",
        games_path("eshop", "01007EF00011E000")
    );
    let r = http
        .get(
            &HttpRequest::get(url)
                .bearer(key)
                .forbidden_passes()
                .max_bytes(64 * 1024),
        )
        .unwrap();
    eprintln!("eshop/<title id>: HTTP {}", r.status);
    assert_eq!(r.status, 404);
    assert_eq!(
        src.resolve(&ExtId {
            kind: ExtIdKind::Eshop,
            value: "01007EF00011E000".into(),
        })
        .unwrap(),
        None
    );
}
