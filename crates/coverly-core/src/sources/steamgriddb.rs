//! SteamGridDB (spec §6, D9, D35, M6-01): v2 API with the user's own
//! Bearer key. Covers only: `/search/autocomplete/{title}` → game ids,
//! `/grids/game/{id}` (static, portrait 600x900 then 342x482, nsfw/humor/
//! epilepsy off) → one candidate per grid with its votes. Answers are
//! hostile: parsed element by element, capped, image URLs only on
//! steamgriddb.com hosts. 401/403 = this source refuses the key (never a
//! pause); a 429 or going offline pauses like libretro.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::libretro::encode_segment;
use super::{
    clean_text, sort_candidates, ArtQuery, ArtSource, Candidate, ExtId, ExtIdKind, KeyCheck,
    MatchKind, SourceError, Votes,
};
use crate::cache::{now_unix, Cache};
use crate::credentials::Secret;
use crate::identify::names::{compatible, parse_name, score, ParsedName};
use crate::net::{host_of, plain_authority, Http, HttpRequest, NetError};
use crate::profiles::Media;
use crate::settings::{SgdbSettings, SgdbStyles};
use crate::systems::System;

pub const STEAMGRIDDB_BASE: &str = crate::net::hosts::STEAMGRIDDB_BASE;
pub const SOURCE_ID: &str = "steamgriddb";
pub const COVER_DIMENSIONS: [&str; 2] = ["600x900", "342x482"];
/// Wide covers (Steam's horizontal capsule), preferred first.
pub const WIDE_DIMENSIONS: [&str; 2] = ["920x430", "460x215"];
/// Square covers, preferred first.
pub const SQUARE_DIMENSIONS: [&str; 2] = ["1024x1024", "512x512"];
/// Icon sizes asked for (square, one number each), preferred first.
pub const ICON_DIMENSIONS: [&str; 3] = ["256", "512", "128"];
/// Score of an exact title that several games share (review, D35).
pub const AMBIGUOUS_SCORE: u8 = 85;
pub const SEARCH_TTL_SECS: i64 = 7 * 24 * 3600;
pub const GRIDS_TTL_SECS: i64 = 2 * 24 * 3600;
/// Logos and icons change less (art slots spec D24).
pub const STABLE_TTL_SECS: i64 = 7 * 24 * 3600;
pub const MAX_JSON_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
/// Animated originals have their own cap (art slots spec D3, D12).
pub const MAX_ANIMATED_BYTES: u64 = 24 * 1024 * 1024;
/// Pages a gallery may ask per type and game (4 × 50 = 200 images, D22).
pub const MAX_PAGES: u8 = 4;
/// Most games whose grids are taken for one ROM.
const MAX_GAMES: usize = 2;
/// Most search results kept (and cached) per term.
const MAX_SEARCH_RESULTS: usize = 20;
/// Most images kept (and cached) per page: a hostile answer with
/// thousands of entries never fills the cache.
pub const MAX_GRIDS: usize = 50;
const MAX_NAME_CHARS: usize = 200;
const MAX_STYLE_CHARS: usize = 32;
const MAX_AUTHOR_CHARS: usize = 64;
// Keys carry the base and the request path (with the filters), so a
// changed setting or server never reuses another answer. 3: games carry
// `verified` and `release_date`; assets-1: every family, with thumbnails
// and authors (art slots spec D24); assets-2: each image keeps its place
// in the answer (live check 2026-12-18: votes are always 0, so the API's
// order is the only popularity left).
const NS_SEARCH: &str = "sgdb-search-3";
const NS_ASSETS: &str = "sgdb-assets-2";
const NS_GAMES: &str = "sgdb-games-1";

/// A SteamGridDB asset family (an API endpoint).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SgdbFamily {
    Grids,
    Heroes,
    Logos,
    Icons,
}

impl SgdbFamily {
    /// The endpoint name.
    pub fn path(self) -> &'static str {
        match self {
            SgdbFamily::Grids => "grids",
            SgdbFamily::Heroes => "heroes",
            SgdbFamily::Logos => "logos",
            SgdbFamily::Icons => "icons",
        }
    }

    /// MIME types asked for and accepted (ICO is never: the image pipeline
    /// cannot decode it).
    pub fn mimes(self) -> &'static [&'static str] {
        match self {
            SgdbFamily::Grids | SgdbFamily::Heroes => &["image/png", "image/jpeg", "image/webp"],
            SgdbFamily::Logos => &["image/png", "image/webp"],
            SgdbFamily::Icons => &["image/png"],
        }
    }

    fn preferred(self, styles: &SgdbStyles) -> &[String] {
        match self {
            SgdbFamily::Grids => &styles.grids,
            SgdbFamily::Heroes => &styles.heroes,
            SgdbFamily::Logos => &styles.logos,
            SgdbFamily::Icons => &styles.icons,
        }
    }
}

