//! The user's consoles and cards (devices spec, block 4): what is on each
//! one, compared game by game with the library. Nothing here writes on a
//! device, not even a date, and only its own places are ever listed.

pub mod compare;
pub mod dates;
pub mod detect;
pub mod evidence;
pub mod gather;
pub mod identity;
pub mod kept;
pub mod listing;
pub mod pairs;
pub mod places;
pub mod read;
pub mod store;
pub mod view;
pub mod whole;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::library::LibraryDbError;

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
    pub last_seen_at: Option<i64>,
    /// The last complete read.
    pub last_read_at: Option<i64>,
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
    OtherDevice { device_id: String },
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
    /// Folders of the device's own places that could not be read whole.
    #[error("the device could not be read whole")]
    Incomplete { folders: Vec<String> },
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
    #[error("unknown frontend")]
    BadProfile,
    /// The folder as it was given.
    #[error("a folder of a device must be inside it")]
    BadFolder(String),
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Db(#[from] LibraryDbError),
    #[error("reading the device: {0}")]
    Io(#[from] std::io::Error),
}

impl From<rusqlite::Error> for DeviceError {
    fn from(err: rusqlite::Error) -> Self {
        DeviceError::Db(err.into())
    }
}

/// `rel` (from a table or the user) below `base`. Checked each time a path
/// is built, not only when it is stored.
pub(crate) fn inside(base: &Path, rel: &str) -> Result<PathBuf, DeviceError> {
    if !crate::library::export::stays_inside(rel, rel.is_empty()) {
        return Err(DeviceError::BadFolder(rel.to_string()));
    }
    Ok(rel
        .split('/')
        .filter(|c| !c.is_empty())
        .fold(base.to_path_buf(), |p, c| p.join(c)))
}
