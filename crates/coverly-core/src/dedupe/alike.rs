//! Copies that may be discs of one game although no name says so: they leave
//! a place together and their names differ in one short part. They may be a
//! game and its sequel, so the plan does not call them a set. It keeps them
//! in one folder ([`super::one_place`]), and while they leave, one that is
//! refused keeps the others.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use unicode_normalization::UnicodeNormalization;

use crate::identify::names::{parse_tags, Region};

use super::proof::db;
use super::whole::{groups, has_discs, MOST_DISCS};
use super::UnitRef;

/// The longest part that is a word: a longer one is another title.
const WORD: usize = 12;

/// A name without the part that may say the disc.
struct Name {
    title: Vec<String>,
    /// The `(…)` and `[…]` that are of no known kind, and the disc number.
    tags: Vec<String>,
    regions: Vec<Region>,
    /// The title, and the title without each of its short parts.
    frames: BTreeSet<String>,
}

impl Name {
    fn of(stem: &str) -> Name {
        let stem: String = stem.nfc().collect();
        let (mut outside, mut known) = (String::new(), String::new());
        let mut tags: Vec<String> = Vec::new();
        let mut end = 0;
        for (open, close) in groups(&stem) {
            if open < end {
                continue;
            }
            outside.push_str(&stem[end..open]);
            outside.push(' ');
            end = close + 1;
            // `(A)` and `(B)` are Australia and Brazil, and two discs too.
            let tag = &stem[open + 1..close];
            if tag.len() == 1 && !matches!(tag, "U" | "E" | "J") && stem[open..].starts_with('(') {
                tags.push(tag.to_string());
            } else {
                known.push_str(&stem[open..end]);
            }
        }
        outside.push_str(&stem[end..]);
        let known = parse_tags(&known);
        tags.extend(known.unknown_groups);
        tags.extend(known.disc.map(|n| n.to_string()));
        tags.iter_mut().for_each(|tag| *tag = tag.to_lowercase());
        tags.sort();
        let title = parts(&outside.to_lowercase());
        let mut frames = BTreeSet::from([title.join(" ")]);
        for (n, part) in title.iter().enumerate() {
            let rest = title.len() - 1;
            let digits = part.chars().all(|c| c.is_ascii_digit());
            let len = part.chars().count();
            let short = match rest {
                0 => len <= if digits { 2 } else { 1 },
                1 => len <= 3 || digits,
                _ => len <= WORD || digits,
            };
            if short {
                let others = title[..n].iter().chain(&title[n + 1..]);
                frames.insert(others.map(String::as_str).collect::<Vec<_>>().join(" "));
            }
        }
        // `Gamea`, `Gameb`.
        let whole = title.join(" ");
        let last = title.last().filter(|w| w.chars().count() > 2);
        let side = last.and_then(|w| w.strip_suffix(|c| matches!(c, 'a'..='h')));
        if side.is_some() {
            frames.insert(whole[..whole.len() - 1].to_string());
        }
        Name {
            title,
            tags,
            regions: known.regions,
            frames,
        }
    }

    fn is(&self, other: &Name) -> bool {
        self.title == other.title && self.tags == other.tags && self.regions == other.regions
    }

    /// Both may be discs of one game. Two that differ only in tags of a known
    /// kind (revision, language, dump) are versions of it, and the discs of a
    /// game are of one region.
    fn may_go_with(&self, other: &Name) -> bool {
        let (a, b) = (&self.regions, &other.regions);
        if !a.is_empty() && !b.is_empty() && !a.iter().any(|r| b.contains(r)) {
            return false;
        }
        if self.title == other.title {
            return self.tags != other.tags;
        }
        !self.frames.is_disjoint(&other.frames)
    }
}

/// The words and the numbers of a title.
fn parts(title: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut before: Option<char> = None;
    for c in title.chars() {
        if c.is_alphanumeric() {
            let starts = before.is_none_or(|b| {
                !b.is_alphanumeric() || (c.is_ascii_digit() && !b.is_ascii_digit())
            });
            if starts {
                out.push(String::new());
            }
            out.last_mut().expect("one was pushed").push(c);
        }
        before = Some(c);
    }
    out
}

/// A copy, or one that leaves when it has a `keeper`.
pub(super) struct Copy<'a> {
    pub system: &'a str,
    /// Its group: two of one are the same game twice, not two discs.
    pub group: usize,
    pub unit: &'a UnitRef,
    pub keeper: Option<&'a UnitRef>,
}

