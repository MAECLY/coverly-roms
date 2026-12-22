//! Whether two copies in two locations are one file seen twice (storage
//! spec S30): a network share mounted under two names gives two locations
//! whose games are each a duplicate of themselves, and setting one aside
//! would take the only copy.
//!
//! The device and the inode settle it when both paths are on one mount.
//! Two mounts of a share have two devices, so there the inode, the size
//! and the time are compared, and before anything moves a file with a
//! name nobody uses is made beside the copy and looked for beside the one
//! that stays.

use std::fs;
use std::path::Path;

use crate::volumes::volume_identity;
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
    blind() > 0 || volume_identity(path).is_none_or(|v| v.weak)
}

/// `a` and `b` are one entry of one folder, as far as their metadata
/// tells. `unnamed`: one of them is on an [`unnamed_volume`], where equal
/// inodes, sizes and times are one file and not a clone of the disk.
pub(super) fn same_by_metadata(a: &Path, b: &Path, unnamed: bool) -> bool {
    blind() == 0 && (same_entry(a, b) || (unnamed && same_across_mounts(a, b)))
}

#[cfg(unix)]
fn same_across_mounts(a: &Path, b: &Path) -> bool {
    use crate::write::name_key;
    use std::os::unix::fs::MetadataExt;
    let name = |p: &Path| p.file_name().map(|n| name_key(&n.to_string_lossy()));
    let inode = |p: &Path| {
        p.parent()
            .and_then(|d| fs::metadata(d).ok())
            .map(|m| m.ino())
    };
    let (Ok(x), Ok(y)) = (fs::symlink_metadata(a), fs::symlink_metadata(b)) else {
        return false;
    };
    name(a) == name(b)
        && (x.ino(), x.len(), x.mtime(), x.mtime_nsec())
            == (y.ino(), y.len(), y.mtime(), y.mtime_nsec())
        && inode(a).is_some()
        && inode(a) == inode(b)
}

/// Two names of a server are two folders for all Windows tells: only the
/// probe can say.
#[cfg(not(unix))]
fn same_across_mounts(_: &Path, _: &Path) -> bool {
    false
}

/// The folders of `a` and `b` are one: an empty file named `name`, made in
/// the first and removed at once, is seen in the second. Only for a run
/// that is about to write in the first; `false` when it cannot be made.
pub(super) fn same_by_probe(a: &Path, b: &Path, name: &str) -> bool {
    let (Some(here), Some(there)) = (a.parent(), b.parent()) else {
        return false;
    };
    if blind() > 1 {
        return false;
    }
    let probe = here.join(name);
    if fs::symlink_metadata(there.join(name)).is_ok() || fs::File::create_new(&probe).is_err() {
        return false;
    }
    let seen = fs::symlink_metadata(there.join(name)).is_ok();
    let _ = fs::remove_file(&probe);
    remove_apple_doubles(&[probe]);
    seen
}
