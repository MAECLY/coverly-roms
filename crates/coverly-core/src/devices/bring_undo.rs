//! Undoing an import from a card (devices spec V36). The card may not have
//! the game any more, so what came is deleted only when the same bytes were
//! read somewhere else in this run ([`super::may_go`]): a game goes whole or
//! stays whole.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde::Serialize;

use super::bring::{BesideGame, BroughtGame};
use super::bring_job::{
    find_location, its_storage, names_back, rescan, saved, settle, take_one, BringEnv, Shelves,
};
use super::copy::{act, Act, Step};
use super::journal::paused_job;
use super::lease::StorageLease;
use super::leave::{hold_to_read, OpenCard};
use super::may_go::{Came as Brought, Going, MayGo, Places, Stays};
use super::pairs::{pair_games, pass_back};
use super::DeviceError;
use crate::library::import::{ImportCounts, ImportStatus};
use crate::library::{LibraryDb, LibraryDbError};
use crate::time::now_unix;
use crate::write::bring::{
    begin_undoing, bring_jobs, bring_lines, end_undoing, is_undoing, BringLines, Came, CameFile,
};
use crate::write::{later_jobs_at, name_key, HeldDisks, WriteError, Writer};

/// Why a game stays in the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StaysHere {
    /// Nowhere else are all its bytes: neither on the card.
    OnlyCopy,
    /// It is not as it came, or a program has it open.
    Changed,
    /// It did not get to come whole, and it cannot be told whose it is.
    Unknown,
}

impl From<Stays> for StaysHere {
    fn from(why: Stays) -> StaysHere {
        match why {
            Stays::OnlyCopy => StaysHere::OnlyCopy,
            Stays::Changed => StaysHere::Changed,
            Stays::Unknown => StaysHere::Unknown,
        }
    }
}

/// A game that stays, whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeptHere {
    pub title: String,
    /// The file that keeps it.
    pub path: PathBuf,
    pub why: StaysHere,
    /// All of its files that are there.
    pub files: Vec<PathBuf>,
}

/// How an undo ended. What is not in `gone` was not deleted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BringUndo {
    /// The jobs that are undone.
    pub jobs: Vec<String>,
    /// The titles of the games that left the library.
    pub gone: Vec<String>,
    pub kept: Vec<KeptHere>,
    /// Files that are not where they came to: somebody moved or deleted them.
    pub not_there: Vec<PathBuf>,
    /// The titles of the games whose other copy may be on the card, or on a
    /// disk, that is not connected. It can be undone again later.
    pub waits: Vec<String>,
    /// The library could not be read again after it.
    pub unread: bool,
}

/// One of the jobs of an import.
struct Part {
    job: String,
    lines: BringLines,
    /// The disk of its location, which is where `lines` says. `None`: it is
    /// not connected, or it cannot be told.
    disk: Option<HeldDisks>,
}

/// Undoes `job` and the others of the same import. Newer jobs over the same
/// folders go first ([`DeviceError::LaterJobs`]), each by its own way.
pub fn undo_bring(db: &mut LibraryDb, job: &str, env: &BringEnv) -> Result<BringUndo, DeviceError> {
    let first = bring_lines(env.data_dir, job)?;
    // Forgotten, its card can only be away.
    let known = match its_storage(db, &first.tag) {
        Ok(known) => Some(known),
        Err(DeviceError::NotConnected | DeviceError::NotTheSame) => None,
        Err(e) => return Err(e),
    };
    let storage = (known.as_ref()).map_or(&first.tag.storage, |(_, storage)| storage);
    let _lease = StorageLease::take(env.library_dir, storage)?;
    let mut parts = parts_of(env.data_dir, job)?;
    for part in &mut parts {
        part.find(db, env)?;
    }
    let is_part = |id: &str| parts.iter().any(|p| p.job == id);
    if let Some(job) = paused_job(env.data_dir, storage)?.filter(|j| !is_part(j)) {
        return Err(DeviceError::Busy { job });
    }
    let mut later: Vec<String> = Vec::new();
    for part in &parts {
        for j in later_jobs_at(env.data_dir, &part.job, Some(&part.lines.root))? {
            if !is_part(&j.job) && !later.contains(&j.job) {
                later.push(j.job);
            }
        }
    }
    if !later.is_empty() {
        later.sort_by(|a, b| b.cmp(a));
        return Err(DeviceError::LaterJobs { jobs: later });
    }
    let card = match known.is_some() {
        true => match hold_to_read(db, storage, &env.write) {
            Ok(card) => Some(card),
            Err(DeviceError::NotConnected) => None,
            Err(e) => return Err(e),
        },
        false => None,
    };
    let shelves = Shelves::of(db, env, card.as_ref().map(|c| &*c.path))?;
    settle(db, env)?;
    let run = Undo {
        env,
        card: card.as_ref(),
        brought: (parts.iter().flat_map(|p| &p.lines.files))
            .map(|f| name_key(&f.target.to_string_lossy()))
            .collect(),
        shelves: &shelves,
    };
    // Of a disk that is away nobody knows what left.
    let beside: Vec<CameBeside> = (parts.iter().filter(|p| p.disk.is_some()))
        .flat_map(|p| beside_of(env.data_dir, p))
        .collect();
    let mut out = BringUndo::default();
    for part in &parts {
        run.part(db, part, &mut out)?;
    }
    let tx = db.conn().unchecked_transaction()?;
    for g in &beside {
        if g.targets.iter().all(|t| is_gone(t)) {
            pass_back(&tx, &g.id, &g.beside)?;
        }
    }
    tx.commit()?;
    if let Some((device, _)) = &known {
        out.unread |= pair_games(db, device, env.dats).is_err();
    }
    Ok(out)
}

