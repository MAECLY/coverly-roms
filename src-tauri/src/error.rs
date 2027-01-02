//! Errors returned by IPC commands. They cross the bridge as
//! `{ "code": "<kebab-case>", "detail": … }` (no `detail` for unit
//! variants); the UI shows the i18n key `errors.<code>`. Codes are stable:
//! never rename one.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "code", content = "detail", rename_all = "kebab-case")]
pub enum IpcError {
    #[error("folder not found: {0}")]
    NotFound(String),
    #[error("not a folder: {0}")]
    NotAFolder(String),
    #[error("cannot read {0}")]
    Unreadable(String),
    #[error("no layout profile detected in {0}")]
    NoProfile(String),
    #[error("unknown layout profile `{0}`")]
    UnknownProfile(String),
    #[error("no library is open")]
    NoLibrary,
    #[error("the library was closed or reopened")]
    StaleLibrary,
    #[error("another library was opened meanwhile")]
    Superseded,
    #[error("unknown entry {0}")]
    UnknownEntry(u32),
    /// The game has no update or DLC at this index (part C D2).
    #[error("unknown child {0}")]
    UnknownChild(u32),
    #[error("no {0} image for this entry")]
    ArtMissing(String),
    #[error("art outside the library: {0}")]
    OutsideLibrary(String),
    #[error("image too large: {0} bytes")]
    ArtTooLarge(u64),
    #[error("{0}")]
    Io(String),
    #[error("cannot save settings: {0}")]
    Settings(String),
    #[error("a fill job is running")]
    JobRunning,
    #[error("there is no fill job")]
    NoJob,
    /// The plan would not write a single image.
    #[error("this plan writes nothing")]
    NothingToWrite,
    #[error("the fill job was replaced by a newer one")]
    StaleJob,
    #[error("bad request: {0}")]
    BadRequest(String),
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("network: {0}")]
    Network(String),
    /// An art source is down for now (its id): nothing is known about the
    /// game, and asking later may find it.
    #[error("{0} is not responding right now")]
    SourceDown(String),
    #[error("not a usable image: {0}")]
    BadImage(String),
    #[error("write denied: {0}")]
    WriteDenied(String),
    #[error("the disk is full")]
    DiskFull,
    #[error("file name not valid on FAT/exFAT: {0}")]
    NameInvalid(String),
    #[error("the library volume is gone: {0}")]
    VolumeGone(String),
    /// An undo that did the rest: these files stay where they are, and the
    /// job can be undone again.
    #[error("not undone yet: {0}")]
    UndoUnfinished(String),
    /// The same, with these files open in another program: they have to be
    /// closed first.
    #[error("not undone yet, open in another program: {0}")]
    UndoInUse(String),
    #[error("there is no credential store (keychain) on this system")]
    KeychainUnavailable,
    #[error("the keychain is locked")]
    KeychainLocked,
    #[error("access to the keychain was denied")]
    KeychainDenied,
    #[error("keychain error: {0}")]
    KeychainFailed(String),
    #[error("the update server could not be reached: {0}")]
    UpdateOffline(String),
    #[error("the update failed its signature check and was not installed: {0}")]
    UpdateSignature(String),
    /// The extras named by a handle are no longer what that listing showed
    /// (an older `rev`, or files changed on disk): list again (part D D22).
    #[error("the extras changed; list them again")]
    ExtrasChanged,
    /// The game's `extras.json` was written by a newer Coverly: view only
    /// (part D D5).
    #[error("extras.json was written by a newer Coverly")]
    ExtrasNewer,
    /// A name or tags the extras rules refuse; `why` is a kebab-case
    /// reason the webview renders (part D D1, D20).
    #[error("refused: {why}")]
    ExtrasRefused { why: String },
    #[error("no update is published for this channel and system: {0}")]
    UpdateUnavailable(String),
    #[error("this build has no update key")]
    UpdateNoKey,
    #[error("the update could not be installed: {0}")]
    UpdateFailed(String),
    #[error("check for updates first")]
    UpdateNotReady,
    #[error("cancelled")]
    Cancelled,
    #[error("that organise plan is no longer kept; plan again")]
    NoPlan,
    #[error("newer jobs wrote under this folder: {0}")]
    LaterJobs(String),
    /// Detail: `"<needed>/<free>"` bytes.
    #[error("not enough space (needed/free bytes): {0}")]
    NoSpace(String),
    #[error("that duplicates plan is no longer kept; look for duplicates again")]
    NoDedupePlan,
    /// The copies that stay on the screen are not the ones of the plan, so
    /// nothing is set aside.
    #[error("the duplicates plan changed; look at it again")]
    DedupePlanChanged,
    /// A group must keep one copy that does not move (a conflict has no
    /// keeper until you pick one; some copies may never stay).
    #[error("this group needs a copy that stays: {0}")]
    KeeperRequired(String),
    #[error("the duplicates folder is inside or around a system folder: {0}")]
    QuarantineInSystemFolder(String),
    /// The decided plan writes at least 10 GB to the target, or has huge
    /// items, and the request did not confirm every huge item and that
    /// many bytes (systems batch 3 D23, adjustments D16): the numbers the
    /// questions show. `huge` are asked one by one, `rest` is what every
    /// other item writes.
    #[error("would write {bytes} bytes to {volume}")]
    LargeTransfer {
        bytes: u64,
        items: usize,
        copies: bool,
        free: Option<u64>,
        volume: String,
        huge: Vec<coverly_core::organize::apply::HugeItem>,
        rest: u64,
    },
    /// The library database cannot be read; it is left as it is (library
    /// spec D2). `backup` is the newest copy «Restaurar copia» offers.
    #[error("the library database cannot be read")]
    LibraryCorrupt { backup: Option<BackupRef> },
    /// `backup` is the newest copy this version can open.
    #[error("the library database was written by a newer Coverly")]
    LibraryNewer { backup: Option<BackupRef> },
    #[error("the library database is busy")]
    LibraryBusy,
    #[error("a library already exists")]
    LibraryExists,
    /// A folder that cannot be a root; `why` is the kebab-case reason
    /// (`nested`, `system-root`, `home`, `app-dir`, `not-a-folder`).
    #[error("not a valid library folder: {why}")]
    RootInvalid { why: String },
    #[error("the root still holds games")]
    RootHasGames,
    #[error("that folder does not hold this root's games")]
    RootMismatch,
    #[error("the root is not connected or was not found")]
    RootMissing,
    #[error("two connected volumes hold this root")]
    RootAmbiguous,
    #[error("that folder is already part of the library")]
    SourceInsideLibrary,
    #[error("the library is inside that folder")]
    LibraryInsideSource,
    #[error("the root is read-only")]
    RootReadOnly,
    #[error("another import is running")]
    ImportRunning,
    /// An entry, job or undo on a location whose drive is not connected
    /// (library A.2 D28, D31): `volume` names the drive to connect.
    #[error("{volume} is not connected")]
    LocationOffline { volume: String },
    /// A paused job or an undo whose drive is back at another path
    /// (library A.2 D32, R3).
    #[error("{volume} is connected at another path ({path})")]
    LocationMoved { volume: String, path: String },
    /// «Actualizar ruta» on a location that is connected (A.2 D37).
    #[error("that location is already connected at {path}")]
    LocationOnline { path: String },
    /// «Actualizar ruta» to a folder without most of the location's games.
    #[error("that folder does not look like the location's folder")]
    LocationMismatch,
    /// «Añadir ubicación» on a folder that holds an offline location's
    /// games: update its path instead (A.2 D37).
    #[error("that folder looks like location {label}")]
    LocationMatches { id: String, label: String },
    /// A location whose folder takes no files.
    #[error("{label} cannot be written to")]
    LocationReadOnly { label: String },
    /// Nothing says that the disk at `path` is the one a job used, so it
    /// is not undone or resumed there (storage spec S20).
    #[error("the disk at {path} may not be the one this job used")]
    DiskUnconfirmed { path: String },
    /// A location that an import, a move or a paused one uses.
    #[error("an import or a move is using {label}")]
    LocationBusy { label: String },
    /// «Añadir ubicación» on a disk that has a location (storage spec
    /// S22): import the folder into it instead. `id` is empty while the
    /// library is being created.
    #[error("{label} already has a location at {path}")]
    DiskHasLocation {
        id: String,
        label: String,
        path: String,
    },
    /// «Empiezo de cero» on a folder that already has files (A.2 D41).
    #[error("that folder already has files")]
    StructureExists,
    /// A sheet field, qualifier or value that does not fit (tanda B §6.1):
    /// `detail` names the field.
    #[error("{0} does not take that value")]
    BadField(String),
    /// An external id of the wrong shape or kind (tanda B §6.4).
    #[error("{0} does not take that id")]
    BadExtId(String),
    /// A sheet edit on a game the library has not recorded (a folder
    /// opened with «Abrir carpeta», or not scanned yet).
    #[error("that game is not in the library")]
    NoGameId,
    /// The library's own art store is at its size cap (tanda B B13).
    #[error("the library's art store is full")]
    ArtStoreFull,
    /// A collection name that is empty, too long or holds control
    /// characters (tanda 3.3 §9.8).
    #[error("that name does not work for a collection")]
    BadCollectionName,
    /// Another collection already has that name (case and accents
    /// folded).
    #[error("a collection with that name already exists")]
    CollectionExists,
    /// A smart rule that does not parse or breaks a bound; `detail` says
    /// why.
    #[error("those rules are not valid: {0}")]
    BadRule(String),
    /// Favorites and Hidden cannot be renamed, deleted or given rules.
    #[error("Favorites and Hidden cannot be changed that way")]
    SystemCollection,
    /// Members of a smart collection follow its rule.
    #[error("only manual collections allow that")]
    NotManual,
    #[error("that collection has no rules")]
    NotSmart,
    #[error("that collection no longer exists")]
    UnknownCollection,
    /// An icon or colour outside the app's sets.
    #[error("that icon or color is not offered")]
    BadCollectionStyle,
    /// A game id the library does not have; `detail` is the id.
    #[error("that game is not in the library: {0}")]
    UnknownGame(String),
    /// An import file that is not in the chosen format; `detail` says why.
    #[error("that file is not in the chosen format: {0}")]
    ImportFormat(String),
    /// An import preview older than ten minutes, or unknown.
    #[error("the preview expired: open the file again")]
    ImportExpired,
    /// An undo id that was already used or trimmed.
    #[error("that change can no longer be undone")]
    UndoExpired,
    #[error("that shelf is not valid")]
    BadShelf,
    /// An export into a location or the app's own folders.
    #[error("Coverly does not write there")]
    ForbiddenDir,
    /// A tag name that is empty, too long or holds control characters
    /// (tanda C C2).
    #[error("that name does not work for a tag")]
    BadTagName,
    /// Another tag already has that name (case and accents folded).
    #[error("a tag with that name already exists")]
    TagExists,
    #[error("that tag no longer exists")]
    UnknownTag,
    /// More than 32 tags on a game, or 2 000 in the library.
    #[error("too many tags")]
    TooManyTags,
    /// A player-state value out of its bounds (tanda C C7).
    #[error("that value is not valid")]
    BadPlayValue,
    /// A variant key outside the seven (tanda C C5).
    #[error("that variant does not exist")]
    BadVariant,
    /// A service refused the user or the key (RetroAchievements, tanda D).
    #[error("the user or the key was refused")]
    BadKey,
    /// A service could not be reached (RetroAchievements, tanda D).
    #[error("the service could not be reached")]
    Offline,
    /// A service asked to slow down.
    #[error("the service asked to slow down")]
    RateLimited,
    /// No RetroAchievements account is connected (tanda D).
    #[error("no RetroAchievements account is connected")]
    NoRaAccount,
    /// The card of a device is not there (devices spec §14).
    #[error("the device is not connected")]
    DeviceNotConnected,
    /// Coverly cannot tell which card or folder it is: the user has to say.
    #[error("the device needs an answer")]
    DeviceNeedsAnswer,
    /// Folders of games that could not be read, so nothing was kept.
    #[error("the games of the device could not all be read")]
    /// `links`: the ones of them that are, or are behind, a link.
    DeviceIncomplete {
        folders: Vec<String>,
        links: Vec<String>,
    },
    /// The card was changed for another, or its files changed, meanwhile.
    #[error("the device changed while it was being read")]
    DeviceChanged,
    /// The games of a filter are not the ones that were on screen: none was
    /// chosen (devices spec §6).
    #[error("the games on screen are no longer those")]
    DeviceChoiceChanged,
    /// A template with that name is there already.
    #[error("a template with that name already exists")]
    DeviceTemplateExists,
    #[error("that folder is part of the library")]
    DeviceIsLibrary,
    /// A folder that cannot be a device; `why` is the kebab-case reason.
    #[error("that folder cannot be a device: {why}")]
    DeviceNotAllowed { why: String },
    /// A folder of a system or a place that does not fit the device.
    #[error("that folder does not fit the device")]
    DeviceBadFolder { folder: String },
    /// Coverly's own file on a card could not be deleted; `why` is the
    /// kebab-case reason.
    #[error("the file of the card: {why}")]
    DeviceCardFile { why: String },
    /// Many games are gone at once: nothing is concluded until the user
    /// says so.
    #[error("{missing} of {before} games are missing")]
    DeviceManyMissing { missing: usize, before: usize },
    /// Nothing can be written on the card (devices spec §11.4).
    #[error("nothing can be written on that card")]
    DeviceReadOnly,
    /// A copy to the device stopped halfway: it goes on, is undone or is
    /// closed before another one.
    #[error("a copy to that device did not end")]
    DeviceJobWaiting,
    /// What a copy was going to copy cannot be read: it is undone or closed.
    #[error("the list of that copy cannot be read")]
    DeviceListLost,
    /// To go on with a copy whose undo stopped would copy it again.
    #[error("that copy was being undone")]
    DeviceWasUndoing,
    /// A program has the card open; `by` is its name, when it is known.
    #[error("a program is using the card")]
    DeviceInUse { by: Option<String> },
    #[error("the card could not be ejected")]
    DeviceNotEjected,
    /// Its disk is not only of the card, or it is not known; `why` is the
    /// kebab-case reason.
    #[error("the disk of the card stays: {why}")]
    DeviceDiskStays { why: String },
    /// A library check is already running (tanda D §7.1).
    #[error("a check is already running")]
    Busy,
    /// A library copy is only imported into a new or empty library
    /// (tanda D T22).
    #[error("the library already has games")]
    LibraryNotEmpty,
    /// The library does not fit in one copy that could be imported again
    /// (tanda D T19); nothing was written.
    #[error("the library is too large for one copy: {0}")]
    ExportTooLarge(String),
    /// A game's file is not there, or cannot be read, with its location
    /// connected; `detail` is its path in the location.
    #[error("the file of that game cannot be read: {0}")]
    FileUnreadable(String),
}

