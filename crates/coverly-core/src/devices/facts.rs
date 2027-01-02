//! What a stored verdict was made from (devices spec V13). A row says what
//! two games are only while both are as they were when they were compared.

use std::collections::{HashMap, HashSet};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row};

use super::DeviceError;

/// A row the facts are made from, for who needs the same rows for something
/// else: thousands of them are read once.
pub(super) enum Seen<'a, 'b> {
    /// `id, system_id, title, rel_path, kind, odd_sheet, game_id, relation,
    /// proof, whole, by_user, facts`.
    DeviceGame(&'a Row<'b>),
    /// `device_game_id, rel_path, role, size, mtime_ns, evidence_json`.
    DeviceFile(&'a Row<'b>),
    /// `id, system_id, title, rel_path, kind, root_id`.
    Game(&'a Row<'b>),
    /// `game_id, rel_path, role, size, mtime_ns, evidence_json, crc32`.
    File(&'a Row<'b>),
}

type See<'s> = &'s mut dyn FnMut(Seen) -> rusqlite::Result<()>;

/// A number for each game of the library, with its system: read once for all
/// the devices that are compared with it.
pub(super) struct LibraryFacts(HashMap<String, (String, u64)>);

impl LibraryFacts {
    /// To be read in the same transaction as the devices.
    pub fn of(conn: &Connection, see: See) -> Result<LibraryFacts, DeviceError> {
        let mut games = HashMap::new();
        let mut query = conn.prepare_cached(
            "SELECT id, system_id, title, rel_path, kind, root_id FROM games
             WHERE missing_since IS NULL",
        )?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            games.insert(row.get(0)?, (row.get(1)?, row_hash(row, 5)?));
            see(Seen::Game(row))?;
        }
        let mut query = conn.prepare_cached(
            "SELECT f.game_id, f.rel_path, f.role, f.size, f.mtime_ns, e.evidence_json, f.crc32
             FROM files f LEFT JOIN file_evidence e ON e.root_id = f.root_id
               AND e.rel_path = f.rel_path AND e.size = f.size AND e.mtime_ns = f.mtime_ns
             WHERE f.missing_since IS NULL",
        )?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            if let Some((_, sum)) = games.get_mut(text(row, 0)?) {
                *sum = sum.wrapping_add(row_hash(row, 7)?);
            }
            see(Seen::File(row))?;
        }
        Ok(LibraryFacts(games))
    }
}

/// A number for each game of a storage, beside the ones of the library. It
/// changes with anything the comparison looks at: names, files, sizes, dates
/// and what is known of their content.
pub(super) struct Facts<'l> {
    device: HashMap<String, u64>,
    library: &'l LibraryFacts,
    /// The other systems are not compared.
    systems: HashSet<String>,
    all: i64,
}

impl Facts<'_> {
    /// Both sides are to be read in the same transaction as what is
    /// compared, or shown, with them.
    pub fn of<'l>(
        conn: &Connection,
        storage_id: &str,
        library: &'l LibraryFacts,
        see: See,
    ) -> Result<Facts<'l>, DeviceError> {
        let mut device = HashMap::new();
        let mut systems: HashSet<String> = HashSet::new();
        let mut query = conn.prepare_cached(
            "SELECT id, system_id, title, rel_path, kind, odd_sheet, game_id, relation, proof,
               whole, by_user, facts
             FROM device_games WHERE storage_id = ?1 AND missing_since IS NULL",
        )?;
        let mut rows = query.query([storage_id])?;
        while let Some(row) = rows.next()? {
            let system = text(row, 1)?;
            if !systems.contains(system) {
                systems.insert(system.to_string());
            }
            // What the comparison said is no fact of it.
            device.insert(row.get(0)?, row_hash(row, 6)?);
            see(Seen::DeviceGame(row))?;
        }
        let mut query = conn.prepare_cached(
            "SELECT f.device_game_id, f.rel_path, f.role, f.size, f.mtime_ns, f.evidence_json
             FROM device_files f JOIN device_games g ON g.id = f.device_game_id
             WHERE g.storage_id = ?1 AND g.missing_since IS NULL",
        )?;
        let mut rows = query.query([storage_id])?;
        while let Some(row) = rows.next()? {
            add(&mut device, row, 6)?;
            see(Seen::DeviceFile(row))?;
        }

        let of_device = (device.values()).fold(0u64, |sum, game| sum.wrapping_add(*game));
        let of_library = (library.0.values())
            .filter(|(system, _)| systems.contains(system))
            .fold(0u64, |sum, (_, game)| sum.wrapping_add(*game));
        Ok(Facts {
            device,
            library,
            systems,
            all: both(of_device, of_library),
        })
    }

    /// Of a game of the device and the one of the library it is beside.
    pub fn of_pair(&self, device: &str, library: Option<&str>) -> i64 {
        let other = (library.and_then(|id| self.library.0.get(id)))
            .filter(|(system, _)| self.systems.contains(system))
            .map(|(_, game)| *game);
        both(
            self.device.get(device).copied().unwrap_or_default(),
            other.unwrap_or_default(),
        )
    }

    /// Of all of them: another game may be the pair of one that did not
    /// change.
    pub fn of_all(&self) -> i64 {
        self.all
    }
}

