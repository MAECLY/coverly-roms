//! What a copy to a device would write, file by file (devices spec V28).
//! It only adds: no step here removes, replaces or renames a file of the
//! user's. It reads both sides now, and writes nothing.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::choice::{load_rules, resolve, ChoicePart, Goes, Take};
use super::copy::CopyWhy;
use super::facts::stamp;
use super::listing::join;
use super::mods;
use super::packed::{name_out, not_opened, one_game};
use super::parts::{placements, title_of, Item, ItemId, Placed, Target};
use super::pictures::{about, alike, pictures, Shown, Slots};
use super::shows::{shows, Folder, Folders, Shows};
use super::space::{device_space_needed, Going, Space};
use super::view::{matching, whole, DeviceRow, RowsQuery, Status, Will};
use super::whole::extension;
use super::{
    inside, is_aside, list_dir, real_dir, real_file, snapshot, Device, DeviceError, NoWay,
    PlaceRole,
};
use crate::archive::{file_entries, open_archive, ContainerKind, Limits};
use crate::consoles::never_travels;
use crate::dedupe::saves::is_save_name;
use crate::gamelist::{path_key, GAMELIST_FILE};
use crate::library::snapshot::FileRole;
use crate::library::LibraryDb;
use crate::organize::apply::cluster_size;
use crate::organize::file_system_is_fat32;
use crate::organize::target::{fat_dir_slots, fat_name_slots, FAT_DIR_SLOTS_MAX};
use crate::profiles::Media;
use crate::scan::classify::is_bios_name;
use crate::scan::multifile::{is_list_extension, Sheets};
use crate::systems::{System, SystemDb};
use crate::translate::Destination;
use crate::volumes::VolumeResolver;
use crate::write::{is_junk_name, mtime_ns, name_key, safe_file_name};

pub use super::lists::InList;
use super::lists::{images_of, sees_console, with_lists};
pub use super::pictures::{ArtQuery, ItemOf, NoPictures, PictureSpec, PictureTally};

/// FAT32 keeps no file of this size or larger.
const FAT32_LIMIT: u64 = 1 << 32;
/// A name as long as the one a file has while it is written.
const TEMP_NAME: &str = ".coverly-00000000-0000-0000-0000-000000000000-0000000000.tmp";
/// How deep a folder game is looked at.
const DEEPEST: usize = 32;

/// A file to copy: from a location of the library to the storage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedFile {
    pub root_id: String,
    pub from: String,
    pub to: String,
    /// On the card.
    pub size: u64,
    /// Of the file of the library.
    pub mtime_ns: i64,
    /// `from` is an archive, and only this goes, out of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<PackedEntry>,
}

/// A file inside an archive of the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackedEntry {
    /// Its place in the archive.
    pub index: usize,
    pub name: String,
    pub crc32: Option<u32>,
    /// The size of the archive.
    pub packed: u64,
}

/// Something to say of a game that goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Warn {
    /// Nobody published what this frontend shows.
    ShowsNotKnown,
    /// It is not shown if the console has Android.
    NotOnAndroid { ext: String },
    /// It is taken out of its archive.
    Extracted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedGame {
    /// A picture has the id, the title and the system of its game.
    #[serde(default, skip_serializing_if = "ItemOf::is_game")]
    pub of: ItemOf,
    pub game: String,
    pub title: String,
    pub system: String,
    /// The sheet or the playlist is the last one.
    pub files: Vec<PlannedFile>,
    /// The folder of a folder game: nothing has its name there.
    pub new_folder: Option<String>,
    /// The name it gets there, as its own has characters a card cannot keep.
    pub renamed: Option<String>,
    pub warn: Vec<Warn>,
    /// Of a picture that its console finds by its list of games alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_list: Option<InList>,
}

impl PlannedGame {
    /// The list of the system folder `dir`.
    pub(super) fn list(system: &str, dir: &str) -> PlannedGame {
        PlannedGame {
            of: ItemOf::List,
            game: String::new(),
            title: String::new(),
            system: system.to_string(),
            files: vec![PlannedFile {
                root_id: String::new(),
                from: String::new(),
                to: join(dir, GAMELIST_FILE),
                size: 0,
                mtime_ns: 0,
                entry: None,
            }],
            new_folder: None,
            renamed: None,
            warn: Vec::new(),
            in_list: None,
        }
    }
}

/// Why a game that the user wants there is not copied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum LeftOut {
    /// The frontend does not show that format.
    Hidden {
        ext: String,
    },
    /// The frontend has no folder for that system.
    NoFolder,
    /// The console has to be told which folder it is.
    AskFolder {
        proposed: String,
    },
    TooBig {
        file: String,
    },
    BadName {
        file: String,
    },
    /// Something is there with one of its names.
    NameTaken {
        path: String,
    },
    /// Another game of this copy, or a file of the same one, takes that name.
    NameInCopy {
        path: String,
    },
    /// FAT32 keeps so many names in one folder.
    FolderFull,
    /// It seems cut, or this file that it needs is not there or cannot be
    /// read (spec V51).
    Incomplete {
        file: Option<String>,
    },
    /// Its archive has a licence or a BIOS inside.
    Licence,
    NeedsExtracting,
    /// The console does not open its archive, that has a password.
    Encrypted,
    /// Nor does it open this one, and there is not one game file alone in it.
    NotOneGame,
    /// Its archive cannot be read.
    Unreadable,
    Offline {
        root_id: String,
    },
    /// It is no longer in the library's folder.
    Missing,
    /// The user removed it there.
    Held,
    ToDecide,
}

impl LeftOut {
    pub fn key(&self) -> &'static str {
        match self {
            LeftOut::Hidden { .. } => "hidden",
            LeftOut::NoFolder => "no-folder",
            LeftOut::AskFolder { .. } => "ask-folder",
            LeftOut::TooBig { .. } => "too-big",
            LeftOut::BadName { .. } => "bad-name",
            LeftOut::NameTaken { .. } => "name-taken",
            LeftOut::NameInCopy { .. } => "name-in-copy",
            LeftOut::FolderFull => "folder-full",
            LeftOut::Incomplete { .. } => "incomplete",
            LeftOut::Licence => "licence",
            LeftOut::NeedsExtracting => "needs-extracting",
            LeftOut::Encrypted => "encrypted",
            LeftOut::NotOneGame => "not-one-game",
            LeftOut::Unreadable => "unreadable",
            LeftOut::Offline { .. } => "offline",
            LeftOut::Missing => "missing",
            LeftOut::Held => "held",
            LeftOut::ToDecide => "to-decide",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LeftGame {
    pub game: String,
    pub title: String,
    pub system: String,
    pub why: LeftOut,
}

/// Files of the games that never leave the library, told by their names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct NeverTally {
    pub licences: usize,
    pub bios: usize,
    pub saves: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DevicePlan {
    pub storage: String,
    pub games: Vec<PlannedGame>,
    /// Of those games, and of others that are there already.
    #[serde(skip)]
    pub pictures: Vec<PlannedGame>,
    pub art: PictureTally,
    /// The systems whose list of games on the console gets lines, for their
    /// pictures to be seen.
    pub lists: Vec<String>,
    /// The systems whose list of games cannot be read: they get no pictures,
    /// that nobody would see, and their list stays as it is.
    pub bad_lists: Vec<String>,
    /// The same, of a console that was turned off without saving: it would
    /// lose what it has not written in that list yet.
    pub unsaved_lists: Vec<String>,
    /// Some list gets lines, and what the console has not saved cannot be
    /// seen: its own folder is not on this card.
    pub console_unseen: bool,
    /// The games that go in another version than without «Prefer the version
    /// compatible with RetroAchievements».
    pub by_ra: Vec<ByRa>,
    pub left: Vec<LeftGame>,
    pub never: NeverTally,
    /// Of what is copied; of the pictures, about.
    pub space: Space,
    /// Changes when the card, the library or the choice does.
    pub stamp: String,
}

/// A game whose version is the one compatible with RetroAchievements.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ByRa {
    pub game: String,
    pub title: String,
    pub system: String,
    /// The title of the version that would go without that.
    pub instead_of: String,
}

impl DevicePlan {
    pub fn is_empty(&self) -> bool {
        self.games.is_empty() && self.pictures.is_empty()
    }

