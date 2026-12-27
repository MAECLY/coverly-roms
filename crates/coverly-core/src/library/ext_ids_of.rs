//! The external ids the library keeps per game, for art queries (block 3.1,
//! tanda 2 §4.1): a game whose SteamGridDB, Steam or ScreenScraper id is
//! known is asked for by it, never searched by title.

use std::collections::BTreeMap;
use std::path::Path;

use super::pins::{below, locations_under, Under};
use super::LibraryDb;
use crate::identify::overrides::rom_key;
use crate::metadata::gather::known_ids;
use crate::metadata::source::{GameIdKind, SourceId};
use crate::metadata::store::ExtIdRow;
use crate::sources::{ExtId, ExtIdKind};
use crate::volumes::VolumeResolver;

/// The ids of one game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoredIds {
    /// One per kind, the person's own first.
    pub ids: Vec<(GameIdKind, String)>,
    /// Kinds the person marked «no id».
    pub blocked: Vec<GameIdKind>,
}

impl StoredIds {
    /// The ids an art source can look a game up by, the most exact first.
    /// «No id» on SteamGridDB also stops the Steam id, which SteamGridDB
    /// would turn into the same wrong game.
    pub fn art_ids(&self) -> Vec<ExtId> {
        [
            (GameIdKind::Steamgriddb, ExtIdKind::SteamGridDb),
            (GameIdKind::Steam, ExtIdKind::Steam),
            (GameIdKind::Screenscraper, ExtIdKind::Screenscraper),
        ]
        .into_iter()
        .filter(|(kind, _)| {
            !self.blocked.contains(kind)
                && !(*kind == GameIdKind::Steam && self.blocked.contains(&GameIdKind::Steamgriddb))
        })
        .filter_map(|(kind, to)| {
            let (_, value) = self.ids.iter().find(|(k, _)| *k == kind)?;
            Some(ExtId {
                kind: to,
                value: value.clone(),
            })
        })
        .collect()
    }
}

/// The stored ids of the present games under `root`, by the
/// [`rom_key`] of their path there.
/// Empty without a library at `dir` or when it cannot be read.
pub fn stored_ext_ids(
    dir: &Path,
    root: &Path,
    resolver: &dyn VolumeResolver,
) -> BTreeMap<String, StoredIds> {
    try_load(dir, root, resolver).unwrap_or_default()
}

fn try_load(
    dir: &Path,
    root: &Path,
    resolver: &dyn VolumeResolver,
) -> Option<BTreeMap<String, StoredIds>> {
    let db = LibraryDb::open_existing(dir).ok()??;
    let Under {
        root,
        croot,
        locations,
    } = locations_under(&db, root, resolver).ok()?;
    let mut out = BTreeMap::new();
    for (loc, lp) in locations {
        for (rel, rows) in rows_of(&db, &loc).ok()? {
            let Some(inside) = below(&lp.join(&rel), &croot) else {
                continue;
            };
            let (ids, blocked) = known_ids(&rows);
            out.insert(rom_key(&root.join(inside)), StoredIds { ids, blocked });
        }
    }
    Some(out)
}

/// Every id row of the present games of one location, by relative path.
fn rows_of(
    db: &LibraryDb,
    location: &str,
) -> Result<BTreeMap<String, Vec<ExtIdRow>>, rusqlite::Error> {
    let mut st = db.conn().prepare(
        "SELECT g.rel_path, e.kind, e.source, e.value, e.updated_at FROM games g
           JOIN game_ext_ids e ON e.game_id = g.id
          WHERE g.root_id = ?1 AND g.missing_since IS NULL
          ORDER BY g.rel_path, e.kind, e.source",
    )?;
    let mut out: BTreeMap<String, Vec<ExtIdRow>> = BTreeMap::new();
    let mut rows = st.query([location])?;
    while let Some(r) = rows.next()? {
        let (kind, source): (String, String) = (r.get(1)?, r.get(2)?);
        // A kind or source of a newer Coverly is left alone.
        let (Some(kind), Some(source)) = (GameIdKind::parse(&kind), SourceId::parse(&source))
        else {
            continue;
        };
        out.entry(r.get(0)?).or_default().push(ExtIdRow {
            kind,
            source,
            value: r.get(3)?,
            updated_at: r.get(4)?,
        });
    }
    Ok(out)
}
