//! Locations with games in them, looked at and cleaned as the app does.
#![allow(dead_code)]

#[path = "../common/mod.rs"]
mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use coverly_core::archive::Limits;
use coverly_core::cache::Cache;
use coverly_core::dedupe::archive::ArchiveEntryListing;
use coverly_core::dedupe::disc::ReaderDiscProbe;
use coverly_core::dedupe::keys::DiskBytes;
use coverly_core::dedupe::testing;
use coverly_core::dedupe::*;
use coverly_core::profiles::Profile;
use coverly_core::scan::{scan_library, LibraryScan, ScanOptions};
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
    /// Where the copies go, instead of the default folder.
    pub quarantine: Option<QuarantineChoice>,
    /// All is in location A: what is of another one is in a folder of it.
    pub one: bool,
    /// The copies the user says that stay.
    pub keep: Vec<PathBuf>,
}
/// A file that macOS writes beside each one on FAT.
pub fn is_sidecar(path: &std::path::Path) -> bool {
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
        quarantine: None,
        one: false,
        keep: Vec::new(),
    }
}
/// With the copies in one location, or each in its own.
pub fn fx_of(one: bool) -> Fx {
    let mut f = fx_new();
    f.one = one;
    f
}
impl Fx {
    pub fn at(&self, disk: &str, rel: &str) -> PathBuf {
        match rel.split_once('/') {
            Some((system, rest)) if self.one && disk != "A" => {
                self.base.join("A").join(system).join(disk).join(rest)
            }
            _ => self.base.join(disk).join(rel),
        }
    }
    /// The locations there are of `disks`.
    pub fn places<'d>(&self, disks: &[&'d str]) -> Vec<&'d str> {
        let there = |d: &&&str| !self.one || **d == "A";
        disks.iter().filter(there).copied().collect()
    }
    pub fn put(&self, disk: &str, rel: &str, b: &[u8]) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = self.at(disk, rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b).unwrap();
        testing::pin_mtime(&p, N.fetch_add(1, Ordering::Relaxed) as u64);
        p
    }
    pub fn plan_with(&self, disks: &[&str], trash: bool) -> DedupePlan {
        let so = ScanOptions {
            follow_symlinks: self.follow,
            ..Default::default()
        };
        let disks = &self.places(disks)[..];
        for disk in disks {
            fs::create_dir_all(self.base.join(disk)).unwrap();
        }
        let scans: Vec<LibraryScan> = disks
            .iter()
            .map(|d| scan_library(&self.base.join(d), &self.profile, &self.db, &so))
            .collect();
        let parts: Vec<DedupePart> = disks
            .iter()
            .zip(&scans)
            .map(|(d, scan)| DedupePart {
                root_id: format!("id-{d}"),
                label: d.to_string(),
                scan,
                profile: &self.profile,
            })
            .collect();
        let cancel = AtomicBool::new(false);
        let mut opts = DedupeOptions::from_settings(&self.settings.dedupe);
        if let Some(choice) = &self.quarantine {
            opts.quarantine = choice.clone();
        }
        opts.forced_keepers = self.keep.clone();
        if trash {
            opts.quarantine = QuarantineChoice::Trash;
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
        plan_dedupe_locations(&parts, &opts, &env).unwrap()
    }
    pub fn env<T>(&self, trash: &dyn TrashBackend, f: impl FnOnce(&DedupeApplyEnv) -> T) -> T {
        let cancel = AtomicBool::new(false);
        let data = self.base.join("data");
        f(&DedupeApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            data_dir: &data,
            trash,
            cache: &self.cache,
            progress: &|_, _| {},
            cancel: &cancel,
        })
    }
    pub fn apply_all(&self, plan: &DedupePlan) -> Vec<DedupeReport> {
        let t = FakeTrash::new(self.base.join("trash"));
        split_by_location(plan)
            .iter()
            .map(|(_, p)| {
                self.env(&t, |e| {
                    apply_dedupe(p, &DedupeDecisions::default(), e).unwrap()
                })
            })
            .collect()
    }
    /// [`Fx::apply_all`] of a plan that only takes from one location.
    pub fn apply(&self, plan: &DedupePlan) -> DedupeReport {
        let mut reports = self.apply_all(plan);
        assert_eq!(reports.len(), 1);
        reports.remove(0)
    }
}
