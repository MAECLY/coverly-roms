//! One duplicates plan over every connected location (storage spec S30):
//! copies on two disks are one group, each leaves through its own
//! location's quarantine and its own journal.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use coverly_core::archive::Limits;
use coverly_core::cache::Cache;
use coverly_core::dedupe::archive::ArchiveEntryListing;
use coverly_core::dedupe::testing::{self, CountingBytes, FakeDiscProbe};
use coverly_core::dedupe::{
    apply_dedupe, plan_dedupe, plan_dedupe_locations, regroup, resume_dedupe, set_keeper,
    skip_group, split_by_location, with_decisions, DedupeApplyEnv, DedupeDecisions, DedupeEnv,
    DedupeError, DedupeItemStatus, DedupeOptions, DedupePart, DedupePlan, DedupeReport, DedupeSkip,
    KeepReason, QuarantineChoice,
};
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::profiles::Profile;
use coverly_core::scan::{scan_library, LibraryScan, ScanOptions};
use coverly_core::settings::Settings;
use coverly_core::systems::SystemDb;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::undo_job_with;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    cache: Cache,
    db: SystemDb,
    profile: Profile,
    settings: Settings,
    listing: ArchiveEntryListing,
    discs: FakeDiscProbe,
    bytes: CountingBytes,
}

fn fx_new() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    Fx {
        _tmp: tmp,
        base,
        cache: Cache::in_memory().unwrap(),
        db: SystemDb::builtin(),
        profile: common::profile("anbernic-stock"),
        settings: Settings::default(),
        listing: ArchiveEntryListing::new(Limits::default()),
        discs: FakeDiscProbe::new(),
        bytes: CountingBytes::new(),
    }
}

impl Fx {
    fn root(&self, disk: &str) -> PathBuf {
        self.base.join(disk)
    }

    fn put(&self, disk: &str, rel: &str, bytes: &[u8]) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = self.root(disk).join("ROMS").join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, bytes).unwrap();
        testing::pin_mtime(&p, NEXT.fetch_add(1, Ordering::Relaxed) as u64);
        p
    }

    fn scan(&self, disk: &str) -> LibraryScan {
        scan_library(
            &self.root(disk),
            &self.profile,
            &self.db,
            &ScanOptions::default(),
        )
    }

    fn opts(&self) -> DedupeOptions {
        DedupeOptions::from_settings(&self.settings.dedupe)
    }

    fn env<'a>(&'a self, cancel: &'a AtomicBool) -> DedupeEnv<'a> {
        DedupeEnv {
            cache: &self.cache,
            db: &self.db,
            profile: &self.profile,
            settings: &self.settings,
            listing: &self.listing,
            discs: &self.discs,
            dats: None,
            bytes: &self.bytes,
            progress: &|_| {},
            cancel,
        }
    }

    fn plan_opts(&self, disks: &[&str], opts: &DedupeOptions) -> DedupePlan {
        let scans: Vec<LibraryScan> = disks.iter().map(|d| self.scan(d)).collect();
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
        plan_dedupe_locations(&parts, opts, &self.env(&cancel)).unwrap()
    }

    fn plan(&self, disks: &[&str]) -> DedupePlan {
        self.plan_opts(disks, &self.opts())
    }

    fn trash(&self) -> FakeTrash {
        FakeTrash::new(self.base.join("trash"))
    }

    fn with_apply<T>(&self, f: impl FnOnce(&DedupeApplyEnv) -> T) -> T {
        let (cancel, trash) = (AtomicBool::new(false), self.trash());
        let data = self.base.join("data");
        f(&DedupeApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            data_dir: &data,
            trash: &trash,
            cache: &self.cache,
            progress: &|_, _| {},
            cancel: &cancel,
        })
    }

    fn apply(&self, plan: &DedupePlan) -> DedupeReport {
        self.with_apply(|e| apply_dedupe(plan, &DedupeDecisions::default(), e).unwrap())
    }
}

fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            if e.path().is_dir() {
                todo.push(e.path());
            } else {
                out.insert(e.path(), fs::read(e.path()).unwrap());
            }
        }
    }
    out
}

