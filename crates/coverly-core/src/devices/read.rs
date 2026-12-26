//! Reading the games of a device (devices spec V11). Nothing is written on
//! it, and a read that is not whole gives an error and no games.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::card_format::{CardId, IndexEntry};
use super::card_store::{peek, read_copies, DiskCard, OWN_DIR};
use super::dates::{card_shift, unchanged};
use super::detect::{device_profiles, spelled};
use super::evidence::Evidence;
use super::identity::{resolve_storage, Answers, StorageMatch};
use super::kept::{kept_games, remembered, sure_games, KeptGame};
use super::listing::{below, disagreements, is_below, join, list_places, ListScope, Listing};
use super::store::SystemPatch;
use super::whole::extension;
use super::{
    is_left_out, list_dir, real_dir, ArtPlace, Device, DeviceError, Lineage, NoWay, Place,
    PlaceRole,
};
use crate::library::snapshot::{is_archive, rel, GameKind, ScannedGame, ScannedRoot};
use crate::library::LibraryDb;
use crate::organize::{cluster_size, file_system_is_fat32};
use crate::profiles::{Profile, ProfileFolder};
use crate::scan::classify::{is_skipped_dir, is_skipped_entry};
use crate::scan::{scan_library_with, ScanMemory, ScanOptions};
use crate::systems::SystemDb;
use crate::volumes::{DiskSpace, VolumeResolver};
use crate::write::name_key;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadGame {
    pub game: ScannedGame,
    /// A sheet of it names a file that is not there, or not in its folder.
    pub odd_sheet: bool,
}

/// A complete read of one storage.
#[derive(Clone, Debug)]
pub struct DeviceRead {
    pub storage_id: String,
    pub path: PathBuf,
    /// The user said that it is this card.
    pub answered: bool,
    pub games: Vec<ReadGame>,
    /// Folders beside the ones of the systems that no system claims.
    pub unknown_folders: Vec<String>,
    /// Links where games may be, that were not followed.
    pub skipped_links: Vec<String>,
    pub space: Option<DiskSpace>,
    pub fat32: Option<bool>,
    /// Bytes of a block of its disk.
    pub cluster: Option<u64>,
    pub art_place: Option<ArtPlace>,
    /// The storage has the folder that Android makes.
    pub android: bool,
    /// When it started (Unix seconds).
    pub at: i64,
    /// How much its dates moved since the last one (spec V15).
    pub shift: Option<i64>,
    /// What the scan had to open, by file: its memory for the next one.
    pub learned: BTreeMap<String, Evidence>,
    /// What Coverly's own file on the card says.
    pub card: Option<TakenCard>,
    /// Only these folders were read (from the storage). `None`: all of it.
    pub only: Option<Vec<String>>,
}

impl DeviceRead {
    /// Whether what is at `rel` was read, or would have been.
    pub(super) fn covers(&self, rel: &str) -> bool {
        covers(self.only.as_deref(), rel)
    }
}

fn covers(only: Option<&[String]>, rel: &str) -> bool {
    only.is_none_or(|dirs| dirs.iter().any(|d| rel == d || is_below(rel, d)))
}

/// Coverly's own file on a card, as a read found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakenCard {
    pub id: CardId,
    pub line: Option<Lineage>,
    /// `None` when there is nothing to take: this computer took or wrote
    /// that index already, or there is none.
    pub files: Option<Vec<IndexEntry>>,
}

impl TakenCard {
    /// Its entries that are of a file that is there, by path: with its size
    /// and, but for a trip of the whole card, its date.
    pub(super) fn holding<'a>(
        &'a self,
        now: &dyn Fn(&str) -> Option<(u64, i64)>,
    ) -> HashMap<&'a str, &'a IndexEntry> {
        let there: Vec<(&IndexEntry, i64)> = (self.files.iter().flatten())
            .filter_map(|e| {
                let (size, date) = now(&e.path)?;
                (size == e.size).then_some((e, date))
            })
            .collect();
        let dates: Vec<_> = there.iter().map(|(e, d)| (e.mtime_ns, *d)).collect();
        let shift = card_shift(&dates);
        (there.into_iter())
            .filter(|(e, date)| unchanged(e.mtime_ns, *date, shift))
            .map(|(e, _)| (e.path.as_str(), e))
            .collect()
    }
}

