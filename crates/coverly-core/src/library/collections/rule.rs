//! Smart collection rules (tanda 3.3 spec K3–K5, §6.3): one clause per
//! field, AND across clauses, OR among a clause's values, each clause
//! negatable. The webview evaluates the same JSON with the filter engine;
//! `tests/fixtures/collections/rule-cases.json` binds both (K4).

use serde_json::{Map, Value};

use crate::profiles::Media;

use super::model::name_norm;
use super::CollectionError;

/// The only rule version this build reads and writes.
pub const RULE_VERSION: u32 = 1;
/// At most this many clauses in a rule.
pub const MAX_CLAUSES: usize = 12;
/// At most this many values in one clause.
pub const MAX_VALUES: usize = 64;
/// The longest value, in characters.
pub const MAX_VALUE_CHARS: usize = 128;
/// The art values a rule accepts (the `ArtFilter` values except `all`).
pub const ART_VALUES: [&str; 16] = [
    "missing-any",
    "missing-cover",
    "missing-cover-wide",
    "missing-cover-square",
    "missing-background",
    "missing-logo",
    "missing-icon",
    "missing-screenshot",
    "missing-title",
    "missing-marquee",
    "missing-box-back",
    "missing-box-spine",
    "missing-box-3d",
    "missing-physical",
    "missing-bezel",
    "complete",
];

/// The field a clause looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RuleField {
    System,
    Genre,
    Region,
    Language,
    Year,
    Location,
    Players,
    Art,
    Ext,
    Favorite,
    /// Free tags, by tag id (tanda C C14).
    Tag,
    /// Variant labels (C5 keys).
    Variant,
    /// Player status (`not-played`, `played`, `completed`).
    Status,
    /// Own rating, at least N stars (1–5).
    Rating,
    /// Last played within the last N days.
    Played,
    /// RetroAchievements state (tanda D T10): [`ACHIEVEMENT_VALUES`].
    Achievements,
    /// Dump status and file marks (tanda D T17): [`INTEGRITY_VALUES`].
    Integrity,
}

/// The achievement values a rule accepts (tanda D T10).
pub const ACHIEVEMENT_VALUES: [&str; 6] = [
    "has",
    "pending",
    "complete",
    "none",
    "unsupported-version",
    "unchecked",
];
/// The integrity values a rule accepts (tanda D T17).
pub const INTEGRITY_VALUES: [&str; 6] =
    ["good", "bad", "unknown", "unchecked", "missing", "changed"];

/// The variant keys a rule accepts (tanda C C5).
pub const VARIANT_VALUES: [&str; 7] = [
    "beta",
    "demo",
    "prototype",
    "translation",
    "hack",
    "unlicensed",
    "not-game",
];
/// The player statuses a rule accepts (tanda C C7).
pub const STATUS_VALUES: [&str; 3] = ["not-played", "played", "completed"];
/// The widest `played` window, in days.
pub const MAX_WITHIN_DAYS: i64 = 3650;

impl RuleField {
    pub const ALL: [RuleField; 17] = [
        RuleField::System,
        RuleField::Genre,
        RuleField::Region,
        RuleField::Language,
        RuleField::Year,
        RuleField::Location,
        RuleField::Players,
        RuleField::Art,
        RuleField::Ext,
        RuleField::Favorite,
        RuleField::Tag,
        RuleField::Variant,
        RuleField::Status,
        RuleField::Rating,
        RuleField::Played,
        RuleField::Achievements,
        RuleField::Integrity,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            RuleField::System => "system",
            RuleField::Genre => "genre",
            RuleField::Region => "region",
            RuleField::Language => "language",
            RuleField::Year => "year",
            RuleField::Location => "location",
            RuleField::Players => "players",
            RuleField::Art => "art",
            RuleField::Ext => "ext",
            RuleField::Favorite => "favorite",
            RuleField::Tag => "tag",
            RuleField::Variant => "variant",
            RuleField::Status => "status",
            RuleField::Rating => "rating",
            RuleField::Played => "played",
            RuleField::Achievements => "achievements",
            RuleField::Integrity => "integrity",
        }
    }

    pub fn parse(s: &str) -> Option<RuleField> {
        RuleField::ALL.into_iter().find(|f| f.as_str() == s)
    }

    /// Whether the clause takes an `in` list.
    fn is_list(self) -> bool {
        !matches!(
            self,
            RuleField::Year
                | RuleField::Players
                | RuleField::Favorite
                | RuleField::Rating
                | RuleField::Played
        )
    }
}

