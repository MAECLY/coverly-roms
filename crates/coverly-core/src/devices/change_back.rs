//! Undoing a change of version: the new one goes and the old one comes back.
//! The new one is not touched until the old one was found whole, and there
//! is room for it. Each pair is known by the journal, without its plan.

use std::cell::OnceCell;

use super::copy::{
    act, journal_full, may_begin, out_of_the_index, Act, Card, CopyEnv, CopyProgress, Step, Stop,
};
use super::journal::{
    later_places, DeviceJob, DeviceJournal, GameState, JobGame, JobOut, OutState, OutStep,
    OutgoingGame,
};
use super::keep::Keeper;
use super::leave::WriteLeave;
use super::lists::InList;
use super::put_back::{
    lists_back, restore_rows, Back, BackWhy, NewWhy, Off, RemovalUndo, StaysOff,
};
use super::resume::is_its_card;
use super::undo::{Fate, Undoing};
use super::DeviceError;
use crate::library::LibraryDb;

/// The two versions of a game in a job, and the pictures of the new one.
struct Pair<'a> {
    old: Option<(&'a JobOut, &'a OutgoingGame)>,
    new: Option<&'a JobGame>,
    pictures: Vec<&'a JobGame>,
}

impl Pair<'_> {
    /// The new one was there: it did not stop before that.
    fn was_there(&self) -> bool {
        self.new.is_some_and(|g| g.was_named)
    }

    /// Nothing of the old one was deleted.
    fn is_whole(&self) -> bool {
        (self.old).is_none_or(|(o, _)| matches!(o.state, OutState::Open | OutState::Dropped(_)))
    }

    fn title(&self) -> (&str, &str) {
        let old = self.old.map(|(_, open)| (&*open.title, &*open.system));
        let new = || (self.new?.open.as_ref()).map(|o| (&*o.title, &*o.system));
        old.or_else(new).unwrap_or_default()
    }

    /// How the list of the console names the new one.
    fn listed(&self) -> Option<InList> {
        let (of, new) = (self.old?.1.in_list.as_ref()?, self.new?.open.as_ref()?);
        let main = match &new.folder {
            Some(folder) => &folder.to,
            None => &new.files.last()?.to,
        };
        let below = main.strip_prefix(&*of.dir)?.strip_prefix('/')?;
        Some(InList {
            rom: format!("./{below}"),
            ..of.clone()
        })
    }
}

fn pairs(read: &DeviceJob) -> Vec<Pair<'_>> {
    let mut news: Vec<&JobGame> = read.games.iter().filter(|g| g.of.is_game()).collect();
    let game = |g: &JobGame| g.open.as_ref().map(|o| o.game.clone());
    let mut out: Vec<Pair> = Vec::new();
    for o in &read.outs {
        let Some(open) = &o.open else { continue };
        let files = open.replaced_by.as_deref().unwrap_or_default();
        let at = news.iter().position(|g| g.is_one_of(files));
        out.push(Pair {
            old: Some((o, open)),
            new: at.map(|at| news.remove(at)),
            pictures: Vec::new(),
        });
    }
    // The old ones of these were not touched.
    out.extend(news.into_iter().map(|new| Pair {
        old: None,
        new: Some(new),
        pictures: Vec::new(),
    }));
    for p in read.games.iter().rev().filter(|g| g.is_picture()) {
        let of = |pair: &&mut Pair| pair.new.is_some_and(|new| game(new) == game(p));
        if let Some(pair) = out.iter_mut().find(of) {
            pair.pictures.push(p);
        }
    }
    out
}

fn is_over(g: &JobGame) -> bool {
    matches!(g.state, GameState::Undone | GameState::Dropped(_))
}

struct Undo<'a, 'e> {
    db: &'a mut LibraryDb,
    storage: &'a str,
    journal: DeviceJournal,
    back: Back<'a, 'e>,
    new: Undoing<'a, 'e>,
}

