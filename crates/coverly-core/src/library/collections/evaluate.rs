//! Collection membership outside the app (tanda 3.3 spec K4–K6): the CLI
//! lists manual members and evaluates smart rules in Rust over the
//! library database, the sheet facts and the art read from disk for the
//! online locations. Games of offline locations are «unknown» for an art
//! clause, never guessed.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use super::facts::GameFacts;
use super::model::{name_norm, Collection, CollectionKind, SortDir, SortField, SystemKey};
use super::rule::{ArtFacts, Eval, Rule, Subject};
use super::CollectionError;
use crate::art::{resolve_art, ArtState};
use crate::identify::names::parse_name;
use crate::library::{LibraryDb, RootState, RootStatus};
use crate::profiles::{fit_to_root, Media, Profile};
use crate::scan::{scan_library, ScanOptions};
use crate::systems::SystemDb;

/// What a collection holds for the CLI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Membership {
    /// Game ids in the collection's order.
    pub members: Vec<String>,
    /// Games a rule could not decide (an art clause on an offline game).
    pub unknown: Vec<String>,
}

/// What evaluation reads besides the database.
pub struct EvalCtx<'a> {
    pub roots: &'a [RootStatus],
    pub facts: &'a BTreeMap<String, GameFacts>,
    /// The art of a game; `None` when unknown.
    pub art: &'a dyn Fn(&str) -> Option<ArtFacts>,
    pub include_hidden: bool,
}

/// One library game as the CLI lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameListing {
    pub id: String,
    pub root_id: String,
    pub system_id: String,
    pub title: String,
    pub rel_path: String,
    pub first_seen_at: i64,
    pub missing: bool,
}

