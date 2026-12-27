//! Whether what leaves is in the copy that stays, read from both of them
//! just before the move (storage spec, third check).
//!
//! A plan groups by what is cheap to know: hashes read on another day, a
//! title id, the serial of a disc, the paths and sizes of a folder. None of
//! that says that the copy that stays is whole: one cut short, or one
//! whose size was set before its bytes came, keeps all of it. So before an
//! extra goes, every byte of it is looked for in the keeper:
//!
//! - files of the same sizes: byte by byte;
//! - one ROM in two containers (a zip, a header, another byte order): the
//!   SHA1 of the ROM, read again from both;
//! - one disc in two formats: sector by sector;
//! - a folder: each of its files, by its place.
//!
//! What cannot be compared this way (a CHD and another one, an NSP and an
//! XCI) is not a copy: the plan only reports it ([`comparable`]). The one
//! exception is a Wii U `.wua` over the folder it was made from, whose
//! footer is written last and says that it is whole.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use unicode_normalization::UnicodeNormalization;

use crate::archive::detect::by_extension;
use crate::archive::Limits;
use crate::consoles::open_rom;
use crate::disc::pbp::Contents;
use crate::disc::source::USER_BYTES;
use crate::disc::{
    parse_sheet, primary_track, Cso, FileSource, Pbp, SectorLayout, SectorSource, Sheet, SheetKind,
};
use crate::identify::hash::{hash_stream, HeaderRule};
use crate::systems::SystemDb;
use crate::write::name_key;

use super::archive::ArchiveEntryListing;
use super::keys::{catalogue_crcs, sheet_layout};
use super::source::EntryListing;
use super::units::{Unit, UnitKind};
use super::{Relation, UnitRef};

/// Bytes compared at a time.
const CHUNK: usize = 256 * 1024;

/// What reading both copies said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Proof {
    /// Everything that would leave is in the copy that stays.
    Held,
    /// It is not, or it could not be read.
    NotHeld,
    /// Cancelled halfway.
    Stopped,
}

impl Proof {
    pub(crate) fn when(held: bool) -> Proof {
        if held {
            Proof::Held
        } else {
            Proof::NotHeld
        }
    }
}

/// The file or folder at `path` is there with something in it, and is not a
/// package its own header says was cut short.
pub(crate) fn looks_whole(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(m) if m.is_dir() => folder_files(path).is_ok_and(|files| !files.is_empty()),
        Ok(m) => {
            m.len() > 0
                && crate::consoles::whole::is_whole(path).is_ok_and(|whole| whole != Some(false))
        }
        Err(_) => false,
    }
}

/// The external programs a proof may read an archive with.
#[derive(Clone, Copy)]
pub(crate) struct Tools<'a> {
    /// The user lets them run.
    pub on: bool,
    /// None is taken from inside these folders.
    pub avoid: &'a [&'a Path],
}

impl Tools<'_> {
    fn listing(self) -> ArchiveEntryListing {
        let limits = Limits {
            external_tools: self.on,
            ..Limits::default()
        };
        ArchiveEntryListing::with_tools(limits, self.avoid)
    }
}

/// [`proves`] for two games known by their paths: `keeper` is its main file
/// or its folder, `leaves` every file that goes, the main one first.
pub(crate) fn proves_paths(
    keeper: &Path,
    leaves: &[PathBuf],
    system: &str,
    relation: Relation,
    tools: Tools,
    cancel: &AtomicBool,
) -> Proof {
    let arcade = db().get(system).is_some_and(|s| s.arcade);
    let unit = |primary: &Path, files: Vec<PathBuf>| UnitRef {
        primary: primary.to_path_buf(),
        kind: if primary.is_dir() {
            UnitKind::Folder
        } else if files.len() > 1 {
            UnitKind::DiscSet
        } else if by_extension(&ext_of(primary)).is_none() {
            UnitKind::Single
        } else if arcade {
            UnitKind::Arcade
        } else {
            UnitKind::Zip
        },
        files,
        mtime_ns: 0,
        in_library: false,
        mtimes_ns: Vec::new(),
        holds_children: false,
    };
    let (Some(first), Ok(files)) = (leaves.first(), set_of(keeper, 0)) else {
        return Proof::NotHeld;
    };
    let (stays, gone) = (unit(keeper, files), unit(first, leaves.to_vec()));
    proves(&stays, &gone, system, relation, &[], tools, cancel)
}

