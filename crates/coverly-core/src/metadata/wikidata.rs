//! Wikidata as a bridge (block 3.1, tanda 2 §5.2): from the title id of a
//! Switch game or the content id of a PlayStation one to its SteamGridDB,
//! Steam, IGDB and Microsoft Store ids, its title, companies and date.
//! CC0 data. Off unless the person turns it on: the ids asked are those of
//! their games.
//!
//! One request at a time with `maxlag`, as Wikimedia asks. The answer
//! formats were confirmed live on 2026-12-22 (`tests/fixtures/wikidata`);
//! so was the 300-character limit of a search, hence [`MAX_SEARCH_CHARS`].

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::fields::{validate, FieldId, FieldValue, PartialDate};
use super::source::{FieldRow, GameIdKind, SourceId};
use crate::cache::Cache;
use crate::consoles::{switch_base, TitleKind};
use crate::identify::title_ids::TitleIds;
use crate::net::hosts::{WIKIDATA_AGENT, WIKIDATA_API, WIKIDATA_SPARQL};
use crate::net::{host_of, Http, HttpRequest, HttpResponse, Limiter, NetError};
use crate::sources::{clean_text, SourceError};
use crate::time::now_unix;

/// Source id, in settings and notes.
pub const ID: &str = "wikidata";
const NS: &str = "wikidata-2";
/// How long an answer is kept, «nothing» included.
pub const TTL_SECS: i64 = 30 * 24 * 60 * 60;
/// Most ids in one search, and the longest search the server takes (300).
const SEARCH_IDS: usize = 20;
const MAX_SEARCH_CHARS: usize = 280;
/// From this many ids waiting, SPARQL asks for them in far fewer requests.
pub const SPARQL_FROM: usize = 40;
const SPARQL_IDS: usize = 100;
/// Items per `wbgetentities`: one well-known game alone is 240 KB.
const ENTITIES: usize = 10;
const LABELS: usize = 50;
/// The titles asked for: the languages the app speaks, so an answer kept
/// for one of them also serves the other.
const LANGS: &str = "es|en";
const MAX_JSON_BYTES: u64 = 8 * 1024 * 1024;
const MAX_WAIT: Duration = Duration::from_secs(60);
/// Tries of one request the server puts off with `maxlag`.
const LAG_TRIES: usize = 3;

const SWITCH: &[&str] = &["P11072"];
/// PlayStation Store ids: America, Europe, Japan.
const PLAYSTATION: &[&str] = &["P5944", "P5971", "P5999"];

fn properties(system: &str) -> Option<&'static [&'static str]> {
    Some(match system {
        "switch" => SWITCH,
        "ps3" | "ps4" | "ps5" | "psvita" | "psp" => PLAYSTATION,
        _ => return None,
    })
}

/// Whether Wikidata can be asked about the games of `system`.
pub fn has_bridge(system: &str) -> bool {
    properties(system).is_some()
}

#[derive(Clone, Debug)]
pub struct WikidataConfig {
    pub api: String,
    pub sparql: String,
    pub ttl_secs: i64,
    /// Between two requests.
    pub min_interval: Duration,
    /// The language of titles, before English. An answer is kept with the
    /// titles of every language of the app ([`LANGS`]), whichever asked.
    pub ui_lang: String,
}

impl Default for WikidataConfig {
    fn default() -> Self {
        WikidataConfig {
            api: WIKIDATA_API.into(),
            sparql: WIKIDATA_SPARQL.into(),
            ttl_secs: TTL_SECS,
            min_interval: Duration::from_secs(1),
            ui_lang: "en".into(),
        }
    }
}

/// One game to look for, by the id its header holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WikidataAsk {
    pub system: String,
    pub id: String,
    pub kind: TitleKind,
}

impl WikidataAsk {
    /// The question for a game of `system` with `ids`, if it has the id
    /// Wikidata knows.
    pub fn of(system: &str, ids: &TitleIds) -> Option<WikidataAsk> {
        let id = match system {
            "switch" => ids.title_id.as_deref(),
            _ => ids.content_id.as_deref(),
        }?;
        let ask = WikidataAsk {
            system: system.to_string(),
            id: id.to_string(),
            kind: ids.kind,
        };
        ask.key().is_some().then_some(ask)
    }

