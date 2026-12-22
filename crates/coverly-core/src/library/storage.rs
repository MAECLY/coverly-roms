//! «Almacenamiento» (storage spec): what fills each location's disk, the
//! games with their sizes, the main location, one rule per system and
//! removing a location. Reads the database only; the disks are asked for
//! their size, never listed.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use super::roots::same_disk;
use super::sizes::{part_row, Part, PartSize};
use super::snapshot::GameKind;
use super::{location_names, LibraryDb, LibraryDbError, RootState, RootStatus};
use crate::systems::SystemDb;
use crate::volumes::{DiskSpace, VolumeResolver};

/// Disk figures are written again when they changed or after this long.
const DISK_REFRESH_SECS: i64 = 60;

/// One location and what fills its disk (S5–S7).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LocationStorage {
    pub root: RootStatus,
    pub label: String,
    pub games: u64,
    /// What its games take, each byte once.
    pub games_bytes: u64,
    /// What else is on the disk; `None` before the disk was ever seen.
    pub other_bytes: Option<u64>,
    /// The disk now, or as it was last seen.
    pub disk: Option<DiskSpace>,
    pub disk_seen_at: Option<i64>,
    /// The other locations of the same disk (from before S22).
    pub shares_disk_with: Vec<String>,
    /// Its games' parts, each byte once.
    pub parts: Vec<PartSize>,
    /// Games no scan has split into parts yet.
    pub unmeasured: u64,
    /// Connected, and its folder takes files.
    pub writable: bool,
}

/// One game and what it takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GameStorage {
    pub id: String,
    pub title: String,
    pub system_id: String,
    pub root_id: String,
    pub rel_path: String,
    pub kind: GameKind,
    /// Its whole size, shared bytes included.
    pub bytes: u64,
    pub parts: Vec<PartSize>,
    /// Whether a scan split it into parts.
    pub measured: bool,
}

/// One system of one location.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SystemStorage {
    pub system_id: String,
    pub root_id: String,
    pub games: u64,
    pub bytes: u64,
    pub parts: Vec<PartSize>,
}

/// A disk with more than one location, not dismissed yet (S23).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiskNotice {
    pub volume_id: String,
    /// Main first.
    pub roots: Vec<String>,
}

/// The whole screen.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct StorageView {
    pub locations: Vec<LocationStorage>,
    /// Present games, by location and path.
    pub games: Vec<GameStorage>,
    pub systems: Vec<SystemStorage>,
    pub notices: Vec<DiskNotice>,
}

/// Where new games of a system go (S25).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocationRule {
    pub system_id: String,
    pub root_id: String,
}

/// Games of a system with a rule that are in another location.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Misplaced {
    pub system_id: String,
    pub to: String,
    pub games: Vec<String>,
}

/// A removed location: what the library forgot and the backup made first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Removed {
    pub games: u64,
    pub backup: Option<String>,
}

/// A file a scan did not find, or found with other bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProblemFile {
    pub game_id: String,
    pub title: String,
    pub rel_path: String,
    pub size: u64,
    /// The scan that saw it.
    pub since: i64,
}

/// What verifying a location found (S27).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Problems {
    pub missing: Vec<ProblemFile>,
    pub changed: Vec<ProblemFile>,
}

impl Problems {
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.changed.is_empty()
    }
}

#[derive(Default)]
struct Totals {
    games: u64,
    bytes: u64,
    unmeasured: u64,
    parts: BTreeMap<Part, PartSize>,
}

impl Totals {
    fn add(&mut self, game: &GameStorage) {
        self.games += 1;
        if !game.measured {
            self.unmeasured += 1;
            self.bytes += game.bytes;
            return;
        }
        for p in &game.parts {
            let own = p.bytes.saturating_sub(p.shared);
            self.bytes += own;
            let sum = self.parts.entry(p.part).or_insert(PartSize {
                part: p.part,
                bytes: 0,
                files: 0,
                shared: 0,
            });
            sum.bytes += own;
            sum.files += p.files;
        }
    }
}

fn notice_key(volume_id: &str) -> String {
    format!("disk_notice:{volume_id}")
}

fn on_one_disk(a: &RootStatus, b: &RootStatus) -> bool {
    same_disk((&a.volume_id, a.weak), (&b.volume_id, b.weak))
}

/// Whether `root` is connected and its folder takes files.
pub fn location_writable(root: &RootStatus) -> bool {
    root.state == RootState::Online
        && root
            .path
            .as_deref()
            .is_some_and(crate::organize::plan::dir_writable)
}

