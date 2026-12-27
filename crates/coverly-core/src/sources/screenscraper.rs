//! ScreenScraper (M6-02, v1.1; research screenscraper-api.md, D36).
//! Hidden unless the build carries developer credentials. Candidate URLs
//! are built here without credentials; `fetch` appends them, so no secret
//! reaches the cache, a plan, a journal or the webview. Its own throttle:
//! ≥ 1.2 s between request starts, 1 thread until `ssuser.maxthreads`
//! says more (clamped 1–6). The daily quota (430/431, or `requeststoday ≥
//! maxrequestsperday`) stops this source for the run, never pauses it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    clean_text, sort_candidates, ArtQuery, ArtSource, Candidate, ExtIdKind, FetchHint, KeyCheck,
    MatchKind, SourceError,
};
use crate::cache::{now_unix, Cache};
use crate::credentials::{DevCredentials, UserCredentials};
use crate::identify::hash::HashOutcome;
use crate::identify::names::{parse_name, Region};
use crate::integrations::SsQuota;
use crate::net::{Http, HttpRequest, HttpResponse, Limiter, NetError};
use crate::profiles::{BezelRatio, ImageFormat, Media};
use crate::systems::{Family, System};

pub const SCREENSCRAPER_BASE: &str = crate::net::hosts::SCREENSCRAPER_BASE;
pub const SOURCE_ID: &str = "screenscraper";
pub const SOFTNAME: &str = concat!("CoverlyROMs-", env!("CARGO_PKG_VERSION"));
pub const MIN_INTERVAL: Duration = Duration::from_millis(1200);
pub const GAME_TTL_SECS: i64 = 7 * 24 * 3600;
const MAX_JSON_BYTES: u64 = 4 * 1024 * 1024;
/// How long a search may take. The service is slow when it is busy: on
/// 2026-12-26 it took 24 s for a game and 39 s for a search by title, over
/// the 30 s of the settings. The images come at once and keep those.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(90);
/// The endpoints that wait [`SEARCH_TIMEOUT`].
const SEARCHES: [&str; 2] = ["/jeuInfos.php", "/jeuRecherche.php"];
const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 200;
const MAX_THREADS: u64 = 6;
/// Unanswered questions left for the day from which only exact ones are
/// sent (spec §5.3).
const ERRORS_KEPT: u64 = 5;
// Keys carry the base, the system and the request parameters (never a
// credential), so another server or ROM never reuses an answer.
// 3: the game keeps backs, spines, supports, marquees and bezels (block
// 3.1, tanda 2).
const NS_GAME: &str = "ss-game-3";
/// The `gameid` an exact answer gave, by the ROM's hash or serial: the
/// next question goes straight to the game.
const NS_GAMEID: &str = "ss-gameid-1";
const GAMEID_TTL_SECS: i64 = 30 * 24 * 3600;
/// Game sheets (tanda B B9): a namespace of their own, so art answers
/// cached before them need no migration.
const NS_SHEET: &str = "ss-sheet";
const MEDIA_TYPES: [&str; 17] = [
    "box-2D",
    "flyer",
    "ss",
    "sstitle",
    "wheel-hd",
    "wheel",
    "fanart",
    "steamgrid",
    "box-2D-back",
    "box-2D-side",
    "box-3D",
    "support-texture",
    "support-2D",
    "marquee",
    "screenmarquee",
    "bezel-16-9",
    "bezel-4-3",
];
/// Bodies `mediaJeu.php` sends instead of an image.
const NO_IMAGE_BODIES: [&[u8]; 4] = [b"NOMEDIA", b"CRCOK", b"MD5OK", b"SHA1OK"];
/// Query values: everything but unreserved characters is percent-encoded.
pub const QUERY_VALUE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

#[derive(Clone, Debug)]
pub struct SsConfig {
    pub base: String,
    pub min_interval: Duration,
    pub ttl_secs: i64,
}

impl Default for SsConfig {
    fn default() -> Self {
        SsConfig {
            base: SCREENSCRAPER_BASE.into(),
            min_interval: MIN_INTERVAL,
            ttl_secs: GAME_TTL_SECS,
        }
    }
}

/// The ScreenScraper media type for a Coverly media: arcade covers, and
/// those of the arcade family (Type X), are flyers. `None` for a media
/// ScreenScraper is not asked for (no request is made).
pub fn media_type(media: Media, arcade: bool) -> Option<&'static str> {
    media_types(media, arcade, BezelRatio::default())
        .first()
        .copied()
}

/// Every ScreenScraper media type for a Coverly media, preferred first:
/// the first one the game has is used (a logo is `wheel-hd`, else
/// `wheel`). Empty when ScreenScraper is not asked for it.
pub fn media_types(media: Media, arcade: bool, bezel: BezelRatio) -> &'static [&'static str] {
    match media {
        Media::Cover if arcade => &["flyer"],
        Media::Cover => &["box-2D"],
        Media::Screenshot => &["ss"],
        Media::Title => &["sstitle"],
        Media::Logo => &["wheel-hd", "wheel"],
        Media::Background => &["fanart"],
        Media::CoverWide => &["steamgrid"],
        Media::BoxBack => &["box-2D-back"],
        Media::BoxSpine => &["box-2D-side"],
        Media::Box3d => &["box-3D"],
        Media::Physical => &["support-texture", "support-2D"],
        Media::Marquee if arcade => &["marquee", "screenmarquee"],
        Media::Bezel => match bezel {
            BezelRatio::R16x9 => &["bezel-16-9"],
            BezelRatio::R4x3 => &["bezel-4-3"],
        },
        _ => &[],
    }
}

/// [`media_types`] for `system`. Arcade-family systems that are not
/// `arcade` (Type X) keep their covers as flyers too (spec
/// 2026-10-26-pc-arcade P11).
fn types_of(system: &System, media: Media, bezel: BezelRatio) -> &'static [&'static str] {
    let arcade = system.arcade || system.family == Family::Arcade;
    media_types(media, arcade, bezel)
}

/// Whether ScreenScraper has `media` for `system`, also in a build that
/// cannot ask it.
pub fn offers(system: &System, media: Media) -> bool {
    system.screenscraper.is_some() && !types_of(system, media, BezelRatio::default()).is_empty()
}

