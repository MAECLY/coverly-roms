//! The only door to write on a card (devices spec V10, V45, V46): Coverly's
//! own file, with the leave of the user, on the card that it is of.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use rusqlite::TransactionBehavior;
use serde::Serialize;

use super::card_format::{parse_index, CardId, CardIndex, Identity, IndexEntry, Parsed};
use super::card_store::{
    delete_all, peek, read_copies, weigh, write_identity, write_index, CardFileError, CardName,
    CardStore, DiskCard, Peek, PeekState, Written, INDEX_MOST,
};
use super::identity::Answers;
use super::kept::{index_entries, is_unconfirmed, set_card};
use super::leave::open_card;
use super::read::unix_now;
use super::watch::StorageWatch;
use super::{CardWant, DeviceError, DeviceStorage};
use crate::library::{ForbiddenDirs, LibraryDb};
use crate::organize::file_system_is_fat32;
use crate::volumes::VolumeResolver;

#[derive(Clone, Copy)]
pub struct WriteEnv<'a> {
    pub resolver: &'a dyn VolumeResolver,
    pub answers: &'a Answers,
    pub forbidden: &'a ForbiddenDirs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Not if the user deleted it from the card.
    Update,
    /// They asked for it.
    Create,
}

/// What the database says is not told: it may name a file.
fn failed(_: impl Into<DeviceError>) -> CardFileError {
    CardFileError::Failed
}

/// The card, if it may be written on now, whoever wants it.
fn gate<'a>(
    db: &LibraryDb,
    storage_id: &str,
    env: &WriteEnv<'a>,
) -> Result<(PathBuf, StorageWatch<'a>), CardFileError> {
    let card = open_card(db, storage_id, env).map_err(|e| match e {
        DeviceError::NeedsAnswer(_) => CardFileError::Unconfirmed,
        DeviceError::NotConnected => CardFileError::Left,
        DeviceError::ReadOnly => CardFileError::ReadOnly,
        DeviceError::Db(_) | DeviceError::Io(_) | DeviceError::NotFound => CardFileError::Failed,
        _ => CardFileError::NotAllowed,
    })?;
    if card.answered || is_unconfirmed(db, storage_id).map_err(failed)? {
        return Err(CardFileError::Unconfirmed);
    }
    let watch = StorageWatch::holding(env.resolver, card.hold);
    watch.may_write()?;
    Ok((card.path, watch))
}

/// What is there may be written over.
fn ours(found: &Peek) -> Result<(), CardFileError> {
    match found.state {
        PeekState::Newer => Err(CardFileError::Newer),
        PeekState::Foreign => Err(CardFileError::Foreign),
        PeekState::Absent | PeekState::Ok | PeekState::Damaged => Ok(()),
    }
}

/// The identity to write, unless the one there says the same. The size that
/// another system noted stays: each counts in its own way.
fn new_identity(found: &Peek, id: &CardId, path: &Path, env: &WriteEnv) -> Option<Identity> {
    let mount = env.resolver.identity(path)?.mount;
    let new = Identity {
        id: id.clone(),
        total: env.resolver.space(&mount).map(|s| s.total),
        fat32: Some(file_system_is_fat32(path)),
        os: std::env::consts::OS.to_string(),
    };
    let stays = (found.identity.as_ref()).is_some_and(|i| i.id == *id && i.os != new.os);
    (!stays).then_some(new)
}

/// After a complete read. The only function that writes on a card.
pub fn update_card_file(
    db: &mut LibraryDb,
    storage_id: &str,
    how: How,
    env: &WriteEnv,
) -> Result<Written, CardFileError> {
    let storage = db.device_storage(storage_id).map_err(failed)?;
    if storage.card_want != CardWant::On {
        return Err(CardFileError::Off);
    }
    let (path, watch) = gate(db, storage_id, env)?;
    let found = peek(&path);
    ours(&found)?;
    if found.state == PeekState::Absent && storage.card_id.is_some() && how == How::Update {
        return Err(CardFileError::Gone);
    }
    let of_others: Vec<String> = (db.devices().map_err(failed)?.into_iter())
        .flat_map(|d| d.storages)
        .filter(|s| s.id != storage_id)
        .filter_map(|s| s.card_id)
        .collect();
    let is_free = |id: &CardId| !of_others.iter().any(|o| o == id.as_str());
    let own = storage.card_id.as_deref().and_then(CardId::parse);
    // The file came with the games of another card.
    let copied = found.id.clone().filter(|id| !is_free(id));
    let id = (found.id.clone().or_else(|| own.clone()))
        .filter(is_free)
        .unwrap_or_else(CardId::random);
    let known = storage.card_index.filter(|_| own.as_ref() == Some(&id));
    let files = index_entries(db, storage_id).map_err(failed)?;

    let mut store = DiskCard::to_write(&path, watch);
    if copied.is_some() {
        store.delete(CardName::IndexA)?;
        store.delete(CardName::IndexB)?;
    }
    if let Some(identity) = new_identity(&found, &id, &path, env) {
        write_identity(&mut store, &identity)?;
    }
    let today = unix_now().div_euclid(86_400);
    let written = write_index(&mut store, &id, known.as_ref(), &files, today)?;

    let line = match &written {
        Written::New { line, .. } => Some(line),
        Written::Same => None,
    };
    let keep = |db: &mut LibraryDb| -> Result<(), DeviceError> {
        let tx = (db.conn_mut()).transaction_with_behavior(TransactionBehavior::Immediate)?;
        set_card(&tx, storage_id, id.as_str(), line)?;
        if let Some(copied) = &copied {
            // Each one has its own from now on.
            tx.execute(
                "UPDATE device_storages SET card_shared = 0 WHERE card_id = ?1",
                [copied.as_str()],
            )?;
        }
        tx.commit()?;
        Ok(())
    };
    keep(db).map_err(failed)?;
    Ok(written)
}

