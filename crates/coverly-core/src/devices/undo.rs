//! Undoing a copy to a device (devices spec V8, V34): only the files that
//! Coverly left and that are still the same, byte for byte, and only while
//! the library has them. One changed file keeps its whole game.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use super::card_io::{pour, Broke, Sums};
use super::copy::{
    act, journal_full, may_begin, store_rows, Act, Card, CopyEnv, CopyProgress, CopyWhy, Paused,
    Step, Stop,
};
use super::journal::{
    device_job, later_places, DeviceJournal, GameState, JobGame, OpenFile, OpenGame, ReadyFile,
};
use super::lease::StorageLease;
use super::leave::WriteLeave;
use super::lists::{take_out_of_list, InList, Taken};
use super::resume::is_its_card;
use super::{inside, DeviceError, SampleFile};
use crate::archive::{file_entries, open_archive, ArchiveError, Budget, Limits};
use crate::library::LibraryDb;
use crate::organize::inspect::is_metadata_entry;
use crate::write::{any_open, device_lines, name_key, Known};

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
    /// A program has some file of it open: the game stays whole.
    pub in_use: Vec<String>,
    /// Some of its files were deleted and the others could not be.
    pub partly: Vec<String>,
    /// The games whose pictures went, one for each picture. The lists above
    /// are of games alone.
    pub pictures: Vec<String>,
    /// The picture stays, and its game went: it is another one by now, or
    /// something has it open.
    pub pictures_kept: Vec<String>,
    /// The systems whose list of games has some line of the job still, of a
    /// game that went, and why. [`CopyWhy::Changed`]: the console wrote in it.
    /// With [`CopyWhy::UnsavedList`] the job can be undone again, for them.
    pub lists_kept: Vec<(String, CopyWhy)>,
    pub paused: Option<Paused>,
}

pub(super) enum Fate {
    Undone,
    Changed,
    OnlyCopy,
    Gone,
    Waiting,
    InUse,
    Partly,
}

/// Whether the library has some bytes.
enum Has {
    Yes,
    /// They may be on a disk that is not connected.
    Away,
    No,
}

