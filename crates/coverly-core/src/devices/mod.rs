//! The user's consoles and cards (devices spec, block 4): what is on each
//! one, compared game by game with the library. Nothing here writes on a
//! device, not even a date, and only its own places are ever listed.

pub mod answers;
pub mod both;
pub mod bring;
pub mod bring_job;
pub mod bring_undo;
pub mod card_file;
pub mod card_format;
mod card_io;
pub mod card_store;
pub mod change;
mod change_back;
mod changed;
pub mod choice;
pub mod compare;
pub mod copy;
pub mod dates;
pub mod detect;
mod doubt;
pub mod draft;
pub mod evidence;
mod facts;
pub mod finish;
pub mod follow;
pub mod gather;
mod held;
pub mod identity;
pub mod journal;
pub mod keep;
pub mod kept;
pub mod lease;
pub mod leave;
pub mod listing;
mod lists;
mod may_go;
mod mods;
pub mod overview;
mod packed;
pub mod pairs;
pub mod parts;
pub mod pictures;
pub mod places;
pub mod plan;
pub mod put_back;
pub mod read;
pub mod removal;
pub mod remove;
pub mod resume;
pub mod shows;
pub mod space;
pub mod store;
pub mod template;
pub(crate) mod travel;
pub mod twins;
pub mod undo;
pub mod view;
pub mod watch;
pub mod whole;

use std::fs::{self, Metadata, ReadDir};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::consoles::never_travels;
use crate::game_folder::FixedFolder;
use crate::library::collections::CollectionError;
use crate::library::LibraryDbError;
use crate::organize::walk::is_folder_per_game;
use crate::paths::is_plain_name;
use crate::profiles::{art_is_here, Profile};
use crate::scan::classify::is_bios_name;
use crate::write::{is_junk_name, WriteError};

/// One moment for all that is read, when no transaction has it already.
pub(super) fn snapshot(
    conn: &rusqlite::Connection,
) -> Result<Option<rusqlite::Transaction<'_>>, DeviceError> {
    Ok(match conn.is_autocommit() {
        true => Some(conn.unchecked_transaction()?),
        false => None,
    })
}

/// A file in the folder of a game that is no part of it: a licence, or what
/// a system leaves in the folders it shows.
pub(crate) fn is_left_out(rel_path: &str) -> bool {
    let name = rel_path.rsplit('/').next().unwrap_or_default();
    never_travels(name) || is_junk_name(name)
}

/// Whether `inner`, from the folder of a folder game, is not the game: a
/// BIOS, or what Coverly keeps beside it (`Mods/`, `Saves/`…). The folder
/// of a PC game of an arcade is all its own.
pub(crate) fn is_aside(system: &str, inner: &str) -> bool {
    let mut pieces = inner.trim_start_matches('/').split('/');
    let first = pieces.next().unwrap_or_default();
    let name = pieces.next_back();
    !is_folder_per_game(system)
        && ((name.is_some() && FixedFolder::from_dir_name(first).is_some())
            || is_bios_name(name.unwrap_or(first)))
}

/// A device of the user: a console or a card, by the name they give it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Device {
    pub id: String,
    /// Kept only by Coverly: neither the volume nor its folder is renamed.
    pub nickname: String,
    /// A `SystemIcon` id or `handheld`.
    pub icon: String,
    pub profile_id: String,
    pub added_at: i64,
    pub storages: Vec<DeviceStorage>,
}

/// One card or folder of a device. `last_path` is shown, never trusted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeviceStorage {
    pub id: String,
    pub device_id: String,
    pub volume_id: String,
    pub volume_weak: bool,
    /// Another card with the same id was seen: it is always asked.
    pub volume_shared: bool,
    pub volume_serial: Option<u32>,
    pub volume_label: Option<String>,
    /// From the root of its volume.
    pub rel_path: String,
    pub last_path: PathBuf,
    pub sample: Vec<SampleFile>,
    /// It looks like the library and the user said it is another folder.
    pub apart_ok: bool,
    pub disk_total: Option<u64>,
    pub disk_free: Option<u64>,
    pub fat32: Option<bool>,
    /// Bytes of a block of its disk, at the last read.
    pub cluster: Option<u64>,
    /// `None`: not read since Coverly looks at it.
    pub art_place: Option<ArtPlace>,
    pub last_seen_at: Option<i64>,
    /// The last complete read.
    pub last_read_at: Option<i64>,
    /// Links it went past, from the storage: games may be behind them.
    pub skipped_links: Vec<String>,
    /// Folders beside the ones of the systems that no system claims: what is
    /// in them was not read. `None`: that read did not keep them.
    pub unknown_folders: Option<Vec<String>>,
    /// Whether the user wants Coverly's own file on it.
    pub card_want: CardWant,
    /// The id in that file, the last time.
    pub card_id: Option<String>,
    /// That id was seen in two cards.
    pub card_shared: bool,
    /// The last index this computer read from it or wrote on it.
    pub card_index: Option<Lineage>,
    /// It was in an Android device at a read, whichever frontend it has.
    /// `None`: not read since Coverly looks at it.
    pub android: Option<bool>,
    /// The first copy that the user said yes to (Unix seconds).
    pub accepted_at: Option<i64>,
}