impl LibraryDb {
    /// Every library game.
    pub fn game_listings(&self) -> Result<Vec<GameListing>, CollectionError> {
        let mut st = self.conn.prepare(
            "SELECT id, root_id, system_id, title, rel_path, first_seen_at, missing_since IS NOT NULL
             FROM games",
        )?;
        let rows = st
            .query_map([], |r| {
                Ok(GameListing {
                    id: r.get(0)?,
                    root_id: r.get(1)?,
                    system_id: r.get(2)?,
                    title: r.get(3)?,
                    rel_path: r.get(4)?,
                    first_seen_at: r.get(5)?,
                    missing: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn ext_of(rel: &str) -> String {
    let name = file_name(rel);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_lowercase(),
        _ => String::new(),
    }
}

fn stem_of(rel: &str) -> &str {
    let name = file_name(rel);
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    }
}

/// The rule subject of one game; `now` is the Unix time `played` counts
/// back from.
pub fn subject_of(
    g: &GameListing,
    facts: Option<&GameFacts>,
    art: Option<ArtFacts>,
    favorite: bool,
    now: i64,
) -> Subject {
    let regions = parse_name(stem_of(&g.rel_path), false)
        .regions
        .into_iter()
        .filter_map(|r| serde_json::to_value(r).ok())
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    Subject {
        system_id: g.system_id.clone(),
        regions,
        languages: facts.map(|f| f.languages.clone()).unwrap_or_default(),
        genres: facts.map(|f| f.genres.clone()).unwrap_or_default(),
        year: facts.and_then(|f| f.year),
        location_id: g.root_id.clone(),
        players_max: facts.and_then(|f| f.players_max),
        art,
        ext: ext_of(&g.rel_path),
        favorite,
        tags: facts.map(|f| f.tags.clone()).unwrap_or_default(),
        variants: facts.map(|f| f.variants.clone()).unwrap_or_default(),
        status: facts
            .and_then(|f| f.play.as_ref())
            .map(|p| p.status.clone()),
        rating: facts.and_then(|f| f.play.as_ref()).and_then(|p| p.rating),
        last_played: facts
            .and_then(|f| f.play.as_ref())
            .and_then(|p| p.last_played),
        now,
        achievements: facts
            .and_then(|f| f.ra.as_ref())
            .map(super::facts::RaFacts::values)
            .unwrap_or_default(),
        integrity: facts
            .and_then(|f| f.integrity.as_ref())
            .map(super::facts::IntegrityFacts::values)
            .unwrap_or_default(),
    }
}

fn system_members(db: &LibraryDb, key: SystemKey) -> Result<HashSet<String>, CollectionError> {
    Ok(db.system_collection(key)?.members.into_iter().collect())
}

/// The games of `c`, in its order, with hidden games left out unless
/// `ctx.include_hidden` (Ocultos itself always lists its members, K6).
pub fn members_of(
    db: &LibraryDb,
    c: &Collection,
    ctx: &EvalCtx<'_>,
) -> Result<Membership, CollectionError> {
    let games = db.game_listings()?;
    let by_id: HashMap<&str, &GameListing> = games.iter().map(|g| (g.id.as_str(), g)).collect();
    let hidden = system_members(db, SystemKey::Hidden)?;
    let keep_hidden = ctx.include_hidden || c.system_key == Some(SystemKey::Hidden);
    let mut out = Membership::default();
    let mut members: Vec<&GameListing> = match c.kind {
        CollectionKind::Smart => {
            let Some(rule) = c.rule_json.as_deref().and_then(|r| Rule::parse(r).ok()) else {
                // A rule a newer build wrote: counted as nothing.
                return Ok(out);
            };
            let favorites = system_members(db, SystemKey::Favorites)?;
            let now = crate::time::now_unix();
            let mut hits = Vec::new();
            for g in &games {
                let s = subject_of(
                    g,
                    ctx.facts.get(&g.id),
                    (ctx.art)(&g.id),
                    favorites.contains(&g.id),
                    now,
                );
                match rule.eval(&s) {
                    Eval::Match => hits.push(g),
                    Eval::Unknown => out.unknown.push(g.id.clone()),
                    Eval::NoMatch => {}
                }
            }
            hits
        }
        _ => c
            .members
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).copied())
            .collect(),
    };
    members.retain(|g| keep_hidden || !hidden.contains(&g.id));
    out.unknown.retain(|id| keep_hidden || !hidden.contains(id));
    if c.sort.field != SortField::Manual {
        members.sort_by(|a, b| {
            let ord = match c.sort.field {
                SortField::Name => name_norm(&a.title).cmp(&name_norm(&b.title)),
                SortField::System => a
                    .system_id
                    .cmp(&b.system_id)
                    .then_with(|| name_norm(&a.title).cmp(&name_norm(&b.title))),
                SortField::Added => a.first_seen_at.cmp(&b.first_seen_at),
                SortField::Year => {
                    let ya = ctx.facts.get(&a.id).and_then(|f| f.year);
                    let yb = ctx.facts.get(&b.id).and_then(|f| f.year);
                    match (ya, yb) {
                        (Some(x), Some(y)) => x.cmp(&y),
                        // Unknown year last whatever the direction.
                        (Some(_), None) => return Ordering::Less,
                        (None, Some(_)) => return Ordering::Greater,
                        (None, None) => Ordering::Equal,
                    }
                }
                SortField::LastPlayed => {
                    let last = |id: &str| {
                        ctx.facts
                            .get(id)
                            .and_then(|f| f.play.as_ref())
                            .and_then(|p| p.last_played)
                    };
                    match (last(&a.id), last(&b.id)) {
                        // Oldest first in `asc`, newest first in `desc`;
                        // never played last whatever the direction.
                        (Some(x), Some(y)) => x.cmp(&y),
                        (Some(_), None) => return Ordering::Less,
                        (None, Some(_)) => return Ordering::Greater,
                        (None, None) => Ordering::Equal,
                    }
                }
                SortField::Manual => Ordering::Equal,
            };
            let ord = if c.sort.dir == SortDir::Desc {
                ord.reverse()
            } else {
                ord
            };
            ord.then_with(|| a.id.cmp(&b.id))
        });
    }
    out.members = members.into_iter().map(|g| g.id.clone()).collect();
    Ok(out)
}

/// The art of every game of the online locations, read from disk with the
/// library layout (the audit's scan). Offline games are absent (unknown).
pub fn disk_art(
    db: &LibraryDb,
    roots: &[RootStatus],
    layout: &Profile,
    systems: &SystemDb,
) -> Result<HashMap<String, ArtFacts>, CollectionError> {
    let mut out = HashMap::new();
    for root in roots.iter().filter(|r| r.state == RootState::Online) {
        let Some(path) = root.path.as_deref() else {
            continue;
        };
        let ids = db.game_ids_by_path(&root.id)?;
        let mut flat = layout.clone();
        flat.roms_root = String::new();
        let fitted = fit_to_root(&flat, path, systems);
        let media: Vec<Media> = Media::ALL
            .into_iter()
            .filter(|m| fitted.slot(*m).is_some())
            .collect();
        let scan = scan_library(path, &fitted, systems, &ScanOptions::default());
        for system in resolve_art(&scan, &fitted, systems, &media) {
            for rom in system.roms {
                let rel = rel_of(&rom.rom.path, path);
                let Some((id, _)) = ids.get(&rel) else {
                    continue;
                };
                let missing = |m: Media| rom.art.get(&m) == Some(&ArtState::Missing);
                out.insert(
                    id.clone(),
                    ArtFacts {
                        cover_missing: missing(Media::Cover),
                        screenshot_missing: missing(Media::Screenshot),
                        title_missing: missing(Media::Title),
                        missing: media
                            .iter()
                            .copied()
                            .filter(|m| !m.is_legacy() && missing(*m))
                            .collect(),
                    },
                );
            }
        }
    }
    Ok(out)
}

fn rel_of(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// The members of each of `colls` (by collection id), reading the sheet
/// facts and the disk's art only when a rule needs them.
pub fn evaluate_all(
    db: &LibraryDb,
    colls: &[Collection],
    roots: &[RootStatus],
    layout: &Profile,
    systems: &SystemDb,
    prefs: &crate::metadata::ResolvePrefs,
    include_hidden: bool,
) -> Result<HashMap<String, Membership>, CollectionError> {
    let rules: Vec<Rule> = colls
        .iter()
        .filter_map(|c| c.rule_json.as_deref())
        .filter_map(|r| Rule::parse(r).ok())
        .collect();
    let facts = if rules.iter().any(Rule::uses_facts) {
        db.game_facts(prefs)?
    } else {
        BTreeMap::new()
    };
    let art = if rules.iter().any(Rule::uses_art) {
        disk_art(db, roots, layout, systems)?
    } else {
        HashMap::new()
    };
    let lookup = |g: &str| art.get(g).cloned();
    let ctx = EvalCtx {
        roots,
        facts: &facts,
        art: &lookup,
        include_hidden,
    };
    colls
        .iter()
        .map(|c| Ok((c.id.clone(), members_of(db, c, &ctx)?)))
        .collect()
}
