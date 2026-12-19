//! «Empiezo de cero» (library A.2 D40): the main location's folder and one
//! folder per system the person picks, named as the library layout names
//! them. The system folders are one journaled `structure` job, so undo
//! removes them (only while empty); the location folder itself is created
//! first and never journaled, so an undo never leaves the library pointing
//! at a folder that is gone (review F16).

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::profiles::naming::system_folder;
use crate::profiles::Profile;
use crate::systems::SystemDb;
use crate::write::{JobKind, JobMeta, JournalTag, WriteError, Writer};

/// What [`create_structure`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructureReport {
    /// The structure job, for undo.
    pub job: String,
    /// System folders created now.
    pub created: Vec<PathBuf>,
    /// System folders that were already there (left as they are).
    pub existing: Vec<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum StructureError {
    #[error("{} already has files", .0.display())]
    NotEmpty(PathBuf),
    #[error("cannot create {}", .0.display())]
    Denied(PathBuf),
    #[error("unknown system `{0}`")]
    UnknownSystem(String),
    #[error(transparent)]
    Write(#[from] WriteError),
}

/// Files a fresh folder may hold and still count as empty.
const LITTER: [&str; 3] = [".DS_Store", "Thumbs.db", "desktop.ini"];

/// Whether `path` is absent or an empty folder (OS litter ignored).
pub fn is_empty_or_absent(path: &Path) -> bool {
    match fs::read_dir(path) {
        Ok(read) => read.flatten().all(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            LITTER.iter().any(|l| name == *l) || name.starts_with("._")
        }),
        Err(e) => e.kind() == ErrorKind::NotFound,
    }
}

fn map_create(e: std::io::Error, path: &Path) -> StructureError {
    match e.kind() {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
            StructureError::Denied(path.to_path_buf())
        }
        _ => StructureError::Write(WriteError::Io(e)),
    }
}

/// Creates `location` (when absent, not journaled) and one folder per
/// system of `systems`, named by `layout`; the new system folders are a
/// `structure` journal in `data_dir` tagged `tag`. Refused before any
/// write when `location` holds files or a system id is unknown.
pub fn create_structure(
    location: &Path,
    layout: &Profile,
    systems: &[String],
    db: &SystemDb,
    data_dir: &Path,
    tag: &JournalTag,
) -> Result<StructureReport, StructureError> {
    if !is_empty_or_absent(location) {
        return Err(StructureError::NotEmpty(location.to_path_buf()));
    }
    let mut folders: Vec<String> = Vec::new();
    for id in systems {
        let system = db
            .get(id)
            .ok_or_else(|| StructureError::UnknownSystem(id.clone()))?;
        let folder = system_folder(layout, system, db, &BTreeMap::new()).folder;
        if !folders.iter().any(|f| f.eq_ignore_ascii_case(&folder)) {
            folders.push(folder);
        }
    }
    folders.sort_by_key(|f| f.to_lowercase());
    fs::create_dir_all(location).map_err(|e| map_create(e, location))?;
    let location = fs::canonicalize(location).map_err(|e| map_create(e, location))?;
    let (mut created, mut existing) = (Vec::new(), Vec::new());
    for f in &folders {
        let p = location.join(f);
        if p.is_dir() {
            existing.push(p);
        } else {
            created.push(p);
        }
    }
    let writer = Writer::begin_with(
        &location,
        data_dir,
        JobMeta {
            kind: JobKind::Structure,
            created_roots: created.clone(),
            tag: tag.clone(),
            ..JobMeta::default()
        },
    )?;
    for p in &created {
        if let Err(e) = fs::create_dir(p) {
            if e.kind() != ErrorKind::AlreadyExists {
                // The journal names every folder: undo removes the ones
                // made so far.
                let job = writer.finish()?;
                let _ = crate::write::undo_job(data_dir, &job);
                return Err(map_create(e, p));
            }
        }
    }
    let job = writer.finish()?;
    Ok(StructureReport {
        job,
        created,
        existing,
    })
}
