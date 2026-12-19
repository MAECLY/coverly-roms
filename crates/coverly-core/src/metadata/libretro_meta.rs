//! libretro-database `metadat/` field files, fetched per (field, system)
//! on demand and cached like DATs: 30 days, conditional GET, a 404
//! remembered, one try per process (tanda B B7). Each file maps a CRC32 or
//! a serial to one value: `game ( comment "<name>" genre "<value>" rom (
//! crc <CRC> ) )`. They use `comment`, not `name`, so they need their own
//! reader.

use std::collections::HashMap;
use std::sync::Mutex;

use super::fields::{validate, FieldId, FieldValue, PartialDate};
use super::source::{FieldRow, SourceId};
use crate::cache::{now_unix, Cache};
use crate::identify::dat::{
    block_end, crc_hex, encode_path, normalise_serial, tokenize, DatError, DatStatus, Tok,
    DAT_TTL_SECS,
};
use crate::net::{Http, HttpRequest, NetError};
use crate::sources::clean_text;
use crate::systems::{is_safe_repo_path, System};

/// The `metadat/` folders a sheet reads.
pub const METADAT_FIELDS: [&str; 8] = [
    "genre",
    "developer",
    "publisher",
    "franchise",
    "releaseyear",
    "releasemonth",
    "maxusers",
    "esrb",
];

/// Largest `metadat/` file read (the biggest are a few MB).
const MAX_METADAT_BYTES: u64 = 16 * 1024 * 1024;
const NS: &str = "metadat-meta";

/// One line of a field file: the value for a CRC32 or a serial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadatRow {
    pub crc32: Option<String>,
    pub serial: Option<String>,
    pub value: String,
}

/// `metadat/<field>/<libretro name>.dat`, when the system has a libretro
/// name that stays one safe path segment.
pub fn metadat_path(field: &str, system: &System) -> Option<String> {
    let name = system
        .libretro
        .as_deref()
        .filter(|n| !n.contains('/') && is_safe_repo_path(n))?;
    Some(format!("metadat/{field}/{name}.dat"))
}

/// Every row of a field file. The value is the game block's first key
/// other than `comment`, `name`, `serial` and `description` (the file's
/// own field: `genre`, `users`, `esrb_rating`…); blocks without a value or
/// without a CRC or serial are skipped.
pub fn parse_metadat(text: &str) -> Result<Vec<MetadatRow>, DatError> {
    let toks = tokenize(text)?;
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let (Tok::Word(head), line) = &toks[i] else {
            return Err(DatError::Parse {
                line: toks[i].1,
                message: "expected a block name".into(),
            });
        };
        if toks.get(i + 1).map(|t| &t.0) != Some(&Tok::Open) {
            return Err(DatError::Parse {
                line: *line,
                message: format!("expected `(` after `{head}`"),
            });
        }
        let end = block_end(&toks, i + 1)?;
        if head == "game" {
            out.extend(parse_block(&toks[i + 2..end])?);
        }
        i = end + 1;
    }
    Ok(out)
}

fn parse_block(body: &[(Tok, usize)]) -> Result<Vec<MetadatRow>, DatError> {
    let mut value: Option<String> = None;
    let mut keys: Vec<(Option<String>, Option<String>)> = Vec::new();
    let mut i = 0;
    while i < body.len() {
        match (&body[i].0, body.get(i + 1).map(|t| &t.0)) {
            (Tok::Word(k), Some(Tok::Open)) => {
                let end = block_end(body, i + 1)?;
                if k == "rom" {
                    let (mut crc, mut serial) = (None, None);
                    for pair in body[i + 2..end].windows(2) {
                        if let (Tok::Word(k), Tok::Word(v)) = (&pair[0].0, &pair[1].0) {
                            match k.as_str() {
                                "crc" => crc = Some(crc_hex(v)),
                                "serial" => serial = normalise_serial(v),
                                _ => {}
                            }
                        }
                    }
                    keys.push((crc, serial));
                }
                i = end + 1;
            }
            (Tok::Word(k), Some(Tok::Word(v))) => {
                if !matches!(k.as_str(), "comment" | "name" | "serial" | "description")
                    && value.is_none()
                {
                    value = clean_text(v, 256);
                }
                i += 2;
            }
            _ => i += 1,
        }
    }
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    Ok(keys
        .into_iter()
        .filter(|(c, s)| c.is_some() || s.is_some())
        .map(|(crc32, serial)| MetadatRow {
            crc32,
            serial,
            value: value.clone(),
        })
        .collect())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MetaState {
    found: bool,
}

/// Downloads field files on demand into the cache (DatStore semantics).
pub struct MetadatStore<'a> {
    http: &'a dyn Http,
    cache: &'a Cache,
    base: String,
    ttl: i64,
    memo: Mutex<HashMap<String, Result<DatStatus, String>>>,
}

