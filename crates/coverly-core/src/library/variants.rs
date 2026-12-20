//! Variant labels (tanda C spec C5, C6): beta, demo, prototype,
//! translation, hack, unlicensed and «not a game», derived from the file
//! name, the identification DAT and the ScreenScraper ROM flags. The
//! person's correction wins whole and can be reverted; a refresh never
//! touches it.

use std::collections::{BTreeSet, HashMap};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::play::PlayError;
use super::LibraryDb;
use crate::identify::names::{parse_tags, ModClass, ReleaseClass};
use crate::volumes::VolumeResolver;

/// One variant label (C5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Variant {
    Beta,
    Demo,
    Prototype,
    Translation,
    Hack,
    Unlicensed,
    NotGame,
}

impl Variant {
    /// Every label, in display order.
    pub const ALL: [Variant; 7] = [
        Variant::Beta,
        Variant::Demo,
        Variant::Prototype,
        Variant::Translation,
        Variant::Hack,
        Variant::Unlicensed,
        Variant::NotGame,
    ];

    /// The wire name (`beta`, `not-game`…).
    pub fn as_str(self) -> &'static str {
        match self {
            Variant::Beta => "beta",
            Variant::Demo => "demo",
            Variant::Prototype => "prototype",
            Variant::Translation => "translation",
            Variant::Hack => "hack",
            Variant::Unlicensed => "unlicensed",
            Variant::NotGame => "not-game",
        }
    }

    pub fn parse(s: &str) -> Option<Variant> {
        Variant::ALL.into_iter().find(|v| v.as_str() == s)
    }
}

/// Where a variant list comes from (C6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VariantSource {
    /// The person's correction.
    User,
    /// The identification DAT's canonical name and its BIOS mark.
    Nointro,
    /// The ScreenScraper ROM flags.
    Screenscraper,
    /// The file name and the game kind, computed on read.
    Scan,
}

impl VariantSource {
    pub fn as_str(self) -> &'static str {
        match self {
            VariantSource::User => "user",
            VariantSource::Nointro => "nointro",
            VariantSource::Screenscraper => "screenscraper",
            VariantSource::Scan => "scan",
        }
    }

    pub fn parse(s: &str) -> Option<VariantSource> {
        Some(match s {
            "user" => VariantSource::User,
            "nointro" => VariantSource::Nointro,
            "screenscraper" => VariantSource::Screenscraper,
            "scan" => VariantSource::Scan,
            _ => return None,
        })
    }
}

/// Name groups that mark a program that is not a game (C5).
const NOT_GAME_GROUPS: [&str; 4] = ["Program", "Test Program", "Application", "Enhancement Chip"];

/// The variant labels a No-Intro / Redump style name carries (C5).
pub fn variants_of_name(name: &str) -> BTreeSet<Variant> {
    let tags = parse_tags(name);
    let mut out = BTreeSet::new();
    match tags.class {
        ReleaseClass::Beta => {
            out.insert(Variant::Beta);
        }
        ReleaseClass::Proto => {
            out.insert(Variant::Prototype);
        }
        ReleaseClass::Demo | ReleaseClass::Sample => {
            out.insert(Variant::Demo);
        }
        ReleaseClass::Retail => {}
    }
    match tags.modification {
        ModClass::Hack | ModClass::Trainer => {
            out.insert(Variant::Hack);
        }
        ModClass::Translation => {
            out.insert(Variant::Translation);
        }
        ModClass::Unlicensed | ModClass::Pirate => {
            out.insert(Variant::Unlicensed);
        }
        ModClass::Original | ModClass::Fixed => {}
    }
    if name.contains("[BIOS]")
        || tags
            .unknown_groups
            .iter()
            .any(|g| NOT_GAME_GROUPS.contains(&g.trim()))
    {
        out.insert(Variant::NotGame);
    }
    out
}

/// The `scan` labels of a game: its primary file's stem and its kind.
pub fn scan_variants(rel_path: &str, kind: &str) -> BTreeSet<Variant> {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    // A folder game has no extension to take off.
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() && kind != "folder" => stem,
        _ => name,
    };
    let mut out = variants_of_name(stem);
    if kind == "demo" {
        out.insert(Variant::Demo);
    }
    out
}

/// The labels shown and where they come from (C6): the person's list
/// whole; otherwise the first stored source in the order DAT ›
/// ScreenScraper; otherwise the scan.
///
/// An empty list means «none» only from the person (by choice) or the DAT
/// (a matched clean dump). ScreenScraper answers with no `rom` flags far
/// more often than it answers «clean» (a sheet found by id or name, or an
/// answer cached by an older build), so its empty list is no opinion and
/// the scan's labels stay.
pub fn resolve_variants(
    rows: &[(VariantSource, Vec<Variant>)],
    scan: &BTreeSet<Variant>,
) -> (Vec<Variant>, VariantSource) {
    for want in [
        VariantSource::User,
        VariantSource::Nointro,
        VariantSource::Screenscraper,
    ] {
        if let Some((_, v)) = rows.iter().find(|(s, _)| *s == want) {
            if want == VariantSource::Screenscraper && v.is_empty() {
                continue;
            }
            let set: BTreeSet<Variant> = v.iter().copied().collect();
            return (set.into_iter().collect(), want);
        }
    }
    (scan.iter().copied().collect(), VariantSource::Scan)
}