/// The same game on both disks, `A` first, and one more on each.
fn two_disks() -> Fx {
    let f = fx_new();
    f.put("A", "GBA/Wario.gba", &fx::gba_tagged(1));
    f.put("B", "GBA/Wario.gba", &fx::gba_tagged(1));
    f.put("B", "GBA/Wario.sav", b"");
    f.put("A", "GBA/Only A.gba", &fx::gba_tagged(2));
    f.put("B", "GBA/Only B.gba", &fx::gba_tagged(3));
    f
}

fn stays(p: &DedupePlan, g: usize) -> PathBuf {
    p.groups[g].members[p.groups[g].keeper].unit.primary.clone()
}

#[test]
fn copies_on_two_disks_are_one_group() {
    let f = two_disks();
    let p = f.plan(&["A", "B"]);
    assert_eq!(p.groups.len(), 1, "{:?}", p.groups);
    assert_eq!(p.groups[0].members.len(), 2);
    assert_eq!((p.totals.extras, p.totals.groups), (1, 1));
    let ids: Vec<&str> = p.locations.iter().map(|l| l.root_id.as_str()).collect();
    assert_eq!(ids, ["id-A", "id-B"]);
    assert_eq!(p.locations[1].root, f.root("B"));
    assert_eq!(p.locations[1].label, "B");
}

#[test]
fn tie_keeps_the_main_location() {
    let f = fx_new();
    // The oldest copy is on the second disk: alone, it would stay.
    f.put("B", "GBA/Wario.gba", &fx::gba_tagged(1));
    f.put("A", "GBA/Wario.gba", &fx::gba_tagged(1));
    let p = f.plan(&["A", "B"]);
    assert_eq!(stays(&p, 0), f.root("A").join("ROMS/GBA/Wario.gba"));
    assert_eq!(p.groups[0].reason, KeepReason::Tie);
    let p = f.plan(&["B", "A"]);
    assert_eq!(stays(&p, 0), f.root("B").join("ROMS/GBA/Wario.gba"));
    // The rules still come first: a real save keeps its copy.
    f.put("B", "GBA/Wario.sav", &[7; 512]);
    let p = f.plan(&["A", "B"]);
    assert_eq!(stays(&p, 0), f.root("B").join("ROMS/GBA/Wario.gba"));
}

#[test]
fn each_copy_goes_to_its_own_quarantine() {
    let f = two_disks();
    f.put("A", "GBA/Only B (copy).gba", &fx::gba_tagged(3));
    f.put("B", "GBA/Only B.srm", &[9; 512]);
    let p = f.plan(&["A", "B"]);
    let mut dests: Vec<PathBuf> = p
        .groups
        .iter()
        .flat_map(|g| g.members.iter().filter_map(|m| m.dest.clone()))
        .collect();
    dests.sort();
    assert_eq!(
        dests,
        [
            f.root("A").join("_Duplicados/GBA/Only B (copy).gba"),
            f.root("B").join("_Duplicados/GBA/Wario.gba"),
        ]
    );
    let split = split_by_location(&p);
    assert_eq!(split.len(), 2);
    assert_eq!(split[0].0, "id-A");
    assert_eq!(split[0].1.quarantine, f.root("A").join("_Duplicados"));
    assert_eq!(split[1].1.roms_dir, f.root("B").join("ROMS"));
}

