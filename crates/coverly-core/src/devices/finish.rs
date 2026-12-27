//! The end of a job, copied or undone (devices spec V32, V46): a little of
//! what was copied is read again, the folders it touched are read, what is
//! new is compared, and the card's own file is written. None of it makes a
//! copy fail.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use super::card_file::{update_card_file, How, WriteEnv};
use super::card_io::{read_piece, Broke};
use super::card_store::CardFileError;
use super::evidence::{Evidence, FileEvidence};
use super::gather::{gather_evidence, Again, Passed};
use super::journal::{device_job, DeviceJob, GameState, OpenFile, ReadyFile};
use super::kept::{evidence_json, store_read, Stored};
use super::pairs::pair_games;
use super::read::{connected, read_touched, unix_now, ReadEnv};
use super::watch::StorageWatch;
use super::{inside, real_file, CardWant, DeviceError, NoWay};
use crate::dedupe::source::DatLookup;
use crate::library::{is_new_id, ForbiddenDirs, LibraryDb};
use crate::write::mtime_ns;

const PIECE: u64 = 4 << 20;
/// Of the start, of the middle and of the end.
const PIECES: usize = 4;

pub struct FinishEnv<'a> {
    pub read: ReadEnv<'a>,
    pub forbidden: &'a ForbiddenDirs,
    pub dats: &'a dyn DatLookup,
    /// Which of the files that did not change were looked at already in this
    /// connection ([`gather_evidence`]).
    pub seed: u64,
    pub library_dir: &'a Path,
    pub data_dir: &'a Path,
    /// The locations that are connected, by id.
    pub roots: &'a HashMap<String, PathBuf>,
}

/// What a second look at some pieces of what was copied says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SecondLook {
    Good,
    /// The card does not keep what is written on it.
    Bad,
    /// There was nothing to look at, or it could not be ended.
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Finished {
    pub look: SecondLook,
    /// The table says what the card has now.
    pub read: bool,
    /// Why the card's own file could not be written.
    pub card_file: Option<CardFileError>,
}

/// After `job` was copied, continued or undone, also only in part. It is as
/// it was read before: one that was undone whole has no journal any more.
pub fn finish_job(
    db: &mut LibraryDb,
    storage: &str,
    job: &DeviceJob,
    env: &FinishEnv,
) -> Result<Finished, DeviceError> {
    let done = device_job(env.data_dir, &job.job).ok();
    let mut out = Finished {
        look: SecondLook::None,
        read: false,
        card_file: None,
    };
    let (path, answered) = connected(db, storage, &env.read)?;
    if let Some(done) = &done {
        out.look = look_at_pieces(db, &path, storage, done, env)?;
        keep_for_later(env.library_dir, storage, done);
    }
    // What the user said of the card is still to be confirmed: it is read
    // as always.
    if answered {
        return Ok(out);
    }
    read_again(db, storage, done.as_ref().unwrap_or(job), env)?;
    out.read = true;
    if db.device_storage(storage)?.card_want == CardWant::On {
        let write = WriteEnv {
            resolver: env.read.resolver,
            answers: env.read.answers,
            forbidden: env.forbidden,
        };
        out.card_file = update_card_file(db, storage, How::Update, &write).err();
    }
    Ok(out)
}

/// Reads the folders that the job wrote in, and compares what is new.
fn read_again(
    db: &mut LibraryDb,
    storage: &str,
    job: &DeviceJob,
    env: &FinishEnv,
) -> Result<(), DeviceError> {
    let paths = paths_of(job);
    if paths.is_empty() {
        return Ok(());
    }
    let taken_out = taken_out(db, storage, job)?;
    // Whatever was known of a file with one of those names is of another.
    forget(db, storage, &paths)?;
    let read = read_touched(db, storage, &paths, &env.read)?;
    // What is missing was removed by the user while the copy ran, or by the
    // undo, that has forgotten it.
    let Stored::Done { .. } = store_read(db, &read, true, unix_now())? else {
        return Ok(());
    };
    let device = db.device_storage(storage)?.device_id;
    gather_evidence(
        db,
        storage,
        Again::Changed,
        env.seed,
        &env.read,
        &mut Passed::default(),
        &mut |_, _| {},
    )?;
    for path in taken_out {
        say_whole(db, storage, job, path)?;
    }
    pair_games(db, &device, env.dats)?;
    Ok(())
}

fn paths_of(job: &DeviceJob) -> Vec<&str> {
    let outs = job.outs.iter().filter_map(|o| o.open.as_ref());
    let outs = outs.flat_map(|o| &o.files).map(|f| f.rel.as_str());
    (job.games.iter())
        .filter(|g| g.of.is_game())
        .filter_map(|g| g.open.as_ref())
        .flat_map(|o| &o.files)
        .map(|f| f.to.as_str())
        .chain(outs)
        .collect()
}