/// `path` and every file its sheet or its playlist names.
fn set_of(path: &Path, depth: usize) -> io::Result<Vec<PathBuf>> {
    let mut out = vec![path.to_path_buf()];
    if ext_of(path) == "ccd" {
        out.push(path.with_extension("img"));
        return Ok(out);
    }
    let Some(sheet) = read_sheet(path) else {
        return Ok(out);
    };
    let dir = path.parent().unwrap_or(Path::new(""));
    for name in &sheet.files {
        let file = dir.join(name.replace('\\', "/"));
        fs::metadata(&file)?;
        if depth == 0 && is_sheet(&file) {
            out.extend(set_of(&file, 1)?);
        } else {
            out.push(file);
        }
    }
    Ok(out)
}

/// The files of a unit that hold the game: no sheet, no playlist.
fn data_files(u: &UnitRef) -> Vec<&Path> {
    u.files
        .iter()
        .map(PathBuf::as_path)
        .filter(|f| !is_sheet(f) && ext_of(f) != "m3u")
        .collect()
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn is_sheet(path: &Path) -> bool {
    matches!(ext_of(path).as_str(), "cue" | "gdi" | "ccd")
}

fn len_of(path: &Path) -> Option<u64> {
    fs::metadata(path).ok().map(|m| m.len())
}

/// For each data file of `extra`, one of `keeper` of the same size, never
/// one twice. `None` when one has none.
fn pairs<'u>(keeper: &'u UnitRef, extra: &'u UnitRef) -> Option<Vec<(&'u Path, &'u Path)>> {
    let mut left: Vec<Option<(&Path, u64)>> = data_files(keeper)
        .into_iter()
        .map(|f| Some((f, len_of(f)?)))
        .collect();
    let mut out = Vec::new();
    for (n, f) in data_files(extra).into_iter().enumerate() {
        let len = len_of(f)?;
        let fits = |slot: &Option<(&Path, u64)>| slot.is_some_and(|(_, l)| l == len);
        // Its own place in the set first: two tracks may be of one size.
        let at = left
            .get(n)
            .filter(|s| fits(s))
            .map(|_| n)
            .or_else(|| left.iter().position(fits))?;
        out.push((left[at].take()?.0, f));
    }
    (!out.is_empty()).then_some(out)
}

/// Whether [`proves`] can compare the two at all, from names and sizes
/// only: a plan does not offer what apply would refuse.
pub(crate) fn comparable(keeper: &UnitRef, extra: &UnitRef, relation: Relation) -> bool {
    if relation == Relation::Version {
        return true;
    }
    if wua_of_folder(keeper, extra) {
        return true;
    }
    match (keeper.kind, extra.kind) {
        (UnitKind::Folder, UnitKind::Folder) => return true,
        // A folder game and an archive of it, by the archive's listing.
        (UnitKind::Folder, _) => return by_extension(&ext_of(&extra.primary)).is_some(),
        (_, UnitKind::Folder) => return by_extension(&ext_of(&keeper.primary)).is_some(),
        _ => {}
    }
    if loses_its_sheet(&keeper.files, &extra.files) {
        return false;
    }
    if pairs(keeper, extra).is_some() {
        return true;
    }
    match relation {
        // One ROM in two containers, or two archives of one set.
        Relation::Exact => {
            let rom = |k| matches!(k, UnitKind::Single | UnitKind::Zip | UnitKind::Arcade);
            // The dumps of these consoles are containers of their own: only
            // their title id says that two of them are one game.
            let title = |u: &UnitRef| TITLE_CONTAINERS.contains(&ext_of(&u.primary).as_str());
            let both = rom(keeper.kind) && rom(extra.kind);
            (both || one_is_zipped(keeper, extra)) && !title(keeper) && !title(extra)
        }
        // One of the library would be offered and then refused. Organizing
        // says it of an archive that arrives, and it stays where it is.
        _ if [keeper, extra]
            .iter()
            .any(|u| u.in_library && is_packed_disc(u)) =>
        {
            false
        }
        _ => one_data_track(extra).is_some() && first_track(keeper).is_some(),
    }
}

