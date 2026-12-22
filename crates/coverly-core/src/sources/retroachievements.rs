//! RetroAchievements web API (tanda D spec T3, T4, T7): the person's own
//! account (ULID + web API key), game lists with their hashes, supported
//! versions, progress and per-game achievements.
//!
//! - The key travels only as the secret query parameter `y`
//!   ([`HttpRequest::query_secret`]); no URL, error or log line holds it.
//! - Nothing is asked without an account ([`RaError::NoAccount`] before any
//!   request); answers are cached (`ra-gamelist`, `ra-hashes` 30 days,
//!   `ra-progress`, `ra-game` 6 hours) as RetroAchievements asks.
//! - Trigger logic (`MemAddr`) and patch links (`PatchUrl`) are never read
//!   into a field, so they cannot be cached, shown or exported.
//! - Every text is cleaned ([`clean_text`]); counts are clamped so earned
//!   never exceeds total; hashes that are not 32 hex digits are dropped.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha1::{Digest, Sha1};

use crate::cache::{Cache, CacheError};
use crate::credentials::Secret;
use crate::identify::rahash::RaConsole;
use crate::net::hosts::{RETROACHIEVEMENTS_API, RETROACHIEVEMENTS_MEDIA};
use crate::net::{Http, HttpRequest, NetError};
use crate::sources::clean_text;

/// Game lists and supported hashes: RetroAchievements asks to cache them
/// aggressively.
pub const RA_TTL_LIST: i64 = 30 * 24 * 3600;
/// Progress and a game's achievements.
pub const RA_TTL_PROGRESS: i64 = 6 * 3600;
/// Game ids per `API_GetUserProgress` call.
pub const RA_BATCH: usize = 100;
/// Largest answer read (a big console list with its hashes).
pub const RA_MAX_BYTES: u64 = 32 * 1024 * 1024;
/// One request at a time, at least this far apart (spec T4).
pub const RA_MIN_INTERVAL: Duration = Duration::from_secs(1);

const NS_LIST: &str = "ra-gamelist";
const NS_HASHES: &str = "ra-hashes";
const NS_PROGRESS: &str = "ra-progress";
const NS_GAME: &str = "ra-game";
/// Every cache namespace this module writes.
pub const RA_NAMESPACES: [&str; 4] = [NS_LIST, NS_HASHES, NS_PROGRESS, NS_GAME];

