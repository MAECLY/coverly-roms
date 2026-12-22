//! The read-only walk of a ROM pile (organise spec §7.1): which files are
//! candidates, which stay where they are and why, which folders are
//! already sorted by system and which are too deep to look into. Reads
//! names and metadata only, plus the first 4 bytes of a `.wad` directly
//! in a folder (the folder-game proof, spec D15). Key and licence files
//! are left by name before anything opens them, and emulator data trees
//! are left whole (systems batch 2 D4, §12).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use super::addons::{
    dir_candidate, extra_candidate, file_candidate, is_global_db, is_msu1_piece, may_be_addon_file,
    may_be_mod_dir, msu1_candidates, sniff_dir, sniff_file, AddonCandidate, DirAddon,
    ExtraCandidate,
};
use super::plan::LeftReason;
use crate::addons::{AddonFormat, AddonKey, AddonKind};
use crate::archive::detect::multi_volume_part;
use crate::cache::Cache;
use crate::consoles::{identify_dir_on_disk, is_key_material, ConsoleId, FolderLeave};
use crate::game_folder::{
    classify_listing, is_system_level_fixed, ChildRole, DirShape, FixedFolder, GameBase,
};
use crate::identify::sniff::is_doom_wad;
use crate::organize::inspect::names_an_archive;
use crate::profiles::naming::system_folder;
use crate::profiles::{builtin_art_dir_names, Profile};
use crate::scan::classify::{
    extension, is_appledouble, is_bios_name, is_hidden, is_junk_file, is_partial_download,
    is_set_aside_dir, is_zone_identifier, COMPANION_EXTS, PARTIAL_DOWNLOAD_EXTS,
};
use crate::scan::ScanOptions;
use crate::systems::{System, SystemDb};

/// Default walk depth below the source (spec §7.1).
pub const MAX_DEPTH: usize = 4;

/// Systems whose games are folders (spec D15). A pile folder directly
/// holding a file proven for one of them (an `IWAD`/`PWAD`, a `.solarus`
/// or `.lutro` package, `main.lua` beside `conf.lua`, a `.scummvm`/`.svm`
/// launcher) is left in place as one item.
pub const FOLDER_GAME_SYSTEMS: [&str; 4] = ["doom", "solarus", "lutro", "scummvm"];

/// Systems where every direct child folder of the system folder is one
/// game (spec 2026-10-26-pc-arcade P4): recognised only by location,
/// never listed below depth 1 except by the metadata tree summary, and
/// never opened.
pub const FOLDER_PER_GAME_SYSTEMS: [&str; 1] = ["typex"];

/// Folder suffixes of a folder-per-game game (P8): the ES-DE launcher
/// extensions plus RetroBat's `.parrot`, `.teknoparrot` and `.game`.
pub const FOLDER_PER_GAME_SUFFIXES: [&str; 9] = [
    "exe",
    "bat",
    "lnk",
    "sh",
    "desktop",
    "appimage",
    "parrot",
    "teknoparrot",
    "game",
];

/// Whether `id` is one of [`FOLDER_PER_GAME_SYSTEMS`].
pub fn is_folder_per_game(id: &str) -> bool {
    FOLDER_PER_GAME_SYSTEMS.contains(&id)
}

/// Whether `path` is a game of a folder-per-game system, or lies inside
/// one: one of its folders (itself included) sits directly in a folder
/// that resolves to such a system under `profile`. The path is resolved
/// first, so `..` and links name where they lead.
pub fn inside_folder_per_game(path: &Path, db: &SystemDb, profile: Option<&Profile>) -> bool {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    resolved.ancestors().any(|dir| {
        dir.parent()
            .and_then(Path::file_name)
            .and_then(|n| db.resolve_folder_in(profile, &n.to_string_lossy()))
            .is_some_and(|s| is_folder_per_game(&s.id))
    })
}

/// The suffix of a folder-per-game folder name (`Chaos Code.exe` →
/// `exe`), lowercase; `None` when the last `.ext` is not one of
/// [`FOLDER_PER_GAME_SUFFIXES`] or nothing precedes it.
pub fn folder_per_game_suffix(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    (!stem.trim().is_empty() && FOLDER_PER_GAME_SUFFIXES.contains(&ext.as_str())).then_some(ext)
}

/// Tells whether a file is a cloud placeholder whose bytes are not local
/// (reading it would trigger a download).
pub trait MetaProbe: Sync {
    fn cloud_only(&self, path: &Path, meta: &fs::Metadata) -> bool;

    /// The length a folder game's [`tree_summary`] counts for a file:
    /// its metadata length (tests answer more, never writing 4 GiB).
    fn file_len(&self, path: &Path, meta: &fs::Metadata) -> u64 {
        let _ = path;
        meta.len()
    }
}

/// The real probe: macOS `SF_DATALESS`, Windows `OFFLINE` /
/// `RECALL_ON_DATA_ACCESS`; never cloud-only elsewhere.
#[derive(Clone, Copy, Debug, Default)]
pub struct OsMetaProbe;

impl MetaProbe for OsMetaProbe {
    #[allow(unused_variables)]
    fn cloud_only(&self, path: &Path, meta: &fs::Metadata) -> bool {
        #[cfg(target_os = "macos")]
        {
            use std::os::macos::fs::MetadataExt;
            const SF_DATALESS: u32 = 0x4000_0000;
            return meta.st_flags() & SF_DATALESS != 0;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const OFFLINE: u32 = 0x1000;
            const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
            return meta.file_attributes() & (OFFLINE | RECALL_ON_DATA_ACCESS) != 0;
        }
        #[allow(unreachable_code)]
        false
    }
}

/// A ROM-like file the planner will inspect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalkCandidate {
    pub path: PathBuf,
    /// Lowercase extension without the dot.
    pub ext: String,
    pub size: u64,
    /// Modification time in nanoseconds since the Unix epoch.
    pub mtime_ns: i64,
    /// A placeholder: identify by name only, never read.
    pub cloud_only: bool,
    /// The system of the sorted folder it was found in, when the walk
    /// descends into sorted folders (import from a device, library spec
    /// D15): one more piece of evidence for that system.
    pub folder_system: Option<String>,
}

/// Everything the walk found, each list sorted by path.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Walked {
    pub candidates: Vec<WalkCandidate>,
    pub left: Vec<(PathBuf, LeftReason)>,
    /// Folders that resolve to a system (not walked) and that system's id.
    pub sorted_folders: Vec<(PathBuf, String)>,
    /// Folders at the depth limit that still have content.
    pub deep_folders: Vec<PathBuf>,
    /// Documents, saves and images: they follow a ROM or stay (planner).
    pub companions: Vec<PathBuf>,
    /// Not ROM-like (plan O-D7): counted, listed on demand.
    pub other_files: Vec<PathBuf>,
    /// MAME CHD folders (spec D16): a `<set>.zip` candidate and the `.chd`
    /// files of the `<set>/` folder beside it, which holds nothing else.
    /// The CHDs are not candidates; the planner attaches them to the set
    /// when it moves as an arcade set and leaves them otherwise.
    pub chd_folders: Vec<(PathBuf, Vec<PathBuf>)>,
    /// OS metadata, AppleDouble twins, hidden files, copied ADS streams.
    pub junk: usize,
    /// Folders a console probe proved to be one game (spec D12): not
    /// walked, moved whole.
    pub folder_games: Vec<WalkFolderGame>,
    /// Folders two probes claimed for different systems (review), with
    /// those systems in probe order and the folder's tree.
    pub folder_conflicts: Vec<(PathBuf, Vec<String>, TreeSummary)>,
    /// `Updates/` and `DLC/` folders of pile directories (game folders
    /// D7): everything found below one is a child of a game by its folder,
    /// sorted by folder.
    pub child_dirs: Vec<ChildDir>,
    /// Patches, cheats and mods (mods spec D2–D4, D13), sorted by path:
    /// they are neither candidates nor companions nor other files.
    pub addons: Vec<AddonCandidate>,
    /// Official extras and tagged music rips (extras spec D6, D15),
    /// sorted by path: neither candidates nor addons.
    pub extras: Vec<ExtraCandidate>,
}

/// An `Updates/` or `DLC/` folder the walk met in a pile directory (game
/// folders spec D7, §8.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildDir {
    /// The fixed folder itself, as walked.
    pub dir: PathBuf,
    /// The role its folder gives an item whose header says nothing (D14).
    pub role: ChildRole,
    /// The game folder holding it when that folder has exactly one base at
    /// its root (D3); `None` for a folder of several games.
    pub game_dir: Option<PathBuf>,
}

/// What a fixed folder of a pile directory is to the walk (D7).
#[derive(Clone, Debug)]
enum FixedSeen {
    /// `Updates/` or `DLC/`: walked, its items carry the role.
    Child(ChildDir),
    /// `Mods/`, `Cheats/`, `Extras/` or `Saves/` of a game folder: not
    /// descended, one left row; the entries of `Mods/` and `Cheats/` are
    /// addons filed under `base` (mods spec D13).
    Content {
        folder: FixedFolder,
        of: String,
        /// The game's base: its file, or the folder game itself.
        base: PathBuf,
    },
}

