//! Copies to a device on real disks of each format (devices spec V28, V32,
//! V44): pulled out while they are written, changed for another one, full,
//! locked, and giving errors; and what each format does with names, dates and
//! permissions.
//!
//! Ignored by default: the disks are image files, that a script makes and
//! takes out. Linux: `scripts/dev/device-copy-loop.sh` (CI only, as root).
//! macOS: `scripts/dev/card-file-dmg.sh`. Windows:
//! `scripts/dev/device-copy-vhd.ps1` (CI only). Which formats each system is
//! tried with is in docs/04-architecture/devices.md.
#![cfg(any(unix, windows))]

#[path = "devices_fx/bringing.rs"]
mod bringing;
#[path = "devices_fx/changing.rs"]
mod changing;
#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "devices_fx/formats.rs"]
mod formats;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;
#[path = "devices_fx/removing.rs"]
mod removing;
#[path = "devices_fx/stuck.rs"]
mod stuck;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use copying::{at_each, each_kind, once_at, png, Copying, File};
use coverly_core::devices::bring_job::BringPaused;
use coverly_core::devices::change::Order;
use coverly_core::devices::copy::{set_copy_cut, Act, CopyReport, CopyWhy, Paused, Step};
use coverly_core::devices::leave::ask_to_write;
use coverly_core::devices::plan::LeftOut;
use coverly_core::devices::put_back::{resume_removal, undo_removal};
use coverly_core::devices::resume::resume_copy;
use coverly_core::devices::undo::{undo_copy, DeviceUndo};
use coverly_core::devices::DeviceError;
use coverly_core::volumes::{OsVolumeResolver, VolumeResolver};
use devices_fx::noise;
use removing::{contents, look, nothing_is_lost, plan_as, try_remove};
use stuck::during;

/// The formats that the scripts can make, and the smallest disk of each (MB).
const FORMATS: [(&str, u32); 12] = [
    ("fat32", 64),
    ("exfat", 64),
    ("ntfs", 64),
    ("ntfs3", 64),
    ("ntfs-3g", 64),
    ("ext4", 64),
    ("btrfs", 256),
    ("xfs", 320),
    ("f2fs", 256),
    ("hfs+", 64),
    ("apfs", 64),
    ("apfs-cs", 64),
];

/// The formats of this run: `COVERLY_IMAGES_KINDS`, with commas. One that
/// nobody knows is an error, and so is one that the script cannot make.
fn kinds() -> Vec<&'static str> {
    let asked = std::env::var("COVERLY_IMAGES_KINDS").unwrap_or_else(|_| "fat32,exfat".into());
    let known = |k: &str| (FORMATS.iter().map(|(f, _)| *f)).find(|f| *f == k.trim());
    let kinds = asked
        .split(',')
        .map(|k| known(k).unwrap_or_else(|| panic!("what format is {k:?}?")));
    kinds.collect()
}

/// `Two` and `TWO` are two files.
fn tells_capitals(kind: &str) -> bool {
    !matches!(kind, "fat32" | "exfat" | "ntfs" | "hfs+" | "apfs")
}

/// It keeps who a file is of, and who may write on it.
fn has_owners(kind: &str) -> bool {
    !matches!(kind, "fat32" | "exfat") && !kind.starts_with("ntfs")
}

/// `COVERLY_IMAGES_TOOL new NAME KIND MB | put NAME AT [ro] | pull NAME | break NAME`
fn tool(args: &[&str]) {
    let tool = std::env::var("COVERLY_IMAGES_TOOL").expect("run it with its script");
    let out = during(format!("disk {args:?}"), || {
        let mut command = match tool.ends_with(".ps1") {
            true => {
                let mut pwsh = Command::new("pwsh");
                pwsh.args(["-NoProfile", "-NonInteractive", "-File", &tool]);
                pwsh
            }
            false => Command::new(tool),
        };
        command.args(args).output().unwrap()
    });
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {said}");
}

/// A disk of ours, in or out.
struct Disk {
    name: String,
    put: Cell<bool>,
}

impl Disk {
    fn new(name: &str, kind: &str, mb: u32) -> Rc<Disk> {
        let least = FORMATS.iter().find(|(k, _)| *k == kind).unwrap().1;
        let mb = mb.max(least);
        tool(&["new", name, kind, &mb.to_string()]);
        Rc::new(Disk {
            name: name.into(),
            put: Cell::new(false),
        })
    }

