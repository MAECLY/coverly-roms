//! The rows of the devices, their storages, their folders and what the user
//! corrected per system (devices spec §3).

use std::path::PathBuf;

use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use super::card_format::CardId;
use super::{inside, ArtPlace, CardWant, Device, DeviceError, DeviceStorage, Place, PlaceRole};
use crate::library::{new_id, validate_name, LibraryDb};
use crate::volumes::{DiskSpace, VolumeIdentity};

/// The icon of a device whose profile names no console.
pub const DEFAULT_ICON: &str = "handheld";

/// A folder that can be a device, as [`super::places::check_place`] saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckedPlace {
    pub real: PathBuf,
    pub identity: VolumeIdentity,
    pub serial: Option<u32>,
    /// From the root of its volume.
    pub rel_path: String,
    pub space: Option<DiskSpace>,
    pub fat32: Option<bool>,
    /// What Coverly's own file there says, if there is one.
    pub card_id: Option<CardId>,
}

/// What [`LibraryDb::add_device`] stores. Whether the folder may be one is
/// for [`super::places::check_place`], called before.
#[derive(Clone, Debug)]
pub struct NewDevice {
    pub place: CheckedPlace,
    pub nickname: String,
    /// `""` for [`DEFAULT_ICON`].
    pub icon: String,
    pub profile_id: String,
    pub places: Vec<Place>,
    pub systems: Vec<SystemPatch>,
    /// The user said it is not the library by another route.
    pub apart_ok: bool,
    /// The user said it is a copy of the card of another device.
    pub is_copy: bool,
    pub card_want: CardWant,
}

/// What changes in a device; what is `None` or missing stays.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicePatch {
    pub nickname: Option<String>,
    pub icon: Option<String>,
    pub profile_id: Option<String>,
    pub places: Vec<Place>,
    pub systems: Vec<SystemPatch>,
}

/// What the user corrected of one system. All `None`: as the profile says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemPatch {
    pub system_id: String,
    pub accepted: Option<bool>,
    pub emulator: Option<String>,
    /// Its folder, from the games folder.
    pub folder: Option<String>,
}

const STORAGE_COLUMNS: &str =
    "id, device_id, volume_id, volume_weak, volume_shared, volume_serial, \
     volume_label, rel_path, last_path, sample_json, apart_ok, disk_total, disk_free, fat32, \
     last_seen_at, last_read_at, links_json, card_file, card_id, card_shared, card_index, \
     cluster, art_place, accepted_at, android, folders_json";

fn storage_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DeviceStorage> {
    let bytes = |v: Option<i64>| v.and_then(|v| u64::try_from(v).ok());
    Ok(DeviceStorage {
        id: r.get(0)?,
        device_id: r.get(1)?,
        volume_id: r.get(2)?,
        volume_weak: r.get(3)?,
        volume_shared: r.get(4)?,
        volume_serial: r.get(5)?,
        volume_label: r.get(6)?,
        rel_path: r.get(7)?,
        last_path: PathBuf::from(r.get::<_, String>(8)?),
        // A sample that cannot be read is none: the card is asked for.
        sample: serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default(),
        apart_ok: r.get(10)?,
        disk_total: bytes(r.get(11)?),
        disk_free: bytes(r.get(12)?),
        fat32: r.get(13)?,
        cluster: bytes(r.get(21)?).filter(|c| *c > 0),
        art_place: (r.get::<_, Option<String>>(22)?).and_then(|p| ArtPlace::parse(&p)),
        accepted_at: r.get(23)?,
        android: r.get(24)?,
        last_seen_at: r.get(14)?,
        last_read_at: r.get(15)?,
        skipped_links: serde_json::from_str(&r.get::<_, String>(16)?).unwrap_or_default(),
        unknown_folders: (r.get::<_, Option<String>>(25)?)
            .and_then(|j| serde_json::from_str(&j).ok()),
        card_want: CardWant::parse(&r.get::<_, String>(17)?).unwrap_or(CardWant::Off),
        card_id: r.get(18)?,
        card_shared: r.get(19)?,
        card_index: (r.get::<_, Option<String>>(20)?).and_then(|j| serde_json::from_str(&j).ok()),
    })
}

fn device_name(name: &str) -> Result<String, DeviceError> {
    validate_name(name).map_err(|_| DeviceError::BadName)
}

fn known_profile(id: &str) -> Result<(), DeviceError> {
    match super::detect::device_profiles()
        .iter()
        .any(|p| p.profile.id == id)
    {
        true => Ok(()),
        false => Err(DeviceError::BadProfile),
    }
}

/// `rel` as it is stored: `/`-separated, below the storage.
fn folder(rel: &str) -> Result<String, DeviceError> {
    inside(std::path::Path::new(""), rel)?;
    let parts: Vec<&str> = rel.split('/').filter(|c| !c.is_empty()).collect();
    Ok(parts.join("/"))
}

