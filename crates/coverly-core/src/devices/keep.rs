//! What leaves a card and the library is not known to have is kept on the
//! computer first (devices spec V33), in `devices-kept/<device>/<job>`. A
//! manifest beside it is enough to put it back. It never empties by itself.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use super::card_io::{create_new, open_past_memory, pour, read_back, sync_names, Broke, Sums};
use super::copy::{act, Act, Step};
use super::journal::DeviceTag;
use super::lease::StorageLease;
use super::{inside, DeviceError};
use crate::library::is_new_id;
use crate::write::{device_lines, mtime_ns, rename_noclobber, safe_file_name, valid_job_id};

const FOLDER: &str = "devices-kept";
const MANIFEST: &str = "manifest.json";
const MANIFEST_TEMP: &str = ".manifest.tmp";
/// A manifest of ten thousand files is a tenth of this.
const LARGEST: u64 = 64 << 20;

/// Where the library had the same bytes when a file was kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Elsewhere {
    pub root_id: String,
    pub rel_path: String,
    pub size: u64,
    pub mtime_ns: i64,
}

impl Elsewhere {
    /// The file is still there, as it was.
    pub(super) fn path(&self, roots: &HashMap<String, PathBuf>) -> Option<PathBuf> {
        let path = inside(roots.get(&self.root_id)?, &self.rel_path).ok()?;
        let meta = fs::metadata(&path).ok().filter(fs::Metadata::is_file)?;
        let date = meta.modified().map_or(0, mtime_ns);
        (meta.len() == self.size && date == self.mtime_ns).then_some(path)
    }
}

/// What the console said of a game in its list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptLine {
    /// The folder of its system on the card.
    pub dir: String,
    /// Its path as the list has it: `./A.gba`.
    pub rom: String,
    /// Its whole `<game>`.
    pub text: String,
}

/// A file that is about to be kept.
#[derive(Clone, Debug)]
pub struct NewKept {
    /// Where it is on the card, from its folder.
    pub place: String,
    pub title: String,
    pub system: String,
    /// Its game in the library.
    pub game: Option<String>,
    /// The place of its game in the job.
    pub item: usize,
    pub list_entry: Option<KeptLine>,
    pub elsewhere: Option<Elsewhere>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptFile {
    /// Its name in the folder of the job.
    pub name: String,
    pub place: String,
    pub size: u64,
    /// Of the file on the card.
    pub mtime_ns: i64,
    pub crc32: String,
    pub sha1: String,
    pub title: String,
    pub system: String,
    pub game: Option<String>,
    pub item: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_entry: Option<KeptLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<Elsewhere>,
    /// No other copy of it is known now.
    #[serde(skip)]
    pub only_copy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Manifest {
    tag: DeviceTag,
    files: Vec<KeptFile>,
}

/// Why a file was not kept. Then it stays on the card.
#[derive(Debug)]
pub enum KeepFail {
    /// The file of the card cannot be read.
    Card(io::Error),
    /// The computer has no room, or cannot write.
    Computer(io::Error),
    /// The computer does not have what was written.
    NotKept,
    Stopped,
    Kill,
}

fn computer(e: io::Error) -> KeepFail {
    KeepFail::Computer(e)
}

fn at(step: Step, path: &Path) -> Result<(), KeepFail> {
    match act(step, path) {
        Act::Go => Ok(()),
        Act::Kill => Err(KeepFail::Kill),
        Act::Fail(e) => Err(computer(e)),
    }
}

fn broke(e: Broke) -> KeepFail {
    match e {
        Broke::From(e) => KeepFail::Card(e),
        Broke::To(e) => computer(e),
        Broke::Stopped => KeepFail::Stopped,
    }
}

/// `None`: there is no manifest.
fn read_manifest(dir: &Path) -> io::Result<Option<Manifest>> {
    let path = dir.join(MANIFEST);
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && m.len() <= LARGEST => {}
        Ok(_) => return Err(ErrorKind::InvalidData.into()),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }
    Ok(Some(serde_json::from_slice(&fs::read(path)?)?))
}

/// The old one or the new one is whole at any moment.
fn write_manifest(dir: &Path, manifest: &Manifest) -> io::Result<()> {
    let temp = dir.join(MANIFEST_TEMP);
    remove(&temp)?;
    let mut out = create_new(&temp)?;
    io::Write::write_all(&mut out, &serde_json::to_vec_pretty(manifest)?)?;
    out.sync_all()?;
    drop(out);
    fs::rename(&temp, dir.join(MANIFEST))?;
    sync_names(dir)
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The files of the folder of a job, but the manifest and what is half
/// written, with their sizes.
fn files_in(dir: &Path) -> io::Result<Vec<(String, u64)>> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        if name != MANIFEST && !name.starts_with('.') && e.file_type()?.is_file() {
            out.push((name, e.metadata()?.len()));
        }
    }
    out.sort();
    Ok(out)
}

