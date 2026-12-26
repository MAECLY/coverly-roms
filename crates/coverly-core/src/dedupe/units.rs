//! Units: what a duplicate is made of (duplicates spec §5.1). A unit is one
//! playable thing (a ROM, a zip, an arcade set, a disc set) and every file
//! that belongs to it.
//!
//! Units are built from a library scan ([`units_from_scan`]) or from the
//! organise facts of a pile ([`units_from_facts`]). Everything that must
//! never take part in a group is set aside here, before any key is read:
//! out-of-scope folders, the quarantine, BIOS files wherever they are,
//! files that are not ROMs, links and archives holding several games.
//! No name ever joins two units; a name may only exclude one.

use std::collections::{HashMap, HashSet};
use std::fs::{self, Metadata};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::archive::detect::by_extension;
use crate::game_folder::{ChildRole, FixedFolder};
use crate::identify::dat::DatGame;
use crate::identify::sniff::{
    sniff, sniff_switch_first, ContainerMagic, FileAt, NotARom, ReadAt, SliceAt,
};
use crate::organize::evidence::Facts;
use crate::organize::inspect::{ArchiveIssue, Container};
use crate::organize::walk::{FOLDER_GAME_SYSTEMS, FOLDER_PER_GAME_SYSTEMS};
use crate::profiles::Profile;
use crate::scan::classify::{extension, is_bios_name, is_partial_download, is_skipped_entry};
use crate::scan::packed::{judge, Inside};
use crate::scan::Packed;
use crate::scan::{ChildEntry, LibraryScan, RomEntry, ScanOptions};
use crate::systems::{System, SystemDb};

use super::source::{EntryListing, ListedEntry};
use super::UnitRef;

/// Folder names that are out of scope at any depth (spec §5.1, hard rule
/// 10), compared case-insensitively. The profile's art folders are added
/// by [`UnitOptions::for_profile`].
pub const OUT_OF_SCOPE_DIRS: [&str; 5] = ["ports", "bios", "apps", "saves", "states"];

/// Soft-patch extensions: a same-stem patch changes what the ROM plays.
const PATCH_EXTS: [&str; 5] = ["ips", "bps", "ups", "xdelta", "ppf"];

/// Bytes read to check that a file is what its extension says.
const MAGIC_PROBE: usize = 512;

/// The shape of a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum UnitKind {
    /// One loose ROM file.
    Single,
    /// An archive of any format (zip, 7z, rar, tar, a compressor) with one
    /// ROM inside. The name is kept for plan v1.
    Zip,
    /// An arcade set (an archive named after the set).
    Arcade,
    /// A cue/gdi/ccd sheet and its tracks.
    DiscSet,
    /// A CHD image.
    Chd,
    /// A single-file disc image: pbp, cso, rvz, iso.
    Image,
    /// An m3u playlist over several discs.
    MultiDisc,
    /// A folder game (systems batch 2 D26): `primary` is the folder, never
    /// read as a file. Its title id or tree groups it, and it is set aside
    /// whole (adjustments spec D19).
    Folder,
}

