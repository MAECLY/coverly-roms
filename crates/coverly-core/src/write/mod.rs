//! Writes into the library (spec §10, §16.10): never outside the root
//! (lexically and through symlinks), FAT/exFAT-safe names, temp file +
//! fsync + rename, an overwrite policy, backups of replaced files in the
//! app data dir, and a JSON-lines journal flushed per entry so a job can be
//! undone even after a crash. Never sets extended attributes and never uses
//! `fs::copy` (it copies xattrs on macOS, which makes `._*` files on FAT).
//! macOS still tags every file and folder a process creates with
//! `com.apple.provenance`, which user space cannot remove; on FAT/exFAT it
//! lands in a `._<name>` AppleDouble file, so the writer deletes the
//! sidecars of the paths it created (never one that was already there).
//!
//! Layout in the app data dir: journals `jobs/<job>.jsonl` (renamed
//! `<job>.undone.jsonl` after undo), what an undo of a library move put
//! back (`jobs/<job>.returned.jsonl`) and backups
//! `backups/<job>/<path relative to the library root>`.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use unicode_normalization::UnicodeNormalization;

use crate::devices::journal::{DeviceTag, GameStep, ListStep, OpenGame, OutStep, ReadyFile};
use crate::devices::pictures::ItemOf;
use crate::identify::hash::hex_upper;
use crate::time::{compact_utc, parse_compact_utc, rfc3339_utc};

mod beside;
pub(crate) mod bring;
mod disks;
mod filled;
#[cfg(windows)]
pub(crate) use disks::serial_number;
mod in_use;
mod noclobber;
mod transfer;
pub mod trash;
mod undo_log;
mod undo_organize;
pub(crate) use disks::Disks;
pub use disks::HeldDisks;
#[cfg(feature = "test-util")]
#[doc(hidden)]
pub use disks::{set_volume_hook, VolumeHook};
pub use filled::{filled_files, FilledFile};
pub(crate) use in_use::any_open;
use noclobber::is_cross_device;
pub(crate) use noclobber::{remove_dir, remove_file, rename_noclobber_indexed};
pub use noclobber::{rename_dir_noclobber, rename_noclobber, same_volume};
#[doc(hidden)]
pub use noclobber::{rename_dir_noclobber_using, rename_noclobber_using};
#[cfg(feature = "test-util")]
#[doc(hidden)]
pub use noclobber::{set_remove_fault, RemoveFault};
pub(crate) use transfer::crc_of;
#[cfg(feature = "test-util")]
#[doc(hidden)]
pub use transfer::set_copy_fault;
pub(crate) use transfer::{is_junk_name, mtime_ns, put_asides_back, same_entry, same_file};
pub(crate) use transfer::{remove_known, same_folder, Known};
pub use transfer::{Collision, CopyFault, CopyStage, DirOutcome, MoveOutcome};
pub(crate) use undo_log::{half_undone_jobs, half_undone_seen, Back, MoveTrace, There};
pub(crate) use undo_organize::file_matches_fp;
pub(crate) use undo_organize::same_mtime;

/// What to do when the target (or a case-insensitive twin) already exists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OverwritePolicy {
    /// Keep the existing file.
    #[default]
    Never,
    /// Back the existing file up in the app data dir, then replace it.
    Backup,
}

/// Result of one [`Writer::write`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum WriteOutcome {
    Created { path: PathBuf },
    Replaced { path: PathBuf, backup: PathBuf },
    SkippedExists { existing: PathBuf },
}

/// Result of one [`Writer::remove`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum RemoveOutcome {
    Removed {
        path: PathBuf,
        backup: PathBuf,
    },
    /// Nothing at the target.
    Missing,
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("refusing to write outside the library: {0}")]
    OutsideRoot(PathBuf),
    #[error("file name not valid on FAT/exFAT: {0}")]
    NameInvalid(String),
    #[error("write denied (read-only or no permission): {0}")]
    Denied(PathBuf),
    #[error("disk full")]
    DiskFull,
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("not a regular file: {0}")]
    NotAFile(PathBuf),
    #[error("cannot move across volumes: {0}")]
    CrossDevice(PathBuf),
    #[error("folder not empty: {0}")]
    NotEmpty(PathBuf),
    #[error("job journal is damaged: {0}")]
    Journal(String),
    /// An undo that did what it could: `done` files are back or gone, and
    /// `left` names the others, each with why. `open` are the ones to close
    /// first. The job is still there to be undone again.
    #[error(
        "undid {done} file(s) but could not undo {}; undo the job again to finish it",
        said_left(left)
    )]
    Unfinished {
        done: usize,
        left: Vec<(PathBuf, String)>,
        /// The first of `left`, when each of them only lacked leave to write.
        denied: Option<PathBuf>,
        open: Vec<PathBuf>,
    },
    /// What was copied to a device is undone with its card there, and by
    /// nothing else. It names the job.
    #[error("{0} copied games to a device: it is undone from that device")]
    DeviceJob(String),
    /// What was brought from a device goes on and is undone with that device
    /// looked at, and by nothing else. It names the job.
    #[error("{0} brought games from a device: that device says what can be undone")]
    NeedsDevice(String),
    /// A program has the file open, and what it writes in it would be lost.
    #[error("{0} is open in another program: close it")]
    InUse(PathBuf),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl WriteError {
    /// An undo that changed nothing because it may not write there was
    /// refused, not left halfway.
    fn or_denied(self) -> WriteError {
        match self {
            WriteError::Unfinished {
                done: 0,
                denied: Some(at),
                ..
            } => WriteError::Denied(at),
            e => e,
        }
    }
}

/// `2: <path> (<why>), <path> (<why>)`, on one line whatever the names hold.
fn said_left(left: &[(PathBuf, String)]) -> String {
    let names: Vec<String> = left
        .iter()
        .map(|(path, why)| format!("{} ({why})", path.display()).replace(char::is_control, " "))
        .collect();
    format!("{}: {}", names.len(), names.join(", "))
}

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Whether Windows takes `name` for a DOS device (`CON`, `nul.txt`,
/// `LPT9 .x`): the part before the first dot, trailing spaces dropped,
/// is one of the reserved names in any case.
pub(crate) fn is_dos_device_name(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    RESERVED.contains(&base.as_str())
}

/// A FAT/exFAT-safe version of `name`: control characters and
/// `< > : " / \ | ? *` become `_`, trailing spaces and dots are dropped,
/// DOS device names get a `_` prefix and the result fits in 255 bytes
/// (keeping a short extension). Empty results are refused.
pub fn safe_file_name(name: &str) -> Result<String, WriteError> {
    let mut s: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    while s.ends_with(' ') || s.ends_with('.') {
        s.pop();
    }
    if s.is_empty() {
        return Err(WriteError::NameInvalid(name.to_string()));
    }
    if is_dos_device_name(&s) {
        s.insert(0, '_');
    }
    if s.len() > 255 {
        let (stem, ext) = match s.rfind('.') {
            Some(i) if s.len() - i <= 10 => (s[..i].to_string(), s[i..].to_string()),
            _ => (s.clone(), String::new()),
        };
        let mut cut = 255 - ext.len();
        while !stem.is_char_boundary(cut) {
            cut -= 1;
        }
        s = format!("{}{}", &stem[..cut], ext);
    }
    Ok(s)
}

/// `target` if it lies strictly inside `root`: lexically (no `..`, no
/// other root) and on disk (the deepest existing ancestor resolves inside
/// the canonical root, and the target itself is not a symlink).
pub fn ensure_within(root: &Path, target: &Path) -> Result<PathBuf, WriteError> {
    let outside = || WriteError::OutsideRoot(target.to_path_buf());
    let rel = target.strip_prefix(root).map_err(|_| outside())?;
    if rel.as_os_str().is_empty() || rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(outside());
    }
    let canon_root = root.canonicalize()?;
    let mut probe = target.parent().ok_or_else(outside)?.to_path_buf();
    while fs::symlink_metadata(&probe).is_err() {
        probe = probe.parent().ok_or_else(outside)?.to_path_buf();
    }
    if !probe.canonicalize()?.starts_with(&canon_root) {
        return Err(outside());
    }
    if fs::symlink_metadata(target).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(outside());
    }
    Ok(target.to_path_buf())
}

/// `target` with its deepest existing ancestor resolved, when the rest of
/// it is plain names; `None` otherwise.
fn resolve_existing(target: &Path) -> Option<PathBuf> {
    let mut probe = target;
    let mut rest = Vec::new();
    while fs::symlink_metadata(probe).is_err() {
        rest.push(probe.file_name()?);
        probe = probe.parent()?;
    }
    if rest.is_empty() {
        // The target itself exists: resolve its parent only, so a
        // symlink target is still seen as one.
        rest.push(probe.file_name()?);
        probe = probe.parent()?;
    }
    let mut out = probe.canonicalize().ok()?;
    out.extend(rest.iter().rev());
    Some(out)
}

/// Whether `target` (lexically under `canon_root`, already resolved) still
/// resolves inside it on disk: its deepest existing ancestor resolves
/// inside the root, and the target itself is not a symlink.
fn within_resolved(canon_root: &Path, target: &Path) -> Result<bool, WriteError> {
    let mut probe = match target.parent() {
        Some(p) => p.to_path_buf(),
        None => return Ok(false),
    };
    while fs::symlink_metadata(&probe).is_err() {
        probe = match probe.parent() {
            Some(p) => p.to_path_buf(),
            None => return Ok(false),
        };
    }
    if !probe.canonicalize()?.starts_with(canon_root) {
        return Ok(false);
    }
    Ok(!fs::symlink_metadata(target).is_ok_and(|m| m.file_type().is_symlink()))
}

/// The first bytes of an AppleDouble file.
const APPLE_DOUBLE_MAGIC: [u8; 4] = [0x00, 0x05, 0x16, 0x07];

/// Deletes the AppleDouble files (`._*` regular files starting with the
/// AppleDouble magic) directly in `dir`; returns how many. Never recurses,
/// never touches anything else; errors only skip files.
pub fn clean_apple_doubles(dir: &Path) -> usize {
    let Ok(read) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in read.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("._") {
            continue;
        }
        let path = entry.path();
        let is_file = fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_file());
        let mut head = [0u8; 4];
        let magic = is_file
            && File::open(&path)
                .and_then(|mut f| io::Read::read_exact(&mut f, &mut head))
                .is_ok()
            && head == APPLE_DOUBLE_MAGIC;
        if magic && noclobber::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Whether `root` is on a removable volume by its mount point (macOS
/// `/Volumes/…`; Linux `/media`, `/run/media`, `/mnt`). Other systems: no.
pub fn on_removable_volume(root: &Path) -> bool {
    let prefixes: &[&str] = if cfg!(target_os = "macos") {
        &["/Volumes/"]
    } else if cfg!(target_os = "linux") {
        &["/media/", "/run/media/", "/mnt/"]
    } else {
        &[]
    };
    let text = root.to_string_lossy();
    prefixes.iter().any(|p| text.starts_with(p))
}

/// Upper-case hex SHA-1 of `bytes`.
pub fn sha1_hex(bytes: &[u8]) -> String {
    hex_upper(&Sha1::digest(bytes))
}

/// What a job did: fill art (and gamelists), organise a ROM pile, set
/// duplicate copies aside, or change a game's `Extras/` folder from the
/// game panel. Journals written before organise jobs existed have no
/// kind: fill. Builds older than duplicates cannot read a `"dedupe"`
/// header, so they list such a job as unreadable and never undo it by
/// halves. The same holds for `"extras"` in builds older than extras:
/// pruning reads that header as fill (`header_kind`), and its
/// `dir-removed` / `copied-in` ops read as unknown, so the whole job is
/// refused, never half undone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum JobKind {
    #[default]
    Fill,
    Organize,
    Dedupe,
    Extras,
    /// The system folders of a new library location (library A.2 D40):
    /// no entries, only `created_roots`. Older builds cannot read it and
    /// refuse the journal whole.
    Structure,
    /// Pictures moved to the folder the frontend reads (devices spec V18).
    /// Older builds refuse it whole too.
    Covers,
    /// Games copied to a device (block 4, C1a). Only its own undo touches
    /// the card ([`crate::devices::journal`]).
    Device,
    /// Games brought from a device to the library (block 4, D1). Only with
    /// that card identified can it go on or be undone
    /// ([`crate::devices::bring_job`]): its copies may be the only ones by
    /// now. Older builds refuse it whole.
    Bring,
}

/// The library location a journal's root is (library A.2 D45).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocationTag {
    pub library_id: String,
    pub root_id: String,
}

/// A disk as a job knew it, to know it again (storage spec S20).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskId {
    /// The volume's identity ([`crate::volumes::VolumeIdentity`]).
    pub id: String,
    /// It is only where the volume was mounted: any other disk there has
    /// the same one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub weak: bool,
    /// The number the file system gives the job's folder, where it has
    /// one. FAT gives the same ones on every card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<u64>,
    /// The number its volume got when it was formatted (Windows).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<u32>,
    /// When that folder was made, for a weak one that says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub born: Option<i64>,
    /// Some of the files a weak one had when the job began: what tells
    /// two of them apart. Read back without those that some job has moved
    /// since ([`list_jobs`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<SeenFile>,
}

/// A file of a disk without an identity, `path` below the job's folder
/// with `/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenFile {
    pub path: String,
    pub size: u64,
    pub mtime_ns: i64,
}

/// The disks of a job: the one of its root, and the one its files came
/// from when the job names another folder for them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobDisks {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<DiskId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<DiskId>,
    /// Where the copies that stay are, for a duplicates job that leaves
    /// them on other disks, by the folder of their location.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keepers: Vec<(PathBuf, DiskId)>,
    /// The emulator data folders the job may write in besides its root.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra: Vec<(PathBuf, DiskId)>,
}

impl JobDisks {
    /// Every disk with the folder it was at.
    fn weak_mut<'d>(
        &'d mut self,
        root: &'d Path,
        source: &'d Path,
    ) -> impl Iterator<Item = (&'d Path, &'d mut DiskId)> {
        let ends = [(root, self.root.as_mut()), (source, self.source.as_mut())];
        ends.into_iter()
            .filter_map(|(at, disk)| Some((at, disk?)))
            .chain(
                self.keepers
                    .iter_mut()
                    .chain(&mut self.extra)
                    .map(|(at, disk)| (at.as_path(), disk)),
            )
            .filter(|(_, disk)| disk.weak)
    }
}

/// Ties a journal to the user-visible job it is one location of, and to
/// its library location (library A.2 D30, D45). All optional: journals
/// of «Abrir carpeta» carry none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JournalTag {
    pub group: Option<String>,
    pub location: Option<LocationTag>,
    /// The disks it is about to write on: an undo or a resume does nothing
    /// on any other one, whatever the library says by then.
    pub disks: Option<JobDisks>,
    /// Those disks, held from before they were identified (not journaled).
    pub held: Option<HeldDisks>,
}

/// Enough of a file's state to tell, at undo time, whether it is still the
/// file the job left there, without re-reading multi-GB files: size and
/// modification time, plus the CRC-32 when the job computed one (copies).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fingerprint {
    pub size: u64,
    pub mtime_ns: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crc32: Option<u32>,
}

/// How a moved file got to its target: a rename on the same volume, or a
/// verified copy followed by deleting the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Via {
    Rename,
    Copy,
}

/// The header fields of a new job besides its root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JobMeta {
    pub kind: JobKind,
    /// Where an organise job takes files from (absolute); `None` means the
    /// job root.
    pub source_root: Option<PathBuf>,
    /// Target folders apply created before the job began (mods/cheats/
    /// translators spec D19), outermost first: undo removes them last,
    /// innermost first, when empty.
    pub created_roots: Vec<PathBuf>,
    /// Emulator data folders this job may write into (spec D17).
    pub extra_roots: Vec<PathBuf>,
    /// The library import this organise job carries out (library spec
    /// D23), if any.
    pub import: Option<crate::organize::ImportTag>,
    /// Where the manual identities and art choices the job rekeys live,
    /// when not in the job data folder (the app keeps them in its own
    /// data folder, apart from a custom backup location): undo puts them
    /// back there. `None` = the job data folder.
    pub overrides_dir: Option<PathBuf>,
    /// The job group and library location (library A.2).
    pub tag: JournalTag,
    /// The card of a [`JobKind::Device`] job.
    pub device: Option<DeviceTag>,
    /// `jobs/<job>.plan.json`, on the disk before the journal says that
    /// there is a job.
    pub plan: Option<Vec<u8>>,
}