/// The number that a name begins with.
fn number(name: &str) -> Option<u32> {
    name.split_once('-')?.0.parse().ok()
}

/// The folder where a job keeps files. It is made with the first one.
pub struct Keeper {
    dir: PathBuf,
    manifest: Manifest,
}

impl Keeper {
    /// An error: there is a manifest there that cannot be read, and it is not
    /// written over.
    pub fn open(data_dir: &Path, tag: DeviceTag, job: &str) -> io::Result<Keeper> {
        if !valid_job_id(job) || !is_new_id(&tag.device) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let dir = data_dir.join(FOLDER).join(&tag.device).join(job);
        let before = read_manifest(&dir)?.map_or(Vec::new(), |m| m.files);
        let manifest = Manifest { tag, files: before };
        Ok(Keeper { dir, manifest })
    }

    /// Where the kept file `name` is, if it is there with its size.
    pub(super) fn has(&self, name: &str, size: u64) -> Option<PathBuf> {
        let is_named = self.manifest.files.iter().any(|f| f.name == name);
        let path = is_named.then(|| inside_job(&self.dir, name))??;
        let meta = fs::metadata(&path).ok()?;
        (meta.len() == size).then_some(path)
    }

    /// Keeps the file `from` of the card. When it returns, its bytes were
    /// read back from the disk of the computer, and the manifest names it.
    pub fn add(
        &mut self,
        from: &Path,
        new: NewKept,
        cancel: &AtomicBool,
    ) -> Result<KeptFile, KeepFail> {
        let meta = fs::symlink_metadata(from).map_err(KeepFail::Card)?;
        let (size, date) = (meta.len(), meta.modified().map_or(0, mtime_ns));
        fs::create_dir_all(&self.dir).map_err(computer)?;
        let there = files_in(&self.dir).map_err(computer)?;
        let base = new.place.rsplit('/').next().unwrap_or(&new.place);
        let base = safe_file_name(base).unwrap_or_else(|_| "file".into());

        // A run that was cut may have kept it already.
        let named: HashMap<&str, &str> = (self.manifest.files.iter())
            .map(|f| (&*f.name, &*f.place))
            .collect();
        let is_it = |name: &str| match named.get(name) {
            Some(place) => *place == new.place,
            None => name.split_once('-').is_some_and(|(_, rest)| rest == base),
        };
        let again: Vec<&String> = (there.iter())
            .filter(|(name, len)| *len == size && is_it(name))
            .map(|(name, _)| name)
            .collect();
        let mut kept = None;
        if !again.is_empty() {
            let own = read_back(from, cancel).map_err(broke)?;
            for name in again {
                match read_back(&self.dir.join(name), cancel) {
                    Ok(sums) if sums == own => {
                        kept = Some((name.clone(), sums));
                        break;
                    }
                    Err(Broke::Stopped) => return Err(KeepFail::Stopped),
                    _ => {}
                }
            }
        }
        let (name, sums) = match kept {
            Some(kept) => kept,
            None => {
                let used = (there.iter().map(|(name, _)| &**name)).chain(named.keys().copied());
                let n = used.filter_map(number).max().map_or(1, |n| n + 1);
                // The number may make it too long.
                let name = safe_file_name(&format!("{n}-{base}")).map_err(|_| KeepFail::NotKept)?;
                let sums = self.write(from, &name, cancel)?;
                (name, sums)
            }
        };
        at(Step::Kept, &self.dir)?;

        let file = KeptFile {
            name,
            place: new.place,
            size: sums.size,
            mtime_ns: date,
            crc32: sums.crc32,
            sha1: sums.sha1,
            title: new.title,
            system: new.system,
            game: new.game,
            item: new.item,
            list_entry: new.list_entry,
            elsewhere: new.elsewhere,
            only_copy: false,
        };
        let mut next = self.manifest.clone();
        match next.files.iter_mut().find(|f| f.name == file.name) {
            Some(before) => *before = file.clone(),
            None => next.files.push(file.clone()),
        }
        write_manifest(&self.dir, &next).map_err(computer)?;
        self.manifest = next;
        at(Step::Manifest, &self.dir)?;
        Ok(file)
    }

