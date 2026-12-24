//! Undo of duplicates jobs (duplicates spec §8, plan Task 24): the
//! organise undo path, per op, puts set-aside copies, their saves, art and
//! game-list entries back, from the quarantine or from the Trash.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use coverly_core::archive::Limits;
use coverly_core::cache::Cache;
use coverly_core::dedupe::archive::ArchiveEntryListing;
use coverly_core::dedupe::testing::{pin_mtime, CountingBytes, FakeDiscProbe};
use coverly_core::dedupe::{
    apply_dedupe, plan_dedupe, resume_dedupe, DedupeApplyEnv, DedupeDecisions, DedupeEnv,
    DedupeItemStatus, DedupeOptions, DedupePlan, DedupeReport, QuarantineChoice,
};
use coverly_core::profiles::{builtin_profiles, Profile};
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::settings::Settings;
use coverly_core::systems::SystemDb;
use coverly_core::write::trash::{FakeTrash, TrashBackend, TrashError};
use coverly_core::write::{
    later_jobs, list_jobs, set_copy_fault, undo_job_with, undo_jobs_in_order_with, CopyStage,
    Fingerprint, OverwritePolicy, WriteError, Writer,
};
use tempfile::TempDir;

/// Synthetic ROM bytes: binary, distinct per `seed`.
fn rom(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| if i % 3 == 0 { 0 } else { (i as u8) ^ seed })
        .collect()
}

/// A library in a temp folder, its cache, its data folder and its Trash.
struct Card {
    tmp: TempDir,
    root: PathBuf,
    data: PathBuf,
    cache: Cache,
    profile: Profile,
    settings: Settings,
    next: AtomicU64,
}

impl Card {
    fn new() -> Card {
        Card::with_profile("anbernic-stock")
    }

    fn with_profile(id: &str) -> Card {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("SD");
        fs::create_dir_all(&root).unwrap();
        Card {
            root,
            data: tmp.path().join("data"),
            tmp,
            cache: Cache::in_memory().unwrap(),
            profile: builtin_profiles().into_iter().find(|p| p.id == id).unwrap(),
            settings: Settings::default(),
            next: AtomicU64::new(0),
        }
    }

    /// `root/rel` with `bytes`, its mtime pinned after the last one.
    fn put(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let p = self.root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, bytes).unwrap();
        pin_mtime(&p, self.next.fetch_add(1, Ordering::Relaxed));
        p
    }

    fn trash(&self) -> FakeTrash {
        FakeTrash::new(self.tmp.path().join("trash"))
    }

    fn plan_with(&self, quarantine: Option<QuarantineChoice>) -> DedupePlan {
        let mut opts = DedupeOptions::from_settings(&self.settings.dedupe);
        if let Some(q) = quarantine {
            opts.quarantine = q;
        }
        let db = SystemDb::builtin();
        let scan = scan_library(&self.root, &self.profile, &db, &ScanOptions::default());
        let env = DedupeEnv {
            cache: &self.cache,
            db: &db,
            profile: &self.profile,
            settings: &self.settings,
            listing: &ArchiveEntryListing::new(Limits::default()),
            discs: &FakeDiscProbe::new(),
            dats: None,
            bytes: &CountingBytes::new(),
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
        };
        plan_dedupe(&scan, &opts, &env).unwrap()
    }

    fn plan(&self) -> DedupePlan {
        self.plan_with(None)
    }

    /// Applies `plan` with the default decisions, sending to `trash`.
    fn apply_with(&self, plan: &DedupePlan, trash: &dyn TrashBackend) -> DedupeReport {
        self.apply_decided(plan, &DedupeDecisions::default(), trash)
    }

    fn apply_decided(
        &self,
        plan: &DedupePlan,
        decisions: &DedupeDecisions,
        trash: &dyn TrashBackend,
    ) -> DedupeReport {
        let cancel = AtomicBool::new(false);
        let env = DedupeApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            data_dir: &self.data,
            trash,
            cache: &self.cache,
            progress: &|_, _| {},
            cancel: &cancel,
        };
        apply_dedupe(plan, decisions, &env).unwrap()
    }

    /// Applies `plan` to the quarantine; returns the job id.
    fn apply(&self, plan: &DedupePlan) -> String {
        self.apply_with(plan, &self.trash()).job.unwrap()
    }

    fn q(&self) -> PathBuf {
        self.root.join("_Duplicados")
    }
}

/// Every file under `dir`: path → bytes.
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(read) = fs::read_dir(&d) else { continue };
        for e in read.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.insert(p.clone(), fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// Every folder under `dir`.
fn folders(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(read) = fs::read_dir(&d) else { continue };
        for e in read.flatten() {
            if e.path().is_dir() {
                out.push(e.path());
                stack.push(e.path());
            }
        }
    }
    out.sort();
    out
}

fn mtime(p: &Path) -> std::time::SystemTime {
    fs::metadata(p).unwrap().modified().unwrap()
}

fn sorted(mut v: Vec<PathBuf>) -> Vec<PathBuf> {
    v.sort();
    v
}

fn the_job(card: &Card, job: &str) -> coverly_core::write::JobSummary {
    list_jobs(&card.data)
        .unwrap()
        .into_iter()
        .find(|j| j.job == job)
        .unwrap()
}