/// One playable thing and every file that belongs to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    /// Index in [`UnitSet::units`].
    pub id: usize,
    /// System id (from the system folder or the organise identification).
    pub system: String,
    /// The file that stands for the unit (the m3u, the cue, the zip, the
    /// ROM).
    pub primary: PathBuf,
    /// Every file of the unit, `primary` first. Soft patches are not here.
    pub files: Vec<PathBuf>,
    pub kind: UnitKind,
    /// Bytes on disk of every file in `files`.
    pub size: u64,
    /// Size of the game data when known without decoding (a loose ROM, the
    /// one entry of a zip, the entries of an arcade set); `None` for sets
    /// and compressed images. Headers are not taken off here.
    pub payload_size: Option<u64>,
    /// Modification time of `primary`, nanoseconds since the Unix epoch.
    pub mtime_ns: i64,
    /// File id (inode) of `primary`, where the platform has one.
    pub file_id: Option<u64>,
    /// Same-stem soft patches (`.ips`, `.bps`, `.ups`, `.xdelta`, `.ppf`)
    /// beside `primary`.
    pub patches: Vec<PathBuf>,
    /// Folder of `primary` relative to its system folder.
    pub rel_dir: PathBuf,
    /// File name of `primary` without its extension.
    pub stem: String,
    /// Lowercase extension of `primary`, without the dot.
    pub ext: String,
    /// Already in a system folder (false for an organise pile item).
    pub in_library: bool,
    /// [`folder_tree_digest`](super::keys::folder_tree_digest) of a folder
    /// game, when the caller measured it (an organise survey's tree, an
    /// archive folder game's entry listing). Level 1 measures a library
    /// folder game itself when another unit of its system has a tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_digest: Option<String>,
    /// The title key ([`title_key_string`](super::keys::title_key_string))
    /// of an archive folder game, read from its listing by the caller: an
    /// archive is never read for a title key, so without it its tree
    /// would join a folder game of another title (spec D19: equal trees
    /// act only when the title ids, if both have one, agree).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_title: Option<String>,
    /// What the unit is to a game whose folder holds it (game folders
    /// spec D9): an update in `Updates/` or a DLC in `DLC/` of a game
    /// folder, or an orphan the scan tagged so. `None` for a game. Units
    /// of other roles never pair: an update is never a copy, another
    /// format or another version of its base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<ChildRole>,
    /// A game whose folder holds updates, DLC or any fixed folder
    /// (`<Game>/<Game>.cia` beside `Updates/`, a folder game with
    /// `Saves/` inside): never removed by a duplicates action (D9).
    #[serde(default, skip_serializing_if = "is_false")]
    pub holds_children: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Unit {
    /// A unit of one file at a system folder's root, with only what its
    /// place tells: the caller fills in the rest.
    pub(crate) fn placed(id: usize, system: &str, primary: PathBuf, kind: UnitKind) -> Unit {
        Unit {
            id,
            system: system.to_string(),
            files: vec![primary.clone()],
            primary,
            kind,
            size: 0,
            payload_size: None,
            mtime_ns: 0,
            file_id: None,
            patches: Vec::new(),
            rel_dir: PathBuf::new(),
            stem: String::new(),
            ext: String::new(),
            in_library: true,
            tree_digest: None,
            tree_title: None,
            role: None,
            holds_children: false,
        }
    }

    /// The part of the unit a plan carries. A set's other files are read
    /// once more for their modification times (what apply checks them
    /// against).
    pub fn to_ref(&self) -> UnitRef {
        let mtimes_ns = if self.files.len() > 1 {
            self.files
                .iter()
                .enumerate()
                .map(|(i, f)| match i {
                    0 => Some(self.mtime_ns),
                    _ => fs::symlink_metadata(f).ok().map(|m| mtime_ns(&m)),
                })
                .collect::<Option<Vec<i64>>>()
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        UnitRef {
            primary: self.primary.clone(),
            files: self.files.clone(),
            kind: self.kind,
            mtime_ns: self.mtime_ns,
            in_library: self.in_library,
            mtimes_ns,
            holds_children: self.holds_children,
        }
    }
}

/// Why a file never takes part in a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Exclusion {
    /// Under `PORTS/`, `BIOS/`, `APPS/`, an art or a save folder, or the
    /// system folder of a folder-game system (`prboom/`, `scummvm/`, D15).
    Folder,
    /// A BIOS or firmware file: each core asks for its own name.
    Bios,
    /// Empty, or its bytes contradict its extension (a web page as `.zip`).
    NotARom,
    /// A symlink, or a unit with a file a symlink points to: moving the
    /// target would break the link.
    Symlink,
    /// Another path of a file already taken (a hard link): moving it frees
    /// nothing.
    HardLinkTwin,
    /// A download still being written.
    Partial,
    /// Could not be read.
    Unreadable,
    /// An archive holding several games.
    MultiGameArchive,
    /// Inside the quarantine folder.
    Quarantine,
}

/// Result of [`units_from_scan`] and [`units_from_facts`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitSet {
    /// In scan order; `units[i].id == i`.
    pub units: Vec<Unit>,
    /// What was set aside and why, sorted by path.
    pub excluded: Vec<(PathBuf, Exclusion)>,
    /// Device and inode of the units with more than one name on the disk,
    /// by id: another scan may hold the other name.
    #[serde(skip)]
    pub links: HashMap<usize, (u64, u64)>,
}

/// What [`units_from_scan`] leaves out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitOptions {
    /// Folder names out of scope at any depth, compared case-insensitively.
    pub out_of_scope_dirs: Vec<String>,
    /// The quarantine folder: nothing below it is a unit.
    pub quarantine: Option<PathBuf>,
    /// Lowercase DAT names flagged as BIOS, per system id: game names (an
    /// arcade set is its zip stem) and ROM file names.
    pub dat_bios: HashMap<String, HashSet<String>>,
}

impl Default for UnitOptions {
    fn default() -> Self {
        UnitOptions {
            out_of_scope_dirs: OUT_OF_SCOPE_DIRS.iter().map(|d| d.to_string()).collect(),
            quarantine: None,
            dat_bios: HashMap::new(),
        }
    }
}

impl UnitOptions {
    /// The defaults plus the art folders of `profile`.
    pub fn for_profile(profile: &Profile) -> UnitOptions {
        let mut opts = UnitOptions::default();
        opts.out_of_scope_dirs
            .extend(profile.art_dir_names.iter().cloned());
        opts
    }

    /// Records `game` as a BIOS of `system` when its DAT says so (`isbios`
    /// or a `[BIOS]` name); other games are ignored.
    pub fn add_dat_bios(&mut self, system: &str, game: &DatGame) {
        if !game.is_bios {
            return;
        }
        let names = self.dat_bios.entry(system.to_string()).or_default();
        names.insert(game.name.to_lowercase());
        for rom in &game.roms {
            names.insert(rom.rom_name.to_lowercase());
        }
    }

    fn out_of_scope(&self, name: &str) -> bool {
        self.out_of_scope_dirs
            .iter()
            .any(|d| d.eq_ignore_ascii_case(name))
    }

    fn in_quarantine(&self, path: &Path) -> bool {
        self.quarantine
            .as_deref()
            .is_some_and(|q| starts_with_ignoring_case(path, q))
    }