    fn write(&self, from: &Path, name: &str, cancel: &AtomicBool) -> Result<Sums, KeepFail> {
        let temp = self.dir.join(".file.tmp");
        remove(&temp).map_err(computer)?;
        let done = self.write_as(from, &temp, &self.dir.join(name), cancel);
        if done.is_err() && !matches!(done, Err(KeepFail::Kill)) {
            let _ = remove(&temp);
        }
        done
    }

    fn write_as(
        &self,
        from: &Path,
        temp: &Path,
        to: &Path,
        cancel: &AtomicBool,
    ) -> Result<Sums, KeepFail> {
        let mut source = open_past_memory(from).map_err(KeepFail::Card)?;
        let mut out = create_new(temp).map_err(computer)?;
        at(Step::Temp, temp)?;
        let mut killed = false;
        let mut through = |_| match act(Step::Part, temp) {
            Act::Go => Ok(()),
            Act::Fail(e) => Err(e),
            Act::Kill => {
                killed = true;
                Err(io::Error::other("killed"))
            }
        };
        let poured = pour(&mut source, Some(&mut out), cancel, &mut through);
        if killed {
            return Err(KeepFail::Kill);
        }
        let sums = poured.map_err(broke)?;
        at(Step::Written, temp)?;
        out.sync_all().map_err(computer)?;
        drop(out);
        at(Step::Flushed, temp)?;
        let back = read_back(temp, cancel).map_err(|e| match e {
            Broke::From(e) => computer(e),
            e => broke(e),
        })?;
        at(Step::ReadBack, temp)?;
        if back != sums {
            return Err(KeepFail::NotKept);
        }
        rename_noclobber(temp, to).map_err(computer)?;
        at(Step::Named, to)?;
        sync_names(&self.dir).map_err(computer)?;
        // The folders above may be new too.
        for dir in self.dir.ancestors().skip(1).take(3) {
            sync_names(dir).map_err(computer)?;
        }
        Ok(sums)
    }
}

/// A file of the folder `dir` of a job, by the name that a manifest says.
fn inside_job(dir: &Path, name: &str) -> Option<PathBuf> {
    let plain = !name.contains(['/', '\\']) && !name.starts_with('.') && name != MANIFEST;
    let path = plain.then(|| inside(dir, name).ok())??;
    let meta = fs::symlink_metadata(&path).ok()?;
    meta.is_file().then_some(path)
}