/// ScreenScraper's region codes, which release dates also use.
const REGION_CODES: &[(&str, Region)] = &[
    ("wor", Region::World),
    ("us", Region::Usa),
    ("eu", Region::Europe),
    ("jp", Region::Japan),
    ("asi", Region::Asia),
    ("au", Region::Australia),
    ("br", Region::Brazil),
    ("ca", Region::Canada),
    ("cn", Region::China),
    ("fr", Region::France),
    ("de", Region::Germany),
    ("it", Region::Italy),
    ("kr", Region::Korea),
    ("nl", Region::Netherlands),
    ("ru", Region::Russia),
    ("sp", Region::Spain),
    ("se", Region::Sweden),
    ("tw", Region::Taiwan),
    ("uk", Region::UnitedKingdom),
];

/// A ScreenScraper region code as a Coverly region (`None` = unknown).
pub fn ss_region(code: &str) -> Option<Region> {
    REGION_CODES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, r)| *r)
}

/// The code of a region, when it has one.
pub fn region_code(region: Region) -> Option<&'static str> {
    REGION_CODES
        .iter()
        .find(|(_, r)| *r == region)
        .map(|(c, _)| *c)
}

fn enc(v: &str) -> String {
    utf8_percent_encode(v, QUERY_VALUE).to_string()
}

/// The parameters of a request that say who asks.
const PRIVATE_PARAMS: [&str; 4] = ["devid", "devpassword", "ssid", "sspassword"];

/// `url` without the credentials: what tells one question from another
/// stays, and can be shown.
fn public_url(url: &str) -> String {
    let (page, query) = url.split_once('?').unwrap_or((url, ""));
    let asked: Vec<&str> = query
        .split('&')
        .filter(|p| {
            let name = p.split('=').next().unwrap_or_default();
            !name.is_empty() && !PRIVATE_PARAMS.contains(&name)
        })
        .collect();
    if asked.is_empty() {
        page.to_string()
    } else {
        format!("{page}?{}", asked.join("&"))
    }
}

fn bad(detail: impl Into<String>) -> SourceError {
    SourceError::BadResponse {
        source: SOURCE_ID.into(),
        detail: detail.into(),
    }
}

/// One game as kept (and cached): only what is used.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SsGame {
    id: String,
    /// (region, text)
    names: Vec<(String, String)>,
    /// (type, region); the region is empty for media ScreenScraper lists
    /// without one (fanart, video, steamgrid...).
    medias: Vec<(String, String)>,
    /// The game's `systeme.id` (absent in answers cached before it was kept).
    #[serde(default)]
    system: Option<u32>,
    /// Upper-case CRCs of the ROMs the answer says it matched (`rom`,
    /// `roms`); empty when it names none.
    #[serde(default)]
    rom_crcs: Vec<String>,
}

impl SsGame {
    /// One display name per game: `wor`, else `us`, else the first.
    fn name(&self) -> Option<&str> {
        ["wor", "us"]
            .iter()
            .find_map(|r| self.names.iter().find(|(nr, _)| nr == r))
            .or_else(|| self.names.first())
            .map(|(_, t)| t.as_str())
    }
}

/// A string or a number as text (the API sends numbers as strings).
fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn num(v: &Value) -> Option<u64> {
    text(v)?.trim().parse().ok()
}

fn region_ok(r: &str) -> bool {
    (2..=3).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_lowercase())
}

/// A game object, hostile-safe: digits-only id (≤ 12), region codes of
/// 2–3 lowercase letters (or none: a media without `region`, or with an
/// empty one, is kept with an empty region), known media types of parent
/// `jeu` only, no duplicates.
fn parse_game(v: &Value) -> Option<SsGame> {
    let id = text(v.get("id")?)?;
    if id.is_empty() || id.len() > 12 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let names = v
        .get("noms")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let region = text(n.get("region")?)?;
            let name = clean_text(&text(n.get("text")?)?, MAX_NAME_CHARS)?;
            region_ok(&region).then_some((region, name))
        })
        .collect();
    let mut medias: Vec<(String, String)> = Vec::new();
    for m in v
        .get("medias")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let field = |k: &str| m.get(k).and_then(text);
        let (Some(t), Some(p)) = (field("type"), field("parent")) else {
            continue;
        };
        let entry = (t, field("region").unwrap_or_default());
        if p == "jeu"
            && MEDIA_TYPES.contains(&entry.0.as_str())
            && (entry.1.is_empty() || region_ok(&entry.1))
            && !medias.contains(&entry)
        {
            medias.push(entry);
        }
    }
    let system = v
        .get("systeme")
        .and_then(|s| s.get("id"))
        .and_then(num)
        .and_then(|n| u32::try_from(n).ok());
    let mut rom_crcs: Vec<String> = Vec::new();
    let roms = v.get("rom").into_iter().chain(
        v.get("roms")
            .and_then(Value::as_array)
            .into_iter()
            .flatten(),
    );
    for r in roms.take(MAX_ROM_CRCS) {
        let Some(crc) = r.get("romcrc").and_then(text) else {
            continue;
        };
        let crc = crc.trim().to_ascii_uppercase();
        if crc.len() == 8 && crc.bytes().all(|b| b.is_ascii_hexdigit()) && !rom_crcs.contains(&crc)
        {
            rom_crcs.push(crc);
        }
    }
    Some(SsGame {
        id,
        names,
        medias,
        system,
        rom_crcs,
    })
}

/// Most items kept from one list of a sheet answer.
const MAX_SHEET_ITEMS: usize = 32;

/// The text fields of a `jeuInfos.php` game (tanda B B9), cleaned and
/// bounded. Read leniently: every field optional.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SsSheet {
    pub game_id: String,
    /// (region, name)
    pub names: Vec<(String, String)>,
    /// (language, text)
    pub synopsis: Vec<(String, String)>,
    pub publisher: Option<String>,
    pub developer: Option<String>,
    pub players: Option<(u8, u8)>,
    /// 0–100 (the API's 0–20 × 5).
    pub note: Option<u8>,
    /// (region, date as sent)
    pub dates: Vec<(String, String)>,
    /// (language, genre)
    pub genres: Vec<(String, String)>,
    /// (name, number)
    pub series: Option<(String, Option<String>)>,
    /// (organisation lower case, rating)
    pub classifications: Vec<(String, String)>,
    /// ScreenScraper region codes of the matched ROM.
    pub regions: Vec<String>,
    /// Language codes of the matched ROM.
    pub languages: Vec<String>,
    /// System of the answer, and the ROM CRCs it names.
    #[serde(default)]
    pub system: Option<u32>,
    #[serde(default)]
    pub rom_crcs: Vec<String>,
    /// Variant labels from the matched ROM's flags and the game's
    /// `notgame` mark (tanda C C5): `beta`, `demo`, `prototype`,
    /// `translation`, `hack`, `unlicensed`, `not-game`. Answers cached by
    /// older builds read as «no flags».
    #[serde(default)]
    pub variants: Vec<String>,
}

