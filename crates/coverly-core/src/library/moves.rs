//! Moving games between two locations (storage spec S9–S21): what goes
//! together, where it lands and what is refused, as an organise plan per
//! pair of locations. The copy, its verification, the journal, resume and
//! undo are the organise engine's; here the library's rows follow the
//! files.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

pub use super::job_disks::{check_job_disks, check_job_places, job_disks};
use super::snapshot::{files_below, rel, roms_dir, FileRole, GameKind};
use super::storage::location_writable;
use super::{location_label, LibraryDb, LibraryDbError, RootState, RootStatus};
use crate::art::choices::ArtChoices;
use crate::consoles::{is_key_material, licence_matches, LicenceKeys};
use crate::dedupe::companions::{companions_of, CompanionCtx, DirListings, Travel, TravelKind};
use crate::dedupe::units::{Unit, UnitKind};
use crate::identify::names::parse_name;
use crate::identify::overrides::Overrides;
use crate::organize::walk::plain_tree;
use crate::organize::{
    file_system_is_fat32, Companion, DirIndex, ItemKind, OnTaken, OrganizeAction, OrganizeItem,
    OrganizePlan, SourceFp, TransferMode,
};
use crate::profiles::{fit_to_root, Profile};
use crate::systems::SystemDb;
use crate::volumes::VolumeResolver;
use crate::write::{mtime_ns, name_key, same_entry, same_volume, Back, MoveTrace, There};

/// The first size a FAT32 file cannot have.
const FAT32_LIMIT: u64 = 1 << 32;

/// Which games go where.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveRequest {
    pub games: Vec<String>,
    /// The destination location's id.
    pub to: String,
}

/// Why a game of the request stays (S12, S13).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
pub enum MoveRefusal {
    /// Something is already at `path` of the destination.
    Taken {
        path: String,
    },
    /// It differs from the last scan.
    Changed,
    /// It is not on the disk.
    Missing,
    /// Its location is not connected.
    Offline {
        label: String,
    },
    /// Its location takes no changes, so it could not leave.
    ReadOnly {
        label: String,
    },
    SameLocation,
    /// An earlier move of it stopped halfway: part of it is at each place
    /// until that one is resumed or undone. It can only go back.
    Halfway,
    /// A symbolic link is in it, or on the way to it.
    Symlink,
    /// `file` is too big for the destination's file system.
    TooBigFat32 {
        file: String,
    },
    /// Licence or key files inside: they are never read, so they cannot be
    /// copied to another disk and verified.
    Licence {
        files: Vec<String>,
    },
}

/// A game that stays, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RefusedGame {
    pub game_id: String,
    pub title: String,
    #[serde(flatten)]
    pub why: MoveRefusal,
}

/// A game that moves, and what moves with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MovedUnit {
    pub game_id: String,
    /// The plan item that carries it.
    pub item: usize,
    /// The game's own path in each location.
    pub from_rel: String,
    pub to_rel: String,
    /// The folder or the primary file that moves.
    pub unit_from: String,
    pub unit_to: String,
    /// Bytes of the unit, without the companions of a loose game.
    pub size: u64,
}

/// The games that go from one location to another.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MoveLeg {
    pub from: String,
    pub to: String,
    pub plan: OrganizePlan,
    pub games: Vec<MovedUnit>,
}

/// What a move would do. Nothing is written.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MovePreview {
    pub legs: Vec<MoveLeg>,
    pub refused: Vec<RefusedGame>,
    /// Titles of games nobody asked for that share a folder with one.
    pub along: Vec<String>,
    /// Bytes that move.
    pub bytes: u64,
    /// Free on the destination's disk; `None` when it cannot be told.
    pub free: Option<u64>,
    /// What the destination needs: nothing for a move inside one disk.
    pub needed: u64,
    pub enough: bool,
    /// Systems whose `gamelist.xml` keeps its entry at the source (S21).
    pub gamelist_systems: Vec<String>,
}

/// A row of `games`.
struct Row {
    id: String,
    root_id: String,
    system: String,
    title: String,
    rel: String,
    kind: GameKind,
    title_id: Option<String>,
    missing: bool,
}

/// A location the plan reads or writes, with its layout as it is there.
struct Place {
    status: RootStatus,
    path: PathBuf,
    profile: Profile,
    /// The ROMs folder relative to `path` (empty: `path` itself).
    roms: String,
}

impl Place {
    fn new(status: &RootStatus, path: &Path, layout: &Profile, systems: &SystemDb) -> Place {
        let profile = fit_to_root(layout, path, systems);
        // As the snapshot reads it: a location without the layout's ROMs
        // folder holds the system folders itself (D8).
        let roms = Some(roms_dir(path, &profile))
            .filter(|dir| dir.is_dir())
            .map(|dir| rel(&dir, path))
            .unwrap_or_default();
        Place {
            status: status.clone(),
            path: path.to_path_buf(),
            profile,
            roms,
        }
    }

    fn roms_path(&self) -> PathBuf {
        join(&self.path, &self.roms)
    }

    /// `rel` below the ROMs folder: its system folder and the rest.
    fn split<'r>(&self, rel: &'r str) -> Option<(&'r str, &'r str)> {
        let below = match self.roms.as_str() {
            "" => rel,
            roms => rel.strip_prefix(roms)?.strip_prefix('/')?,
        };
        below
            .split_once('/')
            .filter(|(a, b)| !a.is_empty() && !b.is_empty())
    }
}

pub(super) fn join(root: &Path, rel: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    path.extend(rel.split('/').filter(|c| !c.is_empty()));
    path
}

fn parent_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn name_of(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn stem_of(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    }
}

/// The folder of `folders` that is `rel` or holds it, the outermost one.
fn folder_of<'f>(folders: &'f HashSet<String>, rel: &str) -> Option<&'f str> {
    rel.match_indices('/')
        .map(|(at, _)| &rel[..at])
        .chain(std::iter::once(rel))
        .find_map(|dir| folders.get(dir))
        .map(String::as_str)
}

/// Whether moving between the two locations copies: not the same volume,
/// by its identity and by the file system (either one is enough).
fn crosses(r: &dyn VolumeResolver, a: &Path, b: &Path) -> bool {
    let known = match (r.identity(a), r.identity(b)) {
        (Some(a), Some(b)) => a.id != b.id,
        _ => false,
    };
    known || !same_volume(a, b)
}

/// Games of one system whose names could share a companion: the stem up
/// to its first dot.
type NearKey = (String, String);

fn near_key(row: &Row) -> NearKey {
    let key = name_key(name_of(&row.rel));
    let short = match key.char_indices().find(|&(i, c)| i > 0 && c == '.') {
        Some((i, _)) => key[..i].to_string(),
        None => key,
    };
    (row.system.clone(), short)
}

struct Planner<'a> {
    db: &'a LibraryDb,
    r: &'a dyn VolumeResolver,
    systems: &'a SystemDb,
    companion_exts: &'a [String],
    dest: Place,
    dest_fat32: bool,
    /// The destination's names, with what this batch already takes.
    index: DirIndex,
    /// The destination's folder of each system.
    folders: HashMap<String, String>,
    /// The folders in each folder of the destination looked into, with the
    /// ones this batch makes there.
    inside: HashMap<String, Vec<String>>,
    /// The licence and key files of each folder looked in, by name: a
    /// system folder is listed once however many games leave it.
    key_files: HashMap<PathBuf, Vec<String>>,
    out: MovePreview,
    refused: Vec<(usize, RefusedGame)>,
}

