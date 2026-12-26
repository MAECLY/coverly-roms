//! Undoing a copy to a device (devices spec V8, V34): only the files that
//! Coverly left and that are still the same, byte for byte, and only while
//! the library has them. One changed file keeps its whole game.

use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::params;
use serde::Serialize;

use super::card_io::{pour, Broke, Sums};
use super::copy::{
    act, journal_full, may_begin, Act, Card, CopyEnv, CopyProgress, Paused, Step, Stop,
};
use super::journal::{device_job, DeviceJournal, GameState, JobGame, OpenFile, ReadyFile};
use super::lease::StorageLease;
use super::leave::WriteLeave;
use super::resume::is_its_card;
use super::{inside, DeviceError};
use crate::archive::{file_entries, open_archive, ArchiveError, Budget, Limits};
use crate::library::LibraryDb;
use crate::organize::inspect::is_metadata_entry;
use crate::write::Known;

/// What became of the games of a job, by their ids in the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct DeviceUndo {
    pub job: String,
    /// None of its files is on the card any more.
    pub undone: Vec<String>,
    /// Some file is not the one that was left: the game stays whole.
    pub changed: Vec<String>,
    /// The library does not have it any more.
    pub only_copy: Vec<String>,
    /// It was not there.
    pub gone: Vec<String>,
    /// The disk of the library that has it is not connected.
    pub waiting: Vec<String>,
    pub paused: Option<Paused>,
}

enum Fate {
    Undone,
    Changed,
    OnlyCopy,
    Gone,
    Waiting,
}

/// Whether the library has some bytes.
enum Has {
    Yes,
    /// They may be on a disk that is not connected.
    Away,
    No,
}

/// Takes out of the card what `job` left on it. With `only_what_matches`,
/// also when most of it is not there.
pub fn undo_copy(
    db: &mut LibraryDb,
    leave: WriteLeave,
    job: &str,
    only_what_matches: bool,
    env: &CopyEnv,
) -> Result<DeviceUndo, DeviceError> {
    let _lease = StorageLease::take(env.library_dir, leave.storage())?;
    let read = device_job(env.data_dir, job)?;
    is_its_card(db, &leave, &read, only_what_matches)?;
    may_begin(&leave, env)?;
    let mut journal = DeviceJournal::resume(leave.path(), env.data_dir, job)?;
    let card = Card {
        root: leave.path().to_path_buf(),
        watch: leave.watch(&env.write),
    };
    let storage = &read.tag.storage;
    let mut out = DeviceUndo {
        job: job.to_string(),
        ..DeviceUndo::default()
    };
    for g in &read.games {
        if g.state == GameState::Undone {
            forget_rows(db, storage, job, g)?;
        }
    }
    let todo: Vec<&JobGame> = (read.games.iter().rev())
        .filter(|g| !matches!(g.state, GameState::Undone | GameState::Dropped(_)))
        .collect();
    for (n, g) in todo.iter().enumerate() {
        let title = g.open.as_ref().map_or("", |o| &o.title);
        (env.progress)(CopyProgress {
            game: n + 1,
            games: todo.len(),
            title: title.to_string(),
            bytes: 0,
            total: 0,
        });
        let fate = (Undoing {
            db,
            env,
            card: &card,
            job,
            storage,
        })
        .game(g, &mut journal);
        let list = match fate {
            Ok(Fate::Changed) => &mut out.changed,
            Ok(Fate::OnlyCopy) => &mut out.only_copy,
            Ok(Fate::Waiting) => &mut out.waiting,
            Ok(fate @ (Fate::Undone | Fate::Gone)) => {
                if let Err(Stop::Pause(why)) = journal.undone(g.item).map_err(journal_full) {
                    out.paused = Some(why);
                    break;
                }
                if matches!(act(Step::Done, &card.root), Act::Kill) {
                    return Err(DeviceError::Cancelled);
                }
                forget_rows(db, storage, job, g)?;
                match fate {
                    Fate::Gone => &mut out.gone,
                    _ => &mut out.undone,
                }
            }
            Err(Stop::Kill) => return Err(DeviceError::Cancelled),
            Err(Stop::Pause(why)) => {
                out.paused = Some(why);
                break;
            }
            // Something else has a name of it, or is in its way.
            Err(Stop::Drop(_)) => &mut out.changed,
        };
        // One that never got to be whole was never said to be there.
        if g.ready.is_some() {
            list.extend(g.open.iter().map(|o| o.game.clone()));
        }
    }
    let stays = !(out.changed.is_empty() && out.only_copy.is_empty() && out.waiting.is_empty());
    if out.paused.is_none() && !stays {
        journal.finish_undone()?;
    }
    Ok(out)
}

/// «Darlo por terminado»: the job is no longer waiting. Nothing is looked
/// for on the card, that may be away, and nothing is deleted.
pub fn close_job(library_dir: &Path, data_dir: &Path, job: &str) -> Result<(), DeviceError> {
    let read = device_job(data_dir, job)?;
    let _lease = StorageLease::take(library_dir, &read.tag.storage)?;
    if !device_job(data_dir, job)?.complete {
        DeviceJournal::resume(&read.root, data_dir, job)?.finish()?;
    }
    Ok(())
}