/// Drops what is known of those files of a storage.
fn forget(db: &LibraryDb, storage: &str, paths: &[&str]) -> Result<(), DeviceError> {
    for path in paths {
        db.conn().execute(
            "UPDATE device_files SET evidence_json = NULL WHERE rel_path = ?2
               AND device_game_id IN (SELECT id FROM device_games WHERE storage_id = ?1)",
            params![storage, path],
        )?;
    }
    Ok(())
}

/// The games that `job` took out of an archive, and that nothing was read of
/// after it without what the copy knew: a later read counts more.
fn taken_out<'a>(
    db: &LibraryDb,
    storage: &str,
    job: &'a DeviceJob,
) -> Result<Vec<&'a str>, DeviceError> {
    let mut out = Vec::new();
    let done = (job.games.iter()).filter(|g| g.state == GameState::Done);
    for (f, _) in done.flat_map(|g| g.files()) {
        if f.entry.is_none() {
            continue;
        }
        let known: Option<Option<String>> = (db.conn())
            .query_row(
                "SELECT f.evidence_json FROM device_files f
                   JOIN device_games g ON g.id = f.device_game_id
                 WHERE g.storage_id = ?1 AND g.missing_since IS NULL AND f.rel_path = ?2",
                params![storage, f.to],
                |r| r.get(0),
            )
            .optional()?;
        let is_whole = |json: Option<String>| {
            json.and_then(|j| serde_json::from_str::<FileEvidence>(&j).ok())
                .is_some_and(|e| e.items.iter().any(|e| matches!(e, Evidence::Full { .. })))
        };
        if known.is_none_or(is_whole) {
            out.push(f.to.as_str());
        }
    }
    Ok(out)
}