/// Two identical GB copies: `Tetris.gb` stays (it has a save),
/// `old/Tetris (1).gb` goes.
fn tetris(card: &Card) -> (PathBuf, PathBuf) {
    let bytes = rom(1, 32 * 1024);
    let keeper = card.put("ROMS/GB/Tetris.gb", &bytes);
    card.put("ROMS/GB/Tetris.sav", &rom(20, 8192));
    let extra = card.put("ROMS/GB/old/Tetris (1).gb", &bytes);
    (keeper, extra)
}

/// Tetris (GB) and Mario (SFC): two groups, GB first.
fn two_groups(card: &Card) -> (PathBuf, PathBuf) {
    let (_, tetris) = tetris(card);
    let mario = rom(3, 64 * 1024);
    card.put("ROMS/SFC/Mario.sfc", &mario);
    let extra = card.put("ROMS/SFC/Mario (1).sfc", &mario);
    (tetris, extra)
}

#[test]
fn undo_restores_rom_companions_art_and_gamelist() {
    let card = Card::with_profile("batocera");
    let bytes = rom(1, 32 * 1024);
    let keeper = card.put("roms/gb/Tetris.gb", &bytes);
    let extra = card.put("roms/gb/Tetris (1).gb", &bytes);
    let state = card.put("roms/gb/Tetris (1).state1", b"save state of the copy");
    let art = card.put(
        "roms/gb/images/Tetris (1)-image.png",
        b"\x89PNG\r\n\x1a\nart",
    );
    let xml = "<?xml version=\"1.0\"?>\n<gameList>\n\t<game>\n\t\t<path>./Tetris.gb</path>\n\t\t<name>Tetris</name>\n\t</game>\n\t<game>\n\t\t<path>./Tetris (1).gb</path>\n\t\t<name>Tetris copy</name>\n\t</game>\n</gameList>\n";
    let gamelist = card.put("roms/gb/gamelist.xml", xml.as_bytes());
    let plan = card.plan();
    let g = plan.groups.iter().find(|g| g.system == "gb").unwrap();
    let m = g.members.iter().find(|m| m.unit.primary == keeper).unwrap();
    // The copy has a save state, so the rules would keep it: pick the other.
    let keep = DedupeDecisions {
        keepers: vec![(g.id, m.id)],
        ..DedupeDecisions::default()
    };
    let before = tree(&card.root);
    let stamps: Vec<_> = [&extra, &state, &art].iter().map(|p| mtime(p)).collect();

    let job = card.apply_decided(&plan, &keep, &card.trash()).job.unwrap();
    assert!(!extra.exists() && !state.exists() && !art.exists());
    let q = card.q();
    assert!(q.join("gb/Tetris (1).gb").is_file());
    assert!(q.join("gb/Tetris (1).state1").is_file());
    assert!(q.join("gb/images/Tetris (1)-image.png").is_file());
    assert!(!fs::read_to_string(&gamelist)
        .unwrap()
        .contains("Tetris copy"));

    let report = undo_job_with(&card.data, &job, &card.trash()).unwrap();
    assert_eq!(tree(&card.root), before, "{report:#?}");
    assert_eq!(fs::read_to_string(&gamelist).unwrap(), xml);
    let now: Vec<_> = [&extra, &state, &art].iter().map(|p| mtime(p)).collect();
    assert_eq!(now, stamps, "moved back in place, mtimes kept");
    assert_eq!(
        sorted(report.restored.clone()),
        sorted(vec![extra, state, art, gamelist])
    );
    assert!(report.skipped_modified.is_empty() && report.skipped_occupied.is_empty());
    assert!(!q.exists(), "{report:#?}");
    assert!(the_job(&card, &job).undone);
}

#[test]
fn undo_refuses_with_a_later_job_unless_include_later() {
    let card = Card::new();
    let (_, extra) = tetris(&card);
    let plan = card.plan();
    let before = tree(&card.root);
    let dedupe = card.apply(&plan);
    // A later fill job writes art beside the keeper.
    let mut fill = Writer::begin(&card.root, &card.data).unwrap();
    fill.write(
        &card.root.join("ROMS/GB/Imgs/Tetris.png"),
        b"art",
        OverwritePolicy::Never,
    )
    .unwrap();
    let fill = fill.finish().unwrap();

    let later: Vec<String> = later_jobs(&card.data, &dedupe)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    assert_eq!(later, std::slice::from_ref(&fill), "the caller refuses");
    assert!(later_jobs(&card.data, &fill).unwrap().is_empty());

    let reports =
        undo_jobs_in_order_with(&card.data, &[dedupe.clone(), fill.clone()], &card.trash())
            .unwrap();
    assert_eq!(
        reports.iter().map(|r| r.job.clone()).collect::<Vec<_>>(),
        [fill, dedupe.clone()],
        "newest first"
    );
    assert!(extra.is_file());
    assert_eq!(tree(&card.root), before);
    assert!(later_jobs(&card.data, &dedupe).unwrap().is_empty());
}

#[test]
fn undo_keeps_a_file_that_took_the_original_place() {
    let card = Card::new();
    let (_, extra) = tetris(&card);
    let plan = card.plan();
    let job = card.apply(&plan);
    let parked = card.q().join("GB/old/Tetris (1).gb");
    assert!(parked.is_file());
    // The user copies another file to the freed name.
    fs::write(&extra, b"a new download").unwrap();

    let report = undo_job_with(&card.data, &job, &card.trash()).unwrap();
    assert_eq!(report.skipped_occupied, std::slice::from_ref(&parked));
    assert_eq!(fs::read(&extra).unwrap(), b"a new download");
    assert_eq!(fs::read(&parked).unwrap(), rom(1, 32 * 1024));
    assert!(
        !card.q().join(format!("{job}.txt")).exists(),
        "the list file goes"
    );
}

