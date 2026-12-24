//! IGDB, an opt-in sheet source with the user's own Twitch app (tanda B
//! B10). Off by default; the Client ID and Secret live in the keychain and
//! the access token only in memory. IGDB values are shown live and cached
//! at most 24 h in the disposable cache; only the IGDB and Steam ids may be
//! stored by the caller (the values never reach the library database).
//!
//! The API takes POST bodies in its own query language (Apicalypse) with
//! `Client-ID` and `Authorization: Bearer` headers; the token comes from
//! Twitch's `client_credentials` grant, sent as a form body so no secret
//! is ever part of a URL.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;

use crate::cache::Cache;
use crate::credentials::Secret;
use crate::metadata::fields::MAX_DESCRIPTION;
use crate::metadata::{
    validate, FieldId, FieldRow, FieldValue, GameIdKind, PartialDate, SourceId, AGE_RATING_ORGS,
};
use crate::net::{hosts, Http, HttpRequest, HttpResponse, Limiter, NetError};
use crate::sources::{clean_text, KeyCheck, SourceError};
use crate::systems::System;

/// The source id in errors and notes.
pub const ID: &str = "igdb";
/// Cache namespace of IGDB answers (≤ 24 h, B10).
pub const NS: &str = "igdb";
/// IGDB's terms allow caching for a day at most.
pub const TTL_SECS: i64 = 86_400;
/// Largest answer read.
const MAX_JSON_BYTES: u64 = 2 * 1024 * 1024;
/// A token is renewed this long before it expires.
const TOKEN_MARGIN: Duration = Duration::from_secs(60);
/// Most games a title search returns.
const SEARCH_LIMIT: usize = 10;
/// Most items kept from one list in an answer.
const MAX_ITEMS: usize = 32;
/// IGDB's id of Steam in `external_games` (`external_game_source`, and
/// the older `category`).
const STEAM_SOURCE: u64 = 1;

/// IGDB platform ids per system id (IGDB platforms reference). A system not
/// listed is never searched.
pub const IGDB_PLATFORMS: &[(&str, &[u32])] = &[
    ("nes", &[18, 99]),
    ("fds", &[51]),
    ("snes", &[19, 58]),
    ("n64", &[4]),
    ("n64dd", &[416]),
    ("gamecube", &[21]),
    ("wii", &[5]),
    ("wiiu", &[41]),
    ("switch", &[130]),
    ("gb", &[33]),
    ("gbc", &[22]),
    ("gba", &[24]),
    ("nds", &[20, 159]),
    ("3ds", &[37, 137]),
    ("virtualboy", &[87]),
    ("pokemini", &[166]),
    ("megadrive", &[29]),
    ("mastersystem", &[64]),
    ("gamegear", &[35]),
    ("sg1000", &[84]),
    ("segacd", &[78]),
    ("sega32x", &[30]),
    ("saturn", &[32]),
    ("dreamcast", &[23]),
    ("psx", &[7]),
    ("ps2", &[8]),
    ("ps3", &[9]),
    ("ps4", &[48]),
    ("ps5", &[167]),
    ("psp", &[38]),
    ("psvita", &[46]),
    ("xbox", &[11]),
    ("xbox360", &[12]),
    ("xboxone", &[49]),
    ("xboxseries", &[169]),
    ("a2600", &[59]),
    ("a5200", &[66]),
    ("a7800", &[60]),
    ("lynx", &[61]),
    ("jaguar", &[62]),
    ("jaguarcd", &[410]),
    ("pcengine", &[86]),
    ("pcenginecd", &[150]),
    ("supergrafx", &[128]),
    ("pcfx", &[274]),
    ("neogeo", &[79, 80]),
    ("neocd", &[136]),
    ("ngp", &[119]),
    ("ngpc", &[120]),
    ("wonderswan", &[57]),
    ("wonderswancolor", &[123]),
    ("3do", &[50]),
    ("cdi", &[117]),
    ("colecovision", &[68]),
    ("intellivision", &[67]),
    ("vectrex", &[70]),
    ("odyssey2", &[133]),
    ("channelf", &[127]),
    ("msx", &[27]),
    ("msx2", &[53]),
    ("c64", &[15]),
    ("amiga", &[16]),
    ("amigacd32", &[114]),
    ("dos", &[13]),
    ("zxspectrum", &[26]),
    ("amstradcpc", &[25]),
    ("atarist", &[63]),
];

