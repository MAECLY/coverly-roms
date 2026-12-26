//! Art status: which media each ROM has, and art no ROM uses.
//!
//! [`resolve_art`] renders every slot of the profile for every scanned ROM
//! and looks the expected file up in a per-directory index built once
//! (one `read_dir` per directory, never an `exists()` per ROM and
//! extension). Folder names, file stems and extensions all match
//! case-insensitively, and an image with another extension (`.jpg` where
//! the profile writes `.png`) counts as present. Names are compared in
//! Unicode NFC, so `é` written decomposed (NFD, as some macOS tools do)
//! matches a precomposed `é`. Read-only.
//!
//! The art slots of a game's updates and DLC ([`children`], part C D10)
//! are claimed too: `<stem>-icon` and `<stem>-banner` in the `.media/`
//! beside every child and every orphan update or DLC entry are never
//! reported as orphan images.

pub mod children;
pub mod choices;
pub mod misplaced;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::profiles::{art_folder, render, ImageFormat, Media, MediaSlot, Profile, TemplateVars};
use crate::scan::{LibraryScan, RomEntry, ScanWarning, SystemScan};
use crate::systems::{System, SystemDb};

/// Image extensions accepted as art, in preference order after the slot's
/// own format.
pub(crate) const IMAGE_EXTS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

/// Batocera cover postfix and the alternative it also accepts (§16.8).
const COVER_POSTFIX: &str = "-image";
const COVER_POSTFIX_ALT: &str = "-thumb";

/// Every postfix Batocera's ES scraper writes to the flat `images/` folder
/// (`Scraper.cpp`, `getSaveAsPath`), plus the profile's own. When a slot
/// expects `<stem>-<one of these>`, all of them belong to the ROM, so the
/// marquee, fanart, wheel... of a game are never reported as orphans.
const BATOCERA_POSTFIXES: [&str; 13] = [
    "image",
    "thumb",
    "marquee",
    "fanart",
    "boxback",
    "box",
    "wheel",
    "titleshot",
    "map",
    "cartridge",
    "bezel",
    "screenshot",
    "titlescreen",
];

/// State of one media for one ROM.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum ArtState {
    /// An image exists, at `path` (spelled as on disk).
    Present {
        /// The art file.
        path: PathBuf,
    },
    /// The profile can store this media but no image exists.
    Missing,
    /// The profile cannot store this media for this ROM.
    Unsupported,
}

/// Art status of one ROM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RomArt {
    /// The ROM.
    pub rom: RomEntry,
    /// State of each requested media.
    pub art: BTreeMap<Media, ArtState>,
}

/// A picture in a place the frontend does not read (devices spec V18).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Misplaced {
    /// The game it is of.
    pub rom: PathBuf,
    pub media: Media,
    /// The picture, spelled as on disk.
    pub from: PathBuf,
    /// Where the frontend looks for it, in the same format.
    pub to: PathBuf,
    /// The box a larger one is reduced to on the way, for a frontend that
    /// shows pictures at their own size.
    pub fit: Option<(u32, u32)>,
}

/// Art status of one system folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemArt {
    /// The system folder as scanned, with `roms` left empty (they are in
    /// [`SystemArt::roms`]).
    pub scan: SystemScan,
    /// Every ROM of the folder with its art states, in scan order.
    pub roms: Vec<RomArt>,
    /// Pictures of its games that are where an earlier version wrote them,
    /// which the frontend does not read, in scan order. They count as
    /// present.
    pub misplaced: Vec<Misplaced>,
    /// Images in this system's art folders that belong to no ROM, sorted.
    /// AppleDouble twins and hidden files are never orphans.
    pub orphans: Vec<PathBuf>,
    /// Art folders (or folders on the way to them) that could not be read,
    /// so their art counts as missing. Folders the library scan walks are
    /// left out: the scan already reports them.
    pub warnings: Vec<ScanWarning>,
}

