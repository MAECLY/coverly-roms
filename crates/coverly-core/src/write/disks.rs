//! The disks a job began with. A folder where a disk is mounted can stay
//! behind when the disk leaves, and is then a folder of the system disk:
//! that it is there says nothing. The number the system gives the volume
//! does.

use std::fs;
use std::path::{Path, PathBuf};

use super::WriteError;

/// The number the system gives the volume of the folder `path`, links
/// followed; `None` when it cannot be told.
#[cfg(unix)]
fn volume_number(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).ok().map(|m| m.dev())
}

#[cfg(windows)]
fn volume_number(path: &Path) -> Option<u64> {
    super::file_id_info(path, true).map(|info| info.VolumeSerialNumber)
}

#[cfg(not(any(unix, windows)))]
fn volume_number(_: &Path) -> Option<u64> {
    None
}

/// Says the volume number of a path instead of the system.
pub type VolumeHook = fn(&Path) -> Option<u64>;

#[cfg(feature = "test-util")]
thread_local! {
    static VOLUME: std::cell::Cell<Option<VolumeHook>> = const { std::cell::Cell::new(None) };
}

/// Test hook: a path `f` answers for is on that volume, for the calling
/// thread. `None` clears it.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn set_volume_hook(f: Option<VolumeHook>) {
    VOLUME.with(|c| c.set(f));
}

fn volume_of(path: &Path) -> Option<u64> {
    #[cfg(feature = "test-util")]
    if let Some(n) = VOLUME.with(|c| c.get()).and_then(|f| f(path)) {
        return Some(n);
    }
    volume_number(path)
}

/// The folders a job works in and the volume each was on when it began.
pub(crate) struct Disks(Vec<(PathBuf, Option<u64>)>);

impl Disks {
    /// Of a folder that is not there yet nothing is asked later.
    pub(crate) fn of<'p>(roots: impl IntoIterator<Item = &'p Path>) -> Disks {
        let mut out: Vec<(PathBuf, Option<u64>)> = Vec::new();
        for root in roots {
            if root.is_dir() && !out.iter().any(|(r, _)| r == root) {
                out.push((root.to_path_buf(), volume_of(root)));
            }
        }
        Disks(out)
    }

    /// Every folder is still there, on the same volume.
    /// [`WriteError::Denied`] names the one that is not.
    pub(crate) fn still_there(&self) -> Result<(), WriteError> {
        for (root, volume) in &self.0 {
            if !root.is_dir() || volume_of(root) != *volume {
                return Err(WriteError::Denied(root.clone()));
            }
        }
        Ok(())
    }
}