#[test]
fn split_plans_apply_and_undo_one_by_one() {
    for trash in [false, true] {
        let f = two_disks();
        f.put("A", "GBA/Only B (copy).gba", &fx::gba_tagged(3));
        f.put("B", "GBA/Only B.srm", &[9; 512]);
        let (a, b) = (tree(&f.root("A")), tree(&f.root("B")));
        let mut opts = f.opts();
        if trash {
            opts.quarantine = QuarantineChoice::Trash;
        }
        let p = f.plan_opts(&["A", "B"], &opts);
        let reports: Vec<DedupeReport> = split_by_location(&p)
            .iter()
            .map(|(_, part)| f.apply(part))
            .collect();
        for r in &reports {
            assert_eq!(r.outcomes.len(), 1, "{r:?}");
            assert!(matches!(
                r.outcomes[0].status,
                DedupeItemStatus::Quarantined { .. } | DedupeItemStatus::Trashed { .. }
            ));
        }
        assert!(!f.root("B").join("ROMS/GBA/Wario.gba").exists());
        assert!(!f.root("B").join("ROMS/GBA/Wario.sav").exists(), "follows");
        assert!(f.root("A").join("ROMS/GBA/Wario.gba").exists());
        assert!(f.root("B").join("ROMS/GBA/Only B.gba").exists());
        // Member ids are the whole plan's: the screen finds its rows.
        let o = &reports[1].outcomes[0];
        let g = p.groups.iter().find(|g| g.id == o.group).unwrap();
        assert!(g.members[o.member].unit.primary.starts_with(f.root("B")));
        for r in &reports {
            undo_job_with(&f.base.join("data"), r.job.as_ref().unwrap(), &f.trash()).unwrap();
        }
        assert_eq!((tree(&f.root("A")), tree(&f.root("B"))), (a, b));
    }
}

#[test]
fn a_whole_plan_is_never_applied_at_once() {
    let f = two_disks();
    let p = f.plan(&["A", "B"]);
    let before = tree(&f.base);
    let err = f
        .with_apply(|e| apply_dedupe(&p, &DedupeDecisions::default(), e))
        .unwrap_err();
    assert!(err.to_string().contains("location"), "{err}");
    assert_eq!(tree(&f.base), before);
}

#[test]
fn keeper_gone_or_changed_skips_the_copy() {
    for change in [true, false] {
        let f = two_disks();
        let p = f.plan(&["A", "B"]);
        let keeper = f.root("A").join("ROMS/GBA/Wario.gba");
        if change {
            fs::write(&keeper, b"other").unwrap();
        } else {
            fs::rename(f.root("A"), f.base.join("away")).unwrap();
        }
        let r = f.apply(&split_by_location(&p)[0].1);
        assert_eq!(
            r.outcomes[0].status,
            DedupeItemStatus::Skipped {
                reason: DedupeSkip::KeeperChanged
            }
        );
        assert!(f.root("B").join("ROMS/GBA/Wario.gba").exists());
    }
}

#[test]
fn a_paused_part_resumes_on_its_own() {
    let f = two_disks();
    let p = f.plan(&["A", "B"]);
    let part = &split_by_location(&p)[0].1;
    let r = f.apply(part);
    let job = r.job.unwrap();
    // Already whole: a resume reads its saved plan and changes nothing.
    let before = tree(&f.root("B"));
    let again = f.with_apply(|e| resume_dedupe(&job, e).unwrap());
    assert_eq!(again.outcomes.len(), 1, "{again:?}");
    assert_eq!(tree(&f.root("B")), before);
}

#[test]
fn regroup_and_picks_work_across_locations() {
    let f = two_disks();
    let mut p = f.plan(&["A", "B"]);
    let g = p.groups[0].id;
    let other = 1 - p.groups[0].keeper;
    set_keeper(&mut p, g, other, &f.cache).unwrap();
    assert_eq!(stays(&p, 0), f.root("B").join("ROMS/GBA/Wario.gba"));
    let split = split_by_location(&p);
    assert_eq!(split.len(), 1);
    assert_eq!(split[0].0, "id-A", "now the copy on A leaves");
    // The pick is remembered, for this copy and not for its twin.
    let again = f.plan(&["A", "B"]);
    assert_eq!(stays(&again, 0), f.root("B").join("ROMS/GBA/Wario.gba"));
    skip_group(&mut p, g, true);
    assert!(split_by_location(&p).is_empty());
    skip_group(&mut p, g, false);
    assert_eq!(split_by_location(&p).len(), 1);
    let mut trash = f.opts();
    trash.quarantine = QuarantineChoice::Trash;
    let r = regroup(&p, &trash).unwrap();
    assert!(r.trash && r.groups[0].members.iter().all(|m| m.dest.is_none()));
    assert_eq!(split_by_location(&r).len(), 1);
    assert_eq!(r.locations.len(), 2);
    // Decisions from the screen, before the split.
    let d = DedupeDecisions {
        skipped_groups: vec![g],
        ..DedupeDecisions::default()
    };
    let decided = with_decisions(&p, &d, &f.cache).unwrap();
    assert!(split_by_location(&decided).is_empty());
}