/// `job` and the ones of its import that are not undone, newest first.
fn parts_of(data_dir: &Path, job: &str) -> Result<Vec<Part>, DeviceError> {
    // Read again: nobody else goes on with it now.
    let group = bring_lines(data_dir, job)?.group;
    let mut parts = Vec::new();
    for id in bring_jobs(data_dir)? {
        let lines = match bring_lines(data_dir, &id) {
            Ok(lines) => lines,
            Err(e) if id == job => return Err(e.into()),
            Err(_) => continue,
        };
        if id == job || (group.is_some() && lines.group == group) {
            let disk = None;
            parts.push(Part {
                job: id,
                lines,
                disk,
            });
        }
    }
    Ok(parts)
}

impl Part {
    /// Looks for its location, wherever its disk is connected now.
    fn find(&mut self, db: &LibraryDb, env: &BringEnv) -> Result<(), DeviceError> {
        match find_location(db, env, &self.job, &self.lines.root) {
            Ok((root, disk)) if root.is_dir() => {
                self.lines.move_to(&root);
                self.disk = Some(disk);
                Ok(())
            }
            Ok(_)
            | Err(DeviceError::Db(
                LibraryDbError::LocationOffline { .. }
                | LibraryDbError::LocationMoved { .. }
                | LibraryDbError::DiskUnconfirmed { .. }
                | LibraryDbError::NotFound,
            )) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

struct Undo<'a> {
    env: &'a BringEnv<'a>,
    card: Option<&'a OpenCard>,
    /// The places of all that came, by [`name_key`].
    brought: HashSet<String>,
    shelves: &'a Shelves,
}

/// What an undo has to do with a game.
struct Game<'a> {
    item: usize,
    title: String,
    /// The ones that are where they came to.
    there: Vec<&'a CameFile>,
    missing: Vec<&'a CameFile>,
}

impl Undo<'_> {
    fn part(
        &self,
        db: &mut LibraryDb,
        part: &Part,
        out: &mut BringUndo,
    ) -> Result<(), DeviceError> {
        let (env, lines) = (self.env, &part.lines);
        let Some(disk) = &part.disk else {
            let games = games_of(env.data_dir, part);
            out.waits.extend(games.into_iter().map(|g| g.title));
            return Ok(());
        };
        let row = (lines.import.as_ref())
            .map(|tag| db.import(&tag.import_id))
            .transpose();
        let row = match row {
            Ok(row) => row.filter(|r| r.job_id.as_deref().is_none_or(|j| j == part.job)),
            Err(LibraryDbError::NotFound) => None,
            Err(e) => return Err(e.into()),
        };
        // No import, no move and no other undo runs meanwhile.
        let _import = (row.as_ref())
            .map(|row| db.reclaim_import(&row.id))
            .transpose()?;
        let counts = (row.as_ref().and_then(|r| r.counts.clone())).unwrap_or_default();
        let note = |db: &mut LibraryDb, status: ImportStatus, counts: &ImportCounts| match &row {
            Some(row) => db.finish_import(&row.id, status, counts, now_unix()),
            None => Ok(()),
        };
        disk.still_there()?;
        // What an undo that stopped was about to delete, before it is looked
        // for.
        let renamed = names_back(&part.job, lines);
        let games = games_of(env.data_dir, part);
        let began = is_undoing(env.data_dir, &part.job);
        let done = self.games(db, part, disk, games);
        let (mut writer, mut ended) = match done {
            Ok(done) => done,
            // As when the program dies.
            Err(Broken::Kill) => return Err(DeviceError::Cancelled),
            Err(Broken::Of(e)) => {
                if !began && !took_some(env.data_dir, part) {
                    end_undoing(env.data_dir, &part.job);
                }
                note(db, ImportStatus::Paused, &counts)?;
                self.look_again(db, lines, out);
                return Err(e);
            }
        };
        let titles = saved(env.data_dir, &part.job).map_or(Vec::new(), |leg| leg.games);
        ended
            .kept
            .extend(renamed.into_iter().map(|(item, path)| KeptHere {
                title: title_of(&titles, item, &path, &lines.root),
                files: vec![path.clone()],
                path,
                // Its name is of another file now.
                why: StaysHere::Changed,
            }));
        let closes = ended.kept.is_empty() && ended.waits.is_empty();
        // An import that had not ended does not end here: half a game would
        // be taken for a whole one.
        let stops = !lines.complete && !ended.waits.is_empty();
        let whole = |k: &KeptHere| k.why != StaysHere::Unknown;
        let closed = match closes {
            true => writer.finish_undone(),
            false if stops => Ok(()),
            // It ended, and it can be undone again.
            false => match ended.waits.is_empty() && ended.kept.iter().all(whole) {
                true => writer.note_settled(),
                false => Ok(()),
            }
            .and_then(|()| writer.finish().map(|_| ())),
        };
        if let Err(e) = closed {
            note(db, ImportStatus::Paused, &counts)?;
            return Err(e.into());
        }
        // One that deleted something cannot be gone on with, only undone.
        if !stops || (!began && !took_some(env.data_dir, part)) {
            end_undoing(env.data_dir, &part.job);
        }
        match closes {
            _ if stops => note(db, ImportStatus::Paused, &counts)?,
            true => {
                note(db, ImportStatus::Done, &counts)?;
                db.mark_undone(&part.job, now_unix())?;
                out.jobs.push(part.job.clone());
            }
            false => note(db, ImportStatus::Done, &counts)?,
        }
        out.gone.append(&mut ended.gone);
        out.kept.append(&mut ended.kept);
        out.not_there.append(&mut ended.not_there);
        out.waits.append(&mut ended.waits);
        self.look_again(db, lines, out);
        Ok(())
    }