/// Resolves the state of each of `media` for every ROM of `scan`, laid out
/// as `profile`, plus the orphan art of each system.
///
/// A media the profile has no slot for, or whose template needs a libretro
/// name the system lacks, is [`ArtState::Unsupported`]. Orphans are images
/// in the folders the profile's slots point to whose name matches no ROM of
/// the library for any slot (for Batocera, any scraper postfix of a ROM
/// counts; for a multi-file game, the name of any disc or track counts too);
/// a folder shared by several system folders
/// reports its orphans under the first one.
pub fn resolve_art(
    scan: &LibraryScan,
    profile: &Profile,
    systems: &SystemDb,
    media: &[Media],
) -> Vec<SystemArt> {
    let slots: Vec<(Media, &MediaSlot)> = Media::ALL
        .iter()
        .filter_map(|&m| profile.slot(m).map(|slot| (m, slot)))
        .collect();
    let mut index = DirIndex::new(&scan.root);
    // (resolved art folder, lowercase stem) of every expected image.
    let mut claimed: HashSet<(PathBuf, String)> = HashSet::new();
    // (rendered folder, lowercase stem) of child art slots (D10 b),
    // claimed at the end only if that folder turned out to be an art
    // folder: no folder is read for them.
    let mut child_claims: Vec<(PathBuf, String)> = Vec::new();
    let mut result = Vec::with_capacity(scan.systems.len());
    let mut art_dirs: Vec<Vec<PathBuf>> = Vec::with_capacity(scan.systems.len());

    for system_scan in &scan.systems {
        let system = system_scan
            .system_id
            .as_deref()
            .and_then(|id| systems.get(id));
        let mut dirs: Vec<PathBuf> = Vec::new();
        let mut roms = Vec::with_capacity(system_scan.roms.len());
        let mut misplaced = Vec::new();

        // Older places with nothing to look for: the folder is not there, or
        // the place is the one of a template before it.
        let mut idle: HashSet<&str> = HashSet::new();

        if let Some(system) = system {
            for &(m, slot) in &slots {
                let mut seen: Vec<PathBuf> = Vec::new();
                for (n, template) in templates(profile, m, slot).enumerate() {
                    let base = Path::new("");
                    let place = expected(scan, profile, system_scan, system, template, base, "x");
                    let Some(place) = place else { continue };
                    let dir = index.resolve(&place.dir);
                    if subfolders_last(template) {
                        if n > 0 && (dir.is_none() || seen.contains(&place.path)) {
                            idle.insert(template);
                        }
                        seen.push(place.path);
                    }
                    // Folders where art of ROM-less (sub)folders would live too.
                    if let Some(dir) = dir {
                        push_unique(&mut dirs, dir);
                    }
                }
            }
        }

        for rom in &system_scan.roms {
            let mut art = BTreeMap::new();
            for &m in media {
                art.insert(m, ArtState::Unsupported);
            }
            if let Some(system) = system {
                for &(m, slot) in &slots {
                    // Where the frontend looks, then the older places.
                    let mut state = ArtState::Unsupported;
                    let mut to = None;
                    for (n, template) in templates(profile, m, slot).enumerate() {
                        let old = n > 0;
                        if old && idle.contains(template) {
                            continue;
                        }
                        let Some(want) = expected(
                            scan,
                            profile,
                            system_scan,
                            system,
                            template,
                            &rom.rel_dir,
                            &rom.stem,
                        ) else {
                            continue;
                        };
                        let found = index.resolve(&want.dir).and_then(|dir| {
                            for stem in want.stems.iter().chain(&want.claims) {
                                claimed.insert((dir.clone(), stem.clone()));
                            }
                            push_unique(&mut dirs, dir.clone());
                            index.find(&dir, &want.stems, slot.format)
                        });
                        if !old {
                            state = ArtState::Missing;
                            to = Some(want.path);
                        }
                        let Some(path) = found else { continue };
                        if matches!(state, ArtState::Present { .. })
                            || (old
                                && has_twin(
                                    &mut index,
                                    profile,
                                    &system_scan.dir,
                                    system,
                                    template,
                                    &rom.rel_dir,
                                    &rom.stem,
                                ))
                        {
                            continue;
                        }
                        if let Some(to) = to.as_ref().filter(|_| old && !profile.art_elsewhere) {
                            if art.contains_key(&m) {
                                misplaced.push(Misplaced {
                                    rom: rom.path.clone(),
                                    media: m,
                                    to: like(to, &path),
                                    from: path.clone(),
                                    fit: slot.max_size.filter(|_| own_size(profile, m)),
                                });
                            }
                        }
                        state = ArtState::Present { path };
                    }
                    if let Some(entry) = art.get_mut(&m) {
                        *entry = state;
                    }
                    // Art named after a disc or track of a multi-file game
                    // belongs to the game: never an orphan, never its art.
                    for companion in &rom.companions {
                        let Some(stem) = companion.file_stem() else {
                            continue;
                        };
                        let stem = stem.to_string_lossy();
                        for template in templates(profile, m, slot) {
                            let Some(expected) = expected(
                                scan,
                                profile,
                                system_scan,
                                system,
                                template,
                                &rom.rel_dir,
                                &stem,
                            ) else {
                                continue;
                            };
                            if let Some(dir) = index.resolve(&expected.dir) {
                                for stem in expected.stems.into_iter().chain(expected.claims) {
                                    claimed.insert((dir.clone(), stem));
                                }
                            }
                        }
                    }
                }
            }
            claim_child_slots(rom, &mut child_claims);
            roms.push(RomArt {
                rom: rom.clone(),
                art,
            });
        }

        let mut warnings = Vec::new();
        take_failures(&mut index, scan, profile, &mut warnings);
        result.push(SystemArt {
            scan: SystemScan {
                roms: Vec::new(),
                ..system_scan.clone()
            },
            roms,
            misplaced,
            orphans: Vec::new(),
            warnings,
        });
        art_dirs.push(dirs);
    }

    for (dir, stem) in child_claims {
        if let Some(Some(dir)) = index.resolved.get(&dir) {
            claimed.insert((dir.clone(), stem));
        }
    }

    let mut owned: HashSet<PathBuf> = HashSet::new();
    for (system_art, dirs) in result.iter_mut().zip(art_dirs) {
        for dir in dirs {
            if !owned.insert(dir.clone()) {
                continue;
            }
            for image in index.images(&dir) {
                if !claimed.contains(&(dir.clone(), image.stem.clone())) {
                    system_art.orphans.push(image.path.clone());
                }
            }
        }
        system_art.orphans.sort();
        take_failures(&mut index, scan, profile, &mut system_art.warnings);
    }
    result
}

