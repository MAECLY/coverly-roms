//! What a console did with the games that Coverly left on its card (devices
//! spec V13, §9.2). Only bytes that were read say it: never a date.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection};

use super::bring::is_left_as_save;
use super::evidence::{Evidence, FileEvidence, PREFIX};
use super::gather::is_learned;
use super::view::{DeviceRow, Status};
use super::DeviceError;
use crate::systems::{System, SystemDb};
use crate::write::name_key;

/// What is known of the bytes of a file.
#[derive(Default)]
struct Known {
    size: u64,
    read: bool,
    /// Of all of them.
    sum: Option<u32>,
    /// Of its first [`PREFIX`].
    start: Option<u32>,
    /// What an archive says of the only file in it.
    listed: Option<(u32, u64)>,
}

impl Known {
    fn of(size: i64, json: Option<&str>) -> Known {
        let size = u64::try_from(size).unwrap_or(0);
        let evidence: Option<FileEvidence> = json.and_then(|j| serde_json::from_str(j).ok());
        let mut out = Known {
            size,
            read: evidence.as_ref().is_some_and(FileEvidence::is_read),
            ..Known::default()
        };
        for e in evidence.into_iter().flat_map(|e| e.items) {
            match e {
                Evidence::Full { crc32, .. } => out.sum = Some(crc32),
                Evidence::Prefix { crc32 } => out.start = Some(crc32),
                Evidence::Listed { crc32, size } => out.listed = Some((crc32, size)),
                _ => {}
            }
        }
        if size <= PREFIX as u64 {
            out.sum = out.sum.or(out.start);
        }
        out
    }

    /// Whether they are the ones of `left`, if it can be told.
    fn is(&self, left: &Left) -> Option<bool> {
        if self.size != left.size {
            return Some(false);
        }
        self.sum.zip(left.sum).map(|(now, then)| now == then)
    }
}

/// A file that Coverly left, and read back from the card.
struct Left {
    /// From the folder of its game, or its name alone.
    name: String,
    size: u64,
    sum: Option<u32>,
    now: Known,
}

/// From the folder `game`, or the name alone of a file that is a game.
fn inner<'a>(rel: &'a str, game: &str) -> &'a str {
    (rel.strip_prefix(game).and_then(|r| r.strip_prefix('/')))
        .unwrap_or_else(|| rel.rsplit('/').next().unwrap_or(rel))
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// Says which of `rows` the console changed, and which ones the library had.
pub(super) fn tell_what_was_left(
    conn: &Connection,
    device: &str,
    rows: &mut [DeviceRow],
) -> Result<(), DeviceError> {
    let systems = SystemDb::builtin();
    if rows.iter().any(|r| r.status == Status::Unsure) {
        let touched = touched(conn, device)?;
        for r in rows.iter_mut().filter(|r| r.status == Status::Unsure) {
            let Some((there, own)) = r.device.as_ref().zip(r.library.as_ref()) else {
                continue;
            };
            if !touched.contains(&there.id) {
                continue;
            }
            let there = (&*there.id, &*there.rel_path);
            let own = Some((&*own.id, &*own.rel_path));
            let (changed, both) = changes(conn, systems.get(&r.system_id), there, own)?;
            if changed {
                (r.status, r.told) = (Status::Changed, Status::Changed);
                r.changed_both = both;
            }
        }
    }
    if rows.iter().any(|r| r.status == Status::OnlyDevice) {
        let gone = gone_from_library(conn, device)?;
        for r in rows
            .iter_mut()
            .filter(|r| r.status == Status::OnlyDevice && r.library.is_none())
        {
            let Some(there) = r.device.as_ref().filter(|d| gone.contains(&d.id)) else {
                continue;
            };
            let there = (&*there.id, &*there.rel_path);
            r.was_in_library = !changes(conn, systems.get(&r.system_id), there, None)?.0;
        }
    }
    Ok(())
}