impl Planner<'_> {
    fn refuse(&mut self, order: usize, row: &Row, why: MoveRefusal) {
        self.refused.push((
            order,
            RefusedGame {
                game_id: row.id.clone(),
                title: row.title.clone(),
                why,
            },
        ));
    }

    /// The destination's folder for `system`: the one spelled like the
    /// source's, another one the layout reads as that system, or a new one
    /// named like the source's (S10).
    fn dest_folder(&mut self, system: &str, source: &str) -> String {
        if let Some(found) = self.folders.get(system) {
            return found.clone();
        }
        let mut names: Vec<String> = fs::read_dir(self.dest.roms_path())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| {
                self.systems
                    .resolve_folder_in(Some(&self.dest.profile), name)
                    .is_some_and(|s| s.id == system)
            })
            .collect();
        names.sort();
        let same = name_key(source);
        let picked = names
            .iter()
            .find(|n| *n == source)
            .or_else(|| names.iter().find(|n| name_key(n) == same))
            .or_else(|| names.first())
            .cloned()
            .unwrap_or_else(|| source.to_string());
        self.folders.insert(system.to_string(), picked.clone());
        picked
    }

    /// Where `rel` of `source` lands (S10); `None` when it is not below a
    /// system folder.
    fn dest_rel(&mut self, source: &Place, system: &str, rel: &str) -> Option<String> {
        let (folder, rest) = source.split(rel)?;
        let folder = self.dest_folder(system, folder);
        let mut to = match self.dest.roms.as_str() {
            "" => folder,
            roms => format!("{roms}/{folder}"),
        };
        let mut parts: Vec<&str> = rest.split('/').collect();
        let name = parts.pop()?;
        for part in parts {
            let dir = self.folder_in(&to, part);
            to = format!("{to}/{dir}");
        }
        Some(format!("{to}/{name}"))
    }

    /// How the destination spells the folder `name` in `parent`: a disk
    /// that ignores case has `rpg` where the source says `RPG`, and the
    /// row of a game has to be where the scan reads it.
    fn folder_in(&mut self, parent: &str, name: &str) -> String {
        let path = join(&self.dest.path, parent);
        let names = self.inside.entry(parent.to_string()).or_insert_with(|| {
            let mut names: Vec<String> = fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| {
                    e.file_type()
                        .is_ok_and(|t| t.is_dir() || (t.is_symlink() && e.path().is_dir()))
                })
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        });
        if names.iter().any(|n| n == name) {
            return name.to_string();
        }
        let key = name_key(name);
        if let Some(found) = names.iter().find(|n| name_key(n) == key) {
            return found.clone();
        }
        names.push(name.to_string());
        name.to_string()
    }

    /// What already is where `rel` would land, or will be.
    fn taken(&mut self, rel: &str) -> Option<MoveRefusal> {
        let dir = join(&self.dest.path, parent_of(rel));
        let name = name_of(rel);
        self.index.taken(&dir, name).then(|| {
            let existing = self.index.existing(&dir, name);
            MoveRefusal::Taken {
                path: existing.map_or_else(
                    || rel.to_string(),
                    |p| super::snapshot::rel(&p, &self.dest.path),
                ),
            }
        })
    }

    fn claim(&mut self, rel: &str) {
        let dir = join(&self.dest.path, parent_of(rel));
        self.index.claim(&dir, name_of(rel));
    }

    /// The present files of a game as the last scan saw them.
    fn files(&self, id: &str) -> Result<Vec<(String, FileRole, u64, i64)>, LibraryDbError> {
        let mut stmt = self.db.conn.prepare_cached(
            "SELECT rel_path, role, size, mtime_ns FROM files
             WHERE game_id = ?1 AND missing_since IS NULL ORDER BY rel_path",
        )?;
        let rows = stmt
            .query_map([id], |r| {
                Ok((
                    r.get(0)?,
                    FileRole::parse(&r.get::<_, String>(1)?),
                    r.get::<_, i64>(2)?.max(0) as u64,
                    r.get(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Whether the files of a game are still the ones the scan saw.
    fn unchanged(&self, source: &Path, files: &[(String, FileRole, u64, i64)]) -> bool {
        files.iter().all(|(rel, _, size, mtime)| {
            fs::symlink_metadata(join(source, rel)).is_ok_and(|m| {
                m.file_type().is_file()
                    && m.len() == *size
                    && m.modified().map_or(0, mtime_ns) == *mtime
            })
        })
    }

    /// The first thing in the way of reading `rel`: a link on its path, or
    /// nothing there.
    fn on_disk(&self, source: &Path, rel: &str) -> Option<MoveRefusal> {
        let mut path = source.to_path_buf();
        for part in rel.split('/') {
            path.push(part);
            match fs::symlink_metadata(&path) {
                Ok(m) if m.file_type().is_symlink() => return Some(MoveRefusal::Symlink),
                Ok(_) => {}
                Err(_) => return Some(MoveRefusal::Missing),
            }
        }
        None
    }

    /// A folder unit's item, or why it stays.
    fn folder_item(
        &mut self,
        source: &Place,
        unit: &str,
        members: &[&Row],
        across: bool,
    ) -> Result<Result<OrganizeItem, MoveRefusal>, LibraryDbError> {
        let path = join(&source.path, unit);
        if let Some(why) = self.on_disk(&source.path, unit) {
            return Ok(Err(why));
        }
        for row in members {
            let files = self.files(&row.id)?;
            if !self.unchanged(&source.path, &files) {
                return Ok(Err(self.why_changed(&source.path, &files)));
            }
        }
        let tree = plain_tree(&path);
        if tree.symlink {
            return Ok(Err(MoveRefusal::Symlink));
        }
        let Some(fp) = SourceFp::of(&path) else {
            return Ok(Err(MoveRefusal::Missing));
        };
        let mut inside = Vec::new();
        files_below(&path, &mut inside);
        inside.sort();
        if across {
            let files: Vec<String> = inside
                .iter()
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| is_key_material(&n.to_string_lossy()))
                })
                .map(|p| rel(p, &source.path))
                .collect();
            if !files.is_empty() {
                return Ok(Err(MoveRefusal::Licence { files }));
            }
        }
        if self.dest_fat32 && tree.largest_file >= FAT32_LIMIT {
            let big = inside
                .iter()
                .find(|p| fs::metadata(p).is_ok_and(|m| m.len() >= FAT32_LIMIT));
            return Ok(Err(MoveRefusal::TooBigFat32 {
                file: rel(big.unwrap_or(&path), &source.path),
            }));
        }
        let Some(to) = self.dest_rel(source, &members[0].system, unit) else {
            return Ok(Err(MoveRefusal::Changed));
        };
        if let Some(why) = self.taken(&to) {
            return Ok(Err(why));
        }
        self.claim(&to);
        Ok(Ok(OrganizeItem {
            sources: vec![PathBuf::from(unit)],
            size: fp.size,
            fps: vec![fp],
            target: Some(PathBuf::from(to)),
            action: OrganizeAction::Auto,
            ..OrganizeItem::new(0, ItemKind::Folder)
        }))
    }

    /// `Changed`, or `Missing`/`Symlink` when that is what happened to one
    /// of the files.
    fn why_changed(&self, source: &Path, files: &[(String, FileRole, u64, i64)]) -> MoveRefusal {
        files
            .iter()
            .find_map(|(rel, ..)| {
                self.on_disk(source, rel)
                    .filter(|w| *w == MoveRefusal::Symlink)
            })
            .unwrap_or(MoveRefusal::Changed)
    }

    /// A loose game's item: its primary file, its disc members and what
    /// travels with it, or why it stays.
    fn loose_item(
        &mut self,
        source: &Place,
        row: &Row,
        neighbours: &[&Row],
        across: bool,
        listings: &mut DirListings,
        carried: &mut HashSet<String>,
    ) -> Result<Result<OrganizeItem, MoveRefusal>, LibraryDbError> {
        if let Some(why) = self.on_disk(&source.path, &row.rel) {
            return Ok(Err(why));
        }
        let files = self.files(&row.id)?;
        if files.is_empty() || !self.unchanged(&source.path, &files) {
            return Ok(Err(self.why_changed(&source.path, &files)));
        }
        let mut sources: Vec<&str> = vec![&row.rel];
        sources.extend(
            files
                .iter()
                .map(|(rel, ..)| rel.as_str())
                .filter(|rel| *rel != row.rel),
        );
        let near: Vec<Unit> = neighbours
            .iter()
            .enumerate()
            .map(|(i, n)| unit_of(source, n, i + 1, &[]))
            .collect();
        let unit = unit_of(source, row, 0, &sources);
        let ctx = CompanionCtx {
            root: &source.path,
            profile: &source.profile,
            db: self.systems,
            companion_exts: self.companion_exts,
        };
        let near: Vec<&Unit> = near.iter().collect();
        let mut travels = companions_of(&unit, &near, &ctx, listings);
        travels.retain(|t| fs::symlink_metadata(&t.from).is_ok_and(|m| m.file_type().is_file()));

        // A licence is known by its name alone: it goes by a rename with
        // its game, and keeps the game here when it cannot.
        let licences = self.licences_beside(source, row);
        let inside = |p: &str| is_key_material(name_of(p));
        let keys: Vec<String> = licences
            .iter()
            .cloned()
            .chain(sources.iter().filter(|s| inside(s)).map(|s| s.to_string()))
            .collect();
        if across && !keys.is_empty() {
            return Ok(Err(MoveRefusal::Licence { files: keys }));
        }
        if self.dest_fat32 {
            if let Some((big, ..)) = files.iter().find(|f| f.2 >= FAT32_LIMIT) {
                return Ok(Err(MoveRefusal::TooBigFat32 { file: big.clone() }));
            }
        }
        let mut targets = Vec::with_capacity(sources.len());
        for rel in &sources {
            let Some(to) = self.dest_rel(source, &row.system, rel) else {
                return Ok(Err(MoveRefusal::Changed));
            };
            if let Some(why) = self.taken(&to) {
                return Ok(Err(why));
            }
            targets.push(to);
        }
        let mut companions = Vec::new();
        for Travel { from, kind } in &travels {
            let from = rel(from, &source.path);
            if carried.contains(&from) || is_key_material(name_of(&from)) {
                continue;
            }
            let Some(to) = self.companion_rel(source, &row.system, &from) else {
                continue;
            };
            // A game never goes away from its save.
            if matches!(kind, TravelKind::Save | TravelKind::State) {
                if let Some(why) = self.taken(&to) {
                    return Ok(Err(why));
                }
            }
            companions.push((from, to, false));
        }
        for from in licences {
            if let Some(to) = self.dest_rel(source, &row.system, &from) {
                companions.push((from, to, true));
            }
        }
        let mut fps = Vec::with_capacity(sources.len());
        for rel in &sources {
            let Some(fp) = SourceFp::of(&join(&source.path, rel)) else {
                return Ok(Err(MoveRefusal::Missing));
            };
            fps.push(fp);
        }
        for to in &targets {
            self.claim(to);
        }
        for (from, to, _) in &companions {
            carried.insert(from.clone());
            self.claim(to);
        }
        let kind = if sources.len() > 1 {
            ItemKind::Set
        } else {
            ItemKind::File
        };
        Ok(Ok(OrganizeItem {
            sources: sources.iter().map(PathBuf::from).collect(),
            size: fps.iter().map(|f| f.size).sum(),
            fps,
            target: Some(PathBuf::from(&targets[0])),
            set_targets: targets[1..].iter().map(PathBuf::from).collect(),
            companions: companions
                .into_iter()
                .map(|(from, to, licence)| Companion {
                    source: PathBuf::from(from),
                    target: PathBuf::from(to),
                    licence,
                    child_art: false,
                })
                .collect(),
            action: OrganizeAction::Auto,
            ..OrganizeItem::new(0, kind)
        }))
    }

    /// Licences beside a loose game that are its own, by their names.
    fn licences_beside(&mut self, source: &Place, row: &Row) -> Vec<String> {
        let dir = parent_of(&row.rel);
        let keys = LicenceKeys {
            content_id: None,
            title_id: row.title_id.as_deref(),
            stem: stem_of(name_of(&row.rel)),
        };
        let path = join(&source.path, dir);
        let names = self.key_files.entry(path).or_insert_with_key(|path| {
            let mut names: Vec<String> = fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| is_key_material(n))
                .collect();
            names.sort();
            names
        });
        names
            .iter()
            .filter(|n| licence_matches(n, &keys))
            .map(|n| format!("{dir}/{n}"))
            .collect()
    }

    /// Where a companion lands: with its game below the system folder, or
    /// at the same place when its art lives outside of it.
    fn companion_rel(&mut self, source: &Place, system: &str, from: &str) -> Option<String> {
        let own = source.split(from).is_some_and(|(folder, _)| {
            self.systems
                .resolve_folder_in(Some(&source.profile), folder)
                .is_some_and(|s| s.id == system)
        });
        if own {
            self.dest_rel(source, system, from)
        } else {
            Some(from.to_string())
        }
    }
}

/// `row` as the duplicates code sees a game on disk.
fn unit_of(source: &Place, row: &Row, id: usize, files: &[&str]) -> Unit {
    let primary = join(&source.path, &row.rel);
    let name = name_of(&row.rel);
    let rel_dir = source
        .split(&row.rel)
        .map(|(_, rest)| PathBuf::from(parent_of(rest)))
        .unwrap_or_default();
    let mut unit = Unit::placed(id, &row.system, primary, UnitKind::Single);
    unit.rel_dir = rel_dir;
    unit.stem = stem_of(name).to_string();
    if !files.is_empty() {
        unit.files = files.iter().map(|f| join(&source.path, f)).collect();
    }
    unit
}

fn rows_of(db: &LibraryDb) -> Result<Vec<Row>, LibraryDbError> {
    let mut stmt = db.conn.prepare(
        "SELECT id, root_id, system_id, title, rel_path, kind, title_id, missing_since IS NOT NULL
         FROM games ORDER BY rel_path",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Row {
                id: r.get(0)?,
                root_id: r.get(1)?,
                system: r.get(2)?,
                title: r.get(3)?,
                rel: r.get(4)?,
                kind: GameKind::parse(&r.get::<_, String>(5)?),
                title_id: r.get(6)?,
                missing: r.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Whether a folder has the name of the game in it, with or without its
/// tags (`Aurora/Aurora (USA) (Rev 1).sfc`). A letter folder (`A/`) or a
/// genre is not the game's own.
fn same_title(folder: &str, stem: &str) -> bool {
    let (a, b) = (parse_name(folder, false).key, parse_name(stem, false).key);
    name_key(folder) == name_key(stem) || (!a.is_empty() && a == b)
}

/// The folder that moves with `row`: its own when the game is a folder,
/// the one it sits in when that is a game folder (it has the fixed
/// folders, or its name and no other game: `alone`); `None` for a loose
/// game.
fn unit_folder(source: &Place, row: &Row, alone: &dyn Fn(&str) -> bool) -> Option<String> {
    let (_, rest) = source.split(&row.rel)?;
    let is_dir =
        fs::symlink_metadata(join(&source.path, &row.rel)).is_ok_and(|m| m.file_type().is_dir());
    if is_dir {
        return Some(row.rel.clone());
    }
    let folder = parent_of(&row.rel);
    let own = || {
        rest.matches('/').count() == 1
            && same_title(name_of(folder), stem_of(name_of(&row.rel)))
            && alone(folder)
    };
    (rest.contains('/') && (row.kind == GameKind::Folder || own())).then(|| folder.to_string())
}

/// What moving `req.games` to location `req.to` would do (S9–S13). A
/// destination that is not connected or takes no files is an error; a game
/// that cannot go is listed with its reason and the others go on. The
/// journals of `data_dir` say which ones a stopped move left halfway. Reads
/// names and sizes only, and writes nothing.
pub fn plan_move(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    layout: &Profile,
    systems: &SystemDb,
    companion_exts: &[String],
    data_dir: &Path,
    req: &MoveRequest,
) -> Result<MovePreview, LibraryDbError> {
    let roots = db.roots(r)?;
    let to = db.require_online(&req.to, r)?;
    let (Some(to_path), true) = (to.path.clone(), location_writable(&to)) else {
        return Err(LibraryDbError::LocationReadOnly {
            label: location_label(&to),
        });
    };
    let rows = rows_of(db)?;
    let by_id: HashMap<&str, usize> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| (row.id.as_str(), i))
        .collect();
    let mut planner = Planner {
        db,
        r,
        systems,
        companion_exts,
        dest: Place::new(&to, &to_path, layout, systems),
        dest_fat32: file_system_is_fat32(&to_path),
        index: DirIndex::new(),
        folders: HashMap::new(),
        inside: HashMap::new(),
        key_files: HashMap::new(),
        out: MovePreview::default(),
        refused: Vec::new(),
    };

    let halfway = db.halfway(data_dir, &roots)?;
    let mut asked: BTreeMap<u32, Vec<(usize, usize)>> = BTreeMap::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for (order, id) in req.games.iter().enumerate() {
        if !seen.insert(id) {
            continue;
        }
        let Some(&i) = by_id.get(id.as_str()) else {
            return Err(LibraryDbError::NotFound);
        };
        let row = &rows[i];
        let Some(root) = roots.iter().find(|root| root.id == row.root_id) else {
            return Err(LibraryDbError::NotFound);
        };
        let label = || location_label(root);
        if root.id == to.id {
            planner.refuse(order, row, MoveRefusal::SameLocation);
        } else if root.state != RootState::Online || root.path.is_none() {
            planner.refuse(order, row, MoveRefusal::Offline { label: label() });
        } else if row.missing {
            planner.refuse(order, row, MoveRefusal::Missing);
        } else if halfway.get(id).is_some_and(|from| *from != to.id) {
            planner.refuse(order, row, MoveRefusal::Halfway);
        } else if !location_writable(root) {
            planner.refuse(order, row, MoveRefusal::ReadOnly { label: label() });
        } else {
            asked.entry(root.position).or_default().push((order, i));
        }
    }
    let mut copied: u64 = 0;
    for (position, games) in asked {
        let Some(root) = roots.iter().find(|root| root.position == position) else {
            continue;
        };
        copied = copied.saturating_add(plan_leg(&mut planner, &rows, root, &games, layout)?);
    }

    let Planner {
        mut out,
        mut refused,
        ..
    } = planner;
    refused.sort_by_key(|(order, _)| *order);
    out.refused = refused.into_iter().map(|(_, r)| r).collect();
    out.free = r.space(&to_path).map(|s| s.free);
    out.needed = copied.saturating_add(copied.div_ceil(100));
    out.enough = out.needed == 0 || out.free.is_none_or(|free| free >= out.needed);
    out.gamelist_systems.sort();
    out.gamelist_systems.dedup();
    Ok(out)
}

/// Plans the games of one source location; returns the bytes its copy
/// writes (0 on one disk).
fn plan_leg(
    planner: &mut Planner<'_>,
    rows: &[Row],
    root: &RootStatus,
    games: &[(usize, usize)],
    layout: &Profile,
) -> Result<u64, LibraryDbError> {
    let Some(path) = root.path.as_deref() else {
        return Ok(0);
    };
    let source = Place::new(root, path, layout, planner.systems);
    let across = crosses(planner.r, path, &planner.dest.path);
    let here: Vec<usize> = (0..rows.len())
        .filter(|&i| rows[i].root_id == root.id && !rows[i].missing)
        .collect();

    // Folders first: a loose game asked for inside one goes with it.
    let mut inside: HashMap<&str, usize> = HashMap::new();
    for &i in &here {
        for (at, _) in rows[i].rel.match_indices('/') {
            *inside.entry(&rows[i].rel[..at]).or_default() += 1;
        }
    }
    let alone = |folder: &str| inside.get(folder) == Some(&1);
    let folders: HashSet<String> = games
        .iter()
        .filter_map(|&(_, i)| unit_folder(&source, &rows[i], &alone))
        .collect();
    // The games of each folder that moves, asked for or not, and the asked
    // ones with their place in the request.
    let mut members_of: HashMap<&str, Vec<usize>> = HashMap::new();
    for &i in &here {
        if let Some(folder) = folder_of(&folders, &rows[i].rel) {
            members_of.entry(folder).or_default().push(i);
        }
    }
    let mut asked_in: HashMap<&str, Vec<(usize, usize)>> = HashMap::new();
    for &(order, i) in games {
        if let Some(folder) = folder_of(&folders, &rows[i].rel) {
            asked_in.entry(folder).or_default().push((order, i));
        }
    }

    let asked: HashSet<usize> = games.iter().map(|(_, i)| *i).collect();
    let moving = |i: usize| asked.contains(&i) || folder_of(&folders, &rows[i].rel).is_some();
    let mut near: HashMap<NearKey, Vec<usize>> = HashMap::new();
    for &i in here.iter().filter(|&&i| !moving(i)) {
        near.entry(near_key(&rows[i])).or_default().push(i);
    }

    let mut plan = OrganizePlan::new(path, &planner.dest.path, TransferMode::Move);
    plan.roms_dir = planner.dest.roms_path();
    plan.layout = layout.id.clone();
    plan.on_taken = OnTaken::Refuse;
    plan.fat32 = planner.dest_fat32;
    let mut leg = MoveLeg {
        from: root.id.clone(),
        to: planner.dest.status.id.clone(),
        plan,
        games: Vec::new(),
    };
    let mut done: HashSet<&str> = HashSet::new();
    let mut listings = DirListings::default();
    // Files of the batch, and what already travels with one of its games.
    let mut carried: HashSet<String> = HashSet::new();
    for &(_, i) in games {
        carried.extend(planner.files(&rows[i].id)?.into_iter().map(|f| f.0));
    }
    let mut bytes: u64 = 0;
    for &(order, i) in games {
        let row = &rows[i];
        let folder = folder_of(&folders, &row.rel);
        let (item, members, unit) = match folder {
            Some(folder) => {
                if !done.insert(folder) {
                    continue;
                }
                let members = members_of.remove(folder).unwrap_or_default();
                let inside: Vec<&Row> = members.iter().map(|&i| &rows[i]).collect();
                let item = planner.folder_item(&source, folder, &inside, across)?;
                (item, members, folder.to_string())
            }
            None => {
                let neighbours: Vec<&Row> = near
                    .get(&near_key(row))
                    .into_iter()
                    .flatten()
                    .map(|&i| &rows[i])
                    .collect();
                let item = planner.loose_item(
                    &source,
                    row,
                    &neighbours,
                    across,
                    &mut listings,
                    &mut carried,
                )?;
                (item, vec![i], row.rel.clone())
            }
        };
        let mut item = match item {
            Ok(item) => item,
            Err(why) => {
                // Every asked game of the folder stays for the same reason.
                let stay = folder.and_then(|f| asked_in.remove(f));
                for (order, j) in stay.unwrap_or_else(|| vec![(order, i)]) {
                    planner.refuse(order, &rows[j], why.clone());
                }
                continue;
            }
        };
        item.id = leg.plan.items.len();
        item.system_id = Some(row.system.clone());
        item.catalogue_name = None;
        let unit_to = item
            .target
            .as_deref()
            .map(|t| rel(t, Path::new("")))
            .unwrap_or_default();
        for m in members {
            let member = &rows[m];
            if !asked.contains(&m) {
                planner.out.along.push(member.title.clone());
            }
            leg.games.push(MovedUnit {
                game_id: member.id.clone(),
                item: item.id,
                from_rel: member.rel.clone(),
                to_rel: format!("{unit_to}{}", &member.rel[unit.len()..]),
                unit_from: unit.clone(),
                unit_to: unit_to.clone(),
                size: item.size,
            });
        }
        if let Some((folder, _)) = source.split(&row.rel) {
            let list = source.roms_path().join(folder).join("gamelist.xml");
            if list.is_file() {
                planner.out.gamelist_systems.push(row.system.clone());
            }
        }
        let with: u64 = item
            .companions
            .iter()
            .filter_map(|c| fs::symlink_metadata(path.join(&c.source)).ok())
            .map(|m| m.len())
            .sum();
        bytes = bytes.saturating_add(item.size).saturating_add(with);
        leg.plan.items.push(item);
    }
    planner.out.bytes = planner.out.bytes.saturating_add(bytes);
    if !leg.plan.items.is_empty() {
        planner.out.legs.push(leg);
    }
    Ok(if across { bytes } else { 0 })
}

/// Location `id` is connected at `recorded`, the folder a plan names: at
/// any other place, or with another disk mounted there, what it says to do
/// would be done to the wrong files (S20). A location the library does not
/// have cannot be told: it is refused.
pub fn check_place(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    id: &str,
    recorded: &Path,
) -> Result<(), LibraryDbError> {
    let root = match db.resolve_root(id, r) {
        Ok(root) => root,
        Err(LibraryDbError::NotFound) => {
            return Err(LibraryDbError::DiskUnconfirmed {
                path: recorded.to_path_buf(),
            })
        }
        Err(e) => return Err(e),
    };
    let label = location_label(&root);
    let (RootState::Online, Some(now)) = (root.state, root.path) else {
        return Err(LibraryDbError::LocationOffline { label });
    };
    let same = now == recorded
        || matches!((now.canonicalize(), recorded.canonicalize()), (Ok(a), Ok(b)) if a == b);
    if same {
        return Ok(());
    }
    Err(LibraryDbError::LocationMoved { label, path: now })
}

/// [`check_place`] for both ends of `leg`, right before its first file
/// moves: the plan may be from before a disk was swapped.
pub fn check_leg_places(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    leg: &MoveLeg,
) -> Result<(), LibraryDbError> {
    for (id, path) in [
        (&leg.from, &leg.plan.source_root),
        (&leg.to, &leg.plan.target_root),
    ] {
        check_place(db, r, id, path)?;
        let root = db.resolve_root(id, r)?;
        if !location_writable(&root) {
            return Err(LibraryDbError::LocationReadOnly {
                label: location_label(&root),
            });
        }
    }
    Ok(())
}

/// Where a game that was moving is now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SettledGame {
    pub game_id: String,
    pub from_root: String,
    pub from: String,
    pub to_root: String,
    pub to: String,
}

/// What [`settle_moved_games`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Settled {
    /// Rows that changed location (back, too).
    pub moved: Vec<SettledGame>,
    /// Games of the same moves whose row was already where they are: an
    /// earlier run moved it and stopped before the move was settled, so
    /// what the caller does for `moved` may not have been done for them.
    pub placed: Vec<SettledGame>,
    /// Games whose two locations are not both connected.
    pub waiting: usize,
    /// The choices or the names changed: their moves are settled by the next
    /// run, once the caller saved them. A crash before that loses nothing.
    pub to_save: bool,
}