    fn dat_bios(&self, system: &str, name: &str, stem: &str) -> bool {
        self.dat_bios.get(system).is_some_and(|names| {
            names.contains(&name.to_lowercase()) || names.contains(&stem.to_lowercase())
        })
    }
}

/// A unit before merging, with the size of each of its files.
struct Draft {
    unit: Unit,
    sizes: Vec<u64>,
    dev_ino: Option<(u64, u64)>,
}

/// Units of a library scan (spec §5.1).
///
/// Every ROM entry of a known system folder becomes a unit unless it is
/// excluded; entries that share a file (two cue sheets over one bin, an
/// m3u and a loose cue of the same disc, a ccd beside its img) merge into
/// one unit. Out-of-scope top-level folders are reported once as
/// [`Exclusion::Folder`]. Reads only file metadata, the first bytes of
/// each file and archive listings (through `listing`).
pub fn units_from_scan(
    scan: &LibraryScan,
    db: &SystemDb,
    opts: &UnitOptions,
    listing: &dyn EntryListing,
) -> UnitSet {
    let mut excluded = Vec::new();
    let mut drafts = Vec::new();
    let mut link_targets = HashSet::new();
    for sys in &scan.systems {
        if opts.out_of_scope(&sys.folder_name) || is_folder_game_dir(db, sys) {
            excluded.push((sys.dir.clone(), Exclusion::Folder));
            continue;
        }
        let Some(system) = sys.system_id.as_deref().and_then(|id| db.get(id)) else {
            continue;
        };
        let mut dir_cache = DirCache::default();
        let mut found = Vec::new();
        // A game's updates and DLC (game folders spec D9) are units too,
        // tagged with their role so they never pair with their base.
        let children: Vec<RomEntry> = sys
            .roms
            .iter()
            .flat_map(|rom| rom.children.iter().map(|c| child_rom(&sys.dir, c)))
            .collect();
        for rom in sys.roms.iter().chain(&children) {
            match draft_from_rom(rom, (system, db, listing), opts, &mut dir_cache) {
                Ok(mut draft) => {
                    draft.unit.role = rom.role;
                    draft.unit.holds_children =
                        rom.role.is_none() && holds_children(rom, &mut dir_cache);
                    found.push(draft);
                }
                Err(Some(why)) => {
                    if why == Exclusion::Symlink {
                        let files = std::iter::once(&rom.path).chain(&rom.companions);
                        link_targets.extend(files.filter_map(|f| symlink_target(f)));
                    }
                    excluded.push((rom.path.clone(), why));
                }
                Err(None) => {}
            }
        }
        attach_ccd_tracks(&mut found, &mut dir_cache);
        drafts.extend(merge_overlaps(found));
    }
    finish(drafts, excluded, &link_targets)
}

/// The entry a child of a game (an update or DLC in its folder) is
/// measured as: a file, or a folder a console probe recognised, with the
/// child's role. No header is read here.
fn child_rom(system_dir: &Path, child: &ChildEntry) -> RomEntry {
    let is_dir = child.path.is_dir();
    let rel_dir = child
        .path
        .parent()
        .and_then(|p| p.strip_prefix(system_dir).ok())
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let (stem, ext) = if is_dir {
        (file_name(&child.path), String::new())
    } else {
        (
            child
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            extension(&child.path),
        )
    };
    RomEntry {
        path: child.path.clone(),
        rel_dir,
        stem,
        ext,
        size: child.size,
        modified: child.modified,
        companions: Vec::new(),
        is_dir,
        children: Vec::new(),
        role: Some(child.role),
        version_group: None,
        revision: None,
        fixed_counts: None,
        is_demo: false,
        demo_of: None,
        orphan_of: None,
    }
}

/// Whether the game `rom` keeps updates, DLC or any fixed folder in its
/// game folder (spec D9): children the scan attached, or a fixed folder
/// in the folder game itself or beside a base file in a subfolder of its
/// system folder. One listing, cached with the patches' listings.
fn holds_children(rom: &RomEntry, dirs: &mut DirCache) -> bool {
    if !rom.children.is_empty() {
        return true;
    }
    let dir = if rom.is_dir {
        rom.path.as_path()
    } else if rom.rel_dir.as_os_str().is_empty() {
        return false;
    } else {
        match rom.path.parent() {
            Some(p) => p,
            None => return false,
        }
    };
    has_fixed_folder(dirs.listing(dir))
}

/// Whether a listing holds a folder named like a fixed folder.
fn has_fixed_folder(listing: &[PathBuf]) -> bool {
    listing.iter().any(|p| {
        FixedFolder::from_dir_name(&file_name(p)).is_some()
            && fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
    })
}

/// Units of an organise pile: `facts[i]` belongs to the system
/// `system_of(i)`; items with no system are not units and not reported.
/// The organise inspection says what each file holds, so nothing but
/// metadata and folder listings is read here.
pub fn units_from_facts(
    facts: &[(PathBuf, Facts)],
    system_of: &dyn Fn(usize) -> Option<String>,
) -> UnitSet {
    let mut excluded = Vec::new();
    let mut drafts = Vec::new();
    let mut link_targets = HashSet::new();
    let mut dir_cache = DirCache::default();
    for (i, (path, fact)) in facts.iter().enumerate() {
        let Some(system) = system_of(i) else {
            continue;
        };
        match draft_from_facts(path, fact, &system, &mut dir_cache) {
            Ok(draft) => drafts.push(draft),
            Err(Some(why)) => {
                if why == Exclusion::Symlink {
                    link_targets.extend(symlink_target(path));
                }
                excluded.push((path.clone(), why));
            }
            Err(None) => {}
        }
    }
    finish(drafts, excluded, &link_targets)
}