/// What a job keeps on the computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeptJob {
    pub job: String,
    pub device: String,
    /// `None`: its manifest cannot be read.
    pub tag: Option<DeviceTag>,
    pub files: Vec<KeptFile>,
    /// The ones that the manifest names and are not there.
    pub lost: Vec<KeptFile>,
    /// The ones that no manifest names, and their sizes: nobody knows what
    /// they are.
    pub unnamed: Vec<(String, u64)>,
    pub unreadable: bool,
    /// Its job did not end.
    pub paused: bool,
}

impl KeptJob {
    pub fn bytes(&self) -> u64 {
        let named = self.files.iter().map(|f| f.size);
        named
            .chain(self.unnamed.iter().map(|(_, size)| *size))
            .sum()
    }
}

/// The folders of the jobs that keep something: the device, the job, and
/// where it is.
fn folders(data_dir: &Path) -> io::Result<Vec<(String, String, PathBuf)>> {
    let dirs = |of: &Path| -> io::Result<Vec<(String, PathBuf)>> {
        let mut out = Vec::new();
        for e in fs::read_dir(of)? {
            let e = e?;
            if e.file_type()?.is_dir() {
                out.push((e.file_name().to_string_lossy().into_owned(), e.path()));
            }
        }
        Ok(out)
    };
    let devices = match dirs(&data_dir.join(FOLDER)) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        devices => devices?,
    };
    let mut out = Vec::new();
    for (device, path) in devices.into_iter().filter(|(id, _)| is_new_id(id)) {
        let jobs = dirs(&path)?
            .into_iter()
            .filter(|(job, _)| valid_job_id(job));
        out.extend(jobs.map(|(job, path)| (device.clone(), job, path)));
    }
    // The ids of the jobs begin with their date.
    out.sort_by(|a, b| b.1.cmp(&a.1));
    Ok(out)
}

/// The jobs that have files kept: their journals stay with them. What cannot
/// be looked at may have some.
pub(crate) fn jobs_with_files(data_dir: &Path) -> io::Result<HashSet<String>> {
    let has = |dir: &Path| files_in(dir).map_or(true, |files| !files.is_empty());
    let folders = folders(data_dir)?.into_iter();
    Ok(folders
        .filter(|(.., dir)| has(dir))
        .map(|(_, job, _)| job)
        .collect())
}

/// All that is kept, the newest job first. `roots`: the locations that are
/// connected, that may have another copy.
pub fn list_kept(
    data_dir: &Path,
    roots: &HashMap<String, PathBuf>,
) -> Result<Vec<KeptJob>, DeviceError> {
    let mut out = Vec::new();
    for (device, job, dir) in folders(data_dir)? {
        let kept = kept_in(data_dir, roots, device, job, &dir)?;
        if !(kept.files.is_empty() && kept.unnamed.is_empty() && kept.lost.is_empty()) {
            out.push(kept);
        }
    }
    Ok(out)
}

/// The files that any job keeps with that size and that SHA-1, as their
/// manifests say.
pub(super) fn kept_like(data_dir: &Path, size: u64, sha1: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for (.., dir) in folders(data_dir).unwrap_or_default() {
        let files = read_manifest(&dir).ok().flatten().map(|m| m.files);
        for f in files.into_iter().flatten() {
            if (f.size, &*f.sha1) == (size, sha1) {
                out.extend(inside_job(&dir, &f.name));
            }
        }
    }
    out
}

/// What `job` keeps, if it is something.
pub(super) fn kept_of(
    data_dir: &Path,
    roots: &HashMap<String, PathBuf>,
    job: &str,
) -> Result<Option<(KeptJob, PathBuf)>, DeviceError> {
    let found = folders(data_dir)?.into_iter().find(|(_, j, _)| j == job);
    found
        .map(|(device, job, dir)| Ok((kept_in(data_dir, roots, device, job, &dir)?, dir)))
        .transpose()
}

