//! What a card uses, told by its marks (devices spec V5, dossier
//! `devices-storage-layouts.md` §10). Only names are looked at, and the
//! root of a storage that was in an Android device is never listed (V11).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde::Serialize;

use super::{list_dir, real_file, Place, PlaceRole};
use crate::profiles::{self, builtin_profiles, Profile};
use crate::systems::SystemDb;

/// The profile only devices have: the consoles of Anbernic that carry
/// Android. Coverly only reads them (spec V19).
pub const ANBERNIC_ANDROID: &str = "anbernic-android";

/// Asked one by one, never listed, when the root has an `Android` folder
/// (spec V11).
pub const ANDROID_NAMES: &[&str] = &[
    "ROMs",
    "Roms",
    "ROMS",
    "roms",
    "Games",
    "ES-DE",
    "RetroArch",
];

/// What says which firmware a card is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Marker {
    Knulli,
    Batocera,
    Muos,
    EsDe,
    RetroArch,
    Onion,
    MinUi,
    GarlicOs,
    AnbernicStock,
    /// No mark of a firmware: only how the folders of the games look.
    Contents,
}

impl Marker {
    fn profile(self) -> &'static str {
        match self {
            // Knulli keeps this profile until it has its own (spec V19).
            Marker::Knulli | Marker::Batocera => "batocera",
            Marker::Muos => "muos",
            Marker::EsDe => "esde",
            Marker::RetroArch => "retroarch",
            Marker::Onion => "onion",
            Marker::MinUi => "minui",
            Marker::GarlicOs => "garlicos",
            Marker::AnbernicStock => "anbernic-stock",
            Marker::Contents => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileGuess {
    Sure {
        profile_id: String,
        because: Marker,
    },
    /// Marks that disagree: the user chooses.
    Several(Vec<(String, Marker)>),
    Unknown,
}

/// What was seen in a folder without looking at any game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Probe {
    pub guess: ProfileGuess,
    /// It is the partition a console starts from: the games are in another.
    pub boot: bool,
    /// It was in an Android device: a reason to choose, never a guess.
    pub android: bool,
    pub places: Vec<Place>,
    pub label: Option<String>,
}

/// A frontend a device may use.
#[derive(Clone, Debug)]
pub struct DeviceProfile {
    pub profile: Profile,
    /// The console somebody tried it on (spec V52).
    pub tried: Option<&'static str>,
}

/// The built-in profiles, and [`ANBERNIC_ANDROID`].
pub fn device_profiles() -> Vec<DeviceProfile> {
    let mut all = builtin_profiles();
    if let Some(stock) = all.iter().find(|p| p.id == "anbernic-stock") {
        let mut android = stock.clone();
        android.id = ANBERNIC_ANDROID.into();
        android.name = "Anbernic Android".into();
        // Where its launcher keeps the covers is not known, nor which
        // folders it names: the ones the scan knows, below the place.
        android.roms_root = String::new();
        android.slots.clear();
        android.host_folders.clear();
        android.known_folders.clear();
        android.emulators.clear();
        all.push(android);
    }
    all.into_iter()
        .map(|profile| DeviceProfile {
            profile,
            tried: None,
        })
        .collect()
}

/// The names of one folder, by their lower case; the exact one wins.
type Names = BTreeMap<String, (String, bool)>;

/// Of the folder `dir` of the storage `root`.
fn names_of(root: &Path, dir: &str) -> io::Result<Names> {
    let mut out = Names::new();
    for entry in list_dir(root, dir)? {
        let entry = entry?;
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if !kind.is_symlink() && !name.starts_with("._") {
            out.insert(name.to_lowercase(), (name, kind.is_dir()));
        }
    }
    Ok(out)
}

/// The storage, as far as it may be looked at.
struct Root<'a> {
    path: &'a Path,
    names: Names,
    android: bool,
}

