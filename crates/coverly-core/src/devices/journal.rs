//! What a copy to a device did, step by step (devices spec V44). It is on
//! the computer, each line is on the disk before the next step, and it is
//! the one that counts: the database is made again from it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

pub use super::lists::ListStep;
use super::plan::{InList, ItemOf, PackedEntry, PlannedGame};
use super::DeviceError;
use crate::library::LibraryDb;
use crate::write::{
    device_lines, list_jobs, plan_path, JobKind, JobMeta, JournalTag, WriteError, Writer,
};

/// Enough to know the card again when its device was forgotten.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceTag {
    pub device: String,
    pub storage: String,
    pub library: String,
    pub nickname: String,
    pub volume_id: String,
    pub volume_weak: bool,
    pub serial: Option<u32>,
    pub label: Option<String>,
    /// From the root of its volume.
    pub rel_path: String,
    /// The id in Coverly's own file on it.
    pub card_id: Option<String>,
}

impl DeviceTag {
    pub fn of(db: &LibraryDb, storage: &str) -> Result<DeviceTag, DeviceError> {
        let s = db.device_storage(storage)?;
        let (nickname, library) = (db.conn())
            .query_row(
                "SELECT nickname, library_id FROM devices WHERE id = ?1",
                [&s.device_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(DeviceError::NotFound)?;
        Ok(DeviceTag {
            device: s.device_id,
            storage: s.id,
            library,
            nickname,
            volume_id: s.volume_id,
            volume_weak: s.volume_weak,
            serial: s.volume_serial,
            label: s.volume_label,
            rel_path: s.rel_path,
            card_id: s.card_id,
        })
    }
}

/// A game that is about to be written. The paths of the card are from its
/// folder, and are checked each time one is used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenGame {
    #[serde(default, skip_serializing_if = "ItemOf::is_game")]
    pub of: ItemOf,
    pub game: String,
    pub title: String,
    pub system: String,
    /// In the order they get their names.
    pub files: Vec<OpenFile>,
    /// The folder of a game that is new there: it gets its name whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<OpenFolder>,
    /// The folders that are not there and will be made, the outer ones
    /// first. Those inside `folder` go with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dirs: Vec<String>,
    /// Of a picture that the list of its system names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_list: Option<InList>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenFile {
    pub root_id: String,
    /// In its location of the library.
    pub from: String,
    pub to: String,
    /// Where it is until all of the game are whole.
    pub temp: String,
    /// On the card. A picture is written again, so its own is another.
    pub size: u64,
    /// Of the file of the library.
    pub mtime_ns: i64,
    /// It is taken out of the archive `from`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<PackedEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenFolder {
    pub to: String,
    pub temp: String,
}

/// What was read back of a file, from the card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyFile {
    pub crc32: String,
    pub sha1: String,
    /// The date as the card keeps it.
    pub mtime_ns: i64,
}

/// A line of the journal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GameStep {
    Open(Box<OpenGame>),
    /// Of each of its files, in their order.
    Ready(Vec<ReadyFile>),
    /// A new list of games is whole, and the one there is about to go.
    Listed(Box<ListStep>),
    Done,
    Dropped(String),
    /// Its files are about to be deleted.
    Undoing,
    Undone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameState {
    /// Its files, if any, have temporary names and prove nothing.
    Open,
    /// They are whole. Some may have their final names.
    Ready,
    Done,
    /// It was left out, and why.
    Dropped(String),
    /// Some of its files may be deleted.
    Undoing,
    Undone,
}

/// A game that a job began.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobGame {
    /// Its place in the plan.
    pub item: usize,
    pub of: ItemOf,
    /// The last time it was opened, with every folder that was missing at
    /// any of them. `None`: it was left out before.
    pub open: Option<OpenGame>,
    pub ready: Option<Vec<ReadyFile>>,
    /// Of a list of games that was whole.
    pub list: Option<ListStep>,
    pub state: GameState,
}

impl JobGame {
    /// Its files with what was read of them, once all were.
    pub fn files(&self) -> impl Iterator<Item = (&OpenFile, &ReadyFile)> {
        let files = self.open.iter().flat_map(|g| &g.files);
        files.zip(self.ready.iter().flatten())
    }

    pub fn is_picture(&self) -> bool {
        self.of.picture().is_some()
    }

    /// It is the list of a system, that is no game and no picture.
    pub fn is_list(&self) -> bool {
        self.of == ItemOf::List
    }
}

/// A copy to a device that is not undone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceJob {
    pub job: String,
    /// The folder of the card when it began.
    pub root: PathBuf,
    pub tag: DeviceTag,
    pub created_at: String,
    /// Empty when it cannot be read: nothing is copied without games.
    pub planned: Vec<PlannedGame>,
    /// In the order they were begun.
    pub games: Vec<JobGame>,
    /// It got to its end, or the user said that it is done with.
    pub complete: bool,
}

