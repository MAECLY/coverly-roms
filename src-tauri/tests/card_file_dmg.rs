//! A card's own file on real file systems (devices spec V45, V46): FAT32 and
//! exFAT disk images with the system's own volume resolver. No twins of the
//! Finder's, a full card, one that is locked and one pulled while it writes.
//!
//! macOS only and ignored by default (it attaches images); run with
//! `scripts/dev/card-file-dmg.sh`. The images and the folders they are
//! attached at live under `target/card-file-dmg/`, never in `/Volumes`.
#![cfg(target_os = "macos")]

#[path = "../../crates/coverly-core/tests/devices_fx/stuck.rs"]
mod stuck;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use coverly_core::devices::card_format::{CardId, Identity, IndexEntry};
use coverly_core::devices::card_store::{
    delete_all, peek, read_copies, write_identity, write_index, CardFileError, DiskCard, PeekState,
    Written,
};
use coverly_core::devices::evidence::Evidence;
use coverly_core::devices::watch::StorageWatch;
use coverly_core::devices::Lineage;
use coverly_core::volumes::OsVolumeResolver;
use stuck::during;

const TODAY: i64 = 20_000;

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

/// An image attached at a folder of ours; detached and deleted when dropped,
/// also when the test fails.
struct Card {
    dmg: PathBuf,
    at: PathBuf,
    /// The whole disk it is attached as.
    disk: Mutex<String>,
}

/// The whole disk that `hdiutil attach` says it made.
fn disk_of(out: &str) -> String {
    let first = out.split_whitespace().find(|w| w.starts_with("/dev/disk"));
    first.expect("a disk").to_string()
}

impl Card {
    /// `part`: the type of its partition. macOS mounts a FAT32 only in one
    /// that says so.
    fn new(name: &str, part: &str, newfs: &[&str]) -> Card {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/card-file-dmg");
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let card = Card {
            dmg: dir.join(format!("{name}.dmg")),
            at: dir.join(name),
            disk: Mutex::default(),
        };
        let _ = fs::remove_file(&card.dmg);
        fs::create_dir_all(&card.at).unwrap();
        assert!(!card.is_attached(), "{} is taken", card.at.display());
        let dmg = card.dmg.to_str().unwrap();
        let made = [
            "create",
            "-quiet",
            "-layout",
            "MBRSPUD",
            "-partitionType",
            part,
            "-size",
            "64m",
            dmg,
        ];
        assert!(run("hdiutil", &made).is_some());
        let out = run("hdiutil", &["attach", "-nomount", dmg]).unwrap();
        let device = (out.lines())
            .filter_map(|l| l.split_whitespace().next())
            .find(|d| d.starts_with("/dev/disk") && d.ends_with("s1"))
            .expect("a partition")
            .to_string();
        let formatted = run(newfs[0], &[&newfs[1..], &[device.as_str()]].concat());
        assert!(run("hdiutil", &["detach", "-quiet", &device]).is_some());
        assert!(formatted.is_some());
        card.attach(&[]);
        card
    }

    /// It has a disk of its own.
    fn is_attached(&self) -> bool {
        use std::os::unix::fs::MetadataExt;
        let dev = |p: &Path| fs::metadata(p).map(|m| m.dev()).ok();
        during("asking if it is mounted", || {
            dev(&self.at) != dev(self.at.parent().unwrap())
        })
    }