/// What a clause compares with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClauseValues {
    /// `in`: the game's value (any of them) is one of these.
    Ids(Vec<String>),
    /// `from`/`to`, inclusive; at least one.
    Range { from: Option<i32>, to: Option<i32> },
    /// `atLeast`.
    AtLeast(u8),
    /// `is`.
    Flag(bool),
    /// `withinDays`: last played in the last N days (1–3650).
    WithinDays(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clause {
    pub field: RuleField,
    pub not: bool,
    pub values: ClauseValues,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub v: u32,
    pub all: Vec<Clause>,
}

/// What the library knows of a game's art (the scan's states).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct ArtFacts {
    pub cover_missing: bool,
    pub screenshot_missing: bool,
    pub title_missing: bool,
    /// The other types the layout stores and the game lacks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<Media>,
}

impl ArtFacts {
    /// One of the three every view knows is missing.
    fn missing_any(&self) -> bool {
        self.cover_missing || self.screenshot_missing || self.title_missing
    }

    fn has(&self, value: &str) -> bool {
        match value {
            "missing-any" => self.missing_any(),
            "missing-cover" => self.cover_missing,
            "missing-screenshot" => self.screenshot_missing,
            "missing-title" => self.title_missing,
            "complete" => !self.missing_any(),
            other => other
                .strip_prefix("missing-")
                .is_some_and(|m| self.missing.iter().any(|x| x.key() == m)),
        }
    }
}

/// The facts of one game a rule is evaluated on.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Subject {
    pub system_id: String,
    #[serde(default)]
    pub regions: Vec<String>,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub year: Option<i32>,
    pub location_id: String,
    #[serde(default)]
    pub players_max: Option<u8>,
    /// `None` when unknown (an offline location seen from the CLI).
    #[serde(default)]
    pub art: Option<ArtFacts>,
    pub ext: String,
    #[serde(default)]
    pub favorite: bool,
    /// Tag ids (tanda C).
    #[serde(default)]
    pub tags: Vec<String>,
    /// Resolved variant keys.
    #[serde(default)]
    pub variants: Vec<String>,
    /// Resolved player status; absent = `not-played`.
    #[serde(default)]
    pub status: Option<String>,
    /// Own rating 1–5.
    #[serde(default)]
    pub rating: Option<u8>,
    /// Last played, Unix seconds.
    #[serde(default)]
    pub last_played: Option<i64>,
    /// «Now» for `played` (Unix seconds).
    #[serde(default)]
    pub now: i64,
    /// [`ACHIEVEMENT_VALUES`] that hold; empty = `unchecked` (tanda D).
    #[serde(default)]
    pub achievements: Vec<String>,
    /// [`INTEGRITY_VALUES`] that hold; empty = `unchecked` (tanda D).
    #[serde(default)]
    pub integrity: Vec<String>,
}

/// The result of a rule on a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eval {
    Match,
    NoMatch,
    /// An art clause met a game whose art is unknown.
    Unknown,
}

fn bad(msg: impl Into<String>) -> CollectionError {
    CollectionError::BadRule(msg.into())
}

fn string_list(v: &Value, field: RuleField) -> Result<Vec<String>, CollectionError> {
    let arr = v
        .as_array()
        .ok_or_else(|| bad(format!("{}: `in` must be a list", field.as_str())))?;
    if arr.is_empty() {
        return Err(bad(format!("{}: `in` is empty", field.as_str())));
    }
    if arr.len() > MAX_VALUES {
        return Err(bad(format!(
            "{}: more than {MAX_VALUES} values",
            field.as_str()
        )));
    }
    let mut out: Vec<String> = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| bad(format!("{}: values must be text", field.as_str())))?;
        if s.trim().is_empty()
            || s.chars().count() > MAX_VALUE_CHARS
            || s.chars().any(char::is_control)
        {
            return Err(bad(format!("{}: bad value", field.as_str())));
        }
        if field == RuleField::Art && !ART_VALUES.contains(&s) {
            return Err(bad(format!("art: unknown value `{s}`")));
        }
        if field == RuleField::Variant && !VARIANT_VALUES.contains(&s) {
            return Err(bad(format!("variant: unknown value `{s}`")));
        }
        if field == RuleField::Status && !STATUS_VALUES.contains(&s) {
            return Err(bad(format!("status: unknown value `{s}`")));
        }
        if field == RuleField::Achievements && !ACHIEVEMENT_VALUES.contains(&s) {
            return Err(bad(format!("achievements: unknown value `{s}`")));
        }
        if field == RuleField::Integrity && !INTEGRITY_VALUES.contains(&s) {
            return Err(bad(format!("integrity: unknown value `{s}`")));
        }
        if field == RuleField::Ext && s.contains('.') {
            return Err(bad("ext: no dot"));
        }
        let s = if field == RuleField::Ext {
            s.to_lowercase()
        } else {
            s.to_string()
        };
        if !out.contains(&s) {
            out.push(s);
        }
    }
    Ok(out)
}