/// The index of the card at `path`, unless it is the one that is remembered.
/// One that comes before it is taken only if the user said that the card is
/// this one: otherwise it is what is left of a write that was cut.
fn take_card(
    path: &Path,
    remembered: Option<&Lineage>,
    answered: bool,
    at: i64,
) -> Option<TakenCard> {
    let id = peek(path).id?;
    let newest = read_copies(&DiskCard::to_read(path), Some(&id), at.div_euclid(86_400)).newest;
    let (line, files) = match newest {
        Some((_, index)) => (Some(index.head.line), Some(index.files)),
        None => (None, None),
    };
    let taken = (remembered.zip(line.as_ref()))
        .is_some_and(|(r, line)| r.is(line) || (!answered && r.comes_from(line)));
    Some(TakenCard {
        id,
        line,
        files: files.filter(|_| !taken),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadStep {
    Listing,
    System {
        name: String,
        done: usize,
        total: usize,
    },
}

/// What a read needs to know besides the database.
#[derive(Clone, Copy)]
pub struct ReadEnv<'a> {
    pub resolver: &'a dyn VolumeResolver,
    pub systems: &'a SystemDb,
    pub answers: &'a Answers,
    pub cancel: &'a AtomicBool,
}

pub(super) fn unix_now() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// The profile of `device` with the user's corrections: its games folder,
/// and the folders of its systems.
pub fn device_profile(
    db: &LibraryDb,
    device: &Device,
    systems: &SystemDb,
) -> Result<Profile, DeviceError> {
    let places = match device.storages.first() {
        Some(storage) => db.device_places(&storage.id)?,
        None => Vec::new(),
    };
    let corrected = db.device_systems(&device.id)?;
    corrected_profile(&device.profile_id, &places, &corrected, systems)
}

fn corrected_profile(
    id: &str,
    places: &[Place],
    corrected: &[SystemPatch],
    systems: &SystemDb,
) -> Result<Profile, DeviceError> {
    let mut profile = (device_profiles().into_iter())
        .map(|p| p.profile)
        .find(|p| p.id == id)
        .ok_or(DeviceError::BadProfile)?;
    if let Some(roms) = places.iter().find(|p| p.role == PlaceRole::Roms) {
        profile.roms_root.clone_from(&roms.rel_path);
    }
    for s in corrected {
        let folder = (s.folder.clone()).filter(|_| systems.get(&s.system_id).is_some());
        let Some(folder) = folder else {
            continue;
        };
        // One folder is of one system: the one the user said.
        let key = folder.to_lowercase();
        (profile.folders)
            .retain(|_, f| !matches!(f, ProfileFolder::Named(n) if n.to_lowercase() == key));
        (profile.folders).insert(s.system_id.clone(), ProfileFolder::Named(folder));
    }
    Ok(profile)
}

/// Where the storage is, when it is certain or the user said it.
pub(super) fn connected(
    db: &LibraryDb,
    storage_id: &str,
    env: &ReadEnv,
) -> Result<(PathBuf, bool), DeviceError> {
    match resolve_storage(db, env.resolver, storage_id, env.answers)? {
        StorageMatch::Sure { path, answered } => Ok((path, answered)),
        StorageMatch::Ask(question) => Err(DeviceError::NeedsAnswer(question)),
        StorageMatch::Offline => Err(DeviceError::NotConnected),
    }
}

/// The same card is still at `path`.
pub(super) fn still_there(
    db: &LibraryDb,
    storage_id: &str,
    env: &ReadEnv,
    path: &Path,
) -> Result<bool, DeviceError> {
    match connected(db, storage_id, env) {
        Ok((now, _)) => Ok(now == path),
        Err(DeviceError::NeedsAnswer(_) | DeviceError::NotConnected) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Reads the games of a storage, listing only its own places.
pub fn read_storage(
    db: &LibraryDb,
    storage_id: &str,
    env: &ReadEnv,
    progress: &mut dyn FnMut(ReadStep),
) -> Result<DeviceRead, DeviceError> {
    read_some(db, storage_id, env, None, progress)
}

/// Reads again only the folders of the systems that `paths` (from the
/// storage) are in: the ones that a job wrote in.
pub fn read_touched(
    db: &LibraryDb,
    storage_id: &str,
    paths: &[&str],
    env: &ReadEnv,
) -> Result<DeviceRead, DeviceError> {
    let storage = db.device_storage(storage_id)?;
    let device = db.device(&storage.device_id)?;
    let roms = device_profile(db, &device, env.systems)?.roms_root;
    let top = |path: &&str| -> Option<String> {
        let below = match roms.as_str() {
            "" => path,
            roms => path.strip_prefix(roms)?.strip_prefix('/')?,
        };
        Some(below.split_once('/')?.0.to_string())
    };
    // One that is in no folder of a system: all of it, then.
    let tops: Option<BTreeSet<String>> = paths.iter().map(top).collect();
    read_some(db, storage_id, env, tops.as_ref(), &mut |_| {})
}

fn read_some(
    db: &LibraryDb,
    storage_id: &str,
    env: &ReadEnv,
    tops: Option<&BTreeSet<String>>,
    progress: &mut dyn FnMut(ReadStep),
) -> Result<DeviceRead, DeviceError> {
    let at = unix_now();
    let storage = db.device_storage(storage_id)?;
    let device = db.device(&storage.device_id)?;
    let (path, answered) = connected(db, storage_id, env)?;
    let card = Card {
        path: &path,
        only: tops,
        profile: device_profile(db, &device, env.systems)?,
        places: db.device_places(storage_id)?,
        corrected: db.device_systems(&device.id)?,
        // Recognised by itself, it is the card of the last sure read, and
        // not the one an answer was given for.
        kept: match answered {
            true => kept_games(db, storage_id)?,
            false => sure_games(db, storage_id)?,
        },
        own: take_card(
            &path,
            remembered(db, &storage, answered)?.as_ref(),
            answered,
            at,
        ),
    };
    let art_place = ArtPlace::of(&card.profile, &path);
    let roms = card.profile.roms_root.clone();
    let read = read_folder(card, env.systems, env.cancel, progress);
    // A card that left in the middle looks like one with holes.
    if !matches!(read, Err(DeviceError::Cancelled)) && !still_there(db, storage_id, env, &path)? {
        return Err(DeviceError::Changed);
    }
    let folder = read?;
    Ok(DeviceRead {
        storage_id: storage_id.to_string(),
        space: env.resolver.space(&path),
        fat32: Some(file_system_is_fat32(&path)),
        cluster: cluster_size(&path),
        art_place: Some(art_place),
        android: real_dir(&path, "Android").is_ok(),
        path,
        answered,
        games: folder.games,
        unknown_folders: folder.unknown,
        skipped_links: folder.skipped_links,
        at,
        shift: folder.shift,
        learned: folder.learned,
        // Only a whole read can take what another computer wrote.
        card: folder.own.filter(|_| tops.is_none()),
        only: tops.map(|tops| tops.iter().map(|t| join(&roms, t)).collect()),
    })
}

/// What a folder that is not a device yet has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub games: usize,
    pub systems: usize,
    pub unknown_folders: Vec<String>,
}

/// Counts the games of the folder at `path` as those of a device would be.
pub fn look_at(
    path: &Path,
    profile_id: &str,
    places: &[Place],
    corrected: &[SystemPatch],
    systems: &SystemDb,
    cancel: &AtomicBool,
) -> Result<Look, DeviceError> {
    let card = Card {
        path,
        only: None,
        profile: corrected_profile(profile_id, places, corrected, systems)?,
        places: places.to_vec(),
        corrected: corrected.to_vec(),
        kept: Vec::new(),
        own: None,
    };
    let found = read_folder(card, systems, cancel, &mut |_| {})?;
    let of: HashSet<&str> = (found.games.iter().map(|g| g.game.system_id.as_str())).collect();
    Ok(Look {
        games: found.games.len(),
        systems: of.len(),
        unknown_folders: found.unknown,
    })
}

/// A card to read, and what is known of it.
struct Card<'a> {
    path: &'a Path,
    /// Only these folders of the games folder.
    only: Option<&'a BTreeSet<String>>,
    profile: Profile,
    places: Vec<Place>,
    corrected: Vec<SystemPatch>,
    kept: Vec<KeptGame>,
    own: Option<TakenCard>,
}

struct ReadFolder {
    games: Vec<ReadGame>,
    unknown: Vec<String>,
    skipped_links: Vec<String>,
    shift: Option<i64>,
    learned: BTreeMap<String, Evidence>,
    own: Option<TakenCard>,
}

fn read_folder(
    card: Card,
    systems: &SystemDb,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(ReadStep),
) -> Result<ReadFolder, DeviceError> {
    let (path, mut profile, mut kept) = (card.path, card.profile, card.kept);
    let roms = std::mem::take(&mut profile.roms_root);
    let games_dir = match real_dir(path, &roms) {
        Ok(dir) => dir,
        Err(NoWay::Bad) => return Err(DeviceError::BadFolder(roms)),
        Err(e) => {
            let link = matches!(e, NoWay::Link).then(|| roms.clone());
            return Err(DeviceError::Incomplete {
                folders: vec![roms],
                links: link.into_iter().collect(),
            });
        }
    };
    if profile.id == "minui" && !roms.is_empty() {
        tagged_folders(&card.corrected, path, &roms, &mut profile, systems);
    }
    let mut opts = ScanOptions {
        confine_references: true,
        ..ScanOptions::default()
    };
    let mut skip = vec![OWN_DIR.to_string(), join(&roms, OWN_DIR)];
    for place in card.places {
        // The folders of saves are not entered (spec V6).
        let saves = matches!(place.role, PlaceRole::Saves | PlaceRole::States);
        if saves && place.rel_path != roms && is_below(&place.rel_path, &roms) {
            let name = place.rel_path.rsplit('/').next().unwrap_or_default();
            if systems.resolve_folder(name).is_none() {
                opts.ignored_dirs.push(name.to_string());
                skip.push(place.rel_path);
            }
        }
    }
    progress(ReadStep::Listing);
    let mut unknown = Vec::new();
    let mut links = BTreeSet::new();
    if roms.is_empty() {
        let found = root_folders(path, &profile, systems, &opts, &skip)?;
        opts.only_folders = Some(found.known);
        unknown = found.unknown;
        links = found.links;
    }
    if let Some(only) = card.only {
        let dirs: Vec<String> = only.iter().map(|t| join(&roms, t)).collect();
        kept.retain(|g| covers(Some(&dirs), &g.rel_path));
        // A folder that the job made may be gone with an undo.
        let is_gone = |t: &String| match real_dir(path, &join(&roms, t)) {
            Err(NoWay::Io(e)) => e.kind() == io::ErrorKind::NotFound,
            _ => false,
        };
        let is_read = |t: &String| (opts.only_folders.as_ref()).is_none_or(|all| all.contains(t));
        let there = only.iter().filter(|t| is_read(t) && !is_gone(t));
        opts.only_folders = Some(there.cloned().collect());
    }
    let enter: Option<BTreeSet<String>> =
        (opts.only_folders.as_ref()).map(|names| names.iter().cloned().collect());
    let scope = ListScope {
        roms: &roms,
        enter: enter.as_ref(),
        skip: &skip,
    };
    let mut listing = list_places(path, &scope, cancel)?;
    listing.links.append(&mut links);
    let mut holes: BTreeSet<String> = std::mem::take(&mut listing.unread).into_iter().collect();
    // One the user pointed at is read, or said not to be.
    let is_read = |folder: &&str| card.only.is_none_or(|only| only.contains(*folder));
    for folder in (card.corrected.iter().filter_map(|s| s.folder.as_deref())).filter(is_read) {
        let rel = join(&roms, folder);
        if matches!(real_dir(path, &rel), Err(NoWay::Link)) {
            listing.links.insert(rel.clone());
            holes.insert(rel);
        }
    }
    if !holes.is_empty() {
        return Err(incomplete(holes, &listing));
    }

    let shift = shift_since(&kept, &listing);
    let mut memory = CardMemory::new(path, &kept, &listing, shift);
    if let Some(own) = &card.own {
        memory.add_index(own);
    }
    // `root` is the games folder, so that the one above is not listed.
    let scan = scan_library_with(
        &games_dir,
        &profile,
        systems,
        &opts,
        &mut memory,
        &mut |p| {
            progress(ReadStep::System {
                name: p.folder,
                done: p.done,
                total: p.total,
            });
        },
    );
    if cancel.load(Ordering::Relaxed) {
        return Err(DeviceError::Cancelled);
    }
    let scanned = ScannedRoot::from_scan(&scan, path, &games_dir);
    holes.extend(disagreements(&listing, &scanned));
    holes.extend(hidden_by_links(&kept, &listing, &scanned));
    // A closed archive that was no game of the card says nothing of the rest.
    let was_there = |u: &str| (kept.iter()).any(|g| g.missing_since.is_none() && g.rel_path == u);
    let unread = scanned.unread.iter();
    holes.extend(
        unread
            .filter(|u| !is_archive(&path.join(u)) || was_there(u))
            .cloned(),
    );
    let had_games = card.only.is_none() && kept.iter().any(|g| g.missing_since.is_none());
    if !scanned.readable || (scanned.games.is_empty() && had_games) {
        holes.insert(roms.clone());
    }
    if !holes.is_empty() {
        return Err(incomplete(holes, &listing));
    }

    let odd: HashSet<String> = (scan.warnings.iter())
        .filter(|w| w.missing_reference)
        .map(|w| rel(&w.path, path))
        .collect();
    let skipped_links = {
        let system = |name: &str| systems.resolve_folder_in(Some(&profile), name);
        let seen = Seen {
            root: path,
            roms: &roms,
            listing: &listing,
            read: (scan.systems.iter())
                .filter(|s| s.system_id.is_some())
                .map(|s| s.folder_name.as_str())
                .collect(),
        };
        seen.links_past(&|top, rest| match rest {
            // What no system claims in the root of a card is not told.
            None => {
                is_unknown(&join(&roms, top), &profile, &opts, &skip)
                    && (system(top).is_some() || (!roms.is_empty() && !top.contains('.')))
            }
            Some(rest) => {
                let ext = extension(rest);
                let plays = system(top).is_some_and(|s| s.extensions.contains(&ext));
                (rest.split('/')).all(|name| is_unknown(name, &profile, &opts, &[]))
                    && (plays || !opts.ignored_exts.contains(&ext))
            }
        })
    };
    if !roms.is_empty() {
        unknown = (scan.systems.into_iter())
            .filter(|s| s.system_id.is_none())
            .map(|s| s.folder_name)
            .filter(|name| is_unknown(&join(&roms, name), &profile, &opts, &skip))
            .collect();
    }
    let games: Vec<ReadGame> = (scanned.games.into_iter())
        .map(|mut game| {
            game.files.retain(|f| !is_left_out(&f.rel_path));
            ReadGame {
                odd_sheet: game.files.iter().any(|f| odd.contains(&f.rel_path)),
                game,
            }
        })
        .collect();
    Ok(ReadFolder {
        learned: memory.learned_by_file(&games),
        games,
        unknown,
        skipped_links,
        shift,
        own: card.own,
    })
}

fn incomplete(folders: BTreeSet<String>, listing: &Listing) -> DeviceError {
    let links: HashSet<String> = listing.links.iter().map(|l| name_key(l)).collect();
    DeviceError::Incomplete {
        links: (folders.iter())
            .filter(|f| links.contains(&name_key(f)))
            .cloned()
            .collect(),
        folders: folders.into_iter().collect(),
    }
}

/// A card as it was read, to tell which of its links say nothing new.
struct Seen<'a> {
    root: &'a Path,
    roms: &'a str,
    listing: &'a Listing,
    /// The folders of systems that were read.
    read: HashSet<&'a str>,
}

impl Seen<'_> {
    /// The links whose games are not in the read, so that nobody takes them
    /// for missing. `counts` says, of a link of the games folder or of one
    /// further down (its path from there), whether games may be behind it.
    fn links_past(&self, counts: &dyn Fn(&str, Option<&str>) -> bool) -> Vec<String> {
        let mut told = HashSet::new();
        (self.listing.links.iter())
            .filter(|link| {
                let Some(inside) = self.below_roms(link) else {
                    return false;
                };
                match inside.split_once('/') {
                    None => counts(inside, None),
                    Some((top, rest)) => self.read.contains(top) && counts(top, Some(rest)),
                }
            })
            .filter(|link| !self.is_another_name(link))
            // Android is asked for several spellings of one name.
            .filter(|link| told.insert(name_key(link)))
            .cloned()
            .collect()
    }

    fn below_roms<'r>(&self, rel: &'r str) -> Option<&'r str> {
        match self.roms {
            "" => Some(rel),
            roms => rel.strip_prefix(roms)?.strip_prefix('/'),
        }
    }

    /// The link leads to something that was read by its own name.
    fn is_another_name(&self, link: &str) -> bool {
        leads_to(self.root, link).is_some_and(|to| {
            let top = self.below_roms(&to).and_then(|to| to.split('/').next());
            top.is_some_and(|top| self.read.contains(top))
                && (self.listing.dirs.contains(&to) || self.listing.files.contains_key(&to))
        })
    }
}