    /// All that is copied, in its order: each game, then its pictures, and
    /// the list of a system when all of its own are there.
    pub fn items(&self) -> Vec<PlannedGame> {
        let mut of: HashMap<&str, Vec<&PlannedGame>> = HashMap::new();
        for p in &self.pictures {
            of.entry(&p.game).or_default().push(p);
        }
        let mut out = Vec::with_capacity(self.games.len() + self.pictures.len());
        for g in &self.games {
            out.push(g.clone());
            out.extend(of.remove(&*g.game).into_iter().flatten().cloned());
        }
        let alone = self.pictures.iter().filter(|p| of.contains_key(&*p.game));
        out.extend(alone.cloned());
        with_lists(out)
    }
}

/// What a plan needs to know besides the database.
#[derive(Clone, Copy)]
pub struct PlanQuery<'a> {
    pub systems: &'a SystemDb,
    pub resolver: &'a dyn VolumeResolver,
    /// The locations that are connected, by id.
    pub roots: &'a HashMap<String, PathBuf>,
    /// Of it, the versions and the collections.
    pub base: &'a RowsQuery,
    /// `None`: no picture is looked for.
    pub art: Option<ArtQuery<'a>>,
    pub cancel: &'a AtomicBool,
}

/// A game to copy, and the files the database knows of it.
struct Wanted<'a> {
    row: &'a DeviceRow,
    root_id: String,
    rel_path: String,
    /// Path and role.
    files: Vec<(String, FileRole)>,
}

/// A file of the library with its place from the folder of its game there.
struct Source {
    from: String,
    at: String,
    size: u64,
    mtime_ns: i64,
    entry: Option<PackedEntry>,
}

/// Games to plan as if what the card has of them were not there.
pub(super) struct InsteadOf<'a> {
    /// By their ids in the library. Nothing else is planned.
    pub games: &'a HashSet<String>,
    /// The places that will be free by then, as [`name_key`] has them.
    pub freed: &'a HashSet<String>,
}

/// What `device` would get now with its card at `card`.
pub fn plan_sync(
    db: &LibraryDb,
    device: &Device,
    card: &Path,
    q: &PlanQuery<'_>,
) -> Result<DevicePlan, DeviceError> {
    plan_with(db, device, card, q, None)
}

pub(super) fn plan_with(
    db: &LibraryDb,
    device: &Device,
    card: &Path,
    q: &PlanQuery<'_>,
    instead: Option<&InsteadOf>,
) -> Result<DevicePlan, DeviceError> {
    let storage = device.storages.first().ok_or(DeviceError::NotFound)?;
    // The rows and what is planned of them are of one moment.
    let _snapshot = snapshot(db.conn())?;
    let mut ids = db.conn().prepare_cached("SELECT id FROM roots")?;
    let offline: HashSet<String> = (ids.query_map([], |r| r.get::<_, String>(0))?)
        .filter(|id| !id.as_ref().is_ok_and(|id| q.roots.contains_key(id)))
        .collect::<rusqlite::Result<_>>()?;
    let mut base = whole(q.base);
    base.versions = base.versions.at(q.roots);
    let mut found = matching(db, device, &offline, &base)?;
    if let Some(instead) = instead {
        let is_of = |r: &DeviceRow| {
            let id = r.library.as_ref().map(|l| &l.id);
            r.device.is_some() && id.is_some_and(|id| instead.games.contains(id))
        };
        found.rows.retain(is_of);
        for row in &mut found.rows {
            // One that is cut never takes the place of another.
            let cut = row.library.as_ref().is_some_and(|l| l.incomplete);
            row.will = if cut { Will::Decide } else { Will::Copy };
            (row.device, row.alone) = (None, false);
            // What it has beside it stays there.
            row.going.clear();
            row.missing.clear();
        }
    }
    let mut data = HashMap::new();
    for place in db.device_places(&storage.id)? {
        if place.role == PlaceRole::EmulatorData {
            data.insert(place.emulator, place.rel_path);
        }
    }
    let mut planner = Planner {
        q,
        folders: Folders::of(db, device, card, q.systems)?,
        android: storage.android,
        data,
        parts: placements(db, device, q.systems)?,
        target: Target::of(db, device)?,
        sheets: Sheets::default(),
        fat32: file_system_is_fat32(card),
        names: Names::new(card, instead.map(|i| i.freed)),
        never: NeverTally::default(),
    };

    let mut wanted = wanted(db.conn(), &found.rows)?;
    let order = |w: &Wanted| {
        let title = w.row.library.as_ref().map(|l| l.title.to_lowercase());
        (
            w.row.system_id.clone(),
            title,
            w.rel_path.clone(),
            w.root_id.clone(),
        )
    };
    wanted.sort_by_cached_key(order);
    let (mut games, mut left, mut going) = (Vec::new(), Vec::new(), Vec::new());
    for w in &wanted {
        if q.cancel.load(Ordering::Relaxed) {
            return Err(DeviceError::Cancelled);
        }
        let Some(library) = &w.row.library else {
            continue;
        };
        match planner.game(w)? {
            Ok(Some((game, folders))) => {
                let files = game.files.iter().map(|f| (f.to.clone(), f.size));
                going.push(Going::exact(
                    &game.game,
                    &game.system,
                    files.collect(),
                    folders,
                ));
                games.push(game);
            }
            Ok(None) => {}
            Err(why) => left.push(LeftGame {
                game: library.id.clone(),
                title: library.title.clone(),
                system: w.row.system_id.clone(),
                why,
            }),
        }
    }

    let mut bad_lists = Vec::new();
    let (pictures, art, art_bytes) =
        planner.pictures(db, device, &found.rows, &wanted, &games, &mut bad_lists)?;
    let console_unseen = (pictures.iter())
        .filter_map(|p| p.in_list.as_ref())
        .any(|of| !sees_console(card, &of.dir));

    let mut now = device.clone();
    if let Some(s) = now.storages.first_mut() {
        s.cluster = cluster_size(card).or(s.cluster);
        if let Some(space) = q.resolver.space(card) {
            s.disk_free = Some(space.free);
            s.disk_total = Some(space.total);
        }
    }
    let mut space = device_space_needed(&now, &going, 0);
    space.with_pictures(art_bytes);
    space.waiting = left.iter().filter(|l| l.why == LeftOut::ToDecide).count();
    let of_games = (games.iter().chain(&pictures)).flat_map(|g| {
        (g.files.iter()).map(|f| {
            let PlannedFile {
                root_id,
                from,
                to,
                size,
                mtime_ns,
                entry,
            } = f;
            format!(
                "{}|{root_id}|{from}|{to}|{size}|{mtime_ns}|{entry:?}",
                g.game
            )
        })
    });
    let of_left = left.iter().map(|l| format!("{}|{:?}", l.game, l.why));
    let of_card = format!(
        "{}|{:?}|{}|{art:?}|{bad_lists:?}|{console_unseen}",
        storage.id, storage.last_read_at, planner.fat32
    );
    let all: Vec<String> = of_games
        .chain(of_left)
        .chain([of_card, found.stamp])
        .collect();
    let mut lists: Vec<String> = (pictures.iter())
        .filter(|p| p.in_list.is_some())
        .map(|p| p.system.clone())
        .collect();
    lists.sort();
    lists.dedup();
    let of_why = |why: CopyWhy| {
        let with = bad_lists.iter().filter(|(_, w)| *w == why);
        with.map(|(system, _)| system.clone()).collect()
    };
    let by_ra = (found.rows.iter())
        .filter_map(|r| Some((r.library.as_ref()?, r.for_ra.as_ref()?, &r.system_id)))
        .filter(|(l, ..)| games.iter().any(|g| g.game == l.id))
        .map(|(l, instead_of, system)| ByRa {
            game: l.id.clone(),
            title: l.title.clone(),
            system: system.clone(),
            instead_of: instead_of.clone(),
        })
        .collect();
    Ok(DevicePlan {
        storage: storage.id.clone(),
        by_ra,
        games,
        pictures,
        art,
        lists,
        bad_lists: of_why(CopyWhy::BadList),
        unsaved_lists: of_why(CopyWhy::UnsavedList),
        console_unseen,
        left,
        never: planner.never,
        space,
        stamp: stamp(all.iter().map(String::as_str)),
    })
}