    /// The properties to look in and the id in Wikidata's form; `None` for
    /// one that is never sent: an odd shape, or an update or DLC of a
    /// console whose DLC has an id of its own.
    fn key(&self) -> Option<(&'static [&'static str], String)> {
        let props = properties(&self.system)?;
        let id = self.id.trim().to_ascii_uppercase();
        if props == SWITCH {
            if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            // An update or DLC is asked for by its game.
            let n = u64::from_str_radix(&id, 16).ok()?;
            return Some((props, format!("{:016X}", switch_base(n))));
        }
        let plain = (1..=40).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        (plain && matches!(self.kind, TitleKind::Base | TitleKind::Demo)).then_some((props, id))
    }
}

/// What Wikidata says about one game.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikidataGame {
    pub qid: String,
    /// (language, title)
    pub labels: Vec<(String, String)>,
    pub publisher: Vec<String>,
    pub developer: Vec<String>,
    pub date: Option<PartialDate>,
    pub ids: Vec<(GameIdKind, String)>,
    /// IGDB's name in an address, not its number: never stored as an id.
    pub igdb_slug: Option<String>,
}

impl WikidataGame {
    /// The sheet rows, with the title in `lang`, then English.
    pub fn rows(&self, lang: &str, now: i64) -> Vec<FieldRow> {
        let row = |field: FieldId, v: Option<FieldValue>| {
            v.and_then(|v| validate(field, "", v).ok())
                .map(|v| FieldRow::new(field, "", SourceId::Wikidata, v, now))
        };
        let list = |items: &[String]| {
            (!items.is_empty()).then(|| FieldValue::List {
                items: items.to_vec(),
            })
        };
        let title = [lang, "en"]
            .iter()
            .find_map(|l| self.labels.iter().find(|(k, _)| k == l))
            .or_else(|| self.labels.first())
            .map(|(_, t)| FieldValue::Text { text: t.clone() });
        [
            row(FieldId::Title, title),
            row(FieldId::Developer, list(&self.developer)),
            row(FieldId::Publisher, list(&self.publisher)),
            row(
                FieldId::ReleaseDate,
                self.date.map(|date| FieldValue::Date { date }),
            ),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// What [`WikidataSource::find_many`] found.
#[derive(Debug, Default)]
pub struct WikidataFound {
    /// By the id as asked.
    pub games: BTreeMap<String, WikidataGame>,
    /// Why the rest was not asked; `games` holds what was known by then.
    pub failed: Option<SourceError>,
}

pub struct WikidataSource<'a> {
    http: &'a dyn Http,
    cache: &'a Cache,
    cfg: WikidataConfig,
    limiter: Arc<Limiter>,
    /// The server asked for a rest: nothing more is asked in this run.
    stopped: AtomicBool,
}

impl<'a> WikidataSource<'a> {
    pub fn new(http: &'a dyn Http, cache: &'a Cache, cfg: WikidataConfig) -> Self {
        WikidataSource {
            http,
            cache,
            limiter: Limiter::new(1, cfg.min_interval),
            cfg,
            stopped: AtomicBool::new(false),
        }
    }

    /// The title language of this run.
    pub fn lang(&self) -> &str {
        &self.cfg.ui_lang
    }

    /// The game behind one id.
    pub fn find(&self, ask: &WikidataAsk) -> Result<Option<WikidataGame>, SourceError> {
        let mut found = self.find_many(std::slice::from_ref(ask));
        match found.failed {
            Some(e) => Err(e),
            None => Ok(found.games.remove(&ask.id)),
        }
    }

    /// The games behind many ids. An id nobody has, or that two items
    /// share, is absent. Answers are kept [`TTL_SECS`].
    pub fn find_many(&self, asks: &[WikidataAsk]) -> WikidataFound {
        // By (properties, id in Wikidata's form): what this run needs.
        let mut found: BTreeMap<(&'static str, String), Option<WikidataGame>> = BTreeMap::new();
        let mut waiting: BTreeMap<&'static str, (&'static [&'static str], BTreeSet<String>)> =
            BTreeMap::new();
        for (props, id) in asks.iter().filter_map(WikidataAsk::key) {
            let key = (props[0], id.clone());
            if found.contains_key(&key) {
                continue;
            }
            match self
                .cache
                .get_json::<Option<WikidataGame>>(NS, &cache_key(props, &id))
            {
                Ok(Some(s)) if now_unix() - s.fetched_at < self.cfg.ttl_secs => {
                    found.insert(key, s.value);
                }
                _ => {
                    waiting
                        .entry(props[0])
                        .or_insert_with(|| (props, BTreeSet::new()))
                        .1
                        .insert(id);
                }
            }
        }
        let mut failed = None;
        'asking: for (first, (props, ids)) in waiting {
            let ids: Vec<String> = ids.into_iter().collect();
            // A group at a time, each kept as soon as it is known: a stop
            // half way loses nothing.
            for group in ids.chunks(SPARQL_IDS) {
                let games = match self.ask(props, group, ids.len() >= SPARQL_FROM) {
                    Ok(g) => g,
                    // What is already known still serves.
                    Err(e) => {
                        failed = Some(e);
                        break 'asking;
                    }
                };
                for id in group {
                    let game = games.get(id).cloned();
                    let _ = self.cache.put_json(NS, &cache_key(props, id), &game, None);
                    found.insert((first, id.clone()), game);
                }
            }
        }
        let games = asks
            .iter()
            .filter_map(|a| {
                let (props, id) = a.key()?;
                let game = found.get(&(props[0], id))?.clone()?;
                Some((a.id.clone(), game))
            })
            .collect();
        WikidataFound { games, failed }
    }

    /// The items of `ids`, by id.
    fn ask(
        &self,
        props: &[&str],
        ids: &[String],
        sparql: bool,
    ) -> Result<BTreeMap<String, WikidataGame>, SourceError> {
        let mut qids: BTreeSet<String> = BTreeSet::new();
        if sparql {
            qids.extend(self.sparql(props, ids)?);
        } else {
            for query in searches(props, ids) {
                qids.extend(self.search(&query)?);
            }
        }
        let qids: Vec<String> = qids.into_iter().collect();
        let mut items: Vec<Item> = Vec::new();
        for some in qids.chunks(ENTITIES) {
            let v = self.entities(some, "labels|claims")?;
            items.extend(some.iter().filter_map(|q| parse_item(q, &v["entities"][q])));
        }
        let mut by_id: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (n, item) in items.iter().enumerate() {
            for id in ids {
                let has = props
                    .iter()
                    .any(|p| item.claims.get(*p).is_some_and(|v| v.contains(id)));
                if has {
                    by_id.entry(id.clone()).or_default().push(n);
                }
            }
        }
        // One id, one game: two items sharing it say nothing.
        by_id.retain(|_, n| n.len() == 1);
        let used: BTreeSet<usize> = by_id.values().flatten().copied().collect();
        let companies: Vec<String> = used
            .iter()
            .flat_map(|n| items[*n].publisher.iter().chain(&items[*n].developer))
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        for some in companies.chunks(LABELS) {
            let v = self.entities(some, "labels")?;
            for q in some {
                let labels = labels_of(&v["entities"][q]);
                let name = labels
                    .iter()
                    .find(|(l, _)| l == "en")
                    .or_else(|| labels.first());
                if let Some((_, name)) = name {
                    names.insert(q.clone(), name.clone());
                }
            }
        }
        Ok(by_id
            .into_iter()
            .map(|(id, n)| (id, items[n[0]].game(&names)))
            .collect())
    }

    fn search(&self, query: &str) -> Result<Vec<String>, SourceError> {
        let v = self.api(&[
            ("action", "query"),
            ("list", "search"),
            ("srsearch", query),
            ("srnamespace", "0"),
            ("srlimit", "50"),
            ("srprop", ""),
        ])?;
        Ok(v["query"]["search"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| GameIdKind::Wikidata.validate(r.get("title")?.as_str()?))
            .take(SEARCH_IDS * 2)
            .collect())
    }

    fn entities(&self, qids: &[String], props: &str) -> Result<Value, SourceError> {
        self.api(&[
            ("action", "wbgetentities"),
            ("ids", &qids.join("|")),
            ("props", props),
            ("languages", LANGS),
        ])
    }

    fn sparql(&self, props: &[&str], ids: &[String]) -> Result<Vec<String>, SourceError> {
        // Every id passed `WikidataAsk::key`: no quote can close the string.
        let values: String = ids.iter().map(|i| format!("\"{i}\" ")).collect();
        // Every statement not withdrawn, like the search: `wdt:` would see
        // only the preferred edition of a game with several.
        let any: Vec<String> = props
            .iter()
            .map(|p| format!("{{ ?item p:{p} ?s . ?s ps:{p} ?id }}"))
            .collect();
        let query = format!(
            "SELECT DISTINCT ?item WHERE {{ VALUES ?id {{ {values}}} {} \
             MINUS {{ ?s wikibase:rank wikibase:DeprecatedRank }} }}",
            any.join(" UNION ")
        );
        let url = format!("{}?format=json&query={}", self.cfg.sparql, enc(&query));
        let v = json(&self.send(&url)?)?;
        Ok(v["results"]["bindings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| {
                let uri = b["item"]["value"].as_str()?;
                GameIdKind::Wikidata.validate(uri.rsplit('/').next()?)
            })
            .take(SPARQL_IDS * 4)
            .collect())
    }

    /// One call of the action API; a lagging server is waited for.
    fn api(&self, params: &[(&str, &str)]) -> Result<Value, SourceError> {
        let mut url = format!("{}?format=json&maxlag=5", self.cfg.api);
        for (k, v) in params {
            url.push_str(&format!("&{k}={}", enc(v)));
        }
        for left in (0..LAG_TRIES).rev() {
            let resp = self.send(&url)?;
            let v = json(&resp)?;
            match v["error"]["code"].as_str() {
                None => return Ok(v),
                Some("maxlag") if left > 0 => {
                    let wait = resp.retry_after.unwrap_or(Duration::from_secs(5));
                    std::thread::sleep(wait.min(MAX_WAIT));
                }
                Some("maxlag") => break,
                Some(code) => return Err(bad(code)),
            }
        }
        self.stopped.store(true, Ordering::SeqCst);
        Err(self.resting())
    }

    /// The error of a source that asked for a rest.
    fn resting(&self) -> SourceError {
        SourceError::Net(NetError::RateLimited {
            host: host_of(&self.cfg.api),
            status: 429,
            retry_after: None,
        })
    }

    fn send(&self, url: &str) -> Result<HttpResponse, SourceError> {
        if self.stopped.load(Ordering::SeqCst) {
            return Err(self.resting());
        }
        // Without the question: it lists the ids of the person's games.
        let public = url.split('?').next().unwrap_or_default().to_string();
        let resp = {
            let _turn = self.limiter.acquire();
            self.http.get(
                &HttpRequest::get(url)
                    .same_host_redirects()
                    .max_bytes(MAX_JSON_BYTES)
                    .agent_suffix(WIKIDATA_AGENT),
            )
        };
        match resp {
            Ok(r) if (200..300).contains(&r.status) => Ok(r),
            Ok(r) => Err(NetError::Status {
                status: r.status,
                url: public,
            }
            .into()),
            Err(e) => {
                if matches!(e, NetError::RateLimited { .. }) {
                    self.stopped.store(true, Ordering::SeqCst);
                }
                Err(match e {
                    NetError::Status { status, .. } => NetError::Status {
                        status,
                        url: public,
                    },
                    NetError::Offline(m) => NetError::Offline(m.replace(url, &public)),
                    NetError::Invalid(m) => NetError::Invalid(m.replace(url, &public)),
                    NetError::Insecure(_) => NetError::Insecure(public),
                    other => other,
                }
                .into())
            }
        }
    }
}

fn cache_key(props: &[&str], id: &str) -> String {
    format!("{}/{id}", props[0])
}

fn enc(s: &str) -> String {
    utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

fn bad(detail: &str) -> SourceError {
    SourceError::BadResponse {
        source: ID.into(),
        detail: clean_text(detail, 80).unwrap_or_default(),
    }
}

fn json(r: &HttpResponse) -> Result<Value, SourceError> {
    serde_json::from_slice(&r.body).map_err(|_| bad("not JSON"))
}

/// The searches that ask for `ids`: at most [`SEARCH_IDS`] each, within
/// the length the server takes.
fn searches(props: &[&str], ids: &[String]) -> Vec<String> {
    const HEAD: &str = "haswbstatement:";
    let mut out: Vec<String> = Vec::new();
    let mut count = 0;
    for id in ids {
        let clause: Vec<String> = props.iter().map(|p| format!("{p}={id}")).collect();
        let clause = clause.join("|");
        match out.last_mut() {
            Some(q) if count < SEARCH_IDS && q.len() + 1 + clause.len() <= MAX_SEARCH_CHARS => {
                q.push('|');
                q.push_str(&clause);
                count += 1;
            }
            _ => {
                out.push(format!("{HEAD}{clause}"));
                count = 1;
            }
        }
    }
    out
}

/// One item, reduced to what is used.
struct Item {
    qid: String,
    labels: Vec<(String, String)>,
    /// Text claims by property: the ids.
    claims: BTreeMap<String, Vec<String>>,
    publisher: Vec<String>,
    developer: Vec<String>,
    date: Option<PartialDate>,
}

fn labels_of(entity: &Value) -> Vec<(String, String)> {
    entity["labels"]
        .as_object()
        .into_iter()
        .flatten()
        .take(8)
        .filter_map(|(lang, v)| {
            Some((
                clean_text(lang, 12)?,
                clean_text(v.get("value")?.as_str()?, 256)?,
            ))
        })
        .collect()
}

/// The values of property `p` stated with `rank`.
fn ranked<'v>(entity: &'v Value, p: &str, rank: &str) -> Vec<&'v Value> {
    entity["claims"][p]
        .as_array()
        .into_iter()
        .flatten()
        .take(64)
        .filter(|c| c["rank"].as_str() == Some(rank))
        .filter_map(|c| c["mainsnak"]["datavalue"].get("value"))
        .collect()
}

/// The values of property `p`: the preferred ones when there are any, else
/// every one not withdrawn.
fn values<'v>(entity: &'v Value, p: &str) -> Vec<&'v Value> {
    let best = ranked(entity, p, "preferred");
    if best.is_empty() {
        ranked(entity, p, "normal")
    } else {
        best
    }
}