/// One line of a job journal. Fields added after the first format are all
/// optional, so older journals parse unchanged; older builds ignore them.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum Line {
    Header {
        job: String,
        root: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_root: Option<PathBuf>,
        #[serde(default)]
        kind: JobKind,
        created_at: String,
        /// Target folders apply created before the job began (D19),
        /// outermost first.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        created_roots: Vec<PathBuf>,
        /// Emulator data folders this job may write into (D17).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        extra_roots: Vec<PathBuf>,
        /// The library import this job carries out (library spec D23).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        import: Option<crate::organize::ImportTag>,
        /// Where the identities and art choices the job rekeyed live,
        /// when not in the job data folder.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        overrides_dir: Option<PathBuf>,
        /// The user-visible job this journal is one location of (A.2 D30).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
        /// The library location the root is (A.2 D45).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        location: Option<LocationTag>,
        /// The disks of the root and of the source (storage spec S20).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        disks: Option<Box<JobDisks>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<Box<DeviceTag>>,
    },
    Entry {
        target: PathBuf,
        op: Op,
        /// SHA-1 of the bytes written (fill ops). Organise ops use `fp`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sha1: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fp: Option<Fingerprint>,
        /// Index of the plan item the entry belongs to (organise jobs).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item: Option<usize>,
        /// The number the file system gave the source of a rename: the line
        /// is written before the rename, and a source that is still there
        /// with it never left.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ino: Option<u64>,
        /// The saves of that name beside `target` before the item got there
        /// (library jobs). Journals of 0.5.2 and before do not say.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        beside: Vec<beside::Beside>,
    },
    Done,
}

// The organise ops are written by `Writer::move_file` / `copy_file` /
// `ensure_dir` and the override rewrite of `organize::apply`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum Op {
    Created,
    Replaced {
        backup: PathBuf,
    },
    Removed {
        backup: PathBuf,
    },
    /// `target` came from `from` (absolute, inside the source root).
    Moved {
        from: PathBuf,
        via: Via,
    },
    /// `target` is a copy of `from`; the source stays.
    Copied {
        from: PathBuf,
    },
    /// The job created the folder `target`.
    DirCreated,
    /// The folder `target` came from the folder `from` (absolute, inside
    /// the source root) by one rename on its volume (spec D25). Journaled
    /// before the rename with `fp` = the fingerprint of its tree; a
    /// folder copied across volumes is journaled per file instead.
    DirMoved {
        from: PathBuf,
    },
    /// A manual-override entry keyed by `from` was rekeyed to `to`.
    OverrideMoved {
        from: PathBuf,
        to: PathBuf,
    },
    /// The art choices keyed by `from` were rekeyed to `to` (art slots
    /// spec §6.4). Not readable by v0.5.x.
    ChoiceMoved {
        from: PathBuf,
        to: PathBuf,
    },
    /// `target` holds the entry `entry` of the archive `from` (absolute,
    /// inside the source root). Written twice, like a copied `Moved`: the
    /// intent (no `fp`) before the entry is decoded to the job temp file
    /// `temp` in `target`'s folder, and the completion (`fp` with the CRC
    /// computed while decoding) once the temp was renamed to `target`.
    /// `size` and `crc32` are what the archive lists.
    Extracted {
        from: PathBuf,
        entry: String,
        size: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        crc32: Option<u32>,
        temp: String,
    },
    /// The extraction whose intent named the job temp `temp` was undone
    /// before its rename (the temp is deleted, `target` never written).
    /// With an empty `temp`: the file or folder move whose line comes
    /// before this one failed, and `target` is not the job's.
    RolledBack {
        temp: String,
    },
    /// About to send the file `from` to the Trash (`fp` = the file): an
    /// archive organise extracted, or a copy dedupe sets aside.
    ArchiveTrash {
        from: PathBuf,
    },
    /// The file `from` (an archive organise extracted, or a copy dedupe
    /// sets aside) is in the Trash, at `trash` when the OS said.
    ArchiveTrashed {
        from: PathBuf,
        trash: Option<PathBuf>,
    },
    /// The file `from` (an archive organise extracted, or a copy dedupe
    /// sets aside) stays where it was (no Trash on its volume).
    ArchiveKept {
        from: PathBuf,
    },
    /// The folder `target` was empty (not even system litter in it) and
    /// the job removed it. Undo creates it again when it is absent.
    DirRemoved,
    /// `target` is a copy of `from`, a file from anywhere (a file picker,
    /// an OS drop), outside the job's roots. Written twice, like
    /// `Extracted`: the intent (no `fp`) before the copy streams into the
    /// job temp `temp` in `target`'s folder, and the completion (`fp` with
    /// the CRC computed while copying) after the no-clobber rename. `from`
    /// is informational: undo never opens it. Undo of a completion removes
    /// the copy unless it changed; undo of a bare intent deletes the job
    /// temp only, never `target`.
    CopiedIn {
        from: PathBuf,
        temp: String,
    },
    /// A step of the game `item` of a copy to a device. Its paths are from
    /// the folder of the card, and `target` is one of them.
    GameOpen(Box<OpenGame>),
    GameReady {
        files: Vec<ReadyFile>,
    },
    /// Its files are about to get their names.
    GameNaming,
    /// None of its files has its name any more.
    GameUnnamed,
    GameListed(Box<ListStep>),
    GameDone,
    GameDropped {
        why: String,
    },
    /// Its files are about to be deleted.
    GameUndoing,
    GameUndone,
    /// A step of the game `item` of the ones that a job takes off a device.
    GameOut {
        #[serde(flatten)]
        out: OutStep,
    },
    /// The undo of an import from a card got to its end: what is still there
    /// was looked at, is whole and stays. `target` is the journal.
    BringSettled,
    /// An op this build does not know (a journal from a newer Coverly):
    /// the job is listed but cannot be undone.
    #[serde(other)]
    Unknown,
}

impl Op {
    fn is_of_device(&self) -> bool {
        matches!(
            self,
            Op::GameOpen(_)
                | Op::GameReady { .. }
                | Op::GameNaming
                | Op::GameUnnamed
                | Op::GameListed(_)
                | Op::GameDone
                | Op::GameDropped { .. }
                | Op::GameUndoing
                | Op::GameUndone
                | Op::GameOut { .. }
        )
    }

    /// A move by one rename, whose line is written before it.
    fn is_rename(&self) -> bool {
        matches!(
            self,
            Op::Moved {
                via: Via::Rename,
                ..
            } | Op::DirMoved { .. }
        )
    }
}

/// The number the file system gives the file or folder at `path` itself;
/// `None` where it has none.
#[cfg(unix)]
pub(crate) fn file_number(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(path).ok().map(|m| m.ino())
}

/// NTFS and ReFS keep it for as long as the file lives. FAT, whose number
/// changes with the name, says nothing.
#[cfg(windows)]
pub(crate) fn file_number(path: &Path) -> Option<u64> {
    let info = file_id_info(path, false)?;
    let (low, _) = info.FileId.Identifier.split_at(8);
    Some(u64::from_le_bytes(low.try_into().ok()?))
}

/// The volume and the number of the file or folder at `path`: of what a
/// link leads to with `follow`, else of the link itself.
#[cfg(windows)]
fn file_id_info(
    path: &Path,
    follow: bool,
) -> Option<windows_sys::Win32::Storage::FileSystem::FILE_ID_INFO> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
    };

    let link = if follow {
        0
    } else {
        FILE_FLAG_OPEN_REPARSE_POINT
    };
    // No access asked for: only what the folder says of it.
    let file = OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | link)
        .open(path)
        .ok()?;
    let mut info = std::mem::MaybeUninit::<FILE_ID_INFO>::zeroed();
    // SAFETY: the handle is open for the whole call and `info` is writable
    // memory of the size given; it is read only on success.
    unsafe {
        let ok = GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            info.as_mut_ptr().cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        );
        (ok != 0).then(|| info.assume_init())
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn file_number(_: &Path) -> Option<u64> {
    None
}

/// Whether the file or folder at `path` is known not to be the one that had
/// the number `ino` when it was renamed: a twin of the same size and time
/// can have taken its place since.
fn is_another_file(path: &Path, ino: Option<u64>) -> bool {
    // An empty file on FAT and exFAT is numbered from the top down, anew
    // after each rename.
    let real = |n: &u64| *n < 1 << 63;
    let (Some(then), Some(now)) = (ino.filter(real), file_number(path).filter(real)) else {
        return false;
    };
    then != now && numbers_last(path)
}

/// The file system of `path` gives a file one number for life. Linux makes
/// up the ones of FAT, exFAT and network disks at each mount, Windows the
/// ones of FAT from where the name is written; network disks may do either.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn numbers_last(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    // ext2-4, btrfs, xfs, f2fs, tmpfs, overlay.
    const LASTING: [u64; 6] = [
        0xEF53,
        0x9123_683E,
        0x5846_5342,
        0xF2F5_2010,
        0x0102_1994,
        0x794C_7630,
    ];
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::zeroed();
    // SAFETY: `path` is a C string and `stat` writable memory of its type,
    // read only on success.
    let kind = unsafe {
        (libc::statfs(path.as_ptr(), stat.as_mut_ptr()) == 0)
            .then(|| stat.assume_init().f_type as u64 & 0xFFFF_FFFF)
    };
    kind.is_some_and(|k| LASTING.contains(&k))
}

#[cfg(any(target_os = "macos", windows))]
fn numbers_last(path: &Path) -> bool {
    let lasting: &[&str] = match cfg!(windows) {
        true => &["NTFS", "ReFS"],
        false => &["apfs", "hfs", "msdos", "exfat"],
    };
    crate::organize::target::file_system_name(path).is_some_and(|n| lasting.contains(&&*n))
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    windows
)))]
fn numbers_last(_: &Path) -> bool {
    false
}

/// Why this build refuses to undo a journal, if it does: an op it does
/// not know (a newer Coverly). The whole job is refused then, never half
/// undone.
fn undo_refusal(entries: &[Line]) -> Option<&'static str> {
    let unknown = entries.iter().any(|e| {
        matches!(
            e,
            Line::Entry {
                op: Op::Unknown,
                ..
            }
        )
    });
    unknown.then_some("written by a newer Coverly; update to undo it")
}

/// Whether every entry of a journal can be undone by this build.
fn entries_undoable(entries: &[Line]) -> bool {
    undo_refusal(entries).is_none()
}

/// One archive entry an extraction writes, as its journal lines name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedFile {
    /// The archive (absolute, inside the job's source root).
    pub from: PathBuf,
    /// The entry's name inside the archive.
    pub entry: String,
    /// The size and CRC-32 the archive lists for the entry.
    pub size: u64,
    pub crc32: Option<u32>,
    /// The job temp file the entry is decoded to: a bare name
    /// `.coverly-<job>-<n>.tmp` in the target's folder.
    pub temp: String,
}

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// A new job group id (library A.2 D30), shaped like a job id.
pub fn new_group_id() -> String {
    new_job_id()
}

fn new_job_id() -> String {
    format!(
        "{}-{:04x}-{:04x}",
        compact_utc(SystemTime::now()),
        std::process::id() & 0xffff,
        COUNTER.fetch_add(1, Ordering::SeqCst)
    )
}

/// A write job: every file it writes is journaled before `write` returns.
pub struct Writer {
    root: PathBuf,
    /// Where moved and copied files come from; the root for fill jobs.
    source_root: PathBuf,
    /// The root as the journal names it, when its disk is at another path
    /// now: its lines go on naming that one.
    named_root: Option<PathBuf>,
    kind: JobKind,
    job: String,
    backups: PathBuf,
    journal: File,
    journal_path: PathBuf,
    counter: u32,
    /// The job temps an `extracted` intent names in this journal (this
    /// run's and earlier runs'): each is used by one intent only, so a
    /// completion or rollback line always points at one extraction.
    extract_temps: HashSet<String>,
    /// Changes this run made to the library (done, journaled or not).
    changes: usize,
    resumed: bool,
    /// Earlier runs' per-file copies (moves via copy and copies), by
    /// target: the source and, once finished, the target's fingerprint. A
    /// resumed folder copy skips what they finished (resume only).
    prior_copies: HashMap<PathBuf, (PathBuf, Option<Fingerprint>)>,
    /// The copies this run made whose originals stay, as it made them.
    copied: HashMap<PathBuf, Fingerprint>,
    /// Folders earlier runs of the job created (resume only).
    prior_dirs: HashSet<PathBuf>,
    /// Target folders apply created before this job began (D19), outermost
    /// first; empty for a resumed job (it never creates a root).
    created_roots: Vec<PathBuf>,
    /// Emulator data folders the job may also write into (D17): each as
    /// the caller named it and as it resolved at begin. Writes land under
    /// the resolved form, so swapping a link later redirects nothing.
    extra_roots: Vec<(PathBuf, PathBuf)>,
    /// The disks of the folders above, as this run found them.
    disks: Disks,
    /// The files that go together with the one being moved.
    together: transfer::Together,
    /// See [`Writer::take_renamed`].
    renamed: Vec<PathBuf>,
    /// The saves beside the targets, for a library job.
    beside: Option<beside::BesideLog>,
}

impl Writer {
    /// Starts a job writing into `root` (must be absolute: the journal
    /// keeps it so `undo` works from any working directory).
    pub fn begin(root: &Path, data_dir: &Path) -> Result<Writer, WriteError> {
        Writer::begin_with(root, data_dir, JobMeta::default())
    }

