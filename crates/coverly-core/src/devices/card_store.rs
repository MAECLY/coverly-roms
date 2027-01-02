//! Coverly's own file on a card, on the disk (devices spec V45, V46). Three
//! names in a folder of ours and no other: nothing here can touch a game, a
//! save or a file of anybody else.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::card_format::{
    identity_bytes, index_bytes, parse_head, parse_identity, parse_index, CardId, CardIndex, Head,
    Identity, IndexEntry, Parsed, HEAD, MOST_COMPRESSED,
};
use super::watch::StorageWatch;
use super::{real_dir, real_file, Lineage, NoWay};
use crate::cache::mtime_ns;
use crate::consoles::open_rom;
use crate::extras::ops::hide;
use crate::volumes::disk_space;

/// Coverly's own folder on a card (spec V45). It holds no games.
pub(crate) const OWN_DIR: &str = ".coverly";
/// What macOS puts beside a file it cannot mark otherwise.
const TWIN_MARK: [u8; 4] = [0x00, 0x05, 0x16, 0x07];
const TWIN_MOST: u64 = 65_536;
/// Left free on the card, for what its file system needs.
const SPARE: u64 = 256 * 1_024;
const IDENTITY_MOST: u64 = 65_536;
pub(super) const INDEX_MOST: u64 = MOST_COMPRESSED + HEAD as u64 + 1;
/// To know that an index is whole, whatever its days say.
const ANY_DAY: i64 = i64::MAX / 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardName {
    Identity,
    IndexA,
    IndexB,
}

impl CardName {
    const ALL: [CardName; 3] = [CardName::Identity, CardName::IndexA, CardName::IndexB];

    fn file(self) -> &'static str {
        match self {
            CardName::Identity => "card.coverly",
            CardName::IndexA => "index-a.coverly",
            CardName::IndexB => "index-b.coverly",
        }
    }

    fn rel(self) -> String {
        format!("{OWN_DIR}/{}", self.file())
    }

    fn most(self) -> u64 {
        match self {
            CardName::Identity => IDENTITY_MOST,
            _ => INDEX_MOST,
        }
    }
}

/// Why the file of a card was not written. None tells a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(rename_all = "kebab-case")]
pub enum CardFileError {
    #[error("the card is full")]
    Full,
    #[error("the card cannot be written on")]
    ReadOnly,
    /// It, or the disk at its path, is not there any more.
    #[error("the card left")]
    Left,
    /// Something that Coverly did not make has that name.
    #[error("there is a file that is not Coverly's in its place")]
    Foreign,
    #[error("a later version of Coverly wrote it")]
    Newer,
    /// Another computer wrote it since it was read.
    #[error("another computer wrote it since")]
    Moved,
    /// The user, or a cleaner, deleted it from the card.
    #[error("it was deleted from the card")]
    Gone,
    #[error("it is not certain that this is that card")]
    Unconfirmed,
    /// The user does not want it, or nobody asked.
    #[error("it is off for this card")]
    Off,
    #[error("that folder cannot have it")]
    NotAllowed,
    #[error("it could not be written")]
    Failed,
}

/// The three files of V45 and nothing else.
pub trait CardStore {
    /// At most `most` bytes from the start. `None`: it is not there.
    fn read(&self, name: CardName, most: u64) -> Result<Option<Vec<u8>>, CardFileError>;
    /// The whole file, new, and saved by the system.
    fn put(&mut self, name: CardName, bytes: &[u8]) -> Result<(), CardFileError>;
    fn delete(&mut self, name: CardName) -> Result<(), CardFileError>;
    /// The folder, if nothing is left in it. False: something is.
    fn close(&mut self) -> Result<bool, CardFileError>;
    fn free(&self) -> Option<u64>;
}

/// Where a write is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing is changed yet.
    Begin,
    /// The old file is not there any more.
    Deleted,
    Half,
    Written,
    /// Before it is read back.
    Saved,
}

/// Told each step; an error is one of the system at it.
#[cfg(feature = "test-util")]
pub type StepHook = Box<dyn FnMut(Step) -> io::Result<()>>;

#[cfg(feature = "test-util")]
thread_local! {
    static STEP: std::cell::RefCell<Option<StepHook>> = const { std::cell::RefCell::new(None) };
}