/// A folder game the walk found (spec D12, plan P-3).
#[derive(Clone, Debug, PartialEq)]
pub struct WalkFolderGame {
    /// Absolute.
    pub path: PathBuf,
    pub id: ConsoleId,
    /// The probe file, relative to `path`.
    pub probe: PathBuf,
    pub tree: TreeSummary,
}

/// Most entries [`tree_summary`] looks at before it stops (D27).
pub const TREE_MAX_ENTRIES: usize = 100_000;
/// Deepest folder [`tree_summary`] enters below the game folder (D27).
pub const TREE_MAX_DEPTH: usize = 16;

/// A folder game's tree, from metadata only (spec D27).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeSummary {
    /// Files counted (OS junk is not).
    pub files: u64,
    pub bytes: u64,
    /// Newest file modification, nanoseconds since the Unix epoch.
    pub newest_mtime_ns: i64,
    pub largest_file: u64,
    /// Longest path below the folder, in UTF-16 units (Windows limit
    /// check).
    pub longest_rel_utf16: usize,
    /// Over [`TREE_MAX_ENTRIES`] entries or [`TREE_MAX_DEPTH`] levels:
    /// the counts are a lower bound.
    pub truncated: bool,
    /// A symlink or reparse point inside.
    pub symlink: bool,
    /// A `.part`/`.crdownload` file inside.
    pub partial: bool,
    /// A zero-byte file inside: a partial download for most systems, an
    /// ordinary file in a console dump (systems batch 3 D24).
    #[serde(default)]
    pub zero_bytes: bool,
    /// A file modified within the `recent` window.
    pub recent: bool,
    /// A cloud placeholder inside.
    pub cloud_only: bool,
    /// [`folder_tree_digest`](crate::dedupe::keys::folder_tree_digest) of
    /// the files counted (duplicates by folder, adjustments spec D19);
    /// `None` for a truncated tree, a tree with a link or an unreadable
    /// folder or entry, or no files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

/// Measures the tree below `dir` with `read_dir` and `symlink_metadata`
/// only (never a file's content), without following links, within
/// [`TREE_MAX_ENTRIES`] and [`TREE_MAX_DEPTH`] (spec D27).
pub fn tree_summary(dir: &Path, opts: &WalkOptions) -> TreeSummary {
    tree_summary_excluding(dir, opts, &[])
}

/// [`tree_summary`] of a game folder on its own: no pile around it, no
/// depth cap of its own, nothing held back as recent.
pub fn plain_tree(dir: &Path) -> TreeSummary {
    tree_summary(
        dir,
        &WalkOptions {
            descend_sorted: false,
            only: None,
            skip_dirs: Vec::new(),
            roms_root: None,
            art_dirs: &[],
            ignored_dirs: &[],
            now: std::time::SystemTime::now(),
            recent: std::time::Duration::ZERO,
            probe: &OsMetaProbe,
            max_depth: 0,
            profile: None,
            cache: None,
        },
    )
}

/// [`tree_summary`] that never enters the folders in `exclude` (a game
/// folder's fixed folders, game folders spec D5): they count neither in
/// the size nor in the digest.
pub fn tree_summary_excluding(dir: &Path, opts: &WalkOptions, exclude: &[PathBuf]) -> TreeSummary {
    let mut listed: Vec<(String, u64)> = Vec::new();
    let mut unreadable = false;
    let mut out = tree_walk(dir, opts, exclude, &mut listed, &mut unreadable);
    // A folder or entry that could not be read hides files: the digest of
    // what was seen could match a copy without them (spec D19).
    if !out.truncated && !out.symlink && !unreadable && !listed.is_empty() {
        out.digest = Some(crate::dedupe::keys::folder_tree_digest(&mut listed));
    }
    out
}

/// The tree digest of the folder game `dir`, measured from metadata only
/// as [`tree_summary`] does.
pub fn tree_digest(dir: &Path) -> Option<String> {
    tree_now(dir).digest
}

/// [`tree_now`] without the fixed folders (`Updates/`, `DLC/`, `Mods/`,
/// `Cheats/`, `Extras/`, `Saves/`) directly inside `dir` (game folders
/// spec D5): what a library scan measures a folder game as.
pub fn tree_now_without_fixed(dir: &Path) -> TreeSummary {
    let fixed: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    crate::game_folder::FixedFolder::from_dir_name(&e.file_name().to_string_lossy())
                        .is_some()
                        && fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir())
                })
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default();
    if fixed.is_empty() {
        return tree_now(dir);
    }
    let opts = WalkOptions {
        descend_sorted: false,
        only: None,
        skip_dirs: Vec::new(),
        roms_root: None,
        art_dirs: &[],
        ignored_dirs: &[],
        now: UNIX_EPOCH,
        recent: Duration::ZERO,
        probe: &OsMetaProbe,
        max_depth: MAX_DEPTH,
        profile: None,
        cache: None,
    };
    tree_summary_excluding(dir, &opts, &fixed)
}

/// [`tree_summary`] of the folder game `dir` with the defaults a scan
/// uses (no recent window): what a plan measured, measured again.
pub fn tree_now(dir: &Path) -> TreeSummary {
    let opts = WalkOptions {
        descend_sorted: false,
        only: None,
        skip_dirs: Vec::new(),
        roms_root: None,
        art_dirs: &[],
        ignored_dirs: &[],
        now: UNIX_EPOCH,
        recent: Duration::ZERO,
        probe: &OsMetaProbe,
        max_depth: MAX_DEPTH,
        profile: None,
        cache: None,
    };
    tree_summary(dir, &opts)
}

fn tree_walk(
    dir: &Path,
    opts: &WalkOptions,
    exclude: &[PathBuf],
    listed: &mut Vec<(String, u64)>,
    unreadable: &mut bool,
) -> TreeSummary {
    let mut out = TreeSummary::default();
    let mut seen = 0usize;
    let mut stack: Vec<(PathBuf, usize)> = vec![(dir.to_path_buf(), 0)];
    while let Some((folder, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&folder) else {
            *unreadable = true;
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                *unreadable = true;
                continue;
            };
            seen += 1;
            if seen > TREE_MAX_ENTRIES {
                out.truncated = true;
                return out;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                *unreadable = true;
                continue;
            };
            // A link is a link whatever its name: a `._x` or `Thumbs.db`
            // link must not hide from the gate.
            if meta.file_type().is_symlink() || is_reparse_point(&meta) {
                out.symlink = true;
                continue;
            }
            // Only junk *files* are OS litter: a folder named so is copied
            // with the rest (`write::transfer::list_tree`), so it counts.
            if meta.is_file()
                && (is_appledouble(&name) || is_junk_file(&name) || is_zone_identifier(&name))
            {
                continue;
            }
            if let Ok(rel) = path.strip_prefix(dir) {
                let units = rel.as_os_str().to_string_lossy().encode_utf16().count();
                out.longest_rel_utf16 = out.longest_rel_utf16.max(units);
            }
            if meta.is_dir() {
                if exclude.contains(&path) {
                    continue;
                }
                if depth + 1 > TREE_MAX_DEPTH {
                    out.truncated = true;
                } else {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let len = opts.probe.file_len(&path, &meta);
            if let Ok(rel) = path.strip_prefix(dir) {
                let parts: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                listed.push((parts.join("/"), len));
            }
            out.files += 1;
            out.bytes = out.bytes.saturating_add(len);
            out.largest_file = out.largest_file.max(len);
            let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
            out.newest_mtime_ns = out.newest_mtime_ns.max(mtime_ns(mtime));
            if is_partial_download(&name) {
                out.partial = true;
            }
            if len == 0 {
                out.zero_bytes = true;
            }
            if is_recent(opts.now, mtime, opts.recent) {
                out.recent = true;
            }
            if opts.probe.cloud_only(&path, &meta) {
                out.cloud_only = true;
            }
        }
    }
    out
}

/// Knobs of [`walk`].
pub struct WalkOptions<'a> {
    /// Never entered (the target tree when it is inside the source).
    pub skip_dirs: Vec<PathBuf>,
    /// `<target>/<roms_root>` when inside the source: its system folders
    /// count as sorted, loose files directly in it are candidates.
    pub roms_root: Option<PathBuf>,
    pub art_dirs: &'a [String],
    pub ignored_dirs: &'a [String],
    pub now: SystemTime,
    /// Files modified more recently than this may still be written.
    pub recent: Duration,
    pub probe: &'a dyn MetaProbe,
    /// [`MAX_DEPTH`] in practice.
    pub max_depth: usize,
    /// The target layout: its own folder names count as sorted too
    /// ([`SystemDb::resolve_folder_in`]); `None` = global aliases only.
    pub profile: Option<&'a Profile>,
    /// Where addon verdicts are memoised (mods spec D10); `None` sniffs
    /// every time.
    pub cache: Option<&'a Cache>,
    /// Walk into sorted system folders too (import from a device, library
    /// spec D15): they are still listed in `sorted_folders`, and their
    /// files become candidates with the folder's system as evidence.
    pub descend_sorted: bool,
    /// Walk only these paths (absolute, inside the source; a folder with
    /// its subtree) plus their companions: the files a `.cue`, `.gdi` or
    /// `.m3u` names and the other parts of a split archive (library A.2
    /// D42, a drop import). `None` walks everything.
    pub only: Option<&'a [PathBuf]>,
}

