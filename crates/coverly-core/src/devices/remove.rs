//! Taking games off a card (devices spec V33). A file is deleted only after
//! its bytes were read somewhere else, whole, in this run: in a file of the
//! library that is proven to be another one, or in a copy on the computer
//! that a manifest names. Right before that they are looked for once more.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::SystemTime;

use rusqlite::{OptionalExtension, TransactionBehavior};
use serde::Serialize;

use super::card_io::{read_back, Broke, Sums};
use super::copy::{
    journal_full, may_begin, out_of_the_index, Card, CopyEnv, CopyProgress, CopyWhy, Paused, Step,
    Stop,
};
use super::identity::Held;
use super::journal::{
    paused_job, DeviceJournal, DeviceTag, LeftBy, OutStep, OutgoingFile, OutgoingGame,
    OutgoingPicture, PickBefore, SafeIn,
};
use super::keep::{KeepFail, Keeper, KeptLine, NewKept};
use super::lease::StorageLease;
use super::leave::WriteLeave;
use super::listing::join;
use super::lists::{keep, line_of, remove_from_list, InList, Unlisted};
use super::removal::{
    candidates, has_links, is_apart, KeepWhy, OutFile, PlannedOut, RemovalPlan, Sought, SPARE,
};
use super::undo::forget_places;
use super::{real_file, DeviceError};
use crate::archive::names::name_key;
use crate::library::LibraryDb;
use crate::organize::extract::is_disk_full;
use crate::write::{any_open, mtime_ns, same_file, Known};

/// Why a game stays on the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutWhy {
    /// A file is not the one of the preview.
    Changed,
    /// A program has a file of it open.
    InUse,
    /// The file on the card may be the one of the library.
    MayBeLibrary,
    /// What the library had is not there any more, or it is another file.
    LibraryChanged,
    /// The computer has no room for the copy.
    NoRoomToKeep,
    /// The computer could not keep the copy.
    NotKept,
    /// The card did not let it.
    CardRefused,
}

impl OutWhy {
    const ALL: [OutWhy; 7] = [
        OutWhy::Changed,
        OutWhy::InUse,
        OutWhy::MayBeLibrary,
        OutWhy::LibraryChanged,
        OutWhy::NoRoomToKeep,
        OutWhy::NotKept,
        OutWhy::CardRefused,
    ];

    pub fn key(self) -> &'static str {
        match self {
            OutWhy::Changed => "changed",
            OutWhy::InUse => "in-use",
            OutWhy::MayBeLibrary => "may-be-library",
            OutWhy::LibraryChanged => "library-changed",
            OutWhy::NoRoomToKeep => "no-room-to-keep",
            OutWhy::NotKept => "not-kept",
            OutWhy::CardRefused => "card-refused",
        }
    }

    pub fn parse(key: &str) -> Option<OutWhy> {
        Self::ALL.into_iter().find(|w| w.key() == key)
    }
}

/// A game that left the card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RemovedGame {
    /// Of the game on the card.
    pub id: String,
    pub title: String,
    pub system: String,
    /// Some file of it is kept on the computer.
    pub kept: bool,
    /// The files that could not be deleted: they are there with their names.
    pub stayed: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RemovalReport {
    pub job: String,
    pub removed: Vec<RemovedGame>,
    /// By the id of the game on the card.
    pub failed: Vec<(String, OutWhy)>,
    pub paused: Option<Paused>,
    /// Games that a paused job did not take off yet.
    pub left: usize,
    /// The systems whose list of games does not name them any more.
    pub lists: Vec<String>,
    /// Their lists stay as they were.
    pub lists_failed: Vec<(String, CopyWhy)>,
}

/// What stops a game.
pub(super) enum Halt {
    /// Only this one. It is whole, with its names.
    Drop(OutWhy),
    Stop(Stop),
}

impl From<Stop> for Halt {
    fn from(stop: Stop) -> Halt {
        match stop {
            Stop::Drop(_) => Halt::Drop(OutWhy::CardRefused),
            stop => Halt::Stop(stop),
        }
    }
}

fn full(e: crate::write::WriteError) -> Halt {
    Halt::Stop(journal_full(e))
}

/// A file that was read, and where its bytes are.
struct Ready {
    file: OutgoingFile,
    known: Known,
}