/// The games with a file that is not as it was left, by its date or its size:
/// the only ones to look at.
///
/// `CROSS JOIN` keeps the order, as in [`super::view::left_there`].
fn touched(conn: &Connection, device: &str) -> Result<HashSet<String>, DeviceError> {
    let mut query = conn.prepare_cached(
        "SELECT DISTINCT g.id FROM device_storages s
           CROSS JOIN device_games g ON g.storage_id = s.id AND g.missing_since IS NULL
           CROSS JOIN device_files f ON f.device_game_id = g.id
           CROSS JOIN device_left l ON l.storage_id = g.storage_id AND l.rel_path = f.rel_path
         WHERE s.device_id = ?1 AND l.part = 'rom' AND l.verified = 1
           AND (f.size <> l.size OR f.mtime_ns <> l.mtime_ns)",
    )?;
    let ids = query.query_map([device], |r| r.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

/// The games of the card whose own one the library has no more.
fn gone_from_library(conn: &Connection, device: &str) -> Result<HashSet<String>, DeviceError> {
    let mut query = conn.prepare_cached(
        "SELECT g.id FROM device_storages s
           CROSS JOIN device_games g ON g.storage_id = s.id AND g.missing_since IS NULL
           CROSS JOIN device_files f ON f.device_game_id = g.id
           CROSS JOIN device_left l ON l.storage_id = g.storage_id AND l.rel_path = f.rel_path
         WHERE s.device_id = ?1 AND l.part = 'rom' AND l.verified = 1
         GROUP BY g.id
         HAVING NOT EXISTS (SELECT 1 FROM games own
                            WHERE own.id = l.game_id AND own.missing_since IS NULL)",
    )?;
    let ids = query.query_map([device], |r| r.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

/// Whether a file of the game `there` is not the one that was left, and if so
/// whether the one of `own` is not either.
fn changes(
    conn: &Connection,
    system: Option<&System>,
    (there, there_rel): (&str, &str),
    own: Option<(&str, &str)>,
) -> Result<(bool, bool), DeviceError> {
    let left: Vec<Left> = conn
        .prepare_cached(
            "SELECT f.rel_path, l.size, l.crc32, f.size, f.evidence_json
             FROM device_games g
               CROSS JOIN device_files f ON f.device_game_id = g.id
               CROSS JOIN device_left l ON l.storage_id = g.storage_id AND l.rel_path = f.rel_path
             WHERE g.id = ?1 AND l.part = 'rom' AND l.verified = 1",
        )?
        .query_map([there], |r| {
            let (rel, sum): (String, String) = (r.get(0)?, r.get(2)?);
            let json: Option<String> = r.get(4)?;
            Ok(Left {
                name: inner(&rel, there_rel).to_string(),
                size: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                sum: u32::from_str_radix(&sum, 16).ok(),
                now: Known::of(r.get(3)?, json.as_deref()),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    // Playing is not changing the game.
    let of_game = |l: &&Left| is_learned(&l.name) && !is_left_as_save(system, &l.name);
    let left: Vec<&Left> = left.iter().filter(of_game).collect();
    let own = match own {
        Some(own) => files_of(conn, own)?,
        None => HashMap::new(),
    };
    let (mut changed, mut both) = (false, false);
    for l in &left {
        let (library, other_container) = match own.get(&name_key(&l.name)) {
            Some(known) => (Some(known), false),
            // It went out of its archive.
            None if left.len() == 1 && own.len() == 1 => {
                let of = own.iter().next();
                let is_it = |(name, _): &(&String, _)| stem(name) == stem(&name_key(&l.name));
                (of.filter(is_it).map(|(_, known)| known), true)
            }
            None => (None, false),
        };
        let as_left = match (library, other_container) {
            (None, _) => None,
            (Some(own), false) => own.is(l),
            (Some(own), true) => {
                (own.listed.zip(l.sum)).map(|((sum, size), then)| (sum, size) == (then, l.size))
            }
        };
        both |= as_left == Some(false);
        changed |= l.now.read
            && match l.now.is(l) {
                Some(is) => !is,
                // Their starts, when the library's is the one that was left.
                None => {
                    let start = library.filter(|_| !other_container).and_then(|o| o.start);
                    as_left == Some(true)
                        && start.zip(l.now.start).is_some_and(|(own, now)| own != now)
                }
            };
    }
    Ok((changed, changed && both))
}

/// The files of a game of the library, by their name in it.
fn files_of(
    conn: &Connection,
    (id, game_rel): (&str, &str),
) -> Result<HashMap<String, Known>, DeviceError> {
    let mut query = conn.prepare_cached(
        "SELECT f.rel_path, f.size, e.evidence_json, f.crc32
         FROM files f LEFT JOIN file_evidence e ON e.root_id = f.root_id
           AND e.rel_path = f.rel_path AND e.size = f.size AND e.mtime_ns = f.mtime_ns
         WHERE f.game_id = ?1 AND f.missing_since IS NULL AND f.role IN ('rom', 'disc-member')",
    )?;
    let files = query.query_map(params![id], |r| {
        let (rel, json): (String, Option<String>) = (r.get(0)?, r.get(2)?);
        let mut known = Known::of(r.get(1)?, json.as_deref());
        // «Comprobar la biblioteca» read it whole.
        let checked: Option<String> = r.get(3)?;
        known.sum = (known.sum).or(checked.and_then(|c| u32::from_str_radix(&c, 16).ok()));
        Ok((name_key(inner(&rel, game_rel)), known))
    })?;
    Ok(files.collect::<rusqlite::Result<_>>()?)
}
