//! What the user removed on the console (devices spec V29): it is not copied
//! again until they say so, whatever else asks for it. It rests on two
//! complete reads of a card that nobody had to be asked about, not on who
//! put the game there.

use std::collections::HashMap;

use rusqlite::{params, Connection, Transaction};

use super::DeviceError;

/// The games `gone` (of `device_games`) were there and are not now. Another
/// version, or a copy that was cut, may have been removed to make room for
/// the good one.
pub(super) fn hold(
    tx: &Transaction<'_>,
    storage: &str,
    gone: &[String],
    now: i64,
) -> Result<(), DeviceError> {
    let mut query = tx.prepare_cached(
        "INSERT OR IGNORE INTO device_held (storage_id, game_id, since)
         SELECT ?1, game_id, ?3 FROM device_games WHERE id = ?2 AND game_id IS NOT NULL
           AND relation = 'same' AND COALESCE(whole, '') NOT IN ('no-device', 'no-both')",
    )?;
    for id in gone {
        query.execute(params![storage, id, now])?;
    }
    Ok(())
}

/// The ones that are there again, or were only put in another place. Not
/// while the card is known by an answer: it may be another one.
pub(super) fn let_go_of_what_is_there(
    tx: &Transaction<'_>,
    storage: &str,
) -> Result<(), DeviceError> {
    tx.prepare_cached(
        "DELETE FROM device_held WHERE storage_id = ?1
           AND (SELECT before_json IS NULL FROM device_storages WHERE id = ?1)
           AND EXISTS (SELECT 1 FROM device_games g WHERE g.storage_id = ?1
                         AND g.game_id = device_held.game_id AND g.missing_since IS NULL)",
    )?
    .execute([storage])?;
    Ok(())
}

/// The user said something of `game`: it goes, or it does not. Whether it
/// was held.
pub(super) fn let_go(tx: &Transaction<'_>, device: &str, game: &str) -> Result<bool, DeviceError> {
    let n = tx
        .prepare_cached(
            "DELETE FROM device_held WHERE game_id = ?2
           AND storage_id IN (SELECT id FROM device_storages WHERE device_id = ?1)",
        )?
        .execute([device, game])?;
    Ok(n > 0)
}

/// What is held of `device`, and since when.
pub(super) fn held_of(
    conn: &Connection,
    device: &str,
) -> Result<HashMap<String, i64>, DeviceError> {
    let rows = held_rows(conn, device)?.into_iter();
    Ok(rows.map(|(_, game, since)| (game, since)).collect())
}

/// The rows of `device`, each with its storage.
pub(super) fn held_rows(
    conn: &Connection,
    device: &str,
) -> Result<Vec<(String, String, i64)>, DeviceError> {
    let mut query = conn.prepare_cached(
        "SELECT h.storage_id, h.game_id, h.since FROM device_held h
           JOIN device_storages s ON s.id = h.storage_id WHERE s.device_id = ?1",
    )?;
    let rows = query.query_map([device], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