/// A flag of the API: `"1"`, `1`, `"true"` or `true` is set; anything else
/// (`"0"`, missing, garbage) is not.
fn flag(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_u64() == Some(1),
        Some(Value::String(s)) => matches!(s.trim(), "1" | "true"),
        _ => false,
    }
}

/// The variant labels of a `jeuInfos.php` game: the ROM flags `beta`,
/// `demo`, `proto`, `trad`, `hack`, `unl` and the game's `notgame`.
fn sheet_variants(v: &Value) -> Vec<String> {
    let rom = v.get("rom");
    let mut out: Vec<String> = [
        ("beta", "beta"),
        ("demo", "demo"),
        ("proto", "prototype"),
        ("trad", "translation"),
        ("hack", "hack"),
        ("unl", "unlicensed"),
    ]
    .into_iter()
    .filter(|(k, _)| flag(rom.and_then(|r| r.get(*k))))
    .map(|(_, label)| label.to_string())
    .collect();
    if flag(v.get("notgame")) {
        out.push("not-game".to_string());
    }
    out
}

/// An array, or one object taken as a one-item list.
fn items(v: Option<&Value>) -> Vec<&Value> {
    match v {
        Some(Value::Array(a)) => a.iter().take(MAX_SHEET_ITEMS).collect(),
        Some(o @ Value::Object(_)) => vec![o],
        _ => Vec::new(),
    }
}

/// A `{text}` object, a plain string or a number, cleaned.
fn text_of(v: Option<&Value>, max: usize) -> Option<String> {
    let v = v?;
    let raw = match v {
        Value::Object(_) => text(v.get("text")?)?,
        other => text(other)?,
    };
    clean_text(&raw, max)
}

/// `(langue, text)` pairs of a list of `{langue, text}`.
fn by_lang(v: Option<&Value>, max: usize) -> Vec<(String, String)> {
    items(v)
        .into_iter()
        .filter_map(|n| {
            let lang = text(n.get("langue")?)?;
            let t = clean_text(&text(n.get("text")?)?, max)?;
            region_ok(&lang).then_some((lang, t))
        })
        .collect()
}

/// `"1-4"`, `"2"`, `"1 - 4"` → (1, 4); anything outside 1..=64 → None.
fn players_of(raw: &str) -> Option<(u8, u8)> {
    let mut parts = raw.split('-').map(str::trim);
    let min: u8 = parts.next()?.parse().ok()?;
    let max: u8 = match parts.next() {
        Some(p) => p.parse().ok()?,
        None => min,
    };
    (parts.next().is_none() && min >= 1 && min <= max && max <= 64).then_some((min, max))
}

/// The sheet of a `jeu` object; `None` when it has no valid id.
pub fn parse_sheet(v: &Value) -> Option<SsSheet> {
    let game = parse_game(v)?;
    let mut sheet = SsSheet {
        game_id: game.id,
        names: game.names,
        system: game.system,
        rom_crcs: game.rom_crcs,
        ..SsSheet::default()
    };
    sheet.synopsis = by_lang(v.get("synopsis"), crate::metadata::fields::MAX_DESCRIPTION);
    sheet.publisher = text_of(v.get("editeur"), 128);
    sheet.developer = text_of(v.get("developpeur"), 128);
    sheet.players = text_of(v.get("joueurs"), 16)
        .as_deref()
        .and_then(players_of);
    sheet.note = text_of(v.get("note"), 4)
        .and_then(|n| n.parse::<u8>().ok())
        .filter(|n| *n <= 20)
        .map(|n| n * 5);
    sheet.dates = items(v.get("dates"))
        .into_iter()
        .filter_map(|d| {
            let region = text(d.get("region")?)?;
            let date = clean_text(&text(d.get("text")?)?, 10)?;
            region_ok(&region).then_some((region, date))
        })
        .collect();
    sheet.genres = items(v.get("genres"))
        .into_iter()
        .flat_map(|g| by_lang(g.get("noms"), 64))
        .take(MAX_SHEET_ITEMS)
        .collect();
    sheet.series = items(v.get("familles"))
        .into_iter()
        .find_map(|f| {
            let names = by_lang(f.get("noms"), 128);
            names
                .iter()
                .find(|(l, _)| l == "en")
                .or_else(|| names.first())
                .map(|(_, n)| n.clone())
        })
        .map(|n| (n, None));
    sheet.classifications = items(v.get("classifications"))
        .into_iter()
        .filter_map(|c| {
            let org = text(c.get("type")?)?.trim().to_ascii_lowercase();
            let rating = clean_text(&text(c.get("text")?)?, 16)?;
            crate::metadata::AGE_RATING_ORGS
                .contains(&org.as_str())
                .then_some((org, rating))
        })
        .collect();
    let rom = v.get("rom");
    let codes = |key: &str| -> Vec<String> {
        rom.and_then(|r| r.get(key))
            .and_then(text)
            .map(|s| {
                s.split(',')
                    .map(|c| c.trim().to_ascii_lowercase())
                    .filter(|c| region_ok(c))
                    .take(MAX_SHEET_ITEMS)
                    .collect()
            })
            .unwrap_or_default()
    };
    sheet.regions = codes("romregions");
    sheet.languages = codes("romlangues");
    sheet.variants = sheet_variants(v);
    Some(sheet)
}

