//! Who may be written on (devices spec V7, V8, V46). What the user said of
//! a card lets it be read. To write on it, unless it proves by itself which
//! one it is, they are asked again for each job, with the card held open
//! from before the question: another one in its place gets nothing.

use std::path::{Path, PathBuf};

use rusqlite::params;
use serde::Serialize;

use super::card_file::WriteEnv;
use super::card_store::{peek, PeekState};
use super::detect::probe;
use super::identity::{id_clue, is_there, resolve_storage, IdClue, StorageMatch, ENOUGH, PERCENT};
use super::kept::{confirm_answer, is_unconfirmed};
use super::places::check_copy_place;
use super::read::unix_now;
use super::watch::{CardHold, StorageWatch};
use super::{CardWant, DeviceError, DeviceStorage, NotAllowedWhy, SampleFile};
use crate::library::LibraryDb;

/// How long a question is good for, in seconds.
const GOOD_FOR: i64 = 10 * 60;
/// Games that the question names.
const NAMED: usize = 3;
/// Games looked for on the card to name some.
const LOOKED_FOR: usize = 200;

/// Whether a card says by itself which one it is, so well that it can be
/// written on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WriteProof {
    Proven,
    Ask,
}

/// What the question shows of the card that is there now.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CardFace {
    pub name: Option<String>,
    pub total: Option<u64>,
    pub free: Option<u64>,
    /// Up to three games, first the ones that no other card has.
    pub games: Vec<String>,
}

/// The card at the path of a storage, held, if it may be written on now
/// whoever wants it.
pub(super) struct OpenCard {
    pub path: PathBuf,
    pub hold: CardHold,
    /// It is known only because the user said so.
    pub answered: bool,
}

/// Where the storage is, whether only an answer says so.
fn place(
    db: &LibraryDb,
    storage: &str,
    env: &WriteEnv<'_>,
) -> Result<(PathBuf, bool), DeviceError> {
    match resolve_storage(db, env.resolver, storage, env.answers)? {
        StorageMatch::Sure { path, answered } => Ok((path, answered)),
        StorageMatch::Ask(question) => Err(DeviceError::NeedsAnswer(question)),
        StorageMatch::Offline => Err(DeviceError::NotConnected),
    }
}

pub(super) fn open_card(
    db: &LibraryDb,
    storage: &str,
    env: &WriteEnv<'_>,
) -> Result<OpenCard, DeviceError> {
    let (path, _) = place(db, storage, env)?;
    // From here on it is that disk, and it is asked again who it is.
    let hold = CardHold::of(env.resolver, &path).ok_or(DeviceError::NotConnected)?;
    open_held(db, storage, env, path, hold)
}

/// [`open_card`] of one that is held already.
fn open_held(
    db: &LibraryDb,
    storage: &str,
    env: &WriteEnv<'_>,
    path: PathBuf,
    hold: CardHold,
) -> Result<OpenCard, DeviceError> {
    let card = identified(db, storage, env, path, hold)?;
    if env.resolver.read_only(&card.path) == Some(true) {
        return Err(DeviceError::ReadOnly);
    }
    Ok(card)
}

/// The card at the path of a storage, held, to be read for as long as a job
/// takes: nothing is written on it, so it may be locked. It is no
/// [`WriteLeave`].
pub(super) fn hold_to_read(
    db: &LibraryDb,
    storage: &str,
    env: &WriteEnv<'_>,
) -> Result<OpenCard, DeviceError> {
    let (path, _) = place(db, storage, env)?;
    let hold = CardHold::of(env.resolver, &path).ok_or(DeviceError::NotConnected)?;
    identified(db, storage, env, path, hold)
}

/// The card held at `path` is the one of `storage`, and is none of the
/// library nor what a console starts from.
fn identified(
    db: &LibraryDb,
    storage: &str,
    env: &WriteEnv<'_>,
    path: PathBuf,
    hold: CardHold,
) -> Result<OpenCard, DeviceError> {
    let (again, answered) = place(db, storage, env)?;
    if again != path {
        return Err(DeviceError::NotConnected);
    }
    check_copy_place(db, env.resolver, env.forbidden, &path)?;
    let label = env.resolver.identity(&path).and_then(|v| v.label);
    let found = probe(&path, label.as_deref());
    if !hold.still_there(env.resolver) {
        return Err(DeviceError::NotConnected);
    }
    if found?.boot {
        return Err(DeviceError::NotAllowed(NotAllowedWhy::Boot));
    }
    Ok(OpenCard {
        path,
        hold,
        answered,
    })
}

/// The makers of these consoles write many cards from one image: two from
/// the box can have the same id and the same games. So the first copy is
/// always asked, and after it Coverly's own file has to be there.
fn proof(
    db: &LibraryDb,
    storage: &DeviceStorage,
    env: &WriteEnv<'_>,
    card: &OpenCard,
) -> Result<WriteProof, DeviceError> {
    let own_file = || {
        let found = peek(&card.path);
        found.state == PeekState::Ok
            && storage.card_id.is_some()
            && found.id.as_ref().map(|id| id.as_str()) == storage.card_id.as_deref()
    };
    let own_id = || {
        let serial = env.resolver.serial(&card.path);
        (env.resolver.identity(&card.path))
            .is_some_and(|v| id_clue(storage, &v, serial) == IdClue::Same)
    };
    let own_games = || {
        let sample = &storage.sample;
        let found = sample.iter().filter(|f| is_there(&card.path, f)).count();
        found >= ENOUGH && found * 100 >= sample.len() * PERCENT
    };
    let proven = !card.answered
        && storage.accepted_at.is_some()
        && storage.card_want == CardWant::On
        && !storage.card_shared
        && !storage.volume_shared
        && !is_unconfirmed(db, &storage.id)?
        && own_id()
        && own_file()
        && own_games();
    Ok(match proven {
        true => WriteProof::Proven,
        false => WriteProof::Ask,
    })
}

