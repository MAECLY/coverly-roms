//! Going on with a job that takes games off a card, and undoing it (devices
//! spec V33, V34). An undo looks for the bytes and not only for the place:
//! in the copy on the computer, where the library had them, and where it has
//! them now. It deletes only what it wrote, and nothing that has a name on
//! the card is replaced.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use rusqlite::{params, TransactionBehavior};
use serde::Serialize;

use super::card_io::{create_new, pour, read_back, Broke, Sums};
use super::change_back::undo_change;
use super::copy::{
    act, journal_full, may_begin, out_of_the_index, Act, Card, CopyEnv, CopyProgress, CopyWhy,
    Paused, Step, Stop,
};
use super::journal::{
    device_job, DeviceJob, DeviceJournal, GameState, OutState, OutStep, OutgoingFile, OutgoingGame,
    OutgoingPicture, SafeIn,
};
use super::keep::{kept_like, kept_of, Keeper, KeptFile, KeptLine};
use super::lease::StorageLease;
use super::leave::WriteLeave;
use super::lists::{
    kept, lines_of, put_back_in_list, settle_begun, take_out_of_list, InList, Relisted, Taken,
};
use super::removal::{candidates, KeepWhy, PlannedOut, Sought};
use super::remove::{forget_game, Halt, OutWhy, RemovalReport, RemovedGame, Remover};
use super::resume::is_its_card;
use super::{real_dir, DeviceError};
use crate::library::LibraryDb;
use crate::write::{mtime_ns, places_moved_to, put_asides_back, Fingerprint, Known};

/// Kept free on the card, for its own tables.
const SPARE: u64 = 8 << 20;

/// Goes on with a removal until its end, or until something stops it again.
pub fn resume_removal(
    db: &mut LibraryDb,
    leave: WriteLeave,
    job: &str,
    env: &CopyEnv,
) -> Result<RemovalReport, DeviceError> {
    let _lease = StorageLease::take(env.library_dir, leave.storage())?;
    let read = device_job(env.data_dir, job)?;
    if !read.is_removal() || read.is_change() {
        return Err(DeviceError::BadChoice);
    }
    if read.planned_outs.is_empty() {
        return Err(DeviceError::ListLost);
    }
    if read.is_undoing() {
        return Err(DeviceError::WasUndoing { job: job.into() });
    }
    is_its_card(db, &leave, &read, false)?;
    may_begin(&leave, env)?;
    let paths = read.planned_outs.iter().flat_map(|g| &g.files);
    out_of_the_index(db, leave.storage(), paths.map(|f| &*f.rel), env);
    let mut run = Remover {
        db,
        env,
        storage: leave.storage().to_string(),
        card: Card {
            root: leave.path().to_path_buf(),
            watch: leave.watch(&env.write),
        },
        journal: DeviceJournal::resume(leave.path(), env.data_dir, job)?,
        keeper: Keeper::open(env.data_dir, read.tag.clone(), job)?,
        said: env.write.answers.holding(leave.path()),
        temps: read.next_temp(),
        report: RemovalReport {
            job: job.to_string(),
            ..RemovalReport::default()
        },
    };
    let begun: HashMap<usize, _> = read.outs.iter().map(|o| (o.item, o)).collect();
    let mut todo: Vec<(usize, &PlannedOut)> = Vec::new();
    let mut gone: Vec<(String, InList)> = Vec::new();
    for (item, planned) in read.planned_outs.iter().enumerate() {
        let out = begun.get(&item);
        let done = match out.and_then(|o| Some((&o.state, o.open.as_ref()?))) {
            Some((OutState::Open, open)) => run.names_back(open).map(|()| {
                todo.push((item, planned));
                None
            }),
            Some((OutState::Going, open)) => run.go_on(item, open, &[]).map(Some),
            Some((OutState::Done, open)) => {
                let stayed = out.map_or(Vec::new(), |o| o.stayed.clone());
                forget_game(run.db, &run.storage, open, &stayed)?;
                Ok(Some(stayed))
            }
            _ => match out.map(|o| &o.state) {
                Some(OutState::Dropped(why)) => {
                    let why = OutWhy::parse(why).unwrap_or(OutWhy::CardRefused);
                    run.report.failed.push((planned.id.clone(), why));
                    Ok(None)
                }
                _ => {
                    todo.push((item, planned));
                    Ok(None)
                }
            },
        };
        match done {
            Ok(None) => {}
            Ok(Some(stayed)) => {
                let in_list = planned.in_list.clone().filter(|_| stayed.is_empty());
                gone.extend(in_list.map(|of| (planned.system.clone(), of)));
                let open = out.and_then(|o| o.open.as_ref());
                run.report.removed.push(RemovedGame {
                    id: planned.id.clone(),
                    title: planned.title.clone(),
                    system: planned.system.clone(),
                    kept: open.is_some_and(OutgoingGame::is_kept),
                    stayed,
                });
            }
            Err(stop) => return run.stopped(stop, &read),
        }
    }
    for g in read.games.iter().filter(|g| g.is_list()) {
        match settle_begun(&run.card, &mut run.journal, g) {
            Ok(named) => {
                let system = g.open.as_ref().filter(|_| named).map(|o| o.system.clone());
                run.report.lists.extend(system);
            }
            // The user's list is there with one name or another.
            Err(Stop::Drop(_)) => {}
            Err(stop) => return run.stopped(stop.into(), &read),
        }
    }
    run.games(&todo, &mut gone)?;
    let lists = read.games.iter().map(|g| g.item + 1).max();
    let first = lists.unwrap_or(0).max(read.planned_outs.len());
    run.end(&gone, first)
}

