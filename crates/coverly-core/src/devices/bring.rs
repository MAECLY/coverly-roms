//! What would come from a device to the library, file by file (devices spec
//! V36). It writes nothing on either side, and a file whose name says that it
//! is a save, a licence or a BIOS is counted and never opened.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use super::choice::{load_rules, Pick};
use super::compare::{content_size, contents, like, same_file, title, Like, SideFile, SideGame};
use super::evidence::Evidence;
use super::facts::stamp;
use super::kept::{kept_games, KeptGame};
use super::listing::{is_below, join};
use super::pairs::{device_side, library_games};
use super::plan::{is_sheet, only_games, LeftOut};
use super::read::device_profile;
use super::view::{matching, DeviceRow, RowsQuery, Status};
use super::whole::extension;
use super::{dates, list_dir, real_file, snapshot, Device, DeviceError, NoWay, PlaceRole};
use crate::consoles::{base_of_title, never_travels};
use crate::dedupe::saves::{is_save_folder, is_save_name};
use crate::dedupe::source::NoDats;
use crate::game_folder::{ChildRole, FixedFolder};
use crate::library::moves::Place;
use crate::library::snapshot::{rel as rel_of, FileRole, GameKind};
use crate::library::storage::location_writable;
use crate::library::{LibraryDb, RootState, RootStatus};
use crate::organize::target::{
    check_lengths, default_companion_exts, folder_dir, is_game_folder_system, limit_fat_folders,
    windows_paths, TargetLayout,
};
use crate::organize::{
    file_system_is_fat32, DirIndex, ItemKind, NameMode, OnTaken, OrganizeAction, OrganizeItem,
    OrganizePlan, SourceFp, TransferMode,
};
use crate::profiles::Profile;
use crate::scan::classify::{is_bios_name, is_hidden};
use crate::scan::multifile::Sheets;
use crate::systems::{Family, System, SystemDb};
use crate::volumes::VolumeResolver;
use crate::write::{is_junk_name, mtime_ns, name_key, safe_file_name};

/// FAT32 keeps no file of this size or larger.
const FAT32_LIMIT: u64 = 1 << 32;
/// How deep a folder game is looked at.
const DEEPEST: usize = 32;
/// What only opens a game, whose data is beside it.
const OPENERS: [&str; 6] = ["exe", "com", "bat", "conf", "scummvm", "svm"];
/// Art, texts and what a frontend or a user leaves beside a game, that runs
/// without them.
const BESIDE: [&str; 25] = [
    "png", "jpg", "jpeg", "webp", "mp4", "webm", "txt", "nfo", "diz", "md", "pdf", "html", "htm",
    "rtf", "doc", "url", "xml", "cht", "ips", "bps", "ups", "sfv", "md5", "sha1", "opt",
];
/// Other names that are tried for one game.
const MOST_NAMES: u32 = 99;

/// What a plan needs to know besides the database.
pub struct BringQuery<'a> {
    pub systems: &'a SystemDb,
    pub resolver: &'a dyn VolumeResolver,
    /// The one of the library.
    pub layout: &'a Profile,
    /// Games of the card that come although they seem cut.
    pub also_incomplete: &'a HashSet<String>,
    /// Games of the card that come with another name if theirs is taken.
    pub other_name: &'a HashSet<String>,
    pub cancel: &'a AtomicBool,
}

/// Why a game of the card does not come.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum NotBrought {
    /// Both were read whole, and are the same.
    InLibrary {
        root_id: String,
        path: String,
    },
    /// It may be one that the library has. `file`: the one that was not read
    /// yet, if it is known which one.
    MayBeThere {
        file: Option<String>,
    },
    /// The library has it in another format.
    OtherFormat {
        root_id: String,
        path: String,
    },
    /// A sheet of it names what is not there.
    OddSheet,
    /// It seems cut, or this file of it is not there.
    Incomplete {
        file: Option<String>,
    },
    /// The library has something with that name.
    NameTaken {
        path: String,
    },
    BadName {
        file: String,
    },
    TooBig {
        file: String,
    },
    /// FAT32 keeps so many names in one folder.
    FolderFull,
    /// It is a licence or a BIOS, or its archive has one inside.
    Licence,
    Unreadable,
    Link,
    /// It is not as it was when the card was read.
    Changed,
    NotThere,
    /// The library has no location.
    NoLocation,
    LocationOffline {
        root_id: String,
    },
    LocationReadOnly {
        root_id: String,
    },
    /// Its folder has files that Coverly does not know, and it may need them.
    OtherFiles {
        files: usize,
    },
    /// The library has no folder for its system, or the game that the update
    /// is of has none of its own.
    NoFolder,
    /// An update or a DLC of a game that the library does not have for sure.
    NoGame,
}

impl NotBrought {
    pub fn key(&self) -> &'static str {
        match self {
            NotBrought::InLibrary { .. } => "in-library",
            NotBrought::MayBeThere { .. } => "may-be-there",
            NotBrought::OtherFormat { .. } => "other-format",
            NotBrought::OddSheet => "odd-sheet",
            NotBrought::Incomplete { .. } => "incomplete",
            NotBrought::NameTaken { .. } => "name-taken",
            NotBrought::BadName { .. } => "bad-name",
            NotBrought::TooBig { .. } => "too-big",
            NotBrought::FolderFull => "folder-full",
            NotBrought::Licence => "licence",
            NotBrought::Unreadable => "unreadable",
            NotBrought::Link => "link",
            NotBrought::Changed => "changed",
            NotBrought::NotThere => "not-there",
            NotBrought::NoLocation => "no-location",
            NotBrought::LocationOffline { .. } => "location-offline",
            NotBrought::LocationReadOnly { .. } => "location-read-only",
            NotBrought::OtherFiles { .. } => "other-files",
            NotBrought::NoFolder => "no-folder",
            NotBrought::NoGame => "no-game",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NotBroughtGame {
    /// Of the game of the card.
    pub id: String,
    pub title: String,
    pub system: String,
    pub why: NotBrought,
}

/// Files of the games that stay on the card, told by their names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stays {
    pub saves: usize,
    pub licences: usize,
    pub bios: usize,
}

impl Stays {
    fn add(&mut self, why: Never) {
        match why {
            Never::Save => self.saves += 1,
            Never::Licence => self.licences += 1,
            Never::Bios => self.bios += 1,
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Stays::default()
    }
}

/// The game of the library that one of the card was beside before it came, and
/// what the user had said of it for that device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BesideGame {
    /// Its id in the library. It stays there as it is.
    pub game: String,
    pub by_user: bool,
    pub pick: Option<Pick>,
}

/// A game that comes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BroughtGame {
    /// Of the game of the card.
    pub id: String,
    pub title: String,
    pub system: String,
    /// Its place in the plan of its location.
    pub item: usize,
    /// Its file or its folder on the card.
    pub from: String,
    /// The same in the location.
    pub to: String,
    pub files: usize,
    pub bytes: u64,
    /// It is a folder, all of it its own.
    pub is_folder: bool,
    /// Its name was taken, and this is another one.
    pub other_name: bool,
    /// It seems cut, and the user wants it.
    pub incomplete: bool,
    /// Only updates and DLC of this game of the library.
    pub parts_of: Option<String>,
    /// What stays of it. Of a folder game, it may need it.
    pub stays: Stays,
    /// It comes beside this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<BesideGame>,
}

/// What goes to one location.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BringLeg {
    pub root_id: String,
    pub plan: OrganizePlan,
    pub games: Vec<BroughtGame>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocationSpace {
    pub root_id: String,
    pub needed: u64,
    /// `None`: it cannot be told.
    pub free: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BringPlan {
    pub storage_id: String,
    /// One for each location.
    pub legs: Vec<BringLeg>,
    pub left: Vec<NotBroughtGame>,
    pub stays: Stays,
    pub space: Vec<LocationSpace>,
    /// Changes when the chosen games, where they go or the options do.
    pub stamp: String,
}

impl BringPlan {
    pub fn is_empty(&self) -> bool {
        self.legs.is_empty()
    }

    pub fn games(&self) -> impl Iterator<Item = &BroughtGame> {
        self.legs.iter().flat_map(|l| &l.games)
    }
}

/// Why a file never comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Never {
    Licence,
    Save,
    Bios,
}