/// A Trash that counts the lookups by name.
struct CountingTrash {
    inner: FakeTrash,
    finds: AtomicUsize,
}

impl TrashBackend for CountingTrash {
    fn trash(&self, path: &Path) -> Result<Option<PathBuf>, TrashError> {
        self.inner.trash(path)
    }

    fn find(&self, volume_of: &Path, name: &str, fp: &Fingerprint) -> Option<PathBuf> {
        self.finds.fetch_add(1, Ordering::SeqCst);
        self.inner.find(volume_of, name, fp)
    }

    fn available(&self, path: &Path) -> bool {
        self.inner.available(path)
    }

    fn holds(&self, volume_of: &Path, at: &Path) -> bool {
        self.inner.holds(volume_of, at)
    }
}

#[test]
fn undo_brings_trashed_copies_back_from_the_exact_place() {
    let card = Card::new();
    let (keeper, extra) = tetris(&card);
    let art = card.put("ROMS/GB/old/Imgs/Tetris (1).png", b"\x89PNG\r\n\x1a\nart");
    let plan = card.plan_with(Some(QuarantineChoice::Trash));
    let before = tree(&card.root);
    let trash = CountingTrash {
        inner: card.trash(),
        finds: AtomicUsize::new(0),
    };
    let report = card.apply_with(&plan, &trash);
    assert!(
        report
            .outcomes
            .iter()
            .any(|o| matches!(o.status, DedupeItemStatus::Trashed { location: Some(_) })),
        "{report:#?}"
    );
    assert!(!extra.exists() && !art.exists() && keeper.is_file());
    assert_eq!(trash.inner.trashed(), 2);

    let undo = undo_job_with(&card.data, report.job.as_deref().unwrap(), &trash).unwrap();
    assert_eq!(trash.finds.load(Ordering::SeqCst), 0, "no lookup by name");
    assert!(undo.archive_lost.is_empty(), "{undo:?}");
    assert_eq!(sorted(undo.restored), sorted(vec![extra, art]));
    assert_eq!(tree(&card.root), before);
    assert!(
        tree(trash.inner.dir()).is_empty(),
        "the Trash gave them back"
    );
}

#[test]
fn undo_finds_a_trashed_copy_whose_location_line_is_missing() {
    let card = Card::new();
    let (_, extra) = tetris(&card);
    let plan = card.plan_with(Some(QuarantineChoice::Trash));
    let before = tree(&card.root);
    let trash = card.trash();
    let job = card.apply_with(&plan, &trash).job.unwrap();
    assert!(!extra.exists());
    // A crash right after the Trash call: the journal ends with the
    // intent, the location line and what follows were never written.
    let journal = card.data.join("jobs").join(format!("{job}.jsonl"));
    let text = fs::read_to_string(&journal).unwrap();
    let cut = text.find("\"archive-trashed\"").expect("a location line");
    let cut = text[..cut].rfind('\n').unwrap() + 1;
    fs::write(&journal, &text[..cut]).unwrap();
    assert!(text[..cut].contains("\"archive-trash\""), "{text}");

    let trash = CountingTrash {
        inner: card.trash(),
        finds: AtomicUsize::new(0),
    };
    let undo = undo_job_with(&card.data, &job, &trash).unwrap();
    assert_eq!(trash.finds.load(Ordering::SeqCst), 1);
    assert_eq!(undo.restored, std::slice::from_ref(&extra));
    assert!(undo.archive_lost.is_empty(), "{undo:?}");
    assert_eq!(tree(&card.root), before);
}

#[test]
fn undo_reports_a_copy_the_trash_lost() {
    let card = Card::new();
    let (_, extra) = tetris(&card);
    let art = card.put("ROMS/GB/old/Imgs/Tetris (1).png", b"\x89PNG\r\n\x1a\nart");
    let plan = card.plan_with(Some(QuarantineChoice::Trash));
    let trash = card.trash();
    let job = card.apply_with(&plan, &trash).job.unwrap();
    // The user empties the Trash of the ROM; the cover is still there.
    let slot = fs::read_dir(trash.dir())
        .unwrap()
        .flatten()
        .map(|e| e.path().join("Tetris (1).gb"))
        .find(|p| p.is_file())
        .unwrap();
    fs::remove_file(slot).unwrap();

    let undo = undo_job_with(&card.data, &job, &trash).unwrap();
    assert_eq!(undo.archive_lost, std::slice::from_ref(&extra));
    assert_eq!(undo.restored, std::slice::from_ref(&art));
    assert!(!extra.exists() && art.is_file());
    assert!(
        the_job(&card, &job).undone,
        "a lost copy still ends the job"
    );
}

fn crash_in_the_copy(stage: CopyStage, p: &Path) -> Option<io::Error> {
    assert_ne!(stage, CopyStage::Verify, "power cut during the copy");
    cross_device(stage, p)
}

fn crash_after_the_copy(stage: CopyStage, p: &Path) -> Option<io::Error> {
    assert_ne!(stage, CopyStage::Delete, "power cut after the copy");
    cross_device(stage, p)
}

