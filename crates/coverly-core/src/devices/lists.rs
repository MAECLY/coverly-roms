//! The list of games of Batocera and Knulli on a card: the one file of the
//! user's that a copy changes. It has the favourites and the hours played,
//! so it only gets lines, there is a copy of it on the computer first, and at
//! any moment the old one or the new one is whole on the card.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::card_io::{create_new, read_back, Broke, Sums};
use super::copy::{journal_full, Card, CopyWhy, Double, Paused, Run, Step, Stop};
use super::journal::{DeviceJournal, GameState, JobGame, OpenFile, OpenGame, ReadyFile};
use super::listing::join;
use super::pictures::ItemOf;
use super::plan::PlannedGame;
use super::{is_there_as, real_dir, NoWay};
use crate::gamelist::{
    add, game_xml, gamelist_path, path_key, put_back_games, remove_added, remove_own_games,
    with_image, GameArt, MergeError, MAX_GAMELIST_BYTES,
};
use crate::organize::target::file_system_decomposes;
use crate::write::mtime_ns;

/// How many times a list that something else writes in is read again.
const TRIES: usize = 3;
/// The user's list, when the console made another one while it had none.
const OTHER_NAME: &str = "gamelist.old.xml";
/// Where the frontend keeps its own things, beside the folder of the roms.
const CONSOLE: &str = "system/configs/emulationstation";
/// How deep what it did not save is looked for.
const MAX_DEPTH: usize = 32;

/// Which game of the list a picture is of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InList {
    /// The folder of its system on the card.
    pub dir: String,
    /// Its file or folder from there, as the list has it: `./A.gba`.
    pub rom: String,
    pub name: String,
}

/// A new list that is whole, and is about to get its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListStep {
    /// The name on the card of the one that is there, until another has its
    /// own.
    pub aside: String,
    /// The one that was there, if any, and the new one, in the backups of the
    /// job.
    pub before: Option<String>,
    pub written: String,
    pub file: ReadyFile,
}

/// The names that a list has while it changes.
struct Names<'a> {
    to: &'a str,
    temp: &'a str,
    aside: Option<&'a str>,
}

fn dir_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn bad_list() -> Stop {
    Stop::Drop(CopyWhy::BadList)
}

/// The text of a list. `None`: it is not one that can be read.
fn text(bytes: &[u8]) -> Result<&str, Stop> {
    std::str::from_utf8(bytes).map_err(|_| bad_list())
}

/// The folder of the frontend on the card, for the system at `system_dir`.
fn console_of(system_dir: &str) -> Option<String> {
    let (roms, _) = system_dir.rsplit_once('/')?;
    Some(join(dir_of(roms), CONSOLE))
}

/// Whether the folder of the frontend is on this card. If not, nobody can
/// tell from here what the console has not saved.
pub(super) fn sees_console(card: &Path, system_dir: &str) -> bool {
    console_of(system_dir).is_some_and(|dir| real_dir(card, &dir).is_ok())
}