/// The units of an organise pile's folder games (systems batch 2 D28):
/// `(folder, system, size, newest mtime)` as the survey measured them
/// (metadata only). Like a library folder game, the folder is never read
/// as a file: its title id or its tree digest (set by the caller) match
/// it, and it is set aside whole (adjustments spec D19).
pub fn units_from_folders(folders: &[(PathBuf, String, u64, i64)]) -> UnitSet {
    let mut excluded = Vec::new();
    let mut drafts = Vec::new();
    for (path, system, size, mtime_ns) in folders {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                excluded.push((path.clone(), Exclusion::Symlink));
            }
            Ok(meta) if meta.is_dir() => drafts.push(Draft {
                unit: Unit {
                    id: 0,
                    system: system.clone(),
                    primary: path.clone(),
                    files: vec![path.clone()],
                    kind: UnitKind::Folder,
                    size: *size,
                    payload_size: None,
                    mtime_ns: *mtime_ns,
                    file_id: None,
                    patches: Vec::new(),
                    rel_dir: PathBuf::new(),
                    stem: file_name(path),
                    ext: String::new(),
                    in_library: false,
                    tree_digest: None,
                    tree_title: None,
                    role: None,
                    holds_children: fs::read_dir(path).is_ok_and(|entries| {
                        has_fixed_folder(&entries.flatten().map(|e| e.path()).collect::<Vec<_>>())
                    }),
                },
                sizes: vec![*size],
                // Folders cannot be hard links: no twin to drop.
                dev_ino: None,
            }),
            _ => excluded.push((path.clone(), Exclusion::Unreadable)),
        }
    }
    finish(drafts, excluded, &HashSet::new())
}

/// Units of an organise pile's loose disc sets: each entry is the set's
/// files (the sheet or playlist first) and the system it belongs to. A
/// set whose sheet is an `.m3u` is a [`UnitKind::MultiDisc`], any other a
/// [`UnitKind::DiscSet`]. Reads metadata and folder listings only.
pub fn units_from_sets(sets: &[(Vec<PathBuf>, String)]) -> UnitSet {
    let mut excluded = Vec::new();
    let mut drafts = Vec::new();
    let mut link_targets = HashSet::new();
    let mut dir_cache = DirCache::default();
    for (files, system) in sets {
        let Some(primary) = files.first() else {
            continue;
        };
        match draft_from_set(files, system, &mut dir_cache) {
            Ok(draft) => drafts.push(draft),
            Err(Some(why)) => {
                if why == Exclusion::Symlink {
                    link_targets.extend(files.iter().filter_map(|f| symlink_target(f)));
                }
                excluded.push((primary.clone(), why));
            }
            Err(None) => {}
        }
    }
    finish(drafts, excluded, &link_targets)
}

fn draft_from_set(
    files: &[PathBuf],
    system: &str,
    dirs: &mut DirCache,
) -> Result<Draft, Option<Exclusion>> {
    let primary = &files[0];
    common_checks(primary, None)?;
    let (meta, sizes) = read_metas(files)?;
    let ext = extension(primary);
    let kind = if ext == "m3u" {
        UnitKind::MultiDisc
    } else {
        UnitKind::DiscSet
    };
    let stem = primary
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Draft {
        unit: Unit {
            id: 0,
            system: system.to_string(),
            primary: primary.clone(),
            files: files.to_vec(),
            kind,
            size: sizes.iter().sum(),
            payload_size: None,
            mtime_ns: mtime_ns(&meta),
            file_id: file_id(&meta),
            patches: patches_of(primary, dirs),
            rel_dir: PathBuf::new(),
            stem,
            ext,
            in_library: false,
            tree_digest: None,
            tree_title: None,
            role: None,
            holds_children: false,
        },
        sizes,
        dev_ino: dev_ino(&meta),
    })
}

/// Drops hard-link twins and units a symlink points into, numbers the
/// units and sorts the exclusions. `link_targets` are canonical paths.
fn finish(
    drafts: Vec<Draft>,
    mut excluded: Vec<(PathBuf, Exclusion)>,
    link_targets: &HashSet<PathBuf>,
) -> UnitSet {
    let mut seen: HashSet<(u64, u64)> = HashSet::new();
    let mut links = HashMap::new();
    let mut units = Vec::new();
    for draft in drafts {
        if let Some(id) = draft.dev_ino {
            if !seen.insert(id) {
                excluded.push((draft.unit.primary, Exclusion::HardLinkTwin));
                continue;
            }
        }
        if !link_targets.is_empty()
            && draft
                .unit
                .files
                .iter()
                .any(|f| fs::canonicalize(f).is_ok_and(|c| link_targets.contains(&c)))
        {
            excluded.push((draft.unit.primary, Exclusion::Symlink));
            continue;
        }
        let mut unit = draft.unit;
        unit.id = units.len();
        if let Some(id) = draft.dev_ino {
            links.insert(unit.id, id);
        }
        units.push(unit);
    }
    excluded.sort();
    excluded.dedup();
    UnitSet {
        units,
        excluded,
        links,
    }
}