    fn put(&self, at: &Path) {
        tool(&["put", &self.name, at.to_str().unwrap()]);
        self.put.set(true);
    }

    fn put_locked(&self, at: &Path) {
        tool(&["put", &self.name, at.to_str().unwrap(), "ro"]);
        self.put.set(true);
    }

    /// It goes as a card that is pulled: what was not flushed is lost.
    fn pull(&self) {
        tool(&["pull", &self.name]);
        self.put.set(false);
    }

    /// From now on it answers everything with an error.
    #[cfg(target_os = "linux")]
    fn fail(&self) {
        tool(&["break", &self.name]);
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        if self.put.get() && !std::thread::panicking() {
            self.pull();
        }
    }
}

/// Twenty games of its own: enough to know the card by them.
fn stock() -> Vec<(String, Vec<u8>)> {
    (0..20)
        .map(|i| (format!("roms/gba/Stock {i:02}.gba"), noise(700 + i)))
        .collect()
}

fn borrowed(files: &[(String, Vec<u8>)]) -> Vec<File<'_>> {
    files.iter().map(|(r, b)| (&**r, b.clone())).collect()
}

/// A card on a real disk. The disk goes before the folder it is on.
struct Card {
    disk: Rc<Disk>,
    c: Copying,
    /// The `._` files that a Mac put beside what this test wrote there.
    doubles: Vec<String>,
}

impl Card {
    fn of(disk: Rc<Disk>, c: Copying) -> Card {
        let doubles = doubles_of(&c.card());
        Card { disk, c, doubles }
    }

    fn new(name: &str, kind: &str, own: &[File]) -> Card {
        Card::with(name, kind, own, &[])
    }

    /// With the games `more` on it too.
    fn with(name: &str, kind: &str, own: &[File], more: &[File]) -> Card {
        Card::of_size(64, name, kind, own, more)
    }

    fn of_size(mb: u32, name: &str, kind: &str, own: &[File], more: &[File]) -> Card {
        let (disk, stock) = (Disk::new(&format!("{name}-{kind}"), kind, mb), stock());
        let there = [&borrowed(&stock)[..], more].concat();
        let c = Copying::on(own, &there, |at| {
            fs::create_dir_all(at).unwrap();
            disk.put(at);
        });
        flush(&c.card());
        Card::of(disk, c)
    }

    fn at(&self) -> PathBuf {
        self.c.card()
    }

    /// The files and folders of its games, and the rest that is not of the
    /// system.
    fn tree(&self) -> BTreeMap<String, Option<Vec<u8>>> {
        let mut tree = games_of(&self.at());
        tree.retain(|name, _| !is_double(name));
        tree
    }

    /// It is pulled at the first `step` of what `f` does, and put back.
    fn pulled_at<R>(&mut self, step: Step, what: &str, f: impl FnOnce(&mut Copying) -> R) -> R {
        let disk = self.disk.clone();
        let w = once_at(step, 0, move |_| {
            disk.pull();
            Act::Go
        });
        let done = during(what, || f(&mut self.c));
        drop(w);
        assert!(!self.disk.put.get(), "{what}: it was not pulled");
        // Nothing was written in the folder where it was mounted.
        assert!(is_empty(&self.at()), "{what}");
        self.disk.put(&self.at());
        done
    }

    fn resume(&mut self) -> CopyReport {
        let (job, leave) = (self.c.job_id(), self.c.leave());
        self.c
            .with(|db, env| resume_copy(db, leave, &job, env).unwrap())
    }

    fn undo(&mut self) -> DeviceUndo {
        let (job, leave) = (self.c.job_id(), self.c.leave());
        self.c
            .with(|db, env| undo_copy(db, leave, &job, false, env).unwrap())
    }

    /// Every game of the plan is there, byte for byte, and no leftover.
    fn has(&self, wanted: &[(PathBuf, PathBuf)]) {
        for (from, to) in wanted {
            assert!(fs::read(from).unwrap() == fs::read(to).unwrap(), "{to:?}");
        }
        self.clean();
    }

    fn clean(&self) {
        let tree = self.tree();
        assert_eq!(tree.keys().find(|n| n.contains(".coverly-")), None);
        let mut doubles = doubles_of(&self.at());
        doubles.retain(|d| !self.doubles.contains(d));
        assert!(doubles.is_empty(), "{doubles:?}");
    }