/// The person's account: their ULID (never the user name) and key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RaAccount {
    pub ulid: Secret,
    pub key: Secret,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaProfile {
    /// The current user name, shown once («Conectado como …»), never stored.
    pub user: String,
    pub ulid: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaGame {
    pub id: u32,
    pub title: String,
    pub achievements: u32,
    pub points: u32,
    /// `/Images/NNNNNN.png` on the media host.
    pub icon: Option<String>,
    /// Lowercase MD5s RetroAchievements supports for this game.
    pub hashes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaHashEntry {
    pub md5: String,
    pub name: String,
    pub labels: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaProgress {
    pub total: u32,
    pub points_total: u32,
    pub earned: u32,
    pub points_earned: u32,
    pub earned_hardcore: u32,
    pub points_earned_hardcore: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaAchievement {
    pub id: u32,
    pub title: String,
    pub description: String,
    pub points: u32,
    /// Badge image name (`[0-9A-Za-z_]{1,32}`), empty when unusable.
    pub badge: String,
    pub order: u32,
    pub earned_at: Option<i64>,
    pub earned_hardcore_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaGameDetail {
    pub id: u32,
    pub title: String,
    /// In display order.
    pub achievements: Vec<RaAchievement>,
    pub earned: u32,
    pub earned_hardcore: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RaError {
    #[error("no RetroAchievements account is connected")]
    NoAccount,
    #[error("RetroAchievements refused the user or the key")]
    BadKey,
    #[error("RetroAchievements is unreachable")]
    Offline,
    #[error("RetroAchievements asked to slow down")]
    RateLimited,
    #[error("RetroAchievements answered in an unexpected format")]
    Format,
    #[error("network error: {0}")]
    Net(String),
}

impl RaError {
    /// The wire code (IPC, CLI `--json`).
    pub fn code(&self) -> &'static str {
        match self {
            RaError::NoAccount => "no-ra-account",
            RaError::BadKey => "bad-key",
            RaError::Offline => "offline",
            RaError::RateLimited => "rate-limited",
            RaError::Format => "ra-format",
            RaError::Net(_) => "net",
        }
    }

    fn of_net(e: NetError) -> RaError {
        match e {
            NetError::Offline(_) | NetError::Timeout => RaError::Offline,
            NetError::RateLimited { .. } => RaError::RateLimited,
            NetError::Status {
                status: 401 | 403, ..
            } => RaError::BadKey,
            // `Status` carries the URL without the key (query secrets are
            // added on the wire only).
            other => RaError::Net(other.to_string()),
        }
    }
}

/// Keeps what is stored of an account and its forgetting apart: a
/// [`RaPass`] taken before the account was read stores nothing once the
/// account was forgotten. The lock is held only while something is stored
/// or cleared, never during a request. It works inside one process: an
/// account forgotten by the command line does not end the app's passes, nor
/// the other way round.
#[derive(Debug, Default)]
pub struct RaGate(Mutex<u64>);

impl RaGate {
    fn epoch(&self) -> MutexGuard<'_, u64> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A pass for the account of now: take it before reading the account.
    pub fn pass(self: &Arc<Self>) -> RaPass {
        RaPass {
            started: *self.epoch(),
            gate: Arc::clone(self),
        }
    }

    /// Ends every pass taken so far, then runs `clear`; a store under way
    /// ends first, and none starts until `clear` is done.
    pub fn forget<R>(&self, clear: impl FnOnce() -> R) -> R {
        let mut epoch = self.epoch();
        *epoch += 1;
        clear()
    }
}

/// See [`RaGate`].
#[derive(Clone, Debug)]
pub struct RaPass {
    gate: Arc<RaGate>,
    started: u64,
}

impl RaPass {
    fn live(&self) -> bool {
        *self.gate.epoch() == self.started
    }

    fn store<R>(&self, put: impl FnOnce() -> R) -> Option<R> {
        let epoch = self.gate.epoch();
        (*epoch == self.started).then(put)
    }
}

/// The client: borrowed transport (a `PoliteHttp` with
/// `Limiter::new(1, RA_MIN_INTERVAL)` in the app) and cache.
pub struct RaClient<'a> {
    http: &'a dyn Http,
    cache: &'a Cache,
    account: Option<&'a RaAccount>,
    api: String,
    pass: Option<RaPass>,
}

impl<'a> RaClient<'a> {
    pub fn new(http: &'a dyn Http, cache: &'a Cache, account: Option<&'a RaAccount>) -> Self {
        RaClient {
            http,
            cache,
            account,
            api: RETROACHIEVEMENTS_API.to_string(),
            pass: None,
        }
    }

    /// Stores answers only while `pass` holds. Without one the account
    /// cannot be forgotten in this process (the command line).
    pub fn with_pass(mut self, pass: RaPass) -> Self {
        self.pass = Some(pass);
        self
    }

    /// Whether the account was not forgotten since the pass was taken.
    pub fn live(&self) -> bool {
        self.pass.as_ref().is_none_or(RaPass::live)
    }

    /// Runs `put`, which stores something asked for this account;
    /// [`RaError::NoAccount`], and nothing stored, once it was forgotten.
    /// `put` must not ask anything nor store through the client again.
    pub fn store<R>(&self, put: impl FnOnce() -> R) -> Result<R, RaError> {
        match &self.pass {
            Some(p) => p.store(put).ok_or(RaError::NoAccount),
            None => Ok(put()),
        }
    }

    /// Another API base (tests' mock server), ending in `/`.
    pub fn with_base(mut self, api: impl Into<String>) -> Self {
        let mut api = api.into();
        if !api.ends_with('/') {
            api.push('/');
        }
        self.api = api;
        self
    }

    /// Whether an account with a usable key and ULID is set: no request
    /// is made without one.
    pub fn has_account(&self) -> bool {
        self.ulid().is_ok()
    }

    fn key(&self) -> Result<&'a Secret, RaError> {
        match self.account {
            Some(a) if !a.key.expose().is_empty() => Ok(&a.key),
            _ => Err(RaError::NoAccount),
        }
    }

    fn ulid(&self) -> Result<String, RaError> {
        self.key()?;
        let u = self.account.map(|a| a.ulid.expose()).unwrap_or_default();
        if valid_ulid(u) {
            Ok(u.to_string())
        } else {
            Err(RaError::NoAccount)
        }
    }

    /// One GET of `API_<endpoint>.php?<query>` with the key; the parsed
    /// JSON body.
    fn fetch(&self, endpoint: &str, query: &str) -> Result<Value, RaError> {
        let key = self.key()?;
        let url = format!("{}API_{endpoint}.php?{query}", self.api);
        let req = HttpRequest::get(url)
            .query_secret("y", key.clone())
            .max_bytes(RA_MAX_BYTES);
        let resp = self.http.get(&req).map_err(RaError::of_net)?;
        match resp.status {
            200..=299 => {}
            401 | 403 => return Err(RaError::BadKey),
            429 => return Err(RaError::RateLimited),
            s => return Err(RaError::Net(format!("HTTP {s}"))),
        }
        let v: Value = serde_json::from_slice(&resp.body).map_err(|_| RaError::Format)?;
        if let Some(obj) = v.as_object() {
            if obj
                .keys()
                .any(|k| k.eq_ignore_ascii_case("error") || k.eq_ignore_ascii_case("errors"))
            {
                return Err(RaError::Format);
            }
        }
        Ok(v)
    }

    /// Fresh cached value of `(ns, key)`, if any.
    fn cached<T: serde::de::DeserializeOwned>(
        &self,
        ns: &str,
        key: &str,
        ttl: i64,
        now: i64,
    ) -> Option<T> {
        let stored = self.cache.get_json::<T>(ns, key).ok().flatten()?;
        (now - stored.fetched_at < ttl && stored.fetched_at <= now + 60).then_some(stored.value)
    }

    fn stale<T: serde::de::DeserializeOwned>(&self, ns: &str, key: &str) -> Option<T> {
        self.cache
            .get_json::<T>(ns, key)
            .ok()
            .flatten()
            .map(|s| s.value)
    }

    /// The profile of `user` (a name or a ULID), with the account's key:
    /// «Guardar y probar» and «Probar clave». Never cached.
    pub fn profile(&self, user: &str) -> Result<RaProfile, RaError> {
        let user = user.trim();
        if user.is_empty() || user.chars().count() > 64 {
            return Err(RaError::BadKey);
        }
        let q = format!("u={}", utf8_percent_encode(user, NON_ALPHANUMERIC));
        parse_profile(&self.fetch("GetUserProfile", &q)?)
    }

    /// Every game of `console` with its supported hashes (30 days).
    pub fn game_list(&self, console: RaConsole, now: i64) -> Result<Vec<RaGame>, RaError> {
        let key = console.0.to_string();
        if let Some(v) = self.cached(NS_LIST, &key, RA_TTL_LIST, now) {
            return Ok(v);
        }
        let got = self
            .fetch("GetGameList", &format!("i={}&h=1", console.0))
            .and_then(|v| parse_game_list(&v));
        self.store_or_stale(NS_LIST, &key, got)
    }

    /// The versions RetroAchievements supports for `game` (30 days).
    pub fn game_hashes(&self, game: u32, now: i64) -> Result<Vec<RaHashEntry>, RaError> {
        let key = game.to_string();
        if let Some(v) = self.cached(NS_HASHES, &key, RA_TTL_LIST, now) {
            return Ok(v);
        }
        let got = self
            .fetch("GetGameHashes", &format!("i={game}"))
            .and_then(|v| parse_game_hashes(&v));
        self.store_or_stale(NS_HASHES, &key, got)
    }

    /// The person's progress in `ids` (6 hours), asked ≤ 100 ids at a time.
    pub fn progress(&self, ids: &[u32], now: i64) -> Result<HashMap<u32, RaProgress>, RaError> {
        let ulid = self.ulid()?;
        let ids: Vec<u32> = ids
            .iter()
            .copied()
            .filter(|&i| i > 0)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut out = HashMap::new();
        for chunk in ids.chunks(RA_BATCH) {
            let list = chunk
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let key = format!("{ulid}:{}", short_sha1(&list));
            let part: HashMap<u32, RaProgress> =
                match self.cached(NS_PROGRESS, &key, RA_TTL_PROGRESS, now) {
                    Some(v) => v,
                    None => {
                        let got = self
                            .fetch("GetUserProgress", &format!("u={ulid}&i={list}"))
                            .and_then(|v| parse_progress(&v));
                        self.store_or_stale(NS_PROGRESS, &key, got)?
                    }
                };
            out.extend(part.into_iter().filter(|(id, _)| chunk.contains(id)));
        }
        Ok(out)
    }

    /// `game`'s achievements with the person's unlock dates (6 hours).
    pub fn game_progress(&self, game: u32, now: i64) -> Result<RaGameDetail, RaError> {
        let ulid = self.ulid()?;
        let key = format!("{ulid}:{game}");
        if let Some(v) = self.cached(NS_GAME, &key, RA_TTL_PROGRESS, now) {
            return Ok(v);
        }
        let got = self
            .fetch("GetGameInfoAndUserProgress", &format!("g={game}&u={ulid}"))
            .and_then(|v| parse_game_info(&v));
        self.store_or_stale(NS_GAME, &key, got)
    }

    /// Stores a fresh answer (not for an account forgotten while it was
    /// asked: [`RaError::NoAccount`]); offline, the last stored answer stands in.
    fn store_or_stale<T: Serialize + serde::de::DeserializeOwned>(
        &self,
        ns: &str,
        key: &str,
        got: Result<T, RaError>,
    ) -> Result<T, RaError> {
        match got {
            Ok(v) => {
                let _ = self.store(|| self.cache.put_json(ns, key, &v, None))?;
                Ok(v)
            }
            Err(RaError::Offline) => self.stale(ns, key).ok_or(RaError::Offline),
            Err(e) => Err(e),
        }
    }
}

/// The badge image URL of `badge`, when it is a plain badge name.
pub fn badge_url(badge: &str) -> Option<String> {
    valid_badge(badge).then(|| format!("{RETROACHIEVEMENTS_MEDIA}Badge/{badge}.png"))
}

/// The badge name of a URL [`badge_url`] made; `None` for anything else.
pub fn badge_of_url(url: &str) -> Option<&str> {
    url.strip_prefix(RETROACHIEVEMENTS_MEDIA)?
        .strip_prefix("Badge/")?
        .strip_suffix(".png")
        .filter(|b| valid_badge(b))
}

/// The game icon URL of an `ImageIcon` path kept by [`parse_game_list`].
pub fn icon_url(icon: &str) -> Option<String> {
    valid_icon(icon).then(|| format!("{RETROACHIEVEMENTS_MEDIA}{}", &icon[1..]))
}

/// Drops every cached RetroAchievements answer (lists, hashes, progress,
/// achievements): «Olvidar credenciales».
pub fn forget_cached(cache: &Cache) -> Result<usize, CacheError> {
    let mut n = 0;
    for ns in RA_NAMESPACES {
        n += cache.purge_kv(ns, None)?;
    }
    Ok(n)
}

fn short_sha1(s: &str) -> String {
    let d = Sha1::digest(s.as_bytes());
    d.iter().take(10).map(|b| format!("{b:02x}")).collect()
}

/// Crockford base32, 26 characters.
pub fn valid_ulid(s: &str) -> bool {
    s.len() == 26
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b.is_ascii_uppercase() && !b"ILOU".contains(&b)))
}

fn valid_badge(s: &str) -> bool {
    (1..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `/Images/<digits>.png`.
fn valid_icon(s: &str) -> bool {
    s.strip_prefix("/Images/")
        .and_then(|r| r.strip_suffix(".png"))
        .is_some_and(|d| (1..=12).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
}

fn field<'v>(o: &'v Map<String, Value>, name: &str) -> Option<&'v Value> {
    o.get(name)
}

/// A non-negative count, from a number or a numeric string, clamped to u32.
fn count(v: Option<&Value>) -> u32 {
    let n = match v {
        Some(Value::Number(n)) => n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64)),
        Some(Value::String(s)) => s.trim().parse::<u64>().ok(),
        _ => None,
    };
    n.map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
}