/// Every value of property `p` not withdrawn: a game has one store id per
/// edition or region, and any of them may be the one asked.
fn every_value<'v>(entity: &'v Value, p: &str) -> Vec<&'v Value> {
    let mut all = ranked(entity, p, "preferred");
    all.extend(ranked(entity, p, "normal"));
    all
}

fn parse_item(qid: &str, entity: &Value) -> Option<Item> {
    entity.get("claims")?;
    let text = |v: Vec<&Value>| -> Vec<String> {
        v.into_iter()
            .filter_map(|v| clean_text(v.as_str()?, 100))
            .collect()
    };
    let mut claims = BTreeMap::new();
    for p in SWITCH.iter().chain(PLAYSTATION) {
        claims.insert(p.to_string(), text(every_value(entity, p)));
    }
    for p in ["P12561", "P1733", "P5885", "P5794"] {
        claims.insert(p.to_string(), text(values(entity, p)));
    }
    let companies = |p: &str| -> Vec<String> {
        values(entity, p)
            .into_iter()
            .filter_map(|v| GameIdKind::Wikidata.validate(v["id"].as_str()?))
            .take(4)
            .collect()
    };
    // A date per platform or country says nothing about this copy.
    let date = match values(entity, "P577").as_slice() {
        [one] => date_of(one),
        _ => None,
    };
    Some(Item {
        qid: qid.to_string(),
        labels: labels_of(entity),
        claims,
        publisher: companies("P123"),
        developer: companies("P178"),
        date,
    })
}