/// The rows of a game that is not there any more. Without them it was not
/// removed by the user: it is to be copied again if it is still chosen.
fn forget_rows(db: &LibraryDb, storage: &str, job: &str, g: &JobGame) -> Result<(), DeviceError> {
    for f in g.open.iter().flat_map(|o| &o.files) {
        db.conn().execute(
            "DELETE FROM device_left WHERE storage_id = ?1 AND rel_path = ?2 AND job = ?3",
            params![storage, f.to, job],
        )?;
    }
    // What the last read said of it goes with it, or the next one would say
    // that the user removed it. Not a game that has files of its own there.
    let of_job: BTreeSet<&str> = (g.open.iter().flat_map(|o| &o.files))
        .map(|f| f.to.as_str())
        .collect();
    let all = serde_json::to_string(&of_job).map_err(io::Error::from)?;
    for path in &of_job {
        db.conn().execute(
            "DELETE FROM device_games WHERE storage_id = ?1
               AND id IN (SELECT device_game_id FROM device_files WHERE rel_path = ?2)
               AND NOT EXISTS (SELECT 1 FROM device_files f WHERE f.device_game_id = device_games.id
                                 AND f.rel_path NOT IN (SELECT value FROM json_each(?3)))",
            params![storage, path, all],
        )?;
    }
    // Nor is the card known by them any more.
    let mut sample = match db.device_storage(storage) {
        Ok(s) => s.sample,
        Err(DeviceError::NotFound) => return Ok(()),
        Err(e) => return Err(e),
    };
    let before = sample.len();
    sample.retain(|f| !of_job.contains(f.rel_path.as_str()));
    if sample.len() < before {
        let json = serde_json::to_string(&sample).map_err(io::Error::from)?;
        db.conn().execute(
            "UPDATE device_storages SET sample_json = ?2 WHERE id = ?1",
            params![storage, json],
        )?;
    }
    Ok(())
}

struct Undoing<'a, 'e> {
    db: &'a LibraryDb,
    env: &'a CopyEnv<'e>,
    card: &'a Card<'e>,
    job: &'a str,
    storage: &'a str,
}

impl Undoing<'_, '_> {
    fn game(&self, g: &JobGame, journal: &mut DeviceJournal) -> Result<Fate, Stop> {
        let card = self.card;
        card.there()?;
        let Some(open) = &g.open else {
            return Ok(Fate::Undone);
        };
        let Some(ready) = g.ready.as_deref() else {
            card.delete_temps(open)?;
            card.delete_empty(&open.dirs)?;
            card.save_gone(open.files.iter().map(|f| &*f.temp))?;
            return Ok(Fate::Undone);
        };
        card.asides_back(self.job, open);

        let mut there: Vec<(PathBuf, &OpenFile, &ReadyFile, Known)> = Vec::new();
        for (f, r) in open.files.iter().zip(ready) {
            if !card.is_taken(&f.to)? || self.is_of_another_job(&f.to) {
                continue;
            }
            let path = card.path(&f.to).map_err(|e| card.no_way(e))?;
            match card.prove(&path, f, r, self.env.cancel)? {
                Some(known) => there.push((path, f, r, known)),
                None => {
                    card.there()?;
                    return Ok(Fate::Changed);
                }
            }
        }
        // What was read, or not found, was of this card.
        card.there()?;
        let mut away = false;
        for (path, f, r, _) in &there {
            match self.has(&open.game, path, f, r)? {
                Has::Yes => {}
                Has::Away => away = true,
                Has::No => return Ok(Fate::OnlyCopy),
            }
        }
        if away {
            return Ok(Fate::Waiting);
        }
        journal.undoing(g.item).map_err(journal_full)?;
        // The sheet first, so that nobody sees half a game.
        for (path, _, _, known) in there.iter().rev() {
            if !card.take_out(path, known, self.job)? {
                return Ok(Fate::Changed);
            }
        }
        card.delete_temps(open)?;
        card.delete_empty(&open.inner_dirs())?;
        card.delete_empty(&open.dirs)?;
        card.save_gone(open.files.iter().flat_map(|f| [&*f.to, &*f.temp]))?;
        card.there()?;
        Ok(match there.is_empty() && g.state == GameState::Done {
            true => Fate::Gone,
            false => Fate::Undone,
        })
    }

    /// The user removed it, and a later job copied it again.
    fn is_of_another_job(&self, rel: &str) -> bool {
        let by: Result<String, _> = self.db.conn().query_row(
            "SELECT job FROM device_left WHERE storage_id = ?1 AND rel_path = ?2",
            [self.storage, rel],
            |r| r.get(0),
        );
        by.is_ok_and(|by| by != self.job)
    }

