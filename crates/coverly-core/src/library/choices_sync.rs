//! The art choices follow the game id (tanda B B14, spec §7.4). The
//! library database holds each game's chosen art; `art-choices.json`
//! stays a path-keyed mirror that fill and the CLI read. After every
//! snapshot sync of a location the two are reconciled: moved games take
//! their pins and identities along, the database's choices fill can use
//! are mirrored (see `mirror_of`), and pins only the mirror has (made by the CLI, or before tanda B) are
//! taken into the database. Pins of missing games are never deleted.

use std::path::{Path, PathBuf};

use rusqlite::params;

use super::art_store::{self, KeptArt};
use super::snapshot::MovedGame;
use super::{LibraryDb, LibraryDbError, RootStatus};
use crate::art::choices::{kept_path, ArtChoice, ArtChoices, CHOICES_DIR};
use crate::identify::overrides::Overrides;
use crate::metadata::GameIdKind;

/// Meta key set when the one-time import ran.
pub const IMPORTED_META: &str = "choices_imported_at";

/// What one reconcile did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Paths whose pins or identity moved with their game.
    pub rekeyed: usize,
    /// Database choices written into the mirror.
    pub mirrored: usize,
    /// Mirror pins taken into the database.
    pub imported: usize,
}

/// The present games of `root_id`: (id, rel path).
fn present_games(db: &LibraryDb, root_id: &str) -> Result<Vec<(String, String)>, LibraryDbError> {
    let mut st = db.conn().prepare(
        "SELECT id, rel_path FROM games WHERE root_id = ?1 AND missing_since IS NULL ORDER BY rel_path",
    )?;
    let rows = st
        .query_map(params![root_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<(String, String)>, _>>()?;
    Ok(rows)
}

/// A rel path from the database joined under the location, refused when
/// it could leave it (absolute, `..`).
pub(super) fn under(root: &Path, rel: &str) -> Option<PathBuf> {
    let rel = Path::new(rel);
    let plain = rel
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    (plain && !rel.as_os_str().is_empty()).then(|| root.join(rel))
}

/// The mirror's form of a database choice, when fill can use it: a choice
/// of a fill source (`settings::KNOWN_SOURCES`) with its URL. An upload, a
/// title-search pick without URL or a scan stays in the database only:
/// fill could not fetch it again. The pin never carries kept bytes: the
/// mirror's kept marks are fill's own (a slot the layout lacks), never a
/// copy of the library's store.
fn mirror_of(art: &KeptArt) -> Option<ArtChoice> {
    let url = art.url.clone().filter(|u| !u.is_empty())?;
    if !crate::settings::KNOWN_SOURCES.contains(&art.source.as_str()) {
        return None;
    }
    Some(ArtChoice {
        source: art.source.clone(),
        asset_id: art.asset_id,
        url,
        style: art.style.clone(),
        size: art.size,
        animated: art.animated,
        author: art.author.clone(),
        language: art.language.clone(),
        sha1: None,
        ext: None,
        chosen_at: art.chosen_at.unwrap_or_default(),
        previous: None,
        job: None,
    })
}

/// Whether fill can use `art` through the mirror (a fill source with a
/// URL); the rest is pinned from the library itself (`library::pins`).
pub(crate) fn mirrorable(art: &KeptArt) -> bool {
    mirror_of(art).is_some()
}

/// The database's form of a mirror pin; its kept bytes are copied into
/// the library store when present.
fn kept_of(
    slot: crate::profiles::Media,
    c: &ArtChoice,
    library_dir: &Path,
    data_dir: &Path,
) -> KeptArt {
    let mut art = KeptArt {
        slot,
        sha1: None,
        ext: None,
        source: c.source.clone(),
        url: (!c.url.is_empty()).then(|| c.url.clone()),
        asset_id: c.asset_id,
        author: c.author.clone(),
        language: c.language.clone(),
        bytes: None,
        style: c.style.clone(),
        size: c.size,
        animated: c.animated,
        chosen_at: Some(c.chosen_at),
    };
    if let (Some(sha1), Some(ext)) = (&c.sha1, &c.ext) {
        let bytes =
            kept_path(&data_dir.join(CHOICES_DIR), sha1, ext).and_then(|p| std::fs::read(p).ok());
        if let Some(bytes) = bytes {
            if let Ok(stored) = art_store::keep(library_dir, &bytes, ext) {
                art.sha1 = Some(stored);
                art.bytes = u64::try_from(bytes.len()).ok();
                art.ext = Some(ext.clone());
            }
        }
    }
    art
}

/// Whether the mirror pin and the database choice are the same image.
fn same(c: &ArtChoice, art: &KeptArt) -> bool {
    c.source == art.source
        && c.asset_id == art.asset_id
        && c.url == art.url.clone().unwrap_or_default()
        && c.chosen_at == art.chosen_at.unwrap_or_default()
}

/// Takes the mirror's pins of one game that the database lacks (or that
/// are newer than its choice) into the database; mirrors the rest.
#[allow(clippy::too_many_arguments)]
fn sync_game(
    db: &mut LibraryDb,
    library_dir: &Path,
    data_dir: &Path,
    choices: &mut ArtChoices,
    game_id: &str,
    rom: &Path,
    now: i64,
    mirror: bool,
    report: &mut ReconcileReport,
) -> Result<(), LibraryDbError> {
    let chosen = db.chosen_art(game_id)?;
    let pins: Vec<(crate::profiles::Media, ArtChoice)> = choices
        .get(rom)
        .map(|g| g.slots.iter().map(|(m, c)| (*m, c.clone())).collect())
        .unwrap_or_default();
    for (slot, pin) in &pins {
        let in_db = chosen.iter().find(|a| a.slot == *slot);
        let newer = in_db.is_none_or(|a| !same(pin, a) && pin.chosen_at > a.chosen_at.unwrap_or(0));
        if newer {
            db.choose_art(game_id, &kept_of(*slot, pin, library_dir, data_dir), now)?;
            report.imported += 1;
        }
    }
    if !mirror {
        return Ok(());
    }
    for art in db.chosen_art(game_id)? {
        let differs = choices
            .slot(rom, art.slot)
            .is_none_or(|pin| !same(pin, &art));
        if !differs {
            continue;
        }
        if let Some(pin) = mirror_of(&art) {
            choices.pin(rom, art.slot, pin);
            report.mirrored += 1;
        }
    }
    Ok(())
}

/// Spec §7.4 steps 1–4 for one location after a snapshot sync. The caller
/// saves `choices` and `overrides` once afterwards. An offline location
/// changes nothing.
#[allow(clippy::too_many_arguments)]
pub fn reconcile_choices(
    db: &mut LibraryDb,
    library_dir: &Path,
    data_dir: &Path,
    choices: &mut ArtChoices,
    overrides: &mut Overrides,
    root: &RootStatus,
    moved: &[MovedGame],
    now: i64,
) -> Result<ReconcileReport, LibraryDbError> {
    let mut report = ReconcileReport::default();
    let Some(base) = root.path.as_deref() else {
        return Ok(report);
    };
    for m in moved {
        let (Some(from), Some(to)) = (under(base, &m.from), under(base, &m.to)) else {
            continue;
        };
        let a = choices.rekey(&from, &to);
        let b = overrides.rekey(&from, &to);
        if a || b {
            report.rekeyed += 1;
        }
    }
    for (game_id, rel) in present_games(db, &root.id)? {
        let Some(rom) = under(base, &rel) else {
            continue;
        };
        sync_game(
            db,
            library_dir,
            data_dir,
            choices,
            &game_id,
            &rom,
            now,
            true,
            &mut report,
        )?;
    }
    Ok(report)
}

/// Step 3 for every online location, once per library (meta
/// [`IMPORTED_META`]): pins made before tanda B enter the database, and
/// the SteamGridDB game picked for a ROM becomes its `steamgriddb` id.
/// Returns how many pins were imported (0 on later calls).
pub fn import_choices_once(
    db: &mut LibraryDb,
    library_dir: &Path,
    data_dir: &Path,
    choices: &ArtChoices,
    roots: &[RootStatus],
    now: i64,
) -> Result<usize, LibraryDbError> {
    if db.meta(IMPORTED_META)?.is_some() {
        return Ok(0);
    }
    let mut report = ReconcileReport::default();
    let mut scratch = choices.clone();
    for root in roots {
        let Some(base) = root.path.as_deref() else {
            continue;
        };
        for (game_id, rel) in present_games(db, &root.id)? {
            let Some(rom) = under(base, &rel) else {
                continue;
            };
            sync_game(
                db,
                library_dir,
                data_dir,
                &mut scratch,
                &game_id,
                &rom,
                now,
                false,
                &mut report,
            )?;
            let sgdb = choices.get(&rom).and_then(|g| g.sgdb_game.as_ref());
            if let Some(game) = sgdb {
                let has = db
                    .ext_ids(&game_id)?
                    .iter()
                    .any(|e| e.kind == GameIdKind::Steamgriddb);
                if !has {
                    db.set_user_ext_id(
                        &game_id,
                        GameIdKind::Steamgriddb,
                        Some(game.id.to_string()),
                        now,
                    )?;
                }
            }
        }
    }
    db.set_meta(IMPORTED_META, &now.to_string())?;
    Ok(report.imported)
}