impl From<coverly_core::sources::retroachievements::RaError> for IpcError {
    fn from(e: coverly_core::sources::retroachievements::RaError) -> Self {
        use coverly_core::sources::retroachievements::RaError as R;
        match e {
            R::NoAccount => IpcError::NoRaAccount,
            R::BadKey => IpcError::BadKey,
            R::Offline => IpcError::Offline,
            R::RateLimited => IpcError::RateLimited,
            R::Format => IpcError::Network("unexpected answer".into()),
            R::Net(m) => IpcError::Network(m),
        }
    }
}

impl From<coverly_core::library::export::ExportError> for IpcError {
    fn from(e: coverly_core::library::export::ExportError) -> Self {
        use coverly_core::library::export::ExportError as E;
        match e {
            E::NotEmpty => IpcError::LibraryNotEmpty,
            E::Newer { .. } => IpcError::LibraryNewer { backup: None },
            E::Format(why) => IpcError::ImportFormat(why),
            E::WindowsName(path) => IpcError::ImportFormat(format!("windows-name:{path}")),
            E::Expired => IpcError::ImportExpired,
            E::ForbiddenDir => IpcError::ForbiddenDir,
            E::TooLarge(what) => IpcError::ExportTooLarge(what),
            E::Io(m) => IpcError::Io(m),
            E::Db(e) => e.into(),
        }
    }
}