    /// Starts a job of `meta.kind` writing into `root`; an organise job
    /// also names the folder its files come from (absolute, journaled in
    /// the header so undo can put them back).
    pub fn begin_with(root: &Path, data_dir: &Path, meta: JobMeta) -> Result<Writer, WriteError> {
        if !root.is_absolute() {
            return Err(WriteError::OutsideRoot(root.to_path_buf()));
        }
        if let Some(source) = meta.source_root.as_deref().filter(|s| !s.is_absolute()) {
            return Err(WriteError::OutsideRoot(source.to_path_buf()));
        }
        if let Some(dir) = meta.created_roots.iter().find(|d| !d.is_absolute()) {
            return Err(WriteError::OutsideRoot(dir.clone()));
        }
        let extra_roots = meta
            .extra_roots
            .iter()
            .map(|d| match fs::canonicalize(d) {
                Ok(c) if d.is_absolute() && c.is_dir() => Ok((d.clone(), c)),
                _ => Err(WriteError::OutsideRoot(d.clone())),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let disks = Disks::of(
            [root, meta.source_root.as_deref().unwrap_or(root)]
                .into_iter()
                .chain(extra_roots.iter().map(|(_, c)| c.as_path())),
        );
        // Asked after they are taken: they are the ones identified.
        if let Some(held) = &meta.tag.held {
            held.still_there()?;
        }
        let jobs = data_dir.join("jobs");
        fs::create_dir_all(&jobs).map_err(|e| map_io(e, &jobs))?;
        let (job, journal, journal_path) = loop {
            let job = new_job_id();
            let path = jobs.join(format!("{job}.jsonl"));
            match OpenOptions::new().append(true).create_new(true).open(&path) {
                Ok(file) => break (job, file, path),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(map_io(e, &path)),
            }
        };
        let mut writer = Writer {
            root: root.to_path_buf(),
            named_root: None,
            source_root: meta
                .source_root
                .clone()
                .unwrap_or_else(|| root.to_path_buf()),
            kind: meta.kind,
            backups: data_dir.join("backups").join(&job),
            job,
            journal,
            journal_path,
            counter: 0,
            extract_temps: HashSet::new(),
            changes: 0,
            resumed: false,
            prior_copies: HashMap::new(),
            copied: HashMap::new(),
            prior_dirs: HashSet::new(),
            created_roots: meta.created_roots.clone(),
            together: Default::default(),
            renamed: Vec::new(),
            beside: meta.import.as_ref().map(|_| Default::default()),
            disks,
            extra_roots,
        };
        let header = Line::Header {
            job: writer.job.clone(),
            root: writer.root.clone(),
            source_root: meta.source_root,
            kind: meta.kind,
            created_at: rfc3339_utc(SystemTime::now()),
            created_roots: meta.created_roots,
            extra_roots: writer.extra_roots.iter().map(|(_, c)| c.clone()).collect(),
            import: meta.import,
            overrides_dir: meta.overrides_dir,
            group: meta.tag.group,
            location: meta.tag.location,
            disks: meta.tag.disks.map(Box::new),
            device: meta.device.map(Box::new),
        };
        if let Some(plan) = &meta.plan {
            let path = plan_path(&jobs, &writer.job);
            let temp = format!(".{}.plan.tmp", writer.job);
            atomic_write(&path, plan, &temp).inspect_err(|_| {
                // Nothing began: no job is left without its beginning.
                let _ = fs::remove_file(&writer.journal_path);
            })?;
        }
        writer.append(&header)?;
        Ok(writer)
    }

    /// Continues the journal of job `job` (paused earlier), so one undo
    /// reverts every run of it (D21). The journal must exist, not be
    /// undone and belong to `root`. A torn last line is cut off first.
    pub fn resume(root: &Path, data_dir: &Path, job: &str) -> Result<Writer, WriteError> {
        Writer::resume_at(root, data_dir, job, false)
    }

    /// The same for a copy to a card, that may be at another path now:
    /// whoever calls has proven that it is that card.
    pub(crate) fn resume_device(
        root: &Path,
        data_dir: &Path,
        job: &str,
    ) -> Result<Writer, WriteError> {
        Writer::resume_at(root, data_dir, job, true)
    }

    fn resume_at(
        root: &Path,
        data_dir: &Path,
        job: &str,
        moves: bool,
    ) -> Result<Writer, WriteError> {
        if !valid_job_id(job) {
            return Err(WriteError::Journal(format!("not a job id: {job}")));
        }
        let path = data_dir.join("jobs").join(format!("{job}.jsonl"));
        // Bytes, not text: a tear can split a multi-byte character.
        let bytes = fs::read(&path).map_err(|e| map_io(e, &path))?;
        if bytes.last().is_some_and(|&b| b != b'\n') {
            let keep = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
            let file = OpenOptions::new()
                .write(true)
                .open(&path)
                .map_err(|e| map_io(e, &path))?;
            file.set_len(keep as u64).map_err(|e| map_io(e, &path))?;
            file.sync_all()?;
        }
        let (header, entries, _) = parse(&path)?;
        let Line::Header {
            root: journal_root,
            source_root,
            kind,
            extra_roots,
            import,
            ..
        } = header
        else {
            unreachable!("parse returns a header first")
        };
        let may_move = moves && matches!(kind, JobKind::Device | JobKind::Bring);
        if journal_root != root && !may_move {
            return Err(WriteError::Journal(format!(
                "{} belongs to {}",
                path.display(),
                journal_root.display()
            )));
        }
        let journal = OpenOptions::new()
            .append(true)
            .open(&path)
            .map_err(|e| map_io(e, &path))?;
        let extract_temps: HashSet<String> = entries
            .iter()
            .filter_map(|e| match e {
                Line::Entry {
                    op: Op::Extracted { temp, .. } | Op::CopiedIn { temp, .. },
                    ..
                } => Some(temp.clone()),
                _ => None,
            })
            .collect();
        // Past every line and every journaled temp number: the temp
        // counter of an earlier run can run ahead of its line count.
        let counter = extract_temps
            .iter()
            .filter_map(|t| temp_number(job, t))
            .map(|n| n.saturating_add(1))
            .chain([u32::try_from(entries.len()).unwrap_or(u32::MAX)])
            .max()
            .unwrap_or(0);
        let (prior_copies, prior_dirs) = prior_copies(&entries);
        let disks = Disks::of(
            [root, source_root.as_deref().unwrap_or(root)]
                .into_iter()
                .chain(extra_roots.iter().map(PathBuf::as_path)),
        );
        Ok(Writer {
            disks,
            together: Default::default(),
            renamed: Vec::new(),
            beside: import.map(|_| beside::BesideLog::after(&entries)),
            root: root.to_path_buf(),
            source_root: source_root.unwrap_or_else(|| root.to_path_buf()),
            named_root: (kind == JobKind::Bring && journal_root != root).then_some(journal_root),
            kind,
            job: job.to_string(),
            backups: data_dir.join("backups").join(job),
            journal,
            journal_path: path,
            counter,
            extract_temps,
            changes: 0,
            resumed: true,
            prior_copies,
            copied: HashMap::new(),
            prior_dirs,
            created_roots: Vec::new(),
            // Journaled resolved and absolute at begin.
            extra_roots: extra_roots
                .into_iter()
                .filter(|d| d.is_absolute())
                .map(|d| (d.clone(), d))
                .collect(),
        })
    }

    pub fn job_id(&self) -> &str {
        &self.job
    }

    /// The disks of the job are the ones this run began with. Asked before
    /// anything is made on them or deleted: [`WriteError::Denied`] names the
    /// folder whose disk left.
    pub(crate) fn still_there(&self) -> Result<(), WriteError> {
        self.disks.still_there()
    }

    /// The target folders apply created before this job began (D19),
    /// outermost first: a caller that discards the job removes them.
    pub fn created_roots(&self) -> &[PathBuf] {
        &self.created_roots
    }

    /// `target` if it lies strictly inside the job root or inside one of
    /// its extra roots (emulator data folders, D17), as [`ensure_within`]
    /// checks it. A target under an extra root comes back under the form
    /// that root resolved to at begin, which every write then uses.
    pub fn ensure_within_any(&self, target: &Path) -> Result<PathBuf, WriteError> {
        self.within_any(target).map(|(t, _)| t)
    }

    /// Whether `dir` is one of the job's extra roots (as named or resolved).
    pub(crate) fn is_extra_root(&self, dir: &Path) -> bool {
        self.extra_roots.iter().any(|(g, c)| dir == g || dir == c)
    }

    /// [`Writer::ensure_within_any`] plus the root the target lies in.
    pub(crate) fn within_any(&self, target: &Path) -> Result<(PathBuf, PathBuf), WriteError> {
        let first = match ensure_within(&self.root, target) {
            Ok(t) => return Ok((t, self.root.clone())),
            Err(e) => e,
        };
        if self.extra_roots.is_empty() {
            return Err(first);
        }
        let resolved = resolve_existing(target);
        for (given, canon) in &self.extra_roots {
            // As named at begin, as resolved at begin, or (a resumed job
            // knows only the resolved form) as it resolves now.
            let rel = target
                .strip_prefix(canon)
                .or_else(|_| target.strip_prefix(given))
                .ok()
                .map(Path::to_path_buf)
                .or_else(|| {
                    let r = resolved.as_ref()?;
                    r.strip_prefix(canon).ok().map(Path::to_path_buf)
                });
            let Some(rel) = rel else {
                continue;
            };
            if rel.as_os_str().is_empty()
                || rel.components().any(|c| !matches!(c, Component::Normal(_)))
            {
                continue;
            }
            // One name at a time: a verbatim Windows root (`\\?\C:\…`)
            // takes `/` as part of a name, not as a separator.
            let mut rebased = canon.clone();
            rebased.extend(rel.components());
            if within_resolved(canon, &rebased)? {
                return Ok((rebased, canon.clone()));
            }
        }
        Err(first)
    }

    /// The library root this job writes into.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The journal file of this job (in the app data dir): where a full
    /// journal volume is reported (archives spec §9.1).
    pub fn journal_path(&self) -> &Path {
        &self.journal_path
    }

    pub fn kind(&self) -> JobKind {
        self.kind
    }

    /// Where the job's files come from: the root unless the header names
    /// another folder.
    pub fn source_root(&self) -> &Path {
        &self.source_root
    }

    /// Writes `bytes` to `target` atomically under `policy`.
    pub fn write(
        &mut self,
        target: &Path,
        bytes: &[u8],
        policy: OverwritePolicy,
    ) -> Result<WriteOutcome, WriteError> {
        let target = ensure_within(&self.root, target)?;
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| WriteError::NameInvalid(target.display().to_string()))?;
        if safe_file_name(name)? != name {
            return Err(WriteError::NameInvalid(name.to_string()));
        }
        let parent = target
            .parent()
            .ok_or_else(|| WriteError::OutsideRoot(target.clone()))?;
        self.still_there()?;
        remove_apple_doubles(&create_dirs(parent)?);

        let existing = find_twin(parent, name)?;
        let (dest, backup) = match (existing, policy) {
            (None, _) => (target.clone(), None),
            (Some(existing), OverwritePolicy::Never) => {
                return Ok(WriteOutcome::SkippedExists { existing });
            }
            (Some(existing), OverwritePolicy::Backup) => {
                let meta = fs::symlink_metadata(&existing).map_err(|e| map_io(e, &existing))?;
                if !meta.file_type().is_file() {
                    // Never replace a folder or a symlink.
                    return Ok(WriteOutcome::SkippedExists { existing });
                }
                let backup = self.back_up(&existing)?;
                (existing, Some(backup))
            }
        };

        // A crash (or an earlier run of a resumed job) can leave a temp
        // file with the next name behind: skip past it.
        let mut tries = 0;
        loop {
            let tmp = format!(".coverly-{}-{}.tmp", self.job, self.counter);
            self.counter = self.counter.wrapping_add(1);
            match atomic_write(&dest, bytes, &tmp) {
                Err(WriteError::Io(e)) if e.kind() == ErrorKind::AlreadyExists && tries < 1000 => {
                    tries += 1;
                }
                result => break result?,
            }
        }
        // The library has changed: count it before journaling, so a failed
        // append never lets `discard` delete the backup of what was replaced.
        self.changes += 1;

        let (op, outcome) = match backup {
            None => (Op::Created, WriteOutcome::Created { path: dest.clone() }),
            Some(backup) => (
                Op::Replaced {
                    backup: backup.clone(),
                },
                WriteOutcome::Replaced {
                    path: dest.clone(),
                    backup,
                },
            ),
        };
        self.append_entry(dest, op, Some(sha1_hex(bytes)), None, None)?;
        Ok(outcome)
    }

    /// Deletes the art file `target`: backed up first and journaled before
    /// the delete, so undo restores it. A missing target is
    /// [`RemoveOutcome::Missing`]; folders and symlinks are never removed.
    pub fn remove(&mut self, target: &Path) -> Result<RemoveOutcome, WriteError> {
        let target = ensure_within(&self.root, target)?;
        let meta = match fs::symlink_metadata(&target) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(RemoveOutcome::Missing),
            Err(e) => return Err(map_io(e, &target)),
        };
        if !meta.file_type().is_file() {
            return Err(WriteError::NotAFile(target));
        }
        let bytes = fs::read(&target).map_err(|e| map_io(e, &target))?;
        let backup = self.back_up(&target)?;
        self.append_entry(
            target.clone(),
            Op::Removed {
                backup: backup.clone(),
            },
            Some(sha1_hex(&bytes)),
            None,
            None,
        )?;
        // A failed delete leaves the file as it was: the entry stays in the
        // journal (its undo is a no-op) but it is not a change.
        noclobber::remove_file(&target).map_err(|e| map_io(e, &target))?;
        self.changes += 1;
        Ok(RemoveOutcome::Removed {
            path: target,
            backup,
        })
    }

    /// Removes the empty folder `dir` (inside the root), journaled
    /// [`Op::DirRemoved`] before the removal so undo creates it again.
    /// Refused with [`WriteError::NotEmpty`] (nothing journaled) when
    /// anything is in it, system litter (`.DS_Store`, `._*`) included: a
    /// user's file is never deleted on the way. Symlinks and files are
    /// refused too.
    pub fn remove_empty_dir(&mut self, dir: &Path) -> Result<(), WriteError> {
        let dir = ensure_within(&self.root, dir)?;
        let meta = fs::symlink_metadata(&dir).map_err(|e| map_io(e, &dir))?;
        if !meta.is_dir() {
            return Err(WriteError::NotAFile(dir));
        }
        if fs::read_dir(&dir)
            .map_err(|e| map_io(e, &dir))?
            .next()
            .is_some()
        {
            return Err(WriteError::NotEmpty(dir));
        }
        self.append_entry(dir.clone(), Op::DirRemoved, None, None, None)?;
        // A failed removal leaves the folder as it was: the entry stays
        // (its undo finds the folder there and does nothing).
        noclobber::remove_dir(&dir).map_err(|e| match e.kind() {
            ErrorKind::DirectoryNotEmpty => WriteError::NotEmpty(dir.clone()),
            _ => map_io(e, &dir),
        })?;
        self.changes += 1;
        Ok(())
    }

    /// Journals that the art choices keyed by `from` are about to be
    /// rekeyed to `to`, so undo puts them back.
    pub fn record_choice_moved(
        &mut self,
        from: &Path,
        to: &Path,
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        self.append_entry(
            to.to_path_buf(),
            Op::ChoiceMoved {
                from: from.to_path_buf(),
                to: to.to_path_buf(),
            },
            None,
            None,
            item,
        )?;
        self.changes += 1;
        Ok(())
    }

    /// Journals that the manual identity keyed by `from` is about to be
    /// rekeyed to `to` (both absolute), so undo puts it back. The caller
    /// rewrites the overrides file after this returns.
    pub fn record_override_moved(
        &mut self,
        from: &Path,
        to: &Path,
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        self.append_entry(
            to.to_path_buf(),
            Op::OverrideMoved {
                from: from.to_path_buf(),
                to: to.to_path_buf(),
            },
            None,
            None,
            item,
        )?;
        self.changes += 1;
        Ok(())
    }

    /// Journals that the archive entry `file` is about to be decoded to
    /// its temp file for `target` (inside the root). Nothing is written
    /// to the library yet; [`Writer::extract_done`] or
    /// [`Writer::rolled_back`] follows.
    /// `file.temp` must be a job temp no earlier intent of this job used
    /// (see [`Writer::extract_temp`]).
    pub fn extract_intent(
        &mut self,
        target: &Path,
        file: &ExtractedFile,
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        let target = ensure_within(&self.root, target)?;
        let op = self.extracted_op(file)?;
        if self.extract_temps.contains(&file.temp) {
            return Err(WriteError::NameInvalid(file.temp.clone()));
        }
        self.append_entry(target, op, None, None, item)?;
        self.extract_temps.insert(file.temp.clone());
        Ok(())
    }

    /// A fresh job temp name (`.coverly-<job>-<n>.tmp`) for an
    /// extraction: never one an intent of this job (in this run or an
    /// earlier one) already named.
    pub fn extract_temp(&mut self) -> String {
        loop {
            let temp = format!(".coverly-{}-{}.tmp", self.job, self.counter);
            self.counter = self.counter.wrapping_add(1);
            if !self.extract_temps.contains(&temp) {
                return temp;
            }
        }
    }

    /// Journals that the temp of `file` was renamed to `target` (a
    /// regular file now): the completion line, with `target`'s size and
    /// modification time and the CRC-32 computed while decoding. Returns
    /// that fingerprint.
    pub fn extract_done(
        &mut self,
        target: &Path,
        file: &ExtractedFile,
        crc32: u32,
        item: Option<usize>,
    ) -> Result<Fingerprint, WriteError> {
        let target = ensure_within(&self.root, target)?;
        let op = self.extracted_op(file)?;
        self.check_intent(&file.temp)?;
        let meta = fs::symlink_metadata(&target).map_err(|e| map_io(e, &target))?;
        if !meta.file_type().is_file() {
            return Err(WriteError::NotAFile(target));
        }
        // The rename already happened: count it even if the append fails.
        self.changes += 1;
        let fp = Fingerprint {
            size: meta.len(),
            mtime_ns: meta.modified().map_or(0, transfer::mtime_ns),
            crc32: Some(crc32),
        };
        self.append_entry(target, op, None, Some(fp), item)?;
        Ok(fp)
    }

    /// Journals that the extraction for `target` whose intent named the
    /// job temp `temp` was rolled back (its temp deleted, no rename).
    pub fn rolled_back(
        &mut self,
        target: &Path,
        temp: &str,
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        let target = ensure_within(&self.root, target)?;
        self.check_job_temp(temp)?;
        self.check_intent(temp)?;
        let op = Op::RolledBack {
            temp: temp.to_string(),
        };
        self.append_entry(target, op, None, None, item)
    }

    /// Journals that the file `from` (a regular file inside the source
    /// root: an archive organise extracted, or a copy dedupe sets aside)
    /// is about to go to the Trash, with its fingerprint (size and
    /// modification time), which it returns.
    pub fn archive_trash_intent(
        &mut self,
        from: &Path,
        item: Option<usize>,
    ) -> Result<Fingerprint, WriteError> {
        self.still_there()?;
        let from = ensure_within(&self.source_root, from)?;
        let meta = fs::symlink_metadata(&from).map_err(|e| map_io(e, &from))?;
        if !meta.file_type().is_file() {
            return Err(WriteError::NotAFile(from));
        }
        let fp = Fingerprint {
            size: meta.len(),
            mtime_ns: meta.modified().map_or(0, transfer::mtime_ns),
            crc32: None,
        };
        let op = Op::ArchiveTrash { from: from.clone() };
        self.append_entry(from, op, None, Some(fp), item)?;
        Ok(fp)
    }

    /// Journals that the file `from` (an archive organise extracted, or a
    /// copy dedupe sets aside) went to the Trash, at `trash` when the OS
    /// reported where.
    pub fn archive_trashed(
        &mut self,
        from: &Path,
        trash: Option<&Path>,
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        let from = ensure_within(&self.source_root, from)?;
        // The archive left its folder: count it even if the append fails.
        self.changes += 1;
        let op = Op::ArchiveTrashed {
            from: from.clone(),
            trash: trash.map(Path::to_path_buf),
        };
        self.append_entry(from, op, None, None, item)
    }

    /// Journals that the file `from` (an archive organise extracted, or a
    /// copy dedupe sets aside) stays where it is (its volume has no Trash,
    /// or the Trash refused it).
    pub fn archive_kept(&mut self, from: &Path, item: Option<usize>) -> Result<(), WriteError> {
        let from = ensure_within(&self.source_root, from)?;
        let op = Op::ArchiveKept { from: from.clone() };
        self.append_entry(from, op, None, None, item)
    }

    /// Puts a file that `item` sent to the Trash, and that is at `at` in it,
    /// back at its place `from`, never over another one. When its line can't
    /// be written, undo finds it where it is.
    pub(crate) fn back_from_trash(
        &mut self,
        at: &Path,
        from: &Path,
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        self.still_there()?;
        let from = ensure_within(&self.source_root, from)?;
        rename_noclobber(at, &from).map_err(|e| map_io(e, at))?;
        let _ = self.archive_kept(&from, item);
        Ok(())
    }