impl SsSheet {
    /// The sheet rows (source `screenscraper`) and the ids it gives. The
    /// name is the one of the first of `regions` that has one. Values that
    /// do not fit their field are dropped.
    pub fn rows(
        &self,
        now: i64,
        regions: &[String],
    ) -> (
        Vec<crate::metadata::FieldRow>,
        Vec<(crate::metadata::GameIdKind, String)>,
    ) {
        use crate::metadata::{validate, FieldId, FieldRow, FieldValue, PartialDate, SourceId};
        let mut out = Vec::new();
        let mut push = |field: FieldId, q: &str, v: Option<FieldValue>| {
            if let Some(v) = v.and_then(|v| validate(field, q, v).ok()) {
                if !out
                    .iter()
                    .any(|r: &FieldRow| r.field == field && r.qualifier == q)
                {
                    out.push(FieldRow::new(field, q, SourceId::Screenscraper, v, now));
                }
            }
        };
        let name = regions
            .iter()
            .map(String::as_str)
            .chain(["wor", "us", "eu"])
            .find_map(|r| self.names.iter().find(|(nr, _)| nr == r))
            .or_else(|| self.names.first());
        push(
            FieldId::Title,
            "",
            name.map(|(_, t)| FieldValue::Text { text: t.clone() }),
        );
        for (lang, text) in &self.synopsis {
            push(
                FieldId::Description,
                lang,
                Some(FieldValue::Text { text: text.clone() }),
            );
        }
        let one = |s: &Option<String>| s.clone().map(|t| FieldValue::List { items: vec![t] });
        push(FieldId::Publisher, "", one(&self.publisher));
        push(FieldId::Developer, "", one(&self.developer));
        push(
            FieldId::Players,
            "",
            self.players
                .map(|(min, max)| FieldValue::Players { min, max }),
        );
        push(
            FieldId::Rating,
            "",
            self.note.map(|score| FieldValue::Score { score }),
        );
        for (region, date) in &self.dates {
            let q = if region == "sp" {
                "es"
            } else {
                region.as_str()
            };
            push(
                FieldId::ReleaseDate,
                q,
                PartialDate::parse(date).map(|date| FieldValue::Date { date }),
            );
        }
        let genre_lang = if self.genres.iter().any(|(l, _)| l == "en") {
            "en"
        } else {
            self.genres.first().map_or("", |(l, _)| l.as_str())
        };
        push(
            FieldId::Genres,
            "",
            Some(FieldValue::List {
                items: self
                    .genres
                    .iter()
                    .filter(|(l, _)| l == genre_lang)
                    .map(|(_, g)| g.clone())
                    .collect(),
            }),
        );
        push(
            FieldId::Series,
            "",
            self.series
                .clone()
                .map(|(name, number)| FieldValue::Series { name, number }),
        );
        for (org, rating) in &self.classifications {
            push(
                FieldId::AgeRating,
                org,
                Some(FieldValue::Text {
                    text: rating.clone(),
                }),
            );
        }
        push(
            FieldId::Region,
            "",
            Some(FieldValue::List {
                items: self
                    .regions
                    .iter()
                    .filter_map(|c| ss_region(c))
                    .filter_map(crate::metadata::gametdb::region_name)
                    .collect(),
            }),
        );
        push(
            FieldId::Language,
            "",
            Some(FieldValue::List {
                items: self.languages.clone(),
            }),
        );
        let ids = crate::metadata::GameIdKind::Screenscraper
            .validate(&self.game_id)
            .map(|id| vec![(crate::metadata::GameIdKind::Screenscraper, id)])
            .unwrap_or_default();
        (out, ids)
    }
}

/// Most ROM CRCs kept from one answer (hostile-safe bound).
const MAX_ROM_CRCS: usize = 64;

/// ScreenScraper's kind of file: a game folder, a disc image or a ROM.
pub fn romtype_of(file_name: &str, is_dir: bool) -> &'static str {
    if is_dir {
        return "dossier";
    }
    let ext = file_name.rsplit_once('.').map_or("", |(_, e)| e);
    match ext.to_ascii_lowercase().as_str() {
        "iso" | "bin" | "cue" | "chd" | "cso" | "rvz" | "wbfs" | "gdi" | "pbp" => "iso",
        _ => "rom",
    }
}

/// Query parameters that identify a ROM by its serial (`SLUS-20062`);
/// `None` for one of an odd shape, which is never sent.
fn serial_params(
    file_name: &str,
    is_dir: bool,
    serial: &str,
) -> Option<Vec<(&'static str, String)>> {
    let plain = (4..=24).contains(&serial.len())
        && serial
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    plain.then(|| {
        vec![
            ("romtype", romtype_of(file_name, is_dir).into()),
            ("romnom", file_name.into()),
            ("serialnum", serial.to_ascii_uppercase()),
        ]
    })
}

/// What an exact answer is remembered under: the bytes, else the serial.
fn memo_key(sid: u32, hash: Option<&HashOutcome>, serial: Option<&str>) -> Option<String> {
    let id = match hash {
        Some(HashOutcome::Content(r)) => format!("sha1:{}", r.full.sha1.to_ascii_lowercase()),
        Some(HashOutcome::ZipEntry { crc32, size, .. }) => {
            format!("crc:{}:{size}", crc32.to_ascii_lowercase())
        }
        _ => format!("serial:{}", serial?.to_ascii_uppercase()),
    };
    Some(format!("{sid}/{id}"))
}

fn id_params(sid: u32, gameid: &str) -> [(&'static str, String); 2] {
    [("systemeid", sid.to_string()), ("gameid", gameid.into())]
}

fn valid_gameid(g: &str) -> Option<&str> {
    let g = g.trim();
    ((1..=12).contains(&g.len()) && g.bytes().all(|b| b.is_ascii_digit())).then_some(g)
}

/// Query parameters that identify a ROM by its hashes; `None` when it was
/// not hashed (too large or name-only: search by title instead).
fn hash_params(file_name: &str, h: &HashOutcome) -> Option<Vec<(&'static str, String)>> {
    match h {
        HashOutcome::Content(r) => Some(vec![
            ("romtype", romtype_of(file_name, false).into()),
            ("romnom", file_name.into()),
            ("romtaille", r.full.size.to_string()),
            ("crc", r.full.crc32.to_ascii_uppercase()),
            ("md5", r.full.md5.to_ascii_uppercase()),
            ("sha1", r.full.sha1.to_ascii_uppercase()),
        ]),
        HashOutcome::ZipEntry {
            crc32,
            size,
            inner_name,
            ..
        } => Some(vec![
            ("romtype", romtype_of(inner_name, false).into()),
            ("romnom", inner_name.clone()),
            ("romtaille", size.to_string()),
            ("crc", crc32.to_ascii_uppercase()),
        ]),
        HashOutcome::TooLarge { .. } | HashOutcome::NameOnly => None,
    }
}

pub struct ScreenScraperSource<'a> {
    http: &'a dyn Http,
    cache: &'a Cache,
    dev: DevCredentials,
    user: Option<UserCredentials>,
    cfg: SsConfig,
    /// At least `min_interval` between request starts; never replaced, so
    /// the spacing holds when the thread count changes.
    spacing: Arc<Limiter>,
    /// Requests in flight: 1 until `ssuser.maxthreads` says more.
    threads: Mutex<Arc<Limiter>>,
    exhausted: AtomicBool,
    /// The quota the latest answer reported (`None` before any answer).
    last_quota: Mutex<Option<SsQuota>>,
}