/// A side of a move: the location, its folder and the paths there.
struct Side {
    root: String,
    path: PathBuf,
    /// The game's own path, and the path of what moved with it.
    rel: String,
    unit: String,
}

/// How a path of one side reads on the other: the start both unit paths
/// do not share is replaced (`SFC/a.sfc` and `snes/a.sfc`: `SFC` by
/// `snes`), whatever file it is.
struct Rename {
    from: Vec<String>,
    to: Vec<String>,
}

impl Rename {
    fn between(from: &str, to: &str) -> Rename {
        let mut a: Vec<String> = from.split('/').map(str::to_string).collect();
        let mut b: Vec<String> = to.split('/').map(str::to_string).collect();
        while !a.is_empty() && a.last() == b.last() {
            a.pop();
            b.pop();
        }
        Rename { from: a, to: b }
    }

    fn apply(&self, rel: &str) -> String {
        let parts: Vec<&str> = rel.split('/').collect();
        if !parts.starts_with(&self.from.iter().map(String::as_str).collect::<Vec<_>>()) {
            return rel.to_string();
        }
        self.to
            .iter()
            .map(String::as_str)
            .chain(parts[self.from.len()..].iter().copied())
            .collect::<Vec<_>>()
            .join("/")
    }
}

/// `imports.settled` of a move that left a game at both places (its original
/// was open in a program): its row follows the copy the user keeps. Such a
/// move holds nothing else back, as one that is not settled (0) does.
const WATCHED: i64 = 2;
/// The same, when something else than that original was found at the old
/// place once, or it is too big to be read each time to tell: what is said
/// about the row there may be about another game, and never joins this one's.
const WATCHED_IN_DOUBT: i64 = 3;

