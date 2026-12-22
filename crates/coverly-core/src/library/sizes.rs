//! What each game takes, part by part (storage spec S2–S6), measured while
//! a location is scanned: metadata only, no file is opened. Sizes are the
//! files' lengths, as everywhere in the app.
//!
//! A game shows its whole size; `shared` says how much of it another game
//! of the location already counts (one picture for two games, two hard
//! links to one file), so totals add `bytes - shared` and no byte twice.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::Metadata;
use std::path::{Path, PathBuf};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::snapshot::{files_below, rel, FileRole, GameKind, ScannedRoot};
use super::{LibraryDb, LibraryDbError};
use crate::art::{resolve_art, ArtState};
use crate::consoles::is_key_material;
use crate::game_folder::FixedFolder;
use crate::profiles::{Media, Profile};
use crate::scan::{LibraryScan, RomEntry};
use crate::systems::SystemDb;

/// A part of a game's size (S2). Saves are not one yet: they come with
/// block 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    /// The ROM, its discs and tracks, and its licences (by size only).
    Base,
    Updates,
    Dlc,
    /// The whole of a demo, which is a game of its own (S4).
    Demo,
    Mods,
    Cheats,
    Extras,
    Art,
}

impl Part {
    pub const ALL: [Part; 8] = [
        Part::Base,
        Part::Updates,
        Part::Dlc,
        Part::Demo,
        Part::Mods,
        Part::Cheats,
        Part::Extras,
        Part::Art,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Part::Base => "base",
            Part::Updates => "updates",
            Part::Dlc => "dlc",
            Part::Demo => "demo",
            Part::Mods => "mods",
            Part::Cheats => "cheats",
            Part::Extras => "extras",
            Part::Art => "art",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Part> {
        Part::ALL.into_iter().find(|p| p.as_str() == text)
    }
}

/// One part of one game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartSize {
    pub part: Part,
    pub bytes: u64,
    pub files: u32,
    /// Bytes another game already counts.
    pub shared: u64,
}

/// What a scan measured, by the games' and files' path in the location.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SizeIndex {
    /// Whether the parts were measured: a sync leaves the stored ones
    /// alone otherwise.
    pub measured: bool,
    pub parts: BTreeMap<String, Vec<PartSize>>,
    /// `dev:ino` of each file with more than one hard link.
    pub links: BTreeMap<String, String>,
    /// The full game of each demo that has one in the location.
    pub demo_of: BTreeMap<String, String>,
}