#[test]
fn undo_after_crash_mid_copy_removes_the_partial_copy() {
    undo_after(crash_in_the_copy, false);
}

#[test]
fn undo_after_crash_before_the_source_goes_removes_the_copy() {
    undo_after(crash_after_the_copy, true);
}

fn undo_after(crash: fn(CopyStage, &Path) -> Option<io::Error>, landed: bool) {
    let card = Card::new();
    let (_, extra) = tetris(&card);
    let plan = card.plan();
    let before = tree(&card.root);
    set_copy_fault(Some(crash));
    let crashed = panic::catch_unwind(AssertUnwindSafe(|| card.apply(&plan)));
    set_copy_fault(None);
    assert!(crashed.is_err());
    let jobs = list_jobs(&card.data).unwrap();
    assert_eq!(jobs.len(), 1);
    assert!(!jobs[0].complete);
    let job = jobs[0].job.clone();
    // A copy has its name once it is verified; the source is still there,
    // and a temp of a second copy was cut short.
    let parked = card.q().join("GB/old/Tetris (1).gb");
    assert!(parked.is_file() == landed && extra.is_file());
    let temp = card.q().join(format!("GB/old/.coverly-{job}-9.tmp"));
    fs::write(&temp, b"half a ROM").unwrap();

    let report = undo_job_with(&card.data, &job, &card.trash()).unwrap();
    assert!(!parked.exists() && !temp.exists(), "{report:#?}");
    assert_eq!(report.restored.len(), usize::from(landed));
    assert_eq!(fs::read(&extra).unwrap(), rom(1, 32 * 1024));
    assert!(!card.q().exists(), "{report:#?}");
    assert_eq!(tree(&card.root), before);
}

#[test]
fn undo_removes_the_job_list_file_and_empty_quarantine_folders() {
    let card = Card::new();
    let (_, extra) = tetris(&card);
    let plan = card.plan();
    let job = card.apply(&plan);
    let q = card.q();
    let list = q.join(format!("{job}.txt"));
    assert!(list.is_file());
    // Finder litter in a quarantine folder does not keep it.
    fs::write(q.join("GB/.DS_Store"), b"finder").unwrap();

    let report = undo_job_with(&card.data, &job, &card.trash()).unwrap();
    assert!(extra.is_file());
    assert_eq!(report.removed, std::slice::from_ref(&list));
    assert!(!q.exists(), "{report:#?}");
    assert_eq!(
        sorted(report.dirs_removed.clone()),
        [q.clone(), q.join("GB"), q.join("GB/old")]
    );

    // A quarantine that also holds an earlier job's copies stays, with
    // them, and only this job's folders and list go.
    let card = Card::new();
    let (_, extra) = tetris(&card);
    let earlier = card.put("_Duplicados/SFC/Mario (1).sfc", b"an earlier job's copy");
    let plan = card.plan();
    let job = card.apply(&plan);
    let report = undo_job_with(&card.data, &job, &card.trash()).unwrap();
    assert!(extra.is_file());
    assert_eq!(fs::read(&earlier).unwrap(), b"an earlier job's copy");
    assert!(!card.q().join(format!("{job}.txt")).exists());
    assert_eq!(folders(&card.q()), [card.q().join("SFC")], "{report:#?}");
}

fn cross_device(stage: CopyStage, _: &Path) -> Option<io::Error> {
    (stage == CopyStage::Rename).then(|| io::Error::from(io::ErrorKind::CrossesDevices))
}

/// Whether `dir`'s volume tells `x` and `X` apart (ext4, case-sensitive
/// APFS): only there can two copies differ by nothing but case.
fn case_sensitive(dir: &Path) -> bool {
    let probe = dir.join("case-probe");
    fs::write(&probe, b"").unwrap();
    let sensitive = !dir.join("CASE-PROBE").exists();
    fs::remove_file(&probe).unwrap();
    sensitive
}

/// `Tetris.gb` and `TETRIS.gb` side by side on a case-sensitive volume:
/// the copy set aside across volumes goes back to its own name, and its
/// kept twin with the same bytes is not taken for it.
#[test]
fn undo_puts_a_copy_back_beside_its_case_twin() {
    let card = Card::new();
    if !case_sensitive(&card.root) {
        eprintln!("skipped: the temp volume ignores case");
        return;
    }
    let bytes = rom(1, 32 * 1024);
    let keeper = card.put("ROMS/GB/Tetris.gb", &bytes);
    let extra = card.put("ROMS/GB/TETRIS.gb", &bytes);
    let plan = card.plan();
    let g = &plan.groups[0];
    let m = g.members.iter().find(|m| m.unit.primary == keeper).unwrap();
    let keep = DedupeDecisions {
        keepers: vec![(g.id, m.id)],
        ..DedupeDecisions::default()
    };
    set_copy_fault(Some(cross_device));
    let job = card.apply_decided(&plan, &keep, &card.trash()).job;
    set_copy_fault(None);
    let job = job.unwrap();
    let parked = card.q().join("GB/TETRIS.gb");
    assert!(parked.is_file() && !extra.exists() && keeper.is_file());

    let report = undo_job_with(&card.data, &job, &card.trash()).unwrap();
    assert_eq!(fs::read(&keeper).unwrap(), bytes, "{report:#?}");
    assert_eq!(fs::read(&extra).unwrap(), bytes, "{report:#?}");
    assert!(!parked.exists() && report.skipped_occupied.is_empty());
    let names = fs::read_dir(keeper.parent().unwrap()).unwrap().count();
    assert_eq!(names, 2, "{report:#?}");
}

