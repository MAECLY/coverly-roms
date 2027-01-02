//! What removing games from a device would do, file by file (devices spec
//! V33). It writes nothing and reads no file whole: what it cannot say for
//! sure is decided when they are removed, with both files read.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::card_io::{read_back, Broke, Sums};
use super::choice::is_in_library;
use super::copy::CopyWhy;
use super::facts::stamp;
use super::keep::Elsewhere;
use super::listing::{is_below, join};
use super::lists::{images_of, InList};
use super::read::device_profile;
use super::whole::extension;
use super::{inside, is_aside, list_dir, real_dir, real_file, Device, DeviceError, NoWay};
use super::{Place, PlaceRole};
use crate::consoles::never_travels;
use crate::dedupe::saves::is_save_name;
use crate::library::snapshot::FileRole;
use crate::library::LibraryDb;
use crate::scan::classify::is_bios_name;
use crate::systems::{System, SystemDb};
use crate::volumes::VolumeResolver;
use crate::write::{is_junk_name, mtime_ns, name_key};

/// How deep a folder game is looked at.
const DEEPEST: usize = 32;
/// Unknown files that are named.
const NAMED: usize = 3;
/// Kept free on the computer.
pub(super) const SPARE: u64 = 64 << 20;

pub struct RemovalQuery<'a> {
    pub systems: &'a SystemDb,
    pub resolver: &'a dyn VolumeResolver,
    /// The locations that are connected, by id.
    pub roots: &'a HashMap<String, PathBuf>,
    /// Where the copies would be kept.
    pub data_dir: &'a Path,
    /// Of a folder with files that nobody knows, what is known goes.
    pub only_known: bool,
    pub cancel: &'a AtomicBool,
}

/// A file of the card that goes, as it is now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutFile {
    pub rel: String,
    pub size: u64,
    pub mtime_ns: i64,
}

/// Why a file beside a game stays on the card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum StaysWhy {
    /// It has the name of a save or of a state.
    Save,
    /// Licences and keys never go by themselves.
    Licence,
    Bios,
    /// Another game there uses it too.
    Shared {
        title: String,
    },
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stays {
    pub rel: String,
    #[serde(flatten)]
    pub why: StaysWhy,
}

/// Why a copy is kept on the computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeepWhy {
    NotInLibrary,
    /// Its location is not connected.
    Offline,
    /// The one of the library is not the same.
    Differs,
    /// The one of the library seems cut.
    Incomplete,
    /// They may be the same file by two ways: a location in the network, or
    /// a disk without an identity of its own.
    NotApart,
}

/// What is known of the copy of a game that the library has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Sure {
    /// Both were read whole and are the same, and have not changed since.
    Same,
    /// It may be the same: they are compared before anything goes, and a copy
    /// is kept if they are not.
    Compare,
    Keep {
        why: KeepWhy,
    },
}

/// A game to take out of the card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedOut {
    /// Of the game on the card.
    pub id: String,
    /// Of its game in the library.
    pub game: Option<String>,
    pub title: String,
    pub system: String,
    /// Its file or folder, from the folder of the card.
    pub rel: String,
    pub is_folder: bool,
    /// The sheet or the playlist is the last one.
    pub files: Vec<OutFile>,
    /// Its folders, the outer ones first: they go if nothing is left in them.
    pub dirs: Vec<String>,
    /// What Coverly left with it.
    pub pictures: Vec<OutFile>,
    pub stays: Vec<Stays>,
    /// Where the console names it.
    pub in_list: Option<InList>,
    pub sure: Sure,
    /// The one of the library is not whole, whatever its bytes are.
    pub library_cut: bool,
}