pub(super) struct Remover<'a, 'e> {
    pub db: &'a mut LibraryDb,
    pub env: &'a CopyEnv<'e>,
    pub storage: String,
    pub card: Card<'e>,
    pub journal: DeviceJournal,
    pub keeper: Keeper,
    pub said: Held,
    pub temps: u32,
    pub report: RemovalReport,
}

/// Takes the games of `plan` off the card of `leave`. What stops it leaves
/// the job paused, and each game in one of the places where it may be.
pub fn remove_games_from(
    db: &mut LibraryDb,
    leave: WriteLeave,
    plan: &RemovalPlan,
    env: &CopyEnv,
) -> Result<RemovalReport, DeviceError> {
    if leave.storage() != plan.storage || plan.games.is_empty() {
        return Err(DeviceError::BadChoice);
    }
    let _lease = StorageLease::take(env.library_dir, leave.storage())?;
    if let Some(job) = paused_job(env.data_dir, leave.storage())? {
        return Err(DeviceError::Busy { job });
    }
    let tag = DeviceTag::of(db, leave.storage())?;
    may_begin(&leave, env)?;
    let paths = plan.games.iter().flat_map(|g| &g.files).map(|f| &*f.rel);
    out_of_the_index(db, leave.storage(), paths, env);
    let journal =
        DeviceJournal::begin_removal(leave.path(), env.data_dir, tag.clone(), &plan.games)?;
    let keeper = Keeper::open(env.data_dir, tag, journal.job())?;
    let mut run = Remover {
        db,
        env,
        storage: leave.storage().to_string(),
        card: Card {
            root: leave.path().to_path_buf(),
            watch: leave.watch(&env.write),
        },
        report: RemovalReport {
            job: journal.job().to_string(),
            ..RemovalReport::default()
        },
        journal,
        keeper,
        said: env.write.answers.holding(leave.path()),
        temps: 0,
    };
    let todo: Vec<(usize, &PlannedOut)> = plan.games.iter().enumerate().collect();
    let mut gone = Vec::new();
    run.games(&todo, &mut gone)?;
    run.end(&gone, plan.games.len())
}

impl Remover<'_, '_> {
    /// Takes `todo` off, one after another. `gone`: the lines of the lists
    /// that name what went.
    pub fn games(
        &mut self,
        todo: &[(usize, &PlannedOut)],
        gone: &mut Vec<(String, InList)>,
    ) -> Result<(), DeviceError> {
        let total = todo.iter().map(|(_, g)| g.bytes()).sum();
        let mut bytes = 0;
        for (n, (item, game)) in todo.iter().enumerate() {
            (self.env.progress)(CopyProgress {
                game: n + 1,
                games: todo.len(),
                title: game.title.clone(),
                bytes,
                total,
            });
            bytes += game.bytes();
            let why = match self.one(*item, game) {
                Ok(stayed) => {
                    let in_list = game.in_list.clone().filter(|_| stayed.0.is_empty());
                    gone.extend(in_list.map(|of| (game.system.clone(), of)));
                    self.report.removed.push(RemovedGame {
                        id: game.id.clone(),
                        title: game.title.clone(),
                        system: game.system.clone(),
                        kept: stayed.1,
                        stayed: stayed.0,
                    });
                    continue;
                }
                Err(Halt::Drop(why)) => why,
                Err(Halt::Stop(Stop::Kill)) => return Err(DeviceError::Cancelled),
                Err(Halt::Stop(Stop::Pause(why))) => {
                    self.report.paused = Some(why);
                    self.report.left = todo.len() - n;
                    return Ok(());
                }
                Err(Halt::Stop(Stop::Drop(_))) => OutWhy::CardRefused,
            };
            let dropped = OutStep::Dropped {
                why: why.key().into(),
            };
            if self.journal.out(*item, dropped).is_err() {
                self.report.paused = Some(Paused::ComputerFull);
                self.report.left = todo.len() - n;
                return Ok(());
            }
            self.report.failed.push((game.id.clone(), why));
        }
        Ok(())
    }

