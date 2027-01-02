//! Which game of a device is which of the library's, and how it is known
//! (devices spec V12 to V14, V51). Facts in, facts out: no disk and no
//! database. Swapping the sides gives the same pairs.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::bring::is_left_as_save;
use super::evidence::Evidence;
use super::whole::extension;
use super::{is_aside, is_left_out};
use crate::identify::names::parse_tags;
use crate::library::snapshot::{FileRole, GameKind};
use crate::scan::multifile::is_list_extension;
use crate::write::name_key;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideFile {
    pub rel_path: String,
    pub role: FileRole,
    pub size: u64,
    pub evidence: Vec<Evidence>,
}

/// A game as one side has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideGame {
    pub key: String,
    pub system_id: String,
    pub title: String,
    pub rel_path: String,
    pub kind: GameKind,
    pub files: Vec<SideFile>,
    /// A sheet of it names what it should not, or what is not there.
    pub odd_sheet: bool,
    /// Its name in the catalogue, found by its checksum.
    pub catalogue: Option<String>,
}

/// What the user decided by hand.
#[derive(Clone, Debug, Default)]
pub struct PairHints {
    /// The library's key, and the device's.
    pub same: Vec<(String, String)>,
    /// Keys that have no pair.
    pub alone: HashSet<String>,
}

/// What says that two games are the same, the strongest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Proof {
    /// Every byte was read.
    Full,
    /// Each container says it holds the same.
    Declared,
    /// Same title id and version.
    Title,
    /// Same size and first bytes.
    Prefix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PairState {
    Same(Proof),
    OtherFormat,
    OtherVersion,
    Unsure,
    OnlyLibrary,
    OnlyDevice,
}

/// Whether a game is all there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Whole {
    Yes,
    No,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GamePair {
    pub library: Option<String>,
    pub device: Option<String>,
    pub state: PairState,
    pub by_user: bool,
    pub library_whole: Whole,
    pub device_whole: Whole,
}

/// Pairs the games of both sides, each one once: the device's first, in
/// their order, then the library's that are left.
pub fn compare(library: &[SideGame], device: &[SideGame], hints: &PairHints) -> Vec<GamePair> {
    let lib: Vec<Side> = library.iter().map(Side::new).collect();
    let dev: Vec<Side> = device.iter().map(Side::new).collect();
    let mut pairing = Pairing {
        of_lib: vec![None; lib.len()],
        of_dev: vec![None; dev.len()],
    };

    let index = |games: &[SideGame]| -> HashMap<String, usize> {
        (games.iter().enumerate())
            .map(|(i, g)| (g.key.clone(), i))
            .collect()
    };
    let (lib_at, dev_at) = (index(library), index(device));
    let mut by_user = HashSet::new();
    for (l, d) in &hints.same {
        if let (Some(&l), Some(&d)) = (lib_at.get(l), dev_at.get(d)) {
            if pairing.of_lib[l].is_none() && pairing.of_dev[d].is_none() {
                pairing.join(l, d);
                by_user.insert(d);
            }
        }
    }
    let alone = |s: &Side| hints.alone.contains(&s.game.key);
    for key in KEYS {
        pairing.pass(&lib, &dev, &|s| match alone(s) {
            true => None,
            false => key(s),
        });
    }

    let mut out: Vec<GamePair> = (dev.iter().enumerate())
        .map(|(d, side)| {
            let other = pairing.of_dev[d].map(|l| &lib[l]);
            GamePair {
                library: other.map(|l| l.game.key.clone()),
                device: Some(side.game.key.clone()),
                state: other.map_or(PairState::OnlyDevice, |l| state(l, side)),
                by_user: by_user.contains(&d) || alone(side),
                library_whole: other.map_or(Whole::Unknown, Side::whole),
                device_whole: side.whole(),
            }
        })
        .collect();
    let left = (lib.iter().enumerate()).filter(|(l, _)| pairing.of_lib[*l].is_none());
    out.extend(left.map(|(_, side)| GamePair {
        library: Some(side.game.key.clone()),
        device: None,
        state: PairState::OnlyLibrary,
        by_user: alone(side),
        library_whole: side.whole(),
        device_whole: Whole::Unknown,
    }));
    out
}