#[test]
fn a_shared_stem_on_the_other_disk_keeps_nothing_back() {
    // The keeper on A has a cover and a save beside it under the very same
    // relative paths: B's own ones still leave with B's copy.
    let f = two_disks();
    f.put("A", "GBA/Wario.sav", b"");
    f.put("A", "GBA/Imgs/Wario.png", b"png");
    f.put("B", "GBA/Imgs/Wario.png", b"png");
    let p = f.plan(&["A", "B"]);
    let extra = p.groups[0]
        .members
        .iter()
        .find(|m| m.id != p.groups[0].keeper)
        .unwrap();
    let mut from: Vec<&PathBuf> = extra.travels.iter().map(|t| &t.from).collect();
    from.sort();
    assert_eq!(
        from,
        [
            &f.root("B").join("ROMS/GBA/Imgs/Wario.png"),
            &f.root("B").join("ROMS/GBA/Wario.sav"),
        ]
    );
    assert!(extra.stays.is_empty());
    assert!(extra.art_leaves.is_empty(), "the keeper has its cover");
}

#[test]
fn one_part_equals_plan_dedupe() {
    let f = two_disks();
    f.put("A", "GBA/Wario (2).gba", &fx::gba_tagged(1));
    f.put("A", "GBA/Imgs/Wario (2).png", b"png");
    let cancel = AtomicBool::new(false);
    let single = plan_dedupe(&f.scan("A"), &f.opts(), &f.env(&cancel)).unwrap();
    let part = f.plan(&["A"]);
    let mut json = serde_json::to_value(&part).unwrap();
    assert_eq!(json["locations"].as_array().unwrap().len(), 1);
    json.as_object_mut().unwrap().remove("locations");
    assert_eq!(json, serde_json::to_value(&single).unwrap());
    assert!(single.locations.is_empty());
    assert!(matches!(
        plan_dedupe_locations(&[], &f.opts(), &f.env(&cancel)),
        Err(DedupeError::NoState)
    ));
}

#[test]
fn a_quarantine_inside_another_location_is_refused() {
    let f = two_disks();
    let mut opts = f.opts();
    opts.quarantine = QuarantineChoice::Folder {
        path: f.root("B").join("ROMS/GBA/x"),
    };
    let scans = [f.scan("A"), f.scan("B")];
    let parts: Vec<DedupePart> = scans
        .iter()
        .map(|scan| DedupePart {
            root_id: "x".into(),
            label: "x".into(),
            scan,
            profile: &f.profile,
        })
        .collect();
    let cancel = AtomicBool::new(false);
    assert!(matches!(
        plan_dedupe_locations(&parts, &opts, &f.env(&cancel)),
        Err(DedupeError::QuarantineInSystemFolder(_))
    ));
}

/// One disk connected under two names (storage spec S30): each game is a
/// duplicate of itself, and there is one copy.
#[cfg(unix)]
mod seen_twice {
    use super::*;
    use coverly_core::dedupe::{set_blind, GroupAction, ReportWhy};

    /// Disk `A`, and `B` which is `A` under another name.
    fn one_disk_twice() -> Fx {
        let f = fx_new();
        f.put("A", "GBA/Wario.gba", &fx::gba());
        f.put("A", "SNES/Aurora.sfc", b"aurora");
        std::os::unix::fs::symlink(f.root("A"), f.root("B")).unwrap();
        f
    }

    #[test]
    fn is_only_reported() {
        let f = one_disk_twice();
        let p = f.plan(&["A", "B"]);
        assert!(!p.groups.is_empty());
        for g in &p.groups {
            assert_eq!(
                g.action,
                GroupAction::ReportOnly {
                    why: ReportWhy::SameFile
                }
            );
        }
        assert!(split_by_location(&p).is_empty());
    }