/// Whether the console has something of that system that is not in its list.
/// It writes the list only when it is shut down properly. Until then what
/// changes (a favourite, the time played) is in files of its own, that are
/// good only for a list of the same size: if that changes, it drops them.
fn is_unsaved(card: &Path, system_dir: &str) -> Result<bool, NoWay> {
    let Some(console) = console_of(system_dir) else {
        return Ok(false);
    };
    let dir = match real_dir(card, &join(&console, "recovery")) {
        Ok(dir) => dir,
        Err(NoWay::Io(e)) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let system = system_dir.rsplit('/').next().unwrap_or_default();
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().to_lowercase();
        if name == system.to_lowercase() && has_xml(&e.path(), MAX_DEPTH)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn has_xml(dir: &Path, depth: usize) -> std::io::Result<bool> {
    if !fs::symlink_metadata(dir)?.is_dir() {
        return Ok(false);
    }
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().to_lowercase();
        // Not what macOS leaves beside a file.
        let is_xml = name.ends_with(".xml") && !name.starts_with("._");
        let kind = e.file_type()?;
        if kind.is_file() && is_xml {
            return Ok(true);
        }
        if kind.is_dir() && (depth == 0 || has_xml(&e.path(), depth - 1)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Card<'_> {
    /// Stops before the list at `rel` changes, if the console would lose
    /// something with that.
    fn is_saved(&self, rel: &str) -> Result<(), Stop> {
        let unsaved = is_unsaved(&self.root, dir_of(rel)).map_err(|e| self.no_way(e))?;
        self.there()?;
        match unsaved {
            true => Err(Stop::Drop(CopyWhy::UnsavedList)),
            false => Ok(()),
        }
    }

    /// The bytes of the list at `rel`; `None`: there is none.
    fn list(&self, rel: &str) -> Result<Option<Vec<u8>>, Stop> {
        if !self.is_taken(rel)? {
            return Ok(None);
        }
        let path = self.path(rel).map_err(|e| self.no_way(e))?;
        let meta = fs::symlink_metadata(&path).map_err(|e| self.broke(e))?;
        if !meta.is_file() || meta.len() > MAX_GAMELIST_BYTES as u64 {
            return Err(bad_list());
        }
        let mut bytes = Vec::new();
        File::open(&path)
            .and_then(|f| {
                f.take(MAX_GAMELIST_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|e| self.broke(e))?;
        // Whatever was read, it was of this card.
        self.there()?;
        Ok(Some(bytes))
    }

    /// Writes a list with its temporary name, and reads it back.
    pub(super) fn write_list(
        &self,
        rel: &str,
        bytes: &[u8],
        cancel: &AtomicBool,
    ) -> Result<ReadyFile, Stop> {
        self.there()?;
        let temp = self.path(rel).map_err(|e| self.no_way(e))?;
        let double = Double::of(&temp);
        let mut out = create_new(&temp).map_err(|e| self.broke(e))?;
        self.at(Step::Temp, &temp)?;
        out.write_all(bytes).map_err(|e| self.broke(e))?;
        self.at(Step::Written, &temp)?;
        out.sync_all().map_err(|e| self.broke(e))?;
        drop(out);
        double.clean();
        self.at(Step::Flushed, &temp)?;
        let back = match read_back(&temp, cancel) {
            Ok(back) => back,
            Err(Broke::Stopped) => return Err(Stop::Pause(Paused::Stopped)),
            Err(Broke::From(e) | Broke::To(e)) => return Err(self.broke(e)),
        };
        self.at(Step::ReadBack, &temp)?;
        let kept = fs::symlink_metadata(&temp).map_err(|e| self.broke(e))?;
        self.there()?;
        if back != Sums::of(bytes) {
            return Err(Stop::Drop(CopyWhy::ReadBack));
        }
        self.save_names(&[dir_of(rel).to_string()])?;
        Ok(ReadyFile {
            crc32: back.crc32,
            sha1: back.sha1,
            mtime_ns: kept.modified().map_or(0, mtime_ns),
        })
    }

    /// Gives the new list the name of the one that is there, that is still
    /// `before`. `false`: it is not, and it stays.
    fn swap_list(&self, names: &Names, before: Option<&[u8]>) -> Result<bool, Stop> {
        if self.list(names.to)?.as_deref() != before {
            return Ok(false);
        }
        self.is_saved(names.to)?;
        if let (Some(aside), Some(before)) = (names.aside, before) {
            // It has its name again whatever happens, but a killed program.
            let back = |stop: Stop| {
                if !matches!(stop, Stop::Kill) {
                    let _ = self.give(aside, names.to, false);
                    let _ = self.save_named(&[names.to]);
                }
                stop
            };
            if !self.give(names.to, aside, false).map_err(back)? {
                return Err(Stop::Drop(CopyWhy::NameTaken));
            }
            // Something may have written in it since it was read.
            let same = self.list(aside).map_err(back)?.as_deref() == Some(before);
            if !same || !self.give(names.temp, names.to, false).map_err(back)? {
                self.give(aside, names.to, false)?;
                self.save_named(&[names.to])?;
                return Ok(false);
            }
        } else if !self.give(names.temp, names.to, false)? {
            return Ok(false);
        }
        self.save_names(&[dir_of(names.to).to_string()])?;
        self.save_renamed(&[names.to])?;
        self.at(Step::NamesFlushed, &self.root)?;
        self.drop_aside(names)?;
        Ok(true)
    }

    fn drop_aside(&self, names: &Names) -> Result<(), Stop> {
        if let Some(aside) = names.aside {
            let path = self.path(aside).map_err(|e| self.no_way(e))?;
            self.delete(&path)?;
            self.save_names(&[dir_of(aside).to_string()])?;
        }
        self.there()
    }

    /// Ends or takes back what a program that died had half done. `true`: the
    /// new list had got its name.
    fn settle_list(&self, names: &Names) -> Result<bool, Stop> {
        self.there()?;
        let temp = self.is_taken(names.temp)?;
        let aside = match names.aside {
            Some(aside) => self.is_taken(aside)?.then_some(aside),
            None => None,
        };
        let mut other = false;
        if let Some(aside) = aside {
            if !self.is_taken(names.to)? {
                other = !self.give(aside, names.to, false)?;
            } else if temp {
                // The console found no list and made one. The user's gets a
                // name that they can find.
                let found = join(dir_of(names.to), OTHER_NAME);
                self.give(aside, &found, false)?;
                self.save_named(&[&found])?;
                other = true;
            } else {
                self.drop_aside(names)?;
                return Ok(true);
            }
        }
        if temp {
            let path = self.path(names.temp).map_err(|e| self.no_way(e))?;
            self.delete(&path)?;
        }
        self.save_named(&[names.to])?;
        match other {
            true => Err(Stop::Drop(CopyWhy::Changed)),
            false => Ok(!temp && aside.is_none()),
        }
    }
}

/// The folder of the backups of a job.
fn backups(data_dir: &Path, job: &str) -> PathBuf {
    data_dir.join("backups").join(job)
}

/// Keeps `bytes` on the computer, on its disk.
pub(super) fn keep(data_dir: &Path, job: &str, name: &str, bytes: &[u8]) -> Result<(), Stop> {
    let dir = backups(data_dir, job);
    let write = || {
        fs::create_dir_all(&dir)?;
        let mut out = File::create(dir.join(name))?;
        out.write_all(bytes)?;
        out.sync_all()
    };
    // Without it nothing is changed on the card.
    write().map_err(|_: std::io::Error| Stop::Pause(Paused::ComputerFull))
}

/// A list that was kept, by the name that the journal says.
pub(super) fn kept(data_dir: &Path, job: &str, name: &str) -> Option<Vec<u8>> {
    let plain = !name.contains(['/', '\\']) && name != "..";
    let path = plain.then(|| backups(data_dir, job).join(name))?;
    fs::read(path).ok()
}

impl JobGame {
    /// The names of a list that was begun.
    fn names(&self) -> Option<Names<'_>> {
        let f = self.open.as_ref()?.files.first()?;
        Some(Names {
            to: &f.to,
            temp: &f.temp,
            aside: self.list.as_ref().map(|l| &*l.aside),
        })
    }
}

/// The lists that `items` change, each after the last picture that it names.
pub(super) fn with_lists(items: Vec<PlannedGame>) -> Vec<PlannedGame> {
    let mut last: BTreeMap<String, usize> = BTreeMap::new();
    for (n, item) in items.iter().enumerate() {
        if let Some(of) = &item.in_list {
            last.insert(of.dir.clone(), n);
        }
    }
    let mut out = Vec::with_capacity(items.len() + last.len());
    for (n, item) in items.into_iter().enumerate() {
        let list = (item.in_list.as_ref())
            .filter(|of| last.get(&of.dir) == Some(&n))
            .map(|of| PlannedGame::list(&item.system, &of.dir));
        out.push(item);
        out.extend(list);
    }
    out
}

/// What the list of `dir` gets for `pictures`, by game.
pub(super) fn art_in<'g>(
    card: &Card,
    dir: &str,
    pictures: impl Iterator<Item = &'g PlannedGame>,
) -> Vec<GameArt> {
    let mut games: BTreeMap<&str, GameArt> = BTreeMap::new();
    // The console looks for each name exactly as it is on the card.
    let composes = file_system_decomposes(&card.root);
    let as_there = |s: &str| match composes {
        true => s.nfc().collect(),
        false => s.to_string(),
    };
    for item in pictures {
        let of = item.in_list.as_ref().filter(|of| of.dir == dir);
        let (Some(of), Some(spec), [f]) = (of, item.of.picture(), &item.files[..]) else {
            continue;
        };
        let place = (f.to.strip_prefix(dir)).and_then(|p| p.strip_prefix('/'));
        if let Some(place) = place {
            let game = games.entry(&of.rom).or_insert_with(|| GameArt {
                rom: as_there(&of.rom),
                name: as_there(&of.name),
                art: Vec::new(),
            });
            game.art
                .push((spec.media, format!("./{}", as_there(place))));
        }
    }
    games.into_values().collect()
}

impl Run<'_, '_> {
    /// Adds the pictures that this job put there to the list at the folder of
    /// `game`. `false`: it had nothing to add.
    pub(super) fn list(
        &mut self,
        item: usize,
        game: &PlannedGame,
        begun: Option<&JobGame>,
    ) -> Result<bool, Stop> {
        let named = match begun.and_then(JobGame::names) {
            // Before that it was not whole.
            Some(names) => self.card.settle_list(&names)? && names.aside.is_some(),
            None => false,
        };
        let added = self.add_to_list(item, game)?;
        if !added && named {
            self.journal.done(item).map_err(journal_full)?;
        }
        Ok(added || named)
    }

    /// The games of the list of `dir` whose pictures are there.
    fn listed(&self, dir: &str) -> Vec<GameArt> {
        let there = (self.planned.iter().enumerate()).filter(|(n, _)| self.on_card.contains(n));
        art_in(&self.card, dir, there.map(|(_, item)| item))
    }
    fn add_to_list(&mut self, item: usize, game: &PlannedGame) -> Result<bool, Stop> {
        let planned = game.files.first().map_or("", |f| &f.to);
        let dir = dir_of(planned).to_string();
        let games = self.listed(&dir);
        if games.is_empty() {
            return Ok(false);
        }
        for _ in 0..TRIES {
            if self.env.cancel.load(Ordering::Relaxed) {
                return Err(Stop::Pause(Paused::Stopped));
            }
            self.card.there()?;
            let real = real_dir(&self.card.root, &dir).map_err(|e| self.card.no_way(e))?;
            // With the case that it has there.
            let name = gamelist_path(&real);
            let name = (name.file_name().and_then(|n| n.to_str())).ok_or_else(bad_list)?;
            let to = join(&dir, name);
            let before = self.card.list(&to)?;
            let old = before.as_deref().map(text).transpose()?;
            let Some(new) = add(old, &games).map_err(|_| bad_list())? else {
                return Ok(false);
            };
            if self.put_list(item, game, &to, before.as_deref(), new.as_bytes())? {
                return Ok(true);
            }
        }
        Err(Stop::Drop(CopyWhy::Changed))
    }

    /// `false`: it is not the one that was read any more, and it stays.
    fn put_list(
        &mut self,
        item: usize,
        game: &PlannedGame,
        to: &str,
        before: Option<&[u8]>,
        new: &[u8],
    ) -> Result<bool, Stop> {
        let n = self.temps;
        let (temp, aside) = (self.temp(dir_of(to)), self.temp(dir_of(to)));
        let open = OpenGame {
            of: ItemOf::List,
            game: String::new(),
            title: String::new(),
            system: game.system.clone(),
            files: vec![OpenFile {
                root_id: String::new(),
                from: String::new(),
                to: to.to_string(),
                temp: temp.clone(),
                size: new.len() as u64,
                mtime_ns: 0,
                entry: None,
            }],
            folder: None,
            dirs: Vec::new(),
            in_list: None,
        };
        self.has_room(&open)?;
        let (data, job) = (self.env.data_dir, self.report.job.clone());
        let named = |what: &str| format!("{item}-{n}-{what}.xml");
        if let Some(before) = before {
            keep(data, &job, &named("before"), before)?;
        }
        keep(data, &job, &named("written"), new)?;
        (self.journal.open(item, open.clone())).map_err(journal_full)?;
        self.card.at(Step::Opened, &self.card.root)?;
        let names = Names {
            to,
            temp: &temp,
            aside: Some(&aside),
        };
        let file = self.card.write_list(&temp, new, self.env.cancel);
        let done = file.and_then(|file| {
            let step = ListStep {
                aside: aside.clone(),
                before: before.map(|_| named("before")),
                written: named("written"),
                file,
            };
            self.journal.listed(item, step).map_err(journal_full)?;
            self.card.at(Step::Ready, &self.card.root)?;
            self.card.swap_list(&names, before)
        });
        match done {
            Ok(true) => {
                self.journal.done(item).map_err(journal_full)?;
                self.card.at(Step::Done, &self.card.root)?;
                Ok(true)
            }
            Err(Stop::Kill) => Err(Stop::Kill),
            // Without its card, it stays for when the job goes on.
            done => {
                self.card.delete_temps(&open)?;
                self.card.save_gone(open.names())?;
                done
            }
        }
    }
}

/// What an undo made of a list.
pub(super) enum Taken {
    /// None of the lines of the job is there.
    Whole,
    /// Those of the games that stay are, and the others are not.
    Partly,
    /// Some line stays, and its game went. [`CopyWhy::Changed`]: the console
    /// wrote in it.
    Kept(CopyWhy),
}

/// Takes the lines of `job` out of its list `g`, but those of `stay`.
pub(super) fn take_out_of_list(
    card: &Card,
    journal: &mut DeviceJournal,
    data_dir: &Path,
    g: &JobGame,
    stay: &[InList],
    cancel: &AtomicBool,
) -> Result<Taken, Stop> {
    let Some(names) = g.names() else {
        return Ok(Taken::Whole);
    };
    card.settle_list(&names)?;
    let (Some(step), Some(file)) = (&g.list, g.open.iter().flat_map(|o| &o.files).next()) else {
        return Ok(Taken::Whole);
    };
    let dir = dir_of(names.to);
    let of_job = |name: &str| kept(data_dir, journal.job(), name);
    let (before, written) = (step.before.as_deref().map(of_job), of_job(&step.written));
    let (Some(written), false) = (written, matches!(before, Some(None))) else {
        return Ok(Taken::Kept(CopyWhy::NoBackup));
    };
    let before = before.flatten();
    let stay: HashSet<String> = (stay.iter())
        .filter(|of| of.dir == dir)
        .map(|of| path_key(&of.rom))
        .collect();
    for _ in 0..TRIES {
        let Some(now) = card.list(names.to)? else {
            return Ok(Taken::Whole);
        };
        // `None`: the job made it, and nobody wrote in it.
        let (new, lines_stay) = if now == written && stay.is_empty() {
            (before.clone(), false)
        } else {
            let old = before.as_deref().map(text).transpose()?;
            let left = remove_added(text(&now)?, old, text(&written)?, &stay);
            let left = left.map_err(|_| bad_list())?;
            let new = left.text.map_or(now.clone(), String::into_bytes);
            (Some(new), left.stays)
        };
        let end = match lines_stay {
            true => Taken::Kept(CopyWhy::Changed),
            false if stay.is_empty() => Taken::Whole,
            false => Taken::Partly,
        };
        if new.as_ref() == Some(&now) {
            return Ok(end);
        }
        card.is_saved(names.to)?;
        journal.undoing(g.item).map_err(journal_full)?;
        let Some(new) = new else {
            let path = card.path(names.to).map_err(|e| card.no_way(e))?;
            if let Some(known) = card.prove(&path, file, &step.file, cancel)? {
                if card.take_out(&path, &known, journal.job())? {
                    card.save_names(&[dir.to_string()])?;
                    return Ok(end);
                }
            }
            continue;
        };
        let done = (card.write_list(names.temp, &new, cancel))
            .and_then(|_| card.swap_list(&names, Some(&now)));
        match done {
            Ok(true) => return Ok(end),
            Err(Stop::Kill) => return Err(Stop::Kill),
            done => {
                let path = card.path(names.temp).map_err(|e| card.no_way(e))?;
                card.delete(&path)?;
                done?;
            }
        }
    }
    Ok(Taken::Kept(CopyWhy::Changed))
}

/// Which games of the list at `dir` are not one of `roms` in other letters:
/// the card has a file with theirs, or they are another of `roms`.
pub(super) fn others<'a>(
    card: &'a Card,
    dir: &'a str,
    roms: &'a [&str],
) -> impl Fn(&str) -> bool + 'a {
    move |rom| {
        let of_job = |r: &&str| r.strip_prefix("./").unwrap_or(r) == rom;
        roms.iter().any(of_job) || is_there_as(&card.root, &join(dir, rom))
    }
}

/// What the console says of a game in its list, as it is written. `None`:
/// nothing, or the list cannot be read.
pub(super) fn line_of(card: &Card, of: &InList) -> Option<String> {
    let path = gamelist_path(&real_dir(&card.root, &of.dir).ok()?);
    let list = card
        .list(&join(&of.dir, path.file_name()?.to_str()?))
        .ok()??;
    let others = others(card, &of.dir, &[]);
    game_xml(std::str::from_utf8(&list).ok()?, &of.rom, &others)
}

/// Games to take out of the list at a folder of the card.
pub(super) struct Unlisted<'a> {
    /// Its place in the job.
    pub item: usize,
    pub system: &'a str,
    pub dir: &'a str,
    /// As the list has them: `./A.gba`.
    pub roms: &'a [String],
}