impl DeviceJob {
    /// What it was going to copy cannot be read. The journal says what it
    /// did, so it can be undone or closed, and not go on.
    pub fn is_list_lost(&self) -> bool {
        self.planned.is_empty()
    }

    /// It copied only pictures, of games that were there.
    pub fn is_of_pictures(&self) -> bool {
        match self.is_list_lost() {
            true => {
                let mut own = self.games.iter().filter(|g| !g.is_list()).peekable();
                own.peek().is_some() && own.all(JobGame::is_picture)
            }
            false => !self.planned.iter().any(|g| g.of.is_game()),
        }
    }

    /// What it is counted by: its games, or its pictures if it has no game. A
    /// cover that is not there any more says nothing of the card or the game.
    pub fn counted(&self) -> impl Iterator<Item = &JobGame> + Clone {
        let pictures = self.is_of_pictures();
        (self.games.iter()).filter(move |g| !g.is_list() && g.is_picture() == pictures)
    }

    /// How many games it was of, as far as it is known.
    pub fn count(&self) -> usize {
        let pictures = self.is_of_pictures();
        match self.is_list_lost() {
            true => self.counted().count(),
            false => (self.planned.iter())
                .filter(|g| g.of != ItemOf::List && g.of.is_game() != pictures)
                .count(),
        }
    }

    /// An undo of it began, and did not get to its end.
    pub fn is_undoing(&self) -> bool {
        use GameState::{Undoing, Undone};
        !self.complete && (self.games.iter()).any(|g| matches!(g.state, Undoing | Undone))
    }

    /// Of the games that it left whole on the card, how many were undone, and
    /// how many there were.
    pub fn undone(&self) -> (usize, usize) {
        let left = |g: &&JobGame| g.ready.is_some() && !matches!(g.state, GameState::Dropped(_));
        let left = self.counted().filter(left);
        let undone = left.clone().filter(|g| g.state == GameState::Undone);
        (undone.count(), left.count())
    }

    /// The titles of its games, by their ids.
    pub fn titles(&self) -> HashMap<&str, &str> {
        let opens = self.games.iter().filter_map(|g| g.open.as_ref());
        let begun = opens.map(|o| (&*o.game, &*o.title));
        let planned = self.planned.iter().map(|g| (&*g.game, &*g.title));
        begun.chain(planned).collect()
    }

    /// The number of the first temporary name that it did not use.
    pub(super) fn next_temp(&self) -> u32 {
        let number = |temp: &str| {
            let name = temp.rsplit('-').next()?;
            name.split(".tmp").next()?.parse::<u32>().ok()
        };
        let opens = self.games.iter().filter_map(|g| g.open.as_ref());
        let temps = opens.flat_map(|g| {
            let folder = g.folder.iter().map(|f| &f.temp);
            folder.chain(g.files.iter().map(|f| &f.temp)).cloned()
        });
        let asides = self.games.iter().filter_map(|g| g.list.as_ref());
        let temps = temps.chain(asides.map(|l| l.aside.clone()));
        let top = temps.filter_map(|t| {
            let ours = t.split('/').find(|p| p.starts_with(".coverly-"))?;
            number(ours)
        });
        top.max().map_or(0, |n| n + 1)
    }
}