/// The checks every candidate file passes, whatever its source. `Err(None)`
/// skips silently (AppleDouble, hidden, OS metadata).
fn common_checks(path: &Path, opts: Option<&UnitOptions>) -> Result<(), Option<Exclusion>> {
    let name = file_name(path);
    if is_partial_download(&name) {
        return Err(Some(Exclusion::Partial));
    }
    if is_skipped_entry(&name, &ScanOptions::default()) {
        return Err(None);
    }
    if opts.is_some_and(|o| o.in_quarantine(path)) {
        return Err(Some(Exclusion::Quarantine));
    }
    Ok(())
}

/// Whether a scanned system folder holds folder games (spec D15): it
/// belongs to one of [`FOLDER_GAME_SYSTEMS`] or [`FOLDER_PER_GAME_SYSTEMS`]
/// (Type X, spec 2026-10-26-pc-arcade P15), or its name is one of their
/// aliases. Like `ports`, nothing in it is a unit, so nothing inside is
/// hashed or compared.
fn is_folder_game_dir(db: &SystemDb, sys: &crate::scan::SystemScan) -> bool {
    FOLDER_GAME_SYSTEMS
        .iter()
        .chain(FOLDER_PER_GAME_SYSTEMS.iter())
        .filter_map(|id| db.get(id))
        .any(|s| {
            sys.system_id.as_deref() == Some(s.id.as_str())
                || s.aliases
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(&sys.folder_name))
        })
}

/// Whether `name` (with `ext`, lowercase) is a BIOS by name.
fn is_bios_file(name: &str, ext: &str) -> bool {
    is_bios_name(name) || ext == "bios" || name.to_lowercase().contains("[bios]")
}

fn draft_from_rom(
    rom: &RomEntry,
    (system, db, listing): (&System, &SystemDb, &dyn EntryListing),
    opts: &UnitOptions,
    dirs: &mut DirCache,
) -> Result<Draft, Option<Exclusion>> {
    let primary = &rom.path;
    common_checks(primary, Some(opts))?;
    if rom
        .rel_dir
        .components()
        .any(|c| matches!(c, Component::Normal(n) if opts.out_of_scope(&n.to_string_lossy())))
    {
        return Err(Some(Exclusion::Folder));
    }
    // A folder game (systems batch 2 D26) is one unit, never read as a
    // file: its title id or its tree groups it (adjustments spec D19).
    if rom.is_dir {
        return draft_from_folder(rom, system);
    }
    let files: Vec<PathBuf> = std::iter::once(primary.clone())
        .chain(rom.companions.iter().cloned())
        .collect();
    if files.iter().any(|f| opts.in_quarantine(f)) {
        return Err(Some(Exclusion::Quarantine));
    }
    let name = file_name(primary);
    let ext = rom.ext.clone();
    if is_bios_file(&name, &ext) || opts.dat_bios(&system.id, &name, &rom.stem) {
        return Err(Some(Exclusion::Bios));
    }
    let (meta, sizes) = read_metas(&files)?;
    if meta.len() == 0 {
        return Err(Some(Exclusion::NotARom));
    }
    let (kind, payload_size) = classify(primary, &ext, meta.len(), (system, db, listing))?;
    Ok(Draft {
        unit: Unit {
            id: 0,
            system: system.id.clone(),
            primary: primary.clone(),
            size: sizes.iter().sum(),
            files,
            kind,
            payload_size,
            mtime_ns: mtime_ns(&meta),
            file_id: file_id(&meta),
            patches: patches_of(primary, dirs),
            rel_dir: rom.rel_dir.clone(),
            stem: rom.stem.clone(),
            ext,
            in_library: true,
            tree_digest: None,
            tree_title: None,
            role: None,
            holds_children: false,
        },
        sizes,
        dev_ino: dev_ino(&meta),
    })
}

/// The unit of a folder game entry: the folder alone, its size and
/// newest modification time as the scan measured them (metadata only).
fn draft_from_folder(rom: &RomEntry, system: &System) -> Result<Draft, Option<Exclusion>> {
    let meta = fs::symlink_metadata(&rom.path).map_err(|_| Some(Exclusion::Unreadable))?;
    if meta.file_type().is_symlink() {
        return Err(Some(Exclusion::Symlink));
    }
    if !meta.is_dir() {
        return Err(Some(Exclusion::Unreadable));
    }
    let mtime_ns = rom
        .modified
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX));
    Ok(Draft {
        unit: Unit {
            id: 0,
            system: system.id.clone(),
            primary: rom.path.clone(),
            files: vec![rom.path.clone()],
            kind: UnitKind::Folder,
            size: rom.size,
            payload_size: None,
            mtime_ns,
            file_id: None,
            patches: Vec::new(),
            rel_dir: rom.rel_dir.clone(),
            stem: rom.title_stem().to_string(),
            ext: rom.ext.clone(),
            in_library: true,
            tree_digest: None,
            tree_title: None,
            role: None,
            holds_children: false,
        },
        sizes: vec![rom.size],
        // Folders cannot be hard links: no twin to drop.
        dev_ino: None,
    })
}