    /// Takes the lines of `gone` out of the lists, and ends the job. `first`:
    /// a number that no game of the job has.
    pub fn end(
        mut self,
        gone: &[(String, InList)],
        first: usize,
    ) -> Result<RemovalReport, DeviceError> {
        let mut dirs: BTreeMap<&str, (&str, Vec<String>)> = BTreeMap::new();
        for (system, of) in gone {
            let list = dirs.entry(&of.dir).or_insert((system, Vec::new()));
            list.1.push(of.rom.clone());
        }
        for (n, (dir, (system, roms))) in dirs.into_iter().enumerate() {
            if self.report.paused.is_some() {
                break;
            }
            let of = Unlisted {
                item: first + n,
                system,
                dir,
                roms: &roms,
            };
            let done = remove_from_list(
                &self.card,
                &mut self.journal,
                self.env.data_dir,
                &of,
                &mut self.temps,
                self.env.cancel,
            );
            match done {
                Ok(true) => self.report.lists.push(system.to_string()),
                Ok(false) => {}
                Err(Stop::Drop(why)) => {
                    let of = (system.to_string(), why);
                    self.report.lists_failed.push(of);
                }
                Err(Stop::Kill) => return Err(DeviceError::Cancelled),
                Err(Stop::Pause(why)) => self.report.paused = Some(why),
            }
        }
        if self.card.there().is_ok() {
            self.said.renew();
        }
        if self.report.paused.is_none() {
            self.journal.finish()?;
        }
        Ok(self.report)
    }

    /// Takes a game off: the files that could not be deleted, and whether a
    /// copy of some is kept.
    fn one(&mut self, item: usize, game: &PlannedOut) -> Result<(Vec<String>, bool), Halt> {
        let (open, known) = self.get_ready(item, game, None)?;
        self.aside(&open)?;
        let stayed = self.finish_off(item, &open, &known, &[])?;
        Ok((stayed, open.is_kept()))
    }

    /// Finds the bytes of a game somewhere else, or keeps them, and notes
    /// that it is about to go. `replaced_by`: the files of its new version.
    pub fn get_ready(
        &mut self,
        item: usize,
        game: &PlannedOut,
        replaced_by: Option<Vec<String>>,
    ) -> Result<(OutgoingGame, Vec<Option<Known>>), Halt> {
        if self.env.cancel.load(Ordering::Relaxed) {
            return Err(Halt::Stop(Stop::Pause(Paused::Stopped)));
        }
        self.card.there()?;
        let mut ready = Vec::new();
        for file in &game.files {
            let safe = self.make_safe(item, game, file)?;
            ready.push(safe);
        }
        let pictures = self.pictures(item, game)?;
        // What was read was of this card.
        self.card.there()?;
        let paths: Vec<PathBuf> = (ready.iter())
            .map(|r| self.card.root.join(&r.file.rel))
            .collect();
        if any_open(paths.iter().map(PathBuf::as_path)) {
            return Err(Halt::Drop(OutWhy::InUse));
        }
        let open = OutgoingGame {
            id: game.id.clone(),
            game: game.game.clone(),
            title: game.title.clone(),
            system: game.system.clone(),
            rel: game.rel.clone(),
            files: ready.iter().map(|r| r.file.clone()).collect(),
            dirs: game.dirs.clone(),
            pictures,
            in_list: game.in_list.clone(),
            pick: self.pick_before(game),
            replaced_by,
        };
        let out = Box::new(open.clone());
        self.journal
            .out(item, OutStep::Open { out })
            .map_err(full)?;
        self.card.at(Step::Opened, &self.card.root)?;
        let known = ready.iter().map(|r| Some(r.known)).collect();
        Ok((open, known))
    }

    /// Sets the files of a game aside, and looks for their bytes once more.
    /// If they are not there, it has its names again.
    pub fn aside(&self, open: &OutgoingGame) -> Result<(), Halt> {
        if let Err(why) = self.set_aside(open).and_then(|()| self.look_again(open)) {
            return Err(match why {
                Halt::Stop(Stop::Kill) => why,
                // A card that left has them aside until the job goes on.
                why => match self.names_back(open) {
                    Err(Halt::Stop(stop)) => Halt::Stop(stop),
                    Err(Halt::Drop(_)) => Halt::Stop(Stop::Pause(Paused::CardFailed)),
                    Ok(()) => why,
                },
            });
        }
        Ok(())
    }

    /// Deletes what is aside: the files that could not be are returned.
    /// `new`: see [`Remover::delete`].
    pub fn finish_off(
        &mut self,
        item: usize,
        open: &OutgoingGame,
        known: &[Option<Known>],
        new: &[String],
    ) -> Result<Vec<String>, Halt> {
        self.journal.out(item, OutStep::Going).map_err(full)?;
        self.card.at(Step::Going, &self.card.root)?;
        let stayed = self.delete(open, known, new)?;
        self.close(item, open, &stayed)?;
        Ok(stayed)
    }

