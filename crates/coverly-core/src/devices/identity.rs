//! Which of the user's cards is connected (devices spec V7). No single clue
//! says it: [`judge`] weighs them against every stored storage, and asks
//! when they do not settle it.

use super::AskWhy;

/// Files kept to know a card again.
pub const SAMPLE: usize = 64;
/// Files that must be found, at least.
pub const ENOUGH: usize = 3;
/// And how many of the sample, in percent.
pub const PERCENT: usize = 80;
/// Points of percentage between a card and the next that resembles it.
pub const LEAD: usize = 20;

/// The volume's own id against the stored one, both by this route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdClue {
    Same,
    Other,
    /// One of them has none.
    Unknown,
}

/// What a connected folder has of one stored storage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Score {
    pub storage_id: String,
    pub id: IdClue,
    /// Its id was seen in two cards.
    pub shared: bool,
    /// Both totals known, by this route, and different.
    pub other_disk: bool,
    /// Files of its sample that are there.
    pub found: usize,
    pub sample: usize,
}

impl Score {
    /// The content says that it is this one.
    fn reaches(&self) -> bool {
        self.found >= ENOUGH && self.found * 100 >= self.sample * PERCENT
    }

    /// Hundredths of a point of percentage.
    fn points(&self) -> usize {
        self.found * 10_000 / self.sample.max(1)
    }

    /// `other` has so much of it there that `self` cannot be told from it.
    fn is_followed_by(&self, other: &Score) -> bool {
        other.reaches() || (other.found > 0 && self.points() < other.points() + LEAD * 100)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Sure,
    /// Why, and the storages it may be.
    Ask(AskWhy, Vec<String>),
    No,
}

/// Whether the connected folder that gave `scores` is the storage `target`.
/// Pure. `scores` has every stored storage, connected or not. The rules are
/// those of the table of spec V7, the ones that ask before the one that
/// recognises.
pub fn judge(target: &str, scores: &[Score]) -> Verdict {
    let Some(t) = scores.iter().find(|s| s.storage_id == target) else {
        return Verdict::No;
    };
    if t.other_disk {
        return Verdict::No;
    }
    let others = || (scores.iter()).filter(|s| s.storage_id != target && !s.other_disk);
    let ask = |why, with: &dyn Fn(&Score) -> bool| {
        let options = (scores.iter())
            .filter(|s| s.storage_id == target || (!s.other_disk && with(s)))
            .map(|s| s.storage_id.clone());
        Verdict::Ask(why, options.collect())
    };
    let changed = AskWhy::ChangedALot {
        found: t.found,
        sample: t.sample,
    };

    // Its id is in two cards.
    if t.id == IdClue::Same && t.shared {
        return ask(AskWhy::SharedId, &|s| s.id == IdClue::Same);
    }
    // The id says one storage and the content another.
    if t.id == IdClue::Same && !t.reaches() && others().any(Score::reaches) {
        return ask(AskWhy::IdAndContentDisagree, &Score::reaches);
    }
    let named = |s: &Score| s.id == IdClue::Same && !s.reaches();
    if t.id != IdClue::Same && t.reaches() && others().any(named) {
        return ask(AskWhy::IdAndContentDisagree, &|s| named(s) || s.reaches());
    }
    match t.id {
        IdClue::Same if t.sample == 0 => ask(AskWhy::Empty, &|_| false),
        IdClue::Same if !t.reaches() => ask(changed, &|_| false),
        IdClue::Same => {
            // Its own id: one whose id is another is no rival.
            let rival = |s: &Score| s.id != IdClue::Other && t.is_followed_by(s);
            match others().any(rival) {
                true => ask(AskWhy::Alike, &rival),
                false => Verdict::Sure,
            }
        }
        IdClue::Other => {
            // The card is another one's, by its id and its content.
            if !t.reaches() || others().any(|s| s.id == IdClue::Same) {
                return Verdict::No;
            }
            let rival = |s: &Score| t.is_followed_by(s);
            match others().any(|s| s.id == IdClue::Unknown && rival(s)) {
                true => ask(AskWhy::Alike, &rival),
                false => ask(AskWhy::OtherCard, &rival),
            }
        }
        IdClue::Unknown if t.reaches() => {
            let rival = |s: &Score| t.is_followed_by(s);
            match others().any(rival) {
                true => ask(AskWhy::Alike, &rival),
                false => Verdict::Sure,
            }
        }
        // Nothing of it is there, or too little to say so.
        IdClue::Unknown if others().any(|s| s.reaches() || s.id == IdClue::Same) => Verdict::No,
        IdClue::Unknown if t.sample == 0 => {
            ask(AskWhy::Empty, &|s| s.sample == 0 && s.id == IdClue::Unknown)
        }
        IdClue::Unknown if t.sample < ENOUGH && t.found == t.sample => ask(changed, &|_| false),
        IdClue::Unknown => Verdict::No,
    }
}
