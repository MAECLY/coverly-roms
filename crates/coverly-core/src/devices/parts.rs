//! What each game of the library lacks on a device (devices spec V14, V22
//! and V24): its updates and DLC, one by one. It reads the database only.

use std::collections::HashMap;

use rusqlite::Connection;
use serde::Serialize;

use super::choice::{item_goes, item_key, ChoicePart, Rules};
use super::compare::{same_file, says_whole, title, SideFile};
use super::detect::device_profiles;
use super::evidence::{Evidence, FileEvidence};
use super::whole::extension;
use super::{is_left_out, Device, DeviceError, PlaceRole};
use crate::addons::valid_game_id;
use crate::catalog::latest::version_in_name;
use crate::dedupe::keeper::version_order;
use crate::library::reclaim::{old_updates, UpdateRow, CUMULATIVE_UPDATES};
use crate::library::snapshot::FileRole;
use crate::library::LibraryDb;
use crate::profiles::Profile;
use crate::systems::SystemDb;
use crate::translate::{
    translate, Destination, EmulatorId, EntryForm, FrontendMode, GameIds, MasterEntry, MasterGame,
    NotSupportedWhy, Placement, TranslateNote, TranslateScope, TranslateTarget,
};

/// Whether the emulator of the device uses an update or DLC (V24).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "why", rename_all = "kebab-case")]
pub enum Fit {
    Goes,
    /// It is installed there, by the user: copying it is of no use.
    InstalledInEmulator,
    /// It has to be extracted first, and Coverly never does.
    ExtractFirst,
    NotSupported(NotSupportedWhy),
    /// Which emulator opens the system there is not known.
    NoEmulator,
    /// A patch, of a game that is in an archive.
    InArchive,
    /// A patch, that the emulator only applies to cartridges.
    NotOnDiscs,
    /// A patch that is for another version of the game.
    OtherRom,
    /// A patch, and there is another one beside the game there.
    OtherThere,
    /// A mod, and the game there is not known to be the one of the library.
    NotSame,
    /// The id of the game, or the folder of its emulator, is not known.
    NotKnown,
}

impl Fit {
    pub fn key(self) -> &'static str {
        match self {
            Fit::Goes => "goes",
            Fit::InstalledInEmulator => "installed-in-emulator",
            Fit::ExtractFirst => "extract-first",
            Fit::NotSupported(_) => "not-supported",
            Fit::NoEmulator => "no-emulator",
            Fit::InArchive => "in-archive",
            Fit::NotOnDiscs => "not-on-discs",
            Fit::OtherRom => "other-rom",
            Fit::OtherThere => "other-there",
            Fit::NotSame => "not-same",
            Fit::NotKnown => "not-known",
        }
    }
}

/// An update, a DLC or a mod of a game: a file, or a whole folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    pub part: ChoicePart,
    /// Its path inside the game: the same in any location.
    pub rel: String,
    pub bytes: u64,
    pub version: Option<String>,
    /// The update to take when only the newest goes. When nobody can tell
    /// which one that is, all of them are.
    pub newest: bool,
    pub fit: Fit,
    /// `None`: a file of the device that was not read yet may be it, or has
    /// its version written in another way.
    pub on_device: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GameParts {
    pub items: Vec<Item>,
    /// It is known which update is the newest.
    pub sure_newest: bool,
    /// Updates or DLC without their game. They go when they are picked by
    /// hand, whatever the rules say of the parts of a game.
    pub alone: bool,
}

/// What the user wants on the device, fits it, and is not there.
pub fn missing<'a>(r: &Rules, system: &str, game: &str, parts: &'a GameParts) -> Vec<&'a Item> {
    (parts.items.iter())
        .filter(|i| i.fit == Fit::Goes && i.on_device == Some(false))
        .filter(|i| item_goes(r, system, game, &i.part, &i.rel, i.newest))
        .collect()
}

