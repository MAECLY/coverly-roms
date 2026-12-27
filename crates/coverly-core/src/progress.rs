//! Progress reporting for long phases (gather, apply). The core sends
//! typed events; the CLI and the app decide how to show them.

use serde::{Deserialize, Serialize};

use crate::sources::SourceTrouble;

/// A long-running phase of a fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    /// Identifying ROMs and gathering art candidates.
    Gather,
    /// Downloading and writing art.
    Apply,
}

/// Why a phase or a job paused (spec §10). The app shows a reason and a
/// Resume button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PauseKind {
    /// HTTP 403 / 429 from a source.
    RateLimit,
    /// Offline, unreachable or timed out after the retries.
    Offline,
    /// The library volume is full, read-only or gone.
    Volume,
    /// An extraction ran out of space (archives spec §9.1): `needed`
    /// bytes to write the item again, `free` on the volume that filled up.
    /// The next items would fail the same way, so the job pauses.
    DiskFull { needed: u64, free: u64 },
}

/// What one game of a search, or one image of a write, came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ending {
    /// Searched: there is an image to propose, and nothing left to ask.
    Found,
    /// There is one, but another kind of image was not searched.
    FoundPartly,
    /// Whoever could answer did, and has none.
    Nothing,
    /// Nobody who could have it answered.
    NotSearched,
    /// Written where there was none.
    Filled,
    /// Written over another, which is kept.
    Replaced,
    /// The source lists it and does not have it: nothing was written.
    NoArt,
    /// It could not be downloaded, read or written.
    Failed,
    /// One was there already, so nothing was written.
    Kept,
}

/// How many games or images came to each [`Ending`] so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Tally {
    /// Games with an image to propose, searched to the end or not.
    pub found: usize,
    pub not_searched: usize,
    pub filled: usize,
    pub replaced: usize,
    pub no_art: usize,
    pub failed: usize,
}

impl Tally {
    fn of(&mut self, e: Ending) -> Option<&mut usize> {
        Some(match e {
            Ending::Found | Ending::FoundPartly => &mut self.found,
            Ending::NotSearched => &mut self.not_searched,
            Ending::Filled => &mut self.filled,
            Ending::Replaced => &mut self.replaced,
            Ending::NoArt => &mut self.no_art,
            Ending::Failed => &mut self.failed,
            Ending::Nothing | Ending::Kept => return None,
        })
    }

    pub fn count(&mut self, e: Ending) {
        if let Some(n) = self.of(e) {
            *n += 1;
        }
    }

    /// Takes back one that [`Tally::count`] counted.
    pub fn uncount(&mut self, e: Ending) {
        if let Some(n) = self.of(e) {
            *n = n.saturating_sub(1);
        }
    }
}

impl std::ops::Add for Tally {
    type Output = Tally;

    fn add(self, o: Tally) -> Tally {
        Tally {
            found: self.found + o.found,
            not_searched: self.not_searched + o.not_searched,
            filled: self.filled + o.filled,
            replaced: self.replaced + o.replaced,
            no_art: self.no_art + o.no_art,
            failed: self.failed + o.failed,
        }
    }
}

/// One progress event.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProgressEvent {
    /// A phase begins with `total` items.
    Started { phase: Phase, total: usize },
    /// Item `done` (0-based count of finished items) of `total` begins.
    Item {
        phase: Phase,
        done: usize,
        total: usize,
        label: String,
    },
    /// An item is over, and this is what it came to: never sent for one
    /// that a pause or a cancel left halfway. `done` counts those that are
    /// over, this one too. A source asked again may change what was said of
    /// a game `before`.
    Ended {
        phase: Phase,
        done: usize,
        total: usize,
        ending: Ending,
        before: Option<Ending>,
    },
    /// The sources in trouble, each time that changes.
    Troubles(Vec<SourceTrouble>),
    /// The plan of the search is made: these are its counts, whatever each
    /// game seemed to come to.
    Settled(Tally),
    /// `source` is being asked whether it can answer at all, before the
    /// gather starts; `None` once it has answered or failed to.
    Asking { source: Option<String> },
    /// A problem that does not stop the phase.
    Warning(String),
    /// The phase ended (completed, paused or cancelled).
    Finished { phase: Phase },
}

/// Receives progress events; shared between worker threads.
pub trait ProgressSink: Send + Sync {
    fn event(&self, e: ProgressEvent);
}

/// Ignores every event.
pub struct NoProgress;

impl ProgressSink for NoProgress {
    fn event(&self, _: ProgressEvent) {}
}
