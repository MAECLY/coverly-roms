//! «Empiezo de cero»: the location's system folders as one undoable
//! structure job (library A.2 D40, review F16).

use std::fs;
use std::path::PathBuf;

use coverly_core::library::structure::{create_structure, is_empty_or_absent, StructureError};
use coverly_core::profiles::{builtin_profiles, Profile};
use coverly_core::systems::SystemDb;
use coverly_core::write::{list_jobs, undo_job, JobKind, JournalTag};
use tempfile::TempDir;

fn layout() -> Profile {
    builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap()
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn names(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn creates_location_and_system_folders() {
    let tmp = TempDir::new().unwrap();
    let loc = tmp.path().join("Documents/ROMs");
    let data = tmp.path().join("data");
    let r = create_structure(
        &loc,
        &layout(),
        &ids(&["ps4", "snes"]),
        &SystemDb::builtin(),
        &data,
        &JournalTag::default(),
    )
    .unwrap();
    assert!(loc.is_dir());
    assert_eq!(r.created.len(), 2);
    assert!(r.existing.is_empty());
    let got = names(&r.created);
    assert!(got.iter().any(|n| n.eq_ignore_ascii_case("PS4")), "{got:?}");
    // The master layout names the Super Nintendo folder `SFC`.
    assert!(got.iter().any(|n| n == "SFC"), "{got:?}");
    for p in &r.created {
        assert!(p.is_dir());
    }
    let jobs = list_jobs(&data).unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].kind, JobKind::Structure);
    assert_eq!(jobs[0].job, r.job);
}

#[test]
fn undo_removes_empty_system_folders_keeps_location() {
    let tmp = TempDir::new().unwrap();
    let loc = tmp.path().join("ROMs");
    let data = tmp.path().join("data");
    let r = create_structure(
        &loc,
        &layout(),
        &ids(&["ps4", "snes"]),
        &SystemDb::builtin(),
        &data,
        &JournalTag::default(),
    )
    .unwrap();
    let report = undo_job(&data, &r.job).unwrap();
    assert_eq!(report.dirs_removed.len(), 2);
    for p in &r.created {
        assert!(!p.exists());
    }
    assert!(loc.is_dir(), "the location folder stays");
}

#[test]
fn undo_keeps_folder_with_content() {
    let tmp = TempDir::new().unwrap();
    let loc = tmp.path().join("ROMs");
    let data = tmp.path().join("data");
    let r = create_structure(
        &loc,
        &layout(),
        &ids(&["snes"]),
        &SystemDb::builtin(),
        &data,
        &JournalTag::default(),
    )
    .unwrap();
    let snes = r.created[0].clone();
    fs::write(snes.join("Zelda (USA).sfc"), b"rom").unwrap();
    let report = undo_job(&data, &r.job).unwrap();
    assert_eq!(report.dirs_kept, std::slice::from_ref(&snes));
    assert!(snes.join("Zelda (USA).sfc").is_file());
}

#[test]
fn refuses_non_empty_location() {
    let tmp = TempDir::new().unwrap();
    let loc = tmp.path().join("ROMs");
    fs::create_dir_all(&loc).unwrap();
    fs::write(loc.join("game.sfc"), b"x").unwrap();
    let data = tmp.path().join("data");
    let err = create_structure(
        &loc,
        &layout(),
        &ids(&["snes"]),
        &SystemDb::builtin(),
        &data,
        &JournalTag::default(),
    )
    .unwrap_err();
    assert!(matches!(err, StructureError::NotEmpty(_)));
    assert_eq!(fs::read_dir(&loc).unwrap().count(), 1);
    assert!(list_jobs(&data).unwrap().is_empty());
}

#[test]
fn empty_existing_location_is_used() {
    let tmp = TempDir::new().unwrap();
    let loc = tmp.path().join("ROMs");
    fs::create_dir_all(&loc).unwrap();
    fs::write(loc.join(".DS_Store"), b"x").unwrap();
    assert!(is_empty_or_absent(&loc));
    let data = tmp.path().join("data");
    let r = create_structure(
        &loc,
        &layout(),
        &ids(&["snes"]),
        &SystemDb::builtin(),
        &data,
        &JournalTag::default(),
    )
    .unwrap();
    assert_eq!(r.created.len(), 1);
    let canon = loc.canonicalize().unwrap();
    assert!(r
        .created
        .iter()
        .all(|p| p.parent() == Some(canon.as_path())));
}

#[test]
fn unknown_system_refused_before_writing() {
    let tmp = TempDir::new().unwrap();
    let loc = tmp.path().join("ROMs");
    let data = tmp.path().join("data");
    let err = create_structure(
        &loc,
        &layout(),
        &ids(&["snes", "not-a-system"]),
        &SystemDb::builtin(),
        &data,
        &JournalTag::default(),
    )
    .unwrap_err();
    assert!(matches!(err, StructureError::UnknownSystem(id) if id == "not-a-system"));
    assert!(!loc.exists());
    assert!(list_jobs(&data).unwrap().is_empty());
}