/// Takes games that left the card out of a list of the user's, whole.
/// `false`: it named none.
pub(super) fn remove_from_list(
    card: &Card,
    journal: &mut DeviceJournal,
    data_dir: &Path,
    of: &Unlisted,
    temps: &mut u32,
    cancel: &AtomicBool,
) -> Result<bool, Stop> {
    let roms: Vec<&str> = of.roms.iter().map(String::as_str).collect();
    let others = others(card, of.dir, &roms);
    let edit = |list: Option<&str>| match list {
        Some(list) => remove_own_games(list, of.roms, &others),
        None => Ok(None),
    };
    edit_list(card, journal, data_dir, of, temps, cancel, &edit)
}

/// Gets the list, if there is one, and gives the new one, or `None` if there is
/// nothing to change.
pub(super) type EditList<'a> = dyn Fn(Option<&str>) -> Result<Option<String>, MergeError> + 'a;

/// Changes a list of the user's. The one of before is in the backups of the
/// job. `false`: there was nothing to change.
pub(super) fn edit_list(
    card: &Card,
    journal: &mut DeviceJournal,
    data_dir: &Path,
    of: &Unlisted,
    temps: &mut u32,
    cancel: &AtomicBool,
    edit: &EditList,
) -> Result<bool, Stop> {
    for _ in 0..TRIES {
        card.there()?;
        let real = real_dir(&card.root, of.dir).map_err(|e| card.no_way(e))?;
        let name = gamelist_path(&real);
        let name = (name.file_name().and_then(|n| n.to_str())).ok_or_else(bad_list)?;
        let to = join(of.dir, name);
        let before = card.list(&to)?;
        let old = before.as_deref().map(text).transpose()?;
        let new = edit(old).map_err(|_| bad_list())?;
        let Some(new) = new.map(String::into_bytes) else {
            return Ok(false);
        };
        card.is_saved(&to)?;
        let n = *temps;
        *temps += 2;
        let own = |n: u32| join(of.dir, &format!(".coverly-{}-{n}.tmp", journal.job()));
        let (temp, aside) = (own(n), own(n + 1));
        let named = |what: &str| format!("{}-{n}-{what}.xml", of.item);
        let (job, item) = (journal.job().to_string(), of.item);
        if let Some(before) = &before {
            keep(data_dir, &job, &named("before"), before)?;
        }
        keep(data_dir, &job, &named("written"), &new)?;
        let open = OpenGame {
            of: ItemOf::List,
            game: String::new(),
            title: String::new(),
            system: of.system.to_string(),
            files: vec![OpenFile {
                root_id: String::new(),
                from: String::new(),
                to: to.clone(),
                temp: temp.clone(),
                size: new.len() as u64,
                mtime_ns: 0,
                entry: None,
            }],
            folder: None,
            dirs: Vec::new(),
            in_list: None,
        };
        journal.open(item, open.clone()).map_err(journal_full)?;
        card.at(Step::Opened, &card.root)?;
        let names = Names {
            to: &to,
            temp: &temp,
            aside: Some(&aside),
        };
        let file = card.write_list(&temp, &new, cancel);
        let done = file.and_then(|file| {
            let step = ListStep {
                aside: aside.clone(),
                before: before.as_ref().map(|_| named("before")),
                written: named("written"),
                file,
            };
            journal.listed(item, step).map_err(journal_full)?;
            card.at(Step::Ready, &card.root)?;
            card.swap_list(&names, before.as_deref())
        });
        match done {
            Ok(true) => {
                journal.done(item).map_err(journal_full)?;
                card.at(Step::Done, &card.root)?;
                return Ok(true);
            }
            Err(Stop::Kill) => return Err(Stop::Kill),
            done => {
                card.delete_temps(&open)?;
                card.save_gone(open.names())?;
                done?;
            }
        }
    }
    Err(Stop::Drop(CopyWhy::Changed))
}