/// `only` plus the companions of its files (A.2 D42): the files a `.cue`,
/// `.gdi` or `.m3u` names, and the parts of the same set beside each one
/// (split archives `Game.7z.002`, `Game.part2.rar`, `Game.r00`, tracks
/// `Game (Track 2).bin`). Only those patterns on the full stem count:
/// `Zelda.zip` never brings `Zelda II (USA).zip`.
fn with_companions(only: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = only.to_vec();
    for path in only {
        if !path.is_file() {
            continue;
        }
        let Some(dir) = path.parent() else { continue };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let (key, dropped_part) = part_key(&name);
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let mut named: Vec<String> = Vec::new();
        if matches!(ext.as_str(), "cue" | "gdi" | "m3u") {
            named = listed_names(path, &ext);
        }
        let Ok(read) = fs::read_dir(dir) else {
            continue;
        };
        for entry in read.flatten() {
            let p = entry.path();
            if out.contains(&p) || !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let n = entry.file_name().to_string_lossy().into_owned();
            let (k, part) = part_key(&n.to_lowercase());
            let same_set = !key.is_empty() && k == key && (part || dropped_part);
            if same_set || named.iter().any(|m| m.eq_ignore_ascii_case(&n)) {
                out.push(p);
            }
        }
    }
    out
}

/// The set a (lowercase) file name belongs to, and whether it is a part
/// of a set: `game.7z.002`, `game.zip.001`, `game.rar.003` → `game.7z` …;
/// `game.part2.rar` and `game.r00` → `game`; `game (track 2).bin` →
/// `game`. Any other name is its own stem (`game.rar` → `game`), not a
/// part.
fn part_key(name: &str) -> (String, bool) {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    // `<archive>.NNN`: the set is the archive name.
    if let Some((head, tail)) = name.rsplit_once('.') {
        if tail.len() == 3 && digits(tail) {
            let archive = head.rsplit_once('.').map(|(_, e)| e);
            if matches!(archive, Some("7z" | "zip" | "rar")) {
                return (head.to_string(), true);
            }
        }
        // `<stem>.partN.rar`
        if tail == "rar" {
            if let Some((stem, part)) = head.rsplit_once('.') {
                if part.strip_prefix("part").is_some_and(digits) {
                    return (stem.to_string(), true);
                }
            }
        }
        // `<stem>.rNN`
        if tail.len() == 3 && tail.starts_with('r') && digits(&tail[1..]) {
            return (head.to_string(), true);
        }
        // `<stem> (Track N).<ext>`
        if let Some(open) = head.rfind(" (track ") {
            let inner = &head[open + " (track ".len()..];
            if inner.strip_suffix(')').is_some_and(digits) {
                return (head[..open].to_string(), true);
            }
        }
        // `<stem>.rar` with `.rNN` parts: the stem; `<stem>.7z` with
        // `.7z.NNN` parts: the archive name. Both are tried by callers
        // through the dropped file's own key.
        if matches!(tail, "7z" | "zip") {
            return (name.to_string(), false);
        }
        return (head.to_string(), false);
    }
    (name.to_string(), false)
}

/// The file names a small `.cue` (`FILE "x.bin"`), `.gdi` (fifth field)
/// or `.m3u` (one per line) sheet names, without folders.
fn listed_names(sheet: &Path, ext: &str) -> Vec<String> {
    let Ok(meta) = fs::metadata(sheet) else {
        return Vec::new();
    };
    if meta.len() > 1 << 20 {
        return Vec::new();
    }
    let Ok(bytes) = fs::read(sheet) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    let base = |s: &str| s.rsplit(['/', '\\']).next().unwrap_or(s).trim().to_string();
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        match ext {
            "cue" => {
                // `get` instead of slicing: a hand-made sheet may put a
                // multibyte char across byte 4, and slicing there panics.
                let rest = line
                    .get(..4)
                    .filter(|head| head.eq_ignore_ascii_case("FILE"))
                    .and_then(|_| line.get(4..))
                    .filter(|rest| !rest.is_empty());
                if let Some(rest) = rest {
                    let rest = rest.trim();
                    let name = if let Some(q) = rest.strip_prefix('"') {
                        q.split('"').next().unwrap_or("")
                    } else {
                        rest.split_whitespace().next().unwrap_or("")
                    };
                    if !name.is_empty() {
                        out.push(base(name));
                    }
                }
            }
            "gdi" => {
                if let Some(start) = line.find('"') {
                    let name = line[start + 1..].split('"').next().unwrap_or("");
                    if !name.is_empty() {
                        out.push(base(name));
                    }
                } else {
                    let fields: Vec<&str> = line.split_whitespace().collect();
                    if fields.len() >= 5 {
                        out.push(base(fields[4]));
                    }
                }
            }
            _ => {
                if !line.is_empty() && !line.starts_with('#') {
                    out.push(base(line));
                }
            }
        }
    }
    out
}