/// What the asset endpoints are asked about: a SteamGridDB game, or a
/// game by its id on a platform (`/{family}/steam/{appid}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SgdbTarget {
    Game(u64),
    Platform { platform: &'static str, id: String },
}

#[derive(Clone, Debug)]
pub struct SgdbConfig {
    pub base: String,
    pub search_ttl_secs: i64,
    /// Grids and heroes.
    pub grids_ttl_secs: i64,
    /// Logos and icons.
    pub stable_ttl_secs: i64,
    pub nsfw: bool,
    pub humor: bool,
    pub epilepsy: bool,
    /// Also ask for animated images (a second request, `types=animated`).
    pub animated: bool,
    /// Preferred styles per family (D13): a ranking, never a filter.
    pub styles: SgdbStyles,
    /// The user's languages, preferred first (logos rank by them).
    pub languages: Vec<String>,
    pub max_pages: u8,
}

impl Default for SgdbConfig {
    fn default() -> Self {
        SgdbConfig {
            base: STEAMGRIDDB_BASE.into(),
            search_ttl_secs: SEARCH_TTL_SECS,
            grids_ttl_secs: GRIDS_TTL_SECS,
            stable_ttl_secs: STABLE_TTL_SECS,
            nsfw: false,
            humor: false,
            epilepsy: false,
            animated: false,
            styles: SgdbStyles::default(),
            languages: Vec::new(),
            max_pages: MAX_PAGES,
        }
    }
}

impl SgdbConfig {
    /// `self` with the Fuentes › SteamGridDB settings (D25).
    pub fn with_settings(mut self, s: &SgdbSettings) -> Self {
        self.nsfw = s.nsfw;
        self.humor = s.humor;
        self.epilepsy = s.epilepsy;
        self.animated = s.animated;
        self.styles = s.styles.clone();
        self
    }

    fn ttl_of(&self, family: SgdbFamily) -> i64 {
        match family {
            SgdbFamily::Grids | SgdbFamily::Heroes => self.grids_ttl_secs,
            SgdbFamily::Logos | SgdbFamily::Icons => self.stable_ttl_secs,
        }
    }
}

/// `/search/autocomplete/<term>` with the term as one encoded segment.
pub fn search_path(term: &str) -> String {
    format!("/search/autocomplete/{}", encode_segment(term))
}

/// `/games/<platform>/<id>`, or `/games/id/<id>` for a SteamGridDB id.
pub fn games_path(platform: &str, id: &str) -> String {
    format!("/games/{}/{}", encode_segment(platform), encode_segment(id))
}

/// The dimensions asked for `media` (empty: no filter).
fn dimensions_of(media: Media) -> &'static [&'static str] {
    match media {
        Media::Cover => &COVER_DIMENSIONS,
        Media::CoverWide => &WIDE_DIMENSIONS,
        Media::CoverSquare => &SQUARE_DIMENSIONS,
        Media::Icon => &ICON_DIMENSIONS,
        _ => &[],
    }
}

fn filter_value(on: bool) -> &'static str {
    // `true` would ask for flagged images only: «on» means both (D14).
    if on {
        "any"
    } else {
        "false"
    }
}

/// `/{family}/game/{id}?…` or `/{family}/{platform}/{id}?…` for `media`,
/// static images (or `animated`), the content filters, an optional
/// style and page. At the defaults the cover path is today's string.
#[allow(clippy::too_many_arguments)]
pub fn assets_path_typed(
    family: SgdbFamily,
    target: &SgdbTarget,
    media: Media,
    cfg: &SgdbConfig,
    page: u8,
    style: Option<&str>,
    animated: bool,
) -> String {
    let who = match target {
        SgdbTarget::Game(id) => format!("game/{id}"),
        SgdbTarget::Platform { platform, id } => {
            format!("{}/{}", encode_segment(platform), encode_segment(id))
        }
    };
    let mut q: Vec<String> = Vec::new();
    let dims = dimensions_of(media);
    if !dims.is_empty() {
        q.push(format!("dimensions={}", dims.join(",")));
    }
    if matches!(family, SgdbFamily::Logos | SgdbFamily::Icons) {
        q.push(format!("mimes={}", family.mimes().join(",")));
    }
    if let Some(st) = style {
        q.push(format!("styles={}", encode_segment(st)));
    }
    q.push(format!(
        "types={}",
        if animated { "animated" } else { "static" }
    ));
    q.push(format!("nsfw={}", filter_value(cfg.nsfw)));
    q.push(format!("humor={}", filter_value(cfg.humor)));
    q.push(format!("epilepsy={}", filter_value(cfg.epilepsy)));
    if page > 0 {
        q.push(format!("page={page}"));
    }
    format!("/{}/{who}?{}", family.path(), q.join("&"))
}