impl From<coverly_core::library::tags::TagError> for IpcError {
    fn from(e: coverly_core::library::tags::TagError) -> Self {
        use coverly_core::library::tags::TagError as T;
        match e {
            T::BadName => IpcError::BadTagName,
            T::Exists => IpcError::TagExists,
            T::Unknown => IpcError::UnknownTag,
            T::TooMany => IpcError::TooManyTags,
            T::UnknownGame(id) => IpcError::UnknownGame(id),
            T::LocationOffline(label) => IpcError::LocationOffline { volume: label },
            T::UndoExpired => IpcError::UndoExpired,
            T::NoLibrary => IpcError::NoLibrary,
            T::Db(e) => e.into(),
        }
    }
}

impl From<coverly_core::library::play::PlayError> for IpcError {
    fn from(e: coverly_core::library::play::PlayError) -> Self {
        use coverly_core::library::play::PlayError as P;
        match e {
            P::BadValue => IpcError::BadPlayValue,
            P::BadVariant => IpcError::BadVariant,
            P::UnknownGame(id) => IpcError::UnknownGame(id),
            P::LocationOffline(label) => IpcError::LocationOffline { volume: label },
            P::ImportFormat(why) => IpcError::ImportFormat(why),
            P::ImportExpired => IpcError::ImportExpired,
            P::UndoExpired => IpcError::UndoExpired,
            P::NoLibrary => IpcError::NoLibrary,
            P::Db(e) => e.into(),
        }
    }
}

