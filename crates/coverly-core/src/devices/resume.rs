//! Going on with a copy that stopped (devices spec V8, V34, V44): on the
//! same card, that looks as the job left it, from what its journal says and
//! what the card really has.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::copy::{
    journal_full, may_begin, out_of_the_index, store_again, unchecked, Card, CopyEnv, CopyReport,
    CopyWhy, Run, Stop, Todo,
};
use super::journal::{
    device_job, DeviceJob, DeviceJournal, DeviceTag, GameState, JobGame, OpenFile, OutState,
    ReadyFile,
};
use super::lease::StorageLease;
use super::leave::WriteLeave;
use super::pictures::ItemOf;
use super::{real_file, Device, DeviceError};
use crate::library::LibraryDb;

/// Of so many files or more, the ones that are there say which card it is.
const TELLING: usize = 5;
const PERCENT: usize = 80;

/// The files that a job left, and how many are on a card with their size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Left {
    pub there: usize,
    pub of: usize,
}

/// What that says of the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftSays {
    Same,
    /// There is nothing to compare, or none of a few is there: the user is
    /// asked, whatever else the card proves.
    Ask,
    NotDoneHere,
}

impl Left {
    pub fn says(&self) -> LeftSays {
        match self.there {
            there if self.of >= TELLING && there * 100 < self.of * PERCENT => LeftSays::NotDoneHere,
            0 => LeftSays::Ask,
            _ => LeftSays::Same,
        }
    }
}

/// Looks for what `job` left on the card at `card`. It opens no file.
pub fn looks_as_left(card: &Path, job: &DeviceJob) -> Left {
    let is_there = |rel: &str, size: u64| real_file(card, rel).is_ok_and(|(_, m)| m.len() == size);
    let mut left = Left::default();
    for g in job.counted() {
        if !matches!(g.state, GameState::Ready | GameState::Done) {
            continue;
        }
        for (f, _) in g.files() {
            left.of += 1;
            let named = is_there(&f.to, f.size);
            let there = named || (g.state == GameState::Ready && is_there(&f.temp, f.size));
            left.there += usize::from(there);
        }
    }
    // What a removal left is that they are not there. A card that never had
    // them looks the same: it is told from this one by what proves which it is.
    for o in &job.outs {
        let files = o.open.iter().flat_map(|open| &open.files);
        for f in files {
            // Its new version says it by itself.
            let new = o.open.as_ref().and_then(|open| open.replaced_by.as_ref());
            if new.is_some_and(|new| new.contains(&f.rel)) {
                continue;
            }
            let (named, aside) = (is_there(&f.rel, f.size), is_there(&f.aside, f.size));
            let as_left = match o.state {
                OutState::Open => named || aside,
                OutState::Going | OutState::Done => o.stayed.contains(&f.rel) || !named,
                OutState::Undone => named,
                OutState::Dropped(_) | OutState::Undoing => continue,
            };
            left.of += 1;
            left.there += usize::from(as_left);
        }
    }
    left
}

/// The device and the storage that are now the card of `tag`. One that was
/// forgotten and added again is another one, on the same place of the same
/// volume. [`DeviceError::NotConnected`]: it was not added again.
pub fn storage_of(db: &LibraryDb, tag: &DeviceTag) -> Result<(Device, String), DeviceError> {
    let mut same = None;
    for device in db.devices()? {
        for s in &device.storages {
            if s.id == tag.storage {
                return Ok((device.clone(), s.id.clone()));
            }
            if s.volume_id == tag.volume_id && s.rel_path == tag.rel_path {
                same = Some((device.clone(), s.id.clone()));
            }
        }
    }
    same.ok_or(DeviceError::NotConnected)
}

/// The card of `leave` is the one of `job`, wherever it is now: which card it
/// is has been proven or said, and never comes from its path. With
/// `only_what_matches` the user knows that most of it is not there.
pub(super) fn is_its_card(
    db: &LibraryDb,
    leave: &WriteLeave,
    job: &DeviceJob,
    only_what_matches: bool,
) -> Result<(), DeviceError> {
    if leave.storage() != job.tag.storage {
        // Its device was forgotten, and that card was added again.
        let now = db.device_storage(leave.storage())?;
        let forgotten = matches!(
            db.device_storage(&job.tag.storage),
            Err(DeviceError::NotFound)
        );
        let alike = now.volume_id == job.tag.volume_id
            && now.volume_serial == job.tag.serial
            && now.rel_path == job.tag.rel_path;
        if !forgotten || !alike {
            return Err(DeviceError::NotTheSame);
        }
        if !leave.said_yes() {
            return Err(DeviceError::AskAgain);
        }
    }
    let left = looks_as_left(leave.path(), job);
    match left.says() {
        LeftSays::Same => Ok(()),
        LeftSays::NotDoneHere if !only_what_matches => Err(DeviceError::NotDoneHere {
            there: left.there,
            of: left.of,
        }),
        _ if leave.said_yes() => Ok(()),
        _ => Err(DeviceError::AskAgain),
    }
}

