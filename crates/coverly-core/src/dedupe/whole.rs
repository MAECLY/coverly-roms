//! What is played together stays together: the discs, sides and loose
//! tracks of one game, and a game with its update and its DLC
//! ([`Kept`]). Names say less here than when discs are organised
//! ([`crate::organize::discsets`]): a wrong guess only leaves copies where
//! they are.

use std::cell::LazyCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;

use crate::consoles::TitleKind;
use crate::identify::names::parse_name;
use crate::systems::SystemDb;

use super::keys::KeyedUnit;
use super::proof::is_packed_set;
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

    /// The discs of a game by their names; `beside` is what stays, and
    /// `alike` says that two of `units` are the same bytes.
    pub fn discs(
        units: &[Unit],
        beside: &[Unit],
        db: &SystemDb,
        alike: &dyn Fn(usize, usize) -> bool,
    ) -> Kept {
        let all: Vec<&Unit> = units.iter().chain(beside).collect();
        let mut of: HashMap<usize, SetKey> = HashMap::new();
        for (n, u) in all.iter().enumerate() {
            of.extend(disc_set(u).map(|key| (n, key)));
        }
        // A number that says less: of a disc, of a copy or of a sequel.
        let alike = |a: usize, b: usize| a < units.len() && b < units.len() && alike(a, b);
        let plain = LazyCell::new(|| -> HashSet<SetKey> {
            all.iter().filter_map(|u| untagged_set(u)).collect()
        });
        for named in [by_folder, by_name] {
            let mut maybe: BTreeMap<SetKey, Vec<(usize, String)>> = BTreeMap::new();
            for (n, u) in all.iter().enumerate() {
                if of.contains_key(&n) || !has_discs(&u.system, u.kind, db) {
                    continue;
                }
                if let Some((key, disc)) = named(u) {
                    maybe.entry(key).or_default().push((n, disc));
                }
            }
            let sure: HashSet<SetKey> = of.values().cloned().collect();
            for (key, discs) in maybe {
                // Two numbers with the same bytes are a copy of the other.
                let copies = discs
                    .iter()
                    .enumerate()
                    .any(|(i, (a, x))| discs[i + 1..].iter().any(|(b, y)| x != y && alike(*a, *b)));
                let several = discs.iter().any(|(_, x)| *x != discs[0].1);
                let second = discs.iter().any(|(_, x)| x == "2") && plain.contains(&key);
                if sure.contains(&key) || (!copies && (several || second)) {
                    of.extend(discs.into_iter().map(|(n, _)| (n, key.clone())));
                }
            }
        }
        // `Game` beside `Game (Disc 2)` is its first disc.
        let tagged: HashSet<SetKey> = of.values().cloned().collect();
        for (n, u) in all.iter().enumerate() {
            if !of.contains_key(&n) {
                let first = untagged_set(u).filter(|key| tagged.contains(key));
                of.extend(first.map(|key| (n, key)));
            }
        }
        // An archive that never leaves does not hold back the loose ones.
        of.retain(|n, _| !units.get(*n).is_some_and(is_packed_set));
        let stay: Vec<SetKey> = (units.len()..all.len())
            .filter_map(|n| of.remove(&n))
            .collect();
        let mut kept = Kept::new(ReportWhy::SplitsSet, true, of);
        for key in stay {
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
/// Numbers in letters. `X` is no number: it is a title.
const SPELLED: [&str; 18] = [
    "one", "two", "three", "four", "five", "six", "uno", "dos", "tres", "cuatro", "cinco", "seis",
    "i", "ii", "iii", "iv", "v", "vi",
];
/// No game has more: `CD32` is a console and `CD 64` a title.
pub(super) const MOST_DISCS: u32 = 12;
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
    // `(Arcade Disc)`, `(Bonus Disc)`.
    let (open, close) = groups(&stem).find(|(open, close)| {
        let words = stem[open + 1..*close].to_lowercase();
        words
            .rsplit_once(' ')
            .is_some_and(|(_, word)| matches!(word, "disc" | "disk"))
    })?;
    Some(name_of(&stem[..open], &stem[close + 1..]))
}

/// The `(…)` and `[…]` of `stem`: where each opens and closes.
pub(super) fn groups(stem: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    stem.match_indices(['(', '[']).filter_map(|(open, _)| {
        let close = stem[open..].find([')', ']'])?;
        Some((open, open + close))
    })
}

/// The length of the disc number `s` starts with: `Disc 1`, `CD2`,
/// `Side B`, `1 of 3`.
fn tag_at(s: &str) -> Option<usize> {
    let lower = s.to_ascii_lowercase();
    let word = WORDS.iter().find(|w| lower.starts_with(**w));
    let Some(word) = word else {
        let (n, len) = number(s)?;
        let of = lower[len..]
            .trim_start_matches([' ', '_'])
            .strip_prefix("of")?;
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
        None => letter(after)
            .or_else(|| spelled(after))
            .or_else(|| side_of(after))?,
    };
    Some(word.len() + gap + len)
}

/// `One`, `Dos`, `II`: a number in letters, alone.
fn spelled(s: &str) -> Option<usize> {
    let len = s.find(|c: char| !c.is_alphanumeric()).unwrap_or(s.len());
    let word = s[..len].to_lowercase();
    SPELLED.contains(&word.as_str()).then_some(len)
}

/// `1A`: a side of a disk.
fn side_of(s: &str) -> Option<usize> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    ((1..=2).contains(&digits))
        .then(|| letter(&s[digits..]))
        .flatten()
        .map(|len| digits + len)
}

