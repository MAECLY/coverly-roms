//! Games moved between two real volumes (storage spec S9-S18): disk images
//! with the system's own volume resolver, one APFS and one exFAT. A full
//! disk, a copy that does not verify and a drive that leaves halfway.
//!
//! macOS only and ignored by default (it attaches images); run with
//! `scripts/dev/move-dmg.sh`. The images live under `target/move-dmg/` and
//! are attached at `/Volumes/CMv…`, never at a real disk.
#![cfg(target_os = "macos")]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::write;
use coverly_core::identify::sniff::fixtures;
use coverly_core::jobs::ItemErrorKind;
use coverly_core::organize::ItemStatus;
use coverly_core::write::{set_copy_fault, CopyStage};
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::organize::view::{OrganizeJobState, OrganizeJobView, OrganizeProgressEvent};
use coverly_roms_lib::organize::OrganizeEvents;
use coverly_roms_lib::state::AppState;

const MB: usize = 1024 * 1024;

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().unwrap();
    if !out.status.success() {
        eprintln!("{cmd} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn hdiutil(args: &[&str]) -> bool {
    run("hdiutil", args).is_some()
}

/// A disk image attached at `/Volumes/<name>` (11 letters at most, for
/// exFAT); detached and deleted when
/// dropped, also when the test fails.
struct Disk {
    dmg: PathBuf,
    at: PathBuf,
}

impl Disk {
    fn new(name: &str, fs_kind: &str, size: &str) -> Disk {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/move-dmg");
        fs::create_dir_all(&dir).unwrap();
        let disk = Disk {
            dmg: dir.canonicalize().unwrap().join(format!("{name}.dmg")),
            at: Path::new("/Volumes").join(name),
        };
        assert!(!disk.at.exists(), "{} is taken", disk.at.display());
        let _ = fs::remove_file(&disk.dmg);
        let dmg = disk.dmg.to_str().unwrap();
        if fs_kind == "ExFAT" {
            // `hdiutil create -fs ExFAT` is refused to some users: the
            // image is made blank and formatted by hand.
            let kind = "Windows_NTFS";
            assert!(hdiutil(&[
                "create",
                "-quiet",
                "-layout",
                "MBRSPUD",
                "-partitionType",
                kind,
                "-size",
                size,
                dmg,
            ]));
            let out = run("hdiutil", &["attach", "-nomount", dmg]).unwrap();
            let device = out
                .lines()
                .filter_map(|l| l.split_whitespace().next())
                .find(|d| d.starts_with("/dev/disk") && d.ends_with("s1"))
                .expect("a partition")
                .to_string();
            let made = run("newfs_exfat", &["-v", name, &device]);
            assert!(hdiutil(&["detach", "-quiet", &device]));
            assert!(made.is_some());
        } else {
            assert!(hdiutil(&[
                "create", "-quiet", "-fs", fs_kind, "-volname", name, "-size", size, dmg,
            ]));
        }
        disk.attach();
        fs::create_dir_all(disk.root()).unwrap();
        disk
    }

    /// A drive that was just pulled may need a moment to come back.
    fn attach(&self) {
        let start = Instant::now();
        while !hdiutil(&["attach", "-quiet", "-nobrowse", self.dmg.to_str().unwrap()])
            || !self.at.is_dir()
        {
            assert!(start.elapsed() < Duration::from_secs(20), "never mounted");
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    fn root(&self) -> PathBuf {
        self.at.join("ROMs")
    }
}

fn detach(at: &Path) -> bool {
    hdiutil(&["detach", "-quiet", "-force", at.to_str().unwrap()])
}

impl Drop for Disk {
    fn drop(&mut self) {
        if self.at.exists() {
            detach(&self.at);
        }
        let _ = fs::remove_file(&self.dmg);
    }
}

type Hook = Box<dyn FnOnce(&OrganizeProgressEvent) + Send>;

#[derive(Default)]
struct Recorder {
    ended: Mutex<Option<OrganizeJobView>>,
    /// Runs once, inside the worker, when this many items are done.
    at: Mutex<Option<(usize, Hook)>>,
}

impl Recorder {
    fn at(done: usize, f: impl FnOnce(&OrganizeProgressEvent) + Send + 'static) -> Arc<Recorder> {
        Arc::new(Recorder {
            at: Mutex::new(Some((done, Box::new(f)))),
            ..Default::default()
        })
    }

    fn end(&self) -> OrganizeJobView {
        let start = Instant::now();
        loop {
            if let Some(v) = self.ended.lock().unwrap().clone() {
                return v;
            }
            assert!(start.elapsed() < Duration::from_secs(120), "never ended");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl OrganizeEvents for Recorder {
    fn progress(&self, event: OrganizeProgressEvent) {
        let mut at = self.at.lock().unwrap();
        if at.as_ref().is_some_and(|(n, _)| event.done >= *n) {
            let (_, f) = at.take().unwrap();
            f(&event);
        }
    }

    fn changed(&self, view: OrganizeJobView) {
        *self.ended.lock().unwrap() = Some(view);
    }
}

/// Bytes that differ along the file, so a block out of place shows.
fn noise(seed: u8, len: usize) -> Vec<u8> {
    let mut x = 0x9E37_79B9_u32 ^ u32::from(seed);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) as u8
        })
        .collect()
}

/// Every file under `root` with a hash of its bytes; the system's own
/// files left out.
fn tree(root: &Path) -> BTreeMap<String, u64> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, u64>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out);
                continue;
            }
            let mut h = DefaultHasher::new();
            fs::read(&p).unwrap().hash(&mut h);
            // exFAT gives names back decomposed.
            let rel = p.strip_prefix(root).unwrap().to_string_lossy();
            let rel = rel.replace("n\u{303}", "ñ");
            out.insert(rel, h.finish());
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// No AppleDouble and no temporary file was left behind.
fn assert_clean(root: &Path) {
    for rel in tree(root).keys() {
        let name = rel.rsplit('/').next().unwrap();
        assert!(!name.starts_with("._"), "AppleDouble left: {rel}");
        assert!(!name.contains(".coverly-"), "temporary left: {rel}");
        assert!(!name.ends_with(".tmp"), "temporary left: {rel}");
    }
}

struct Fx {
    a: Disk,
    b: Disk,
    st: Arc<AppState>,
    /// The two locations, `a` first.
    ids: [String; 2],
    _tmp: tempfile::TempDir,
}

/// `Alpha` (a small cartridge), `Folder Game` (a folder with an update and
/// a manual, `mb` megabytes) and `Omega` (another cartridge) on the first
/// disk; nothing on the second.
fn fixture(tag: &str, first: &str, second: &str, second_size: &str, mb: usize) -> Fx {
    let a = Disk::new(&format!("CMv{tag}A"), first, "120m");
    let b = Disk::new(&format!("CMv{tag}B"), second, second_size);
    let root = a.root();
    write(&root, "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write(&root, "GBA/Omega (USA).gba", &fixtures::gba_tagged(2));
    let game = "Switch/Folder Game [0100000000010000]";
    write(
        &root,
        &format!("{game}/Folder Game [0100000000010000][v0].nsp"),
        &noise(1, mb * MB),
    );
    write(
        &root,
        &format!("{game}/Updates/Folder Game [0100000000010800][v65536].nsp"),
        &noise(2, 2 * MB),
    );
    write(
        &root,
        &format!("{game}/Extras/Manual ñ.pdf"),
        &noise(3, 5000),
    );
    let tmp = tempfile::TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let st = Arc::new(AppState::new(
        base.join("config"),
        FillConfig::new(base.join("cache"), base.join("data")),
    ));
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[root.display().to_string()],
    )
    .unwrap();
    st.add_library_location(&b.root().display().to_string())
        .unwrap();
    st.open_my_library(&mut |_| {}).unwrap();
    let id = |d: &Disk| {
        let path = d.root().display().to_string();
        let home = st.library_home().unwrap();
        home.roots.into_iter().find(|r| r.path == path).unwrap().id
    };
    let ids = [id(&a), id(&b)];
    Fx {
        a,
        b,
        st,
        ids,
        _tmp: tmp,
    }
}

impl Fx {
    /// `(title, location)` of every game, sorted.
    fn games(&self) -> Vec<(String, String)> {
        let view = self.st.library_storage().unwrap();
        let mut out: Vec<_> = view
            .storage
            .games
            .into_iter()
            .map(|g| (g.id, g.root_id))
            .collect();
        out.sort();
        out
    }

    /// Moves every game to the second disk.
    fn start(&self, rec: Arc<Recorder>) {
        let all: Vec<String> = self.games().into_iter().map(|(id, _)| id).collect();
        assert_eq!(all.len(), 3);
        let preview = self.st.plan_move(&all, &self.ids[1]).unwrap();
        assert_eq!(preview.refused, []);
        assert!(preview.enough && preview.needed > 0, "{preview:?}");
        self.st.apply_move(preview.plan_id, None, rec).unwrap();
    }

    fn resume(&self, job: &str) -> OrganizeJobView {
        let rec = Arc::new(Recorder::default());
        self.st.organize_resume(job, rec.clone()).unwrap();
        rec.end()
    }

    /// Everything is on the second disk, byte for byte, and the same games
    /// are there.
    fn assert_moved(&self, before: &BTreeMap<String, u64>, games: &[(String, String)]) {
        let left: Vec<String> = tree(&self.a.root()).into_keys().collect();
        assert_eq!(
            &tree(&self.b.root()),
            before,
            "still at the source: {left:?}"
        );
        assert_eq!(tree(&self.a.root()), BTreeMap::new());
        let there: Vec<_> = games
            .iter()
            .map(|(id, _)| (id.clone(), self.ids[1].clone()))
            .collect();
        assert_eq!(self.games(), there);
        assert_clean(&self.b.root());
        // The next scan sees the same games.
        self.st.open_my_library(&mut |_| {}).unwrap();
        assert_eq!(self.games(), there);
        assert!(self.st.location_problems(&self.ids[0]).unwrap().is_empty());
    }

    fn assert_back(&self, before: &BTreeMap<String, u64>, games: &[(String, String)]) {
        assert_eq!(&tree(&self.a.root()), before);
        assert_eq!(tree(&self.b.root()), BTreeMap::new());
        assert_eq!(self.games(), games);
        assert_clean(&self.a.root());
    }
}

#[test]
#[ignore = "attaches disk images: scripts/dev/move-dmg.sh"]
fn move_and_undo_between_volumes() {
    let f = fixture("Undo", "APFS", "ExFAT", "80m", 24);
    let (before, games) = (tree(&f.a.root()), f.games());
    let rec = Arc::new(Recorder::default());
    f.start(rec.clone());
    let end = rec.end();
    assert_eq!(end.state, OrganizeJobState::Done, "{end:?}");
    assert_eq!(end.report.unwrap().moved, 3);
    f.assert_moved(&before, &games);

    f.st.organize_undo(&end.job.unwrap(), false).unwrap();
    f.assert_back(&before, &games);
}

#[test]
#[ignore = "attaches disk images: scripts/dev/move-dmg.sh"]
fn full_disk_pauses_then_resumes_after_freeing() {
    let f = fixture("Full", "APFS", "ExFAT", "80m", 30);
    let (before, games) = (tree(&f.a.root()), f.games());
    // Another program fills the disk once the first game is there.
    let filler = f.b.at.join("filler.bin");
    let path = filler.clone();
    let rec = Recorder::at(1, move |_| {
        let mut out = fs::File::create(&path).unwrap();
        let block = noise(9, MB);
        while out.write_all(&block).is_ok() {}
        // Room for part of the next game only.
        let _ = out.set_len(out.metadata().unwrap().len().saturating_sub(8 * MB as u64));
    });
    f.start(rec.clone());
    let end = rec.end();
    assert_eq!(end.state, OrganizeJobState::Paused, "{end:?}");
    let report = end.report.unwrap();
    assert_eq!(report.pause_reason, Some(ItemErrorKind::DiskFull));
    // Whatever did not finish is whole where it was.
    let left = tree(&f.a.root());
    assert!(left.keys().any(|k| k.contains("Folder Game")), "{left:?}");
    assert!(left.iter().all(|(k, h)| before[k] == *h));
    assert_clean(&f.b.root());

    fs::remove_file(&filler).unwrap();
    let end = f.resume(&end.job.unwrap());
    assert_eq!(end.state, OrganizeJobState::Done, "{end:?}");
    f.assert_moved(&before, &games);
}

#[test]
#[ignore = "attaches disk images: scripts/dev/move-dmg.sh"]
fn failed_verification_keeps_the_source() {
    /// Writes one wrong byte into the copy just before it is read back.
    fn corrupt(stage: CopyStage, path: &Path) -> Option<std::io::Error> {
        if stage == CopyStage::Verify && path.to_string_lossy().contains("[v65536]") {
            let mut f = fs::OpenOptions::new().write(true).open(path).unwrap();
            f.seek(SeekFrom::Start(MB as u64)).unwrap();
            f.write_all(b"not what was read").unwrap();
        }
        None
    }
    let f = fixture("Bad", "APFS", "ExFAT", "80m", 4);
    let before = tree(&f.a.root());
    // The hook is the worker thread's own.
    let rec = Recorder::at(0, |_| set_copy_fault(Some(corrupt)));
    f.start(rec.clone());
    let end = rec.end();
    let report = end.report.unwrap();
    assert_eq!((report.moved, report.failed), (2, 1), "{report:?}");
    assert!(report
        .items
        .iter()
        .any(|i| matches!(i.status, ItemStatus::Failed { .. })));
    // The game is whole at the source, with nothing of it at the
    // destination; the other two went.
    let left = tree(&f.a.root());
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(left.iter().all(|(k, h)| before[k] == *h));
    assert!(tree(&f.b.root()).keys().all(|k| k.starts_with("GBA/")));
    assert_clean(&f.b.root());
    let at_a = f.games().iter().filter(|(_, r)| *r == f.ids[0]).count();
    assert_eq!(at_a, 1);
}

/// The drive [`pull`] detaches.
static PULLED: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Pulls the drive when a file of the folder game is written there and not
/// yet read back.
fn pull(stage: CopyStage, path: &Path) -> Option<std::io::Error> {
    if stage == CopyStage::Verify && path.to_string_lossy().contains("[v0]") {
        if let Some(at) = PULLED.lock().unwrap().take() {
            assert!(detach(&at));
        }
    }
    None
}

/// Starts the move and pulls the second disk in the middle of the folder
/// game; the job that is left paused.
fn eject_halfway(f: &Fx, before: &BTreeMap<String, u64>) -> String {
    *PULLED.lock().unwrap() = Some(f.b.at.clone());
    let rec = Recorder::at(0, |_| set_copy_fault(Some(pull)));
    f.start(rec.clone());
    let end = rec.end();
    assert_eq!(end.state, OrganizeJobState::Paused, "{end:?}");
    assert_eq!(
        end.report.as_ref().unwrap().pause_reason,
        Some(ItemErrorKind::VolumeGone),
        "{end:?}"
    );
    let left = tree(&f.a.root());
    assert!(!left.is_empty());
    assert!(left.iter().all(|(k, h)| before[k] == *h));
    assert!(!f.b.at.exists(), "nothing was written where it was");
    end.job.unwrap()
}

#[test]
#[ignore = "attaches disk images: scripts/dev/move-dmg.sh"]
fn eject_halfway_then_reattach_resumes() {
    let f = fixture("Out", "APFS", "ExFAT", "80m", 24);
    let (before, games) = (tree(&f.a.root()), f.games());
    let job = eject_halfway(&f, &before);
    let away = f.st.organize_resume(&job, Arc::new(Recorder::default()));
    assert!(
        matches!(away, Err(IpcError::LocationOffline { .. })),
        "{away:?}"
    );
    assert_eq!(f.games().len(), 3, "no game is lost while it is away");

    f.b.attach();
    let end = f.resume(&job);
    assert_eq!(end.state, OrganizeJobState::Done, "{end:?}");
    f.assert_moved(&before, &games);
}

#[test]
#[ignore = "attaches disk images: scripts/dev/move-dmg.sh"]
fn eject_halfway_then_undo() {
    let f = fixture("Back", "APFS", "APFS", "80m", 24);
    let (before, games) = (tree(&f.a.root()), f.games());
    let job = eject_halfway(&f, &before);
    f.b.attach();
    f.st.organize_undo(&job, false).unwrap();
    f.assert_back(&before, &games);
}

#[test]
#[ignore = "attaches disk images: scripts/dev/move-dmg.sh"]
fn same_disk_rule_with_two_apfs_volumes() {
    let f = fixture("Same", "APFS", "APFS", "40m", 1);
    // A second folder of the second disk: it already has a location.
    let other = f.b.at.join("Otros");
    fs::create_dir_all(&other).unwrap();
    let taken = f.st.add_library_location(&other.display().to_string());
    assert!(
        matches!(&taken, Err(IpcError::DiskHasLocation { id, .. }) if *id == f.ids[1]),
        "{taken:?}"
    );
    // Another volume is another disk, also when both are images.
    let c = Disk::new("CMvSameC", "APFS", "1100m");
    f.st.add_library_location(&c.root().display().to_string())
        .unwrap();
    assert_eq!(f.st.library_home().unwrap().roots.len(), 3);
    // And a volume of the same container as one already used.
    assert!(diskutil_add_volume(&c.at, "CMvSameD"));
    let d = Path::new("/Volumes/CMvSameD/ROMs");
    fs::create_dir_all(d).unwrap();
    let added = f.st.add_library_location(&d.display().to_string());
    detach(Path::new("/Volumes/CMvSameD"));
    added.unwrap();
}

/// Adds an APFS volume to the container of the one at `at`.
fn diskutil_add_volume(at: &Path, name: &str) -> bool {
    let info = Command::new("diskutil")
        .args(["info", at.to_str().unwrap()])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&info.stdout).into_owned();
    let container = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("APFS Container:"))
        .map(|v| v.trim().to_string())
        .expect("an APFS container");
    Command::new("diskutil")
        .args(["apfs", "addVolume", &container, "APFS", name])
        .status()
        .is_ok_and(|s| s.success())
}
