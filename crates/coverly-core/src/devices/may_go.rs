//! Whether what came from a card to the library may be deleted from it
//! (devices spec V36). It may have been deleted from the card since: a file
//! goes only when its bytes were read, in this same run, somewhere else, and
//! that other file is looked at again right before.

use std::collections::{HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use super::card_io::{read_back, Broke, Sums};
use super::keep::kept_like;
use super::real_file;
use super::removal::{candidates, is_apart, Sought};
use super::watch::CardHold;
use super::DeviceError;
use crate::library::LibraryDb;
use crate::volumes::VolumeResolver;
use crate::write::{
    any_open, mtime_ns, name_key, remove_known, same_entry, Fingerprint, HeldDisks, Known,
};

/// A file that a job brought, or was bringing.
#[derive(Clone, Debug)]
pub(super) struct Came {
    pub target: PathBuf,
    /// On the card, from its folder.
    pub from: String,
    /// What it was when it came. `None`: the job stopped before it said so,
    /// and the file may be of somebody else.
    pub fp: Option<Fingerprint>,
}

/// Why a file stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stays {
    /// Nowhere else are those bytes.
    OnlyCopy,
    /// It is not as it came, or it is in use.
    Changed,
    /// It cannot be told whether the job made it.
    Unknown,
}

/// The answer for all the files of a game: one that stays keeps the others.
#[derive(Debug)]
pub(super) enum MayGo {
    Go(Vec<Going>),
    /// The file, and why.
    Stay(PathBuf, Stays),
    /// What may have them is not connected.
    Wait,
}

/// A file that may go, and where its bytes are.
#[derive(Debug)]
pub(super) struct Going {
    pub target: PathBuf,
    pub fp: Fingerprint,
    known: Known,
    proof: Proof,
}

#[derive(Debug)]
struct Proof {
    path: PathBuf,
    size: u64,
    mtime_ns: i64,
    /// Its disk, held since before it was read.
    disk: HeldDisks,
    on_card: bool,
}

/// The places where the bytes of a file may be.
pub(super) struct Places<'a> {
    pub resolver: &'a dyn VolumeResolver,
    /// The card that was identified, if it is there.
    pub card: Option<(&'a Path, &'a CardHold)>,
    pub data_dir: &'a Path,
    /// The folder of the location that the files are in.
    pub root: &'a Path,
    /// The locations that are connected.
    pub roots: &'a HashMap<String, PathBuf>,
    /// What came in the same import, by [`name_key`]: it may go too.
    pub brought: &'a HashSet<String>,
    pub cancel: &'a AtomicBool,
}

/// A file as it is now, read whole. `None`: it is not there, it is no plain
/// file, or it changed while it was read.
fn read(path: &Path, cancel: &AtomicBool) -> Result<Option<(Known, Sums)>, DeviceError> {
    let now = || -> io::Result<(u64, i64)> {
        let meta = std::fs::symlink_metadata(path)?;
        match meta.is_file() {
            true => Ok((meta.len(), meta.modified().map_or(0, mtime_ns))),
            false => Err(ErrorKind::InvalidInput.into()),
        }
    };
    let began = SystemTime::now();
    let Ok(before) = now() else { return Ok(None) };
    let sums = match read_back(path, cancel) {
        Ok(sums) => sums,
        Err(Broke::Stopped) => return Err(DeviceError::Cancelled),
        Err(Broke::From(_) | Broke::To(_)) => return Ok(None),
    };
    let crc32 = u32::from_str_radix(&sums.crc32, 16).ok();
    let same = now().is_ok_and(|after| after == before) && sums.size == before.0;
    Ok(crc32.filter(|_| same).map(|crc32| {
        let (len, mtime_ns) = before;
        let known = Known {
            len,
            mtime_ns,
            crc32,
            began,
        };
        (known, sums)
    }))
}

/// What the file `a` is, if `b` has the same bytes. Both are read now.
pub(super) fn same_bytes(
    a: &Path,
    b: &Path,
    cancel: &AtomicBool,
) -> Result<Option<Fingerprint>, DeviceError> {
    let (Some((known, a)), Some((_, b))) = (read(a, cancel)?, read(b, cancel)?) else {
        return Ok(None);
    };
    Ok((a == b).then(|| fp_of(&known)))
}

fn fp_of(known: &Known) -> Fingerprint {
    Fingerprint {
        size: known.len,
        mtime_ns: known.mtime_ns,
        crc32: Some(known.crc32),
    }
}

/// Whether the file at `path` has the bytes of `fp`, read now.
pub(super) fn is_as(
    path: &Path,
    fp: &Fingerprint,
    cancel: &AtomicBool,
) -> Result<bool, DeviceError> {
    Ok(read(path, cancel)?.is_some_and(|(now, _)| is_it(&now, fp)))
}

fn is_it(now: &Known, fp: &Fingerprint) -> bool {
    now.len == fp.size && fp.crc32.is_none_or(|crc| crc == now.crc32)
}

