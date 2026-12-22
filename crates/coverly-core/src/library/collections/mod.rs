//! Collections of the library (tanda 3.3): manual lists, smart rules and
//! the two system collections (Favoritos, Ocultos), kept in the library
//! database by stable game id (K1), the Vitrina shelves, and the exchange
//! with ES-DE and RetroArch.

pub mod evaluate;
pub mod exchange;
pub mod facts;
pub mod model;
pub mod rule;
pub mod store;

pub use facts::{GameFacts, IntegrityFacts, PlayFacts, RaFacts};
pub use model::{
    check_color, check_icon, name_norm, validate_collection_name, Collection, CollectionKind,
    CollectionSort, SortDir, SortField, SystemKey, COLLECTION_COLORS, COLLECTION_ICONS,
};
pub use rule::{
    ArtFacts, Clause, ClauseValues, Eval, Rule, RuleField, Subject, ACHIEVEMENT_VALUES,
    INTEGRITY_VALUES,
};
pub use store::{CollectionPatch, NewCollection, ShelfRow};

use super::LibraryDbError;

/// Why a collection operation failed. No user-facing text: the CLI and
/// the app render [`CollectionError::code`].
#[derive(Debug, thiserror::Error)]
pub enum CollectionError {
    #[error("invalid collection name")]
    BadName,
    #[error("a collection with that name already exists")]
    Exists,
    #[error("no such collection")]
    UnknownCollection,
    #[error("system collections cannot be changed that way")]
    SystemCollection,
    #[error("only manual collections allow that")]
    NotManual,
    #[error("that collection has no rule")]
    NotSmart,
    #[error("invalid rule: {0}")]
    BadRule(String),
    #[error("invalid icon or colour")]
    BadStyle,
    #[error("unknown game {0}")]
    UnknownGame(String),
    #[error("{0} is not connected")]
    LocationOffline(String),
    #[error("that change can no longer be undone")]
    UndoExpired,
    #[error("invalid shelf")]
    BadShelf,
    #[error("the file is not in the chosen format: {0}")]
    ImportFormat(String),
    #[error("that folder cannot hold an export")]
    ForbiddenDir,
    #[error("there is no library")]
    NoLibrary,
    #[error(transparent)]
    Db(#[from] LibraryDbError),
}

impl CollectionError {
    /// The stable error code shared by the app and the CLI.
    pub fn code(&self) -> &'static str {
        match self {
            CollectionError::BadName => "bad-collection-name",
            CollectionError::Exists => "collection-exists",
            CollectionError::UnknownCollection => "unknown-collection",
            CollectionError::SystemCollection => "system-collection",
            CollectionError::NotManual => "not-manual",
            CollectionError::NotSmart => "not-smart",
            CollectionError::BadRule(_) => "bad-rule",
            CollectionError::BadStyle => "bad-collection-style",
            CollectionError::UnknownGame(_) => "unknown-game",
            CollectionError::LocationOffline(_) => "location-offline",
            CollectionError::UndoExpired => "undo-expired",
            CollectionError::BadShelf => "bad-shelf",
            CollectionError::ImportFormat(_) => "import-format",
            CollectionError::ForbiddenDir => "forbidden-dir",
            CollectionError::NoLibrary => "no-library",
            CollectionError::Db(LibraryDbError::Busy) => "library-busy",
            CollectionError::Db(_) => "io",
        }
    }
}

impl From<rusqlite::Error> for CollectionError {
    fn from(e: rusqlite::Error) -> Self {
        CollectionError::Db(e.into())
    }
}

impl From<serde_json::Error> for CollectionError {
    fn from(e: serde_json::Error) -> Self {
        CollectionError::Db(e.into())
    }
}