/// How many games of `rows` have on the card a cover that Coverly did not
/// leave, where the one of the library would go. It opens none.
pub(super) fn with_other_cover(
    db: &LibraryDb,
    device: &Device,
    card: &Path,
    systems: &SystemDb,
    rows: &[DeviceRow],
) -> Result<usize, DeviceError> {
    let storage = device.storages.first().ok_or(DeviceError::NotFound)?;
    let folders = Folders::of(db, device, card, systems)?;
    if NoPictures::of(&folders.profile, card).is_some() {
        return Ok(0);
    }
    let slots = Slots::of(&folders.profile, card);
    let mut names = Names::new(card, None);
    let mut query = (db.conn()).prepare_cached(
        "SELECT rel_path FROM device_left WHERE storage_id = ?1 AND part = 'art'",
    )?;
    let ours: HashSet<String> = (query.query_map([&storage.id], |r| r.get::<_, String>(0))?)
        .map(|rel| rel.map(|rel| name_key(&rel)))
        .collect::<rusqlite::Result<_>>()?;
    let mut count = 0;
    for row in rows {
        let Some((there, _)) = row.device.as_ref().zip(row.library.as_ref()) else {
            continue;
        };
        let is_dir = names.at(&there.rel_path).is_some_and(|(_, dir)| dir);
        let Some(shown) = Shown::of(&folders, &row.system_id, &there.rel_path, is_dir) else {
            continue;
        };
        let places = shown.places(&slots, systems);
        let mut covers = (places.iter()).filter(|(spec, _)| spec.media == Media::Cover);
        let is_theirs =
            covers.any(|(_, to)| names.has_picture(to) && !ours.contains(&name_key(to)));
        count += usize::from(is_theirs);
    }
    Ok(count)
}

/// The games of the rows with something to do.
fn wanted<'a>(conn: &Connection, rows: &'a [DeviceRow]) -> Result<Vec<Wanted<'a>>, DeviceError> {
    let mut at: HashMap<&str, usize> = HashMap::new();
    let mut out: Vec<Wanted> = Vec::new();
    let mut query = conn.prepare_cached("SELECT root_id, rel_path FROM games WHERE id = ?1")?;
    for row in rows.iter().filter(|r| r.will != Will::Nothing) {
        let Some(library) = &row.library else {
            continue;
        };
        let (root_id, rel_path) = query.query_row([&library.id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        at.insert(&library.id, out.len());
        out.push(Wanted {
            row,
            root_id,
            rel_path,
            files: Vec::new(),
        });
    }
    let mut query = conn
        .prepare_cached("SELECT game_id, rel_path, role FROM files WHERE missing_since IS NULL")?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        if let Some(i) = at.get(r.get_ref(0)?.as_str().unwrap_or_default()) {
            let role = FileRole::parse(r.get_ref(2)?.as_str().unwrap_or_default());
            out[*i].files.push((r.get(1)?, role));
        }
    }
    for w in &mut out {
        w.files.sort_by(|a, b| a.0.cmp(&b.0));
    }
    Ok(out)
}

/// Why a file never leaves the library.
enum Never {
    Licence,
    Bios,
    Save,
    /// What a system leaves in the folders it shows.
    Litter,
}

fn never(name: &str, system: Option<&System>) -> Option<Never> {
    let own = || system.is_some_and(|s| s.extensions.contains(&extension(name)));
    if never_travels(name) {
        Some(Never::Licence)
    } else if is_junk_name(name) {
        Some(Never::Litter)
    } else if is_bios_name(name) {
        Some(Never::Bios)
    } else if is_save_name(Path::new(name)) && !own() {
        Some(Never::Save)
    } else {
        None
    }
}

struct Planner<'a> {
    q: &'a PlanQuery<'a>,
    folders: Folders,
    android: Option<bool>,
    /// The folder of the data of each emulator, from the storage.
    data: HashMap<String, String>,
    parts: HashMap<String, HashMap<String, Placed>>,
    target: Target,
    sheets: Sheets,
    fat32: bool,
    names: Names<'a>,
    never: NeverTally,
}

type Left<T> = Result<T, LeftOut>;

fn modified(meta: &fs::Metadata) -> i64 {
    meta.modified().map_or(0, mtime_ns)
}