/// The static images path of [`assets_path_typed`].
pub fn assets_path(
    family: SgdbFamily,
    target: &SgdbTarget,
    media: Media,
    cfg: &SgdbConfig,
    page: u8,
    style: Option<&str>,
) -> String {
    assets_path_typed(family, target, media, cfg, page, style, false)
}

/// `/grids/game/<id>?…` for portrait static covers with the filters.
pub fn grids_path(game_id: u64, cfg: &SgdbConfig) -> String {
    assets_path(
        SgdbFamily::Grids,
        &SgdbTarget::Game(game_id),
        Media::Cover,
        cfg,
        0,
        None,
    )
}

/// One cheap authenticated request ("Test key" in Settings): `GET
/// {base}/search/autocomplete/mario`. A 2xx JSON answer with `"success":
/// true` → `Ok` (any other 2xx, such as a captive portal page, cannot
/// confirm the key → `Unavailable`), 401/403 → `Invalid`, a
/// rate limit → `RateLimited`, offline/timeout → `Offline`, anything else
/// → `Unavailable`; no key → `Missing` without any request. Never returns
/// or logs the key; a key that cannot be sent as a header is `Invalid`
/// without a request, like [`SteamGridDbSource`] does.
pub fn check_key(http: &dyn Http, base: &str, key: Option<&Secret>) -> KeyCheck {
    let key = match key {
        Some(k) if !k.expose().is_empty() => k,
        _ => return KeyCheck::Missing,
    };
    if !key.expose().chars().all(|c| c.is_ascii_graphic()) {
        return KeyCheck::Invalid;
    }
    let url = format!("{}{}", base.trim_end_matches('/'), search_path("mario"));
    let req = HttpRequest::get(url)
        .bearer(key.clone())
        .forbidden_passes()
        .max_bytes(MAX_JSON_BYTES);
    match http.get(&req) {
        Ok(r) if (200..300).contains(&r.status) => {
            let success = serde_json::from_slice::<Value>(&r.body)
                .ok()
                .and_then(|v| v.get("success").and_then(Value::as_bool));
            if success == Some(true) {
                KeyCheck::Ok
            } else {
                KeyCheck::Unavailable
            }
        }
        Ok(r) if r.status == 401 || r.status == 403 => KeyCheck::Invalid,
        Ok(_) => KeyCheck::Unavailable,
        Err(e) => KeyCheck::of_error(&SourceError::Net(e)),
    }
}

/// One search result (only what is used is kept, and cached).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Game {
    id: u64,
    name: String,
    #[serde(default)]
    verified: bool,
    /// Unix seconds, when the answer has it.
    #[serde(default)]
    release_date: Option<i64>,
}

impl Game {
    /// The release year (UTC), when known.
    fn year(&self) -> Option<i32> {
        self.release_date.map(year_of)
    }
}

/// The UTC year of a Unix time in seconds.
fn year_of(secs: i64) -> i32 {
    // Civil-from-days (Howard Hinnant), no time crate needed.
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    i32::try_from(y).unwrap_or(0)
}

/// A game as the gallery lists it («No es este juego»).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SgdbGame {
    pub id: u64,
    pub name: String,
    pub year: Option<i32>,
    pub verified: bool,
}

impl From<&Game> for SgdbGame {
    fn from(g: &Game) -> Self {
        SgdbGame {
            id: g.id,
            name: g.name.clone(),
            year: g.year(),
            verified: g.verified,
        }
    }
}

/// One image of any family (only what is used is kept, and cached).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Grid {
    id: u64,
    url: String,
    #[serde(default)]
    thumb: Option<String>,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    style: String,
    #[serde(default)]
    mime: String,
    #[serde(default)]
    language: Option<String>,
    /// The uploader's display name only (`author.name`, cleaned).
    #[serde(default, deserialize_with = "author_name")]
    author: Option<String>,
    #[serde(default)]
    nsfw: bool,
    #[serde(default)]
    humor: bool,
    #[serde(default)]
    epilepsy: bool,
    #[serde(default)]
    upvotes: Option<u32>,
    #[serde(default)]
    downvotes: Option<u32>,
    #[serde(default)]
    score: Option<i64>,
    /// Asked with `types=animated` (set by Coverly, not the API).
    #[serde(default)]
    animated: bool,
    /// Place in the API's answer (page × [`MAX_GRIDS`] + index; set by
    /// Coverly): the tie-break after votes, which the live API sends as 0.
    #[serde(default)]
    pos: u32,
}

