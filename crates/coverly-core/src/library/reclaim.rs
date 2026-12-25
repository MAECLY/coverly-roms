//! «Liberar espacio» (storage spec S28, S29): updates a newer one
//! replaces and demos of games that are in the same location. Suggests
//! only; what the user picks is set aside by the organise engine, with its
//! journal and its undo. Duplicates have their own screen.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use rusqlite::params;
use serde::Serialize;

use super::moves::join;
use super::snapshot::{files_below, rel, GameKind};
use super::storage::location_writable;
use super::{LibraryDb, LibraryDbError};
use crate::catalog::latest::{newest, version_in_name};
use crate::consoles;
use crate::consoles::is_key_material;
use crate::dedupe::keeper::{version_order, KeepReason};
use crate::dedupe::{Relation, SavePlace};
use crate::organize::{
    ItemKind, ItemStatus, OrganizeAction, OrganizeItem, OrganizePlan, OrganizeReport, SourceFp,
    TransferMode,
};
use crate::volumes::VolumeResolver;

/// The systems whose newest update holds the ones before it: only there an
/// older one is of no use.
pub const CUMULATIVE_UPDATES: [&str; 3] = ["switch", "3ds", "wiiu"];

/// Why something can go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReclaimKind {
    OldUpdate,
    Demo,
}

/// Something that could be set aside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReclaimItem {
    pub id: String,
    pub kind: ReclaimKind,
    pub root_id: String,
    pub game_id: String,
    pub title: String,
    pub system_id: String,
    /// Relative to the location; the folder itself for a folder.
    pub files: Vec<String>,
    /// What it takes: nothing for a file with another hard link.
    pub bytes: u64,
    /// It is a folder: set aside in the quarantine even when the rest goes
    /// to the Trash, which takes files only.
    pub folder: bool,
    /// The old update's version, as its name says.
    pub version: Option<String>,
    /// What stays: the newest update, or the full game.
    pub kept: String,
    /// The licences in it, relative to the location. With any it stays:
    /// Coverly never moves one to the quarantine or the Trash.
    pub licences: Vec<String>,
}

pub(crate) struct UpdateRow {
    pub rel: String,
    pub size: u64,
    pub linked: bool,
}

struct Game {
    id: String,
    root: String,
    title: String,
    system: String,
}

fn stem(rel: &str) -> &str {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    match name.rfind('.') {
        // A folder's name may hold a dot: only a short extension is one.
        Some(i) if i > 0 && (1..=5).contains(&(name.len() - i - 1)) => &name[..i],
        _ => name,
    }
}

