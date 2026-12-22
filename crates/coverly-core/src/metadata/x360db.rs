//! x360db: names, studios and genres of Xbox 360 games by title id (block
//! 3.1, tanda 2 N16). One small file per game, asked only for a game the
//! person refreshes. Its description and its artwork belong to others and
//! the project has no licence, so neither is ever kept or asked for. Its
//! date is when the digital shop put the game on sale, often years after
//! the disc: it is not a release date and is left out. Off by default.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{validate, FieldId, FieldRow, FieldValue, SourceId};
use crate::cache::Cache;
use crate::net::{Http, HttpRequest};
use crate::sources::{clean_text, SourceError};
use crate::time::now_unix;

pub const ID: &str = "x360db";

/// Cache namespace, by title id.
const NS: &str = "x360db-1";
/// How long an answer, also «not there», is kept.
pub const TTL_SECS: i64 = 30 * 24 * 60 * 60;
const MAX_BYTES: u64 = 256 * 1024;

/// What is kept of one game.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct X360Game {
    pub title: String,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    pub genres: Vec<String>,
}

impl X360Game {
    fn parse(v: &Value) -> Option<X360Game> {
        let text = |v: &Value, max: usize| clean_text(v.as_str()?, max);
        let title = &v["title"];
        Some(X360Game {
            title: text(&title["full"], 256).or_else(|| text(&title["reduced"], 256))?,
            developer: text(&v["developer"], 128),
            publisher: text(&v["publisher"], 128),
            genres: v["genre"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|g| text(g, 64))
                .take(12)
                .collect(),
        })
    }

    pub fn rows(&self, now: i64) -> Vec<FieldRow> {
        let row = |field: FieldId, v: Option<FieldValue>| {
            v.and_then(|v| validate(field, "", v).ok())
                .map(|v| FieldRow::new(field, "", SourceId::X360db, v, now))
        };
        let list = |items: Vec<String>| (!items.is_empty()).then_some(FieldValue::List { items });
        [
            row(
                FieldId::Title,
                Some(FieldValue::Text {
                    text: self.title.clone(),
                }),
            ),
            row(
                FieldId::Developer,
                list(self.developer.clone().into_iter().collect()),
            ),
            row(
                FieldId::Publisher,
                list(self.publisher.clone().into_iter().collect()),
            ),
            row(FieldId::Genres, list(self.genres.clone())),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

pub struct X360dbSource<'a> {
    http: &'a dyn Http,
    cache: &'a Cache,
    base: String,
}

impl<'a> X360dbSource<'a> {
    pub fn new(http: &'a dyn Http, cache: &'a Cache, base: &str) -> Self {
        X360dbSource {
            http,
            cache,
            base: base.trim_end_matches('/').to_string(),
        }
    }

    /// The game of a title id; one that is not 8 hexadecimal digits is
    /// never sent.
    pub fn find(&self, title_id: &str) -> Result<Option<X360Game>, SourceError> {
        let id = title_id.trim().to_ascii_uppercase();
        if id.len() != 8 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(None);
        }
        if let Ok(Some(kept)) = self.cache.get_json::<Option<X360Game>>(NS, &id) {
            if now_unix() - kept.fetched_at < TTL_SECS {
                return Ok(kept.value);
            }
        }
        let resp = self.http.get(
            &HttpRequest::get(format!("{}/titles/{id}/info.json", self.base))
                .same_host_redirects()
                .max_bytes(MAX_BYTES),
        )?;
        let game = match resp.status {
            404 => None,
            200..=299 => {
                let v: Value = serde_json::from_slice(&resp.body).map_err(|_| bad())?;
                Some(X360Game::parse(&v).ok_or_else(bad)?)
            }
            _ => return Err(bad()),
        };
        let _ = self.cache.put_json(NS, &id, &game, None);
        Ok(game)
    }
}

fn bad() -> SourceError {
    SourceError::BadResponse {
        source: ID.into(),
        detail: "unexpected answer".into(),
    }
}