    /// The plan could not tell (two mounts of a share): what is made beside
    /// one copy shows beside the other.
    #[test]
    fn is_told_by_the_probe() {
        for trash in [false, true] {
            let f = one_disk_twice();
            let mut opts = f.opts();
            if trash {
                opts.quarantine = QuarantineChoice::Trash;
            }
            set_blind(1);
            let p = f.plan_opts(&["A", "B"], &opts);
            let parts = split_by_location(&p);
            assert_eq!(parts.len(), 1);
            let before = tree(&f.root("A"));
            let r = f.apply(&parts[0].1);
            set_blind(0);
            assert!(!r.outcomes.is_empty());
            for o in &r.outcomes {
                assert_eq!(
                    o.status,
                    DedupeItemStatus::Skipped {
                        reason: DedupeSkip::SameFile
                    }
                );
            }
            assert_eq!(tree(&f.root("A")), before);
        }
    }

    /// Nothing tells the two apart, so nothing leaves: not even to the
    /// Trash, which an undo may not empty back.
    #[test]
    fn nothing_leaves_when_they_cannot_be_told_apart() {
        for trash in [false, true] {
            let f = one_disk_twice();
            let mut opts = f.opts();
            if trash {
                opts.quarantine = QuarantineChoice::Trash;
            }
            set_blind(2);
            let p = f.plan_opts(&["A", "B"], &opts);
            let parts = split_by_location(&p);
            let before = tree(&f.root("A"));
            let r = f.apply(&parts[0].1);
            set_blind(0);
            assert!(!r.outcomes.is_empty());
            for o in &r.outcomes {
                assert_eq!(
                    o.status,
                    DedupeItemStatus::Skipped {
                        reason: DedupeSkip::MayBeSameFile
                    }
                );
            }
            assert_eq!(r.job, None);
            assert_eq!(tree(&f.root("A")), before);
        }
    }

    /// The folder of the copy that stays takes no file, and the one made
    /// beside the other copy is not there: that is not yet two folders.
    #[test]
    fn a_folder_that_takes_no_file_cannot_be_told_apart() {
        use std::os::unix::fs::PermissionsExt;
        let f = two_disks();
        set_blind(1);
        let p = f.plan(&["A", "B"]);
        let (_, part) = &split_by_location(&p)[0];
        let kept = stays(part, 0).parent().unwrap().to_path_buf();
        let mode = |m| fs::set_permissions(&kept, fs::Permissions::from_mode(m)).unwrap();
        mode(0o555);
        let r = f.apply(part);
        mode(0o755);
        set_blind(0);
        assert_eq!(
            r.outcomes[0].status,
            DedupeItemStatus::Skipped {
                reason: DedupeSkip::MayBeSameFile
            }
        );
    }

    /// Two locations, each with its own folders, and one system folder of
    /// the second is a link to the first's.
    #[test]
    fn a_linked_system_folder_is_only_reported() {
        let f = fx_new();
        f.put("A", "GBA/Wario.gba", &fx::gba());
        f.put("B", "SNES/Aurora.sfc", b"aurora");
        std::os::unix::fs::symlink(f.root("A").join("ROMS/GBA"), f.root("B").join("ROMS/GBA"))
            .unwrap();
        for trash in [false, true] {
            let mut opts = f.opts();
            if trash {
                opts.quarantine = QuarantineChoice::Trash;
            }
            for order in [["A", "B"], ["B", "A"]] {
                let p = plan_following(&f, &order, &opts);
                assert_eq!(p.groups.len(), 1);
                assert_eq!(
                    p.groups[0].action,
                    GroupAction::ReportOnly {
                        why: ReportWhy::SameFile
                    }
                );
                assert_eq!(p.totals.extras, 0);
            }
        }
    }

    /// The same inside one location: two folders of a system, one a link.
    #[test]
    fn a_linked_system_folder_of_one_location_is_no_copy() {
        let f = fx_new();
        f.put("A", "GBA/Wario.gba", &fx::gba());
        let roms = f.root("A").join("ROMS");
        std::os::unix::fs::symlink(roms.join("GBA"), roms.join("Game Boy Advance")).unwrap();
        let p = plan_following(&f, &["A"], &f.opts());
        assert_eq!(p.totals.extras, 0, "{:?}", p.groups);
    }