/// A game, and what its keys are made from.
struct Side<'a> {
    game: &'a SideGame,
    /// The files that are the game: no sheets, whose text changes with the
    /// names, nothing [`is_left_out`], and no updates or DLC, which are parts of their
    /// own (V14).
    content: Vec<&'a SideFile>,
    /// The game is a folder: its files are told apart by their path in it.
    folder: bool,
    name: String,
}

/// A save inside a game that is a folder. It does not come with its game, and
/// playing it does not make it another one: only a comparison leaves it out,
/// never a removal. No system with folder games opens one as a game.
fn is_kept_save(game: &SideGame, f: &SideFile) -> bool {
    let inner = f.rel_path.strip_prefix(&game.rel_path);
    inner.is_some_and(|inner| !inner.is_empty() && is_left_as_save(None, inner))
}

impl<'a> Side<'a> {
    fn new(game: &'a SideGame) -> Side<'a> {
        let part = |f: &SideFile| {
            matches!(f.role, FileRole::Update | FileRole::Dlc) && game.kind != GameKind::Unknown
        };
        let folder = game.files.iter().all(|f| f.rel_path != game.rel_path);
        let aside = |f: &SideFile| {
            let inner = f.rel_path.strip_prefix(&game.rel_path);
            folder && inner.is_some_and(|inner| is_aside(&game.system_id, inner))
        };
        let content = (game.files.iter())
            .filter(|f| !part(f) && !aside(f) && !is_kept_save(game, f))
            .filter(|f| !is_list_extension(&extension(&f.rel_path)))
            .filter(|f| !is_left_out(&f.rel_path))
            .collect();
        Side {
            game,
            content,
            folder,
            name: name_key(&game.title),
        }
    }

    /// Path inside the game, for a folder.
    fn inner(&self, file: &SideFile) -> String {
        match self.folder {
            true => name_key(
                file.rel_path
                    .strip_prefix(&self.game.rel_path)
                    .unwrap_or(&file.rel_path),
            ),
            false => String::new(),
        }
    }

    /// A key of what `of` says of every file; `None` when it says nothing
    /// of one of them.
    fn all_files(&self, of: &dyn Fn(&SideFile) -> Option<String>) -> Option<String> {
        let mut parts = (self.content.iter())
            .map(|f| Some(format!("{}|{}", self.inner(f), of(f)?)))
            .collect::<Option<Vec<_>>>()?;
        parts.sort_unstable();
        (!parts.is_empty()).then(|| parts.join("\n"))
    }

    /// The only file of the game.
    fn single(&self) -> Option<&'a SideFile> {
        match self.content[..] {
            [only] if !self.folder => Some(only),
            _ => None,
        }
    }

    fn serials(&self) -> Option<String> {
        let mut all: Vec<String> = (self.content.iter())
            .flat_map(|f| &f.evidence)
            .filter_map(|e| match e {
                Evidence::Serial { id, disc } => Some(format!("{id}#{}", disc.unwrap_or(0))),
                _ => None,
            })
            .collect();
        all.sort_unstable();
        all.dedup();
        (!all.is_empty()).then(|| all.join("\n"))
    }

    fn containers(&self) -> HashSet<String> {
        self.content
            .iter()
            .map(|f| extension(&f.rel_path))
            .collect()
    }

    /// Whether it is all there (V51).
    fn whole(&self) -> Whole {
        if self.game.odd_sheet {
            return Whole::No;
        }
        if self.game.catalogue.is_some() {
            return Whole::Yes;
        }
        let files = (self.game.files.iter())
            .filter(|f| !is_list_extension(&extension(&f.rel_path)) && !is_left_out(&f.rel_path))
            .filter(|f| !is_kept_save(self.game, f))
            .map(says_whole);
        let mut all = Whole::Yes;
        let mut any = false;
        for said in files {
            any = true;
            match said {
                Some(false) => return Whole::No,
                Some(true) => {}
                None => all = Whole::Unknown,
            }
        }
        if any {
            all
        } else {
            Whole::Unknown
        }
    }
}

pub(super) fn says_whole(f: &SideFile) -> Option<bool> {
    f.evidence.iter().find_map(|e| match e {
        Evidence::Whole { yes } => Some(*yes),
        _ => None,
    })
}