    fn look_again(&self, db: &mut LibraryDb, lines: &BringLines, out: &mut BringUndo) {
        if let Some(location) = &lines.location {
            out.unread |= rescan(db, self.env, &location.root_id).is_err();
        }
    }

    fn games(
        &self,
        db: &LibraryDb,
        part: &Part,
        disk: &HeldDisks,
        games: Vec<Game>,
    ) -> Result<(Writer, BringUndo), Broken> {
        let (env, lines) = (self.env, &part.lines);
        begin_undoing(env.data_dir, &part.job)?;
        let card = self.card.map(|c| &*c.path);
        let mut writer = Writer::resume_bring(&lines.root, card, env.data_dir, &part.job)?;
        let places = Places {
            resolver: env.write.resolver,
            card: self.card.map(|c| (&*c.path, &c.hold)),
            data_dir: env.data_dir,
            root: &lines.root,
            roots: &self.shelves.paths,
            brought: &self.brought,
            cancel: env.cancel,
        };
        let folders: HashSet<PathBuf> = (lines.files.iter())
            .filter_map(|f| Some(f.target.parent()?.to_path_buf()))
            .collect();
        writer.clean_temps(&folders.into_iter().collect::<Vec<_>>());
        let mut out = BringUndo::default();
        for game in games {
            self.go_on(disk)?;
            self.game(db, &mut writer, &places, disk, game, &mut out)?;
        }
        writer.drop_empty_dirs(&lines.dirs);
        Ok((writer, out))
    }

    /// The disk of the library is there, and the user did not stop it.
    fn go_on(&self, disk: &HeldDisks) -> Result<(), Broken> {
        if self.env.cancel.load(Ordering::Relaxed) {
            return Err(Broken::Of(DeviceError::Cancelled));
        }
        disk.still_there()?;
        Ok(())
    }

    fn game(
        &self,
        db: &LibraryDb,
        writer: &mut Writer,
        places: &Places,
        disk: &HeldDisks,
        game: Game,
        out: &mut BringUndo,
    ) -> Result<(), Broken> {
        out.not_there
            .extend(game.missing.iter().map(|f| f.target.clone()));
        if game.there.is_empty() {
            return Ok(());
        }
        let came: Vec<Brought> = (game.there.iter())
            .map(|f| Brought {
                target: f.target.clone(),
                from: f.from.clone(),
                fp: f.fp,
            })
            .collect();
        let stays = |path: PathBuf, why: StaysHere| KeptHere {
            title: game.title.clone(),
            path,
            why,
            files: (came.iter().map(|c| c.target.clone()))
                .filter(|p| !is_gone(p))
                .collect(),
        };
        let going = match places.may_go(db, &came)? {
            MayGo::Go(going) => going,
            MayGo::Stay(path, why) => {
                out.kept.push(stays(path, why.into()));
                return Ok(());
            }
            MayGo::Wait => {
                out.waits.push(game.title);
                return Ok(());
            }
        };
        let job = writer.job_id().to_string();
        for g in &going {
            at(Step::LookedAgain, &g.target)?;
            self.go_on(disk)?;
            let from = from_of(&came, g);
            if !take_one(writer, places, g, from, game.item, &job)? {
                // What had its bytes is not as it was a moment ago, or it is
                // not itself: the rest of it stays too.
                out.kept.push(stays(g.target.clone(), StaysHere::Changed));
                return Ok(());
            }
            at(Step::Deleted, &g.target)?;
        }
        out.gone.push(game.title);
        Ok(())
    }
}

