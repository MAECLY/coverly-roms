//! Fitting a profile to the folder the user actually picked.

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use quick_xml::events::Event;
use quick_xml::Reader;

use super::Profile;
use crate::scan::find_dir_ignoring_case;
use crate::systems::SystemDb;

/// The profile to scan `root` with.
///
/// Users often pick the ROMs folder itself (`…/ROMS`) instead of the SD
/// root. When `root` has no `roms_root` folder, every slot of the profile
/// lives inside the system folder (templates start with `{system_dir}`)
/// and a child of `root` is a known system folder, the returned profile
/// scans `root` directly (`roms_root = ""`). Its art goes where the
/// frontend at `root` keeps it ([`fit_art`]). Read-only.
pub fn fit_to_root(profile: &Profile, root: &Path, systems: &SystemDb) -> Profile {
    let mut fitted = fit_art(profile, root);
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

/// Larger files are not the settings of ES-DE.
const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

/// `profile` with its art slots where the frontend at `root` looks for them
/// (devices spec V18), and the other places earlier fills may have used in
/// [`Profile::old_slots`]: the frontend makes its folder the first time it
/// runs, which may be after a fill.
///
/// ES-DE: the `MediaDirectory` of its settings, else
/// `ES-DE/downloaded_media`, or `downloaded_media` while there is no
/// `ES-DE` folder. A `MediaDirectory` that is not inside `root` cannot be
/// written to: the slots stay where version 0.6.0 had them. RetroArch:
/// `RetroArch/thumbnails` when that folder is RetroArch's. Any other
/// profile is returned as it is, a user's copy too. Read-only.
pub fn fit_art(profile: &Profile, root: &Path) -> Profile {
    match profile.id.as_str() {
        "esde" => fit_esde(profile, root),
        "retroarch" => fit_retroarch(profile, root),
        _ => profile.clone(),
    }
}

/// Whether the pictures of the frontend at `root` are on that same disk, for
/// one that has a folder of its own for them: by default ES-DE and
/// RetroArch keep it in the memory of the console (devices spec V18).
/// Read-only.
pub fn art_is_here(profile: &Profile, root: &Path) -> bool {
    let has = |name| find_dir_ignoring_case(root, name).is_some();
    match profile.id.as_str() {
        "esde" => {
            (has("ES-DE") || has("downloaded_media")) && !fit_esde(profile, root).art_elsewhere
        }
        "retroarch" => retroarch_dir(root).is_some() || has(THUMBNAILS),
        _ => true,
    }
}

fn fit_esde(profile: &Profile, root: &Path) -> Profile {
    const MEDIA: &str = "downloaded_media";
    let at_root = find_dir_ignoring_case(root, MEDIA).and_then(|d| below(root, &d));
    let esde = find_dir_ignoring_case(root, "ES-DE");
    let own = match esde.as_ref().and_then(|d| Some((below(root, d)?, d))) {
        Some((name, dir)) => {
            let media = find_dir_ignoring_case(dir, MEDIA).and_then(|d| below(root, &d));
            media.unwrap_or_else(|| format!("{name}/{MEDIA}"))
        }
        None => format!("ES-DE/{MEDIA}"),
    };
    let old = at_root.clone().unwrap_or_else(|| MEDIA.to_string());
    let chosen = esde.as_deref().and_then(media_directory);
    let (base, elsewhere) = match &chosen {
        Some(dir) => match inside(root, dir) {
            Some(rel) => (rel, false),
            None => (old.clone(), true),
        },
        None if esde.is_none() && at_root.is_some() => (old.clone(), false),
        None => (own.clone(), false),
    };
    let token = if elsewhere {
        "{system_id}"
    } else {
        "{system_folder}"
    };
    let bases = [own, old];
    let mut fitted = with_base(profile, &base, token, &bases);
    fitted.art_elsewhere = elsewhere;
    fitted
}

const THUMBNAILS: &str = "thumbnails";

/// RetroArch's own folder at `root`.
fn retroarch_dir(root: &Path) -> Option<PathBuf> {
    find_dir_ignoring_case(root, "RetroArch").filter(|dir| {
        [THUMBNAILS, "playlists", "saves"]
            .iter()
            .any(|name| find_dir_ignoring_case(dir, name).is_some())
    })
}

fn fit_retroarch(profile: &Profile, root: &Path) -> Profile {
    let Some(name) = retroarch_dir(root).and_then(|dir| below(root, &dir)) else {
        return with_base(profile, THUMBNAILS, "{libretro}", &[]);
    };
    let base = format!("{name}/{THUMBNAILS}");
    with_base(profile, &base, "{libretro}", &[THUMBNAILS.to_string()])
}

/// `profile` with every slot at `{root}/<base>/<token>/…`, and the same
/// slot in the `others` as old places. The folder of a system was
/// Coverly's id up to 0.6.0, so both names are looked for.
fn with_base(profile: &Profile, base: &str, token: &str, others: &[String]) -> Profile {
    const NAMES: [&str; 3] = ["{system_folder}", "{system_id}", "{libretro}"];
    let mut fitted = profile.clone();
    fitted.old_slots.clear();
    for (media, slot) in &mut fitted.slots {
        let Some(rest) = NAMES.iter().find_map(|n| {
            slot.template
                .split_once(n)
                .map(|(_, rest)| rest.to_string())
        }) else {
            continue;
        };
        let at = |base: &str, name: &str| format!("{{root}}/{base}/{name}{rest}");
        slot.template = at(base, token);
        let names: &[&str] = match token {
            "{libretro}" => &NAMES[2..],
            _ => &NAMES[..2],
        };
        let mut old: Vec<String> = Vec::new();
        for base in std::iter::once(base).chain(others.iter().map(String::as_str)) {
            for name in names {
                let template = at(base, name);
                if template != slot.template && !old.contains(&template) {
                    old.push(template);
                }
            }
        }
        if !old.is_empty() {
            fitted.old_slots.insert(*media, old);
        }
    }
    fitted
}

/// `dir` from `root`, `/`-separated; `None` when it cannot be part of a
/// template.
fn below(root: &Path, dir: &Path) -> Option<String> {
    let rel = dir.strip_prefix(root).ok()?;
    let names: Option<Vec<&str>> = rel
        .components()
        .map(|c| match c {
            Component::Normal(name) => name.to_str().filter(|n| !n.contains(['{', '}'])),
            _ => None,
        })
        .collect();
    names.filter(|n| !n.is_empty()).map(|n| n.join("/"))
}

/// A folder of ES-DE's settings, from `root`; `None` when it is not inside
/// (`~` and `%ESPATH%` say nothing here, and a card's own path is another
/// one on this computer).
fn inside(root: &Path, dir: &str) -> Option<String> {
    let dir = Path::new(dir);
    below(root, dir).or_else(|| below(&fs::canonicalize(root).ok()?, dir))
}

/// The `MediaDirectory` of ES-DE's settings in `esde`, unless it is empty
/// (ES-DE's default). A file that is odd says nothing; nothing else of it
/// is kept.
fn media_directory(esde: &Path) -> Option<String> {
    let dir = esde.join("settings");
    let file = dir.join("es_settings.xml");
    let real = |p: &Path| fs::symlink_metadata(p).ok();
    if !real(&dir)?.is_dir() || !real(&file)?.is_file() {
        return None;
    }
    let mut text = String::new();
    let read = fs::File::open(&file)
        .ok()?
        .take(MAX_SETTINGS_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    if read as u64 > MAX_SETTINGS_BYTES {
        return None;
    }
    let mut reader = Reader::from_str(&text);
    let mut found = None;
    loop {
        match reader.read_event().ok()? {
            Event::Empty(e) | Event::Start(e) if e.name().as_ref() == b"string" => {
                let value = |name: &str| {
                    let a = e.try_get_attribute(name).ok()??;
                    Some(a.unescape_value().ok()?.into_owned())
                };
                if value("name").as_deref() == Some("MediaDirectory") {
                    found = value("value");
                }
            }
            Event::DocType(_) => return None,
            Event::Eof => break,
            _ => {}
        }
    }
    found.filter(|dir| !dir.trim().is_empty())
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