/// Takes out of the card what `job` left on it. With `only_what_matches`,
/// also when most of it is not there. The job is over with that, also when
/// some game stays: it is not one that stopped, and it can be undone again.
pub fn undo_copy(
    db: &mut LibraryDb,
    leave: WriteLeave,
    job: &str,
    only_what_matches: bool,
    env: &CopyEnv,
) -> Result<DeviceUndo, DeviceError> {
    let _lease = StorageLease::take(env.library_dir, leave.storage())?;
    let read = device_job(env.data_dir, job)?;
    if read.is_removal() {
        return Err(DeviceError::BadChoice);
    }
    is_its_card(db, &leave, &read, only_what_matches)?;
    may_begin(&leave, env)?;
    let said = env.write.answers.holding(leave.path());
    let mut journal = DeviceJournal::resume(leave.path(), env.data_dir, job)?;
    let card = Card {
        root: leave.path().to_path_buf(),
        watch: leave.watch(&env.write),
    };
    // Its device may have been forgotten: the rows are of the one of now.
    let undoing = Undoing {
        env,
        card: &card,
        job,
        storage: leave.storage(),
        later: later_places(env.data_dir, &read, leave.storage())?,
        before: HashSet::new(),
    };
    let mut stays = false;
    let mut out = DeviceUndo {
        job: job.to_string(),
        ..DeviceUndo::default()
    };
    for g in &read.games {
        if g.state == GameState::Undone && !g.is_list() {
            undoing.forget_rows(db, g)?;
        }
    }
    let todo: Vec<&JobGame> = (in_order(&read.games).into_iter())
        .filter(|g| !is_over(g))
        .collect();
    let of_pictures = read.is_of_pictures();
    let is_counted = |g: &JobGame| g.ready.is_some() && g.is_picture() == of_pictures;
    // One that never got to be whole was never said to be there.
    let whole = todo.iter().filter(|g| is_counted(g)).count();
    let of_game: HashMap<&str, &OpenGame> = (read.games.iter())
        .filter(|g| g.of.is_game())
        .filter_map(|g| Some((&*g.open.as_ref()?.game, g.open.as_ref()?)))
        .collect();
    let mut at = 0;
    let mut kept: HashSet<&str> = HashSet::new();
    // The pictures that stay, by the lists that name them.
    let mut listed: Vec<InList> = Vec::new();
    for g in todo {
        let mut gone = false;
        let id = g.open.as_ref().map_or("", |o| &o.game);
        let in_list = g.open.as_ref().and_then(|o| o.in_list.clone());
        if g.is_picture() && kept.contains(id) {
            listed.extend(in_list);
            continue;
        }
        if is_counted(g) {
            at += 1;
            let title = g.open.as_ref().map_or("", |o| &o.title);
            (env.progress)(CopyProgress {
                game: at,
                games: whole,
                title: title.to_string(),
                bytes: 0,
                total: 0,
            });
        }
        let mut fate = undoing.game(db, g, &mut journal);
        // The folders of its game were not empty while it was there.
        if let (true, Ok(Fate::Undone | Fate::Gone), Some(open)) =
            (g.is_picture(), &fate, of_game.get(id))
        {
            match undoing.take_the_rest(open) {
                Ok(()) | Err(Stop::Drop(_)) => {}
                Err(stop) => fate = Err(stop),
            }
        }
        let was_gone = g.is_picture() && matches!(fate, Ok(Fate::Gone));
        let fate = match fate {
            Ok(fate @ (Fate::Undone | Fate::Gone)) => {
                if let Err(Stop::Pause(why)) = journal.undone(g.item).map_err(journal_full) {
                    out.paused = Some(why);
                    break;
                }
                if matches!(act(Step::Done, &card.root), Act::Kill) {
                    return Err(DeviceError::Cancelled);
                }
                undoing.forget_rows(db, g)?;
                gone = true;
                fate
            }
            Ok(fate) => fate,
            Err(Stop::Kill) => return Err(DeviceError::Cancelled),
            Err(Stop::Pause(why)) => {
                out.paused = Some(why);
                break;
            }
            // Something else has a name of it, or is in its way.
            Err(Stop::Drop(_)) => Fate::Changed,
        };
        if matches!(fate, Fate::Changed) {
            undoing.uncheck(db, g)?;
        }
        let list = match fate {
            _ if g.is_picture() && gone => &mut out.pictures,
            _ if g.is_picture() => &mut out.pictures_kept,
            Fate::Undone => &mut out.undone,
            Fate::Gone => &mut out.gone,
            Fate::Changed => &mut out.changed,
            Fate::OnlyCopy => &mut out.only_copy,
            Fate::Waiting => &mut out.waiting,
            Fate::InUse => &mut out.in_use,
            Fate::Partly => &mut out.partly,
        };
        stays |= !gone;
        if !gone {
            listed.extend(in_list);
        }
        // Its pictures stay with a game. One that stays says nothing of the
        // others.
        if !gone && !g.is_picture() {
            kept.insert(id);
        }
        if g.ready.is_some() && !was_gone {
            list.extend(g.open.iter().map(|o| o.game.clone()));
        }
    }
    // The lines of a game go after it, and stay with it.
    let go_on = out.paused.is_none();
    let mut lists_wait = false;
    let lists = (read.games.iter().rev()).filter(|g| go_on && g.is_list() && !is_over(g));
    for g in lists {
        let system = g.open.as_ref().map_or("", |o| &o.system);
        let taken = take_out_of_list(&card, &mut journal, env.data_dir, g, &listed, env.cancel);
        let taken = match taken {
            Ok(taken) => taken,
            Err(Stop::Drop(why)) => Taken::Kept(why),
            Err(Stop::Kill) => return Err(DeviceError::Cancelled),
            Err(Stop::Pause(why)) => {
                out.paused = Some(why);
                break;
            }
        };
        let mut waits = false;
        if let Taken::Kept(why) = taken {
            waits = why == CopyWhy::UnsavedList;
            out.lists_kept.push((system.to_string(), why));
        }
        lists_wait |= waits;
        // While a game stays it can be undone again, and its lines with it.
        if !stays && !waits {
            if let Err(Stop::Pause(why)) = journal.undone(g.item).map_err(journal_full) {
                out.paused = Some(why);
                break;
            }
        }
    }
    if card.there().is_ok() {
        said.renew();
    }
    match (&out.paused, stays || lists_wait) {
        (Some(_), _) => {}
        (None, true) => {
            journal.finish()?;
        }
        (None, false) => journal.finish_undone()?,
    }
    Ok(out)
}

/// Nothing of it is on the card any more, or ever was.
fn is_over(g: &JobGame) -> bool {
    matches!(g.state, GameState::Undone | GameState::Dropped(_))
}