    /// Reads a file of the card whole, and finds its bytes in the library or
    /// keeps a copy of it.
    fn make_safe(&mut self, item: usize, game: &PlannedOut, f: &OutFile) -> Result<Ready, Halt> {
        let path = self.unchanged(f)?;
        let began = SystemTime::now();
        let inner = f.rel.strip_prefix(&game.rel).filter(|_| game.is_folder);
        let mut sought = Sought {
            game: game.game.as_deref(),
            inner: inner.map(|r| r.trim_start_matches('/')),
            name: f.rel.rsplit('/').next().unwrap_or(&f.rel),
            size: f.size,
            crc32: None,
        };
        let sought_in = |db: &LibraryDb, of: &Sought| {
            candidates(db, self.env.roots, of).map_err(|_| Halt::Drop(OutWhy::NotKept))
        };
        let (mut there, away) = sought_in(self.db, &sought)?;
        let mut sums = None;
        // One with those bytes may have another name there.
        if !there.is_empty() || has_that_size(self.db, f.size) {
            let own = self.read(&path)?;
            sought.crc32 = Some(&own.crc32);
            there.extend(sought_in(self.db, &sought)?.0);
            sums = Some(own);
        }
        let mut why = match (there.is_empty(), away) {
            (true, true) => KeepWhy::Offline,
            (true, false) => KeepWhy::NotInLibrary,
            _ => KeepWhy::Differs,
        };
        let mut elsewhere = None;
        for one in there {
            let (Some(root), Some(at)) =
                (self.env.roots.get(&one.root_id), one.path(self.env.roots))
            else {
                continue;
            };
            if same_file(&path, &at) {
                return Err(Halt::Drop(OutWhy::MayBeLibrary));
            }
            // An error of the library is a file that it does not have.
            let its = match read_back(&at, self.env.cancel) {
                Ok(its) => its,
                Err(Broke::Stopped) => return Err(Halt::Stop(Stop::Pause(Paused::Stopped))),
                Err(_) => continue,
            };
            // Nor may it have changed while it was read.
            if Some(&its) != sums.as_ref() || one.path(self.env.roots).is_none() {
                continue;
            }
            if game.library_cut {
                why = KeepWhy::Incomplete;
            } else if is_apart(self.env.write.resolver, &self.card.root, root) {
                let own = self.unchanged(f).and(Ok(its))?;
                return self.ready(f, own, SafeIn::Library { at: one }, began);
            } else {
                (why, elsewhere) = (KeepWhy::NotApart, Some(one));
            }
        }

        let space = self.env.write.resolver.space(self.env.data_dir);
        if space.is_some_and(|s| s.free < f.size + SPARE) {
            return Err(Halt::Drop(OutWhy::NoRoomToKeep));
        }
        let new = NewKept {
            place: f.rel.clone(),
            title: game.title.clone(),
            system: game.system.clone(),
            game: game.game.clone(),
            item,
            list_entry: game.in_list.as_ref().and_then(|of| {
                Some(KeptLine {
                    dir: of.dir.clone(),
                    rom: of.rom.clone(),
                    text: line_of(&self.card, of)?,
                })
            }),
            elsewhere,
        };
        let began = SystemTime::now();
        let kept = match self.keeper.add(&path, new, self.env.cancel) {
            Ok(kept) => kept,
            Err(KeepFail::Card(e)) => return Err(self.card.broke(e).into()),
            Err(KeepFail::Computer(e)) if is_disk_full(&e) => {
                return Err(Halt::Drop(OutWhy::NoRoomToKeep))
            }
            Err(KeepFail::Computer(_) | KeepFail::NotKept) => {
                return Err(Halt::Drop(OutWhy::NotKept))
            }
            Err(KeepFail::Stopped) => return Err(Halt::Stop(Stop::Pause(Paused::Stopped))),
            Err(KeepFail::Kill) => return Err(Halt::Stop(Stop::Kill)),
        };
        let own = Sums {
            size: kept.size,
            crc32: kept.crc32,
            sha1: kept.sha1,
        };
        self.unchanged(f)?;
        if sums.is_some_and(|before| before != own) {
            return Err(Halt::Drop(OutWhy::Changed));
        }
        let name = kept.name;
        self.ready(f, own, SafeIn::Kept { name, why }, began)
    }

