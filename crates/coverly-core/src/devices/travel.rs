//! The devices in a copy of the library (devices spec V43): what of them
//! goes into the file, and what is believed of a file that anybody may have
//! written. Nothing of a volume, of a disk nor of the computer goes, and the
//! names of the folders that no system claims stay too: they are not games.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{Connection, Transaction, TransactionBehavior};

use super::card_format::CardId;
use super::identity::SAMPLE;
use super::kept::back_to_sure;
use super::{DeviceError, SampleFile};
use crate::library::export::{check_path, ExportError};
use crate::library::roots::is_within;
use crate::library::{is_new_id, validate_name, LibraryDbError};
use crate::volumes::shown_path;

/// The first schema whose devices can be in a copy.
pub(crate) const SINCE: i32 = 14;

/// Every table of the devices, and what was read of the library's files to
/// compare them. One that hangs from another goes before it.
const TABLES: [&str; 14] = [
    "device_files",
    "device_games",
    "device_left",
    "device_held",
    "device_places",
    "device_storages",
    "device_systems",
    "device_picks",
    "device_rules",
    "device_item_rules",
    "device_collections",
    "device_templates",
    "devices",
    "file_evidence",
];

/// What only means something on the computer that saw the card, and what the
/// user said there of it. Without a volume it is asked about, always.
const CLEAN: &str = "
UPDATE device_storages SET volume_id = '', volume_weak = 1, volume_serial = NULL,
  volume_label = NULL, last_path = '', disk_total = NULL, disk_free = NULL, cluster = NULL,
  last_seen_at = NULL, accepted_at = NULL, before_json = NULL, said_json = NULL,
  card_index = NULL, card_file = 'ask', links_json = '[]', folders_json = NULL;
DELETE FROM device_left;
";

fn is_there(conn: &Connection, table: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |r| r.get(0),
    )
}

/// Table by table: the file may not say that one hangs from another.
fn take_out(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    for table in TABLES {
        if is_there(tx, table)? {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
    }
    Ok(())
}

/// Leaves in the copy at `conn` what goes of the devices, or nothing of
/// them, also in its free pages.
/// `own` are folders of this computer: a disk that has one is no card.
pub(crate) fn pack(conn: &mut Connection, devices: bool, own: &[&Path]) -> Result<(), DeviceError> {
    conn.pragma_update(None, "secure_delete", true)?;
    if devices {
        // What an answer put in the place of a card is not sure.
        back_to_sure(conn)?;
        leave_folders(conn, own)?;
    }
    unpack(conn, devices)?;
    conn.execute_batch("VACUUM")?;
    Ok(())
}

/// Forgets where a device is in the disk, unless it is inside a card: from
/// the root of a disk of this computer, that is a path of it.
fn leave_folders(conn: &Connection, own: &[&Path]) -> rusqlite::Result<()> {
    let mut query = conn.prepare(
        "SELECT id, last_path, rel_path FROM device_storages
         WHERE rel_path <> '' AND last_path <> ''",
    )?;
    let all = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    for row in all {
        let (id, last, rel): (String, String, String) = row?;
        let depth = Path::new(&rel).components().count();
        let of_this_computer = |disk: &Path| {
            let disk = shown_path(disk);
            (own.iter()).any(|o| is_within(Path::new(&shown_path(o)), Path::new(&disk)))
        };
        let disk = Path::new(&last).ancestors().nth(depth);
        if disk.is_none_or(of_this_computer) {
            conn.execute(
                "UPDATE device_storages SET rel_path = '' WHERE id = ?1",
                [id],
            )?;
        }
    }
    Ok(())
}

/// The same for the one that came in a file, whatever it has.
pub(crate) fn unpack(conn: &mut Connection, devices: bool) -> rusqlite::Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match devices {
        true => tx.execute_batch(CLEAN)?,
        false => take_out(&tx)?,
    }
    tx.commit()
}

pub(crate) fn count(conn: &Connection) -> rusqlite::Result<u64> {
    match is_there(conn, "devices")? {
        true => {
            let n: i64 = conn.query_row("SELECT count(*) FROM devices", [], |r| r.get(0))?;
            Ok(n.unsigned_abs())
        }
        false => Ok(0),
    }
}