fn dir_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn name_of(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn bad(file: &str) -> LeftOut {
    LeftOut::BadName {
        file: name_of(file).to_string(),
    }
}

impl Planner<'_> {
    /// Whether the file `name` goes; it counts the ones that never do.
    fn travels(&mut self, name: &str, system: Option<&System>) -> bool {
        match never(name, system) {
            None => return true,
            Some(Never::Licence) => self.never.licences += 1,
            Some(Never::Bios) => self.never.bios += 1,
            Some(Never::Save) => self.never.saves += 1,
            Some(Never::Litter) => {}
        }
        false
    }

    /// What is copied of one game, and how many folders are made for it.
    /// `None`: all it lacks goes with another game.
    #[allow(clippy::type_complexity)]
    fn game(&mut self, w: &Wanted) -> Result<Left<Option<(PlannedGame, usize)>>, DeviceError> {
        let row = w.row;
        let system = self.q.systems.get(&row.system_id);
        for (rel, role) in &w.files {
            if !matches!(role, FileRole::Rom | FileRole::DiscMember) {
                self.travels(name_of(rel), system);
            }
        }
        match row.will {
            Will::Held => return Ok(Err(LeftOut::Held)),
            Will::Decide => {
                let cut = row.library.as_ref().is_some_and(|l| l.incomplete);
                return Ok(Err(match cut && row.device.is_none() {
                    true => LeftOut::Incomplete { file: None },
                    false => LeftOut::ToDecide,
                }));
            }
            _ => {}
        }
        let Some(root) = self.q.roots.get(&w.root_id) else {
            let root_id = w.root_id.clone();
            return Ok(Err(LeftOut::Offline { root_id }));
        };
        Ok(self.placed(w, root, system))
    }

    fn placed(
        &mut self,
        w: &Wanted,
        root: &Path,
        system: Option<&System>,
    ) -> Left<Option<(PlannedGame, usize)>> {
        let (row, library) = (w.row, w.row.library.as_ref().ok_or(LeftOut::Missing)?);
        let system_dir = match self.folders.of_system(self.q.systems, &row.system_id) {
            Folder::Is(name) => join(&self.folders.roms, &name),
            Folder::Ask(proposed) => return Err(LeftOut::AskFolder { proposed }),
            Folder::None => return Err(LeftOut::NoFolder),
        };
        let mut files: Vec<PlannedFile> = Vec::new();
        let (mut new_folder, mut renamed, mut warn) = (None, None, Vec::new());
        let title = title_of(&w.rel_path, &row.system_id, self.q.systems);
        let mut put = |sources: Vec<Source>, dir: &str| {
            files.extend(sources.into_iter().map(|s| PlannedFile {
                root_id: w.root_id.clone(),
                to: join(dir, &s.at),
                from: s.from,
                size: s.size,
                mtime_ns: s.mtime_ns,
                entry: s.entry,
            }));
        };

        let items: Vec<&Item> = match row.will {
            Will::Complete => row.lacks().collect(),
            _ => row.going.iter().collect(),
        };
        let (ticked, items): (Vec<&Item>, Vec<&Item>) =
            (items.into_iter()).partition(|i| i.part == ChoicePart::Mods);
        // The file that the frontend starts, that a mod is named like.
        let mut main = row.device.as_ref().map(|d| d.rel_path.clone());
        let mut ids: Vec<(String, ItemId)> = Vec::new();
        let mut elsewhere = false;
        for item in items {
            let from = join(dir_of(&w.rel_path), &item.rel);
            // One that was found by its whole path is not below the game.
            let known = |rel: &str| {
                (w.files.iter()).any(|(f, _)| f == rel || f.starts_with(&format!("{rel}/")))
            };
            let within = join(&w.rel_path, &item.rel);
            let from = [from, within, item.rel.clone()]
                .into_iter()
                .find(|f| known(f));
            let from = from.ok_or(LeftOut::Missing)?;
            let place = (self.parts.get(&library.id)).and_then(|p| p.get(&item.rel));
            let place = place.ok_or(LeftOut::NoFolder)?;
            let to = match &place.to {
                Destination::System(path) => {
                    let path = path.to_string_lossy().replace('\\', "/");
                    join(&system_dir, &path)
                }
                Destination::EmulatorData { emulator, path } => {
                    let of = self.data.get(emulator.id()).ok_or(LeftOut::NoFolder)?;
                    join(of, &path.to_string_lossy().replace('\\', "/"))
                }
                _ => return Err(LeftOut::NoFolder),
            };
            let key = name_key(&to);
            if (self.names.items.get(&key)).is_some_and(|before| before.is(&place.id)) {
                // Of another version of the game: one file is of both.
                elsewhere = true;
                continue;
            }
            ids.push((key, place.id.clone()));
            let mut sources = self.sources(root, &from, system)?;
            for s in &mut sources {
                // A single file has the name it gets there.
                s.at = match s.at.strip_prefix(name_of(&from)) {
                    Some(rest) => format!("{}{rest}", name_of(&to)),
                    None => return Err(bad(&s.from)),
                };
            }
            put(sources, dir_of(&to));
        }

        if row.will == Will::Copy && !row.alone {
            let is_folder = (inside(root, &w.rel_path).map_err(|_| bad(&w.rel_path)))?.is_dir();
            if is_folder {
                let sources = self.sources(root, &w.rel_path, system)?;
                let mut name = name_of(&w.rel_path).to_string();
                let suffix = self.folders.profile.folder_game_suffix.get(&row.system_id);
                let suffix = suffix.filter(|s| !name.to_lowercase().ends_with(&s.to_lowercase()));
                if let Some(suffix) = suffix {
                    name.push_str(suffix);
                }
                if self.folders.profile.unlisted.is_empty() {
                    warn.push(Warn::ShowsNotKnown);
                }
                let of = name_of(&w.rel_path).len();
                let sources = (sources.into_iter())
                    .map(|s| Source {
                        at: format!("{name}{}", &s.at[of..]),
                        ..s
                    })
                    .collect();
                new_folder = Some(join(&system_dir, &name));
                put(sources, &system_dir);
            } else {
                let mut sources = self.loose(w, root, system)?;
                if self.take_out(&mut sources, root, system)? {
                    warn.push(Warn::Extracted);
                }
                warn.extend(self.format(&row.system_id, &sources)?);
                for f in &sources {
                    self.as_it_is(&f.at, system)?;
                }
                let folders = self.folders.profile.disc_layout.is_game_folder();
                let arcade = system.is_some_and(|s| s.arcade);
                let dir = match sources.as_mut_slice() {
                    [one] => {
                        let safe = safe_file_name(&one.at).map_err(|_| bad(&one.from))?;
                        if safe != one.at {
                            renamed = Some(safe.clone());
                            one.at = safe;
                        }
                        system_dir.clone()
                    }
                    _ if folders && !arcade => join(&system_dir, title),
                    _ => system_dir.clone(),
                };
                main = (sources.last())
                    .filter(|s| sources.len() == 1 || is_sheet(&extension(&s.at)))
                    .map(|s| join(&dir, &s.at));
                put(sources, &dir);
            }
        }
        let mut beside = Vec::new();
        for item in ticked {
            let found =
                main.as_deref()
                    .zip(mods::find(root, &w.rel_path, &row.system_id, &item.rel));
            let (main, (found, folder)) = found.ok_or(LeftOut::Missing)?;
            let new = self.beside_game(&found, &row.system_id, main, root, &folder)?;
            elsewhere |= new.is_empty();
            for (s, to) in new {
                beside.push(PlannedFile {
                    root_id: w.root_id.clone(),
                    from: s.from,
                    to,
                    size: s.size,
                    mtime_ns: s.mtime_ns,
                    entry: None,
                });
            }
        }
        // The sheet stays the last one.
        files.splice(0..0, beside);
        if files.is_empty() {
            return match elsewhere {
                true => Ok(None),
                false => Err(LeftOut::Missing),
            };
        }
        for f in &files {
            let safe = |piece: &str| safe_file_name(piece).is_ok_and(|s| s == piece);
            if !f.to.split('/').all(safe) || is_obeyed(&f.to) {
                return Err(bad(&f.from));
            }
            if self.fat32 && f.size >= FAT32_LIMIT {
                let file = name_of(&f.from).to_string();
                return Err(LeftOut::TooBig { file });
            }
            if f.entry.is_none() {
                only_games(root, &f.from, system)?;
            }
        }
        let tops: Vec<&str> = (self.data.values().map(String::as_str))
            .chain([&*system_dir])
            .collect();
        let folders = (self.names).claim(&mut files, new_folder.as_deref(), &tops, self.fat32)?;
        self.names.items.extend(ids);
        Ok(Some((
            PlannedGame {
                of: ItemOf::Game,
                in_list: None,
                game: library.id.clone(),
                title: library.title.clone(),
                system: row.system_id.clone(),
                files,
                new_folder,
                renamed,
                warn,
            },
            folders,
        )))
    }

    /// The files of a mod for the game `main` of the card, and where each one
    /// goes. One that is there already is none of them.
    fn beside_game(
        &mut self,
        found: &mods::Found,
        system: &str,
        main: &str,
        root: &Path,
        folder: &str,
    ) -> Left<Vec<(Source, String)>> {
        let places = found.places(self.target.emulator(system), system, name_of(main));
        let places = places.map_err(|_| LeftOut::NoFolder)?;
        let mut out = Vec::new();
        let mut mine = HashSet::new();
        for (from, to) in places {
            let from = join(folder, &from);
            let path = inside(root, &from).map_err(|_| bad(&from))?;
            let meta = fs::metadata(&path).ok().filter(fs::Metadata::is_file);
            let meta = meta.ok_or(LeftOut::Missing)?;
            let to = join(dir_of(main), &to);
            mine.insert(name_key(&to));
            let there = self.names.at(&to);
            let same = there.as_ref().is_some_and(|(at, _)| {
                real_file(self.names.card, at).is_ok_and(|(at, m)| {
                    m.len() == meta.len() && mods::same_bytes(&path, &at, m.len())
                })
            });
            if same {
                continue;
            }
            let source = Source {
                at: name_of(&to).to_string(),
                size: meta.len(),
                mtime_ns: modified(&meta),
                entry: None,
                from,
            };
            out.push((source, to));
        }
        // Another patch of the same game: which one counts is not ours to say.
        let stem = main.strip_suffix(name_of(main)).unwrap_or_default().len();
        let stem = &main[..main[stem..].rfind('.').map_or(main.len(), |dot| stem + dot)];
        for ext in mods::PATCHES.iter().filter(|_| found.is_patch()) {
            let other = format!("{stem}.{ext}");
            if !mine.contains(&name_key(&other)) && self.names.at(&other).is_some() {
                return Err(LeftOut::NameTaken { path: other });
            }
        }
        Ok(out)
    }

    /// The pictures that the games lack there, after all the games have their
    /// places: how many, and about what they take.
    fn pictures(
        &mut self,
        db: &LibraryDb,
        device: &Device,
        rows: &[DeviceRow],
        wanted: &[Wanted],
        games: &[PlannedGame],
        bad_lists: &mut Vec<(String, CopyWhy)>,
    ) -> Result<(Vec<PlannedGame>, PictureTally, u64), DeviceError> {
        let (mut out, mut tally, mut bytes) = (Vec::new(), PictureTally::default(), 0u64);
        let Some(q) = self.q.art else {
            return Ok((out, tally, bytes));
        };
        tally.none = NoPictures::of(&self.folders.profile, self.names.card);
        if tally.none.is_some() {
            return Ok((out, tally, bytes));
        }
        let slots = Slots::of(&self.folders.profile, self.names.card);
        let rules = load_rules(db, &device.id)?.with_members(self.q.base.followed.clone());
        let main: HashMap<&str, &str> = (wanted.iter())
            .filter_map(|w| Some((&*w.row.library.as_ref()?.id, &*w.rel_path)))
            .collect();
        let copied: HashMap<&str, &PlannedGame> = games.iter().map(|g| (&*g.game, g)).collect();

        // What the lists of the console say, by the folders of the systems.
        let has_lists = self.folders.profile.gamelist;
        let mut lists: HashMap<String, Result<HashMap<String, String>, CopyWhy>> = HashMap::new();

        // What each game lacks on the card.
        let mut lacks: Vec<(Shown, Vec<(PictureSpec, String)>)> = Vec::new();
        for row in rows {
            let Some(library) = &row.library else {
                continue;
            };
            let rule = resolve(&rules, &row.system_id, &library.id, &ChoicePart::Art);
            if rule.take == Take::No || row.alone {
                continue;
            }
            let game = copied.get(&*library.id);
            let shown = match (&row.device, game) {
                // Also beside another version: the row is of that one.
                (_, Some(game)) => match &game.new_folder {
                    Some(dir) => Shown::of(&self.folders, &row.system_id, dir, true),
                    None => (game.files.last())
                        .filter(|f| is_sheet(&extension(&f.to)))
                        .or_else(|| {
                            let own = main.get(&*library.id).copied();
                            game.files.iter().find(|f| Some(&*f.from) == own)
                        })
                        .or(game.files.last())
                        .and_then(|f| Shown::of(&self.folders, &row.system_id, &f.to, false)),
                },
                // Only one that is known to be the same game, and that no
                // other version is waiting to go beside.
                (Some(there), None)
                    if row.goes.is_yes()
                        && matches!(row.will, Will::Nothing | Will::Complete)
                        && matches!(
                            row.status,
                            Status::Same | Status::OtherFormat | Status::OtherVersion
                        ) =>
                {
                    let is_dir = self.names.at(&there.rel_path).is_some_and(|(_, dir)| dir);
                    Shown::of(&self.folders, &row.system_id, &there.rel_path, is_dir)
                }
                _ => None,
            };
            let Some(mut shown) = shown else { continue };
            (shown.game, shown.title) = (library.id.clone(), library.title.clone());
            (shown.new, shown.as_is) = (game.is_some(), row.goes == Goes::AsIs);
            let mut lacking = shown.places(&slots, self.q.systems);
            let covers = lacking.len();
            let mut has_cover = false;
            lacking.retain(|(spec, to)| {
                let there = self.names.has_picture(to);
                has_cover |= there && spec.media == Media::Cover;
                !there
            });
            if covers == 0 {
                continue;
            }
            if has_lists && !lacking.is_empty() {
                let dir = shown.system_dir();
                let list = (lists.entry(dir.to_string()))
                    .or_insert_with(|| images_of(self.names.card, dir));
                let images = match list {
                    Ok(images) => images,
                    Err(why) => {
                        let bad = (shown.system.clone(), *why);
                        if !bad_lists.contains(&bad) {
                            bad_lists.push(bad);
                        }
                        continue;
                    }
                };
                // One that the user chose, wherever it is.
                let ours = |(_, to): &(PictureSpec, String)| {
                    (to.strip_prefix(dir)).map(|p| path_key(p.trim_start_matches('/')))
                };
                let image = images.get(&path_key(&shown.in_list().rom));
                if image.is_some_and(|i| !lacking.iter().filter_map(ours).any(|o| o == *i)) {
                    tally.taken += usize::from(shown.new);
                    continue;
                }
            }
            if has_cover {
                tally.taken += usize::from(shown.new);
                if shown.as_is {
                    continue;
                }
            }
            if !lacking.is_empty() {
                lacks.push((shown, lacking));
            }
        }

        let ids: HashSet<&str> = lacks.iter().map(|(s, _)| &*s.game).collect();
        let has = pictures(db, &q, self.q.roots, self.q.systems, &ids)?;
        let mut removed: HashSet<String> = HashSet::new();
        let mut query = (db.conn()).prepare_cached(
            "SELECT rel_path FROM device_left WHERE storage_id = ?1 AND part = 'art'",
        )?;
        let mut left = query.query([device.storages.first().map(|s| &s.id)])?;
        while let Some(r) = left.next()? {
            removed.insert(name_key(r.get_ref(0)?.as_str().unwrap_or_default()));
        }
        for (shown, lacking) in &lacks {
            if self.q.cancel.load(Ordering::Relaxed) {
                return Err(DeviceError::Cancelled);
            }
            let has = has.get(&shown.game);
            for (spec, to) in lacking {
                let is_cover = spec.media == Media::Cover;
                let Some(from) = has.and_then(|h| h.get(&spec.media)) else {
                    tally.without += usize::from(is_cover && shown.new);
                    continue;
                };
                let by_hand = shown.as_is || (!shown.new && removed.contains(&name_key(to)));
                if by_hand && !q.of_all {
                    tally.offered += usize::from(is_cover);
                    continue;
                }
                let safe = |piece: &str| safe_file_name(piece).is_ok_and(|s| s == piece);
                if !to.split('/').all(safe) || is_obeyed(to) {
                    continue;
                }
                let mut files = [PlannedFile {
                    root_id: from.root_id.clone(),
                    from: from.from.clone(),
                    to: to.clone(),
                    size: from.size,
                    mtime_ns: from.mtime_ns,
                    entry: None,
                }];
                let claimed =
                    (self.names).claim(&mut files, None, &[shown.system_dir()], self.fat32);
                // Another game brings the same one, or its folder is full.
                let Ok(dirs) = claimed else { continue };
                let count = match is_cover {
                    true => &mut tally.covers,
                    false => &mut tally.others,
                };
                *count += 1;
                let cluster = cluster_size(self.names.card).unwrap_or(1).max(1);
                bytes += about(from, spec).div_ceil(cluster) * cluster + dirs as u64 * cluster;
                out.push(PlannedGame {
                    of: ItemOf::Picture(*spec),
                    in_list: has_lists.then(|| shown.in_list()),
                    game: shown.game.clone(),
                    title: shown.title.clone(),
                    system: shown.system.clone(),
                    files: files.to_vec(),
                    new_folder: None,
                    renamed: None,
                    warn: Vec::new(),
                });
            }
        }
        Ok((out, tally, bytes))
    }

    /// The file or the folder `rel` of the library as it is now, each file
    /// from the folder that has it.
    fn sources(&mut self, root: &Path, rel: &str, system: Option<&System>) -> Left<Vec<Source>> {
        let path = inside(root, rel).map_err(|_| bad(rel))?;
        let meta = fs::metadata(&path).map_err(|_| LeftOut::Missing)?;
        let name = name_of(rel).to_string();
        let top = name.len();
        let inner = |at: &str| at[top..].trim_start_matches('/').to_string();
        if !meta.is_dir() {
            return Ok(vec![Source {
                from: rel.to_string(),
                at: name,
                size: meta.len(),
                mtime_ns: modified(&meta),
                entry: None,
            }]);
        }
        let mut out = Vec::new();
        let mut todo = vec![(path, name, 0)];
        while let Some((dir, at, depth)) = todo.pop() {
            let entries = fs::read_dir(&dir).map_err(|_| LeftOut::Incomplete { file: None })?;
            for entry in entries {
                let entry = entry.map_err(|_| LeftOut::Incomplete { file: None })?;
                let file = entry.file_name();
                let from = format!("{rel}{}", &at[name_of(rel).len()..]);
                let file = file.to_str().ok_or_else(|| bad(&from))?;
                let kind = entry
                    .file_type()
                    .map_err(|_| LeftOut::Incomplete { file: None })?;
                let at = join(&at, file);
                let aside = |id: &str| is_aside(id, &format!("{}/x", inner(&at)));
                if kind.is_dir() && system.is_some_and(|s| aside(&s.id)) {
                    // A part of its own, or none.
                    continue;
                }
                if kind.is_dir() && depth < DEEPEST {
                    todo.push((entry.path(), at, depth + 1));
                } else if !kind.is_file() {
                    // A link leads out of the game.
                    return Err(bad(file));
                } else if self.goes_inside(system, inner(&at), file) {
                    let meta = entry
                        .metadata()
                        .map_err(|_| LeftOut::Incomplete { file: None })?;
                    out.push(Source {
                        from: join(&from, file),
                        at,
                        size: meta.len(),
                        mtime_ns: modified(&meta),
                        entry: None,
                    });
                }
            }
        }
        out.sort_by(|a, b| a.from.cmp(&b.from));
        Ok(out)
    }

    /// Whether the file at `inner` of a folder game goes. What has the name
    /// of a save there is its own data: the saves have their folder.
    fn goes_inside(&mut self, system: Option<&System>, inner: String, name: &str) -> bool {
        if never_travels(name) {
            self.never.licences += 1;
        } else if system.is_some_and(|s| is_aside(&s.id, &inner)) {
            self.never.bios += 1;
        } else {
            return !is_junk_name(name);
        }
        false
    }

    /// The files of a game that is not one folder, from the one of its main
    /// file.
    fn loose(&mut self, w: &Wanted, root: &Path, system: Option<&System>) -> Left<Vec<Source>> {
        let dir = dir_of(&w.rel_path);
        let own: Vec<&String> = (w.files.iter())
            .filter(|(_, role)| matches!(role, FileRole::Rom | FileRole::DiscMember))
            .map(|(rel, _)| rel)
            .collect();
        let mut all: Vec<String> = Vec::new();
        for rel in &own {
            // A playlist that is not listed is of no use: its discs go.
            let hidden = extension(rel) == "m3u"
                && own.len() > 1
                && self.folders.profile.hides(&w.row.system_id, "m3u");
            if !hidden && self.travels(name_of(rel), system) {
                all.push(rel.to_string());
            }
        }
        self.beside(&own, &mut all, root, system)?;
        let mut out = Vec::new();
        for rel in &all {
            let at = match dir {
                "" => Some(rel.as_str()),
                dir => rel.strip_prefix(dir).and_then(|r| r.strip_prefix('/')),
            };
            let at = at.ok_or_else(|| bad(rel))?.to_string();
            let path = inside(root, rel).map_err(|_| bad(rel))?;
            let meta = fs::metadata(path).ok().filter(fs::Metadata::is_file);
            let meta = meta.ok_or(LeftOut::Missing)?;
            out.push(Source {
                from: rel.clone(),
                at,
                size: meta.len(),
                mtime_ns: modified(&meta),
                entry: None,
            });
        }
        // The sheet last, and the playlist after it.
        out.sort_by_cached_key(|s| {
            let ext = extension(&s.at);
            (ext == "m3u", is_sheet(&ext), s.at.clone())
        });
        match out.is_empty() {
            // Only a BIOS or a licence.
            true => Err(LeftOut::Licence),
            false => Ok(out),
        }
    }

    /// Adds to `all` what the files `own` of a game need or have beside
    /// them, whatever the last scan knew.
    fn beside(
        &mut self,
        own: &[&String],
        all: &mut Vec<String>,
        root: &Path,
        system: Option<&System>,
    ) -> Left<()> {
        let mut known: HashSet<String> = own.iter().map(|rel| name_key(rel)).collect();
        let mut todo: Vec<String> = own.iter().map(|rel| rel.to_string()).collect();
        let psx = system.is_some_and(|s| s.id == "psx");
        while let Some(rel) = todo.pop() {
            let path = inside(root, &rel).map_err(|_| bad(&rel))?;
            let ext = extension(&rel);
            let mut found: Vec<(PathBuf, bool)> = Vec::new();
            if is_sheet(&ext) {
                if !path.is_file() {
                    return Err(LeftOut::Missing);
                }
                let lacks = |file| LeftOut::Incomplete { file: Some(file) };
                let needs = match &*ext {
                    "ccd" => {
                        let image = self.sheets.beside(&path, "img").ok_or_else(|| {
                            let name = name_of(&rel);
                            lacks(format!("{}.img", &name[..name.len() - ext.len() - 1]))
                        })?;
                        found.extend(self.sheets.beside(&path, "sub").map(|p| (p, false)));
                        vec![image]
                    }
                    _ => self.sheets.named(&path).map_err(lacks)?,
                };
                found.extend(needs.into_iter().map(|p| (p, true)));
            }
            if psx {
                // What a protected disc needs to start.
                found.extend(self.sheets.beside(&path, "sbi").map(|p| (p, false)));
            }
            for (path, needed) in found {
                let of_root = path.strip_prefix(root).ok().and_then(Path::to_str);
                let of_root = of_root.ok_or_else(|| bad(&path.to_string_lossy()))?;
                let rel = of_root.replace(std::path::MAIN_SEPARATOR, "/");
                if !known.insert(name_key(&rel)) {
                    continue;
                }
                if self.travels(name_of(&rel), system) {
                    all.push(rel.clone());
                    todo.push(rel);
                } else if needed {
                    return Err(LeftOut::Licence);
                }
            }
        }
        Ok(())
    }

    fn format(&self, system: &str, sources: &[Source]) -> Left<Option<Warn>> {
        let files: Vec<&str> = sources.iter().map(|s| s.at.as_str()).collect();
        let profile = &self.folders.profile;
        match shows(profile, self.android, self.q.systems, system, &files) {
            Shows::Yes => Ok(None),
            Shows::NotKnown => Ok(Some(Warn::ShowsNotKnown)),
            Shows::No { ext } | Shows::NotOnAndroid { ext, sure: true } => {
                Err(LeftOut::Hidden { ext })
            }
            Shows::NotOnAndroid { ext, .. } => Ok(Some(Warn::NotOnAndroid { ext })),
        }
    }

    /// Puts the game of an archive that the console does not take in the
    /// place of the archive, if it is clear which one it is. Without any the
    /// archive keeps its own reason to stay.
    fn take_out(&self, sources: &mut [Source], root: &Path, system: Option<&System>) -> Left<bool> {
        let (Some(system), [one]) = (system, &*sources) else {
            return Ok(false);
        };
        let packed = matches!(&*extension(&one.at), "zip" | "7z");
        let taken = || {
            let fits = self.as_it_is(&one.at, Some(system));
            fits.is_ok()
                && !matches!(
                    self.format(&system.id, sources),
                    Err(LeftOut::Hidden { .. })
                )
        };
        if system.arcade || !packed || taken() {
            return Ok(false);
        }
        let path = inside(root, &one.from).map_err(|_| bad(&one.from))?;
        let archive = open_archive(&path, &Limits::default()).map_err(|e| not_opened(&e))?;
        let archive = archive.ok_or(LeftOut::Unreadable)?;
        // A sheet alone starts nothing, and an archive in another is one that
        // the console does not take either.
        let is_game = |ext: &str| {
            !is_sheet(ext)
                && !matches!(ext, "zip" | "7z" | "rar")
                && self.folders.profile.lists(system, ext)
        };
        let Some((entry, size)) = one_game(&*archive, one.size, is_game)? else {
            return Ok(false);
        };
        let one = &mut sources[0];
        one.at = join(dir_of(&one.at), &name_out(name_of(&one.at), &entry.name));
        one.size = size;
        one.entry = Some(entry);
        Ok(true)
    }

    /// Whether the console takes the game inside its archive.
    fn as_it_is(&self, rel: &str, system: Option<&System>) -> Left<()> {
        let own = || system.is_some_and(|s| s.extensions.contains(&extension(rel)));
        let takes =
            |kind| system.is_some_and(|s| s.arcade || self.folders.profile.accepts_as_is(s, kind));
        let goes = match &*extension(rel) {
            "zip" => takes(ContainerKind::Zip),
            "7z" => takes(ContainerKind::SevenZip),
            "rar" => takes(ContainerKind::Rar),
            "tar" | "tgz" | "gz" | "bz2" | "xz" | "zst" | "lz4" | "lzma" => own(),
            _ => true,
        };
        goes.then_some(()).ok_or(LeftOut::NeedsExtracting)
    }
}