fn interrupt_tetris(stage: CopyStage, path: &Path) -> Option<io::Error> {
    (stage == CopyStage::Rename && path.to_string_lossy().contains("Tetris (1)"))
        .then(|| io::Error::other("unplugged"))
}

#[test]
fn undo_is_idempotent_after_an_interrupted_undo() {
    let card = Card::new();
    let (tetris, mario) = two_groups(&card);
    let plan = card.plan();
    assert_eq!(plan.groups[0].system, "gb");
    let before = tree(&card.root);
    let job = card.apply(&plan);
    assert!(!tetris.exists() && !mario.exists());

    // Undo runs newest first: Mario comes back, then Tetris fails.
    set_copy_fault(Some(interrupt_tetris));
    let first = undo_job_with(&card.data, &job, &card.trash());
    set_copy_fault(None);
    assert!(first.is_err(), "{first:?}");
    assert!(mario.is_file() && !tetris.exists());
    assert!(!the_job(&card, &job).undone);

    let again = undo_job_with(&card.data, &job, &card.trash()).unwrap();
    assert_eq!(again.restored, std::slice::from_ref(&tetris));
    assert!(again.skipped_modified.is_empty() && again.skipped_occupied.is_empty());
    assert_eq!(tree(&card.root), before);
    assert!(the_job(&card, &job).undone);
    assert!(undo_job_with(&card.data, &job, &card.trash()).is_err());
}

fn interrupt_mario(stage: CopyStage, path: &Path) -> Option<io::Error> {
    (stage == CopyStage::Rename && path.to_string_lossy().contains("Mario"))
        .then(|| io::Error::from(io::ErrorKind::NotFound))
}

/// The first copy to go back fails: the others go back, the error names it,
/// and the next undo brings it back too.
#[test]
fn a_copy_that_cannot_go_back_does_not_hold_the_others() {
    let card = Card::new();
    let (tetris, mario) = two_groups(&card);
    let before = tree(&card.root);
    let job = card.apply(&card.plan());
    assert!(!tetris.exists() && !mario.exists());

    set_copy_fault(Some(interrupt_mario));
    let first = undo_job_with(&card.data, &job, &card.trash());
    set_copy_fault(None);
    let Err(WriteError::Unfinished { done, left, .. }) = &first else {
        panic!("{first:?}");
    };
    // Tetris is back and the list of copies went.
    assert_eq!((*done, left.len()), (2, 1), "{first:?}");
    assert_eq!(left[0].0.file_name(), mario.file_name());
    assert!(left[0].0.is_file() && tetris.is_file() && !mario.exists());
    assert!(!the_job(&card, &job).undone);

    let again = undo_job_with(&card.data, &job, &card.trash()).unwrap();
    assert_eq!(again.restored, std::slice::from_ref(&mario));
    assert_eq!(tree(&card.root), before);
    assert!(the_job(&card, &job).undone);
}

fn interrupt_the_game(stage: CopyStage, path: &Path) -> Option<io::Error> {
    (stage == CopyStage::Rename && path.extension().is_some_and(|e| e == "gb"))
        .then(|| io::Error::from(io::ErrorKind::NotFound))
}

/// The same from the Trash: what could not come back is still there.
#[test]
fn a_copy_that_cannot_leave_the_trash_does_not_hold_the_others() {
    let card = Card::new();
    let (_, extra) = tetris(&card);
    let art = card.put("ROMS/GB/old/Imgs/Tetris (1).png", b"\x89PNG\r\n\x1a\nart");
    let plan = card.plan_with(Some(QuarantineChoice::Trash));
    let before = tree(&card.root);
    let trash = card.trash();
    let job = card.apply_with(&plan, &trash).job.unwrap();
    assert!(!extra.exists() && !art.exists());

    set_copy_fault(Some(interrupt_the_game));
    let first = undo_job_with(&card.data, &job, &trash);
    set_copy_fault(None);
    let Err(WriteError::Unfinished { left, .. }) = &first else {
        panic!("{first:?}");
    };
    assert_eq!(left.len(), 1, "{first:?}");
    assert_eq!(left[0].0, extra);
    assert!(art.is_file() && !extra.exists() && tree(trash.dir()).len() == 1);
    assert!(!the_job(&card, &job).undone);

    let again = undo_job_with(&card.data, &job, &trash).unwrap();
    assert!(extra.is_file() && again.archive_lost.is_empty());
    assert_eq!(tree(&card.root), before);
}

/// An undone job is never resumed: it would set the copies aside again in
/// a journal undo no longer lists. The refusal names the job and moves
/// nothing.
#[test]
fn resume_of_an_undone_job_is_refused_and_moves_nothing() {
    let card = Card::new();
    two_groups(&card);
    let before = tree(&card.root);
    let job = card.apply(&card.plan());
    undo_job_with(&card.data, &job, &card.trash()).unwrap();
    assert_eq!(tree(&card.root), before);
    let cancel = AtomicBool::new(false);
    let trash = card.trash();
    let env = DedupeApplyEnv {
        volume_lost: None,
        tag: Default::default(),
        data_dir: &card.data,
        trash: &trash,
        cache: &card.cache,
        progress: &|_, _| {},
        cancel: &cancel,
    };
    let err = resume_dedupe(&job, &env).unwrap_err().to_string();
    assert!(err.contains(&job) && err.contains("undone"), "{err}");
    assert_eq!(tree(&card.root), before);
}