/// Walks `source` without following links or crossing volumes and sorts
/// every entry into the lists of [`Walked`].
///
/// Unreadable sub-folders are skipped; an unreadable `source` is the
/// returned error.
pub fn walk(source: &Path, db: &SystemDb, opts: &WalkOptions) -> io::Result<Walked> {
    fs::read_dir(source)?;
    // A pile picked at a Type X game, or inside one (P5, P16): nothing in
    // it is listed, measured or opened, and nothing leaves the game.
    if inside_folder_per_game(source, db, opts.profile) {
        return Ok(Walked::default());
    }

    let mut out = Walked::default();
    let mut sorted: Vec<(PathBuf, String)> = Vec::new();
    let mut folder_games: Vec<(PathBuf, LeftReason)> = Vec::new();
    let mut console_folders: Vec<WalkFolderGame> = Vec::new();
    let mut folder_conflicts: Vec<(PathBuf, Vec<String>, TreeSummary)> = Vec::new();
    let mut emulator_data: Vec<(PathBuf, LeftReason)> = Vec::new();
    // Folders a probe or the overlay rule leaves whole (plan P-2, D11 d).
    let mut left_dirs: Vec<(PathBuf, LeftReason)> = Vec::new();
    let mut refused_links: Vec<PathBuf> = Vec::new();
    // Fixed folders of the pile directories met so far, by path key (D7).
    let mut fixed_seen: HashMap<String, FixedSeen> = HashMap::new();
    let mut game_content: Vec<(PathBuf, LeftReason)> = Vec::new();
    let mut addons: Vec<AddonCandidate> = Vec::new();
    let mut extras: Vec<ExtraCandidate> = Vec::new();
    // Files that may be addons, judged once the walk knows every ROM
    // (a same-stem patch or cheat stays a companion).
    let mut maybe_addons: Vec<(PathBuf, fs::Metadata)> = Vec::new();
    if let Some(listed) = list_dir(source) {
        // A pile picked at a system folder (Batocera `ps4/`): its fixed
        // folders are never a game's (D3). Deeper system folders are
        // `sorted` and never descended.
        let is_system = source.file_name().is_some_and(|n| {
            db.resolve_folder_in(opts.profile, &n.to_string_lossy())
                .is_some()
        });
        note_fixed_folders(source, &listed, is_system, db, &mut fixed_seen);
    }
    // A pile picked at a folder-per-game system folder (P16): its child
    // folders are games, left in place whole; nothing inside is listed.
    let source_per_game = source
        .file_name()
        .and_then(|n| db.resolve_folder_in(opts.profile, &n.to_string_lossy()))
        .filter(|s| is_folder_per_game(&s.id))
        .map(|s| (s.id.clone(), folder_of(s, db, opts)));
    let skip_keys: Vec<String> = opts.skip_dirs.iter().map(|p| dir_key(p)).collect();
    let roms_root_key = opts.roms_root.as_deref().map(dir_key);
    let mut partial_dirs: Vec<PathBuf> = Vec::new();
    let ignored: Vec<String> = opts
        .ignored_dirs
        .iter()
        .chain(opts.art_dirs)
        .map(|d| d.to_lowercase())
        .collect();
    // Art folders of any layout inside a folder-per-game source are art,
    // never a game (as the scan treats them, P4).
    let per_game_art: Vec<String> = if source_per_game.is_some() {
        builtin_art_dir_names()
            .iter()
            .map(|d| d.to_lowercase())
            .collect()
    } else {
        Vec::new()
    };

    let allowed: Option<Vec<PathBuf>> = opts.only.map(with_companions);
    let walker = WalkDir::new(source)
        .follow_links(false)
        .same_file_system(true)
        .min_depth(1)
        .max_depth(opts.max_depth)
        .into_iter()
        .filter_entry(|entry| {
            if let Some(allowed) = &allowed {
                let p = entry.path();
                let keep = allowed
                    .iter()
                    .any(|a| p.starts_with(a) || (entry.file_type().is_dir() && a.starts_with(p)));
                if !keep {
                    return false;
                }
            }
            if !entry.file_type().is_dir() {
                return true;
            }
            let name = entry.file_name().to_string_lossy();
            // What an Extras job set aside (extras D8) is never walked,
            // nor reported, at any depth.
            if is_set_aside_dir(&name) {
                return false;
            }
            if entry.metadata().is_ok_and(|m| is_reparse_point(&m)) {
                refused_links.push(entry.path().to_path_buf());
                return false;
            }
            if is_hidden(&name) {
                return false;
            }
            if let Some((system, folder)) = &source_per_game {
                let key = name.to_lowercase();
                // The existing skips run first (P4): a partial download is
                // reported as one, the quarantine and target never listed.
                if entry.depth() != 1 || ignored.contains(&key) || per_game_art.contains(&key) {
                    return false;
                }
                if is_partial_download(&name) {
                    partial_dirs.push(entry.path().to_path_buf());
                } else if !skip_keys.contains(&dir_key(entry.path())) {
                    folder_games.push((
                        entry.path().to_path_buf(),
                        LeftReason::FolderGame {
                            system: system.clone(),
                            folder: folder.clone(),
                        },
                    ));
                }
                return false;
            }
            // A game folder's `Mods/`, `Cheats/`, `Extras/` and `Saves/`
            // stay with their game, unread (game folders D7), even when the
            // name is an ignored one (`saves`).
            if !fixed_seen.is_empty() {
                if let Some(FixedSeen::Content { folder, of, base }) =
                    fixed_seen.get(&path_key(entry.path()))
                {
                    // D13: what the user filed in `Mods/` and `Cheats/`
                    // goes with the game, entry by entry.
                    let filed = matches!(folder, FixedFolder::Mods | FixedFolder::Cheats)
                        .then(|| filed_entries(entry.path(), *folder, of, base, opts))
                        .flatten();
                    match filed {
                        Some((found, rows)) => {
                            addons.extend(found);
                            game_content.extend(rows);
                        }
                        None => game_content.push((
                            entry.path().to_path_buf(),
                            LeftReason::GameFolderContent {
                                folder: *folder,
                                of: of.clone(),
                            },
                        )),
                    }
                    return false;
                }
            }
            if ignored.contains(&name.to_lowercase()) {
                return false;
            }
            // Safari keeps an unfinished download inside `<name>.download/`.
            if is_partial_download(&name) {
                partial_dirs.push(entry.path().to_path_buf());
                return false;
            }
            let key = if skip_keys.is_empty() && roms_root_key.is_none() {
                String::new()
            } else {
                dir_key(entry.path())
            };
            if skip_keys.contains(&key) {
                return false;
            }
            if roms_root_key.as_deref() == Some(key.as_str()) {
                return true;
            }
            if is_emulator_data_root(entry.path(), &name) {
                emulator_data.push((
                    entry.path().to_path_buf(),
                    LeftReason::EmulatorData {
                        folder: name.into_owned(),
                    },
                ));
                return false;
            }
            if let Some(system) = db.resolve_folder_in(opts.profile, &name) {
                sorted.push((entry.path().to_path_buf(), system.id.clone()));
                if !opts.descend_sorted {
                    return false;
                }
                // A folder-per-game system's child folders are games;
                // descending would split them, so only plain folders are
                // walked into.
                if is_folder_per_game(&system.id) {
                    return false;
                }
                return true;
            }
            // One listing serves the console probes and the batch 1 rule.
            let Some(listed) = list_dir(entry.path()) else {
                return true;
            };
            if is_shadps4_user_dir(&listed) {
                emulator_data.push((
                    entry.path().to_path_buf(),
                    LeftReason::EmulatorData {
                        folder: name.into_owned(),
                    },
                ));
                return false;
            }
            let overlay = overlay_base(entry.path(), &name);
            if let Some((base, Overlay::Mods)) = &overlay {
                // A shadPS4 `-mods` overlay is a mod of its base (mods
                // spec D4), never walked.
                match mods_overlay(entry.path(), base) {
                    Ok(found) => addons.push(found),
                    Err(reason) => left_dirs.push((entry.path().to_path_buf(), reason)),
                }
                return false;
            }
            // A mod folder or texture pack is one unit, never walked (D4);
            // a mod holding key material is left whole (D18).
            let entries: Vec<(String, bool)> = listed
                .iter()
                .map(|(n, _, is_file)| (n.clone(), !is_file))
                .collect();
            let parent = entry
                .path()
                .parent()
                .and_then(Path::file_name)
                .map(|n| n.to_string_lossy().into_owned());
            if may_be_mod_dir(&name, parent.as_deref(), &entries) {
                match sniff_dir(entry.path()) {
                    DirAddon::Mod { kind, format, key } => {
                        addons.push(dir_candidate(entry.path(), kind, format, key, None));
                        return false;
                    }
                    DirAddon::HoldsKeys => {
                        left_dirs.push((entry.path().to_path_buf(), LeftReason::KeyMaterial));
                        return false;
                    }
                    DirAddon::No => {}
                }
            }
            let names = probe_names(&listed);
            match identify_dir_on_disk(entry.path(), &names) {
                Ok(Some(found)) => {
                    if let Some(leave) = found.leave {
                        let reason = match leave {
                            FolderLeave::NotARom(what) => LeftReason::NotARom { what },
                            FolderLeave::Unreadable => LeftReason::Unreadable,
                        };
                        left_dirs.push((entry.path().to_path_buf(), reason));
                        return false;
                    }
                    console_folders.push(WalkFolderGame {
                        path: entry.path().to_path_buf(),
                        tree: tree_summary(entry.path(), opts),
                        id: found.id,
                        probe: found.probe,
                    });
                    return false;
                }
                Err(conflict) => {
                    folder_conflicts.push((
                        entry.path().to_path_buf(),
                        conflict.systems,
                        tree_summary(entry.path(), opts),
                    ));
                    return false;
                }
                Ok(None) => {}
            }
            // An update overlay no probe proves cannot move alone (D11 d).
            if let Some((base, Overlay::Update)) = overlay {
                left_dirs.push((
                    entry.path().to_path_buf(),
                    LeftReason::GameOverlay { of: base },
                ));
                return false;
            }
            match folder_game_in(&listed, db, opts) {
                Some(reason) => {
                    folder_games.push((entry.path().to_path_buf(), reason));
                    false
                }
                None => {
                    note_fixed_folders(entry.path(), &listed, false, db, &mut fixed_seen);
                    true
                }
            }
        });

    let ignored_exts = ScanOptions::default().ignored_exts;
    let mut siblings: HashMap<PathBuf, HashSet<String>> = HashMap::new();

    for entry in walker {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        let file_type = entry.file_type();
        if file_type.is_dir() {
            if entry.depth() == opts.max_depth && has_children(path) {
                out.deep_folders.push(path.to_path_buf());
            }
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            out.left.push((path.to_path_buf(), LeftReason::Unreadable));
            continue;
        };
        if file_type.is_symlink() || is_reparse_point(&meta) {
            out.left.push((path.to_path_buf(), LeftReason::Symlink));
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if is_appledouble(&name) || is_junk_file(&name) || is_zone_identifier(&name) {
            out.junk += 1;
            continue;
        }
        if is_hidden(&name) {
            out.junk += 1;
            continue;
        }
        // By name, before the size, the siblings or a byte (D4).
        if is_key_material(&name) {
            out.left.push((path.to_path_buf(), LeftReason::KeyMaterial));
            continue;
        }
        // Firmware, shader caches and emulator configs: by name and the
        // folders below the source, before the size (game folders D18).
        if let Some(what) = crate::scan::not_a_game(path.strip_prefix(source).unwrap_or(path)) {
            out.left
                .push((path.to_path_buf(), LeftReason::NotARom { what }));
            continue;
        }
        // Global cheat databases are system data (mods spec D7).
        if is_global_db(&name) {
            out.left.push((
                path.to_path_buf(),
                LeftReason::NotARom {
                    what: crate::identify::sniff::NotARom::EmulatorConfig,
                },
            ));
            continue;
        }
        if is_partial_download(&name)
            || meta.len() == 0
            || has_partial_sibling(&mut siblings, path, &name)
        {
            out.left
                .push((path.to_path_buf(), LeftReason::PartialDownload));
            continue;
        }
        if is_bios_name(&name) {
            out.left.push((path.to_path_buf(), LeftReason::Bios));
            continue;
        }
        let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
        if is_recent(opts.now, mtime, opts.recent) {
            out.left
                .push((path.to_path_buf(), LeftReason::RecentlyModified));
            continue;
        }
        let ext = extension(path);
        // An extensionless file named like a GUID, as the Xbox One and
        // Series store their packages (systems batch 3 D19): a candidate
        // when it has the room for an XVD header and the `msft-xvd` magic
        // at 0x200 (8 bytes peeked, after the key-material check above);
        // a cache blob with such a name, or a placeholder that cannot be
        // peeked without a download, is another file.
        if ext.is_empty() && crate::consoles::xbox::is_guid_name(&name) {
            let cloud_only = opts.probe.cloud_only(path, &meta);
            if !cloud_only
                && meta.len() >= crate::consoles::xbox::XVD_MIN_LEN
                && crate::consoles::xbox::is_xvd_file(path)
            {
                out.candidates.push(WalkCandidate {
                    folder_system: None,
                    path: path.to_path_buf(),
                    cloud_only,
                    ext,
                    size: meta.len(),
                    mtime_ns: mtime_ns(mtime),
                });
            } else {
                out.other_files.push(path.to_path_buf());
            }
            continue;
        }
        // Official extras and tagged music rips (extras spec D6, D15),
        // before the game probes and the addon sniffers claim the file.
        if !opts.probe.cloud_only(path, &meta) {
            if let Some(found) = extra_candidate(path, &ext, meta.len()) {
                extras.push(found);
                continue;
            }
        }
        // Every archive the reader opens is a candidate (a `.rar`, a
        // `.tar.gz`, a `game.gba.gz`), not only zip and 7z, and so is every
        // part of a split 7z: the planner gathers a set's parts into one
        // item that stays (archives spec §3.2 rule 6).
        if db.is_rom_like_extension(&ext) || names_an_archive(&ext) || is_7z_volume(&name) {
            out.candidates.push(WalkCandidate {
                folder_system: None,
                path: path.to_path_buf(),
                cloud_only: opts.probe.cloud_only(path, &meta),
                ext,
                size: meta.len(),
                mtime_ns: mtime_ns(mtime),
            });
        } else if crate::identify::sniff::is_music_ext(&ext) {
            // A music rip, by its extension, never read (extras spec D15).
            out.left.push((
                path.to_path_buf(),
                LeftReason::NotARom {
                    what: crate::identify::sniff::NotARom::Music,
                },
            ));
        } else if may_be_addon_file(&name) && !opts.probe.cloud_only(path, &meta) {
            maybe_addons.push((path.to_path_buf(), meta));
        } else {
            plain_file(&mut out, path, &name, &ext, &ignored_exts);
        }
    }

    // Patches, cheats and MSU-1 sets, now that every ROM is known.
    addons.extend(file_addons(
        &mut out,
        maybe_addons,
        opts.cache,
        &ignored_exts,
    ));

    out.left
        .extend(refused_links.into_iter().map(|p| (p, LeftReason::Symlink)));
    out.left.extend(folder_games);
    out.left.extend(emulator_data);
    out.left.extend(left_dirs);
    out.left.extend(game_content);
    out.left.extend(
        partial_dirs
            .into_iter()
            .map(|p| (p, LeftReason::PartialDownload)),
    );
    if opts.descend_sorted {
        // The closest sorted folder above each candidate names its system.
        for c in &mut out.candidates {
            c.folder_system = sorted
                .iter()
                .filter(|(dir, _)| c.path.starts_with(dir))
                .max_by_key(|(dir, _)| dir.components().count())
                .map(|(_, system)| system.clone());
        }
    }
    out.sorted_folders = sorted;
    console_folders.sort_by(|a, b| a.path.cmp(&b.path));
    out.folder_games = console_folders;
    folder_conflicts.sort_by(|a, b| a.0.cmp(&b.0));
    out.folder_conflicts = folder_conflicts;
    out.candidates.sort_by(|a, b| a.path.cmp(&b.path));
    out.chd_folders = take_chd_folders(&mut out.candidates);
    out.left.sort_by(|a, b| a.0.cmp(&b.0));
    out.sorted_folders.sort();
    out.deep_folders.sort();
    out.companions.sort();
    out.other_files.sort();
    out.child_dirs = fixed_seen
        .into_values()
        .filter_map(|seen| match seen {
            FixedSeen::Child(child) => Some(child),
            FixedSeen::Content { .. } => None,
        })
        .collect();
    out.child_dirs.sort_by(|a, b| a.dir.cmp(&b.dir));
    addons.sort_by(|a, b| a.path.cmp(&b.path));
    out.addons = addons;
    extras.sort_by(|a, b| a.path.cmp(&b.path));
    out.extras = extras;
    Ok(out)
}

/// A file that is neither a ROM candidate nor an addon: a companion when
/// its extension says so, another file otherwise.
fn plain_file(out: &mut Walked, path: &Path, name: &str, ext: &str, ignored_exts: &[String]) {
    if is_companion(name, ext)
        || crate::organize::target::is_wbfs_part(ext)
        || ignored_exts.iter().any(|e| e.as_str() == ext)
    {
        out.companions.push(path.to_path_buf());
    } else {
        out.other_files.push(path.to_path_buf());
    }
}

/// Stem of a file name (up to its last dot) as the companion pass keys
/// it: NFC, lower case, so a same-stem patch the pass would attach is
/// never taken for an addon.
fn stem_key(name: &str) -> String {
    crate::write::name_key(name.rsplit_once('.').map_or(name, |(stem, _)| stem))
}

/// Up to two parent folder names of `path`, nearest first.
fn parent_names(path: &Path) -> Vec<String> {
    path.ancestors()
        .skip(1)
        .filter_map(Path::file_name)
        .take(2)
        .map(|n| n.to_string_lossy().into_owned())
        .collect()
}

/// Judges the files that may be addons (mods spec D2–D4): MSU-1 pieces
/// are gathered by folder; a patch or cheat with the stem of a ROM beside
/// it stays a companion (the existing companion pass keeps it); any other
/// is sniffed (bounded reads, memoised) and becomes an addon, or a plain
/// file when it is none. A code-text `.txt` is a cheat only when its stem
/// is some ROM's stem (D3).
fn file_addons(
    out: &mut Walked,
    files: Vec<(PathBuf, fs::Metadata)>,
    cache: Option<&Cache>,
    ignored_exts: &[String],
) -> Vec<AddonCandidate> {
    let mut found = Vec::new();
    if files.is_empty() {
        return found;
    }
    let mut stems_here: HashSet<(PathBuf, String)> = HashSet::new();
    let mut stems: HashSet<String> = HashSet::new();
    for c in &out.candidates {
        let (Some(dir), Some(name)) = (c.path.parent(), c.path.file_name()) else {
            continue;
        };
        let stem = stem_key(&name.to_string_lossy());
        stems_here.insert((dir.to_path_buf(), stem.clone()));
        stems.insert(stem);
    }
    let mut msu: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    let mut rest = Vec::new();
    for (path, meta) in files {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match path.parent() {
            Some(dir) if is_msu1_piece(&name) => {
                msu.entry(dir.to_path_buf()).or_default().push(name);
            }
            _ => rest.push((path, name, meta)),
        }
    }
    for (dir, names) in msu {
        let sets = msu1_candidates(&dir, &names, None);
        let taken: HashSet<PathBuf> = sets
            .iter()
            .flat_map(|c| {
                std::iter::once(c.path.clone()).chain(c.members.iter().map(|m| dir.join(m)))
            })
            .collect();
        found.extend(sets);
        for name in names {
            let path = dir.join(&name);
            if !taken.contains(&path) {
                plain_file(out, &path, &name, &extension(&path), ignored_exts);
            }
        }
    }
    for (path, name, meta) in rest {
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let ext = extension(&path);
        if stems_here.contains(&(dir, stem_key(&name))) {
            plain_file(out, &path, &name, &ext, ignored_exts);
            continue;
        }
        let parents = parent_names(&path);
        let parents: Vec<&str> = parents.iter().map(String::as_str).collect();
        match sniff_file(&path, &meta, &parents, cache, false) {
            Some((AddonFormat::CodeText, _)) if !stems.contains(&stem_key(&name)) => {
                plain_file(out, &path, &name, &ext, ignored_exts);
            }
            Some(verdict) => found.push(file_candidate(&path, verdict, None)),
            None => plain_file(out, &path, &name, &ext, ignored_exts),
        }
    }
    found
}

/// A shadPS4 `-mods` overlay beside its base `base_name` (mods spec D4):
/// an addon filed under the base, keyed by the title id its name holds.
/// A folder holding key material, or a `<CUSA>-mods` folder whose tree
/// cannot be listed whole, is left as before.
fn mods_overlay(dir: &Path, base_name: &str) -> Result<AddonCandidate, LeftReason> {
    let base = dir
        .parent()
        .map_or_else(|| PathBuf::from(base_name), |p| p.join(base_name));
    let (kind, format, key) = match crate::addons::mods::sniff_mod_dir_on_disk(dir) {
        Ok(crate::addons::mods::ModVerdict::HoldsKeys) => return Err(LeftReason::KeyMaterial),
        Ok(crate::addons::mods::ModVerdict::Mod { kind, format, key }) => (kind, format, key),
        // A `<CUSA>-mods` name is always a mod: not one means its tree
        // could not be listed (it may hide a key).
        _ if dir
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.get(..9))
            .and_then(crate::addons::valid_sony_serial)
            .is_some() =>
        {
            return Err(LeftReason::GameOverlay {
                of: base_name.to_string(),
            })
        }
        _ => (AddonKind::Mod, AddonFormat::Shadps4Mods, AddonKey::None),
    };
    Ok(dir_candidate(dir, kind, format, key, Some(base)))
}