/// Records the child art slot stems (`<stem>-icon`, `<stem>-banner`,
/// lowercase) of every child of `rom`, and of `rom` itself when it is an
/// orphan update or DLC, in the `.media/` beside each (D10 b).
fn claim_child_slots(rom: &RomEntry, claims: &mut Vec<(PathBuf, String)>) {
    let mut claim = |parent: Option<&Path>, stem: &str| {
        let Some(parent) = parent else {
            return;
        };
        let dir = parent.join(children::CHILD_MEDIA_DIR);
        for media in children::ChildMedia::ALL {
            let name = format!("{stem}{}", media.file_suffix());
            let slot_stem = name.strip_suffix(".png").unwrap_or(&name);
            claims.push((dir.clone(), key(slot_stem)));
        }
    };
    if rom.role.is_some() {
        claim(rom.path.parent(), &rom.stem);
    }
    for child in &rom.children {
        if let Some(stem) = children::child_stem(&child.path) {
            claim(child.path.parent(), &stem);
        }
    }
}

/// Moves the folders `index` failed to read since the last call into
/// `warnings`. Each folder is read once, so its failure is reported under
/// the first system that needed it.
fn take_failures(
    index: &mut DirIndex,
    scan: &LibraryScan,
    profile: &Profile,
    warnings: &mut Vec<ScanWarning>,
) {
    for (path, message) in index.failures.drain(..) {
        if !walked_by_scan(scan, profile, &path) {
            warnings.push(ScanWarning {
                path,
                message,
                missing_reference: false,
            });
        }
    }
}

/// Whether the library scan walks `dir` (and so already reports it when it
/// cannot be read): the library root, the ROMs root, and folders inside a
/// known system folder that are not art folders.
fn walked_by_scan(scan: &LibraryScan, profile: &Profile, dir: &Path) -> bool {
    if dir == scan.root {
        return true;
    }
    scan.systems.iter().any(|system_scan| {
        if system_scan.dir.parent() == Some(dir) {
            return true;
        }
        if system_scan.system_id.is_none() {
            return false;
        }
        dir.strip_prefix(&system_scan.dir).is_ok_and(|rel| {
            !rel.components().any(|c| {
                let name = c.as_os_str().to_string_lossy();
                profile
                    .art_dir_names
                    .iter()
                    .any(|art| eq_ignore_case(art, &name))
            })
        })
    })
}