impl DeviceStorage {
    /// It came in a copy of a library, without its volume, and the user has
    /// not said yet which card it is.
    pub fn is_imported(&self) -> bool {
        self.volume_id.is_empty()
    }
}

/// Where the frontend of a card keeps the covers (spec V18, V19).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArtPlace {
    Card,
    /// In the memory of the console, out of this card.
    Internal,
    Unknown,
}

impl ArtPlace {
    pub fn as_str(self) -> &'static str {
        match self {
            ArtPlace::Card => "card",
            ArtPlace::Internal => "internal",
            ArtPlace::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<ArtPlace> {
        [ArtPlace::Card, ArtPlace::Internal, ArtPlace::Unknown]
            .into_iter()
            .find(|p| p.as_str() == s)
    }

    /// Of the card at `root`. It reads names only, and the settings of ES-DE.
    pub(crate) fn of(profile: &Profile, root: &Path) -> ArtPlace {
        if profile.slots.is_empty() {
            ArtPlace::Unknown
        } else if art_is_here(profile, root) {
            ArtPlace::Card
        } else {
            ArtPlace::Internal
        }
    }
}

/// What the user said of keeping a file of Coverly's on a card (spec V10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CardWant {
    /// Not asked yet.
    Ask,
    On,
    Off,
}

impl CardWant {
    pub fn as_str(self) -> &'static str {
        match self {
            CardWant::Ask => "ask",
            CardWant::On => "on",
            CardWant::Off => "off",
        }
    }

    pub fn parse(s: &str) -> Option<CardWant> {
        [CardWant::Ask, CardWant::On, CardWant::Off]
            .into_iter()
            .find(|w| w.as_str() == s)
    }
}

/// Which index of a card: its number and SHA-1, and those of the ones it
/// comes from, the newest first (spec V45).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lineage {
    pub no: u64,
    pub sha1: String,
    pub from: Vec<(u64, String)>,
}

impl Lineage {
    /// It is the same index.
    pub fn is(&self, other: &Lineage) -> bool {
        (self.no, &self.sha1) == (other.no, &other.sha1)
    }

    /// `older` is one of those it comes from.
    pub fn comes_from(&self, older: &Lineage) -> bool {
        (self.from.iter()).any(|(no, sha1)| (*no, sha1) == (older.no, &older.sha1))
    }
}

/// A game file that helps to know its card again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SampleFile {
    /// From the storage.
    pub rel_path: String,
    pub size: u64,
    pub mtime_ns: i64,
}

/// What a folder of a device is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaceRole {
    Roms,
    Art,
    Gamelists,
    EmulatorData,
    /// Stored and shown; nothing opens or lists it (spec V6).
    Saves,
    /// As [`PlaceRole::Saves`].
    States,
}

impl PlaceRole {
    pub fn as_str(self) -> &'static str {
        match self {
            PlaceRole::Roms => "roms",
            PlaceRole::Art => "art",
            PlaceRole::Gamelists => "gamelists",
            PlaceRole::EmulatorData => "emulator-data",
            PlaceRole::Saves => "saves",
            PlaceRole::States => "states",
        }
    }

    pub fn parse(s: &str) -> Option<PlaceRole> {
        [
            PlaceRole::Roms,
            PlaceRole::Art,
            PlaceRole::Gamelists,
            PlaceRole::EmulatorData,
            PlaceRole::Saves,
            PlaceRole::States,
        ]
        .into_iter()
        .find(|r| r.as_str() == s)
    }
}

/// A folder of a device, from its storage (`""`: the storage itself).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub role: PlaceRole,
    /// Whose folder it is; `""` for the frontend.
    pub emulator: String,
    pub rel_path: String,
    pub by_user: bool,
}

/// Why a connected card cannot be told without asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AskWhy {
    /// It may be any of several.
    Alike,
    /// It has the games of one, but another id.
    OtherCard,
    /// Its id is known, and little of what was there is.
    ChangedALot {
        found: usize,
        sample: usize,
    },
    IdAndContentDisagree,
    /// Its id was seen in two cards.
    SharedId,
    /// Nothing to compare.
    Empty,
    /// It has Coverly's file of that card, in a place that is not its own.
    MaybeCopy,
    /// Its index is older than the one remembered: a copy from before.
    OlderCopy,
    /// Its index is newer, and does not come from the one remembered.
    OtherBranch,
    /// Its device came in a copy of a library: nobody has said on this
    /// computer which card it is.
    Imported,
}