/// The IGDB platform ids of `system_id` (empty when IGDB is not asked).
pub fn platforms_of(system_id: &str) -> &'static [u32] {
    IGDB_PLATFORMS
        .iter()
        .find(|(id, _)| *id == system_id)
        .map_or(&[], |(_, p)| p)
}

/// Where IGDB lives (tests point both at a mock server).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IgdbConfig {
    pub base: String,
    pub token_url: String,
    /// At least this long between request starts (IGDB allows 4 per second).
    pub min_interval: Duration,
    /// Requests in flight (IGDB allows 8; Coverly keeps 4).
    pub in_flight: usize,
    pub ttl_secs: i64,
}

impl Default for IgdbConfig {
    fn default() -> Self {
        IgdbConfig {
            base: hosts::IGDB_BASE.to_string(),
            token_url: hosts::TWITCH_TOKEN_URL.to_string(),
            min_interval: Duration::from_millis(250),
            in_flight: 4,
            ttl_secs: TTL_SECS,
        }
    }
}

/// One IGDB game: its id, its values for display (source `igdb`, never
/// stored) and the ids it gives (`igdb`, and `steam` when listed).
#[derive(Clone, Debug, PartialEq)]
pub struct IgdbGame {
    pub id: u64,
    pub fields: Vec<FieldRow>,
    pub ext_ids: Vec<(GameIdKind, String)>,
}

pub struct IgdbSource<'a> {
    http: &'a dyn Http,
    cache: &'a Cache,
    client_id: Secret,
    client_secret: Secret,
    cfg: IgdbConfig,
    token: Mutex<Option<(Secret, Instant)>>,
    spacing: Arc<Limiter>,
    in_flight: Arc<Limiter>,
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    #[serde(default)]
    expires_in: u64,
}

/// The fields asked for each game.
const GAME_FIELDS: &str = "name,summary,first_release_date,total_rating,\
genres.name,franchises.name,collections.name,platforms,\
involved_companies.developer,involved_companies.publisher,involved_companies.company.name,\
age_ratings.organization.name,age_ratings.rating_category.rating,\
external_games.category,external_games.external_game_source,external_games.uid";

/// Drops every stored IGDB answer (IGDB turned off or its keys removed).
pub fn forget_cached(cache: &Cache) {
    let _ = cache.purge_kv(NS, None);
}