/// `dev:ino` of a file with more than one hard link; `None` otherwise, and
/// always on Windows, where links are not looked at (S5).
#[cfg(unix)]
pub fn link_key(meta: &Metadata) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    (meta.nlink() > 1).then(|| format!("{}:{}", meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
pub fn link_key(_meta: &Metadata) -> Option<String> {
    None
}

/// The files of one game that a scan does not list as its files.
#[derive(Default)]
struct Extra {
    /// `(part, path, size, link key)`.
    files: Vec<(Part, PathBuf, u64, Option<String>)>,
}

impl Extra {
    fn push(&mut self, part: Part, path: PathBuf) {
        // A link is not the game's own bytes.
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            return;
        };
        if meta.is_file() {
            self.files.push((part, path, meta.len(), link_key(&meta)));
        }
    }
}

/// The part a file of a folder game belongs to, by the first folder below
/// the game; `None` for its saves.
fn part_inside(path: &Path, game: &Path, main: Part) -> Option<Part> {
    let mut below = path.strip_prefix(game).ok()?.components();
    let first = below.next()?;
    if below.next().is_none() {
        return Some(main);
    }
    match FixedFolder::from_dir_name(&first.as_os_str().to_string_lossy()) {
        Some(FixedFolder::Updates) => Some(Part::Updates),
        Some(FixedFolder::Dlc) => Some(Part::Dlc),
        Some(FixedFolder::Mods) => Some(Part::Mods),
        Some(FixedFolder::Cheats) => Some(Part::Cheats),
        Some(FixedFolder::Extras) => Some(Part::Extras),
        Some(FixedFolder::Saves) => None,
        None => Some(main),
    }
}

/// The mods, cheats and extras of a base at a game folder's root, and the
/// licences beside it. One listing of the folder; the fixed folders the
/// scan found empty are not walked (S3).
fn game_folder_extras(entry: &RomEntry, extra: &mut Extra) {
    let (Some(counts), Some(folder)) = (entry.fixed_counts, entry.path.parent()) else {
        return;
    };
    let Ok(listing) = std::fs::read_dir(folder) else {
        return;
    };
    for item in listing.flatten() {
        let Ok(kind) = item.file_type() else {
            continue;
        };
        let name = item.file_name();
        let name = name.to_string_lossy();
        if kind.is_file() {
            if !name.starts_with("._") && is_key_material(&name) {
                extra.push(Part::Base, item.path());
            }
            continue;
        }
        if !kind.is_dir() {
            continue;
        }
        let part = match FixedFolder::from_dir_name(&name) {
            Some(FixedFolder::Mods) if counts.mods > 0 => Part::Mods,
            Some(FixedFolder::Cheats) if counts.cheats > 0 => Part::Cheats,
            Some(FixedFolder::Extras) if counts.extras > 0 => Part::Extras,
            _ => continue,
        };
        let mut inside = Vec::new();
        files_below(&item.path(), &mut inside);
        for path in inside {
            extra.push(part, path);
        }
    }
}

/// What the games of `scanned` take (S2–S5). `scanned` was built from
/// `scan`; the sizes it already read are not read again. Art comes from
/// one pass of [`resolve_art`] over the location.
pub fn measure(
    scan: &LibraryScan,
    scanned: &ScannedRoot,
    root: &Path,
    profile: &Profile,
    systems: &SystemDb,
) -> SizeIndex {
    let mut links = scanned.sizes.links.clone();
    let mut demo_of = BTreeMap::new();
    let mut extras: Vec<Extra> = Vec::with_capacity(scanned.games.len());
    let art = resolve_art(scan, profile, systems, &Media::ALL);
    // `scanned.games` holds the entries of the known systems in scan order.
    for system in art.iter().filter(|s| s.scan.system_id.is_some()) {
        for game in &system.roms {
            let mut extra = Extra::default();
            game_folder_extras(&game.rom, &mut extra);
            let mut seen: HashSet<&Path> = HashSet::new();
            for state in game.art.values() {
                if let ArtState::Present { path } = state {
                    if seen.insert(path) {
                        extra.push(Part::Art, path.clone());
                    }
                }
            }
            extras.push(extra);
            if let Some(full) = game.rom.demo_of.and_then(|i| system.roms.get(i)) {
                demo_of.insert(rel(&game.rom.path, root), rel(&full.rom.path, root));
            }
        }
    }
    let mut order: Vec<usize> = (0..scanned.games.len()).collect();
    order.sort_by(|&a, &b| scanned.games[a].rel_path.cmp(&scanned.games[b].rel_path));
    let mut counted: HashSet<String> = HashSet::new();
    let mut parts = BTreeMap::new();
    for i in order {
        let game = &scanned.games[i];
        let mut sums: BTreeMap<Part, PartSize> = BTreeMap::new();
        let mut add = |part: Part, size: u64, key: String| {
            let sum = sums.entry(part).or_insert(PartSize {
                part,
                bytes: 0,
                files: 0,
                shared: 0,
            });
            sum.bytes += size;
            sum.files += 1;
            if !counted.insert(key) {
                sum.shared += size;
            }
        };
        let main = if game.kind == GameKind::Demo {
            Part::Demo
        } else {
            Part::Base
        };
        let game_path = Path::new(&game.rel_path);
        let is_art: HashSet<String> = extras
            .get(i)
            .map(|e| {
                e.files
                    .iter()
                    .map(|(_, p, _, _)| rel(p, root))
                    .collect::<HashSet<_>>()
            })
            .unwrap_or_default();
        for file in &game.files {
            let part = match file.role {
                FileRole::Update => Part::Updates,
                FileRole::Dlc => Part::Dlc,
                FileRole::Mod => Part::Mods,
                FileRole::Cheat => Part::Cheats,
                FileRole::Extra => Part::Extras,
                FileRole::Rom | FileRole::DiscMember | FileRole::Licence => {
                    let path = Path::new(&file.rel_path);
                    // A disc or track sits beside its sheet, not below it.
                    if path == game_path || !path.starts_with(game_path) {
                        main
                    } else if let Some(part) = part_inside(path, game_path, main) {
                        part
                    } else {
                        continue;
                    }
                }
            };
            if is_art.contains(&file.rel_path) {
                continue;
            }
            let key = links
                .get(&file.rel_path)
                .cloned()
                .unwrap_or_else(|| file.rel_path.clone());
            add(part, file.size, key);
        }
        for (part, path, size, link) in extras.get(i).map(|e| e.files.as_slice()).unwrap_or(&[]) {
            let rel_path = rel(path, root);
            let key = link.clone().unwrap_or_else(|| rel_path.clone());
            add(*part, *size, key);
            if let Some(link) = link {
                links.insert(rel_path, link.clone());
            }
        }
        parts.insert(game.rel_path.clone(), sums.into_values().collect());
    }
    SizeIndex {
        measured: true,
        parts,
        links,
        demo_of,
    }
}

/// Writes the measured parts and demo links of a scan; `ids` are the
/// games' ids in the order of `scanned.games`.
pub(super) fn store(
    tx: &rusqlite::Transaction<'_>,
    root_id: &str,
    scanned: &ScannedRoot,
    ids: &[String],
) -> Result<(), LibraryDbError> {
    let by_path: HashMap<&str, &str> = scanned
        .games
        .iter()
        .zip(ids)
        .map(|(g, id)| (g.rel_path.as_str(), id.as_str()))
        .collect();
    let mut clear = tx.prepare("DELETE FROM game_parts WHERE game_id = ?1")?;
    let mut insert = tx.prepare(
        "INSERT INTO game_parts (game_id, part, bytes, files, shared) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (game, id) in scanned.games.iter().zip(ids) {
        clear.execute([id])?;
        for p in scanned
            .sizes
            .parts
            .get(&game.rel_path)
            .into_iter()
            .flatten()
        {
            insert.execute(params![
                id,
                p.part.as_str(),
                p.bytes as i64,
                p.files,
                p.shared as i64
            ])?;
        }
    }
    tx.execute(
        "UPDATE games SET demo_of = NULL WHERE root_id = ?1 AND demo_of IS NOT NULL",
        [root_id],
    )?;
    let mut link = tx.prepare("UPDATE games SET demo_of = ?2 WHERE id = ?1")?;
    for (demo, full) in &scanned.sizes.demo_of {
        if let (Some(demo), Some(full)) = (by_path.get(demo.as_str()), by_path.get(full.as_str())) {
            link.execute([demo, full])?;
        }
    }
    Ok(())
}

impl LibraryDb {
    /// What game `game` takes, part by part; empty before the first scan
    /// that measured it.
    pub fn game_parts(&self, game: &str) -> Result<Vec<PartSize>, LibraryDbError> {
        let mut stmt = self
            .conn
            .prepare("SELECT part, bytes, files, shared FROM game_parts WHERE game_id = ?1")?;
        let mut out: Vec<PartSize> = stmt
            .query_map([game], part_row(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect();
        out.sort_by_key(|p| p.part);
        Ok(out)
    }
}

/// Reads `part, bytes, files, shared` starting at column `at`.
pub(super) fn part_row(
    at: usize,
) -> impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<Option<PartSize>> {
    move |r| {
        let part: String = r.get(at)?;
        Ok(match Part::parse(&part) {
            Some(part) => Some(PartSize {
                part,
                bytes: r.get::<_, i64>(at + 1)?.max(0) as u64,
                files: r.get(at + 2)?,
                shared: r.get::<_, i64>(at + 3)?.max(0) as u64,
            }),
            None => None,
        })
    }
}