fn put_places(tx: &Transaction<'_>, storage: &str, places: &[Place]) -> Result<(), DeviceError> {
    for p in places {
        tx.execute(
            "INSERT INTO device_places (storage_id, role, emulator, rel_path, by_user)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (storage_id, role, emulator)
             DO UPDATE SET rel_path = excluded.rel_path, by_user = excluded.by_user",
            params![
                storage,
                p.role.as_str(),
                p.emulator,
                folder(&p.rel_path)?,
                p.by_user
            ],
        )?;
    }
    Ok(())
}

fn put_systems(
    tx: &Transaction<'_>,
    device: &str,
    systems: &[SystemPatch],
) -> Result<(), DeviceError> {
    for s in systems {
        tx.execute(
            "DELETE FROM device_systems WHERE device_id = ?1 AND system_id = ?2",
            [device, &s.system_id],
        )?;
        if s.accepted.is_none() && s.emulator.is_none() && s.folder.is_none() {
            continue;
        }
        let folder = match &s.folder {
            Some(f) if f.trim().is_empty() => return Err(DeviceError::BadFolder(f.clone())),
            Some(f) => Some(folder(f)?),
            None => None,
        };
        tx.execute(
            "INSERT INTO device_systems (device_id, system_id, accepted, emulator, folder)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![device, s.system_id, s.accepted, s.emulator, folder],
        )?;
    }
    Ok(())
}

fn as_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