/// A disc with its tracks in an archive, or several.
pub(super) fn is_packed_set(u: &Unit) -> bool {
    u.kind == UnitKind::Image && by_extension(&u.ext.to_lowercase()).is_some()
}

/// A disc in an archive, which is not read sector by sector.
fn is_packed_disc(u: &UnitRef) -> bool {
    u.kind != UnitKind::Chd && by_extension(&ext_of(&u.primary)).is_some()
}

/// One is a disc image, and the other an archive with one inside.
fn one_is_zipped(a: &UnitRef, b: &UnitRef) -> bool {
    matches!(
        (a.kind, b.kind),
        (UnitKind::Image, UnitKind::Zip) | (UnitKind::Zip, UnitKind::Image)
    ) && [a, b]
        .iter()
        .all(|u| u.kind == UnitKind::Zip || is_loose_image(u))
}

/// A disc image that is one file, and no archive.
fn is_loose_image(u: &UnitRef) -> bool {
    u.kind == UnitKind::Image && u.files.len() == 1 && by_extension(&ext_of(&u.primary)).is_none()
}

/// The disc `extra` has a sheet that finds all its tracks, and `keeper` is
/// the same bytes with none that does: many emulators open the sheet only.
pub(super) fn loses_its_sheet(keeper: &[PathBuf], extra: &[PathBuf]) -> bool {
    let raw = keeper
        .iter()
        .any(|f| matches!(ext_of(f).as_str(), "bin" | "img" | "raw"));
    raw && !has_a_sheet(keeper) && has_a_sheet(extra)
}

fn has_a_sheet(files: &[PathBuf]) -> bool {
    files.iter().filter(|f| is_sheet(f)).any(|sheet| {
        if ext_of(sheet) == "ccd" {
            return true;
        }
        read_sheet(sheet).is_some_and(|s| {
            s.files.iter().all(|name| {
                let name = name_key(name.rsplit(['/', '\\']).next().unwrap_or(name));
                files.iter().any(|f| {
                    f.file_name()
                        .is_some_and(|n| name_key(&n.to_string_lossy()) == name)
                })
            })
        })
    })
}

/// What an archive may hold beside its ROM.
const BESIDE_A_ROM: [&str; 15] = [
    "txt", "nfo", "diz", "url", "htm", "html", "md", "sfv", "jpg", "jpeg", "png", "gif", "pdf",
    "rtf", "doc",
];

/// Dumps that are never the same bytes in another container.
const TITLE_CONTAINERS: [&str; 14] = [
    "nsp", "nsz", "xci", "xcz", "cia", "3ds", "cci", "cxi", "app", "wad", "pkg", "vpk", "wua",
    "zar",
];

/// Reads both copies and says whether what leaves with `extra` is in
/// `keeper`. `crcs` are the catalogue sums the plan knew the keeper by: a
/// keeper that is another version of the extra has other bytes, so it only
/// has to be what the catalogue says it is.
pub(crate) fn proves(
    keeper: &UnitRef,
    extra: &UnitRef,
    system: &str,
    relation: Relation,
    crcs: &[(u32, u64)],
    tools: Tools,
    cancel: &AtomicBool,
) -> Proof {
    let look = Look {
        rule: db().get(system).map(|s| s.header).unwrap_or_default(),
        listing: tools.listing(),
        cancel,
    };
    let held = if relation == Relation::Version {
        look.is_catalogued(keeper, crcs)
    } else {
        look.holds(keeper, extra)
    };
    if cancel.load(Ordering::Relaxed) {
        return Proof::Stopped;
    }
    match held {
        Ok(true) => Proof::Held,
        Ok(false) | Err(_) => Proof::NotHeld,
    }
}

/// Whether the file at `path` is named as a game of some system.
pub(crate) fn is_rom_name(path: &Path) -> bool {
    db().is_rom_like_extension(&ext_of(path))
}

