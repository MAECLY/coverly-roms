//! The library's own art pins for fill (tanda 3.3 spec §12.2). An upload
//! or a pick without URL lives only in the library database and its art
//! store: `art-choices.json` cannot carry it (`choices_sync::mirror_of`),
//! so fill reads it here and pins it, fetched back from the store through
//! the `library` art source.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use rusqlite::params;

use super::art_store::KeptArt;
use super::choices_sync::mirrorable;
use super::roots::is_within;
use super::{LibraryDb, LibraryDbError};
use crate::identify::overrides::rom_key;
use crate::profiles::Media;
use crate::volumes::VolumeResolver;

/// The chosen art fill cannot get from `art-choices.json`, per ROM.
#[derive(Clone, Debug, Default)]
pub struct LibraryPins {
    /// Keyed by `rom_key` of the ROM under the fill's root.
    by_rom: HashMap<String, Vec<KeptArt>>,
}

/// `path` below `base` as plain parts, compared like the library compares
/// locations (case-insensitive where the file system is).
pub(super) fn below(path: &Path, base: &Path) -> Option<PathBuf> {
    if !is_within(path, base) {
        return None;
    }
    let rest: PathBuf = path.components().skip(base.components().count()).collect();
    rest.components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then_some(rest)
}

/// The connected locations that overlap a folder.
pub(super) struct Under {
    /// The folder, absolute, and with its links resolved.
    pub root: PathBuf,
    pub croot: PathBuf,
    /// Location id and path.
    pub locations: Vec<(String, PathBuf)>,
}

/// The locations inside `root`, or that hold it.
pub(super) fn locations_under(
    db: &LibraryDb,
    root: &Path,
    resolver: &dyn VolumeResolver,
) -> Result<Under, LibraryDbError> {
    let root = std::path::absolute(root)?;
    let croot = root.canonicalize().unwrap_or_else(|_| root.clone());
    let locations = db
        .roots(resolver)?
        .into_iter()
        .filter_map(|loc| Some((loc.id.clone(), loc.path.clone()?)))
        .filter(|(_, lp)| is_within(lp, &croot) || is_within(&croot, lp))
        .collect();
    Ok(Under {
        root,
        croot,
        locations,
    })
}

impl LibraryPins {
    /// The pins of the games under `root` (a location, a folder inside one,
    /// or a folder holding locations). Empty when there is no library at
    /// `library_dir`, when it cannot be read, or when `root` and the
    /// locations do not overlap. Writes no pin or art; it opens the
    /// library like every other command does, so a library from an older
    /// build is migrated first (with its migration backup).
    pub fn load(library_dir: &Path, root: &Path, resolver: &dyn VolumeResolver) -> LibraryPins {
        Self::try_load(library_dir, root, resolver).unwrap_or_default()
    }

    fn try_load(
        library_dir: &Path,
        root: &Path,
        resolver: &dyn VolumeResolver,
    ) -> Option<LibraryPins> {
        let db = LibraryDb::open_existing(library_dir).ok()??;
        let Under {
            root,
            croot,
            locations,
        } = locations_under(&db, root, resolver).ok()?;
        let mut by_rom: HashMap<String, Vec<KeptArt>> = HashMap::new();
        for (loc, lp) in locations {
            for (game_id, rel) in games_with_kept_art(&db, &loc).ok()? {
                let Some(inside) = below(&lp.join(&rel), &croot) else {
                    continue;
                };
                let kept: Vec<KeptArt> = db
                    .chosen_art(&game_id)
                    .ok()?
                    .into_iter()
                    .filter(|a| a.sha1.is_some() && a.ext.is_some() && !mirrorable(a))
                    .collect();
                if !kept.is_empty() {
                    by_rom.insert(rom_key(&root.join(inside)), kept);
                }
            }
        }
        Some(LibraryPins { by_rom })
    }

    /// The library's pin of `media` for the ROM at `rom`.
    pub fn pin(&self, rom: &Path, media: Media) -> Option<&KeptArt> {
        self.by_rom
            .get(&rom_key(rom))?
            .iter()
            .find(|a| a.slot == media)
    }

    pub fn is_empty(&self) -> bool {
        self.by_rom.is_empty()
    }
}

/// Present games of `root_id` with a chosen image kept in the store.
fn games_with_kept_art(
    db: &LibraryDb,
    root_id: &str,
) -> Result<Vec<(String, String)>, rusqlite::Error> {
    let mut st = db.conn().prepare(
        "SELECT DISTINCT g.id, g.rel_path FROM games g
           JOIN art_assets a ON a.game_id = g.id AND a.chosen = 1
          WHERE g.root_id = ?1 AND g.missing_since IS NULL AND a.store_sha1 IS NOT NULL
          ORDER BY g.rel_path",
    )?;
    let rows = st
        .query_map(params![root_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}