fn year(v: Option<&Value>) -> Result<Option<i32>, CollectionError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v.as_i64().ok_or_else(|| bad("year: not a number"))?;
            if !(1970..=2100).contains(&n) {
                return Err(bad("year: out of 1970–2100"));
            }
            Ok(Some(n as i32))
        }
    }
}

fn clause(v: &Value) -> Result<Clause, CollectionError> {
    let obj: &Map<String, Value> = v.as_object().ok_or_else(|| bad("a clause is an object"))?;
    let field_name = obj
        .get("field")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("clause without field"))?;
    let field =
        RuleField::parse(field_name).ok_or_else(|| bad(format!("unknown field `{field_name}`")))?;
    let not = match obj.get("not") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad("`not` must be true or false")),
    };
    let allowed: &[&str] = if field.is_list() {
        &["field", "not", "in"]
    } else {
        match field {
            RuleField::Year => &["field", "not", "from", "to"],
            RuleField::Players | RuleField::Rating => &["field", "not", "atLeast"],
            RuleField::Played => &["field", "not", "withinDays"],
            _ => &["field", "not", "is"],
        }
    };
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(bad(format!("{field_name}: unexpected `{k}`")));
    }
    let values = match field {
        RuleField::Year => {
            let from = year(obj.get("from"))?;
            let to = year(obj.get("to"))?;
            if from.is_none() && to.is_none() {
                return Err(bad("year: needs from or to"));
            }
            if let (Some(a), Some(b)) = (from, to) {
                if a > b {
                    return Err(bad("year: from after to"));
                }
            }
            ClauseValues::Range { from, to }
        }
        RuleField::Players => {
            let n = obj
                .get("atLeast")
                .and_then(Value::as_i64)
                .ok_or_else(|| bad("players: needs atLeast"))?;
            if !(1..=64).contains(&n) {
                return Err(bad("players: out of 1–64"));
            }
            ClauseValues::AtLeast(n as u8)
        }
        RuleField::Rating => {
            let n = obj
                .get("atLeast")
                .and_then(Value::as_i64)
                .ok_or_else(|| bad("rating: needs atLeast"))?;
            if !(1..=5).contains(&n) {
                return Err(bad("rating: out of 1–5"));
            }
            ClauseValues::AtLeast(n as u8)
        }
        RuleField::Played => {
            let n = obj
                .get("withinDays")
                .and_then(Value::as_i64)
                .ok_or_else(|| bad("played: needs withinDays"))?;
            if !(1..=MAX_WITHIN_DAYS).contains(&n) {
                return Err(bad("played: out of 1–3650 days"));
            }
            ClauseValues::WithinDays(n as u16)
        }
        RuleField::Favorite => {
            if not {
                return Err(bad("favorite: use is: false instead of not"));
            }
            let b = obj
                .get("is")
                .and_then(Value::as_bool)
                .ok_or_else(|| bad("favorite: needs is"))?;
            ClauseValues::Flag(b)
        }
        _ => {
            let list = obj
                .get("in")
                .ok_or_else(|| bad(format!("{field_name}: needs in")))?;
            ClauseValues::Ids(string_list(list, field)?)
        }
    };
    Ok(Clause { field, not, values })
}

impl Rule {
    /// Parses and checks a rule (§6.3 bounds). A rule of another version,
    /// an unknown field or a wrong shape is `BadRule`.
    pub fn parse(json: &str) -> Result<Rule, CollectionError> {
        if json.len() > 64 * 1024 {
            return Err(bad("rule too large"));
        }
        let v: Value = serde_json::from_str(json).map_err(|e| bad(e.to_string()))?;
        Rule::from_value(&v)
    }