/// A word that only counts versions: `v65536`, `1.2.0`. A plain number is
/// a year, a disc or a title id.
fn is_version_word(word: &str) -> bool {
    let word = word.trim();
    let digits = word.trim_start_matches(['v', 'V']);
    (digits.len() < word.len() || digits.contains('.'))
        && digits.starts_with(|c: char| c.is_ascii_digit())
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// An update's name without its versions: two updates are of one title
/// only when this is the same.
fn without_versions(stem: &str) -> String {
    let mut out = String::new();
    let mut rest = stem;
    while let Some(open) = rest.find(['(', '[']) {
        let (before, group) = rest.split_at(open);
        out.push_str(before);
        out.push(' ');
        let close = if group.starts_with('(') { ')' } else { ']' };
        let Some(end) = group.find(close) else {
            rest = group;
            break;
        };
        if !is_version_word(&group[1..end]) {
            out.push_str(&group[..=end]);
            out.push(' ');
        }
        rest = &group[end + 1..];
    }
    out.push_str(rest);
    let mut words: Vec<&str> = out.split_whitespace().collect();
    if words.len() > 1
        && words
            .last()
            .is_some_and(|w| w.starts_with(['v', 'V']) && is_version_word(w))
    {
        words.pop();
    }
    words.join(" ").to_lowercase()
}

/// The updates of one game that a newer one replaces, and that one.
/// Nothing unless every update has a version, counted the same way, under
/// the same name.
pub(crate) fn old_updates<'a>(
    system: &str,
    updates: &'a [UpdateRow],
) -> Option<(Vec<(&'a UpdateRow, String)>, &'a UpdateRow)> {
    let name = without_versions(stem(&updates.first()?.rel));
    let mut read = Vec::with_capacity(updates.len());
    let mut dotted = HashSet::new();
    for u in updates {
        let stem = stem(&u.rel);
        let version = version_in_name(stem)?;
        let order = version_order(system, &version)?;
        dotted.insert(version.contains('.'));
        if without_versions(stem) != name {
            return None;
        }
        read.push((u, version, order));
    }
    if dotted.len() != 1 {
        return None;
    }
    // A strict newest: a tie says nothing about which one is in use.
    let top = newest(system, read.iter().map(|(_, v, _)| v.as_str()))?.to_string();
    let top = read.iter().find(|(_, v, _)| *v == top)?.0;
    let old = read
        .into_iter()
        .filter(|(u, _, _)| u.rel != top.rel)
        .map(|(u, v, _)| (u, v))
        .collect();
    Some((old, top))
}

/// What can go in the locations that are connected and take writes (S28):
/// from the last scan; on the disk only the header of each update that
/// would stay and the names in a demo's folder are read.
pub fn suggest(db: &LibraryDb, r: &dyn VolumeResolver) -> Result<Vec<ReclaimItem>, LibraryDbError> {
    let mut out = candidates(db, r)?;
    let mut whole: HashMap<(String, String), bool> = HashMap::new();
    for root in db.roots(r)?.iter() {
        let Some(path) = &root.path else { continue };
        out.retain(|i| {
            i.root_id != root.id
                || i.kind == ReclaimKind::Demo
                || (*whole
                    .entry((root.id.clone(), i.kept.clone()))
                    .or_insert_with(|| proven(&join(path, &i.kept)))
                    && one_title(path, i))
        });
    }
    Ok(out)
}

/// What the last scan says could go.
fn candidates(db: &LibraryDb, r: &dyn VolumeResolver) -> Result<Vec<ReclaimItem>, LibraryDbError> {
    let mut out = Vec::new();
    for root in db.roots(r)?.iter().filter(|r| location_writable(r)) {
        old_updates_of(db, &root.id, &mut out)?;
        let first = out.len();
        demos_of(db, &root.id, &mut out)?;
        if let Some(path) = &root.path {
            for item in &mut out[first..] {
                item.licences = licences_in(path, &item.files);
            }
        }
    }
    Ok(out)
}

/// The update at `path` is all there, by its own header: a copy that was
/// cut short has the name and the version of a good one. A format whose
/// header does not say so proves nothing.
fn proven(path: &std::path::Path) -> bool {
    matches!(consoles::whole::is_whole(path), Ok(Some(true)))
}

/// The headers of the old update and of the one that stays do not name two
/// games: a file can have the name of another one's update.
fn one_title(root: &std::path::Path, item: &ReclaimItem) -> bool {
    let of = |rel: &str| {
        let path = join(root, rel);
        let file = consoles::open_rom(&path).ok()?;
        let len = file.metadata().ok()?.len();
        let mut at = crate::identify::sniff::FileAt(file);
        let ext = path.extension()?.to_string_lossy().to_lowercase();
        let name = path.file_name()?.to_string_lossy().into_owned();
        let mut src = consoles::Budgeted::new(&mut at, len);
        consoles::identify(&mut src, &ext, &name)?.title_id
    };
    match (of(&item.kept), item.files.first().and_then(|f| of(f))) {
        (Some(kept), Some(old)) => kept.eq_ignore_ascii_case(&old),
        _ => true,
    }
}

/// The licences among `rels` and in the folders of them, by name only.
fn licences_in(root: &std::path::Path, rels: &[String]) -> Vec<String> {
    let mut files = Vec::new();
    for rel in rels {
        let path = join(root, rel);
        if path.is_dir() {
            files_below(&path, &mut files);
        } else {
            files.push(path);
        }
    }
    let mut out: Vec<String> = files
        .iter()
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| is_key_material(&n.to_string_lossy()))
        })
        .map(|p| rel(p, root))
        .collect();
    out.sort();
    out
}