impl Undo<'_, '_> {
    /// `true`: the old one was off the card, and is there.
    fn pair(&mut self, pair: &Pair) -> Result<bool, Off> {
        let comes = match pair.old {
            Some((o, open)) if !pair.is_whole() && o.state != OutState::Undone => {
                if o.state == OutState::Going && !pair.was_there() {
                    self.back.names(open)?;
                }
                // What is aside is there; the rest has to be somewhere.
                let mut elsewhere = open.clone();
                let mut aside = Vec::new();
                for f in &open.files {
                    if o.state == OutState::Going && self.back.card.is_taken(&f.aside)? {
                        aside.push(f.rel.clone());
                    }
                }
                elsewhere.files.retain(|f| !aside.contains(&f.rel));
                let (mut free, mut gives) = (Vec::new(), 0);
                if let Some(new) = pair.new.filter(|g| !is_over(g)) {
                    for f in new.open.iter().flat_map(|o| &o.files) {
                        free.push(f.to.clone());
                        gives += f.size;
                    }
                }
                let missing = self.back.missing(self.db, &elsewhere, &o.stayed, &free)?;
                self.back.has_room(&missing, gives)?;
                true
            }
            _ => false,
        };
        if let Some(new) = pair.new.filter(|g| !is_over(g)) {
            self.take_out(pair, new)?;
        }
        // An undo that was cut may have ended the game and not these.
        self.pictures_out(pair)?;
        let Some((o, open)) = pair.old else {
            return Ok(false);
        };
        match &o.state {
            OutState::Undone | OutState::Dropped(_) => return Ok(false),
            OutState::Open => self.back.names(open)?,
            state => {
                if *state == OutState::Going {
                    self.back.names(open)?;
                }
                let journal = Some((&mut self.journal, o.item));
                self.back.game(self.db, open, &o.stayed, journal)?;
            }
        }
        let undone = self.journal.out(o.item, OutStep::Undone);
        undone.map_err(|e| Off::Stop(journal_full(e)))?;
        match act(Step::Done, &self.back.card.root) {
            Act::Kill => Err(Off::Stop(Stop::Kill)),
            _ => Ok(comes),
        }
    }

    /// Takes the new one out of the card, or nothing of it.
    fn take_out(&mut self, pair: &Pair, new: &JobGame) -> Result<(), Off> {
        let why = match self.new.game(self.db, new, &mut self.journal)? {
            Fate::Undone | Fate::Gone => None,
            // It never got its name: what has it is the old one.
            Fate::Changed if !pair.was_there() && pair.is_whole() => {
                if let Some(open) = &new.open {
                    self.new.take_the_rest(open)?;
                }
                None
            }
            Fate::Changed | Fate::Partly => Some(NewWhy::Changed),
            Fate::OnlyCopy => Some(NewWhy::OnlyCopy),
            Fate::Waiting => Some(NewWhy::Waiting),
            Fate::InUse => Some(NewWhy::InUse),
        };
        if let Some(why) = why {
            if why == NewWhy::Changed {
                let _ = self.new.uncheck(self.db, new);
            }
            // The old one is still there, aside: it has its name again if
            // nothing took it.
            if let Some((_, open)) = pair.old.filter(|_| pair.is_whole()) {
                self.back.names(open)?;
            }
            return Err(Off::Stays(BackWhy::NewStays { why }));
        }
        self.over(new)
    }

    fn pictures_out(&mut self, pair: &Pair) -> Result<(), Off> {
        for p in pair.pictures.iter().filter(|p| !is_over(p)) {
            match self.new.game(self.db, p, &mut self.journal) {
                Ok(Fate::Undone | Fate::Gone) => self.over(p)?,
                // Somebody changed it: it stays.
                Ok(_) | Err(Stop::Drop(_)) => {}
                Err(stop) => return Err(stop.into()),
            }
        }
        let new = pair.new.and_then(|new| new.open.as_ref());
        if let Some(open) = new.filter(|_| !pair.pictures.is_empty()) {
            // Its folders were not empty while they were there.
            match self.new.take_the_rest(open) {
                Ok(()) | Err(Stop::Drop(_)) => {}
                Err(stop) => return Err(stop.into()),
            }
        }
        Ok(())
    }

    fn over(&mut self, g: &JobGame) -> Result<(), Off> {
        (self.journal.undone(g.item)).map_err(|e| Off::Stop(journal_full(e)))?;
        if matches!(act(Step::Done, &self.back.card.root), Act::Kill) {
            return Err(Off::Stop(Stop::Kill));
        }
        // The next read of the card finds the rest.
        let _ = self.new.forget_rows(self.db, g);
        Ok(())
    }
}

