//! Moving games between two locations (storage spec S9–S21): what goes
//! together, where it lands and what is refused, as an organise plan per
//! pair of locations. The copy, its verification, the journal, resume and
//! undo are the organise engine's; here the library's rows follow the
//! files.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::snapshot::{files_below, rel, roms_dir, FileRole, GameKind};
use super::storage::location_writable;
use super::{location_label, LibraryDb, LibraryDbError, RootState, RootStatus};
use crate::consoles::{is_key_material, licence_matches, LicenceKeys};
use crate::dedupe::companions::{companions_of, CompanionCtx, DirListings, Travel, TravelKind};
use crate::dedupe::units::{Unit, UnitKind};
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

fn join(root: &Path, rel: &str) -> PathBuf {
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
/// the one it sits in when that is a game folder; `None` for a loose game.
fn unit_folder(source: &Place, row: &Row) -> Option<String> {
    let (_, rest) = source.split(&row.rel)?;
    let is_dir =
        fs::symlink_metadata(join(&source.path, &row.rel)).is_ok_and(|m| m.file_type().is_dir());
    if is_dir {
        return Some(row.rel.clone());
    }
    (row.kind == GameKind::Folder && rest.contains('/')).then(|| parent_of(&row.rel).to_string())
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
    let mut folders: Vec<String> = games
        .iter()
        .filter_map(|&(_, i)| unit_folder(&source, &rows[i]))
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