/// Test hook, for the calling thread. `None` clears it.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn set_step_hook(f: Option<StepHook>) {
    STEP.with(|c| *c.borrow_mut() = f);
}

/// Told each file before it is read; an error is one of the disk.
#[cfg(feature = "test-util")]
pub type ReadHook = Box<dyn FnMut(&Path) -> io::Result<()>>;

#[cfg(feature = "test-util")]
thread_local! {
    static READING: std::cell::RefCell<Option<ReadHook>> = const { std::cell::RefCell::new(None) };
}

/// Test hook, for the calling thread. `None` clears it.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn set_read_hook(f: Option<ReadHook>) {
    READING.with(|c| *c.borrow_mut() = f);
}

#[cfg(feature = "test-util")]
fn reading(path: &Path) -> io::Result<()> {
    READING.with(|c| c.borrow_mut().as_mut().map_or(Ok(()), |f| f(path)))
}

#[cfg(not(feature = "test-util"))]
fn reading(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(feature = "test-util")]
fn step(at: Step) -> io::Result<()> {
    STEP.with(|c| c.borrow_mut().as_mut().map_or(Ok(()), |f| f(at)))
}

#[cfg(not(feature = "test-util"))]
fn step(_: Step) -> io::Result<()> {
    Ok(())
}

pub struct DiskCard<'a> {
    root: PathBuf,
    /// Without one, it is only read.
    watch: Option<StorageWatch<'a>>,
}