impl Root<'_> {
    fn open(path: &Path) -> io::Result<Root<'_>> {
        let is_dir = |name: &str| {
            fs::symlink_metadata(path.join(name)).is_ok_and(|m| m.file_type().is_dir())
        };
        if !is_dir("Android") {
            return Ok(Root {
                path,
                names: names_of(path, "")?,
                android: false,
            });
        }
        // The first spelling that answers: FAT gives all of them.
        let mut names = Names::new();
        for name in ANDROID_NAMES.iter().filter(|n| is_dir(n)) {
            names
                .entry(name.to_lowercase())
                .or_insert_with(|| (spelled(path, name), true));
        }
        Ok(Root {
            path,
            names,
            android: true,
        })
    }

    /// The folder `name` of the root, spelled as on the card.
    fn dir(&self, name: &str) -> Option<&str> {
        let (name, is_dir) = self.names.get(&name.to_lowercase())?;
        is_dir.then_some(name.as_str())
    }

    fn file(&self, name: &str) -> bool {
        self.names.get(name).is_some_and(|(_, is_dir)| !is_dir)
    }

    /// The file at `rel` from the root.
    fn has(&self, rel: &str) -> bool {
        real_file(self.path, rel).is_ok()
    }

    /// What is in the folder `name` of the root.
    fn below(&self, name: &str) -> Names {
        self.dir(name)
            .and_then(|n| names_of(self.path, n).ok())
            .unwrap_or_default()
    }

    /// The path `a/b/c` from the root, spelled as on the card.
    fn folder(&self, rel: &str) -> Option<String> {
        let mut parts = rel.split('/');
        let mut out = self.dir(parts.next()?)?.to_string();
        for part in parts {
            let names = names_of(self.path, &out).ok()?;
            let (name, _) = names.get(&part.to_lowercase()).filter(|(_, d)| *d)?;
            out = format!("{out}/{name}");
        }
        Some(out)
    }
}

/// `name` below `root` as the volume spells it: on FAT every spelling of
/// [`ANDROID_NAMES`] answers, and the root is not listed to see which.
pub(super) fn spelled(root: &Path, name: &str) -> String {
    fs::canonicalize(root.join(name))
        .ok()
        .and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()))
        .filter(|real| real.eq_ignore_ascii_case(name))
        .unwrap_or_else(|| name.to_string())
}

/// Looks at the names of `root`, and of the folders its marks are in. An
/// error only when the storage itself cannot be looked at.
pub fn probe(root: &Path, label: Option<&str>) -> io::Result<Probe> {
    let r = Root::open(root)?;
    let roms = games_folder(&r);
    let marks = marks(&r, roms.as_deref());
    let guess = guess(root, &r, &marks);
    let profile = match &guess {
        ProfileGuess::Sure { profile_id, .. } => Some(profile_id.as_str()),
        ProfileGuess::Several(all) => all.first().map(|(id, _)| id.as_str()),
        ProfileGuess::Unknown => None,
    };
    let boot = label.is_some_and(|l| l.eq_ignore_ascii_case("BATOCERA"))
        || r.file("knulli-boot.conf")
        || (r.dir("boot").is_some() && r.below("boot").contains_key("knulli.board"))
        || (r.file("bootlogo.bmp") && roms.is_none() && !has_systems(&r));
    Ok(Probe {
        boot,
        android: r.android,
        places: places(&r, profile, roms),
        label: label.map(str::to_string),
        guess,
    })
}

/// The folders proposed when the user says which frontend it has.
pub fn places_for(root: &Path, profile: &str) -> io::Result<Vec<Place>> {
    let r = Root::open(root)?;
    let roms = games_folder(&r);
    Ok(places(&r, Some(profile), roms))
}

fn has_systems(r: &Root) -> bool {
    let systems = SystemDb::builtin();
    (r.names.values()).any(|(name, is_dir)| *is_dir && systems.resolve_folder(name).is_some())
}

/// The folder of the games, when its name says it.
fn games_folder(r: &Root) -> Option<String> {
    r.dir("roms").or_else(|| r.dir("Games")).map(str::to_string)
}