/// `author` as the API sends it (`{ name, steam64, avatar }`) or as the
/// cache keeps it (the name): only a cleaned name is ever kept.
fn author_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let v = Value::deserialize(d)?;
    let name = match &v {
        Value::String(s) => Some(s.as_str()),
        Value::Object(o) => o.get("name").and_then(Value::as_str),
        _ => None,
    };
    Ok(name.and_then(|n| clean_text(n, MAX_AUTHOR_CHARS)))
}

impl Grid {
    /// The votes a candidate shows: none when the answer has no vote at
    /// all (live, 2026-12-18, every image says 0 up, 0 down, score 0), so
    /// the gallery never prints «0 votes» on every tile.
    fn shown_votes(&self) -> Option<Votes> {
        let v = self.votes();
        (v.up > 0 || v.down > 0).then_some(v)
    }

    /// Up/down votes; an answer with only a net `score` reads as that.
    fn votes(&self) -> Votes {
        match (self.upvotes, self.downvotes, self.score) {
            (None, None, Some(s)) => Votes {
                up: u32::try_from(s.max(0)).unwrap_or(u32::MAX),
                down: u32::try_from(s.saturating_neg().max(0)).unwrap_or(u32::MAX),
            },
            (up, down, _) => Votes {
                up: up.unwrap_or(0),
                down: down.unwrap_or(0),
            },
        }
    }

    /// Position of the image's size in the media's dimensions (others
    /// last).
    fn dimension_rank(&self, media: Media) -> usize {
        let dims = dimensions_of(media);
        let d = if media == Media::Icon {
            self.width.to_string()
        } else {
            format!("{}x{}", self.width, self.height)
        };
        dims.iter().position(|x| *x == d).unwrap_or(dims.len())
    }
}

/// Whitespace, control and bidi characters never belong in an image URL
/// that is shown, cached and fetched.
fn unsafe_url_char(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || ('\u{202A}'..='\u{202E}').contains(&c)
        || ('\u{2066}'..='\u{2069}').contains(&c)
        || matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}')
}

pub struct SteamGridDbSource<'a> {
    http: &'a dyn Http,
    cache: &'a Cache,
    key: Option<Secret>,
    cfg: SgdbConfig,
}

fn bad(detail: impl Into<String>) -> SourceError {
    SourceError::BadResponse {
        source: SOURCE_ID.into(),
        detail: detail.into(),
    }
}

impl<'a> SteamGridDbSource<'a> {
    pub fn new(
        http: &'a dyn Http,
        cache: &'a Cache,
        key: Option<Secret>,
        mut cfg: SgdbConfig,
    ) -> Self {
        cfg.base = cfg.base.trim_end_matches('/').to_string();
        SteamGridDbSource {
            http,
            cache,
            key,
            cfg,
        }
    }

    /// The user's languages, preferred first (logos rank by them).
    pub fn set_languages(&mut self, languages: &[String]) {
        self.cfg.languages = languages.to_vec();
    }

    /// The stored key, if it can be sent: an empty one is missing, and one
    /// with anything but visible ASCII (a pasted line break, a space) is
    /// refused here like the API would, never sent as a broken header.
    fn usable_key(&self) -> Result<Secret, SourceError> {
        let key = match &self.key {
            Some(k) if !k.expose().is_empty() => k.clone(),
            _ => {
                return Err(SourceError::MissingKey {
                    source: SOURCE_ID.into(),
                })
            }
        };
        if !key.expose().chars().all(|c| c.is_ascii_graphic()) {
            return Err(SourceError::Auth {
                source: SOURCE_ID.into(),
                status: 0,
            });
        }
        Ok(key)
    }

    /// The `data` list of an API answer; `None` for a 404.
    fn get_data(&self, path: &str) -> Result<Option<Vec<Value>>, SourceError> {
        let key = self.usable_key()?;
        let url = format!("{}{path}", self.cfg.base);
        let req = HttpRequest::get(url.clone())
            .bearer(key)
            .forbidden_passes()
            .max_bytes(MAX_JSON_BYTES);
        let resp = self.http.get(&req)?;
        match resp.status {
            200..=299 => {
                let v: Value = serde_json::from_slice(&resp.body).map_err(|_| bad("not JSON"))?;
                if v.get("success").and_then(Value::as_bool) != Some(true) {
                    return Err(bad("the answer is not a success"));
                }
                match v.get("data") {
                    Some(Value::Array(a)) => Ok(Some(a.clone())),
                    _ => Err(bad("no data list")),
                }
            }
            401 | 403 => Err(SourceError::Auth {
                source: SOURCE_ID.into(),
                status: resp.status,
            }),
            404 => Ok(None),
            status => Err(NetError::Status { status, url }.into()),
        }
    }