/// A row of `import_games` with its import.
struct Pending {
    import: String,
    status: super::import::ImportStatus,
    job: Option<String>,
    started_at: i64,
    undone_at: Option<i64>,
    /// The game was at both places the last time ([`WATCHED`]).
    watched: bool,
    /// And so far its bytes said so ([`WATCHED_IN_DOUBT`]).
    in_doubt: bool,
    from_root: String,
    to_root: String,
    game: String,
    item: usize,
    from_rel: String,
    /// As the destination spells it now, and as the plan did.
    to_rel: String,
    planned_rel: String,
    unit_from: String,
    unit_to: String,
    size: u64,
}

/// Something of the unit is at `path`: a file, or a folder with one.
fn is_there(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => {
            let mut inside = Vec::new();
            files_below(path, &mut inside);
            inside
                .iter()
                .any(|f| f.file_name().is_some_and(|n| n != ".DS_Store"))
        }
        Ok(m) => m.file_type().is_file(),
        Err(_) => false,
    }
}

/// What makes a row at the place a game comes to its own.
struct Arrival<'t> {
    /// A row first seen since then is of the game, read by a scan before
    /// its own row followed.
    since: i64,
    /// The file there was never away: it equals the copy byte for byte.
    same: bool,
    /// An undo put files back here: only those it says are the game's.
    /// `None`: the move made every file there.
    undo: Option<&'t MoveTrace>,
    /// The move that brought it here says where it put each file.
    went: Option<&'t MoveTrace>,
    started_at: i64,
    now: i64,
    /// The disk is not connected.
    away: bool,
    /// How it spells its folders.
    disk: &'t RefCell<Spelling>,
}

/// A row of `files`, as a move needs it.
struct FileRow {
    id: i64,
    root: String,
    rel: String,
    size: i64,
    mtime: i64,
}