fn old_updates_of(
    db: &LibraryDb,
    root: &str,
    out: &mut Vec<ReclaimItem>,
) -> Result<(), LibraryDbError> {
    let mut stmt = db.conn.prepare(
        "SELECT g.id, g.root_id, g.title, g.system_id, f.rel_path, f.size, f.link_key IS NOT NULL
         FROM files f JOIN games g ON g.id = f.game_id
         WHERE g.root_id = ?1 AND f.role = 'update' AND g.kind IN ('base', 'folder')
           AND g.system_id IN ('switch', '3ds', 'wiiu')
           AND f.missing_since IS NULL AND g.missing_since IS NULL
         ORDER BY g.rel_path, f.rel_path",
    )?;
    let mut rows = stmt.query([root])?;
    let mut games: Vec<(Game, Vec<UpdateRow>)> = Vec::new();
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        if games.last().is_none_or(|(g, _)| g.id != id) {
            let game = Game {
                id,
                root: r.get(1)?,
                title: r.get(2)?,
                system: r.get(3)?,
            };
            games.push((game, Vec::new()));
        }
        if let Some((_, updates)) = games.last_mut() {
            updates.push(UpdateRow {
                rel: r.get(4)?,
                size: r.get::<_, i64>(5)?.max(0) as u64,
                linked: r.get(6)?,
            });
        }
    }
    for (game, updates) in &games {
        let Some((old, top)) = old_updates(&game.system, updates) else {
            continue;
        };
        for (update, version) in old {
            out.push(ReclaimItem {
                id: format!("update:{}:{}", game.id, update.rel),
                kind: ReclaimKind::OldUpdate,
                root_id: game.root.clone(),
                game_id: game.id.clone(),
                title: game.title.clone(),
                system_id: game.system.clone(),
                files: vec![update.rel.clone()],
                bytes: if update.linked { 0 } else { update.size },
                folder: false,
                version: Some(version),
                kept: top.rel.clone(),
                licences: Vec::new(),
            });
        }
    }
    Ok(())
}

fn demos_of(db: &LibraryDb, root: &str, out: &mut Vec<ReclaimItem>) -> Result<(), LibraryDbError> {
    let mut stmt = db.conn.prepare(
        "SELECT d.id, d.root_id, d.title, d.system_id, d.rel_path, g.rel_path
         FROM games d JOIN games g ON g.id = d.demo_of AND g.root_id = d.root_id
         WHERE d.root_id = ?1 AND d.kind = ?2
           AND d.missing_since IS NULL AND g.missing_since IS NULL
         ORDER BY d.rel_path",
    )?;
    let mut rows = stmt.query(params![root, GameKind::Demo.as_str()])?;
    while let Some(r) = rows.next()? {
        let (id, rel): (String, String) = (r.get(0)?, r.get(4)?);
        let mut files = Vec::new();
        let mut bytes = 0;
        let mut inside = db.conn.prepare_cached(
            "SELECT rel_path, size, link_key IS NOT NULL FROM files
             WHERE game_id = ?1 AND missing_since IS NULL ORDER BY rel_path <> ?2, rel_path",
        )?;
        let mut lines = inside.query([&id, &rel])?;
        while let Some(f) = lines.next()? {
            files.push(f.get::<_, String>(0)?);
            if !f.get::<_, bool>(2)? {
                bytes += f.get::<_, i64>(1)?.max(0) as u64;
            }
        }
        // A game that is a folder has files below its own path only.
        let folder = files.first().is_some_and(|f| *f != rel);
        out.push(ReclaimItem {
            id: format!("demo:{id}"),
            kind: ReclaimKind::Demo,
            root_id: r.get(1)?,
            game_id: id,
            title: r.get(2)?,
            system_id: r.get(3)?,
            files: if folder { vec![rel] } else { files },
            bytes,
            folder,
            version: None,
            kept: r.get(5)?,
            licences: Vec::new(),
        });
    }
    Ok(())
}

