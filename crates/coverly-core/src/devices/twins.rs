//! The loose files that an archive of the other side may hold (devices spec
//! V12, V13). An archive lists the checksum of the whole file in it, and
//! what is known of a loose one is the checksum of its start: only reading
//! it whole says that both are the same game.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::sync::atomic::Ordering;

use rusqlite::OptionalExtension;

use super::gather::Passed;
use super::pairs::{library_whole, read_and_keep, ToRead};
use super::read::{connected, ReadEnv};
use super::view::{alone, left_there, sides, Library, Side};
use super::{DeviceError, Spot};
use crate::library::LibraryDb;

/// A loose file that is to be read whole.
struct Loose {
    system: String,
    game: String,
    rel_path: String,
    size: u64,
    of_card: bool,
}

/// The checksums of the archives that have no pair, by system and size.
type Packed = HashMap<(String, u64), Vec<u32>>;

/// Reads whole the loose files without a pair that have the size of what an
/// archive without one holds on the other side, until each archive has its
/// own. To be called when the games are paired with what
/// [`super::gather::gather_evidence`] learned; they are to be paired again
/// if it read any. How many it read. `progress` has the files that were
/// gone past, and all. What cannot be read is in `passed`.
pub fn read_twins(
    db: &mut LibraryDb,
    storage_id: &str,
    env: &ReadEnv,
    passed: &mut Passed,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<usize, DeviceError> {
    let (path, _) = connected(db, storage_id, env)?;
    let (todo, mut packed) = to_read(db, storage_id)?;
    let total = todo.len();
    let mut read = 0;
    for (i, t) in todo.into_iter().enumerate() {
        progress(i, total);
        if env.cancel.load(Ordering::Relaxed) {
            return Err(DeviceError::Cancelled);
        }
        // Those of the card are looked for in the library, and the other
        // way: each side has its own.
        let left = &mut packed[usize::from(t.of_card)];
        let Some(sums) = (left.get_mut(&(t.system.clone(), t.size))).filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(file) = file_of(db, &path, &t, env)? else {
            continue;
        };
        match read_and_keep(db, storage_id, &path, &t.system, file, env, &mut |_| {}) {
            Ok(crc32) => {
                read += 1;
                if let Some(at) = sums.iter().position(|sum| *sum == crc32) {
                    sums.swap_remove(at);
                }
            }
            Err(DeviceError::Io(e)) => passed.failed(!t.of_card, &t.rel_path, &e),
            Err(e) => return Err(e),
        }
    }
    progress(total, total);
    Ok(read)
}

/// The files to read, and what the archives of the device and of the
/// library hold.
fn to_read(db: &LibraryDb, storage_id: &str) -> Result<(Vec<Loose>, [Packed; 2]), DeviceError> {
    let mut device = db.device(&db.device_storage(storage_id)?.device_id)?;
    device.storages.retain(|s| s.id == storage_id);
    // The systems the user turned off are not compared.
    let off: HashSet<String> = (db.device_systems(&device.id)?.into_iter())
        .filter(|s| s.accepted == Some(false))
        .map(|s| s.system_id)
        .collect();
    let all = Library::of(db)?;
    let both = sides(db, &device, &all)?;
    let (mut own, mut library) = alone(&both.kept, &all.games);
    // A game that Coverly took out of its archive has a pair by its name,
    // and only reading it whole says that it still is what was in it.
    let left = left_there(db.conn(), &device.id)?;
    for k in both
        .kept
        .iter()
        .filter(|k| k.relation.as_deref() == Some("unsure"))
    {
        let archive =
            (k.game_id.as_ref().filter(|id| left.contains(*id))).and_then(|id| all.games.get(id));
        if let Some(archive) = archive.filter(|l| l.content.packed().is_some()) {
            own.push(&k.side);
            library.push(archive);
        }
    }
    let mut todo = Vec::new();
    let mut packed = [Packed::new(), Packed::new()];
    for (games, of_card) in [(own, true), (library, false)] {
        for g in games.into_iter().filter(|g| !off.contains(&g.system)) {
            todo.extend(loose(g, of_card));
            if let Some((crc32, size)) = g.content.packed() {
                let of = &mut packed[usize::from(!of_card)];
                (of.entry((g.system.clone(), size)).or_default()).push(crc32);
            }
        }
    }
    todo.retain(|t: &Loose| {
        packed[usize::from(t.of_card)].contains_key(&(t.system.clone(), t.size))
    });
    // The small ones first: most of them are done soon.
    todo.sort_by(|a, b| (a.size, &a.rel_path).cmp(&(b.size, &b.rel_path)));
    Ok((todo, packed))
}

fn loose(g: &Side, of_card: bool) -> Option<Loose> {
    Some(Loose {
        size: g.content.loose()?,
        system: g.system.clone(),
        game: g.side.id.clone(),
        rel_path: g.content.path.clone(),
        of_card,
    })
}

/// Where `t` is, and what is known of it. `None` when its disk is not
/// connected, or it is not there any more.
fn file_of(
    db: &LibraryDb,
    path: &Path,
    t: &Loose,
    env: &ReadEnv,
) -> Result<Option<ToRead>, DeviceError> {
    if !t.of_card {
        let files = library_whole(db, &t.game, env)?;
        return Ok(files.into_iter().find(|f| f.rel_path == t.rel_path));
    }
    let row: Option<(i64, Option<String>)> = (db.conn())
        .query_row(
            "SELECT mtime_ns, evidence_json FROM device_files
             WHERE device_game_id = ?1 AND rel_path = ?2",
            [&t.game, &t.rel_path],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((mtime_ns, known)) = row else {
        return Ok(None);
    };
    Ok(Some(ToRead {
        at: Spot::card(path, &t.rel_path)?,
        rel_path: t.rel_path.clone(),
        root: None,
        size: t.size,
        mtime_ns,
        known: known.and_then(|e| serde_json::from_str(&e).ok()),
        only_track: false,
    }))
}

impl Passed {
    /// A file could not be read whole. One of the library that is not there
    /// is of a scan to come.
    fn failed(&mut self, of_library: bool, rel_path: &str, e: &io::Error) {
        match of_library {
            true if e.kind() == io::ErrorKind::NotFound => {}
            true => {
                self.unread_library.insert(rel_path.to_string());
            }
            false => {
                self.unread.insert(rel_path.to_string());
            }
        }
    }
}