    fn wanted(&self) -> Vec<(PathBuf, PathBuf)> {
        let plan = self.c.plan();
        (plan.games.iter().flat_map(|g| &g.files))
            .map(|f| (self.c.p.root().join(&f.from), self.at().join(&f.to)))
            .collect()
    }
}

fn is_double(name: &str) -> bool {
    name.contains("/._")
}

fn doubles_of(card: &Path) -> Vec<String> {
    let all = games_of(card).into_keys();
    all.filter(|n| is_double(n)).collect()
}

fn games_of(card: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![card.join("roms")];
    while let Some(dir) = dirs.pop() {
        for e in fs::read_dir(&dir).unwrap() {
            let path = e.unwrap().path();
            let name = path.strip_prefix(card).unwrap().display().to_string();
            let name = if cfg!(windows) {
                name.replace('\\', "/")
            } else {
                name
            };
            if path.is_dir() {
                out.insert(name, None);
                dirs.push(path);
            } else {
                out.insert(name, Some(fs::read(&path).unwrap()));
            }
        }
    }
    out
}

/// What a card had is on it for long: a pull does not lose it.
fn flush(card: &Path) {
    let mut names: Vec<PathBuf> = games_of(card).into_keys().map(|n| card.join(n)).collect();
    names.extend([card.join("roms"), card.to_path_buf()]);
    for path in names {
        // Windows flushes only what is open to write, and no folder.
        if cfg!(unix) || path.is_file() {
            let file = fs::File::options()
                .read(true)
                .write(cfg!(windows))
                .open(path);
            file.unwrap().sync_all().unwrap();
        }
    }
}

/// Of the folder where a disk was.
fn is_empty(at: &Path) -> bool {
    fs::read_dir(at).unwrap().next().is_none()
}

/// The program is killed at each of these, the disk stays.
#[test]
#[ignore = "needs disk images"]
fn copy_continue_and_undo_leave_it_as_it_was() {
    for kind in kinds() {
        let mut card = Card::new("whole", kind, &each_kind());
        let (before, wanted) = (card.tree(), card.wanted());
        for step in [Step::Part, Step::Ready, Step::Named, Step::Stored] {
            assert!(card.c.cut(step, 1), "{kind} {step:?}");
            let report = card.resume();
            assert_eq!((report.done.len(), report.left), (3, 0), "{kind} {step:?}");
            card.has(&wanted);
            // Undone, also after a cut.
            let (job, leave) = (card.c.job_id(), card.c.leave());
            set_copy_cut(Some((Step::Deleted, 1)));
            let cut = (card.c).with(|db, env| undo_copy(db, leave, &job, false, env));
            set_copy_cut(None);
            assert!(cut.is_err());
            let undone = card.undo();
            assert!(undone.changed.is_empty() && undone.paused.is_none());
            assert_eq!(card.tree(), before, "{kind} {step:?}");
        }
    }
}

/// What the journal calls done is on the disk, whole, when it comes back.
#[test]
#[ignore = "needs disk images"]
fn a_pull_in_the_middle_then_continue() {
    let steps = [
        Step::Temp,
        Step::Part,
        Step::Flushed,
        Step::Ready,
        Step::Named,
        Step::NamesFlushed,
        // Between two games.
        Step::Stored,
    ];
    for kind in kinds() {
        let mut card = Card::new("pulled", kind, &each_kind());
        let (at, before, wanted) = (card.at(), card.tree(), card.wanted());
        for step in steps {
            let what = format!("{kind} {step:?}");
            let disk = card.disk.clone();
            let w = once_at(step, 1, move |_| {
                disk.pull();
                Act::Go
            });
            let report = card.c.copy();
            drop(w);
            assert_eq!(report.paused, Some(Paused::Card), "{what}");
            // Nothing was written in the folder where it was mounted.
            assert!(is_empty(&at), "{what}");
            card.disk.put(&at);
            // Pulled again while it continues.
            let disk = card.disk.clone();
            let w = once_at(Step::Written, 0, move |_| {
                disk.pull();
                Act::Go
            });
            let again = card.resume();
            drop(w);
            if again.paused.is_some() {
                assert_eq!(again.paused, Some(Paused::Card), "{what}");
                assert!(is_empty(&at), "{what}");
                card.disk.put(&at);
            }
            let end = match again.paused {
                Some(_) => card.resume(),
                None => again,
            };
            assert_eq!((end.done.len(), end.left), (3, 0), "{what} {end:?}");
            assert!(end.gone.is_empty() && end.failed.is_empty(), "{what}");
            card.has(&wanted);
            // And while it is undone.
            let disk = card.disk.clone();
            let w = once_at(Step::Deleted, 1, move |_| {
                disk.pull();
                Act::Go
            });
            let undone = card.undo();
            drop(w);
            assert_eq!(undone.paused, Some(Paused::Card), "{what}");
            assert!(is_empty(&at), "{what}");
            card.disk.put(&at);
            assert_eq!(card.undo().paused, None, "{what}");
            assert_eq!(card.tree(), before, "{what}");
        }
    }
}