/// The `<game>`s of `roms` in a list of the folder `dir`, with the path of
/// each.
pub(super) fn lines_of(
    card: &Card,
    dir: &str,
    list: &[u8],
    roms: &[&str],
) -> Vec<(String, String)> {
    let Ok(list) = std::str::from_utf8(list) else {
        return Vec::new();
    };
    let others = others(card, dir, roms);
    let line = |rom: &&str| Some((rom.to_string(), game_xml(list, rom, &others)?));
    roms.iter().filter_map(line).collect()
}

/// Ends or takes back a list that a job had half done when it stopped.
/// `true`: the new one has its name.
pub(super) fn settle_begun(
    card: &Card,
    journal: &mut DeviceJournal,
    g: &JobGame,
) -> Result<bool, Stop> {
    let Some(names) = g.names() else {
        return Ok(false);
    };
    let named = card.settle_list(&names)? && names.aside.is_some();
    if named && g.state == GameState::Ready {
        journal.done(g.item).map_err(journal_full)?;
    }
    Ok(named)
}

/// Games that are on the card again, for the list of its folder `dir`.
pub(super) struct Relisted<'a> {
    pub dir: &'a str,
    /// The path and the whole `<game>` of each.
    pub lines: Vec<(String, String)>,
    /// The games that left it: their new versions, that went.
    pub gone: Vec<String>,
    /// If all of them are back: the list from before, and the one that the
    /// job left. While nobody wrote in that one, the first comes back.
    pub before: Option<(&'a [u8], Option<Vec<u8>>)>,
    pub temp: &'a str,
    pub aside: &'a str,
}