/// Bytes that the devices take in the file of `conn`, about.
pub(crate) fn bytes(conn: &Connection) -> rusqlite::Result<u64> {
    let mut of_table = conn.prepare("SELECT name FROM sqlite_master WHERE tbl_name = ?1")?;
    let mut size =
        conn.prepare("SELECT sum(pgsize) FROM dbstat WHERE name = ?1 AND aggregate = TRUE")?;
    let mut total = 0;
    for table in TABLES {
        let names = of_table.query_map([table], |r| r.get::<_, String>(0))?;
        for name in names.collect::<rusqlite::Result<Vec<_>>>()? {
            let taken: Option<i64> = size.query_row([name], |r| r.get(0))?;
            total += taken.unwrap_or(0).unsigned_abs();
        }
    }
    Ok(total)
}

/// What each column has to be for Coverly to read it: the table may have
/// been made by hand. A `?` may be nothing.
const COLUMNS: [(&str, &str, &str); 14] = [
    (
        "devices",
        "id library_id nickname icon profile_id",
        "position added_at take_all prefer_ra",
    ),
    (
        "device_storages",
        "id device_id kind volume_id volume_label? rel_path last_path sample_json card_file \
         card_id? card_index? art_place? links_json folders_json? before_json? said_json?",
        "position volume_weak volume_shared volume_serial? apart_ok disk_total? disk_free? \
         fat32? last_seen_at? last_read_at? paired_from? card_shared cluster? android? \
         accepted_at?",
    ),
    (
        "device_places",
        "storage_id role emulator rel_path",
        "by_user",
    ),
    (
        "device_systems",
        "device_id system_id emulator? folder?",
        "accepted?",
    ),
    (
        "device_games",
        "id storage_id system_id title rel_path kind game_id? relation? proof? whole?",
        "odd_sheet by_user facts? first_seen_at missing_since?",
    ),
    (
        "device_files",
        "device_game_id rel_path role evidence_json? evidence_from",
        "size mtime_ns",
    ),
    ("device_held", "storage_id game_id", "since"),
    ("device_picks", "device_id game_id", "take as_is beside"),
    ("device_rules", "device_id system_id? game_id? part", "take"),
    ("device_item_rules", "device_id game_id item", "take"),
    ("device_collections", "device_id collection_id", ""),
    ("device_templates", "id library_id name rules_json", ""),
    (
        "file_evidence",
        "root_id rel_path evidence_json",
        "size mtime_ns",
    ),
    // Nothing of it is read: it is taken out.
    ("device_left", "", ""),
];

/// What each one hangs from.
const HANGS: [(&str, &str, &str); 19] = [
    ("devices", "library_id", "libraries"),
    ("device_storages", "device_id", "devices"),
    ("device_places", "storage_id", "device_storages"),
    ("device_games", "storage_id", "device_storages"),
    ("device_held", "storage_id", "device_storages"),
    ("device_files", "device_game_id", "device_games"),
    ("device_systems", "device_id", "devices"),
    ("device_picks", "device_id", "devices"),
    ("device_rules", "device_id", "devices"),
    ("device_item_rules", "device_id", "devices"),
    ("device_collections", "device_id", "devices"),
    ("device_games", "game_id", "games"),
    ("device_held", "game_id", "games"),
    ("device_picks", "game_id", "games"),
    ("device_rules", "game_id", "games"),
    ("device_item_rules", "game_id", "games"),
    ("device_collections", "collection_id", "collections"),
    ("device_templates", "library_id", "libraries"),
    ("file_evidence", "root_id", "roots"),
];

/// The paths that Coverly joins to a card, to a location or to the folder of
/// a game, and whether one may be that very folder.
const PATHS: [(&str, &str, bool); 7] = [
    ("device_storages", "rel_path", true),
    ("device_places", "rel_path", true),
    ("device_systems", "folder", false),
    ("device_games", "rel_path", false),
    ("device_files", "rel_path", false),
    ("device_item_rules", "item", false),
    ("file_evidence", "rel_path", false),
];

fn bad(why: &str) -> ExportError {
    ExportError::Format(why.into())
}