    fn ready(
        &mut self,
        f: &OutFile,
        own: Sums,
        safe: SafeIn,
        began: SystemTime,
    ) -> Result<Ready, Halt> {
        let crc32 = u32::from_str_radix(&own.crc32, 16);
        let known = Known {
            len: own.size,
            mtime_ns: f.mtime_ns,
            crc32: crc32.map_err(|_| Halt::Drop(OutWhy::Changed))?,
            began,
        };
        if own.size != f.size {
            return Err(Halt::Drop(OutWhy::Changed));
        }
        let dir = f.rel.rsplit_once('/').map_or("", |(dir, _)| dir);
        let name = format!(".coverly-{}-{}.tmp", self.journal.job(), self.temps);
        self.temps += 1;
        let file = OutgoingFile {
            rel: f.rel.clone(),
            aside: join(dir, &name),
            size: f.size,
            mtime_ns: f.mtime_ns,
            crc32: own.crc32,
            sha1: own.sha1,
            safe,
            left_by: self.left_by(&f.rel),
        };
        Ok(Ready { file, known })
    }

    /// The path of a file that is as the user was shown, and is only there.
    fn unchanged(&self, f: &OutFile) -> Result<PathBuf, Halt> {
        let Ok((path, meta)) = real_file(&self.card.root, &f.rel) else {
            self.card.there()?;
            return Err(Halt::Drop(OutWhy::Changed));
        };
        if meta.len() != f.size || meta.modified().map_or(0, mtime_ns) != f.mtime_ns {
            return Err(Halt::Drop(OutWhy::Changed));
        }
        match has_links(&meta) {
            true => Err(Halt::Drop(OutWhy::MayBeLibrary)),
            false => Ok(path),
        }
    }

    fn read(&self, path: &Path) -> Result<Sums, Halt> {
        read_back(path, self.env.cancel).map_err(|e| match e {
            Broke::Stopped => Halt::Stop(Stop::Pause(Paused::Stopped)),
            Broke::From(e) | Broke::To(e) => self.card.broke(e).into(),
        })
    }

