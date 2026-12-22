//! Moving games between two locations (storage spec S9–S21): what goes
//! together, where it lands and what is refused, as an organise plan per
//! pair of locations. The copy, its verification, the journal, resume and
//! undo are the organise engine's; here the library's rows follow the
//! files.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::snapshot::{files_below, rel, roms_dir, FileRole, GameKind};
use super::storage::location_writable;
use super::{location_label, LibraryDb, LibraryDbError, RootState, RootStatus};
use crate::art::choices::ArtChoices;
use crate::consoles::{is_key_material, licence_matches, LicenceKeys};
use crate::dedupe::companions::{companions_of, CompanionCtx, DirListings, Travel, TravelKind};
use crate::dedupe::units::{Unit, UnitKind};
use crate::identify::overrides::Overrides;
use crate::organize::walk::plain_tree;
use crate::organize::{
    file_system_is_fat32, Companion, DirIndex, ItemKind, OnTaken, OrganizeAction, OrganizeItem,
    OrganizePlan, SourceFp, TransferMode,
};
use crate::profiles::{fit_to_root, Profile};
use crate::systems::SystemDb;
use crate::volumes::VolumeResolver;
use crate::write::{mtime_ns, name_key, same_volume};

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

fn is_inside(rel: &str, folder: &str) -> bool {
    rel == folder
        || rel
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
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
        Some(match self.dest.roms.as_str() {
            "" => format!("{folder}/{rest}"),
            roms => format!("{roms}/{folder}/{rest}"),
        })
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
        let licences = licences_beside(source, row);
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

/// Licences beside a loose game that are its own, by their names.
fn licences_beside(source: &Place, row: &Row) -> Vec<String> {
    let dir = parent_of(&row.rel);
    let keys = LicenceKeys {
        content_id: None,
        title_id: row.title_id.as_deref(),
        stem: stem_of(name_of(&row.rel)),
    };
    let mut out: Vec<String> = fs::read_dir(join(&source.path, dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| licence_matches(n, &keys))
        .map(|n| format!("{dir}/{n}"))
        .collect();
    out.sort();
    out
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
        let (name, stem) = (
            name_key(name_of(folder)),
            name_key(stem_of(name_of(&row.rel))),
        );
        rest.matches('/').count() == 1 && stem.starts_with(&name) && alone(folder)
    };
    (rest.contains('/') && (row.kind == GameKind::Folder || own())).then(|| folder.to_string())
}

/// What moving `req.games` to location `req.to` would do (S9–S13). A
/// destination that is not connected or takes no files is an error; a game
/// that cannot go is listed with its reason and the others go on. Reads
/// names and sizes only, and writes nothing.
pub fn plan_move(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    layout: &Profile,
    systems: &SystemDb,
    companion_exts: &[String],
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
        out: MovePreview::default(),
        refused: Vec::new(),
    };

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
    let mut folders: Vec<String> = games
        .iter()
        .filter_map(|&(_, i)| unit_folder(&source, &rows[i], &alone))
        .collect();
    folders.sort();
    folders.dedup();
    let all = folders.clone();
    folders.retain(|f| !all.iter().any(|o| o != f && is_inside(f, o)));

    let asked: HashSet<usize> = games.iter().map(|(_, i)| *i).collect();
    let moving =
        |i: usize| asked.contains(&i) || folders.iter().any(|f| is_inside(&rows[i].rel, f));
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
    for &(_, i) in games {
        let row = &rows[i];
        let folder = folders.iter().find(|f| is_inside(&row.rel, f));
        let (item, members, unit) = match folder {
            Some(folder) => {
                if !done.insert(folder) {
                    continue;
                }
                let members: Vec<usize> = here
                    .iter()
                    .copied()
                    .filter(|&i| is_inside(&rows[i].rel, folder))
                    .collect();
                let inside: Vec<&Row> = members.iter().map(|&i| &rows[i]).collect();
                let item = planner.folder_item(&source, folder, &inside, across)?;
                (item, members, folder.clone())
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
                for &(order, j) in games {
                    if i == j || folder.is_some_and(|f| is_inside(&rows[j].rel, f)) {
                        planner.refuse(order, &rows[j], why.clone());
                    }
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
    /// Games whose two locations are not both connected.
    pub waiting: usize,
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

/// A row of `import_games` with its import.
struct Pending {
    import: String,
    status: super::import::ImportStatus,
    job: Option<String>,
    started_at: i64,
    from_root: String,
    to_root: String,
    game: String,
    item: usize,
    from_rel: String,
    to_rel: String,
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

/// The items of job `job` whose every journal line is finished; empty for
/// a job that was undone or whose journal is gone.
fn finished_items(data_dir: &Path, job: &str) -> HashSet<usize> {
    let Ok(records) = crate::write::job_transfers(data_dir, job) else {
        return HashSet::new();
    };
    let mut last: HashMap<(usize, PathBuf), bool> = HashMap::new();
    for r in records {
        if let Some(item) = r.item {
            last.insert((item, r.target), r.finished);
        }
    }
    let half: HashSet<usize> = last
        .iter()
        .filter(|(_, done)| !**done)
        .map(|((item, _), _)| *item)
        .collect();
    last.into_keys()
        .map(|(item, _)| item)
        .filter(|item| !half.contains(item))
        .collect()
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

    /// The games of moves nobody settled yet, oldest move first; a move a
    /// live process is applying is its own to settle.
    fn unsettled(&self) -> Result<Vec<Pending>, LibraryDbError> {
        let mut stmt = self.conn.prepare(
            "SELECT i.id, i.status, i.job_id, i.started_at, i.from_root, i.root_id,
                    g.game_id, g.item, g.from_rel, g.to_rel, g.unit_from, g.unit_to, g.size
             FROM imports i JOIN import_games g ON g.import_id = i.id
             WHERE i.settled = 0 AND i.from_root IS NOT NULL AND i.root_id IS NOT NULL
             ORDER BY i.started_at, i.rowid, g.item, g.game_id",
        )?;
        let mut rows = stmt
            .query_map([], |r| {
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
                    unit_from: r.get(10)?,
                    unit_to: r.get(11)?,
                    size: r.get::<_, i64>(12)?.max(0) as u64,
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

    /// Points game `game` and its files at `to` (they were at `from`), in
    /// one transaction: every other row about the game is keyed by its id
    /// and stays as it is. With `away` the disk of `to` is not connected:
    /// its files are taken as they were, and the ones a scan of `from`
    /// missed since the move began are not missing.
    fn repoint(
        &mut self,
        game: &str,
        from: &Side,
        to: &Side,
        (started_at, now): (i64, i64),
        away: bool,
    ) -> Result<(), LibraryDbError> {
        let rename = Rename::between(&from.unit, &to.unit);
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        clear_place(&tx, game, to, started_at, now)?;
        tx.execute(
            "UPDATE games SET root_id = ?2, rel_path = ?3, missing_since = NULL, last_seen_at = ?4
             WHERE id = ?1",
            params![game, to.root, to.rel, now],
        )?;
        // Old path to new path, size and time.
        let mut places: HashMap<String, (FileRow, String, i64, i64)> = HashMap::new();
        for row in file_rows(&tx, game)? {
            let rel = if row.root == to.root && to.root != from.root {
                row.rel.clone()
            } else {
                rename.apply(&row.rel)
            };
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
                    started_at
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
        // A demo and its full game are only paired in one location.
        tx.execute(
            "UPDATE games SET demo_of = NULL WHERE demo_of IS NOT NULL AND (id = ?1 OR demo_of = ?1)
               AND root_id <> (SELECT f.root_id FROM games f WHERE f.id = games.demo_of)",
            [game],
        )?;
        for root in [&from.root, &to.root] {
            super::snapshot::recount(&tx, root)?;
        }
        tx.commit()?;
        Ok(())
    }
}

/// Makes room for a game at `to`: a row first seen after its move began is
/// the same game, read early by a scan; an older one is a game that is
/// missing, which is parked aside and keeps its data (S18).
fn clear_place(
    tx: &rusqlite::Transaction<'_>,
    game: &str,
    to: &Side,
    started_at: i64,
    now: i64,
) -> Result<(), LibraryDbError> {
    let there: Option<(String, i64)> = tx
        .query_row(
            "SELECT id, first_seen_at FROM games WHERE root_id = ?1 AND rel_path = ?2 AND id <> ?3",
            params![to.root, to.rel, game],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((other, first_seen)) = there else {
        return Ok(());
    };
    if first_seen >= started_at {
        tx.execute("DELETE FROM games WHERE id = ?1", [&other])?;
        return Ok(());
    }
    let parked = format!(".coverly-replaced/{other}");
    tx.execute(
        "UPDATE files SET rel_path = ?2 || '/' || rel_path, missing_since = COALESCE(missing_since, ?3)
         WHERE game_id = ?1",
        params![other, parked, now],
    )?;
    tx.execute(
        "UPDATE games SET rel_path = ?2, missing_since = COALESCE(missing_since, ?3) WHERE id = ?1",
        params![other, parked, now],
    )?;
    Ok(())
}

/// Makes the library's rows follow the files of every move that ran, was
/// interrupted, was resumed or was undone (S16, S17). The disks decide,
/// not the job's report: a game is where its files are; at both places, at
/// the destination only when its copy is complete, else at the source. With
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
    use super::import::ImportStatus;
    let mut out = Settled::default();
    let pending = db.unsettled()?;
    if pending.is_empty() {
        return Ok(out);
    }
    // Where each location is, or was when it was last connected.
    let places: HashMap<String, (PathBuf, bool)> = db
        .roots(r)?
        .into_iter()
        .map(|root| {
            let at = root.path.filter(|_| root.state == RootState::Online);
            let online = at.is_some();
            (root.id, (at.unwrap_or(root.last_path), online))
        })
        .collect();
    let mut finished: HashMap<String, HashSet<usize>> = HashMap::new();
    let mut open: HashSet<String> = HashSet::new();
    for p in &pending {
        let (Some((from_path, from_online)), Some((to_path, to_online))) =
            (places.get(&p.from_root), places.get(&p.to_root))
        else {
            out.waiting += 1;
            open.insert(p.import.clone());
            continue;
        };
        let away = !to_online;
        if away || !from_online {
            out.waiting += 1;
            open.insert(p.import.clone());
            // Only a game that finished can be told to be on a disk nobody
            // can look at.
            if !from_online || p.status == ImportStatus::Undone {
                continue;
            }
        }
        if matches!(p.status, ImportStatus::Applying | ImportStatus::Paused) {
            open.insert(p.import.clone());
        }
        let from = Side {
            root: p.from_root.clone(),
            path: from_path.clone(),
            rel: p.from_rel.clone(),
            unit: p.unit_from.clone(),
        };
        let to = Side {
            root: p.to_root.clone(),
            path: to_path.clone(),
            rel: p.to_rel.clone(),
            unit: p.unit_to.clone(),
        };
        let mut done = || {
            finished
                .entry(p.import.clone())
                .or_insert_with(|| {
                    let job = p.job.clone().or_else(|| {
                        crate::write::job_for_import(data_dir, &p.import)
                            .ok()
                            .flatten()
                    });
                    job.map(|job| finished_items(data_dir, &job))
                        .unwrap_or_default()
                })
                .contains(&p.item)
        };
        let at_source = is_there(&join(&from.path, &from.unit));
        let to_dest = if away {
            if at_source || !done() {
                continue;
            }
            true
        } else {
            match (at_source, is_there(&join(&to.path, &to.unit))) {
                (false, false) => continue,
                (true, false) => false,
                (false, true) => true,
                (true, true) => {
                    p.status != ImportStatus::Undone
                        && done()
                        && bytes_at(db, p, &from, &to)? == p.size
                }
            }
        };
        let (gone, here) = if to_dest { (&from, &to) } else { (&to, &from) };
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
        let is_at = |side: &Side| root == side.root && rel == side.rel;
        // It moved on, or was renamed, since: this move has no say.
        if !is_at(gone) && !is_at(here) {
            continue;
        }
        if is_at(gone) || missing || (!away && to_dest && coarser_times(db, p, &to)?) {
            db.repoint(&p.game, gone, here, (p.started_at, now), away)?;
        }
        if is_at(gone) {
            out.moved.push(SettledGame {
                game_id: p.game.clone(),
                from_root: gone.root.clone(),
                from: gone.rel.clone(),
                to_root: here.root.clone(),
                to: here.rel.clone(),
            });
        }
        let (old, new) = (join(&gone.path, &gone.rel), join(&here.path, &here.rel));
        choices.rekey(&old, &new);
        overrides.rekey(&old, &new);
    }
    let imports: HashSet<&str> = pending.iter().map(|p| p.import.as_str()).collect();
    for import in imports {
        if !open.contains(import) {
            db.conn
                .execute("UPDATE imports SET settled = 1 WHERE id = ?1", [import])?;
        }
    }
    Ok(out)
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

/// The bytes of the unit of `p` at the destination, as its plan counted
/// them: a folder's tree, or every file of a loose game.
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