fn full(f: &SideFile) -> Option<u32> {
    f.evidence.iter().find_map(|e| match e {
        Evidence::Full { crc32, .. } => Some(*crc32),
        _ => None,
    })
}

fn prefix(f: &SideFile) -> Option<u32> {
    f.evidence.iter().find_map(|e| match e {
        Evidence::Prefix { crc32 } => Some(*crc32),
        _ => None,
    })
}

pub(super) fn title(f: &SideFile) -> Option<(&str, Option<&str>)> {
    f.evidence.iter().find_map(|e| match e {
        Evidence::Title { id, version } => Some((id.as_str(), version.as_deref())),
        _ => None,
    })
}

/// What the container says it holds.
#[derive(PartialEq)]
enum Declared<'a> {
    Listed(u32, u64),
    Chd(&'a str),
}

fn declared(f: &SideFile) -> Option<Declared<'_>> {
    f.evidence.iter().find_map(|e| match e {
        Evidence::Listed { crc32, size } => Some(Declared::Listed(*crc32, *size)),
        Evidence::Chd { sha1 } => Some(Declared::Chd(sha1)),
        _ => None,
    })
}

/// Checksum and size of what is played: of what a zip lists, or of a file
/// that is not in one.
fn content(f: &SideFile) -> Option<(u32, u64)> {
    match declared(f) {
        Some(Declared::Listed(crc32, size)) => Some((crc32, size)),
        Some(Declared::Chd(_)) => None,
        None => full(f).map(|crc32| (crc32, f.size)),
    }
}

/// Checksum and size of the content of every file of a game, when all are
/// known.
pub(super) fn checksums(game: &SideGame) -> Option<Vec<(u32, u64)>> {
    let all: Option<Vec<_>> = (Side::new(game).content.iter())
        .map(|f| content(f))
        .collect();
    all.filter(|all| !all.is_empty())
}

/// The files that are a game, by their sizes: without its updates, its DLC,
/// its sheets and what is beside it.
pub(super) fn contents(game: &SideGame) -> Vec<&SideFile> {
    let mut files = Side::new(game).content;
    files.sort_by_key(|f| f.size);
    files
}

/// Size and checksum of every file of a game, in no order of theirs, when all
/// were read whole.
pub(super) fn read_whole(game: &SideGame) -> Option<Vec<(u64, u32)>> {
    let mut all = (Side::new(game).content.iter())
        .map(|f| Some((f.size, full(f)?)))
        .collect::<Option<Vec<_>>>()?;
    all.sort_unstable();
    (!all.is_empty()).then_some(all)
}

type Key = fn(&Side) -> Option<String>;

/// The clues two games are paired by, the strongest first (V12), and names
/// at the end. What the pair is, [`state`] says with all of them.
const KEYS: [Key; 11] = [
    |s| s.all_files(&|f| Some(format!("{}:{}", full(f)?, f.size))),
    |s| s.all_files(&|f| Some(declared_key(&declared(f)?))),
    |s| {
        let f = s.single()?;
        let (id, version) = title(f)?;
        Some(format!("{id} {} {}", version?, f.size))
    },
    |s| {
        let (id, version) = title(s.single()?)?;
        Some(format!("{id} {}", version?))
    },
    // A game may have a CHD and a loose track.
    |s| {
        s.all_files(&|f| match declared(f) {
            Some(d) => Some(declared_key(&d)),
            None => Some(format!("{}:{}", prefix(f)?, f.size)),
        })
    },
    |s| s.all_files(&|f| content(f).map(|(crc32, size)| format!("{crc32}:{size}"))),
    |s| title(s.single()?).map(|(id, _)| id.to_string()),
    |s| s.serials(),
    |s| s.game.catalogue.clone(),
    |s| {
        let name = parse_tags(s.game.catalogue.as_ref()?).title_key;
        named(s, name)
    },
    |s| named(s, parse_tags(&s.game.title).title_key),
];

fn declared_key(d: &Declared) -> String {
    match d {
        Declared::Listed(crc32, size) => format!("listed {crc32}:{size}"),
        Declared::Chd(sha1) => format!("chd {sha1}"),
    }
}

/// A name never pairs a demo with its game.
fn named(s: &Side, name: String) -> Option<String> {
    let demo = s.game.kind == GameKind::Demo;
    (!name.is_empty()).then(|| format!("{demo} {name}"))
}