impl<'a> IgdbSource<'a> {
    pub fn new(
        http: &'a dyn Http,
        cache: &'a Cache,
        client_id: Secret,
        client_secret: Secret,
    ) -> IgdbSource<'a> {
        IgdbSource::with_config(http, cache, client_id, client_secret, IgdbConfig::default())
    }

    pub fn with_config(
        http: &'a dyn Http,
        cache: &'a Cache,
        client_id: Secret,
        client_secret: Secret,
        cfg: IgdbConfig,
    ) -> IgdbSource<'a> {
        IgdbSource {
            http,
            cache,
            client_id,
            client_secret,
            spacing: Limiter::new(cfg.in_flight.max(1), cfg.min_interval),
            in_flight: Limiter::new(cfg.in_flight.max(1), Duration::ZERO),
            cfg,
            token: Mutex::new(None),
        }
    }

    /// «Probar clave»: asks for a token only, never for a game.
    pub fn check(&self) -> KeyCheck {
        self.drop_token();
        match self.token() {
            Ok(_) => KeyCheck::Ok,
            Err(e) => KeyCheck::of_error(&e),
        }
    }

    /// The game of `title` on `system`: by a known `igdb` id, else by a
    /// known Steam id, else a title search on the system's IGDB platforms
    /// that keeps an exact (normalised) title match only. `None` when IGDB
    /// does not know it, or the system has no IGDB platform.
    pub fn find(
        &self,
        system: &System,
        title: &str,
        known: &[(GameIdKind, String)],
    ) -> Result<Option<IgdbGame>, SourceError> {
        let now = crate::time::now_unix();
        let known_id = |kind: GameIdKind| {
            known
                .iter()
                .find(|(k, _)| *k == kind)
                .and_then(|(_, v)| kind.validate(v))
        };
        if let Some(id) = known_id(GameIdKind::Igdb) {
            let games = self.query("games", &format!("fields {GAME_FIELDS}; where id = {id};"))?;
            return Ok(games.first().and_then(|g| parse_game(g, now)));
        }
        if let Some(steam) = known_id(GameIdKind::Steam) {
            let found = self.query(
                "external_games",
                &format!(
                    "fields game; where uid = \"{steam}\" & \
                     (external_game_source = {STEAM_SOURCE} | category = {STEAM_SOURCE}); limit 1;"
                ),
            )?;
            if let Some(id) = found
                .first()
                .and_then(|g| g.get("game"))
                .and_then(Value::as_u64)
            {
                let games =
                    self.query("games", &format!("fields {GAME_FIELDS}; where id = {id};"))?;
                return Ok(games.first().and_then(|g| parse_game(g, now)));
            }
        }
        let platforms = platforms_of(&system.id);
        let Some(wanted) = query_text(title) else {
            return Ok(None);
        };
        if platforms.is_empty() {
            return Ok(None);
        }
        let list: Vec<String> = platforms.iter().map(u32::to_string).collect();
        let games = self.query(
            "games",
            &format!(
                "search \"{wanted}\"; fields {GAME_FIELDS}; where platforms = ({}); limit {SEARCH_LIMIT};",
                list.join(",")
            ),
        )?;
        let key = normalise(&wanted);
        Ok(games
            .iter()
            .filter(|g| {
                g.get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|n| normalise(n) == key)
            })
            .filter(|g| {
                // Exact platform: the game must list one of the system's.
                g.get("platforms")
                    .and_then(Value::as_array)
                    .is_some_and(|ps| {
                        ps.iter()
                            .filter_map(Value::as_u64)
                            .any(|p| platforms.iter().any(|w| u64::from(*w) == p))
                    })
            })
            .find_map(|g| parse_game(g, now)))
    }

    /// The number of the game IGDB calls `slug` in its addresses.
    pub fn id_of_slug(&self, slug: &str) -> Result<Option<u64>, SourceError> {
        let Some(slug) = super::wikidata::valid_slug(slug) else {
            return Ok(None);
        };
        let found = self.query(
            "games",
            &format!("fields id; where slug = \"{slug}\"; limit 1;"),
        )?;
        Ok(found
            .first()
            .and_then(|g| g.get("id"))
            .and_then(Value::as_u64))
    }

    fn drop_token(&self) {
        *self.token.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    /// The access token, asked for once and reused until 60 s before it
    /// expires.
    fn token(&self) -> Result<Secret, SourceError> {
        let mut slot = self.token.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((t, until)) = slot.as_ref() {
            if Instant::now() < *until {
                return Ok(t.clone());
            }
        }
        let body = format!(
            "client_id={}&client_secret={}&grant_type=client_credentials",
            form(self.client_id.expose()),
            form(self.client_secret.expose())
        );
        let req = HttpRequest::post(
            self.cfg.token_url.clone(),
            "application/x-www-form-urlencoded",
            Secret::new(body),
        )
        .max_bytes(64 * 1024)
        .forbidden_passes();
        let resp = self.send(&req)?;
        if matches!(resp.status, 400 | 401 | 403) {
            return Err(SourceError::Auth {
                source: ID.into(),
                status: resp.status,
            });
        }
        let answer: TokenAnswer = ok_json(&resp)?;
        let token = answer.access_token.trim();
        if token.is_empty() || token.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(bad("token answer without a usable token"));
        }
        let life = Duration::from_secs(answer.expires_in.max(1));
        let until = Instant::now() + life.saturating_sub(TOKEN_MARGIN);
        let token = Secret::new(token);
        *slot = Some((token.clone(), until));
        Ok(token)
    }

    fn send(&self, req: &HttpRequest) -> Result<HttpResponse, SourceError> {
        let _slot = self.in_flight.acquire();
        {
            let _start = self.spacing.acquire();
        }
        Ok(self.http.get(req)?)
    }

    /// One Apicalypse query on `endpoint`, cached a day. A 401 drops the
    /// token and retries once with a new one.
    fn query(&self, endpoint: &str, body: &str) -> Result<Vec<Value>, SourceError> {
        let key = format!("{}/{endpoint}|{body}", self.cfg.base);
        // Nothing older than the limit stays stored (B10), not only unread.
        let _ = self
            .cache
            .purge_kv(NS, Some(crate::time::now_unix() - self.cfg.ttl_secs));
        if let Ok(Some(hit)) = self.cache.get_json::<Vec<Value>>(NS, &key) {
            if crate::time::now_unix() - hit.fetched_at < self.cfg.ttl_secs {
                return Ok(hit.value);
            }
        }
        let url = format!("{}/{endpoint}", self.cfg.base);
        let mut retried = false;
        let resp = loop {
            let token = self.token()?;
            let req = HttpRequest::post(url.clone(), "text/plain", Secret::new(body))
                .header("Client-ID", self.client_id.clone())
                .bearer(token)
                .max_bytes(MAX_JSON_BYTES)
                .forbidden_passes();
            let resp = self.send(&req)?;
            match resp.status {
                401 if !retried => {
                    retried = true;
                    self.drop_token();
                }
                401 | 403 => {
                    self.drop_token();
                    return Err(SourceError::Auth {
                        source: ID.into(),
                        status: resp.status,
                    });
                }
                _ => break resp,
            }
        };
        let games: Vec<Value> = ok_json(&resp)?;
        let games: Vec<Value> = games.into_iter().take(SEARCH_LIMIT * 2).collect();
        let _ = self.cache.put_json(NS, &key, &games, None);
        Ok(games)
    }
}