impl OutgoingGame {
    pub(super) fn is_kept(&self) -> bool {
        (self.files.iter()).any(|f| matches!(f.safe, SafeIn::Kept { .. }))
    }
}

impl Remover<'_, '_> {
    /// Ends a game that was being deleted when the job stopped. `new`: see
    /// [`Remover::delete`].
    pub(super) fn go_on(
        &mut self,
        item: usize,
        open: &OutgoingGame,
        new: &[String],
    ) -> Result<Vec<String>, Halt> {
        self.asides_whole(open);
        let mut known = Vec::new();
        for f in &open.files {
            known.push(self.known_aside(f)?);
        }
        self.card.there()?;
        let stayed = self.delete(open, &known, new)?;
        self.close(item, open, &stayed)?;
        Ok(stayed)
    }

    /// A deletion that was cut had one more name for the file.
    fn asides_whole(&self, open: &OutgoingGame) {
        asides_whole(&self.card, self.journal.job(), open);
    }

    /// What is aside now, if it is still what was read.
    fn known_aside(&self, f: &OutgoingFile) -> Result<Option<Known>, Halt> {
        if !self.card.is_taken(&f.aside)? {
            return Ok(None);
        }
        let path = self.card.path(&f.aside).map_err(|e| self.card.no_way(e))?;
        let began = SystemTime::now();
        let meta = fs::symlink_metadata(&path).map_err(|e| self.card.broke(e))?;
        let own = read_back(&path, self.env.cancel).map_err(|e| broke(&self.card, e))?;
        let crc32 = u32::from_str_radix(&own.crc32, 16).ok();
        Ok(crc32.filter(|_| is_it(f, &own)).map(|crc32| Known {
            len: own.size,
            mtime_ns: meta.modified().map_or(0, mtime_ns),
            crc32,
            began,
        }))
    }

    /// The report of a run that did not get to the games that are left.
    fn stopped(mut self, halt: Halt, read: &DeviceJob) -> Result<RemovalReport, DeviceError> {
        self.report.paused = Some(match halt {
            Halt::Stop(Stop::Kill) => return Err(DeviceError::Cancelled),
            Halt::Stop(Stop::Pause(why)) => why,
            _ => Paused::CardFailed,
        });
        let ended = self.report.removed.len() + self.report.failed.len();
        self.report.left = read.planned_outs.len() - ended;
        Ok(self.report)
    }
}

fn asides_whole(card: &Card, job: &str, open: &OutgoingGame) {
    let paths: Vec<PathBuf> = (open.files.iter().map(|f| &f.aside))
        .chain(open.pictures.iter().map(|p| &p.rel))
        .filter_map(|rel| card.path(rel).ok())
        .collect();
    put_asides_back(job, &paths);
}

fn broke(card: &Card, e: Broke) -> Stop {
    match e {
        Broke::Stopped => Stop::Pause(Paused::Stopped),
        Broke::From(e) | Broke::To(e) => card.broke(e),
    }
}

fn is_it(f: &OutgoingFile, sums: &Sums) -> bool {
    (sums.size, &sums.crc32, &sums.sha1) == (f.size, &f.crc32, &f.sha1)
}