/// One source's stored list.
pub type VariantRow = (VariantSource, Vec<Variant>);

fn parse_list(json: &str) -> Vec<Variant> {
    serde_json::from_str::<Vec<String>>(json)
        .unwrap_or_default()
        .iter()
        .filter_map(|s| Variant::parse(s))
        .collect()
}

fn to_json(v: &[Variant]) -> String {
    let set: BTreeSet<Variant> = v.iter().copied().collect();
    let keys: Vec<&str> = set.iter().map(|v| v.as_str()).collect();
    serde_json::to_string(&keys).unwrap_or_else(|_| "[]".into())
}

impl LibraryDb {
    /// The stored variant rows of one game.
    pub fn variant_rows(&self, game_id: &str) -> Result<Vec<VariantRow>, PlayError> {
        let mut st = self
            .conn
            .prepare_cached("SELECT source, value FROM game_variants WHERE game_id = ?1")?;
        let rows = st
            .query_map([game_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(s, v)| Some((VariantSource::parse(&s)?, parse_list(&v))))
            .collect())
    }

    /// Every stored variant row, by game id.
    pub fn all_variant_rows(&self) -> Result<HashMap<String, Vec<VariantRow>>, PlayError> {
        let mut st = self
            .conn
            .prepare_cached("SELECT game_id, source, value FROM game_variants")?;
        let mut out: HashMap<String, Vec<VariantRow>> = HashMap::new();
        for row in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })? {
            let (g, s, v) = row?;
            if let Some(s) = VariantSource::parse(&s) {
                out.entry(g).or_default().push((s, parse_list(&v)));
            }
        }
        Ok(out)
    }

    /// The `scan` labels of one game (its primary path and kind).
    pub fn game_scan_variants(&self, game_id: &str) -> Result<BTreeSet<Variant>, PlayError> {
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT rel_path, kind FROM games WHERE id = ?1",
                [game_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (rel, kind) = row.ok_or_else(|| PlayError::UnknownGame(game_id.to_string()))?;
        Ok(scan_variants(&rel, &kind))
    }

    /// The resolved labels of one game and their source, plus every
    /// source's own list (the sheet's «Otros valores»).
    pub fn game_variants(
        &self,
        game_id: &str,
    ) -> Result<(Vec<Variant>, VariantSource, Vec<VariantRow>), PlayError> {
        let scan = self.game_scan_variants(game_id)?;
        let mut rows = self.variant_rows(game_id)?;
        let (v, s) = resolve_variants(&rows, &scan);
        rows.push((VariantSource::Scan, scan.into_iter().collect()));
        rows.sort_by_key(|(s, _)| *s);
        Ok((v, s, rows))
    }

    /// Replaces the stored list of a gathered source (`nointro`,
    /// `screenscraper`); the person's row is never touched.
    pub fn replace_source_variants(
        &mut self,
        game_id: &str,
        source: VariantSource,
        variants: &[Variant],
        now: i64,
    ) -> Result<(), PlayError> {
        if matches!(source, VariantSource::User | VariantSource::Scan) {
            return Err(PlayError::BadVariant);
        }
        self.conn.execute(
            "INSERT INTO game_variants (game_id, source, value, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (game_id, source) DO UPDATE SET value = excluded.value,
               updated_at = excluded.updated_at",
            params![game_id, source.as_str(), to_json(variants), now],
        )?;
        Ok(())
    }

    /// Drops a gathered source's row (the source no longer says anything).
    pub fn clear_source_variants(
        &mut self,
        game_id: &str,
        source: VariantSource,
    ) -> Result<(), PlayError> {
        if matches!(source, VariantSource::User | VariantSource::Scan) {
            return Err(PlayError::BadVariant);
        }
        self.conn.execute(
            "DELETE FROM game_variants WHERE game_id = ?1 AND source = ?2",
            params![game_id, source.as_str()],
        )?;
        Ok(())
    }

    /// The person's correction: the whole list, possibly empty («none by
    /// choice»). Refused for a game whose location is not connected (C13).
    pub fn set_user_variants(
        &mut self,
        game_id: &str,
        variants: &[Variant],
        r: &dyn VolumeResolver,
        now: i64,
    ) -> Result<(), PlayError> {
        self.check_games_online(&[game_id.to_string()], r)?;
        self.backup_daily()?;
        self.conn.execute(
            "INSERT INTO game_variants (game_id, source, value, updated_at) VALUES (?1, 'user', ?2, ?3)
             ON CONFLICT (game_id, source) DO UPDATE SET value = excluded.value,
               updated_at = excluded.updated_at",
            params![game_id, to_json(variants), now],
        )?;
        Ok(())
    }

    /// «Volver a {fuente}»: drops the person's correction.
    pub fn revert_user_variants(
        &mut self,
        game_id: &str,
        r: &dyn VolumeResolver,
    ) -> Result<(), PlayError> {
        self.check_games_online(&[game_id.to_string()], r)?;
        self.backup_daily()?;
        self.conn.execute(
            "DELETE FROM game_variants WHERE game_id = ?1 AND source = 'user'",
            [game_id],
        )?;
        Ok(())
    }
}