fn kept_in(
    data_dir: &Path,
    roots: &HashMap<String, PathBuf>,
    device: String,
    job: String,
    dir: &Path,
) -> Result<KeptJob, DeviceError> {
    let manifest = read_manifest(dir);
    let unreadable = manifest.is_err();
    let (tag, named) = match manifest {
        Ok(Some(m)) => (Some(m.tag), m.files),
        _ => (None, Vec::new()),
    };
    let names: HashSet<String> = named.iter().map(|f| f.name.clone()).collect();
    let is_there = |f: &KeptFile| {
        let path = inside_job(dir, &f.name);
        path.is_some_and(|p| p.metadata().is_ok_and(|m| m.len() == f.size))
    };
    let (mut files, lost): (Vec<KeptFile>, Vec<KeptFile>) = named.into_iter().partition(is_there);
    for f in &mut files {
        f.only_copy = !(f.elsewhere.as_ref()).is_some_and(|e| e.path(roots).is_some());
    }
    let mut unnamed = files_in(dir)?;
    unnamed.retain(|(name, _)| !names.contains(name) || lost.iter().any(|f| f.name == *name));
    // One that is not there any more ended, or was undone whole.
    let paused = device_lines(data_dir, &job).is_ok_and(|lines| !lines.complete);
    Ok(KeptJob {
        job,
        device,
        tag,
        files,
        lost,
        unnamed,
        unreadable,
        paused,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Emptied {
    pub files: usize,
    pub bytes: u64,
}

/// Deletes for good what `jobs` keep. The ones that no other copy is known
/// of, and the ones that nobody knows what they are, stay unless `also_only`.
/// [`DeviceError::Busy`]: one of them did not end, and nothing goes.
pub fn empty_kept(
    library_dir: &Path,
    data_dir: &Path,
    roots: &HashMap<String, PathBuf>,
    jobs: &[String],
    also_only: bool,
) -> Result<Emptied, DeviceError> {
    let mut leases: HashMap<String, StorageLease> = HashMap::new();
    let mut found = Vec::new();
    for job in jobs {
        let Some((kept, dir)) = kept_of(data_dir, roots, job)? else {
            continue;
        };
        // An undo may be reading them.
        if let Some(tag) = &kept.tag {
            if !leases.contains_key(&tag.storage) {
                let lease = StorageLease::take(library_dir, &tag.storage)?;
                leases.insert(tag.storage.clone(), lease);
            }
        }
        found.push((job, dir));
    }
    // As they are now that nobody else changes them.
    let mut now = Vec::new();
    for (job, dir) in found {
        if let Some((kept, _)) = kept_of(data_dir, roots, job)? {
            if kept.paused {
                return Err(DeviceError::Busy { job: job.clone() });
            }
            now.push((kept, dir));
        }
    }
    let mut out = Emptied::default();
    for (kept, dir) in now {
        let mut gone = HashSet::new();
        let named = (kept.files.iter()).filter(|f| also_only || !f.only_copy);
        let unnamed = kept.unnamed.iter().filter(|_| also_only);
        let going = named
            .map(|f| (&f.name, f.size))
            .chain(unnamed.map(|(name, size)| (name, *size)));
        for (name, size) in going {
            let Some(path) = inside_job(&dir, name) else {
                continue;
            };
            remove(&path)?;
            gone.insert(name.clone());
            (out.files, out.bytes) = (out.files + 1, out.bytes + size);
        }
        if files_in(&dir)?.is_empty() {
            for name in [MANIFEST, MANIFEST_TEMP, ".file.tmp"] {
                remove(&dir.join(name))?;
            }
            // Only if nothing else is in them.
            let _ = fs::remove_dir(&dir);
            let _ = dir.parent().map(fs::remove_dir);
        } else if let (Some(mut manifest), false) = (read_manifest(&dir)?, gone.is_empty()) {
            manifest.files.retain(|f| !gone.contains(&f.name));
            write_manifest(&dir, &manifest)?;
        }
    }
    Ok(out)
}