    /// Writes the new file `target` (inside the root, in an existing
    /// folder) with `bytes` for plan item `item`: a job temp created with
    /// `create_new`, synced, then renamed without ever replacing a file
    /// (the caller checked for case/NFC twins), journaled `created`.
    /// [`WriteError::Io`] `AlreadyExists` when `target` appeared meanwhile.
    pub fn create_new_file(
        &mut self,
        target: &Path,
        bytes: &[u8],
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        let target = ensure_within(&self.root, target)?;
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| WriteError::NameInvalid(target.display().to_string()))?;
        if safe_file_name(name)? != name {
            return Err(WriteError::NameInvalid(name.to_string()));
        }
        let dir = target
            .parent()
            .ok_or_else(|| WriteError::OutsideRoot(target.clone()))?;
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(libc::O_NOFOLLOW);
        }
        let mut tries = 0;
        let (tmp, mut file) = loop {
            let tmp = dir.join(self.extract_temp());
            match opts.open(&tmp) {
                Ok(file) => break (tmp, file),
                // A foreign file at that name: never written through.
                Err(e) if e.kind() == ErrorKind::AlreadyExists && tries < 1000 => tries += 1,
                Err(e) => return Err(map_io(e, &target)),
            }
        };
        let result = file
            .write_all(bytes)
            .and_then(|()| file.sync_all())
            .and_then(|()| {
                drop(file);
                noclobber::rename_noclobber_indexed(&tmp, &target)
            });
        if let Err(e) = result {
            let _ = noclobber::remove_file(&tmp);
            remove_apple_doubles(&[tmp]);
            return Err(if e.kind() == ErrorKind::AlreadyExists {
                WriteError::Io(e)
            } else {
                map_io(e, &target)
            });
        }
        remove_apple_doubles(&[tmp]);
        let journaled = self.append_entry(
            target.clone(),
            Op::Created,
            Some(sha1_hex(bytes)),
            None,
            item,
        );
        if let Err(e) = journaled {
            // Not in the journal, so no undo would ever find it: the file
            // was renamed into place this very moment, it is ours to drop.
            let _ = noclobber::remove_file(&target);
            remove_apple_doubles(&[target]);
            return Err(e);
        }
        self.changes += 1;
        Ok(())
    }

    /// The `extracted` op of `file`, once its archive is inside the source
    /// root and its temp is one of this job's.
    fn extracted_op(&self, file: &ExtractedFile) -> Result<Op, WriteError> {
        let from = ensure_within(&self.source_root, &file.from)?;
        self.check_job_temp(&file.temp)?;
        Ok(Op::Extracted {
            from,
            entry: file.entry.clone(),
            size: file.size,
            crc32: file.crc32,
            temp: file.temp.clone(),
        })
    }

    /// An `extracted` intent of this job named `temp`.
    fn check_intent(&self, temp: &str) -> Result<(), WriteError> {
        if self.extract_temps.contains(temp) {
            Ok(())
        } else {
            Err(WriteError::NameInvalid(temp.to_string()))
        }
    }

    /// `temp` is a bare file name `.coverly-<this job>-<n>.tmp`: undo and
    /// resume only ever delete such names, next to the target.
    fn check_job_temp(&self, temp: &str) -> Result<(), WriteError> {
        if is_job_temp(&self.job, temp) {
            Ok(())
        } else {
            Err(WriteError::NameInvalid(temp.to_string()))
        }
    }

    /// Marks the job complete and returns its id.
    pub fn finish(mut self) -> Result<String, WriteError> {
        self.append(&Line::Done)?;
        Ok(self.job)
    }

    /// Notes a step of a copy to a device, before the next one begins.
    pub(crate) fn note_game(
        &mut self,
        item: usize,
        target: &str,
        step: GameStep,
    ) -> Result<(), WriteError> {
        let op = match step {
            GameStep::Open(game) => Op::GameOpen(game),
            GameStep::Ready(files) => Op::GameReady { files },
            GameStep::Naming => Op::GameNaming,
            GameStep::Unnamed => Op::GameUnnamed,
            GameStep::Listed(list) => Op::GameListed(list),
            GameStep::Done => Op::GameDone,
            GameStep::Dropped(why) => Op::GameDropped { why },
            GameStep::Undoing => Op::GameUndoing,
            GameStep::Undone => Op::GameUndone,
            GameStep::Out(out) => Op::GameOut { out },
        };
        self.changes += 1;
        self.append_entry(PathBuf::from(target), op, None, None, Some(item))
    }

    /// Closes a job of which nothing is left.
    pub(crate) fn finish_undone(self) -> Result<(), WriteError> {
        let Writer {
            journal,
            journal_path,
            job,
            ..
        } = self;
        drop(journal);
        let undone = journal_path.with_file_name(format!("{job}.undone.jsonl"));
        fs::rename(&journal_path, &undone).map_err(|e| map_io(e, &journal_path))
    }

    /// Whether this run changed the library (a file written or removed).
    pub fn has_entries(&self) -> bool {
        self.changes > 0
    }

    /// Drops a job that changed nothing: deletes its journal and backups,
    /// so it is neither listed, undone nor counted when pruning. Refused
    /// (and the journal kept) for a job that changed something or was
    /// resumed.
    pub fn discard(self) -> Result<(), WriteError> {
        if self.changes > 0 || self.resumed {
            return Err(WriteError::Journal(format!(
                "job {} cannot be discarded",
                self.job
            )));
        }
        let Writer {
            journal,
            journal_path,
            backups,
            ..
        } = self;
        drop(journal);
        fs::remove_file(&journal_path).map_err(|e| map_io(e, &journal_path))?;
        match fs::remove_dir_all(&backups) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(map_io(e, &backups)),
        }
    }

    fn back_up(&self, existing: &Path) -> Result<PathBuf, WriteError> {
        let rel = existing
            .strip_prefix(&self.root)
            .map_err(|_| WriteError::OutsideRoot(existing.to_path_buf()))?;
        let backup = self.backups.join(rel);
        if backup.exists() {
            // Written twice in one job: keep the original bytes.
            return Ok(backup);
        }
        if let Some(dir) = backup.parent() {
            fs::create_dir_all(dir).map_err(|e| map_io(e, dir))?;
        }
        let old = fs::read(existing).map_err(|e| map_io(e, existing))?;
        let mut file = File::create(&backup).map_err(|e| map_io(e, &backup))?;
        file.write_all(&old).map_err(|e| map_io(e, &backup))?;
        file.sync_all().map_err(|e| map_io(e, &backup))?;
        Ok(backup)
    }

    /// Appends (and flushes) one journal entry.
    fn append_entry(
        &mut self,
        target: PathBuf,
        op: Op,
        sha1: Option<String>,
        fp: Option<Fingerprint>,
        item: Option<usize>,
    ) -> Result<(), WriteError> {
        let (made, op) = (target.clone(), self.as_journaled(op));
        let ino = match &op {
            Op::Moved {
                from,
                via: Via::Rename,
            }
            | Op::DirMoved { from } => file_number(from),
            _ => None,
        };
        let beside = match (&mut self.beside, &op, item) {
            (Some(log), Op::Moved { .. }, Some(item)) => log.of(item, &target),
            _ => Vec::new(),
        };
        if let (Op::Copied { .. }, Some(fp)) = (&op, fp) {
            self.copied.insert(made, fp);
        }
        self.append(&Line::Entry {
            target: self.as_named(target),
            op,
            sha1,
            fp,
            item,
            ino,
            beside,
        })
    }

    /// The move to `target` that the last line about it announces, or says
    /// is finished, is not one after all: nothing of it is there. Best
    /// effort, on the way out of an error.
    fn append_not_moved(&mut self, target: &Path, item: Option<usize>) {
        let op = Op::RolledBack {
            temp: String::new(),
        };
        let _ = self.append_entry(target.to_path_buf(), op, None, None, item);
    }

    fn append(&mut self, line: &Line) -> Result<(), WriteError> {
        let mut text =
            serde_json::to_string(line).map_err(|e| WriteError::Journal(e.to_string()))?;
        text.push('\n');
        #[cfg(feature = "test-util")]
        if let Some(e) = JOURNAL_FAULT.with(|c| c.get()).and_then(|f| f()) {
            return Err(WriteError::Io(e));
        }
        self.journal.write_all(text.as_bytes())?;
        self.journal.sync_all()?;
        Ok(())
    }
}

/// The per-file copies and the folders a journal records: what a resumed
/// folder copy carries on from. A finished line wins over an intent.
#[allow(clippy::type_complexity)]
fn prior_copies(
    entries: &[Line],
) -> (
    HashMap<PathBuf, (PathBuf, Option<Fingerprint>)>,
    HashSet<PathBuf>,
) {
    let mut copies: HashMap<PathBuf, (PathBuf, Option<Fingerprint>)> = HashMap::new();
    let mut dirs = HashSet::new();
    for line in entries {
        let Line::Entry { target, op, fp, .. } = line else {
            continue;
        };
        let from = match op {
            Op::Moved {
                from,
                via: Via::Copy,
            }
            | Op::Copied { from } => from,
            Op::DirCreated => {
                dirs.insert(target.clone());
                continue;
            }
            _ => continue,
        };
        let slot = copies
            .entry(target.clone())
            .or_insert_with(|| (from.clone(), None));
        if slot.0 != *from {
            *slot = (from.clone(), None);
        }
        if fp.is_some() {
            slot.1 = *fp;
        }
    }
    (copies, dirs)
}

/// Whether `name` is a temp file name of job `job`:
/// `.coverly-<job>-<digits>.tmp`, with no path separator.
pub(crate) fn is_job_temp(job: &str, name: &str) -> bool {
    temp_digits(job, name).is_some()
}

/// The `<digits>` of the job temp name `name` of job `job`.
fn temp_digits<'n>(job: &str, name: &'n str) -> Option<&'n str> {
    name.strip_prefix(".coverly-")
        .and_then(|rest| rest.strip_prefix(job))
        .and_then(|rest| rest.strip_prefix('-'))
        .and_then(|rest| rest.strip_suffix(".tmp"))
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The number of the job temp name `name` (`None` past `u32`).
fn temp_number(job: &str, name: &str) -> Option<u32> {
    temp_digits(job, name)?.parse().ok()
}

/// Whether two paths are written the same: macOS hands out names with their
/// accents apart, and the user types them together. In another case it is
/// another path.
pub fn same_written(a: &str, b: &str) -> bool {
    a.nfc().eq(b.nfc())
}

/// The key file names are compared by: NFC, lower case. FAT and exFAT
/// are case-insensitive and macOS hands out decomposed names.
pub fn name_key(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

/// The entry of `dir` whose name equals `name` ignoring case (NFC, lower
/// case): FAT and exFAT are case-insensitive. An exact match wins.
pub(crate) fn find_twin(dir: &Path, name: &str) -> Result<Option<PathBuf>, WriteError> {
    #[cfg(feature = "test-util")]
    TWIN_LISTINGS.with(|c| c.set(c.get() + 1));
    let key = name_key;
    let wanted = key(name);
    let mut found = None;
    for file_name in transfer::names_in(dir).map_err(|e| map_io(e, dir))? {
        let Some(other) = file_name.to_str() else {
            continue;
        };
        if other == name {
            return Ok(Some(dir.join(name)));
        }
        if found.is_none() && key(other) == wanted {
            found = Some(dir.join(other));
        }
    }
    Ok(found)
}

/// A journal fault hook: an error to return instead of appending a line.
#[cfg(feature = "test-util")]
pub type JournalFault = fn() -> Option<io::Error>;

#[cfg(feature = "test-util")]
thread_local! {
    static JOURNAL_FAULT: std::cell::Cell<Option<JournalFault>> = const { std::cell::Cell::new(None) };
}

/// Test hook: makes every journal append of the calling thread fail with
/// the error `f` returns (a full journal volume). `None` clears it.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn set_journal_fault(f: Option<JournalFault>) {
    JOURNAL_FAULT.with(|c| c.set(f));
}

#[cfg(feature = "test-util")]
thread_local! {
    static TWIN_LISTINGS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Test hook: how many folders the writer listed to look for a case twin
/// on the calling thread so far.
#[doc(hidden)]
#[cfg(feature = "test-util")]
pub fn twin_listings() -> usize {
    TWIN_LISTINGS.with(std::cell::Cell::get)
}

/// `dir/._name`: the AppleDouble file macOS keeps next to `path` on
/// FAT/exFAT for the extended attributes those file systems cannot store.
pub(crate) fn apple_double(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    Some(path.with_file_name(format!("._{name}")))
}

/// Deletes the AppleDouble sidecars of `paths`, best effort. Only for
/// paths this writer created, or whose sidecar did not exist before.
pub(crate) fn remove_apple_doubles(paths: &[PathBuf]) {
    for sidecar in paths.iter().filter_map(|p| apple_double(p)) {
        let _ = noclobber::remove_file(&sidecar);
    }
}

/// `create_dir_all(dir)`, returning the folders that did not exist.
fn create_dirs(dir: &Path) -> Result<Vec<PathBuf>, WriteError> {
    let mut missing = Vec::new();
    let mut probe = Some(dir);
    // Only a NotFound folder counts as ours: one we cannot stat may already
    // exist, and its sidecar must survive.
    while let Some(p) = probe.filter(|p| {
        fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    }) {
        missing.push(p.to_path_buf());
        probe = p.parent();
    }
    fs::create_dir_all(dir).map_err(|e| map_io(e, dir))?;
    Ok(missing)
}

/// Writes `bytes` to a temp file named `tmp_name` next to `dest`, fsyncs
/// it and renames it over `dest`. The temp file never survives an error,
/// and neither do the AppleDouble sidecars the write caused.
fn atomic_write(dest: &Path, bytes: &[u8], tmp_name: &str) -> Result<(), WriteError> {
    let dir = dest
        .parent()
        .ok_or_else(|| WriteError::OutsideRoot(dest.to_path_buf()))?;
    let tmp = dir.join(tmp_name);
    let dest_had_sidecar = apple_double(dest).is_some_and(|s| fs::symlink_metadata(s).is_ok());
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| map_io(e, dest))?;
        file.write_all(bytes).map_err(|e| map_io(e, dest))?;
        file.sync_all().map_err(|e| map_io(e, dest))?;
        drop(file);
        fs::rename(&tmp, dest).map_err(|e| map_io(e, dest))
    })();
    if result.is_err() {
        let _ = noclobber::remove_file(&tmp);
    }
    remove_apple_doubles(&[tmp]);
    if result.is_ok() && !dest_had_sidecar {
        remove_apple_doubles(&[dest.to_path_buf()]);
    }
    result
}

fn map_io(e: io::Error, path: &Path) -> WriteError {
    match e.kind() {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
            return WriteError::Denied(path.to_path_buf())
        }
        ErrorKind::StorageFull => return WriteError::DiskFull,
        _ => {}
    }
    if is_cross_device(&e) {
        return WriteError::CrossDevice(path.to_path_buf());
    }
    match e.raw_os_error() {
        #[cfg(unix)]
        Some(30) => WriteError::Denied(path.to_path_buf()),
        #[cfg(unix)]
        Some(28) => WriteError::DiskFull,
        #[cfg(windows)]
        Some(112) | Some(39) => WriteError::DiskFull,
        _ => WriteError::Io(e),
    }
}

/// The error is one Windows gives only when the disk left: a pulled drive
/// may still answer to its letter for a moment. Not 1117 (a bad sector gives
/// it too) nor 2 and 3 (nothing at that path): for those the folders of the
/// job are looked at.
pub(crate) fn is_disk_gone(e: &WriteError) -> bool {
    /// Not ready, no such device, no media, volume or device removed, and
    /// the ones of a network share that went away.
    const CODES: [i32; 12] = [21, 53, 55, 59, 64, 67, 433, 1006, 1112, 1167, 1231, 1617];
    let WriteError::Io(e) = e else { return false };
    cfg!(windows) && e.raw_os_error().is_some_and(|code| CODES.contains(&code))
}

/// What [`undo_job`] did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UndoReport {
    pub job: String,
    pub removed: Vec<PathBuf>,
    pub restored: Vec<PathBuf>,
    /// Files changed (or deleted) after the job: left as they are.
    pub skipped_modified: Vec<PathBuf>,
    /// Moved files whose original place is taken again by another file:
    /// both are left as they are. Also an original that had not been deleted
    /// yet when the job was killed, under the name it was given beside it.
    pub skipped_occupied: Vec<PathBuf>,
    /// Folders the job created and the undo removed (they held nothing
    /// of the user's).
    pub dirs_removed: Vec<PathBuf>,
    /// Folders the job created that the undo kept because they are not
    /// empty: a save the user added to a game folder after the run, or a
    /// file left in place because it changed (game folders spec §8.3).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dirs_kept: Vec<PathBuf>,
    /// Archives the job sent to the Trash that could not be brought back
    /// (Trash emptied, location unknown, their place taken): the files
    /// extracted from them are the only copy of the game, so they stay.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub archive_lost: Vec<PathBuf>,
}