impl<'a> ScreenScraperSource<'a> {
    pub fn new(
        http: &'a dyn Http,
        cache: &'a Cache,
        dev: DevCredentials,
        user: Option<UserCredentials>,
        mut cfg: SsConfig,
    ) -> Self {
        cfg.base = cfg.base.trim_end_matches('/').to_string();
        ScreenScraperSource {
            http,
            cache,
            dev,
            user,
            spacing: Limiter::new(MAX_THREADS as usize, cfg.min_interval),
            threads: Mutex::new(Limiter::new(1, Duration::ZERO)),
            cfg,
            exhausted: AtomicBool::new(false),
            last_quota: Mutex::new(None),
        }
    }

    /// How many requests may run at once (from `ssuser.maxthreads`).
    pub fn threads(&self) -> usize {
        self.thread_limiter().capacity()
    }

    /// The service said this run's daily quota is used up.
    pub fn is_exhausted(&self) -> bool {
        self.exhausted.load(Ordering::SeqCst)
    }

    /// The quota the latest JSON answer of this run reported, if any.
    pub fn last_quota(&self) -> Option<SsQuota> {
        *self.last_quota.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn thread_limiter(&self) -> Arc<Limiter> {
        self.threads
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// The credential part of a query (dev, software, output, user).
    fn creds(&self) -> String {
        let mut s = format!(
            "devid={}&devpassword={}&softname={}&output=json",
            enc(self.dev.id.expose()),
            enc(self.dev.password.expose()),
            enc(SOFTNAME)
        );
        if let Some(u) = &self.user {
            s.push_str(&format!(
                "&ssid={}&sspassword={}",
                enc(u.user.expose()),
                enc(u.password.expose())
            ));
        }
        s
    }

    fn query(params: &[(&str, String)]) -> String {
        params
            .iter()
            .map(|(k, v)| format!("&{k}={}", enc(v)))
            .collect()
    }

    fn api_url(&self, endpoint: &str, params: &[(&str, String)]) -> String {
        format!(
            "{}/{endpoint}?{}{}",
            self.cfg.base,
            self.creds(),
            Self::query(params)
        )
    }

    /// `s` with every credential (raw and percent-encoded) replaced by `***`.
    fn scrub(&self, s: &str) -> String {
        let mut secrets = vec![self.dev.id.expose(), self.dev.password.expose()];
        if let Some(u) = &self.user {
            secrets.push(u.user.expose());
            secrets.push(u.password.expose());
        }
        let mut out = s.to_string();
        for secret in secrets.into_iter().filter(|s| !s.is_empty()) {
            out = out.replace(&enc(secret), "***").replace(secret, "***");
        }
        out
    }

    fn exhausted(&self, status: u16) -> SourceError {
        SourceError::Exhausted {
            source: SOURCE_ID.into(),
            status,
        }
    }

    /// One request, throttled, with errors that never show a credential.
    fn send(&self, url: &str, max: u64) -> Result<HttpResponse, SourceError> {
        if self.exhausted.load(Ordering::SeqCst) {
            return Err(self.exhausted(430));
        }
        let public = url.split('?').next().unwrap_or_default().to_string();
        let threads = self.thread_limiter();
        let resp = {
            let _slot = threads.acquire();
            let _start = self.spacing.acquire();
            let mut req = HttpRequest::get(url).forbidden_passes().max_bytes(max);
            if SEARCHES.iter().any(|s| public.ends_with(s)) {
                req = req.timeout(SEARCH_TIMEOUT);
            }
            self.http.get(&req)
        };
        let resp = resp.map_err(|e| match e {
            NetError::Status { status, .. } => NetError::Status {
                status,
                url: public_url(url),
            },
            NetError::Offline(m) => NetError::Offline(self.scrub(&m)),
            NetError::Invalid(m) => NetError::Invalid(self.scrub(&m)),
            NetError::Insecure(_) => NetError::Insecure(self.cfg.base.clone()),
            NetError::Unregistered(_) => NetError::Unregistered(self.scrub(&public)),
            other => other,
        })?;
        match resp.status {
            200..=299 | 404 => Ok(resp),
            // Too busy: closed for everybody, or for non-members.
            401 | 423 => Err(SourceError::Closed {
                source: SOURCE_ID.into(),
                status: resp.status,
            }),
            430 | 431 => {
                self.exhausted.store(true, Ordering::SeqCst);
                Err(self.exhausted(resp.status))
            }
            // The program's own credentials, or its version: never the user's.
            403 | 426 => Err(SourceError::AppRejected {
                source: SOURCE_ID.into(),
                status: resp.status,
            }),
            400 => Err(bad("request refused (HTTP 400)")),
            status => Err(NetError::Status {
                status,
                url: public_url(url),
            }
            .into()),
        }
    }

    /// The JSON of an answer (`None` for a 404), noting the account limits.
    fn read_json(&self, resp: &HttpResponse) -> Result<Option<Value>, SourceError> {
        if resp.status == 404 {
            self.note_unanswered();
            return Ok(None);
        }
        let v: Value = serde_json::from_slice(&resp.body).map_err(|_| bad("not JSON"))?;
        self.note_user(&v["response"]["ssuser"]);
        Ok(Some(v))
    }

    /// `maxthreads` sets the thread count; a used-up daily quota stops the
    /// next request (the answer in hand is still used).
    fn note_user(&self, user: &Value) {
        if let Some(n) = user.get("maxthreads").and_then(num) {
            let n = n.clamp(1, MAX_THREADS) as usize;
            if n != self.threads() {
                *self.threads.lock().unwrap_or_else(|p| p.into_inner()) =
                    Limiter::new(n, Duration::ZERO);
            }
        }
        if let Some(q) = quota_of(user) {
            self.note_quota(q);
        } else {
            let n = |k: &str| user.get(k).and_then(num);
            if let (Some(today), Some(max)) = (n("requeststoday"), n("maxrequestsperday")) {
                if max > 0 && today >= max {
                    self.exhausted.store(true, Ordering::SeqCst);
                }
            }
        }
    }

    fn note_quota(&self, q: SsQuota) {
        if q.used_up() {
            self.exhausted.store(true, Ordering::SeqCst);
        }
        *self.last_quota.lock().unwrap_or_else(|p| p.into_inner()) = Some(q);
    }

    /// A question had no answer: the service counts it, and its 404 does
    /// not repeat the numbers, so they are kept here.
    fn note_unanswered(&self) {
        let Some(mut q) = self.last_quota() else {
            return;
        };
        q.requests_today = q.requests_today.saturating_add(1);
        q.errors_today = q.errors_today.map(|n| n.saturating_add(1));
        self.note_quota(q);
    }

    /// So near the limit of unanswered questions that only the ones sure
    /// to find their game are sent.
    fn careful(&self) -> bool {
        self.last_quota()
            .and_then(|q| q.errors_left())
            .is_some_and(|left| left <= ERRORS_KEPT)
    }

    /// A fresh cached answer, if any (stale or unreadable = a miss).
    fn cached(&self, key: &str) -> Option<Option<SsGame>> {
        match self.cache.get_json::<Option<SsGame>>(NS_GAME, key) {
            Ok(Some(s)) if now_unix() - s.fetched_at < self.cfg.ttl_secs => Some(s.value),
            _ => None,
        }
    }

    /// The game for `q`, by the most exact question it allows: its
    /// ScreenScraper id, its hashes, the serial in its header (all
    /// canonical, 100), or its title when names may be used (title-exact,
    /// 95). A ROM whose hashes nobody knows is only looked for by the
    /// serial of the game its DAT names: a hack would find the original.
    fn game(&self, sid: u32, q: &ArtQuery) -> Result<Option<(SsGame, MatchKind, u8)>, SourceError> {
        let exact = |g: SsGame| (g, MatchKind::Canonical, 100);
        let hash = q.hash.filter(|h| hash_params(q.file_name, h).is_some());
        let serial = q.ids.and_then(|i| i.serials.first()).map(String::as_str);
        let known = q
            .ext_ids
            .iter()
            .find(|i| i.kind == ExtIdKind::Screenscraper)
            .map(|i| i.value.clone());
        let memo = memo_key(sid, hash, serial);
        let remembered = || {
            let s = self
                .cache
                .get_json::<String>(NS_GAMEID, memo.as_ref()?)
                .ok()??;
            (now_unix() - s.fetched_at < GAMEID_TTL_SECS).then_some(s.value)
        };
        if let Some(id) = known.or_else(remembered) {
            if let Some(g) = self.game_by_id(sid, &id)? {
                return Ok(Some(exact(g)));
            }
        }
        let remember = |g: &SsGame| {
            if let Some(k) = &memo {
                let _ = self.cache.put_json(NS_GAMEID, k, &g.id, None);
                // The answer in hand is that game's: not asked again now.
                let key = self.question("jeuInfos.php", &id_params(sid, &g.id), "");
                let _ = self.cache.put_json(NS_GAME, &key, &Some(g), None);
            }
        };
        if let Some(h) = hash {
            if let Some(g) = self.game_by_hash(sid, q.file_name, h)? {
                remember(&g);
                return Ok(Some(exact(g)));
            }
        }
        if let Some(s) = serial.filter(|_| hash.is_none() || q.canonical.is_some()) {
            let is_dir = q.rom_path.is_some_and(std::path::Path::is_dir);
            if let Some(g) = self.game_by_serial(sid, q.file_name, is_dir, s)? {
                remember(&g);
                return Ok(Some(exact(g)));
            }
        }
        if hash.is_some() {
            return Ok(None);
        }
        let mut params = vec![("systemeid", sid.to_string())];
        if !q.by_name {
            return Ok(None);
        }
        let wanted = match q.canonical {
            Some(c) => parse_name(c, false),
            None => q.rom.clone(),
        };
        let title = wanted.title.trim().to_string();
        if wanted.key.is_empty() || title.is_empty() {
            return Ok(None);
        }
        params.push(("recherche", title));
        let key = &wanted.key;
        let found = self.unsure("jeuRecherche.php", &params, key, |v| {
            v["response"]
                .get("jeux")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(parse_game)
                .find(|g| {
                    g.names
                        .iter()
                        .any(|(_, n)| parse_name(n, false).key == wanted.key)
                })
        })?;
        Ok(found.map(|g| (g, MatchKind::TitleExact, 95)))
    }

    /// The game with ScreenScraper's id `gameid`, when it is of system
    /// `sid`.
    fn game_by_id(&self, sid: u32, gameid: &str) -> Result<Option<SsGame>, SourceError> {
        let Some(id) = valid_gameid(gameid) else {
            return Ok(None);
        };
        self.exact_game(sid, &id_params(sid, id), true)
    }

    /// The game whose serial is `serial`. The server may match across
    /// systems, so an answer for another system is refused.
    fn game_by_serial(
        &self,
        sid: u32,
        file_name: &str,
        is_dir: bool,
        serial: &str,
    ) -> Result<Option<SsGame>, SourceError> {
        let Some(s) = serial_params(file_name, is_dir, serial) else {
            return Ok(None);
        };
        let mut params = vec![("systemeid", sid.to_string())];
        params.extend(s);
        self.exact_game(sid, &params, false)
    }

    fn exact_game(
        &self,
        sid: u32,
        params: &[(&str, String)],
        sure: bool,
    ) -> Result<Option<SsGame>, SourceError> {
        let pick = |v: &Value| v["response"].get("jeu").and_then(parse_game);
        let game = if sure {
            self.lookup("jeuInfos.php", params, "", pick)?
        } else {
            self.unsure("jeuInfos.php", params, "", pick)?
        };
        Ok(game.filter(|g| g.system == Some(sid)))
    }

    /// The game `jeuInfos.php` names for a hashed ROM on system `sid`
    /// (`None` when the ROM was not hashed or the server does not know it).
    fn game_by_hash(
        &self,
        sid: u32,
        file_name: &str,
        hash: &HashOutcome,
    ) -> Result<Option<SsGame>, SourceError> {
        let Some(h) = hash_params(file_name, hash) else {
            return Ok(None);
        };
        let mut params = vec![("systemeid", sid.to_string())];
        params.extend(h);
        self.lookup("jeuInfos.php", &params, "", |v| {
            v["response"].get("jeu").and_then(parse_game)
        })
    }

    /// The game name for a ROM hash on system `sid` (cached like every
    /// ScreenScraper answer; organise asks it when offline levels are not
    /// enough). `None` for an unhashed ROM, an unknown hash, or an answer
    /// for another system or another ROM's CRC.
    pub fn identify_by_hash(
        &self,
        sid: u32,
        file_name: &str,
        hash: &HashOutcome,
    ) -> Result<Option<String>, SourceError> {
        let Some(game) = self.game_by_hash(sid, file_name, hash)? else {
            return Ok(None);
        };
        // The system is the question: an answer for another system (the
        // server may match across systems) says nothing about it.
        if game.system.is_some_and(|s| s != sid) {
            return Ok(None);
        }
        // An answer that names the ROMs it matched must name our CRC; else
        // the server matched something else (by file name, say).
        let crc = match hash {
            HashOutcome::Content(r) => r.full.crc32.to_ascii_uppercase(),
            HashOutcome::ZipEntry { crc32, .. } => crc32.to_ascii_uppercase(),
            HashOutcome::TooLarge { .. } | HashOutcome::NameOnly => return Ok(None),
        };
        if !game.rom_crcs.is_empty() && !game.rom_crcs.contains(&crc) {
            return Ok(None);
        }
        Ok(game.name().map(str::to_string))
    }

    /// A cached or fresh answer of `endpoint`, read by `pick`.
    fn question(&self, endpoint: &str, params: &[(&str, String)], wanted: &str) -> String {
        format!(
            "{}/{endpoint}?{}|{wanted}",
            self.cfg.base,
            Self::query(params)
        )
    }

    /// [`lookup`](Self::lookup) for a question that may have no answer.
    /// Those have a daily limit of their own: near it nothing is sent, and
    /// the error says so instead of «no such game».
    fn unsure(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
        wanted: &str,
        pick: impl Fn(&Value) -> Option<SsGame>,
    ) -> Result<Option<SsGame>, SourceError> {
        if self.careful() {
            let key = self.question(endpoint, params, wanted);
            return self.cached(&key).ok_or_else(|| SourceError::NotAsked {
                source: SOURCE_ID.into(),
            });
        }
        self.lookup(endpoint, params, wanted, pick)
    }

    fn lookup(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
        wanted: &str,
        pick: impl Fn(&Value) -> Option<SsGame>,
    ) -> Result<Option<SsGame>, SourceError> {
        let key = self.question(endpoint, params, wanted);
        if let Some(g) = self.cached(&key) {
            return Ok(g);
        }
        let resp = self.send(&self.api_url(endpoint, params), MAX_JSON_BYTES)?;
        let game = self.read_json(&resp)?.as_ref().and_then(pick);
        let _ = self.cache.put_json(NS_GAME, &key, &game, None);
        Ok(game)
    }

    /// The sheet of a game on system `sid`: by its ScreenScraper `gameid`
    /// when known, else by the ROM's hashes, else by its serial. Needs the
    /// person's account (`None` without it, and no request). Answers for another system,
    /// or that name other ROMs than the hashed one, are refused like
    /// [`Self::identify_by_hash`]. Cached in its own namespace.
    pub fn sheet(
        &self,
        sid: u32,
        file_name: &str,
        hash: Option<&HashOutcome>,
        gameid: Option<&str>,
        serial: Option<&str>,
    ) -> Result<Option<SsSheet>, SourceError> {
        if self.user.is_none() {
            return Ok(None);
        }
        let mut params = vec![("systemeid", sid.to_string())];
        let by_id = gameid.map(str::trim).filter(|g| !g.is_empty());
        let hash = hash.filter(|h| hash_params(file_name, h).is_some());
        let mut by_serial = false;
        let crc = match (by_id, hash) {
            (Some(g), _) => {
                if valid_gameid(g).is_none() {
                    return Ok(None);
                }
                params.push(("gameid", g.to_string()));
                None
            }
            (None, Some(h)) => {
                let Some(hp) = hash_params(file_name, h) else {
                    return Ok(None);
                };
                params.extend(hp);
                match h {
                    HashOutcome::Content(r) => Some(r.full.crc32.to_ascii_uppercase()),
                    HashOutcome::ZipEntry { crc32, .. } => Some(crc32.to_ascii_uppercase()),
                    _ => None,
                }
            }
            (None, None) => {
                let Some(s) = serial.and_then(|s| serial_params(file_name, false, s)) else {
                    return Ok(None);
                };
                params.extend(s);
                by_serial = true;
                None
            }
        };
        let key = format!("{}/jeuInfos.php?{}", self.cfg.base, Self::query(&params));
        let sheet = match self.cache.get_json::<Option<SsSheet>>(NS_SHEET, &key) {
            Ok(Some(s)) if now_unix() - s.fetched_at < self.cfg.ttl_secs => s.value,
            _ => {
                let resp = self.send(&self.api_url("jeuInfos.php", &params), MAX_JSON_BYTES)?;
                let sheet = self
                    .read_json(&resp)?
                    .as_ref()
                    .and_then(|v| v["response"].get("jeu").and_then(parse_sheet));
                let _ = self.cache.put_json(NS_SHEET, &key, &sheet, None);
                sheet
            }
        };
        Ok(sheet.filter(|s| {
            s.system.map_or(!by_serial, |got| got == sid)
                && crc
                    .as_ref()
                    .is_none_or(|c| s.rom_crcs.is_empty() || s.rom_crcs.contains(c))
        }))
    }

    fn media_url(&self, sid: u32, game: &str, media: &str) -> String {
        format!(
            "{}/mediaJeu.php?systemeid={sid}&jeuid={game}&media={}",
            self.cfg.base,
            enc(media)
        )
    }
}

impl ArtSource for ScreenScraperSource<'_> {
    fn offers(&self, system: &System, media: Media) -> bool {
        offers(system, media)
    }

    fn id(&self) -> &str {
        SOURCE_ID
    }

    fn candidates(&self, q: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        let Some(sid) = q.system.screenscraper else {
            return Err(SourceError::SystemUnavailable {
                source: SOURCE_ID.into(),
                system: q.system.name.clone(),
            });
        };
        let types = types_of(q.system, q.media, q.bezel);
        if types.is_empty() {
            return Ok(Vec::new());
        }
        let Some((game, kind, score)) = self.game(sid, q)? else {
            return Ok(Vec::new());
        };
        let Some(name) = game.name().map(str::to_string) else {
            return Ok(Vec::new());
        };
        // A media without a region (`media=<type>`) or with a code Coverly
        // has no region for (`ss`, `cus`...) is region-agnostic: no region,
        // so it ranks after every region of the user's order, and it is
        // listed after the media that have one.
        let Some(wanted) = types
            .iter()
            .find(|t| game.medias.iter().any(|(m, _)| m == *t))
        else {
            return Ok(Vec::new());
        };
        let (mut out, agnostic): (Vec<Candidate>, Vec<Candidate>) = game
            .medias
            .iter()
            .filter(|(t, _)| t == wanted)
            .map(|(t, r)| {
                let key = if r.is_empty() {
                    t.clone()
                } else {
                    format!("{t}({r})")
                };
                Candidate {
                    source: SOURCE_ID.into(),
                    media: q.media,
                    name: name.clone(),
                    url: self.media_url(sid, &game.id, &key),
                    fallback_url: None,
                    regions: ss_region(r).into_iter().collect(),
                    kind,
                    score,
                    votes: None,
                    consensus: 0,
                    origin: Some(format!("jeu {}", game.id)),
                    ..Default::default()
                }
            })
            .partition(|c| !c.regions.is_empty());
        out.extend(agnostic);
        sort_candidates(&mut out);
        Ok(out)
    }

    /// Our own way to write a size after the address: never sent as such.
    fn at_size(&self, c: &Candidate, hint: &FetchHint) -> Option<Candidate> {
        let (w, h) = hint.max_size;
        let format = match hint.format {
            ImageFormat::Png => "png",
            ImageFormat::Jpg => "jpg",
        };
        Some(Candidate {
            url: format!(
                "{}#&maxwidth={w}&maxheight={h}&outputformat={format}",
                c.url
            ),
            ..c.clone()
        })
    }

    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }

    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>, SourceError> {
        let prefix = format!("{}/mediaJeu.php?", self.cfg.base);
        if !c.url.starts_with(&prefix) {
            return Err(SourceError::NotFound(c.url.clone()));
        }
        let (address, size) = c.url.split_once('#').unwrap_or((&c.url, ""));
        let resp = self.send(
            &format!("{address}{size}&{}", self.creds()),
            MAX_IMAGE_BYTES,
        )?;
        let body = resp.body.trim_ascii();
        if !(200..300).contains(&resp.status) || body.is_empty() || NO_IMAGE_BODIES.contains(&body)
        {
            return Err(SourceError::NotFound(c.url.clone()));
        }
        Ok(resp.body)
    }
}

