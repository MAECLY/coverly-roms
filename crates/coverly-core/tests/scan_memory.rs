//! A scan that remembers what the sheets and the folders said (devices spec
//! V12).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use coverly_core::profiles::{builtin_profiles, Profile};
use coverly_core::scan::{
    scan_library, scan_library_with, LibraryScan, ScanMemory, ScanOptions, ScanWarning,
};
use coverly_core::systems::SystemDb;

#[derive(Default)]
struct Notes {
    sheets: BTreeMap<PathBuf, Vec<String>>,
    folders: BTreeMap<PathBuf, bool>,
    learned: Vec<PathBuf>,
}

impl ScanMemory for Notes {
    fn sheet(&self, path: &Path) -> Option<Vec<String>> {
        self.sheets.get(path).cloned()
    }
    fn console_folder(&self, dir: &Path) -> Option<bool> {
        self.folders.get(dir).copied()
    }
    fn learned_sheet(&mut self, path: &Path, names: &[String]) {
        self.learned.push(path.to_path_buf());
        self.sheets.insert(path.to_path_buf(), names.to_vec());
    }
    fn learned_folder(&mut self, dir: &Path, is: bool) {
        self.learned.push(dir.to_path_buf());
        self.folders.insert(dir.to_path_buf(), is);
    }
}

fn put(root: &Path, rel: &str, bytes: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn card() -> tempfile::TempDir {
    let tmp = tempfile::TempDir::new().unwrap();
    let r = tmp.path();
    put(r, "outside.bin", "x");
    for d in ["1", "2"] {
        put(
            r,
            &format!("psx/G{d}.cue"),
            &format!("FILE \"G{d}.bin\" BINARY\n"),
        );
        put(r, &format!("psx/G{d}.bin"), "track");
    }
    put(r, "psx/G.m3u", "G1.cue\nG2.cue\n");
    put(r, "dreamcast/D.gdi", "1\n1 0 4 2352 d1.bin 0\n");
    put(r, "dreamcast/d1.bin", "track");
    put(r, "ps3/Folder/PS3_GAME/PARAM.SFO", "nothing");
    put(r, "ps3/Folder/PS3_GAME/USRDIR/EBOOT.BIN", "x");
    tmp
}

fn profile() -> Profile {
    let mut all = builtin_profiles().into_iter();
    Profile {
        roms_root: String::new(),
        ..all.find(|p| p.id == "batocera").unwrap()
    }
}

fn how() -> ScanOptions {
    ScanOptions {
        confine_references: true,
        ..ScanOptions::default()
    }
}

fn scan(root: &Path, notes: &mut Notes) -> LibraryScan {
    let db = SystemDb::builtin();
    scan_library_with(root, &profile(), &db, &how(), notes, &mut |_| {})
}

#[test]
fn a_scan_with_memory_opens_nothing() {
    let card = card();
    let mut notes = Notes::default();
    let first = scan(card.path(), &mut notes);
    assert!(notes.learned.len() > 4, "{:?}", notes.learned);
    notes.learned.clear();
    assert_eq!(scan(card.path(), &mut notes), first);
    assert_eq!(notes.learned, Vec::<PathBuf>::new());
    let plain = scan_library(card.path(), &profile(), &SystemDb::builtin(), &how());
    assert_eq!(plain, first);
}

#[test]
fn a_memory_that_does_not_know_is_asked_once() {
    let card = card();
    let mut notes = Notes::default();
    scan(card.path(), &mut notes);
    let mut learned = notes.learned.clone();
    learned.sort();
    learned.dedup();
    assert_eq!(learned.len(), notes.learned.len());
    assert_eq!(notes.sheets.len(), 4);
}

#[test]
fn an_invented_name_does_not_leave_the_folder() {
    let card = card();
    let mut notes = Notes::default();
    let sheet = card.path().join("psx/G1.cue");
    notes
        .sheets
        .insert(sheet.clone(), vec!["../outside.bin".into()]);
    let scan = scan(card.path(), &mut notes);
    let missing: Vec<&ScanWarning> = (scan.warnings.iter())
        .filter(|w| w.missing_reference)
        .collect();
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].path, sheet);
}