/// Paths left where they are, each with its reason.
type LeftRows = Vec<(PathBuf, LeftReason)>;

/// The entries the user filed in a pile game folder's `Mods/` or
/// `Cheats/` (mods spec D13): each patch, cheat or mod the sniff knows is
/// an addon filed under `base`; a key is left with
/// [`LeftReason::KeyMaterial`] (never opened); anything else stays with
/// the folder's [`LeftReason::GameFolderContent`] row. `None` when no
/// entry is an addon: the folder keeps its one row, as before.
fn filed_entries(
    dir: &Path,
    folder: FixedFolder,
    of: &str,
    base: &Path,
    opts: &WalkOptions,
) -> Option<(Vec<AddonCandidate>, LeftRows)> {
    let listed = list_dir(dir)?;
    let content = || LeftReason::GameFolderContent {
        folder,
        of: of.to_string(),
    };
    let mut found = Vec::new();
    let mut rows = Vec::new();
    let mut msu = Vec::new();
    for (name, path, _) in listed {
        if is_hidden(&name) {
            continue;
        }
        if is_key_material(&name) {
            rows.push((path, LeftReason::KeyMaterial));
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            rows.push((path, LeftReason::Unreadable));
            continue;
        };
        if meta.file_type().is_symlink() || is_reparse_point(&meta) {
            rows.push((path, LeftReason::Symlink));
            continue;
        }
        if meta.is_dir() {
            match sniff_dir(&path) {
                DirAddon::Mod { kind, format, key } => found.push(dir_candidate(
                    &path,
                    kind,
                    format,
                    key,
                    Some(base.to_path_buf()),
                )),
                DirAddon::HoldsKeys => rows.push((path, LeftReason::KeyMaterial)),
                DirAddon::No => rows.push((path, content())),
            }
            continue;
        }
        if is_partial_download(&name) || meta.len() == 0 || opts.probe.cloud_only(&path, &meta) {
            rows.push((path, content()));
            continue;
        }
        let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
        if is_recent(opts.now, mtime, opts.recent) {
            rows.push((path, LeftReason::RecentlyModified));
            continue;
        }
        if is_msu1_piece(&name) {
            msu.push(name);
            continue;
        }
        let parents = parent_names(&path);
        let parents: Vec<&str> = parents.iter().map(String::as_str).collect();
        match sniff_file(&path, &meta, &parents, opts.cache, true) {
            Some(verdict) => found.push(file_candidate(&path, verdict, Some(base.to_path_buf()))),
            None => rows.push((path, content())),
        }
    }
    let sets = msu1_candidates(dir, &msu, Some(base));
    let taken: HashSet<PathBuf> = sets
        .iter()
        .flat_map(|c| std::iter::once(c.path.clone()).chain(c.members.iter().map(|m| dir.join(m))))
        .collect();
    rows.extend(
        msu.iter()
            .map(|n| dir.join(n))
            .filter(|p| !taken.contains(p))
            .map(|p| (p, content())),
    );
    found.extend(sets);
    (!found.is_empty()).then_some((found, rows))
}

