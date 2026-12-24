//! The card a job began with: before each thing it writes, that the disk at
//! that path is still the same one (devices spec V46).

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use super::card_store::CardFileError;
use crate::volumes::VolumeResolver;
use crate::write::Disks;

pub struct StorageWatch<'a> {
    resolver: &'a dyn VolumeResolver,
    path: PathBuf,
    id: String,
    serial: Option<u32>,
    disks: Disks,
}

impl<'a> StorageWatch<'a> {
    /// `None`: nothing is there, or its volume cannot be told.
    pub fn of(resolver: &'a dyn VolumeResolver, path: &Path) -> Option<StorageWatch<'a>> {
        // The disk first: what is asked of it next is of that one.
        let disks = Disks::of([path]);
        let id = resolver.identity(path)?.id;
        path.is_dir().then(|| StorageWatch {
            resolver,
            path: path.to_path_buf(),
            id,
            serial: resolver.serial(path),
            disks,
        })
    }

    pub fn still_there(&self) -> bool {
        self.disks.still_there().is_ok()
            && (self.resolver.identity(&self.path)).is_some_and(|v| v.id == self.id)
            && self.resolver.serial(&self.path) == self.serial
    }

    pub(super) fn free(&self) -> Option<u64> {
        self.resolver.space(&self.path).map(|s| s.free)
    }

    /// That it may be written on, now.
    pub(super) fn may_write(&self) -> Result<(), CardFileError> {
        if !self.still_there() {
            return Err(CardFileError::Left);
        }
        match self.resolver.read_only(&self.path) {
            Some(true) => Err(CardFileError::ReadOnly),
            _ => Ok(()),
        }
    }

    /// What an error of the system means here.
    pub(super) fn told(&self, e: &Error) -> CardFileError {
        if !self.still_there() {
            return CardFileError::Left;
        }
        match e.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => CardFileError::Full,
            ErrorKind::ReadOnlyFilesystem | ErrorKind::PermissionDenied => CardFileError::ReadOnly,
            _ => CardFileError::Failed,
        }
    }
}