// --- Title-id and folder-tree duplicates act (adjustments spec D19) ---

use coverly_core::consoles::testing::{nsp, ps3_jb, ps4_app};
use coverly_core::dedupe::{GroupAction, GroupBasis, KeepReason, ReportWhy};

const TIK: &str = "01000000000100000000000000000000.tik";

/// An NSP at `roms/switch/<name>` whose PFS0 holds a ticket named for
/// title `0100000000010000`; `pad` keeps the bytes (and sizes) apart, so
/// no byte proof joins two of them.
fn ticket_nsp(card: &Card, name: &str, pad: usize) -> PathBuf {
    let body = vec![0x55u8; 0x40 + pad];
    let bytes = nsp(&[
        ("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.nca", &body),
        (TIK, &[0x66; 0x2C0]),
    ])
    .bytes();
    card.put(&format!("roms/switch/{name}"), &bytes)
}

fn switch_groups(plan: &DedupePlan) -> Vec<&coverly_core::dedupe::DupGroup> {
    plan.groups
        .iter()
        .filter(|g| g.system == "switch")
        .collect()
}

const NOT_COMPARABLE: GroupAction = GroupAction::ReportOnly {
    why: ReportWhy::NotComparable,
};

/// One title id read from both contents, and other bytes: nothing says that
/// the one that stays is whole (storage spec, third check).
#[test]
fn ticket_id_twins_are_only_reported() {
    let card = Card::with_profile("batocera");
    ticket_nsp(&card, "Mario [v0].nsp", 0);
    ticket_nsp(&card, "Mario (copy) [v0].nsp", 7);
    let before = tree(&card.root);
    for choice in [None, Some(QuarantineChoice::Trash)] {
        let plan = card.plan_with(choice);
        let groups = switch_groups(&plan);
        assert_eq!(groups.len(), 1, "{:#?}", plan.groups);
        assert_eq!(groups[0].action, NOT_COMPARABLE, "{:#?}", groups[0]);
        assert_eq!(groups[0].basis, Some(GroupBasis::TitleId));
        assert_eq!(plan.totals.extras, 0);
        let report = card.apply_with(&plan, &card.trash());
        assert_eq!(report.job, None);
        assert_eq!(tree(&card.root), before);
    }
}

#[test]
fn nsz_and_nsp_of_one_ticket_name_the_preferred_format() {
    for want in ["nsz", "nsp"] {
        let mut card = Card::with_profile("batocera");
        let other = if want == "nsz" { "nsp" } else { "nsz" };
        let order = BTreeMap::from([("switch".to_string(), vec![want.into(), other.into()])]);
        card.settings
            .dedupe
            .container_order
            .insert("batocera".into(), order);
        ticket_nsp(&card, "Mario [v0].nsp", 0);
        let body = vec![0x55u8; 0x51];
        card.put(
            "roms/switch/Mario [v0].nsz",
            &nsp(&[
                ("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.ncz", &body),
                (TIK, &[0x66; 0x2C0]),
            ])
            .bytes(),
        );
        let plan = card.plan();
        let groups = switch_groups(&plan);
        assert_eq!(groups.len(), 1, "{:#?}", plan.groups);
        let g = groups[0];
        assert_eq!(g.action, NOT_COMPARABLE);
        assert_eq!(
            g.members[g.keeper].unit.primary.extension().unwrap(),
            want,
            "{:?}",
            g.reason
        );
        assert!(
            matches!(&g.reason, KeepReason::Container { kept, .. } if kept == want),
            "{:?}",
            g.reason
        );
    }
}

#[test]
fn ids_from_file_names_alone_are_only_reported() {
    let card = Card::with_profile("batocera");
    // No ticket and no cnmt.xml: the id is the name's `[0100…]` token.
    for (name, seed) in [
        ("Mario [0100000000010000][v0].nsp", 1u8),
        ("Mario (2) [0100000000010000][v0].nsp", 2),
    ] {
        card.put(
            &format!("roms/switch/{name}"),
            &rom(seed, 4096 + seed as usize),
        );
    }
    let plan = card.plan();
    let groups = switch_groups(&plan);
    assert_eq!(groups.len(), 1, "{:#?}", plan.groups);
    assert_eq!(
        groups[0].action,
        GroupAction::ReportOnly {
            why: ReportWhy::TitleId
        }
    );
    assert_eq!(plan.totals.extras, 0);
}

#[test]
fn versions_group_only_when_both_or_neither_name_one() {
    // Neither names a version: one game.
    let card = Card::with_profile("batocera");
    ticket_nsp(&card, "Mario.nsp", 0);
    ticket_nsp(&card, "Mario (copy).nsp", 7);
    let plan = card.plan();
    let groups = switch_groups(&plan);
    assert_eq!(groups.len(), 1, "{:#?}", plan.groups);
    assert_eq!(groups[0].action, NOT_COMPARABLE);

    // One names `v0`, the other none: never one copy, at most another
    // version of one title id, reported.
    let card = Card::with_profile("batocera");
    ticket_nsp(&card, "Mario [v0].nsp", 0);
    ticket_nsp(&card, "Mario (copy).nsp", 7);
    let plan = card.plan();
    assert!(
        switch_groups(&plan).iter().all(|g| g.action
            == GroupAction::ReportOnly {
                why: ReportWhy::TitleId
            }),
        "{:#?}",
        plan.groups
    );
    assert_eq!(plan.totals.extras, 0);

    // Other versions of one title id stay reported.
    let card = Card::with_profile("batocera");
    ticket_nsp(&card, "Mario [v0].nsp", 0);
    ticket_nsp(&card, "Mario [v65536].nsp", 7);
    let plan = card.plan();
    let groups = switch_groups(&plan);
    assert_eq!(groups.len(), 1, "{:#?}", plan.groups);
    assert_eq!(
        groups[0].action,
        GroupAction::ReportOnly {
            why: ReportWhy::TitleId
        }
    );
    assert_eq!(plan.totals.extras, 0);
}