/// Whether the file `rel`, from the folder of its game or its name alone, has
/// the name of a save or is in a folder of them. What a system opens as a
/// game is none.
pub(crate) fn is_left_as_save(system: Option<&System>, rel: &str) -> bool {
    let (dir, name) = rel.rsplit_once('/').unwrap_or(("", rel));
    let own = || system.is_some_and(|s| s.extensions.contains(&extension(name)));
    dir.split('/').any(is_save_folder) || (is_save_name(Path::new(name)) && !own())
}

pub(super) fn never(system: Option<&System>, rel: &str) -> Option<Never> {
    let name = name_of(rel);
    if never_travels(name) {
        Some(Never::Licence)
    } else if is_left_as_save(system, rel) {
        Some(Never::Save)
    } else if is_bios_name(name) {
        Some(Never::Bios)
    } else {
        None
    }
}

fn dir_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn name_of(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn stem_of(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    }
}

/// `rel` from the folder `dir`, that it is below.
fn below<'a>(rel: &'a str, dir: &str) -> Option<&'a str> {
    match dir {
        "" => Some(rel),
        dir => rel.strip_prefix(dir)?.strip_prefix('/'),
    }
}

/// The folder that all of `files` are below.
fn common_dir<'a>(files: impl Iterator<Item = &'a str>) -> &'a str {
    let mut out: Option<&str> = None;
    for rel in files {
        let mut dir = out.unwrap_or(dir_of(rel));
        while !dir.is_empty() && !is_below(rel, dir) {
            dir = dir_of(dir);
        }
        out = Some(dir);
    }
    out.unwrap_or_default()
}

/// A file of the card as it is now.
#[derive(Clone, Debug)]
struct Source {
    rel: String,
    /// In the folder that is made for the game, or in the one of its system.
    at: String,
    fp: SourceFp,
}

/// A location, and the names that are taken there.
struct Target {
    status: RootStatus,
    place: Place,
    path: PathBuf,
    fat32: bool,
    index: DirIndex,
    /// The folders that this plan makes, by [`name_key`] of their whole path:
    /// how they are written, and whether one game alone has it.
    made: HashMap<String, (String, bool)>,
    systems: HashMap<String, String>,
}

/// What a game needs to be brought.
struct Piece {
    item: OrganizeItem,
    game: BroughtGame,
}

type Out<T> = Result<T, NotBrought>;

impl Target {
    /// The folder `dir` with each piece as the disk has it.
    fn spelled(&mut self, dir: &str) -> Out<String> {
        let mut out = String::new();
        for piece in dir.split('/').filter(|p| !p.is_empty()) {
            let parent = join_path(&self.path, &out);
            let whole = join(&out, piece);
            if let Some(found) = self.index.existing(&parent, piece) {
                if !found.is_dir() {
                    return Err(taken(join(&out, &name_str(&found))));
                }
                out = join(&out, &name_str(&found));
            } else if let Some((made, _)) = self.made.get(&name_key(&whole)) {
                out.clone_from(made);
            } else if self.index.claimed(&parent, piece) {
                return Err(taken(whole));
            } else {
                out = whole;
            }
        }
        Ok(out)
    }

    /// What has the name `rel`, whose folder is as the disk has it.
    fn taken(&mut self, rel: &str) -> Option<String> {
        let (dir, name) = (join_path(&self.path, dir_of(rel)), name_of(rel));
        if let Some((made, _)) = self.made.get(&name_key(rel)) {
            return Some(made.clone());
        }
        let there = self.index.taken(&dir, name);
        there.then(|| match self.index.existing(&dir, name) {
            Some(path) => join(dir_of(rel), &name_str(&path)),
            None => rel.to_string(),
        })
    }

    /// Takes the names of a game that has all it needs.
    fn claim(&mut self, files: &[String], own: Option<&str>) {
        for rel in files {
            let dir = dir_of(rel);
            self.index.claim(&join_path(&self.path, dir), name_of(rel));
            let mut up = dir;
            while !up.is_empty() {
                let key = name_key(up);
                self.made.entry(key).or_insert((up.to_string(), false));
                up = dir_of(up);
            }
        }
        if let Some(own) = own {
            self.made.insert(name_key(own), (own.to_string(), true));
        }
    }

    /// The folder of `system`: the one that the layout says, else another
    /// one that it reads as that system.
    fn system_dir(&mut self, q: &BringQuery, system: &str) -> Out<String> {
        if let Some(dir) = self.systems.get(system) {
            return Ok(dir.clone());
        }
        if q.systems.get(system).is_none() {
            return Err(NotBrought::NoFolder);
        }
        let layout = TargetLayout {
            target_root: self.path.clone(),
            roms_dir: self.place.roms_path(),
            profile: self.place.profile.clone(),
            overrides: BTreeMap::new(),
            fat32: self.fat32,
            windows_paths: windows_paths(),
            names: NameMode::Keep,
            companion_exts: default_companion_exts(),
            game_folders: self.place.profile.game_folders,
        };
        let (mut dir, _) = folder_dir(&layout, q.systems, system);
        if !dir.is_dir() {
            let of_system = |name: &str| {
                (q.systems.resolve_folder_in(Some(&layout.profile), name))
                    .is_some_and(|s| s.id == system)
            };
            let mut others: Vec<PathBuf> = (std::fs::read_dir(&layout.roms_dir).into_iter())
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && of_system(&name_str(p)))
                .collect();
            others.sort();
            dir = others.into_iter().next().unwrap_or(dir);
        }
        let dir = rel_of(&dir, &self.path);
        self.systems.insert(system.to_string(), dir.clone());
        Ok(dir)
    }

    /// Whether the folder `rel` can be all of one game: it is not there, or
    /// it has nothing but what a system leaves in the folders it shows.
    fn is_free_folder(&mut self, rel: &str) -> bool {
        match self.taken(rel) {
            None => true,
            Some(there) => {
                !self.made.contains_key(&name_key(rel))
                    && only_litter(&join_path(&self.path, &there))
            }
        }
    }
}

/// Whether `dir` is a real folder with nothing of anybody in it.
pub(crate) fn only_litter(dir: &Path) -> bool {
    let is_dir = std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir());
    let mut entries = match std::fs::read_dir(dir) {
        Ok(entries) if is_dir => entries,
        _ => return false,
    };
    entries.all(|e| {
        e.is_ok_and(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            is_junk_name(&name) && !never_travels(&name) && e.file_type().is_ok_and(|t| t.is_file())
        })
    })
}

/// Whether the folder `dir`, the one that holds a game with its updates, has
/// no game yet.
fn has_no_game(dir: &Path, system: Option<&System>) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.into_iter().all(|e| {
        e.is_ok_and(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    is_hidden(&name) || FixedFolder::from_dir_name(&name).is_some()
                }
                Ok(t) if t.is_file() => is_hidden(&name) || never(system, &name).is_some(),
                _ => false,
            }
        })
    })
}

fn taken(path: String) -> NotBrought {
    NotBrought::NameTaken { path }
}

fn bad_name(file: &str) -> NotBrought {
    let file = name_of(file).to_string();
    NotBrought::BadName { file }
}

fn join_path(root: &Path, rel: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    path.extend(rel.split('/').filter(|c| !c.is_empty()));
    path
}

