//! The mods of a game that a device reads from beside it (devices spec V24,
//! §19 B3): a translation patch, or a set of MSU-1 music. They are looked for
//! in the `Mods/` of the game each time, as the database only counts them,
//! and each goes only when it is ticked.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rusqlite::OptionalExtension;

use super::choice::{item_key, load_rules, ChoicePart};
use super::listing::join;
use super::parts::{Fit, GameParts, Item, Target};
use super::whole::extension;
use super::{inside, real_file, Device, DeviceError, NoWay};
use crate::addons::mods::msu1_sets;
use crate::addons::patch::{ips_chain_index, read_patch};
use crate::addons::{AddonFormat, AddonKey};
use crate::consoles::never_travels;
use crate::game_folder::FixedFolder;
use crate::library::LibraryDb;
use crate::organize::addons::{is_msu1_piece, is_patch_name, sniff_dir, DirAddon};
use crate::systems::SystemDb;
use crate::translate::{
    translate, Destination, EmulatorId, EntryForm, FrontendMode, GameIds, MasterAddon, MasterEntry,
    MasterGame, TranslateNote, TranslateScope, TranslateTarget,
};
use crate::volumes::VolumeResolver;
use crate::write::{is_junk_name, name_key};

/// The images that RetroArch gives to its cores as they are, without a patch.
const DISCS: [&str; 17] = [
    "cue", "chd", "iso", "m3u", "pbp", "ccd", "img", "mds", "mdf", "cdi", "gdi", "rvz", "gcm",
    "wbfs", "cso", "nrg", "toc",
];
/// What a patch beside a game may be called.
pub(super) const PATCHES: [&str; 5] = ["ips", "bps", "ups", "xdelta", "ppf"];

/// Whether `item`, from the folder of its game, is a mod of it.
pub(super) fn is_mod(item: &str) -> bool {
    let first = item.split_once('/').map(|(first, _)| first);
    first.and_then(FixedFolder::from_dir_name) == Some(FixedFolder::Mods)
}

/// Whether two mods cannot be there at once: there is one name for a patch,
/// and one for the music.
pub(super) fn excludes(a: &str, b: &str) -> bool {
    let is_set = |rel: &str| extension(rel) == "msu";
    is_mod(a) && is_mod(b) && is_set(a) == is_set(b)
}

/// The mod whose file is `from` in the library: what the record of a copy
/// calls it.
pub(super) fn is_mod_file(from: &str) -> bool {
    let (dir, name) = from.rsplit_once('/').unwrap_or(("", from));
    let in_mods = |d: &str| FixedFolder::from_dir_name(d) == Some(FixedFolder::Mods);
    (is_patch_name(name) || is_msu1_piece(name)) && dir.split('/').any(in_mods)
}

/// A mod of a game, as it is in its folder.
pub(super) struct Found {
    /// Of its first file, or of the folder that it is.
    pub rel: String,
    /// The names of its files, in the folder of the first one.
    names: Vec<String>,
    bytes: u64,
    is_dir: bool,
    format: AddonFormat,
    key: AddonKey,
}

impl Found {
    pub fn is_patch(&self) -> bool {
        !self.is_dir && self.format != AddonFormat::Msu1
    }