/// Where a slot expects the art of one ROM.
struct Expected {
    /// The image, as rendered.
    path: PathBuf,
    /// Folder of the image, as rendered.
    dir: PathBuf,
    /// Accepted file stems, lowercase, in preference order.
    stems: Vec<String>,
    /// Further stems, lowercase, that belong to the ROM (never orphans) but
    /// do not count as this slot's art.
    claims: Vec<String>,
}

/// Where the profile stores `media` for the ROM `rel_dir`/`stem` of
/// `system` (whose folder is `system_dir`), or `None` when the profile
/// cannot store that media or the template needs a libretro name or an
/// art folder the system lacks. The path is rendered, not checked against the disk.
pub fn target_path(
    root: &Path,
    profile: &Profile,
    system_dir: &Path,
    system: &System,
    rel_dir: &Path,
    stem: &str,
    media: Media,
) -> Option<PathBuf> {
    render_slot(
        root,
        profile,
        system_dir,
        system,
        &profile.slot(media)?.template,
        rel_dir,
        stem,
    )
}

/// Where a slot that sanitises names (`{libretro_stem}`, RetroArch) put
/// `media` for this ROM before names were sanitised: the same path under
/// `{stem}`. Such a file is not the slot's art (RetroArch never finds it)
/// but it belongs to the ROM. `None` when the slot does not sanitise or
/// both names are the same.
pub fn unsanitised_target_path(
    root: &Path,
    profile: &Profile,
    system_dir: &Path,
    system: &System,
    rel_dir: &Path,
    stem: &str,
    media: Media,
) -> Option<PathBuf> {
    let template = &profile.slot(media)?.template;
    if !template.contains("{libretro_stem}") {
        return None;
    }
    let old = render_slot(
        root,
        profile,
        system_dir,
        system,
        &template.replace("{libretro_stem}", "{stem}"),
        rel_dir,
        stem,
    )?;
    let new = target_path(root, profile, system_dir, system, rel_dir, stem, media)?;
    (old != new).then_some(old)
}

/// The template of `slot`, then the older ones of its media.
fn templates<'a>(
    profile: &'a Profile,
    media: Media,
    slot: &'a MediaSlot,
) -> impl Iterator<Item = &'a str> {
    let old = profile.old_slots.get(&media).into_iter().flatten();
    std::iter::once(&slot.template)
        .chain(old)
        .map(String::as_str)
}

/// Whether the frontend shows the picture of `media` as large as it is, so
/// that a cover of an earlier version would hide the list of games. Only
/// muOS, with its factory settings; ES-DE and RetroArch scale.
pub fn own_size(profile: &Profile, media: Media) -> bool {
    profile.id == "muos" && media.is_legacy()
}

/// Whether the folder of `template` without subfolders holds the ones of
/// every game: `{rel_dir}`, if it is there, is its last folder.
fn subfolders_last(template: &str) -> bool {
    template
        .rsplit_once('/')
        .is_some_and(|(dir, _)| match dir.split_once("{rel_dir}") {
            Some((_, after)) => after.is_empty(),
            None => true,
        })
}

/// `path` with the extension of `like`.
fn like(path: &Path, like: &Path) -> PathBuf {
    match like.extension() {
        Some(ext) => path.with_extension(ext),
        None => path.to_path_buf(),
    }
}

/// Whether an old place under Coverly's id is the right one for another
/// game: ES-DE has both `megadrive` and `genesis`, and the picture of
/// `megadrive/Sonic` is not that of `genesis/Sonic`. The twin is looked for
/// on disk: `scan` may hold a few games only.
fn has_twin(
    index: &mut DirIndex,
    profile: &Profile,
    system_dir: &Path,
    system: &System,
    template: &str,
    rel_dir: &Path,
    stem: &str,
) -> bool {
    // A layout that names no folders takes the ones of the games.
    let listed = (profile.known_folders.iter()).any(|k| k.eq_ignore_ascii_case(&system.id))
        || (profile.known_folders.is_empty() && profile.art_folders.is_empty());
    let own = system_dir
        .file_name()
        .is_some_and(|n| eq_ignore_case(&n.to_string_lossy(), &system.id));
    if !template.contains("{system_id}") || !listed || own {
        return false;
    }
    let Some(roms) = system_dir.parent() else {
        return false;
    };
    index
        .resolve(&roms.join(&system.id).join(rel_dir))
        .is_some_and(|dir| index.names(&dir).contains(&key(stem)))
}

