//! One program at a time copies to a storage: the app and the command line
//! do not know of each other. The system frees it when the program dies.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

use super::DeviceError;
use crate::library::is_new_id;

/// The storage is of whoever has this.
#[derive(Debug)]
pub struct StorageLease {
    _file: File,
}

impl StorageLease {
    /// `library_dir`: the folder of the library's database, which is the same
    /// for every program. [`DeviceError::Working`] when it is taken.
    pub fn take(library_dir: &Path, storage: &str) -> Result<StorageLease, DeviceError> {
        // It names a file.
        if !is_new_id(storage) {
            return Err(DeviceError::NotFound);
        }
        let dir = library_dir.join("devices");
        std::fs::create_dir_all(&dir)?;
        // It is not deleted after: who waits for that file and who makes a
        // new one would both have it.
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(format!("{storage}.lock")))?;
        match file.try_lock() {
            Ok(()) => Ok(StorageLease { _file: file }),
            Err(TryLockError::WouldBlock) => Err(DeviceError::Working),
            Err(TryLockError::Error(e)) => Err(e.into()),
        }
    }
}