fn from_of<'a>(came: &'a [Brought], going: &Going) -> &'a str {
    (came.iter().find(|c| c.target == going.target)).map_or("", |c| &c.from)
}

/// Why an undo did not get to its end.
enum Broken {
    Kill,
    Of(DeviceError),
}

impl From<DeviceError> for Broken {
    fn from(e: DeviceError) -> Broken {
        Broken::Of(e)
    }
}

impl From<WriteError> for Broken {
    fn from(e: WriteError) -> Broken {
        Broken::Of(e.into())
    }
}

fn at(step: Step, path: &Path) -> Result<(), Broken> {
    match act(step, path) {
        Act::Go => Ok(()),
        Act::Kill => Err(Broken::Kill),
        Act::Fail(e) => Err(Broken::Of(e.into())),
    }
}

/// A game that came beside another one of the library.
struct CameBeside {
    /// Of the game of the card.
    id: String,
    beside: BesideGame,
    targets: Vec<PathBuf>,
}

/// The ones of `part`, while its journal is there.
fn beside_of(data_dir: &Path, part: &Part) -> Vec<CameBeside> {
    let games = saved(data_dir, &part.job).map(|leg| leg.games);
    (games.unwrap_or_default().into_iter())
        .filter_map(|g| {
            let files = part.lines.files.iter().filter(|f| f.item == g.item);
            Some(CameBeside {
                id: g.id,
                beside: g.beside?,
                targets: files.map(|f| f.target.clone()).collect(),
            })
        })
        .filter(|g| !g.targets.is_empty())
        .collect()
}

/// Nothing is at `path`. What cannot be looked at may be there.
pub(super) fn is_gone(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_err_and(|e| matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory))
}

/// Whether a file of `part` was taken back since its journal was read.
fn took_some(data_dir: &Path, part: &Part) -> bool {
    let back = |lines: &BringLines| lines.files.iter().filter(|f| f.came == Came::Back).count();
    bring_lines(data_dir, &part.job).map_or(true, |now| back(&now) > back(&part.lines))
}

fn title_of(games: &[BroughtGame], item: usize, path: &Path, root: &Path) -> String {
    (games.iter().find(|g| g.item == item)).map_or_else(
        || crate::library::snapshot::rel(path, root),
        |g| g.title.clone(),
    )
}

/// The games of `job` that no undo took out, by their items: what an undo
/// that did not get to its end has still to do.
pub fn still_in(data_dir: &Path, job: &str) -> BTreeMap<usize, String> {
    let Ok(lines) = bring_lines(data_dir, job) else {
        return BTreeMap::new();
    };
    let titles = saved(data_dir, job).map_or(Vec::new(), |leg| leg.games);
    let came = |f: &&CameFile| matches!(f.came, Came::Done(_));
    (lines.files.iter().filter(came))
        .map(|f| (f.item, title_of(&titles, f.item, &f.target, &lines.root)))
        .collect()
}

/// The files of `part` by their games, without what nobody has to look at:
/// what was taken back and is not there, and what was never of the job.
fn games_of<'a>(data_dir: &Path, part: &'a Part) -> Vec<Game<'a>> {
    let titles = saved(data_dir, &part.job).map(|leg| leg.games);
    let titles = titles.unwrap_or_default();
    let mut games: BTreeMap<usize, Game> = BTreeMap::new();
    for f in &part.lines.files {
        let is_there = !is_gone(&f.target);
        let (mine, missing) = match (f.came, f.fp) {
            (Came::Done(_), _) => (is_there, !is_there),
            (Came::Begun, _) | (Came::Back, Some(_)) => (is_there, false),
            (Came::Back, None) => (false, false),
        };
        if !mine && !missing {
            continue;
        }
        let game = games.entry(f.item).or_insert_with(|| Game {
            item: f.item,
            title: title_of(&titles, f.item, &f.target, &part.lines.root),
            there: Vec::new(),
            missing: Vec::new(),
        });
        match mine {
            true => game.there.push(f),
            false => game.missing.push(f),
        }
    }
    games.into_values().collect()
}
