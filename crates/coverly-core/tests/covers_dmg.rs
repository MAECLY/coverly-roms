//! Moving pictures on real file systems (devices spec V18): FAT32 and exFAT
//! disk images. The undo gives the same tree, no twin of the Finder's is
//! left, and a card pulled halfway loses no picture.
//!
//! macOS only and ignored by default (it attaches images); run with
//! `scripts/dev/card-file-dmg.sh`. The images and the folders they are
//! attached at live under `target/card-file-dmg/`, never in `/Volumes`.
#![cfg(target_os = "macos")]

mod common;
#[path = "devices_fx/stuck.rs"]
mod stuck;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use coverly_core::art::misplaced::{move_covers, plan_covers, MovePlan, MovedCovers};
use coverly_core::art::resolve_art;
use coverly_core::profiles::{fit_to_root, Media};
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::systems::SystemDb;
use coverly_core::write::{undo_job, JournalTag, WriteError};
use tempfile::TempDir;

use common::{profile, write};
use stuck::during;

const PICTURES: usize = 300;

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = during(format!("{cmd} {args:?}"), || {
        Command::new(cmd).args(args).output().unwrap()
    });
    if !out.status.success() {
        eprintln!("{cmd} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Until it works: the system may be busy with a disk for a moment.
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// An image attached at a folder of ours; detached and deleted when dropped,
/// also when the test fails.
struct Card {
    dmg: PathBuf,
    at: PathBuf,
    /// The whole disk it is attached as.
    disk: String,
}

impl Card {
    /// `part`: the type of its partition. macOS mounts a FAT32 only in one
    /// that says so.
    fn new(name: &str, part: &str, newfs: &[&str]) -> Card {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/card-file-dmg");
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut card = Card {
            dmg: dir.join(format!("{name}.dmg")),
            at: dir.join(name),
            disk: String::new(),
        };
        let _ = fs::remove_file(&card.dmg);
        fs::create_dir_all(&card.at).unwrap();
        assert!(!card.is_attached(), "{} is taken", card.at.display());
        let dmg = card.dmg.to_str().unwrap().to_string();
        let shape = ["-layout", "MBRSPUD", "-partitionType", part, "-size", "64m"];
        let made = [&["create", "-quiet"][..], &shape, &[&dmg]].concat();
        assert!(run("hdiutil", &made).is_some());
        let out = run("hdiutil", &["attach", "-nomount", &dmg]).unwrap();
        let device = (out.lines())
            .filter_map(|l| l.split_whitespace().next())
            .find(|d| d.starts_with("/dev/disk") && d.ends_with("s1"))
            .expect("a partition")
            .to_string();
        let formatted = run(newfs[0], &[&newfs[1..], &[device.as_str()]].concat());
        assert!(run("hdiutil", &["detach", "-quiet", &device]).is_some());
        assert!(formatted.is_some());
        card.attach();
        card
    }

    fn is_attached(&self) -> bool {
        use std::os::unix::fs::MetadataExt;
        let dev = |p: &Path| fs::metadata(p).map(|m| m.dev()).ok();
        dev(&self.at) != dev(self.at.parent().unwrap())
    }

    fn attach(&mut self) {
        let (at, dmg) = (self.at.to_str().unwrap(), self.dmg.to_str().unwrap());
        let args = ["attach", "-nobrowse", "-mountpoint", at, dmg];
        let mut disk = None;
        until("never mounted", || {
            if let Some(out) = run("hdiutil", &args) {
                let mut words = out.split_whitespace();
                disk = words.find(|w| w.starts_with("/dev/disk")).map(String::from);
            }
            self.is_attached()
        });
        self.disk = disk.expect("a disk");
    }

    /// The whole disk goes, as when a card is pulled.
    fn pull(&self) {
        until("never left", || {
            run("hdiutil", &["detach", "-force", &self.disk]).is_some()
                || !Path::new(&self.disk).exists()
        });
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        if self.is_attached() {
            let at = self.at.to_str().unwrap();
            run("hdiutil", &["detach", "-quiet", "-force", at]);
        }
        let _ = fs::remove_file(&self.dmg);
        let _ = fs::remove_dir(&self.at);
    }
}

/// Two cards filled by an earlier version.
fn cards(kind: &str) -> Vec<Card> {
    let fat = ["newfs_msdos", "-F", "32", "-c", "1", "-v", "CARDFAT"];
    let exfat = ["newfs_exfat", "-v", "CARDEXFAT"];
    let cards = vec![
        Card::new(&format!("{kind}-fat32"), "Windows_FAT_32", &fat),
        Card::new(&format!("{kind}-exfat"), "Windows_NTFS", &exfat),
    ];
    for card in &cards {
        for i in 0..PICTURES {
            write(&card.at, &format!("ROMs/a2600/Game {i:03}.a26"), "rom");
            write(&card.at, &picture("a2600", i), &bytes(i));
        }
    }
    cards
}

fn picture(folder: &str, i: usize) -> String {
    format!("downloaded_media/{folder}/covers/Game {i:03}.png")
}

fn bytes(i: usize) -> String {
    format!("picture {i}").repeat(200)
}

fn plan(root: &Path) -> MovePlan {
    let db = SystemDb::builtin();
    let p = fit_to_root(&profile("esde"), root, &db);
    let scan = scan_library(root, &p, &db, &ScanOptions::default());
    plan_covers(root, &resolve_art(&scan, &p, &db, &Media::ALL))
}

fn go(
    root: &Path,
    data: &Path,
    plan: &MovePlan,
    progress: &mut dyn FnMut(usize),
) -> Result<MovedCovers, WriteError> {
    let cancel = AtomicBool::new(false);
    during("moving the pictures", || {
        move_covers(root, data, plan, JournalTag::default(), &cancel, progress)
    })
}

/// Every file and folder of ours; the system keeps some of its own at the
/// top of a disk.
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![root.join("ROMs"), root.join("downloaded_media")];
    while let Some(dir) = dirs.pop() {
        for e in fs::read_dir(&dir).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                out.insert(path.clone(), Vec::new());
                dirs.push(path);
            } else {
                out.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    out
}

#[test]
#[ignore = "attaches disk images"]
fn moving_and_undoing_gives_the_same_tree() {
    for card in cards("covers") {
        let data = TempDir::new().unwrap();
        let before = tree(&card.at);
        let done = go(&card.at, data.path(), &plan(&card.at), &mut |_| {}).unwrap();
        assert_eq!((done.moved, done.left.len()), (PICTURES, 0));
        let after = tree(&card.at);
        for i in 0..PICTURES {
            assert_eq!(
                after[&card.at.join(picture("atari2600", i))],
                bytes(i).as_bytes()
            );
        }
        let twin = |p: &&PathBuf| p.file_name().unwrap().to_string_lossy().starts_with("._");
        assert_eq!(after.keys().find(twin), None);
        undo_job(data.path(), &done.job.unwrap()).unwrap();
        assert_eq!(tree(&card.at), before, "{}", card.at.display());
    }
}

#[test]
#[ignore = "attaches disk images"]
fn one_pulled_halfway_loses_no_picture() {
    for mut card in cards("covers-pulled") {
        let data = TempDir::new().unwrap();
        let plan_before = plan(&card.at);
        let mut pulled = false;
        let done = go(&card.at, data.path(), &plan_before, &mut |n| {
            if n >= PICTURES / 2 && !pulled {
                pulled = true;
                card.pull();
            }
        });
        assert!(pulled);
        let all = done.as_ref().is_ok_and(|d| d.moved == PICTURES);
        assert!(!all, "it cannot have moved them all");
        // Nothing was written in the folder that is left in its place.
        assert_eq!(fs::read_dir(&card.at).unwrap().count(), 0);
        card.attach();
        let there = |folder: &str, i: usize| {
            fs::read(card.at.join(picture(folder, i))).is_ok_and(|b| b == bytes(i).as_bytes())
        };
        for i in 0..PICTURES {
            assert!(there("a2600", i) != there("atari2600", i), "picture {i}");
        }
        // The rest goes the next time it is asked.
        go(&card.at, data.path(), &plan(&card.at), &mut |_| {}).unwrap();
        for i in 0..PICTURES {
            assert!(there("atari2600", i), "picture {i}");
        }
    }
}