/// Pins every file below `dir` to a fixed time (Windows CI).
fn pin_tree(dir: &Path) {
    for (n, p) in tree(dir).keys().enumerate() {
        pin_mtime(p, 1000 + n as u64);
    }
}

#[test]
fn folder_games_with_one_tree_are_set_aside_whole_and_come_back() {
    for trash in [false, true] {
        let card = Card::with_profile("batocera");
        let a = card.root.join("roms/ps3/Game.ps3");
        let b = card.root.join("roms/ps3/Game (2).ps3");
        ps3_jb(&a, "BLUS30001", "DG");
        ps3_jb(&b, "BLUS30001", "DG");
        pin_tree(&card.root);
        let plan = card.plan_with(trash.then_some(QuarantineChoice::Trash));
        let g = plan.groups.iter().find(|g| g.system == "ps3").unwrap();
        assert_eq!(g.action, GroupAction::Act, "{g:#?}");
        assert_eq!(g.basis, Some(GroupBasis::FolderTree));
        let extra = g.members.iter().find(|m| m.id != g.keeper).unwrap();
        assert_eq!(extra.confidence, 1.0);
        assert!(extra.dest.is_some(), "a folder goes to the quarantine");

        let before = tree(&card.root);
        let gone = extra.unit.primary.clone();
        let report = card.apply_with(&plan, &card.trash());
        assert!(
            report
                .outcomes
                .iter()
                .any(|o| matches!(o.status, DedupeItemStatus::Quarantined { .. })),
            "trash {trash}: {report:#?}"
        );
        assert!(!gone.exists());
        let moved = card.q().join("ps3").join(gone.file_name().unwrap());
        assert!(moved.join("PS3_GAME/PARAM.SFO").is_file(), "trash {trash}");

        let job = report.job.unwrap();
        let undo = undo_job_with(&card.data, &job, &card.trash()).unwrap();
        assert_eq!(tree(&card.root), before, "trash {trash}: {undo:#?}");
        assert!(gone.join("PS3_GAME/USRDIR/EBOOT.BIN").is_file());
    }
}

/// A folder game that changed after the plan (a file added, or one
/// rewritten) is no longer the tree the plan compared: it stays where it
/// is, like a file unit that changed (spec D19).
#[test]
fn a_folder_game_changed_since_the_plan_is_not_set_aside() {
    use coverly_core::dedupe::DedupeSkip;
    for change in ["added", "rewritten"] {
        let card = Card::with_profile("batocera");
        let a = card.root.join("roms/ps3/Game.ps3");
        let b = card.root.join("roms/ps3/Game (2).ps3");
        ps3_jb(&a, "BLUS30001", "DG");
        ps3_jb(&b, "BLUS30001", "DG");
        pin_tree(&card.root);
        let plan = card.plan();
        let g = plan.groups.iter().find(|g| g.system == "ps3").unwrap();
        assert_eq!(g.action, GroupAction::Act, "{g:#?}");
        let extra = g.members.iter().find(|m| m.id != g.keeper).unwrap();
        let dir = extra.unit.primary.clone();
        match change {
            "added" => {
                let save = dir.join("PS3_GAME/USRDIR/new.dat");
                fs::write(&save, b"new data").unwrap();
                pin_mtime(&save, 5000);
            }
            _ => {
                // Same size, new bytes and a new time.
                let eboot = dir.join("PS3_GAME/USRDIR/EBOOT.BIN");
                let mut bytes = fs::read(&eboot).unwrap();
                bytes[0] ^= 0xFF;
                fs::write(&eboot, &bytes).unwrap();
                pin_mtime(&eboot, 5000);
            }
        }

        let report = card.apply_with(&plan, &card.trash());
        assert!(
            report.outcomes.iter().any(|o| o.status
                == DedupeItemStatus::Skipped {
                    reason: DedupeSkip::ChangedSincePlan
                }),
            "{change}: {report:#?}"
        );
        assert!(
            !report
                .outcomes
                .iter()
                .any(|o| matches!(o.status, DedupeItemStatus::Quarantined { .. })),
            "{change}: {report:#?}"
        );
        assert!(dir.join("PS3_GAME/PARAM.SFO").is_file(), "{change}");
    }
}