fn text(v: Option<&Value>, max: usize) -> Option<String> {
    v.and_then(Value::as_str).and_then(|s| clean_text(s, max))
}

fn md5_hex(v: &Value) -> Option<String> {
    let s = v.as_str()?.trim();
    (s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_ascii_lowercase())
}

/// `API_GetUserProfile`.
pub fn parse_profile(v: &Value) -> Result<RaProfile, RaError> {
    let o = v.as_object().ok_or(RaError::Format)?;
    let user = text(field(o, "User"), 64).ok_or(RaError::Format)?;
    let ulid = field(o, "ULID")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| valid_ulid(u))
        .ok_or(RaError::Format)?;
    Ok(RaProfile {
        user,
        ulid: ulid.to_string(),
    })
}

/// `API_GetGameList` (`h=1`).
pub fn parse_game_list(v: &Value) -> Result<Vec<RaGame>, RaError> {
    let arr = v.as_array().ok_or(RaError::Format)?;
    Ok(arr
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|o| {
            let id = count(field(o, "ID"));
            let title = text(field(o, "Title"), 255)?;
            (id > 0).then(|| RaGame {
                id,
                title,
                achievements: count(field(o, "NumAchievements")),
                points: count(field(o, "Points")),
                icon: field(o, "ImageIcon")
                    .and_then(Value::as_str)
                    .filter(|s| valid_icon(s))
                    .map(str::to_string),
                hashes: field(o, "Hashes")
                    .and_then(Value::as_array)
                    .map(|h| h.iter().filter_map(md5_hex).collect())
                    .unwrap_or_default(),
            })
        })
        .collect())
}