/// Puts the lines of games back in the list of the user's, as they were. One
/// that it has again stays as it is. Without a list there is nothing to do.
pub(super) fn put_back_in_list(
    card: &Card,
    mut journal: Option<(&mut DeviceJournal, usize)>,
    of: &Relisted,
    cancel: &AtomicBool,
) -> Result<(), Stop> {
    if of.lines.is_empty() && of.gone.is_empty() {
        return Ok(());
    }
    let others = others(card, of.dir, &[]);
    for _ in 0..TRIES {
        card.there()?;
        let real = real_dir(&card.root, of.dir).map_err(|e| card.no_way(e))?;
        let name = gamelist_path(&real);
        let name = (name.file_name().and_then(|n| n.to_str())).ok_or_else(bad_list)?;
        let to = join(of.dir, name);
        let Some(now) = card.list(&to)? else {
            return Ok(());
        };
        let new = match &of.before {
            Some((before, Some(written))) if now == *written => Some(before.to_vec()),
            _ => {
                let with = put_back_games(text(&now)?, &of.lines, &others);
                let with = with.map_err(|_| bad_list())?;
                let list = with.as_deref().map_or_else(|| text(&now), Ok)?;
                let less = remove_own_games(list, &of.gone, &others).map_err(|_| bad_list())?;
                less.or(with).map(String::into_bytes)
            }
        };
        let Some(new) = new.filter(|new| *new != now) else {
            return Ok(());
        };
        card.is_saved(&to)?;
        if let Some((journal, item)) = &mut journal {
            journal.undoing(*item).map_err(journal_full)?;
        }
        let names = Names {
            to: &to,
            temp: of.temp,
            aside: Some(of.aside),
        };
        let done = (card.write_list(of.temp, &new, cancel))
            .and_then(|_| card.swap_list(&names, Some(&now)));
        match done {
            Ok(true) => return Ok(()),
            Err(Stop::Kill) => return Err(Stop::Kill),
            done => {
                let path = card.path(of.temp).map_err(|e| card.no_way(e))?;
                card.delete(&path)?;
                done?;
            }
        }
    }
    Err(Stop::Drop(CopyWhy::Changed))
}

/// What the list of a system says when a copy is planned: the games that name
/// an image, and which one. An error: why it gets no line.
pub(super) fn images_of(card: &Path, system_dir: &str) -> Result<HashMap<String, String>, CopyWhy> {
    // Where it cannot be looked for, there may be something.
    if is_unsaved(card, system_dir).unwrap_or(true) {
        return Err(CopyWhy::UnsavedList);
    }
    let (none, bad) = (Ok(HashMap::new()), Err(CopyWhy::BadList));
    let dir = match real_dir(card, system_dir) {
        Ok(dir) => dir,
        Err(NoWay::Io(e)) if e.kind() == ErrorKind::NotFound => return none,
        Err(_) => return bad,
    };
    let path = gamelist_path(&dir);
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && m.len() <= MAX_GAMELIST_BYTES as u64 => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return none,
        _ => return bad,
    }
    let text = fs::read_to_string(path).map_err(|_| CopyWhy::BadList)?;
    with_image(&text).map_err(|_| CopyWhy::BadList)
}
