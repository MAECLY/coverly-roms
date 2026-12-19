//! The fields of a game sheet, their values and their bounds (tanda B
//! spec §6.1). Every value, from a source or typed by the person, goes
//! through [`validate`] before it is stored.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::sources::clean_text;

/// One fact of a game sheet. The kebab names are a wire and storage
/// contract (`game_fields.field`, IPC, CLI).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FieldId {
    Title,
    SortTitle,
    Description,
    Developer,
    Publisher,
    ReleaseDate,
    Genres,
    Players,
    Rating,
    AgeRating,
    Series,
    Region,
    Language,
}

impl FieldId {
    /// Every field, in the order the sheet lists them.
    pub const ALL: [FieldId; 13] = [
        FieldId::Title,
        FieldId::SortTitle,
        FieldId::Description,
        FieldId::Developer,
        FieldId::Publisher,
        FieldId::ReleaseDate,
        FieldId::Genres,
        FieldId::Players,
        FieldId::Rating,
        FieldId::AgeRating,
        FieldId::Series,
        FieldId::Region,
        FieldId::Language,
    ];

    /// The wire name (`release-date`).
    pub fn as_str(self) -> &'static str {
        match self {
            FieldId::Title => "title",
            FieldId::SortTitle => "sort-title",
            FieldId::Description => "description",
            FieldId::Developer => "developer",
            FieldId::Publisher => "publisher",
            FieldId::ReleaseDate => "release-date",
            FieldId::Genres => "genres",
            FieldId::Players => "players",
            FieldId::Rating => "rating",
            FieldId::AgeRating => "age-rating",
            FieldId::Series => "series",
            FieldId::Region => "region",
            FieldId::Language => "language",
        }
    }

    /// The field of a wire name.
    pub fn parse(s: &str) -> Option<FieldId> {
        FieldId::ALL.into_iter().find(|f| f.as_str() == s)
    }
}

impl fmt::Display for FieldId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A date that may lack its month or day (`2002`, `2002-11`,
/// `2002-11-17`). Years outside 1970–2100 are refused: no game is older
/// and sources write `0`/`3` for «unknown».
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartialDate {
    pub year: u16,
    pub month: Option<u8>,
    pub day: Option<u8>,
}

impl PartialDate {
    /// Builds a date from its parts, checking each one.
    pub fn new(year: u16, month: Option<u8>, day: Option<u8>) -> Option<PartialDate> {
        if !(1970..=2100).contains(&year) {
            return None;
        }
        match (month, day) {
            (None, Some(_)) => return None,
            (Some(m), _) if !(1..=12).contains(&m) => return None,
            (Some(m), Some(d)) if d < 1 || d > days_in_month(year, m) => return None,
            _ => {}
        }
        Some(PartialDate { year, month, day })
    }

    /// `YYYY`, `YYYY-MM` or `YYYY-MM-DD` with ASCII digits only.
    pub fn parse(s: &str) -> Option<PartialDate> {
        let mut parts = s.trim().split('-');
        let year = digits(parts.next()?, 4)?;
        let month = match parts.next() {
            Some(p) => Some(u8::try_from(digits(p, 2)?).ok()?),
            None => None,
        };
        let day = match parts.next() {
            Some(p) => Some(u8::try_from(digits(p, 2)?).ok()?),
            None => None,
        };
        if parts.next().is_some() {
            return None;
        }
        PartialDate::new(year, month, day)
    }
}

/// `s` as a number when it is exactly `len` ASCII digits.
fn digits(s: &str, len: usize) -> Option<u16> {
    if s.len() != len || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => {
            29
        }
        2 => 28,
        _ => 31,
    }
}

impl fmt::Display for PartialDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}", self.year)?;
        if let Some(m) = self.month {
            write!(f, "-{m:02}")?;
            if let Some(d) = self.day {
                write!(f, "-{d:02}")?;
            }
        }
        Ok(())
    }
}

impl Serialize for PartialDate {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for PartialDate {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        PartialDate::parse(&s).ok_or_else(|| serde::de::Error::custom("invalid date"))
    }
}

/// The value of one field. The tag names are a wire and storage contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FieldValue {
    Text {
        text: String,
    },
    List {
        items: Vec<String>,
    },
    Date {
        date: PartialDate,
    },
    Players {
        min: u8,
        max: u8,
    },
    Score {
        score: u8,
    },
    Series {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        number: Option<String>,
    },
}

/// Why a value does not fit its field.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FieldError {
    #[error("the value is not of the field's kind")]
    WrongKind,
    #[error("the qualifier does not fit the field")]
    BadQualifier,
    #[error("the value is out of bounds")]
    OutOfBounds,
    #[error("the value is empty")]
    Empty,
}

/// Age-rating organisations a qualifier may name (§6.1).
pub const AGE_RATING_ORGS: [&str; 9] = [
    "esrb", "pegi", "cero", "usk", "acb", "grac", "classind", "bbfc", "elspa",
];

