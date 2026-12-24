//! Fitting a profile to the folder the user actually picked.

use std::fs;
use std::path::{Path, PathBuf};

use super::Profile;
use crate::scan::find_dir_ignoring_case;
use crate::systems::SystemDb;

/// The profile to scan `root` with.
///
/// Users often pick the ROMs folder itself (`…/ROMS`) instead of the SD
/// root. When `root` has no `roms_root` folder, every slot of the profile
/// lives inside the system folder (templates start with `{system_dir}`)
/// and a child of `root` is a known system folder, the returned profile
/// scans `root` directly (`roms_root = ""`). Otherwise `profile` is
/// returned unchanged. Read-only.
pub fn fit_to_root(profile: &Profile, root: &Path, systems: &SystemDb) -> Profile {
    let mut fitted = profile.clone();
    if profile.roms_root.is_empty() || find_dir_ignoring_case(root, &profile.roms_root).is_some() {
        return fitted;
    }
    let art_inside_system_dirs = profile
        .slots
        .values()
        .all(|slot| slot.template.starts_with("{system_dir}"));
    if !art_inside_system_dirs {
        return fitted;
    }
    if system_dirs(profile, root, systems).next().is_some() {
        fitted.roms_root = String::new();
    }
    fitted
}

/// The folder at or in `chosen` that directly holds the system folders: a
/// library location (library spec D8). People also pick the folder around
/// it, as Organise leaves it (`Juegos/ROMS/GBA`): when `chosen` has no
/// system folder with anything in it and its `roms_root` folder has one,
/// that is the games folder. Otherwise `chosen`. Read-only.
pub fn games_folder(layout: &Profile, chosen: &Path, systems: &SystemDb) -> PathBuf {
    if layout.roms_root.is_empty()
        || system_dirs(layout, chosen, systems).any(|dir| holds_something(&dir))
    {
        return chosen.to_path_buf();
    }
    find_dir_ignoring_case(chosen, &layout.roms_root)
        .filter(|roms| system_dirs(layout, roms, systems).next().is_some())
        .unwrap_or_else(|| chosen.to_path_buf())
}

/// The folders directly in `root` named as a system.
fn system_dirs<'a>(
    profile: &'a Profile,
    root: &Path,
    systems: &'a SystemDb,
) -> impl Iterator<Item = PathBuf> + 'a {
    // A `switch` folder is also on a console's own card, so its name says
    // nothing for a device; the library's layout does name its games' one.
    let library = profile.game_folders.then_some(profile);
    fs::read_dir(root)
        .into_iter()
        .flat_map(|entries| entries.flatten())
        .filter(move |e| {
            let name = e.file_name();
            e.path().is_dir()
                && systems
                    .resolve_folder_in(library, &name.to_string_lossy())
                    .is_some()
        })
        .map(|e| e.path())
}

/// Whether `dir` holds anything a person put there (`.DS_Store` is not).
fn holds_something(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|mut entries| {
        entries.any(|e| e.is_ok_and(|e| !e.file_name().to_string_lossy().starts_with('.')))
    })
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::profiles::{builtin_profiles, LIBRARY_PROFILE_ID};

    /// The games folder of `chosen`, a tree of `files`, relative to it.
    fn found(files: &[&str]) -> PathBuf {
        let tmp = TempDir::new().unwrap();
        for f in files {
            let path = tmp.path().join(f);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        }
        let profiles = builtin_profiles();
        let layout = profiles
            .iter()
            .find(|p| p.id == LIBRARY_PROFILE_ID)
            .unwrap();
        games_folder(layout, tmp.path(), &SystemDb::builtin())
            .strip_prefix(tmp.path())
            .unwrap()
            .to_path_buf()
    }

    #[test]
    fn the_games_folder_is_the_one_that_holds_the_systems() {
        assert_eq!(found(&["GBA/a.gba"]), Path::new(""));
        assert_eq!(found(&["ROMS/GBA/a.gba"]), Path::new("ROMS"));
        assert_eq!(found(&["Roms/GBA/a.gba"]), Path::new("Roms"));
        // Its own systems win; an empty one says nothing.
        assert_eq!(found(&["GBA/a.gba", "ROMS/GB/b.gb"]), Path::new(""));
        assert_eq!(found(&["GBA/.DS_Store", "ROMS/GB/b.gb"]), Path::new("ROMS"));
    }

    #[test]
    fn a_folder_without_systems_stays_as_chosen() {
        assert_eq!(found(&["notes.txt"]), Path::new(""));
        assert_eq!(found(&["ROMS/loose.gba"]), Path::new(""));
        assert_eq!(found(&["Other/GBA/a.gba"]), Path::new(""));
    }
}