fn name_str(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn no_way(why: NoWay) -> NotBrought {
    match why {
        NoWay::Link => NotBrought::Link,
        NoWay::Io(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            NotBrought::NotThere
        }
        NoWay::Io(_) | NoWay::Bad => NotBrought::Unreadable,
    }
}

/// A game of the library that one of the card may be, or may go with.
struct InLibrary {
    root_id: String,
    rel_path: String,
    system: String,
    /// It is an update or a DLC without its game.
    alone: bool,
    /// Size of each file by its path.
    files: Vec<(String, FileRole, u64)>,
}

struct Planner<'a> {
    q: &'a BringQuery<'a>,
    db: &'a LibraryDb,
    card: &'a Path,
    nickname: &'a str,
    /// The folder of the games of the card.
    roms: String,
    suffix: BTreeMap<String, String>,
    /// The folders of the card that the user says are of saves.
    saves: Vec<String>,
    roots: HashMap<String, RootStatus>,
    targets: BTreeMap<String, Target>,
    /// How many games of the card have a file below each folder.
    below: HashMap<String, usize>,
    /// The files and the folders of its games, by [`name_key`].
    listed: HashSet<String>,
    /// What nobody knows in each folder that was looked at.
    unknown: HashMap<(String, bool), Vec<String>>,
    library: HashMap<String, InLibrary>,
    /// The files of the games of the library, with what is known of them.
    known: HashMap<String, Vec<SideFile>>,
    shelf: Shelf,
    /// The games of the library by the id of their title.
    titles: HashMap<(String, String), Vec<String>>,
    sheets: Sheets,
    /// What stays in each folder of the card, by each start of its names.
    beside: HashMap<String, Beside>,
    /// The files that stay, each one once.
    stays: BTreeMap<String, Never>,
    /// What the user said of each game of the library, for this device.
    picks: HashMap<String, Pick>,
}

#[derive(Default)]
struct Beside {
    all: Vec<(String, Never)>,
    by_stem: HashMap<String, Vec<usize>>,
}

/// What would come of the games `games` of the card at `card`, by their ids
/// in it. It writes nothing and reads no game.
pub fn plan_bring(
    db: &LibraryDb,
    device: &Device,
    card: &Path,
    games: &[String],
    q: &BringQuery,
) -> Result<BringPlan, DeviceError> {
    let storage = device.storages.first().ok_or(DeviceError::NotFound)?;
    // The rows and what is planned of them are of one moment.
    let _snapshot = snapshot(db.conn())?;
    let roots: HashMap<String, RootStatus> = (db.roots(q.resolver)?.into_iter())
        .map(|r| (r.id.clone(), r))
        .collect();
    let offline: HashSet<String> = (roots.values())
        .filter(|r| r.state != RootState::Online)
        .map(|r| r.id.clone())
        .collect();
    let rows = matching(db, device, &offline, &RowsQuery::default())?.rows;
    let rows: HashMap<&str, &DeviceRow> = (rows.iter())
        .filter_map(|r| Some((&*r.device.as_ref()?.id, r)))
        .collect();
    let kept: Vec<KeptGame> = (kept_games(db, &storage.id)?.into_iter())
        .filter(|g| g.missing_since.is_none())
        .collect();
    let wanted: HashSet<&str> = games.iter().map(String::as_str).collect();
    let mut chosen: Vec<&KeptGame> = (kept.iter()).filter(|g| wanted.contains(&*g.id)).collect();
    chosen.sort_by_cached_key(|g| {
        (
            g.system_id.clone(),
            g.title.to_lowercase(),
            g.rel_path.clone(),
        )
    });

    let profile = device_profile(db, device, q.systems)?;
    let mut planner = Planner {
        q,
        db,
        card,
        nickname: &device.nickname,
        roms: profile.roms_root.clone(),
        suffix: profile.folder_game_suffix.clone(),
        saves: (db.device_places(&storage.id)?.into_iter())
            .filter(|p| matches!(p.role, PlaceRole::Saves | PlaceRole::States))
            .map(|p| p.rel_path)
            .collect(),
        roots,
        targets: BTreeMap::new(),
        below: games_below(&kept),
        listed: (kept.iter())
            .flat_map(|g| g.files.iter().map(|f| &f.rel_path).chain([&g.rel_path]))
            .map(|rel| name_key(rel))
            .collect(),
        unknown: HashMap::new(),
        library: HashMap::new(),
        known: HashMap::new(),
        shelf: Shelf::default(),
        titles: HashMap::new(),
        sheets: Sheets::default(),
        beside: HashMap::new(),
        stays: BTreeMap::new(),
        picks: load_rules(db, &device.id)?.into_picks(),
    };
    planner.learn(&chosen)?;

    let mut pieces: BTreeMap<String, Vec<Piece>> = BTreeMap::new();
    let mut left: Vec<NotBroughtGame> = (games.iter().collect::<BTreeSet<_>>().into_iter())
        .filter(|id| !chosen.iter().any(|g| g.id == **id))
        .map(|id| NotBroughtGame {
            id: id.clone(),
            title: String::new(),
            system: String::new(),
            why: NotBrought::NotThere,
        })
        .collect();
    for g in &chosen {
        if q.cancel.load(Ordering::Relaxed) {
            return Err(DeviceError::Cancelled);
        }
        match planner.game(g, rows.get(&*g.id).copied())? {
            Ok((root_id, piece)) => pieces.entry(root_id).or_default().push(piece),
            Err(why) => left.push(NotBroughtGame {
                id: g.id.clone(),
                title: g.title.clone(),
                system: g.system_id.clone(),
                why,
            }),
        }
    }
    let mut out = BringPlan {
        storage_id: storage.id.clone(),
        legs: Vec::new(),
        left,
        stays: Stays::default(),
        space: Vec::new(),
        stamp: String::new(),
    };
    for (root_id, pieces) in pieces {
        planner.leg(root_id, pieces, &mut out);
    }
    (planner.stays.values()).for_each(|why| out.stays.add(*why));
    out.stamp = planner.stamp(&out);
    Ok(out)
}

/// How many games have a file below each folder.
fn games_below(kept: &[KeptGame]) -> HashMap<String, usize> {
    let mut out: HashMap<String, usize> = HashMap::new();
    for g in kept {
        let mut dirs: HashSet<&str> = HashSet::new();
        for rel in g.files.iter().map(|f| &*f.rel_path).chain([&*g.rel_path]) {
            let mut dir = dir_of(rel);
            while !dir.is_empty() && dirs.insert(dir) {
                dir = dir_of(dir);
            }
        }
        for dir in dirs {
            *out.entry(dir.to_string()).or_default() += 1;
        }
    }
    out
}

/// The id of the game that an update or a DLC is of, or of the game itself.
fn title_id(system: &str, f: &SideFile) -> Option<String> {
    let (id, _) = title(f)?;
    let id = id.split([':', '+']).next().unwrap_or(id);
    base_of_title(system, id)
}

/// Whether `f` is an update or a DLC: for where it is, or for what it says
/// that it is.
fn child_role(f: &SideFile) -> Option<ChildRole> {
    let mut says = title(f).into_iter().flat_map(|(id, _)| id.split(':'));
    match f.role {
        FileRole::Update => Some(ChildRole::Update),
        FileRole::Dlc => Some(ChildRole::Dlc),
        _ => says.find_map(|part| match part {
            "update" => Some(ChildRole::Update),
            "dlc" => Some(ChildRole::Dlc),
            _ => None,
        }),
    }
}

/// Whether `game` is only updates or DLC, without the game.
fn is_alone(game: &SideGame) -> bool {
    let files = contents(game);
    game.kind == GameKind::Unknown
        || (!files.is_empty() && files.iter().all(|f| child_role(f).is_some()))
}

/// The files of the games of the library, by the size of what is in them.
#[derive(Default)]
struct Shelf {
    /// With the key of its game.
    files: HashMap<(String, u64), Vec<(String, SideFile)>>,
}

impl Shelf {
    fn add(&mut self, g: &SideGame) {
        for f in contents(g) {
            let of_size = (self.files).entry((g.system_id.clone(), content_size(f)));
            of_size.or_default().push((g.key.clone(), f.clone()));
        }
    }