/// `API_GetGameHashes` (`PatchUrl` never read).
pub fn parse_game_hashes(v: &Value) -> Result<Vec<RaHashEntry>, RaError> {
    let arr = v
        .as_object()
        .and_then(|o| field(o, "Results"))
        .and_then(Value::as_array)
        .ok_or(RaError::Format)?;
    Ok(arr
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|o| {
            Some(RaHashEntry {
                md5: field(o, "MD5").and_then(md5_hex)?,
                name: text(field(o, "Name"), 255)?,
                labels: field(o, "Labels")
                    .and_then(Value::as_array)
                    .map(|l| l.iter().filter_map(|x| text(Some(x), 32)).take(8).collect())
                    .unwrap_or_default(),
            })
        })
        .collect())
}

/// `API_GetUserProgress`: earned never exceeds total.
pub fn parse_progress(v: &Value) -> Result<HashMap<u32, RaProgress>, RaError> {
    let o = v.as_object().ok_or(RaError::Format)?;
    Ok(o.iter()
        .filter_map(|(k, p)| {
            let id: u32 = k.trim().parse().ok().filter(|&i| i > 0)?;
            let p = p.as_object()?;
            let total = count(field(p, "NumPossibleAchievements"));
            let points_total = count(field(p, "PossibleScore"));
            Some((
                id,
                RaProgress {
                    total,
                    points_total,
                    earned: count(field(p, "NumAchieved")).min(total),
                    points_earned: count(field(p, "ScoreAchieved")).min(points_total),
                    earned_hardcore: count(field(p, "NumAchievedHardcore")).min(total),
                    points_earned_hardcore: count(field(p, "ScoreAchievedHardcore"))
                        .min(points_total),
                },
            ))
        })
        .collect())
}

