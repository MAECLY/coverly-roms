//! Which file that was not read yet may be a game that looks alone (devices
//! spec V13). «Only here» is said when no file of the other side can be it,
//! going by what is known without opening them.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use super::whole::reads_disc;
use crate::dedupe::keys::has_title_ids;

/// An archive is not bigger than what is in it by more than this, and one
/// part in 64: its lists and the comment it may have.
const SLACK: u64 = 128 * 1024;

/// What a file of a game holds, as far as it is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holds {
    /// This many bytes: a file that is not packed, or what an archive says
    /// of the only file in it.
    Exactly(u64),
    /// An archive that was not read, of this size.
    Archive(u64),
    /// Anything: what a disc image or a compressed one holds has no known
    /// size.
    Unknown,
}

impl Holds {
    /// Of a file that is `size` bytes long. `listed` is what an archive
    /// that was read says of its content.
    pub fn of(ext: &str, size: u64, read: bool, listed: Option<u64>) -> Holds {
        match ext {
            _ if listed.is_some() => listed.map_or(Holds::Unknown, Holds::Exactly),
            "zip" | "7z" if !read => Holds::Archive(size),
            "zip" | "7z" | "chd" | "cso" | "ciso" | "zso" | "dax" | "rvz" | "wia" | "gcz"
            | "wbfs" | "nsz" | "xcz" | "pbp" => Holds::Unknown,
            _ => Holds::Exactly(size),
        }
    }

    fn may_be(self, other: Holds) -> bool {
        match (self, other) {
            (Holds::Exactly(a), Holds::Exactly(b)) => a == b,
            (Holds::Exactly(size), Holds::Archive(packed))
            | (Holds::Archive(packed), Holds::Exactly(size)) => fits(packed, size),
            _ => true,
        }
    }
}

/// An archive of `packed` bytes may hold a file of `size`.
fn fits(packed: u64, size: u64) -> bool {
    packed <= size.saturating_add(size / 64).saturating_add(SLACK)
}

/// What is known of a game to tell which others it may be.
#[derive(Clone, Debug, Default)]
pub(super) struct Content {
    /// Of each file that is the game, and not a sheet nor an update.
    pub holds: Vec<Holds>,
    pub folder: bool,
    /// It has the id of its title, or of its disc.
    pub titled: bool,
    pub serial: bool,
    /// One of its files is read for the id of a disc.
    pub disc: bool,
    /// The first of those files that was not read.
    pub unread: Option<String>,
    /// The last of them; the only one of a game of one file.
    pub path: String,
    /// Checksum and size of what it holds, of an archive.
    pub listed: Option<(u32, u64)>,
    /// It was read whole.
    pub full: bool,
}

impl Content {
    pub fn add(&mut self, system: &str, rel_path: &str, ext: &str, holds: Holds, read: bool) {
        self.holds.push(holds);
        self.disc |= reads_disc(system, ext);
        self.path = rel_path.to_string();
        if !read && self.unread.is_none() {
            self.unread = Some(rel_path.to_string());
        }
    }

    fn is_single(&self) -> bool {
        !self.folder && self.holds.len() == 1
    }

    /// The size of a file that is not packed, nor read whole. Until it is,
    /// nobody knows if it is what an archive holds.
    pub fn loose(&self) -> Option<u64> {
        match self.holds[..] {
            [Holds::Exactly(size)]
                if self.is_single()
                    && self.listed.is_none()
                    && !self.full
                    && self.unread.is_none() =>
            {
                Some(size)
            }
            _ => None,
        }
    }

    /// What the only file of the game, an archive, holds.
    pub fn packed(&self) -> Option<(u32, u64)> {
        self.listed.filter(|_| self.is_single())
    }

    fn sizes(&self) -> Option<Vec<u64>> {
        let mut sizes = (self.holds.iter())
            .map(|h| match h {
                Holds::Exactly(size) => Some(*size),
                _ => None,
            })
            .collect::<Option<Vec<u64>>>()?;
        sizes.sort_unstable();
        Some(sizes)
    }
}