/// Where the link `rel` of a device leads, from its root, going by what is
/// written in it: nothing is followed, as the way may be out of the card or
/// to another computer.
fn leads_to(root: &Path, rel: &str) -> Option<String> {
    let to = std::fs::read_link(root.join(rel)).ok()?;
    let mut at: Vec<String> = Vec::new();
    let rest = if to.is_absolute() {
        let real = root.canonicalize().ok()?;
        plain(&to)
            .strip_prefix(plain(root))
            .or_else(|_| plain(&to).strip_prefix(plain(&real)))
            .ok()?
            .to_path_buf()
    } else {
        let parent = rel.rsplit_once('/').map_or("", |(parent, _)| parent);
        at.extend(
            parent
                .split('/')
                .filter(|p| !p.is_empty())
                .map(String::from),
        );
        to
    };
    let mut down = false;
    for piece in rest.components() {
        match piece {
            Component::CurDir => {}
            // After a name it depends on what that name is.
            Component::ParentDir if !down => {
                at.pop()?;
            }
            Component::Normal(name) => {
                down = true;
                at.push(name.to_str()?.to_string());
            }
            _ => return None,
        }
    }
    Some(at.join("/"))
}

/// Without the mark that Windows puts before some paths.
fn plain(path: &Path) -> &Path {
    let text = path.to_str().and_then(|p| p.strip_prefix(r"\\?\"));
    text.map_or(path, Path::new)
}

/// The links that took the place of something the last read found: what
/// they hide is not known, and it is not gone. The others hide nothing
/// Coverly knew of; some systems come with a few. A name may come back in
/// other capitals or with its accents apart, and in the root of an Android
/// device a link is known by the name that was asked for.
fn hidden_by_links(kept: &[KeptGame], listing: &Listing, scanned: &ScannedRoot) -> Vec<String> {
    if listing.links.is_empty() {
        return Vec::new();
    }
    let now: HashSet<&str> = scanned.games.iter().map(|g| g.rel_path.as_str()).collect();
    let folded: BTreeMap<String, &String> = (listing.links.iter())
        .map(|link| (name_key(link), link))
        .collect();
    // One that is there by another spelling hides nothing.
    let dirs: HashSet<String> = listing.dirs.iter().map(|dir| name_key(dir)).collect();
    let hidden = |way: &str| {
        let key = name_key(way);
        listing.links.contains(way) || (folded.contains_key(&key) && !dirs.contains(&key))
    };
    let mut out = Vec::new();
    for g in kept.iter().filter(|g| g.missing_since.is_none()) {
        if !now.contains(g.rel_path.as_str()) {
            let dir = name_key(&g.rel_path);
            let below = folded.range(format!("{dir}/")..);
            out.extend(
                (below.take_while(|(link, _)| is_below(link, &dir))).map(|(_, l)| (*l).clone()),
            );
        }
        for f in &g.files {
            if !listing.files.contains_key(&f.rel_path) {
                let ends = f.rel_path.match_indices('/').map(|(i, _)| i);
                let ways = ends.chain([f.rel_path.len()]).map(|i| &f.rel_path[..i]);
                out.extend(ways.filter(|way| hidden(way)).map(String::from));
            }
        }
    }
    out
}

/// MinUI names a folder as its user likes and puts the system in a tag at
/// the end: `Game Boy Advance (GBA)`. One folder per system; a second one
/// is among the unknown ones, to be pointed at.
pub(super) fn tagged_folders(
    corrected: &[SystemPatch],
    root: &Path,
    roms: &str,
    profile: &mut Profile,
    systems: &SystemDb,
) {
    let mut taken: HashSet<String> = (corrected.iter())
        .filter(|s| s.folder.is_some())
        .map(|s| s.system_id.clone())
        .collect();
    // What cannot be listed here, the listing says.
    let mut names: Vec<String> = (list_dir(root, roms).into_iter().flatten().flatten())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort_unstable();
    for name in names {
        if systems.resolve_folder_in(Some(profile), &name).is_some() {
            continue;
        }
        let tag = name.strip_suffix(')').and_then(|n| n.rsplit_once('('));
        let system = tag.and_then(|(_, tag)| systems.resolve_folder_in(Some(profile), tag));
        if let Some(id) = system.map(|s| s.id.clone()) {
            if taken.insert(id.clone()) {
                profile.folders.insert(id, ProfileFolder::Named(name));
            }
        }
    }
}

/// What the root of a storage has, when it is its own games folder.
pub(super) struct RootFolders {
    /// The ones of a system.
    pub known: Vec<String>,
    unknown: Vec<String>,
    /// Links, which are neither.
    links: BTreeSet<String>,
}

/// The folders of a storage that is its own games folder. In an Android device the root is not listed: it is
/// asked for each name a system may have, and the rest is not told.
pub(super) fn root_folders(
    root: &Path,
    profile: &Profile,
    systems: &SystemDb,
    opts: &ScanOptions,
    skip: &[String],
) -> Result<RootFolders, DeviceError> {
    let mut known = BTreeSet::new();
    let mut unknown = Vec::new();
    let mut links = BTreeSet::new();
    if real_dir(root, "Android").is_ok() {
        let named = profile.folders.values().filter_map(|f| match f {
            ProfileFolder::Named(n) => Some(n),
            ProfileFolder::Absent => None,
        });
        for name in systems.all().iter().flat_map(|s| &s.aliases).chain(named) {
            for name in [name.clone(), name.to_lowercase(), name.to_uppercase()] {
                match real_dir(root, &name) {
                    Ok(_) => {
                        known.insert(spelled(root, &name));
                    }
                    Err(NoWay::Link) => {
                        links.insert(name);
                    }
                    Err(_) => {}
                }
            }
        }
    } else {
        for entry in list_dir(root, "").map_err(io::Error::from)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            match entry.file_type() {
                Ok(t) if t.is_dir() => {}
                Ok(t) if t.is_symlink() => {
                    links.insert(name);
                    continue;
                }
                _ => continue,
            }
            if systems.resolve_folder_in(Some(profile), &name).is_some() {
                known.insert(name);
            } else if is_unknown(&name, profile, opts, skip) {
                unknown.push(name);
            }
        }
    }
    known.retain(|name| !is_skipped_entry(name, opts));
    unknown.sort_unstable();
    Ok(RootFolders {
        known: known.into_iter().collect(),
        unknown,
        links,
    })
}

/// The folder at `rel_path`, which no system claims, may be one of games
/// that the user can point at.
fn is_unknown(rel_path: &str, profile: &Profile, opts: &ScanOptions, skip: &[String]) -> bool {
    let name = rel_path.rsplit('/').next().unwrap_or_default();
    let key = name_key(rel_path);
    !is_skipped_entry(name, opts)
        && !is_skipped_dir(name, &profile.art_dir_names, opts)
        && !name.eq_ignore_ascii_case("System Volume Information")
        && skip.iter().all(|s| name_key(s) != key)
}

/// The one shift of the dates of the card since its last read.
pub(super) fn shift_since(kept: &[KeptGame], listing: &Listing) -> Option<i64> {
    let mut seen = HashSet::new();
    let pairs: Vec<(i64, i64)> = (kept.iter().flat_map(|g| &g.files))
        .filter(|f| seen.insert(f.rel_path.as_str()))
        .filter_map(|f| {
            let now = listing.files.get(&f.rel_path)?;
            (now.size == f.size).then_some((f.mtime_ns, now.mtime_ns))
        })
        .collect();
    card_shift(&pairs)
}

/// The name a sheet has is of a file in its folder, or below it, that may
/// be told.
pub(super) fn stays_beside(name: &str) -> bool {
    let mut pieces = name.split(['/', '\\']);
    !name.contains(':')
        && pieces.all(|p| !p.is_empty() && p != "..")
        && !is_left_out(&name.replace('\\', "/"))
}

/// What the sheets and the folder games said at the last read, while they
/// did not change.
struct CardMemory<'a> {
    root: &'a Path,
    sheets: HashMap<&'a str, &'a [String]>,
    folders: HashMap<&'a str, bool>,
    /// Its games of one file, and their system: an archive that was one of
    /// them still is.
    games: HashMap<&'a str, &'a str>,
    listing: &'a Listing,
    learned: BTreeMap<String, Evidence>,
}