/// The last one first, and the pictures of each game after it: they go only
/// if it does.
fn in_order(games: &[JobGame]) -> Vec<&JobGame> {
    let id = |g: &JobGame| g.open.as_ref().map(|o| o.game.clone());
    let mut of: HashMap<Option<String>, Vec<&JobGame>> = HashMap::new();
    for g in games.iter().rev().filter(|g| g.is_picture()) {
        of.entry(id(g)).or_default().push(g);
    }
    let mut out = Vec::with_capacity(games.len());
    for g in games.iter().rev().filter(|g| g.of.is_game()) {
        out.push(g);
        out.extend(of.remove(&id(g)).into_iter().flatten());
    }
    // Of games that were there before the job.
    let alone = |g: &&JobGame| g.is_picture() && of.contains_key(&id(g));
    out.extend(games.iter().rev().filter(alone));
    out
}

/// «Darlo por terminado»: the job is no longer waiting. Nothing is looked
/// for on the card, that may be away, and nothing is deleted: the games that
/// were copied stay there, and so may a file that was being written, whose
/// name begins with `.coverly-`. It needs only the journal.
pub fn close_job(library_dir: &Path, data_dir: &Path, job: &str) -> Result<(), DeviceError> {
    let read = device_lines(data_dir, job)?;
    let _lease = StorageLease::take(library_dir, &read.tag.storage)?;
    if !device_lines(data_dir, job)?.complete {
        DeviceJournal::resume(&read.root, data_dir, job)?.finish()?;
    }
    Ok(())
}

pub(super) struct Undoing<'a, 'e> {
    pub env: &'a CopyEnv<'e>,
    pub card: &'a Card<'e>,
    pub job: &'a str,
    /// The one that the card is now.
    pub storage: &'a str,
    /// What jobs after this one have on it.
    pub later: HashSet<String>,
    /// The jobs that had left what this one took away to put something in its
    /// place. The database says so until the new one is noted there.
    pub before: HashSet<String>,
}

/// A file that the job left: where it is now, and what it is.
struct Found<'a> {
    path: PathBuf,
    file: &'a OpenFile,
    ready: &'a ReadyFile,
    known: Known,
}

impl Undoing<'_, '_> {
    pub fn game(
        &self,
        db: &mut LibraryDb,
        g: &JobGame,
        journal: &mut DeviceJournal,
    ) -> Result<Fate, Stop> {
        let card = self.card;
        card.there()?;
        let Some(open) = &g.open else {
            return Ok(Fate::Undone);
        };
        let Some(ready) = g.ready.as_deref() else {
            card.delete_temps(open)?;
            card.delete_empty(&open.dirs)?;
            card.save_gone(open.names())?;
            return Ok(Fate::Undone);
        };
        card.asides_back(self.job, open);
        card.clear_stub(open)?;

        // With their names, and still with the temporary ones.
        let (mut named, mut temps): (Vec<Found>, Vec<Found>) = (Vec::new(), Vec::new());
        let (mut changed, mut missing) = (false, false);
        for (file, r) in open.files.iter().zip(ready) {
            // While it has its temporary name, the other one is of somebody.
            let is_temp = card.is_taken(&file.temp)?;
            let rel = match is_temp {
                true => &file.temp,
                false => &file.to,
            };
            let is_own = || g.may_have_names && !self.is_of_another_job(db, rel);
            if !is_temp && (!card.is_taken(rel)? || !is_own()) {
                missing = true;
                continue;
            }
            // One is enough to keep the game: the others are not read.
            if changed {
                continue;
            }
            let path = card.path(rel).map_err(|e| card.no_way(e))?;
            let known = card.prove(&path, file, r, self.env.cancel)?;
            let into = match is_temp {
                true => &mut temps,
                false => &mut named,
            };
            match known {
                Some(known) => into.push(Found {
                    path,
                    file,
                    ready: r,
                    known,
                }),
                // Nobody was told that a temporary file is there.
                None if is_temp => missing = true,
                None => changed = true,
            }
        }
        // What was read, or not found, was of this card.
        card.there()?;
        // An undo before this one deleted some of it.
        let in_part = g.state == GameState::Undoing && missing;
        let kept = |fate| match in_part {
            true => Fate::Partly,
            false => fate,
        };
        if changed {
            return Ok(kept(Fate::Changed));
        }
        let mut away = false;
        // The library never had the bytes of a picture: it is written again
        // for the console. It is still the one that was left, and that is all.
        let of_game = open.of.is_game();
        for f in named.iter().chain(&temps).filter(|_| of_game) {
            match self.has(db, &open.game, f)? {
                Has::Yes => {}
                Has::Away => away = true,
                Has::No => {
                    if !missing && !temps.is_empty() {
                        self.keep(db, g, (open, ready), journal)?;
                    }
                    return Ok(kept(Fate::OnlyCopy));
                }
            }
        }
        if away {
            if !missing && !temps.is_empty() {
                self.keep(db, g, (open, ready), journal)?;
            }
            return Ok(kept(Fate::Waiting));
        }
        // Before the first one goes, all of them have to be free.
        if any_open(named.iter().chain(&temps).map(|f| &*f.path)) {
            return Ok(kept(Fate::InUse));
        }
        journal.undoing(g.item).map_err(journal_full)?;
        // The sheet first, so that nobody sees half a game.
        let mut some_went = in_part;
        for f in named.iter().rev() {
            let gone = match card.take_out(&f.path, &f.known, self.job) {
                Ok(gone) => gone,
                Err(Stop::Drop(_)) => {
                    some_went |= !card.is_taken(&f.file.to)?;
                    false
                }
                Err(stop) => return Err(stop),
            };
            if !gone {
                return Ok(match some_went {
                    true => Fate::Partly,
                    false if any_open([&*f.path]) => Fate::InUse,
                    false => Fate::Changed,
                });
            }
            some_went = true;
        }
        if g.may_have_names {
            card.save_gone(open.names())?;
            journal.unnamed(g.item).map_err(journal_full)?;
        }
        match self.take_the_rest(open) {
            Err(Stop::Drop(_)) if some_went => return Ok(Fate::Partly),
            rest => rest?,
        }
        let none = named.is_empty() && temps.is_empty();
        Ok(match none && g.state == GameState::Done {
            true => Fate::Gone,
            false => Fate::Undone,
        })
    }