/// Extensions a sheet's tracks use: with a sheet at a folder's root they
/// are its tracks, not further games (§8.1).
pub(crate) const TRACK_EXTS: [&str; 10] = [
    "bin", "img", "raw", "sub", "wav", "iso", "flac", "ape", "ogg", "mp3",
];

/// Sheets of a disc set or a playlist (§8.1).
pub(crate) const SHEET_EXTS: [&str; 4] = ["cue", "gdi", "ccd", "m3u"];

/// Records the fixed folders of the pile directory `dir` lists (game
/// folders D3, D7): `Updates/` and `DLC/` always give their items a role;
/// `Mods/`, `Cheats/`, `Extras/` and `Saves/` are left whole only when
/// `dir` has exactly one base at its root, so a folder of several games
/// (`SNES/Hacks/` with a `Mods/`) is walked as today. Names only, from
/// the listing the walk already took; one `symlink_metadata` per entry
/// named like a fixed folder. `is_system`: `dir` is a system folder, whose
/// fixed folders keep today's behaviour (D3, [`is_system_level_fixed`]).
fn note_fixed_folders(
    dir: &Path,
    listed: &[(String, PathBuf, bool)],
    is_system: bool,
    db: &SystemDb,
    seen: &mut HashMap<String, FixedSeen>,
) {
    if !listed.iter().any(|(name, _, is_file)| {
        !is_file
            && FixedFolder::from_dir_name(name).is_some()
            && !is_system_level_fixed(name, is_system)
    }) {
        return;
    }
    let entries: Vec<(String, bool)> = listed
        .iter()
        .filter(|(name, _, _)| !is_hidden(name))
        .map(|(name, path, is_file)| {
            let is_dir = !is_file
                && (FixedFolder::from_dir_name(name).is_none()
                    || fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()));
            (name.clone(), is_dir)
        })
        .collect();
    let ext_of = |name: &str| extension(Path::new(name));
    let has_sheet = entries
        .iter()
        .any(|(name, is_dir)| !is_dir && SHEET_EXTS.contains(&ext_of(name).as_str()));
    let rom_like = |name: &str| {
        let ext = ext_of(name);
        !is_key_material(name)
            && !is_companion(name, &ext)
            && !(has_sheet && TRACK_EXTS.contains(&ext.as_str()))
            && (db.is_rom_like_extension(&ext) || names_an_archive(&ext))
    };
    let sheet = |name: &str| SHEET_EXTS.contains(&ext_of(name).as_str());
    let (base, fixed) = match classify_listing(&entries, &rom_like, &sheet, false) {
        DirShape::GameFolder { base, fixed } => (Some(base), fixed),
        DirShape::Loose { fixed } => (None, fixed),
        DirShape::Plain => return,
    };
    let of = base.as_ref().map(|base| match base {
        GameBase::File(name) | GameBase::Sheet(name) => (
            Path::new(name)
                .file_stem()
                .map_or_else(|| name.clone(), |s| s.to_string_lossy().into_owned()),
            dir.join(name),
        ),
        GameBase::SelfIsFolderGame => (
            dir.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            dir.to_path_buf(),
        ),
    });
    for (folder, spelling) in fixed {
        let path = dir.join(&spelling);
        let entry = match (folder.child_role(), &of) {
            (Some(role), _) => FixedSeen::Child(ChildDir {
                dir: path.clone(),
                role,
                game_dir: of.as_ref().map(|_| dir.to_path_buf()),
            }),
            (None, Some((of, base))) => FixedSeen::Content {
                folder,
                of: of.clone(),
                base: base.clone(),
            },
            (None, None) => continue,
        };
        seen.insert(path_key(&path), entry);
    }
}

/// The names a console probe sees in a folder listing: key and licence
/// files left out by name (game folders spec D17), so no probe depends
/// on them.
fn probe_names(listed: &[(String, PathBuf, bool)]) -> Vec<String> {
    listed
        .iter()
        .filter(|(name, _, _)| !is_key_material(name))
        .map(|(name, _, _)| name.clone())
        .collect()
}

/// One `read_dir` of `dir`: each entry's name, path and whether it is a
/// file, sorted by name, AppleDouble twins and OS junk left out; `None`
/// when it cannot be listed.
pub(crate) fn list_dir(dir: &Path) -> Option<Vec<(String, PathBuf, bool)>> {
    let mut out: Vec<(String, PathBuf, bool)> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| {
            let is_file = e.file_type().is_ok_and(|t| t.is_file());
            (
                e.file_name().to_string_lossy().into_owned(),
                e.path(),
                is_file,
            )
        })
        .filter(|(name, _, _)| {
            !(is_appledouble(name) || is_junk_file(name) || is_zone_identifier(name))
        })
        .collect();
    out.sort();
    Some(out)
}

/// The folder-game reason of the folder `listed` lists when it directly
/// holds a file proven for one of [`FOLDER_GAME_SYSTEMS`] (spec D15);
/// `None` otherwise. Only a `.wad` is read (its first 4 bytes), never one
/// in the cloud.
fn folder_game_in(
    listed: &[(String, PathBuf, bool)],
    db: &SystemDb,
    opts: &WalkOptions,
) -> Option<LeftReason> {
    let files: Vec<(&String, &PathBuf)> = listed
        .iter()
        .filter(|(name, _, is_file)| *is_file && !(is_hidden(name) || is_key_material(name)))
        .map(|(name, path, _)| (name, path))
        .collect();
    let has = |want: &str| files.iter().any(|(n, _)| n.eq_ignore_ascii_case(want));
    let proven = files
        .iter()
        .find_map(|(name, path)| match extension(Path::new(name)).as_str() {
            "solarus" => Some("solarus"),
            "lutro" => Some("lutro"),
            "scummvm" | "svm" => Some("scummvm"),
            "wad" if starts_like_a_wad(path, opts.probe) => Some("doom"),
            _ => None,
        });
    let proven = proven.or_else(|| (has("main.lua") && has("conf.lua")).then_some("lutro"))?;
    let system = db.get(proven)?;
    Some(LeftReason::FolderGame {
        system: system.id.clone(),
        folder: folder_of(system, db, opts),
    })
}

/// The folder `system` files into under the walk's layout (its first alias
/// without one); the survey swaps in the user's folder names.
fn folder_of(system: &System, db: &SystemDb, opts: &WalkOptions) -> String {
    match opts.profile {
        Some(profile) => system_folder(profile, system, db, &BTreeMap::new()).folder,
        None => system
            .aliases
            .first()
            .cloned()
            .unwrap_or_else(|| system.id.clone()),
    }
}

/// Names of the folders that hold an emulator's own installed data
/// (systems batch 2 §12): Vita3K `ux0`, RPCS3 `dev_hdd0`, Cemu `mlc01`,
/// Ryujinx/yuzu `nand`. Azahar's `sdmc` counts only with its
/// `Nintendo 3DS` child, the name being common elsewhere. A loose
/// `sys_modules` folder (console firmware modules, systems batch 3 D25)
/// counts in any case; shadPS4's user dir is recognised from its
/// listing ([`is_shadps4_user_dir`]).
const EMULATOR_DATA_ROOTS: [&str; 4] = ["ux0", "dev_hdd0", "mlc01", "nand"];