    /// The games of the library that have all the files of `game`, in any
    /// number of them, and how sure it is of the one that is least. Of several
    /// the surest is told, and then one that is not `away`.
    fn find(&self, game: &SideGame, away: &dyn Fn(&str) -> bool) -> Option<(Like, Vec<&str>)> {
        let mut used: HashSet<(&str, &str)> = HashSet::new();
        let (mut how, mut games) = (Like::Read, Vec::<&str>::new());
        // The big ones tell two games apart sooner.
        for f in contents(game).into_iter().rev() {
            let of_size = (self.files).get(&(game.system_id.clone(), content_size(f)))?;
            let found = (of_size.iter())
                .filter(|(key, other)| !used.contains(&(&**key, &*other.rel_path)))
                .filter_map(|(key, other)| Some((like(f, other)?, key, other)))
                .min_by_key(|(how, key, _)| (*how, away(key), games.last() != Some(&&***key)));
            let (like, key, other) = found?;
            used.insert((key, &other.rel_path));
            how = how.max(like);
            if !games.contains(&&**key) {
                games.push(key);
            }
        }
        (!games.is_empty()).then_some((how, games))
    }
}

/// The games of the card with no pair that the library may have, and nobody
/// read whole to know it: each one with the games that it may be. It opens no
/// file.
pub fn twins_to_read(
    db: &LibraryDb,
    device: &Device,
) -> Result<BTreeMap<String, Vec<String>>, DeviceError> {
    let storage = device.storages.first().ok_or(DeviceError::NotFound)?;
    let _snapshot = snapshot(db.conn())?;
    let mut kept = kept_games(db, &storage.id)?;
    kept.retain(|g| g.missing_since.is_none() && g.game_id.is_none());
    let systems: HashSet<&str> = kept.iter().map(|g| &*g.system_id).collect();
    let mut shelf = Shelf::default();
    for g in library_games(db, &systems, &NoDats)? {
        shelf.add(&g);
    }
    let mut out = BTreeMap::new();
    for g in &kept {
        if let Some((Like::Maybe, games)) = shelf.find(&device_side(g, &NoDats), &|_| false) {
            out.insert(
                g.id.clone(),
                games.iter().map(|id| id.to_string()).collect(),
            );
        }
    }
    Ok(out)
}