/// Whether files of this extension need others beside them.
pub(super) fn is_sheet(ext: &str) -> bool {
    is_list_extension(ext) || ext == "ccd"
}

/// Whether the archive `rel` has nothing that stays, going by its list.
pub(super) fn only_games(root: &Path, rel: &str, system: Option<&System>) -> Left<()> {
    if !matches!(&*extension(rel), "zip" | "7z" | "rar") {
        return Ok(());
    }
    let path = inside(root, rel).map_err(|_| bad(rel))?;
    let Ok(Some(archive)) = open_archive(&path, &Limits::default()) else {
        return Err(LeftOut::Unreadable);
    };
    // The chips of an arcade set are named like the ones of a BIOS.
    let arcade = system.is_some_and(|s| s.arcade);
    let stays = |name: &str| never_travels(name) || (!arcade && is_bios_name(name));
    let has = file_entries(&*archive).any(|e| stays(e.name.file_name()));
    match has {
        true => Err(LeftOut::Licence),
        false => Ok(()),
    }
}

/// What some consoles run or install when they find it at the root.
fn is_obeyed(to: &str) -> bool {
    let first = to.split('/').next().unwrap_or(to).to_lowercase();
    match to.contains('/') {
        true => first == "update",
        false => matches!(&*first, "dmenu.bin" | "appfs.img" | "update"),
    }
}