    /// The pictures of the game that are still the ones that Coverly left,
    /// with a copy in the backups of the job. The others stay.
    fn pictures(&self, item: usize, game: &PlannedOut) -> Result<Vec<OutgoingPicture>, Halt> {
        let mut out = Vec::new();
        for (n, f) in game.pictures.iter().enumerate() {
            let Ok(path) = self.unchanged(f) else {
                continue;
            };
            let left: Option<(String, String)> = (self.db.conn())
                .query_row(
                    "SELECT crc32, sha1 FROM device_left WHERE storage_id = ?1 AND rel_path = ?2",
                    [&self.storage, &f.rel],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .unwrap_or_default();
            let bytes = fs::read(&path).map_err(|e| self.card.broke(e))?;
            let own = Sums::of(&bytes);
            if left != Some((own.crc32.clone(), own.sha1.clone())) || own.size != f.size {
                continue;
            }
            let backup = format!("{item}-picture-{n}");
            keep(self.env.data_dir, self.journal.job(), &backup, &bytes)?;
            out.push(OutgoingPicture {
                rel: f.rel.clone(),
                size: f.size,
                mtime_ns: f.mtime_ns,
                crc32: own.crc32,
                sha1: own.sha1,
                backup,
                left_by: self.left_by(&f.rel),
            });
        }
        Ok(out)
    }

    /// The sheet first, so that nobody sees half a game.
    fn set_aside(&self, open: &OutgoingGame) -> Result<(), Halt> {
        for f in open.files.iter().rev() {
            if !self.card.give(&f.rel, &f.aside, false)? {
                return Err(Halt::Drop(OutWhy::CardRefused));
            }
        }
        self.card.save_names(&dirs_of(open))?;
        let asides: Vec<&str> = open.files.iter().map(|f| &*f.aside).collect();
        self.card.save_renamed(&asides)?;
        Ok(self.card.at(Step::SetAside, &self.card.root)?)
    }

    /// The bytes of each file that is aside are still where they were read.
    /// If they are not, that file and the one aside were the same.
    pub fn look_again(&self, open: &OutgoingGame) -> Result<(), Halt> {
        for f in &open.files {
            if !self.is_safe(f) {
                return Err(Halt::Drop(match f.safe {
                    SafeIn::Library { .. } => OutWhy::LibraryChanged,
                    SafeIn::Kept { .. } => OutWhy::NotKept,
                }));
            }
        }
        self.card.there()?;
        Ok(self.card.at(Step::LookedAgain, &self.card.root)?)
    }

    fn is_safe(&self, f: &OutgoingFile) -> bool {
        let at = match &f.safe {
            SafeIn::Library { at } => at.path(self.env.roots),
            SafeIn::Kept { name, .. } => self.keeper.has(name, f.size),
        };
        let aside = self.card.path(&f.aside);
        at.is_some_and(|at| aside.map_or(true, |aside| !same_file(&aside, &at)))
    }

    /// Gives the files that are aside their names again. None was deleted.
    pub fn names_back(&self, open: &OutgoingGame) -> Result<(), Halt> {
        let mut all = true;
        for f in &open.files {
            if self.card.is_taken(&f.aside)? {
                all &= self.card.give(&f.aside, &f.rel, false)?;
            }
        }
        let rels: Vec<&str> = open.files.iter().map(|f| &*f.rel).collect();
        self.card.save_named(&rels)?;
        match all {
            true => Ok(()),
            false => Err(Halt::Drop(OutWhy::CardRefused)),
        }
    }

    /// Deletes what is aside. The ones that a program wrote in, or has open,
    /// have their names again, and are returned. `known`: what is aside, or
    /// `None` if it is not what was read. `new`: the files of its new version
    /// that have their names already, so what has one of them is not of `open`.
    pub fn delete(
        &self,
        open: &OutgoingGame,
        known: &[Option<Known>],
        new: &[String],
    ) -> Result<Vec<String>, Halt> {
        let mut stayed = Vec::new();
        for (f, known) in open.files.iter().zip(known).rev() {
            if !self.card.is_taken(&f.aside)? {
                // A run that was cut may have given it back.
                let is_new = new.iter().any(|rel| name_key(rel) == name_key(&f.rel));
                if !is_new && self.card.is_taken(&f.rel)? {
                    stayed.push(f.rel.clone());
                }
                continue;
            }
            let path = self.card.path(&f.aside).map_err(|e| self.card.no_way(e))?;
            let is_gone = match known {
                Some(known) if self.is_safe(f) => {
                    self.card.take_out(&path, known, self.journal.job())?
                }
                _ => false,
            };
            if !is_gone {
                if !self.card.give(&f.aside, &f.rel, false)? {
                    return Err(Halt::Stop(Stop::Pause(Paused::CardFailed)));
                }
                stayed.push(f.rel.clone());
            }
        }
        Ok(stayed)
    }

    /// The folders, the pictures and what is known of a game whose files are
    /// gone.
    pub fn close(
        &mut self,
        item: usize,
        open: &OutgoingGame,
        stayed: &[String],
    ) -> Result<(), Halt> {
        let mut rels: Vec<&str> = open.files.iter().map(|f| &*f.rel).collect();
        if stayed.is_empty() {
            for p in &open.pictures {
                match self.drop_picture(p) {
                    Ok(()) | Err(Halt::Drop(_)) => {}
                    Err(stop) => return Err(stop),
                }
            }
            rels.extend(open.pictures.iter().map(|p| &*p.rel));
        }
        self.card.save_gone(rels.iter().copied())?;
        // A file that stayed was given its name again.
        let back: Vec<&str> = stayed.iter().map(String::as_str).collect();
        self.card.save_named(&back)?;
        self.card.delete_empty(&open.dirs)?;
        self.card.save_gone(open.dirs.iter().map(|d| &**d))?;
        self.card.there()?;
        let done = OutStep::Done {
            stayed: stayed.to_vec(),
        };
        self.journal.out(item, done).map_err(full)?;
        self.card.at(Step::Done, &self.card.root)?;
        // They are made again from the journal if this fails.
        let _ = forget_game(self.db, &self.storage, open, stayed);
        Ok(self.card.at(Step::Stored, &self.card.root)?)
    }

    fn drop_picture(&self, p: &OutgoingPicture) -> Result<(), Halt> {
        let f = OutFile {
            rel: p.rel.clone(),
            size: p.size,
            mtime_ns: p.mtime_ns,
        };
        let path = self.unchanged(&f)?;
        let began = SystemTime::now();
        let own = self.read(&path)?;
        if (&own.crc32, &own.sha1) == (&p.crc32, &p.sha1) {
            if let Ok(crc32) = u32::from_str_radix(&p.crc32, 16) {
                let known = Known {
                    len: p.size,
                    mtime_ns: p.mtime_ns,
                    crc32,
                    began,
                };
                self.card.take_out(&path, &known, self.journal.job())?;
            }
        }
        Ok(())
    }

    fn left_by(&self, rel: &str) -> Option<LeftBy> {
        let row = self.db.conn().query_row(
            "SELECT part, job FROM device_left WHERE storage_id = ?1 AND rel_path = ?2",
            [&*self.storage, rel],
            |r| {
                Ok(LeftBy {
                    part: r.get(0)?,
                    job: r.get(1)?,
                })
            },
        );
        row.ok()
    }

    fn pick_before(&self, game: &PlannedOut) -> Option<PickBefore> {
        let game = game.game.as_ref()?;
        let row = self.db.conn().query_row(
            "SELECT p.take, p.as_is, p.beside FROM device_picks p
               JOIN device_storages s ON s.device_id = p.device_id
             WHERE s.id = ?1 AND p.game_id = ?2",
            [&self.storage, game],
            |r| {
                Ok(PickBefore {
                    take: r.get(0)?,
                    as_is: r.get(1)?,
                    beside: r.get(2)?,
                })
            },
        );
        row.ok()
    }
}

fn dirs_of(open: &OutgoingGame) -> Vec<String> {
    let dir = |f: &OutgoingFile| f.rel.rsplit_once('/').map_or("", |(d, _)| d).to_string();
    let dirs: BTreeSet<String> = open.files.iter().map(dir).collect();
    dirs.into_iter().collect()
}

fn has_that_size(db: &LibraryDb, size: u64) -> bool {
    let size = i64::try_from(size).unwrap_or(i64::MAX);
    let has = db.conn().query_row(
        "SELECT EXISTS (SELECT 1 FROM files WHERE size = ?1 AND crc32 IS NOT NULL
           AND missing_since IS NULL)",
        [size],
        |r| r.get(0),
    );
    has.unwrap_or(true)
}