/// One journaled job, for `coverly undo --list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JobSummary {
    pub job: String,
    pub root: PathBuf,
    pub created_at: String,
    pub entries: usize,
    pub complete: bool,
    pub undone: bool,
    pub kind: JobKind,
    /// The folder an organise job took its files from, when the journal
    /// names one.
    pub source_root: Option<PathBuf>,
    /// The emulator data folders it could write in, besides its root.
    pub extra_roots: Vec<PathBuf>,
    /// False for a journal this build cannot undo (written by a newer
    /// Coverly, or unreadable).
    pub undoable: bool,
    /// The user-visible job this journal is one location of (A.2 D30).
    pub group: Option<String>,
    /// The library location of the root (A.2 D45).
    pub location: Option<LocationTag>,
    /// The device it copied games to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceTag>,
    /// The disks it wrote on, when the journal says (storage spec S20).
    #[serde(skip)]
    pub disks: Option<JobDisks>,
    /// What it left in its root when that disk has no identity, the
    /// smallest first: its bytes tell the disk ([`DiskId::files`]).
    #[serde(skip)]
    pub left: Vec<(PathBuf, Fingerprint)>,
    /// What it set aside when a disk of it has no identity, in the Trash or
    /// in a quarantine: no other job puts files there.
    #[serde(skip)]
    pub aside: Vec<(PathBuf, Fingerprint)>,
    /// What tells the disks of the job from a copy of one of them.
    #[serde(skip)]
    pub trace: JobTrace,
    /// An import from a device whose undo got to its end, and what stayed is
    /// whole: older jobs do not wait for it any more.
    #[serde(skip)]
    pub settled: bool,
}

/// The files and folders a job is sure to have moved, less the ones a
/// newer job moved again. The disk it wrote on has some of `made`, and the
/// one it took from has not all of `took`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JobTrace {
    pub made: Vec<PathBuf>,
    /// Not those of a copy that may still have its original: the files of
    /// a folder only go once all of them are copied.
    pub took: Vec<PathBuf>,
    /// Where each one of `took` went.
    pub moves: HashMap<PathBuf, PathBuf>,
    /// An undo of it began, so both may say anything.
    pub undo_began: bool,
    /// Since when files of `took` may be back at their place (RFC 3339): an
    /// undo of a job of no import began, or the job stopped before its end.
    pub back_since: Option<String>,
}

impl JobTrace {
    fn of(source_root: &Path, entries: &[Line], done: bool) -> JobTrace {
        // The line of a rename is written before it: the last one of a job
        // that did not end may not have happened.
        let sure = match entries.last() {
            Some(Line::Entry { op, .. }) if !done && op.is_rename() => {
                &entries[..entries.len() - 1]
            }
            _ => entries,
        };
        // The item the job was at when it stopped.
        let unfinished = match entries.last() {
            Some(Line::Entry { item, .. }) if !done => *item,
            _ => None,
        };
        let mut there_still: HashSet<PathBuf> = HashSet::new();
        let mut moved: std::collections::BTreeMap<PathBuf, Option<PathBuf>> = Default::default();
        let mut trashed = Vec::new();
        for line in sure {
            let Line::Entry {
                target,
                op,
                fp,
                item,
                ..
            } = line
            else {
                continue;
            };
            match op {
                Op::Moved { from, .. } | Op::DirMoved { from } if fp.is_some() => {
                    let from = absolute_from(source_root, from.clone());
                    if !op.is_rename() && item.is_some() && *item == unfinished {
                        there_still.insert(from.clone());
                    }
                    moved.insert(target.clone(), Some(from));
                }
                Op::Copied { .. } | Op::Extracted { .. } if fp.is_some() => {
                    moved.insert(target.clone(), None);
                }
                Op::RolledBack { temp } if temp.is_empty() => {
                    moved.remove(target);
                }
                // The rename could not cross to another disk: a copy began.
                Op::DirCreated | Op::Moved { via: Via::Copy, .. } => {
                    moved.remove(target);
                }
                Op::ArchiveTrashed { from, .. } => {
                    trashed.push(absolute_from(source_root, from.clone()));
                }
                _ => {}
            }
        }
        JobTrace {
            moves: moved
                .iter()
                .filter_map(|(to, from)| Some((from.clone()?, to.clone())))
                .collect(),
            took: (moved.values().flatten())
                .filter(|from| !there_still.contains(*from))
                .cloned()
                .chain(trashed)
                .collect(),
            made: moved.into_keys().collect(),
            undo_began: false,
            back_since: None,
        }
    }

    /// Where the job put what was at `path`, on its own or with its folder.
    pub fn went_to(&self, path: &Path) -> Option<PathBuf> {
        path.ancestors().find_map(|from| {
            let to = self.moves.get(from)?;
            let below = path.strip_prefix(from).ok()?;
            Some(if below.as_os_str().is_empty() {
                to.clone()
            } else {
                to.join(below)
            })
        })
    }
}

impl JobSummary {
    /// The same job with its disk at `root` now. Not for one that wrote or
    /// took anywhere else.
    pub(crate) fn at(mut self, root: &Path) -> JobSummary {
        let was = std::mem::replace(&mut self.root, root.to_path_buf());
        let now = |p: &mut PathBuf| *p = moved_root(p, &was, root);
        (self.left.iter_mut().chain(&mut self.aside)).for_each(|(p, _)| now(p));
        self.trace.made.iter_mut().for_each(now);
        self
    }

    /// Whether one of its disks has no identity.
    fn is_weak(&self) -> bool {
        self.disks.as_ref().is_some_and(|d| {
            let ends = d.root.iter().chain(&d.source);
            let named = d.keepers.iter().chain(&d.extra).map(|(_, k)| k);
            ends.chain(named).any(|k| k.weak)
        })
    }
}

/// The paths some job wrote, moved or took, compared as FAT does.
#[derive(Default)]
struct Touched(std::collections::HashSet<String>);

impl Touched {
    fn note(&mut self, source_root: &Path, entries: &[Line]) {
        for line in entries {
            let Line::Entry { target, op, .. } = line else {
                continue;
            };
            let from = match op {
                Op::Moved { from, .. }
                | Op::DirMoved { from }
                | Op::ArchiveTrash { from }
                | Op::ArchiveTrashed { from, .. } => Some(from),
                _ => None,
            };
            for path in from.into_iter().chain([target]) {
                let path = absolute_from(source_root, path.clone());
                self.0.insert(name_key(&path.to_string_lossy()));
            }
        }
    }

    /// `path`, or a folder above it, is one of them.
    fn has(&self, path: &Path) -> bool {
        path.ancestors()
            .any(|p| self.0.contains(&name_key(&p.to_string_lossy())))
    }
}

/// `path` of the folder `was`, which is at `now`. Any other stays as it is.
pub(crate) fn moved_root(path: &Path, was: &Path, now: &Path) -> PathBuf {
    match path.strip_prefix(was) {
        Ok(rel) if rel.as_os_str().is_empty() => now.to_path_buf(),
        Ok(rel) => now.join(rel),
        Err(_) => path.to_path_buf(),
    }
}

/// A parsed journal file.
struct Journal {
    job: String,
    path: PathBuf,
    undone: bool,
}

/// Journals in `<data>/jobs`, newest first. A missing folder means none.
fn journals(data_dir: &Path) -> Result<Vec<Journal>, WriteError> {
    let dir = data_dir.join("jobs");
    let read = match fs::read_dir(&dir) {
        Ok(read) => read,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(map_io(e, &dir)),
    };
    let mut out = Vec::new();
    for entry in read {
        let entry = entry?;
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let (job, undone) = if let Some(job) = name.strip_suffix(".undone.jsonl") {
            (job, true)
        } else if let Some(job) = name.strip_suffix(".jsonl") {
            (job, false)
        } else {
            continue;
        };
        if !valid_job_id(job) {
            continue;
        }
        out.push(Journal {
            job: job.to_string(),
            path: entry.path(),
            undone,
        });
    }
    // Ids start with a compact UTC time, so they sort by creation.
    out.sort_by(|a, b| b.job.cmp(&a.job));
    Ok(out)
}

/// Where the jobs that are not undone left files, and what they were. It says
/// where to look, and nothing about what is there now.
pub(crate) fn places_moved_to(data_dir: &Path) -> Vec<(PathBuf, Fingerprint)> {
    let mut out = Vec::new();
    for j in journals(data_dir).unwrap_or_default() {
        if j.undone {
            continue;
        }
        let Ok((_, entries, _)) = parse(&j.path) else {
            continue;
        };
        out.extend(entries.into_iter().filter_map(|line| match line {
            Line::Entry { target, fp, .. } => Some((target, fp?)),
            _ => None,
        }));
    }
    out
}

pub(crate) fn valid_job_id(job: &str) -> bool {
    !job.is_empty()
        && job
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Parses a journal. A last line without its newline is torn (crash while
/// appending, possibly inside a multi-byte character) and is ignored, also
/// when it reads as whole: [`Writer::resume`] cuts it, and nothing was done
/// after it. Any other bad line is an error. `done` is whether the last run
/// finished: an entry after a `done` line (a resumed run) clears it.
fn parse(path: &Path) -> Result<(Line, Vec<Line>, bool), WriteError> {
    let bytes = fs::read(path).map_err(|e| map_io(e, path))?;
    let whole = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    let lines: Vec<&[u8]> = bytes[..whole]
        .split(|&b| b == b'\n')
        .filter(|l| !l.trim_ascii().is_empty())
        .collect();
    let mut parsed = Vec::with_capacity(lines.len());
    for (i, raw) in lines.iter().enumerate() {
        match serde_json::from_slice::<Line>(raw) {
            Ok(line) => parsed.push(line),
            Err(e) => {
                return Err(WriteError::Journal(format!(
                    "{}: line {}: {e}",
                    path.display(),
                    i + 1
                )))
            }
        }
    }
    let mut iter = parsed.into_iter();
    let header = match iter.next() {
        Some(h @ Line::Header { .. }) => h,
        _ => {
            return Err(WriteError::Journal(format!(
                "{}: no header",
                path.display()
            )))
        }
    };
    let mut entries = Vec::new();
    let mut done = false;
    for line in iter {
        match line {
            Line::Entry { .. } => {
                entries.push(line);
                done = false;
            }
            Line::Done => done = true,
            Line::Header { .. } => {
                return Err(WriteError::Journal(format!(
                    "{}: second header",
                    path.display()
                )))
            }
        }
    }
    Ok((header, entries, done))
}

/// A move, copy or extracted file an organise journal records, as resume
/// needs it. Lines are reported in journal order: an intent and its
/// completion are two records (the later one supersedes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferRecord {
    /// The plan item it belongs to.
    pub item: Option<usize>,
    /// Absolute, inside the job's source root (the archive, for an
    /// extracted file).
    pub from: PathBuf,
    pub target: PathBuf,
    /// A copy (the source stays) rather than a move. False for an
    /// extracted file (what happens to its archive is an [`ArchiveRecord`]).
    pub copied: bool,
    /// The entry carries the target's fingerprint: the copy finished (a
    /// rename is journaled with it before it happens, so a move by rename
    /// is only done once the source is gone), or the extracted file was
    /// renamed into place.
    pub finished: bool,
    /// The target's fingerprint when `finished`.
    pub fp: Option<Fingerprint>,
    /// Set for a file extracted from the archive `from`.
    pub extracted: Option<ExtractedRecord>,
}

/// The archive entry behind an extracted [`TransferRecord`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedRecord {
    pub entry: String,
    /// The size and CRC-32 the archive lists.
    pub size: u64,
    pub crc32: Option<u32>,
    /// The job temp file (a bare name in `target`'s folder).
    pub temp: String,
    /// A later `rolled-back` line undid this intent.
    pub rolled_back: bool,
}

/// What happened to an archive after its files were extracted, one per
/// journal line, in order (the last line for an archive is its state).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveRecord {
    pub item: Option<usize>,
    /// The archive, absolute, inside the job's source root.
    pub from: PathBuf,
    pub step: ArchiveStep,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveStep {
    /// About to go to the Trash; `fp` is the archive's when journaled.
    /// Unresolved while no later line follows it.
    TrashIntent { fp: Option<Fingerprint> },
    /// In the Trash, at `trash` when the OS said where.
    Trashed { trash: Option<PathBuf> },
    /// Left where it was.
    Kept,
}

/// The source root and the entries of job `job`'s journal (not undone).
fn job_entries(data_dir: &Path, job: &str) -> Result<(PathBuf, Vec<Line>), WriteError> {
    if !valid_job_id(job) {
        return Err(WriteError::Journal(format!("not a job id: {job}")));
    }
    let path = data_dir.join("jobs").join(format!("{job}.jsonl"));
    let (header, entries, _) = parse(&path)?;
    let Line::Header {
        root, source_root, ..
    } = header
    else {
        unreachable!("parse returns a header first")
    };
    Ok((source_root.unwrap_or(root), entries))
}

/// The folders job `job`'s header says apply created before it began
/// (D19, outermost first) and the emulator data folders it may write into
/// (D17). Empty for journals written before these fields existed.
pub fn job_header_roots(
    data_dir: &Path,
    job: &str,
) -> Result<(Vec<PathBuf>, Vec<PathBuf>), WriteError> {
    if !valid_job_id(job) {
        return Err(WriteError::Journal(format!("not a job id: {job}")));
    }
    let journal = journals(data_dir)?
        .into_iter()
        .find(|j| j.job == job)
        .ok_or(WriteError::NothingToUndo)?;
    let (header, _, _) = parse(&journal.path)?;
    let Line::Header {
        created_roots,
        extra_roots,
        ..
    } = header
    else {
        unreachable!("parse returns a header first")
    };
    Ok((created_roots, extra_roots))
}

/// The library import job `job` carries out (its journal header's
/// `import`, library spec D23), undone or not; `None` for any other job.
pub fn job_import(
    data_dir: &Path,
    job: &str,
) -> Result<Option<crate::organize::ImportTag>, WriteError> {
    if !valid_job_id(job) {
        return Err(WriteError::Journal(format!("not a job id: {job}")));
    }
    let journal = journals(data_dir)?
        .into_iter()
        .find(|j| j.job == job)
        .ok_or(WriteError::NothingToUndo)?;
    let (header, _, _) = parse(&journal.path)?;
    let Line::Header { import, .. } = header else {
        unreachable!("parse returns a header first")
    };
    Ok(import)
}

/// The job whose journal header carries library import `import_id`
/// (D23), newest first, undone or not; `None` when no journal does (the
/// import stopped before its job began). Unreadable journals are skipped.
pub fn job_for_import(data_dir: &Path, import_id: &str) -> Result<Option<String>, WriteError> {
    for journal in journals(data_dir)? {
        let Ok((Line::Header { import, .. }, _, _)) = parse(&journal.path) else {
            continue;
        };
        if import.is_some_and(|t| t.import_id == import_id) {
            return Ok(Some(journal.job));
        }
    }
    Ok(None)
}

/// The targets job `job` journaled, in order, undone or not (the history
/// names an Extras job after the game folder its targets sit in).
pub fn job_targets(data_dir: &Path, job: &str) -> Result<Vec<PathBuf>, WriteError> {
    if !valid_job_id(job) {
        return Err(WriteError::Journal(format!("not a job id: {job}")));
    }
    let journal = journals(data_dir)?
        .into_iter()
        .find(|j| j.job == job)
        .ok_or(WriteError::NothingToUndo)?;
    let (_, entries, _) = parse(&journal.path)?;
    Ok(entries
        .into_iter()
        .filter_map(|line| match line {
            Line::Entry { target, .. } => Some(target),
            _ => None,
        })
        .collect())
}

/// How many items job `job` moved or sent to the Trash, undone or not.
pub fn job_items_moved(data_dir: &Path, job: &str) -> Result<usize, WriteError> {
    let journal = journals(data_dir)?
        .into_iter()
        .find(|j| j.job == job)
        .ok_or(WriteError::NothingToUndo)?;
    let (_, entries, _) = parse(&journal.path)?;
    let items: std::collections::HashSet<usize> = entries
        .into_iter()
        .filter_map(|line| match line {
            Line::Entry {
                op: Op::Moved { .. } | Op::DirMoved { .. } | Op::ArchiveTrashed { .. },
                item,
                ..
            } => item,
            _ => None,
        })
        .collect();
    Ok(items.len())
}

/// `from` made absolute against the source root (journals written by
/// hand or by a later format may keep it relative).
fn absolute_from(source_root: &Path, from: PathBuf) -> PathBuf {
    if from.is_absolute() {
        from
    } else {
        source_root.join(from)
    }
}

/// The moves, copies and extracted files journaled by job `job` (not
/// undone), in order.
pub fn job_transfers(data_dir: &Path, job: &str) -> Result<Vec<TransferRecord>, WriteError> {
    let (source_root, entries) = job_entries(data_dir, job)?;
    Ok(transfers(&source_root, entries))
}