    /// Whether the library has the bytes of the file at `there`, wherever
    /// the game is now and whatever it is called: as a file, inside an
    /// archive, or taken out of one.
    fn has(&self, game: &str, there: &Path, f: &OpenFile, r: &ReadyFile) -> Result<Has, Stop> {
        let wanted = Sums {
            size: f.size,
            crc32: r.crc32.clone(),
            sha1: r.sha1.clone(),
        };
        let places = self.places(game, f, r).map_err(|_| Stop::Kill)?;
        let mut away = false;
        let mut here: Vec<(PathBuf, u64)> = Vec::new();
        for (root_id, rel) in &places {
            let root = (self.env.roots.get(root_id)).filter(|root| root.is_dir());
            let Some(root) = root else {
                away = true;
                continue;
            };
            let Ok(path) = inside(root, rel) else {
                continue;
            };
            match fs::metadata(&path) {
                Ok(m) if m.is_file() && !self.is_on_the_card(&path) => here.push((path, m.len())),
                _ => away |= !root.is_dir(),
            }
        }
        for (path, size) in &here {
            if *size == f.size && self.sums(path)?.is_some_and(|s| s == wanted) {
                return Ok(Has::Yes);
            }
        }
        for (path, _) in &here {
            let only = |size: u64| size == f.size;
            if is_archive(path)
                && self
                    .inner(path, &only)?
                    .is_some_and(|i| i.contains(&wanted))
            {
                return Ok(Has::Yes);
            }
        }
        if is_archive(there) {
            if let Some(inner) = self.inner(there, &|_| true)?.filter(|i| !i.is_empty()) {
                let mut own: HashMap<&Path, Option<Sums>> = HashMap::new();
                let mut all = true;
                for want in &inner {
                    let mut has = false;
                    for (path, _) in here.iter().filter(|(_, size)| *size == want.size) {
                        if !own.contains_key(path.as_path()) {
                            own.insert(path, self.sums(path)?);
                        }
                        has |= own[path.as_path()].as_ref() == Some(want);
                    }
                    all &= has;
                }
                if all {
                    return Ok(Has::Yes);
                }
            }
        }
        Ok(match away {
            true => Has::Away,
            false => Has::No,
        })
    }

    /// Where the library may have a file: the ones of its game, any with its
    /// checksum, and where it was.
    fn places(
        &self,
        game: &str,
        f: &OpenFile,
        r: &ReadyFile,
    ) -> Result<Vec<(String, String)>, DeviceError> {
        let mut query = self.db.conn().prepare_cached(
            "SELECT root_id, rel_path FROM files WHERE game_id = ?1
             UNION SELECT root_id, rel_path FROM files WHERE size = ?2 AND crc32 = ?3 COLLATE NOCASE
             UNION SELECT id, ?5 FROM roots WHERE id = ?4",
        )?;
        let size = i64::try_from(f.size).unwrap_or(i64::MAX);
        let rows = query.query_map(params![game, size, r.crc32, f.root_id, f.from], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// A folder of the library that leads to the card would be the same file.
    fn is_on_the_card(&self, path: &Path) -> bool {
        match (path.canonicalize(), self.card.root.canonicalize()) {
            (Ok(path), Ok(card)) => path.starts_with(card),
            _ => true,
        }
    }

    /// `None`: it cannot be read, so the library does not have it.
    fn sums(&self, path: &Path) -> Result<Option<Sums>, Stop> {
        let Ok(mut file) = File::open(path) else {
            return Ok(None);
        };
        match pour(&mut file, None, self.env.cancel, &mut |_| Ok(())) {
            Ok(sums) => Ok(Some(sums)),
            Err(Broke::Stopped) => Err(Stop::Pause(Paused::Stopped)),
            Err(_) => Ok(None),
        }
    }

    /// The files in an archive whose size `wanted` takes. `None`: it cannot
    /// be read whole.
    fn inner(&self, path: &Path, wanted: &dyn Fn(u64) -> bool) -> Result<Option<Vec<Sums>>, Stop> {
        let limits = Limits::default();
        let Ok(Some(mut archive)) = open_archive(path, &limits) else {
            return Ok(None);
        };
        let list: Vec<usize> = file_entries(&*archive)
            .filter(|e| wanted(e.size) && !is_metadata_entry(e.name.as_str()))
            .map(|e| e.index)
            .collect();
        let mut out = Vec::new();
        let mut stopped = false;
        let read =
            archive.stream_entries(&list, &mut Budget::apply(), &mut |_, mut bytes| match pour(
                &mut bytes,
                None,
                self.env.cancel,
                &mut |_| Ok(()),
            ) {
                Ok(sums) => {
                    out.push(sums);
                    Ok(())
                }
                Err(Broke::From(e) | Broke::To(e)) => Err(ArchiveError::Io(e)),
                Err(Broke::Stopped) => {
                    stopped = true;
                    Err(ArchiveError::Io(io::ErrorKind::Interrupted.into()))
                }
            });
        match read {
            _ if stopped => Err(Stop::Pause(Paused::Stopped)),
            Ok(()) => Ok(Some(out)),
            Err(_) => Ok(None),
        }
    }
}

fn is_archive(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    ["zip", "7z"].iter().any(|a| ext.eq_ignore_ascii_case(a))
}