    /// What is left of a game whose files with final names are not there.
    pub fn take_the_rest(&self, open: &OpenGame) -> Result<(), Stop> {
        let card = self.card;
        let own = card.own_dirs(open);
        card.delete_temps(open)?;
        card.delete_empty(&own)?;
        card.delete_empty(&open.dirs)?;
        card.save_gone(open.names())?;
        card.there()
    }

    /// Gives a game that is whole and stays the names that it did not get to
    /// have: nobody finds it by the temporary ones. One that cannot have them
    /// stays as it is.
    fn keep(
        &self,
        db: &mut LibraryDb,
        g: &JobGame,
        (open, ready): (&OpenGame, &[ReadyFile]),
        journal: &mut DeviceJournal,
    ) -> Result<(), Stop> {
        if g.state != GameState::Ready {
            return Ok(());
        }
        journal.naming(g.item).map_err(journal_full)?;
        match self.give_names(open) {
            Ok(true) => {}
            Ok(false) | Err(Stop::Drop(_)) => return Ok(()),
            Err(stop) => return Err(stop),
        }
        journal.done(g.item).map_err(journal_full)?;
        // They are made again from the journal if this fails.
        let _ = store_rows(db, self.storage, self.job, &[(open, ready)]);
        Ok(())
    }

    fn give_names(&self, open: &OpenGame) -> Result<bool, Stop> {
        let card = self.card;
        for f in &open.files {
            let to = match &open.folder {
                Some(folder) => &folder.to,
                None => &f.to,
            };
            // All of them, or none.
            if card.is_taken(&f.temp)? && card.is_taken(to)? {
                return Ok(false);
            }
        }
        if let Some(folder) = &open.folder {
            if !card.give(&folder.temp, &folder.to, true)? {
                return Ok(false);
            }
        } else {
            for f in &open.files {
                if card.is_taken(&f.temp)? && !card.give(&f.temp, &f.to, false)? {
                    return Ok(false);
                }
            }
        }
        card.save_given(open)?;
        card.there()?;
        Ok(true)
    }

    /// A later job copied it again, after the user removed it.
    fn is_of_another_job(&self, db: &LibraryDb, rel: &str) -> bool {
        let by: Result<String, _> = db.conn().query_row(
            "SELECT job FROM device_left WHERE storage_id = ?1 AND rel_path = ?2",
            [self.storage, rel],
            |r| r.get(0),
        );
        by.is_ok_and(|by| by != self.job && !self.before.contains(&by))
            || self.later.contains(&rel.to_lowercase())
    }