/// Whether the folder `dir` named `name` is an emulator's data root: its
/// files are installed titles, saves and licences that break if moved.
fn is_emulator_data_root(dir: &Path, name: &str) -> bool {
    if EMULATOR_DATA_ROOTS
        .iter()
        .any(|root| name.eq_ignore_ascii_case(root))
        || name.eq_ignore_ascii_case("sys_modules")
    {
        return true;
    }
    name.eq_ignore_ascii_case("sdmc")
        && fs::symlink_metadata(dir.join("Nintendo 3DS")).is_ok_and(|m| m.is_dir())
}

/// Whether the folder `listed` lists is shadPS4's user directory
/// (systems batch 3 D25): it holds both a `sys_modules/` and a
/// `game_data/` directory (`SYSMODULES_DIR`, `METADATA_DIR` of shadPS4's
/// `path_util.h`), names in any case, each checked with
/// `symlink_metadata` (a link is no directory here).
fn is_shadps4_user_dir(listed: &[(String, PathBuf, bool)]) -> bool {
    let dir = |want: &str| {
        listed.iter().any(|(name, path, _)| {
            name.eq_ignore_ascii_case(want) && fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
        })
    };
    dir("sys_modules") && dir("game_data")
}

/// The kind of a shadPS4 overlay folder (systems batch 3 D11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Overlay {
    /// `-mods`: loose replacement files, never walked.
    Mods,
    /// `-UPDATE` or `-patch`: a folder game when a probe proves it.
    Update,
}

/// shadPS4 finds overlays by name: the base folder's path plus one of
/// these suffixes (`src/core/file_sys/fs.cpp`, D11). Matched ASCII
/// case-insensitively (f).
const OVERLAY_SUFFIXES: [(&str, Overlay); 3] = [
    ("-mods", Overlay::Mods),
    ("-UPDATE", Overlay::Update),
    ("-patch", Overlay::Update),
];

/// The base folder name and overlay kind of the folder `dir` named
/// `name` when it is `<base><suffix>` and `<parent>/<base>` is a
/// directory holding `sce_sys/` (one `symlink_metadata` each, D11 d).
fn overlay_base(dir: &Path, name: &str) -> Option<(String, Overlay)> {
    let (base, kind) = OVERLAY_SUFFIXES.iter().find_map(|(suffix, kind)| {
        let cut = name.len().checked_sub(suffix.len()).filter(|&c| c > 0)?;
        let tail = name.get(cut..)?;
        tail.eq_ignore_ascii_case(suffix)
            .then(|| (&name[..cut], *kind))
    })?;
    let base_dir = dir.parent()?.join(base);
    let is_dir = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    (is_dir(&base_dir) && is_dir(&base_dir.join("sce_sys"))).then(|| (base.to_string(), kind))
}

/// Takes out of `candidates` the `.chd` files of every `<set>/` folder
/// that sits beside a `<set>.zip` candidate (any case, a set name per
/// [`is_set_name`]) and directly holds
/// only `.chd` files (junk aside, no sub-folder): MAME's CHD-per-game
/// layout (spec D16). Returns each set with its CHDs, sorted.
fn take_chd_folders(candidates: &mut Vec<WalkCandidate>) -> Vec<(PathBuf, Vec<PathBuf>)> {
    let zips: HashMap<(PathBuf, String), PathBuf> = candidates
        .iter()
        .filter(|c| c.ext == "zip")
        .filter_map(|c| {
            let stem = c.path.file_stem()?.to_string_lossy().to_lowercase();
            is_set_name(&stem).then_some(())?;
            Some(((c.path.parent()?.to_path_buf(), stem), c.path.clone()))
        })
        .collect();
    if zips.is_empty() {
        return Vec::new();
    }
    let mut sets: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    let mut checked: HashMap<PathBuf, bool> = HashMap::new();
    for c in candidates.iter().filter(|c| c.ext == "chd") {
        let Some(folder) = c.path.parent() else {
            continue;
        };
        let (Some(beside), Some(name)) = (folder.parent(), folder.file_name()) else {
            continue;
        };
        let key = (beside.to_path_buf(), name.to_string_lossy().to_lowercase());
        let Some(zip) = zips.get(&key) else {
            continue;
        };
        let only_chds = *checked
            .entry(folder.to_path_buf())
            .or_insert_with(|| holds_only_chds(folder));
        if only_chds {
            sets.entry(zip.clone()).or_default().push(c.path.clone());
        }
    }
    let taken: HashSet<&PathBuf> = sets.values().flatten().collect();
    candidates.retain(|c| !taken.contains(&c.path));
    sets.into_iter()
        .map(|(zip, mut chds)| {
            chds.sort();
            (zip, chds)
        })
        .collect()
}

/// Whether `stem` can be a MAME set name (`sfiii`, `kof98_2`): ASCII
/// letters, digits and `_` only. A console game unpacked beside its zip
/// (`Final Fantasy VII (USA)/`) is never one, so its CHDs stay candidates.
fn is_set_name(stem: &str) -> bool {
    !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Whether `dir` directly holds `.chd` files and nothing else but OS junk.
fn holds_only_chds(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut any = false;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_hidden(&name)
            || is_appledouble(&name)
            || is_junk_file(&name)
            || is_zone_identifier(&name)
        {
            continue;
        }
        if !entry.file_type().is_ok_and(|t| t.is_file()) || extension(Path::new(&name)) != "chd" {
            return false;
        }
        any = true;
    }
    any
}

/// Whether the local file at `path` opens with `IWAD`/`PWAD`; a cloud
/// placeholder is never read (that would download it).
fn starts_like_a_wad(path: &Path, probe: &dyn MetaProbe) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_file() || probe.cloud_only(path, &meta) {
        return false;
    }
    let mut head = [0u8; 4];
    crate::consoles::open_rom(path)
        .and_then(|mut f| io::Read::read_exact(&mut f, &mut head))
        .is_ok()
        && is_doom_wad(&head)
}

/// `name` is a part of a split 7z (`.7z.001`, `.7z.002`, …). Other
/// volume names (`.partN.rar`, `.rNN`, `.zNN`) are either archives already
/// or gathered by their set's first part.
fn is_7z_volume(name: &str) -> bool {
    multi_volume_part(name).is_some()
        && name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether picking `path` means picking a whole personal area or volume:
/// `/`, a drive root, a mounted volume (`/Volumes/X`, `/media/<user>/X`,
/// `/run/media/<user>/X`), the home folder and its Desktop, Documents and
/// Downloads.
pub fn is_broad_root(path: &Path) -> bool {
    let abs = normalize(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()));
    if abs.parent().is_none() {
        return true;
    }
    let parts: Vec<String> = abs
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    if cfg!(unix)
        && matches!(
            parts.as_slice(),
            ["Volumes", _] | ["media", _, _] | ["run", "media", _, _]
        )
    {
        return true;
    }

    let key = path_key(&abs);
    let mut broad: Vec<PathBuf> = Vec::new();
    if let Some(base) = directories::BaseDirs::new() {
        let home = base.home_dir().to_path_buf();
        for child in ["Desktop", "Documents", "Downloads"] {
            broad.push(home.join(child));
        }
        broad.push(home);
    }
    if let Some(user) = directories::UserDirs::new() {
        broad.extend(
            [user.desktop_dir(), user.document_dir(), user.download_dir()]
                .into_iter()
                .flatten()
                .map(Path::to_path_buf),
        );
    }
    broad.iter().any(|b| path_key(&normalize(b)) == key)
}

/// Lexically removes `.` and `..` components.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Comparison key of a path: case-folded where the usual filesystem is
/// case-insensitive (macOS, Windows).
fn path_key(path: &Path) -> String {
    let text = normalize(path).to_string_lossy().into_owned();
    if cfg!(any(target_os = "macos", windows)) {
        text.to_lowercase()
    } else {
        text
    }
}

/// Comparison key of a directory, resolved through symlinks when it
/// exists so a canonical `skip_dirs` entry matches a walk started from a
/// symlinked or relative source.
fn dir_key(path: &Path) -> String {
    let resolved = fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf());
    path_key(&resolved)
}

/// Whether `dir` holds anything besides OS metadata and hidden entries.
fn has_children(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|it| {
        it.flatten().any(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !(is_hidden(&name) || is_junk_file(&name) || is_zone_identifier(&name))
        })
    })
}

/// Whether a download is still writing next to `name` (`x.zip` beside
/// `x.zip.part`, `x.zip.crdownload`…). Directory listings are cached.
fn has_partial_sibling(
    cache: &mut HashMap<PathBuf, HashSet<String>>,
    path: &Path,
    name: &str,
) -> bool {
    let Some(dir) = path.parent() else {
        return false;
    };
    let names = cache.entry(dir.to_path_buf()).or_insert_with(|| {
        fs::read_dir(dir)
            .map(|it| {
                it.flatten()
                    .map(|e| e.file_name().to_string_lossy().to_lowercase())
                    .collect()
            })
            .unwrap_or_default()
    });
    let lower = name.to_lowercase();
    PARTIAL_DOWNLOAD_EXTS
        .iter()
        .any(|ext| names.contains(&format!("{lower}.{ext}")))
}

/// Within `recent` of `now`, in either direction (a clock-skewed future
/// mtime counts as fresh only when it is close).
fn is_recent(now: SystemTime, mtime: SystemTime, recent: Duration) -> bool {
    match now.duration_since(mtime) {
        Ok(age) => age < recent,
        Err(ahead) => ahead.duration() < recent,
    }
}