    /// A fresh cached value, if any (a stale or unreadable one is a miss).
    fn cached<T: serde::de::DeserializeOwned>(&self, ns: &str, key: &str, ttl: i64) -> Option<T> {
        match self.cache.get_json::<T>(ns, key) {
            Ok(Some(s)) if now_unix() - s.fetched_at < ttl => Some(s.value),
            _ => None,
        }
    }

    fn search(&self, term: &str) -> Result<Vec<Game>, SourceError> {
        let key = format!("{}{}", self.cfg.base, search_path(&term.to_lowercase()));
        if let Some(g) = self.cached(NS_SEARCH, &key, self.cfg.search_ttl_secs) {
            return Ok(g);
        }
        // A 404 is not remembered: only real answers are cached.
        let Some(data) = self.get_data(&search_path(term))? else {
            return Ok(Vec::new());
        };
        let games: Vec<Game> = data
            .into_iter()
            .filter_map(|v| serde_json::from_value::<Game>(v).ok())
            .filter_map(clean_game)
            .take(MAX_SEARCH_RESULTS)
            .collect();
        let _ = self.cache.put_json(NS_SEARCH, &key, &games, None);
        Ok(games)
    }

    /// The game behind a platform id (`/games/steam/<appid>`) or a
    /// SteamGridDB id (`/games/id/<id>`), cached 7 days; `None` when the
    /// API does not know it.
    fn lookup(&self, platform: &str, id: &str) -> Result<Option<Game>, SourceError> {
        let path = games_path(platform, id);
        let key = format!("{}{path}", self.cfg.base);
        if let Some(g) = self.cached::<Option<Game>>(NS_GAMES, &key, self.cfg.search_ttl_secs) {
            return Ok(g);
        }
        let key_ = self.usable_key()?;
        let url = format!("{}{path}", self.cfg.base);
        let req = HttpRequest::get(url.clone())
            .bearer(key_)
            .forbidden_passes()
            .max_bytes(MAX_JSON_BYTES);
        let resp = self.http.get(&req)?;
        let game = match resp.status {
            200..=299 => {
                let v: Value = serde_json::from_slice(&resp.body).map_err(|_| bad("not JSON"))?;
                if v.get("success").and_then(Value::as_bool) != Some(true) {
                    return Err(bad("the answer is not a success"));
                }
                v.get("data")
                    .cloned()
                    .and_then(|d| serde_json::from_value::<Game>(d).ok())
                    .and_then(clean_game)
            }
            401 | 403 => {
                return Err(SourceError::Auth {
                    source: SOURCE_ID.into(),
                    status: resp.status,
                })
            }
            404 => return Ok(None),
            status => return Err(NetError::Status { status, url }.into()),
        };
        let _ = self.cache.put_json(NS_GAMES, &key, &game, None);
        Ok(game)
    }

    /// One page of `family` images for `target`, static or animated,
    /// optionally one style only; cached per full path (every filter and
    /// the page are in it).
    #[allow(clippy::too_many_arguments)]
    fn assets(
        &self,
        family: SgdbFamily,
        target: &SgdbTarget,
        media: Media,
        page: u8,
        style: Option<&str>,
        animated: bool,
    ) -> Result<Vec<Grid>, SourceError> {
        let path = assets_path_typed(family, target, media, &self.cfg, page, style, animated);
        let key = format!("{}{path}", self.cfg.base);
        if let Some(g) = self.cached(NS_ASSETS, &key, self.cfg.ttl_of(family)) {
            return Ok(g);
        }
        let Some(data) = self.get_data(&path)? else {
            return Ok(Vec::new());
        };
        let first = u32::from(page) * (MAX_GRIDS as u32) * 4;
        let grids: Vec<Grid> = data
            .into_iter()
            .take(MAX_GRIDS * 4)
            .enumerate()
            .filter_map(|(i, v)| {
                serde_json::from_value::<Grid>(v).ok().map(|g| Grid {
                    animated,
                    pos: first + i as u32,
                    ..g
                })
            })
            .filter(|g| self.acceptable(family, g))
            .take(MAX_GRIDS)
            .collect();
        let _ = self.cache.put_json(NS_ASSETS, &key, &grids, None);
        Ok(grids)
    }

    /// Every image of one page, static then (when on) animated.
    fn page_assets(
        &self,
        family: SgdbFamily,
        target: &SgdbTarget,
        media: Media,
        page: u8,
        style: Option<&str>,
    ) -> Result<Vec<Grid>, SourceError> {
        let mut out = self.assets(family, target, media, page, style, false)?;
        if self.cfg.animated {
            out.extend(self.assets(family, target, media, page, style, true)?);
        }
        Ok(out)
    }