/// What the user wants on the device, is not there, and does not fit it:
/// it stays in the library.
pub fn stays<'a>(r: &Rules, system: &str, game: &str, parts: &'a GameParts) -> Vec<&'a Item> {
    (parts.items.iter())
        .filter(|i| i.fit != Fit::Goes && i.on_device != Some(true))
        .filter(|i| parts.alone || item_goes(r, system, game, &i.part, &i.rel, i.newest))
        .collect()
}

/// What goes with the game when it is not there. Its update may be, of a
/// game that was removed.
pub(super) fn going_with<'a>(
    r: &Rules,
    system: &str,
    game: &str,
    parts: &'a GameParts,
) -> Vec<&'a Item> {
    (parts.items.iter())
        .filter(|i| i.fit == Fit::Goes && i.on_device != Some(true))
        .filter(|i| parts.alone || item_goes(r, system, game, &i.part, &i.rel, i.newest))
        .collect()
}

/// The single answers about what is no longer in the library.
pub fn left_library(r: &Rules, game: &str, parts: Option<&GameParts>) -> Vec<(String, bool)> {
    let there: Vec<String> = (parts.iter().flat_map(|p| &p.items))
        .map(|i| item_key(&i.rel))
        .collect();
    let mut left: Vec<(String, bool)> = (r.items_of(game))
        .filter(|(item, _)| !there.contains(&item_key(item)))
        .map(|(item, take)| (item.to_string(), take))
        .collect();
    left.sort();
    left
}

struct Game {
    alone: bool,
    system: String,
    rel_path: String,
    base: Option<SideFile>,
    children: Vec<SideFile>,
}

/// The updates and DLC of `games`, or of all of them, for `device`. A game
/// that has none is not in the answer.
pub fn game_parts(
    db: &LibraryDb,
    device: &Device,
    games: Option<&[String]>,
) -> Result<HashMap<String, GameParts>, DeviceError> {
    let conn = db.conn();
    let library = with_children(conn, games)?;
    if library.is_empty() {
        return Ok(HashMap::new());
    }
    let there = There::of(conn, device, &library)?;
    let target = Target::of(db, device)?;
    Ok((library.iter())
        .map(|(id, game)| (id.clone(), parts_of(id, game, &there, &target)))
        .collect())
}

/// Which update or DLC goes to a place.
#[derive(Clone, Debug)]
pub(super) struct ItemId {
    role: FileRole,
    size: u64,
    /// Its id and version, if it was read.
    title: Option<(String, Option<String>)>,
}

impl ItemId {
    /// Of two with the same place, and so the same name: whether they are
    /// one file. [`There::has`] takes the same for it.
    pub fn is(&self, other: &ItemId) -> bool {
        let differ = |(a, b): (&_, &_)| a != b;
        self.role == other.role
            && self.size == other.size
            && !self
                .title
                .as_ref()
                .zip(other.title.as_ref())
                .is_some_and(differ)
    }
}

/// A place on the device, and what goes there.
pub(super) struct Placed {
    pub to: Destination,
    pub id: ItemId,
}

/// Where each update and DLC of the games goes, by its path inside the game.
/// One that is not there stays in the library.
pub(super) fn placements(
    db: &LibraryDb,
    device: &Device,
    systems: &SystemDb,
) -> Result<HashMap<String, HashMap<String, Placed>>, DeviceError> {
    let target = Target::of(db, device)?;
    let mut out: HashMap<String, HashMap<String, Placed>> = HashMap::new();
    for (id, game) in with_children(db.conn(), None)? {
        let (top, _) = top_update(&game);
        let name = title_of(&game.rel_path, &game.system, systems);
        let laid = target.lay(&game, name, &|f| is_newest(f, top.as_deref()));
        let places = (game.children.iter().zip(laid))
            .filter_map(|(f, p)| {
                let p = p.filter(|p| target.fit(p) == Fit::Goes)?;
                let id = ItemId {
                    role: f.role,
                    size: f.size,
                    title: title(f).map(|(id, _)| (id.to_string(), version_of(f))),
                };
                let rel = inside(&game.rel_path, &f.rel_path).to_string();
                Some((rel, Placed { to: p.to, id }))
            })
            .collect();
        out.insert(id, places);
    }
    Ok(out)
}

