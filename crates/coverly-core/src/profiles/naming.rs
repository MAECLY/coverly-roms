//! Folder names organise creates for each system (spec §8.1).

use std::collections::BTreeMap;
use std::path::Path;

use super::{FolderNaming, Profile, ProfileFolder};
use crate::systems::{Family, System, SystemDb};

/// The folder a system's ROMs go to under a layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderChoice {
    /// Folder name, e.g. `GBA`, `snes`.
    pub folder: String,
    /// The system that owns the folder when it is shared (`ngp` for NGPC on
    /// Anbernic); `None` when the folder is the system's own.
    pub host: Option<String>,
    /// Whether the device shows this folder; `None` when the layout does
    /// not list its folders.
    pub on_device: Option<bool>,
    /// The folder the frontend would show, when the one used is another
    /// that was already there.
    pub shown_as: Option<String>,
}

/// The folder for `system` under `profile`, honouring `overrides`
/// (`settings.organize.folder_names[profile.id]`). An override that does
/// not pass [`validate_folder_override`] is ignored: the folder must
/// resolve back to the system (or its host) and never be a path.
pub fn system_folder(
    profile: &Profile,
    system: &System,
    db: &SystemDb,
    overrides: &BTreeMap<String, String>,
) -> FolderChoice {
    // Order (spec D5, plan P-3): user override → the frontend's own folder
    // → the host's folder → the naming rule.
    let own = profile.folders.get(&system.id);
    let host = match own {
        Some(ProfileFolder::Named(_)) => None,
        _ => profile
            .host_folders
            .get(&system.id)
            .and_then(|h| db.get(h))
            .filter(|h| h.id != system.id),
    };
    let owner = host.unwrap_or(system);
    let user = overrides
        .get(&system.id)
        .map(|f| f.trim().to_string())
        .filter(|f| validate_folder_override(db, profile, &system.id, f).is_ok());
    // A folder of its own that the user named: shared with nobody.
    let host = host.filter(|_| {
        !user
            .as_deref()
            .and_then(|f| db.resolve_folder_in(Some(profile), f))
            .is_some_and(|s| s.id == system.id)
    });
    let folder = user
        .clone()
        .or_else(|| match own {
            Some(ProfileFolder::Named(n)) => Some(n.clone()),
            _ => None,
        })
        .unwrap_or_else(|| default_name(profile, owner, db));
    let on_device = if !profile.known_folders.is_empty() {
        Some(
            profile
                .known_folders
                .iter()
                .any(|k| k.eq_ignore_ascii_case(&folder)),
        )
    } else if matches!(own, Some(ProfileFolder::Absent)) && host.is_none() && user.is_none() {
        // The frontend has no folder for it (D5). A name the user chose
        // gets no «no folder on device» note (spec §12).
        Some(false)
    } else {
        None
    };
    FolderChoice {
        folder,
        host: host.map(|h| h.id.clone()),
        on_device,
        shown_as: None,
    }
}

/// The folder the frontend keeps the art of `system` in, whose games are in
/// `system_dir` (`{system_folder}`; devices spec V18): what the profile
/// says, else the folder of the games when the frontend lists that name
/// (ES-DE has both `megadrive` and `genesis`), spelled as it does, else the
/// frontend's own name. `None` when it has none: it would show no art. A
/// profile that lists nothing takes the folder of the games.
pub fn art_folder(profile: &Profile, system: &System, system_dir: &Path) -> Option<String> {
    if !profile.art_folders.is_empty() {
        return profile.art_folders.get(&system.id).cloned();
    }
    let games = system_dir.file_name().map(|n| n.to_string_lossy());
    if profile.known_folders.is_empty() {
        return games.map(|n| n.into_owned());
    }
    let listed = |name: &str| {
        (profile.known_folders.iter())
            .find(|k| k.eq_ignore_ascii_case(name))
            .cloned()
    };
    games
        .and_then(|n| listed(&n))
        .or_else(|| match profile.folders.get(&system.id) {
            Some(ProfileFolder::Named(name)) => listed(name),
            Some(ProfileFolder::Absent) => None,
            None => listed(&system.id),
        })
}

/// `Id` falls back to the first alias when the id itself is not an alias
/// of the system (the folder must resolve back, or the scan would not see
/// it).
fn default_name(profile: &Profile, system: &System, db: &SystemDb) -> String {
    let first = system
        .aliases
        .first()
        .cloned()
        .unwrap_or_else(|| system.id.clone());
    match profile.system_folder {
        FolderNaming::FirstAlias => first,
        FolderNaming::Id => {
            let resolves = db
                .resolve_folder_in(Some(profile), &system.id)
                .is_some_and(|s| s.id == system.id);
            if resolves {
                system.id.clone()
            } else {
                first
            }
        }
    }
}

/// A user folder name for `system_id` must resolve back to that system or
/// to its host under `profile` (resolved with the profile's own folders,
/// [`SystemDb::resolve_folder_in`]). A system the profile names a folder
/// for has no host there, and an arcade board may have a folder of its own
/// too: its host only runs the same sets, the device does not merge them.
pub fn validate_folder_override(
    db: &SystemDb,
    profile: &Profile,
    system_id: &str,
    folder: &str,
) -> Result<(), String> {
    let wanted = match profile.folders.get(system_id) {
        Some(ProfileFolder::Named(_)) => system_id,
        _ => profile
            .host_folders
            .get(system_id)
            .map_or(system_id, String::as_str),
    };
    match db.resolve_folder_in(Some(profile), folder.trim()) {
        Some(s) if s.id == wanted => Ok(()),
        Some(s) if s.id == system_id && s.family == Family::Arcade => Ok(()),
        Some(s) => Err(format!("`{folder}` is the folder of {} ({})", s.name, s.id)),
        None => Err(format!("`{folder}` is not a known system folder name")),
    }
}
