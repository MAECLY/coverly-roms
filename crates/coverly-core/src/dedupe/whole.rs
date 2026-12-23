//! What is played together stays together: the discs, sides and loose
//! tracks of one game, and a game with its update and its DLC
//! ([`Kept`]). Names say less here than when discs are organised
//! ([`crate::organize::discsets`]): a wrong guess only leaves copies where
//! they are.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;

use crate::consoles::TitleKind;
use crate::identify::names::parse_name;

use super::keys::KeyedUnit;
use super::units::{Unit, UnitKind};
use super::ReportWhy;

/// The set a unit is of: its system, where it is and what it is called.
pub(super) type SetKey = (String, PathBuf, String);

/// Units that leave a place all together, or none.
pub(super) struct Kept {
    /// What is said of the ones that stay because of the others.
    pub why: ReportWhy,
    /// All of them have their copies in one other set.
    pub to_one_set: bool,
    /// The sets with more than one, and what is of each: a unit, or `None`
    /// for what stays beside them.
    pub sets: Vec<(SetKey, Vec<Option<usize>>)>,
    /// Unit → the set it is of, alone or not.
    pub of: HashMap<usize, SetKey>,
}

impl Kept {
    fn new(why: ReportWhy, to_one_set: bool, of: HashMap<usize, SetKey>) -> Kept {
        let mut sets: BTreeMap<SetKey, Vec<Option<usize>>> = BTreeMap::new();
        for (n, key) in &of {
            sets.entry(key.clone()).or_default().push(Some(*n));
        }
        Kept {
            why,
            to_one_set,
            sets: sets.into_iter().collect(),
            of,
        }
    }

    /// The discs of a game by their names; `beside` is what stays.
    pub fn discs(units: &[Unit], beside: &[Unit]) -> Kept {
        let mut of: HashMap<usize, SetKey> = HashMap::new();
        for (n, u) in units.iter().enumerate() {
            of.extend(disc_set(u).map(|key| (n, key)));
        }
        // `Game` beside `Game (Disc 2)` is its first disc.
        let tagged: std::collections::HashSet<SetKey> = of.values().cloned().collect();
        let first = |u: &Unit| untagged_set(u).filter(|key| tagged.contains(key));
        for (n, u) in units.iter().enumerate() {
            if !of.contains_key(&n) {
                of.extend(first(u).map(|key| (n, key)));
            }
        }
        let mut kept = Kept::new(ReportWhy::SplitsSet, true, of);
        for key in beside
            .iter()
            .filter_map(|u| disc_set(u).or_else(|| first(u)))
        {
            if let Some((_, set)) = kept.sets.iter_mut().find(|(k, _)| *k == key) {
                set.push(None);
            }
        }
        kept.sets.retain(|(_, set)| set.len() > 1);
        kept
    }

    /// A game, its update and its DLC, by their title ids: in one place
    /// (`place` of a unit), and in one folder of it.
    pub fn families(
        units: &[Unit],
        keys: &[KeyedUnit],
        place: &dyn Fn(usize) -> PathBuf,
    ) -> [Kept; 2] {
        let of = |at: &dyn Fn(usize, &Unit) -> PathBuf| -> HashMap<usize, SetKey> {
            units
                .iter()
                .enumerate()
                .filter_map(|(n, u)| {
                    let (id, _) = keys[n].family.as_ref()?;
                    Some((n, (u.system.clone(), at(n, u), id.clone())))
                })
                .collect()
        };
        let folder = |_: usize, u: &Unit| u.primary.parent().unwrap_or(Path::new("")).to_path_buf();
        let kind = |n: &Option<usize>| n.and_then(|n| Some(keys[n].family.as_ref()?.1));
        let added = |n: &Option<usize>| matches!(kind(n), Some(TitleKind::Update | TitleKind::Dlc));
        [
            Kept::new(ReportWhy::HasChildren, true, of(&|n, _| place(n))),
            Kept::new(ReportWhy::HasChildren, false, of(&folder)),
        ]
        .map(|mut kept| {
            kept.sets
                .retain(|(_, set)| set.iter().any(added) && !set.iter().all(added));
            kept
        })
    }
}