impl From<coverly_core::library::collections::CollectionError> for IpcError {
    fn from(e: coverly_core::library::collections::CollectionError) -> Self {
        use coverly_core::library::collections::CollectionError as C;
        match e {
            C::BadName => IpcError::BadCollectionName,
            C::Exists => IpcError::CollectionExists,
            C::UnknownCollection => IpcError::UnknownCollection,
            C::SystemCollection => IpcError::SystemCollection,
            C::NotManual => IpcError::NotManual,
            C::NotSmart => IpcError::NotSmart,
            C::BadRule(why) => IpcError::BadRule(why),
            C::BadStyle => IpcError::BadCollectionStyle,
            C::UnknownGame(id) => IpcError::UnknownGame(id),
            C::LocationOffline(label) => IpcError::LocationOffline { volume: label },
            C::UndoExpired => IpcError::UndoExpired,
            C::BadShelf => IpcError::BadShelf,
            C::ImportFormat(why) => IpcError::ImportFormat(why),
            C::ForbiddenDir => IpcError::ForbiddenDir,
            C::NoLibrary => IpcError::NoLibrary,
            C::Db(e) => e.into(),
        }
    }
}

/// A library backup named by `library-corrupt` and `library-newer`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupRef {
    pub name: String,
    /// Unix seconds.
    pub created_at: i64,
}

