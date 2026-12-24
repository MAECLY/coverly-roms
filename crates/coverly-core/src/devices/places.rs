//! Which folder can be a device, and whether it is the library seen by
//! another route (devices spec V9). Nothing here writes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::card_format::CardId;
use super::card_store::peek;
use super::listing::join;
use super::store::CheckedPlace;
use super::{inside, list_dir, real_file, DeviceError, DeviceStorage, NotAllowedWhy};
use crate::cache::mtime_ns;
use crate::library::job_disks::same_time;
use crate::library::roots::{canonical_or_same, check_folder_or_drive, is_within};
use crate::library::{ForbiddenDirs, LibraryDb, LibraryDbError, RootInvalid};
use crate::organize::file_system_is_fat32;
use crate::systems::SystemDb;
use crate::volumes::VolumeResolver;
use crate::write::name_key;

/// Most files compared of each side, as «Localizar…» does.
const MOST: usize = crate::library::roots::LOCATE_SAMPLE;
const ENOUGH: usize = 3;
const PERCENT: usize = crate::library::roots::LOCATE_PERCENT;
/// Folders below a system folder looked into for its files.
const DEPTH: usize = 4;

/// A folder of the device, and what it says of its volume. Refused when it
/// is, holds or is inside a location of the library or Coverly's folders,
/// when it is or holds the home folder, and when it is a device already.
pub fn check_place(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    forbidden: &ForbiddenDirs,
    path: &Path,
) -> Result<CheckedPlace, DeviceError> {
    let place = check_copy_place(db, r, forbidden, path)?;
    for device in db.devices()? {
        if device.storages.iter().any(|s| is_here(s, &place)) {
            return Err(DeviceError::NotAllowed(NotAllowedWhy::OtherDevice {
                device_id: device.id,
            }));
        }
    }
    Ok(place)
}

/// [`check_place`] for a card that the user says is a copy of the one of
/// another device: only the content could tell them apart.
pub fn check_copy_place(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    forbidden: &ForbiddenDirs,
    path: &Path,
) -> Result<CheckedPlace, DeviceError> {
    let not = |why| Err(DeviceError::NotAllowed(why));
    let locations: Vec<PathBuf> = db.roots(r)?.into_iter().filter_map(|l| l.path).collect();
    let checked = match check_folder_or_drive(path, &locations, forbidden, r, true) {
        Ok(checked) => checked,
        Err(LibraryDbError::RootInvalid(why)) => {
            return match why {
                RootInvalid::Nested => Err(DeviceError::IsLibrary),
                RootInvalid::SystemRoot => not(NotAllowedWhy::SystemRoot),
                RootInvalid::Home => not(NotAllowedWhy::Home),
                RootInvalid::AppDir => not(NotAllowedWhy::AppDir),
                RootInvalid::NotAFolder => not(NotAllowedWhy::NotAFolder),
            }
        }
        Err(e) => return Err(e.into()),
    };
    if let Some(home) = &forbidden.home {
        if is_within(&canonical_or_same(home), &checked.real) {
            return not(NotAllowedWhy::Home);
        }
    }
    Ok(CheckedPlace {
        serial: r.serial(&checked.real),
        space: r.space(&checked.real),
        fat32: Some(file_system_is_fat32(&checked.real)),
        card_id: peek(&checked.real).id,
        rel_path: checked.rel,
        identity: checked.identity,
        real: checked.real,
    })
}

/// `place` is the folder of `s`. Without an id of its own the path says it,
/// unless the content is another. Coverly's own file says it on any volume.
fn is_here(s: &DeviceStorage, place: &CheckedPlace) -> bool {
    let card = place.card_id.as_ref().map(CardId::as_str);
    if card.is_some() && s.card_id.as_deref() == card {
        return true;
    }
    if s.volume_id != place.identity.id || s.rel_path != place.rel_path {
        return false;
    }
    if let (Some(then), Some(now)) = (s.volume_serial, place.serial) {
        return then == now;
    }
    let there = (s.sample.iter())
        .filter(|f| real_file(&place.real, &f.rel_path).is_ok_and(|(_, m)| m.len() == f.size));
    !s.volume_weak || there.count() * 100 >= s.sample.len() * PERCENT
}

/// Both on this computer's own volumes, each with an identity of its own,
/// and different (spec V9, V33).
pub fn proven_apart(r: &dyn VolumeResolver, a: &Path, b: &Path) -> bool {
    let known = |p: &Path| {
        r.identity(p)
            .filter(|v| !v.weak && r.is_local(p) == Some(true))
            .map(|v| v.id)
    };
    known(a).zip(known(b)).is_some_and(|(a, b)| a != b)
}