/// Words before the number of a disc, a side or a track.
const WORDS: [&str; 13] = [
    "disquette",
    "diskette",
    "disque",
    "disco",
    "disc",
    "disk",
    "dsk",
    "track",
    "tape",
    "side",
    "dvd",
    "gd",
    "cd",
];
/// No game has more: `CD32` is a console and `CD 64` a title.
const MOST_DISCS: u32 = 12;
const MOST_TRACKS: u32 = 99;

/// The set of the disc `u`, when its name or its folder's says it is one.
fn disc_set(u: &Unit) -> Option<SetKey> {
    if matches!(u.kind, UnitKind::Arcade | UnitKind::MultiDisc) {
        return None;
    }
    let parent = u.primary.parent()?;
    // A folder per disc. The system's own folder is none.
    let folder = (!u.rel_dir.as_os_str().is_empty())
        .then(|| untag(&parent.file_name()?.to_string_lossy()))
        .flatten();
    let own = untag(&u.stem).or_else(|| of_nintendont(u));
    let system = u.system.clone();
    if let Some(folder) = folder {
        let name = match own {
            // `Disc 1/Game.cue`, `Disc 2/Game.cue`.
            _ if !folder.starts_with('|') => folder,
            Some(own) => own,
            None => name_of(&u.stem, ""),
        };
        return Some((system, parent.parent()?.to_path_buf(), name));
    }
    let name = own.or_else(|| Some(format!("_{}", numbered(&u.stem)?)))?;
    Some((system, parent.to_path_buf(), name))
}

/// The set `u` would be of as the disc whose name has no number.
fn untagged_set(u: &Unit) -> Option<SetKey> {
    if matches!(u.kind, UnitKind::Arcade | UnitKind::MultiDisc) {
        return None;
    }
    let parent = u.primary.parent()?.to_path_buf();
    Some((u.system.clone(), parent, name_of(&u.stem, "")))
}

/// `game.iso`, beside its `disc2.iso`.
fn of_nintendont(u: &Unit) -> Option<String> {
    let gamecube = matches!(u.system.as_str(), "gamecube" | "wii");
    (gamecube && u.stem.eq_ignore_ascii_case("game")).then(|| "|".to_string())
}

/// The name of the game without the number of the disc `stem`: what is
/// before it, and the regions wherever they are. What is after it is of the
/// disc (`(Disc 1) (Leon)`).
fn untag(stem: &str) -> Option<String> {
    let stem: String = stem.nfc().collect();
    let starts = stem.char_indices().map(|(at, _)| at).filter(|at| {
        let before = stem[..*at].chars().next_back();
        before.is_none_or(|c| !c.is_alphanumeric())
    });
    for at in starts {
        if let Some(len) = tag_at(&stem[at..]) {
            return Some(name_of(&stem[..at], &stem[at + len..]));
        }
    }
    None
}

/// The length of the disc number `s` starts with: `Disc 1`, `CD2`,
/// `Side B`, `1 of 3`.
fn tag_at(s: &str) -> Option<usize> {
    let lower = s.to_ascii_lowercase();
    let word = WORDS.iter().find(|w| lower.starts_with(**w));
    let Some(word) = word else {
        let (n, len) = number(s)?;
        let of = s[len..].trim_start_matches([' ', '_']).strip_prefix("of")?;
        let (m, _) = number(of.trim_start_matches([' ', '_']))?;
        return (n <= m && (2..=MOST_DISCS).contains(&m)).then_some(len);
    };
    let rest = &s[word.len()..];
    let gap = rest.len() - rest.trim_start_matches([' ', '_', '-', '.', '#']).len();
    let most = if *word == "track" {
        MOST_TRACKS
    } else {
        MOST_DISCS
    };
    let after = &rest[gap..];
    let len = match number(after) {
        Some((n, len)) if n <= most => len,
        Some(_) => return None,
        None => letter(after)?,
    };
    Some(word.len() + gap + len)
}

