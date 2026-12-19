//! Player state per game (tanda C spec C7, C8, C12): status, own rating,
//! notes, play time, last played and play count, one row per field and
//! source with the person's edits winning; and the read-only imports of
//! play data from RetroArch and ES-DE (C9–C11).

use super::collections::CollectionError;
use super::LibraryDbError;

/// Why a player-state, variant or play-import operation failed. No
/// user-facing text: the app and the CLI render [`PlayError::code`].
#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    #[error("invalid value")]
    BadValue,
    #[error("unknown variant")]
    BadVariant,
    #[error("unknown game {0}")]
    UnknownGame(String),
    #[error("{0} is not connected")]
    LocationOffline(String),
    #[error("the file is not in the chosen format: {0}")]
    ImportFormat(String),
    #[error("that preview has expired")]
    ImportExpired,
    #[error("that change can no longer be undone")]
    UndoExpired,
    #[error("there is no library")]
    NoLibrary,
    #[error(transparent)]
    Db(#[from] LibraryDbError),
}

impl PlayError {
    /// The stable error code shared by the app and the CLI.
    pub fn code(&self) -> &'static str {
        match self {
            PlayError::BadValue => "bad-play-value",
            PlayError::BadVariant => "bad-variant",
            PlayError::UnknownGame(_) => "unknown-game",
            PlayError::LocationOffline(_) => "location-offline",
            PlayError::ImportFormat(_) => "import-format",
            PlayError::ImportExpired => "import-expired",
            PlayError::UndoExpired => "undo-expired",
            PlayError::NoLibrary => "no-library",
            PlayError::Db(LibraryDbError::Busy) => "library-busy",
            PlayError::Db(_) => "io",
        }
    }
}

impl From<rusqlite::Error> for PlayError {
    fn from(e: rusqlite::Error) -> Self {
        PlayError::Db(e.into())
    }
}

impl From<serde_json::Error> for PlayError {
    fn from(e: serde_json::Error) -> Self {
        PlayError::Db(e.into())
    }
}

impl From<CollectionError> for PlayError {
    fn from(e: CollectionError) -> Self {
        match e {
            CollectionError::LocationOffline(v) => PlayError::LocationOffline(v),
            CollectionError::UnknownGame(g) => PlayError::UnknownGame(g),
            CollectionError::NoLibrary => PlayError::NoLibrary,
            CollectionError::ImportFormat(m) => PlayError::ImportFormat(m),
            CollectionError::Db(d) => PlayError::Db(d),
            other => PlayError::Db(LibraryDbError::Io(other.to_string())),
        }
    }
}