impl<'a> MetadatStore<'a> {
    pub fn new(http: &'a dyn Http, cache: &'a Cache, base: impl Into<String>) -> MetadatStore<'a> {
        MetadatStore {
            http,
            cache,
            base: base.into().trim_end_matches('/').to_string(),
            ttl: DAT_TTL_SECS,
            memo: Mutex::default(),
        }
    }

    /// Makes `path`'s rows available: at most one check per process; a
    /// failure is remembered for the process unless it pauses (offline,
    /// rate limit, timeout).
    pub fn ensure(&self, path: &str) -> Result<DatStatus, DatError> {
        if let Some(m) = self
            .memo
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
        {
            return m.clone().map_err(|reason| DatError::Unavailable {
                dat: path.to_string(),
                reason,
            });
        }
        let result = self.refresh(path);
        let remembered = match &result {
            Ok(status) => Some(Ok(*status)),
            Err(DatError::Net(e)) if e.pauses() => None,
            Err(e) => Some(Err(e.to_string())),
        };
        if let Some(m) = remembered {
            self.memo
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(path.to_string(), m);
        }
        result
    }

    fn refresh(&self, path: &str) -> Result<DatStatus, DatError> {
        let meta = self.cache.get_json::<MetaState>(NS, path)?;
        if let Some(m) = &meta {
            if now_unix() - m.fetched_at < self.ttl {
                return Ok(if m.value.found {
                    DatStatus::Ready
                } else {
                    DatStatus::Missing
                });
            }
        }
        let found_before = meta.as_ref().is_some_and(|m| m.value.found);
        let etag = meta
            .as_ref()
            .filter(|m| m.value.found)
            .and_then(|m| m.etag.clone());
        match self.download(path, etag) {
            Err(DatError::Net(_) | DatError::Parse { .. } | DatError::Empty) if found_before => {
                Ok(DatStatus::Stale)
            }
            other => other,
        }
    }

    fn download(&self, path: &str, etag: Option<String>) -> Result<DatStatus, DatError> {
        let url = format!("{}/{}", self.base, encode_path(path));
        let resp = self.http.get(
            &HttpRequest::get(url.clone())
                .max_bytes(MAX_METADAT_BYTES)
                .if_none_match(etag),
        )?;
        match resp.status {
            304 => {
                self.cache.touch_json(NS, path)?;
                Ok(DatStatus::Ready)
            }
            404 => {
                self.cache
                    .put_json(NS, path, &MetaState { found: false }, None)?;
                Ok(DatStatus::Missing)
            }
            200..=299 => {
                let rows = parse_metadat(&String::from_utf8_lossy(&resp.body))?;
                if rows.is_empty() {
                    return Err(DatError::Empty);
                }
                self.cache.replace_metadat(path, &rows)?;
                self.cache
                    .put_json(NS, path, &MetaState { found: true }, resp.etag.as_deref())?;
                Ok(DatStatus::Ready)
            }
            status => Err(NetError::Status { status, url }.into()),
        }
    }

    /// Fetches the eight field files of `system` when needed, then reads
    /// the game's rows. One file failing does not fail the others; an
    /// error is returned only when every file failed (and nothing was
    /// cached before), or on the first pausing error.
    pub fn fetch_rows(
        &self,
        system: &System,
        crc32: Option<&str>,
        serials: &[String],
        now: i64,
    ) -> Result<Vec<FieldRow>, DatError> {
        let mut failed: Option<DatError> = None;
        let mut any_ok = false;
        for field in METADAT_FIELDS {
            let Some(path) = metadat_path(field, system) else {
                return Ok(Vec::new());
            };
            match self.ensure(&path) {
                Ok(_) => any_ok = true,
                Err(DatError::Net(e)) if e.pauses() => return Err(DatError::Net(e)),
                Err(e) => failed = Some(e),
            }
        }
        if let (false, Some(e)) = (any_ok, failed) {
            return Err(e);
        }
        Ok(cached_rows(self.cache, system, crc32, serials, now))
    }
}

/// The value of `field` for the game from the cache only: by CRC32 first,
/// then by each serial.
fn cached_value(
    cache: &Cache,
    system: &System,
    field: &str,
    crc32: Option<&str>,
    serials: &[String],
) -> Option<String> {
    let path = metadat_path(field, system)?;
    if let Some(crc) = crc32 {
        let crc = crc_hex(crc);
        if let Some(v) = cache.metadat_by_crc(&path, &crc).ok()?.into_iter().next() {
            return Some(v);
        }
    }
    serials
        .iter()
        .filter_map(|s| normalise_serial(s))
        .find_map(|s| cache.metadat_by_serial(&path, &s).ok()?.into_iter().next())
}

/// The sheet rows (source `libretro`) of a game from cached field files
/// only: never a request. Values that do not fit are dropped.
pub fn cached_rows(
    cache: &Cache,
    system: &System,
    crc32: Option<&str>,
    serials: &[String],
    now: i64,
) -> Vec<FieldRow> {
    let get = |field: &str| cached_value(cache, system, field, crc32, serials);
    let mut out = Vec::new();
    let mut push = |field: FieldId, q: &str, v: Option<FieldValue>| {
        if let Some(v) = v.and_then(|v| validate(field, q, v).ok()) {
            out.push(FieldRow::new(field, q, SourceId::Libretro, v, now));
        }
    };
    push(
        FieldId::Genres,
        "",
        get("genre").map(|g| FieldValue::List {
            items: g.split(['/', ',']).map(|p| p.trim().to_string()).collect(),
        }),
    );
    for (folder, field) in [
        ("developer", FieldId::Developer),
        ("publisher", FieldId::Publisher),
    ] {
        push(
            field,
            "",
            get(folder).map(|v| FieldValue::List { items: vec![v] }),
        );
    }
    push(
        FieldId::Series,
        "",
        get("franchise").map(|name| FieldValue::Series { name, number: None }),
    );
    let year = get("releaseyear").and_then(|y| y.trim().parse::<u16>().ok());
    let month = get("releasemonth").and_then(|m| m.trim().parse::<u8>().ok());
    push(
        FieldId::ReleaseDate,
        "",
        year.and_then(|y| {
            PartialDate::new(y, month, None).or_else(|| PartialDate::new(y, None, None))
        })
        .map(|date| FieldValue::Date { date }),
    );
    push(
        FieldId::Players,
        "",
        get("maxusers")
            .and_then(|n| n.trim().parse::<u8>().ok())
            .map(|max| FieldValue::Players { min: 1, max }),
    );
    push(
        FieldId::AgeRating,
        "esrb",
        get("esrb").map(|text| FieldValue::Text { text }),
    );
    out
}