/// The name of a game: of its folder, or of its file when it is loose in
/// the folder of its system.
pub(super) fn title_of<'a>(rel_path: &'a str, system: &str, systems: &SystemDb) -> &'a str {
    let folder = (rel_path.rsplit_once('/').map(|(dir, _)| name_of(dir)))
        .filter(|dir| systems.resolve_folder(dir).is_none_or(|s| s.id != system));
    folder.unwrap_or_else(|| {
        let name = name_of(rel_path);
        name.rsplit_once('.').map_or(name, |(stem, _)| stem)
    })
}

/// The path of the update to take when only the newest goes, and whether it
/// is known which one is.
fn top_update(game: &Game) -> (Option<String>, bool) {
    let system = &*game.system;
    let updates: Vec<UpdateRow> = (game.children.iter())
        .filter(|f| f.role == FileRole::Update)
        .map(|f| UpdateRow {
            rel: f.rel_path.clone(),
            size: f.size,
            linked: false,
        })
        .collect();
    // On the other systems an update may need the one before it, but for the
    // PlayStation 4, whose emulator reads a single one.
    let one_is_enough = CUMULATIVE_UPDATES.contains(&system) || system == "ps4";
    let top = match updates.as_slice() {
        [] => None,
        [one] => Some(one.rel.clone()),
        _ if one_is_enough => old_updates(system, &updates).map(|(_, top)| top.rel.clone()),
        _ => None,
    };
    let sure = updates.is_empty() || top.is_some();
    (top, sure)
}

fn is_newest(f: &SideFile, top: Option<&str>) -> bool {
    f.role != FileRole::Update || top.is_none_or(|t| t == f.rel_path)
}

fn parts_of(id: &str, game: &Game, there: &There, target: &Target) -> GameParts {
    let system = &*game.system;
    let (top, sure_newest) = top_update(game);
    let newest = |f: &SideFile| is_newest(f, top.as_deref());
    let fits = target.fits(game, &newest);
    let items = (game.children.iter().zip(fits))
        .map(|(f, fit)| Item {
            part: match f.role {
                FileRole::Update => ChoicePart::Updates,
                _ => ChoicePart::Dlc,
            },
            rel: inside(&game.rel_path, &f.rel_path).to_string(),
            bytes: f.size,
            version: version_of(f),
            newest: newest(f),
            fit,
            on_device: there.has(id, system, f),
        })
        .collect();
    GameParts {
        items,
        sure_newest,
        alone: game.alone,
    }
}

/// The path of a file of a game from the game's own folder.
fn inside<'a>(game: &str, file: &'a str) -> &'a str {
    let below = |dir: &str| file.strip_prefix(dir)?.strip_prefix('/');
    let parent = game.rsplit_once('/').map(|(dir, _)| dir);
    (below(game).or_else(|| below(parent?))).unwrap_or(file)
}