/// Takes out of the database a game that left the card, and says «este no»
/// of it at once, or the next copy would bring it back. Not while the card
/// has another copy of it.
pub(super) fn forget_game(
    db: &mut LibraryDb,
    storage: &str,
    open: &OutgoingGame,
    stayed: &[String],
) -> Result<(), DeviceError> {
    let tx = (db.conn_mut()).transaction_with_behavior(TransactionBehavior::Immediate)?;
    // The new version may have its name.
    let new = open.replaced_by.as_deref().unwrap_or_default();
    let gone: BTreeSet<&str> = (open.files.iter().map(|f| &*f.rel))
        .chain(open.pictures.iter().map(|p| &*p.rel))
        .filter(|rel| !stayed.iter().chain(new).any(|s| s == rel))
        .collect();
    forget_places(&tx, storage, &gone, None)?;
    if stayed.is_empty() {
        // A folder that stays with what nobody knows is no game any more.
        tx.execute("DELETE FROM device_games WHERE id = ?1", [&open.id])?;
        // One that changed its version still goes there.
        let gone = open.game.as_ref().filter(|_| open.replaced_by.is_none());
        if let Some(game) = gone {
            tx.execute(
                "INSERT INTO device_picks (device_id, game_id, take, as_is)
                 SELECT s.device_id, g.id, 0, 0 FROM device_storages s, games g
                 WHERE s.id = ?1 AND g.id = ?2 AND NOT EXISTS (
                   SELECT 1 FROM device_games o JOIN device_storages t ON t.id = o.storage_id
                   WHERE t.device_id = s.device_id AND o.game_id = g.id
                     AND o.missing_since IS NULL)
                 ON CONFLICT (device_id, game_id) DO UPDATE SET take = 0, as_is = 0, beside = 0",
                [storage, game],
            )?;
            tx.execute(
                "DELETE FROM device_held WHERE storage_id = ?1 AND game_id = ?2",
                [storage, game],
            )?;
        }
    }
    tx.commit().map_err(|e| io::Error::other(e).into())
}