/// What the journal of `job`, undone or not, and its undos say about the
/// files of a move; `None` when there is no journal to read.
pub(crate) fn move_trace(data_dir: &Path, job: &str) -> Option<MoveTrace> {
    let journal = journals(data_dir)
        .ok()?
        .into_iter()
        .find(|j| j.job == job)?;
    let (header, entries, _) = parse(&journal.path).ok()?;
    let Line::Header {
        root, source_root, ..
    } = header
    else {
        return None;
    };
    let source_root = source_root.unwrap_or(root);
    let back = undo_log::outcomes(data_dir, job, &entries);
    Some(MoveTrace::new(&source_root, entries, back))
}

fn transfers(source_root: &Path, entries: Vec<Line>) -> Vec<TransferRecord> {
    let mut out: Vec<TransferRecord> = Vec::new();
    for line in entries {
        let Line::Entry {
            target,
            op,
            fp,
            item,
            ..
        } = line
        else {
            continue;
        };
        let (from, copied, extracted) = match op {
            Op::Moved { from, .. } => (from, false, None),
            // Journaled with its fingerprint before the rename, like a
            // file renamed: done once the source is gone.
            Op::DirMoved { from } => (from, false, None),
            Op::Copied { from } => (from, true, None),
            Op::Extracted {
                from,
                entry,
                size,
                crc32,
                temp,
            } => (
                from,
                false,
                Some(ExtractedRecord {
                    entry,
                    size,
                    crc32,
                    temp,
                    rolled_back: false,
                }),
            ),
            Op::RolledBack { temp } => {
                // Its intent: the latest one naming the temp, not renamed.
                let intent = out.iter_mut().rev().find(|r| {
                    !r.finished && r.extracted.as_ref().is_some_and(|ex| ex.temp == temp)
                });
                if let Some(ex) = intent.and_then(|r| r.extracted.as_mut()) {
                    ex.rolled_back = true;
                }
                continue;
            }
            _ => continue,
        };
        out.push(TransferRecord {
            item,
            from: absolute_from(source_root, from),
            target,
            copied,
            finished: fp.is_some(),
            fp,
            extracted,
        });
    }
    out
}

/// The archive steps journaled by job `job` (not undone), in order.
pub fn job_archive_steps(data_dir: &Path, job: &str) -> Result<Vec<ArchiveRecord>, WriteError> {
    let (source_root, entries) = job_entries(data_dir, job)?;
    Ok(archive_steps(&source_root, entries))
}

fn archive_steps(source_root: &Path, entries: Vec<Line>) -> Vec<ArchiveRecord> {
    entries
        .into_iter()
        .filter_map(|line| {
            let Line::Entry { op, fp, item, .. } = line else {
                return None;
            };
            let (from, step) = match op {
                Op::ArchiveTrash { from } => (from, ArchiveStep::TrashIntent { fp }),
                Op::ArchiveTrashed { from, trash } => (from, ArchiveStep::Trashed { trash }),
                Op::ArchiveKept { from } => (from, ArchiveStep::Kept),
                _ => return None,
            };
            Some(ArchiveRecord {
                item,
                from: absolute_from(source_root, from),
                step,
            })
        })
        .collect()
}

/// Whether a journal sends an archive to the Trash with no line saying
/// where it went (a crash during the Trash call): only that journal can
/// still find the archive again, so it is never pruned.
fn has_unresolved_trash(path: &Path) -> bool {
    let Ok((
        Line::Header {
            root, source_root, ..
        },
        entries,
        _,
    )) = parse(path)
    else {
        return false;
    };
    let steps = archive_steps(&source_root.unwrap_or(root), entries);
    steps.iter().enumerate().any(|(i, s)| {
        matches!(s.step, ArchiveStep::TrashIntent { .. })
            && !steps[i + 1..].iter().any(|later| later.from == s.from)
    })
}

/// All journaled jobs, newest first.
pub fn list_jobs(data_dir: &Path) -> Result<Vec<JobSummary>, WriteError> {
    let mut out: Vec<JobSummary> = Vec::new();
    let mut touched = Touched::default();
    let mut newer = Touched::default();
    for journal in journals(data_dir)? {
        let summary = match parse(&journal.path) {
            Ok((
                Line::Header {
                    root,
                    source_root,
                    kind,
                    created_at,
                    group,
                    location,
                    disks,
                    extra_roots,
                    device,
                    ..
                },
                entries,
                done,
            )) => {
                let job = journal.job.clone();
                let from = source_root.as_deref().unwrap_or(&root);
                touched.note(from, &entries);
                let mut trace = JobTrace::default();
                if disks.is_some() && !journal.undone {
                    trace = JobTrace::of(from, &entries, done);
                    trace.made.retain(|p| !newer.has(p));
                    trace.took.retain(|p| !newer.has(p));
                    trace.moves.retain(|_, to| !newer.has(to));
                    trace.undo_began = undo_log::began(data_dir, &journal.job)
                        || (kind == JobKind::Bring && bring::is_undoing(data_dir, &journal.job));
                    trace.back_since = undo_log::undoing_since(data_dir, &journal.job)
                        .or_else(|| (!done).then(|| created_at.clone()));
                }
                if !journal.undone {
                    newer.note(from, &entries);
                }
                let weak = disks.as_ref().is_some_and(|d| {
                    let ends = d.root.iter().chain(&d.source);
                    ends.chain(d.extra.iter().map(|(_, e)| e)).any(|d| d.weak)
                });
                JobSummary {
                    aside: if weak {
                        set_aside_by(kind, &entries)
                    } else {
                        Vec::new()
                    },
                    job: job.clone(),
                    root,
                    created_at,
                    // A move of pictures also journals folders: what it
                    // moved is what counts (one it reduced is a new file and
                    // the old one removed).
                    entries: match kind {
                        JobKind::Covers => (entries.iter())
                            .filter(|l| {
                                matches!(
                                    l,
                                    Line::Entry {
                                        op: Op::Moved { .. } | Op::Removed { .. },
                                        ..
                                    }
                                )
                            })
                            .count(),
                        // The games that are there because of it.
                        JobKind::Device => games_done(&entries),
                        _ => entries.len(),
                    },
                    complete: done,
                    undone: journal.undone,
                    kind,
                    source_root,
                    extra_roots,
                    undoable: entries_undoable(&entries),
                    group,
                    location,
                    left: match &disks {
                        Some(d)
                            if (d.root.iter().chain(d.extra.iter().map(|(_, e)| e)))
                                .any(|r| r.weak) =>
                        {
                            left_by(&entries)
                        }
                        _ => Vec::new(),
                    },
                    settled: kind == JobKind::Bring
                        && bring::is_settled(&entries)
                        && !bring::is_undoing(data_dir, &job),
                    trace,
                    disks: disks.map(|d| *d),
                    device: device.map(|d| *d),
                }
            }
            _ => JobSummary {
                job: journal.job,
                root: PathBuf::new(),
                created_at: String::new(),
                entries: 0,
                complete: false,
                undone: journal.undone,
                kind: JobKind::default(),
                source_root: None,
                extra_roots: Vec::new(),
                undoable: false,
                group: None,
                location: None,
                device: None,
                disks: None,
                left: Vec::new(),
                aside: Vec::new(),
                trace: JobTrace::default(),
                settled: false,
            },
        };
        out.push(summary);
    }
    // A file that a job took away does not say that its disk did; one it
    // put elsewhere is looked for there.
    for job in out.iter_mut().filter(|j| j.is_weak()) {
        let trace = &job.trace;
        let source = job.source_root.as_deref().unwrap_or(&job.root);
        for (at, disk) in job
            .disks
            .iter_mut()
            .flat_map(|d| d.weak_mut(&job.root, source))
        {
            disk.files.retain(|f| {
                let path = f.path.split('/').fold(at.to_path_buf(), |p, c| p.join(c));
                !touched.has(&path) || trace.went_to(&path).is_some_and(|to| to.starts_with(at))
            });
        }
    }
    Ok(out)
}

/// The pictures are not games, but in a job of pictures alone. The lists of
/// the console never are.
fn games_done(entries: &[Line]) -> usize {
    let mut done = HashSet::new();
    let mut pictures = HashSet::new();
    let mut begun = HashSet::new();
    let mut outs = HashSet::new();
    for line in entries {
        match line {
            Line::Entry {
                op: Op::GameOut { out },
                item,
                ..
            } => match out {
                OutStep::Done { .. } => _ = outs.insert(*item),
                OutStep::Undone => _ = outs.remove(item),
                _ => {}
            },
            Line::Entry {
                op: Op::GameOpen(game),
                item,
                ..
            } if game.of != ItemOf::List => {
                begun.insert(*item);
                if !game.of.is_game() {
                    pictures.insert(*item);
                }
            }
            Line::Entry {
                op: Op::GameDone,
                item,
                ..
            } if begun.contains(item) => {
                done.insert(*item);
            }
            Line::Entry {
                op: Op::GameUndone,
                item,
                ..
            } => {
                done.remove(item);
            }
            _ => {}
        }
    }
    let alone = pictures.len() == begun.len();
    // Of a job that took games off, the ones that are not there.
    outs.len() + (done.iter().filter(|n| alone || !pictures.contains(n))).count()
}

/// What a journal of a copy to a device says.
pub(crate) struct DeviceLines {
    pub root: PathBuf,
    pub tag: DeviceTag,
    pub created_at: String,
    /// Each with the number of its game in the plan.
    pub steps: Vec<(usize, GameStep)>,
    pub complete: bool,
}

/// The lines of `job`, a copy to a device that is not undone.
pub(crate) fn device_lines(data_dir: &Path, job: &str) -> Result<DeviceLines, WriteError> {
    if !valid_job_id(job) {
        return Err(WriteError::NothingToUndo);
    }
    let path = data_dir.join("jobs").join(format!("{job}.jsonl"));
    let (header, entries, complete) = parse(&path).map_err(|e| match e {
        WriteError::Io(e) if e.kind() == ErrorKind::NotFound => WriteError::NothingToUndo,
        e => e,
    })?;
    let bad = |why: &str| WriteError::Journal(format!("{}: {why}", path.display()));
    let Line::Header {
        root,
        created_at,
        device: Some(tag),
        kind: JobKind::Device,
        ..
    } = header
    else {
        return Err(bad("it is not of a device"));
    };
    if let Some(why) = undo_refusal(&entries) {
        return Err(bad(why));
    }
    let steps = (entries.into_iter())
        .map(|line| {
            let Line::Entry {
                op,
                item: Some(item),
                ..
            } = line
            else {
                return None;
            };
            let step = match op {
                Op::GameOpen(game) => GameStep::Open(game),
                Op::GameReady { files } => GameStep::Ready(files),
                Op::GameNaming => GameStep::Naming,
                Op::GameUnnamed => GameStep::Unnamed,
                Op::GameListed(list) => GameStep::Listed(list),
                Op::GameDone => GameStep::Done,
                Op::GameDropped { why } => GameStep::Dropped(why),
                Op::GameUndoing => GameStep::Undoing,
                Op::GameUndone => GameStep::Undone,
                Op::GameOut { out } => GameStep::Out(out),
                _ => return None,
            };
            Some((item, step))
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| bad("a line is not of a device"))?;
    Ok(DeviceLines {
        root,
        tag: *tag,
        created_at,
        steps,
        complete,
    })
}

/// Where the plan of `job` is, in the folder of the journals.
pub(crate) fn plan_path(jobs: &Path, job: &str) -> PathBuf {
    jobs.join(format!("{job}.plan.json"))
}

/// The files a job left at their targets, the smallest first.
fn left_by(entries: &[Line]) -> Vec<(PathBuf, Fingerprint)> {
    let mut left: std::collections::BTreeMap<&Path, Fingerprint> = Default::default();
    for line in entries {
        if let Line::Entry {
            target,
            op: Op::Moved { .. } | Op::Copied { .. } | Op::Extracted { .. } | Op::CopiedIn { .. },
            fp: Some(fp),
            ..
        } = line
        {
            left.insert(target, *fp);
        }
    }
    let mut left: Vec<_> = left
        .into_iter()
        .map(|(p, fp)| (p.to_path_buf(), fp))
        .collect();
    left.sort_by_key(|(_, fp)| fp.size);
    left
}

/// What a job sent to the Trash, where it is there and what it was, and
/// for one of duplicates what is in its quarantine.
fn set_aside_by(kind: JobKind, entries: &[Line]) -> Vec<(PathBuf, Fingerprint)> {
    let mut out = match kind {
        JobKind::Dedupe => left_by(entries),
        _ => Vec::new(),
    };
    let mut going: HashMap<&Path, Fingerprint> = HashMap::new();
    for line in entries {
        let Line::Entry { op, fp, .. } = line else {
            continue;
        };
        match (op, fp) {
            (Op::ArchiveTrash { from }, Some(fp)) => {
                going.insert(from, *fp);
            }
            (Op::ArchiveTrashed { from, trash }, _) => {
                let was = going.get(from.as_path());
                out.extend(trash.clone().zip(was.copied()));
            }
            _ => {}
        }
    }
    out
}

/// Undoes the newest job that is not undone yet (archives come back from
/// the OS Trash).
pub fn undo_last(data_dir: &Path) -> Result<UndoReport, WriteError> {
    undo_last_with(data_dir, &trash::OsTrash)
}

/// [`undo_last`], bringing archives back from `trash`.
pub fn undo_last_with(
    data_dir: &Path,
    trash: &dyn trash::TrashBackend,
) -> Result<UndoReport, WriteError> {
    let journal = journals(data_dir)?
        .into_iter()
        .find(|j| !j.undone)
        .ok_or(WriteError::NothingToUndo)?;
    undo_journal(data_dir, &journal, trash)
}

/// Undoes the job `job` (an id from [`list_jobs`]); archives come back
/// from the OS Trash.
pub fn undo_job(data_dir: &Path, job: &str) -> Result<UndoReport, WriteError> {
    undo_job_with(data_dir, job, &trash::OsTrash)
}

/// [`undo_job`], bringing archives back from `trash`.
pub fn undo_job_with(
    data_dir: &Path,
    job: &str,
    trash: &dyn trash::TrashBackend,
) -> Result<UndoReport, WriteError> {
    undo_one(data_dir, job, trash).map_err(WriteError::or_denied)
}

/// [`undo_job_with`], for one job of several.
fn undo_one(
    data_dir: &Path,
    job: &str,
    trash: &dyn trash::TrashBackend,
) -> Result<UndoReport, WriteError> {
    if !valid_job_id(job) {
        return Err(WriteError::NothingToUndo);
    }
    let journal = journals(data_dir)?
        .into_iter()
        .find(|j| j.job == job && !j.undone)
        .ok_or(WriteError::NothingToUndo)?;
    undo_journal(data_dir, &journal, trash)
}

/// Undoes a journal, newest line first. Undo is idempotent: an undo
/// stopped half way (an error, a crash) is simply run again, and finds
/// what it already did done (files gone, archives back). A file that fails
/// or that is open does not stop the others: the undo ends with
/// [`WriteError::Unfinished`], which names it, and the job stays to be undone
/// again. A file that changed since, or whose place is taken, is the user's
/// to settle: the report names it and the job is done.
fn undo_journal(
    data_dir: &Path,
    journal: &Journal,
    trash: &dyn trash::TrashBackend,
) -> Result<UndoReport, WriteError> {
    let (header, entries, _) = parse(&journal.path)?;
    if let Line::Header { kind, .. } = &header {
        not_of_a_card(*kind, &journal.job)?;
    }
    if (entries.iter()).any(|l| matches!(l, Line::Entry { op, .. } if op.is_of_device())) {
        let why = format!("{}: a line is of a device", journal.path.display());
        return Err(WriteError::Journal(why));
    }
    let Line::Header {
        root,
        source_root,
        created_roots,
        extra_roots,
        overrides_dir,
        kind,
        import,
        ..
    } = header
    else {
        unreachable!("parse returns a header first")
    };
    let source_root = source_root.unwrap_or_else(|| root.clone());
    // Refuse before touching anything: undoing part of a journal from a
    // newer build would leave the library half reverted.
    if let Some(why) = undo_refusal(&entries) {
        return Err(WriteError::Journal(why.to_string()));
    }
    // Every undo needs its root (A.2 D31): with the card pulled every
    // target would look gone and the job would be marked undone for
    // nothing. Report it like a write to a missing volume (a pause). An
    // organise undo needs its source too (below).
    let organise = |pred: fn(&Op) -> bool| {
        entries
            .iter()
            .any(|e| matches!(e, Line::Entry { op, .. } if pred(op)))
    };
    if !root.is_dir() {
        return Err(WriteError::Denied(root));
    }
    let takes_from_source = |op: &Op| {
        matches!(
            op,
            Op::Moved { .. }
                | Op::DirMoved { .. }
                | Op::Copied { .. }
                | Op::ArchiveTrash { .. }
                | Op::ArchiveTrashed { .. }
        )
    };
    if organise(takes_from_source) && !source_root.is_dir() {
        return Err(WriteError::Denied(source_root));
    }
    // An emulator data folder on a card of its own, too: without it, what
    // the job put there would look gone. One the job made may be undone.
    let away = extra_roots.iter().find(|r| {
        !r.is_dir()
            && !created_roots.contains(r)
            && entries
                .iter()
                .any(|e| matches!(e, Line::Entry { target, .. } if target.starts_with(r)))
    });
    if let Some(root) = away {
        return Err(WriteError::Denied(root.clone()));
    }
    let disks = Disks::of(
        [root.as_path(), source_root.as_path()]
            .into_iter()
            .chain(extra_roots.iter().map(PathBuf::as_path)),
    );
    let backups = data_dir.join("backups").join(&journal.job);
    let mut report = UndoReport {
        job: journal.job.clone(),
        removed: Vec::new(),
        restored: Vec::new(),
        skipped_modified: Vec::new(),
        skipped_occupied: Vec::new(),
        dirs_removed: Vec::new(),
        dirs_kept: Vec::new(),
        archive_lost: Vec::new(),
    };
    let mut ctx = undo_organize::Ctx {
        root: &root,
        source_root: &source_root,
        disks: &disks,
        extra_roots: &extra_roots,
        overrides_dir: overrides_dir.as_deref().unwrap_or(data_dir),
        job: &journal.job,
        counter: 0,
        overrides: Vec::new(),
        choices: Vec::new(),
        lost_archives: Default::default(),
        lost_items: Default::default(),
        settled_temps: Default::default(),
        staying: Default::default(),
        unmade: undo_log::unmade(&source_root, &entries),
        sure: true,
        ino: None,
        data_dir,
        log: None,
        left: Vec::new(),
        held: Default::default(),
        returned: Default::default(),
        denied: None,
        open: Vec::new(),
    };
    undo_organize::put_back_asides(&ctx, &entries, &mut report);
    let mut games = undo_organize::Games::read(&ctx, &entries);
    // What leaves together comes back together.
    let sets = match kind {
        JobKind::Dedupe => crate::dedupe::apply::items_together(data_dir, &journal.job),
        _ => Vec::new(),
    };
    let mut looked_at: std::collections::HashSet<usize> = Default::default();
    // The library follows what goes back file by file, and a game of it is
    // never split between two places.
    if import.is_some() && organise(|op| matches!(op, Op::Moved { .. } | Op::DirMoved { .. })) {
        ctx.log = Some(undo_log::UndoLog::begin(
            data_dir,
            &journal.job,
            entries.len(),
        )?);
    } else {
        undo_log::note_undoing(data_dir, &journal.job);
    }
    look_at_games(&mut ctx, &mut games, &sets, None, &mut report)?;
    // Archives first: an extracted file is only deleted once its archive
    // is back (or never left).
    undo_organize::restore_archives(&mut ctx, &entries, trash, &mut report)?;
    // A target replaced twice in one job (a gamelist written by a run and
    // its resume) shares one backup holding the original bytes: once the
    // last write is restored, the earlier replace entries are done too.
    let mut restored_here: std::collections::BTreeSet<PathBuf> = std::collections::BTreeSet::new();
    let lines = entries.len();
    for (n, entry) in entries.iter().rev().enumerate() {
        let Line::Entry {
            target,
            op,
            sha1,
            fp,
            item,
            ino,
            beside: _,
        } = entry
        else {
            continue;
        };
        let (target, op, item) = (target.clone(), op.clone(), *item);
        let (sha1, fp, ino) = (sha1.clone(), *fp, *ino);
        // Its newer line could not be undone: this one waits for it.
        if ctx.is_left(&target) || item.is_some_and(|i| ctx.held.contains(&i)) {
            continue;
        }
        // On a disk that left every file looks gone, that is, undone.
        disks.still_there()?;
        // The game may have been started while others went back.
        if let Some(item) = item.filter(|item| !looked_at.contains(item)) {
            looked_at.extend(undo_organize::together(&sets, item));
            if !ctx.staying.contains_key(&item) {
                look_at_games(&mut ctx, &mut games, &sets, Some(item), &mut report)?;
                if ctx.held.contains(&item) {
                    continue;
                }
            }
        }
        if let Some(why) = ctx.unmade.get(&(lines - 1 - n)).copied() {
            undo_organize::skip_unmade(&ctx, &target, &op, fp, why, &mut report);
            continue;
        }
        ctx.sure = ino.is_some() || !op.is_rename();
        ctx.ino = ino;
        let place = target.clone();
        let old_place = match &op {
            Op::Moved { from, .. } | Op::DirMoved { from } => {
                Some(absolute_from(&source_root, from.clone()))
            }
            _ => None,
        };
        let restored = report.restored.len();
        let line = Undoing {
            n,
            target,
            op,
            sha1,
            fp,
            item,
        };
        if let Err(e) = undo_line(&mut ctx, line, &backups, &mut restored_here, &mut report) {
            ctx.leave(place, e)?;
            ctx.hold(item, old_place.as_deref());
        } else if report.restored.len() > restored {
            ctx.returned.extend(item);
        }
    }
    undo_organize::restore_overrides(&mut ctx)?;
    undo_organize::restore_choices(&mut ctx)?;
    disks.still_there()?;
    // Target folders apply created before the job began (D19): last, once
    // everything the job put in them is gone.
    undo_organize::remove_created_roots(
        &ctx,
        &created_roots,
        kind == JobKind::Structure,
        &mut report,
    );
    if !ctx.left.is_empty() {
        return Err(WriteError::Unfinished {
            done: report.restored.len() + report.removed.len(),
            left: ctx.left,
            denied: ctx.denied.filter(|_| report.dirs_removed.is_empty()),
            open: ctx.open,
        });
    }
    if let Some(log) = &mut ctx.log {
        log.done()?;
    }
    let undone = journal
        .path
        .with_file_name(format!("{}.undone.jsonl", journal.job));
    fs::rename(&journal.path, &undone).map_err(|e| map_io(e, &journal.path))?;
    let _ = fs::remove_file(undo_log::undoing_path(data_dir, &journal.job));
    Ok(report)
}

/// Which games stay whole where they are, of all or of one and those that
/// left with it (`sets`).
fn look_at_games(
    ctx: &mut undo_organize::Ctx<'_>,
    games: &mut undo_organize::Games<'_>,
    sets: &[Vec<usize>],
    only: Option<usize>,
    report: &mut UndoReport,
) -> Result<(), WriteError> {
    let open = if ctx.log.is_some() {
        let look = undo_organize::items_that_stay(ctx, games, only, report)?;
        ctx.staying.extend(look.stay);
        for (item, file, e) in look.untold {
            ctx.leave(file, e)?;
            ctx.held.insert(item);
        }
        look.open
    } else {
        let (stay, open) = undo_organize::items_in_use(ctx, games, sets, only);
        let stay = stay.into_iter().map(|i| (i, undo_organize::Stay::Open));
        ctx.staying.extend(stay);
        open
    };
    open.into_iter().for_each(|file| ctx.has_open(file));
    Ok(())
}

/// One line of a journal being undone, the `n`th from its end.
struct Undoing {
    n: usize,
    target: PathBuf,
    op: Op,
    sha1: Option<String>,
    fp: Option<Fingerprint>,
    item: Option<usize>,
}

/// A playlist or a list of games, by its extension.
fn is_list(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str());
    ext.is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("xml"))
}