impl From<coverly_core::library::BackupInfo> for BackupRef {
    fn from(b: coverly_core::library::BackupInfo) -> Self {
        BackupRef {
            name: b.name,
            created_at: b.created_at,
        }
    }
}

impl From<coverly_core::library::LibraryDbError> for IpcError {
    fn from(e: coverly_core::library::LibraryDbError) -> Self {
        use coverly_core::library::LibraryDbError as L;
        match e {
            L::Corrupt { newest_backup } => IpcError::LibraryCorrupt {
                backup: newest_backup.map(Into::into),
            },
            L::Newer { .. } => IpcError::LibraryNewer { backup: None },
            L::Busy => IpcError::LibraryBusy,
            L::Exists => IpcError::LibraryExists,
            L::BadName => IpcError::BadRequest("the library name is empty or too long".into()),
            L::RootInvalid(why) => IpcError::RootInvalid {
                why: why.as_str().into(),
            },
            L::RootHasGames => IpcError::RootHasGames,
            L::RootMismatch => IpcError::RootMismatch,
            L::RootMissing => IpcError::RootMissing,
            L::RootAmbiguous => IpcError::RootAmbiguous,
            L::UnknownProfile(id) => IpcError::UnknownProfile(id),
            L::SourceInsideLibrary => IpcError::SourceInsideLibrary,
            L::LibraryInsideSource => IpcError::LibraryInsideSource,
            L::RootReadOnly => IpcError::RootReadOnly,
            L::ImportRunning => IpcError::ImportRunning,
            L::NotFound => IpcError::BadRequest("unknown root, import or backup".into()),
            L::LocationOnline { path } => IpcError::LocationOnline {
                path: path.display().to_string(),
            },
            L::LocationOffline { label } => IpcError::LocationOffline { volume: label },
            L::LocationMatches { id, label } => IpcError::LocationMatches { id, label },
            L::LocationMoved { label, path } => IpcError::LocationMoved {
                volume: label,
                path: path.display().to_string(),
            },
            L::DiskUnconfirmed { path } => IpcError::DiskUnconfirmed {
                path: path.display().to_string(),
            },
            L::LocationReadOnly { label } => IpcError::LocationReadOnly { label },
            L::LocationBusy { label } => IpcError::LocationBusy { label },
            L::DiskHasLocation { id, label, path } => IpcError::DiskHasLocation {
                id,
                label,
                path: path.display().to_string(),
            },
            L::Io(m) => IpcError::Io(m),
        }
    }
}