/// A card of a console that shows a picture beside its game.
fn with_covers(name: &str, kind: &str) -> Card {
    let (disk, stock) = (Disk::new(&format!("{name}-{kind}"), kind, 64), stock());
    let own = [
        ("gba/A.gba", noise(3000)),
        ("gba/B.gba", noise(4000)),
        ("gba/.media/A.png", png(250, 450)),
        ("gba/.media/B.png", png(60, 60)),
    ];
    let console = ("anbernic-stock", "roms");
    let c = Copying::of_on(console, &own, &borrowed(&stock), |at| {
        fs::create_dir_all(at).unwrap();
        disk.put(at);
    });
    flush(&c.card());
    Card::of(disk, c)
}

/// Two games and their two pictures, killed and pulled out at each step of
/// each of the four.
#[test]
#[ignore = "needs disk images"]
fn pictures_are_whole_or_not_there() {
    for kind in kinds() {
        let mut card = with_covers("covers", kind);
        let (at, before) = (card.at(), card.tree());
        let report = card.c.copy();
        assert_eq!((report.done.len(), report.pictures.len()), (2, 2));
        let whole = card.tree();
        let covers = whole.keys().filter(|n| n.ends_with(".png")).count();
        assert_eq!(covers, 2, "{:?}", whole.keys());
        assert_eq!(card.undo().pictures.len(), 2);
        assert_eq!(card.tree(), before, "{kind}");
        for n in 0..4 {
            for step in [Step::Part, Step::Ready, Step::Named, Step::Stored] {
                let what = format!("{kind} {step:?} {n}");
                assert!(card.c.cut(step, n), "{what}");
                let report = card.resume();
                let got = (report.done.len(), report.pictures.len(), report.left);
                assert_eq!(got, (2, 2, 0), "{what} {report:?}");
                assert_eq!(card.tree(), whole, "{what}");
                card.undo();
                assert_eq!(card.tree(), before, "{what}");

                let disk = card.disk.clone();
                let w = once_at(step, n, move |_| {
                    disk.pull();
                    Act::Go
                });
                let report = card.c.copy();
                drop(w);
                if card.disk.put.get() {
                    panic!("{what}: it was not pulled");
                }
                assert!(is_empty(&at), "{what}");
                card.disk.put(&at);
                if report.paused.is_some() {
                    assert_eq!(report.paused, Some(Paused::Card), "{what}");
                    let report = card.resume();
                    assert_eq!(report.left, 0, "{what} {report:?}");
                    assert_eq!(report.pictures_failed, vec![], "{what}");
                }
                assert_eq!(card.tree(), whole, "{what} pulled");
                card.undo();
                assert_eq!(card.tree(), before, "{what} pulled");
            }
        }
    }
}

/// A second disk with the same games, and the same id.
fn twin_of(card: &Card, name: &str, kind: &str) -> (Rc<Disk>, tempfile::TempDir) {
    let twin = Disk::new(&format!("{name}-{kind}"), kind, 64);
    let tmp = tempfile::TempDir::new().unwrap();
    twin.put(tmp.path());
    for (name, bytes) in card.tree() {
        let path = tmp.path().join(&name);
        match bytes {
            None => fs::create_dir_all(&path).unwrap(),
            Some(bytes) => {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, bytes).unwrap();
                let from = card.at().join(&name).metadata().unwrap();
                let file = fs::File::options().write(true).open(&path).unwrap();
                file.set_modified(from.modified().unwrap()).unwrap();
            }
        }
    }
    flush(tmp.path());
    twin.pull();
    (twin, tmp)
}