fn both(device: u64, library: u64) -> i64 {
    mixed(mixed(START, device), library).cast_signed()
}

/// Which games they are, in any order.
pub(super) fn stamp<'a>(ids: impl Iterator<Item = &'a str>) -> String {
    let (mut sum, mut n) = (0u64, 0u64);
    for id in ids {
        sum = sum.wrapping_add(mixed_bytes(START, id.as_bytes()));
        n += 1;
    }
    format!("{:016x}", mixed(mixed(START, sum), n))
}

const START: u64 = 0x9E37_79B9_7F4A_7C15;

/// One step of SplitMix64: no change of a bit is lost in the next ones. It
/// is stored, so it is not the hash of the standard library, which may be
/// another in the next version.
fn mixed(sum: u64, next: u64) -> u64 {
    let mut z = (sum ^ next).wrapping_add(START);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn mixed_bytes(mut sum: u64, bytes: &[u8]) -> u64 {
    let (words, rest) = bytes.as_chunks::<8>();
    for word in words {
        sum = mixed(sum, u64::from_le_bytes(*word));
    }
    let mut last = [0; 8];
    last[..rest.len()].copy_from_slice(rest);
    mixed(mixed(sum, u64::from_le_bytes(last)), bytes.len() as u64)
}

fn text<'a>(row: &'a Row, column: usize) -> rusqlite::Result<&'a str> {
    Ok(row.get_ref(column)?.as_str()?)
}

/// Adds a file to its game. The order they come in does not count.
fn add(games: &mut HashMap<String, u64>, row: &Row, columns: usize) -> rusqlite::Result<()> {
    if let Some(sum) = games.get_mut(text(row, 0)?) {
        *sum = sum.wrapping_add(row_hash(row, columns)?);
    }
    Ok(())
}

/// Of the first `columns` of a row.
fn row_hash(row: &Row, columns: usize) -> rusqlite::Result<u64> {
    let mut sum = START;
    for i in 0..columns {
        sum = match row.get_ref(i)? {
            ValueRef::Null => mixed(sum, 1),
            ValueRef::Integer(n) => mixed(mixed(sum, 2), n.cast_unsigned()),
            ValueRef::Real(n) => mixed(mixed(sum, 3), n.to_bits()),
            ValueRef::Text(bytes) | ValueRef::Blob(bytes) => mixed_bytes(mixed(sum, 4), bytes),
        };
    }
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_that_are_alike_are_told_apart() {
        let texts = ["", "a", "a\0", "\0a", "12345678", "12345678\0", "87654321"];
        let mut seen: Vec<u64> = (texts.iter())
            .map(|t| mixed_bytes(START, t.as_bytes()))
            .collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), texts.len());
        assert_ne!(both(1, 2), both(2, 1));
    }
}