/// The marks of a firmware that are there, one per profile.
fn marks(r: &Root, roms: Option<&str>) -> Vec<Marker> {
    let mut out = Vec::new();
    let system = r.below("system");
    let external = r.folder("batocera/system");
    if system.contains_key("knulli.conf") {
        out.push(Marker::Knulli);
    } else if system.contains_key("batocera.conf")
        || external.is_some_and(|d| r.has(&format!("{d}/batocera.conf")))
    {
        out.push(Marker::Batocera);
    }
    if r.dir("MUOS").is_some() || (r.dir("ROMS").is_some() && r.dir("ARCHIVE").is_some()) {
        out.push(Marker::Muos);
    }
    if is_esde(r, roms) {
        out.push(Marker::EsDe);
    }
    let retroarch = r.below("RetroArch");
    if ["playlists", "saves", "thumbnails"]
        .iter()
        .any(|n| retroarch.get(*n).is_some_and(|(_, d)| *d))
    {
        out.push(Marker::RetroArch);
    }
    if r.dir(".tmp_update").is_some() || r.folder("Saves/CurrentProfile").is_some() {
        out.push(Marker::Onion);
    }
    if r.dir(".system").is_some() && r.dir(".userdata").is_some() {
        out.push(Marker::MinUi);
    }
    if r.dir("CFW").is_some() && r.dir("Roms").is_some() && r.dir("BIOS").is_some() {
        out.push(Marker::GarlicOs);
    }
    // With `dmenu.bin` it is the first card of a console that starts MinUI
    // from the second one.
    if (r.dir("anbernic").is_some() && !r.file("dmenu.bin"))
        || r.dir("saves_RA").is_some()
        || r.dir("states_RA").is_some()
    {
        out.push(Marker::AnbernicStock);
    }
    out
}

/// `ES-DE/` with its settings, or the lists it leaves among the games: its
/// own folder is often in the memory of the console.
fn is_esde(r: &Root, roms: Option<&str>) -> bool {
    let own = r.dir("ES-DE");
    if own.is_some_and(|d| r.has(&format!("{d}/settings/es_settings.xml"))) {
        return true;
    }
    let Some(games) = roms else {
        return false;
    };
    r.has(&format!("{games}/systems.txt"))
        || names_of(r.path, games).is_ok_and(|names| {
            (names.values()).any(|(name, d)| *d && r.has(&format!("{games}/{name}/systeminfo.txt")))
        })
}

/// A mark beats how the folders look; `detect` alone needs 30 points.
fn guess(root: &Path, r: &Root, marks: &[Marker]) -> ProfileGuess {
    let sure = |id: &str, because| ProfileGuess::Sure {
        profile_id: id.to_string(),
        because,
    };
    match marks {
        [one] => return sure(one.profile(), *one),
        [_, _, ..] => {
            let named = marks.iter().map(|m| (m.profile().to_string(), *m));
            return ProfileGuess::Several(named.collect());
        }
        [] => {}
    }
    if r.android {
        // `detect` would list the root.
        return ProfileGuess::Unknown;
    }
    let mut found = profiles::detect(root);
    // That first card of MinUI again (see `marks`).
    found.retain(|d| d.profile_id != "anbernic-stock" || !r.file("dmenu.bin"));
    let best = found.first().map_or(0, |d| d.score);
    let first: Vec<_> = found.iter().take_while(|d| d.score == best).collect();
    match first.as_slice() {
        [one] if best >= 30 => sure(&one.profile_id, Marker::Contents),
        [_, _, ..] if best >= 30 => ProfileGuess::Several(
            first
                .iter()
                .map(|d| (d.profile_id.clone(), Marker::Contents))
                .collect(),
        ),
        _ => ProfileGuess::Unknown,
    }
}

/// The folders proposed for `profile`, as the card spells them. The ones of
/// saves are only named: nothing looks inside (spec V6).
fn places(r: &Root, profile: Option<&str>, roms: Option<String>) -> Vec<Place> {
    let of_profile = profile
        .and_then(|id| builtin_profiles().into_iter().find(|p| p.id == id))
        .and_then(|p| r.dir(&p.roms_root).map(str::to_string));
    let mut out = vec![(PlaceRole::Roms, of_profile.or(roms).unwrap_or_default())];
    let (saves, states): (&[&str], &[&str]) = match profile {
        Some("muos") => (&["MUOS/save"], &[]),
        Some("batocera") => (&["saves"], &[]),
        Some("onion" | "garlicos") => (
            &["Saves/CurrentProfile/saves"],
            &["Saves/CurrentProfile/states"],
        ),
        Some("minui") => (&["Saves"], &[]),
        Some("retroarch" | "esde") => (&["RetroArch/saves"], &["RetroArch/states"]),
        Some("anbernic-stock") => (&["saves_RA", "save"], &["states_RA"]),
        _ => (&[], &[]),
    };
    for (role, all) in [(PlaceRole::Saves, saves), (PlaceRole::States, states)] {
        out.extend(
            (all.iter())
                .find_map(|rel| r.folder(rel))
                .map(|p| (role, p)),
        );
    }
    out.into_iter()
        .map(|(role, rel_path)| Place {
            role,
            emulator: String::new(),
            rel_path,
            by_user: false,
        })
        .collect()
}