    fn plan_following(f: &Fx, disks: &[&str], opts: &DedupeOptions) -> DedupePlan {
        let how = ScanOptions {
            follow_symlinks: true,
            ..ScanOptions::default()
        };
        let scans: Vec<LibraryScan> = disks
            .iter()
            .map(|d| scan_library(&f.root(d), &f.profile, &f.db, &how))
            .collect();
        let parts: Vec<DedupePart> = disks
            .iter()
            .zip(&scans)
            .map(|(d, scan)| DedupePart {
                root_id: format!("id-{d}"),
                label: d.to_string(),
                scan,
                profile: &f.profile,
            })
            .collect();
        let cancel = AtomicBool::new(false);
        plan_dedupe_locations(&parts, opts, &f.env(&cancel)).unwrap()
    }

    /// One file with a name in each location takes its space once: setting
    /// a name aside frees nothing.
    #[test]
    fn a_hard_link_in_the_other_location_is_no_copy() {
        let f = fx_new();
        let a = f.put("A", "GBA/Wario.gba", &fx::gba());
        f.put("B", "SNES/Aurora.sfc", b"aurora");
        fs::create_dir_all(f.root("B").join("ROMS/GBA")).unwrap();
        fs::hard_link(&a, f.root("B").join("ROMS/GBA/Wario.gba")).unwrap();
        let p = f.plan(&["A", "B"]);
        assert!(p.groups.is_empty(), "{:?}", p.groups);
        assert_eq!((p.totals.extras, p.totals.bytes), (0, 0));
        // A real copy in a third one still is.
        f.put("C", "GBA/Wario.gba", &fx::gba());
        let p = f.plan(&["A", "B", "C"]);
        assert_eq!(p.groups[0].members.len(), 2);
        assert_eq!(p.totals.extras, 1);
    }

    /// The copy became another name of the one that stays after the plan.
    #[test]
    fn a_hard_link_made_since_the_plan_stays() {
        let f = two_disks();
        for disk in ["A", "B"] {
            testing::pin_mtime(&f.root(disk).join("ROMS/GBA/Wario.gba"), 500);
        }
        let p = f.plan(&["A", "B"]);
        let (_, part) = &split_by_location(&p)[0];
        let g = &part.groups[0];
        let extra = &g.members[1 - g.keeper].unit.primary;
        fs::remove_file(extra).unwrap();
        fs::hard_link(stays(part, 0), extra).unwrap();
        let r = f.apply(part);
        assert_eq!(
            r.outcomes[0].status,
            DedupeItemStatus::Skipped {
                reason: DedupeSkip::SameFile
            }
        );
        assert!(extra.is_file());
    }

    /// Two disks with a copy each stay two copies.
    #[test]
    fn two_disks_are_two_copies() {
        for blind in [0, 1] {
            let f = two_disks();
            set_blind(blind);
            let p = f.plan(&["A", "B"]);
            let r = f.apply(&split_by_location(&p)[0].1);
            set_blind(0);
            assert!(r
                .outcomes
                .iter()
                .all(|o| matches!(o.status, DedupeItemStatus::Quarantined { .. })));
        }
    }
}

/// Links between folders and games, in one location or across two: what
/// looks like two copies may be one, and what a copy takes with it may be
/// what the other one uses.
#[cfg(unix)]
mod links {
    use super::*;
    use std::collections::BTreeSet;
    use std::os::unix::fs::symlink;

    const CUE: &[u8] = b"FILE \"Final.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
    const M3U: &[u8] = b"discs/Final.cue\n";