/// Whether the two files of each pair are the same, byte by byte. A key is
/// never opened: being there is all that is known of it.
pub(crate) fn same_files(pairs: &[(PathBuf, PathBuf)], cancel: &AtomicBool) -> Proof {
    let look = Look {
        rule: HeaderRule::Plain,
        listing: ArchiveEntryListing::new(Limits::default()),
        cancel,
    };
    let is_key = |p: &Path| {
        let name = p.file_name().map(|n| n.to_string_lossy());
        ext_of(p) == "key" || name.is_some_and(|n| crate::consoles::is_key_material(&n))
    };
    let same = |(a, b): &(PathBuf, PathBuf)| is_key(b) || look.same_bytes(a, b).unwrap_or(false);
    let held = pairs.iter().all(same);
    if cancel.load(Ordering::Relaxed) {
        return Proof::Stopped;
    }
    Proof::when(held)
}

pub(super) fn db() -> &'static SystemDb {
    static DB: OnceLock<SystemDb> = OnceLock::new();
    DB.get_or_init(SystemDb::builtin)
}

/// A folder dump of a Wii U game beside the `.wua` that stays.
fn wua_of_folder(keeper: &UnitRef, extra: &UnitRef) -> bool {
    extra.kind == UnitKind::Folder && ext_of(&keeper.primary) == "wua"
}

struct Look<'a> {
    rule: HeaderRule,
    listing: ArchiveEntryListing,
    cancel: &'a AtomicBool,
}