struct Pairing {
    of_lib: Vec<Option<usize>>,
    of_dev: Vec<Option<usize>>,
}

/// The games of each side with one key.
type Group = (Vec<usize>, Vec<usize>);

impl Pairing {
    fn join(&mut self, l: usize, d: usize) {
        self.of_lib[l] = Some(d);
        self.of_dev[d] = Some(l);
    }

    /// Pairs the games left that have the same key.
    fn pass(&mut self, lib: &[Side], dev: &[Side], key: &dyn Fn(&Side) -> Option<String>) {
        let mut groups: HashMap<(&str, bool, String), Group> = HashMap::new();
        let of = |s: &Side| Some((s.game.kind == GameKind::Unknown, key(s)?));
        for (d, s) in dev.iter().enumerate() {
            if self.of_dev[d].is_none() {
                if let Some((orphan, key)) = of(s) {
                    let at = (s.game.system_id.as_str(), orphan, key);
                    groups.entry(at).or_default().1.push(d);
                }
            }
        }
        for (l, s) in lib.iter().enumerate() {
            if self.of_lib[l].is_none() {
                if let Some((orphan, key)) = of(s) {
                    let at = (s.game.system_id.as_str(), orphan, key);
                    if let Some(group) = groups.get_mut(&at) {
                        group.0.push(l);
                    }
                }
            }
        }
        for (ls, ds) in groups.into_values() {
            self.pair_group(lib, dev, ls, ds);
        }
    }

    /// The ones with the same name first, and the rest in order.
    fn pair_group(&mut self, lib: &[Side], dev: &[Side], mut ls: Vec<usize>, mut ds: Vec<usize>) {
        fn order<'a>(s: &'a Side) -> (&'a str, &'a str) {
            (&s.name, &s.game.rel_path)
        }
        ls.sort_by(|a, b| order(&lib[*a]).cmp(&order(&lib[*b])));
        ds.sort_by(|a, b| order(&dev[*a]).cmp(&order(&dev[*b])));
        let (mut l, mut d) = (0, 0);
        while l < ls.len() && d < ds.len() {
            match lib[ls[l]].name.cmp(&dev[ds[d]].name) {
                std::cmp::Ordering::Less => l += 1,
                std::cmp::Ordering::Greater => d += 1,
                std::cmp::Ordering::Equal => {
                    self.join(ls[l], ds[d]);
                    l += 1;
                    d += 1;
                }
            }
        }
        ls.retain(|l| self.of_lib[*l].is_none());
        ds.retain(|d| self.of_dev[*d].is_none());
        for (l, d) in ls.into_iter().zip(ds) {
            self.join(l, d);
        }
    }
}

/// What two files are to each other.
#[derive(Clone, Copy, PartialEq)]
enum Files {
    Same(Proof),
    /// The same content in another container.
    Format,
    /// Same title, other version.
    Version,
    /// They are not the same, or nothing says it.
    No,
}

/// The strongest kind of evidence both have decides: a weaker one cannot
/// say that they are the same after it.
fn files(a: &SideFile, b: &SideFile) -> Files {
    let titles = title(a).zip(title(b));
    let versions = titles.is_some_and(|((id, version), (other_id, other))| {
        id == other_id && version.zip(other).is_some_and(|(v, o)| v != o)
    });
    let no = if versions { Files::Version } else { Files::No };
    let same_content = content(a).is_some() && content(a) == content(b)
        || declared(a).is_some() && declared(a) == declared(b);

    if let (Some(x), Some(y)) = (full(a), full(b)) {
        return match x == y && a.size == b.size {
            true => Files::Same(Proof::Full),
            false if same_content => Files::Format,
            false => no,
        };
    }
    match (declared(a), declared(b)) {
        (Some(x), Some(y)) if x == y => return Files::Same(Proof::Declared),
        (Some(_), Some(_)) => return no,
        _ if content(a).is_some() && content(b).is_some() => {
            return if same_content { Files::Format } else { no };
        }
        _ => {}
    }
    if let Some(((id, version), (other_id, other))) = titles {
        if id != other_id || versions {
            return no;
        }
        let both_whole = says_whole(a) == Some(true) && says_whole(b) == Some(true);
        if version.is_some() && version == other && (a.size == b.size || both_whole) {
            return Files::Same(Proof::Title);
        }
    }
    match prefix(a).zip(prefix(b)) {
        Some((x, y)) if x == y && a.size == b.size => Files::Same(Proof::Prefix),
        _ => no,
    }
}