fn draft_from_facts(
    path: &Path,
    facts: &Facts,
    system: &str,
    dirs: &mut DirCache,
) -> Result<Draft, Option<Exclusion>> {
    common_checks(path, None)?;
    let name = file_name(path);
    let ext = extension(path);
    if is_bios_file(&name, &ext) {
        return Err(Some(Exclusion::Bios));
    }
    let (meta, sizes) = read_metas(&[path.to_path_buf()])?;
    if meta.len() == 0 {
        return Err(Some(Exclusion::NotARom));
    }
    let inspection = &facts.inspection;
    match &inspection.issue {
        Some(ArchiveIssue::NotARom { .. }) => return Err(Some(Exclusion::NotARom)),
        Some(ArchiveIssue::TooManyRoms { .. }) => return Err(Some(Exclusion::MultiGameArchive)),
        Some(_) => return Err(Some(Exclusion::Unreadable)),
        None => {}
    }
    let (kind, payload_size) = match inspection.container {
        // A disc game inside an archive: compared whole (level 1) and by
        // the disc identity the inspection read (level 3).
        _ if inspection.disc_set.is_some() => (UnitKind::Image, None),
        Container::Chd => (UnitKind::Chd, None),
        // One part of a multi-volume archive is no game on its own.
        Container::MultiVolume => return Err(Some(Exclusion::Unreadable)),
        Container::Raw => raw_kind(&ext, meta.len()),
        // Every archive format the inspection listed: its entries and
        // their CRCs are already known (no second read).
        _ => match inspection.payloads.as_slice() {
            [one] => (UnitKind::Zip, Some(one.size)),
            [] if !inspection.entries.is_empty() => (
                UnitKind::Arcade,
                Some(inspection.entries.iter().map(|e| e.size).sum()),
            ),
            [] => return Err(Some(Exclusion::NotARom)),
            _ => return Err(Some(Exclusion::MultiGameArchive)),
        },
    };
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Draft {
        unit: Unit {
            id: 0,
            system: system.to_string(),
            primary: path.to_path_buf(),
            files: vec![path.to_path_buf()],
            kind,
            size: sizes.iter().sum(),
            payload_size,
            mtime_ns: mtime_ns(&meta),
            file_id: file_id(&meta),
            patches: patches_of(path, dirs),
            rel_dir: PathBuf::new(),
            stem,
            ext,
            in_library: false,
            tree_digest: None,
            tree_title: None,
            role: None,
            holds_children: false,
        },
        sizes,
        dev_ino: dev_ino(&meta),
    })
}

/// Metadata of the primary (`files[0]`) and the size of every file. Any
/// symlink excludes the unit; any unreadable file makes it unreadable.
fn read_metas(files: &[PathBuf]) -> Result<(Metadata, Vec<u64>), Option<Exclusion>> {
    let mut sizes = Vec::with_capacity(files.len());
    let mut primary = None;
    for file in files {
        let link = fs::symlink_metadata(file).map_err(|_| Some(Exclusion::Unreadable))?;
        if link.file_type().is_symlink() {
            return Err(Some(Exclusion::Symlink));
        }
        if !link.is_file() {
            return Err(Some(Exclusion::Unreadable));
        }
        sizes.push(link.len());
        if primary.is_none() {
            primary = Some(link);
        }
    }
    let primary = primary.ok_or(Some(Exclusion::Unreadable))?;
    Ok((primary, sizes))
}

/// Kind and payload size of a scanned primary file, after checking that
/// its first bytes agree with its extension. A file named as an archive
/// must open as one (text or ROM bytes under an archive name are not a
/// ROM); a file whose magic shows an archive under another name is read as
/// the archive it is, or as raw bytes when no archive opens.
fn classify(
    path: &Path,
    ext: &str,
    len: u64,
    (system, db, listing): (&System, &SystemDb, &dyn EntryListing),
) -> Result<(UnitKind, Option<u64>), Option<Exclusion>> {
    match ext {
        "m3u" => return Ok((UnitKind::MultiDisc, None)),
        "cue" | "gdi" | "ccd" => return Ok((UnitKind::DiscSet, None)),
        _ => {}
    }
    let (probe, head) = probe_magic(path, ext)?;
    if ext == "chd" {
        if probe.not_a_rom.is_some() || probe.container != Some(ContainerMagic::Chd) {
            return Err(Some(Exclusion::NotARom));
        }
        return Ok((UnitKind::Chd, None));
    }
    let named = by_extension(ext).is_some_and(|m| m != ContainerMagic::Chd);
    let magic = probe.container.is_some_and(|m| m != ContainerMagic::Chd);
    if named {
        // An empty zip (its end record at offset 0) holds no game either.
        if probe.not_a_rom.is_some() || !magic || head.starts_with(b"PK\x05\x06") {
            return Err(Some(Exclusion::NotARom));
        }
        return match listing.list(path) {
            Ok(Some(entries)) => archive_kind(&entries, system, db),
            Ok(None) => Err(Some(Exclusion::NotARom)),
            Err(_) => Err(Some(Exclusion::Unreadable)),
        };
    }
    if probe.not_a_rom == Some(NotARom::WebPage) {
        return Err(Some(Exclusion::NotARom));
    }
    if magic {
        if let Ok(Some(entries)) = listing.list(path) {
            return archive_kind(&entries, system, db);
        }
    }
    Ok(raw_kind(ext, len))
}

