//! Whether two copies are one file seen twice: a folder that is a link to
//! another, or a server that shows one under two names. Setting one aside
//! would take the only copy.
//!
//! The device and the inode settle it when both paths are on one mount. A
//! server may give each name its own, so there a file with a name nobody
//! uses is made beside the copy and looked for beside the one that stays,
//! before anything moves. When that says nothing either, nothing moves.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::volumes::volume_uuid;
use crate::write::{remove_apple_doubles, same_entry};

#[cfg(feature = "test-util")]
thread_local! {
    static BLIND: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Test hook for the calling thread: every volume is one the system cannot
/// name, and with 1 the metadata of two copies tells nothing, with 2 the
/// probe finds nothing either.
#[cfg(feature = "test-util")]
#[doc(hidden)]
pub fn set_blind(level: u8) {
    BLIND.with(|b| b.set(level));
}

fn blind() -> u8 {
    #[cfg(feature = "test-util")]
    {
        BLIND.with(std::cell::Cell::get)
    }
    #[cfg(not(feature = "test-util"))]
    0
}

/// The system gives no lasting identity for the volume of `path` (a
/// network share): two of them may be one.
pub(super) fn unnamed_volume(path: &Path) -> bool {
    blind() > 0 || volume_uuid(path).is_none_or(|v| v.starts_with("path:"))
}

/// `a` and `b` are one entry of one folder, as far as their metadata
/// tells.
pub(super) fn same_by_metadata(a: &Path, b: &Path) -> bool {
    blind() == 0 && (same_entry(a, b) || real(a).is_some_and(|x| real(b) == Some(x)))
}

fn real(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

/// A file of `a` is one of `b`: the same path once links are followed (a
/// set whose discs are in a linked folder), or a hard link to it. Setting
/// `a` aside would take it from `b`, or free nothing.
pub(super) fn share_a_file(a: &[PathBuf], b: &[PathBuf]) -> bool {
    if blind() > 0 || (a.len() < 2 && b.len() < 2) {
        return false;
    }
    let reals: HashSet<PathBuf> = b.iter().filter_map(|f| real(f)).collect();
    a.iter()
        .any(|f| real(f).is_some_and(|f| reals.contains(&f)) || b.iter().any(|g| hard_linked(f, g)))
}

/// `a` and `b` are two names of one file (a hard link): setting one aside
/// frees nothing.
#[cfg(unix)]
fn hard_linked(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    blind() == 0
        && matches!(
            (fs::symlink_metadata(a), fs::symlink_metadata(b)),
            (Ok(x), Ok(y)) if x.is_file() && x.nlink() > 1
                && (x.dev(), x.ino()) == (y.dev(), y.ino())
        )
}

#[cfg(not(unix))]
fn hard_linked(_: &Path, _: &Path) -> bool {
    false
}

/// What is known of a copy and the one that stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seen {
    /// Two copies.
    Apart,
    /// One file seen twice.
    Same,
    /// Nothing says which: it is taken for the only copy.
    Unknown,
}

/// Whether the folders of `a` and `b` are one: an empty file named `name`,
/// made in the first, is looked for in the second. Not to see it proves
/// nothing (a server's listing may be of a moment ago), so the same name
/// has to be free there too: a server makes a file of one name once.
/// Both are removed at once. Only for a run that is about to write.
pub(super) fn probe(a: &Path, b: &Path, name: &str) -> Seen {
    let (Some(here), Some(there)) = (a.parent(), b.parent()) else {
        return Seen::Unknown;
    };
    if blind() > 1 {
        return Seen::Unknown;
    }
    let (mine, other) = (here.join(name), there.join(name));
    if fs::symlink_metadata(&other).is_ok() || fs::File::create_new(&mine).is_err() {
        return Seen::Unknown;
    }
    let (seen, made) = if fs::symlink_metadata(&other).is_ok() {
        (Seen::Same, false)
    } else {
        match fs::File::create_new(&other) {
            Ok(_) => (Seen::Apart, true),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => (Seen::Same, false),
            Err(_) => (Seen::Unknown, false),
        }
    };
    let _ = fs::remove_file(&mine);
    remove_apple_doubles(&[mine]);
    if made {
        let _ = fs::remove_file(&other);
        remove_apple_doubles(&[other]);
    }
    seen
}
