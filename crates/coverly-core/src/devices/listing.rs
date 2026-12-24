//! Every file of the games of a device, with every folder that could not be
//! read (devices spec V11). The scan of the library leaves out what it
//! cannot read inside a game's folder; here a hole must be known, or what
//! is in it would be taken for a game that is gone.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{inside, list_dir, real_dir, DeviceError, NoWay};
use crate::cache::mtime_ns;
use crate::library::snapshot::ScannedRoot;
use crate::write::name_key;

/// More than this is not a card of games.
pub const MAX_ENTRIES: usize = 500_000;
/// Folders inside folders.
pub const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListedFile {
    pub size: u64,
    pub mtime_ns: i64,
}

/// What a device has where its games are. Paths from the storage, with `/`,
/// spelled as on disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub files: BTreeMap<String, ListedFile>,
    pub dirs: BTreeSet<String>,
    /// Folders not read whole.
    pub unread: Vec<String>,
    /// Links, which are not followed: what is behind one is not known.
    pub links: BTreeSet<String>,
}

impl Listing {
    /// The links inside the folder `dir`.
    pub(crate) fn links_below<'a>(&'a self, dir: &'a str) -> impl Iterator<Item = &'a String> {
        (self.links.range(format!("{dir}/")..)).take_while(move |link| is_below(link, dir))
    }
}

/// Where to look.
#[derive(Clone, Copy, Debug)]
pub struct ListScope<'a> {
    /// The folder of the games; empty for the storage itself.
    pub roms: &'a str,
    /// Only these folders of `roms`; `None` for all of it.
    pub enter: Option<&'a BTreeSet<String>>,
    /// Folders that are not of the games, from the storage.
    pub skip: &'a [String],
}

/// Lists the files of `scope` under `root`. Links are noted and never
/// followed, and nothing is opened. A folder of `scope` that is one, or is
/// behind one, is unread.
pub fn list_places(
    root: &Path,
    scope: &ListScope,
    cancel: &AtomicBool,
) -> Result<Listing, DeviceError> {
    let skip: BTreeSet<String> = scope.skip.iter().map(|s| name_key(s)).collect();
    let mut out = Listing::default();
    let mut unread = BTreeSet::new();
    let mut entries = 0;
    let mut todo = Vec::new();
    match scope.enter {
        None => todo.push((scope.roms.to_string(), 0)),
        // The folder they are in is not listed.
        Some(names) => {
            for name in names {
                let rel = join(scope.roms, name);
                if skip.contains(&name_key(&rel)) {
                    continue;
                }
                inside(root, &rel)?;
                match real_dir(root, &rel) {
                    Ok(_) => {
                        out.dirs.insert(rel.clone());
                        todo.push((rel, 1));
                    }
                    Err(NoWay::Io(e)) if e.kind() == io::ErrorKind::NotADirectory => {}
                    Err(e) => {
                        if matches!(e, NoWay::Link) {
                            out.links.insert(rel.clone());
                        }
                        unread.insert(rel);
                    }
                }
            }
        }
    }
    while let Some((dir, depth)) = todo.pop() {
        if depth > MAX_DEPTH || entries > MAX_ENTRIES {
            unread.insert(dir);
            continue;
        }
        let read = read_dir(root, &dir, cancel, &mut |name, kind, meta| {
            entries += 1;
            if entries > MAX_ENTRIES {
                return Err(io::ErrorKind::Other.into());
            }
            let rel = join(&dir, name);
            if kind.is_dir() {
                if !skip.contains(&name_key(&rel)) {
                    out.dirs.insert(rel.clone());
                    todo.push((rel, depth + 1));
                }
            } else if kind.is_file() {
                let meta = meta()?;
                out.files.insert(
                    rel,
                    ListedFile {
                        size: meta.len(),
                        mtime_ns: mtime_ns(meta.modified()?),
                    },
                );
            } else if kind.is_symlink() {
                out.links.insert(rel);
            }
            Ok(())
        })?;
        if read != Read::Whole {
            unread.insert(dir.clone());
        }
        if read == Read::Link {
            out.links.insert(dir);
        }
    }
    out.unread = unread.into_iter().collect();
    Ok(out)
}

pub(crate) fn join(dir: &str, name: &str) -> String {
    match dir {
        "" => name.to_string(),
        dir => format!("{dir}/{name}"),
    }
}

type Meta<'a> = &'a dyn Fn() -> io::Result<fs::Metadata>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Read {
    Whole,
    Partly,
    /// Not at all: a link is in the way.
    Link,
}

/// Gives every entry of `dir` to `each`.
fn read_dir(
    root: &Path,
    dir: &str,
    cancel: &AtomicBool,
    each: &mut dyn FnMut(&str, fs::FileType, Meta) -> io::Result<()>,
) -> Result<Read, DeviceError> {
    inside(root, dir)?;
    let entries = match list_dir(root, dir) {
        Ok(entries) => entries,
        Err(NoWay::Link) => return Ok(Read::Link),
        Err(_) => return Ok(Read::Partly),
    };
    let mut whole = true;
    for entry in entries {
        if cancel.load(Ordering::Relaxed) {
            return Err(DeviceError::Cancelled);
        }
        let read = entry.and_then(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("._") {
                return Ok(());
            }
            each(&name, e.file_type()?, &|| e.metadata())
        });
        whole &= read.is_ok();
    }
    Ok(match whole {
        true => Read::Whole,
        false => Read::Partly,
    })
}

/// Folders where the scan and the listing disagree: something changed in
/// between, or one of them could not read it. Empty when the scan is whole.
pub fn disagreements(listing: &Listing, scanned: &ScannedRoot) -> Vec<String> {
    let mut out = BTreeSet::new();
    for game in &scanned.games {
        let folder = listing.dirs.contains(&game.rel_path);
        let at = match folder {
            true => game.rel_path.as_str(),
            false => game.rel_path.rsplit_once('/').map_or("", |(dir, _)| dir),
        };
        // An update may be a folder: its files are below it.
        let (dirs, files): (Vec<_>, Vec<_>) =
            (game.files.iter()).partition(|f| listing.dirs.contains(&f.rel_path));
        let same = (files.iter())
            .all(|f| (listing.files.get(&f.rel_path)).is_some_and(|l| l.size == f.size));
        let known: BTreeSet<&str> = files.iter().map(|f| f.rel_path.as_str()).collect();
        let whole = !folder
            || below(listing, &game.rel_path).all(|(rel, _)| {
                known.contains(rel.as_str()) || dirs.iter().any(|d| is_below(rel, &d.rel_path))
            });
        if !same || !whole {
            out.insert(at.to_string());
        }
    }
    out.into_iter().collect()
}

/// The files of `listing` inside the folder `dir`.
pub(crate) fn below<'a>(
    listing: &'a Listing,
    dir: &'a str,
) -> impl Iterator<Item = (&'a String, &'a ListedFile)> {
    let from = match dir {
        "" => String::new(),
        dir => format!("{dir}/"),
    };
    (listing.files.range(from..)).take_while(move |(rel, _)| is_below(rel, dir))
}

pub(crate) fn is_below(rel: &str, dir: &str) -> bool {
    dir.is_empty() || (rel.strip_prefix(dir)).is_some_and(|rest| rest.starts_with('/'))
}