/// Adds to what is known of a file the checksum that `job` read back from
/// the card, with the date of the job. Without it nothing says that a game
/// taken out of an archive is the one that the archive lists.
fn say_whole(
    db: &LibraryDb,
    storage: &str,
    job: &DeviceJob,
    path: &str,
) -> Result<(), DeviceError> {
    let found: Option<(i64, String, String, Option<i64>)> = (db.conn())
        .query_row(
            "SELECT f.id, f.evidence_json, l.crc32, CAST(strftime('%s', ?4) AS INTEGER)
             FROM device_left l
               JOIN device_games g ON g.storage_id = l.storage_id AND g.missing_since IS NULL
               JOIN device_files f ON f.device_game_id = g.id AND f.rel_path = l.rel_path
                 AND f.size = l.size AND f.mtime_ns = l.mtime_ns
             WHERE l.storage_id = ?1 AND l.rel_path = ?2 AND l.job = ?3 AND l.verified = 1
               AND f.evidence_json IS NOT NULL",
            params![storage, path, job.job, job.created_at],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((id, known, crc32, Some(read_at))) = found else {
        return Ok(());
    };
    let known = serde_json::from_str::<FileEvidence>(&known).ok();
    if let (Some(mut known), Ok(crc32)) = (known, u32::from_str_radix(&crc32, 16)) {
        known.items.push(Evidence::Full { crc32, read_at });
        db.conn().execute(
            "UPDATE device_files SET evidence_json = ?2 WHERE id = ?1",
            params![id, evidence_json(&Some(known))?],
        )?;
    }
    Ok(())
}

/// Reads up to twelve pieces of what `job` copied, from the card, and
/// compares them with the library's files. If one is not the same, nothing
/// of that job is taken for checked any more.
fn look_at_pieces(
    db: &LibraryDb,
    card: &Path,
    storage: &str,
    job: &DeviceJob,
    env: &FinishEnv,
) -> Result<SecondLook, DeviceError> {
    let files: Vec<(&OpenFile, &ReadyFile)> = (job.games.iter())
        // The console may have written in its list by now.
        .filter(|g| g.state == GameState::Done && !g.is_list())
        // A picture is compared with what was written, and not with the
        // library's: that one is another file.
        .flat_map(|g| {
            g.files()
                .filter(|(f, _)| !g.is_picture() || f.size <= PIECE)
        })
        .collect();
    let Some(watch) = StorageWatch::of(env.read.resolver, card) else {
        return Ok(SecondLook::None);
    };
    let mut look = SecondLook::None;
    for (file, at) in pieces(&files) {
        match is_piece_kept(card, files[file], at, env) {
            Ok(None) => {}
            Ok(Some(true)) => look = SecondLook::Good,
            Ok(Some(false)) => look = SecondLook::Bad,
            Err(Broke::Stopped) => return Ok(SecondLook::None),
            Err(_) => look = SecondLook::Bad,
        }
        if look == SecondLook::Bad {
            break;
        }
    }
    if !watch.still_there() {
        return Ok(SecondLook::None);
    }
    if look == SecondLook::Bad {
        db.conn().execute(
            "UPDATE device_left SET verified = 0 WHERE storage_id = ?1 AND job = ?2",
            params![storage, job.job],
        )?;
        forget(db, storage, &paths_of(job))?;
    }
    Ok(look)
}

/// The file and the place of the first, the middle and the last pieces of
/// all of them, one after another.
fn pieces(files: &[(&OpenFile, &ReadyFile)]) -> Vec<(usize, u64)> {
    let all: Vec<u64> = (files.iter())
        .map(|(f, _)| f.size.div_ceil(PIECE))
        .collect();
    let total: u64 = all.iter().sum();
    let few = PIECES as u64;
    let middle = (total / 2).saturating_sub(few / 2);
    let wanted: BTreeSet<u64> = (0..few)
        .chain(middle..middle + few)
        .chain(total.saturating_sub(few)..total)
        .filter(|n| *n < total)
        .collect();
    let mut out = Vec::new();
    let mut before = 0;
    for (n, count) in all.iter().enumerate() {
        let here = wanted.range(before..before + count);
        out.extend(here.map(|p| (n, (p - before) * PIECE)));
        before += count;
    }
    out
}

/// `None`: the file is not on the card any more, or the library's is not
/// the one that was copied.
fn is_piece_kept(
    card: &Path,
    (f, r): (&OpenFile, &ReadyFile),
    at: u64,
    env: &FinishEnv,
) -> Result<Option<bool>, Broke> {
    let there = match real_file(card, &f.to) {
        Ok((path, meta)) if meta.len() == f.size => path,
        Ok(_) | Err(NoWay::Bad | NoWay::Link) => return Ok(None),
        Err(NoWay::Io(e)) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(NoWay::Io(e)) => return Err(Broke::From(e)),
    };
    let own = (env.roots.get(&f.root_id)).and_then(|root| inside(root, &f.from).ok());
    let same = |path: &PathBuf| {
        let date = |m: &fs::Metadata| m.modified().map_or(0, mtime_ns);
        fs::metadata(path).is_ok_and(|m| m.len() == f.size && date(&m) == f.mtime_ns)
    };
    let small = f.size <= PIECE;
    // What came out of an archive has no file there to compare it with.
    let own = own.filter(|path| !small && f.entry.is_none() && same(path));
    if !small && own.is_none() {
        return Ok(None);
    }
    let cancel = env.read.cancel;
    let kept = read_piece(&there, at, PIECE, true, cancel)?;
    Ok(match own {
        None => Some(kept.sha1 == r.sha1),
        // The library's disk failing says nothing of the card.
        Some(own) => match read_piece(&own, at, PIECE, false, cancel) {
            Ok(own) => Some(own == kept),
            Err(Broke::Stopped) => return Err(Broke::Stopped),
            Err(_) => None,
        },
    })
}

/// Where it is noted that a job is to be looked at when its card is back.
fn note_of(library_dir: &Path, storage: &str) -> Option<PathBuf> {
    let name = format!("{storage}.look");
    is_new_id(storage).then(|| library_dir.join("devices").join(name))
}

fn keep_for_later(library_dir: &Path, storage: &str, job: &DeviceJob) {
    let Some(note) = note_of(library_dir, storage) else {
        return;
    };
    // Without it there is one look less.
    let _ = match job.games.iter().any(|g| g.state == GameState::Done) {
        true => fs::write(note, &job.job),
        false => fs::remove_file(note),
    };
}

/// Since when a job waits for its card to come back, to be looked at.
pub fn look_waits(library_dir: &Path, storage: &str) -> Option<std::time::SystemTime> {
    let note = note_of(library_dir, storage)?;
    fs::metadata(note).and_then(|m| m.modified()).ok()
}

/// The first time that a card is connected after a job: the same look, only
/// reading. `None`: there is nothing to look at.
pub fn look_again(
    db: &LibraryDb,
    storage: &str,
    env: &FinishEnv,
) -> Result<Option<SecondLook>, DeviceError> {
    let Some(note) = note_of(env.library_dir, storage) else {
        return Ok(None);
    };
    let Ok(job) = fs::read_to_string(&note) else {
        return Ok(None);
    };
    let (path, _) = connected(db, storage, &env.read)?;
    let look = match device_job(env.data_dir, job.trim()) {
        Ok(job) => look_at_pieces(db, &path, storage, &job, env)?,
        Err(_) => SecondLook::None,
    };
    if !env.read.cancel.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = fs::remove_file(&note);
    }
    Ok(Some(look))
}
