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
    /// Which emulator it is, or where it wants it, is not known.
    NotKnown,
}

/// An update or a DLC of a game: a file, or a whole folder.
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
    /// `None`: a file of the device that was not read yet may be it.
    pub on_device: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GameParts {
    pub items: Vec<Item>,
    /// It is known which update is the newest.
    pub sure_newest: bool,
}

/// What the user wants on the device, fits it, and is not there.
pub fn missing<'a>(r: &Rules, system: &str, game: &str, parts: &'a GameParts) -> Vec<&'a Item> {
    (parts.items.iter())
        .filter(|i| i.fit == Fit::Goes && i.on_device == Some(false))
        .filter(|i| item_goes(r, system, game, &i.part, &i.rel, i.newest))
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

fn parts_of(id: &str, game: &Game, there: &There, target: &Target) -> GameParts {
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
        [one] => Some(one.rel.as_str()),
        _ if one_is_enough => old_updates(system, &updates).map(|(_, top)| top.rel.as_str()),
        _ => None,
    };
    let newest = |f: &SideFile| f.role != FileRole::Update || top.is_none_or(|t| t == f.rel_path);
    let fits = target.fits(game, &newest);
    let items = (game.children.iter())
        .map(|f| Item {
            part: match f.role {
                FileRole::Update => ChoicePart::Updates,
                _ => ChoicePart::Dlc,
            },
            rel: inside(&game.rel_path, &f.rel_path).to_string(),
            bytes: f.size,
            version: version_of(f),
            newest: newest(f),
            fit: fits.get(&*f.rel_path).copied().unwrap_or(Fit::NotKnown),
            on_device: there.has(id, system, f),
        })
        .collect();
    GameParts {
        items,
        sure_newest: updates.is_empty() || top.is_some(),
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
        "SELECT g.id, g.system_id, g.rel_path, f.rel_path, f.role, f.size, e.evidence_json
         FROM files f JOIN games g ON g.id = f.game_id
         LEFT JOIN file_evidence e ON e.root_id = f.root_id
           AND e.rel_path = f.rel_path AND e.size = f.size AND e.mtime_ns = f.mtime_ns
         WHERE f.role IN ('update', 'dlc') AND g.kind <> 'unknown'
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
    for (id, game) in &mut out {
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
struct There {
    systems: HashMap<String, Vec<OnDevice>>,
    /// Places in `systems`, by size and by title.
    by_size: HashMap<(String, u64), Vec<usize>>,
    by_title: HashMap<(String, String), Vec<usize>>,
    /// The updates and DLC of each game.
    by_game: HashMap<String, Vec<usize>>,
}

impl There {
    fn of(
        conn: &Connection,
        device: &Device,
        library: &HashMap<String, Game>,
    ) -> Result<There, DeviceError> {
        let mut out = There {
            systems: (library.values())
                .map(|g| (g.system.clone(), Vec::new()))
                .collect(),
            by_size: HashMap::new(),
            by_title: HashMap::new(),
            by_game: HashMap::new(),
        };
        let mut query = conn.prepare_cached(
            "SELECT g.system_id, g.game_id, f.rel_path, f.role, f.size, f.evidence_json
             FROM device_files f JOIN device_games g ON g.id = f.device_game_id
             WHERE g.storage_id = ?1 AND g.missing_since IS NULL",
        )?;
        for storage in &device.storages {
            let mut rows = query.query([&storage.id])?;
            while let Some(r) = rows.next()? {
                let Some(files) = out
                    .systems
                    .get_mut(r.get_ref(0)?.as_str().unwrap_or_default())
                else {
                    continue;
                };
                let system: String = r.get(0)?;
                let game: Option<String> = r.get(1)?;
                let (file, read) = side_file(r, 2)?;
                let at = files.len();
                (out.by_size.entry((system.clone(), file.size)).or_default()).push(at);
                if let Some((id, _)) = title(&file) {
                    (out.by_title.entry((system, id.to_string())).or_default()).push(at);
                }
                if let Some(game) = &game {
                    if matches!(file.role, FileRole::Update | FileRole::Dlc) {
                        out.by_game.entry(game.clone()).or_default().push(at);
                    }
                }
                files.push(OnDevice { file, game, read });
            }
        }
        Ok(out)
    }

    /// Whether the device has `item` of `game`, or a newer one of it.
    fn has(&self, game: &str, system: &str, item: &SideFile) -> Option<bool> {
        let files = self.systems.get(system)?;
        let at = |places: Option<&Vec<usize>>| -> Vec<&OnDevice> {
            (places.into_iter().flatten())
                .filter_map(|i| files.get(*i))
                .collect()
        };
        let alike = at(self.by_size.get(&(system.to_string(), item.size)));
        let id = title(item).map(|(id, _)| (system.to_string(), id.to_string()));
        let titled = at(id.and_then(|id| self.by_title.get(&id)));
        let own = at(self.by_game.get(game));
        let name = item_key(name_of(&item.rel_path));
        let named = |d: &&OnDevice| item_key(name_of(&d.file.rel_path)) == name;
        if alike.iter().any(named)
            || (alike.iter().chain(&titled).chain(&own)).any(|d| same_file(item, &d.file))
        {
            return Some(true);
        }
        // Of an update, a later one is enough; one that was cut is none.
        if item.role == FileRole::Update {
            let order = |f: &SideFile| version_order(system, &version_of(f)?);
            let mine = order(item);
            let of_it = |d: &&&OnDevice| match (title(item), title(&d.file)) {
                (Some((a, _)), Some((b, _))) => a == b,
                _ => d.game.as_deref() == Some(game) && d.file.role == FileRole::Update,
            };
            let later = |d: &&OnDevice| {
                says_whole(&d.file) != Some(false) && mine.is_some() && order(&d.file) >= mine
            };
            if (titled.iter().chain(&own)).filter(of_it).any(later) {
                return Some(true);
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
struct Target {
    profile: Profile,
    /// What the user said, by system.
    emulators: HashMap<String, String>,
    /// The emulators whose own folder is known.
    data: Vec<String>,
}

impl Target {
    fn of(db: &LibraryDb, device: &Device) -> Result<Target, DeviceError> {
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
    fn emulator(&self, system: &str) -> Option<EmulatorId> {
        let said = (self.emulators.get(system)).map(|e| EmulatorId::from_id(e));
        said.unwrap_or_else(|| self.profile.emulators.get(system).copied())
            .filter(|e| e.systems().contains(&system))
    }

    /// Of each update and DLC of `game`, by its path in the location.
    fn fits(&self, game: &Game, newest: &dyn Fn(&SideFile) -> bool) -> HashMap<String, Fit> {
        let Some(emulator) = self.emulator(&game.system) else {
            return HashMap::new();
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
        let folder = game.rel_path.rsplit_once('/').map_or("", |(dir, _)| dir);
        let master = MasterGame {
            system: game.system.clone(),
            title: name_of(folder).to_string(),
            ids: GameIds {
                title_id,
                serial,
                game_id,
            },
            base: entry(&game.rel_path, base),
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
        (translate(&master, &to).entries.into_iter())
            .map(|p| (p.from.to_string_lossy().into_owned(), self.fit(&p)))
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