/// The pictures where earlier versions wrote them ([`Profile::old_slots`]),
/// each folder read once.
#[derive(Debug)]
pub struct OldFiles {
    index: DirIndex,
}

impl OldFiles {
    pub fn new(root: &Path) -> Self {
        OldFiles {
            index: DirIndex::new(root),
        }
    }

    /// The files of `media` of the ROM `rel_dir`/`stem` still in an older
    /// place, newest place first: what a new picture replaces, and what
    /// leaves with the game. None when the frontend keeps its art
    /// elsewhere: nothing is known of what it reads. A folder that a link
    /// makes the right one is not an older place.
    pub fn of(
        &mut self,
        profile: &Profile,
        system_dir: &Path,
        system: &System,
        rel_dir: &Path,
        stem: &str,
        media: Media,
    ) -> Vec<PathBuf> {
        let mut found = self.all(profile, system_dir, system, rel_dir, stem, media);
        let index = &mut self.index;
        found.retain(|(_, template)| {
            !has_twin(index, profile, system_dir, system, template, rel_dir, stem)
        });
        found.into_iter().map(|(file, _)| file).collect()
    }

    /// [`OldFiles::of`] and the pictures that are right for a game of the
    /// same name in another folder of the system, each with its template.
    /// The game shows them once that other one is gone.
    pub fn all(
        &mut self,
        profile: &Profile,
        system_dir: &Path,
        system: &System,
        rel_dir: &Path,
        stem: &str,
        media: Media,
    ) -> Vec<(PathBuf, String)> {
        let (Some(slot), false) = (profile.slot(media), profile.art_elsewhere) else {
            return Vec::new();
        };
        if !profile.old_slots.contains_key(&media) {
            return Vec::new();
        }
        let index = &mut self.index;
        let root = index.root.clone();
        let render = |index: &mut DirIndex, template: &str| {
            let path = render_slot(&root, profile, system_dir, system, template, rel_dir, stem)?;
            let dir = index.resolve(path.parent()?)?;
            Some((dir, key(&path.file_stem()?.to_string_lossy())))
        };
        let now = render(index, &slot.template);
        // Where the right place really is, and its picture.
        let real_now = now.as_ref().and_then(|(dir, name)| {
            let file = index.find(dir, std::slice::from_ref(name), slot.format);
            let file = file.and_then(|f| fs::canonicalize(f).ok());
            Some((fs::canonicalize(dir).ok()?, name.clone(), file))
        });
        let mut seen: Vec<PathBuf> = Vec::new();
        let mut out: Vec<(PathBuf, String)> = Vec::new();
        for template in templates(profile, media, slot).skip(1) {
            let at = render(index, template).filter(|at| now.as_ref() != Some(at));
            let Some((dir, name)) = at else { continue };
            let Some(file) = index.find(&dir, std::slice::from_ref(&name), slot.format) else {
                continue;
            };
            let Ok(real) = fs::canonicalize(&file) else {
                continue;
            };
            let same = real_now.as_ref().is_some_and(|(at, now, picture)| {
                picture.as_ref() == Some(&real)
                    || (*now == name && fs::canonicalize(&dir).is_ok_and(|dir| dir == *at))
            });
            if !same && !seen.contains(&real) {
                seen.push(real);
                out.push((file, template.to_string()));
            }
        }
        out
    }
}

/// Renders a slot `template` for the ROM `rel_dir`/`stem`: `None` when
/// the template needs a libretro name or an art folder the system lacks.
/// `rel_dir` is used
/// only when the profile mirrors subfolders.
fn render_slot(
    root: &Path,
    profile: &Profile,
    system_dir: &Path,
    system: &System,
    template: &str,
    rel_dir: &Path,
    stem: &str,
) -> Option<PathBuf> {
    if template.contains("{libretro}") && system.libretro.is_none() {
        return None;
    }
    let folder = if template.contains("{system_folder}") {
        Some(art_folder(profile, system, system_dir)?)
    } else {
        None
    };
    let rel_dir = if profile.mirror_subdirs {
        rel_dir
    } else {
        Path::new("")
    };
    Some(render(
        template,
        &TemplateVars {
            root,
            system_dir,
            rel_dir,
            stem,
            system_id: &system.id,
            system_folder: folder.as_deref(),
            libretro: system.libretro.as_deref(),
        },
    ))
}