/// How a game that got its names is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Now {
    Same,
    /// Some file is not there.
    Gone,
    Changed,
}

/// Goes on with `job` until its end, or until something stops it again.
pub fn resume_copy(
    db: &mut LibraryDb,
    leave: WriteLeave,
    job: &str,
    env: &CopyEnv,
) -> Result<CopyReport, DeviceError> {
    let _lease = StorageLease::take(env.library_dir, leave.storage())?;
    let read = device_job(env.data_dir, job)?;
    if read.is_removal() {
        return Err(DeviceError::BadChoice);
    }
    if read.is_list_lost() {
        return Err(DeviceError::ListLost);
    }
    // It would copy again what the user is taking out.
    if read.is_undoing() {
        return Err(DeviceError::WasUndoing { job: job.into() });
    }
    is_its_card(db, &leave, &read, false)?;
    may_begin(&leave, env)?;
    if leave.storage() == read.tag.storage {
        store_again(db, env.data_dir, job)?;
    }
    let paths = read.planned.iter().flat_map(|g| &g.files).map(|f| &*f.to);
    out_of_the_index(db, leave.storage(), paths, env);
    let journal = match read.complete {
        // There is nothing to go on with.
        true => None,
        false => Some(DeviceJournal::resume(leave.path(), env.data_dir, job)?),
    };
    let mut report = CopyReport {
        job: job.to_string(),
        ..CopyReport::default()
    };
    let mut todo: Vec<Todo> = Vec::new();
    let mut on_card: HashSet<usize> = HashSet::new();
    let card = Card {
        root: leave.path().to_path_buf(),
        watch: leave.watch(&env.write),
    };
    let last = (read.games.iter()).rposition(|g| g.state == GameState::Done && !g.is_list());
    let last = last.map(|n| read.games[n].item);
    // And the last game, when only its pictures came after it.
    let last_game = (read.games.iter().rev())
        .find(|g| g.state == GameState::Done && g.of.is_game())
        .map(|g| g.item);
    let begun_at: HashMap<usize, &JobGame> = read.games.iter().map(|g| (g.item, g)).collect();
    for (item, planned) in read.planned.iter().enumerate() {
        let begun = begun_at.get(&item).copied();
        match begun.map(|g| (&g.state, g)) {
            // One that was being undone is copied whole again.
            None | Some((GameState::Open | GameState::Ready | GameState::Undoing, _)) => {
                todo.push(Todo {
                    item,
                    game: planned,
                    begun,
                })
            }
            Some((GameState::Undone, _)) => {}
            Some((GameState::Dropped(why), _)) => {
                let why = CopyWhy::parse(why).unwrap_or(CopyWhy::Unreadable);
                let of = (planned.game.clone(), why);
                match planned.of.is_game() {
                    _ if planned.of == ItemOf::List => {
                        report.lists_failed.push((planned.system.clone(), why));
                    }
                    true => report.failed.push(of),
                    false => report.pictures_failed.push(of),
                }
            }
            // The console writes in it from the first game that is played.
            Some((GameState::Done, g)) if g.is_list() => {
                report.lists.push(planned.system.clone());
            }
            Some((GameState::Done, g)) => {
                // The last one may be only what the card promised to keep.
                let whole = [last, last_game].contains(&Some(item));
                let now = match is_now(&card, job, g, whole, env) {
                    Ok(now) => now,
                    Err(Stop::Pause(why)) => {
                        report.paused = Some(why);
                        (report.left, report.pictures_left) = left_of(&read);
                        return Ok(report);
                    }
                    Err(_) => Now::Changed,
                };
                let is_game = planned.of.is_game();
                if now == Now::Same {
                    on_card.insert(item);
                }
                match now {
                    Now::Same if !is_game => report.pictures.push(planned.game.clone()),
                    Now::Gone if !is_game => {}
                    Now::Changed if !is_game => {
                        unchecked(db, leave.storage(), g)?;
                        let of = (planned.game.clone(), CopyWhy::ReadBack);
                        report.pictures_failed.push(of);
                    }
                    Now::Same => report.done.push(planned.game.clone()),
                    Now::Gone => report.gone.push(planned.game.clone()),
                    Now::Changed => {
                        unchecked(db, leave.storage(), g)?;
                        (report.failed).push((planned.game.clone(), CopyWhy::ReadBack));
                    }
                }
            }
        }
    }
    let Some(journal) = journal else {
        return Ok(report);
    };
    let mut run = Run::new(db, env, &leave, journal, &read.planned, read.next_temp());
    (run.report, run.on_card) = (report, on_card);
    run.go(&todo)
}