impl<'a> CardMemory<'a> {
    fn new(
        root: &'a Path,
        kept: &'a [KeptGame],
        listing: &'a Listing,
        shift: Option<i64>,
    ) -> CardMemory<'a> {
        let mut out = CardMemory {
            root,
            sheets: HashMap::new(),
            folders: HashMap::new(),
            games: HashMap::new(),
            listing,
            learned: BTreeMap::new(),
        };
        for g in kept {
            let as_it_was = |f: &super::kept::KeptFile| {
                (listing.files.get(&f.rel_path)).is_some_and(|l| f.holds(l.size, l.mtime_ns, shift))
            };
            for f in g.files.iter().filter(|f| as_it_was(f)) {
                if f.rel_path == g.rel_path {
                    out.games.insert(&f.rel_path, &g.system_id);
                }
                for item in f.evidence.iter().flat_map(|e| &e.items) {
                    if let Evidence::Sheet { names } = item {
                        out.sheets.insert(&f.rel_path, names);
                    }
                }
            }
            let console = (g.files.iter().filter_map(|f| f.evidence.as_ref()))
                .flat_map(|e| &e.items)
                .find_map(|e| match e {
                    Evidence::Folder { console } => Some(*console),
                    _ => None,
                });
            if let Some(console) = console {
                // Every file of the folder must be the one that was there.
                let there = below(listing, &g.rel_path)
                    .filter(|(rel, _)| !is_left_out(rel))
                    .count();
                if there == g.files.len() && g.files.iter().all(as_it_was) {
                    out.folders.insert(&g.rel_path, console);
                }
            }
        }
        out
    }

    /// The same, as another computer learned it.
    fn add_index(&mut self, own: &'a TakenCard) {
        let listing = self.listing;
        let holding = own.holding(&|rel| {
            let f = listing.files.get(rel)?;
            Some((f.size, f.mtime_ns))
        });
        for (path, e) in &holding {
            for item in &e.items {
                match (item, e.folder.as_deref()) {
                    (Evidence::Sheet { names }, _) => {
                        self.sheets.entry(path).or_insert(names);
                    }
                    (Evidence::Folder { console }, Some(folder)) => {
                        // Every file of the folder must be as it was.
                        let all = below(listing, folder)
                            .filter(|(rel, _)| !is_left_out(rel))
                            .all(|(rel, _)| holding.contains_key(rel.as_str()));
                        if all {
                            self.folders.entry(folder).or_insert(*console);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// What was learned, by the file whose row keeps it: a folder game's is
    /// in its first one. A folder that is no game opens nothing worth it.
    fn learned_by_file(&self, games: &[ReadGame]) -> BTreeMap<String, Evidence> {
        let mut out = BTreeMap::new();
        for g in games.iter().map(|g| &g.game) {
            for f in &g.files {
                if let Some(sheet) = self.learned.get(&f.rel_path) {
                    out.insert(f.rel_path.clone(), sheet.clone());
                }
            }
            if let (GameKind::Folder, Some(is), Some(first)) =
                (g.kind, self.learned.get(&g.rel_path), g.files.first())
            {
                out.entry(first.rel_path.clone())
                    .or_insert_with(|| is.clone());
            }
        }
        out
    }
}

impl ScanMemory for CardMemory<'_> {
    fn sheet(&self, path: &Path) -> Option<Vec<String>> {
        let names = self.sheets.get(rel(path, self.root).as_str())?;
        Some(names.to_vec())
    }
    fn console_folder(&self, dir: &Path) -> Option<bool> {
        let dir = rel(dir, self.root);
        // The probes read files further down, and would go through one.
        if self.listing.links_below(&dir).next().is_some() {
            return Some(false);
        }
        self.folders.get(dir.as_str()).copied()
    }
    fn learned_sheet(&mut self, path: &Path, names: &[String]) {
        // Nothing outside its folder is told, nor a licence: such a sheet
        // is read each time, and found odd each time.
        if !names.iter().all(|n| stays_beside(n)) {
            return;
        }
        let names = names.to_vec();
        (self.learned).insert(rel(path, self.root), Evidence::Sheet { names });
    }
    fn learned_folder(&mut self, dir: &Path, is: bool) {
        (self.learned).insert(rel(dir, self.root), Evidence::Folder { console: is });
    }
    fn is_packed_game(&self, path: &Path, system: &str) -> bool {
        let of = self.games.get(rel(path, self.root).as_str());
        of.is_some_and(|id| *id == system)
    }
}