/// The first by name of the files that would do: the same one is named
/// each time, in whatever order the games come.
fn first<'a>(known: Option<&'a str>, path: &'a str) -> Option<&'a str> {
    Some(known.map_or(path, |known| known.min(path)))
}

fn keep_first<'a, K: Eq + Hash>(of: &mut HashMap<K, &'a str>, key: K, path: &'a str) {
    let known = of.entry(key).or_insert(path);
    *known = (*known).min(path);
}

/// The games of one side that may still turn out to be one of the other's,
/// by system. Each is told by the path of a file of it.
#[derive(Default)]
pub(super) struct Doubts<'a> {
    systems: HashMap<&'a str, System<'a>>,
}

#[derive(Default)]
struct System<'a> {
    /// The ones whose sizes are known.
    sized: HashMap<(bool, Vec<u64>), &'a str>,
    /// The others, by their number of files; the smallest archive is enough
    /// of the games of one file.
    packed: HashMap<(bool, usize), &'a str>,
    archive: Option<(u64, &'a str)>,
    unknown: Option<&'a str>,
    /// A game of one file, and one of a disc: their ids may be any.
    single: Option<&'a str>,
    disc: Option<&'a str>,
}

impl<'a> Doubts<'a> {
    pub fn add(&mut self, system: &'a str, game: &'a Content, path: &'a str) {
        let of = self.systems.entry(system).or_default();
        let key = (game.folder, game.holds.len());
        match (game.sizes(), &game.holds[..]) {
            (Some(sizes), _) => {
                keep_first(&mut of.sized, (game.folder, sizes), path);
            }
            (None, [Holds::Archive(size)]) if !game.folder => {
                if of.archive.is_none_or(|least| (*size, path) < least) {
                    of.archive = Some((*size, path));
                }
            }
            (None, [_]) if !game.folder => {
                of.unknown = first(of.unknown, path);
            }
            (None, _) => {
                keep_first(&mut of.packed, key, path);
            }
        }
        if key == (false, 1) {
            of.single = first(of.single, path);
        }
        if game.disc {
            of.disc = first(of.disc, path);
        }
    }

    /// A file that may be `game`, which has no pair.
    pub fn of(&self, system: &str, game: &Content) -> Option<&'a str> {
        let of = self.systems.get(system)?;
        let single = game.is_single();
        let sizes = game.sizes();
        let by_size = sizes.and_then(|sizes| of.sized.get(&(game.folder, sizes)).copied());
        let by_id = (of.single)
            .filter(|_| single && game.titled && has_title_ids(system))
            .or(of.disc.filter(|_| game.serial));
        let packed = || {
            if !single {
                let key = (game.folder, game.holds.len());
                let sized = |(folder, sizes): &(bool, Vec<u64>)| (*folder, sizes.len()) == key;
                return of.packed.get(&key).copied().or_else(|| {
                    // Of what is packed here nothing is known.
                    let any = game.sizes().is_none();
                    (of.sized.iter().filter(|_| any))
                        .filter(|(k, _)| sized(k))
                        .map(|(_, path)| *path)
                        .min()
                });
            }
            let mine = game.holds[0];
            let archive = (of.archive).filter(|(size, _)| mine.may_be(Holds::Archive(*size)));
            (of.unknown.or(archive.map(|(_, path)| path))).or_else(|| match mine {
                Holds::Exactly(_) => None,
                _ => (of.sized.iter())
                    .filter(|((folder, sizes), _)| !folder && sizes.len() == 1)
                    .filter(|((_, sizes), _)| mine.may_be(Holds::Exactly(sizes[0])))
                    .map(|(_, path)| *path)
                    .min(),
            })
        };
        by_size.or(by_id).or_else(packed)
    }
}