    /// One that was just pulled may need a moment to come back.
    fn attach(&self, more: &[&str]) {
        let start = Instant::now();
        let (at, dmg) = (self.at.to_str().unwrap(), self.dmg.to_str().unwrap());
        let args = [&["attach", "-nobrowse", "-mountpoint", at], more, &[dmg]].concat();
        loop {
            if let Some(out) = run("hdiutil", &args) {
                *self.disk.lock().unwrap() = disk_of(&out);
                if self.is_attached() {
                    return;
                }
            }
            assert!(start.elapsed() < Duration::from_secs(20), "never mounted");
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// The whole disk goes, as when a card is pulled. The system may refuse
    /// at first while somebody writes on it.
    fn detach(&self) {
        let start = Instant::now();
        let disk = self.disk.lock().unwrap().clone();
        let pull = || run("hdiutil", &["detach", "-force", &disk]).is_some();
        while !pull() && Path::new(&disk).exists() {
            assert!(start.elapsed() < Duration::from_secs(20), "never left");
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn store(&self) -> DiskCard<'static> {
        DiskCard::to_write(
            &self.at,
            StorageWatch::of(&OsVolumeResolver, &self.at).unwrap(),
        )
    }

    /// The names in the folder, and any twin beside it.
    fn names(&self) -> Vec<String> {
        let list = |dir: &Path| -> Vec<String> {
            let Ok(entries) = fs::read_dir(dir) else {
                return Vec::new();
            };
            (entries.map(|e| e.unwrap().file_name().into_string().unwrap())).collect()
        };
        let mut all = list(&self.at.join(".coverly"));
        all.extend(
            (list(&self.at).into_iter()).filter(|n| n.contains("coverly") && n != ".coverly"),
        );
        all.sort();
        all
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        if self.is_attached() {
            run(
                "hdiutil",
                &["detach", "-quiet", "-force", self.at.to_str().unwrap()],
            );
        }
        let _ = fs::remove_file(&self.dmg);
        let _ = fs::remove_dir(&self.at);
    }
}

fn cards(kind: &str) -> Vec<Card> {
    vec![
        Card::new(
            &format!("{kind}-fat32"),
            "Windows_FAT_32",
            &["newfs_msdos", "-F", "32", "-c", "1", "-v", "CARDFAT"],
        ),
        Card::new(
            &format!("{kind}-exfat"),
            "Windows_NTFS",
            &["newfs_exfat", "-v", "CARDEXFAT"],
        ),
    ]
}

/// `n` games; `round` changes what is known of each.
fn games(n: usize, round: usize) -> Vec<IndexEntry> {
    (0..n)
        .map(|i| IndexEntry {
            path: format!("ROMS/GBA/Game {i:05}.gba"),
            size: 1_000 + i as u64,
            mtime_ns: 1_704_110_400_000_000_000,
            day: TODAY,
            system: "gba".into(),
            folder: None,
            items: vec![Evidence::Prefix {
                crc32: ((i * 7_919 + round) as u32).wrapping_mul(0x9E37_79B9),
            }],
        })
        .collect()
}

fn identity(id: &CardId) -> Identity {
    Identity {
        id: id.clone(),
        total: Some(64_000_000),
        fat32: Some(true),
        os: "macos".into(),
    }
}

fn write(
    card: &Card,
    id: &CardId,
    known: &mut Option<Lineage>,
    files: &[IndexEntry],
) -> Result<(), CardFileError> {
    let name = card.at.file_name().unwrap().display();
    during(format!("writing on {name}"), || {
        let mut store = card.store();
        write_identity(&mut store, &identity(id))?;
        let written = write_index(&mut store, id, known.as_ref(), files, TODAY)?;
        if let Written::New { line, .. } = written {
            *known = Some(line);
        }
        Ok(())
    })
}

fn newest(card: &Card, id: &CardId) -> Option<Vec<IndexEntry>> {
    let name = card.at.file_name().unwrap().display();
    let copies = during(format!("reading {name}"), || {
        read_copies(&DiskCard::to_read(&card.at), Some(id), TODAY)
    });
    copies.newest.map(|(_, index)| index.files)
}

#[test]
#[ignore = "attaches disk images"]
fn it_leaves_only_its_three_files_and_then_nothing() {
    for card in cards("plain") {
        let (id, mut known) = (CardId::random(), None);
        for round in 0..4 {
            write(&card, &id, &mut known, &games(500, round)).unwrap();
            let mut names = vec!["card.coverly", "index-a.coverly"];
            if round > 0 {
                names.push("index-b.coverly");
            }
            assert_eq!(card.names(), names, "{}", card.at.display());
            assert_eq!(newest(&card, &id), Some(games(500, round)));
        }
        // It is there after it leaves and comes back.
        card.detach();
        card.attach(&[]);
        assert_eq!(peek(&card.at).state, PeekState::Ok);
        assert_eq!(newest(&card, &id), Some(games(500, 3)));
        assert_eq!(delete_all(&mut card.store()), Ok(true));
        assert!(!card.at.join(".coverly").exists());
        assert_eq!(card.names(), Vec::<String>::new());
    }
}

#[test]
#[ignore = "attaches disk images"]
fn a_full_card_keeps_its_good_copy() {
    for card in cards("full") {
        let (id, mut known) = (CardId::random(), None);
        write(&card, &id, &mut known, &games(100, 0)).unwrap();
        // All but the last 100 KB.
        let block = vec![7_u8; 64 * 1024];
        let free = || {
            let r = OsVolumeResolver;
            coverly_core::volumes::VolumeResolver::space(&r, &card.at)
                .unwrap()
                .free
        };
        let mut n = 0;
        while free() > 100 * 1024 + block.len() as u64 {
            fs::write(card.at.join(format!("full{n}.bin")), &block).unwrap();
            n += 1;
        }
        let before = card.names();
        let refused = write(&card, &id, &mut known, &games(40_000, 1));
        assert_eq!(refused, Err(CardFileError::Full), "{}", card.at.display());
        assert_eq!(card.names(), before);
        assert_eq!(newest(&card, &id), Some(games(100, 0)));
    }
}

#[test]
#[ignore = "attaches disk images"]
fn a_locked_card_is_not_written() {
    for card in cards("locked") {
        let (id, mut known) = (CardId::random(), None);
        write(&card, &id, &mut known, &games(100, 0)).unwrap();
        card.detach();
        card.attach(&["-readonly"]);
        let refused = write(&card, &id, &mut known, &games(100, 1));
        assert_eq!(refused, Err(CardFileError::ReadOnly));
        assert_eq!(delete_all(&mut card.store()), Err(CardFileError::ReadOnly));
        assert_eq!(newest(&card, &id), Some(games(100, 0)));
    }
}

#[test]
#[ignore = "attaches disk images"]
fn one_pulled_while_it_writes_has_a_good_copy() {
    for card in cards("pulled") {
        let (id, mut known) = (CardId::random(), None);
        write(&card, &id, &mut known, &games(8_000, 0)).unwrap();
        for wait in [15, 40, 70, 110, 190] {
            let writes = AtomicUsize::new(0);
            let error = std::thread::scope(|s| {
                let writer = s.spawn(|| {
                    for round in 1.. {
                        let files = games(8_000, wait * 1_000 + round);
                        if let Err(e) = write(&card, &id, &mut known, &files) {
                            return e;
                        }
                        writes.store(round, Ordering::Relaxed);
                    }
                    unreachable!()
                });
                while writes.load(Ordering::Relaxed) == 0 {
                    std::thread::sleep(Duration::from_millis(1));
                }
                std::thread::sleep(Duration::from_millis(wait as u64));
                card.detach();
                writer.join().unwrap()
            });
            assert!(
                matches!(error, CardFileError::Left | CardFileError::Failed),
                "{error:?}"
            );
            // Nothing was written in the folder that is left in its place.
            let left = during("listing the folder it was at", || {
                fs::read_dir(&card.at).unwrap().count()
            });
            assert_eq!(left, 0);
            card.attach(&[]);
            let found = newest(&card, &id);
            assert!(found.is_some_and(|f| f.len() == 8_000), "after {wait} ms");
            // What was written last may not be what is there: start from it.
            let copies = during("reading what it has", || {
                read_copies(&DiskCard::to_read(&card.at), Some(&id), TODAY)
            });
            known = copies.newest.map(|(_, index)| index.head.line);
            eprintln!(
                "{}: pulled after {} writes: {error}",
                card.at.file_name().unwrap().display(),
                writes.load(Ordering::Relaxed)
            );
        }
    }
}
