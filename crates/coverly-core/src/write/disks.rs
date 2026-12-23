//! The disks a job began with. A folder where a disk is mounted can stay
//! behind when the disk leaves, and is then a folder of the system disk:
//! that it is there says nothing. The number the system gives the volume
//! does, and where the system gives the same one to the next disk, the
//! folder kept open does: it is dead once its disk left.

#[cfg(unix)]
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
#[cfg(feature = "test-util")]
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

/// The folder `path`, kept open: on macOS a card put in another's place
/// has its volume number, and both have the same number for their folder.
#[cfg(unix)]
struct Held(Option<fs::File>);

#[cfg(unix)]
impl Held {
    fn of(path: &Path) -> Held {
        Held(fs::File::open(path).ok())
    }

    /// The folder at `path` is the one that was opened, on a disk that is
    /// still there.
    fn is(&self, path: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        let Some(open) = &self.0 else { return true };
        match (open.metadata(), fs::metadata(path)) {
            (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
            _ => false,
        }
    }
}

/// Windows gives a volume its serial number, and a folder kept open there
/// would hold back the user who asks for the disk.
#[cfg(not(unix))]
struct Held;

#[cfg(not(unix))]
impl Held {
    fn of(_: &Path) -> Held {
        Held
    }

    fn is(&self, _: &Path) -> bool {
        true
    }
}

struct Root {
    path: PathBuf,
    volume: Option<u64>,
    held: Held,
}

/// The folders a job works in and the volume each was on when it began.
pub(crate) struct Disks(Vec<Root>);

impl Disks {
    /// Of a folder that is not there yet nothing is asked later.
    pub(crate) fn of<'p>(roots: impl IntoIterator<Item = &'p Path>) -> Disks {
        let mut out: Vec<Root> = Vec::new();
        for root in roots {
            if root.is_dir() && !out.iter().any(|r| r.path == root) {
                out.push(Root {
                    path: root.to_path_buf(),
                    volume: volume_of(root),
                    held: Held::of(root),
                });
            }
        }
        Disks(out)
    }

    /// Every folder is still there, on the same volume.
    /// [`WriteError::Denied`] names the one that is not.
    pub(crate) fn still_there(&self) -> Result<(), WriteError> {
        for root in &self.0 {
            if !root.path.is_dir()
                || volume_of(&root.path) != root.volume
                || !root.held.is(&root.path)
            {
                return Err(WriteError::Denied(root.path.clone()));
            }
        }
        Ok(())
    }
}

/// The disks of the folders of a job that is about to begin, from before
/// they are identified: the writer refuses to begin once one of them left,
/// so what was identified is what is written on.
#[derive(Clone)]
pub struct HeldDisks(Arc<Disks>);

impl HeldDisks {
    pub fn of(root: &Path, source: &Path) -> HeldDisks {
        HeldDisks(Arc::new(Disks::of([root, source])))
    }

    pub(crate) fn still_there(&self) -> Result<(), WriteError> {
        self.0.still_there()
    }
}

impl PartialEq for HeldDisks {
    fn eq(&self, other: &HeldDisks) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for HeldDisks {}

impl std::fmt::Debug for HeldDisks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let paths = self.0 .0.iter().map(|r| &r.path);
        f.debug_list().entries(paths).finish()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A card put in the place of another has its volume number on macOS.
    #[test]
    fn another_folder_at_the_same_path_is_not_the_disk() {
        let tmp = tempfile::TempDir::new().unwrap();
        let card = tmp.path().join("card");
        fs::create_dir(&card).unwrap();
        let disks = Disks::of([card.as_path()]);
        assert!(disks.still_there().is_ok());
        fs::rename(&card, tmp.path().join("away")).unwrap();
        assert!(disks.still_there().is_err());
        fs::create_dir(&card).unwrap();
        assert!(disks.still_there().is_err());
    }
}