/// A number of up to two digits that ends there.
fn number(s: &str) -> Option<(u32, usize)> {
    let len = s.bytes().take_while(u8::is_ascii_digit).count();
    let ends = !s[len..].starts_with(char::is_alphabetic);
    ((1..=2).contains(&len) && ends)
        .then(|| Some((s[..len].parse().ok()?, len)))
        .flatten()
}

/// One letter from A to H, alone.
fn letter(s: &str) -> Option<usize> {
    let mut chars = s.chars();
    let one = chars.next()?;
    let ends = chars.next().is_none_or(|c| !c.is_alphanumeric());
    (matches!(one.to_ascii_lowercase(), 'a'..='h') && ends).then_some(1)
}

/// `Game_1` and `Game_B`: a number at the end says less than a word.
fn numbered(stem: &str) -> Option<String> {
    let (name, n) = stem.rsplit_once('_')?;
    let told = number(n).is_some_and(|(k, len)| len == n.len() && k <= MOST_DISCS)
        || letter(n) == Some(n.len());
    (told && !name.is_empty()).then(|| name_of(name, ""))
}

/// `before` as it is compared, and the regions of both.
fn name_of(before: &str, after: &str) -> String {
    let mut regions: Vec<String> = parse_name(&format!("{before} {after}"), false)
        .regions
        .iter()
        .map(|r| format!("{r:?}"))
        .collect();
    regions.sort();
    let mut name = String::new();
    let mut rest = before;
    while let Some(open) = rest.find(['(', '[']) {
        let Some(close) = rest[open..].find([')', ']']) else {
            break;
        };
        let group = &rest[open..=open + close];
        name.push_str(&rest[..open]);
        if parse_name(group, false).regions.is_empty() {
            name.push_str(group);
        }
        rest = &rest[open + close + 1..];
    }
    name.push_str(rest);
    let name: String = name.nfc().collect::<String>().to_lowercase();
    let words: Vec<&str> = name.split([' ', '_']).filter(|w| !w.is_empty()).collect();
    let name = words.join(" ");
    let name = name.trim_end_matches([' ', '-', '(', '[', ',', '.']);
    format!("{name}|{}", regions.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discs_of_one_game_have_one_name() {
        for (one, two) in [
            ("FF7 CD1", "FF7 CD2"),
            ("FF7 (CD1)", "FF7 (cd 2)"),
            ("FF7_Disc_1", "FF7_Disc_2"),
            ("FF7 - Disc 1", "FF7 - Disc 2"),
            ("FF7 [Disc 1]", "FF7 [Disc 2]"),
            ("RE2 (USA) (Disc 1) (Leon)", "RE2 (Disc 2) (USA) (Claire)"),
            (
                "M (1988)(Disk 1 of 2 Side A)",
                "M (1988)(Disk 2 of 2 Side B)",
            ),
            ("M (Side A)", "M (Side B)"),
            ("M (1 of 2)", "M (2 of 2)"),
            ("Rayman (USA) (Track 01)", "Rayman (USA) (Track 12)"),
            ("Disc 1", "disc2"),
        ] {
            let a = untag(one);
            assert!(a.is_some(), "{one}");
            assert_eq!(a, untag(two), "{one}");
        }
        assert_ne!(untag("G (USA) (Disc 1)"), untag("G (Europe) (Disc 1)"));
        assert_ne!(untag("G (Disc 1) (USA)"), untag("G (Disc 1) (Europe)"));
    }

    #[test]
    fn a_title_is_no_disc() {
        for name in [
            "Sonic CD",
            "Sonic CD (USA)",
            "Amiga CD32",
            "Final Fantasy VII",
            "Street Fighter 2",
            "Discworld",
            "Discworld 2",
            "Flipside",
            "Side Arms",
            "Track & Field 2",
            "1942",
        ] {
            assert_eq!(untag(name), None, "{name}");
            assert_eq!(numbered(name), None, "{name}");
        }
        assert_eq!(numbered("FF7_1"), numbered("FF7_2"));
    }
}