/// `+2017-03-03T00:00:00Z` with its precision: 11 day, 10 month, 9 year.
fn date_of(v: &Value) -> Option<PartialDate> {
    let day = v["time"].as_str()?.strip_prefix('+')?.split('T').next()?;
    let mut parts = day.split('-').map(|p| p.parse::<u16>().ok());
    let year = parts.next()??;
    let month = parts.next().flatten().and_then(|m| u8::try_from(m).ok());
    let day = parts.next().flatten().and_then(|d| u8::try_from(d).ok());
    match v["precision"].as_u64()? {
        11 => PartialDate::new(year, month, day),
        10 => PartialDate::new(year, month, None),
        9 => PartialDate::new(year, None, None),
        _ => None,
    }
}

impl Item {
    fn game(&self, names: &BTreeMap<String, String>) -> WikidataGame {
        // More than one id of a kind (editions, a bundle) is no id at all.
        let one = |p: &str| match self.claims.get(p).map(Vec::as_slice) {
            Some([v]) => Some(v.as_str()),
            _ => None,
        };
        let mut ids = vec![(GameIdKind::Wikidata, self.qid.clone())];
        for (kind, p) in [
            (GameIdKind::Steamgriddb, "P12561"),
            (GameIdKind::Steam, "P1733"),
            (GameIdKind::Store, "P5885"),
        ] {
            if let Some(v) = one(p).and_then(|v| kind.validate(v)) {
                ids.push((kind, v));
            }
        }
        let named = |q: &[String]| q.iter().filter_map(|q| names.get(q).cloned()).collect();
        WikidataGame {
            qid: self.qid.clone(),
            labels: self.labels.clone(),
            publisher: named(&self.publisher),
            developer: named(&self.developer),
            date: self.date,
            ids,
            igdb_slug: one("P5794").and_then(valid_slug),
        }
    }
}