impl LibraryDb {
    /// Every device, in the order they were added.
    pub fn devices(&self) -> Result<Vec<Device>, DeviceError> {
        let mut storages: Vec<DeviceStorage> = self
            .conn()
            .prepare(&format!(
                "SELECT {STORAGE_COLUMNS} FROM device_storages ORDER BY device_id, position"
            ))?
            .query_map([], storage_row)?
            .collect::<rusqlite::Result<_>>()?;
        let devices = self
            .conn()
            .prepare(
                "SELECT id, nickname, icon, profile_id, added_at FROM devices ORDER BY position, id",
            )?
            .query_map([], |r| {
                Ok(Device {
                    id: r.get(0)?,
                    nickname: r.get(1)?,
                    icon: r.get(2)?,
                    profile_id: r.get(3)?,
                    added_at: r.get(4)?,
                    storages: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(devices
            .into_iter()
            .map(|mut d| {
                let (own, rest) = storages.drain(..).partition(|s| s.device_id == d.id);
                storages = rest;
                d.storages = own;
                d
            })
            .collect())
    }

    pub fn device(&self, id: &str) -> Result<Device, DeviceError> {
        self.devices()?
            .into_iter()
            .find(|d| d.id == id)
            .ok_or(DeviceError::NotFound)
    }

    /// The storage `id`, of whichever device.
    pub fn device_storage(&self, id: &str) -> Result<DeviceStorage, DeviceError> {
        self.conn()
            .query_row(
                &format!("SELECT {STORAGE_COLUMNS} FROM device_storages WHERE id = ?1"),
                [id],
                storage_row,
            )
            .optional()?
            .ok_or(DeviceError::NotFound)
    }

    pub fn add_device(&mut self, new: &NewDevice, now: i64) -> Result<Device, DeviceError> {
        let nickname = device_name(&new.nickname)?;
        known_profile(&new.profile_id)?;
        let library = self
            .library()?
            .ok_or(crate::library::LibraryDbError::NotFound)?;
        let icon = match new.icon.trim() {
            "" => DEFAULT_ICON,
            icon => icon,
        };
        let (id, storage) = (new_id(), new_id());
        let place = &new.place;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO devices (id, library_id, position, nickname, icon, profile_id, added_at)
             SELECT ?1, ?2, COALESCE(max(position) + 1, 0), ?3, ?4, ?5, ?6 FROM devices",
            params![id, library.id, nickname, icon, new.profile_id, now],
        )?;
        tx.execute(
            "INSERT INTO device_storages (id, device_id, position, kind, volume_id, volume_weak,
               volume_serial, volume_label, rel_path, last_path, apart_ok, disk_total, disk_free,
               fat32, last_seen_at, card_file)
             VALUES (?1, ?2, 0, 'path', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                storage,
                id,
                place.identity.id,
                place.identity.weak,
                place.serial,
                place.identity.label,
                place.rel_path,
                place.real.to_string_lossy(),
                new.apart_ok,
                place.space.map(|s| as_i64(s.total)),
                place.space.map(|s| as_i64(s.free)),
                place.fat32,
                now,
                new.card_want.as_str()
            ],
        )?;
        // A copy, or one more card whose own id and folder are those of
        // another device: from now on that id settles nothing (spec V7). Two
        // numbers under one id are two cards in one slot, not a copy.
        if !place.identity.weak {
            tx.execute(
                "UPDATE device_storages SET volume_shared = 1
                 WHERE volume_id = ?1 AND volume_weak = 0
                   AND (volume_serial IS NULL OR ?4 IS NULL OR volume_serial = ?4)
                   AND (?2 OR (SELECT count(*) FROM device_storages
                               WHERE volume_id = ?1 AND rel_path = ?3
                                 AND (volume_serial IS NULL OR ?4 IS NULL
                                      OR volume_serial = ?4)) > 1)",
                params![place.identity.id, new.is_copy, place.rel_path, place.serial],
            )?;
        }
        put_places(&tx, &storage, &new.places)?;
        if !new.places.iter().any(|p| p.role == PlaceRole::Roms) {
            let roms = Place {
                role: PlaceRole::Roms,
                emulator: String::new(),
                rel_path: String::new(),
                by_user: false,
            };
            put_places(&tx, &storage, &[roms])?;
        }
        put_systems(&tx, &id, &new.systems)?;
        tx.commit()?;
        self.device(&id)
    }

    /// `patch.places` are of its first storage.
    pub fn update_device(&mut self, id: &str, patch: &DevicePatch) -> Result<Device, DeviceError> {
        let device = self.device(id)?;
        let nickname = patch.nickname.as_deref().map(device_name).transpose()?;
        if let Some(profile) = &patch.profile_id {
            known_profile(profile)?;
        }
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE devices SET nickname = COALESCE(?2, nickname), icon = COALESCE(?3, icon),
               profile_id = COALESCE(?4, profile_id) WHERE id = ?1",
            params![
                id,
                nickname,
                patch.icon.as_deref().filter(|i| !i.trim().is_empty()),
                patch.profile_id
            ],
        )?;
        if let Some(storage) = device.storages.first() {
            put_places(&tx, &storage.id, &patch.places)?;
        }
        put_systems(&tx, id, &patch.systems)?;
        tx.commit()?;
        self.device(id)
    }

    /// What the user said of keeping a file of Coverly's on it.
    pub fn set_card_want(&mut self, storage_id: &str, want: CardWant) -> Result<(), DeviceError> {
        match self.conn().execute(
            "UPDATE device_storages SET card_file = ?2 WHERE id = ?1",
            [storage_id, want.as_str()],
        )? {
            0 => Err(DeviceError::NotFound),
            _ => Ok(()),
        }
    }

    /// Some of its games, to tell which card it is.
    pub fn device_game_titles(&self, id: &str, most: usize) -> Result<Vec<String>, DeviceError> {
        let mut q = self.conn().prepare(
            "SELECT DISTINCT g.title FROM device_games g
             JOIN device_storages s ON s.id = g.storage_id
             WHERE s.device_id = ?1 AND g.missing_since IS NULL ORDER BY g.title LIMIT ?2",
        )?;
        let titles = q.query_map(params![id, as_i64(most as u64)], |r| r.get(0))?;
        Ok(titles.collect::<rusqlite::Result<_>>()?)
    }

    /// Its games at the last complete read.
    pub fn device_game_count(&self, id: &str) -> Result<usize, DeviceError> {
        let games: i64 = self.conn().query_row(
            "SELECT count(*) FROM device_games g JOIN device_storages s ON s.id = g.storage_id
             WHERE s.device_id = ?1 AND g.missing_since IS NULL",
            [id],
            |r| r.get(0),
        )?;
        Ok(usize::try_from(games).unwrap_or(0))
    }

    pub fn device_places(&self, storage_id: &str) -> Result<Vec<Place>, DeviceError> {
        let rows = self
            .conn()
            .prepare(
                "SELECT role, emulator, rel_path, by_user FROM device_places
                 WHERE storage_id = ?1 ORDER BY role, emulator",
            )?
            .query_map([storage_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get(1)?,
                    r.get::<_, String>(2)?,
                    r.get(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .filter_map(|(role, emulator, rel_path, by_user)| {
                let role = PlaceRole::parse(&role)?;
                Some(folder(&rel_path).map(|rel_path| Place {
                    role,
                    emulator,
                    rel_path,
                    by_user,
                }))
            })
            .collect()
    }

    pub fn device_systems(&self, id: &str) -> Result<Vec<SystemPatch>, DeviceError> {
        Ok(self
            .conn()
            .prepare(
                "SELECT system_id, accepted, emulator, folder FROM device_systems
                 WHERE device_id = ?1 ORDER BY system_id",
            )?
            .query_map([id], |r| {
                Ok(SystemPatch {
                    system_id: r.get(0)?,
                    accepted: r.get(1)?,
                    emulator: r.get(2)?,
                    folder: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Deletes its rows; no file is touched (spec V44).
    pub fn forget_device(&mut self, id: &str) -> Result<(), DeviceError> {
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute("DELETE FROM devices WHERE id = ?1", [id])? == 0 {
            return Err(DeviceError::NotFound);
        }
        tx.commit()?;
        Ok(())
    }
}