/// Which card is it? `options` are the storages it may be.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Question {
    pub why: AskWhy,
    pub path: PathBuf,
    pub options: Vec<String>,
}

/// Why a folder cannot be a device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotAllowedWhy {
    NotAFolder,
    SystemRoot,
    Home,
    AppDir,
    /// The partition a console starts from.
    Boot,
    OtherDevice {
        device_id: String,
    },
}

/// Why an operation on a device failed. The messages name no file.
#[derive(Debug, thiserror::Error)]
pub enum DeviceError {
    #[error("no such device")]
    NotFound,
    #[error("the device is not connected")]
    NotConnected,
    #[error("it is not certain which card this is")]
    NeedsAnswer(Question),
    #[error("this is not that card")]
    NotTheSame,
    /// The card that was shown is not certain to be the one that is there.
    #[error("which card this is has to be asked again")]
    AskAgain,
    #[error("nothing can be written on that card")]
    ReadOnly,
    /// Folders of the device's own places that could not be read whole.
    #[error("the device could not be read whole")]
    /// `links`: the ones of them not read because a link is in the way.
    Incomplete {
        folders: Vec<String>,
        links: Vec<String>,
    },
    #[error("the card changed while it was read")]
    Changed,
    #[error("that folder is in your library")]
    IsLibrary,
    #[error("that folder looks like your library by another route")]
    LooksLikeLibrary { root_id: String },
    #[error("that folder cannot be a device")]
    NotAllowed(NotAllowedWhy),
    #[error("invalid device name")]
    BadName,
    #[error("that name is taken")]
    NameTaken,
    #[error("no such template")]
    NoTemplate,
    #[error("unknown frontend")]
    BadProfile,
    /// The folder as it was given.
    #[error("a folder of a device must be inside it")]
    BadFolder(String),
    /// A part with an answer it does not have, or single items for several
    /// games.
    #[error("that cannot be chosen")]
    BadChoice,
    /// An answer that is not one of those of that game, by its title.
    #[error("that is not an answer for {game}")]
    NotOffered { game: String },
    #[error("the games on screen are no longer those")]
    ChoiceChanged,
    /// A copy to it stopped halfway: it goes on, is undone or is closed first.
    #[error("the copy {job} to that card did not end")]
    Busy { job: String },
    /// A location has no room for what would come.
    #[error("not enough free space: {needed} bytes needed, {free} free")]
    NoSpace {
        root_id: String,
        needed: u64,
        free: u64,
    },
    /// Few of the files that the job left are on it.
    #[error("that copy was not made on this card: {there} of {of} files are there")]
    NotDoneHere { there: usize, of: usize },
    /// What a copy was going to copy cannot be read.
    #[error("the list of that copy cannot be read, so it cannot go on")]
    ListLost,
    /// To go on with a copy whose undo stopped would copy it again.
    #[error("that copy was being undone")]
    WasUndoing { job: String },
    /// Of an import from a card.
    #[error("that import ended already: there is nothing to go on with")]
    Ended { job: String },
    /// Other jobs wrote over the same folders after it.
    #[error("newer jobs changed the same folder: {}", .jobs.join(", "))]
    LaterJobs { jobs: Vec<String> },
    /// Another program, or another window of this one, is writing on it.
    #[error("something else is copying to that card")]
    Working,
    #[error("cancelled")]
    Cancelled,
    #[error("the journal of the copy: {0}")]
    Journal(#[from] WriteError),
    #[error(transparent)]
    Db(#[from] LibraryDbError),
    #[error("reading the device: {0}")]
    Io(#[from] std::io::Error),
}

impl From<CollectionError> for DeviceError {
    fn from(err: CollectionError) -> Self {
        match err {
            CollectionError::Db(e) => DeviceError::Db(e),
            // The rest are about changing a collection.
            _ => DeviceError::BadChoice,
        }
    }
}

impl From<rusqlite::Error> for DeviceError {
    fn from(err: rusqlite::Error) -> Self {
        DeviceError::Db(err.into())
    }
}

/// `rel` (from a table or the user) below `base`. Checked each time a path
/// is built, not only when it is stored, and each piece as it is joined: a
/// whole path that is fine may have one that leads out, as `a/C:/x` does
/// on Windows.
pub(crate) fn inside(base: &Path, rel: &str) -> Result<PathBuf, DeviceError> {
    let bad = || DeviceError::BadFolder(rel.to_string());
    if rel.starts_with('/') {
        return Err(bad());
    }
    let mut path = base.to_path_buf();
    for piece in rel.split('/').filter(|p| !p.is_empty()) {
        if !is_plain_name(piece) {
            return Err(bad());
        }
        path.push(piece);
    }
    Ok(path)
}

/// Why something of a device is not looked at.
#[derive(Debug)]
pub(crate) enum NoWay {
    /// The path is not one below the device.
    Bad,
    /// A link, or on Windows a junction, is there or on the way to it.
    Link,
    Io(io::Error),
}

impl From<io::Error> for NoWay {
    fn from(e: io::Error) -> Self {
        NoWay::Io(e)
    }
}

impl From<NoWay> for io::Error {
    fn from(e: NoWay) -> Self {
        match e {
            NoWay::Bad => io::Error::new(io::ErrorKind::InvalidInput, "not below the device"),
            NoWay::Link => io::Error::new(io::ErrorKind::PermissionDenied, "a link is in the way"),
            NoWay::Io(e) => e,
        }
    }
}

/// The one door to what is below `root`, the folder the user chose, which
/// may itself be behind a link: no link below it is followed, wherever it
/// leads. Asked just before each folder is listed and each file opened;
/// one put there in between is an accepted limit.
fn way(root: &Path, rel: &str) -> Result<(PathBuf, Metadata), NoWay> {
    inside(root, rel).map_err(|_| NoWay::Bad)?;
    let mut path = root.to_path_buf();
    let mut meta = fs::metadata(root)?;
    for piece in rel.split('/').filter(|p| !p.is_empty()) {
        path.push(piece);
        meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(NoWay::Link);
        }
    }
    Ok((path, meta))
}

/// The folder `rel` of a device.
pub(crate) fn real_dir(root: &Path, rel: &str) -> Result<PathBuf, NoWay> {
    match way(root, rel)? {
        (path, meta) if meta.is_dir() => Ok(path),
        _ => Err(NoWay::Io(io::ErrorKind::NotADirectory.into())),
    }
}

/// What is in the folder `rel` of a device.
pub(crate) fn list_dir(root: &Path, rel: &str) -> Result<ReadDir, NoWay> {
    Ok(fs::read_dir(real_dir(root, rel)?)?)
}

/// Whether the card has `rel` with those very letters: `Two` and `TWO` may
/// be two files of a Linux card, and are one of a FAT.
pub(crate) fn is_there_as(root: &Path, rel: &str) -> bool {
    let mut dir = String::new();
    rel.split('/').all(|piece| {
        let found = list_dir(root, &dir)
            .is_ok_and(|mut all| all.any(|e| e.is_ok_and(|e| e.file_name() == *piece)));
        dir = listing::join(&dir, piece);
        found
    })
}

/// The regular file `rel` of a device.
pub(crate) fn real_file(root: &Path, rel: &str) -> Result<(PathBuf, Metadata), NoWay> {
    match way(root, rel)? {
        (path, meta) if meta.is_file() => Ok((path, meta)),
        _ => Err(NoWay::Io(io::ErrorKind::InvalidInput.into())),
    }
}

/// Where a file to open is: on a device, or in the library, whose folders
/// are the user's own and may be links.
#[derive(Clone, Debug)]
pub(crate) enum Spot {
    Card { root: PathBuf, rel: String },
    Library(PathBuf),
}

impl Spot {
    pub(crate) fn card(root: &Path, rel: &str) -> Result<Spot, DeviceError> {
        inside(root, rel)?;
        Ok(Spot::Card {
            root: root.to_path_buf(),
            rel: rel.to_string(),
        })
    }

    pub(crate) fn library(root: &Path, rel: &str) -> Result<Spot, DeviceError> {
        Ok(Spot::Library(inside(root, rel)?))
    }

    /// Asked each time, for what is there now.
    pub(crate) fn file(&self) -> io::Result<(PathBuf, Metadata)> {
        match self {
            Spot::Card { root, rel } => Ok(real_file(root, rel)?),
            Spot::Library(path) => Ok((path.clone(), fs::symlink_metadata(path)?)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_checked_as_it_is_joined() {
        let base = Path::new("base");
        for rel in ["..", "a/../b", "a/..", "/a", "//a", ".", "a/./b", "a\0b"] {
            assert!(inside(base, rel).is_err(), "{rel:?}");
        }
        assert_eq!(inside(base, "").unwrap(), base);
        assert_eq!(inside(base, "a//b/").unwrap(), base.join("a").join("b"));
    }

    const ODD: [&str; 7] = [
        "a/C:/x",
        "a/C:",
        "C:x",
        r"a/\Windows",
        r"a/\\server\share",
        r"a\b",
        "a/b:c",
    ];

    #[cfg(windows)]
    #[test]
    fn a_piece_that_leads_out_is_refused() {
        for rel in ODD {
            assert!(inside(Path::new(r"E:\card"), rel).is_err(), "{rel}");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn a_piece_that_is_a_name_here_is_kept() {
        for rel in ODD {
            assert_eq!(
                inside(Path::new("/card"), rel).unwrap(),
                Path::new("/card").join(rel)
            );
        }
    }
}
