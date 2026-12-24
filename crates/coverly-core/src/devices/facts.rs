//! What a stored verdict was made from (devices spec V13). A row says what
//! two games are only while both are as they were when they were compared.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hasher};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row};

use super::DeviceError;

/// A number for each game of a storage and of the library's games of the
/// same systems. It changes with anything the comparison looks at: names,
/// files, sizes, dates and what is known of their content.
pub(super) struct Facts {
    device: HashMap<String, u64>,
    library: HashMap<String, u64>,
}

impl Facts {
    /// Both sides are to be read in the same transaction as what is
    /// compared, or shown, with them.
    pub fn of(conn: &Connection, storage_id: &str) -> Result<Facts, DeviceError> {
        let mut device = HashMap::new();
        add(
            conn,
            "SELECT id, system_id, title, rel_path, kind, odd_sheet FROM device_games
             WHERE storage_id = ?1 AND missing_since IS NULL",
            storage_id,
            &mut device,
        )?;
        add(
            conn,
            "SELECT f.device_game_id, f.rel_path, f.role, f.size, f.mtime_ns, f.evidence_json
             FROM device_files f JOIN device_games g ON g.id = f.device_game_id
             WHERE g.storage_id = ?1 AND g.missing_since IS NULL",
            storage_id,
            &mut device,
        )?;
        let mut library = HashMap::new();
        add(
            conn,
            "SELECT id, system_id, title, rel_path, kind FROM games
             WHERE missing_since IS NULL AND system_id IN
               (SELECT system_id FROM device_games WHERE storage_id = ?1 AND missing_since IS NULL)",
            storage_id,
            &mut library,
        )?;
        add(
            conn,
            "SELECT f.game_id, f.rel_path, f.role, f.size, f.mtime_ns, f.crc32, e.evidence_json
             FROM files f JOIN games g ON g.id = f.game_id
             LEFT JOIN file_evidence e ON e.root_id = f.root_id AND e.rel_path = f.rel_path
               AND e.size = f.size AND e.mtime_ns = f.mtime_ns
             WHERE f.missing_since IS NULL AND g.missing_since IS NULL AND g.system_id IN
               (SELECT system_id FROM device_games WHERE storage_id = ?1 AND missing_since IS NULL)",
            storage_id,
            &mut library,
        )?;
        Ok(Facts { device, library })
    }

    /// Of a game of the device and the one of the library it is beside.
    pub fn of_pair(&self, device: &str, library: Option<&str>) -> i64 {
        let mut hash = DefaultHasher::new();
        hash.write_u64(self.device.get(device).copied().unwrap_or_default());
        let other = library.and_then(|id| self.library.get(id)).copied();
        hash.write_u64(other.unwrap_or_default());
        hash.finish().cast_signed()
    }

    /// Of all of them: another game may be the pair of one that did not
    /// change.
    pub fn of_all(&self) -> i64 {
        let sum = |games: &HashMap<String, u64>| {
            (games.values()).fold(0u64, |sum, game| sum.wrapping_add(*game))
        };
        let mut hash = DefaultHasher::new();
        hash.write_u64(sum(&self.device));
        hash.write_u64(sum(&self.library));
        hash.finish().cast_signed()
    }
}

/// Adds the rows of `sql` to the game their first column says. The order
/// they come in does not count.
fn add(
    conn: &Connection,
    sql: &str,
    storage_id: &str,
    games: &mut HashMap<String, u64>,
) -> Result<(), DeviceError> {
    let mut query = conn.prepare_cached(sql)?;
    let columns = query.column_count();
    let mut rows = query.query([storage_id])?;
    while let Some(row) = rows.next()? {
        let hash = row_hash(row, columns)?;
        let id = row.get_ref(0)?.as_str().unwrap_or_default();
        match games.get_mut(id) {
            Some(sum) => *sum = sum.wrapping_add(hash),
            None => {
                games.insert(id.to_string(), hash);
            }
        }
    }
    Ok(())
}

fn row_hash(row: &Row, columns: usize) -> rusqlite::Result<u64> {
    let mut hash = DefaultHasher::new();
    for i in 0..columns {
        match row.get_ref(i)? {
            ValueRef::Null => hash.write_u8(0),
            ValueRef::Integer(n) => {
                hash.write_u8(1);
                hash.write_i64(n);
            }
            ValueRef::Real(n) => {
                hash.write_u8(2);
                hash.write_u64(n.to_bits());
            }
            ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
                hash.write_u8(3);
                hash.write_usize(bytes.len());
                hash.write(bytes);
            }
        }
    }
    Ok(hash.finish())
}