    fn files(&self) -> impl Iterator<Item = String> + '_ {
        let dir = self.rel.rsplit_once('/').map_or("", |(dir, _)| dir);
        self.names.iter().map(move |name| join(dir, name))
    }

    /// Where each of its files goes when its game is `base` there: from the
    /// folder of the game here, and in the folder of the game there.
    pub fn places(
        &self,
        emulator: Option<EmulatorId>,
        system: &str,
        base: &str,
    ) -> Result<Vec<(String, String)>, Fit> {
        let emulator = emulator.ok_or(Fit::NoEmulator)?;
        let ext = extension(base);
        if matches!(&*ext, "zip" | "7z" | "rar") && !self.is_dir {
            return Err(Fit::InArchive);
        }
        if emulator == EmulatorId::RetroArch && DISCS.contains(&&*ext) && !self.is_dir {
            return Err(Fit::NotOnDiscs);
        }
        if ext == "m3u" {
            // DuckStation looks for the name of the disc, not of the list.
            return Err(Fit::NotKnown);
        }
        let addon = |rel: String| MasterAddon {
            path: PathBuf::from(rel),
            is_dir: self.is_dir,
            kind: self.format.kind(),
            format: self.format,
            key: self.key.clone(),
            header: None,
        };
        let game = MasterGame {
            system: system.into(),
            title: String::new(),
            ids: GameIds::default(),
            base: MasterEntry {
                path: base.into(),
                is_dir: false,
                form: EntryForm::File,
                title_id: None,
                version: None,
                newest: false,
            },
            updates: Vec::new(),
            dlc: Vec::new(),
            mods: self.files().map(addon).collect(),
            cheats: Vec::new(),
            taken_in_emulator: Vec::new(),
        };
        let to = TranslateTarget {
            emulator: Some(emulator),
            frontend: FrontendMode::Plain,
            game_folders: false,
            scope: TranslateScope::Full,
        };
        let placed = translate(&game, &to).entries;
        (self.files())
            .map(|from| {
                let place = placed.iter().find(|p| p.from.as_os_str() == from.as_str());
                match place.map(|p| (&p.to, &p.note)) {
                    Some((Destination::System(to), _)) => {
                        let to = to.to_str().ok_or(Fit::NotKnown)?;
                        Ok((from, to.to_string()))
                    }
                    Some((_, Some(TranslateNote::NotSupported { why, .. }))) => {
                        Err(Fit::NotSupported(*why))
                    }
                    _ => Err(Fit::NotKnown),
                }
            })
            .collect()
    }
}

/// The folder of the game `rel_path`, from its location: the one it is, or
/// the one it has to itself.
fn folder_of<'a>(rel_path: &'a str, is_dir: bool, system: &str) -> Option<&'a str> {
    if is_dir {
        return Some(rel_path);
    }
    let (dir, _) = rel_path.rsplit_once('/')?;
    static SYSTEMS: OnceLock<SystemDb> = OnceLock::new();
    let systems = SYSTEMS.get_or_init(SystemDb::builtin);
    // Loose in the folder of its system, there is none.
    let own = dir.rsplit('/').next().unwrap_or(dir);
    let of_system = systems.resolve_folder(own).is_some_and(|s| s.id == system);
    (!of_system).then_some(dir)
}

/// The names of the files and of the folders of `dir` that may be looked at.
fn names_in(dir: &Path) -> Option<(Vec<String>, Vec<String>)> {
    let (mut files, mut dirs) = (Vec::new(), Vec::new());
    for entry in fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
            continue;
        };
        if never_travels(&name) || is_junk_name(&name) {
            continue;
        }
        if kind.is_dir() {
            dirs.push(name);
        } else if kind.is_file() {
            files.push(name);
        }
    }
    files.sort();
    dirs.sort();
    Some((files, dirs))
}

