//! Snapshots of the library's roots (library spec D11, D12, §5.5): what a
//! scan found, kept in the database with stable game ids so a root can be
//! browsed while its volume is unplugged, and so later tandas (metadata,
//! collections, saves) can attach to a game that survives a rename.
//!
//! Built from the core scan only ([`crate::scan::LibraryScan`]): nothing is
//! read or hashed for it. Region, version, title ID and content key are
//! optional enrichments callers add when they already know them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{new_id, LibraryDb, LibraryDbError, RootState, RootStatus};
use crate::cache::mtime_ns;
use crate::game_folder::ChildRole;
use crate::profiles::{fit_to_root, Profile};
use crate::scan::{scan_library, LibraryScan, RomEntry, ScanOptions};
use crate::systems::SystemDb;
use crate::volumes::VolumeResolver;

/// What a file is to its game (§5.1 strings).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileRole {
    Rom,
    DiscMember,
    Update,
    Dlc,
    Mod,
    Cheat,
    Extra,
    Licence,
}

impl FileRole {
    pub fn as_str(self) -> &'static str {
        match self {
            FileRole::Rom => "rom",
            FileRole::DiscMember => "disc-member",
            FileRole::Update => "update",
            FileRole::Dlc => "dlc",
            FileRole::Mod => "mod",
            FileRole::Cheat => "cheat",
            FileRole::Extra => "extra",
            FileRole::Licence => "licence",
        }
    }

    fn parse(text: &str) -> FileRole {
        match text {
            "disc-member" => FileRole::DiscMember,
            "update" => FileRole::Update,
            "dlc" => FileRole::Dlc,
            "mod" => FileRole::Mod,
            "cheat" => FileRole::Cheat,
            "extra" => FileRole::Extra,
            "licence" => FileRole::Licence,
            _ => FileRole::Rom,
        }
    }
}

/// What kind of game a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GameKind {
    Base,
    Demo,
    /// A game folder (a folder game, or a base at a game folder's root).
    Folder,
    /// An orphan update or DLC with no base.
    Unknown,
}

impl GameKind {
    pub fn as_str(self) -> &'static str {
        match self {
            GameKind::Base => "base",
            GameKind::Demo => "demo",
            GameKind::Folder => "folder",
            GameKind::Unknown => "unknown",
        }
    }

    fn parse(text: &str) -> GameKind {
        match text {
            "demo" => GameKind::Demo,
            "folder" => GameKind::Folder,
            "unknown" => GameKind::Unknown,
            _ => GameKind::Base,
        }
    }
}

/// One file of a game, relative to its root (`/`-separated).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScannedFile {
    pub rel_path: String,
    pub role: FileRole,
    pub size: u64,
    pub mtime_ns: i64,
    pub crc32: Option<String>,
    pub version: Option<String>,
}

/// One game of a root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScannedGame {
    pub system_id: String,
    pub title: String,
    /// The primary file (the folder for a folder game), relative to the root.
    pub rel_path: String,
    pub kind: GameKind,
    pub region: Option<String>,
    pub version: Option<String>,
    pub title_id: Option<String>,
    /// `crc32:size` when the caller knows it.
    pub content_key: Option<String>,
    pub version_group: Option<String>,
    pub files: Vec<ScannedFile>,
}

impl ScannedGame {
    /// Bytes of every file of the game.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// Every game of one root.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ScannedRoot {
    pub games: Vec<ScannedGame>,
    /// `false` when the scan could not read the root or its ROMs folder:
    /// such a scan is never synced (§5.5).
    pub readable: bool,
    /// Folders the scan could not fully read (a warning on them or on a
    /// file inside), relative to the root and `/`-separated: games under
    /// them are never marked missing (library A.2 D36).
    pub unread: Vec<String>,
}

/// What [`sync`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum SyncOutcome {
    Synced {
        inserted: usize,
        updated: usize,
        missing: usize,
    },
    /// The scan could not read the root: nothing changed.
    Skipped,
}