/// Why a game is not back on the card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum BackWhy {
    /// Something else has a name of it.
    NameTaken,
    /// Neither the library nor what is kept has it any more.
    Nowhere,
    /// It may be in a location that is not connected.
    Away { root_id: String },
    /// The card did not let it.
    CardRefused,
    /// Its new version stays there, so it is not needed.
    NewStays { why: NewWhy },
}

/// Why the new version of a game stays on the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NewWhy {
    /// It is not as Coverly left it.
    Changed,
    /// The library does not have it any more.
    OnlyCopy,
    /// The library may have it on a disk that is not connected.
    Waiting,
    InUse,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StaysOff {
    pub title: String,
    pub system: String,
    pub why: BackWhy,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RemovalUndo {
    pub job: String,
    /// The titles of the games that are on the card again.
    pub back: Vec<String>,
    pub stays: Vec<StaysOff>,
    /// The systems whose list of games does not name them again, and why.
    pub lists_kept: Vec<(String, CopyWhy)>,
    pub paused: Option<Paused>,
}

/// Puts back on the card what `job` took off. With `only_what_matches`, also
/// when most of it is there. What cannot be put back yet stays in the job,
/// that can be undone again.
pub fn undo_removal(
    db: &mut LibraryDb,
    leave: WriteLeave,
    job: &str,
    only_what_matches: bool,
    env: &CopyEnv,
) -> Result<RemovalUndo, DeviceError> {
    let _lease = StorageLease::take(env.library_dir, leave.storage())?;
    let read = device_job(env.data_dir, job)?;
    if !read.is_removal() {
        return Err(DeviceError::BadChoice);
    }
    if read.is_change() {
        return undo_change(db, &leave, &read, only_what_matches, env);
    }
    is_its_card(db, &leave, &read, only_what_matches)?;
    may_begin(&leave, env)?;
    let paths = read.outs.iter().filter_map(|o| o.open.as_ref());
    let paths = paths.flat_map(|o| &o.files).map(|f| &*f.rel);
    out_of_the_index(db, leave.storage(), paths, env);
    let said = env.write.answers.holding(leave.path());
    let mut journal = DeviceJournal::resume(leave.path(), env.data_dir, job)?;
    let card = Card {
        root: leave.path().to_path_buf(),
        watch: leave.watch(&env.write),
    };
    let back = Back {
        env,
        card: &card,
        job,
        keeper: Keeper::open(env.data_dir, read.tag.clone(), job).ok(),
        moved: OnceCell::new(),
    };
    let mut out = RemovalUndo {
        job: job.to_string(),
        ..RemovalUndo::default()
    };
    // The lines of the games that are there.
    let mut there: Vec<InList> = Vec::new();
    let mut waits = false;
    let total = read.outs.len();
    for (n, o) in read.outs.iter().rev().enumerate() {
        let Some(open) = &o.open else { continue };
        (env.progress)(CopyProgress {
            game: n + 1,
            games: total,
            title: open.title.clone(),
            bytes: 0,
            total: 0,
        });
        let was_off = !matches!(o.state, OutState::Open);
        let done = match &o.state {
            OutState::Dropped(_) => continue,
            OutState::Undone => {
                there.extend(open.in_list.clone());
                // It may have been cut before that. In one that got to its
                // end, the user may have said something else since.
                if !read.complete {
                    restore_rows(db, leave.storage(), open)?;
                }
                continue;
            }
            OutState::Open => back.names(open),
            state => (|| {
                if *state == OutState::Going {
                    back.names(open)?;
                }
                back.game(db, open, &o.stayed, Some((&mut journal, o.item)))
            })(),
        };
        let done = match done {
            Ok(()) => journal
                .out(o.item, OutStep::Undone)
                .map_err(|e| Off::Stop(journal_full(e))),
            stays => stays,
        };
        if matches!(done, Err(Off::Stays(_) | Off::Stop(Stop::Drop(_)))) {
            // Something has the name of a file that is still aside.
            for f in &open.files {
                waits |= card.is_taken(&f.aside).unwrap_or(true);
            }
        }
        match done {
            Ok(()) => {
                if matches!(act(Step::Done, &card.root), Act::Kill) {
                    return Err(DeviceError::Cancelled);
                }
                restore_rows(db, leave.storage(), open)?;
                there.extend(open.in_list.clone());
                if was_off {
                    out.back.push(open.title.clone());
                }
            }
            Err(Off::Stays(why)) => out.stays.push(StaysOff {
                title: open.title.clone(),
                system: open.system.clone(),
                why,
            }),
            Err(Off::Stop(Stop::Kill)) => return Err(DeviceError::Cancelled),
            Err(Off::Stop(Stop::Pause(why))) => {
                out.paused = Some(why);
                break;
            }
            Err(Off::Stop(Stop::Drop(_))) => out.stays.push(StaysOff {
                title: open.title.clone(),
                system: open.system.clone(),
                why: BackWhy::CardRefused,
            }),
        }
    }
    let lists_wait = lists_back(&card, &mut journal, &read, &there, &[], env, &mut out)?;
    if card.there().is_ok() {
        said.renew();
    }
    match (&out.paused, out.stays.is_empty() && !lists_wait) {
        (None, true) => journal.finish_undone()?,
        (None, false) if !waits => {
            journal.finish()?;
        }
        // It is not over while a file of the user's has another name.
        _ => {}
    }
    Ok(out)
}

/// Puts the lines of the games that are `there` again back in the lists that
/// `read` changed, and takes out the ones of `gone`. `true`: some list waits.
pub(super) fn lists_back(
    card: &Card,
    journal: &mut DeviceJournal,
    read: &DeviceJob,
    there: &[InList],
    gone: &[InList],
    env: &CopyEnv,
    out: &mut RemovalUndo,
) -> Result<bool, DeviceError> {
    let lists = (read.games.iter().rev())
        .filter(|g| g.is_list() && !matches!(g.state, GameState::Undone | GameState::Dropped(_)));
    let mut lists_wait = false;
    for g in lists {
        if out.paused.is_some() {
            break;
        }
        let Some((open, to)) = (g.open.as_ref()).and_then(|o| Some((o, &o.files.first()?.to)))
        else {
            continue;
        };
        let dir = to.rsplit_once('/').map_or("", |(dir, _)| dir);
        let all = out.stays.is_empty();
        let step = settle_begun(card, journal, g).and_then(|_| {
            let of = |name: &str| kept(env.data_dir, &read.job, name);
            let Some(list) = &g.list else { return Ok(()) };
            if list.before.is_none() {
                // The job made it, for the pictures of the new versions.
                let taken = take_out_of_list(card, journal, env.data_dir, g, &[], env.cancel)?;
                return match taken {
                    Taken::Kept(why) => Err(Stop::Drop(why)),
                    _ => Ok(()),
                };
            }
            let before = list.before.as_deref().and_then(of);
            let before = before.ok_or(Stop::Drop(CopyWhy::NoBackup))?;
            let roms: Vec<&str> = (there.iter().filter(|of| of.dir == dir))
                .map(|of| &*of.rom)
                .collect();
            let again = Relisted {
                dir,
                lines: lines_of(card, dir, &before, &roms),
                gone: (gone.iter().filter(|of| of.dir == dir))
                    .filter(|of| lines_of(card, dir, &before, &[&of.rom]).is_empty())
                    .map(|of| of.rom.clone())
                    .collect(),
                before: all.then(|| (&*before, of(&list.written))),
                temp: &open.files[0].temp,
                aside: &list.aside,
            };
            put_back_in_list(card, Some((&mut *journal, g.item)), &again, env.cancel)
        });
        let mut waits = !out.stays.is_empty();
        match step {
            Ok(()) => {}
            Err(Stop::Drop(why)) => {
                waits |= why == CopyWhy::UnsavedList;
                out.lists_kept.push((open.system.clone(), why));
            }
            Err(Stop::Kill) => return Err(DeviceError::Cancelled),
            Err(Stop::Pause(why)) => {
                out.paused = Some(why);
                break;
            }
        }
        lists_wait |= waits;
        if !waits && journal.undone(g.item).is_err() {
            out.paused = Some(Paused::ComputerFull);
        }
    }
    Ok(lists_wait)
}

/// Puts back what `job` keeps on the computer with only its manifest, when
/// its journal is lost.
pub fn put_back_kept(
    db: &mut LibraryDb,
    leave: WriteLeave,
    job: &str,
    env: &CopyEnv,
) -> Result<RemovalUndo, DeviceError> {
    let _lease = StorageLease::take(env.library_dir, leave.storage())?;
    if device_job(env.data_dir, job).is_ok() {
        return Err(DeviceError::BadChoice);
    }
    let found = kept_of(env.data_dir, env.roots, job)?;
    let (tag, files) = match found {
        Some((k, _)) => (k.tag.ok_or(DeviceError::ListLost)?, k.files),
        None => return Err(DeviceError::NotFound),
    };
    if tag.storage != leave.storage() && !leave.said_yes() {
        return Err(DeviceError::AskAgain);
    }
    may_begin(&leave, env)?;
    out_of_the_index(db, leave.storage(), files.iter().map(|f| &*f.place), env);
    let card = Card {
        root: leave.path().to_path_buf(),
        watch: leave.watch(&env.write),
    };
    let back = Back {
        env,
        card: &card,
        job,
        keeper: Some(Keeper::open(env.data_dir, tag, job)?),
        moved: OnceCell::new(),
    };
    let mut out = RemovalUndo {
        job: job.to_string(),
        ..RemovalUndo::default()
    };
    let mut games: BTreeMap<usize, Vec<KeptFile>> = BTreeMap::new();
    for f in files {
        games.entry(f.item).or_default().push(f);
    }
    let mut lines: BTreeMap<String, (String, Vec<KeptLine>)> = BTreeMap::new();
    let mut n = 0;
    for files in games.into_values() {
        let open = from_manifest(job, &files, &mut n);
        match back.game(db, &open, &[], None) {
            Ok(()) => {
                let line = files.iter().find_map(|f| f.list_entry.clone());
                if let Some(line) = line {
                    let of = lines.entry(line.dir.clone());
                    let of = of.or_insert_with(|| (open.system.clone(), Vec::new()));
                    of.1.push(line);
                }
                out.back.push(open.title);
            }
            Err(Off::Stop(Stop::Kill)) => return Err(DeviceError::Cancelled),
            Err(Off::Stop(Stop::Pause(why))) => {
                out.paused = Some(why);
                return Ok(out);
            }
            Err(off) => out.stays.push(StaysOff {
                title: open.title,
                system: open.system,
                why: match off {
                    Off::Stays(why) => why,
                    Off::Stop(_) => BackWhy::CardRefused,
                },
            }),
        }
    }
    for (dir, (system, lines)) in lines {
        let own = |n: usize| super::listing::join(&dir, &format!(".coverly-{job}-{n}.tmp"));
        let again = Relisted {
            dir: &dir,
            lines: lines.into_iter().map(|l| (l.rom, l.text)).collect(),
            gone: Vec::new(),
            before: None,
            temp: &own(n),
            aside: &own(n + 1),
        };
        n += 2;
        match put_back_in_list(&card, None, &again, env.cancel) {
            Ok(()) => {}
            Err(Stop::Drop(why)) => out.lists_kept.push((system, why)),
            Err(Stop::Kill) => return Err(DeviceError::Cancelled),
            Err(Stop::Pause(why)) => {
                out.paused = Some(why);
                break;
            }
        }
    }
    Ok(out)
}

/// A game as the journal would say it.
fn from_manifest(job: &str, files: &[KeptFile], n: &mut usize) -> OutgoingGame {
    let first = &files[0];
    let file = |f: &KeptFile| {
        let dir = f.place.rsplit_once('/').map_or("", |(dir, _)| dir);
        *n += 1;
        OutgoingFile {
            rel: f.place.clone(),
            aside: super::listing::join(dir, &format!(".coverly-{job}-{n}.tmp")),
            size: f.size,
            mtime_ns: f.mtime_ns,
            crc32: f.crc32.clone(),
            sha1: f.sha1.clone(),
            safe: SafeIn::Kept {
                name: f.name.clone(),
                why: KeepWhy::NotInLibrary,
            },
            left_by: None,
        }
    };
    OutgoingGame {
        id: String::new(),
        game: first.game.clone(),
        title: first.title.clone(),
        system: first.system.clone(),
        rel: files.last().map_or(String::new(), |f| f.place.clone()),
        files: files.iter().map(file).collect(),
        dirs: Vec::new(),
        pictures: Vec::new(),
        in_list: None,
        pick: None,
        replaced_by: None,
    }
}

/// Why a game does not come back.
pub(super) enum Off {
    Stays(BackWhy),
    Stop(Stop),
}

impl From<Stop> for Off {
    fn from(stop: Stop) -> Off {
        Off::Stop(stop)
    }
}

pub(super) struct Back<'a, 'e> {
    pub env: &'a CopyEnv<'e>,
    pub card: &'a Card<'e>,
    pub job: &'a str,
    /// `None`: what is kept cannot be read.
    pub keeper: Option<Keeper>,
    /// What Coverly moved, read from its journals only if it is needed.
    pub moved: OnceCell<Vec<(PathBuf, Fingerprint)>>,
}

impl Back<'_, '_> {
    /// Gives what is aside its name again. It is the user's own file.
    pub fn names(&self, open: &OutgoingGame) -> Result<(), Off> {
        asides_whole(self.card, self.job, open);
        for f in &open.files {
            if self.card.is_taken(&f.aside)? && !self.card.give(&f.aside, &f.rel, false)? {
                return Err(Off::Stays(BackWhy::NameTaken));
            }
        }
        Ok(self.save(open)?)
    }

    fn save(&self, open: &OutgoingGame) -> Result<(), Stop> {
        let rels: Vec<&str> = open.files.iter().map(|f| &*f.rel).collect();
        self.card.save_named(&rels)?;
        self.card.there()
    }

    /// The files of a game that are not there, and where their bytes are now.
    /// What is at the places of `free` will have gone by then. It writes
    /// nothing.
    pub fn missing<'f>(
        &self,
        db: &LibraryDb,
        open: &'f OutgoingGame,
        stayed: &[String],
        free: &[String],
    ) -> Result<Vec<(&'f OutgoingFile, PathBuf)>, Off> {
        self.card.there()?;
        let mut missing = Vec::new();
        for f in open.files.iter().filter(|f| !stayed.contains(&f.rel)) {
            if !free.contains(&f.rel) && self.card.is_taken(&f.rel)? {
                let path = self.card.path(&f.rel).map_err(|e| self.card.no_way(e))?;
                match read_back(&path, self.env.cancel) {
                    Ok(own) if is_it(f, &own) => continue,
                    Err(Broke::Stopped) => return Err(broke(self.card, Broke::Stopped).into()),
                    _ => return Err(Off::Stays(BackWhy::NameTaken)),
                }
            }
            missing.push((f, self.find(db, open, f)?));
        }
        Ok(missing)
    }

    /// There is room for `files` once `gives` bytes went.
    pub fn has_room(&self, files: &[(&OutgoingFile, PathBuf)], gives: u64) -> Result<(), Off> {
        let bytes: u64 = files.iter().map(|(f, _)| f.size).sum();
        let space = self.env.write.resolver.space(&self.card.root);
        match space.is_some_and(|s| s.free + gives < bytes + SPARE) {
            true => Err(Off::Stop(Stop::Pause(Paused::Full))),
            false => Ok(()),
        }
    }

    /// Puts back the files of a game that are not there: all, or none.
    pub fn game(
        &self,
        db: &LibraryDb,
        open: &OutgoingGame,
        stayed: &[String],
        journal: Option<(&mut DeviceJournal, usize)>,
    ) -> Result<(), Off> {
        let missing = self.missing(db, open, stayed, &[])?;
        self.card.there()?;
        self.has_room(&missing, 0)?;
        if let Some((journal, item)) = journal {
            // From here on, what has a temporary name was written by this.
            let undoing = journal.out(item, OutStep::Undoing);
            undoing.map_err(|e| Off::Stop(journal_full(e)))?;
        }
        self.card.at(Step::Opened, &self.card.root)?;
        for dir in dirs_for(open) {
            if real_dir(&self.card.root, &dir).is_err() {
                self.card.make_dir(&dir)?;
            }
        }
        let written = (missing.iter()).try_for_each(|(f, from)| self.write(f, from));
        if let Err(stop) = written {
            if !matches!(stop, Stop::Kill) {
                self.delete_temps(&missing);
            }
            return Err(stop.into());
        }
        // The sheet last, so that nobody sees half a game.
        for (n, (f, _)) in missing.iter().enumerate() {
            if !self.card.give(&f.aside, &f.rel, false)? {
                self.take_away(&missing[..n]);
                self.delete_temps(&missing[n..]);
                return Err(Off::Stays(BackWhy::NameTaken));
            }
        }
        self.save(open)?;
        self.card.at(Step::NamesFlushed, &self.card.root)?;
        for p in &open.pictures {
            match self.picture(p) {
                Ok(()) | Err(Stop::Drop(_)) => {}
                Err(stop) => return Err(stop.into()),
            }
        }
        Ok(self.card.there()?)
    }

    fn delete_temps(&self, files: &[(&OutgoingFile, PathBuf)]) {
        for (f, _) in files {
            let path = self.card.path(&f.aside);
            let _ = path.map(|path| self.card.delete(&path));
        }
    }

    /// Takes away what was just put there, whose bytes are in `files`.
    fn take_away(&self, files: &[(&OutgoingFile, PathBuf)]) {
        for (f, _) in files {
            let _ = self.card.give(&f.rel, &f.aside, false);
        }
        self.delete_temps(files);
    }

    /// Where the bytes of a file are now, read whole.
    fn find(&self, db: &LibraryDb, open: &OutgoingGame, f: &OutgoingFile) -> Result<PathBuf, Off> {
        let mut places: Vec<PathBuf> = Vec::new();
        let mut away = None;
        match &f.safe {
            SafeIn::Kept { name, .. } => {
                places.extend(self.keeper.as_ref().and_then(|k| k.has(name, f.size)));
            }
            SafeIn::Library { at } => match at.path(self.env.roots) {
                Some(path) => places.push(path),
                None => {
                    let root = self.env.roots.get(&at.root_id);
                    away = root.is_none_or(|r| !r.is_dir()).then(|| at.root_id.clone());
                }
            },
        }
        let inner = f.rel.strip_prefix(&open.rel).filter(|r| r.starts_with('/'));
        let sought = Sought {
            game: open.game.as_deref(),
            inner: inner.map(|r| r.trim_start_matches('/')),
            name: f.rel.rsplit('/').next().unwrap_or(&f.rel),
            size: f.size,
            crc32: Some(&f.crc32),
        };
        if let Ok((there, _)) = candidates(db, self.env.roots, &sought) {
            places.extend(there.iter().filter_map(|e| e.path(self.env.roots)));
        }
        if let Some(path) = self.first_of(f, places)? {
            return Ok(path);
        }
        // What Coverly moved since, also the duplicates that it set aside,
        // and what other jobs keep.
        let moved = self
            .moved
            .get_or_init(|| places_moved_to(self.env.data_dir));
        let crc32 = u32::from_str_radix(&f.crc32, 16).ok();
        let may_be =
            |fp: &Fingerprint| fp.size == f.size && (fp.crc32.is_none() || fp.crc32 == crc32);
        let mut more = kept_like(self.env.data_dir, f.size, &f.sha1);
        more.extend(
            moved
                .iter()
                .filter(|(_, fp)| may_be(fp))
                .map(|(at, _)| at.clone()),
        );
        if let Some(path) = self.first_of(f, more)? {
            return Ok(path);
        }
        Err(Off::Stays(match away {
            Some(root_id) => BackWhy::Away { root_id },
            None => BackWhy::Nowhere,
        }))
    }

    /// The first of `places` that has the bytes of `f`, read whole.
    fn first_of(&self, f: &OutgoingFile, places: Vec<PathBuf>) -> Result<Option<PathBuf>, Off> {
        let mut seen = BTreeSet::new();
        for path in places {
            if !seen.insert(path.clone()) {
                continue;
            }
            match read_back(&path, self.env.cancel) {
                Ok(sums) if is_it(f, &sums) => return Ok(Some(path)),
                Err(Broke::Stopped) => return Err(broke(self.card, Broke::Stopped).into()),
                _ => {}
            }
        }
        Ok(None)
    }

    /// Writes a file with its temporary name, and reads it back.
    fn write(&self, f: &OutgoingFile, from: &PathBuf) -> Result<(), Stop> {
        let card = self.card;
        card.there()?;
        let temp = card.path(&f.aside).map_err(|e| card.no_way(e))?;
        card.delete(&temp)?;
        // It was there a moment ago: the next undo looks for another.
        let mut source = File::open(from).map_err(|_| Stop::Pause(Paused::Stopped))?;
        let mut out = create_new(&temp).map_err(|e| card.broke(e))?;
        card.at(Step::Temp, &temp)?;
        let mut killed = false;
        let mut through = |_| match act(Step::Part, &temp) {
            Act::Go => Ok(()),
            Act::Fail(e) => Err(e),
            Act::Kill => {
                killed = true;
                Err(std::io::Error::other("killed"))
            }
        };
        let poured = pour(&mut source, Some(&mut out), self.env.cancel, &mut through);
        if killed {
            return Err(Stop::Kill);
        }
        let sums = poured.map_err(|e| match e {
            Broke::From(_) => Stop::Pause(Paused::Stopped),
            e => broke(card, e),
        })?;
        // A date that the card cannot keep is no reason to leave the game.
        let since = Duration::from_nanos(u64::try_from(f.mtime_ns).unwrap_or(0));
        let _ = out.set_modified(SystemTime::UNIX_EPOCH + since);
        card.at(Step::Written, &temp)?;
        out.sync_all().map_err(|e| card.broke(e))?;
        drop(out);
        card.at(Step::Flushed, &temp)?;
        let back = read_back(&temp, self.env.cancel).map_err(|e| broke(card, e))?;
        card.at(Step::ReadBack, &temp)?;
        card.there()?;
        match sums == back && is_it(f, &back) {
            true => Ok(()),
            false => Err(Stop::Drop(CopyWhy::ReadBack)),
        }
    }

    /// Puts back a picture from the backups of the job.
    fn picture(&self, p: &OutgoingPicture) -> Result<(), Stop> {
        let bytes = kept(self.env.data_dir, self.job, &p.backup);
        let Some(bytes) = bytes.filter(|b| Sums::of(b).sha1 == p.sha1) else {
            return Ok(());
        };
        if self.card.is_taken(&p.rel)? {
            return Ok(());
        }
        let dir = p.rel.rsplit_once('/').map_or("", |(dir, _)| dir);
        match real_dir(&self.card.root, dir) {
            Ok(_) => {}
            Err(super::NoWay::Io(e)) if e.kind() == ErrorKind::NotFound => {
                self.card.make_dir(dir)?;
            }
            Err(e) => return Err(self.card.no_way(e)),
        }
        let temp = super::listing::join(dir, &format!(".coverly-{}-p{}.tmp", self.job, p.backup));
        let path = self.card.path(&temp).map_err(|e| self.card.no_way(e))?;
        self.card.delete(&path)?;
        self.card.write_list(&temp, &bytes, self.env.cancel)?;
        if !self.card.give(&temp, &p.rel, false)? {
            self.card.delete(&path)?;
        }
        self.card.save_named(&[&p.rel])
    }
}