/// The mods in the folder `folder` of a game, in the location at `root`.
pub(super) fn mods_in(root: &Path, folder: &str) -> Vec<Found> {
    let mut out = Vec::new();
    let Ok(own) = inside(root, folder) else {
        return out;
    };
    let mods = fs::read_dir(&own).ok().and_then(|entries| {
        (entries.flatten())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .find(|n| FixedFolder::from_dir_name(n) == Some(FixedFolder::Mods))
    });
    let Some(mods) = mods else { return out };
    let Some((files, dirs)) = names_in(&own.join(&mods)) else {
        return out;
    };
    of_folder(&own, &mods, files, &mut out);
    for dir in dirs {
        let rel = join(&mods, &dir);
        match sniff_dir(&own.join(&rel)) {
            DirAddon::Mod { format, key, .. } => out.push(Found {
                rel,
                names: vec![dir],
                bytes: 0,
                is_dir: true,
                format,
                key,
            }),
            // It has a key inside: nothing of it is offered.
            DirAddon::HoldsKeys => {}
            // A patch or a set in a folder of its own.
            DirAddon::No => {
                if let Some((files, _)) = names_in(&own.join(&rel)) {
                    of_folder(&own, &rel, files, &mut out);
                }
            }
        }
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    out
}

/// The mods among the `names` of the files of `dir`.
fn of_folder(own: &Path, dir: &str, names: Vec<String>, out: &mut Vec<Found>) {
    let size = |name: &str| fs::metadata(own.join(dir).join(name)).map_or(0, |m| m.len());
    let pieces: Vec<String> = names.iter().filter(|n| is_msu1_piece(n)).cloned().collect();
    for set in msu1_sets(&pieces).0 {
        out.push(Found {
            rel: join(dir, &set.files[0]),
            bytes: set.files.iter().map(|n| size(n)).sum(),
            names: set.files,
            is_dir: false,
            format: AddonFormat::Msu1,
            key: AddonKey::None,
        });
    }
    let of_chain = |name: &str| {
        let (stem, _) = name.rsplit_once('.')?;
        Some((stem.to_string(), ips_chain_index(name)?))
    };
    let chained: HashMap<(String, u8), &String> = (names.iter())
        .filter_map(|n| Some((of_chain(n)?, n)))
        .collect();
    for name in names.iter().filter(|n| is_patch_name(n)) {
        let Ok(Some((format, key))) = read_patch(&own.join(dir).join(name)) else {
            continue;
        };
        let mut files = vec![name.clone()];
        match of_chain(name).filter(|_| format == AddonFormat::Ips) {
            Some((stem, 0)) => {
                let next = (1..=9).map_while(|i| chained.get(&(stem.clone(), i)));
                files.extend(next.map(|n| n.to_string()));
            }
            // It goes with the first one of its chain.
            Some((stem, i)) if (0..i).all(|i| chained.contains_key(&(stem.clone(), i))) => {
                continue;
            }
            _ => {}
        }
        out.push(Found {
            rel: join(dir, name),
            bytes: files.iter().map(|n| size(n)).sum(),
            names: files,
            is_dir: false,
            format,
            key,
        });
    }
}

/// A game of the library, to look for its mods.
struct Game {
    system: String,
    root_id: String,
    rel_path: String,
    is_dir: bool,
    size: Option<u64>,
}

fn game(db: &LibraryDb, id: &str) -> Result<Option<Game>, DeviceError> {
    let found = (db.conn())
        .prepare_cached(
            "SELECT g.system_id, g.root_id, g.rel_path, f.size FROM games g
             LEFT JOIN files f ON f.root_id = g.root_id AND f.rel_path = g.rel_path
               AND f.missing_since IS NULL
             WHERE g.id = ?1 AND g.missing_since IS NULL AND g.kind <> 'unknown'",
        )?
        .query_row([id], |r| {
            let size: Option<i64> = r.get(3)?;
            Ok(Game {
                system: r.get(0)?,
                root_id: r.get(1)?,
                rel_path: r.get(2)?,
                is_dir: size.is_none(),
                size: size.and_then(|s| u64::try_from(s).ok()),
            })
        })
        .optional()?;
    Ok(found)
}

/// The mod `rel` of the game at `rel_path`, as it is now, and the folder of
/// the game.
pub(super) fn find(
    root: &Path,
    rel_path: &str,
    system: &str,
    rel: &str,
) -> Option<(Found, String)> {
    let folder = folder_of(rel_path, false, system)?;
    let found = mods_in(root, folder).into_iter().find(|m| m.rel == rel)?;
    Some((found, folder.to_string()))
}

/// The mods of some games.
#[derive(Default)]
pub(super) struct Mods {
    items: HashMap<String, Vec<Item>>,
    /// The games that have some in a location that is not connected.
    pub away: HashSet<String>,
}

impl Mods {
    /// `root`: where a location is, if it is connected.
    pub fn of<'a>(
        db: &LibraryDb,
        device: &Device,
        games: impl IntoIterator<Item = &'a str>,
        root: impl Fn(&str) -> Option<PathBuf>,
    ) -> Result<Mods, DeviceError> {
        let mut out = Mods::default();
        let mut known = None;
        for id in games {
            let Some(game) = game(db, id)? else { continue };
            let Some(root) = root(&game.root_id) else {
                let mut counted = (db.conn()).prepare_cached(
                    "SELECT 1 FROM game_parts WHERE game_id = ?1 AND part = 'mods' AND files > 0",
                )?;
                if counted.exists([id])? {
                    out.away.insert(id.into());
                }
                continue;
            };
            let Some(folder) = folder_of(&game.rel_path, game.is_dir, &game.system) else {
                continue;
            };
            let found = mods_in(&root, folder);
            if found.is_empty() {
                continue;
            }
            let known = match &known {
                Some(known) => known,
                None => known.insert((Target::of(db, device)?, left_there(db, device)?)),
            };
            let items = items(db, device, id, &game, found, known, &root.join(folder))?;
            out.items.insert(id.into(), items);
        }
        Ok(out)
    }

    /// Puts them with the rest of what goes with each game.
    pub fn join(self, parts: &mut HashMap<String, GameParts>) {
        for (id, items) in self.items {
            (parts.entry(id))
                .or_insert_with(|| GameParts {
                    items: Vec::new(),
                    sure_newest: true,
                    alone: false,
                })
                .items
                .extend(items);
        }
    }
}