    /// Whether an image may be kept at all: its URL and thumbnail on the
    /// allowed hosts, its MIME type one of the family's.
    fn acceptable(&self, family: SgdbFamily, g: &Grid) -> bool {
        self.allowed_image_url(&g.url)
            && g.thumb.as_deref().is_none_or(|t| self.allowed_image_url(t))
            && family.mimes().contains(&g.mime.as_str())
    }

    /// A thumbnail the gallery can decode: on the allowed hosts and an
    /// image file. Animated images come with a `.webm` thumbnail (live,
    /// 2026-12-18), which is a video: dropped, so the original is used.
    fn image_thumb(&self, t: &str) -> bool {
        let path = t.split(['?', '#']).next().unwrap_or_default();
        let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
        self.allowed_image_url(t)
            && matches!(
                ext.as_deref(),
                Some("png" | "jpg" | "jpeg" | "webp" | "gif")
            )
    }

    /// Image URLs only on steamgriddb.com over HTTPS, under a registered
    /// endpoint prefix (`net::hosts`, so the client never refuses a kept
    /// candidate). A base that is not
    /// HTTPS can only be a loopback mock (the client refuses anything else),
    /// so only then are images on the base's own host accepted (tests).
    /// The authority must be a plain `host[:port]` ([`plain_authority`]):
    /// `evil.com\\.steamgriddb.com` would otherwise pass the suffix test.
    /// Whitespace, control or bidi characters anywhere drop the URL.
    fn allowed_image_url(&self, url: &str) -> bool {
        let host = host_of(url);
        let https = url.to_ascii_lowercase().starts_with("https://");
        let sgdb = host == "steamgriddb.com" || host.ends_with(".steamgriddb.com");
        let mock_base = !self.cfg.base.to_ascii_lowercase().starts_with("https://")
            && host == host_of(&self.cfg.base);
        plain_authority(url)
            && !host.is_empty()
            && !url.chars().any(unsafe_url_char)
            && ((https && sgdb && crate::net::hosts::allowed(url, &[])) || mock_base)
    }

    fn grid_candidate(
        &self,
        game: &Game,
        g: &Grid,
        media: Media,
        kind: MatchKind,
        score: u8,
    ) -> Option<Candidate> {
        let filtered = (g.nsfw && !self.cfg.nsfw)
            || (g.humor && !self.cfg.humor)
            || (g.epilepsy && !self.cfg.epilepsy);
        let family = media.sgdb_family()?;
        let image = family.mimes().contains(&g.mime.as_str());
        if filtered || !image || !self.allowed_image_url(&g.url) {
            return None;
        }
        let style = clean_text(&g.style, MAX_STYLE_CHARS);
        let origin = format!(
            "game {} · grid {} · {}x{} {}",
            game.id,
            g.id,
            g.width,
            g.height,
            style.as_deref().unwrap_or_default()
        );
        let language = g
            .language
            .as_deref()
            .filter(|l| l.len() == 2 && l.bytes().all(|b| b.is_ascii_alphabetic()))
            .map(str::to_ascii_lowercase);
        Some(Candidate {
            source: SOURCE_ID.into(),
            media,
            name: game.name.clone(),
            url: g.url.clone(),
            fallback_url: None,
            regions: Vec::new(),
            kind,
            score,
            votes: g.shown_votes(),
            consensus: 0,
            origin: Some(origin.trim_end().to_string()),
            thumb_url: g.thumb.clone().filter(|t| self.image_thumb(t)),
            style,
            size: (g.width > 0 && g.height > 0).then_some((g.width, g.height)),
            animated: g.animated,
            author: g.author.clone(),
            language,
            asset_id: Some(g.id),
        })
    }

    /// Images of one game in the slot's order (D11, D13): preferred
    /// styles first (in the user's order; others follow, never dropped),
    /// then net votes, the slot's preferred size, for logos the user's
    /// languages (then English, then untagged), static before animated,
    /// then the API's own order, then id.
    fn rank(&self, family: SgdbFamily, media: Media, grids: &mut [Grid]) {
        let prefs = family.preferred(&self.cfg.styles);
        let style_rank = |g: &Grid| {
            prefs
                .iter()
                .position(|p| p.eq_ignore_ascii_case(&g.style))
                .unwrap_or(prefs.len())
        };
        let mut langs: Vec<&str> = self.cfg.languages.iter().map(String::as_str).collect();
        if !langs.contains(&"en") {
            langs.push("en");
        }
        let lang_rank = |g: &Grid| {
            if family != SgdbFamily::Logos {
                return 0;
            }
            match g.language.as_deref() {
                Some(l) => langs
                    .iter()
                    .position(|x| x.eq_ignore_ascii_case(l))
                    .unwrap_or(langs.len() + 1),
                None => langs.len(),
            }
        };
        grids.sort_by(|a, b| {
            style_rank(a)
                .cmp(&style_rank(b))
                .then(b.votes().score().cmp(&a.votes().score()))
                .then(a.dimension_rank(media).cmp(&b.dimension_rank(media)))
                .then(lang_rank(a).cmp(&lang_rank(b)))
                .then(a.animated.cmp(&b.animated))
                .then(a.pos.cmp(&b.pos))
                .then(a.id.cmp(&b.id))
        });
    }

