//! What a fill could look for, and where: which online sources had
//! something to offer for the images it wanted, and which of them answered.
//! Computed from what happened, not from who had a trouble: a source that
//! failed for one system may have answered for the others.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::gather::CATALOGUES_ID;
use crate::profiles::Media;
use crate::sources::{SourceTrouble, TroubleKind};

/// One question a source can answer: (source, system, kind of image).
pub type Unit = (String, String, Media);

/// The facts of one gather; those of several parts add up ([`Self::merge`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchFacts {
    /// The enabled online sources, in the user's order. One that cannot run
    /// (no key, not in this build) is still here.
    pub online: Vec<String>,
    /// How many images of each (system, kind) the fill wanted.
    pub wanted: BTreeMap<(String, Media), usize>,
    /// What each online source has for the wanted images.
    pub units: BTreeSet<Unit>,
    /// The units their source answered at least once: with images or
    /// without, now or from a list kept before.
    pub searched: BTreeSet<Unit>,
    /// When a source was asked in this run (Unix seconds); one that was
    /// not asked, or answered from a kept list, has none.
    pub asked_at: BTreeMap<String, i64>,
    /// An enabled source that answers from a list on this computer.
    pub catalogue_on: bool,
    /// Those of them that have some of the wanted images.
    pub catalogues: Vec<String>,
    /// The wanted (system, kind) an enabled source on this computer has:
    /// the games themselves, or a list. Those always answer.
    pub at_hand: BTreeSet<(String, Media)>,
    /// Some image was not found and its game could not be named: the name
    /// catalogues did not answer ([`CATALOGUES_ID`]).
    pub unnamed: bool,
    /// The sources that are up but said nothing about this many systems.
    pub partial: BTreeMap<String, u32>,
    /// Until when each limited source asked to wait (Unix seconds).
    pub waits: BTreeMap<String, i64>,
}

/// Why an image has no candidate, once everybody was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gap {
    /// No source that is on offers this kind of image.
    NotOffered,
    /// `sources` offer it and did not answer. `answered`: somebody else did
    /// and has none; then only the ones a repeat could reach are named.
    NotSearched {
        sources: Vec<String>,
        answered: bool,
    },
    /// Whoever answered has none; `with_key` need a key to be asked.
    NoArt { with_key: Vec<String> },
}

/// Whether only the user (a key) or another build can make it answer.
fn needs_more_than_time(kind: TroubleKind) -> bool {
    match kind {
        TroubleKind::MissingKey
        | TroubleKind::Auth
        | TroubleKind::NotInBuild
        | TroubleKind::AppRejected => true,
        TroubleKind::Exhausted
        | TroubleKind::NotResponding
        | TroubleKind::Limited
        | TroubleKind::Offline
        | TroubleKind::Closed => false,
    }
}

/// How the search went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchOutcome {
    /// Every image asked for is there already.
    Nothing,
    /// No source outside the games is on.
    NoSource,
    /// None of those that are on has these images for these systems.
    NoOffer,
    /// Nobody answered.
    None,
    /// Something was not asked, or nobody answered it.
    Partial,
    /// Every source answered everything it could.
    Full,
}

/// How much of what a source offers it answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Answered {
    Nothing,
    Some,
    All,
}

/// One online source of the search.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SearchSource {
    pub source: String,
    pub answered: Answered,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trouble: Option<TroubleKind>,
    /// When it was asked (Unix seconds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<i64>,
}

/// The search as a person reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SearchSummary {
    pub outcome: SearchOutcome,
    /// The online sources with something to offer here, and the name
    /// catalogues when an image was not searched for want of them.
    pub sources: Vec<SearchSource>,
    /// The sources with a list on this computer that were looked at.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub catalogues: Vec<String>,
    /// Images some source offers, and none of those answered. One that a
    /// source on this computer offers is in neither count.
    pub not_searched: usize,
    /// Images no source that is on offers.
    pub not_offered: usize,
}