fn mtime_ns(mtime: SystemTime) -> i64 {
    match mtime.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_nanos()).unwrap_or(i64::MAX),
        Err(e) => i64::try_from(e.duration().as_nanos()).map_or(i64::MIN, |n| -n),
    }
}

/// Saves, states, patches, cheats, notes and images.
fn is_companion(name: &str, ext: &str) -> bool {
    let lower = name.to_lowercase();
    COMPANION_EXTS.iter().any(|c| match c.strip_suffix('*') {
        // `Game.state`, `Game.state1`, `Game.state.auto`; not `x.statements.dmg`.
        Some(prefix) => {
            (ext.starts_with(prefix) && ext[prefix.len()..].chars().all(|c| c.is_ascii_digit()))
                || lower.contains(&format!(".{prefix}."))
        }
        None => ext == *c,
    })
}

#[allow(unused_variables)]
pub(crate) fn is_reparse_point(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        return meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0;
    }
    #[allow(unreachable_code)]
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cue_line_with_a_multibyte_char_at_byte_four_does_not_panic() {
        let tmp = tempfile::TempDir::new().unwrap();
        let sheet = tmp.path().join("Game.cue");
        // "FIL€" puts byte 4 inside the euro sign; "ÑFILE" starts multibyte.
        fs::write(
            &sheet,
            "FIL€ \"x.bin\" BINARY\nÑFILE \"y.bin\" BINARY\nfile \"Track 01.bin\" BINARY\n",
        )
        .unwrap();
        assert_eq!(
            listed_names(&sheet, "cue"),
            vec!["Track 01.bin".to_string()]
        );
    }

    #[test]
    fn folder_per_game_suffix_reads_the_launcher_extension() {
        assert_eq!(
            folder_per_game_suffix("Chaos Code.exe").as_deref(),
            Some("exe")
        );
        assert_eq!(
            folder_per_game_suffix("Chaos Code.EXE").as_deref(),
            Some("exe")
        );
        // RetroBat folder suffixes and a mixed-case launcher (spec P8).
        for (name, ext) in [
            ("Homura.parrot", "parrot"),
            ("Homura.TeknoParrot", "teknoparrot"),
            ("Homura.game", "game"),
            ("Homura.AppImage", "appimage"),
            ("Homura.Desktop", "desktop"),
        ] {
            assert_eq!(folder_per_game_suffix(name).as_deref(), Some(ext), "{name}");
        }
        assert_eq!(folder_per_game_suffix("Homura.zip"), None);
        assert_eq!(folder_per_game_suffix("Raiden IV (Type X)"), None);
        assert_eq!(folder_per_game_suffix(".exe"), None);
        assert_eq!(folder_per_game_suffix("  .exe"), None);
        assert_eq!(folder_per_game_suffix("Game.v1.2"), None);
    }

    #[test]
    fn part_keys_match_only_sets_on_the_full_stem() {
        let same = |a: &str, b: &str| {
            let (ka, pa) = part_key(&a.to_lowercase());
            let (kb, pb) = part_key(&b.to_lowercase());
            ka == kb && (pa || pb)
        };
        assert!(same("Game.7z.001", "Game.7z.002"));
        assert!(same("Game.7z", "Game.7z.002"));
        assert!(same("Game.part1.rar", "Game.part2.rar"));
        assert!(same("Game.rar", "Game.r00"));
        assert!(same("Game (Track 1).bin", "Game (Track 2).bin"));
        assert!(same("Game (Track 1).bin", "Game.cue"));
        assert!(!same("Zelda.zip", "Zelda II (USA).zip"));
        assert!(!same("Zelda.zip", "Zelda (Japan).zip"));
        assert!(!same(
            "Super Mario Bros. 3 (USA).nes",
            "Super Mario Bros. 2 (USA).nes"
        ));
        assert!(!same("Game.7z.001", "Other.7z.002"));
        assert!(!same("Game.gb", "Game.gbc"), "two games, not a set");
    }

    #[test]
    fn companions_match_state_slots() {
        assert!(is_companion("Game.state1", "state1"));
        assert!(is_companion("Game.state.auto", "auto"));
        assert!(is_companion("Game.SRM", "srm"));
        assert!(!is_companion("setup.dmg", "dmg"));
    }

    #[test]
    fn recent_is_symmetric_around_now() {
        let now = SystemTime::now();
        let minute = Duration::from_secs(60);
        assert!(is_recent(now, now - Duration::from_secs(5), minute));
        assert!(is_recent(now, now + Duration::from_secs(5), minute));
        assert!(!is_recent(now, now - Duration::from_secs(3600), minute));
    }

    fn tree_opts(probe: &dyn MetaProbe) -> WalkOptions<'_> {
        WalkOptions {
            descend_sorted: false,
            only: None,
            skip_dirs: Vec::new(),
            roms_root: None,
            art_dirs: &[],
            ignored_dirs: &[],
            now: SystemTime::now(),
            recent: Duration::from_secs(60),
            probe,
            max_depth: MAX_DEPTH,
            profile: None,
            cache: None,
        }
    }

    /// A folder the walk cannot list hides its files: the digest of what
    /// was seen would match a copy without them (adjustments spec D19),
    /// so a tree with an unreadable folder has none.
    #[cfg(unix)]
    #[test]
    fn a_tree_with_an_unreadable_folder_has_no_digest() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::TempDir::new().unwrap();
        let full = tmp.path().join("Full");
        let bare = tmp.path().join("Bare");
        for root in [&full, &bare] {
            fs::create_dir_all(root.join("sce_sys")).unwrap();
            fs::write(root.join("sce_sys").join("param.sfo"), b"sfo").unwrap();
        }
        let locked = full.join("dlc");
        fs::create_dir_all(&locked).unwrap();
        fs::write(locked.join("extra.pkg"), b"extra").unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        // Root reads any folder: nothing to prove there.
        let unreadable = fs::read_dir(&locked).is_err();
        let digest = tree_digest(&full);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        if !unreadable {
            return;
        }
        assert!(tree_digest(&bare).is_some());
        assert_eq!(digest, None);
    }

    #[test]
    fn tree_summary_records_zero_bytes_apart_from_partial() {
        // Systems batch 3 D24: an empty file is its own signal.
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().join("G");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("empty.dat"), b"").unwrap();
        let probe = OsMetaProbe;
        let t = tree_summary(&root, &tree_opts(&probe));
        assert!(t.zero_bytes && !t.partial);
        fs::write(root.join("x.iso.part"), b"xx").unwrap();
        let t = tree_summary(&root, &tree_opts(&probe));
        assert!(t.zero_bytes && t.partial);
        // Facts stored before the field read it as false.
        let mut json = serde_json::to_value(&t).unwrap();
        json.as_object_mut().unwrap().remove("zero_bytes");
        let back: TreeSummary = serde_json::from_value(json).unwrap();
        assert!(!back.zero_bytes && back.partial);
    }

    #[test]
    fn tree_summary_counts_metadata_and_stops_past_the_depth_cap() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().join("G");
        let mut deep = root.clone();
        for i in 0..TREE_MAX_DEPTH {
            deep.push(format!("d{i}"));
        }
        fs::create_dir_all(&deep).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        for (path, len) in [(root.join("a.bin"), 3usize), (deep.join("z.bin"), 7)] {
            fs::write(&path, vec![1u8; len]).unwrap();
            fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|f| f.set_modified(old))
                .unwrap();
        }
        fs::write(root.join(".DS_Store"), b"junk").unwrap();
        let probe = OsMetaProbe;
        let t = tree_summary(&root, &tree_opts(&probe));
        // `d0/…/d15` is the 16th level below the folder: still entered.
        assert!(!t.truncated);
        assert_eq!((t.files, t.bytes, t.largest_file), (2, 10, 7));
        assert!(!t.partial && !t.recent && !t.symlink && !t.cloud_only);
        assert!(t.longest_rel_utf16 >= "d0/d1/d2/d3/d4/d5/d6/d7/d8/d9".len());

        // A 17th level is past the cap: not entered, the counts a floor.
        fs::create_dir(deep.join("d16")).unwrap();
        let t = tree_summary(&root, &tree_opts(&probe));
        assert!(t.truncated);
        assert_eq!(t.files, 2);

        fs::remove_dir_all(root.join("d0").join("d1")).unwrap();
        let t = tree_summary(&root, &tree_opts(&probe));
        assert!(!t.truncated);
        assert_eq!(t.files, 1);
        assert_eq!(t.longest_rel_utf16, "a.bin".len());
    }

    #[test]
    fn probes_never_see_key_names() {
        let listed: Vec<(String, PathBuf, bool)> = [
            "EBOOT.BIN",
            "keys.txt",
            "otp.bin",
            "ticket.db",
            "eeprom.bin",
            "Game.edat",
            "x.rap",
            "sce_sys",
        ]
        .iter()
        .map(|n| (n.to_string(), PathBuf::from(n), true))
        .collect();
        assert_eq!(probe_names(&listed), vec!["EBOOT.BIN", "sce_sys"]);
    }

    #[test]
    fn normalize_drops_dot_segments() {
        assert_eq!(normalize(Path::new("/a/./b/../c")), PathBuf::from("/a/c"));
    }
}