/// An IGDB slug: small letters, digits and hyphens.
pub(crate) fn valid_slug(s: &str) -> Option<String> {
    ((1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
    .then(|| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_stay_within_the_servers_length() {
        let ids: Vec<String> = (0..25).map(|n| format!("{n:016X}")).collect();
        let q = searches(SWITCH, &ids);
        assert!(q.iter().all(|q| q.len() <= MAX_SEARCH_CHARS), "{q:?}");
        assert_eq!(q.len(), 3, "eleven Switch ids fit in one");
        assert_eq!(
            q.iter()
                .map(|q| q.matches("P11072=").count())
                .sum::<usize>(),
            25
        );
        // A content id takes three clauses, never split in two searches.
        let ids: Vec<String> = (0..3)
            .map(|n| format!("UP0000-CUSA0000{n}_00-0000000000000000"))
            .collect();
        for q in searches(PLAYSTATION, &ids) {
            assert_eq!(q.matches('=').count() % 3, 0, "{q}");
        }
    }

    #[test]
    fn a_date_keeps_its_precision() {
        let d = |time: &str, precision: u64| {
            date_of(&serde_json::json!({ "time": time, "precision": precision }))
        };
        assert_eq!(
            d("+2017-03-03T00:00:00Z", 11),
            PartialDate::new(2017, Some(3), Some(3))
        );
        assert_eq!(
            d("+2017-03-00T00:00:00Z", 10),
            PartialDate::new(2017, Some(3), None)
        );
        assert_eq!(
            d("+2017-00-00T00:00:00Z", 9),
            PartialDate::new(2017, None, None)
        );
        assert_eq!(d("+2017-00-00T00:00:00Z", 8), None);
        assert_eq!(d("-0100-00-00T00:00:00Z", 9), None);
        assert_eq!(d("ayer", 11), None);
    }
}