impl SearchFacts {
    /// Adds the facts of another part of the same fill.
    pub fn merge(&mut self, other: &SearchFacts) {
        for id in &other.online {
            if !self.online.contains(id) {
                self.online.push(id.clone());
            }
        }
        for (k, n) in &other.wanted {
            *self.wanted.entry(k.clone()).or_default() += n;
        }
        self.units.extend(other.units.iter().cloned());
        self.searched.extend(other.searched.iter().cloned());
        for (id, at) in &other.asked_at {
            let last = self.asked_at.entry(id.clone()).or_insert(*at);
            *last = (*last).max(*at);
        }
        self.catalogue_on |= other.catalogue_on;
        for id in &other.catalogues {
            if !self.catalogues.contains(id) {
                self.catalogues.push(id.clone());
            }
        }
        self.at_hand.extend(other.at_hand.iter().cloned());
        self.unnamed |= other.unnamed;
    }

    /// Why one wanted image of `system` has no candidate, when the sources
    /// in `silent` gave no answer about it.
    pub fn gap(
        &self,
        system: &str,
        media: Media,
        silent: &BTreeSet<String>,
        troubles: &[SourceTrouble],
    ) -> Gap {
        let offering: Vec<&String> = self
            .online
            .iter()
            .filter(|id| {
                self.units
                    .contains(&((*id).clone(), system.to_string(), media))
            })
            .collect();
        let at_hand = self.at_hand.contains(&(system.to_string(), media));
        if offering.is_empty() && !at_hand {
            return Gap::NotOffered;
        }
        let (quiet, spoke): (Vec<&String>, Vec<&String>) =
            offering.into_iter().partition(|id| silent.contains(*id));
        let own = |l: Vec<&String>| l.into_iter().cloned().collect::<Vec<_>>();
        if spoke.is_empty() && !at_hand {
            return Gap::NotSearched {
                sources: own(quiet),
                answered: false,
            };
        }
        let trouble = |id: &str| troubles.iter().find(|t| t.source == id).map(|t| t.kind);
        let (stuck, mut down): (Vec<&String>, Vec<&String>) = quiet
            .into_iter()
            .partition(|id| trouble(id).is_some_and(needs_more_than_time));
        // Whoever answered was asked about a game without its name.
        if !spoke.is_empty() {
            down.extend(silent.get(CATALOGUES_ID));
        }
        if !down.is_empty() {
            return Gap::NotSearched {
                sources: own(down),
                answered: true,
            };
        }
        Gap::NoArt {
            with_key: own(stuck
                .into_iter()
                .filter(|id| {
                    let of_build = [TroubleKind::NotInBuild, TroubleKind::AppRejected];
                    !trouble(id).is_some_and(|k| of_build.contains(&k))
                })
                .collect()),
        }
    }

    pub fn summary(&self, troubles: &[SourceTrouble]) -> SearchSummary {
        let trouble = |id: &str| troubles.iter().find(|t| t.source == id).map(|t| t.kind);
        let mut sources: Vec<SearchSource> = self
            .online
            .iter()
            .filter_map(|id| {
                let mine = || self.units.iter().filter(|u| &u.0 == id);
                let (total, done) = (
                    mine().count(),
                    mine().filter(|u| self.searched.contains(*u)).count(),
                );
                (total > 0).then(|| SearchSource {
                    source: id.clone(),
                    answered: match done {
                        0 => Answered::Nothing,
                        n if n == total => Answered::All,
                        _ => Answered::Some,
                    },
                    trouble: trouble(id),
                    asked_at: self.asked_at.get(id).copied(),
                })
            })
            .collect();
        if self.unnamed {
            sources.push(SearchSource {
                source: CATALOGUES_ID.to_string(),
                answered: Answered::Nothing,
                trouble: trouble(CATALOGUES_ID),
                asked_at: self.asked_at.get(CATALOGUES_ID).copied(),
            });
        }
        let (mut not_searched, mut not_offered) = (0, 0);
        for ((system, media), n) in &self.wanted {
            let mut of = self
                .units
                .iter()
                .filter(|(_, s, m)| s == system && m == media)
                .peekable();
            if self.at_hand.contains(&(system.clone(), *media)) {
                continue;
            }
            if of.peek().is_none() {
                not_offered += n;
            } else if !of.any(|u| self.searched.contains(u)) {
                not_searched += n;
            }
        }
        SearchSummary {
            outcome: self.outcome(),
            sources,
            catalogues: self.catalogues.clone(),
            not_searched,
            not_offered,
        }
    }