impl LibraryDb {
    /// Keeps the size of each connected location's disk, so the screen can
    /// still show it once the disk is gone (S7).
    pub(super) fn record_disks(
        &mut self,
        roots: &[RootStatus],
        r: &dyn VolumeResolver,
    ) -> Result<(), LibraryDbError> {
        let now = crate::time::now_unix();
        for root in roots {
            let (RootState::Online, Some(path)) = (root.state, root.path.as_deref()) else {
                continue;
            };
            let Some(space) = r.space(path) else {
                continue;
            };
            self.conn.execute(
                "UPDATE roots SET disk_total = ?2, disk_free = ?3, disk_seen_at = ?4 WHERE id = ?1
                 AND (disk_total IS NOT ?2 OR disk_free IS NOT ?3 OR disk_seen_at IS NULL OR disk_seen_at < ?4 - ?5)",
                params![
                    root.id,
                    i64::try_from(space.total).unwrap_or(i64::MAX),
                    i64::try_from(space.free).unwrap_or(i64::MAX),
                    now,
                    DISK_REFRESH_SECS
                ],
            )?;
        }
        Ok(())
    }

    fn storage_games(&self) -> Result<Vec<GameStorage>, LibraryDbError> {
        let mut parts: HashMap<String, Vec<PartSize>> = HashMap::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT game_id, part, bytes, files, shared FROM game_parts")?;
            let mut read = part_row(1);
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                if let Some(part) = read(row)? {
                    parts.entry(row.get(0)?).or_default().push(part);
                }
            }
        }
        // Read before this version, or added without a measured scan.
        let mut sums: HashMap<String, u64> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT game_id, SUM(size) FROM files WHERE missing_since IS NULL
                   AND NOT EXISTS (SELECT 1 FROM game_parts p WHERE p.game_id = files.game_id)
                 GROUP BY game_id",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                sums.insert(row.get(0)?, row.get::<_, i64>(1)?.max(0) as u64);
            }
        }
        let mut stmt = self.conn.prepare(
            "SELECT g.id, g.title, g.system_id, g.root_id, g.rel_path, g.kind
             FROM games g JOIN roots r ON r.id = g.root_id
             WHERE g.missing_since IS NULL ORDER BY r.position, g.rel_path",
        )?;
        let games = stmt
            .query_map([], |r| {
                let id: String = r.get(0)?;
                let mut own = parts.remove(&id).unwrap_or_default();
                own.sort_by_key(|p| p.part);
                let measured = !own.is_empty();
                let bytes = if measured {
                    own.iter().map(|p| p.bytes).sum()
                } else {
                    sums.get(&id).copied().unwrap_or(0)
                };
                Ok(GameStorage {
                    id,
                    title: r.get(1)?,
                    system_id: r.get(2)?,
                    root_id: r.get(3)?,
                    rel_path: r.get(4)?,
                    kind: GameKind::parse(&r.get::<_, String>(5)?),
                    bytes,
                    parts: own,
                    measured,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(games)
    }

    fn last_disks(&self) -> Result<HashMap<String, (DiskSpace, i64)>, LibraryDbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, disk_total, disk_free, disk_seen_at FROM roots
             WHERE disk_total IS NOT NULL AND disk_free IS NOT NULL AND disk_seen_at IS NOT NULL",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let space = DiskSpace {
                    total: r.get::<_, i64>(1)?.max(0) as u64,
                    free: r.get::<_, i64>(2)?.max(0) as u64,
                };
                Ok((r.get(0)?, (space, r.get(3)?)))
            })?
            .collect::<rusqlite::Result<HashMap<_, _>>>()?;
        Ok(rows)
    }

    /// What «Almacenamiento» shows: every location, connected or not, with
    /// its disk and its games.
    pub fn storage_view(&mut self, r: &dyn VolumeResolver) -> Result<StorageView, LibraryDbError> {
        let roots = self.refresh_roots(r)?;
        let games = self.storage_games()?;
        let disks = self.last_disks()?;
        let mut by_root: HashMap<&str, Totals> = HashMap::new();
        let mut by_system: BTreeMap<(&str, &str), Totals> = BTreeMap::new();
        for game in &games {
            by_root.entry(&game.root_id).or_default().add(game);
            by_system
                .entry((&game.system_id, &game.root_id))
                .or_default()
                .add(game);
        }
        let systems = by_system
            .into_iter()
            .map(|((system_id, root_id), t)| SystemStorage {
                system_id: system_id.to_string(),
                root_id: root_id.to_string(),
                games: t.games,
                bytes: t.bytes,
                parts: t.parts.into_values().collect(),
            })
            .collect();
        let bytes_of = |id: &str| by_root.get(id).map_or(0, |t| t.bytes);
        let mut locations = Vec::with_capacity(roots.len());
        for (root, label) in roots.iter().zip(location_names(&roots)) {
            let neighbours: Vec<&RootStatus> = roots
                .iter()
                .filter(|o| o.id != root.id && on_one_disk(o, root))
                .collect();
            // Another location of this disk is its games, not other files.
            let on_disk: u64 = bytes_of(&root.id)
                + neighbours
                    .iter()
                    .filter(|o| o.state == root.state)
                    .map(|o| bytes_of(&o.id))
                    .sum::<u64>();
            let disk = disks.get(&root.id);
            let empty = Totals::default();
            let totals = by_root.get(root.id.as_str()).unwrap_or(&empty);
            locations.push(LocationStorage {
                label,
                games: totals.games,
                games_bytes: totals.bytes,
                other_bytes: disk
                    .map(|(d, _)| d.total.saturating_sub(d.free).saturating_sub(on_disk)),
                disk: disk.map(|(d, _)| *d),
                disk_seen_at: disk.map(|(_, at)| *at),
                shares_disk_with: neighbours.iter().map(|o| o.id.clone()).collect(),
                parts: totals.parts.values().copied().collect(),
                unmeasured: totals.unmeasured,
                writable: location_writable(root),
                root: root.clone(),
            });
        }
        let mut notices: Vec<DiskNotice> = Vec::new();
        for root in &roots {
            if notices
                .iter()
                .any(|n| n.volume_id == root.volume_id && !root.weak)
            {
                continue;
            }
            let here: Vec<String> = roots
                .iter()
                .filter(|o| on_one_disk(o, root))
                .map(|o| o.id.clone())
                .collect();
            if here.len() > 1 && self.meta(&notice_key(&root.volume_id))?.is_none() {
                notices.push(DiskNotice {
                    volume_id: root.volume_id.clone(),
                    roots: here,
                });
            }
        }
        Ok(StorageView {
            locations,
            games,
            systems,
            notices,
        })
    }

    /// The notice about two locations on disk `volume_id` is not shown
    /// again (S23).
    pub fn dismiss_disk_notice(&mut self, volume_id: &str) -> Result<(), LibraryDbError> {
        self.set_meta(&notice_key(volume_id), "dismissed")
    }

    fn root_exists(&self, id: &str) -> Result<(), LibraryDbError> {
        self.conn
            .query_row("SELECT 1 FROM roots WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .ok_or(LibraryDbError::NotFound)
    }

    /// Makes `id` the main location, where new games go without a rule
    /// (S24): it becomes the first one and the others keep their order.
    pub fn set_main(&mut self, id: &str) -> Result<(), LibraryDbError> {
        self.root_exists(id)?;
        self.backup_daily()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut ids: Vec<String> = tx
            .prepare("SELECT id FROM roots ORDER BY position")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        ids.sort_by_key(|other| other != id);
        // Positions are unique: all of them move out of the way first.
        let above: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position), 0) + 1 FROM roots",
            [],
            |r| r.get(0),
        )?;
        tx.execute("UPDATE roots SET position = position + ?1", [above])?;
        for (i, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE roots SET position = ?2 WHERE id = ?1",
                params![id, i as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The rules, by system.
    pub fn rules(&self) -> Result<Vec<LocationRule>, LibraryDbError> {
        let mut stmt = self
            .conn
            .prepare("SELECT system_id, root_id FROM location_rules ORDER BY system_id")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(LocationRule {
                    system_id: r.get(0)?,
                    root_id: r.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// New games of `system` go to location `root_id`. Games already in
    /// the library stay where they are (S25).
    pub fn set_rule(&mut self, system: &str, root_id: &str) -> Result<(), LibraryDbError> {
        self.root_exists(root_id)?;
        if SystemDb::builtin().get(system).is_none() {
            return Err(LibraryDbError::NotFound);
        }
        self.backup_daily()?;
        self.conn.execute(
            "INSERT INTO location_rules (system_id, root_id) VALUES (?1, ?2)
             ON CONFLICT (system_id) DO UPDATE SET root_id = excluded.root_id",
            [system, root_id],
        )?;
        Ok(())
    }

    /// `system` goes to the main location again.
    pub fn clear_rule(&mut self, system: &str) -> Result<(), LibraryDbError> {
        self.conn
            .execute("DELETE FROM location_rules WHERE system_id = ?1", [system])?;
        Ok(())
    }

    /// Where new games of `system` go: its rule, else the main location;
    /// `None` for a library without locations.
    pub fn target_for(&self, system: &str) -> Result<Option<String>, LibraryDbError> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM roots
                 ORDER BY id = (SELECT root_id FROM location_rules WHERE system_id = ?1) DESC, position
                 LIMIT 1",
                [system],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// The present games each rule would put in another location.
    pub fn misplaced(&self) -> Result<Vec<Misplaced>, LibraryDbError> {
        let mut stmt = self.conn.prepare(
            "SELECT l.system_id, l.root_id, g.id
             FROM location_rules l JOIN games g ON g.system_id = l.system_id AND g.root_id <> l.root_id
             WHERE g.missing_since IS NULL ORDER BY l.system_id, g.root_id, g.rel_path",
        )?;
        let mut rows = stmt.query([])?;
        let mut out: Vec<Misplaced> = Vec::new();
        while let Some(row) = rows.next()? {
            let (system_id, to, game): (String, String, String) =
                (row.get(0)?, row.get(1)?, row.get(2)?);
            match out.last_mut().filter(|m| m.system_id == system_id) {
                Some(m) => m.games.push(game),
                None => out.push(Misplaced {
                    system_id,
                    to,
                    games: vec![game],
                }),
            }
        }
        Ok(out)
    }

    /// Takes location `id` out of the library, connected or not (S26). No
    /// file is touched. With games it needs `forget_games`: what the user
    /// added to them (tags, status, collections, achievements) goes with
    /// them, and a backup is made first.
    pub fn remove_location(
        &mut self,
        id: &str,
        forget_games: bool,
    ) -> Result<Removed, LibraryDbError> {
        let label = self.location_label_of(id)?;
        let in_use = |conn: &rusqlite::Connection| -> Result<bool, LibraryDbError> {
            Ok(conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM imports WHERE (root_id = ?1 OR from_root = ?1)
                   AND status IN ('applying', 'paused'))",
                [id],
                |r| r.get(0),
            )?)
        };
        if in_use(&self.conn)? {
            return Err(LibraryDbError::LocationBusy { label });
        }
        let (games, rows): (i64, i64) = self.conn.query_row(
            "SELECT COALESCE(SUM(missing_since IS NULL), 0), count(*) FROM games WHERE root_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if games > 0 && !forget_games {
            return Err(LibraryDbError::RootHasGames);
        }
        let backup = if rows > 0 {
            Some(self.backup_now()?.name)
        } else {
            self.backup_daily()?.map(|b| b.name)
        };
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // Another process may have started one during the backup.
        if in_use(&tx)? {
            return Err(LibraryDbError::LocationBusy { label });
        }
        tx.execute(
            "UPDATE games SET demo_of = NULL
             WHERE demo_of IN (SELECT id FROM games WHERE root_id = ?1)",
            [id],
        )?;
        tx.execute("DELETE FROM roots WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(Removed {
            games: games.max(0) as u64,
            backup,
        })
    }

    /// The files of location `id` that the last scan did not find, and the
    /// ones it found changed since their game's content was last checked. A
    /// game a move parked aside (S18) has no place there to miss.
    pub fn location_problems(&self, id: &str) -> Result<Problems, LibraryDbError> {
        self.root_exists(id)?;
        let read = |filter: &str, since: &str| -> Result<Vec<ProblemFile>, LibraryDbError> {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT g.id, g.title, f.rel_path, f.size, f.{since}
                 FROM files f JOIN games g ON g.id = f.game_id
                 LEFT JOIN game_integrity i ON i.game_id = g.id
                 WHERE f.root_id = ?1 AND {filter} ORDER BY f.rel_path"
            ))?;
            let rows = stmt
                .query_map([id], |r| {
                    Ok(ProblemFile {
                        game_id: r.get(0)?,
                        title: r.get(1)?,
                        rel_path: r.get(2)?,
                        size: r.get::<_, i64>(3)?.max(0) as u64,
                        since: r.get(4)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        };
        Ok(Problems {
            missing: read(
                "f.missing_since IS NOT NULL AND f.rel_path NOT LIKE '.coverly-replaced/%'",
                "missing_since",
            )?,
            changed: read(
                "f.missing_since IS NULL AND f.changed_at IS NOT NULL
                 AND (i.checked_at IS NULL OR f.changed_at > i.checked_at)",
                "changed_at",
            )?,
        })
    }
}