/// Undoes one line. A target replaced twice in one job is restored once
/// (`restored_here`).
fn undo_line(
    ctx: &mut undo_organize::Ctx<'_>,
    line: Undoing,
    backups: &Path,
    restored_here: &mut std::collections::BTreeSet<PathBuf>,
    report: &mut UndoReport,
) -> Result<(), WriteError> {
    let Undoing {
        n,
        target,
        op,
        sha1,
        fp,
        item,
    } = line;
    // Organise ops never read whole files unless a CRC must decide.
    if undo_organize::is_organize_op(&op) {
        undo_organize::undo_entry(ctx, target, op, fp, item, report)?;
        return Ok(());
    }
    // The playlist of an item whose archive is lost stays with its
    // extracted files.
    if item.is_some_and(|i| ctx.lost_items.contains(&i)) {
        return Ok(());
    }
    let target = ensure_within(ctx.root, &target)?;
    if matches!(op, Op::Replaced { .. }) && restored_here.contains(&target) {
        return Ok(());
    }
    // A fill entry without its checksum cannot prove the file is still
    // the one the job wrote: leave it.
    let Some(sha1) = sha1 else {
        report.skipped_modified.push(target);
        return Ok(());
    };
    let current = match fs::read(&target) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(map_io(e, &target)),
    };
    match (op, current) {
        // Already gone: nothing to remove.
        (Op::Created, None) => {}
        (Op::Replaced { .. }, None) => report.skipped_modified.push(target),
        (Op::Removed { backup }, None) => {
            let backup = ensure_within(backups, &backup)?;
            let old = fs::read(&backup).map_err(|e| map_io(e, &backup))?;
            if let Some(parent) = target.parent() {
                remove_apple_doubles(&create_dirs(parent)?);
            }
            let tmp = format!(".coverly-undo-{}-{n}.tmp", ctx.job);
            atomic_write(&target, &old, &tmp)?;
            restored_here.insert(target.clone());
            report.restored.push(target);
        }
        // The delete never happened (crash between journal and delete).
        (Op::Removed { .. }, Some(bytes)) if sha1_hex(&bytes) == sha1 => {}
        (Op::Removed { .. }, Some(_)) => report.skipped_modified.push(target),
        (_, Some(bytes)) if sha1_hex(&bytes) != sha1 => report.skipped_modified.push(target),
        // A program may write its lists, not the pictures.
        (Op::Created, Some(bytes)) if is_list(&target) => {
            if undo_organize::delete_list(ctx, &target, &bytes)? {
                report.removed.push(target);
            } else {
                report.skipped_modified.push(target);
            }
        }
        (Op::Created, Some(_)) => {
            noclobber::remove_file(&target).map_err(|e| map_io(e, &target))?;
            report.removed.push(target);
        }
        (Op::Replaced { backup }, Some(_)) => {
            let backup = ensure_within(backups, &backup)?;
            let old = fs::read(&backup).map_err(|e| map_io(e, &backup))?;
            let tmp = format!(".coverly-undo-{}-{n}.tmp", ctx.job);
            atomic_write(&target, &old, &tmp)?;
            restored_here.insert(target.clone());
            report.restored.push(target);
        }
        // Organise ops are undone above; unknown ones refused before.
        (
            Op::Moved { .. }
            | Op::Copied { .. }
            | Op::DirCreated
            | Op::DirMoved { .. }
            | Op::OverrideMoved { .. }
            | Op::ChoiceMoved { .. }
            | Op::Extracted { .. }
            | Op::RolledBack { .. }
            | Op::ArchiveTrash { .. }
            | Op::ArchiveTrashed { .. }
            | Op::ArchiveKept { .. }
            | Op::DirRemoved
            | Op::CopiedIn { .. }
            | Op::GameOpen(_)
            | Op::GameReady { .. }
            | Op::GameNaming
            | Op::GameUnnamed
            | Op::GameListed(_)
            | Op::GameDone
            | Op::GameDropped { .. }
            | Op::GameUndoing
            | Op::GameUndone
            | Op::GameOut { .. }
            | Op::BringSettled
            | Op::Unknown,
            _,
        ) => unreachable!("handled or refused before reading the target"),
    }
    Ok(())
}

/// The jobs newer than `job` that are not undone and wrote under its
/// root (or above it), or took files from there (a later organise of the
/// organised tree): undoing `job` alone would orphan what they wrote or
/// moved on (art and gamelists of ROMs an organise undo moves back, ROMs
/// already moved elsewhere). Newest first.
pub fn later_jobs(data_dir: &Path, job: &str) -> Result<Vec<JobSummary>, WriteError> {
    later_jobs_at(data_dir, job, None)
}

/// [`later_jobs`] when the root of `job` may be at the path `now`.
pub(crate) fn later_jobs_at(
    data_dir: &Path,
    job: &str,
    now: Option<&Path>,
) -> Result<Vec<JobSummary>, WriteError> {
    let jobs = list_jobs(data_dir)?;
    let this = jobs
        .iter()
        .find(|j| j.job == job)
        .ok_or(WriteError::NothingToUndo)?;
    let roots: Vec<PathBuf> = [Some(&*this.root), now]
        .into_iter()
        .flatten()
        .map(Path::to_path_buf)
        .collect();
    Ok(jobs
        .into_iter()
        .filter(|j| {
            j.job.as_str() > job
                && !j.undone
                && !j.settled
                && !j.root.as_os_str().is_empty()
                // It only added to a card, and reads the library.
                && j.kind != JobKind::Device
                && std::iter::once(&j.root)
                    // That one is of a card, and it only read it.
                    .chain(j.source_root.as_ref().filter(|_| j.kind != JobKind::Bring))
                    .any(|p| roots.iter().any(|r| p.starts_with(r) || r.starts_with(p)))
        })
        .collect())
}

/// Undoes every job of `jobs`, newest first (the order they must be
/// undone in). Every job must exist and not be undone yet, checked before
/// anything is touched; the first failure stops the rest.
pub fn undo_jobs_in_order(data_dir: &Path, jobs: &[String]) -> Result<Vec<UndoReport>, WriteError> {
    undo_jobs_in_order_with(data_dir, jobs, &trash::OsTrash)
}

/// [`undo_jobs_in_order`], bringing archives back from `trash`.
pub fn undo_jobs_in_order_with(
    data_dir: &Path,
    jobs: &[String],
    trash: &dyn trash::TrashBackend,
) -> Result<Vec<UndoReport>, WriteError> {
    match undo_jobs_until_error(data_dir, jobs, trash) {
        (reports, None) => Ok(reports),
        (_, Some(e)) => Err(e),
    }
}

/// `jobs` newest first, each known and not undone yet.
fn undo_order<'j>(data_dir: &Path, jobs: &'j [String]) -> Result<Vec<&'j str>, WriteError> {
    let mut ids: Vec<&str> = jobs.iter().map(String::as_str).collect();
    ids.sort_unstable_by(|a, b| b.cmp(a));
    ids.dedup();
    let known = journals(data_dir)?;
    if ids
        .iter()
        .any(|id| !valid_job_id(id) || !known.iter().any(|j| j.job == *id && !j.undone))
    {
        return Err(WriteError::NothingToUndo);
    }
    // Nothing of the others is undone either.
    for j in known.iter().filter(|j| !j.undone && ids.contains(&&*j.job)) {
        not_of_a_card(header_kind_group(&j.path).0, &j.job)?;
    }
    Ok(ids)
}

/// What a card has to be asked about is not undone without it.
fn not_of_a_card(kind: JobKind, job: &str) -> Result<(), WriteError> {
    match kind {
        JobKind::Device => Err(WriteError::DeviceJob(job.to_string())),
        JobKind::Bring => Err(WriteError::NeedsDevice(job.to_string())),
        _ => Ok(()),
    }
}

/// [`undo_jobs_in_order_with`], telling what was undone before a failure:
/// those journals are done with, and the caller has to say so. A file that
/// cannot go back does not stop the other parts of its group.
pub fn undo_jobs_until_error(
    data_dir: &Path,
    jobs: &[String],
    trash: &dyn trash::TrashBackend,
) -> (Vec<UndoReport>, Option<WriteError>) {
    let ids = match undo_order(data_dir, jobs) {
        Ok(ids) => ids,
        Err(e) => return (Vec::new(), Some(e)),
    };
    let mut out = Vec::with_capacity(ids.len());
    let mut unfinished: Option<Unfinished> = None;
    for id in ids {
        if unfinished.as_ref().is_some_and(|u| !u.lets(data_dir, id)) {
            break;
        }
        match undo_one(data_dir, id, trash) {
            Ok(report) => out.push(report),
            Err(WriteError::Unfinished {
                done,
                left,
                denied,
                open,
            }) => {
                let so_far = unfinished.get_or_insert_with(|| Unfinished {
                    group: group_of(data_dir, id),
                    done: 0,
                    left: Vec::new(),
                    denied: denied.clone(),
                    open: Vec::new(),
                });
                so_far.denied = so_far.denied.take().filter(|_| denied.is_some());
                so_far.done += done;
                so_far.left.extend(left);
                so_far.open.extend(open);
            }
            Err(e) => return (out, Some(e)),
        }
    }
    let stopped = unfinished.map(|u| {
        let e = WriteError::Unfinished {
            done: u.done,
            left: u.left,
            denied: u.denied,
            open: u.open,
        };
        if out.is_empty() {
            e.or_denied()
        } else {
            e
        }
    });
    (out, stopped)
}

/// What the undo of several jobs has left so far.
struct Unfinished {
    group: Option<String>,
    done: usize,
    left: Vec<(PathBuf, String)>,
    denied: Option<PathBuf>,
    open: Vec<PathBuf>,
}