/// The quota an `ssuser` object reports: its three main numbers, or `None`.
fn quota_of(user: &Value) -> Option<SsQuota> {
    Some(SsQuota {
        requests_today: user.get("requeststoday").and_then(num)?,
        max_requests_per_day: user.get("maxrequestsperday").and_then(num)?,
        max_threads: user.get("maxthreads").and_then(num)?,
        errors_today: user.get("requestskotoday").and_then(num),
        max_errors_per_day: user.get("maxrequestskoperday").and_then(num),
    })
}

/// What the account check said, and the quota the answer reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountCheck {
    pub verdict: KeyCheck,
    pub quota: Option<SsQuota>,
    /// A daily limit is reached, or so near that a fill would hold its
    /// questions back. The account may answer all the same.
    pub spent: bool,
}

impl AccountCheck {
    fn only(verdict: KeyCheck) -> AccountCheck {
        AccountCheck {
            verdict,
            quota: None,
            spent: false,
        }
    }
}

/// One cheap call with the account ("Test" in Settings): `ssuserInfos.php`.
/// No account → `Missing` without a request; never returns a credential.
/// An answer that works but carries no readable quota is still `Ok`. A wrong
/// user or password comes back as a 403, as a refused program does: here,
/// where the account is what is asked about, it is the account.
pub fn check_account(
    http: &dyn Http,
    cfg: &SsConfig,
    dev: &DevCredentials,
    user: Option<&UserCredentials>,
) -> AccountCheck {
    let Some(user) = user else {
        return AccountCheck::only(KeyCheck::Missing);
    };
    let Ok(cache) = Cache::in_memory() else {
        return AccountCheck::only(KeyCheck::Unavailable);
    };
    let src = ScreenScraperSource::new(http, &cache, dev.clone(), Some(user.clone()), cfg.clone());
    match src.send(&src.api_url("ssuserInfos.php", &[]), MAX_JSON_BYTES) {
        Ok(r) if (200..300).contains(&r.status) => {
            // Notes the limits it reports; one it cannot read has none.
            let _ = src.read_json(&r);
            AccountCheck {
                verdict: KeyCheck::Ok,
                quota: src.last_quota(),
                spent: src.is_exhausted() || src.careful(),
            }
        }
        Ok(_) => AccountCheck::only(KeyCheck::Unavailable),
        Err(SourceError::AppRejected { status: 403, .. }) => AccountCheck::only(KeyCheck::Invalid),
        Err(e) => AccountCheck {
            spent: src.is_exhausted(),
            ..AccountCheck::only(KeyCheck::of_error(&e))
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_and_query_encoding() {
        assert_eq!(ss_region("wor"), Some(Region::World));
        assert_eq!(ss_region("uk"), Some(Region::UnitedKingdom));
        assert_eq!(ss_region("ru"), Some(Region::Russia));
        assert_eq!(ss_region("ss"), None);
        assert_eq!(enc("box-2D(us)"), "box-2D%28us%29");
        assert_eq!(enc("a b&c=d"), "a%20b%26c%3Dd");
    }

    /// Keeps the wait each request asked for.
    struct Waits(Mutex<Vec<Option<Duration>>>);
    impl Http for Waits {
        fn get(&self, req: &HttpRequest) -> Result<HttpResponse, NetError> {
            self.0.lock().unwrap().push(req.timeout);
            Err(NetError::Timeout)
        }
    }

    #[test]
    fn searches_wait_for_a_busy_service_and_the_rest_does_not() {
        let http = Waits(Mutex::new(Vec::new()));
        let cache = Cache::in_memory().unwrap();
        let dev = DevCredentials::from_values(Some("dev"), Some("devpw")).unwrap();
        let cfg = SsConfig {
            min_interval: Duration::ZERO,
            ..SsConfig::default()
        };
        let src = ScreenScraperSource::new(&http, &cache, dev, None, cfg);
        for endpoint in [
            "jeuInfos.php",
            "jeuRecherche.php",
            "ssuserInfos.php",
            "mediaJeu.php",
        ] {
            let _ = src.send(&src.api_url(endpoint, &[]), 10);
        }
        assert_eq!(
            *http.0.lock().unwrap(),
            [Some(SEARCH_TIMEOUT), Some(SEARCH_TIMEOUT), None, None]
        );
    }

    #[test]
    fn games_with_hostile_ids_or_no_names_are_refused() {
        let v: Value = serde_json::from_str(r#"{"id":"12345678901234"}"#).unwrap();
        assert!(parse_game(&v).is_none());
        let v: Value =
            serde_json::from_str(r#"{"id":3,"noms":[{"region":"jp","text":"\u0007"}]}"#).unwrap();
        let g = parse_game(&v).unwrap();
        assert_eq!(g.id, "3");
        assert_eq!(g.name(), None);
    }
}