/// The size and the CRC-32 of the mods that Coverly left, by storage and by
/// [`name_key`]: a card may list an accent in another way than it was written.
type LeftThere = HashMap<(String, String), (u64, String)>;

fn left_there(db: &LibraryDb, device: &Device) -> Result<LeftThere, DeviceError> {
    let mut query = (db.conn()).prepare_cached(
        "SELECT l.storage_id, l.rel_path, l.size, l.crc32 FROM device_left l
           JOIN device_storages s ON s.id = l.storage_id
         WHERE s.device_id = ?1 AND l.part = 'mod'",
    )?;
    let rows = query.query_map([&device.id], |r| {
        let at = (r.get(0)?, name_key(&r.get::<_, String>(1)?));
        Ok((at, (r.get::<_, i64>(2)?.unsigned_abs(), r.get(3)?)))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn items(
    db: &LibraryDb,
    device: &Device,
    id: &str,
    game: &Game,
    found: Vec<Found>,
    (target, left): &(Target, LeftThere),
    folder: &Path,
) -> Result<Vec<Item>, DeviceError> {
    let there: Option<(String, String)> = (db.conn())
        .prepare_cached(
            "SELECT g.storage_id, g.rel_path FROM device_games g
               JOIN device_storages s ON s.id = g.storage_id
             WHERE s.device_id = ?1 AND g.game_id = ?2 AND g.missing_since IS NULL
             ORDER BY g.rel_path",
        )?
        .query_row([&device.id, id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let base = there.as_ref().map_or(&game.rel_path, |(_, rel)| rel);
    let (dir, name) = base.rsplit_once('/').unwrap_or(("", base));
    let emulator = target.emulator(&game.system);
    let mut out = Vec::with_capacity(found.len());
    for m in found {
        let places = match game.is_dir {
            true => Err(Fit::NotKnown),
            false => m.places(emulator, &game.system, name),
        };
        let mut on_device = Some(false);
        if let (Some((storage, _)), Ok(places)) = (&there, &places) {
            let mut all = true;
            for (from, to) in places {
                let of = left.get(&(storage.clone(), name_key(&join(dir, to))));
                // Two patches have the same name there.
                all &= of.is_some_and(|(size, crc)| is_that(&folder.join(from), *size, crc));
            }
            on_device = Some(all);
        }
        let other_rom = match (&m.key, game.size) {
            (AddonKey::SourceCrc { size, .. }, Some(own)) => *size != own,
            _ => false,
        };
        let fit = match places {
            Ok(_) if other_rom => Fit::OtherRom,
            Ok(_) => Fit::Goes,
            Err(fit) => fit,
        };
        let is_patch = m.is_patch();
        out.push((
            is_patch,
            Item {
                part: ChoicePart::Mods,
                rel: m.rel,
                bytes: m.bytes,
                version: None,
                newest: false,
                fit,
                on_device,
            },
        ));
    }
    // The name of a patch is one: with one there, no other goes.
    let has = |(is_patch, i): &(bool, Item)| *is_patch && i.on_device == Some(true);
    let taken = out.iter().any(has);
    for (is_patch, item) in &mut out {
        if taken && *is_patch && item.on_device != Some(true) && item.fit == Fit::Goes {
            item.fit = Fit::OtherThere;
        }
    }
    Ok(out.into_iter().map(|(_, item)| item).collect())
}

/// A patch is small. Of anything bigger, its size is enough.
const READ_WHOLE: u64 = 16 << 20;

/// Whether the file at `path` has this size and CRC-32.
fn is_that(path: &Path, size: u64, crc: &str) -> bool {
    let same = fs::metadata(path).is_ok_and(|m| m.len() == size);
    let read = || fs::read(path).ok().map(|b| crc32fast::hash(&b));
    same && (size > READ_WHOLE || read().is_some_and(|c| format!("{c:08X}") == crc))
}

/// Whether two files of the same size say the same.
pub(super) fn same_bytes(a: &Path, b: &Path, size: u64) -> bool {
    size > READ_WHOLE || matches!((fs::read(a), fs::read(b)), (Ok(a), Ok(b)) if a == b)
}

/// A mod's file that Coverly left on a card.
struct Left {
    rel: String,
    game: Option<String>,
    size: u64,
    crc32: String,
    gone: bool,
}

impl Left {
    fn is(&self, path: &Path) -> bool {
        is_that(path, self.size, &self.crc32)
    }
}

/// Forgets the mods that Coverly left at `card` and are not there any more,
/// which the read of a card does not list, and their ticks: a patch is
/// removed to have the original back, and it would be copied again.
pub(super) fn forget_removed(
    db: &LibraryDb,
    storage: &str,
    card: &Path,
    resolver: &dyn VolumeResolver,
) -> Result<(), DeviceError> {
    let mut query = (db.conn()).prepare_cached(
        "SELECT rel_path, game_id, size, crc32 FROM device_left
         WHERE storage_id = ?1 AND part = 'mod'",
    )?;
    let rows = query.query_map([storage], |r| {
        let rel: String = r.get(0)?;
        Ok(Left {
            gone: matches!(real_file(card, &rel),
                Err(NoWay::Io(e)) if e.kind() == std::io::ErrorKind::NotFound),
            rel,
            game: r.get(1)?,
            size: r.get::<_, i64>(2)?.unsigned_abs(),
            crc32: r.get(3)?,
        })
    })?;
    let left = rows.collect::<rusqlite::Result<Vec<Left>>>()?;
    if !left.iter().any(|l| l.gone) {
        return Ok(());
    }
    let device: String = (db.conn()).query_row(
        "SELECT device_id FROM device_storages WHERE id = ?1",
        [storage],
        |r| r.get(0),
    )?;
    let rules = load_rules(db, &device)?;
    let roots: HashMap<String, PathBuf> = (db.roots(resolver)?.into_iter())
        .filter_map(|r| Some((r.id, r.path?)))
        .filter(|(_, path)| path.is_dir())
        .collect();
    let games: BTreeSet<&str> = (left.iter().filter(|l| l.gone))
        .filter_map(|l| l.game.as_deref())
        .collect();
    let mut later = HashSet::new();
    for id in games {
        let of_game: Vec<&Left> = (left.iter())
            .filter(|l| l.game.as_deref() == Some(id))
            .collect();
        let ticked: Vec<&str> = (rules.items_of(id).map(|(item, _)| item))
            .filter(|item| is_mod(item))
            .collect();
        if ticked.is_empty() {
            continue;
        }
        let game = game(db, id)?;
        let at = (game.as_ref()).and_then(|g| Some((g, roots.get(&g.root_id)?)));
        let Some((game, root)) = at else {
            // Which one it was is seen when its location is back.
            later.insert(id);
            continue;
        };
        let Some(folder) = folder_of(&game.rel_path, game.is_dir, &game.system) else {
            continue;
        };
        let own = root.join(folder);
        let found = mods_in(root, folder);
        for item in ticked {
            // Another one with the same name, or a newer one, is still wanted.
            let was_there = found.iter().any(|m| {
                let files: Vec<PathBuf> = m.files().map(|f| own.join(f)).collect();
                item_key(&m.rel) == item_key(item)
                    && files.iter().all(|f| of_game.iter().any(|l| l.is(f)))
                    && files
                        .iter()
                        .any(|f| of_game.iter().any(|l| l.gone && l.is(f)))
            });
            if was_there {
                db.conn().execute(
                    "DELETE FROM device_item_rules
                     WHERE device_id = ?1 AND game_id = ?2 AND item = ?3",
                    [device.as_str(), id, item],
                )?;
            }
        }
    }
    for l in left.iter().filter(|l| l.gone) {
        if l.game.as_deref().is_some_and(|id| later.contains(id)) {
            continue;
        }
        db.conn().execute(
            "DELETE FROM device_left WHERE storage_id = ?1 AND rel_path = ?2",
            [storage, l.rel.as_str()],
        )?;
    }
    Ok(())
}