    /// The games to take images from, with how they matched: one exact
    /// title → title-exact; several → the tie-break of D11 (verified, the
    /// ROM's year, earliest release, lowest id) at [`AMBIGUOUS_SCORE`];
    /// none → the best fuzzy titles when fuzzy matching is on.
    fn matched_games(
        &self,
        wanted: &ParsedName,
        games: &[Game],
        q: &ArtQuery,
    ) -> Vec<(Game, MatchKind, u8)> {
        let parsed: Vec<(Game, ParsedName)> = games
            .iter()
            .map(|g| (g.clone(), parse_name(&g.name, false)))
            .collect();
        let mut exact: Vec<&Game> = parsed
            .iter()
            .filter(|(_, p)| p.key == wanted.key)
            .map(|(g, _)| g)
            .collect();
        match exact.len() {
            1 => vec![(exact[0].clone(), MatchKind::TitleExact, 95)],
            0 if q.fuzzy => {
                let mut scored: Vec<(u8, &Game)> = parsed
                    .iter()
                    .filter(|(_, p)| compatible(wanted, p))
                    .map(|(g, p)| (score(&wanted.key, &p.key), g))
                    .filter(|(s, _)| *s >= q.min_score)
                    .collect();
                scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
                scored
                    .into_iter()
                    .take(MAX_GAMES)
                    .map(|(s, g)| (g.clone(), MatchKind::Fuzzy, s.min(94)))
                    .collect()
            }
            0 => Vec::new(),
            _ => {
                let year = rom_year(q);
                tie_break(&mut exact, year);
                exact
                    .into_iter()
                    .take(MAX_GAMES)
                    .map(|g| (g.clone(), MatchKind::Fuzzy, AMBIGUOUS_SCORE))
                    .collect()
            }
        }
    }

    /// The game an exact id names, when the query has one this source can
    /// use: the user's SteamGridDB game, or a platform id (never `eshop`
    /// until its id kind is known, Q4).
    fn exact_game(&self, q: &ArtQuery) -> Result<Option<Game>, SourceError> {
        for e in q.ext_ids {
            match e.kind {
                ExtIdKind::SteamGridDb => {
                    if let Ok(id) = e.value.parse::<u64>() {
                        return Ok(Some(Game {
                            id,
                            name: q.canonical.unwrap_or(q.rom.title.as_str()).to_string(),
                            verified: false,
                            release_date: None,
                        }));
                    }
                }
                ExtIdKind::Eshop => {}
                kind => {
                    let Some(platform) = kind.platform() else {
                        continue;
                    };
                    if let Some(g) = self.lookup(platform, &e.value)? {
                        return Ok(Some(g));
                    }
                }
            }
        }
        Ok(None)
    }

    /// The games of `q`, with how they matched: the exact id when there is
    /// one, else the title search.
    fn games_of(&self, q: &ArtQuery) -> Result<Vec<(Game, MatchKind, u8)>, SourceError> {
        if let Some(g) = self.exact_game(q)? {
            return Ok(vec![(g, MatchKind::Canonical, 100)]);
        }
        if !q.by_name {
            return Ok(Vec::new());
        }
        let wanted = match q.canonical {
            Some(c) => parse_name(c, false),
            None => q.rom.clone(),
        };
        if wanted.key.is_empty() || wanted.title.trim().is_empty() {
            return Ok(Vec::new());
        }
        let games = self.search(wanted.title.trim())?;
        Ok(self.matched_games(&wanted, &games, q))
    }

    /// Candidates of one page of `game` for `media` (`page` 1–3 for «Load
    /// more»; past [`SgdbConfig::max_pages`] is refused), optionally one
    /// style only. Ranked like the first page.
    pub fn page(
        &self,
        game: u64,
        media: Media,
        page: u8,
        style: Option<&str>,
    ) -> Result<Vec<Candidate>, SourceError> {
        let Some(family) = media.sgdb_family() else {
            return Ok(Vec::new());
        };
        if page >= self.cfg.max_pages {
            return Err(bad("no more pages"));
        }
        let g = Game {
            id: game,
            name: String::new(),
            verified: false,
            release_date: None,
        };
        let mut grids = self.page_assets(family, &SgdbTarget::Game(game), media, page, style)?;
        self.rank(family, media, &mut grids);
        Ok(grids
            .iter()
            .filter_map(|x| self.grid_candidate(&g, x, media, MatchKind::Canonical, 100))
            .collect())
    }