/// A number of up to two digits that ends there, or before its `of 3`.
fn number(s: &str) -> Option<(u32, usize)> {
    let len = s.bytes().take_while(u8::is_ascii_digit).count();
    let of = |rest: &str| {
        let most = rest.get(..2).filter(|of| of.eq_ignore_ascii_case("of"));
        most.is_some() && rest[2..].starts_with(|c: char| c.is_ascii_digit())
    };
    let ends = !s[len..].starts_with(char::is_alphabetic) || of(&s[len..]);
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

/// Systems whose games come on several discs, disks or tapes. A number in
/// the name of a cartridge is of a sequel.
pub(super) fn has_discs(system: &str, kind: UnitKind, db: &SystemDb) -> bool {
    const DISKS: [&str; 12] = [
        "iso", "chd", "adf", "ipf", "d64", "dsk", "fdi", "d88", "st", "tap", "tzx", "cas",
    ];
    if matches!(kind, UnitKind::Arcade | UnitKind::MultiDisc) {
        return false;
    }
    db.get(system)
        .is_some_and(|s| s.multi_file || s.extensions.iter().any(|e| DISKS.contains(&&**e)))
}

/// The set the name of the folder of `u` may put it in, and its number.
fn by_folder(u: &Unit) -> Option<(SetKey, String)> {
    if u.rel_dir.as_os_str().is_empty() {
        return None;
    }
    let folder = u.primary.parent()?;
    let (name, disc) = maybe_disc(&folder.file_name()?.to_string_lossy())?;
    let key = (u.system.clone(), folder.parent()?.to_path_buf(), name);
    Some((key, disc))
}

/// The set the name of `u` may put it in, and its number.
fn by_name(u: &Unit) -> Option<(SetKey, String)> {
    let (name, disc) = maybe_disc(&u.stem)?;
    let key = (u.system.clone(), u.primary.parent()?.to_path_buf(), name);
    Some((key, disc))
}

/// The game and the number of `stem` when it only may be a disc: `FF7 (1)`,
/// `FF7 D1`, `FF7 - 1`, `FF7 1-2`, `1 - FF7`, `SLUS_007.00.FF7`. Only
/// others with other numbers beside it say so.
fn maybe_disc(stem: &str) -> Option<(String, String)> {
    let stem: String = stem.nfc().collect();
    let (name, serial) = without_serial(&stem);
    let few = |s: &str| {
        let (n, len) = number(s)?;
        (len == s.len() && (1..=MOST_DISCS).contains(&n)).then(|| n.to_string())
    };
    // `1-2`, of two.
    let of = |s: &str| {
        let (n, most) = s.split_once('-')?;
        let (k, m): (u32, u32) = (few(n)?.parse().ok()?, few(most)?.parse().ok()?);
        (k <= m && m > 1).then(|| k.to_string())
    };
    let found = |before: &str, after: &str, n: String| {
        let name = name_of(before, after);
        (!name.starts_with('|')).then_some((name, n))
    };
    for (open, close) in groups(&name) {
        let group = &name[open + 1..close];
        if let Some(n) = few(group).or_else(|| of(group)) {
            return found(&name[..open], &name[close + 1..], n);
        }
    }
    // What is before the first group, and the groups.
    let end = groups(&name).map(|(open, _)| open).find(|open| *open > 0);
    let (title, tags) = name.split_at(end.unwrap_or(name.len()));
    let title = title.trim_end();
    if let Some((before, last)) = title.rsplit_once([' ', '_']) {
        if let Some(n) = of(last) {
            return found(before, tags, n);
        }
    }
    let digits = title.bytes().rev().take_while(u8::is_ascii_digit).count();
    let (before, last) = title.split_at(title.len() - digits);
    if let Some(n) = few(last) {
        if before.trim_end().ends_with('-') {
            return found(before, tags, n);
        }
        let lower = before.to_ascii_lowercase();
        let word = ["disc", "disk", "cd", "d"]
            .iter()
            .find(|w| lower.ends_with(**w));
        if let Some(word) = word {
            return found(&before[..before.len() - word.len()], tags, n);
        }
    }
    if let Some((first, rest)) = title.split_once(['-', '.']) {
        if let Some(n) = few(first.trim_end()) {
            return found(rest, tags, n);
        }
    }
    let serial = serial?;
    let (maker, _) = serial.split_at(4);
    found(&format!("{maker} {name}"), "", serial.clone())
}

/// `stem` without the serial of its disc (`[SLUS-00700]`, `SLUS_007.00.`),
/// and the serial.
fn without_serial(stem: &str) -> (String, Option<String>) {
    let bytes = stem.as_bytes();
    let digits = |at: usize, n: usize| {
        bytes.len() >= at + n && bytes[at..at + n].iter().all(u8::is_ascii_digit)
    };
    for at in 0..bytes.len().saturating_sub(8) {
        let starts = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
        if !starts || !bytes[at..at + 4].iter().all(u8::is_ascii_alphabetic) {
            continue;
        }
        let first = at + 4 + usize::from(matches!(bytes[at + 4], b'-' | b'_' | b' '));
        if !digits(first, 3) {
            continue;
        }
        let last = first + 3 + usize::from(bytes.get(first + 3) == Some(&b'.'));
        let end = last + 2;
        if !digits(last, 2) || bytes.get(end).is_some_and(u8::is_ascii_alphanumeric) {
            continue;
        }
        let serial = [&stem[at..at + 4], &stem[first..first + 3], &stem[last..end]].concat();
        let before = stem[..at].trim_end_matches(['(', '[']);
        let after = stem[end..].trim_start_matches([')', ']']);
        let name = format!("{before} {after}");
        let name = name.trim_matches([' ', '-', '_', '.']).to_string();
        return (name, Some(serial.to_ascii_uppercase()));
    }
    (stem.to_string(), None)
}

/// `before` as it is compared, and the regions of both.
fn name_of(before: &str, after: &str) -> String {
    let (before, _) = without_serial(before);
    let before = before.as_str();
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
    let name = name
        .trim_end_matches([' ', '-', '(', '[', ',', '.'])
        .trim_start_matches([' ', '-', ',', '.']);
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
            ("FF7 (Disc One)", "FF7 (Disc Two)"),
            ("FF7 (Disc I)", "FF7 (Disc II)"),
            ("FF7 (Disk 1A)", "FF7 (Disk 1B)"),
            ("FF7 [1of2]", "FF7 [2OF2]"),
            ("FF7 Disc1of3", "FF7 Disc2of3"),
            ("GT2 (USA) (Arcade Disc)", "GT2 (Simulation Disc) (USA)"),
            ("[SLUS-00700] FF7 (Disc 1)", "SLUS_007.01 - FF7 (Disc 2)"),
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

    #[test]
    fn what_may_be_a_disc() {
        for (one, two) in [
            ("FF7 (1)", "FF7 (2)"),
            ("FF7 (USA) (1)", "FF7 (2) (USA)"),
            ("FF7 D1", "FF7-d2"),
            ("ff7d1 (USA)", "FF7D2 (USA)"),
            ("FF7 - 1", "FF7 - 2"),
            ("1 - FF7", "2. FF7"),
            ("FF7 1-2", "FF7 2-2"),
            ("SLUS_007.00.FF7", "[SLUS-00701] FF7"),
        ] {
            let (a, b) = (maybe_disc(one).expect(one), maybe_disc(two).expect(two));
            assert_eq!(a.0, b.0, "{one}");
            assert_ne!(a.1, b.1, "{one}");
        }
        let maker = |name| maybe_disc(name).unwrap().0;
        assert_ne!(maker("SLUS_007.00.FF7"), maker("SLES_007.01.FF7"));
        for name in [
            "Crash 2",
            "Street Fighter 2",
            "1942",
            "F-1 World",
            "Final Fantasy VII",
            "R4",
            "2",
            "",
            "Été",
            "\u{e9}(1",
        ] {
            assert_eq!(maybe_disc(name), None, "{name}");
        }
    }
}
