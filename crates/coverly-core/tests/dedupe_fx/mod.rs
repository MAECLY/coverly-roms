//! A library with games in it, looked at and cleaned as the app does. The
//! copies of place `A` are in the system folders themselves, those of any
//! other place in a folder of its own inside them.
#![allow(dead_code)]

#[path = "../common/mod.rs"]
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use coverly_core::archive::Limits;
use coverly_core::cache::Cache;
use coverly_core::dedupe::archive::ArchiveEntryListing;
use coverly_core::dedupe::disc::ReaderDiscProbe;
use coverly_core::dedupe::keys::DiskBytes;
use coverly_core::dedupe::testing;
use coverly_core::dedupe::*;
use coverly_core::profiles::Profile;
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::settings::Settings;
use coverly_core::systems::SystemDb;
use coverly_core::write::trash::{FakeTrash, TrashBackend};
use tempfile::TempDir;

pub struct Fx {
    _tmp: TempDir,
    pub base: PathBuf,
    pub cache: Cache,
    pub db: SystemDb,
    pub profile: Profile,
    pub settings: Settings,
    pub listing: ArchiveEntryListing,
    pub discs: ReaderDiscProbe,
    pub follow: bool,
}
/// A file that macOS writes beside each one on FAT.
pub fn is_sidecar(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with("._"))
}
pub fn fx_new() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    Fx {
        _tmp: tmp,
        base,
        cache: Cache::in_memory().unwrap(),
        db: SystemDb::builtin(),
        profile: {
            let mut p = common::profile("coverly-library");
            p.roms_root = String::new();
            p
        },
        settings: Settings::default(),
        listing: ArchiveEntryListing::new(Limits::default()),
        discs: ReaderDiscProbe::new(ArchiveEntryListing::new(Limits::default())),
        follow: false,
    }
}
impl Fx {
    pub fn root(&self) -> PathBuf {
        self.base.join("L")
    }
    pub fn at(&self, place: &str, rel: &str) -> PathBuf {
        match rel.split_once('/') {
            Some((system, rest)) if place != "A" => self.root().join(system).join(place).join(rest),
            _ => self.root().join(rel),
        }
    }
    pub fn put(&self, place: &str, rel: &str, b: &[u8]) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = self.at(place, rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b).unwrap();
        // FAT keeps times in steps of two seconds.
        testing::pin_mtime(&p, 2 * N.fetch_add(1, Ordering::Relaxed) as u64);
        p
    }
    pub fn plan_with(&self, trash: bool) -> DedupePlan {
        self.plan_to(trash.then_some(QuarantineChoice::Trash))
    }
    pub fn plan_to(&self, quarantine: Option<QuarantineChoice>) -> DedupePlan {
        let how = ScanOptions {
            follow_symlinks: self.follow,
            ..Default::default()
        };
        let scan = scan_library(&self.root(), &self.profile, &self.db, &how);
        let cancel = AtomicBool::new(false);
        let mut opts = DedupeOptions::from_settings(&self.settings.dedupe);
        if let Some(choice) = quarantine {
            opts.quarantine = choice;
        }
        let env = DedupeEnv {
            cache: &self.cache,
            db: &self.db,
            profile: &self.profile,
            settings: &self.settings,
            listing: &self.listing,
            discs: &self.discs,
            dats: None,
            bytes: &DiskBytes,
            progress: &|_| {},
            cancel: &cancel,
        };
        plan_dedupe(&scan, &opts, &env).unwrap()
    }
    pub fn env<T>(&self, trash: &dyn TrashBackend, f: impl FnOnce(&DedupeApplyEnv) -> T) -> T {
        let cancel = AtomicBool::new(false);
        let data = self.base.join("data");
        f(&DedupeApplyEnv {
            data_dir: &data,
            trash,
            cache: &self.cache,
            progress: &|_, _| {},
            cancel: &cancel,
        })
    }
    pub fn apply(&self, plan: &DedupePlan) -> DedupeReport {
        let t = FakeTrash::new(self.base.join("trash"));
        self.env(&t, |e| {
            apply_dedupe(plan, &DedupeDecisions::default(), e).unwrap()
        })
    }
}