impl<'a> DiskCard<'a> {
    pub fn to_read(root: &Path) -> DiskCard<'static> {
        DiskCard {
            root: root.to_path_buf(),
            watch: None,
        }
    }

    pub fn to_write(root: &Path, watch: StorageWatch<'a>) -> DiskCard<'a> {
        DiskCard {
            root: root.to_path_buf(),
            watch: Some(watch),
        }
    }

    fn may_write(&self) -> Result<&StorageWatch<'a>, CardFileError> {
        let watch = self.watch.as_ref().ok_or(CardFileError::Off)?;
        watch.may_write()?;
        Ok(watch)
    }

    /// The folder, if it is there. A link or a file in its place is not it.
    fn dir(&self) -> Result<Option<PathBuf>, CardFileError> {
        match real_dir(&self.root, OWN_DIR) {
            Ok(dir) => Ok(Some(dir)),
            Err(NoWay::Io(e)) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(NoWay::Io(e)) if e.kind() != ErrorKind::NotADirectory => Err(self
                .watch
                .as_ref()
                .map_or(CardFileError::Failed, |w| w.told(&e))),
            Err(_) => Err(CardFileError::Foreign),
        }
    }

    /// A regular file, if it is there, and its size.
    fn file(&self, name: CardName) -> Result<Option<(PathBuf, u64)>, CardFileError> {
        if self.dir()?.is_none() {
            return Ok(None);
        }
        match real_file(&self.root, &name.rel()) {
            Ok((path, meta)) => Ok(Some((path, meta.len()))),
            Err(NoWay::Io(e)) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(NoWay::Io(e)) if e.kind() != ErrorKind::InvalidInput => Err(self
                .watch
                .as_ref()
                .map_or(CardFileError::Failed, |w| w.told(&e))),
            Err(_) => Err(CardFileError::Foreign),
        }
    }

    /// The old file, which may be deleted.
    fn ours(&self, name: CardName) -> Result<Option<(PathBuf, u64)>, CardFileError> {
        let Some(file) = self.file(name)? else {
            return Ok(None);
        };
        match standing(self, name)? {
            Standing::Foreign => Err(CardFileError::Foreign),
            Standing::Newer => Err(CardFileError::Newer),
            _ => Ok(Some(file)),
        }
    }

    /// Writes the new file. What an error leaves of it is deleted, on the
    /// disk it began with and no other.
    fn create(
        &self,
        watch: &StorageWatch<'_>,
        path: &Path,
        bytes: &[u8],
    ) -> Result<(), CardFileError> {
        // `create_new`: nothing that is there is followed or written over.
        let mut file = (OpenOptions::new().write(true).create_new(true).open(path))
            .map_err(|e| watch.told(&e))?;
        let (first, rest) = bytes.split_at(bytes.len() / 2);
        let done = (file.write_all(first))
            .and_then(|()| step(Step::Half))
            .and_then(|()| file.write_all(rest))
            .and_then(|()| step(Step::Written))
            .and_then(|()| file.sync_all());
        drop(file);
        let why = match done {
            Ok(()) if watch.still_there() => return Ok(()),
            Ok(()) => CardFileError::Left,
            Err(e) => watch.told(&e),
        };
        if why != CardFileError::Left {
            let _ = fs::remove_file(path);
        }
        Err(why)
    }

    /// The four files macOS may leave beside ours.
    fn sweep(&self) {
        let own = CardName::ALL.map(|n| format!("{OWN_DIR}/._{}", n.file()));
        for rel in own.into_iter().chain([format!("._{OWN_DIR}")]) {
            let Ok((path, meta)) = real_file(&self.root, &rel) else {
                continue;
            };
            let mut start = [0; 4];
            let is_one = meta.len() < TWIN_MOST
                && File::open(&path).is_ok_and(|mut f| f.read_exact(&mut start).is_ok())
                && start == TWIN_MARK;
            if is_one && self.watch.as_ref().is_some_and(StorageWatch::still_there) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

/// So that the names are on the card too. Not every file system can.
fn save_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(dir) = File::open(dir) {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

impl CardStore for DiskCard<'_> {
    fn read(&self, name: CardName, most: u64) -> Result<Option<Vec<u8>>, CardFileError> {
        let Some((path, _)) = self.file(name)? else {
            return Ok(None);
        };
        let mut out = Vec::new();
        let read = reading(&path)
            .and_then(|()| open_rom(&path))
            .and_then(|f| f.take(most).read_to_end(&mut out));
        match read {
            Ok(_) => Ok(Some(out)),
            Err(e) => Err(self
                .watch
                .as_ref()
                .map_or(CardFileError::Failed, |w| w.told(&e))),
        }
    }

    fn put(&mut self, name: CardName, bytes: &[u8]) -> Result<(), CardFileError> {
        let watch = self.may_write()?;
        let old = self.ours(name)?;
        let free = watch
            .free()
            .map(|f| f + old.as_ref().map_or(0, |(_, size)| *size));
        if free.is_some_and(|f| f < bytes.len() as u64 + SPARE) {
            return Err(CardFileError::Full);
        }
        let told = |e: io::Error| watch.told(&e);
        let there = || match watch.still_there() {
            true => Ok(()),
            false => Err(CardFileError::Left),
        };
        step(Step::Begin).map_err(told)?;
        there()?;
        let dir = self.root.join(OWN_DIR);
        let made = self.dir()?.is_none();
        if made {
            fs::create_dir(&dir).map_err(told)?;
            hide(&dir);
        }
        if let Some((path, _)) = old {
            fs::remove_file(path).map_err(told)?;
        }
        step(Step::Deleted).map_err(told)?;
        there()?;
        let done = self.create(watch, &dir.join(name.file()), bytes);
        if done.is_err() && made && watch.still_there() {
            let _ = fs::remove_dir(&dir);
        }
        done?;
        save_dir(&dir);
        self.sweep();
        Ok(())
    }

    fn delete(&mut self, name: CardName) -> Result<(), CardFileError> {
        let watch = self.may_write()?;
        if let Some((path, _)) = self.ours(name)? {
            fs::remove_file(path).map_err(|e| watch.told(&e))?;
        }
        Ok(())
    }

    fn close(&mut self) -> Result<bool, CardFileError> {
        let watch = self.may_write()?;
        self.sweep();
        let gone = match self.dir() {
            Ok(None) => true,
            Ok(Some(dir)) => match fs::remove_dir(dir) {
                Ok(()) => true,
                Err(e) if e.kind() == ErrorKind::DirectoryNotEmpty => false,
                Err(e) => return Err(watch.told(&e)),
            },
            Err(CardFileError::Foreign) => false,
            Err(e) => return Err(e),
        };
        save_dir(&self.root);
        Ok(gone)
    }

    fn free(&self) -> Option<u64> {
        match &self.watch {
            Some(watch) => watch.free(),
            None => disk_space(&self.root).map(|s| s.free),
        }
    }
}

/// What has one of our names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    Missing,
    Whole,
    Damaged,
    Newer,
    Foreign,
}

fn look(store: &dyn CardStore, name: CardName) -> Result<Standing, CardFileError> {
    fn of<T>(parsed: &Parsed<T>) -> Standing {
        match parsed {
            Parsed::Ok(_) => Standing::Whole,
            Parsed::Damaged => Standing::Damaged,
            Parsed::Newer => Standing::Newer,
            Parsed::Foreign => Standing::Foreign,
        }
    }
    let bytes = store.read(name, name.most())?;
    Ok(bytes.map_or(Standing::Missing, |b| match name {
        CardName::Identity => of(&parse_identity(&b)),
        _ => of(&parse_index(&b, ANY_DAY)),
    }))
}

/// A cut can leave the size of a new file over old bytes of the card: those
/// are ours beside a whole index, which nobody else makes. So is a file that
/// the disk does not read any more.
fn standing(store: &dyn CardStore, name: CardName) -> Result<Standing, CardFileError> {
    let own = look(store, name);
    let beside = |other: CardName| other != name && look(store, other) == Ok(Standing::Whole);
    let in_doubt = matches!(own, Ok(Standing::Foreign) | Err(CardFileError::Failed));
    if in_doubt && (beside(CardName::IndexA) || beside(CardName::IndexB)) {
        return Ok(Standing::Damaged);
    }
    own
}

/// The whole copy with the highest number, if any, and whether both are.
#[derive(Debug, Default)]
pub struct Copies {
    pub newest: Option<(CardName, CardIndex)>,
    pub both: bool,
    /// One is of a later version of Coverly.
    pub newer: bool,
    /// Something that is not ours is in the place of one.
    pub foreign: bool,
}

/// What can be read of the index of that card, or of any: a copy with the
/// id of another one is as good as damaged.
pub fn read_copies(store: &dyn CardStore, card: Option<&CardId>, today: i64) -> Copies {
    let mut out = Copies::default();
    let mut whole = 0;
    for name in [CardName::IndexA, CardName::IndexB] {
        let index = match store.read(name, INDEX_MOST) {
            Ok(Some(bytes)) => parse_index(&bytes, today),
            Err(CardFileError::Foreign) => Parsed::Foreign,
            Ok(None) | Err(_) => continue,
        };
        match index {
            Parsed::Ok(index) if card.is_none_or(|id| *id == index.head.card) => {
                whole += 1;
                let last = (out.newest.as_ref()).is_none_or(|(_, n)| {
                    (n.head.line.no, &n.head.line.sha1)
                        < (index.head.line.no, &index.head.line.sha1)
                });
                if last {
                    out.newest = Some((name, index));
                }
            }
            Parsed::Newer => out.newer = true,
            Parsed::Foreign => out.foreign = true,
            Parsed::Ok(_) | Parsed::Damaged => {}
        }
    }
    out.both = whole == 2;
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeekState {
    Absent,
    Ok,
    Damaged,
    Newer,
    Foreign,
}

/// What the file at a folder says of itself, for the clues.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peek {
    pub state: PeekState,
    /// Of the identity, or of the index when there is none that can be read.
    pub id: Option<CardId>,
    pub identity: Option<Identity>,
    /// The first line with the highest number, of that card: not proven.
    pub head: Option<Head>,
}

/// Reads the identity and the first lines of the index, and no more.
pub fn peek(root: &Path) -> Peek {
    fn of<T>(
        read: Result<Option<Vec<u8>>, CardFileError>,
        parse: fn(&[u8]) -> Parsed<T>,
    ) -> Option<Parsed<T>> {
        match read {
            Ok(bytes) => bytes.map(|b| parse(&b)),
            Err(CardFileError::Foreign) => Some(Parsed::Foreign),
            Err(_) => Some(Parsed::Damaged),
        }
    }
    let store = DiskCard::to_read(root);
    let who = of(
        store.read(CardName::Identity, IDENTITY_MOST),
        parse_identity,
    );
    let heads =
        [CardName::IndexA, CardName::IndexB].map(|n| of(store.read(n, HEAD as u64), parse_head));
    let newer = matches!(who, Some(Parsed::Newer)) || heads.contains(&Some(Parsed::Newer));
    let foreign = matches!(who, Some(Parsed::Foreign)) || heads.contains(&Some(Parsed::Foreign));
    let nothing = who.is_none() && heads.iter().all(Option::is_none);
    let identity = match who {
        Some(Parsed::Ok(i)) => Some(i),
        _ => None,
    };
    let head = (heads.into_iter())
        .filter_map(|h| match h {
            Some(Parsed::Ok(h)) => Some(h),
            _ => None,
        })
        .filter(|h| identity.as_ref().is_none_or(|i| i.id == h.card))
        .max_by_key(|h| h.line.no);
    let id =
        (identity.as_ref().map(|i| i.id.clone())).or_else(|| head.as_ref().map(|h| h.card.clone()));
    let state = if nothing {
        PeekState::Absent
    } else if newer {
        PeekState::Newer
    } else if id.is_some() {
        PeekState::Ok
    } else if foreign {
        PeekState::Foreign
    } else {
        PeekState::Damaged
    };
    Peek {
        state,
        id,
        identity,
        head,
    }
}

/// The date of the last write and the bytes of the three files.
pub fn weigh(root: &Path) -> (Option<i64>, u64) {
    let store = DiskCard::to_read(root);
    let files = (CardName::ALL.into_iter()).filter_map(|n| store.file(n).ok()?);
    files.fold((None, 0), |(last, bytes), (path, size)| {
        let at = (fs::metadata(path).and_then(|m| m.modified()).ok())
            .map(|t| mtime_ns(t).div_euclid(1_000_000_000));
        (last.max(at), bytes + size)
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    /// It said that already.
    Same,
    New {
        line: Lineage,
        bytes: u64,
        /// How many files did not fit.
        left_out: usize,
    },
}

/// `known`: the index the caller took into its database, or wrote. A whole
/// one on the card that is neither that one nor one it comes from gives
/// [`CardFileError::Moved`].
pub fn write_index(
    store: &mut dyn CardStore,
    id: &CardId,
    known: Option<&Lineage>,
    files: &[IndexEntry],
    today: i64,
) -> Result<Written, CardFileError> {
    for name in [CardName::IndexA, CardName::IndexB] {
        match standing(store, name)? {
            Standing::Newer => return Err(CardFileError::Newer),
            Standing::Foreign => return Err(CardFileError::Foreign),
            _ => {}
        }
    }
    let base = read_copies(store, Some(id), today).newest;
    let is_known = base.as_ref().is_none_or(|(_, b)| {
        let b = &b.head.line;
        known.is_some_and(|k| k.is(b) || k.comes_from(b))
    });
    if !is_known {
        return Err(CardFileError::Moved);
    }
    let (bytes, line, left_out) = index_bytes(id, known, files);
    if let (Some((_, base)), Parsed::Ok(new)) = (&base, parse_index(&bytes, today)) {
        if base.files == new.files {
            return Ok(Written::Same);
        }
    }
    let name = match base {
        Some((CardName::IndexA, _)) => CardName::IndexB,
        _ => CardName::IndexA,
    };
    store.put(name, &bytes)?;
    step(Step::Saved).map_err(|_| CardFileError::Failed)?;
    match store.read(name, INDEX_MOST)? {
        Some(back) if back == bytes => Ok(Written::New {
            line,
            bytes: bytes.len() as u64,
            left_out,
        }),
        Some(_) => Err(CardFileError::Failed),
        None => Err(CardFileError::Left),
    }
}

/// Nothing is written when it says that already.
pub fn write_identity(store: &mut dyn CardStore, i: &Identity) -> Result<(), CardFileError> {
    let bytes = identity_bytes(i);
    if store.read(CardName::Identity, IDENTITY_MOST)? == Some(bytes.clone()) {
        return Ok(());
    }
    store.put(CardName::Identity, &bytes)
}

/// The three files, their twins and the folder. False: the folder has
/// something else and stays.
pub fn delete_all(store: &mut dyn CardStore) -> Result<bool, CardFileError> {
    // The whole ones last: they tell that the others are ours.
    let (whole, rest): (Vec<_>, Vec<_>) = (CardName::ALL.into_iter())
        .partition(|n| *n != CardName::Identity && look(store, *n) == Ok(Standing::Whole));
    if (rest.iter()).any(|n| look(store, *n) == Ok(Standing::Newer)) {
        return Err(CardFileError::Newer);
    }
    for name in rest.into_iter().chain(whole) {
        match store.delete(name) {
            Ok(()) | Err(CardFileError::Foreign) => {}
            Err(e) => return Err(e),
        }
    }
    store.close()
}