/// Games of the storage that are on the card now, whatever was there at the
/// last read.
fn games_there(db: &LibraryDb, storage: &str, path: &Path) -> Result<Vec<String>, DeviceError> {
    let mut query = db.conn().prepare_cached(
        "SELECT g.title, f.rel_path, f.size, f.mtime_ns,
                EXISTS (SELECT 1 FROM device_files o JOIN device_games og ON og.id = o.device_game_id
                        WHERE o.rel_path = f.rel_path AND o.size = f.size
                          AND og.storage_id <> g.storage_id) AS shared
         FROM device_games g JOIN device_files f ON f.device_game_id = g.id
         WHERE g.storage_id = ?1 AND g.missing_since IS NULL AND f.size > 0
         GROUP BY g.id ORDER BY shared, g.title LIMIT ?2",
    )?;
    let mut rows = query.query(params![storage, LOOKED_FOR as i64])?;
    let mut out: Vec<String> = Vec::new();
    while let Some(r) = rows.next()? {
        let title: String = r.get(0)?;
        let file = SampleFile {
            rel_path: r.get(1)?,
            size: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
            mtime_ns: r.get(3)?,
        };
        if !out.contains(&title) && is_there(path, &file) {
            out.push(title);
            if out.len() == NAMED {
                break;
            }
        }
    }
    Ok(out)
}

/// The question about a card, with the card held. While it is, the system
/// may refuse to eject it: it is for as long as the question is on screen.
#[derive(Debug)]
pub struct Asked {
    storage: String,
    path: PathBuf,
    hold: CardHold,
    proof: WriteProof,
    face: CardFace,
    since: i64,
}

/// Good for one job: it is not kept, and there is no other way to one than
/// [`Asked::accept`].
#[derive(Debug)]
pub struct WriteLeave {
    storage: String,
    path: PathBuf,
    hold: CardHold,
    said_yes: bool,
}

/// Looks at the card that is there for a job that is about to be offered.
/// It writes nothing.
pub fn ask_to_write(
    db: &LibraryDb,
    storage: &str,
    env: &WriteEnv<'_>,
) -> Result<Asked, DeviceError> {
    let stored = db.device_storage(storage)?;
    let card = open_card(db, storage, env)?;
    let proof = proof(db, &stored, env, &card)?;
    let space = env.resolver.space(&card.path);
    let face = CardFace {
        name: env.resolver.identity(&card.path).and_then(|v| v.label),
        total: space.map(|s| s.total),
        free: space.map(|s| s.free),
        games: games_there(db, storage, &card.path)?,
    };
    if !card.hold.still_there(env.resolver) {
        return Err(DeviceError::NotConnected);
    }
    Ok(Asked {
        storage: storage.to_string(),
        path: card.path,
        hold: card.hold,
        proof,
        face,
        since: unix_now(),
    })
}

impl Asked {
    pub fn proof(&self) -> WriteProof {
        self.proof
    }

    pub fn face(&self) -> &CardFace {
        &self.face
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The button was pressed; `said_yes`: to «is it this one?». It is
    /// [`DeviceError::AskAgain`] when the card that was shown left, however
    /// alike the one that is there now, and when nobody said yes to one that
    /// is not proven.
    pub fn accept(
        self,
        db: &mut LibraryDb,
        env: &WriteEnv<'_>,
        said_yes: bool,
    ) -> Result<WriteLeave, DeviceError> {
        let age = unix_now() - self.since;
        if !(0..=GOOD_FOR).contains(&age) || !self.hold.still_there(env.resolver) {
            return Err(DeviceError::AskAgain);
        }
        let stored = db.device_storage(&self.storage)?;
        let card = open_held(db, &self.storage, env, self.path, self.hold)?;
        if !said_yes && proof(db, &stored, env, &card)? != WriteProof::Proven {
            return Err(DeviceError::AskAgain);
        }
        if said_yes {
            confirm_answer(db, &self.storage, Some((env.resolver, &card.path)))?;
            db.conn().execute(
                "UPDATE device_storages SET accepted_at = COALESCE(accepted_at, ?2) WHERE id = ?1",
                params![self.storage, unix_now()],
            )?;
        }
        Ok(WriteLeave {
            storage: self.storage,
            path: card.path,
            hold: card.hold,
            said_yes,
        })
    }

    /// As if it had been asked `secs` before.
    #[doc(hidden)]
    #[cfg(feature = "test-util")]
    pub fn age(&mut self, secs: i64) {
        self.since -= secs;
    }
}

impl WriteLeave {
    pub fn storage(&self) -> &str {
        &self.storage
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The user said that it is this card, and not only its own proof.
    pub(super) fn said_yes(&self) -> bool {
        self.said_yes
    }

    /// Asked before each thing that is written, on the card of the question.
    pub fn watch<'a>(&self, env: &WriteEnv<'a>) -> StorageWatch<'a> {
        StorageWatch::holding(env.resolver, self.hold.clone())
    }
}