/// One plan per location for the suggestions `ids`, which are worked out
/// again: one that is no longer a suggestion refuses them all
/// (`NotFound`). What stays is looked at on the disk first; when it is not
/// as the last scan saw it, nothing of its game goes. `quarantine` is the
/// name of the location's quarantine folder.
pub fn reclaim_plans(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    ids: &[String],
    trash: bool,
    quarantine: &str,
) -> Result<Vec<(String, OrganizePlan)>, LibraryDbError> {
    let known: HashMap<String, ReclaimItem> = candidates(db, r)?
        .into_iter()
        .map(|i| (i.id.clone(), i))
        .collect();
    let mut by_root: BTreeMap<String, Vec<&ReclaimItem>> = BTreeMap::new();
    let mut seen = HashSet::new();
    for id in ids {
        let item = known.get(id).ok_or(LibraryDbError::NotFound)?;
        if seen.insert(id) {
            by_root.entry(item.root_id.clone()).or_default().push(item);
        }
    }
    let mut out = Vec::new();
    let (save_places, save_systems) = saves_at(db, r, quarantine)?;
    // Main location first, like every list of locations.
    for root in db.roots(r)? {
        let (Some(items), Some(path)) = (by_root.remove(&root.id), root.path) else {
            continue;
        };
        let mut plan = OrganizePlan::new(&path, &path, TransferMode::Move);
        plan.set_aside_trash = trash;
        for item in items {
            let demo = item.kind == ReclaimKind::Demo;
            let read = if demo {
                Some(last_read(db, &item.game_id)?)
            } else {
                None
            };
            if !still_there(db, &root.id, &path, &item.kept)?
                || !(demo || (proven(&join(&path, &item.kept)) && one_title(&path, item)))
            {
                continue;
            }
            if let Some(mut item) = set_aside(plan.items.len(), item, &path, quarantine) {
                if let Some((read_at, newest)) = read {
                    // A folder may have its saves inside.
                    let since = newest.max(read_at.saturating_mul(1_000_000_000));
                    if item.kind == ItemKind::Folder && item.fps.iter().any(|f| f.mtime_ns > since)
                    {
                        continue;
                    }
                    item.read_at = Some(read_at);
                }
                plan.items.push(item);
            }
        }
        if plan.items.iter().any(|i| i.read_at.is_some()) {
            plan.save_places.clone_from(&save_places);
            plan.save_systems.clone_from(&save_systems);
        }
        if plan.items.is_empty() {
            continue;
        }
        plan.counts.set_aside = plan.items.len();
        out.push((root.id, plan));
    }
    Ok(out)
}

/// Every location that is here, and the folders in them that have games.
fn saves_at(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    quarantine: &str,
) -> Result<(Vec<SavePlace>, Vec<PathBuf>), LibraryDbError> {
    let (mut places, mut systems) = (Vec::new(), BTreeSet::new());
    let mut stmt = db
        .conn
        .prepare("SELECT rel_path FROM games WHERE root_id = ?1 AND missing_since IS NULL")?;
    for root in db.roots(r)? {
        let Some(path) = root.path else { continue };
        for rel in stmt.query_map([&root.id], |r| r.get::<_, String>(0))? {
            if let Some((system, _)) = rel?.split_once('/') {
                systems.insert(path.join(system));
            }
        }
        places.push(SavePlace {
            quarantine: path.join(quarantine),
            root: path,
        });
    }
    Ok((places, systems.into_iter().collect()))
}