/// Takes `paths`, that are about to be written, out of the index of the card,
/// of both copies: a file that is half written is not told as one that is
/// known (spec V46). Nothing is written if it names none of them.
pub(super) fn forget_in_card_file(
    db: &mut LibraryDb,
    storage_id: &str,
    paths: &BTreeSet<&str>,
    env: &WriteEnv,
) -> Result<bool, CardFileError> {
    let storage = db.device_storage(storage_id).map_err(failed)?;
    let own = storage.card_id.as_deref().and_then(CardId::parse);
    let Some(id) = own.filter(|_| storage.card_want == CardWant::On) else {
        return Ok(false);
    };
    let (path, watch) = gate(db, storage_id, env)?;
    let mut store = DiskCard::to_write(&path, watch);
    let today = unix_now().div_euclid(86_400);
    let names = |index: &CardIndex| index.files.iter().any(|f| paths.contains(f.path.as_str()));
    let mut wrote = false;
    // The newest is written again without them in the place of the older
    // one, and only then the one that was the newest goes.
    for _ in 0..2 {
        let known = db.device_storage(storage_id).map_err(failed)?.card_index;
        let copies = read_copies(&store, Some(&id), today);
        let Some((name, newest)) = copies.newest else {
            break;
        };
        if names(&newest) {
            let files: Vec<IndexEntry> = (newest.files.into_iter())
                .filter(|f| !paths.contains(f.path.as_str()))
                .collect();
            if let Written::New { line, .. } =
                write_index(&mut store, &id, known.as_ref(), &files, today)?
            {
                let tx = db.conn_mut().transaction().map_err(failed)?;
                set_card(&tx, storage_id, id.as_str(), Some(&line)).map_err(failed)?;
                tx.commit().map_err(failed)?;
            }
            wrote = true;
            continue;
        }
        let other = match name {
            CardName::IndexA => CardName::IndexB,
            _ => CardName::IndexA,
        };
        let old = store.read(other, INDEX_MOST)?;
        if let Some(Parsed::Ok(old)) = old.map(|bytes| parse_index(&bytes, today)) {
            if old.head.card == id && names(&old) {
                store.delete(other)?;
                wrote = true;
            }
        }
    }
    Ok(wrote)
}

/// Deletes it and turns the wish off. False: the folder has something else.
pub fn delete_card_file(
    db: &mut LibraryDb,
    storage_id: &str,
    env: &WriteEnv,
) -> Result<bool, CardFileError> {
    let (path, watch) = gate(db, storage_id, env)?;
    ours(&peek(&path))?;
    let empty = delete_all(&mut DiskCard::to_write(&path, watch))?;
    db.set_card_want(storage_id, CardWant::Off)
        .map_err(failed)?;
    Ok(empty)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CardState {
    Absent,
    /// It was there.
    Gone,
    Ok,
    Damaged,
    Newer,
    Foreign,
}

impl From<PeekState> for CardState {
    fn from(state: PeekState) -> CardState {
        match state {
            PeekState::Absent => CardState::Absent,
            PeekState::Ok => CardState::Ok,
            PeekState::Damaged => CardState::Damaged,
            PeekState::Newer => CardState::Newer,
            PeekState::Foreign => CardState::Foreign,
        }
    }
}

/// Coverly's own file on a connected card, to be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardLook {
    pub state: CardState,
    pub written_at: Option<i64>,
    pub bytes: u64,
}

pub fn look_at_card_file(root: &Path, storage: &DeviceStorage) -> CardLook {
    let state = match peek(root).state {
        PeekState::Absent if storage.card_id.is_some() => CardState::Gone,
        state => state.into(),
    };
    let (written_at, bytes) = weigh(root);
    CardLook {
        state,
        written_at,
        bytes,
    }
}