/// Kind of a raw (not archived) file by its extension.
fn raw_kind(ext: &str, len: u64) -> (UnitKind, Option<u64>) {
    match ext {
        "iso" | "img" => (UnitKind::Image, Some(len)),
        "pbp" | "cso" | "rvz" => (UnitKind::Image, None),
        "chd" => (UnitKind::Chd, None),
        _ => (UnitKind::Single, Some(len)),
    }
}

/// An arcade set, a one-ROM archive, or several games in one archive,
/// from its listing only (any format the listing reads).
fn archive_kind(
    entries: &[ListedEntry],
    system: &System,
    db: &SystemDb,
) -> Result<(UnitKind, Option<u64>), Option<Exclusion>> {
    if entries.is_empty() {
        // An empty archive holds no game; identical ones would group.
        return Err(Some(Exclusion::NotARom));
    }
    if system.arcade {
        return Ok((UnitKind::Arcade, Some(entries.iter().map(|e| e.size).sum())));
    }
    let roms: Vec<u64> = entries
        .iter()
        .filter(|e| {
            let ext = extension(Path::new(&e.name));
            !is_nested_archive(&ext) && db.is_rom_like_extension(&ext)
        })
        .map(|e| e.size)
        .collect();
    match roms.as_slice() {
        [one] => Ok((UnitKind::Zip, Some(*one))),
        // Nothing ROM-like by name: still one unit, compared whole.
        [] => Ok((UnitKind::Zip, None)),
        // A disc and its tracks, or all the discs of a game: compared whole.
        _ if system.packed && is_one_disc_game(entries, system) => Ok((UnitKind::Image, None)),
        _ => Err(Some(Exclusion::MultiGameArchive)),
    }
}

fn is_one_disc_game(entries: &[ListedEntry], system: &System) -> bool {
    let files: Vec<Inside> = entries.iter().map(|e| (&*e.name, e.size)).collect();
    judge(system, &files) == Packed::Game
}

/// Whether an entry with extension `ext` is an archive itself (never the
/// ROM of the archive holding it). A CHD is a disc image, not one.
pub(crate) fn is_nested_archive(ext: &str) -> bool {
    by_extension(ext).is_some_and(|m| m != ContainerMagic::Chd)
}

/// Sniffs the first [`MAGIC_PROBE`] bytes of `path`, returned with them.
fn probe_magic(
    path: &Path,
    ext: &str,
) -> Result<(crate::identify::sniff::Sniff, Vec<u8>), Option<Exclusion>> {
    let file = crate::consoles::open_rom(path).map_err(|_| Some(Exclusion::Unreadable))?;
    let len = file
        .metadata()
        .map_err(|_| Some(Exclusion::Unreadable))?
        .len();
    // A Switch dump is read by its own reader only (systems batch 2 D4):
    // 512 bytes would reach a small NSP's first NCA and an XCI's
    // encrypted gamecard info.
    let mut at = FileAt(file);
    if let Some(s) = sniff_switch_first(&mut at, len, ext, "") {
        return Ok((s, Vec::new()));
    }
    let mut head = vec![0u8; MAGIC_PROBE.min(usize::try_from(len).unwrap_or(MAGIC_PROBE))];
    let n = at
        .read_at(0, &mut head)
        .map_err(|_| Some(Exclusion::Unreadable))?;
    head.truncate(n);
    let sniffed = sniff(&mut SliceAt(&head), head.len() as u64, ext);
    Ok((sniffed, head))
}

/// Gives each `.ccd` its same-stem `.img` and `.sub` (a CloneCD triple):
/// the img then merges into the ccd's unit.
fn attach_ccd_tracks(drafts: &mut [Draft], dirs: &mut DirCache) {
    for draft in drafts.iter_mut().filter(|d| d.unit.ext == "ccd") {
        let primary = draft.unit.primary.clone();
        for want in ["img", "sub"] {
            if let Some(found) = dirs.sibling(&primary, want) {
                if draft.unit.files.contains(&found) {
                    continue;
                }
                let Ok(meta) = fs::symlink_metadata(&found) else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                draft.sizes.push(meta.len());
                draft.unit.size += meta.len();
                draft.unit.files.push(found);
            }
        }
    }
}

/// Merges drafts that share a file into one unit, so a shared track never
/// leaves a keeper that needs it (spec §5.1, hard rule 11). The m3u wins
/// the primary, then a sheet, then the first path.
fn merge_overlaps(drafts: Vec<Draft>) -> Vec<Draft> {
    let n = drafts.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], i: usize) -> usize {
        let mut root = i;
        while parent[root] != root {
            root = parent[root];
        }
        let mut i = i;
        while parent[i] != root {
            let next = parent[i];
            parent[i] = root;
            i = next;
        }
        root
    }
    let mut owner: HashMap<&Path, usize> = HashMap::new();
    for (i, draft) in drafts.iter().enumerate() {
        for file in &draft.unit.files {
            if let Some(&j) = owner.get(file.as_path()) {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                if a != b {
                    parent[a.max(b)] = a.min(b);
                }
            } else {
                owner.insert(file, i);
            }
        }
    }
    let roots: Vec<usize> = (0..n).map(|i| find(&mut parent, i)).collect();
    if roots.iter().enumerate().all(|(i, &r)| r == i) {
        return drafts;
    }

    let mut groups: Vec<Vec<Draft>> = Vec::new();
    let mut slot: HashMap<usize, usize> = HashMap::new();
    for (draft, root) in drafts.into_iter().zip(roots) {
        let at = *slot.entry(root).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[at].push(draft);
    }
    groups.into_iter().map(merge_group).collect()
}