/// `path` relative to `root`, `/`-separated.
fn rel(path: &Path, root: &Path) -> String {
    let rest = path.strip_prefix(root).unwrap_or(path);
    rest.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn meta_size_mtime(path: &Path) -> (u64, i64) {
    std::fs::metadata(path)
        .map(|m| (m.len(), m.modified().map(mtime_ns).unwrap_or(0)))
        .unwrap_or((0, 0))
}

/// Every regular file below `dir` (metadata only, no symlinks).
fn files_below(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        if name.to_string_lossy().starts_with("._") {
            continue;
        }
        if kind.is_dir() {
            files_below(&entry.path(), out);
        } else if kind.is_file() {
            out.push(entry.path());
        }
    }
}

fn game_of(entry: &RomEntry, system_id: &str, root: &Path) -> ScannedGame {
    let kind = if entry.role.is_some() {
        GameKind::Unknown
    } else if entry.is_demo {
        GameKind::Demo
    } else if entry.is_dir || entry.fixed_counts.is_some() {
        GameKind::Folder
    } else {
        GameKind::Base
    };
    let primary_role = match entry.role {
        Some(ChildRole::Update) => FileRole::Update,
        Some(ChildRole::Dlc) => FileRole::Dlc,
        None => FileRole::Rom,
    };
    let mut files = Vec::new();
    if entry.is_dir {
        let mut inside = Vec::new();
        files_below(&entry.path, &mut inside);
        inside.sort();
        for path in inside {
            let (size, mtime) = meta_size_mtime(&path);
            files.push(ScannedFile {
                rel_path: rel(&path, root),
                role: primary_role,
                size,
                mtime_ns: mtime,
                crc32: None,
                version: None,
            });
        }
    } else {
        let (size, _) = meta_size_mtime(&entry.path);
        files.push(ScannedFile {
            rel_path: rel(&entry.path, root),
            role: primary_role,
            size,
            mtime_ns: mtime_ns(entry.modified),
            crc32: None,
            version: None,
        });
    }
    for companion in &entry.companions {
        let (size, mtime) = meta_size_mtime(companion);
        files.push(ScannedFile {
            rel_path: rel(companion, root),
            role: FileRole::DiscMember,
            size,
            mtime_ns: mtime,
            crc32: None,
            version: None,
        });
    }
    for child in &entry.children {
        files.push(ScannedFile {
            rel_path: rel(&child.path, root),
            role: match child.role {
                ChildRole::Update => FileRole::Update,
                ChildRole::Dlc => FileRole::Dlc,
            },
            size: child.size,
            mtime_ns: mtime_ns(child.modified),
            crc32: None,
            version: None,
        });
    }
    ScannedGame {
        system_id: system_id.to_string(),
        title: entry.title_stem().to_string(),
        rel_path: rel(&entry.path, root),
        kind,
        region: None,
        version: None,
        title_id: None,
        content_key: None,
        version_group: entry.version_group.clone(),
        files,
    }
}

impl ScannedRoot {
    /// The games of a core scan of `root`, whose ROMs folder is
    /// `roms_dir`. Unreadable when the root is not a folder or a warning
    /// is about the ROMs folder itself (not found, or I/O on it).
    pub fn from_scan(scan: &LibraryScan, root: &Path, roms_dir: &Path) -> ScannedRoot {
        let readable =
            root.is_dir() && roms_dir.is_dir() && !scan.warnings.iter().any(|w| w.path == roms_dir);
        let mut games = Vec::new();
        for system in &scan.systems {
            let Some(system_id) = &system.system_id else {
                continue;
            };
            for entry in &system.roms {
                games.push(game_of(entry, system_id, root));
            }
        }
        let mut unread: Vec<String> = scan
            .warnings
            .iter()
            .filter(|w| w.path != roms_dir && w.path.starts_with(roms_dir))
            .map(|w| {
                // A file it could not read protects its folder.
                let folder = if std::fs::symlink_metadata(&w.path).is_ok_and(|m| m.is_file()) {
                    w.path.parent().unwrap_or(&w.path)
                } else {
                    &w.path
                };
                rel(folder, root)
            })
            .filter(|r| !r.is_empty())
            .collect();
        unread.sort();
        unread.dedup();
        ScannedRoot {
            games,
            readable,
            unread,
        }
    }