fn name_of(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn version_of(f: &SideFile) -> Option<String> {
    let name = name_of(&f.rel_path);
    let stem = match extension(name) {
        ext if ext.is_empty() => name,
        ext => &name[..name.len() - ext.len() - 1],
    };
    let said = title(f).and_then(|(_, version)| version.map(str::to_string));
    said.or_else(|| version_in_name(stem))
}

/// A row of `rel_path, role, size, evidence_json` from `first`, and whether
/// the file was read.
fn side_file(r: &rusqlite::Row, first: usize) -> rusqlite::Result<(SideFile, bool)> {
    let known: Option<FileEvidence> =
        (r.get::<_, Option<String>>(first + 3)?).and_then(|e| serde_json::from_str(&e).ok());
    let read = known.as_ref().is_some_and(FileEvidence::is_read);
    let file = SideFile {
        rel_path: r.get(first)?,
        role: FileRole::parse(&r.get::<_, String>(first + 1)?),
        size: u64::try_from(r.get::<_, i64>(first + 2)?).unwrap_or(0),
        evidence: known.map_or_else(Vec::new, |e| e.items),
    };
    Ok((file, read))
}

/// The games with updates or DLC of their own.
fn with_children(
    conn: &Connection,
    games: Option<&[String]>,
) -> Result<HashMap<String, Game>, DeviceError> {
    let mut out: HashMap<String, Game> = HashMap::new();
    let mut query = conn.prepare_cached(
        "SELECT g.id, g.system_id, g.rel_path, f.rel_path, f.role, f.size, e.evidence_json,
                g.kind = 'unknown'
         FROM files f JOIN games g ON g.id = f.game_id
         LEFT JOIN file_evidence e ON e.root_id = f.root_id
           AND e.rel_path = f.rel_path AND e.size = f.size AND e.mtime_ns = f.mtime_ns
         WHERE f.role IN ('update', 'dlc')
           AND f.missing_since IS NULL AND g.missing_since IS NULL
         ORDER BY f.rel_path",
    )?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let wanted = games.is_none_or(|games| games.contains(&id));
        if !wanted || is_left_out(r.get_ref(3)?.as_str().unwrap_or_default()) {
            continue;
        }
        let game = match out.entry(id) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(Game {
                alone: r.get(7)?,
                system: r.get(1)?,
                rel_path: r.get(2)?,
                base: None,
                children: Vec::new(),
            }),
        };
        game.children.push(side_file(r, 3)?.0);
    }
    let mut query = conn.prepare_cached(
        "SELECT f.rel_path, f.role, f.size, e.evidence_json
         FROM files f JOIN file_evidence e ON e.root_id = f.root_id
           AND e.rel_path = f.rel_path AND e.size = f.size AND e.mtime_ns = f.mtime_ns
         WHERE f.game_id = ?1 AND f.role NOT IN ('update', 'dlc') AND f.missing_since IS NULL
         ORDER BY f.rel_path",
    )?;
    // Only this emulator wants the id of the game to place what goes with it.
    for (id, game) in out.iter_mut().filter(|(_, g)| g.system == "ps4") {
        let mut rows = query.query([id])?;
        while let Some(r) = rows.next()? {
            let (file, _) = side_file(r, 0)?;
            let says = |e: &Evidence| matches!(e, Evidence::Title { .. } | Evidence::Serial { .. });
            if file.evidence.iter().any(says) {
                game.base = Some(file);
                break;
            }
        }
    }
    Ok(out)
}

struct OnDevice {
    file: SideFile,
    /// The game of the library it goes with.
    game: Option<String>,
    read: bool,
}

/// What the device has of the systems with something to look for.
struct There(HashMap<String, OfSystem>);

#[derive(Default)]
struct OfSystem {
    files: Vec<OnDevice>,
    /// Places in `files`.
    by_size: HashMap<u64, Vec<usize>>,
    by_title: HashMap<String, Vec<usize>>,
    /// The updates and DLC of each game.
    by_game: HashMap<String, Vec<usize>>,
}

impl There {
    fn of(
        conn: &Connection,
        device: &Device,
        library: &HashMap<String, Game>,
    ) -> Result<There, DeviceError> {
        let mut out: HashMap<String, OfSystem> = HashMap::new();
        for g in library.values() {
            if !out.contains_key(&g.system) {
                out.insert(g.system.clone(), OfSystem::default());
            }
        }
        let mut query = conn.prepare_cached(
            "SELECT g.system_id, g.game_id, f.rel_path, f.role, f.size, f.evidence_json
             FROM device_files f JOIN device_games g ON g.id = f.device_game_id
             WHERE g.storage_id = ?1 AND g.missing_since IS NULL",
        )?;
        for storage in &device.storages {
            let mut rows = query.query([&storage.id])?;
            while let Some(r) = rows.next()? {
                let system = r.get_ref(0)?.as_str().unwrap_or_default();
                let Some(of) = out.get_mut(system) else {
                    continue;
                };
                let game: Option<String> = r.get(1)?;
                let (file, read) = side_file(r, 2)?;
                let at = of.files.len();
                of.by_size.entry(file.size).or_default().push(at);
                if let Some((id, _)) = title(&file) {
                    of.by_title.entry(id.to_string()).or_default().push(at);
                }
                if let Some(game) = &game {
                    if matches!(file.role, FileRole::Update | FileRole::Dlc) {
                        of.by_game.entry(game.clone()).or_default().push(at);
                    }
                }
                of.files.push(OnDevice { file, game, read });
            }
        }
        Ok(There(out))
    }

