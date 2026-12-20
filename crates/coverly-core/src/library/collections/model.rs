//! Collection kinds, sort orders, names, icons and colours (tanda 3.3
//! spec K2, K10, K11, §6.4).

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::CollectionError;

/// What a collection is (K2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CollectionKind {
    /// Member rows chosen by hand.
    Manual,
    /// A saved rule; membership is computed, never stored.
    Smart,
    /// Favoritos or Ocultos: member rows, fixed key, never renamed or deleted.
    System,
}

impl CollectionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CollectionKind::Manual => "manual",
            CollectionKind::Smart => "smart",
            CollectionKind::System => "system",
        }
    }

    pub fn parse(s: &str) -> Option<CollectionKind> {
        Some(match s {
            "manual" => CollectionKind::Manual,
            "smart" => CollectionKind::Smart,
            "system" => CollectionKind::System,
            _ => return None,
        })
    }
}

/// The two system collections (K2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SystemKey {
    Favorites,
    Hidden,
}

impl SystemKey {
    pub fn as_str(self) -> &'static str {
        match self {
            SystemKey::Favorites => "favorites",
            SystemKey::Hidden => "hidden",
        }
    }

    pub fn parse(s: &str) -> Option<SystemKey> {
        Some(match s {
            "favorites" => SystemKey::Favorites,
            "hidden" => SystemKey::Hidden,
            _ => return None,
        })
    }
}

/// How a collection or a Vitrina shelf orders its games (K11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SortField {
    Name,
    System,
    Year,
    Added,
    /// The hand order of a manual collection (decision 2).
    Manual,
    /// Last played (tanda C C17): newest first in `desc`; never played
    /// games last in both directions.
    LastPlayed,
}

impl SortField {
    pub fn as_str(self) -> &'static str {
        match self {
            SortField::Name => "name",
            SortField::System => "system",
            SortField::Year => "year",
            SortField::Added => "added",
            SortField::Manual => "manual",
            SortField::LastPlayed => "last-played",
        }
    }

    pub fn parse(s: &str) -> Option<SortField> {
        Some(match s {
            "name" => SortField::Name,
            "system" => SortField::System,
            "year" => SortField::Year,
            "added" => SortField::Added,
            "manual" => SortField::Manual,
            "last-played" => SortField::LastPlayed,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SortDir {
    Asc,
    Desc,
}

impl SortDir {
    pub fn as_str(self) -> &'static str {
        match self {
            SortDir::Asc => "asc",
            SortDir::Desc => "desc",
        }
    }

    pub fn parse(s: &str) -> Option<SortDir> {
        Some(match s {
            "asc" => SortDir::Asc,
            "desc" => SortDir::Desc,
            _ => return None,
        })
    }
}

/// A sort field and direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CollectionSort {
    pub field: SortField,
    pub dir: SortDir,
}

impl Default for CollectionSort {
    fn default() -> Self {
        CollectionSort {
            field: SortField::Name,
            dir: SortDir::Asc,
        }
    }
}

/// One collection with its members (manual and system ones, in order).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub kind: CollectionKind,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub system_key: Option<SystemKey>,
    /// As typed; `''` for the system ones (localised by the UI).
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub cover_game_id: Option<String>,
    pub sort: CollectionSort,
    /// The stored rule of a smart collection, kept verbatim (a rule a
    /// newer build wrote is never rewritten).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub rule_json: Option<String>,
    pub pinned: bool,
    pub position: i64,
    pub created_at: i64,
    pub updated_at: i64,
    /// Game ids in order; empty for smart collections.
    #[serde(default)]
    pub members: Vec<String>,
}

impl Collection {
    /// Whether the collection takes member rows (manual and system).
    pub fn has_members(&self) -> bool {
        self.kind != CollectionKind::Smart
    }
}

/// The longest collection name, in characters (K10).
pub const MAX_NAME_CHARS: usize = 64;

/// The icons a collection may carry (§6.4), by their `lucide` names.
pub const COLLECTION_ICONS: [&str; 8] = [
    "folder",
    "star",
    "heart",
    "gamepad-2",
    "trophy",
    "clock",
    "bookmark",
    "flag",
];

/// The colours a collection may carry: the categorical chart tokens.
pub const COLLECTION_COLORS: [&str; 5] = ["chart-1", "chart-2", "chart-3", "chart-4", "chart-5"];

/// A collection name trimmed and checked (K10): 1–64 characters, no
/// control character. Counted in chars, never sliced.
pub fn validate_collection_name(name: &str) -> Result<String, CollectionError> {
    let t = name.trim();
    let n = t.chars().count();
    if n == 0 || n > MAX_NAME_CHARS || t.chars().any(char::is_control) {
        return Err(CollectionError::BadName);
    }
    Ok(t.to_string())
}

/// The clash key of a name: NFC, then lowercase (K10).
pub fn name_norm(name: &str) -> String {
    name.trim().nfc().collect::<String>().to_lowercase()
}

/// `Some(icon)` when it is one of [`COLLECTION_ICONS`].
pub fn check_icon(icon: Option<&str>) -> Result<Option<String>, CollectionError> {
    match icon {
        None => Ok(None),
        Some(i) if COLLECTION_ICONS.contains(&i) => Ok(Some(i.to_string())),
        Some(_) => Err(CollectionError::BadStyle),
    }
}

/// `Some(color)` when it is one of [`COLLECTION_COLORS`].
pub fn check_color(color: Option<&str>) -> Result<Option<String>, CollectionError> {
    match color {
        None => Ok(None),
        Some(c) if COLLECTION_COLORS.contains(&c) => Ok(Some(c.to_string())),
        Some(_) => Err(CollectionError::BadStyle),
    }
}