/// The folders that the files of a game need, the outer ones first.
fn dirs_for(open: &OutgoingGame) -> Vec<String> {
    let mut out: BTreeSet<String> = open.dirs.iter().cloned().collect();
    for f in &open.files {
        let mut dir = &*f.rel;
        while let Some((above, _)) = dir.rsplit_once('/') {
            out.insert(above.to_string());
            dir = above;
        }
    }
    out.into_iter().collect()
}

/// What the user had said of a game that is back, and what Coverly had left.
/// The next read finds the rest.
pub(super) fn restore_rows(
    db: &mut LibraryDb,
    storage: &str,
    open: &OutgoingGame,
) -> Result<(), DeviceError> {
    let tx = (db.conn_mut()).transaction_with_behavior(TransactionBehavior::Immediate)?;
    // One that changed its version never stopped going there.
    if let Some(game) = open.game.as_ref().filter(|_| open.replaced_by.is_none()) {
        tx.execute(
            "DELETE FROM device_picks WHERE game_id = ?2 AND take = 0
               AND device_id = (SELECT device_id FROM device_storages WHERE id = ?1)",
            [storage, game],
        )?;
        if let Some(p) = open.pick {
            tx.execute(
                "INSERT OR IGNORE INTO device_picks (device_id, game_id, take, as_is, beside)
                 SELECT s.device_id, g.id, ?3, ?4, ?5 FROM device_storages s, games g
                 WHERE s.id = ?1 AND g.id = ?2",
                params![storage, game, p.take, p.as_is, p.beside],
            )?;
        }
    }
    let files =
        (open.files.iter()).map(|f| (&f.rel, f.size, f.mtime_ns, &f.crc32, &f.sha1, &f.left_by));
    let pictures =
        (open.pictures.iter()).map(|p| (&p.rel, p.size, p.mtime_ns, &p.crc32, &p.sha1, &p.left_by));
    for (rel, size, date, crc32, sha1, by) in files.chain(pictures) {
        let Some(by) = by else { continue };
        tx.execute(
            "INSERT OR REPLACE INTO device_left
               (storage_id, rel_path, game_id, part, size, mtime_ns, crc32, sha1, verified, job)
             SELECT s.id, ?2, (SELECT id FROM games WHERE id = ?3), ?4, ?5, ?6, ?7, ?8, 1, ?9
             FROM device_storages s WHERE s.id = ?1",
            params![
                storage,
                rel,
                open.game,
                by.part,
                i64::try_from(size).unwrap_or(i64::MAX),
                date,
                crc32,
                sha1,
                by.job
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}