/// `API_GetGameInfoAndUserProgress` (`MemAddr` never read).
pub fn parse_game_info(v: &Value) -> Result<RaGameDetail, RaError> {
    let o = v.as_object().ok_or(RaError::Format)?;
    let id = count(field(o, "ID"));
    if id == 0 {
        return Err(RaError::Format);
    }
    let title = text(field(o, "Title"), 255).unwrap_or_default();
    let mut achievements: Vec<RaAchievement> = field(o, "Achievements")
        .and_then(Value::as_object)
        .map(|m| {
            m.values()
                .filter_map(Value::as_object)
                .filter_map(|a| {
                    let id = count(field(a, "ID"));
                    (id > 0).then(|| RaAchievement {
                        id,
                        title: text(field(a, "Title"), 255).unwrap_or_default(),
                        description: text(field(a, "Description"), 1000).unwrap_or_default(),
                        points: count(field(a, "Points")),
                        badge: field(a, "BadgeName")
                            .and_then(Value::as_str)
                            .filter(|b| valid_badge(b))
                            .unwrap_or_default()
                            .to_string(),
                        order: count(field(a, "DisplayOrder")),
                        earned_at: field(a, "DateEarned")
                            .and_then(Value::as_str)
                            .and_then(parse_ra_date),
                        earned_hardcore_at: field(a, "DateEarnedHardcore")
                            .and_then(Value::as_str)
                            .and_then(parse_ra_date),
                    })
                })
                .take(10_000)
                .collect()
        })
        .unwrap_or_default();
    achievements.sort_by_key(|a| (a.order, a.id));
    let n = u32::try_from(achievements.len()).unwrap_or(u32::MAX);
    let earned_count = achievements
        .iter()
        .filter(|a| a.earned_at.is_some())
        .count() as u32;
    let earned_hc_count = achievements
        .iter()
        .filter(|a| a.earned_hardcore_at.is_some())
        .count() as u32;
    let or_count = |name: &str, fallback: u32| match field(o, name) {
        Some(v) if !v.is_null() => count(Some(v)).min(n),
        _ => fallback,
    };
    Ok(RaGameDetail {
        id,
        title,
        earned: or_count("NumAwardedToUser", earned_count),
        earned_hardcore: or_count("NumAwardedToUserHardcore", earned_hc_count),
        achievements,
    })
}