/// What a folder of the card has: by [`name_key`], the name and whether it is
/// a folder.
type InFolder = HashMap<String, (String, bool)>;

/// The names that are taken on the card, and by the games before.
struct Names<'a> {
    card: &'a Path,
    there: HashMap<String, InFolder>,
    /// Full paths, by [`name_key`]: whether it is a folder.
    claimed: HashMap<String, bool>,
    /// The updates and DLC of the games before, by the same.
    items: HashMap<String, ItemId>,
    slots: HashMap<String, u64>,
    /// Places that count as free.
    freed: Option<&'a HashSet<String>>,
}

impl<'a> Names<'a> {
    fn new(card: &'a Path, freed: Option<&'a HashSet<String>>) -> Names<'a> {
        Names {
            card,
            freed,
            there: HashMap::new(),
            claimed: HashMap::new(),
            items: HashMap::new(),
            slots: HashMap::new(),
        }
    }

    /// The folder `dir` of the card; none is new.
    fn folder(&mut self, dir: &str) -> Left<&InFolder> {
        if !self.there.contains_key(dir) {
            let mut names = InFolder::new();
            match list_dir(self.card, dir) {
                Ok(entries) => {
                    for e in entries.flatten() {
                        let name = e.file_name().to_string_lossy().into_owned();
                        let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
                        let key = name_key(&join(dir, &name));
                        if self.freed.is_some_and(|freed| freed.contains(&key)) {
                            continue;
                        }
                        names.insert(name_key(&name), (name, is_dir));
                    }
                }
                Err(NoWay::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(LeftOut::NameTaken { path: dir.into() }),
            }
            self.there.insert(dir.to_string(), names);
        }
        Ok(&self.there[dir])
    }

    /// What is at `rel`, whatever the case of its names: its own path, and
    /// whether it is a folder.
    fn at(&mut self, rel: &str) -> Option<(String, bool)> {
        let mut at = (String::new(), true);
        for piece in rel.split('/') {
            let (name, is_dir) = self.folder(&at.0).ok()?.get(&name_key(piece))?.clone();
            at = (join(&at.0, &name), is_dir);
        }
        Some(at)
    }

    /// Whether there is a picture at `rel`, in any format, or something that
    /// is in its way. A folder that cannot be read may have one.
    fn has_picture(&mut self, rel: &str) -> bool {
        let dir = dir_of(rel);
        let mut at = String::new();
        for piece in dir.split('/').filter(|p| !p.is_empty()) {
            match self.folder(&at).map(|f| f.get(&name_key(piece)).cloned()) {
                Ok(None) => return false,
                Ok(Some((name, true))) => at = join(&at, &name),
                Ok(Some((_, false))) | Err(_) => return true,
            }
        }
        match self.folder(&at) {
            Ok(there) => alike(name_of(rel)).any(|n| there.contains_key(&n)),
            Err(_) => true,
        }
    }

    /// Takes the places of a game, or none of them. The folders that are
    /// there keep their spelling. It says how many folders are made. The
    /// `tops` are the folders of the system and of the emulators.
    fn claim(
        &mut self,
        files: &mut [PlannedFile],
        new_folder: Option<&str>,
        tops: &[&str],
        fat32: bool,
    ) -> Left<usize> {
        let taken = |path: &str| LeftOut::NameTaken { path: path.into() };
        let in_copy = |path: &str| LeftOut::NameInCopy { path: path.into() };
        let mut own: BTreeMap<String, bool> = BTreeMap::new();
        let mut dirs: Vec<String> = Vec::new();
        for f in files.iter_mut() {
            // The folders above them are the card's own: the root of an
            // Android device is not listed.
            let below = |top: &&str| {
                !top.is_empty() && f.to.strip_prefix(top).is_some_and(|r| r.starts_with('/'))
            };
            let known = (tops.iter().copied().filter(below))
                .max_by_key(|t| t.len())
                .unwrap_or("");
            let mut at = known.to_string();
            if !known.is_empty() {
                match real_dir(self.card, known) {
                    Ok(_) => {}
                    Err(NoWay::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                        let mut dir = known;
                        while !dir.is_empty() && real_dir(self.card, dir).is_err() {
                            if !self.claimed.contains_key(&name_key(dir))
                                && own.insert(name_key(dir), true).is_none()
                            {
                                dirs.push(dir.to_string());
                            }
                            dir = dir_of(dir);
                        }
                    }
                    Err(_) => return Err(taken(known)),
                }
            }
            let rest = f.to[known.len()..].trim_start_matches('/').to_string();
            let mut pieces = rest.split('/').peekable();
            while let Some(piece) = pieces.next() {
                let is_file = pieces.peek().is_none();
                let there = self.folder(&at)?.get(&name_key(piece)).cloned();
                let path = join(&at, there.as_ref().map_or(piece, |(name, _)| name));
                let key = name_key(&path);
                let mine = new_folder.is_some_and(|n| name_key(n) == key);
                let before = self.claimed.get(&key).copied();
                match (there, before, own.get(&key)) {
                    (Some((_, true)), ..) if !is_file && !mine => {}
                    (Some(_), ..) => return Err(taken(&path)),
                    (None, Some(true), _) if !is_file && !mine => {}
                    (None, Some(_), _) => return Err(in_copy(&path)),
                    (None, None, Some(true)) if !is_file => {}
                    (None, None, Some(_)) => return Err(in_copy(&path)),
                    (None, None, None) => {
                        own.insert(key, !is_file);
                        if !is_file {
                            dirs.push(path.clone());
                        }
                    }
                }
                at = path;
            }
            f.to = at;
        }
        if fat32 {
            let mut adds: BTreeMap<&str, u64> = BTreeMap::new();
            for path in files.iter().map(|f| &f.to).chain(&dirs) {
                let slots = fat_name_slots(name_of(path)).max(fat_name_slots(TEMP_NAME));
                *adds.entry(dir_of(path)).or_default() += slots;
            }
            // The root is not a folder of games that fills up, and may not
            // be listed.
            adds.remove("");
            let mut now = Vec::with_capacity(adds.len());
            for (dir, add) in adds {
                let used = match self.slots.get(dir) {
                    Some(used) => *used,
                    None => real_dir(self.card, dir).map_or(2, |p| fat_dir_slots(&p)),
                };
                if used + add > FAT_DIR_SLOTS_MAX {
                    return Err(LeftOut::FolderFull);
                }
                now.push((dir.to_string(), used + add));
            }
            self.slots.extend(now);
        }
        self.claimed.extend(own);
        Ok(dirs.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_console_obeys_are_refused() {
        for to in ["update/a.sfc", "UPDATE/x/a.sfc", "dmenu.bin", "APPFS.IMG"] {
            assert!(is_obeyed(to), "{to}");
        }
        for to in ["roms/update/a.sfc", "updates/a.sfc", "roms/dmenu.bin"] {
            assert!(!is_obeyed(to), "{to}");
        }
    }

    /// A save beside a game stays, and a game that has the extension of one
    /// goes.
    #[test]
    fn a_save_is_told_by_its_name_unless_the_system_has_games_like_it() {
        let systems = SystemDb::builtin();
        for system in systems.all() {
            let is_save = |name: &str| matches!(never(name, Some(system)), Some(Never::Save));
            assert!(is_save("A.srm"), "{}", system.id);
            for ext in &system.extensions {
                for name in [format!("A.{ext}"), format!("A.State.{ext}")] {
                    assert!(!is_save(&name), "{} {name}", system.id);
                }
            }
        }
    }

    /// While it is written, a file has a longer name than its own.
    #[test]
    fn the_name_of_the_file_being_written_needs_room_too() {
        let card = tempfile::tempdir().unwrap();
        let file = |to: &str| PlannedFile {
            root_id: "r".into(),
            from: to.into(),
            to: to.into(),
            size: 1,
            mtime_ns: 0,
            entry: None,
        };
        let left = |slots: u64| {
            let mut names = Names::new(card.path(), None);
            names.slots.insert("roms".into(), FAT_DIR_SLOTS_MAX - slots);
            names.claim(&mut [file("roms/A")], None, &["roms"], true)
        };
        assert!(fat_name_slots("A") < fat_name_slots(TEMP_NAME));
        assert_eq!(left(fat_name_slots("A")), Err(LeftOut::FolderFull));
        assert!(left(fat_name_slots(TEMP_NAME)).is_ok());
    }

    /// An Android card lets nobody list its root.
    #[cfg(unix)]
    #[test]
    fn the_root_is_not_listed_for_the_data_of_an_emulator() {
        use std::os::unix::fs::PermissionsExt;
        let card = tempfile::tempdir().unwrap();
        let data = "Android/data/emulator";
        fs::create_dir_all(card.path().join(data)).unwrap();
        let mode = |m| fs::set_permissions(card.path(), fs::Permissions::from_mode(m)).unwrap();
        mode(0o300);
        let mut files = [PlannedFile {
            root_id: "r".into(),
            from: "ps4/Game/DLC/x".into(),
            to: format!("{data}/dlc/x"),
            size: 1,
            mtime_ns: 0,
            entry: None,
        }];
        let folders =
            Names::new(card.path(), None).claim(&mut files, None, &["roms/ps4", data], true);
        mode(0o700);
        assert_eq!(folders, Ok(1));
        assert_eq!(files[0].to, format!("{data}/dlc/x"));
    }
}