/// Gives the card back the versions that `read` changed. The caller has the
/// lease of the card.
pub(super) fn undo_change(
    db: &mut LibraryDb,
    leave: &WriteLeave,
    read: &DeviceJob,
    only_what_matches: bool,
    env: &CopyEnv,
) -> Result<RemovalUndo, DeviceError> {
    let job = &*read.job;
    is_its_card(db, leave, read, only_what_matches)?;
    may_begin(leave, env)?;
    let old = read.outs.iter().filter_map(|o| o.open.as_ref());
    let old = old.flat_map(|o| &o.files).map(|f| &*f.rel);
    let new = read.games.iter().filter_map(|g| g.open.as_ref());
    let new = new.flat_map(|o| &o.files).map(|f| &*f.to);
    out_of_the_index(db, leave.storage(), old.chain(new), env);
    let said = env.write.answers.holding(leave.path());
    let card = Card {
        root: leave.path().to_path_buf(),
        watch: leave.watch(&env.write),
    };
    let mut undo = Undo {
        db,
        storage: leave.storage(),
        journal: DeviceJournal::resume(leave.path(), env.data_dir, job)?,
        back: Back {
            env,
            card: &card,
            job,
            keeper: Keeper::open(env.data_dir, read.tag.clone(), job).ok(),
            moved: OnceCell::new(),
        },
        new: Undoing {
            env,
            card: &card,
            job,
            storage: leave.storage(),
            later: later_places(env.data_dir, read, leave.storage())?,
            before: (read.outs.iter().filter_map(|o| o.open.as_ref()))
                .flat_map(|o| &o.files)
                .filter_map(|f| Some(f.left_by.as_ref()?.job.clone()))
                .collect(),
        },
    };
    let mut out = RemovalUndo {
        job: job.to_string(),
        ..RemovalUndo::default()
    };
    // The lines of the old ones that are there, and of the new ones that went.
    let (mut there, mut gone) = (Vec::new(), Vec::new());
    let mut waits = false;
    let pairs = pairs(read);
    for (n, pair) in pairs.iter().rev().enumerate() {
        let (title, system) = pair.title();
        (env.progress)(CopyProgress {
            game: n + 1,
            games: pairs.len(),
            title: title.to_string(),
            bytes: 0,
            total: 0,
        });
        let stays = match undo.pair(pair) {
            Ok(was_off) => {
                if let Some((o, open)) = pair.old {
                    let was_there = matches!(o.state, OutState::Dropped(_));
                    // In a job that got to its end, the user may have said
                    // something else since.
                    if !was_there && !(read.complete && o.state == OutState::Undone) {
                        restore_rows(undo.db, undo.storage, open)?;
                    }
                    there.extend(open.in_list.clone());
                }
                gone.extend(pair.listed());
                if was_off {
                    out.back.push(title.to_string());
                }
                continue;
            }
            Err(Off::Stop(Stop::Kill)) => return Err(DeviceError::Cancelled),
            Err(Off::Stop(Stop::Pause(why))) => {
                out.paused = Some(why);
                break;
            }
            Err(Off::Stays(why)) => why,
            Err(Off::Stop(Stop::Drop(_))) => BackWhy::CardRefused,
        };
        // Something has the name of a file that is still aside.
        for f in pair.old.iter().flat_map(|(_, open)| &open.files) {
            waits |= card.is_taken(&f.aside).unwrap_or(true);
        }
        out.stays.push(StaysOff {
            title: title.to_string(),
            system: system.to_string(),
            why: stays,
        });
    }
    let mut journal = undo.journal;
    let lists_wait = lists_back(&card, &mut journal, read, &there, &gone, env, &mut out)?;
    if card.there().is_ok() {
        said.renew();
    }
    match (&out.paused, out.stays.is_empty() && !lists_wait) {
        // It is not over while a file of the user's has another name.
        (None, true) => journal.finish_undone()?,
        (None, false) if !waits => {
            journal.finish()?;
        }
        _ => {}
    }
    Ok(out)
}