/// The games of one side that have no pair, one of each size: the loose files
/// that are to be read whole, and the archives.
#[derive(Default)]
pub(super) struct Twins<'a> {
    loose: HashMap<(&'a str, u64), &'a str>,
    packed: HashSet<(&'a str, u64)>,
}

impl<'a> Twins<'a> {
    pub fn add(&mut self, system: &'a str, game: &'a Content) {
        if let Some(size) = game.loose() {
            keep_first(&mut self.loose, (system, size), &game.path);
        }
        if let Some((_, size)) = game.packed() {
            self.packed.insert((system, size));
        }
    }

    /// `game`, of the other side, is a loose file that an archive of these
    /// may hold.
    pub fn may_hold(&self, system: &str, game: &Content) -> bool {
        game.loose()
            .is_some_and(|size| self.packed.contains(&(system, size)))
    }

    /// The loose file of these that `game`, an archive of the other side,
    /// may hold.
    pub fn held_by(&self, system: &str, game: &Content) -> Option<&'a str> {
        let (_, size) = game.packed()?;
        self.loose.get(&(system, size)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(files: &[(&str, u64, bool, Option<u64>)]) -> Content {
        let mut out = Content::default();
        for (ext, size, read, listed) in files {
            out.add(
                "psx",
                "x",
                ext,
                Holds::of(ext, *size, *read, *listed),
                *read,
            );
        }
        out
    }

    #[test]
    fn only_what_may_be_the_game_is_a_doubt() {
        const MB: u64 = 1 << 20;
        let raw = |size| game(&[("gba", size, true, None)]);
        let unread = |ext, size| game(&[(ext, size, false, None)]);
        let may = |one: &Content, other: &Content| {
            let mut doubts = Doubts::default();
            doubts.add("psx", other, "file");
            doubts.of("psx", one).is_some()
        };
        assert!(may(&raw(MB), &unread("gba", MB)));
        assert!(!may(&raw(MB), &unread("gba", MB + 1)));
        // An archive holds something of its size or bigger.
        assert!(may(&raw(MB), &unread("zip", MB / 2)));
        assert!(!may(&raw(MB), &unread("zip", 2 * MB)));
        assert!(may(&raw(MB), &unread("chd", 9 * MB)));
        // One that was read says what it holds.
        let zip = game(&[("zip", MB / 2, true, Some(MB))]);
        assert!(may(&zip, &unread("gba", MB)));
        assert!(!may(&zip, &unread("gba", MB / 2)));
        assert!(may(&zip, &unread("7z", MB / 3)));
        assert!(may(
            &game(&[("chd", MB, true, None)]),
            &unread("iso", 9 * MB)
        ));
        // A disc of two tracks is no game of one file.
        let tracks = |b| game(&[("bin", MB, false, None), ("bin", b, false, None)]);
        assert!(!may(&raw(MB), &tracks(5)));
        assert!(may(&tracks(5), &tracks(5)));
        assert!(!may(&tracks(6), &tracks(5)));
        // Another copy of the disc has the same id.
        let mut known = tracks(6);
        known.serial = true;
        assert!(may(&known, &tracks(5)));
    }

    #[test]
    fn the_same_file_is_named_in_any_order() {
        const MB: u64 = 1 << 20;
        let raw = game(&[("gba", MB, true, None)]);
        let loose = |path: &str| Content {
            path: path.into(),
            ..game(&[("gba", MB, true, None)])
        };
        let zip = Content {
            listed: Some((7, MB)),
            ..game(&[("zip", MB / 2, true, Some(MB))])
        };
        let two = [loose("a.gba"), loose("b.gba")];
        for order in [[0, 1], [1, 0]] {
            for ext in ["gba", "zip", "xyz"] {
                let other = game(&[(ext, MB, false, None)]);
                let mut doubts = Doubts::default();
                for i in order {
                    doubts.add("gba", &other, &two[i].path);
                }
                assert_eq!(doubts.of("gba", &raw), Some("a.gba"), "{ext}");
            }
            let mut twins = Twins::default();
            for i in order {
                twins.add("gba", &two[i]);
            }
            assert_eq!(twins.held_by("gba", &zip), Some("a.gba"));
        }
    }
}