/// `see` gets each text of the first column of `sql` that is not nothing.
fn each(
    conn: &Connection,
    sql: &str,
    see: &mut dyn FnMut(&str) -> Result<(), ExportError>,
) -> Result<(), ExportError> {
    let fail = |e: rusqlite::Error| ExportError::Format(e.to_string());
    let mut query = conn.prepare(sql).map_err(fail)?;
    let mut rows = query.query([]).map_err(fail)?;
    while let Some(r) = rows.next().map_err(fail)? {
        if let Some(text) = r
            .get_ref(0)
            .and_then(|v| Ok(v.as_str_or_null()?))
            .map_err(fail)?
        {
            see(text)?;
        }
    }
    Ok(())
}

/// Checks the devices of a file that says it has `announced`: one bad row
/// and nothing of the file is taken.
pub(crate) fn check(conn: &Connection, announced: u64) -> Result<(), ExportError> {
    let fail = |e: rusqlite::Error| ExportError::Format(e.to_string());
    let any = |sql: &str| -> Result<bool, ExportError> {
        conn.query_row(&format!("SELECT EXISTS ({sql})"), [], |r| r.get(0))
            .map_err(fail)
    };
    for (table, texts, numbers) in COLUMNS {
        let wrong: Vec<String> = [(texts, "text"), (numbers, "integer")]
            .into_iter()
            .flat_map(|(columns, kind)| {
                columns
                    .split_whitespace()
                    .map(move |c| match c.strip_suffix('?') {
                        Some(c) => format!("typeof({c}) NOT IN ('{kind}', 'null')"),
                        None => format!("typeof({c}) <> '{kind}'"),
                    })
            })
            .collect();
        if !wrong.is_empty()
            && any(&format!(
                "SELECT 1 FROM {table} WHERE {}",
                wrong.join(" OR ")
            ))?
        {
            return Err(bad("a device has a value that is not one of its own"));
        }
    }
    if count(conn).map_err(fail)? != announced {
        return Err(bad("the devices are not the manifest's"));
    }
    // They name the folders, the locks and the journals of a device.
    for table in [
        "devices",
        "device_storages",
        "device_games",
        "device_templates",
    ] {
        let mut seen = HashSet::new();
        each(
            conn,
            &format!("SELECT id FROM {table}"),
            &mut |id| match is_new_id(id) && seen.insert(id.to_string()) {
                true => Ok(()),
                false => Err(bad("a device has an id that is not Coverly's")),
            },
        )?;
    }
    for (table, column, from) in HANGS {
        if any(&format!(
            "SELECT 1 FROM {table} WHERE {column} NOT IN (SELECT id FROM {from} WHERE id IS NOT NULL)"
        ))? {
            return Err(bad("a device has broken references"));
        }
    }
    if any("SELECT 1 FROM devices WHERE id NOT IN (SELECT device_id FROM device_storages)")? {
        return Err(bad("a device has no card"));
    }
    for (table, column, root) in PATHS {
        let sql = format!("SELECT {column} FROM {table}");
        each(conn, &sql, &mut |rel| {
            check_path(rel, root, "a path leaves its device")
        })?;
    }
    each(
        conn,
        "SELECT sample_json FROM device_storages",
        &mut |json| {
            let sample: Vec<SampleFile> = serde_json::from_str(json)
                .map_err(|_| bad("a device has a sample that is not one"))?;
            if sample.len() > SAMPLE {
                return Err(bad("a device has too large a sample"));
            }
            (sample.iter())
                .try_for_each(|f| check_path(&f.rel_path, false, "a path leaves its device"))
        },
    )?;
    each(conn, "SELECT card_id FROM device_storages", &mut |id| {
        (CardId::parse(id).map(|_| ())).ok_or_else(|| bad("a card has an id that is not Coverly's"))
    })?;
    for sql in [
        "SELECT nickname FROM devices",
        "SELECT name FROM device_templates",
    ] {
        each(conn, sql, &mut |name| match validate_name(name) {
            Ok(_) => Ok(()),
            Err(LibraryDbError::BadName) => Err(bad("a device has a name that cannot be one")),
            Err(e) => Err(e.into()),
        })?;
    }
    Ok(())
}