impl PlannedOut {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// Why a game is not removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum NotOut {
    /// It is not there any more.
    NotThere,
    /// Its folder has files that nobody knows: they may be saves.
    UnknownFiles { count: usize, names: Vec<String> },
    /// All its files are of another game too, or never go.
    Nothing,
    /// A link, or a folder that cannot be read.
    Unreadable,
    /// A file of it has another name somewhere, that may be the library's.
    MayBeLibrary,
    /// The computer cannot keep what the library does not have.
    NoRoomToKeep { bytes: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NotOutGame {
    pub id: String,
    pub title: String,
    pub system: String,
    pub why: NotOut,
}

/// The games of a plan, by what is known of each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct OutCounts {
    pub same: usize,
    pub compare: usize,
    pub keep: usize,
    /// Of the ones that are kept, those that no other copy is known of.
    pub only: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RemovalPlan {
    pub storage: String,
    pub games: Vec<PlannedOut>,
    pub left: Vec<NotOutGame>,
    pub counts: OutCounts,
    /// What the card gets back.
    pub frees: u64,
    /// What the computer keeps for sure, and what it may have to keep.
    pub keeps: u64,
    pub may_keep: u64,
    /// `None`: it cannot be told.
    pub computer_free: Option<u64>,
    /// The systems whose list of games stays as it is, and why.
    pub lists_stay: Vec<(String, CopyWhy)>,
    /// Changes when the card or what is known of it does.
    pub stamp: String,
}

/// A game of the card, as the last read says.
struct There {
    id: String,
    game: Option<String>,
    title: String,
    system: String,
    rel: String,
    relation: Option<String>,
    proof: Option<String>,
    whole: Option<String>,
    files: Vec<(OutFile, FileRole)>,
}

fn dir_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn name_of(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn stem_of(rel: &str) -> &str {
    let name = name_of(rel);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// The games of `storage` that `id` says: one of the card, or one of the
/// library, that may be there more than once.
pub fn games_there(db: &LibraryDb, storage: &str, id: &str) -> Result<Vec<String>, DeviceError> {
    let mut query = db.conn().prepare_cached(
        "SELECT id FROM device_games
         WHERE storage_id = ?1 AND missing_since IS NULL AND (id = ?2 OR game_id = ?2)
         ORDER BY rel_path",
    )?;
    let ids = query.query_map([storage, id], |r| r.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

fn all_there(db: &LibraryDb, storage: &str) -> Result<Vec<There>, DeviceError> {
    let mut query = db.conn().prepare_cached(
        "SELECT id, game_id, title, system_id, rel_path, relation, proof, whole FROM device_games
         WHERE storage_id = ?1 AND missing_since IS NULL ORDER BY system_id, title, rel_path",
    )?;
    let rows = query.query_map([storage], |r| {
        Ok(There {
            id: r.get(0)?,
            game: r.get(1)?,
            title: r.get(2)?,
            system: r.get(3)?,
            rel: r.get(4)?,
            relation: r.get(5)?,
            proof: r.get(6)?,
            whole: r.get(7)?,
            files: Vec::new(),
        })
    })?;
    let mut out: Vec<There> = rows.collect::<rusqlite::Result<_>>()?;
    let at: HashMap<String, usize> = (out.iter().enumerate())
        .map(|(n, g)| (g.id.clone(), n))
        .collect();
    let mut query = db.conn().prepare_cached(
        "SELECT f.device_game_id, f.rel_path, f.size, f.mtime_ns, f.role FROM device_files f
           JOIN device_games g ON g.id = f.device_game_id
         WHERE g.storage_id = ?1 AND g.missing_since IS NULL ORDER BY f.rel_path",
    )?;
    let mut rows = query.query([storage])?;
    while let Some(r) = rows.next()? {
        let Some(n) = at.get(r.get_ref(0)?.as_str().unwrap_or_default()) else {
            continue;
        };
        let file = OutFile {
            rel: r.get(1)?,
            size: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
            mtime_ns: r.get(3)?,
        };
        let role = FileRole::parse(r.get_ref(4)?.as_str().unwrap_or_default());
        out[*n].files.push((file, role));
    }
    Ok(out)
}

/// Whether the volumes of `card` and of `root` are two, both of this
/// computer and each with an identity of its own. Only then are two files
/// with the same bytes two files.
pub(super) fn is_apart(resolver: &dyn VolumeResolver, card: &Path, root: &Path) -> bool {
    let own = |path: &Path| {
        let id = resolver.identity(path).filter(|v| !v.weak)?;
        (resolver.is_local(path) == Some(true)).then_some(id.id)
    };
    matches!((own(card), own(root)), (Some(a), Some(b)) if a != b)
}

/// The file has another name somewhere, that may be the one of the library.
pub(super) fn has_links(_meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::nlink(_meta) > 1;
    #[cfg(not(unix))]
    false
}

/// Where the library may have the bytes of a file of the card.
pub(super) struct Sought<'a> {
    pub game: Option<&'a str>,
    /// From the folder of a folder game.
    pub inner: Option<&'a str>,
    pub name: &'a str,
    pub size: u64,
    /// Once it was read.
    pub crc32: Option<&'a str>,
}

/// The files of the library with that size that may be `file`, and whether
/// one more may be in a location that is not connected.
pub(super) fn candidates(
    db: &LibraryDb,
    roots: &HashMap<String, PathBuf>,
    file: &Sought,
) -> Result<(Vec<Elsewhere>, bool), DeviceError> {
    let size = i64::try_from(file.size).unwrap_or(i64::MAX);
    let mut found: Vec<(String, String)> = Vec::new();
    let mut query = db.conn().prepare_cached(
        "SELECT root_id, rel_path, game_id IS ?2, crc32 FROM files
         WHERE missing_since IS NULL AND size = ?1
         ORDER BY game_id IS ?2 DESC, root_id, rel_path",
    )?;
    let mut rows = query.query(params![size, file.game])?;
    while let Some(r) = rows.next()? {
        let rel: String = r.get(1)?;
        let crc: Option<String> = r.get(3)?;
        let own = file.game.is_some() && r.get::<_, bool>(2)?;
        let may_be = match (&crc, file.crc32) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            // Nobody has read it: only one with the same name.
            _ => name_key(name_of(&rel)) == name_key(file.name),
        };
        if own || may_be {
            found.push((r.get(0)?, rel));
        }
    }
    if let (Some(game), Some(inner)) = (file.game, file.inner) {
        let of = (db.conn())
            .query_row(
                "SELECT root_id, rel_path FROM games WHERE id = ?1",
                [game],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        found.extend(of.map(|(root, rel)| (root, join(&rel, inner))));
    }
    let mut away = false;
    let mut out: Vec<Elsewhere> = Vec::new();
    for (root_id, rel_path) in found {
        let Some(root) = roots.get(&root_id).filter(|r| r.is_dir()) else {
            away = true;
            continue;
        };
        let meta = (inside(root, &rel_path).ok()).and_then(|p| fs::metadata(p).ok());
        let Some(meta) = meta.filter(|m| m.is_file() && m.len() == file.size) else {
            continue;
        };
        let one = Elsewhere {
            root_id,
            rel_path,
            size: file.size,
            mtime_ns: meta.modified().map_or(0, mtime_ns),
        };
        if !out.contains(&one) {
            out.push(one);
        }
    }
    Ok((out, away))
}

struct Planner<'a> {
    db: &'a LibraryDb,
    card: &'a Path,
    q: &'a RemovalQuery<'a>,
    storage: &'a str,
    /// The folder of the games, and the ones of the saves.
    roms: String,
    saves: Vec<String>,
    has_lists: bool,
    all: &'a [There],
    /// Who has each file, and how that game writes it, by [`name_key`].
    users: HashMap<String, Vec<(usize, &'a str)>>,
}

/// What goes and what stays of a game.
#[derive(Default)]
struct Found {
    files: Vec<OutFile>,
    stays: Vec<Stays>,
    dirs: Vec<String>,
}

type Out<T> = Result<Result<T, NotOut>, DeviceError>;

impl Planner<'_> {
    /// Why the file `rel` stays whatever else is known of it.
    fn never(&self, rel: &str, inner: &str, system: Option<&System>) -> Option<StaysWhy> {
        let name = name_of(rel);
        let own = || system.is_some_and(|s| s.extensions.contains(&extension(name)));
        if never_travels(name) {
            Some(StaysWhy::Licence)
        } else if (self.saves.iter().any(|dir| is_below(rel, dir)))
            || (is_save_name(Path::new(name)) && !own())
        {
            Some(StaysWhy::Save)
        } else if is_bios_name(name) {
            Some(StaysWhy::Bios)
        } else if system.is_some_and(|s| is_aside(&s.id, inner)) {
            Some(StaysWhy::Unknown)
        } else {
            None
        }
    }

    /// Another game there that has the file `rel`.
    fn shared(&self, rel: &str, n: usize) -> Option<StaysWhy> {
        let users = self.users.get(&name_key(rel))?;
        let is_it =
            |theirs: &str| theirs == rel || !(self.is_there_as(rel) && self.is_there_as(theirs));
        let (other, _) = users.iter().find(|(u, theirs)| *u != n && is_it(theirs))?;
        Some(StaysWhy::Shared {
            title: self.all[*other].title.clone(),
        })
    }

    /// Whether the card has `rel` with those very letters: `Two` and `TWO`
    /// may be two files of a Linux card, and are one of a FAT.
    fn is_there_as(&self, rel: &str) -> bool {
        let mut dir = String::new();
        rel.split('/').all(|piece| {
            let found = list_dir(self.card, &dir)
                .is_ok_and(|mut all| all.any(|e| e.is_ok_and(|e| e.file_name() == *piece)));
            dir = join(&dir, piece);
            found
        })
    }

    /// The folder of the system of `rel`.
    fn system_dir(&self, rel: &str) -> String {
        let below = match &*self.roms {
            "" => rel,
            roms => (rel.strip_prefix(roms)).map_or(rel, |r| r.trim_start_matches('/')),
        };
        match below.split_once('/') {
            Some((first, _)) if below.len() < rel.len() || self.roms.is_empty() => {
                join(&self.roms, first)
            }
            _ => dir_of(rel).to_string(),
        }
    }

    /// A file of the card as it is now. `None`: there is none.
    fn now(&self, rel: &str) -> Result<Option<OutFile>, NotOut> {
        match real_file(self.card, rel) {
            Ok((_, meta)) if has_links(&meta) => Err(NotOut::MayBeLibrary),
            Ok((_, meta)) => Ok(Some(OutFile {
                rel: rel.to_string(),
                size: meta.len(),
                mtime_ns: meta.modified().map_or(0, mtime_ns),
            })),
            Err(NoWay::Io(e)) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(_) => Err(NotOut::Unreadable),
        }
    }

    /// Coverly left that file, and nothing wrote in it since, as far as its
    /// size and its date say.
    fn is_left(&self, f: &OutFile) -> Result<bool, DeviceError> {
        let size = i64::try_from(f.size).unwrap_or(i64::MAX);
        Ok(self.db.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM device_left WHERE storage_id = ?1 AND rel_path = ?2
               AND size = ?3 AND mtime_ns = ?4)",
            params![self.storage, f.rel, size, f.mtime_ns],
            |r| r.get(0),
        )?)
    }

    /// A folder game, as it is now and not as the last read says: a console
    /// writes in it.
    fn folder(&self, n: usize, system: Option<&System>) -> Out<Found> {
        let g = &self.all[n];
        let (mut out, mut unknown) = (Found::default(), Vec::new());
        let mut todo = vec![(g.rel.clone(), 0)];
        while let Some((dir, depth)) = todo.pop() {
            out.dirs.push(dir.clone());
            let Ok(entries) = list_dir(self.card, &dir) else {
                return Ok(Err(NotOut::Unreadable));
            };
            for e in entries {
                let Ok(e) = e else {
                    return Ok(Err(NotOut::Unreadable));
                };
                let (name, kind) = (e.file_name(), e.file_type());
                let (Some(name), Ok(kind)) = (name.to_str(), kind) else {
                    return Ok(Err(NotOut::Unreadable));
                };
                let rel = join(&dir, name);
                if kind.is_dir() {
                    if depth == DEEPEST {
                        return Ok(Err(NotOut::Unreadable));
                    }
                    todo.push((rel, depth + 1));
                    continue;
                }
                let inner = rel[g.rel.len()..].trim_start_matches('/').to_string();
                // A system leaves them in every folder that it shows.
                if is_junk_name(name) && !never_travels(name) {
                    continue;
                }
                let why = match self.never(&rel, &inner, system) {
                    Some(why) => Some(why),
                    None => self.shared(&rel, n),
                };
                if let Some(why) = why {
                    out.stays.push(Stays { rel, why });
                    continue;
                }
                let file = match kind.is_file().then(|| self.now(&rel)) {
                    Some(Ok(Some(file))) => file,
                    Some(Err(why)) => return Ok(Err(why)),
                    // A link, or something that left just now.
                    _ => return Ok(Err(NotOut::Unreadable)),
                };
                let sought = Sought {
                    game: g.game.as_deref(),
                    inner: Some(&inner),
                    name,
                    size: file.size,
                    crc32: None,
                };
                let known = self.is_known(g, &file, &sought)?;
                match known {
                    true => out.files.push(file),
                    false => {
                        unknown.push(inner);
                        let why = StaysWhy::Unknown;
                        out.stays.push(Stays { rel, why });
                    }
                }
            }
        }
        if !unknown.is_empty() && (!self.q.only_known || out.files.is_empty()) {
            unknown.sort();
            return Ok(Err(NotOut::UnknownFiles {
                count: unknown.len(),
                names: unknown.into_iter().take(NAMED).collect(),
            }));
        }
        out.files.sort_by(|a, b| a.rel.cmp(&b.rel));
        out.dirs.sort();
        Ok(Ok(out))
    }

    /// The file `f` of the folder game `g` is the one that Coverly left or the
    /// library's, byte for byte. A console saves in those folders, often
    /// without changing a size: unless a date says that nothing wrote in it,
    /// it is read.
    fn is_known(&self, g: &There, f: &OutFile, sought: &Sought) -> Result<bool, DeviceError> {
        let read_whole =
            g.relation.as_deref() == Some("same") && g.proof.as_deref() == Some("full");
        if self.is_left(f)? || (read_whole && g.files.iter().any(|(read, _)| read == f)) {
            return Ok(true);
        }
        let left: Option<String> = (self.db.conn())
            .query_row(
                "SELECT sha1 FROM device_left WHERE storage_id = ?1 AND rel_path = ?2
                   AND size = ?3",
                params![
                    self.storage,
                    f.rel,
                    i64::try_from(f.size).unwrap_or(i64::MAX)
                ],
                |r| r.get(0),
            )
            .optional()?;
        let of_library = self.of_library(sought)?;
        if left.is_none() && of_library.is_none() {
            return Ok(false);
        }
        let Ok((path, _)) = real_file(self.card, &f.rel) else {
            return Ok(false);
        };
        let Some(own) = self.read(&path)? else {
            return Ok(false);
        };
        if left.is_some_and(|sha1| sha1 == own.sha1) {
            return Ok(true);
        }
        match of_library {
            Some(path) => Ok(self.read(&path)?.is_some_and(|sums| sums == own)),
            None => Ok(false),
        }
    }

    /// The sums of a file. `None`: it cannot be read.
    fn read(&self, path: &Path) -> Result<Option<Sums>, DeviceError> {
        match read_back(path, self.q.cancel) {
            Ok(sums) => Ok(Some(sums)),
            Err(Broke::Stopped) => Err(DeviceError::Cancelled),
            Err(_) => Ok(None),
        }
    }

    /// The file that the folder of the library's game has there, if it is of
    /// that size.
    fn of_library(&self, file: &Sought) -> Result<Option<PathBuf>, DeviceError> {
        let (Some(game), Some(inner)) = (file.game, file.inner) else {
            return Ok(None);
        };
        let of: Option<(String, String)> = (self.db.conn())
            .query_row(
                "SELECT root_id, rel_path FROM games WHERE id = ?1",
                [game],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let path =
            of.and_then(|(root, rel)| inside(self.q.roots.get(&root)?, &join(&rel, inner)).ok());
        let is_it = |p: &PathBuf| {
            let meta = fs::metadata(p).ok();
            meta.is_some_and(|m| m.is_file() && m.len() == file.size)
        };
        Ok(path.filter(is_it))
    }

    /// A game of loose files, with what is beside them.
    fn loose(&self, n: usize, system: Option<&System>) -> Out<Found> {
        let g = &self.all[n];
        let mut out = Found::default();
        let mut own: HashSet<String> = HashSet::new();
        for (f, role) in &g.files {
            own.insert(name_key(&f.rel));
            let now = match self.now(&f.rel) {
                Ok(Some(now)) => now,
                Ok(None) => continue,
                Err(why) => return Ok(Err(why)),
            };
            let of_game = matches!(
                role,
                FileRole::Rom | FileRole::DiscMember | FileRole::Update | FileRole::Dlc
            );
            let why = match self.never(&f.rel, name_of(&f.rel), system) {
                Some(why) => Some(why),
                None if !of_game => Some(StaysWhy::Unknown),
                None => self.shared(&f.rel, n),
            };
            match why {
                None => out.files.push(now),
                Some(why) => out.stays.push(Stays {
                    rel: f.rel.clone(),
                    why,
                }),
            }
        }
        // The sheet last: without it nobody sees half a game.
        out.files
            .sort_by_cached_key(|f| (is_sheet(&f.rel), f.rel.clone()));

        // What stays beside it, by its name; in a folder of its own, all.
        let dir = dir_of(&g.rel).to_string();
        let top = self.system_dir(&g.rel);
        let own_dir = is_below(&dir, &top) && dir != top;
        let stem = format!("{}.", name_key(stem_of(&g.rel)));
        if let Ok(entries) = list_dir(self.card, &dir) {
            for e in entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            {
                let name = e.file_name().to_string_lossy().into_owned();
                let rel = join(&dir, &name);
                let key = name_key(&rel);
                let beside = own_dir || name_key(&name).starts_with(&stem);
                let junk = is_junk_name(&name) && !never_travels(&name);
                if !beside || junk || own.contains(&key) || self.users.contains_key(&key) {
                    continue;
                }
                let why = self.never(&rel, &name, system);
                let why = why.unwrap_or(StaysWhy::Unknown);
                out.stays.push(Stays { rel, why });
            }
        }
        let dirs: BTreeSet<String> = (out.files.iter())
            .flat_map(|f| {
                let mut dir = dir_of(&f.rel);
                let mut above = Vec::new();
                while is_below(dir, &top) && dir != top {
                    above.push(dir.to_string());
                    dir = dir_of(dir);
                }
                above
            })
            .collect();
        out.dirs = dirs.into_iter().collect();
        Ok(Ok(out))
    }

    /// The pictures that Coverly left for the game, if no other game there
    /// may be shown with them.
    fn pictures(&self, n: usize) -> Result<Vec<OutFile>, DeviceError> {
        let g = &self.all[n];
        let Some(game) = &g.game else {
            return Ok(Vec::new());
        };
        let own = name_key(stem_of(&g.rel));
        let others: Vec<String> = (self.all.iter().enumerate())
            .filter(|(m, o)| *m != n && o.system == g.system)
            .map(|(_, o)| name_key(stem_of(&o.rel)))
            .collect();
        let mut query = self.db.conn().prepare_cached(
            "SELECT rel_path, size, mtime_ns FROM device_left
             WHERE storage_id = ?1 AND game_id = ?2 AND part = 'art' ORDER BY rel_path",
        )?;
        let left = query.query_map([self.storage, game], |r| {
            Ok(OutFile {
                rel: r.get(0)?,
                size: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                mtime_ns: r.get(2)?,
            })
        })?;
        let mut out = Vec::new();
        for f in left {
            let f = f?;
            let stem = name_key(stem_of(&f.rel));
            let of_other =
                (others.iter()).any(|o| stem.starts_with(o.as_str()) && o.len() >= own.len());
            if stem.starts_with(&own) && !of_other && self.now(&f.rel).ok().flatten().is_some() {
                out.push(f);
            }
        }
        Ok(out)
    }

    fn sure(&self, g: &There, found: &Found, cut: bool) -> Result<Sure, DeviceError> {
        if cut {
            let why = KeepWhy::Incomplete;
            return Ok(Sure::Keep { why });
        }
        let in_library = match &g.game {
            Some(id) => is_in_library(self.db, id)?,
            None => false,
        };
        // What was read whole is still so, by the sizes and the dates.
        let read = (g.files.iter()).map(|(f, _)| f).collect::<Vec<_>>();
        let unchanged = found.files.iter().all(|f| read.contains(&f));
        let is_same = g.relation.as_deref() == Some("same") && g.proof.as_deref() == Some("full");
        let mut all_same = is_same && unchanged;
        for f in &found.files {
            let (there, away) = candidates(
                self.db,
                self.q.roots,
                &Sought {
                    game: g.game.as_deref(),
                    inner: f
                        .rel
                        .strip_prefix(&g.rel)
                        .map(|r| r.trim_start_matches('/')),
                    name: name_of(&f.rel),
                    size: f.size,
                    crc32: None,
                },
            )?;
            let apart = |e: &&Elsewhere| {
                (self.q.roots.get(&e.root_id))
                    .is_some_and(|root| is_apart(self.q.resolver, self.card, root))
            };
            let Some(one) = there.iter().find(apart) else {
                let why = match (there.is_empty(), away, in_library) {
                    (false, ..) => KeepWhy::NotApart,
                    (_, true, _) => KeepWhy::Offline,
                    (_, _, true) => KeepWhy::Differs,
                    _ => KeepWhy::NotInLibrary,
                };
                return Ok(Sure::Keep { why });
            };
            let as_read: bool = self.db.conn().query_row(
                "SELECT EXISTS (SELECT 1 FROM files WHERE root_id = ?1 AND rel_path = ?2
                   AND game_id = ?3 AND mtime_ns = ?4)",
                params![one.root_id, one.rel_path, g.game, one.mtime_ns],
                |r| r.get(0),
            )?;
            all_same &= as_read;
        }
        Ok(match all_same {
            true => Sure::Same,
            false => Sure::Compare,
        })
    }

    fn game(&self, n: usize) -> Out<PlannedOut> {
        let g = &self.all[n];
        let system = self.q.systems.get(&g.system);
        let is_folder = match real_dir(self.card, &g.rel) {
            Ok(_) => true,
            Err(NoWay::Io(e)) if e.kind() == ErrorKind::NotFound => {
                return Ok(Err(NotOut::NotThere))
            }
            Err(NoWay::Io(e)) if e.kind() == ErrorKind::NotADirectory => false,
            Err(_) => return Ok(Err(NotOut::Unreadable)),
        };
        let found = match is_folder {
            true => self.folder(n, system)?,
            false => self.loose(n, system)?,
        };
        let mut found = match found {
            Ok(found) => found,
            Err(why) => return Ok(Err(why)),
        };
        if found.files.is_empty() {
            return Ok(Err(NotOut::Nothing));
        }
        found.stays.sort_by(|a, b| a.rel.cmp(&b.rel));
        let library_cut = matches!(g.whole.as_deref(), Some("no-library" | "no-both"));
        let sure = self.sure(g, &found, library_cut)?;
        // One that keeps a file of the game itself is still there.
        let whole = |s: &Stays| !matches!(s.why, StaysWhy::Shared { .. }) || s.rel != g.rel;
        let goes = found.stays.iter().all(whole);
        let dir = self.system_dir(&g.rel);
        let below = g.rel[dir.len()..].trim_start_matches('/');
        let in_list = (goes && self.has_lists).then(|| InList {
            rom: format!("./{below}"),
            name: g.title.clone(),
            dir,
        });
        Ok(Ok(PlannedOut {
            id: g.id.clone(),
            game: g.game.clone(),
            title: g.title.clone(),
            system: g.system.clone(),
            rel: g.rel.clone(),
            is_folder,
            pictures: match goes {
                true => self.pictures(n)?,
                false => Vec::new(),
            },
            files: found.files,
            dirs: found.dirs,
            stays: found.stays,
            in_list,
            sure,
            library_cut,
        }))
    }
}

fn is_sheet(rel: &str) -> bool {
    let ext = extension(rel);
    crate::scan::multifile::is_list_extension(&ext) || ext == "ccd"
}

/// What removing the games `ids` of the card at `card` would do.
pub fn plan_removal(
    db: &LibraryDb,
    device: &Device,
    card: &Path,
    ids: &[String],
    q: &RemovalQuery,
) -> Result<RemovalPlan, DeviceError> {
    let storage = device.storages.first().ok_or(DeviceError::NotFound)?;
    let _snapshot = db.conn().unchecked_transaction()?;
    let all = all_there(db, &storage.id)?;
    let mut users: HashMap<String, Vec<(usize, &str)>> = HashMap::new();
    for (n, g) in all.iter().enumerate() {
        for (f, _) in &g.files {
            users.entry(name_key(&f.rel)).or_default().push((n, &f.rel));
        }
    }
    let places: Vec<Place> = db.device_places(&storage.id)?;
    let of_saves = |p: &&Place| matches!(p.role, PlaceRole::Saves | PlaceRole::States);
    let profile = device_profile(db, device, q.systems)?;
    let planner = Planner {
        db,
        card,
        q,
        storage: &storage.id,
        roms: profile.roms_root.clone(),
        saves: (places.iter().filter(of_saves))
            .map(|p| p.rel_path.clone())
            .collect(),
        has_lists: profile.gamelist,
        all: &all,
        users,
    };
    let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
    if wanted.iter().any(|id| !all.iter().any(|g| g.id == **id)) {
        return Err(DeviceError::ChoiceChanged);
    }
    let computer_free = q.resolver.space(q.data_dir).map(|s| s.free);
    let room = computer_free.map_or(u64::MAX, |free| free.saturating_sub(SPARE));
    let mut plan = RemovalPlan {
        storage: storage.id.clone(),
        games: Vec::new(),
        left: Vec::new(),
        counts: OutCounts::default(),
        frees: 0,
        keeps: 0,
        may_keep: 0,
        computer_free,
        lists_stay: Vec::new(),
        stamp: String::new(),
    };
    for (n, g) in all
        .iter()
        .enumerate()
        .filter(|(_, g)| wanted.contains(&*g.id))
    {
        if q.cancel.load(Ordering::Relaxed) {
            return Err(DeviceError::Cancelled);
        }
        let mut found = planner.game(n)?;
        if let Ok(out) = &found {
            let bytes = out.bytes();
            if matches!(out.sure, Sure::Keep { .. }) && plan.keeps + bytes > room {
                found = Err(NotOut::NoRoomToKeep { bytes });
            }
        }
        let out = match found {
            Ok(out) => out,
            Err(why) => {
                plan.left.push(NotOutGame {
                    id: g.id.clone(),
                    title: g.title.clone(),
                    system: g.system.clone(),
                    why,
                });
                continue;
            }
        };
        let bytes = out.bytes();
        plan.frees += bytes + out.pictures.iter().map(|f| f.size).sum::<u64>();
        match out.sure {
            Sure::Same => plan.counts.same += 1,
            Sure::Compare => {
                plan.counts.compare += 1;
                plan.may_keep += bytes;
            }
            Sure::Keep { why } => {
                plan.counts.keep += 1;
                plan.counts.only += usize::from(why != KeepWhy::NotApart);
                plan.keeps += bytes;
            }
        }
        plan.games.push(out);
    }
    let mut lists: HashSet<&str> = HashSet::new();
    for out in &plan.games {
        let Some(of) = &out.in_list else { continue };
        if lists.insert(&of.dir) {
            if let Err(why) = images_of(card, &of.dir) {
                plan.lists_stay.push((out.system.clone(), why));
            }
        }
    }
    let of_games = plan.games.iter().map(|g| format!("{g:?}"));
    let of_left = plan.left.iter().map(|g| format!("{g:?}"));
    let of_rest = format!("{}|{:?}", storage.id, plan.lists_stay);
    let said: Vec<String> = of_games.chain(of_left).chain([of_rest]).collect();
    plan.stamp = stamp(said.iter().map(String::as_str));
    Ok(plan)
}