    /// What was read of a game now is not what the job left.
    pub fn uncheck(&self, db: &LibraryDb, g: &JobGame) -> Result<(), DeviceError> {
        for (f, _) in g.files() {
            db.conn().execute(
                "UPDATE device_left SET verified = 0
                 WHERE storage_id = ?1 AND rel_path = ?2 AND job = ?3",
                params![self.storage, f.to, self.job],
            )?;
        }
        Ok(())
    }

    /// The rows of a game that is not there any more. Without them it was not
    /// removed by the user: it is to be copied again if it is still chosen.
    pub fn forget_rows(&self, db: &LibraryDb, g: &JobGame) -> Result<(), DeviceError> {
        // What the last read said of it goes with it, or the next one would
        // say that the user removed it. Not a game that has files of its own
        // there, nor what a later job has at the same place.
        let of_job: BTreeSet<&str> = (g.open.iter().flat_map(|o| &o.files))
            .map(|f| f.to.as_str())
            .filter(|rel| !self.is_of_another_job(db, rel))
            .collect();
        forget_places(db.conn(), self.storage, &of_job, Some(self.job))
    }

    /// Whether the library has the bytes of the file at `there`, wherever
    /// the game is now and whatever it is called: as a file, inside an
    /// archive, or taken out of one.
    fn has(&self, db: &LibraryDb, game: &str, found: &Found) -> Result<Has, Stop> {
        let (there, f, r) = (&*found.path, found.file, found.ready);
        let wanted = Sums {
            size: f.size,
            crc32: r.crc32.clone(),
            sha1: r.sha1.clone(),
        };
        let places = places(db, game, f, r).map_err(|_| Stop::Kill)?;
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

/// The rows of files that are not on the card any more, and of the games that
/// have no other. `job`: only what that one left.
pub(super) fn forget_places(
    conn: &Connection,
    storage: &str,
    of_job: &BTreeSet<&str>,
    job: Option<&str>,
) -> Result<(), DeviceError> {
    // macOS lists an accent in another way than it was written.
    let forms = |path: &str| [path.nfc().collect::<String>(), path.nfd().collect()];
    let all: Vec<String> = of_job.iter().flat_map(|path| forms(path)).collect();
    let all = serde_json::to_string(&all).map_err(io::Error::from)?;
    for path in of_job {
        let [nfc, nfd] = forms(path);
        conn.execute(
            "DELETE FROM device_left WHERE storage_id = ?1 AND rel_path = ?2
               AND (?3 IS NULL OR job = ?3)",
            params![storage, path, job],
        )?;
        conn.execute(
                "DELETE FROM device_games WHERE storage_id = ?1
                   AND id IN (SELECT device_game_id FROM device_files WHERE rel_path IN (?2, ?4))
                   AND NOT EXISTS (SELECT 1 FROM device_files f WHERE f.device_game_id = device_games.id
                                     AND f.rel_path NOT IN (SELECT value FROM json_each(?3)))",
                params![storage, nfc, all, nfd],
            )?;
    }
    // Nor is the card known by them any more.
    let json: Option<Option<String>> = conn
        .query_row(
            "SELECT sample_json FROM device_storages WHERE id = ?1",
            [storage],
            |r| r.get(0),
        )
        .optional()?;
    let Some(json) = json.flatten() else {
        return Ok(());
    };
    let mut sample: Vec<SampleFile> = serde_json::from_str(&json).unwrap_or_default();
    let before = sample.len();
    let of_job: HashSet<String> = of_job.iter().map(|path| name_key(path)).collect();
    sample.retain(|f| !of_job.contains(&name_key(&f.rel_path)));
    if sample.len() < before {
        let json = serde_json::to_string(&sample).map_err(io::Error::from)?;
        conn.execute(
            "UPDATE device_storages SET sample_json = ?2 WHERE id = ?1",
            params![storage, json],
        )?;
    }
    Ok(())
}

fn is_archive(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    ["zip", "7z"].iter().any(|a| ext.eq_ignore_ascii_case(a))
}

/// Where the library may have a file: the ones of its game, any with its
/// checksum, and where it was.
fn places(
    db: &LibraryDb,
    game: &str,
    f: &OpenFile,
    r: &ReadyFile,
) -> Result<Vec<(String, String)>, DeviceError> {
    let mut query = db.conn().prepare_cached(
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