    fn outcome(&self) -> SearchOutcome {
        if self.wanted.values().sum::<usize>() == 0 {
            return SearchOutcome::Nothing;
        }
        if self.units.is_empty() {
            return match (self.catalogues.is_empty(), self.catalogue_on) {
                (false, _) => SearchOutcome::Full,
                (true, on) if on || !self.online.is_empty() => SearchOutcome::NoOffer,
                _ => SearchOutcome::NoSource,
            };
        }
        match self
            .units
            .iter()
            .filter(|u| self.searched.contains(*u))
            .count()
        {
            0 => SearchOutcome::None,
            n if n == self.units.len() && !self.unnamed => SearchOutcome::Full,
            _ => SearchOutcome::Partial,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(online: &[&str], units: &[(&str, &str)], searched: &[(&str, &str)]) -> SearchFacts {
        let of = |list: &[(&str, &str)]| {
            list.iter()
                .map(|(a, b)| (a.to_string(), b.to_string(), Media::Cover))
                .collect()
        };
        SearchFacts {
            online: online.iter().map(|s| s.to_string()).collect(),
            wanted: BTreeMap::from([(("gba".to_string(), Media::Cover), 3)]),
            units: of(units),
            searched: of(searched),
            ..SearchFacts::default()
        }
    }

    #[test]
    fn the_outcome_comes_from_what_was_answered() {
        let two = [("libretro", "gba"), ("steamgriddb", "gba")];
        let of = |f: SearchFacts| f.summary(&[]).outcome;
        assert_eq!(of(SearchFacts::default()), SearchOutcome::Nothing);
        assert_eq!(of(facts(&[], &[], &[])), SearchOutcome::NoSource);
        assert_eq!(of(facts(&["libretro"], &[], &[])), SearchOutcome::NoOffer);
        assert_eq!(of(facts(&["libretro"], &two, &[])), SearchOutcome::None);
        let some = facts(&["libretro"], &two, &two[..1]);
        assert_eq!(of(some), SearchOutcome::Partial);
        assert_eq!(of(facts(&["libretro"], &two, &two)), SearchOutcome::Full);
    }

    #[test]
    fn a_list_on_this_computer_is_a_source_that_is_on() {
        let mut f = facts(&[], &[], &[]);
        f.catalogue_on = true;
        assert_eq!(f.summary(&[]).outcome, SearchOutcome::NoOffer);
        f.catalogues.push("gametdb".into());
        assert_eq!(f.summary(&[]).outcome, SearchOutcome::Full);
    }

    #[test]
    fn a_source_that_answered_one_system_of_two_answered_some() {
        let units = [("libretro", "gba"), ("libretro", "snes")];
        let f = facts(&["libretro", "steamgriddb"], &units, &units[..1]);
        let s = f.summary(&[SourceTrouble {
            source: "libretro".into(),
            kind: TroubleKind::NotResponding,
        }]);
        assert_eq!(s.sources.len(), 1, "one with nothing to offer is left out");
        assert_eq!(s.sources[0].answered, Answered::Some);
        assert_eq!(s.sources[0].trouble, Some(TroubleKind::NotResponding));
        assert_eq!((s.not_searched, s.not_offered), (0, 0));
    }

    #[test]
    fn parts_add_up() {
        let mut a = facts(&["libretro"], &[("libretro", "gba")], &[]);
        let mut b = facts(&["libretro"], &[("libretro", "gba")], &[]);
        a.asked_at.insert("libretro".into(), 5);
        b.asked_at.insert("libretro".into(), 9);
        b.wanted.insert(("gba".into(), Media::Bezel), 2);
        a.merge(&b);
        let s = a.summary(&[]);
        assert_eq!((s.not_searched, s.not_offered), (6, 2));
        assert_eq!(s.sources[0].asked_at, Some(9));
    }
}