/// Two files have the same content, in any container.
pub(super) fn same_file(a: &SideFile, b: &SideFile) -> bool {
    matches!(files(a, b), Files::Same(_) | Files::Format)
}

/// How a file of one side is another of the other, the surest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Like {
    /// Both were read whole, and are equal.
    Read,
    /// The same content in another container.
    Format,
    /// It looks like it, or nobody has read the loose one that an archive
    /// lists the size of.
    Maybe,
}

/// `None`: it is not it, or nothing says so.
pub(super) fn like(a: &SideFile, b: &SideFile) -> Option<Like> {
    match files(a, b) {
        Files::Same(Proof::Full) => Some(Like::Read),
        Files::Same(_) => Some(Like::Maybe),
        Files::Format => Some(Like::Format),
        Files::Version => None,
        Files::No => {
            let listed = |f| matches!(declared(f), Some(Declared::Listed(..)));
            let unread = |f| declared(f).is_none() && full(f).is_none();
            let apart = title(a)
                .zip(title(b))
                .is_some_and(|((x, _), (y, _))| x != y);
            let one = listed(a) && unread(b) || listed(b) && unread(a);
            (one && !apart && content_size(a) == content_size(b)).then_some(Like::Maybe)
        }
    }
}

/// The size of what is played: of what an archive lists, or of the file.
pub(super) fn content_size(f: &SideFile) -> u64 {
    match declared(f) {
        Some(Declared::Listed(_, size)) => size,
        _ => f.size,
    }
}

/// More files than this are compared in their order.
const MOST_MIXED: usize = 200;

/// What the files of two games say, all of them together.
fn all_files(a: &Side, b: &Side) -> Files {
    if a.content.len() != b.content.len() || a.content.is_empty() || a.folder != b.folder {
        return Files::No;
    }
    if let (Some(a), Some(b)) = (a.single(), b.single()) {
        return files(a, b);
    }
    let mut left: Vec<&SideFile> = b.content.clone();
    let mut by_path: HashMap<String, &SideFile> = match b.folder {
        true => left.iter().map(|f| (b.inner(f), *f)).collect(),
        false => HashMap::new(),
    };
    let in_order = left.len() > MOST_MIXED;
    let rank = |found: &Files| match found {
        Files::Same(proof) => *proof as u8,
        Files::Format => 10,
        _ => 11,
    };
    let mut worst = Files::Same(Proof::Full);
    for file in &a.content {
        let found = if a.folder {
            by_path
                .remove(&a.inner(file))
                .map_or(Files::No, |other| files(file, other))
        } else if in_order {
            files(file, left.remove(0))
        } else {
            let best = (left.iter().enumerate())
                .map(|(i, other)| (files(file, other), i))
                .min_by_key(|(found, _)| rank(found));
            let Some((found, i)) = best else {
                return Files::No;
            };
            left.remove(i);
            found
        };
        if rank(&found) > rank(&worst) {
            worst = found;
        }
    }
    match worst {
        // A version is of a game, not of one of its files.
        Files::Version => Files::No,
        worst => worst,
    }
}

/// What the pair is (V13).
fn state(a: &Side, b: &Side) -> PairState {
    match all_files(a, b) {
        Files::Same(proof) => return PairState::Same(proof),
        Files::Format => return PairState::OtherFormat,
        Files::Version => return PairState::OtherVersion,
        Files::No => {}
    }
    let other_container = a.containers() != b.containers();
    if let (Some(x), Some(y)) = (&a.game.catalogue, &b.game.catalogue) {
        if x == y && other_container {
            return PairState::OtherFormat;
        }
        if x != y && parse_tags(x).title_key == parse_tags(y).title_key {
            return PairState::OtherVersion;
        }
    }
    let serials = a.serials();
    if serials.is_some() && serials == b.serials() && other_container {
        return PairState::OtherFormat;
    }
    PairState::Unsure
}