    /// Games for a title (`sgdb_games`), in the tie-break order.
    pub fn games(&self, term: &str) -> Result<Vec<SgdbGame>, SourceError> {
        let term = term.trim();
        if term.is_empty() {
            return Ok(Vec::new());
        }
        let games = self.search(term)?;
        let mut refs: Vec<&Game> = games.iter().collect();
        tie_break(&mut refs, None);
        Ok(refs.into_iter().map(SgdbGame::from).collect())
    }

    /// The game behind an exact id (a typed Steam app id, a SteamGridDB
    /// id), looked up once and cached.
    pub fn resolve(&self, id: &ExtId) -> Result<Option<SgdbGame>, SourceError> {
        let game = match id.kind {
            ExtIdKind::SteamGridDb => self.lookup("id", &id.value)?,
            ExtIdKind::Eshop => None,
            kind => match kind.platform() {
                Some(p) => self.lookup(p, &id.value)?,
                None => None,
            },
        };
        Ok(game.as_ref().map(SgdbGame::from))
    }
}

/// The SteamGridDB game a candidate of this source came from (its
/// `origin` starts with `game <id>`).
pub fn game_of(c: &Candidate) -> Option<u64> {
    if c.source != SOURCE_ID {
        return None;
    }
    c.origin
        .as_deref()?
        .strip_prefix("game ")?
        .split(|ch: char| !ch.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// A search or lookup result with a clean name (dropped without one).
fn clean_game(g: Game) -> Option<Game> {
    Some(Game {
        name: clean_text(&g.name, MAX_NAME_CHARS)?,
        ..g
    })
}

/// The year the ROM's DAT name or file name carries (`Game (1994)`).
fn rom_year(q: &ArtQuery) -> Option<i32> {
    let year_in = |s: &str| {
        s.split(['(', ')', '[', ']', ',', ' '])
            .filter(|w| w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit()))
            .filter_map(|w| w.parse::<i32>().ok())
            .find(|y| (1950..=2100).contains(y))
    };
    q.canonical.and_then(year_in).or_else(|| year_in(q.stem))
}

/// D11 among exact-title games: verified first, then a release year equal
/// to the ROM's, then the earliest release (unknown last), then the lowest
/// id.
fn tie_break(games: &mut [&Game], year: Option<i32>) {
    games.sort_by(|a, b| {
        b.verified
            .cmp(&a.verified)
            .then_with(|| {
                let hit = |g: &Game| year.is_some() && g.year() == year;
                hit(b).cmp(&hit(a))
            })
            .then_with(|| match (a.release_date, b.release_date) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            })
            .then(a.id.cmp(&b.id))
    });
}

/// Whether SteamGridDB has `media` (it has every system: games are found
/// by title).
pub fn offers(_system: &System, media: Media) -> bool {
    media.sgdb_family().is_some()
}

impl ArtSource for SteamGridDbSource<'_> {
    fn offers(&self, system: &System, media: Media) -> bool {
        offers(system, media)
    }

    fn id(&self) -> &str {
        SOURCE_ID
    }

    fn candidates(&self, q: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        let Some(family) = q.media.sgdb_family() else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for (game, kind, score) in self.games_of(q)? {
            // Static only: a fill never picks an animated image, so asking
            // for them here would only spend the user's allowance. The
            // gallery asks for them through [`Self::page`].
            let mut grids =
                self.assets(family, &SgdbTarget::Game(game.id), q.media, 0, None, false)?;
            self.rank(family, q.media, &mut grids);
            out.extend(
                grids
                    .iter()
                    .filter_map(|g| self.grid_candidate(&game, g, q.media, kind, score))
                    .take(q.max_assets.max(1)),
            );
        }
        // Stable: images keep their rank inside one kind and score.
        sort_candidates(&mut out);
        Ok(out)
    }

    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }

    /// The image from the CDN, without the key.
    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>, SourceError> {
        if !self.allowed_image_url(&c.url) {
            return Err(SourceError::NotFound(c.url.clone()));
        }
        let cap = if c.animated {
            MAX_ANIMATED_BYTES
        } else {
            MAX_IMAGE_BYTES
        };
        let r = self
            .http
            .get(&HttpRequest::get(c.url.clone()).max_bytes(cap))?;
        if (200..300).contains(&r.status) && !r.body.is_empty() {
            Ok(r.body)
        } else {
            Err(SourceError::NotFound(c.url.clone()))
        }
    }
}