/// The pairs of `copies`, by position, that may be discs of one game: in one
/// folder, or each in its own beside the other.
pub(super) fn pairs(copies: &[Copy]) -> Vec<(usize, usize)> {
    let mut names: Vec<Option<[Name; 2]>> = Vec::new();
    // By system and folder, and what their names, or the ones of their
    // folders, have in common.
    let mut near: BTreeMap<(&str, &Path, bool, String), Vec<usize>> = BTreeMap::new();
    for (n, c) in copies.iter().enumerate() {
        let at = &c.unit.primary;
        let folder = at.parent().filter(|dir| {
            // A place that keeps its copy of the game is not split.
            let stays = c.keeper.and_then(|k| k.primary.parent());
            stays != Some(dir) && has_discs(c.system, c.unit.kind, db())
        });
        let Some(folder) = folder else {
            names.push(None);
            continue;
        };
        let of = |path: &Path| Name::of(&path.file_stem().unwrap_or_default().to_string_lossy());
        // A folder has no extension: `Vol. 1` is all of its name.
        let own = Name::of(&folder.file_name().unwrap_or_default().to_string_lossy());
        let both = [of(at), own];
        for frame in &both[0].frames {
            let key = (c.system, folder, false, frame.clone());
            near.entry(key).or_default().push(n);
        }
        if let Some(parent) = folder.parent() {
            for frame in &both[1].frames {
                let key = (c.system, parent, true, frame.clone());
                near.entry(key).or_default().push(n);
            }
        }
        names.push(Some(both));
    }
    let mut out = BTreeSet::new();
    for ((_, _, folders, _), all) in &near {
        // More than the discs of any game: a series, or a list by serial.
        let games: BTreeSet<usize> = all.iter().map(|&n| copies[n].group).collect();
        if games.len() > MOST_DISCS as usize {
            continue;
        }
        for (i, &a) in all.iter().enumerate() {
            for &b in &all[i + 1..] {
                let (Some([name, own]), Some([other, theirs])) = (&names[a], &names[b]) else {
                    continue;
                };
                let one = if *folders {
                    own.may_go_with(theirs) && (name.is(other) || name.may_go_with(other))
                } else {
                    name.may_go_with(other)
                };
                if one && copies[a].group != copies[b].group {
                    out.insert((a, b));
                }
            }
        }
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(one: &str, two: &str) -> bool {
        let (a, b) = (Name::of(one), Name::of(two));
        assert_eq!(a.may_go_with(&b), b.may_go_with(&a), "{one} {two}");
        a.may_go_with(&b)
    }

    #[test]
    fn one_short_part_apart() {
        for (one, two) in [
            ("FF7 pt1", "FF7 pt2"),
            ("FF7", "FF7 II"),
            ("FF7a", "FF7b"),
            ("Quest A", "Quest B"),
            ("Quest (Leon)", "Quest (Claire)"),
            ("Quest - Leon Disc", "Quest - Claire Disc"),
            ("Quest (USA) (Rev 1) (Teil 1)", "Quest (Teil 2)"),
            ("ディスク1", "ディスク2"),
            ("Диск 1 (Игра)", "Диск 2 (Игра)"),
            ("1", "2"),
            ("Quest [A]", "Quest [B]"),
            ("Quest (A)", "Quest (B)"),
            ("Quest (I)", "Quest (II)"),
        ] {
            assert!(go(one, two), "{one} {two}");
        }
    }

    #[test]
    fn other_games_and_other_versions() {
        for (one, two) in [
            ("Quest", "Quest"),
            ("Quest (USA)", "Quest (Europe)"),
            ("Quest (U)", "Quest (E)"),
            ("Quest (USA) (Teil 1)", "Quest (Europe) (Teil 2)"),
            ("Quest (USA)", "Quest (USA) (Rev 1)"),
            ("Quest [!]", "Quest [b1]"),
            ("Quest [h1]", "Quest [h2]"),
            ("Quest (En,Fr)", "Quest (Es,It)"),
            ("Tekken", "Crash"),
            ("Metal Slug", "Metal Gear"),
            ("Crash Bash", "Ape Escape"),
            ("Tomb Raider", "Tomb Raider Chronicles of Egypt"),
            ("", "Quest"),
        ] {
            assert!(!go(one, two), "{one} {two}");
        }
    }
}