/// The games that are not on the card yet, and the pictures.
pub fn left_of(job: &DeviceJob) -> (usize, usize) {
    use GameState::{Open, Ready, Undoing};
    let ended: HashSet<usize> = (job.games.iter())
        .filter(|g| !matches!(g.state, Open | Ready | Undoing))
        .map(|g| g.item)
        .collect();
    let left = |games: bool| {
        (job.planned.iter().enumerate())
            .filter(|(n, g)| g.of != ItemOf::List && g.of.is_game() == games && !ended.contains(n))
            .count()
    };
    (left(true), left(false))
}

/// Looks at the files of a game by their final names; `whole`: at all their
/// bytes, and not only at their size.
fn is_now(card: &Card, job: &str, g: &JobGame, whole: bool, env: &CopyEnv) -> Result<Now, Stop> {
    card.there()?;
    if let Some(open) = &g.open {
        card.asides_back(job, open);
    }
    let mut now = Now::Same;
    for (f, r) in g.files() {
        if !card.is_taken(&f.to)? {
            return Ok(Now::Gone);
        }
        if whole && now == Now::Same {
            let path = card.path(&f.to).map_err(|e| card.no_way(e))?;
            if !card.is_left(&path, f, r, env.cancel)? {
                now = Now::Changed;
            }
        }
    }
    // What was read, or not found, was of this card.
    card.there()?;
    Ok(now)
}

impl Run<'_, '_> {
    /// Ends the game that the job was at when it stopped, if its files are
    /// whole. `false`: nothing of it is left, and it is copied again.
    pub(super) fn recover(&mut self, begun: &JobGame) -> Result<bool, Stop> {
        let Some(open) = &begun.open else {
            return Ok(false);
        };
        self.card.there()?;
        let Some(ready) = begun.ready.as_deref() else {
            self.card.delete_temps(open)?;
            self.card.delete_empty(&open.dirs)?;
            self.card.save_gone(open.names())?;
            return Ok(false);
        };
        self.card.asides_back(self.journal.job(), open);
        let (mut named, mut whole) = (Vec::new(), true);
        for (f, r) in open.files.iter().zip(ready) {
            let has = begun.may_have_names && self.is_whole(&f.to, f, r)?;
            named.push(has);
            whole &= has || self.is_whole(&f.temp, f, r)?;
        }
        self.card.there()?;
        // A folder has its name with all that is in it, or not at all.
        let half = open.folder.is_some() && named.iter().any(|n| *n != named[0]);
        if whole && !half {
            self.card.clear_stub(open)?;
            self.name(begun.item, open, ready, &named)?;
            return Ok(true);
        }
        let mut was_named = begun.may_have_names;
        for f in &open.files {
            was_named &= self.card.is_taken(&f.to)? && !self.card.is_taken(&f.temp)?;
        }
        if was_named {
            // It was there whole, and something changed it since: it is not
            // of the job any more, and it stays.
            self.journal.done(begun.item).map_err(journal_full)?;
            return Err(Stop::Drop(CopyWhy::ReadBack));
        }
        let named = begun.may_have_names.then_some(ready);
        self.take_back(begun.item, open, named)?;
        Ok(false)
    }

    /// Whether the file `rel` of the card is there as `r` says.
    fn is_whole(&self, rel: &str, f: &OpenFile, r: &ReadyFile) -> Result<bool, Stop> {
        if !self.card.is_taken(rel)? {
            return Ok(false);
        }
        let path = self.card.path(rel).map_err(|e| self.card.no_way(e))?;
        self.card.is_left(&path, f, r, self.env.cancel)
    }
}