pub fn device_job(data_dir: &Path, job: &str) -> Result<DeviceJob, WriteError> {
    let lines = device_lines(data_dir, job)?;
    let plan = plan_path(&data_dir.join("jobs"), job);
    // Without it the job cannot go on, and there has to be a way out of it.
    let planned: Vec<PlannedGame> = (std::fs::read(&plan).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut games: Vec<JobGame> = Vec::new();
    let mut at: BTreeMap<usize, usize> = BTreeMap::new();
    for (item, step) in lines.steps {
        let n = *at.entry(item).or_insert_with(|| {
            games.push(JobGame {
                item,
                of: planned.get(item).map_or(ItemOf::Game, |g| g.of),
                open: None,
                ready: None,
                list: None,
                state: GameState::Open,
            });
            games.len() - 1
        });
        let game = &mut games[n];
        match step {
            GameStep::Open(mut open) => {
                if let Some(before) = game.open.take() {
                    // Made by the job all the same.
                    let known = |d: &String| !open.dirs.contains(d);
                    let mut dirs: Vec<String> = before.dirs.into_iter().filter(known).collect();
                    dirs.append(&mut open.dirs);
                    open.dirs = dirs;
                }
                game.of = open.of;
                (game.open, game.ready, game.list) = (Some(*open), None, None);
                game.state = GameState::Open;
            }
            GameStep::Ready(files) => {
                let of = game.open.as_ref().map_or(0, |g| g.files.len());
                if files.len() != of {
                    return Err(WriteError::Journal(format!("{job}: a game lacks files")));
                }
                (game.ready, game.state) = (Some(files), GameState::Ready);
            }
            GameStep::Listed(list) => {
                game.ready = Some(vec![list.file.clone()]);
                (game.list, game.state) = (Some(*list), GameState::Ready);
            }
            GameStep::Done => game.state = GameState::Done,
            GameStep::Dropped(why) => game.state = GameState::Dropped(why),
            GameStep::Undoing => game.state = GameState::Undoing,
            GameStep::Undone => game.state = GameState::Undone,
        }
    }
    Ok(DeviceJob {
        job: job.to_string(),
        root: lines.root,
        tag: lines.tag,
        created_at: lines.created_at,
        planned,
        games,
        complete: lines.complete,
    })
}

/// The copy to `storage` that stopped before its end, if there is one.
pub fn paused_job(data_dir: &Path, storage: &str) -> Result<Option<String>, WriteError> {
    let paused = (list_jobs(data_dir)?.into_iter()).find(|j| {
        !j.undone && !j.complete && j.device.as_ref().is_some_and(|d| d.storage == storage)
    });
    Ok(paused.map(|j| j.job))
}

/// The places of the card that jobs after `job` have, or were about to have,
/// in lower case as a card compares them. `storage`: the one that the card is
/// now, when its device was forgotten and added again.
pub(super) fn later_places(
    data_dir: &Path,
    job: &DeviceJob,
    storage: &str,
) -> Result<HashSet<String>, WriteError> {
    let mine = &job.tag;
    let same_card = |t: &DeviceTag| {
        t.storage == mine.storage
            || t.storage == storage
            || (t.volume_id == mine.volume_id
                && t.serial == mine.serial
                && t.rel_path == mine.rel_path)
    };
    let mut places = HashSet::new();
    let newest_first = list_jobs(data_dir)?.into_iter();
    for later in newest_first.take_while(|j| j.job != job.job) {
        if later.undone || !later.device.as_ref().is_some_and(same_card) {
            continue;
        }
        let has = |g: &&JobGame| {
            use GameState::{Done, Ready, Undoing};
            matches!(g.state, Ready | Done | Undoing)
        };
        let read = device_job(data_dir, &later.job)?;
        let files = read.games.iter().filter(has).flat_map(|g| &g.open);
        places.extend(files.flat_map(|o| &o.files).map(|f| f.to.to_lowercase()));
    }
    Ok(places)
}

/// The journal of a copy, open to be written.
pub struct DeviceJournal {
    writer: Writer,
}

impl DeviceJournal {
    /// Begins a job that copies `games` to the card at `root`.
    pub fn begin(
        root: &Path,
        data_dir: &Path,
        tag: DeviceTag,
        group: Option<String>,
        games: &[PlannedGame],
    ) -> Result<DeviceJournal, WriteError> {
        let plan = serde_json::to_vec(games).map_err(|e| WriteError::Journal(e.to_string()))?;
        let meta = JobMeta {
            kind: JobKind::Device,
            tag: JournalTag {
                group,
                ..JournalTag::default()
            },
            device: Some(tag),
            plan: Some(plan),
            ..JobMeta::default()
        };
        let writer = Writer::begin_with(root, data_dir, meta)?;
        Ok(DeviceJournal { writer })
    }

    /// Goes on with `job`, on its card, that is at `root` now.
    pub fn resume(root: &Path, data_dir: &Path, job: &str) -> Result<DeviceJournal, WriteError> {
        device_lines(data_dir, job)?;
        let writer = Writer::resume_device(root, data_dir, job)?;
        Ok(DeviceJournal { writer })
    }

    pub fn job(&self) -> &str {
        self.writer.job_id()
    }

    pub fn open(&mut self, item: usize, game: OpenGame) -> Result<(), WriteError> {
        let target = game.files.last().map_or("", |f| &f.to).to_string();
        let step = GameStep::Open(Box::new(game));
        self.writer.note_game(item, &target, step)
    }

    pub fn ready(&mut self, item: usize, files: Vec<ReadyFile>) -> Result<(), WriteError> {
        self.writer.note_game(item, "", GameStep::Ready(files))
    }

    pub(super) fn listed(&mut self, item: usize, list: ListStep) -> Result<(), WriteError> {
        self.writer
            .note_game(item, "", GameStep::Listed(Box::new(list)))
    }

    pub fn done(&mut self, item: usize) -> Result<(), WriteError> {
        self.writer.note_game(item, "", GameStep::Done)
    }

    pub fn dropped(&mut self, item: usize, why: &str) -> Result<(), WriteError> {
        self.writer
            .note_game(item, "", GameStep::Dropped(why.into()))
    }

    pub fn undoing(&mut self, item: usize) -> Result<(), WriteError> {
        self.writer.note_game(item, "", GameStep::Undoing)
    }

    pub fn undone(&mut self, item: usize) -> Result<(), WriteError> {
        self.writer.note_game(item, "", GameStep::Undone)
    }

    /// Nothing more is copied by this job. It can still be undone.
    pub fn finish(self) -> Result<String, WriteError> {
        self.writer.finish()
    }

    /// Nothing of it is on the card any more.
    pub fn finish_undone(self) -> Result<(), WriteError> {
        self.writer.finish_undone()
    }
}