fn file_rows(conn: &rusqlite::Connection, game: &str) -> Result<Vec<FileRow>, LibraryDbError> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, root_id, rel_path, size, mtime_ns FROM files WHERE game_id = ?1",
    )?;
    let rows = stmt
        .query_map([game], |r| {
            Ok(FileRow {
                id: r.get(0)?,
                root: r.get(1)?,
                rel: r.get(2)?,
                size: r.get(3)?,
                mtime: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

impl LibraryDb {
    /// Starts a move (S15, S16): recorded like an import, with the
    /// location the games come from and each game's place in both, so
    /// [`settle_moved_games`] can tell where they ended whatever happens.
    /// Refused with `ImportRunning` while an import or another move of the
    /// library is applying. The lease is held until the run is recorded.
    pub fn claim_move(
        &mut self,
        leg: &MoveLeg,
        now: i64,
    ) -> Result<(super::import::ImportRow, super::import::ImportLease), LibraryDbError> {
        self.backup_daily()?;
        let id = super::new_id();
        let lease = super::import::ImportLease::take(&self.dir, &id)?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let library_id = super::import::free_to_run(&tx, &leg.to)?;
        tx.execute(
            "INSERT INTO imports (id, library_id, root_id, from_root, source_path, source_volume,
                 mode, status, started_at, settled)
             SELECT ?1, ?2, ?3, id, ?5, volume_id, 'move', 'applying', ?6, 0 FROM roots WHERE id = ?4",
            params![
                id,
                library_id,
                leg.to,
                leg.from,
                leg.plan.source_root.to_string_lossy(),
                now
            ],
        )?;
        for g in &leg.games {
            tx.execute(
                "INSERT INTO import_games (import_id, game_id, item, from_rel, to_rel, unit_from, unit_to, size)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    g.game_id,
                    g.item as i64,
                    g.from_rel,
                    g.to_rel,
                    g.unit_from,
                    g.unit_to,
                    i64::try_from(g.size).unwrap_or(i64::MAX)
                ],
            )?;
        }
        tx.commit()?;
        Ok((self.import(&id)?, lease))
    }

    /// How many games move `import` was for.
    pub fn moved_games(&self, import: &str) -> Result<usize, LibraryDbError> {
        Ok(self.conn.query_row(
            "SELECT count(*) FROM import_games WHERE import_id = ?1",
            [import],
            |r| r.get::<_, i64>(0),
        )? as usize)
    }

    /// Another game than `game` has its row at `rel` of `root`.
    fn has_other_game(&self, root: &str, rel: &str, game: &str) -> Result<bool, LibraryDbError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM games WHERE root_id = ?1 AND rel_path = ?2 AND id <> ?3)",
            [root, rel, game],
            |r| r.get(0),
        )?)
    }

    /// Another game than `game` has its row at `side`, there or first seen
    /// since `since`, and the user said something about it.
    fn is_said_of_another(
        &self,
        side: &Side,
        game: &str,
        since: i64,
    ) -> Result<bool, LibraryDbError> {
        let other: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM games WHERE root_id = ?1 AND rel_path = ?2 AND id <> ?3
                 AND (first_seen_at >= ?4 OR missing_since IS NULL)",
                params![side.root, side.rel, game, since],
                |r| r.get(0),
            )
            .optional()?;
        other.map_or(Ok(false), |other| {
            nothing_said(&self.conn, &other).map(|none| !none)
        })
    }

    /// The games of moves nobody settled yet, oldest move first; a move a
    /// live process is applying is its own to settle.
    fn unsettled(&self) -> Result<Vec<Pending>, LibraryDbError> {
        let mut stmt = self.conn.prepare(
            "SELECT i.id, i.status, i.job_id, i.started_at, i.from_root, i.root_id,
                    g.game_id, g.item, g.from_rel, g.to_rel, g.unit_from, g.unit_to, g.size,
                    i.undone_at, i.settled
             FROM imports i JOIN import_games g ON g.import_id = i.id
             WHERE i.settled IN (0, ?1, ?2) AND i.from_root IS NOT NULL AND i.root_id IS NOT NULL
             ORDER BY i.started_at, i.rowid, g.item, g.game_id",
        )?;
        let mut rows = stmt
            .query_map([WATCHED, WATCHED_IN_DOUBT], |r| {
                Ok(Pending {
                    import: r.get(0)?,
                    status: super::import::ImportStatus::parse(&r.get::<_, String>(1)?),
                    job: r.get(2)?,
                    started_at: r.get(3)?,
                    from_root: r.get(4)?,
                    to_root: r.get(5)?,
                    game: r.get(6)?,
                    item: r.get::<_, i64>(7)?.max(0) as usize,
                    from_rel: r.get(8)?,
                    to_rel: r.get(9)?,
                    planned_rel: r.get(9)?,
                    unit_from: r.get(10)?,
                    unit_to: r.get(11)?,
                    size: r.get::<_, i64>(12)?.max(0) as u64,
                    undone_at: r.get(13)?,
                    watched: r.get::<_, i64>(14)? != 0,
                    in_doubt: r.get::<_, i64>(14)? == WATCHED_IN_DOUBT,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let live: HashSet<String> = rows
            .iter()
            .filter(|p| p.status == super::import::ImportStatus::Applying)
            .map(|p| p.import.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .filter(|id| super::import::ImportLease::held(&self.dir, id))
            .collect();
        rows.retain(|p| !live.contains(&p.import));
        Ok(rows)
    }

    /// The games that a stopped move left split between its two places,
    /// while it can still be resumed or undone: both are connected. Each with
    /// the location it was leaving, where it may be taken back.
    fn halfway(
        &self,
        data_dir: &Path,
        roots: &[RootStatus],
    ) -> Result<HashMap<String, String>, LibraryDbError> {
        let online =
            |id: &str| (roots.iter()).any(|root| root.id == id && root.state == RootState::Online);
        let mut of: HashMap<String, HashSet<usize>> = HashMap::new();
        let mut out = HashMap::new();
        for p in self.unsettled()? {
            let stopped = matches!(
                p.status,
                super::import::ImportStatus::Applying | super::import::ImportStatus::Paused
            );
            let (true, Some(job)) = (stopped && online(&p.from_root) && online(&p.to_root), p.job)
            else {
                continue;
            };
            let items = of
                .entry(job)
                .or_insert_with_key(|job| crate::organize::halfway_items(data_dir, job));
            if items.contains(&p.item) {
                out.insert(p.game, p.from_root);
            }
        }
        Ok(out)
    }

    /// Points game `game` and its files at `to` (they were at `from`), in
    /// one transaction: every other row about the game is keyed by its id
    /// and stays as it is. With `away` its files are taken as they were, and
    /// the ones a scan of `from` missed since the move began are not
    /// missing. A file another game has there is never taken from it: it
    /// stays its own, or is put aside when it is no longer there.
    fn repoint(
        &mut self,
        game: &str,
        from: &Side,
        to: &Side,
        how: &Arrival<'_>,
    ) -> Result<(), LibraryDbError> {
        let (away, now) = (how.away, how.now);
        let rename = Rename::between(&from.unit, &to.unit);
        let tx = self.conn.savepoint()?;
        clear_place(&tx, game, to, how)?;
        tx.execute(
            "UPDATE games SET root_id = ?2, rel_path = ?3, missing_since = NULL, last_seen_at = ?4
             WHERE id = ?1",
            params![game, to.root, to.rel, now],
        )?;
        // Old path to new path, size and time.
        let mut places: HashMap<String, (FileRow, String, i64, i64)> = HashMap::new();
        for row in file_rows(&tx, game)? {
            let own = unparked(game, &row.rel);
            let rel = if row.root == to.root && to.root != from.root {
                own.to_string()
            } else {
                how.went
                    .and_then(|t| t.target_in(own, &to.path))
                    .unwrap_or_else(|| rename.apply(own))
            };
            let rel = if away {
                rel
            } else {
                how.disk.borrow_mut().of(&to.path, &rel)
            };
            let other: Option<(i64, String, i64)> = tx
                .query_row(
                    "SELECT f.id, g.id, g.first_seen_at FROM files f JOIN games g ON g.id = f.game_id
                     WHERE f.root_id = ?1 AND f.rel_path = ?2 AND g.id <> ?3",
                    params![to.root, rel, game],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((file, owner, first_seen)) = other {
                let came = how
                    .undo
                    .is_none_or(|t| matches!(t.file(&rel), Some(Back::Returned { there, .. }) if there != There::No));
                if !came {
                    continue;
                }
                if first_seen >= how.since && !is_moving(&tx, &owner)? {
                    tx.execute("DELETE FROM files WHERE id = ?1", [file])?;
                } else {
                    park_file(&tx, file, &owner, &rel, now)?;
                }
            }
            let meta = (!away)
                .then(|| fs::symlink_metadata(join(&to.path, &rel)).ok())
                .flatten()
                .filter(|m| m.file_type().is_file());
            let (size, mtime) = meta.as_ref().map_or((row.size, row.mtime), |m| {
                (
                    i64::try_from(m.len()).unwrap_or(i64::MAX),
                    m.modified().map_or(row.mtime, mtime_ns),
                )
            });
            tx.execute(
                "DELETE FROM files WHERE root_id = ?1 AND rel_path = ?2 AND id <> ?3",
                params![to.root, rel, row.id],
            )?;
            tx.execute(
                "UPDATE files SET root_id = ?2, rel_path = ?3, size = ?4, mtime_ns = ?5, link_key = ?6,
                     missing_since = CASE WHEN ?7 OR (?8 AND missing_since >= ?9) THEN NULL
                                          ELSE missing_since END
                 WHERE id = ?1",
                params![
                    row.id,
                    to.root,
                    rel,
                    size,
                    mtime,
                    meta.as_ref().and_then(super::sizes::link_key),
                    meta.is_some(),
                    away,
                    how.started_at
                ],
            )?;
            places.insert(row.rel.clone(), (row, rel, size, mtime));
        }
        super::integrity::follow_move(&tx, game, &|rel, size, mtime| {
            let (row, to, new_size, new_mtime) = places.get(rel)?;
            // A check that already spoke of other bytes stays stale.
            let same = row.size == size as i64 && row.mtime == mtime;
            Some(if same {
                (to.clone(), (*new_size).max(0) as u64, *new_mtime)
            } else {
                (to.clone(), size, mtime)
            })
        })?;
        tx.commit()?;
        Ok(())
    }

    /// What follows once from every game that changed location: the pairs
    /// of a demo and its full game, and the totals of `roots`.
    fn recount(&mut self, roots: &HashSet<&str>) -> Result<(), LibraryDbError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // A demo and its full game are only paired in one location.
        tx.execute(
            "UPDATE games SET demo_of = NULL WHERE demo_of IS NOT NULL
               AND root_id <> (SELECT f.root_id FROM games f WHERE f.id = games.demo_of)",
            [],
        )?;
        for root in roots {
            super::snapshot::recount(&tx, root)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Moves that stopped before the library knew their job: its journal
    /// names them, and an undo of it has to find them.
    fn note_jobs(&mut self, data_dir: &Path) -> Result<(), LibraryDbError> {
        let unknown: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT id FROM imports
                 WHERE settled = 0 AND from_root IS NOT NULL AND job_id IS NULL",
            )?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for import in unknown {
            if let Ok(Some(job)) = crate::write::job_for_import(data_dir, &import) {
                self.conn.execute(
                    "UPDATE imports SET job_id = ?2 WHERE id = ?1 AND job_id IS NULL",
                    params![import, job],
                )?;
            }
        }
        Ok(())
    }

    /// Moves whose journal was undone and whose row does not say so (a
    /// crash, or an undo of several journals that stopped halfway) are
    /// undone, and their games are to be settled.
    fn note_undone_moves(&mut self, data_dir: &Path, now: i64) -> Result<(), LibraryDbError> {
        let undone = crate::write::undone_jobs(data_dir);
        if undone.is_empty() {
            return Ok(());
        }
        let jobs: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT job_id FROM imports
                 WHERE from_root IS NOT NULL AND job_id IS NOT NULL AND status <> 'undone'",
            )?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for job in jobs.iter().filter(|j| undone.contains(*j)) {
            self.mark_undone(job, now)?;
        }
        Ok(())
    }

    /// Moves whose undo began and did not end (a crash in the middle of a
    /// journal) are looked at again: some of their games may be back.
    fn note_half_undone_moves(&mut self, data_dir: &Path) -> Result<(), LibraryDbError> {
        for job in crate::write::half_undone_jobs(data_dir) {
            self.unsettle_move(&job)?;
            // Once is enough: the next undo writes after this.
            crate::write::half_undone_seen(data_dir, &job);
        }
        Ok(())
    }

    /// The files of the move that job `job` is may be anywhere now (its
    /// undo stopped halfway): the next [`settle_moved_games`] looks.
    pub fn unsettle_move(&mut self, job: &str) -> Result<(), LibraryDbError> {
        self.conn.execute(
            "UPDATE imports SET settled = 0 WHERE job_id = ?1 AND from_root IS NOT NULL",
            [job],
        )?;
        Ok(())
    }
}

/// What the user or a source said about a game, one row per thing, keyed
/// by the game: what a second row of the same game leaves to the first.
const KEPT_WITH_A_GAME: [&str; 10] = [
    "game_tags",
    "collection_members",
    "game_play",
    "game_fields",
    "game_ext_ids",
    "game_variants",
    "game_sheet_state",
    "game_achievements",
    "art_assets",
    "art_origins",
];

/// Where the row of a game that lost its place to another one goes.
const PARKED: &str = ".coverly-replaced";

/// `rel` without the place it was put aside at, when it is one of `game`'s.
fn unparked<'r>(game: &str, rel: &'r str) -> &'r str {
    rel.strip_prefix(PARKED)
        .and_then(|r| r.strip_prefix('/')?.strip_prefix(game))
        .and_then(|r| r.strip_prefix('/'))
        .unwrap_or(rel)
}

/// Puts the row of a file of `owner` at `rel` aside. One that was put aside
/// before under the same name is an older word on the same file: it goes.
fn park_file(
    tx: &rusqlite::Connection,
    file: i64,
    owner: &str,
    rel: &str,
    now: i64,
) -> Result<(), LibraryDbError> {
    let at = format!("{PARKED}/{owner}/{}", unparked(owner, rel));
    tx.execute(
        "DELETE FROM files WHERE rel_path = ?2 AND id <> ?1
           AND root_id = (SELECT root_id FROM files WHERE id = ?1)",
        params![file, at],
    )?;
    tx.execute(
        "UPDATE files SET rel_path = ?2, missing_since = COALESCE(missing_since, ?3) WHERE id = ?1",
        params![file, at, now],
    )?;
    Ok(())
}

/// A move of `game` waits to be settled: its row is that game's, whatever
/// it looks like.
fn is_moving(tx: &rusqlite::Connection, game: &str) -> Result<bool, LibraryDbError> {
    Ok(tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM import_games g JOIN imports i ON i.id = g.import_id
                        WHERE g.game_id = ?1 AND i.settled = 0)",
        [game],
        |r| r.get(0),
    )?)
}