fn bad(detail: &str) -> SourceError {
    SourceError::BadResponse {
        source: ID.into(),
        detail: detail.into(),
    }
}

fn ok_json<T: serde::de::DeserializeOwned>(resp: &HttpResponse) -> Result<T, SourceError> {
    if !(200..300).contains(&resp.status) {
        return Err(SourceError::Net(NetError::Status {
            status: resp.status,
            url: ID.into(),
        }));
    }
    serde_json::from_slice(&resp.body).map_err(|_| bad("not the expected JSON"))
}

/// `application/x-www-form-urlencoded` value encoding.
fn form(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for b in v.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(b))
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A title safe inside an Apicalypse string: cleaned, no quotes or
/// backslashes, at most 128 characters.
fn query_text(title: &str) -> Option<String> {
    let t: String = title.chars().filter(|c| !matches!(c, '"' | '\\')).collect();
    clean_text(&t, 128)
}

/// Lower case letters and digits only, for an exact title comparison.
fn normalise(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn items(v: &Value, key: &str) -> Vec<Value> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().take(MAX_ITEMS).cloned().collect())
        .unwrap_or_default()
}

fn name_of(v: &Value, max: usize) -> Option<String> {
    v.get("name")
        .and_then(Value::as_str)
        .and_then(|n| clean_text(n, max))
}

/// The civil date of a Unix time (UTC), year 1970–2100 only.
fn date_of(unix: i64) -> Option<PartialDate> {
    if unix < 0 {
        return None;
    }
    let days = unix / 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    PartialDate::new(
        u16::try_from(year).ok()?,
        Some(u8::try_from(month).ok()?),
        Some(u8::try_from(day).ok()?),
    )
}

