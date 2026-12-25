//! What the frontend of a device shows, and the folder of each system there
//! (devices spec V18, V19, V20). Not shown is not the same as not opened.

use std::path::Path;

use serde::Serialize;

use super::detect::ANBERNIC_ANDROID;
use super::read::{device_profile, root_folders, tagged_folders};
use super::whole::extension;
use super::{list_dir, Device, DeviceError, NoWay, PlaceRole};
use crate::library::LibraryDb;
use crate::profiles::naming::system_folder;
use crate::profiles::{FolderNaming, Profile};
use crate::scan::ScanOptions;
use crate::systems::SystemDb;
use crate::write::name_key;

/// Whether the frontend shows a game, by the extensions of its files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Shows {
    Yes,
    No {
        ext: String,
    },
    /// Only its version for Android does not. `sure`: that is where the card
    /// was.
    NotOnAndroid {
        ext: String,
        sure: bool,
    },
    /// Nobody published what it lists.
    NotKnown,
}

/// What ES-DE lists on a computer and not on Android.
const ESDE_ANDROID_UNLISTED: &[(&str, &str)] = &[("ps2", "zso"), ("solarus", "solarus")];

/// `files`: the ones of the game itself. One that is listed is enough: PS2
/// in `cue` and `bin` is shown by its `bin`.
pub fn shows(
    profile: &Profile,
    android: Option<bool>,
    systems: &SystemDb,
    system: &str,
    files: &[&str],
) -> Shows {
    if profile.unlisted.is_empty() {
        return Shows::NotKnown;
    }
    let of_system = |ext: &String| {
        systems
            .get(system)
            .is_some_and(|s| s.extensions.contains(ext))
    };
    let mut exts: Vec<String> = files.iter().map(|f| extension(f)).collect();
    if exts.iter().any(of_system) {
        // A text beside the game does not make it show.
        exts.retain(of_system);
    }
    let Some(first) = exts.first().cloned() else {
        return Shows::Yes;
    };
    exts.retain(|e| !profile.hides(system, e));
    let Some(listed) = exts.first() else {
        return Shows::No { ext: first };
    };
    let not_on_android = |e: &String| ESDE_ANDROID_UNLISTED.contains(&(system, e));
    if profile.id == "esde" && exts.iter().all(not_on_android) {
        return Shows::NotOnAndroid {
            ext: listed.clone(),
            sure: android == Some(true),
        };
    }
    Shows::Yes
}

/// Where the games of a system go, from the folder of the games.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "name", rename_all = "kebab-case")]
pub enum Folder {
    Is(String),
    /// The console has to be told which folder it is: the user says once
    /// whether the proposed name is fine.
    Ask(String),
    /// The frontend has none for that system.
    None,
}

/// The folders a card has now.
pub struct Folders {
    pub profile: Profile,
    /// The folder of the games, from the storage.
    pub roms: String,
    there: Vec<String>,
    /// The systems whose folder the user said.
    said: Vec<String>,
}

impl Folders {
    /// Of the card at `path`. It lists the folder of the games, and never
    /// the root of an Android device.
    pub fn of(
        db: &LibraryDb,
        device: &Device,
        path: &Path,
        systems: &SystemDb,
    ) -> Result<Folders, DeviceError> {
        let mut profile = device_profile(db, device, systems)?;
        let roms = std::mem::take(&mut profile.roms_root);
        let corrected = db.device_systems(&device.id)?;
        if profile.id == "minui" && !roms.is_empty() {
            tagged_folders(&corrected, path, &roms, &mut profile, systems);
        }
        let mut there = if roms.is_empty() {
            let skip: Vec<String> = match device.storages.first() {
                Some(s) => (db.device_places(&s.id)?.into_iter())
                    .filter(|p| matches!(p.role, PlaceRole::Saves | PlaceRole::States))
                    .map(|p| p.rel_path)
                    .collect(),
                None => Vec::new(),
            };
            root_folders(path, &profile, systems, &ScanOptions::default(), &skip)?.known
        } else {
            match list_dir(path, &roms) {
                Ok(entries) => (entries.flatten())
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect(),
                Err(NoWay::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                Err(_) => return Err(DeviceError::BadFolder(roms)),
            }
        };
        there.sort_unstable();
        Ok(Folders {
            profile,
            roms,
            there,
            said: (corrected.into_iter())
                .filter(|s| s.folder.is_some())
                .map(|s| s.system_id)
                .collect(),
        })
    }

    fn spelled(&self, name: &str) -> Option<String> {
        let exact = self.there.iter().find(|n| *n == name);
        let alike = || (self.there.iter()).find(|n| name_key(n) == name_key(name));
        exact.or_else(alike).cloned()
    }

    pub fn of_system(&self, systems: &SystemDb, id: &str) -> Folder {
        let Some(system) = systems.get(id) else {
            return Folder::None;
        };
        let p = &self.profile;
        let choice = system_folder(p, system, systems, &Default::default());
        if let Some(name) = self.spelled(&choice.folder) {
            return Folder::Is(name);
        }
        if self.said.iter().any(|s| s == id) {
            return Folder::Is(choice.folder);
        }
        // Another name of it. Where the names that are shown are known, only
        // those: its games are not seen in any other.
        let older = p.older_folders.get(id);
        let shown = |n: &String| {
            p.known_folders.is_empty()
                || p.system_folder != FolderNaming::Id
                || (p.known_folders.iter().chain(older.into_iter().flatten()))
                    .any(|k| k.eq_ignore_ascii_case(n))
        };
        let own = |n: &&String| {
            let of = systems.resolve_folder_in(Some(p), n);
            of.is_some_and(|s| s.id == id) && shown(n)
        };
        if let Some(name) = self.there.iter().find(own) {
            return Folder::Is(name.clone());
        }
        if p.id == ANBERNIC_ANDROID {
            return Folder::Ask(choice.folder);
        }
        match choice.on_device {
            Some(false) => Folder::None,
            _ => Folder::Is(choice.folder),
        }
    }
}