    /// Whether the device has `item` of `game`, or a newer one of it.
    fn has(&self, game: &str, system: &str, item: &SideFile) -> Option<bool> {
        let of = self.0.get(system)?;
        let at = |places: Option<&Vec<usize>>| -> Vec<&OnDevice> {
            (places.into_iter().flatten())
                .filter_map(|i| of.files.get(*i))
                .collect()
        };
        let alike = at(of.by_size.get(&item.size));
        let titled = at(title(item).and_then(|(id, _)| of.by_title.get(id)));
        let own = at(of.by_game.get(game));
        let named = |d: &&OnDevice| {
            item_key(name_of(&d.file.rel_path)) == item_key(name_of(&item.rel_path))
        };
        if alike.iter().any(named)
            || (alike.iter().chain(&titled).chain(&own)).any(|d| same_file(item, &d.file))
        {
            return Some(true);
        }
        // Of an update, a later one is enough; one that was cut is none.
        if item.role == FileRole::Update {
            let order = |f: &SideFile| version_order(system, &version_of(f)?);
            let mine = order(item);
            // `v1.2.0` and `v65536` are not numbers of one count.
            let dotted = |f: &SideFile| version_of(f).map(|v| v.contains('.'));
            let other_count = |d: &&OnDevice| {
                says_whole(&d.file) != Some(false)
                    && (dotted(item).zip(dotted(&d.file))).is_some_and(|(a, b)| a != b)
            };
            let of_it = |d: &&&OnDevice| match (title(item), title(&d.file)) {
                (Some((a, _)), Some((b, _))) => a == b,
                _ => d.game.as_deref() == Some(game) && d.file.role == FileRole::Update,
            };
            let later = |d: &&OnDevice| {
                says_whole(&d.file) != Some(false)
                    && !other_count(d)
                    && mine.is_some()
                    && order(&d.file) >= mine
            };
            let known = || titled.iter().chain(&own).filter(of_it);
            if known().any(later) {
                return Some(true);
            }
            if known().any(other_count) {
                return None;
            }
        }
        let may_be = |d: &&OnDevice| !d.read && !is_left_out(&d.file.rel_path);
        let same_role = |d: &&&OnDevice| d.file.role == item.role;
        let waits = alike.iter().any(may_be) || own.iter().filter(same_role).any(may_be);
        match waits {
            true => None,
            false => Some(false),
        }
    }
}

/// How the device wants what it is given.
pub(super) struct Target {
    profile: Profile,
    /// What the user said, by system.
    emulators: HashMap<String, String>,
    /// The emulators whose own folder is known.
    data: Vec<String>,
}

impl Target {
    pub fn of(db: &LibraryDb, device: &Device) -> Result<Target, DeviceError> {
        let profile = (device_profiles().into_iter())
            .map(|p| p.profile)
            .find(|p| p.id == device.profile_id)
            .ok_or(DeviceError::BadProfile)?;
        let mut data = Vec::new();
        for storage in &device.storages {
            let places = db.device_places(&storage.id)?.into_iter();
            data.extend((places.filter(|p| p.role == PlaceRole::EmulatorData)).map(|p| p.emulator));
        }
        Ok(Target {
            profile,
            emulators: (db.device_systems(&device.id)?.into_iter())
                .filter_map(|s| Some((s.system_id, s.emulator?)))
                .collect(),
            data,
        })
    }

    /// The one the user said, or the one the frontend uses.
    pub fn emulator(&self, system: &str) -> Option<EmulatorId> {
        let said = (self.emulators.get(system)).map(|e| EmulatorId::from_id(e));
        said.unwrap_or_else(|| self.profile.emulators.get(system).copied())
            .filter(|e| e.systems().contains(&system))
    }

