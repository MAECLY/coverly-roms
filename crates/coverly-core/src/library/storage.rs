//! «Almacenamiento» (storage spec): what fills each location's disk, the
//! games with their sizes, the main location, one rule per system and
//! removing a location. Reads the database only; the disks are asked for
//! their size, never listed.

use std::collections::{BTreeMap, HashMap};

use rusqlite::params;
use serde::Serialize;

use super::roots::same_disk;
use super::sizes::{part_row, Part, PartSize};
use super::snapshot::GameKind;
use super::{location_label, LibraryDb, LibraryDbError, RootState, RootStatus};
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
        for root in &roots {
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
                label: location_label(root),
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
}