#[test]
fn equal_trees_with_other_content_ids_never_join() {
    let card = Card::with_profile("batocera");
    let a = card.root.join("roms/ps4/Bloodborne.ps4");
    let b = card.root.join("roms/ps4/Bloodborne (2).ps4");
    let dlc = card.root.join("roms/ps4/Bloodborne DLC.ps4");
    ps4_app(
        &a,
        "CUSA00900",
        "gd",
        "UP9000-CUSA00900_00-BLOODBORNE000000",
    );
    ps4_app(
        &b,
        "CUSA00900",
        "gd",
        "UP9000-CUSA00900_00-BLOODBORNE000000",
    );
    // The same file sizes under another content id: the same tree digest.
    ps4_app(
        &dlc,
        "CUSA00900",
        "gd",
        "UP9000-CUSA00900_00-BLOODBORNEDLC001",
    );
    pin_tree(&card.root);
    let plan = card.plan();
    let exact: Vec<_> = plan
        .groups
        .iter()
        .filter(|g| g.system == "ps4" && g.action == GroupAction::Act)
        .collect();
    assert_eq!(exact.len(), 1, "{:#?}", plan.groups);
    let mut members: Vec<&Path> = exact[0]
        .members
        .iter()
        .map(|m| m.unit.primary.as_path())
        .collect();
    members.sort();
    let mut want = vec![a.as_path(), b.as_path()];
    want.sort();
    assert_eq!(members, want, "another content id is no copy");
}

thread_local! {
    /// The save where it was and where it is, until one goes back, and then
    /// the first of them as a program has it.
    static SAVES: std::cell::RefCell<Option<[PathBuf; 2]>> = const { std::cell::RefCell::new(None) };
    static HELD: std::cell::RefCell<Option<fs::File>> = const { std::cell::RefCell::new(None) };
}

fn both_saves_in_use(stage: CopyStage, path: &Path) -> Option<io::Error> {
    let arrived = SAVES.with(|s| s.borrow().as_ref().is_some_and(|[a, _]| a.exists()));
    if arrived && stage == CopyStage::Delete {
        let [a, b] = SAVES.with(|s| s.borrow_mut().take()).unwrap();
        let file = fs::File::options().write(true).open(a).unwrap();
        HELD.with(|h| *h.borrow_mut() = Some(file));
        fs::write(b, [8; 600]).unwrap();
    }
    cross_device(stage, path)
}

/// The save that a program opened as soon as it was back is not taken away
/// again because another one wrote the set-aside one.
#[test]
fn undo_keeps_both_saves_when_both_are_in_use() {
    use std::io::Write;
    let card = Card::new();
    let (_, extra) = tetris(&card);
    assert!(extra.ends_with("old/Tetris (1).gb"));
    let save = card.put("ROMS/GB/old/Tetris (1).sav", &rom(20, 8192));
    let away = card.tmp.path().join("away");
    let plan = card.plan_with(Some(QuarantineChoice::Folder { path: away.clone() }));
    set_copy_fault(Some(cross_device));
    let job = card.apply(&plan);
    let aside = tree(&away)
        .into_keys()
        .find(|p| p.ends_with(save.file_name().unwrap()));
    let aside = away.join(aside.unwrap());
    assert!(!save.exists());

    SAVES.with(|s| *s.borrow_mut() = Some([save.clone(), aside.clone()]));
    set_copy_fault(Some(both_saves_in_use));
    let undone = undo_job_with(&card.data, &job, &card.trash());
    set_copy_fault(None);
    let mut file = HELD.with(|h| h.borrow_mut().take()).unwrap();
    file.write_all(&[9; 600]).unwrap();
    assert_eq!(fs::read(&save).unwrap()[..600], [9; 600], "{undone:#?}");
    assert_eq!(fs::read(&aside).unwrap(), [8; 600], "{undone:#?}");
    assert_eq!(undone.unwrap().skipped_occupied, [aside]);
}

fn both_saves_written(stage: CopyStage, path: &Path) -> Option<io::Error> {
    let there = SAVES.with(|s| s.borrow().clone());
    if let Some([a, b]) = there.filter(|[a, _]| a.exists()) {
        if stage == CopyStage::Delete {
            fs::write(b, [8; 600]).unwrap();
        } else if stage == CopyStage::Back && a == path {
            fs::write(a, [9; 600]).unwrap();
            SAVES.with(|s| s.borrow_mut().take());
        }
    }
    cross_device(stage, path)
}

/// The set-aside save is written, so the one that is back is taken away
/// again: not when it was written too, right before it is read to know it.
#[test]
fn undo_keeps_a_save_written_as_its_copy_is_taken_away() {
    let card = Card::new();
    let (_, extra) = tetris(&card);
    let save = card.put("ROMS/GB/old/Tetris (1).sav", &rom(20, 8192));
    assert_eq!(save.with_extension("gb"), extra);
    let away = card.tmp.path().join("away");
    let plan = card.plan_with(Some(QuarantineChoice::Folder { path: away.clone() }));
    set_copy_fault(Some(cross_device));
    let job = card.apply(&plan);
    let aside = away.join("GB/old/Tetris (1).sav");
    assert!(!save.exists() && aside.exists());

    SAVES.with(|s| *s.borrow_mut() = Some([save.clone(), aside.clone()]));
    set_copy_fault(Some(both_saves_written));
    let undone = undo_job_with(&card.data, &job, &card.trash());
    set_copy_fault(None);
    assert!(SAVES.with(|s| s.borrow().is_none()));
    assert_eq!(fs::read(&save).unwrap(), [9; 600], "{undone:#?}");
    assert_eq!(fs::read(&aside).unwrap(), [8; 600], "{undone:#?}");
    assert_eq!(undone.unwrap().skipped_occupied, [aside]);
}