impl Planner<'_> {
    /// What the library has of the systems of `chosen`.
    fn learn(&mut self, chosen: &[&KeptGame]) -> Result<(), DeviceError> {
        let systems: HashSet<&str> = chosen.iter().map(|g| &*g.system_id).collect();
        let roots: HashMap<String, String> = (self.db.conn())
            .prepare_cached("SELECT id, root_id FROM games WHERE missing_since IS NULL")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for g in library_games(self.db, &systems, &NoDats)? {
            let Some(root_id) = roots.get(&g.key) else {
                continue;
            };
            let alone = is_alone(&g);
            // A demo has the id of its game.
            let own = |f: &&SideFile| {
                child_role(f).is_none() && !title(f).is_some_and(|(id, _)| id.contains(":demo"))
            };
            let ids: BTreeSet<String> = (g.files.iter().filter(own))
                .filter_map(|f| title_id(&g.system_id, f))
                .collect();
            for id in ids.into_iter().filter(|_| !alone) {
                let games = self.titles.entry((g.system_id.clone(), id)).or_default();
                games.push(g.key.clone());
            }
            let of = InLibrary {
                root_id: root_id.clone(),
                rel_path: g.rel_path.clone(),
                system: g.system_id.clone(),
                alone,
                files: (g.files.iter())
                    .map(|f| (f.rel_path.clone(), f.role, f.size))
                    .collect(),
            };
            self.library.insert(g.key.clone(), of);
            self.known.insert(g.key.clone(), g.files.clone());
            self.shelf.add(&g);
        }
        Ok(())
    }

    /// Why the file `rel` of the card stays. A folder of saves that has the
    /// game itself says nothing.
    fn never(
        &self,
        g: &KeptGame,
        system: Option<&System>,
        rel: &str,
        inner: &str,
    ) -> Option<Never> {
        let of_saves = |dir: &&String| is_below(rel, dir) && !is_below(&g.rel_path, dir);
        match never(system, inner) {
            None if self.saves.iter().any(|dir| of_saves(&dir)) => Some(Never::Save),
            why => why,
        }
    }

    fn game(
        &mut self,
        g: &KeptGame,
        row: Option<&DeviceRow>,
    ) -> Result<Out<(String, Piece)>, DeviceError> {
        let system = self.q.systems.get(&g.system_id);
        let is_folder = g.files.iter().all(|f| f.rel_path != g.rel_path);
        let mut stays = Stays::default();
        if !is_folder {
            self.count_beside(g, system, &mut stays);
        }
        // What is inside is counted, whatever comes of it.
        let listed = match is_folder {
            true => self.folder(g, system, &mut stays),
            false => Ok(Vec::new()),
        };
        let compared = self.compared(g, row);
        let only_parts = is_alone(&device_side(g, &NoDats));
        let parts_of = match (&compared, only_parts) {
            (Ok(_), true) => match self.game_of(g) {
                Ok(id) => Some(id),
                Err(why) => return Ok(Err(why)),
            },
            (Err(NotBrought::InLibrary { .. }), false) => g.game_id.clone(),
            _ => None,
        };
        if let Some(of) = parts_of {
            return Ok(match (self.parts(g, &of, system, stays), compared) {
                (Ok(Some(piece)), _) => Ok(piece),
                (Ok(None), Err(why)) | (Err(why), _) => Err(why),
                (Ok(None), Ok(_)) => {
                    let of = &self.library[&of];
                    Err(NotBrought::InLibrary {
                        root_id: of.root_id.clone(),
                        path: of.rel_path.clone(),
                    })
                }
            });
        }
        let incomplete = match compared {
            Ok(incomplete) => incomplete,
            Err(why) => return Ok(Err(why)),
        };
        if g.odd_sheet {
            return Ok(Err(NotBrought::OddSheet));
        }
        if incomplete && !self.q.also_incomplete.contains(&g.id) {
            return Ok(Err(NotBrought::Incomplete { file: None }));
        }
        let Some(root_id) = self.db.target_for(&g.system_id)? else {
            return Ok(Err(NotBrought::NoLocation));
        };
        Ok(listed
            .and_then(|files| match is_folder {
                true => self.placed_folder(g, &root_id, files),
                false => self.placed_loose(g, &root_id, system),
            })
            .map(|mut piece| {
                (piece.game.incomplete, piece.game.stays) = (incomplete, stays);
                piece.game.beside = (g.game_id.as_ref()).map(|game| BesideGame {
                    game: game.clone(),
                    by_user: g.by_user,
                    pick: self.picks.get(game).copied(),
                });
                (root_id, piece)
            }))
    }

    /// What is known of it beside the library: `Ok` if it may come, and
    /// whether it seems cut.
    fn compared(&self, g: &KeptGame, row: Option<&DeviceRow>) -> Out<bool> {
        // One of a system that the user does not compare.
        let row = row.ok_or(NotBrought::MayBeThere { file: None })?;
        let cut = row.device.as_ref().is_some_and(|d| d.incomplete);
        if let Some(of) = (row.library.as_ref()).and_then(|l| self.library.get(&l.id)) {
            let there = || (of.root_id.clone(), of.rel_path.clone());
            // The user wants both, and nobody has to read them to know that they
            // are two.
            let wanted = row.status == Status::Changed && self.q.other_name.contains(&g.id);
            let other = match row.status {
                Status::OtherVersion => false,
                Status::Incomplete => g.relation.as_deref() != Some("other-version"),
                _ => true,
            };
            if other && row.library_offline {
                let root_id = of.root_id.clone();
                return Err(NotBrought::LocationOffline { root_id });
            }
            let same = g.relation.as_deref() == Some("same") && g.proof.as_deref() == Some("full");
            let why = match row.status {
                _ if wanted => None,
                Status::Unchecked => Some(NotBrought::MayBeThere {
                    file: row.unread_device.clone(),
                }),
                _ if !other => return Ok(cut),
                _ if same && self.is_as_read(of) => {
                    let (root_id, path) = there();
                    Some(NotBrought::InLibrary { root_id, path })
                }
                Status::OtherFormat => {
                    let (root_id, path) = there();
                    Some(NotBrought::OtherFormat { root_id, path })
                }
                _ => Some(NotBrought::MayBeThere { file: None }),
            };
            if let Some(why) = why {
                return Err(why);
            }
        }
        // Another copy on the card is the one beside it.
        let is_away = |of: &InLibrary| {
            let root = self.roots.get(&of.root_id);
            root.is_none_or(|r| r.state != RootState::Online)
        };
        let side = device_side(g, &NoDats);
        let away = |key: &str| self.library.get(key).is_none_or(is_away);
        if let Some((how, games)) = self.shelf.find(&side, &away) {
            let all: Vec<&InLibrary> = (games.iter())
                .filter_map(|key| self.library.get(*key))
                .collect();
            if let Some(of) = all.iter().find(|of| is_away(of)) {
                let root_id = of.root_id.clone();
                return Err(NotBrought::LocationOffline { root_id });
            }
            let as_read = || all.iter().all(|of| self.is_as_read(of));
            let (root_id, path) = (all[0].root_id.clone(), all[0].rel_path.clone());
            return Err(match how {
                Like::Read if as_read() => NotBrought::InLibrary { root_id, path },
                Like::Format if as_read() => NotBrought::OtherFormat { root_id, path },
                _ => NotBrought::MayBeThere { file: None },
            });
        }
        match row.status {
            Status::Unchecked => Err(NotBrought::MayBeThere {
                file: row.unread_device.clone(),
            }),
            _ => Ok(cut),
        }
    }

    /// Whether the files of a game of the library are there, of the sizes
    /// that they had when they were read.
    fn is_as_read(&self, of: &InLibrary) -> bool {
        let root = self.roots.get(&of.root_id).and_then(|r| r.path.as_ref());
        root.is_some_and(|root| {
            of.files.iter().all(|(rel, _, size)| {
                let meta = std::fs::metadata(join_path(root, rel));
                meta.is_ok_and(|m| m.is_file() && m.len() == *size)
            })
        })
    }

    /// The game of the library that the update or the DLC `g` is of, if only
    /// one can be.
    fn game_of(&self, g: &KeptGame) -> Out<String> {
        let side = device_side(g, &NoDats);
        let ids: BTreeSet<Option<String>> = (contents(&side).into_iter())
            .map(|f| title_id(&g.system_id, f))
            .collect();
        let mut ids = ids.into_iter();
        let (Some(Some(id)), None) = (ids.next(), ids.next()) else {
            return Err(NotBrought::NoGame);
        };
        match self.titles.get(&(g.system_id.clone(), id)) {
            Some(games) if games.len() == 1 => Ok(games[0].clone()),
            _ => Err(NotBrought::NoGame),
        }
    }

    /// The updates and DLC of `g` that the game `of` of the library lacks, in
    /// the folder of that game. `None`: it has them all.
    fn parts(
        &mut self,
        g: &KeptGame,
        of: &str,
        system: Option<&System>,
        stays: Stays,
    ) -> Out<Option<(String, Piece)>> {
        let side = device_side(g, &NoDats);
        let Some(there) = self.library.get(of).filter(|l| !l.alone) else {
            return Err(NotBrought::NoGame);
        };
        let (root_id, game_rel) = (there.root_id.clone(), there.rel_path.clone());
        let is_folder = there.files.iter().all(|(rel, ..)| *rel != game_rel);
        let of_system = there.system.clone();
        let known = self.known.get(of).cloned().unwrap_or_default();
        let children: Vec<&SideFile> = (known.iter()).filter(|f| child_role(f).is_some()).collect();
        let mut files = Vec::new();
        for f in &side.files {
            let Some(role) = child_role(f) else {
                continue;
            };
            if is_junk_name(name_of(&f.rel_path)) || never(system, name_of(&f.rel_path)).is_some() {
                continue;
            }
            let is_it = |c: &&&SideFile| {
                let same_title = title(f)
                    .zip(title(c))
                    .is_some_and(|(a, b)| a == b && a.1.is_some());
                same_file(f, c) || same_title
            };
            if children.iter().any(|c| is_it(&c)) {
                continue;
            }
            if children
                .iter()
                .any(|c| c.size == f.size && child_role(c) == Some(role))
            {
                let file = Some(f.rel_path.clone());
                return Err(NotBrought::MayBeThere { file });
            }
            let is_cut = f.evidence.contains(&Evidence::Whole { yes: false });
            if is_cut && !self.q.also_incomplete.contains(&g.id) {
                let file = Some(f.rel_path.clone());
                return Err(NotBrought::Incomplete { file });
            }
            self.no_licence_in(&f.rel_path, system)?;
            let at = child_place(&f.rel_path, role);
            files.push(self.source(g, &f.rel_path, at)?);
        }
        if files.is_empty() {
            return Ok(None);
        }
        let dir = match is_folder {
            true => game_rel.clone(),
            false => dir_of(&game_rel).to_string(),
        };
        // A folder that other games have too is the one of no game.
        if dir == self.system_dir(&root_id, &of_system)? || (!is_folder && self.shares(of, &dir)) {
            return Err(NotBrought::NoFolder);
        }
        let to = self.targets_of(&root_id, &dir, &files)?;
        let mut piece = self.piece(g, files, to, game_rel);
        (piece.game.parts_of, piece.game.stays) = (Some(of.to_string()), stays);
        Ok(Some((root_id, piece)))
    }

    /// The file `rel` of the card, if it is an archive, has nothing inside
    /// that never travels.
    fn no_licence_in(&self, rel: &str, system: Option<&System>) -> Out<()> {
        only_games(self.card, rel, system).map_err(|why| match why {
            LeftOut::Licence => NotBrought::Licence,
            _ => NotBrought::Unreadable,
        })
    }

    /// Whether another game of the library is below `dir` too.
    fn shares(&self, of: &str, dir: &str) -> bool {
        let root = &self.library[of].root_id;
        (self.library.iter())
            .any(|(id, l)| id != of && l.root_id == *root && !l.alone && is_below(&l.rel_path, dir))
    }

    /// The file `rel` of the card as it is now, if it is the one that was
    /// read.
    fn source(&self, g: &KeptGame, rel: &str, at: String) -> Out<Source> {
        let (_, meta) = real_file(self.card, rel).map_err(no_way)?;
        let fp = SourceFp {
            size: meta.len(),
            mtime_ns: meta.modified().map_or(0, mtime_ns),
        };
        if let Some(read) = g.files.iter().find(|f| f.rel_path == rel) {
            if read.size != fp.size || !dates::unchanged(read.mtime_ns, fp.mtime_ns, None) {
                return Err(NotBrought::Changed);
            }
        }
        let rel = rel.to_string();
        Ok(Source { rel, at, fp })
    }

    /// The files of the folder game `g` as they are now.
    fn folder(
        &mut self,
        g: &KeptGame,
        system: Option<&System>,
        stays: &mut Stays,
    ) -> Out<Vec<Source>> {
        let (mut out, mut todo) = (Vec::new(), vec![(g.rel_path.clone(), 0)]);
        let mut wrong = None;
        while let Some((dir, depth)) = todo.pop() {
            let entries = list_dir(self.card, &dir).map_err(no_way)?;
            for e in entries {
                let e = e.map_err(|_| NotBrought::Unreadable)?;
                let (name, kind) = (e.file_name(), e.file_type());
                let kind = kind.map_err(|_| NotBrought::Unreadable)?;
                let name = name.to_str().ok_or_else(|| bad_name(&dir))?;
                let rel = join(&dir, name);
                if kind.is_dir() {
                    match depth {
                        DEEPEST => return Err(NotBrought::Unreadable),
                        _ => todo.push((rel, depth + 1)),
                    }
                    continue;
                }
                let inner = below(&rel, &g.rel_path).unwrap_or(name).to_string();
                if let Some(why) = self.never(g, system, &rel, &inner) {
                    stays.add(why);
                    self.stays.insert(rel, why);
                    continue;
                }
                if is_junk_name(name) {
                    continue;
                }
                if !kind.is_file() {
                    wrong.get_or_insert(NotBrought::Link);
                    continue;
                }
                match self.source(g, &rel, inner) {
                    Ok(source) => out.push(source),
                    Err(why) => _ = wrong.get_or_insert(why),
                }
            }
        }
        if let Some(why) = wrong {
            return Err(why);
        }
        let there: HashSet<&str> = out.iter().map(|s| &*s.rel).collect();
        for f in &g.files {
            let inner = below(&f.rel_path, &g.rel_path).unwrap_or(&f.rel_path);
            let stays = self.never(g, system, &f.rel_path, inner).is_some();
            let counts = !is_junk_name(name_of(inner)) && !stays;
            if counts && !there.contains(&*f.rel_path) {
                let file = Some(f.rel_path.clone());
                return Err(NotBrought::Incomplete { file });
            }
        }
        match out.is_empty() {
            true => Err(NotBrought::Licence),
            false => Ok(out),
        }
    }

    /// Counts what stays beside a game that is not a folder.
    fn count_beside(&mut self, g: &KeptGame, system: Option<&System>, stays: &mut Stays) {
        let common = common_dir(g.files.iter().map(|f| &*f.rel_path)).to_string();
        let own = self.below.get(&common) == Some(&1) && common != self.top(&g.rel_path);
        let stem = name_key(stem_of(name_of(&g.rel_path)));
        let mut dirs: BTreeSet<String> = [dir_of(&g.rel_path).to_string(), common.clone()].into();
        if own {
            dirs.extend(FixedFolder::ALL.map(|f| join(&common, f.dir_name())));
        }
        for dir in dirs {
            if !self.beside.contains_key(&dir) {
                let found = self.list_beside(&dir, system);
                self.beside.insert(dir.clone(), found);
            }
            let of = &self.beside[&dir];
            let mine = of.by_stem.get(&stem).into_iter().flatten().copied();
            let mine: BTreeSet<usize> = match own {
                true => (0..of.all.len()).collect(),
                false => mine.collect(),
            };
            for (i, (rel, why)) in of.all.iter().enumerate() {
                if mine.contains(&i) {
                    stays.add(*why);
                }
                // A licence says nothing of whose it is.
                if mine.contains(&i) || *why != Never::Save {
                    self.stays.insert(rel.clone(), *why);
                }
            }
        }
    }

    fn list_beside(&self, dir: &str, system: Option<&System>) -> Beside {
        let mut out = Beside::default();
        let in_saves = is_save_folder(name_of(dir));
        for e in list_dir(self.card, dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let is_file = e.file_type().is_ok_and(|t| t.is_file());
            let why = match never(system, &name) {
                None if in_saves && !is_junk_name(&name) => Some(Never::Save),
                why => why,
            };
            let Some(why) = why.filter(|_| is_file) else {
                continue;
            };
            let key = name_key(&name);
            for (dot, _) in key.match_indices('.') {
                let of = out.by_stem.entry(key[..dot].to_string()).or_default();
                of.push(out.all.len());
            }
            out.all.push((join(dir, &name), why));
        }
        out
    }

    /// The folder of the system of `rel` on the card.
    fn top(&self, rel: &str) -> String {
        let inside = below(rel, &self.roms).unwrap_or(rel);
        match inside.split_once('/') {
            Some((first, _)) if inside.len() < rel.len() || self.roms.is_empty() => {
                join(&self.roms, first)
            }
            _ => dir_of(rel).to_string(),
        }
    }

    /// The files of a game that is not a folder, with the ones that its
    /// sheets need or that go beside them, whatever the last read knew. The
    /// sheet is after what it names, and the playlist is the last one.
    fn loose(
        &mut self,
        g: &KeptGame,
        system: Option<&System>,
    ) -> Out<Vec<(String, Option<ChildRole>)>> {
        let mut out: Vec<(String, Option<ChildRole>)> = Vec::new();
        let mut known: HashSet<String> = HashSet::new();
        let mut todo = Vec::new();
        for f in &g.files {
            let role = match FileRole::parse(&f.role) {
                FileRole::Rom | FileRole::DiscMember => None,
                FileRole::Update => Some(ChildRole::Update),
                FileRole::Dlc => Some(ChildRole::Dlc),
                _ => continue,
            };
            let name = name_of(&f.rel_path);
            known.insert(name_key(&f.rel_path));
            match self.never(g, system, &f.rel_path, name) {
                Some(_) if role.is_none() => return Err(NotBrought::Licence),
                Some(_) => continue,
                None if is_junk_name(name) => continue,
                None => {}
            }
            if role.is_none() {
                todo.push(f.rel_path.clone());
            }
            out.push((f.rel_path.clone(), role));
        }
        while let Some(rel) = todo.pop() {
            let (path, _) = real_file(self.card, &rel).map_err(no_way)?;
            let (ext, lacks) = (extension(&rel), |file| NotBrought::Incomplete {
                file: Some(file),
            });
            let mut found: Vec<(PathBuf, bool)> = Vec::new();
            match &*ext {
                "ccd" => {
                    let image = self.sheets.beside(&path, "img");
                    let image =
                        image.ok_or_else(|| lacks(format!("{}.img", stem_of(name_of(&rel)))))?;
                    found.push((image, true));
                    found.extend(self.sheets.beside(&path, "sub").map(|p| (p, false)));
                }
                ext if is_sheet(ext) => {
                    let named = self.sheets.named(&path).map_err(lacks)?;
                    found.extend(named.into_iter().map(|p| (p, true)));
                }
                _ => {}
            }
            if g.system_id == "psx" {
                found.extend(self.sheets.beside(&path, "sbi").map(|p| (p, false)));
            }
            for (path, needed) in found {
                let of_card = path.strip_prefix(self.card).ok().and_then(Path::to_str);
                let of_card = of_card.ok_or(NotBrought::OddSheet)?;
                let rel = of_card.replace(std::path::MAIN_SEPARATOR, "/");
                if !known.insert(name_key(&rel)) {
                    continue;
                }
                match never(system, name_of(&rel)) {
                    Some(_) if needed => return Err(NotBrought::Licence),
                    Some(_) => continue,
                    None => {}
                }
                out.push((rel.clone(), None));
                todo.push(rel);
            }
        }
        out.sort_by_cached_key(|(rel, role)| {
            let ext = extension(rel);
            (role.is_none(), ext == "m3u", is_sheet(&ext), rel.clone())
        });
        Ok(out)
    }

    /// Refuses a game whose folder, at any depth below the one of its system,
    /// has files that are of no game and that it may need. What only opens a
    /// game is looked at also in a folder that it shares.
    fn knows_its_folder(
        &mut self,
        g: &KeptGame,
        system: Option<&System>,
        files: &[(String, Option<ChildRole>)],
        common: &str,
        top: &str,
    ) -> Out<()> {
        let opens = OPENERS.contains(&&*extension(&g.rel_path))
            || system.is_some_and(|s| s.family == Family::Engine);
        // The folders that it is in, the inner one first.
        let mut up = common;
        let mut own = None;
        while up != top && is_below(up, top) {
            if opens || self.below.get(up) == Some(&1) {
                own = Some(up);
            }
            up = dir_of(up);
        }
        let (dir, deep) = match own {
            Some(dir) => (dir, true),
            None if opens => (top, false),
            None => return Ok(()),
        };
        let at = (dir.to_string(), deep);
        if !self.unknown.contains_key(&at) {
            let found = self.list_unknown(dir, deep, system)?;
            self.unknown.insert(at.clone(), found);
        }
        let mine: HashSet<String> = files.iter().map(|(rel, _)| name_key(rel)).collect();
        let unknown = self.unknown[&at].iter();
        match unknown.filter(|rel| !mine.contains(*rel)).count() {
            0 => Ok(()),
            files => Err(NotBrought::OtherFiles { files }),
        }
    }

    /// The files of `dir`, and below it if `deep`, that are of no game and
    /// whose names do not say what they are, by [`name_key`].
    fn list_unknown(&self, dir: &str, deep: bool, system: Option<&System>) -> Out<Vec<String>> {
        let (mut out, mut todo) = (Vec::new(), vec![(dir.to_string(), 0)]);
        while let Some((dir, depth)) = todo.pop() {
            for e in list_dir(self.card, &dir).map_err(no_way)? {
                let e = e.map_err(|_| NotBrought::Unreadable)?;
                let name = e.file_name().to_string_lossy().into_owned();
                let rel = join(&dir, &name);
                let key = name_key(&rel);
                if is_hidden(&name) || self.listed.contains(&key) {
                    continue;
                }
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    if depth == DEEPEST {
                        return Err(NotBrought::Unreadable);
                    }
                    if deep && FixedFolder::from_dir_name(&name).is_none() && !is_save_folder(&name)
                    {
                        todo.push((rel, depth + 1));
                    }
                    continue;
                }
                let of_saves = self.saves.iter().any(|dir| is_below(&rel, dir));
                if !is_junk_name(&name)
                    && !of_saves
                    && never(system, &name).is_none()
                    && !BESIDE.contains(&&*extension(&name))
                {
                    out.push(key);
                }
            }
        }
        Ok(out)
    }

    fn placed_loose(&mut self, g: &KeptGame, root_id: &str, system: Option<&System>) -> Out<Piece> {
        let files = self.loose(g, system)?;
        let own: Vec<&str> = (files.iter())
            .filter(|(_, role)| role.is_none())
            .map(|(rel, _)| &**rel)
            .collect();
        if own.is_empty() {
            return Err(NotBrought::NotThere);
        }
        let common = common_dir(own.iter().copied()).to_string();
        let top = self.top(&g.rel_path);
        if common.len() < top.len() {
            return Err(NotBrought::OddSheet);
        }
        self.knows_its_folder(g, system, &files, &common, &top)?;
        let has_own = common != top && self.below.get(&common) == Some(&1);
        let has_children = files.len() > own.len();
        let single = (own.len() == 1).then(|| name_of(own[0]).to_string());
        let mut sources = Vec::with_capacity(files.len());
        for (rel, role) in &files {
            let at = match role {
                Some(role) => child_place(rel, *role),
                None => below(rel, &common).unwrap_or(rel).to_string(),
            };
            self.no_licence_in(rel, system)?;
            sources.push(self.source(g, rel, at)?);
        }
        let of_library = (self.target(root_id)?).place.profile.game_folders;
        let wraps = has_children
            || (of_library && is_game_folder_system(&g.system_id))
            || (single.is_none() && has_own);
        let sys_dir = self.system_dir(root_id, &g.system_id)?;
        let main = below(&g.rel_path, &common)
            .unwrap_or(name_of(&g.rel_path))
            .to_string();
        let name = match has_own && files.len() > 1 {
            true => name_of(&common),
            false => stem_of(name_of(&g.rel_path)),
        };

        let first = self.in_place(root_id, &sys_dir, wraps.then_some(name), &sources, system);
        let why = match first {
            Ok(to) => {
                let dir = if wraps { join(&sys_dir, name) } else { sys_dir };
                return Ok(self.piece(g, sources, to, join(&dir, &main)));
            }
            Err(why) => why,
        };
        let renames = wraps || single.is_some();
        if !(matches!(why, NotBrought::NameTaken { .. }) && renames)
            || !self.q.other_name.contains(&g.id)
        {
            return Err(why);
        }
        for n in 1..=MOST_NAMES {
            let wrapper = match wraps {
                true => Some(self.other(name, n)?),
                false => None,
            };
            if let Some(wrapper) = &wrapper {
                let dir = join(&sys_dir, wrapper);
                if self.target(root_id)?.taken(&dir).is_some() {
                    continue;
                }
            }
            let mut renamed = sources.clone();
            let mut main = main.clone();
            if let Some(single) = &single {
                let file = match single.rfind('.').filter(|i| *i > 0) {
                    Some(dot) => format!("{}{}", self.other(&single[..dot], n)?, &single[dot..]),
                    None => self.other(single, n)?,
                };
                for s in renamed.iter_mut().filter(|s| s.rel == own[0]) {
                    s.at.clone_from(&file);
                }
                main = file;
            }
            match self.in_place(root_id, &sys_dir, wrapper.as_deref(), &renamed, system) {
                Ok(to) => {
                    let dir = wrapper.map_or(sys_dir.clone(), |w| join(&sys_dir, &w));
                    let mut piece = self.piece(g, renamed, to, join(&dir, &main));
                    piece.game.other_name = true;
                    return Ok(piece);
                }
                Err(NotBrought::NameTaken { .. }) => {}
                Err(why) => return Err(why),
            }
        }
        Err(why)
    }

    /// `name` with the one of the device after it, and a number from the
    /// second on.
    fn other(&self, name: &str, n: u32) -> Out<String> {
        let other = match n {
            1 => format!("{name} ({})", self.nickname),
            n => format!("{name} ({}) ({n})", self.nickname),
        };
        safe_file_name(&other).map_err(|_| bad_name(name))
    }

    /// Where the files of a game go, in the folder `wrapper` of its system or
    /// loose in it, with the names taken.
    fn in_place(
        &mut self,
        root_id: &str,
        sys_dir: &str,
        wrapper: Option<&str>,
        files: &[Source],
        system: Option<&System>,
    ) -> Out<Vec<String>> {
        let Some(wrapper) = wrapper else {
            return self.targets_of(root_id, sys_dir, files);
        };
        let dir = join(sys_dir, wrapper);
        let target = self.target(root_id)?;
        if target.made.contains_key(&name_key(&dir)) {
            return Err(taken(dir));
        }
        let spelled = target.spelled(&dir)?;
        let path = join_path(&target.path, &spelled);
        // One that has a game is the one of that game.
        if path.is_dir() && !has_no_game(&path, system) {
            return Err(taken(spelled));
        }
        let to = self.targets_of(root_id, &spelled, files)?;
        self.target(root_id)?.claim(&[], Some(&spelled));
        Ok(to)
    }

    /// The places of `files` in the folder `dir` of a location, all free, and
    /// takes them.
    fn targets_of(&mut self, root_id: &str, dir: &str, files: &[Source]) -> Out<Vec<String>> {
        let target = self.target(root_id)?;
        let mut out = Vec::with_capacity(files.len());
        let mut mine = HashSet::new();
        for f in files {
            let whole = join(dir, &f.at);
            let is_safe = |piece: &str| safe_file_name(piece).is_ok_and(|safe| safe == piece);
            if !f.at.split('/').all(is_safe) || !is_safe(name_of(dir)) {
                return Err(bad_name(&f.rel));
            }
            if target.fat32 && f.fp.size >= FAT32_LIMIT {
                let file = name_of(&f.rel).to_string();
                return Err(NotBrought::TooBig { file });
            }
            let to = join(&target.spelled(dir_of(&whole))?, name_of(&whole));
            let (roms, path) = (target.place.roms_path(), join_path(&target.path, &to));
            if check_lengths(&roms, &path, windows_paths()).is_some() {
                return Err(bad_name(&f.rel));
            }
            if let Some(there) = target.taken(&to) {
                return Err(taken(there));
            }
            if !mine.insert(name_key(&to)) {
                return Err(taken(to));
            }
            out.push(to);
        }
        target.claim(&out, None);
        Ok(out)
    }

    fn placed_folder(&mut self, g: &KeptGame, root_id: &str, files: Vec<Source>) -> Out<Piece> {
        let system = self.q.systems.get(&g.system_id);
        for f in &files {
            self.no_licence_in(&f.rel, system)?;
        }
        let mut name = name_of(&g.rel_path).to_string();
        // The ending is only for the frontend of the device.
        if let Some(suffix) = self.suffix.get(&g.system_id) {
            let cut = name.len().saturating_sub(suffix.len());
            let has = name.is_char_boundary(cut) && name[cut..].eq_ignore_ascii_case(suffix);
            if has && cut > 0 {
                name.truncate(cut);
            }
        }
        let asked = self.q.other_name.contains(&g.id);
        let sys_dir = self.system_dir(root_id, &g.system_id)?;
        let most = if asked { MOST_NAMES } else { 0 };
        let mut why = None;
        for n in 0..=most {
            let tried = match n {
                0 => name.clone(),
                n => self.other(&name, n)?,
            };
            let target = self.target(root_id)?;
            let dir = join(&target.spelled(&sys_dir)?, &tried);
            if !target.is_free_folder(&dir) {
                let there = target.taken(&dir).unwrap_or(dir);
                why.get_or_insert(taken(there));
                continue;
            }
            let to = self.targets_of(root_id, &dir, &files)?;
            // As the disk has it, when it was there empty.
            let target = self.target(root_id)?;
            let dir = target.spelled(&dir)?;
            target.claim(&[], Some(&dir));
            let mut piece = self.piece(g, files, to, dir.clone());
            piece.item.own_folder = Some(PathBuf::from(&dir));
            (piece.game.is_folder, piece.game.other_name) = (true, n > 0);
            return Ok(piece);
        }
        Err(why.unwrap_or_else(|| taken(name)))
    }

    /// The folder of `system` in a location, as the disk has it.
    fn system_dir(&mut self, root_id: &str, system: &str) -> Out<String> {
        let q = self.q;
        let target = self.target(root_id)?;
        let dir = target.system_dir(q, system)?;
        target.spelled(&dir)
    }

    /// The location `id`, if files can be written there.
    fn target(&mut self, id: &str) -> Out<&mut Target> {
        if !self.targets.contains_key(id) {
            let root_id = id.to_string();
            let status = self.roots.get(id).ok_or(NotBrought::NoLocation)?;
            let path = match (&status.path, status.state) {
                (Some(path), RootState::Online) => path.clone(),
                _ => return Err(NotBrought::LocationOffline { root_id }),
            };
            if !location_writable(status) {
                return Err(NotBrought::LocationReadOnly { root_id });
            }
            let target = Target {
                place: Place::new(status, &path, self.q.layout, self.q.systems),
                status: status.clone(),
                fat32: file_system_is_fat32(&path),
                path,
                index: DirIndex::new(),
                made: HashMap::new(),
                systems: HashMap::new(),
            };
            self.targets.insert(root_id, target);
        }
        self.targets.get_mut(id).ok_or(NotBrought::NoLocation)
    }

    /// The item of a game whose files go to `to`; `main` is what the library
    /// will call it by.
    fn piece(&self, g: &KeptGame, files: Vec<Source>, to: Vec<String>, main: String) -> Piece {
        let bytes = files.iter().map(|f| f.fp.size).sum();
        let kind = match files.len() {
            1 => ItemKind::File,
            _ => ItemKind::Set,
        };
        let mut paths = to.iter().map(PathBuf::from);
        let game = BroughtGame {
            id: g.id.clone(),
            title: g.title.clone(),
            system: g.system_id.clone(),
            item: 0,
            from: g.rel_path.clone(),
            to: main,
            files: files.len(),
            bytes,
            is_folder: false,
            other_name: false,
            incomplete: false,
            parts_of: None,
            stays: Stays::default(),
            beside: None,
        };
        let item = OrganizeItem {
            sources: files.iter().map(|f| PathBuf::from(&f.rel)).collect(),
            fps: files.iter().map(|f| f.fp).collect(),
            size: bytes,
            target: paths.next(),
            set_targets: paths.collect(),
            system_id: Some(g.system_id.clone()),
            action: OrganizeAction::Auto,
            ..OrganizeItem::new(0, kind)
        };
        Piece { item, game }
    }

    fn leg(&self, root_id: String, pieces: Vec<Piece>, out: &mut BringPlan) {
        let Some(target) = self.targets.get(&root_id) else {
            return;
        };
        let mut plan = OrganizePlan::new(self.card, &target.path, TransferMode::Copy);
        plan.roms_dir = target.place.roms_path();
        plan.layout.clone_from(&self.q.layout.id);
        (plan.on_taken, plan.fat32) = (OnTaken::Refuse, target.fat32);
        let (mut items, mut games): (Vec<_>, Vec<_>) =
            pieces.into_iter().map(|p| (p.item, p.game)).unzip();
        if target.fat32 {
            limit_fat_folders(&mut items, &target.path);
        }
        let fits: Vec<bool> = items.iter().map(OrganizeItem::moves_in).collect();
        let mut fit = fits.iter();
        games.retain(|g| {
            let fits = fit.next() == Some(&true);
            if !fits {
                out.left.push(NotBroughtGame {
                    id: g.id.clone(),
                    title: g.title.clone(),
                    system: g.system.clone(),
                    why: NotBrought::FolderFull,
                });
            }
            fits
        });
        items.retain(OrganizeItem::moves_in);
        if items.is_empty() {
            return;
        }
        for (i, (item, game)) in items.iter_mut().zip(&mut games).enumerate() {
            (item.id, game.item) = (i, i);
        }
        plan.items = items;
        out.space.push(LocationSpace {
            root_id: root_id.clone(),
            needed: games.iter().map(|g| g.bytes).sum(),
            free: self.q.resolver.space(&target.path).map(|s| s.free),
        });
        out.legs.push(BringLeg {
            root_id,
            plan,
            games,
        });
    }

    /// Only what this plan depends on: another game that is copied to the
    /// card meanwhile changes nothing of it.
    fn stamp(&self, plan: &BringPlan) -> String {
        let mut all = vec![format!("storage|{}", plan.storage_id)];
        for leg in &plan.legs {
            let target = &self.targets[&leg.root_id];
            all.push(format!(
                "leg|{}|{}|{}",
                leg.root_id, target.status.volume_id, target.fat32
            ));
            for (item, game) in leg.plan.items.iter().zip(&leg.games) {
                let to = item.target.iter().chain(&item.set_targets);
                for ((from, fp), to) in item.sources.iter().zip(&item.fps).zip(to) {
                    all.push(format!(
                        "{}|{}|{fp:?}|{from:?}|{to:?}",
                        leg.root_id, game.from
                    ));
                }
                all.push(format!(
                    "{}|{:?}|{:?}|{}|{}",
                    game.from, item.own_folder, game.stays, game.incomplete, game.other_name
                ));
            }
        }
        let left = plan.left.iter().map(|l| format!("{}|{:?}", l.id, l.why));
        all.extend(left);
        stamp(all.iter().map(String::as_str))
    }
}

/// Where an update or a DLC goes in the folder of its game: as it is below
/// the folder of its kind on the card, or by its name.
fn child_place(rel: &str, role: ChildRole) -> String {
    let folder = match role {
        ChildRole::Update => FixedFolder::Updates,
        ChildRole::Dlc => FixedFolder::Dlc,
    };
    let mut pieces = rel.split('/');
    let found = pieces.any(|p| FixedFolder::from_dir_name(p) == Some(folder));
    let rest: Vec<&str> = pieces.collect();
    match found && !rest.is_empty() {
        true => join(folder.dir_name(), &rest.join("/")),
        false => join(folder.dir_name(), name_of(rel)),
    }
}