/// One game of an answer; `None` without a numeric id.
fn parse_game(g: &Value, now: i64) -> Option<IgdbGame> {
    let id = g.get("id").and_then(Value::as_u64).filter(|id| *id > 0)?;
    let mut fields = Vec::new();
    let mut push = |field: FieldId, q: &str, v: Option<FieldValue>| {
        if let Some(v) = v.and_then(|v| validate(field, q, v).ok()) {
            fields.push(FieldRow::new(field, q, SourceId::Igdb, v, now));
        }
    };
    push(
        FieldId::Title,
        "",
        name_of(g, 256).map(|text| FieldValue::Text { text }),
    );
    push(
        FieldId::Description,
        "en",
        g.get("summary")
            .and_then(Value::as_str)
            .and_then(|s| clean_text(s, MAX_DESCRIPTION))
            .map(|text| FieldValue::Text { text }),
    );
    let companies = items(g, "involved_companies");
    let company = |role: &str| {
        let names: Vec<String> = companies
            .iter()
            .filter(|c| c.get(role).and_then(Value::as_bool) == Some(true))
            .filter_map(|c| c.get("company").and_then(|c| name_of(c, 128)))
            .take(8)
            .collect();
        (!names.is_empty()).then_some(FieldValue::List { items: names })
    };
    push(FieldId::Developer, "", company("developer"));
    push(FieldId::Publisher, "", company("publisher"));
    push(
        FieldId::ReleaseDate,
        "wor",
        g.get("first_release_date")
            .and_then(Value::as_i64)
            .and_then(date_of)
            .map(|date| FieldValue::Date { date }),
    );
    let genres: Vec<String> = items(g, "genres")
        .iter()
        .filter_map(|x| name_of(x, 64))
        .take(12)
        .collect();
    push(
        FieldId::Genres,
        "",
        (!genres.is_empty()).then_some(FieldValue::List { items: genres }),
    );
    push(
        FieldId::Rating,
        "",
        g.get("total_rating")
            .and_then(Value::as_f64)
            .filter(|r| r.is_finite() && (0.0..=100.0).contains(r))
            .map(|r| FieldValue::Score {
                score: r.round() as u8,
            }),
    );
    let series = items(g, "franchises")
        .iter()
        .chain(items(g, "collections").iter())
        .find_map(|x| name_of(x, 128));
    push(
        FieldId::Series,
        "",
        series.map(|name| FieldValue::Series { name, number: None }),
    );
    for r in items(g, "age_ratings") {
        let org = r
            .get("organization")
            .and_then(|o| name_of(o, 16))
            .map(|o| o.to_ascii_lowercase());
        let rating = r
            .get("rating_category")
            .and_then(|c| c.get("rating"))
            .and_then(Value::as_str)
            .and_then(|s| clean_text(s, 16));
        if let (Some(org), Some(text)) = (org, rating) {
            if AGE_RATING_ORGS.contains(&org.as_str()) {
                push(FieldId::AgeRating, &org, Some(FieldValue::Text { text }));
            }
        }
    }
    let mut ext_ids = vec![(GameIdKind::Igdb, id.to_string())];
    let steam = items(g, "external_games").into_iter().find_map(|e| {
        let source = e
            .get("external_game_source")
            .or_else(|| e.get("category"))
            .and_then(Value::as_u64);
        (source == Some(STEAM_SOURCE))
            .then(|| e.get("uid").and_then(Value::as_str).map(str::to_string))
            .flatten()
            .and_then(|uid| GameIdKind::Steam.validate(&uid))
    });
    if let Some(steam) = steam {
        ext_ids.push((GameIdKind::Steam, steam));
    }
    Some(IgdbGame {
        id,
        fields,
        ext_ids,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_come_from_unix_time() {
        assert_eq!(
            date_of(0).map(|d| d.to_string()).as_deref(),
            Some("1970-01-01")
        );
        assert_eq!(
            date_of(1_005_436_800).map(|d| d.to_string()).as_deref(),
            Some("2001-11-11")
        );
        assert_eq!(date_of(-1), None);
        assert_eq!(date_of(i64::MAX / 2), None);
    }

    #[test]
    fn queries_cannot_break_out_of_their_string() {
        assert_eq!(query_text("A \"b\" \\c").as_deref(), Some("A b c"));
        assert_eq!(query_text("\"\""), None);
        assert_eq!(form("a b&c=d"), "a%20b%26c%3Dd");
    }

    #[test]
    fn every_platform_system_exists() {
        let db = crate::systems::SystemDb::builtin();
        for (id, ps) in IGDB_PLATFORMS {
            assert!(db.get(id).is_some(), "{id}");
            assert!(!ps.is_empty(), "{id}");
        }
    }
}