    /// Of each update and DLC of `game`, in their order.
    fn fits(&self, game: &Game, newest: &dyn Fn(&SideFile) -> bool) -> Vec<Fit> {
        if self.emulator(&game.system).is_none() {
            return vec![Fit::NoEmulator; game.children.len()];
        }
        let folder = game.rel_path.rsplit_once('/').map_or("", |(dir, _)| dir);
        (self.lay(game, name_of(folder), newest).iter())
            .map(|p| p.as_ref().map_or(Fit::NotKnown, |p| self.fit(p)))
            .collect()
    }

    /// Where each of them goes. `title_dir`: the name of the folder of the game.
    fn lay(
        &self,
        game: &Game,
        title_dir: &str,
        newest: &dyn Fn(&SideFile) -> bool,
    ) -> Vec<Option<Placement>> {
        let Some(emulator) = self.emulator(&game.system) else {
            return vec![None; game.children.len()];
        };
        let entry = |rel: &str, f: Option<&SideFile>| {
            // Of a folder of a console there is only its name.
            let ext = extension(rel);
            let is_dir = ext.is_empty() || ext.chars().all(|c| c.is_ascii_digit());
            MasterEntry {
                path: rel.into(),
                is_dir,
                form: match &*ext {
                    _ if is_dir => EntryForm::Extracted,
                    "pkg" | "cia" | "nsp" | "nsz" | "wua" | "vpk" => EntryForm::Package,
                    _ => EntryForm::Image,
                },
                title_id: f.and_then(title).map(|(id, _)| id.to_string()),
                version: f.and_then(version_of),
                newest: f.is_some_and(newest),
            }
        };
        let base = game.base.as_ref();
        let title_id = base.and_then(title).map(|(id, _)| id.to_string());
        let serial = (base.into_iter().flat_map(|b| &b.evidence)).find_map(|e| match e {
            Evidence::Serial { id, .. } => Some(id.clone()),
            _ => None,
        });
        let game_id = (title_id.iter().chain(&serial))
            .find_map(|s| valid_game_id(&s.replace(['-', '_', '.'], "")));
        let all = |role: FileRole| {
            (game.children.iter().filter(|f| f.role == role))
                .map(|f| entry(&f.rel_path, Some(f)))
                .collect::<Vec<_>>()
        };
        let master = MasterGame {
            system: game.system.clone(),
            title: title_dir.to_string(),
            ids: GameIds {
                title_id,
                serial,
                game_id,
            },
            // Without its game, the file is not the game.
            base: entry(if game.alone { "" } else { &game.rel_path }, base),
            updates: all(FileRole::Update),
            dlc: all(FileRole::Dlc),
            mods: Vec::new(),
            cheats: Vec::new(),
            taken_in_emulator: Vec::new(),
        };
        let to = TranslateTarget {
            emulator: Some(emulator),
            frontend: FrontendMode::Plain,
            game_folders: self.profile.game_folders,
            scope: TranslateScope::Full,
        };
        let placed = translate(&master, &to).entries;
        (game.children.iter())
            .map(|f| {
                let of = (placed.iter()).find(|p| p.from.as_os_str() == f.rel_path.as_str());
                of.cloned()
            })
            .collect()
    }

    fn fit(&self, p: &Placement) -> Fit {
        match (&p.to, &p.note) {
            (_, Some(TranslateNote::InstallInEmulator { .. })) => Fit::InstalledInEmulator,
            (_, Some(TranslateNote::ExtractFirst)) => Fit::ExtractFirst,
            (_, Some(TranslateNote::NotSupported { why, .. })) => Fit::NotSupported(*why),
            (Destination::System(_), _) => Fit::Goes,
            (Destination::EmulatorData { emulator, .. }, _)
                if self.data.iter().any(|e| e == emulator.id()) =>
            {
                Fit::Goes
            }
            _ => Fit::NotKnown,
        }
    }
}