/// Renders a slot's `template` for a ROM at `rel_dir`/`stem`, or `None`
/// when it needs a name the system lacks.
fn expected(
    scan: &LibraryScan,
    profile: &Profile,
    system_scan: &SystemScan,
    system: &System,
    template: &str,
    rel_dir: &Path,
    stem: &str,
) -> Option<Expected> {
    let path = render_slot(
        &scan.root,
        profile,
        &system_scan.dir,
        system,
        template,
        rel_dir,
        stem,
    )?;
    let dir = path.parent()?.to_path_buf();
    let file_stem = key(&path.file_stem()?.to_string_lossy());
    let mut stems = vec![file_stem.clone()];
    if let Some(base) = file_stem.strip_suffix(COVER_POSTFIX) {
        stems.push(format!("{base}{COVER_POSTFIX_ALT}"));
    }
    let rom_stem = key(stem);
    let batocera = file_stem
        .strip_prefix(rom_stem.as_str())
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|postfix| BATOCERA_POSTFIXES.contains(&postfix));
    let mut claims: Vec<String> = if batocera {
        BATOCERA_POSTFIXES
            .iter()
            .map(|postfix| format!("{rom_stem}-{postfix}"))
            .collect()
    } else {
        Vec::new()
    };
    // A RetroArch thumbnail written before names were sanitised (under
    // `{stem}`, where the slot now says `{libretro_stem}`) is never found
    // by RetroArch, so it is not this slot's art and a fill writes the
    // sanitised name; but it is the ROM's, never an orphan, and it is left
    // where it is.
    if template.contains("{libretro_stem}") {
        let unsanitised = template.replace("{libretro_stem}", "{stem}");
        let old = render_slot(
            &scan.root,
            profile,
            &system_scan.dir,
            system,
            &unsanitised,
            rel_dir,
            stem,
        )
        .and_then(|p| p.file_stem().map(|s| key(&s.to_string_lossy())));
        if let Some(old) = old.filter(|old| !stems.contains(old) && !claims.contains(old)) {
            claims.push(old);
        }
    }
    Some(Expected {
        path,
        dir,
        stems,
        claims,
    })
}

fn push_unique(dirs: &mut Vec<PathBuf>, dir: PathBuf) {
    if !dirs.contains(&dir) {
        dirs.push(dir);
    }
}

/// An image file of an indexed folder.
#[derive(Debug)]
struct Image {
    /// File stem, lowercase NFC (see [`key`]).
    stem: String,
    /// Extension, lowercase.
    ext: String,
    /// The file, spelled as on disk.
    path: PathBuf,
}

/// The entries of one folder, read once.
#[derive(Debug, Default)]
struct Listing {
    /// Sub-folder names as on disk.
    dirs: Vec<String>,
    /// Image files, sorted by name.
    images: Vec<Image>,
    /// Lowercase stem -> indexes into `images`.
    by_stem: HashMap<String, Vec<usize>>,
}

/// Lazily built index of folders below the library root, with
/// case-insensitive folder resolution.
#[derive(Debug)]
struct DirIndex {
    root: PathBuf,
    /// Rendered folder -> folder as on disk (`None`: does not exist).
    resolved: HashMap<PathBuf, Option<PathBuf>>,
    /// Folder as on disk -> its listing.
    listings: HashMap<PathBuf, Listing>,
    /// Folder of games -> the [`key`] of every name in it, whole and
    /// without its extension.
    names: HashMap<PathBuf, HashSet<String>>,
    /// Folders that could not be read (listed as empty), with the error,
    /// not yet taken by [`take_failures`].
    failures: Vec<(PathBuf, String)>,
}

impl DirIndex {
    fn new(root: &Path) -> DirIndex {
        DirIndex {
            root: root.to_path_buf(),
            resolved: HashMap::new(),
            listings: HashMap::new(),
            names: HashMap::new(),
            failures: Vec::new(),
        }
    }