impl Unfinished {
    /// Whether job `id` can be undone all the same: another part of the same
    /// group that needs no place where a file was left.
    fn lets(&self, data_dir: &Path, id: &str) -> bool {
        if self.group.is_none() || group_of(data_dir, id) != self.group {
            return false;
        }
        let journals = journals(data_dir).unwrap_or_default();
        let Some(Ok((header, entries, _))) = (journals.iter())
            .find(|j| j.job == id)
            .map(|j| parse(&j.path))
        else {
            return false;
        };
        let Line::Header {
            root, source_root, ..
        } = header
        else {
            return false;
        };
        let mut places = Touched::default();
        places.note(source_root.as_deref().unwrap_or(&root), &entries);
        !self.left.iter().any(|(path, _)| places.has(path))
    }
}

/// The group of job `id`, when it has one.
fn group_of(data_dir: &Path, id: &str) -> Option<String> {
    let journals = journals(data_dir).ok()?;
    let journal = journals.iter().find(|j| j.job == id)?;
    header_kind_group(&journal.path).1
}

/// The jobs whose journal was undone; none when the folder cannot be read.
pub fn undone_jobs(data_dir: &Path) -> std::collections::HashSet<String> {
    journals(data_dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|j| j.undone)
        .map(|j| j.job)
        .collect()
}

/// Every not-undone journal of `job`'s group, newest first; just `job`
/// when it has no group (library A.2 D31). `job` itself may be undone
/// already: an undo that stopped halfway goes on with the rest of its
/// group. `NothingToUndo` when `job` is unknown or nothing is left.
pub fn group_members(data_dir: &Path, job: &str) -> Result<Vec<JobSummary>, WriteError> {
    if !valid_job_id(job) {
        return Err(WriteError::NothingToUndo);
    }
    let jobs = list_jobs(data_dir)?;
    let this = jobs
        .iter()
        .find(|j| j.job == job)
        .ok_or(WriteError::NothingToUndo)?;
    let group = this.group.clone();
    let left: Vec<JobSummary> = jobs
        .into_iter()
        .filter(|j| !j.undone)
        .filter(|j| j.job == job || (group.is_some() && j.group == group))
        .collect();
    if left.is_empty() {
        return Err(WriteError::NothingToUndo);
    }
    Ok(left)
}

/// Undoes `job`'s whole group (OS Trash for archives).
pub fn undo_group(data_dir: &Path, job: &str) -> Result<Vec<UndoReport>, WriteError> {
    undo_group_with(data_dir, job, &trash::OsTrash)
}

/// Undoes every journal of `job`'s group, newest first, after checking
/// that every member's root is a folder: a group with a pulled drive is
/// refused whole with `Denied(root)`, nothing touched (A.2 D31).
pub fn undo_group_with(
    data_dir: &Path,
    job: &str,
    trash: &dyn trash::TrashBackend,
) -> Result<Vec<UndoReport>, WriteError> {
    let members = group_members(data_dir, job)?;
    for m in &members {
        not_of_a_card(m.kind, &m.job)?;
    }
    if let Some(missing) = members.iter().find(|m| !m.root.is_dir()) {
        return Err(WriteError::Denied(missing.root.clone()));
    }
    let ids: Vec<String> = members.into_iter().map(|m| m.job).collect();
    undo_jobs_in_order_with(data_dir, &ids, trash)
}

/// Days an organise, duplicates or Extras journal is kept even beyond the
/// newest `keep`.
pub const KEEP_ORGANIZE_DAYS: u32 = 90;

/// Prunes journals (and their backups and plans), counting fill, removal,
/// organise, duplicates and Extras jobs separately: [`prune_jobs_at`] with
/// [`KEEP_ORGANIZE_DAYS`] and the current time.
pub fn prune_jobs(data_dir: &Path, keep: usize) -> Result<(), WriteError> {
    prune_jobs_at(data_dir, keep, KEEP_ORGANIZE_DAYS, SystemTime::now())
}

/// Keeps the newest `keep` fill journals, the newest `keep` organise
/// journals and so on for each kind, plus every one that is not a fill, or
/// is one that only took images away («Quitar», one job each), and is
/// younger than `keep_organize_days` at `now` (its id gives its age), and
/// every copy to a device that is paused; deletes the rest with their `backups/<job>` and
/// `jobs/<job>.plan.json`. A few fill runs must never destroy the only way
/// to put hundreds of moved ROMs back, and a burst of tag edits in the
/// game panel never pushes an organise journal out. What a pruned fill
/// wrote is still known ([`filled_files`]).
pub fn prune_jobs_at(
    data_dir: &Path,
    keep: usize,
    keep_organize_days: u32,
    now: SystemTime,
) -> Result<(), WriteError> {
    let max_age = Duration::from_secs(u64::from(keep_organize_days) * 86_400);
    let young = |job: &str| {
        parse_compact_utc(job)
            .is_some_and(|at| now.duration_since(at).map_or(true, |age| age < max_age))
    };
    // A group is one job (A.2 D31): counted once for each kind of it, and
    // kept whole when any of its members is.
    let mut counts: HashMap<(JobKind, bool), usize> = HashMap::new();
    let mut counted: HashMap<(String, JobKind), bool> = HashMap::new();
    let mut group_kept: HashSet<String> = HashSet::new();
    let mut found = Vec::new();
    let with_files = crate::devices::keep::jobs_with_files(data_dir)?;
    for journal in journals(data_dir)? {
        let (kind, group) = header_kind_group(&journal.path);
        let mut decide = || {
            let removal = kind == JobKind::Fill && filled::only_removes(&journal.path);
            let count = counts.entry((kind, removal)).or_default();
            *count += 1;
            *count <= keep || ((kind != JobKind::Fill || removal) && young(&journal.job))
        };
        let kept = match &group {
            Some(g) => *(counted.entry((g.clone(), kind))).or_insert_with(decide),
            None => decide(),
        };
        // A copy that did not end is the only one that knows what it left
        // half written on a card, and so is an import from one.
        let of_card = matches!(kind, JobKind::Device | JobKind::Bring);
        let paused = || of_card && !journal.undone && !is_complete(&journal.path);
        // Nor is what a card had, and is kept on the computer, without the
        // journal that says all of it.
        let kept = kept || paused() || with_files.contains(&journal.job);
        if let Some(g) = group.as_ref().filter(|_| kept) {
            group_kept.insert(g.clone());
        }
        found.push((journal, group, kept));
    }
    let gone: Vec<Journal> = found
        .into_iter()
        .filter(|(journal, group, kept)| {
            let kept = *kept || group.as_ref().is_some_and(|g| group_kept.contains(g));
            !kept && !has_unresolved_trash(&journal.path)
        })
        .map(|(journal, ..)| journal)
        .collect();
    // Best effort: on a full disk pruning is what makes room.
    let _ = filled::remember(data_dir, &gone.iter().collect::<Vec<_>>());
    for journal in gone {
        fs::remove_file(&journal.path).map_err(|e| map_io(e, &journal.path))?;
        let plan = plan_path(&data_dir.join("jobs"), &journal.job);
        remove_if_present(&plan, |p| fs::remove_file(p))?;
        remove_if_present(&undo_log::log_path(data_dir, &journal.job), |p| {
            fs::remove_file(p)
        })?;
        remove_if_present(&undo_log::undoing_path(data_dir, &journal.job), |p| {
            fs::remove_file(p)
        })?;
        remove_if_present(&data_dir.join("backups").join(&journal.job), |p| {
            fs::remove_dir_all(p)
        })?;
    }
    Ok(())
}

/// The last run of the journal at `path` got to its end.
fn is_complete(path: &Path) -> bool {
    parse(path).is_ok_and(|(_, _, done)| done)
}

/// `remove(path)`, where a missing `path` is no error.
fn remove_if_present(
    path: &Path,
    remove: impl Fn(&Path) -> io::Result<()>,
) -> Result<(), WriteError> {
    match remove(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(map_io(e, path)),
        _ => Ok(()),
    }
}

/// The kind and group in a journal's header line; fill and no group when
/// it cannot be read.
fn header_kind_group(path: &Path) -> (JobKind, Option<String>) {
    use std::io::{BufRead, BufReader, Read};
    let Ok(file) = File::open(path) else {
        return (JobKind::Fill, None);
    };
    let mut first = Vec::new();
    if BufReader::new(file.take(1 << 16))
        .read_until(b'\n', &mut first)
        .is_err()
    {
        return (JobKind::Fill, None);
    }
    match serde_json::from_slice::<Line>(&first) {
        Ok(Line::Header { kind, group, .. }) => (kind, group),
        _ => (JobKind::Fill, None),
    }
}

/// `path` moved from under `from` to the same place under `to`, compared
/// component-wise (`/a/b extra` is not under `/a/b`); `None` when it is
/// not under `from`.
pub fn rebased_path(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    if rest.as_os_str().is_empty() {
        Some(to.to_path_buf())
    } else {
        Some(to.join(rest))
    }
}

/// The journal of not-undone job `job` and its bytes without a torn
/// last line.
fn journal_bytes(data_dir: &Path, job: &str) -> Result<(PathBuf, Vec<u8>), WriteError> {
    if !valid_job_id(job) {
        return Err(WriteError::Journal(format!("not a job id: {job}")));
    }
    let path = data_dir.join("jobs").join(format!("{job}.jsonl"));
    let mut bytes = fs::read(&path).map_err(|e| map_io(e, &path))?;
    if bytes.last().is_some_and(|&b| b != b'\n') {
        let keep = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        bytes.truncate(keep);
    }
    Ok((path, bytes))
}

/// How many of the files paused job `job` wrote under `from` are at the
/// same relative path under `to` with the bytes it wrote: `(found,
/// sampled)`, at most `max` sampled (library A.2 §29, check 5). The
/// latest line per target counts; a removed target is left out. Reads
/// only.
pub fn journal_written_sample(
    data_dir: &Path,
    job: &str,
    from: &Path,
    to: &Path,
    max: usize,
) -> Result<(usize, usize), WriteError> {
    let (path, _) = journal_bytes(data_dir, job)?;
    let (_, entries, _) = parse(&path)?;
    let mut order: Vec<PathBuf> = Vec::new();
    let mut last: HashMap<PathBuf, Option<String>> = HashMap::new();
    for line in entries {
        let Line::Entry {
            target, op, sha1, ..
        } = line
        else {
            continue;
        };
        let written = match op {
            Op::Created | Op::Replaced { .. } => sha1,
            Op::Removed { .. } => None,
            _ => continue,
        };
        if !last.contains_key(&target) {
            order.push(target.clone());
        }
        last.insert(target, written);
    }
    let mut sampled = 0;
    let mut found = 0;
    for target in order {
        if sampled == max {
            break;
        }
        let Some(Some(want)) = last.get(&target) else {
            continue;
        };
        let Some(there) = rebased_path(&target, from, to) else {
            continue;
        };
        sampled += 1;
        if fs::read(&there).is_ok_and(|b| sha1_hex(&b).eq_ignore_ascii_case(want)) {
            found += 1;
        }
    }
    Ok((found, sampled))
}

/// Rewrites paused job `job`'s journal for a drive that came back at
/// another mount point (library A.2 §29): every absolute path under
/// `from` becomes the same relative path under `to`; everything else,
/// unknown fields included, is kept. Refused when the journal's root is
/// not `from`, it is undone, it holds an op this build does not know, or a
/// line is bad (a torn last line is dropped). Atomic: the old journal or
/// the new one. Returns how many paths changed.
pub fn rebase_journal(
    data_dir: &Path,
    job: &str,
    from: &Path,
    to: &Path,
) -> Result<usize, WriteError> {
    if !from.is_absolute() {
        return Err(WriteError::OutsideRoot(from.to_path_buf()));
    }
    if !to.is_absolute() {
        return Err(WriteError::OutsideRoot(to.to_path_buf()));
    }
    let (path, bytes) = journal_bytes(data_dir, job)?;
    let (header, entries, _) = parse(&path)?;
    let Line::Header { root, .. } = header else {
        unreachable!("parse returns a header first")
    };
    if root != from {
        return Err(WriteError::Journal(format!(
            "{} belongs to {}",
            path.display(),
            root.display()
        )));
    }
    if let Some(why) = undo_refusal(&entries) {
        return Err(WriteError::Journal(format!("{}: {why}", path.display())));
    }
    fn walk(v: &mut serde_json::Value, from: &Path, to: &Path, n: &mut usize) -> bool {
        match v {
            serde_json::Value::String(s) => {
                let p = Path::new(s.as_str());
                if !p.is_absolute() {
                    return true;
                }
                match rebased_path(p, from, to) {
                    None => true,
                    Some(new) => match new.to_str() {
                        Some(new) => {
                            *s = new.to_string();
                            *n += 1;
                            true
                        }
                        None => false,
                    },
                }
            }
            serde_json::Value::Array(a) => a.iter_mut().all(|x| walk(x, from, to, n)),
            serde_json::Value::Object(o) => o.values_mut().all(|x| walk(x, from, to, n)),
            _ => true,
        }
    }
    let mut out = Vec::with_capacity(bytes.len() + 64);
    let mut changed = 0;
    for raw in bytes.split(|&b| b == b'\n') {
        if raw.trim_ascii().is_empty() {
            continue;
        }
        let mut value: serde_json::Value = serde_json::from_slice(raw)
            .map_err(|e| WriteError::Journal(format!("{}: {e}", path.display())))?;
        if !walk(&mut value, from, to, &mut changed) {
            return Err(WriteError::Journal(format!(
                "{} is not a UTF-8 path",
                to.display()
            )));
        }
        serde_json::to_writer(&mut out, &value).map_err(|e| WriteError::Journal(e.to_string()))?;
        out.push(b'\n');
    }
    atomic_write(&path, &out, &format!(".{job}.rebase.tmp"))?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_across_volumes_maps_to_cross_device() {
        #[cfg(unix)]
        let e = io::Error::from_raw_os_error(18);
        #[cfg(windows)]
        let e = io::Error::from_raw_os_error(17);
        assert!(matches!(
            map_io(e, Path::new("/sd/x.gba")),
            WriteError::CrossDevice(p) if p == Path::new("/sd/x.gba")
        ));
    }

    #[test]
    fn apple_double_is_the_dot_underscore_sibling() {
        assert_eq!(
            apple_double(Path::new("/r/ROMS/GBA/Imgs/a b.png")),
            Some(PathBuf::from("/r/ROMS/GBA/Imgs/._a b.png"))
        );
    }

    #[test]
    fn create_dirs_reports_only_the_folders_it_created() {
        let tmp = tempfile::tempdir().unwrap();
        let existing = tmp.path().join("ROMS");
        fs::create_dir(&existing).unwrap();
        let deep = existing.join("GBA").join("Imgs");
        let mut created = create_dirs(&deep).unwrap();
        created.sort();
        assert_eq!(created, [existing.join("GBA"), deep.clone()]);
        assert!(deep.is_dir());
        assert!(create_dirs(&deep).unwrap().is_empty());
    }

    #[test]
    fn removes_the_sidecars_of_new_paths_only() {
        let tmp = tempfile::tempdir().unwrap();
        let (new, old) = (tmp.path().join("new.png"), tmp.path().join("old.png"));
        for p in ["new.png", "._new.png", "old.png", "._old.png"] {
            fs::write(tmp.path().join(p), b"x").unwrap();
        }
        remove_apple_doubles(std::slice::from_ref(&new));
        assert!(!tmp.path().join("._new.png").exists());
        assert!(new.exists() && old.exists() && tmp.path().join("._old.png").exists());
        // Missing sidecars are not an error.
        remove_apple_doubles(&[new]);
    }

    #[test]
    fn a_journal_failure_after_a_replace_keeps_the_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let data = tmp.path().join("data");
        fs::create_dir_all(root.join("Imgs")).unwrap();
        let target = root.join("Imgs").join("a.png");
        fs::write(&target, b"ORIGINAL-USER-ART").unwrap();

        let mut writer = Writer::begin(&root, &data).unwrap();
        // A read-only handle: the entry append fails after the art is
        // already replaced (as on a full data disk).
        writer.journal = File::open(&writer.journal_path).unwrap();
        let journal_path = writer.journal_path.clone();
        let backups = writer.backups.clone();

        assert!(writer
            .write(&target, b"new art", OverwritePolicy::Backup)
            .is_err());
        assert_eq!(fs::read(&target).unwrap(), b"new art");
        assert!(writer.has_entries(), "the library changed");
        assert!(writer.discard().is_err(), "a changed job is never dropped");
        assert!(journal_path.exists());
        assert_eq!(
            fs::read(backups.join("Imgs").join("a.png")).unwrap(),
            b"ORIGINAL-USER-ART"
        );
    }

    #[test]
    fn atomic_write_keeps_a_sidecar_that_was_already_there() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("a.png");
        fs::write(tmp.path().join("._a.png"), b"user metadata").unwrap();
        atomic_write(&dest, b"png", ".coverly-t-0.tmp").unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"png");
        assert_eq!(
            fs::read(tmp.path().join("._a.png")).unwrap(),
            b"user metadata"
        );
    }
}