    /// Whether `rel_path` sits in a folder the scan could not read.
    fn under_unread(&self, rel_path: &str) -> bool {
        self.unread.iter().any(|u| {
            rel_path == u
                || rel_path
                    .strip_prefix(u.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    }

    /// Games per system, largest first (ties by id).
    pub fn systems(&self) -> Vec<(String, usize)> {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for g in &self.games {
            *counts.entry(g.system_id.as_str()).or_default() += 1;
        }
        let mut out: Vec<(String, usize)> = counts
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }
}

/// Scans `root` with the library's layout used flat (a root is the folder
/// that holds the system folders, D8, also when it holds none yet, so an
/// emptied root syncs as empty) and builds its snapshot. Read-only on
/// disk. Used by the CLI and the app.
pub fn scan_root(
    root: &Path,
    layout: &Profile,
    systems: &SystemDb,
    opts: &ScanOptions,
) -> ScannedRoot {
    let mut flat = layout.clone();
    flat.roms_root = String::new();
    let fitted = fit_to_root(&flat, root, systems);
    let scan = scan_library(root, &fitted, systems, opts);
    ScannedRoot::from_scan(&scan, root, &roms_dir(root, &fitted))
}

/// The ROMs folder of `root` for a profile already fitted to it (what a
/// scan with that profile reads).
pub fn roms_dir(root: &Path, fitted: &Profile) -> PathBuf {
    if fitted.roms_root.is_empty() {
        root.to_path_buf()
    } else {
        crate::scan::find_dir_ignoring_case(root, &fitted.roms_root)
            .unwrap_or_else(|| root.join(&fitted.roms_root))
    }
}

struct GameRow {
    id: String,
    rel_path: String,
    system_id: String,
    kind: String,
    title_id: Option<String>,
    content_key: Option<String>,
    missing: bool,
}

/// Writes a scan of root `root_id` (§5.5) in one transaction: games are
/// matched by primary path, then content key, then title ID and kind, so
/// they keep their ids; rows not seen are marked missing, never deleted.
/// Other roots are never touched. `now` is injected for tests.
pub fn sync(
    db: &mut LibraryDb,
    root_id: &str,
    scanned: &ScannedRoot,
    now: i64,
) -> Result<SyncOutcome, LibraryDbError> {
    if !scanned.readable {
        return Ok(SyncOutcome::Skipped);
    }
    let exists: Option<String> = db
        .conn
        .query_row("SELECT id FROM roots WHERE id = ?1", [root_id], |r| {
            r.get(0)
        })
        .optional()?;
    if exists.is_none() {
        return Err(LibraryDbError::NotFound);
    }
    db.backup_daily()?;
    let tx = db
        .conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let rows: Vec<GameRow> = {
        let mut stmt = tx.prepare(
            "SELECT id, rel_path, system_id, kind, title_id, content_key, missing_since IS NOT NULL
             FROM games WHERE root_id = ?1",
        )?;
        let rows = stmt
            .query_map([root_id], |r| {
                Ok(GameRow {
                    id: r.get(0)?,
                    rel_path: r.get(1)?,
                    system_id: r.get(2)?,
                    kind: r.get(3)?,
                    title_id: r.get(4)?,
                    content_key: r.get(5)?,
                    missing: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    let by_path: HashMap<&str, usize> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r.rel_path.as_str(), i))
        .collect();
    let mut seen: HashSet<usize> = HashSet::new();
    let (mut inserted, mut updated) = (0usize, 0usize);
    let mut seen_files: HashSet<String> = HashSet::new();

    // Pass 1: match every scanned game to a row. The fallbacks look rows
    // up by key (row order kept, so the first free row wins as before)
    // and test «path taken» against a set: linear in rows + games.
    let scanned_paths: HashSet<&str> = scanned.games.iter().map(|g| g.rel_path.as_str()).collect();
    let mut by_content: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut by_title: HashMap<(&str, &str, &str), Vec<usize>> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        if let Some(key) = r.content_key.as_deref() {
            by_content.entry(key).or_default().push(i);
        }
        if let Some(title_id) = r.title_id.as_deref() {
            by_title
                .entry((r.system_id.as_str(), r.kind.as_str(), title_id))
                .or_default()
                .push(i);
        }
    }
    let free = |i: usize, own: &str, seen: &HashSet<usize>| {
        let path = rows[i].rel_path.as_str();
        !seen.contains(&i) && (path == own || !scanned_paths.contains(path))
    };
    let mut matched: Vec<Option<usize>> = Vec::with_capacity(scanned.games.len());
    for game in &scanned.games {
        let hit = by_path
            .get(game.rel_path.as_str())
            .copied()
            .filter(|i| !seen.contains(i));
        let hit = hit.or_else(|| {
            let key = game.content_key.as_deref()?;
            by_content
                .get(key)?
                .iter()
                .copied()
                .find(|&i| free(i, &game.rel_path, &seen))
        });
        let hit = hit.or_else(|| {
            let title_id = game.title_id.as_deref()?;
            by_title
                .get(&(game.system_id.as_str(), game.kind.as_str(), title_id))?
                .iter()
                .copied()
                .find(|&i| free(i, &game.rel_path, &seen))
        });
        if let Some(i) = hit {
            seen.insert(i);
        }
        matched.push(hit);
    }
    // Rows that move to a new path: park them on a unique temporary path
    // so the UNIQUE (root_id, rel_path) constraint never trips mid-sync.
    for (game, hit) in scanned.games.iter().zip(&matched) {
        if let Some(i) = hit {
            if rows[*i].rel_path != game.rel_path {
                tx.execute(
                    "UPDATE games SET rel_path = ?2 WHERE id = ?1",
                    params![rows[*i].id, format!("//moving/{}", rows[*i].id)],
                )?;
            }
        }
    }
    for (game, hit) in scanned.games.iter().zip(&matched) {
        let id = match hit {
            Some(i) => {
                let row = &rows[*i];
                tx.execute(
                    "UPDATE games SET system_id = ?2, title = ?3, rel_path = ?4, kind = ?5,
                        region = COALESCE(?6, region), version = COALESCE(?7, version),
                        title_id = COALESCE(?8, title_id), content_key = COALESCE(?9, content_key),
                        version_group = ?10, last_seen_at = ?11, missing_since = NULL
                     WHERE id = ?1",
                    params![
                        row.id,
                        game.system_id,
                        game.title,
                        game.rel_path,
                        game.kind.as_str(),
                        game.region,
                        game.version,
                        game.title_id,
                        game.content_key,
                        game.version_group,
                        now
                    ],
                )?;
                updated += 1;
                row.id.clone()
            }
            None => {
                let id = new_id();
                tx.execute(
                    "INSERT INTO games (id, root_id, system_id, title, rel_path, kind, region, version,
                        title_id, content_key, version_group, first_seen_at, last_seen_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
                    params![
                        id,
                        root_id,
                        game.system_id,
                        game.title,
                        game.rel_path,
                        game.kind.as_str(),
                        game.region,
                        game.version,
                        game.title_id,
                        game.content_key,
                        game.version_group,
                        now
                    ],
                )?;
                inserted += 1;
                id
            }
        };
        for file in &game.files {
            if !seen_files.insert(file.rel_path.clone()) {
                continue;
            }
            tx.execute(
                "INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, crc32, version, last_seen_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (root_id, rel_path) DO UPDATE SET game_id = excluded.game_id,
                    role = excluded.role, size = excluded.size, mtime_ns = excluded.mtime_ns,
                    crc32 = COALESCE(excluded.crc32, crc32), version = COALESCE(excluded.version, version),
                    last_seen_at = excluded.last_seen_at, missing_since = NULL",
                params![
                    id,
                    root_id,
                    file.rel_path,
                    file.role.as_str(),
                    file.size as i64,
                    file.mtime_ns,
                    file.crc32,
                    file.version,
                    now
                ],
            )?;
        }
    }
    let mut missing = 0usize;
    for (i, row) in rows.iter().enumerate() {
        if seen.contains(&i) || row.missing || scanned.under_unread(&row.rel_path) {
            continue;
        }
        tx.execute(
            "UPDATE games SET missing_since = ?2 WHERE id = ?1",
            params![row.id, now],
        )?;
        missing += 1;
    }
    {
        let mut stmt = tx.prepare(
            "SELECT id, rel_path FROM files WHERE root_id = ?1 AND missing_since IS NULL",
        )?;
        let stale: Vec<i64> = stmt
            .query_map([root_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?
            .filter_map(Result::ok)
            .filter(|(_, p)| !seen_files.contains(p) && !scanned.under_unread(p))
            .map(|(id, _)| id)
            .collect();
        for id in stale {
            tx.execute(
                "UPDATE files SET missing_since = ?2 WHERE id = ?1",
                params![id, now],
            )?;
        }
    }
    let (games, bytes): (i64, i64) = tx.query_row(
        "SELECT (SELECT count(*) FROM games WHERE root_id = ?1 AND missing_since IS NULL),
                (SELECT COALESCE(SUM(size), 0) FROM files WHERE root_id = ?1 AND missing_since IS NULL)",
        [root_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    tx.execute(
        "UPDATE roots SET games = ?2, bytes = ?3, last_scan_at = ?4, last_seen_at = ?4 WHERE id = ?1",
        params![root_id, games, bytes, now],
    )?;
    tx.commit()?;
    Ok(SyncOutcome::Synced {
        inserted,
        updated,
        missing,
    })
}

/// The one way a scan reaches the snapshot (library A.2 D36): re-resolves
/// the location after the scan and syncs only when it is still online at
/// the same path, on the same volume, and its folder is still there; else
/// `Skipped`, nothing marked missing. Then records where it was seen.
pub fn sync_checked(
    db: &mut LibraryDb,
    before: &RootStatus,
    scanned: &ScannedRoot,
    r: &dyn VolumeResolver,
    now: i64,
) -> Result<SyncOutcome, LibraryDbError> {
    let Some(path) = before.path.as_deref() else {
        return Ok(SyncOutcome::Skipped);
    };
    let after = db.resolve_root(&before.id, r)?;
    let same_volume = r
        .identity(path)
        .is_some_and(|i| i.id == before.volume_id && i.id == after.volume_id);
    let stable = after.state == RootState::Online
        && after.path.as_deref() == Some(path)
        && same_volume
        && path.is_dir();
    if !stable {
        return Ok(SyncOutcome::Skipped);
    }
    let out = sync(db, &before.id, scanned, now)?;
    if matches!(out, SyncOutcome::Synced { .. }) {
        db.touch_root(&before.id, path, after.label.as_deref())?;
    }
    Ok(out)
}

/// The snapshot of root `root_id`: present games and files only, for the
/// offline view (D20).
pub fn load(db: &LibraryDb, root_id: &str) -> Result<ScannedRoot, LibraryDbError> {
    let mut files: HashMap<String, Vec<ScannedFile>> = HashMap::new();
    {
        let mut stmt = db.conn.prepare(
            "SELECT game_id, rel_path, role, size, mtime_ns, crc32, version FROM files
             WHERE root_id = ?1 AND missing_since IS NULL ORDER BY rel_path",
        )?;
        let rows = stmt.query_map([root_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                ScannedFile {
                    rel_path: r.get(1)?,
                    role: FileRole::parse(&r.get::<_, String>(2)?),
                    size: r.get::<_, i64>(3)?.max(0) as u64,
                    mtime_ns: r.get(4)?,
                    crc32: r.get(5)?,
                    version: r.get(6)?,
                },
            ))
        })?;
        for row in rows {
            let (game, file) = row?;
            files.entry(game).or_default().push(file);
        }
    }
    let mut stmt = db.conn.prepare(
        "SELECT id, system_id, title, rel_path, kind, region, version, title_id, content_key, version_group
         FROM games WHERE root_id = ?1 AND missing_since IS NULL ORDER BY system_id, rel_path",
    )?;
    let games = stmt
        .query_map([root_id], |r| {
            let id: String = r.get(0)?;
            Ok(ScannedGame {
                system_id: r.get(1)?,
                title: r.get(2)?,
                rel_path: r.get(3)?,
                kind: GameKind::parse(&r.get::<_, String>(4)?),
                region: r.get(5)?,
                version: r.get(6)?,
                title_id: r.get(7)?,
                content_key: r.get(8)?,
                version_group: r.get(9)?,
                files: files.remove(&id).unwrap_or_default(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(ScannedRoot {
        games,
        readable: true,
        unread: Vec::new(),
    })
}

/// Present games per system across every root, largest first: the shelf
/// in Inicio.
pub fn systems_across_roots(db: &LibraryDb) -> Result<Vec<(String, u64)>, LibraryDbError> {
    let mut stmt = db.conn.prepare(
        "SELECT system_id, count(*) AS n FROM games WHERE missing_since IS NULL
         GROUP BY system_id ORDER BY n DESC, system_id",
    )?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)?.max(0) as u64)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}