    fn at(f: &Fx, p: &str) -> PathBuf {
        let p = f.base.join(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        p
    }

    fn ln(f: &Fx, to: &str, link: &str) {
        symlink(f.base.join(to), at(f, link)).unwrap();
    }

    fn hard(f: &Fx, to: &str, link: &str) {
        fs::hard_link(f.base.join(to), at(f, link)).unwrap();
    }

    fn plan(f: &Fx, disks: &[&str], trash: bool, follow_symlinks: bool) -> DedupePlan {
        let how = ScanOptions {
            follow_symlinks,
            ..ScanOptions::default()
        };
        let scans: Vec<LibraryScan> = disks
            .iter()
            .map(|d| scan_library(&f.root(d), &f.profile, &f.db, &how))
            .collect();
        let parts: Vec<DedupePart> = disks
            .iter()
            .zip(&scans)
            .map(|(d, scan)| DedupePart {
                root_id: format!("id-{d}"),
                label: d.to_string(),
                scan,
                profile: &f.profile,
            })
            .collect();
        let mut opts = f.opts();
        if trash {
            opts.quarantine = QuarantineChoice::Trash;
        }
        plan_dedupe_locations(&parts, &opts, &f.env(&AtomicBool::new(false))).unwrap()
    }

    /// The real files, and what every path of the ROMs folders reads as.
    type Look = (BTreeMap<PathBuf, Vec<u8>>, BTreeSet<Vec<u8>>);

    fn look(f: &Fx) -> Look {
        let mut files = BTreeMap::new();
        let mut todo: Vec<PathBuf> = ["A", "B", "E", "F"].map(|d| f.root(d)).into();
        while let Some(dir) = todo.pop() {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                match e.file_type().unwrap() {
                    t if t.is_dir() => todo.push(e.path()),
                    t if t.is_file() => {
                        files.insert(e.path(), fs::read(e.path()).unwrap());
                    }
                    _ => {}
                }
            }
        }
        let mut read = BTreeSet::new();
        let mut todo: Vec<PathBuf> = ["A", "B"].map(|d| f.root(d).join("ROMS")).into();
        while let Some(dir) = todo.pop() {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                if e.file_name() == "_Duplicados" {
                    continue;
                }
                if e.path().is_dir() {
                    todo.push(e.path());
                } else {
                    read.extend(fs::read(e.path()));
                }
            }
        }
        (files, read)
    }

    /// Whatever is linked to whatever, everything that could be read
    /// still can after the job, and its undo puts every file back.
    fn nothing_is_lost(name: &str, setup: impl Fn(&Fx)) -> usize {
        let mut acted = 0;
        for follow in [true, false] {
            for trash in [false, true] {
                for order in [["A", "B"], ["B", "A"]] {
                    let what = format!("{name}: follow {follow}, trash {trash}, {order:?}");
                    let f = fx_new();
                    for d in ["A", "B"] {
                        fs::create_dir_all(f.root(d)).unwrap();
                    }
                    setup(&f);
                    let before = look(&f);
                    let plan = plan(&f, &order, trash, follow);
                    let mut jobs = Vec::new();
                    for (_, part) in split_by_location(&plan) {
                        let report = f.apply(&part);
                        acted += report.outcomes.iter().filter(|o| aside(&o.status)).count();
                        jobs.extend(report.job);
                    }
                    let lost: Vec<_> = before.1.difference(&look(&f).1).cloned().collect();
                    assert!(lost.is_empty(), "{what}: {} gone", lost.len());
                    for job in jobs.iter().rev() {
                        undo_job_with(&f.base.join("data"), job, &f.trash()).unwrap();
                    }
                    assert!(before == look(&f), "{what}: not undone");
                }
            }
        }
        acted
    }

    fn aside(s: &DedupeItemStatus) -> bool {
        matches!(
            s,
            DedupeItemStatus::Quarantined { .. } | DedupeItemStatus::Trashed { .. }
        )
    }

    #[test]
    fn a_game_seen_through_a_link_is_not_a_copy() {
        for (link, at) in [
            ("A/ROMS/GBA/Wario", "A/ROMS/GBA/Wario Land"),
            ("A/ROMS/GBA/Wario", "B/ROMS/GBA/Wario"),
            ("A/ROMS/GBA/Wario", "B/ROMS/GBA/Wario Land"),
            ("A/ROMS/GBA", "B/ROMS/GBA/more"),
            ("A/ROMS/GBA", "B/ROMS/Game Boy Advance"),
            ("A/ROMS/GBA", "A/ROMS/Game Boy Advance"),
            ("A", "B/ROMS/GBA/all"),
        ] {
            let acted = nothing_is_lost(at, |f| {
                f.put("A", "GBA/Wario/Wario.gba", &fx::gba());
                f.put("B", "GBA/x.gba", &fx::gba_tagged(9));
                if !at.starts_with("B/ROMS/GBA") {
                    fs::create_dir_all(f.base.join("B/ROMS")).unwrap();
                }
                ln(f, link, at);
            });
            assert_eq!(acted, 0, "{at}");
        }
    }

    /// A server that follows a link itself shows two folders and no link.
    #[test]
    fn a_game_a_server_shows_twice_in_one_location_stays() {
        for level in [1, 2] {
            coverly_core::dedupe::set_blind(level);
            let acted = nothing_is_lost("server", |f| {
                f.put("A", "GBA/Wario/Wario.gba", &fx::gba());
                ln(f, "A/ROMS/GBA/Wario", "A/ROMS/GBA/Wario Land");
            });
            coverly_core::dedupe::set_blind(0);
            assert_eq!(acted, 0, "{level}");
        }
    }

    #[test]
    fn a_set_with_discs_behind_a_link_keeps_them() {
        nothing_is_lost("discs", |f| {
            for d in ["A", "B"] {
                f.put(d, "PS1/Final.m3u", M3U);
            }
            f.put("B", "PS1/discs/Final.cue", CUE);
            f.put("B", "PS1/discs/Final.bin", &[7; 4704]);
            ln(f, "B/ROMS/PS1/discs", "A/ROMS/PS1/discs");
        });
    }

    #[test]
    fn a_save_or_a_cover_two_copies_share_through_a_link_stays() {
        for (dir, file, bytes) in [
            ("GBA", "Wario.sav", &[7u8; 512][..]),
            ("GBA/Imgs", "Wario.png", b"png-only"),
        ] {
            for (real, link) in [("A", "B"), ("B", "A")] {
                let name = format!("{file} of {real}, a link to the file");
                nothing_is_lost(&name, |f| {
                    for d in ["A", "B"] {
                        f.put(d, "GBA/Wario.gba", &fx::gba());
                    }
                    f.put(real, &format!("{dir}/{file}"), bytes);
                    let of = |d: &str| format!("{d}/ROMS/{dir}/{file}");
                    ln(f, &of(real), &of(link));
                });
            }
        }
        for (real, link) in [("A", "B"), ("B", "A")] {
            nothing_is_lost("a link to the folder of the covers", |f| {
                for d in ["A", "B"] {
                    f.put(d, "GBA/Wario.gba", &fx::gba());
                }
                f.put(real, "GBA/Imgs/Wario.png", b"png-only");
                ln(
                    f,
                    &format!("{real}/ROMS/GBA/Imgs"),
                    &format!("{link}/ROMS/GBA/Imgs"),
                );
            });
        }
    }

    #[test]
    fn a_disc_hard_linked_with_the_one_that_stays_frees_nothing() {
        let f = fx_new();
        f.put("A", "PS1/Final.cue", CUE);
        f.put("A", "PS1/Final.bin", &[7; 47040]);
        f.put("B", "PS1/Final.cue", CUE);
        hard(&f, "A/ROMS/PS1/Final.bin", "B/ROMS/PS1/Final.bin");
        let plan = plan(&f, &["A", "B"], false, false);
        assert_eq!(plan.totals.bytes, 0, "{:?}", plan.totals);
        assert!(split_by_location(&plan).is_empty());
    }

    #[test]
    fn two_real_copies_are_still_set_aside() {
        let mut acted = nothing_is_lost("two disks", |f| {
            for d in ["A", "B"] {
                f.put(d, "GBA/Wario.gba", &fx::gba());
                f.put(d, "PS1/Final.cue", CUE);
                f.put(d, "PS1/Final.bin", &[7; 4704]);
            }
        });
        assert_eq!(acted, 16);
        // One of them behind a link to a folder of another disk.
        acted = nothing_is_lost("behind a link", |f| {
            f.put("A", "GBA/Wario.gba", &fx::gba());
            f.put("E", "GBA/Wario.gba", &fx::gba());
            f.put("B", "GB/x.gb", &fx::gb(0));
            ln(f, "E/ROMS/GBA", "B/ROMS/GBA");
        });
        assert!(acted > 0);
    }
}
