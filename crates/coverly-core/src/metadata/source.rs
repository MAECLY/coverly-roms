//! Where each value of a sheet comes from (tanda B spec §6.2) and the
//! external ids of a game (§6.4).

use std::fmt;

use serde::{Deserialize, Serialize};

use super::fields::{FieldId, FieldValue};

/// The origin of a value. The kebab names are a wire and storage contract
/// (`game_fields.source`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceId {
    /// GameTDB DATs hosted by libretro-database.
    Gametdb,
    /// libretro-database `metadat/`.
    Libretro,
    /// The identification DAT's game name (No-Intro, Redump…).
    Nointro,
    /// The Switch titledb catalogue.
    Titledb,
    Screenscraper,
    /// Live only: never stored (B10).
    Igdb,
    /// Parsed from the file name.
    Scan,
    /// Typed by the person: always wins (B2).
    User,
}

impl SourceId {
    pub const ALL: [SourceId; 8] = [
        SourceId::Gametdb,
        SourceId::Libretro,
        SourceId::Nointro,
        SourceId::Titledb,
        SourceId::Screenscraper,
        SourceId::Igdb,
        SourceId::Scan,
        SourceId::User,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SourceId::Gametdb => "gametdb",
            SourceId::Libretro => "libretro",
            SourceId::Nointro => "nointro",
            SourceId::Titledb => "titledb",
            SourceId::Screenscraper => "screenscraper",
            SourceId::Igdb => "igdb",
            SourceId::Scan => "scan",
            SourceId::User => "user",
        }
    }

    pub fn parse(s: &str) -> Option<SourceId> {
        SourceId::ALL.into_iter().find(|v| v.as_str() == s)
    }

    /// Whether rows of this source may be written to the library DB by a
    /// gatherer (`user` rows have their own calls; `igdb` never, B10).
    pub fn storable(self) -> bool {
        !matches!(self, SourceId::User | SourceId::Igdb)
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One stored value: (field, qualifier, source) → value. `value: None`
/// only for `user` rows: «empty by choice» (B2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldRow {
    pub field: FieldId,
    pub qualifier: String,
    pub source: SourceId,
    pub value: Option<FieldValue>,
    /// Unix seconds: when the source was read, or the edit time.
    pub fetched_at: i64,
}

impl FieldRow {
    /// A source row with a value.
    pub fn new(
        field: FieldId,
        qualifier: &str,
        source: SourceId,
        value: FieldValue,
        now: i64,
    ) -> FieldRow {
        FieldRow {
            field,
            qualifier: qualifier.to_string(),
            source,
            value: Some(value),
            fetched_at: now,
        }
    }
}

/// The kind of an external id (§6.4). Distinct from the art query's
/// `sources::ExtIdKind`. The kebab names are a wire and storage contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GameIdKind {
    Screenscraper,
    Steamgriddb,
    Igdb,
    Wikidata,
    Steam,
    Retroachievements,
    /// Microsoft StoreId.
    Store,
}

impl GameIdKind {
    pub const ALL: [GameIdKind; 7] = [
        GameIdKind::Screenscraper,
        GameIdKind::Steamgriddb,
        GameIdKind::Igdb,
        GameIdKind::Wikidata,
        GameIdKind::Steam,
        GameIdKind::Retroachievements,
        GameIdKind::Store,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            GameIdKind::Screenscraper => "screenscraper",
            GameIdKind::Steamgriddb => "steamgriddb",
            GameIdKind::Igdb => "igdb",
            GameIdKind::Wikidata => "wikidata",
            GameIdKind::Steam => "steam",
            GameIdKind::Retroachievements => "retroachievements",
            GameIdKind::Store => "store",
        }
    }

    pub fn parse(s: &str) -> Option<GameIdKind> {
        GameIdKind::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// `raw` normalised when it has this kind's shape: 1–12 ASCII digits,
    /// `Q` + 1–12 digits for Wikidata, 12 ASCII alphanumerics (upper case)
    /// for a Microsoft StoreId.
    pub fn validate(self, raw: &str) -> Option<String> {
        let t = raw.trim();
        let digits = |s: &str| (1..=12).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
        match self {
            GameIdKind::Wikidata => {
                let rest = t.strip_prefix('Q').or_else(|| t.strip_prefix('q'))?;
                digits(rest).then(|| format!("Q{rest}"))
            }
            GameIdKind::Store => (t.len() == 12 && t.bytes().all(|b| b.is_ascii_alphanumeric()))
                .then(|| t.to_ascii_uppercase()),
            _ => digits(t).then(|| t.to_string()),
        }
    }

    /// The provider's public game page for a validated id; `None` for
    /// kinds without one (§6.4: never a download page).
    pub fn page_url(self, id: &str) -> Option<String> {
        let id = self.validate(id)?;
        Some(match self {
            GameIdKind::Screenscraper => {
                format!("https://www.screenscraper.fr/gameinfos.php?gameid={id}")
            }
            GameIdKind::Steamgriddb => format!("https://www.steamgriddb.com/game/{id}"),
            GameIdKind::Igdb => format!("https://www.igdb.com/g/{}", base36(&id)?),
            GameIdKind::Wikidata => format!("https://www.wikidata.org/wiki/{id}"),
            GameIdKind::Steam => format!("https://store.steampowered.com/app/{id}"),
            GameIdKind::Retroachievements => format!("https://retroachievements.org/game/{id}"),
            GameIdKind::Store => return None,
        })
    }
}

/// IGDB's short game links are `/g/<id in base 36>`.
fn base36(id: &str) -> Option<String> {
    let mut n: u64 = id.parse().ok()?;
    if n == 0 {
        return Some("0".into());
    }
    let mut out = Vec::new();
    while n > 0 {
        let d = u8::try_from(n % 36).ok()?;
        out.push(if d < 10 { b'0' + d } else { b'a' + d - 10 });
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).ok()
}

impl fmt::Display for GameIdKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What happened with one source in the last gather or refresh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceNote {
    Ok,
    NotFound,
    Off,
    Offline,
    Error,
}
