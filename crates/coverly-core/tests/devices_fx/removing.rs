//! Taking games off a card, and the proof that no bytes are lost.
#![allow(dead_code)]

use std::collections::HashSet;
use std::path::Path;

use coverly_core::devices::copy::{set_copy_cut, CopyEnv, Step};
use coverly_core::devices::gather::Again;
use coverly_core::devices::keep::{list_kept, KeptFile};
use coverly_core::devices::removal::{plan_removal, RemovalPlan, RemovalQuery};
use coverly_core::devices::remove::{remove_games_from, RemovalReport};
use coverly_core::devices::DeviceError;

use crate::copying::{Copying, File};
use crate::devices_fx::{tree, Entry};

/// Reads the card again, as when it is connected.
pub fn look(c: &mut Copying) {
    c.d = c.p.f.db.device(&c.d.id).unwrap();
    let d = c.d.clone();
    c.p.read(&d);
    c.p.gather(&d, Again::Changed);
}

/// A card with `there`, beside a library with `own`.
pub fn with(own: &[File], there: &[File]) -> Copying {
    let mut c = Copying::new(own, there);
    look(&mut c);
    c
}

/// A card with all of `own`, copied by Coverly.
pub fn copied(own: &[File]) -> Copying {
    let mut c = Copying::new(own, &[]);
    c.copy();
    look(&mut c);
    c
}

/// Games that no test takes off: a card that loses most of what it had is
/// asked for.
pub const REST: &str = "roms/gb/";

pub fn rest() -> Vec<(String, Vec<u8>)> {
    let one = |n: usize| {
        (
            format!("{REST}Rest {n}.gb"),
            crate::devices_fx::noise(2000 + n),
        )
    };
    (0..12).map(one).collect()
}

/// The games that the card has, but for [`rest`].
pub fn ids(c: &Copying) -> Vec<String> {
    let mut query = (c.p.f.db.conn())
        .prepare(
            "SELECT id FROM device_games WHERE missing_since IS NULL
               AND rel_path NOT LIKE 'roms/gb/%' ORDER BY rel_path",
        )
        .unwrap();
    let ids = query.query_map([], |r| r.get(0)).unwrap();
    ids.map(Result::unwrap).collect()
}

pub fn plan_as(c: &Copying, ids: &[String], only_known: bool) -> Result<RemovalPlan, DeviceError> {
    let q = RemovalQuery {
        systems: &c.p.systems,
        resolver: &c.p.f.fake,
        roots: &c.roots(),
        data_dir: &c.data(),
        only_known,
        cancel: &c.p.cancel,
    };
    let device = c.p.f.db.device(&c.d.id).unwrap();
    plan_removal(&c.p.f.db, &device, &c.card(), ids, &q)
}

/// The plan of all that is there. It writes nothing anywhere.
pub fn plan(c: &Copying) -> RemovalPlan {
    let before = (tree(&c.card()), tree(&c.data()));
    let plan = plan_as(c, &ids(c), false).unwrap();
    assert_eq!((tree(&c.card()), tree(&c.data())), before);
    plan
}

pub fn try_remove(c: &mut Copying, plan: &RemovalPlan) -> Result<RemovalReport, DeviceError> {
    let leave = c.try_leave()?;
    c.with(|db, env: &CopyEnv| remove_games_from(db, leave, plan, env))
}

/// Whether two names that differ in their capitals are two files here. They
/// are on Linux, where the tests of two such games always run.
pub fn tells_capitals(c: &Copying) -> bool {
    let (one, two) = (c.p.path("case"), c.p.path("CASE"));
    std::fs::write(&one, b"").unwrap();
    let tells = !two.exists();
    std::fs::remove_file(one).unwrap();
    assert!(tells || !cfg!(target_os = "linux"));
    tells
}

/// Takes all that is there off the card.
pub fn remove(c: &mut Copying) -> RemovalReport {
    let plan = plan(c);
    try_remove(c, &plan).unwrap()
}

/// The same, killed at the time `n` of `step`. `false`: it got to its end.
pub fn cut(c: &mut Copying, step: Step, n: usize) -> bool {
    let plan = plan(c);
    set_copy_cut(Some((step, n)));
    let done = try_remove(c, &plan);
    set_copy_cut(None);
    done.is_err()
}

pub fn kept(c: &Copying) -> Vec<KeptFile> {
    let jobs = list_kept(&c.data(), &c.roots()).unwrap();
    jobs.into_iter().flat_map(|k| k.files).collect()
}

/// What a system keeps on a disk by itself, and writes when it likes.
const OF_THE_SYSTEM: [&str; 5] = [
    ".fseventsd",
    ".Spotlight-V100",
    ".Trashes",
    "System Volume Information",
    "lost+found",
];

/// The bytes of all the files of a folder, without the ones that a system keeps
/// at the top of a disk: it writes them again when the disk comes back.
pub fn contents(dir: &Path) -> HashSet<Vec<u8>> {
    if !dir.is_dir() {
        return HashSet::new();
    }
    (tree(dir).into_iter())
        .filter(|(name, _)| !OF_THE_SYSTEM.contains(&name.split('/').next().unwrap()))
        .filter_map(|(_, e)| match e {
            Entry::File { bytes, .. } => Some(bytes),
            _ => None,
        })
        .collect()
}

/// Everything that the user had on the card is still in some of the places
/// where it may be.
pub fn nothing_is_lost(c: &Copying, had: &HashSet<Vec<u8>>, when: &str) {
    let mut has = contents(&c.card());
    has.extend(contents(&c.data().join("devices-kept")));
    if c.p.root().is_dir() {
        has.extend(contents(&c.p.root()));
    }
    // The list of before is there, and only a list: a game is never.
    let is_list = |b: &Vec<u8>| b.starts_with(b"<gameList>");
    let backups = contents(&c.data().join("backups"));
    has.extend(backups.into_iter().filter(is_list));
    let lost: Vec<String> = (had.iter().filter(|b| !has.contains(*b)))
        .map(|b| {
            let start = String::from_utf8_lossy(&b[..b.len().min(40)]).into_owned();
            format!("{} bytes: {start:?}", b.len())
        })
        .collect();
    assert!(lost.is_empty(), "{when}: nowhere: {lost:#?}");
}