/// A file of the library, by its name: size and date.
type ByName = HashMap<String, Vec<(u64, i64)>>;

/// The library location this folder seems to be, seen by another route.
/// `roms`: its games folder. Only the rows of the location are read, never
/// its disk.
pub fn looks_like_library(
    db: &LibraryDb,
    r: &dyn VolumeResolver,
    path: &Path,
    roms: &str,
) -> Result<Option<String>, DeviceError> {
    inside(path, roms)?;
    let mut groups: Option<Vec<Vec<Seen>>> = None;
    for location in db.roots(r)? {
        if let Some(there) = &location.path {
            if proven_apart(r, path, there) {
                continue;
            }
        }
        let files = location_files(db, &location.id)?;
        if files.len() < ENOUGH {
            continue;
        }
        let step = files.len().div_ceil(MOST);
        let sample: Vec<_> = files.iter().step_by(step).collect();
        let same = |dir: &str| {
            let found = sample.iter().filter(|(rel, size, mtime)| {
                seen(path, &join(dir, rel))
                    .is_some_and(|f| f.size == *size && same_time(f.mtime_ns, *mtime))
            });
            most(found.count(), sample.len())
        };
        if same("") || (!roms.is_empty() && same(roms)) {
            return Ok(Some(location.id));
        }
        let mut by_name = ByName::new();
        for (rel, size, mtime) in &files {
            let name = rel.rsplit('/').next().unwrap_or(rel);
            let same_name = by_name.entry(name_key(name)).or_default();
            same_name.push((*size, *mtime));
        }
        let groups = groups.get_or_insert_with(|| folders_of_games(path, roms));
        let there = |f: &&Seen| {
            (by_name.get(&f.name).into_iter().flatten())
                .any(|(size, mtime)| *size == f.size && same_time(f.mtime_ns, *mtime))
        };
        if (groups.iter()).any(|g| most(g.iter().filter(there).count(), g.len())) {
            return Ok(Some(location.id));
        }
    }
    Ok(None)
}

fn most(found: usize, of: usize) -> bool {
    found >= ENOUGH && found * 100 >= of * PERCENT
}

/// A file of the new folder.
struct Seen {
    name: String,
    size: u64,
    mtime_ns: i64,
}

fn seen(root: &Path, rel: &str) -> Option<Seen> {
    let (path, meta) = real_file(root, rel).ok()?;
    Some(Seen {
        name: name_key(&path.file_name()?.to_string_lossy()),
        size: meta.len(),
        mtime_ns: mtime_ns(meta.modified().ok()?),
    })
}

/// Path from the location, size and date.
fn location_files(db: &LibraryDb, id: &str) -> Result<Vec<(String, u64, i64)>, DeviceError> {
    Ok(db
        .conn()
        .prepare(
            "SELECT rel_path, size, mtime_ns FROM files
             WHERE root_id = ?1 AND missing_since IS NULL ORDER BY rel_path",
        )?
        .query_map([id], |r| {
            Ok((r.get(0)?, r.get::<_, i64>(1)?.max(0) as u64, r.get(2)?))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// Some files of each folder of a system in `games`, and of those directly
/// in it. The root of a card that was in a phone is not listed (spec V11).
fn folders_of_games(root: &Path, roms: &str) -> Vec<Vec<Seen>> {
    if roms.is_empty() && std::fs::symlink_metadata(root.join("Android")).is_ok() {
        return Vec::new();
    }
    let systems = SystemDb::builtin();
    let mut out = Vec::new();
    let mut loose = Vec::new();
    for entry in list_dir(root, roms).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let rel = join(roms, &name);
        match entry.file_type() {
            Ok(t) if t.is_file() && loose.len() < MOST => loose.extend(seen(root, &rel)),
            Ok(t) if t.is_dir() && systems.resolve_folder(&name).is_some() => {
                let mut files = Vec::new();
                some_files(root, &rel, DEPTH, &mut files);
                out.push(files);
            }
            _ => {}
        }
    }
    out.push(loose);
    out
}

fn some_files(root: &Path, dir: &str, depth: usize, out: &mut Vec<Seen>) {
    let mut dirs = Vec::new();
    for entry in list_dir(root, dir).into_iter().flatten().flatten() {
        if out.len() >= MOST {
            return;
        }
        let rel = join(dir, &entry.file_name().to_string_lossy());
        match entry.file_type() {
            Ok(t) if t.is_file() => out.extend(seen(root, &rel)),
            Ok(t) if t.is_dir() => dirs.push(rel),
            _ => {}
        }
    }
    if depth > 0 {
        for dir in dirs {
            some_files(root, &dir, depth - 1, out);
        }
    }
}