/// `other` is `game` too: what was said about it goes to `game`, whose own
/// data wins, and its row goes.
fn merge(tx: &rusqlite::Connection, game: &str, other: &str) -> Result<(), LibraryDbError> {
    for table in KEPT_WITH_A_GAME {
        tx.execute(
            &format!("UPDATE OR IGNORE {table} SET game_id = ?1 WHERE game_id = ?2"),
            [game, other],
        )?;
    }
    tx.execute(
        "UPDATE collections SET cover_game_id = ?1 WHERE cover_game_id = ?2",
        [game, other],
    )?;
    tx.execute("DELETE FROM games WHERE id = ?1", [other])?;
    Ok(())
}

/// The user said nothing about `game`, nor did it get data of its own.
fn nothing_said(tx: &rusqlite::Connection, game: &str) -> Result<bool, LibraryDbError> {
    for table in KEPT_WITH_A_GAME {
        let sql = format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE game_id = ?1)");
        if tx.query_row(&sql, [game], |r| r.get(0))? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// [`merge`]s into `game` the row first seen at `rel` of `root` since `since`.
/// With `in_doubt` it may be another game: only when there is nothing to mix.
fn absorb(
    tx: &rusqlite::Connection,
    game: &str,
    root: &str,
    rel: &str,
    since: i64,
    in_doubt: bool,
) -> Result<(), LibraryDbError> {
    let other: Option<String> = tx
        .query_row(
            "SELECT id FROM games
             WHERE root_id = ?1 AND rel_path = ?2 AND id <> ?3 AND first_seen_at >= ?4",
            params![root, rel, game, since],
            |r| r.get(0),
        )
        .optional()?;
    match other {
        Some(other) if in_doubt && !nothing_said(tx, &other)? => Ok(()),
        Some(other) if !is_moving(tx, &other)? => merge(tx, game, &other),
        _ => Ok(()),
    }
}

/// Makes room for a game at `to`: a row first seen since it came is the
/// same game, read early by a scan, and what was said about it since stays
/// with the game (its own data wins); an older one is another game, no
/// longer there, which is parked aside and keeps its data (S18), and so is
/// one that a move of its own has yet to place.
fn clear_place(
    tx: &rusqlite::Connection,
    game: &str,
    to: &Side,
    how: &Arrival<'_>,
) -> Result<(), LibraryDbError> {
    let there: Option<(String, i64, bool)> = tx
        .query_row(
            "SELECT id, first_seen_at, missing_since IS NULL FROM games
             WHERE root_id = ?1 AND rel_path = ?2 AND id <> ?3",
            params![to.root, to.rel, game],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((other, first_seen, present)) = there else {
        return Ok(());
    };
    // The file never left: a row that says it is there is of that file, which
    // came back to it through another move.
    let same_game = first_seen >= how.since || (how.same && (present || nothing_said(tx, &other)?));
    if same_game && !is_moving(tx, &other)? {
        return merge(tx, game, &other);
    }
    let now = how.now;
    let parked = format!("{PARKED}/{other}");
    for row in file_rows(tx, &other)? {
        park_file(tx, row.id, &other, &row.rel, now)?;
    }
    tx.execute(
        "UPDATE games SET rel_path = ?2, missing_since = COALESCE(missing_since, ?3) WHERE id = ?1",
        params![other, parked, now],
    )?;
    Ok(())
}

/// Makes the library's rows follow the files of every move that ran, was
/// interrupted, was resumed or was undone (S16, S17). The disks decide,
/// not the job's report: a game is where its files are; at both places, at
/// the destination only when its copy is complete, else at the source.
/// Whose file it is they cannot tell: a game goes back only when the undo
/// says it put its main file back ([`MoveTrace`]), and another game that
/// has its old place, or the one a stopped move meant for it, keeps it,
/// row, files and all. With
/// the destination away, a game that is no longer at the source and whose
/// copy the journal says finished is there; the rest waits. The
/// caller runs it after a run, a resume and an undo, and before any scan,
/// and saves `choices` and `overrides`, whose paths follow too (S19).
/// Running it again changes nothing.
pub fn settle_moved_games(
    db: &mut LibraryDb,
    data_dir: &Path,
    r: &dyn VolumeResolver,
    choices: &mut ArtChoices,
    overrides: &mut Overrides,
    now: i64,
) -> Result<Settled, LibraryDbError> {
    let out = settle_pending(db, data_dir, r, choices, overrides, now);
    if out.is_err() && !db.conn.is_autocommit() {
        // The games of the open batch are looked at again next time.
        let _ = db.conn.execute_batch("ROLLBACK");
    }
    out
}

/// The file at `path` is read at each settling to tell whose it is: an
/// original that stayed may be there for months, on a slow card.
fn is_small(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.len() <= 4 << 20)
}

/// How many games follow their files in one transaction: each game is all
/// or nothing, a commit is a slow write to the disk, and other writers of
/// the library wait for one.
const SETTLE_BATCH: usize = 200;

fn settle_pending(
    db: &mut LibraryDb,
    data_dir: &Path,
    r: &dyn VolumeResolver,
    choices: &mut ArtChoices,
    overrides: &mut Overrides,
    now: i64,
) -> Result<Settled, LibraryDbError> {
    use super::import::ImportStatus;
    let mut out = Settled::default();
    db.note_jobs(data_dir)?;
    db.note_undone_moves(data_dir, now)?;
    db.note_half_undone_moves(data_dir)?;
    let mut pending = db.unsettled()?;
    if pending.is_empty() {
        return Ok(out);
    }
    // Where each location is, or was when it was last connected.
    let places: Places = db
        .roots(r)?
        .into_iter()
        .map(|root| {
            let at = root.path.filter(|_| root.state == RootState::Online);
            let online = at.is_some();
            (root.id, (at.unwrap_or(root.last_path), online))
        })
        .collect();
    // A console folder made since the plan may be `SNES` where it said
    // `snes`, and the next scan names the game by it.
    let disk = RefCell::new(Spelling::default());
    for p in &mut pending {
        if let Some((at, true)) = places.get(&p.to_root) {
            let mut disk = disk.borrow_mut();
            p.to_rel = disk.of(at, &p.planned_rel);
            p.unit_to = disk.of(at, &p.unit_to);
        }
    }
    let mut games: HashMap<&str, Vec<&Pending>> = HashMap::new();
    for p in &pending {
        games.entry(&p.game).or_default().push(p);
    }
    let mut traces = Traces {
        data_dir,
        of: HashMap::new(),
    };
    let mut open: HashSet<&str> = HashSet::new();
    // Games one of whose moves waits for a disk, and the ones an older
    // move had no say about: that one waits as well.
    let mut waits: HashSet<&str> = HashSet::new();
    let mut elsewhere: Vec<&Pending> = Vec::new();
    let mut watched: HashSet<&str> = HashSet::new();
    let mut doubts: HashSet<&str> = (pending.iter().filter(|p| p.in_doubt))
        .map(|p| p.import.as_str())
        .collect();
    let mut in_batch = 0;
    for p in &pending {
        // Where a game kept at both places goes is no news to wait for.
        let mut wait = || {
            open.insert(&p.import);
            if !p.watched {
                out.waiting += 1;
                waits.insert(&p.game);
            }
        };
        let Some(ends) = Ends::of(p, &places) else {
            wait();
            continue;
        };
        // Before a scan reads what is there, and with the other disk away
        // too: once it is gone nobody can tell what it was.
        let original = join(&ends.from.path, &ends.from.rel);
        if p.watched && !p.in_doubt && ends.from_online && is_there(&original) {
            let trace = traces.of(p);
            if !is_small(&original) || !trace.is_original(&p.from_rel, &original, true) {
                doubts.insert(&p.import);
            }
        }
        let away = !ends.to_online;
        if away || !ends.from_online {
            wait();
            // Only a game that finished can be told to be on a disk nobody
            // can look at, or to have left one.
            let blind = away && !ends.from_online;
            if blind || p.status == ImportStatus::Undone {
                continue;
            }
        }
        if matches!(p.status, ImportStatus::Applying | ImportStatus::Paused) {
            open.insert(&p.import);
        }
        let row: Option<(String, String, bool)> = db
            .conn
            .query_row(
                "SELECT root_id, rel_path, missing_since IS NOT NULL FROM games WHERE id = ?1",
                [&p.game],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((root, rel, missing)) = row else {
            continue;
        };
        // A game that lost its place to another one is still of that side.
        let parked = rel == format!("{PARKED}/{}", p.game);
        // In the case it had before the disk was looked at, too.
        let same_name = |side: &Side| rel == side.rel || name_key(&rel) == name_key(&side.rel);
        let is_at = |side: &Side| root == side.root && (parked || same_name(side));
        // It moved on, or was renamed, since: this move has no say, unless
        // the one that has it is waiting for a disk.
        if !is_at(&ends.from) && !is_at(&ends.to) {
            elsewhere.push(p);
            continue;
        }
        let trace = traces.of(p);
        let found = whereabouts(db, p, &ends, &trace)?;
        // A later move of the game may have taken it from where this one
        // left it: the game is where that one says.
        let (dest, source) = (side_of(p, true), side_of(p, false));
        // The original stayed besides its copy, and the copy is gone since.
        let ended = matches!(p.status, ImportStatus::Done | ImportStatus::Undone);
        let kept_original = ended
            && !is_at(&ends.from)
            && matches!(
                found,
                Found::Here {
                    at_dest: false,
                    returned: None
                }
            )
            && trace.is_original(&p.from_rel, &join(&ends.from.path, &ends.from.rel), true);
        let left_at: &[_] = match found {
            _ if kept_original => &[dest],
            // Stopped after its main file, and the game went elsewhere from
            // where it still was.
            Found::Here { at_dest: true, .. }
                if p.status != ImportStatus::Undone && is_at(&ends.from) =>
            {
                &[source, dest]
            }
            Found::Here { at_dest: true, .. } if p.status != ImportStatus::Undone => &[dest],
            // It may never have left its source for this move.
            Found::Lost { at_dest: true, .. } => &[source, dest],
            Found::Lost { .. } => &[source],
            _ => &[],
        };
        let arrived = matches!(found, Found::Here { .. });
        let next = follow(
            db,
            p,
            left_at,
            arrived,
            &games[p.game.as_str()],
            &places,
            &mut traces,
        )?;
        let onward = next.is_some();
        let (to_dest, returned, ends, trace, away) = match (found, next) {
            (_, Some(n)) => (n.at_dest, n.returned, n.ends, n.trace, n.away),
            (Found::Here { at_dest, returned }, None) => (at_dest, returned, ends, trace, away),
            // Something is there, and nothing says that it is another game.
            (Found::Lost { or_there: true, .. }, None) => (true, None, ends, trace, away),
            _ => {
                elsewhere.push(p);
                continue;
            }
        };
        let (from, to) = (&ends.from, &ends.to);
        // Another game has the place of this one: only a move that says
        // that this one is there takes it back.
        let known = returned.is_some() || (to_dest && (away || trace.arrived(&p.from_rel)));
        if parked && !onward && !known {
            continue;
        }
        // What is at the old place of a game that left is not the game.
        if !to_dest && returned.is_none() && !is_at(from) && !kept_original {
            continue;
        }
        if to_dest && !onward && ended && ends.from_online {
            let original = join(&from.path, &from.rel);
            if trace.is_original(&p.from_rel, &original, false) {
                watched.insert(&p.import);
                let known = p.watched
                    || (is_small(&original) && trace.is_original(&p.from_rel, &original, true));
                if !known {
                    doubts.insert(&p.import);
                }
            } else if p.watched && !is_there(&original) {
                // The user keeps the copy: what was said of the original
                // since is the game's too.
                let tx = db.conn.savepoint()?;
                let in_doubt = p.in_doubt || doubts.contains(p.import.as_str());
                absorb(
                    &tx,
                    &p.game,
                    &from.root,
                    &from.rel,
                    ends.started_at,
                    in_doubt,
                )?;
                tx.commit()?;
            }
        }
        let (gone, here) = if to_dest { (from, to) } else { (to, from) };
        // Where its row is, when a chain of moves brought it here.
        let left;
        let gone = if onward {
            let at = Ends::of(p, &places).expect("looked at above");
            left = if is_at(&at.from) { at.from } else { at.to };
            &left
        } else {
            gone
        };
        let since = match returned {
            // It equals the copy and never left: whatever was read there since
            // the move began is it.
            Some((at, false)) => ends.undone_at.map_or(at, |marked| marked.min(at)),
            _ => ends.started_at,
        };
        let follows =
            is_at(gone) || parked || missing || (!away && to_dest && coarser_times(db, p, to)?);
        // What the user said about the row that is there would join this
        // game's: a size and a date are no proof that it is the same one.
        if follows && !away && db.is_said_of_another(here, &p.game, since)? {
            // It may be a big file: nobody waits for the library meanwhile.
            if in_batch > 0 {
                db.conn.execute_batch("COMMIT")?;
                in_batch = 0;
            }
            if !(traces.of(p)).may_be(&p.from_rel, &join(&here.path, &here.rel)) {
                elsewhere.push(p);
                continue;
            }
        }
        if follows {
            if in_batch == 0 {
                db.conn.execute_batch("BEGIN IMMEDIATE")?;
            }
            in_batch += 1;
            let started_at = ends.started_at;
            let how = Arrival {
                since,
                same: returned.is_some_and(|(_, same)| same),
                undo: returned.is_some().then_some(&*trace),
                went: (to_dest && !onward).then_some(&*trace),
                started_at,
                now,
                away,
                disk: &disk,
            };
            match db.repoint(&p.game, gone, here, &how) {
                Ok(()) => {}
                // Two rows want one place. This game is looked at again next
                // time, and does not keep the others from following theirs.
                Err(LibraryDbError::Io(e)) if e.contains("constraint failed") => {
                    out.waiting += 1;
                    open.insert(&p.import);
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        // Nothing followed a game that did not go anywhere.
        if to_dest || returned.is_some() || kept_original {
            let settled = SettledGame {
                game_id: p.game.clone(),
                from_root: gone.root.clone(),
                from: gone.rel.clone(),
                to_root: here.root.clone(),
                to: here.rel.clone(),
            };
            if is_at(gone) {
                out.moved.push(settled);
            } else {
                out.placed.push(settled);
            }
            // What another game has at the old place is that game's. A stop
            // in the middle of a chain of moves may have left the user's name
            // and art at any place the game was at.
            let new = join(&here.path, &here.rel);
            let mut olds = vec![(&gone.root, gone.path.as_path(), &gone.rel)];
            for q in games[p.game.as_str()].iter().rev() {
                for (root, rel) in [
                    (&q.to_root, &q.planned_rel),
                    (&q.to_root, &q.to_rel),
                    (&q.from_root, &q.from_rel),
                ] {
                    let Some((path, true)) = places.get(root) else {
                        continue;
                    };
                    let respelled = root == &here.root && same_entry(&join(path, rel), &new);
                    if respelled || !is_there(&join(path, rel)) {
                        olds.push((root, path, rel));
                    }
                }
            }
            for (root, path, rel) in olds {
                if (root, rel) != (&here.root, &here.rel)
                    && !db.has_other_game(root, rel, &p.game)?
                {
                    let old = join(path, rel);
                    let named = choices.rekey(&old, &new) | overrides.rekey(&old, &new);
                    if named {
                        out.to_save = true;
                        open.insert(&p.import);
                    }
                }
            }
        }
        if in_batch == SETTLE_BATCH {
            db.conn.execute_batch("COMMIT")?;
            in_batch = 0;
        }
    }
    if in_batch > 0 {
        db.conn.execute_batch("COMMIT")?;
    }
    // Before the moves are settled: a crash here leaves them to be looked
    // at again, totals included.
    let roots: HashSet<&str> = pending
        .iter()
        .flat_map(|p| [p.from_root.as_str(), p.to_root.as_str()])
        .collect();
    db.recount(&roots)?;
    let held = elsewhere.iter().filter(|p| waits.contains(p.game.as_str()));
    open.extend(held.map(|p| p.import.as_str()));
    let imports: HashSet<&str> = pending.iter().map(|p| p.import.as_str()).collect();
    for import in imports {
        if !open.contains(import) {
            let settled = match (watched.contains(import), doubts.contains(import)) {
                (true, true) => WATCHED_IN_DOUBT,
                (true, false) => WATCHED,
                (false, _) => 1,
            };
            db.conn.execute(
                "UPDATE imports SET settled = ?2 WHERE id = ?1",
                params![import, settled],
            )?;
        } else if doubts.contains(import) {
            db.conn.execute(
                "UPDATE imports SET settled = ?2 WHERE id = ?1 AND settled = ?3",
                params![import, WATCHED_IN_DOUBT, WATCHED],
            )?;
        }
    }
    Ok(out)
}

/// The names in the folders looked at, by folder.
#[derive(Default)]
struct Spelling(HashMap<PathBuf, Vec<String>>);

impl Spelling {
    /// `rel` below `root` with each name as the disk has it, in other case
    /// or not; what is not there stays as it is.
    fn of(&mut self, root: &Path, rel: &str) -> String {
        let mut dir = root.to_path_buf();
        let mut out: Vec<String> = Vec::new();
        for part in rel.split('/') {
            let names = self.0.entry(dir.clone()).or_insert_with(|| {
                let entries = fs::read_dir(&dir).into_iter().flatten().flatten();
                entries
                    .filter_map(|e| e.file_name().into_string().ok())
                    .collect()
            });
            let key = name_key(part);
            let name = names
                .iter()
                .find(|n| *n == part)
                .or_else(|| names.iter().find(|n| name_key(n) == key))
                .map_or(part, String::as_str);
            dir.push(name);
            out.push(name.to_string());
        }
        out.join("/")
    }
}

/// Where each location is, and whether it is connected.
type Places = HashMap<String, (PathBuf, bool)>;

/// The two sides of a move of a game.
struct Ends {
    from: Side,
    to: Side,
    from_online: bool,
    to_online: bool,
    started_at: i64,
    undone_at: Option<i64>,
}

impl Ends {
    fn of(p: &Pending, places: &Places) -> Option<Ends> {
        let (from_path, from_online) = places.get(&p.from_root)?;
        let (to_path, to_online) = places.get(&p.to_root)?;
        Some(Ends {
            from: Side {
                root: p.from_root.clone(),
                path: from_path.clone(),
                rel: p.from_rel.clone(),
                unit: p.unit_from.clone(),
            },
            to: Side {
                root: p.to_root.clone(),
                path: to_path.clone(),
                rel: p.to_rel.clone(),
                unit: p.unit_to.clone(),
            },
            from_online: *from_online,
            to_online: *to_online,
            started_at: p.started_at,
            undone_at: p.undone_at,
        })
    }
}

/// The journals read so far, by import.
struct Traces<'d> {
    data_dir: &'d Path,
    of: HashMap<String, Rc<MoveTrace>>,
}

impl Traces<'_> {
    fn of(&mut self, p: &Pending) -> Rc<MoveTrace> {
        let trace = self.of.entry(p.import.clone()).or_insert_with(|| {
            let trace = p
                .job
                .as_ref()
                .and_then(|job| crate::write::move_trace(self.data_dir, job));
            Rc::new(trace.unwrap_or_default())
        });
        Rc::clone(trace)
    }
}

/// Where one move says its game is.
#[derive(Clone, Copy)]
enum Found {
    /// At its destination, or else at its source. `returned`: an undo
    /// brought it back then, and whether its file never left.
    Here {
        at_dest: bool,
        returned: Option<(i64, bool)>,
    },
    /// The move took it there and it is not there any more. `or_there`:
    /// what is there may be it, changed.
    Lost { at_dest: bool, or_there: bool },
    /// The move has nothing to say.
    Nowhere,
}

/// Where the disks and the journal say that the game of `p` is.
fn whereabouts(
    db: &LibraryDb,
    p: &Pending,
    ends: &Ends,
    trace: &MoveTrace,
) -> Result<Found, LibraryDbError> {
    let (from, to) = (&ends.from, &ends.to);
    let done = trace.finished.contains(&p.item);
    let undone = p.status == super::import::ImportStatus::Undone;
    let back = trace.game(&p.from_rel);
    if !ends.from_online {
        // Nobody can look at the disk it left. It is where it went when all
        // of it was copied: the original only goes after that.
        let all =
            ends.to_online && done && !undone && back.is_none() && is_whole(db, p, from, trace)?;
        return Ok(if !all {
            Found::Nowhere
        } else if is_there(&join(&to.path, &to.unit)) && trace.arrived(&p.from_rel) {
            Found::Here {
                at_dest: true,
                returned: None,
            }
        } else {
            Found::Lost {
                at_dest: true,
                or_there: false,
            }
        });
    }
    let at_source = is_there(&join(&from.path, &from.unit));
    let here = |at_dest| Found::Here {
        at_dest,
        returned: None,
    };
    if let Some(Back::Returned {
        at, same, there, ..
    }) = back
    {
        let whole = match there {
            There::File => true,
            There::Folder => has_main_file(db, p, from)?,
            There::No => false,
        };
        return Ok(if !ends.to_online {
            Found::Nowhere
        } else if at_source && whole {
            Found::Here {
                at_dest: false,
                returned: Some((at, same)),
            }
        } else {
            Found::Lost {
                at_dest: false,
                or_there: false,
            }
        });
    }
    if !ends.to_online {
        return Ok(if at_source || !done {
            Found::Nowhere
        } else {
            here(true)
        });
    }
    // Its own line is enough: the rest of the game may be on its way. A
    // folder whose files go one by one is there when they all are.
    let arrived = (done || trace.names(&p.unit_from)) && trace.arrived(&p.from_rel);
    Ok(match (at_source, is_there(&join(&to.path, &to.unit))) {
        (false, false) if done => Found::Lost {
            at_dest: true,
            or_there: false,
        },
        (false, false) => Found::Nowhere,
        (true, false) => here(false),
        (false, true) if trace.failed(&p.from_rel) => Found::Nowhere,
        // The undo left what is there as it was not the game's: another game
        // has the place, and this one went on since.
        (false, true)
            if undone
                && back != Some(Back::Kept)
                && db.has_other_game(&to.root, &to.rel, &p.game)? =>
        {
            Found::Nowhere
        }
        (false, true) if arrived => here(true),
        // It did not get there, or changed since. Another game's row says
        // whose it is; and a row is never sent to a file that is not there.
        (false, true) => Found::Lost {
            at_dest: true,
            or_there: is_there(&join(&to.path, &to.rel))
                && !db.has_other_game(&to.root, &to.rel, &p.game)?,
        },
        (true, true) if back == Some(Back::Kept) => here(true),
        // It never left, or it is the copy changed since.
        (true, true) if undone => Found::Nowhere,
        // Its main file left for good: what is still there is a save written
        // since it was copied.
        (true, true) if done && arrived && !is_there(&join(&from.path, &from.rel)) => {
            here(is_there(&join(&to.path, &to.rel)))
        }
        (true, true) => here(
            done && bytes_at(db, p, from, to)? == p.size
                && trace.has_its_bytes(&p.from_rel)
                && !(trace.unsure(&p.from_rel) && db.has_other_game(&to.root, &to.rel, &p.game)?),
        ),
    })
}

/// The journal says that every file of the game of `p` was copied.
fn is_whole(
    db: &LibraryDb,
    p: &Pending,
    from: &Side,
    trace: &MoveTrace,
) -> Result<bool, LibraryDbError> {
    if p.unit_from == p.from_rel || trace.names(&p.unit_from) {
        let rows = file_rows(&db.conn, &p.game)?;
        return Ok(trace.has_copied(&p.from_rel)
            && rows
                .iter()
                .filter(|row| row.root == from.root)
                .all(|row| trace.has_copied(unparked(&p.game, &row.rel))));
    }
    Ok(trace.bytes_below(&p.unit_from) == p.size)
}

/// The main file of the game of `p` is at `side`, as its row knows it: the
/// folder it is in came back, and may hold something else by now.
fn has_main_file(db: &LibraryDb, p: &Pending, side: &Side) -> Result<bool, LibraryDbError> {
    let Ok(m) = fs::symlink_metadata(join(&side.path, &side.rel)) else {
        return Ok(false);
    };
    if m.is_dir() {
        return Ok(true);
    }
    let rows = file_rows(&db.conn, &p.game)?;
    let main = rows
        .iter()
        .find(|row| row.rel == p.from_rel || row.rel == p.to_rel);
    Ok(main.is_none_or(|row| {
        i64::try_from(m.len()).ok() == Some(row.size)
            && crate::write::same_mtime(m.modified().map_or(0, mtime_ns), row.mtime)
    }))
}

/// Where a chain of moves left a game.
struct Onward {
    ends: Ends,
    trace: Rc<MoveTrace>,
    at_dest: bool,
    returned: Option<(i64, bool)>,
    away: bool,
}

/// The location and the path of the game of `p` on one side of its move.
fn side_of(p: &Pending, dest: bool) -> (&str, &str) {
    if dest {
        (&p.to_root, &p.to_rel)
    } else {
        (&p.from_root, &p.from_rel)
    }
}

/// The move among `all`, the ones of one game, that took the game from
/// where `p` left it (`left_at`), and from there on: the end of the
/// chain, where the game is now. Only a move whose journal says that the
/// game went, and whose file is where it says, is an end. When `p` itself
/// says that the game `arrived`, only a later move took it from its source.
fn follow(
    db: &LibraryDb,
    p: &Pending,
    left_at: &[(&str, &str)],
    arrived: bool,
    all: &[&Pending],
    places: &Places,
    traces: &mut Traces<'_>,
) -> Result<Option<Onward>, LibraryDbError> {
    let mut seen: HashSet<&str> = HashSet::from([p.import.as_str()]);
    let mut at = left_at.to_vec();
    let own = all.iter().position(|q| q.import == p.import);
    while let Some(place) = at.pop() {
        for (n, q) in all.iter().enumerate().rev() {
            if seen.contains(q.import.as_str())
                || (arrived && place == side_of(p, false) && Some(n) < own)
            {
                continue;
            }
            // An undo takes a game from the destination of its move. One
            // that stopped may have taken this game and not the rest.
            let trace = traces.of(q);
            let undone = q.status == super::import::ImportStatus::Undone
                || matches!(trace.game(&q.from_rel), Some(Back::Returned { .. }));
            if side_of(q, undone) != place {
                continue;
            }
            let Some(ends) = Ends::of(q, places) else {
                continue;
            };
            let went = match whereabouts(db, q, &ends, &trace)? {
                Found::Here { at_dest, returned }
                    if at_dest != undone
                        && (returned.is_some()
                            || !ends.to_online
                            || trace.arrived(&q.from_rel)) =>
                {
                    let away = !ends.to_online;
                    return Ok(Some(Onward {
                        ends,
                        trace,
                        at_dest,
                        returned,
                        away,
                    }));
                }
                Found::Lost { at_dest, .. } => at_dest != undone,
                _ => false,
            };
            if went {
                seen.insert(&q.import);
                at.push(side_of(q, !undone));
            }
        }
    }
    Ok(None)
}

/// A row that followed its game to a disk that was away still has the times
/// of the source, and some file systems keep them rounded: the files of `p`
/// at `to` are the ones copied, with such a time.
fn coarser_times(db: &LibraryDb, p: &Pending, to: &Side) -> Result<bool, LibraryDbError> {
    let mut rounded = false;
    for row in file_rows(&db.conn, &p.game)? {
        let Ok(m) = fs::symlink_metadata(join(&to.path, &row.rel)) else {
            continue;
        };
        let at = m.modified().map_or(row.mtime, mtime_ns);
        if i64::try_from(m.len()).ok() != Some(row.size) || !crate::write::same_mtime(at, row.mtime)
        {
            return Ok(false);
        }
        rounded |= at != row.mtime;
    }
    Ok(rounded)
}

/// The bytes of the unit of `p` at `to`, as its plan counted them: a
/// folder's tree, or every file of a loose game.
fn bytes_at(db: &LibraryDb, p: &Pending, from: &Side, to: &Side) -> Result<u64, LibraryDbError> {
    let unit = join(&to.path, &to.unit);
    if unit.is_dir() {
        return Ok(SourceFp::of(&unit).map_or(0, |fp| fp.size));
    }
    let rename = Rename::between(&from.unit, &to.unit);
    let files: HashSet<String> = file_rows(&db.conn, &p.game)?
        .into_iter()
        .map(|row| {
            if row.root == to.root {
                row.rel
            } else {
                rename.apply(&row.rel)
            }
        })
        .collect();
    Ok(files
        .iter()
        .filter_map(|rel| fs::symlink_metadata(join(&to.path, rel)).ok())
        .filter(|m| m.file_type().is_file())
        .map(|m| m.len())
        .sum())
}