/// Longest title, sort title or series name.
pub const MAX_TITLE: usize = 256;
/// Longest description.
pub const MAX_DESCRIPTION: usize = 8_000;

/// `(max items, max chars per item)` of a list field.
fn list_bounds(field: FieldId) -> Option<(usize, usize)> {
    match field {
        FieldId::Developer | FieldId::Publisher => Some((8, 128)),
        FieldId::Genres => Some((12, 64)),
        FieldId::Region => Some((16, 64)),
        FieldId::Language => Some((32, 3)),
        _ => None,
    }
}

/// Whether `q` is `len_min..=len_max` lowercase ASCII letters.
fn lower_code(q: &str, len_min: usize, len_max: usize) -> bool {
    (len_min..=len_max).contains(&q.len()) && q.bytes().all(|b| b.is_ascii_lowercase())
}

fn check_qualifier(field: FieldId, q: &str) -> Result<(), FieldError> {
    let ok = match field {
        FieldId::Description => lower_code(q, 2, 2),
        FieldId::ReleaseDate => q.is_empty() || lower_code(q, 2, 3),
        FieldId::AgeRating => AGE_RATING_ORGS.contains(&q),
        _ => q.is_empty(),
    };
    if ok {
        Ok(())
    } else {
        Err(FieldError::BadQualifier)
    }
}

/// A text cleaned of control characters and bounded by `max` chars;
/// longer text is refused rather than cut (a person's value).
fn bounded_text(s: &str, max: usize) -> Result<String, FieldError> {
    let t = clean_text(s, max + 1).ok_or(FieldError::Empty)?;
    if t.chars().count() > max {
        return Err(FieldError::OutOfBounds);
    }
    Ok(t)
}

/// Checks `v` against `field` and `qualifier` and returns it cleaned
/// (control characters out, whitespace trimmed, list items deduplicated).
pub fn validate(field: FieldId, qualifier: &str, v: FieldValue) -> Result<FieldValue, FieldError> {
    check_qualifier(field, qualifier)?;
    match (field, v) {
        (FieldId::Title | FieldId::SortTitle, FieldValue::Text { text }) => Ok(FieldValue::Text {
            text: bounded_text(&text, MAX_TITLE)?,
        }),
        (FieldId::Description, FieldValue::Text { text }) => Ok(FieldValue::Text {
            text: bounded_text(&text, MAX_DESCRIPTION)?,
        }),
        (FieldId::AgeRating, FieldValue::Text { text }) => Ok(FieldValue::Text {
            text: bounded_text(&text, 16)?,
        }),
        (
            f @ (FieldId::Developer
            | FieldId::Publisher
            | FieldId::Genres
            | FieldId::Region
            | FieldId::Language),
            FieldValue::List { items },
        ) => {
            let (max_items, max_chars) = list_bounds(f).unwrap_or((8, 128));
            let mut out: Vec<String> = Vec::new();
            for item in &items {
                let Some(t) = clean_text(item, max_chars + 1) else {
                    continue;
                };
                if t.chars().count() > max_chars {
                    return Err(FieldError::OutOfBounds);
                }
                let t = if f == FieldId::Language {
                    let t = t.to_ascii_lowercase();
                    if !lower_code(&t, 2, 3) {
                        return Err(FieldError::OutOfBounds);
                    }
                    t
                } else {
                    t
                };
                if !out.iter().any(|o| o.eq_ignore_ascii_case(&t)) {
                    out.push(t);
                }
            }
            if out.is_empty() {
                return Err(FieldError::Empty);
            }
            if out.len() > max_items {
                return Err(FieldError::OutOfBounds);
            }
            Ok(FieldValue::List { items: out })
        }
        (FieldId::ReleaseDate, FieldValue::Date { date }) => {
            PartialDate::new(date.year, date.month, date.day)
                .map(|date| FieldValue::Date { date })
                .ok_or(FieldError::OutOfBounds)
        }
        (FieldId::Players, FieldValue::Players { min, max }) => {
            if min >= 1 && min <= max && max <= 64 {
                Ok(FieldValue::Players { min, max })
            } else {
                Err(FieldError::OutOfBounds)
            }
        }
        (FieldId::Rating, FieldValue::Score { score }) => {
            if score <= 100 {
                Ok(FieldValue::Score { score })
            } else {
                Err(FieldError::OutOfBounds)
            }
        }
        (FieldId::Series, FieldValue::Series { name, number }) => {
            let name = bounded_text(&name, 128)?;
            let number = match number.as_deref().map(str::trim) {
                None | Some("") => None,
                Some(n) => Some(bounded_text(n, 16)?),
            };
            Ok(FieldValue::Series { name, number })
        }
        _ => Err(FieldError::WrongKind),
    }
}