impl From<coverly_core::organize::LargeTransfer> for IpcError {
    fn from(t: coverly_core::organize::LargeTransfer) -> Self {
        IpcError::LargeTransfer {
            bytes: t.bytes,
            items: t.items,
            copies: t.copies,
            free: t.free,
            volume: t.volume,
            huge: t.huge,
            rest: t.rest,
        }
    }
}

impl From<coverly_core::write::WriteError> for IpcError {
    fn from(e: coverly_core::write::WriteError) -> Self {
        use coverly_core::write::WriteError as W;
        match e {
            W::OutsideRoot(p) => IpcError::OutsideLibrary(p.display().to_string()),
            W::NameInvalid(n) => IpcError::NameInvalid(n),
            W::Denied(p) => IpcError::WriteDenied(p.display().to_string()),
            W::DiskFull => IpcError::DiskFull,
            W::NothingToUndo => IpcError::NothingToUndo,
            W::Unfinished { left, open, .. } if open.is_empty() => {
                IpcError::UndoUnfinished(some_of(left.iter().map(|(path, _)| path)))
            }
            W::Unfinished { open, .. } => IpcError::UndoInUse(some_of(open.iter())),
            W::InUse(p) => IpcError::UndoInUse(p.display().to_string()),
            other @ (W::DeviceJob(_) | W::NeedsDevice(_)) => {
                IpcError::BadRequest(other.to_string())
            }
            other @ (W::NotAFile(_)
            | W::NotEmpty(_)
            | W::CrossDevice(_)
            | W::Journal(_)
            | W::Io(_)) => IpcError::Io(other.to_string()),
        }
    }
}

/// The first files an undo left, and how many more there are.
fn some_of<'p>(left: impl ExactSizeIterator<Item = &'p std::path::PathBuf> + Clone) -> String {
    const NAMED: usize = 3;
    let named = left.clone().take(NAMED);
    let mut said: Vec<String> = named.map(|path| path.display().to_string()).collect();
    if left.len() > NAMED {
        said.push(format!("+{}", left.len() - NAMED));
    }
    said.join(", ")
}