impl Look<'_> {
    fn go_on(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }

    fn holds(&self, keeper: &UnitRef, extra: &UnitRef) -> io::Result<bool> {
        if loses_its_sheet(&keeper.files, &extra.files) {
            return Ok(false);
        }
        if wua_of_folder(keeper, extra) {
            return crate::consoles::zarchive::is_whole(&keeper.primary);
        }
        if keeper.kind == UnitKind::Folder && extra.kind == UnitKind::Folder {
            return self.same_folder(keeper, extra);
        }
        if extra.kind == UnitKind::Folder {
            return self.archive_has(&keeper.primary, &extra.primary);
        }
        if keeper.kind == UnitKind::Folder {
            return self.folder_has(&keeper.primary, &extra.primary);
        }
        if let Some(pairs) = pairs(keeper, extra) {
            let differ = self.differ(&pairs)?;
            if !differ && sheets_held(keeper, extra)? {
                return Ok(true);
            }
            // Two of one format and size that differ: one of them is
            // damaged, wherever that is.
            if differ && pairs.iter().all(|(a, b)| ext_of(a) == ext_of(b)) {
                let rom = matches!(keeper.kind, UnitKind::Single | UnitKind::Zip);
                return Ok(rom && extra.kind == keeper.kind && self.same_rom(keeper, extra)?);
            }
        }
        match (keeper.kind, extra.kind) {
            (UnitKind::Arcade, UnitKind::Arcade) => self.same_set(&keeper.primary, &extra.primary),
            (UnitKind::Single | UnitKind::Zip, UnitKind::Single | UnitKind::Zip)
                if self.same_rom(keeper, extra)? =>
            {
                Ok(true)
            }
            _ if one_is_zipped(keeper, extra) => self.same_rom(keeper, extra),
            _ => self.same_disc(keeper, extra),
        }
    }

    fn differ(&self, pairs: &[(&Path, &Path)]) -> io::Result<bool> {
        for (a, b) in pairs {
            if !self.same_bytes(a, b)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn same_bytes(&self, a: &Path, b: &Path) -> io::Result<bool> {
        let (mut a, mut b) = (open_rom(a)?, open_rom(b)?);
        let (mut x, mut y) = (vec![0u8; CHUNK], vec![0u8; CHUNK]);
        loop {
            self.go_on()?;
            let (n, m) = (read_full(&mut a, &mut x)?, read_full(&mut b, &mut y)?);
            if n != m || x[..n] != y[..m] {
                return Ok(false);
            }
            if n == 0 {
                return Ok(true);
            }
        }
    }

    /// Every file of the folder that leaves is in the one that stays, at
    /// the same place whatever its case.
    fn same_folder(&self, keeper: &UnitRef, extra: &UnitRef) -> io::Result<bool> {
        let there = folder_files(&keeper.primary)?;
        let leaves = folder_files(&extra.primary)?;
        for (place, file) in &leaves {
            let Some(twin) = there.get(place) else {
                return Ok(false);
            };
            if len_of(twin) != len_of(file) || !self.same_bytes(twin, file)? {
                return Ok(false);
            }
        }
        Ok(!leaves.is_empty())
    }

    /// Every file of the archive at `archive` by its place, below the one
    /// folder that holds them all if there is one: its number, sum and size.
    fn listed(&self, archive: &Path) -> io::Result<BTreeMap<String, (usize, u32, u64)>> {
        let entries = self.listing.list(archive)?.unwrap_or_default();
        let top = |name: &str| name.split_once('/').map(|(top, _)| top.to_string());
        let place = |name: &str| place_of(&name.replace('\\', "/"));
        let names: Vec<String> = entries.iter().map(|e| place(&e.name)).collect();
        let first = names.first().and_then(|n| top(n));
        let shared = first.filter(|t| names.iter().all(|n| top(n).as_ref() == Some(t)));
        let mut out = BTreeMap::new();
        for (n, (e, name)) in entries.iter().zip(&names).enumerate() {
            let name = shared.as_ref().map_or(&name[..], |t| &name[t.len() + 1..]);
            let Some(crc) = e.crc32 else {
                return Err(io::Error::other("the archive has no sums"));
            };
            out.insert(format!("/{name}"), (n, crc, e.size));
        }
        Ok(out)
    }

    fn crc_of(&self, path: &Path) -> io::Result<u32> {
        let mut file = open_rom(path)?;
        let (mut sum, mut buf) = (crc32fast::Hasher::new(), vec![0u8; CHUNK]);
        loop {
            self.go_on()?;
            match read_full(&mut file, &mut buf)? {
                0 => return Ok(sum.finalize()),
                n => sum.update(&buf[..n]),
            }
        }
    }

    /// The folder that stays has every file of the archive that leaves.
    fn folder_has(&self, folder: &Path, archive: &Path) -> io::Result<bool> {
        let there = folder_files(folder)?;
        let leaves = self.listed(archive)?;
        for (place, (_, crc, size)) in &leaves {
            let Some(file) = there.get(place) else {
                return Ok(false);
            };
            if len_of(file) != Some(*size) || self.crc_of(file)? != *crc {
                return Ok(false);
            }
        }
        Ok(!leaves.is_empty())
    }

    /// The archive that stays has every file of the folder that leaves, and
    /// each one reads well.
    fn archive_has(&self, archive: &Path, folder: &Path) -> io::Result<bool> {
        let there = self.listed(archive)?;
        let leaves = folder_files(folder)?;
        for (place, file) in &leaves {
            let Some((n, crc, size)) = there.get(place) else {
                return Ok(false);
            };
            if len_of(file) != Some(*size) || self.crc_of(file)? != *crc {
                return Ok(false);
            }
            self.listing
                .whole_sha1(archive, *n, HeaderRule::Plain, self.cancel)?;
        }
        Ok(!leaves.is_empty())
    }

    /// The SHA1s of the ROM `u` is, or of each file its archive holds that
    /// is not a text or a picture.
    fn roms(&self, u: &UnitRef) -> io::Result<Vec<String>> {
        self.go_on()?;
        let path = &u.primary;
        if u.kind == UnitKind::Single || is_loose_image(u) {
            let len = fs::metadata(path)?.len();
            let sums = hash_stream(open_rom(path)?, len, self.rule)?;
            let sum = sums.payload_sha1;
            return Ok(vec![sum.ok_or_else(|| io::Error::other("no sum"))?]);
        }
        let entries = self.listing.list(path)?.unwrap_or_default();
        let mut out = Vec::new();
        for (n, e) in entries.iter().enumerate() {
            self.go_on()?;
            if !BESIDE_A_ROM.contains(&ext_of(Path::new(&e.name)).as_str()) {
                out.push(self.listing.whole_sha1(path, n, self.rule, self.cancel)?);
            }
        }
        Ok(out)
    }

    /// One ROM in two containers.
    fn same_rom(&self, keeper: &UnitRef, extra: &UnitRef) -> io::Result<bool> {
        let there = self.roms(keeper)?;
        let leaves = self.roms(extra)?;
        Ok(!leaves.is_empty() && leaves.iter().all(|sum| there.contains(sum)))
    }

    /// Two archives of one arcade set: every entry of the keeper is read,
    /// which checks its sum, and has the ones that leave.
    fn same_set(&self, keeper: &Path, extra: &Path) -> io::Result<bool> {
        let sums = |path: &Path| -> io::Result<Vec<(Option<u32>, u64)>> {
            let entries = self.listing.list(path)?.unwrap_or_default();
            Ok(entries.iter().map(|e| (e.crc32, e.size)).collect())
        };
        let there = sums(keeper)?;
        let all = sums(extra)?
            .iter()
            .all(|e| e.0.is_some() && there.contains(e));
        if !all || there.is_empty() {
            return Ok(false);
        }
        for n in 0..there.len() {
            self.go_on()?;
            self.listing
                .whole_sha1(keeper, n, HeaderRule::Plain, self.cancel)?;
        }
        Ok(true)
    }

    /// The keeper still has the sum the catalogue knows it by.
    fn is_catalogued(&self, keeper: &UnitRef, crcs: &[(u32, u64)]) -> io::Result<bool> {
        let path = &keeper.primary;
        if crcs.is_empty() {
            return Ok(crate::consoles::whole::is_whole(path)? == Some(true));
        }
        if keeper.kind == UnitKind::Single {
            let len = fs::metadata(path)?.len();
            let sums = catalogue_crcs(&hash_stream(open_rom(path)?, len, self.rule)?);
            return Ok(sums.iter().any(|s| crcs.contains(s)));
        }
        let entries = self.listing.list(path)?.unwrap_or_default();
        for (n, e) in entries.iter().enumerate() {
            if e.crc32.is_some_and(|crc| crcs.contains(&(crc, e.size))) {
                self.listing
                    .whole_sha1(path, n, HeaderRule::Plain, self.cancel)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// One disc in two formats: every sector that leaves is in the keeper.
    /// What the keeper's format has no room for (the video and sound of a
    /// Mode 2 disc, in an ISO) is not in it.
    fn same_disc(&self, keeper: &UnitRef, extra: &UnitRef) -> io::Result<bool> {
        if is_packed_disc(keeper) || is_packed_disc(extra) {
            return Ok(false);
        }
        let (Some(a), Some(b)) = (first_track(keeper), one_data_track(extra)) else {
            return Ok(false);
        };
        let (Some(mut there), Some(mut leaves)) = (Image::open(&a)?, Image::open(&b)?) else {
            return Ok(false);
        };
        let contents = there.contents.take();
        let mut n = 0u32;
        loop {
            if n.is_multiple_of(512) {
                self.go_on()?;
            }
            let Some(gone) = leaves.sector(n)? else {
                // A track that ends in the middle of a sector was cut.
                let told = contents.is_none_or(|c| c.has_data(n));
                return Ok(n > 0 && leaves.ends_at(n) && told);
            };
            let held = match there.sector(n)? {
                Some(kept) => kept.holds(&gone),
                None => gone.is_blank(),
            };
            if !held {
                return Ok(false);
            }
            n += 1;
        }
    }
}

/// Every sheet that leaves is told by one of the keeper: without it the
/// tracks of a disc are only bytes. One track needs none.
fn sheets_held(keeper: &UnitRef, extra: &UnitRef) -> io::Result<bool> {
    let layouts = |u: &UnitRef| -> io::Result<Vec<String>> {
        u.files
            .iter()
            .filter(|f| is_sheet(f))
            .map(|f| sheet_layout(f))
            .collect()
    };
    let there = layouts(keeper)?;
    for sheet in extra.files.iter().filter(|f| is_sheet(f)) {
        let one = read_sheet(sheet).is_some_and(|s| s.tracks.len() == 1);
        if !one && !there.contains(&sheet_layout(sheet)?) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn read_sheet(path: &Path) -> Option<Sheet> {
    let kind = SheetKind::from_extension(&ext_of(path))?;
    let mut text = Vec::new();
    open_rom(path)
        .ok()?
        .take(crate::disc::sheets::MAX_SHEET_BYTES as u64)
        .read_to_end(&mut text)
        .ok()?;
    parse_sheet(kind, &text).ok()
}

/// The file with the first data track of the disc `u` is.
fn first_track(u: &UnitRef) -> Option<PathBuf> {
    match ext_of(&u.primary).as_str() {
        "cue" | "gdi" => {
            let sheet = read_sheet(&u.primary)?;
            let track = &sheet.tracks[primary_track(&sheet)?];
            let name = name_key(sheet.files.get(track.file)?);
            data_files(u)
                .into_iter()
                .find(|f| {
                    f.file_name()
                        .is_some_and(|n| name_key(&n.to_string_lossy()) == name)
                })
                .map(Path::to_path_buf)
        }
        "ccd" => Some(u.primary.with_extension("img")),
        "chd" | "m3u" | "mds" | "mdf" | "nrg" | "cdi" => None,
        _ => (u.files.len() == 1).then(|| u.primary.clone()),
    }
}

/// The same, when that track is all there is on the disc: its music, or
/// the subchannels of a protected one, would be lost with it.
fn one_data_track(u: &UnitRef) -> Option<PathBuf> {
    match ext_of(&u.primary).as_str() {
        "cue" | "gdi" => {
            let sheet = read_sheet(&u.primary)?;
            let one = sheet.tracks.len() == 1 && sheet.tracks[0].mode.is_data();
            (one && data_files(u).len() == 1)
                .then(|| first_track(u))
                .flatten()
        }
        "ccd" => None,
        _ => first_track(u),
    }
}

/// One stored sector, as its format keeps it.
struct Sector {
    /// The 2048 bytes of data.
    user: Box<[u8; USER_BYTES]>,
    /// The 2324 bytes of a sector with no error correction (video, sound),
    /// or the 2352 of one of music, when the format keeps them.
    form2: Option<Vec<u8>>,
}

/// What every sector but the ones of music begins with.
const SYNC: [u8; 12] = [0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0];

impl Sector {
    fn holds(&self, gone: &Sector) -> bool {
        match &gone.form2 {
            Some(all) => self.form2.as_ref() == Some(all),
            // Where there is data the keeper has no music.
            None => {
                let music = self.form2.as_ref().is_some_and(|all| all.len() == 2352);
                !music && self.user == gone.user
            }
        }
    }

    fn is_blank(&self) -> bool {
        self.user.iter().all(|b| *b == 0)
            && self
                .form2
                .as_ref()
                .is_none_or(|all| all.iter().all(|b| *b == 0))
    }
}

/// A disc image read from its first sector to its last.
struct Image {
    path: PathBuf,
    src: Box<dyn SectorSource>,
    /// The block formats hold a little decoded data and then stop: they
    /// are opened again.
    blocks: bool,
    len: Option<u64>,
    /// What a PBP says is on its disc.
    contents: Option<Contents>,
}

impl Image {
    fn open(path: &Path) -> io::Result<Option<Image>> {
        let reader = || open_rom(path).map(io::BufReader::new);
        let mut contents = None;
        let (src, blocks, len): (Box<dyn SectorSource>, bool, Option<u64>) =
            match ext_of(path).as_str() {
                "cso" => match Cso::open(reader()?)? {
                    Some(cso) => {
                        let len = cso.image_len();
                        (Box::new(cso), true, Some(len))
                    }
                    None => return Ok(None),
                },
                "pbp" => match Pbp::open(reader()?)? {
                    Some(mut pbp) if pbp.disc_count() == 1 => {
                        contents = Some(pbp.contents(0)?);
                        let disc = OneDisc {
                            pbp,
                            first: 0,
                            held: Vec::new(),
                        };
                        (Box::new(disc), true, None)
                    }
                    _ => return Ok(None),
                },
                _ => {
                    let file = open_rom(path)?;
                    let len = file.metadata()?.len();
                    (Box::new(FileSource::new(file)?), false, Some(len))
                }
            };
        Ok(Some(Image {
            path: path.to_path_buf(),
            src,
            blocks,
            len,
            contents,
        }))
    }

    /// Stored sector `n`; `None` past the end.
    fn sector(&mut self, n: u32) -> io::Result<Option<Sector>> {
        if let Some(s) = self.read(n)? {
            return Ok(Some(s));
        }
        if !self.blocks {
            return Ok(None);
        }
        let Some(again) = Image::open(&self.path)? else {
            return Ok(None);
        };
        *self = again;
        self.read(n)
    }

    fn read(&mut self, n: u32) -> io::Result<Option<Sector>> {
        let Some(raw) = self.src.raw_sector(n)? else {
            return Ok(None);
        };
        let layout = self.src.layout();
        let at = layout.user_offset();
        // The submode of a Mode 2 sector: bit 5 says Form 2.
        let submode = match layout {
            SectorLayout::Raw2352Mode2 => (raw.get(15) == Some(&2)).then(|| raw[18]),
            SectorLayout::Mode2_2336 => raw.get(2).copied(),
            _ => None,
        };
        let music = raw.len() == 2352 && raw[..12] != SYNC;
        let form2 = if music {
            Some(raw.clone())
        } else {
            submode
                .filter(|s| s & 0x20 != 0)
                .and_then(|_| raw.get(at..at + 2324))
                .map(<[u8]>::to_vec)
        };
        let user = raw
            .get(at..at + USER_BYTES)
            .and_then(|u| <[u8; USER_BYTES]>::try_from(u).ok())
            .map(Box::new);
        Ok(user.map(|user| Sector { user, form2 }))
    }

    /// Whether the image is `n` whole sectors.
    fn ends_at(&self, n: u32) -> bool {
        self.len
            .is_none_or(|len| len == u64::from(n) * self.src.layout().sector_size() as u64)
    }
}

/// The disc of a PBP that has one, read a block at a time.
struct OneDisc {
    pbp: Pbp<io::BufReader<fs::File>>,
    /// The sectors of the last block read, and the number of the first.
    first: u32,
    held: Vec<Vec<u8>>,
}

/// Sectors in a block of a PBP.
const PBP_BLOCK: u32 = 16;

impl SectorSource for OneDisc {
    fn layout(&self) -> SectorLayout {
        SectorLayout::Raw2352Mode2
    }

    fn read_user(&mut self, lba: u32, out: &mut [u8; USER_BYTES]) -> io::Result<bool> {
        self.pbp.disc(0)?.read_user(lba, out)
    }

    fn raw_sector(&mut self, n: u32) -> io::Result<Option<Vec<u8>>> {
        let first = n - n % PBP_BLOCK;
        if self.held.is_empty() || self.first != first {
            let mut disc = self.pbp.disc(0)?;
            self.held.clear();
            self.first = first;
            for k in first..first + PBP_BLOCK {
                match disc.raw_sector(k)? {
                    Some(sector) => self.held.push(sector),
                    None => break,
                }
            }
        }
        Ok(self.held.get((n - first) as usize).cloned())
    }
}

/// Every file below `dir` by its place there, lower case. A game folder's
/// own folders (`Updates/`, `Saves/`) are not the game: a copy with one
/// never leaves.
fn folder_files(dir: &Path) -> io::Result<BTreeMap<String, PathBuf>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![(dir.to_path_buf(), String::new())];
    while let Some((folder, place)) = todo.pop() {
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("._") || name == ".DS_Store" {
                continue;
            }
            let kind = entry.file_type()?;
            let at = format!("{place}/{}", place_of(&name));
            if kind.is_dir() {
                todo.push((entry.path(), at));
            } else if kind.is_file() {
                if out.insert(at, entry.path()).is_some() {
                    return Err(io::Error::other("two names that differ by case only"));
                }
            } else {
                return Err(io::Error::other("a link inside the folder"));
            }
        }
    }
    Ok(out)
}

/// A path as every system compares it: NFC, lower case.
fn place_of(path: &str) -> String {
    path.nfc().collect::<String>().to_lowercase()
}

fn read_full(file: &mut fs::File, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}