    /// The on-disk spelling of `dir`, matching each component below the
    /// library root case-insensitively (the exact spelling wins).
    fn resolve(&mut self, dir: &Path) -> Option<PathBuf> {
        if let Some(cached) = self.resolved.get(dir) {
            return cached.clone();
        }
        let found = if dir == self.root || !dir.starts_with(&self.root) {
            dir.is_dir().then(|| dir.to_path_buf())
        } else {
            match (dir.parent(), dir.file_name()) {
                (Some(parent), Some(name)) => {
                    let name = name.to_string_lossy().into_owned();
                    self.resolve(parent).and_then(|parent| {
                        let listing = self.listing(&parent);
                        listing
                            .dirs
                            .iter()
                            .find(|d| **d == name)
                            .or_else(|| listing.dirs.iter().find(|d| eq_ignore_case(d, &name)))
                            .map(|d| parent.join(d))
                    })
                }
                _ => dir.is_dir().then(|| dir.to_path_buf()),
            }
        };
        self.resolved.insert(dir.to_path_buf(), found.clone());
        found
    }

    /// The listing of an on-disk folder, read on first use. Unreadable
    /// folders list as empty and are recorded in `failures`.
    fn listing(&mut self, dir: &Path) -> &Listing {
        let failures = &mut self.failures;
        self.listings.entry(dir.to_path_buf()).or_insert_with(|| {
            read_listing(dir).unwrap_or_else(|err| {
                failures.push((dir.to_path_buf(), format!("cannot read: {err}")));
                Listing::default()
            })
        })
    }

    /// The best image in `dir` whose stem is one of `stems` (preference
    /// order), preferring the slot's own format, then [`IMAGE_EXTS`] order.
    fn find(&mut self, dir: &Path, stems: &[String], format: ImageFormat) -> Option<PathBuf> {
        let own = match format {
            ImageFormat::Png => "png",
            ImageFormat::Jpg => "jpg",
        };
        let rank = |ext: &str| {
            if ext == own {
                0
            } else {
                1 + IMAGE_EXTS.iter().position(|e| *e == ext).unwrap_or(0)
            }
        };
        let listing = self.listing(dir);
        stems.iter().find_map(|stem| {
            listing.by_stem.get(stem).and_then(|indexes| {
                indexes
                    .iter()
                    .map(|&i| &listing.images[i])
                    .min_by_key(|image| rank(&image.ext))
                    .map(|image| image.path.clone())
            })
        })
    }

    /// The names in a folder of games, read on first use.
    fn names(&mut self, dir: &Path) -> &HashSet<String> {
        self.names.entry(dir.to_path_buf()).or_insert_with(|| {
            let mut out = HashSet::new();
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = PathBuf::from(entry.file_name());
                if let Some(stem) = name.file_stem() {
                    out.insert(key(&stem.to_string_lossy()));
                }
                out.insert(key(&name.to_string_lossy()));
            }
            out
        })
    }

    /// Every image of an on-disk folder.
    fn images(&mut self, dir: &Path) -> &[Image] {
        &self.listing(dir).images
    }
}

fn read_listing(dir: &Path) -> std::io::Result<Listing> {
    let mut listing = Listing::default();
    let entries = fs::read_dir(dir)?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        // Follow symlinks: a linked folder or image counts like a real one.
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            listing.dirs.push(name);
            continue;
        }
        // AppleDouble twins (`._x.png`) and hidden files are never art.
        if !meta.is_file() || name.starts_with('.') {
            continue;
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !IMAGE_EXTS.contains(&ext.as_str()) {
            continue;
        }
        let stem = path
            .file_stem()
            .map(|s| key(&s.to_string_lossy()))
            .unwrap_or_default();
        listing.images.push(Image { stem, ext, path });
    }
    listing.dirs.sort();
    listing.images.sort_by(|a, b| a.path.cmp(&b.path));
    for (i, image) in listing.images.iter().enumerate() {
        listing
            .by_stem
            .entry(image.stem.clone())
            .or_default()
            .push(i);
    }
    Ok(listing)
}

/// Comparison key of a name: lowercase, Unicode NFC.
fn key(name: &str) -> String {
    name.to_lowercase().nfc().collect()
}

fn eq_ignore_case(a: &str, b: &str) -> bool {
    a == b || key(a) == key(b)
}