/// The kebab-case wire name of a serialisable reason enum.
fn reason<T: Serialize>(r: &T) -> String {
    serde_json::to_value(r)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// The `extras-refused` reasons of viewing, opening and adding a file
/// (writes refuse with the core's name and tag reasons, D20): kebab-case,
/// rendered by the webview, never prose.
pub mod extras_refusal {
    /// A key or licence file: never opened, played or shown.
    pub const KEY_FILE: &str = "key-file";
    /// A symlink: listed, never followed or served.
    pub const LINK: &str = "link";
    /// Not played or shown in the app.
    pub const NOT_MEDIA: &str = "not-media";
    /// Not a text file the viewer shows.
    pub const NOT_TEXT: &str = "not-text";
    /// Only revealed in the file manager, never opened with another app.
    pub const REVEAL_ONLY: &str = "reveal-only";
    /// An OS drop already added, or too old.
    pub const DROP_EXPIRED: &str = "drop-expired";
    /// Every reason above but [`LINK`] (a write's reason too).
    pub const ACCESS: [&str; 5] = [KEY_FILE, NOT_MEDIA, NOT_TEXT, REVEAL_ONLY, DROP_EXPIRED];
}

/// An Extras write refused or failed (part D D1, D5, D8, D20, D22): names
/// and tags reach the webview as kebab-case reasons, never as prose.
impl From<coverly_core::extras::ops::ExtrasError> for IpcError {
    fn from(e: coverly_core::extras::ops::ExtrasError) -> Self {
        use coverly_core::extras::ops::ExtrasError as E;
        let refused = |why: &str| IpcError::ExtrasRefused { why: why.into() };
        match e {
            E::IndexNewer => IpcError::ExtrasNewer,
            E::Changed => IpcError::ExtrasChanged,
            E::IndexUnreadable => refused("index-unreadable"),
            E::Name(r) => IpcError::ExtrasRefused { why: reason(&r) },
            E::Tags(r) => IpcError::ExtrasRefused {
                why: format!("tags-{}", reason(&r)),
            },
            E::NoTrash => refused("no-trash"),
            E::TooMany => refused("too-many"),
            E::NoSpace { needed, free } => IpcError::NoSpace(format!("{needed}/{free}")),
            E::Link(_) => refused(extras_refusal::LINK),
            E::OutsideExtras(p) => IpcError::OutsideLibrary(p.display().to_string()),
            E::Cancelled => IpcError::Cancelled,
            E::Write(w) => w.into(),
        }
    }
}

impl From<coverly_core::fill::ArtError> for IpcError {
    fn from(e: coverly_core::fill::ArtError) -> Self {
        use coverly_core::fill::ArtError as A;
        match e {
            A::NoSlot | A::UnknownSource(_) | A::BadQuery => IpcError::BadRequest(e.to_string()),
            A::Source(m) | A::Paused(m) => IpcError::Network(m),
            A::NotResponding(source) => IpcError::SourceDown(source),
            A::Image(i) => IpcError::BadImage(i.to_string()),
            A::Write(w) => w.into(),
        }
    }
}

/// Never carries a stored value: only what went wrong.
impl From<coverly_core::credentials::CredentialError> for IpcError {
    fn from(e: coverly_core::credentials::CredentialError) -> Self {
        use coverly_core::credentials::CredentialError as C;
        match e {
            C::Unavailable => IpcError::KeychainUnavailable,
            C::Locked => IpcError::KeychainLocked,
            C::Denied => IpcError::KeychainDenied,
            C::Failed(m) => IpcError::KeychainFailed(m),
            C::BadValue => {
                IpcError::BadRequest("the value is too long or holds control characters".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coverly_core::write::WriteError;

    #[test]
    fn write_errors_keep_their_meaning() {
        assert_eq!(IpcError::from(WriteError::DiskFull), IpcError::DiskFull);
        assert_eq!(
            IpcError::from(WriteError::NothingToUndo),
            IpcError::NothingToUndo
        );
        assert!(matches!(
            IpcError::from(WriteError::Denied("/sd/x.png".into())),
            IpcError::WriteDenied(_)
        ));
        let left = |n: usize| WriteError::Unfinished {
            denied: None,
            done: 9,
            left: (1..=n)
                .map(|i| (format!("/sd/{i}.gb").into(), "gone".to_string()))
                .collect(),
            open: Vec::new(),
        };
        assert_eq!(
            IpcError::from(WriteError::Unfinished {
                denied: None,
                done: 0,
                left: vec![
                    ("/sd/1.gb".into(), "waits".into()),
                    ("/sd/2.gb".into(), "open".into())
                ],
                open: vec!["/sd/2.gb".into()],
            }),
            IpcError::UndoInUse("/sd/2.gb".into())
        );
        assert_eq!(
            IpcError::from(left(1)),
            IpcError::UndoUnfinished("/sd/1.gb".into())
        );
        assert_eq!(
            IpcError::from(left(5)),
            IpcError::UndoUnfinished("/sd/1.gb, /sd/2.gb, /sd/3.gb, +2".into())
        );
        assert!(matches!(
            IpcError::from(WriteError::CrossDevice("/sd/x.gba".into())),
            IpcError::Io(_)
        ));
        assert!(matches!(
            IpcError::from(coverly_core::fill::ArtError::BadQuery),
            IpcError::BadRequest(_)
        ));
        use coverly_core::credentials::CredentialError as C;
        assert_eq!(
            IpcError::from(C::Unavailable),
            IpcError::KeychainUnavailable
        );
        assert_eq!(IpcError::from(C::Locked), IpcError::KeychainLocked);
        assert_eq!(IpcError::from(C::Denied), IpcError::KeychainDenied);
        assert_eq!(
            serde_json::to_value(IpcError::from(C::Denied)).unwrap(),
            serde_json::json!({ "code": "keychain-denied" })
        );
        assert!(matches!(
            IpcError::from(C::BadValue),
            IpcError::BadRequest(_)
        ));
        assert_eq!(
            serde_json::to_value(IpcError::from(C::Failed("denied".into()))).unwrap(),
            serde_json::json!({ "code": "keychain-failed", "detail": "denied" })
        );
        assert_eq!(
            serde_json::to_value(IpcError::UnknownChild(3)).unwrap(),
            serde_json::json!({ "code": "unknown-child", "detail": 3 })
        );
        assert_eq!(
            serde_json::to_value(IpcError::ExtrasChanged).unwrap(),
            serde_json::json!({ "code": "extras-changed" })
        );
        assert_eq!(
            serde_json::to_value(IpcError::ExtrasNewer).unwrap(),
            serde_json::json!({ "code": "extras-newer" })
        );
        assert_eq!(
            serde_json::to_value(IpcError::ExtrasRefused {
                why: "taken".into()
            })
            .unwrap(),
            serde_json::json!({ "code": "extras-refused", "detail": { "why": "taken" } })
        );
        {
            use coverly_core::extras::ops::ExtrasError as E;
            use coverly_core::extras::{NameRefusal, TagRefusal};
            let why = |e: E| match IpcError::from(e) {
                IpcError::ExtrasRefused { why } => why,
                other => panic!("{other:?}"),
            };
            assert_eq!(why(E::Name(NameRefusal::PathTooLong)), "path-too-long");
            assert_eq!(why(E::Name(NameRefusal::Taken)), "taken");
            assert_eq!(why(E::Tags(TagRefusal::TooLong)), "tags-too-long");
            assert_eq!(why(E::NoTrash), "no-trash");
            assert_eq!(why(E::IndexUnreadable), "index-unreadable");
            assert_eq!(IpcError::from(E::Changed), IpcError::ExtrasChanged);
            assert_eq!(IpcError::from(E::IndexNewer), IpcError::ExtrasNewer);
            assert_eq!(
                IpcError::from(E::NoSpace {
                    needed: 8192,
                    free: 4096
                }),
                IpcError::NoSpace("8192/4096".into())
            );
        }
        let json = serde_json::to_value(IpcError::JobRunning).unwrap();
        assert_eq!(json, serde_json::json!({ "code": "job-running" }));
        assert_eq!(
            serde_json::to_value(IpcError::NoPlan).unwrap(),
            serde_json::json!({ "code": "no-plan" })
        );
        assert_eq!(
            serde_json::to_value(IpcError::Cancelled).unwrap(),
            serde_json::json!({ "code": "cancelled" })
        );
        assert_eq!(
            serde_json::to_value(IpcError::NoSpace("2000/1000".into())).unwrap(),
            serde_json::json!({ "code": "no-space", "detail": "2000/1000" })
        );
        assert_eq!(
            serde_json::to_value(IpcError::LaterJobs("a, b".into())).unwrap(),
            serde_json::json!({ "code": "later-jobs", "detail": "a, b" })
        );
        assert_eq!(
            serde_json::to_value(IpcError::NoDedupePlan).unwrap(),
            serde_json::json!({ "code": "no-dedupe-plan" })
        );
        assert_eq!(
            serde_json::to_value(IpcError::DedupePlanChanged).unwrap(),
            serde_json::json!({ "code": "dedupe-plan-changed" })
        );
        assert_eq!(
            serde_json::to_value(IpcError::KeeperRequired("group 4".into())).unwrap(),
            serde_json::json!({ "code": "keeper-required", "detail": "group 4" })
        );
        assert_eq!(
            serde_json::to_value(IpcError::QuarantineInSystemFolder("/sd/ROMS/GB".into())).unwrap(),
            serde_json::json!({ "code": "quarantine-in-system-folder", "detail": "/sd/ROMS/GB" })
        );
        let large = IpcError::LargeTransfer {
            bytes: 187_420_000_000,
            items: 3,
            copies: true,
            free: None,
            volume: "TinyExt".into(),
            huge: Vec::new(),
            rest: 187_420_000_000,
        };
        assert_eq!(
            large.to_string(),
            "would write 187420000000 bytes to TinyExt"
        );
        assert_eq!(
            serde_json::to_value(large).unwrap(),
            serde_json::json!({
                "code": "large-transfer",
                "detail": {
                    "bytes": 187_420_000_000u64,
                    "items": 3,
                    "copies": true,
                    "free": null,
                    "volume": "TinyExt",
                    "huge": [],
                    "rest": 187_420_000_000u64,
                }
            })
        );
    }
}