/// `YYYY-MM-DD HH:MM:SS` (UTC, as the API answers) as Unix seconds, read
/// by character positions; anything else is `None`.
pub fn parse_ra_date(s: &str) -> Option<i64> {
    let c: Vec<char> = s.trim().chars().collect();
    if c.len() != 19 || c[4] != '-' || c[7] != '-' || !matches!(c[10], ' ' | 'T') {
        return None;
    }
    if c[13] != ':' || c[16] != ':' {
        return None;
    }
    let num = |from: usize, len: usize| -> Option<u32> {
        c[from..from + len]
            .iter()
            .try_fold(0u32, |acc, ch| ch.to_digit(10).map(|d| acc * 10 + d))
    };
    let (year, month, day) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (h, m, sec) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if year < 1970 || day == 0 || day > days_in || h > 23 || m > 59 || sec > 59 {
        return None;
    }
    let days = crate::time::days_from_civil(i64::from(year), month, day);
    Some(days * 86_400 + i64::from(h) * 3600 + i64::from(m) * 60 + i64::from(sec))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing can be forgotten between the check of a pass and what it
    /// stores, nor stored while the data is being cleared.
    #[test]
    fn storing_and_forgetting_never_interleave() {
        let gate = Arc::new(RaGate::default());
        let old = gate.pass();
        assert_eq!(old.store(|| gate.0.try_lock().is_err()), Some(true));
        assert!(gate.forget(|| gate.0.try_lock().is_err()));
        assert!(!old.live());
        assert_eq!(old.store(|| ()), None);
        assert_eq!(gate.pass().store(|| ()), Some(()));
    }
}