fn primary_rank(kind: UnitKind) -> u8 {
    match kind {
        UnitKind::MultiDisc => 0,
        UnitKind::DiscSet => 1,
        _ => 2,
    }
}

fn merge_group(mut group: Vec<Draft>) -> Draft {
    if group.len() == 1 {
        return group.remove(0);
    }
    group.sort_by(|a, b| {
        primary_rank(a.unit.kind)
            .cmp(&primary_rank(b.unit.kind))
            .then_with(|| a.unit.primary.cmp(&b.unit.primary))
    });
    let mut rest = group.into_iter();
    let mut head = rest.next().expect("a merge group is never empty");
    let mut seen: HashSet<PathBuf> = head.unit.files.iter().cloned().collect();
    for other in rest {
        for (file, size) in other.unit.files.into_iter().zip(other.sizes) {
            if seen.insert(file.clone()) {
                head.unit.files.push(file);
                head.sizes.push(size);
            }
        }
        for patch in other.unit.patches {
            if !head.unit.patches.contains(&patch) {
                head.unit.patches.push(patch);
            }
        }
    }
    head.unit.patches.sort();
    head.unit.size = head.sizes.iter().sum();
    head.unit.payload_size = None;
    head
}

/// Directory listings, read once per folder, and indexed by lowercase
/// stem so a folder of thousands of ROMs is not walked once per ROM.
#[derive(Default)]
struct DirCache {
    listings: HashMap<PathBuf, Vec<PathBuf>>,
    stems: HashMap<PathBuf, HashMap<String, Vec<PathBuf>>>,
}

impl DirCache {
    fn listing(&mut self, dir: &Path) -> &[PathBuf] {
        self.listings.entry(dir.to_path_buf()).or_insert_with(|| {
            let mut files: Vec<PathBuf> = fs::read_dir(dir)
                .map(|entries| entries.flatten().map(|e| e.path()).collect())
                .unwrap_or_default();
            files.sort();
            files
        })
    }

    /// Files beside `path` with the same stem (any case) and an extension
    /// accepted by `want`, not skipped entries, sorted.
    fn same_stem(&mut self, path: &Path, want: impl Fn(&str) -> bool) -> Vec<PathBuf> {
        let Some(dir) = path.parent() else {
            return Vec::new();
        };
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !self.stems.contains_key(dir) {
            let mut index: HashMap<String, Vec<PathBuf>> = HashMap::new();
            for p in self.listing(dir) {
                if is_skipped_entry(&file_name(p), &ScanOptions::default()) {
                    continue;
                }
                if let Some(s) = p.file_stem() {
                    index
                        .entry(s.to_string_lossy().to_lowercase())
                        .or_default()
                        .push(p.clone());
                }
            }
            self.stems.insert(dir.to_path_buf(), index);
        }
        self.stems[dir]
            .get(&stem)
            .map(|list| {
                list.iter()
                    .filter(|p| p.as_path() != path && want(&extension(p)))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The same-stem sibling of `path` with extension `ext`, if any.
    fn sibling(&mut self, path: &Path, ext: &str) -> Option<PathBuf> {
        self.same_stem(path, |e| e == ext).into_iter().next()
    }
}

fn patches_of(path: &Path, dirs: &mut DirCache) -> Vec<PathBuf> {
    dirs.same_stem(path, |e| PATCH_EXTS.contains(&e))
}

/// The canonical path `path` points to, when it is a symlink.
fn symlink_target(path: &Path) -> Option<PathBuf> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_symlink() {
        return None;
    }
    fs::canonicalize(path).ok()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Whether `path` is `prefix` or below it, comparing components without
/// regard to case (card file systems are case-insensitive).
fn starts_with_ignoring_case(path: &Path, prefix: &Path) -> bool {
    let mut path = path.components();
    prefix.components().all(|want| {
        path.next().is_some_and(|got| {
            got.as_os_str().to_string_lossy().to_lowercase()
                == want.as_os_str().to_string_lossy().to_lowercase()
        })
    })
}

pub(crate) fn mtime_ns(meta: &Metadata) -> i64 {
    let modified = meta.modified().unwrap_or(UNIX_EPOCH);
    match modified.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_nanos()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_nanos()).map_or(i64::MIN, |n| -n),
    }
}

#[cfg(unix)]
fn file_id(meta: &Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.ino())
}

#[cfg(not(unix))]
fn file_id(_meta: &Metadata) -> Option<u64> {
    None
}

/// Device and inode, only for files with more than one link.
#[cfg(unix)]
fn dev_ino(meta: &Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    (meta.nlink() > 1).then(|| (meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn dev_ino(_meta: &Metadata) -> Option<(u64, u64)> {
    None
}