    pub fn from_value(v: &Value) -> Result<Rule, CollectionError> {
        let obj = v.as_object().ok_or_else(|| bad("a rule is an object"))?;
        if let Some(k) = obj
            .keys()
            .find(|k| k.as_str() != "v" && k.as_str() != "all")
        {
            return Err(bad(format!("unexpected `{k}`")));
        }
        let version = obj.get("v").and_then(Value::as_u64);
        if version != Some(u64::from(RULE_VERSION)) {
            return Err(bad("unknown rule version"));
        }
        let all = obj
            .get("all")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("`all` must be a list"))?;
        if all.len() > MAX_CLAUSES {
            return Err(bad(format!("more than {MAX_CLAUSES} conditions")));
        }
        let mut clauses: Vec<Clause> = Vec::with_capacity(all.len());
        for c in all {
            let c = clause(c)?;
            if clauses.iter().any(|o| o.field == c.field) {
                return Err(bad(format!("{} twice", c.field.as_str())));
            }
            clauses.push(c);
        }
        Ok(Rule {
            v: RULE_VERSION,
            all: clauses,
        })
    }

    pub fn to_value(&self) -> Value {
        let all: Vec<Value> = self
            .all
            .iter()
            .map(|c| {
                let mut m = Map::new();
                m.insert("field".into(), Value::from(c.field.as_str()));
                match &c.values {
                    ClauseValues::Ids(ids) => {
                        m.insert("in".into(), Value::from(ids.clone()));
                    }
                    ClauseValues::Range { from, to } => {
                        if let Some(f) = from {
                            m.insert("from".into(), Value::from(*f));
                        }
                        if let Some(t) = to {
                            m.insert("to".into(), Value::from(*t));
                        }
                    }
                    ClauseValues::AtLeast(n) => {
                        m.insert("atLeast".into(), Value::from(*n));
                    }
                    ClauseValues::Flag(b) => {
                        m.insert("is".into(), Value::from(*b));
                    }
                    ClauseValues::WithinDays(n) => {
                        m.insert("withinDays".into(), Value::from(*n));
                    }
                }
                if c.not {
                    m.insert("not".into(), Value::from(true));
                }
                Value::Object(m)
            })
            .collect();
        serde_json::json!({ "v": self.v, "all": all })
    }

    pub fn to_json(&self) -> String {
        self.to_value().to_string()
    }

    /// Whether any clause reads art (the CLI then reads art from disk).
    pub fn uses_art(&self) -> bool {
        self.all.iter().any(|c| c.field == RuleField::Art)
    }

    /// Whether any clause reads the facts map (sheet facts, tags,
    /// variants, player state).
    pub fn uses_facts(&self) -> bool {
        self.all.iter().any(|c| {
            matches!(
                c.field,
                RuleField::Genre
                    | RuleField::Language
                    | RuleField::Year
                    | RuleField::Players
                    | RuleField::Tag
                    | RuleField::Variant
                    | RuleField::Status
                    | RuleField::Rating
                    | RuleField::Played
                    | RuleField::Achievements
                    | RuleField::Integrity
            )
        })
    }

    /// Evaluates the rule on one game (§6.3 semantics).
    pub fn eval(&self, s: &Subject) -> Eval {
        let mut unknown = false;
        for c in &self.all {
            match clause_eval(c, s) {
                Some(true) => {}
                Some(false) => return Eval::NoMatch,
                None => unknown = true,
            }
        }
        if unknown {
            Eval::Unknown
        } else {
            Eval::Match
        }
    }
}

/// `Some(matches)`, or `None` when the art is unknown.
fn clause_eval(c: &Clause, s: &Subject) -> Option<bool> {
    let positive = match (&c.values, c.field) {
        (ClauseValues::Flag(b), _) => return Some(s.favorite == *b),
        (ClauseValues::Ids(ids), RuleField::Art) => {
            let art = s.art.as_ref()?;
            ids.iter().any(|v| art.has(v))
        }
        (ClauseValues::Ids(ids), field) => {
            let one = |v: &str| -> Vec<String> { vec![v.to_string()] };
            let have: Vec<String> = match field {
                RuleField::System => one(&s.system_id),
                RuleField::Location => one(&s.location_id),
                RuleField::Ext => one(&s.ext.to_lowercase()),
                RuleField::Region => s.regions.clone(),
                RuleField::Genre => s.genres.iter().map(|g| name_norm(g)).collect(),
                RuleField::Language => s.languages.iter().map(|g| name_norm(g)).collect(),
                RuleField::Tag => s.tags.clone(),
                RuleField::Variant => s.variants.clone(),
                RuleField::Status => one(s.status.as_deref().unwrap_or("not-played")),
                RuleField::Achievements if s.achievements.is_empty() => one("unchecked"),
                RuleField::Achievements => s.achievements.clone(),
                RuleField::Integrity if s.integrity.is_empty() => one("unchecked"),
                RuleField::Integrity => s.integrity.clone(),
                _ => Vec::new(),
            };
            let have: Vec<String> = have.into_iter().filter(|v| !v.is_empty()).collect();
            if have.is_empty() {
                false
            } else {
                let fold = matches!(field, RuleField::Genre | RuleField::Language);
                ids.iter().any(|want| {
                    let want = if fold { name_norm(want) } else { want.clone() };
                    have.contains(&want)
                })
            }
        }
        (ClauseValues::Range { from, to }, _) => match s.year {
            None => false,
            Some(y) => from.is_none_or(|f| y >= f) && to.is_none_or(|t| y <= t),
        },
        (ClauseValues::AtLeast(n), RuleField::Rating) => s.rating.is_some_and(|r| r >= *n),
        (ClauseValues::AtLeast(n), _) => s.players_max.is_some_and(|p| p >= *n),
        (ClauseValues::WithinDays(n), _) => s
            .last_played
            .is_some_and(|t| t >= s.now - i64::from(*n) * 86_400),
    };
    Some(positive != c.not)
}