/// When game `id` was last read (Unix seconds), and the newest time of its
/// files then.
fn last_read(db: &LibraryDb, id: &str) -> Result<(i64, i64), LibraryDbError> {
    Ok(db.conn.query_row(
        "SELECT g.last_seen_at, (SELECT COALESCE(MAX(f.mtime_ns), 0) FROM files f
                                 WHERE f.game_id = g.id AND f.missing_since IS NULL)
         FROM games g WHERE g.id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

/// What a run of a reclaim plan set aside, relative to the location: what
/// [`LibraryDb::forget_set_aside`] takes.
pub fn set_aside_rels(plan: &OrganizePlan, report: &OrganizeReport) -> Vec<String> {
    report
        .items
        .iter()
        .filter(|o| matches!(o.status, ItemStatus::Quarantined | ItemStatus::Trashed))
        .filter_map(|o| plan.items.iter().find(|i| i.id == o.item))
        .flat_map(|i| &i.sources)
        .map(|s| {
            s.iter()
                .map(|c| c.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect()
}

impl LibraryDb {
    /// Forgets the files of location `root` the user set aside (`rels`, a
    /// file or a whole folder each) once a scan does not find them: they
    /// are not missing. Their game's row stays, so an undo finds it.
    pub fn forget_set_aside(&mut self, root: &str, rels: &[String]) -> Result<(), LibraryDbError> {
        let tx = self.conn.transaction()?;
        for rel in rels {
            tx.execute(
                "DELETE FROM files WHERE root_id = ?1 AND missing_since IS NOT NULL
                   AND (rel_path = ?2 OR substr(rel_path, 1, length(?2) + 1) = ?2 || '/')",
                rusqlite::params![root, rel],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

/// What stays is on the disk as the last scan saw it.
fn still_there(
    db: &LibraryDb,
    root: &str,
    path: &std::path::Path,
    rel: &str,
) -> Result<bool, LibraryDbError> {
    let mut stmt = db.conn.prepare_cached(
        "SELECT f.rel_path, f.size FROM files f JOIN games g ON g.id = f.game_id
         WHERE f.root_id = ?1 AND f.missing_since IS NULL
           AND (f.rel_path = ?2 OR (g.rel_path = ?2 AND g.root_id = ?1))",
    )?;
    let files = stmt
        .query_map([root, rel], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(!files.is_empty()
        && files.iter().all(|(rel, size)| {
            fs::symlink_metadata(join(path, rel))
                .is_ok_and(|m| m.is_dir() || (m.file_type().is_file() && m.len() as i64 == *size))
        }))
}

fn set_aside(
    id: usize,
    item: &ReclaimItem,
    root: &std::path::Path,
    quarantine: &str,
) -> Option<OrganizeItem> {
    let sources: Vec<PathBuf> = item.files.iter().map(PathBuf::from).collect();
    // A licence is never read, moved or trashed: its game stays with it.
    if !licences_in(root, &item.files).is_empty() {
        return None;
    }
    let mut fps = Vec::with_capacity(sources.len());
    for s in &item.files {
        fps.push(SourceFp::of(&join(root, s))?);
    }
    let is_dir = join(root, item.files.first()?).is_dir();
    let kind = match (is_dir, sources.len()) {
        (true, _) => ItemKind::Folder,
        (false, 1) => ItemKind::File,
        _ => ItemKind::Set,
    };
    Some(OrganizeItem {
        size: fps.iter().map(|f| f.size).sum(),
        fps,
        system_id: Some(item.system_id.clone()),
        action: OrganizeAction::SetAside {
            keeper: PathBuf::from(&item.kept),
            relation: Relation::Version,
            reason: match (&item.version, version_in_name(stem(&item.kept))) {
                (Some(other), Some(kept)) => KeepReason::Revision {
                    kept,
                    other: other.clone(),
                },
                _ => KeepReason::InLibrary,
            },
            dest: PathBuf::from(quarantine).join(sources.first()?),
        },
        sources,
        ..OrganizeItem::new(id, kind)
    })
}