impl Places<'_> {
    /// Whether the files of a game may go, all of them or none. The ones that
    /// are not there are not asked about.
    pub fn may_go(&self, db: &LibraryDb, files: &[Came]) -> Result<MayGo, DeviceError> {
        let gone =
            |p: &Path| std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == ErrorKind::NotFound);
        let there: Vec<&Came> = files.iter().filter(|f| !gone(&f.target)).collect();
        let paths: Vec<PathBuf> = there.iter().map(|f| f.target.clone()).collect();
        if let Some(open) = paths.iter().find(|p| any_open([p.as_path()])) {
            return Ok(MayGo::Stay(open.clone(), Stays::Changed));
        }
        let mut going = Vec::with_capacity(there.len());
        let mut waits = false;
        for f in there {
            let Some((known, sums)) = read(&f.target, self.cancel)? else {
                return Ok(MayGo::Stay(f.target.clone(), Stays::Changed));
            };
            if f.fp.is_some_and(|fp| !is_it(&known, &fp)) {
                return Ok(MayGo::Stay(f.target.clone(), Stays::Changed));
            }
            let (proof, away) = self.proof(db, f, &sums)?;
            let Some(proof) = proof else {
                if away {
                    waits = true;
                    continue;
                }
                let why = match f.fp {
                    Some(_) => Stays::OnlyCopy,
                    None => Stays::Unknown,
                };
                return Ok(MayGo::Stay(f.target.clone(), why));
            };
            going.push(Going {
                target: f.target.clone(),
                fp: fp_of(&known),
                known,
                proof,
            });
        }
        Ok(match waits {
            true => MayGo::Wait,
            false => MayGo::Go(going),
        })
    }

    /// Another file with the bytes `sums` of `f`, and whether one may be where
    /// nobody can look now.
    fn proof(
        &self,
        db: &LibraryDb,
        f: &Came,
        sums: &Sums,
    ) -> Result<(Option<Proof>, bool), DeviceError> {
        if let Some((card, hold)) = self.card {
            let disk = HeldDisks::of(card, card);
            if let Ok((path, _)) = real_file(card, &f.from) {
                let found = self.at(&path, f, sums, disk, true)?;
                if found.is_some() && hold.still_there(self.resolver) {
                    return Ok((found, false));
                }
            }
            if !hold.still_there(self.resolver) {
                return Ok((None, true));
            }
        }
        let card_away = self.card.is_none();
        // Only the card says that an unfinished copy is the job's.
        if f.fp.is_none() {
            return Ok((None, card_away));
        }
        let name = (f.target.file_name().unwrap_or_default()).to_string_lossy();
        let sought = Sought {
            game: None,
            inner: None,
            name: &name,
            size: sums.size,
            crc32: Some(&sums.crc32),
        };
        let (others, away) = candidates(db, self.roots, &sought)?;
        for other in others {
            let Some(root) = self.roots.get(&other.root_id) else {
                continue;
            };
            let disk = HeldDisks::of(root, root);
            let Some(path) = other.path(self.roots) else {
                continue;
            };
            let is_mine = self.brought.contains(&name_key(&path.to_string_lossy()));
            if is_mine || !is_apart(self.resolver, root, self.root) {
                continue;
            }
            let found = self.at(&path, f, sums, disk, false)?;
            if found.is_some() {
                return Ok((found, false));
            }
        }
        for path in kept_like(self.data_dir, sums.size, &sums.sha1) {
            let disk = HeldDisks::of(self.data_dir, self.data_dir);
            let found = self.at(&path, f, sums, disk, false)?;
            if found.is_some() {
                return Ok((found, false));
            }
        }
        Ok((None, card_away || away))
    }

    /// `path`, if it is another file with those bytes.
    fn at(
        &self,
        path: &Path,
        f: &Came,
        sums: &Sums,
        disk: HeldDisks,
        on_card: bool,
    ) -> Result<Option<Proof>, DeviceError> {
        if same_entry(path, &f.target) {
            return Ok(None);
        }
        let found = read(path, self.cancel)?.filter(|(_, other)| other == sums);
        Ok(found.map(|(known, _)| Proof {
            path: path.to_path_buf(),
            size: known.len,
            mtime_ns: known.mtime_ns,
            disk,
            on_card,
        }))
    }

    /// Deletes `going` for `job`, if its bytes are still where they were read
    /// and it is as it was. `false`: it stays.
    pub fn take(&self, going: &Going, job: &str) -> io::Result<bool> {
        let p = &going.proof;
        let held = match self.card {
            Some((_, hold)) if p.on_card => hold.still_there(self.resolver),
            _ => !p.on_card,
        };
        let same = std::fs::symlink_metadata(&p.path).is_ok_and(|m| {
            m.is_file() && (m.len(), m.modified().map_or(0, mtime_ns)) == (p.size, p.mtime_ns)
        });
        if !held || !same || p.disk.still_there().is_err() || same_entry(&p.path, &going.target) {
            return Ok(false);
        }
        remove_known(&going.target, &going.known, job)
    }
}