#[test]
#[ignore = "needs disk images"]
fn a_swap_on_the_same_path_writes_nothing() {
    for kind in kinds() {
        let mut card = Card::new("swapped", kind, &each_kind());
        let (at, before) = (card.at(), card.tree());
        for step in [Step::Part, Step::Stored] {
            let (twin, _tmp) = twin_of(&card, "twin", kind);
            let (disk, other, to) = (card.disk.clone(), twin.clone(), at.clone());
            let w = once_at(step, 0, move |_| {
                disk.pull();
                other.put(&to);
                Act::Go
            });
            let report = card.c.copy();
            drop(w);
            assert_eq!(report.paused, Some(Paused::Card), "{kind} {step:?}");
            assert_eq!(card.tree(), before, "{kind} {step:?}");
            // Nor can it go on there without asking which card it is.
            let refused = card.c.proven_leave().map(|_| ());
            assert!(matches!(refused, Err(DeviceError::AskAgain)), "{refused:?}");
            twin.pull();
            card.disk.put(&at);
            card.undo();
            assert_eq!(card.tree(), before, "{kind} {step:?}");
        }
    }
}

#[test]
#[ignore = "needs disk images"]
fn a_swap_behind_the_question_refuses_the_yes() {
    for kind in kinds() {
        let mut card = Card::new("asked", kind, &each_kind());
        let (at, before) = (card.at(), card.tree());
        let (twin, _tmp) = twin_of(&card, "asked-twin", kind);
        let asked = ask_to_write(&card.c.p.f.db, &card.c.storage(), &card.c.write_env()).unwrap();
        card.disk.pull();
        twin.put(&at);
        let said = (card.c).with(|db, env| asked.accept(db, &env.write, true).map(|_| ()));
        assert!(matches!(said, Err(DeviceError::AskAgain)), "{said:?}");
        assert_eq!(card.tree(), before);
        twin.pull();
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs disk images"]
fn errors_of_the_disk_pause_it() {
    for kind in kinds() {
        let mut card = Card::new("broken", kind, &each_kind());
        let (at, before, wanted) = (card.at(), card.tree(), card.wanted());
        for step in [Step::Part, Step::Named, Step::Stored] {
            let disk = card.disk.clone();
            let w = once_at(step, 1, move |_| {
                disk.fail();
                Act::Go
            });
            let report = card.c.copy();
            drop(w);
            let what = format!("{kind} {step:?} {report:?}");
            // Two of them close themselves: btrfs takes no more writes, and XFS
            // does not even answer, as a disk that left.
            let why = match kind {
                "btrfs" => vec![Paused::CardFailed, Paused::ReadOnly],
                "xfs" => vec![Paused::CardFailed, Paused::Card],
                _ => vec![Paused::CardFailed],
            };
            assert!(
                why.iter().any(|w| report.paused.as_ref() == Some(w)),
                "{what}"
            );
            card.disk.pull();
            card.disk.put(&at);
            let report = card.resume();
            assert_eq!((report.done.len(), report.left), (3, 0), "{what}");
            card.has(&wanted);
            card.undo();
            assert_eq!(card.tree(), before, "{what}");
        }
    }
}

/// Fills the disk with a file of the user.
fn fill(at: &Path) -> std::io::Error {
    let mut file = fs::File::create(at.join("photos.bin")).unwrap();
    // Never the disk of this computer, if the card would not be there.
    for size in [1 << 20, 512] {
        for _ in 0..4096 {
            if let Err(e) = file
                .write_all(&vec![7; size])
                .and_then(|()| file.sync_data())
            {
                if size == 512 {
                    return e;
                }
                break;
            }
            assert!(
                file.metadata().unwrap().len() < 400 << 20,
                "it is not the card"
            );
        }
    }
    panic!("it was not full");
}

#[test]
#[ignore = "needs disk images"]
fn a_full_card() {
    for kind in kinds() {
        let mut card = Card::new("full", kind, &each_kind());
        let (at, before, wanted) = (card.at(), card.tree(), card.wanted());
        // In the middle of a file, and between two games.
        for step in [Step::Temp, Step::Stored] {
            let to = at.clone();
            let w = once_at(step, usize::from(step == Step::Temp), move |_| {
                assert_eq!(fill(&to).kind(), ErrorKind::StorageFull);
                Act::Go
            });
            let report = card.c.copy();
            drop(w);
            let what = format!("{kind} {step:?} {report:?}");
            assert_eq!(report.paused, Some(Paused::Full), "{what}");
            card.clean();
            fs::remove_file(at.join("photos.bin")).unwrap();
            let report = card.resume();
            assert_eq!((report.done.len(), report.left), (3, 0), "{what}");
            card.has(&wanted);
            card.undo();
            assert_eq!(card.tree(), before, "{what}");
        }
    }
}

#[test]
#[ignore = "needs disk images"]
fn a_locked_card() {
    for kind in kinds() {
        let mut card = Card::new("locked", kind, &each_kind());
        let (at, before) = (card.at(), card.tree());
        let plan = card.c.plan();
        card.disk.pull();
        card.disk.put_locked(&at);
        assert_eq!(OsVolumeResolver.read_only(&at), Some(true));
        // One that does not say it, as some readers.
        match card.c.try_copy_of(&plan) {
            Ok(report) => assert_eq!(report.paused, Some(Paused::ReadOnly)),
            Err(e) => assert!(matches!(e, DeviceError::ReadOnly), "{e:?}"),
        }
        assert_eq!(card.tree(), before);
        card.disk.pull();
    }
}

/// Of more than 4 GB: FAT32 cannot have it, and exFAT gets it whole.
#[test]
#[ignore = "needs disk images"]
fn four_gigabytes() {
    const SIZE: u64 = (4 << 30) + 1_234_567;
    for kind in kinds() {
        let disk = Disk::new(&format!("big-{kind}"), kind, 5_000);
        let stock = stock();
        let c = Copying::on(&[("snes/Big.sfc", noise(5000))], &borrowed(&stock), |at| {
            fs::create_dir_all(at).unwrap();
            disk.put(at);
            // Before the library looks at it again: with a hole in the middle.
            let own = at.parent().unwrap().join("Card/R/snes/Big.sfc");
            let file = fs::File::options().write(true).open(own).unwrap();
            file.set_len(SIZE).unwrap();
        });
        let mut card = Card::of(disk, c);
        library_fx::rescan(&mut card.c.p.f, 2);
        let plan = card.c.plan();
        if kind == "fat32" {
            let why = &plan.left[0].why;
            assert!(matches!(why, LeftOut::TooBig { .. }), "{why:?}");
            assert!(plan.games.is_empty());
            continue;
        }
        let (before, wanted) = (card.tree(), card.wanted());
        let report = card.c.copy();
        assert_eq!((report.done.len(), report.paused), (1, None));
        assert!(same_bytes(&wanted[0].0, &wanted[0].1));
        assert_eq!(wanted[0].1.metadata().unwrap().len(), SIZE);
        assert_eq!(card.undo().undone.len(), 1);
        assert_eq!(card.tree(), before);
    }
}

fn same_bytes(a: &Path, b: &Path) -> bool {
    let (mut a, mut b) = (fs::File::open(a).unwrap(), fs::File::open(b).unwrap());
    let (mut x, mut y) = (vec![0; 1 << 22], vec![0; 1 << 22]);
    loop {
        let n = a.read(&mut x).unwrap();
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
        if n == 0 {
            return b.read(&mut y).unwrap() == 0;
        }
    }
}

#[test]
#[ignore = "needs disk images"]
fn names_and_case() {
    let long = format!("snes/{}.sfc", "Long name ".repeat(20).trim_end());
    let own: Vec<File> = vec![
        ("snes/Ñandú & Café (España).sfc", noise(3000)),
        ("snes/Ōkami [日本].sfc", noise(3001)),
        ("snes/What's up! #1.sfc", noise(3002)),
        (&long, noise(3003)),
        ("snes/Taken.sfc", noise(3004)),
    ];
    for kind in kinds() {
        let mut card = Card::new("names", kind, &own);
        let (at, wanted) = (card.at(), card.wanted());
        assert_eq!(wanted.len(), 5);
        let theirs = at.join("roms/snes/TAKEN.SFC");
        // In other case, and after the plan was made.
        let done = Cell::new(false);
        let to = theirs.clone();
        let w = at_each(move |step, _| {
            if matches!(step, Step::Folder | Step::Temp) && !done.replace(true) {
                fs::create_dir_all(to.parent().unwrap()).unwrap();
                fs::write(&to, b"theirs").unwrap();
            }
            Act::Go
        });
        let report = card.c.copy();
        drop(w);
        // Where they are two files, both fit.
        let beside = tells_capitals(kind);
        let done = 4 + usize::from(beside);
        assert_eq!(report.done.len(), done, "{kind} {report:?}");
        assert_eq!(report.failed.len(), 5 - done, "{kind} {report:?}");
        if !beside {
            assert_eq!(report.failed[0].1, CopyWhy::NameTaken);
        }
        assert_eq!(fs::read(&theirs).unwrap(), b"theirs");
        let ours: Vec<_> = (wanted.into_iter())
            .filter(|(from, _)| beside || !from.ends_with("Taken.sfc"))
            .collect();
        card.doubles
            .extend(doubles_of(&at).into_iter().filter(|d| d.contains("TAKEN")));
        card.has(&ours);
        assert_eq!(card.undo().undone.len(), done);
        assert_eq!(fs::read(&theirs).unwrap(), b"theirs");
    }
}

/// macOS puts one beside each file that it writes with attributes there.
#[test]
#[ignore = "needs disk images"]
fn no_dot_underscore_is_left() {
    for kind in kinds() {
        let mut card = Card::new("doubles", kind, &each_kind());
        assert_eq!(card.c.copy().done.len(), 3);
        card.clean();
        card.undo();
        card.clean();
    }
}

/// A game that only the card has, and one that the library has too: whatever
/// the moment of the pull, each is on the card, on the computer or in the
/// library, and undoing gives the card back.
#[test]
#[ignore = "needs disk images"]
fn a_pull_while_games_leave_loses_none() {
    const GONE: [&str; 2] = ["roms/gba/Mine.gba", "roms/gba/Shared.gba"];
    let steps = [
        Step::Kept,
        Step::Manifest,
        Step::SetAside,
        Step::LookedAgain,
        Step::Going,
        Step::Deleted,
        Step::Stored,
    ];
    for kind in kinds() {
        let shared = noise(70_000);
        let there = [(GONE[0], noise(90_000)), (GONE[1], shared.clone())];
        let mut card = Card::with("leaving", kind, &[("gba/Shared.gba", shared)], &there);
        let (before, had) = (card.tree(), contents(&card.at()));
        for step in steps {
            let what = format!("{kind} {step:?}");
            // What a run before kept says nothing of this one.
            let _ = fs::remove_dir_all(card.c.data().join("devices-kept"));
            look(&mut card.c);
            let ids: Vec<String> = {
                let conn = card.c.p.f.db.conn();
                let mut of =
                    (conn.prepare("SELECT id FROM device_games WHERE rel_path = ?1")).unwrap();
                let id = |rel: &str| of.query_row([rel], |r| r.get(0)).unwrap();
                GONE.map(id).to_vec()
            };
            let plan = plan_as(&card.c, &ids, false).unwrap();
            assert_eq!(plan.games.len(), 2, "{what} {plan:#?}");
            let report = card.pulled_at(step, &what, |c| try_remove(c, &plan).unwrap());
            nothing_is_lost(&card.c, &had, &what);
            assert!(report.paused.is_some(), "{what} {report:#?}");
            let (job, leave) = (card.c.job_id(), card.c.leave());
            let end = (card.c).with(|db, env| resume_removal(db, leave, &job, env));
            let end = end.unwrap();
            assert!(
                end.paused.is_none() && end.failed.is_empty(),
                "{what} {end:#?}"
            );
            nothing_is_lost(&card.c, &had, &what);
            card.clean();
            let left = card.tree();
            assert!(GONE.iter().all(|g| !left.contains_key(*g)), "{what}");
            // And while they come back.
            let leave = card.c.leave();
            let undone = card.pulled_at(Step::Named, &what, |c| {
                c.with(|db, env| undo_removal(db, leave, &job, false, env).unwrap())
            });
            nothing_is_lost(&card.c, &had, &what);
            assert!(undone.paused.is_some(), "{what} {undone:#?}");
            let undone = changing::undo(&mut card.c);
            assert!(
                undone.stays.is_empty() && undone.paused.is_none(),
                "{what} {undone:#?}"
            );
            assert_eq!(card.tree(), before, "{what}");
        }
    }
}

/// The same with the version of a game, in the two orders: with another name,
/// and with the same one.
#[test]
#[ignore = "needs disk images"]
fn a_pull_while_a_version_changes_loses_none() {
    const OLD: &str = "roms/gba/Game (USA).gba";
    let steps = [
        Step::Kept,
        Step::Manifest,
        Step::Part,
        Step::Ready,
        Step::SetAside,
        Step::Named,
        Step::Going,
        Step::Deleted,
        Step::Stored,
    ];
    for (way, own) in [
        ("both", "gba/Game (USA) (Rev 1).gba"),
        ("same-name", "gba/Game (USA).gba"),
    ] {
        for kind in kinds() {
            let (new, old) = (noise(120_000), noise(90_000));
            // A plan leaves 64 MB free: in a card of that size the two versions
            // would never be there at once.
            let (own_files, there) = ([(own, new.clone())], [(OLD, old.clone())]);
            let mut card = Card::of_size(256, way, kind, &own_files, &there);
            let (before, had) = (card.tree(), contents(&card.at()));
            for step in steps {
                let what = format!("{way} {kind} {step:?}");
                let _ = fs::remove_dir_all(card.c.data().join("devices-kept"));
                look(&mut card.c);
                let pair = "UPDATE device_games SET game_id = (SELECT id FROM games LIMIT 1),
                              relation = 'other-version', proof = 'full', whole = 'yes'
                            WHERE rel_path = ?1";
                assert_eq!(card.c.p.f.db.conn().execute(pair, [OLD]).unwrap(), 1);
                let plan = changing::plan_of(&card.c);
                assert_eq!(plan.changes.len(), 1, "{what} {plan:#?}");
                assert_eq!(plan.changes[0].order, Order::Both, "{what}");
                let report =
                    card.pulled_at(step, &what, |c| changing::try_change(c, &plan).unwrap());
                nothing_is_lost(&card.c, &had, &what);
                assert!(report.paused.is_some(), "{what} {report:#?}");
                let end = changing::go_on(&mut card.c);
                assert!(
                    end.paused.is_none() && end.failed.is_empty(),
                    "{what} {end:#?}"
                );
                nothing_is_lost(&card.c, &had, &what);
                card.clean();
                let there = card.tree();
                assert!(
                    there.get(&format!("roms/{own}")) == Some(&Some(new.clone())),
                    "{what}"
                );
                assert!(!there.values().any(|b| b.as_ref() == Some(&old)), "{what}");
                let undone = changing::undo(&mut card.c);
                assert!(
                    undone.stays.is_empty() && undone.paused.is_none(),
                    "{what} {undone:#?}"
                );
                assert_eq!(card.tree(), before, "{what}");
            }
        }
    }
}

/// The card is pulled while its games come to the library, and while that is
/// undone. Nothing is ever written on it, and the library keeps no half.
#[test]
#[ignore = "needs disk images"]
fn games_come_to_the_library_and_go_back() {
    for kind in kinds() {
        let each = bringing::each();
        let mut card = Card::with("bring", kind, &[], &borrowed(&each));
        let before = card.tree();
        let mut came: Vec<Vec<u8>> = before.values().flatten().cloned().collect();
        came.sort();
        let root = card.c.p.root();
        for step in [Step::Opened, Step::Written, Step::Done] {
            let what = format!("{kind} {step:?}");
            let report = card.pulled_at(step, &what, |c| bringing::try_bring(c).unwrap());
            assert_eq!(report.paused, Some(BringPaused::Card), "{what} {report:?}");
            assert!(card.tree() == before, "{what}");
            bringing::resume(&mut card.c);
            assert!(bringing::bodies(&root) == came, "{what}");
            assert!(card.tree() == before, "{what}");

            // Without the card the games stay, and with it they all go.
            let undone = card.pulled_at(Step::LookedAgain, &what, bringing::undo);
            assert!(!undone.waits.is_empty(), "{what} {undone:?}");
            let undone = bringing::undo(&mut card.c);
            assert!(
                undone.waits.is_empty() && undone.kept.is_empty(),
                "{what} {undone:?}"
            );
            assert!(bringing::bodies(&root).is_empty(), "{what}");
            assert!(card.tree() == before, "{what}");
            look(&mut card.c);
        }
    }
}
