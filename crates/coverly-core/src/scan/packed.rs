//! The `.zip` and `.7z` of a disc system: which hold one game. It goes by
//! the list of the archive and decodes nothing of what is inside. When the
//! names do not tell which game it is, it is not listed.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::archive::{file_entries, open_archive, ArchiveError, EntryKind, Format, Limits};
use crate::cache::{mtime_ns, ArchiveNote, Cache};
use crate::organize::inspect::{disc_title_text, is_metadata_entry};
use crate::systems::{System, CONTAINER_EXTS};
use crate::write::name_key;

use super::classify::{extension, is_bios_name};
use super::{ScanMemory, ScanOptions, ScanWarning};

/// What an archive has, going by its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Packed {
    /// One game of the system, with all its discs and tracks.
    Game,
    /// Only BIOS files.
    Bios,
    NoGame,
    /// Several games, or files that may be of another one.
    Several,
    Encrypted,
    /// Damaged, or of a kind that does not open.
    Unreadable,
}

impl Packed {
    /// Why it is not listed. A BIOS is no game anywhere, and is not told.
    fn reason(self) -> Option<&'static str> {
        Some(match self {
            Packed::Game | Packed::Bios => return None,
            Packed::NoGame => "not listed: no game of this system inside",
            Packed::Several => "not listed: more than one game inside",
            Packed::Encrypted => "not listed: protected with a password",
            Packed::Unreadable => "not listed: damaged, or an archive that cannot be opened",
        })
    }
}

/// A file inside an archive: its name there, and its size.
pub(crate) type Inside<'a> = (&'a str, u64);

/// Sheets that name the tracks of a disc.
const SHEETS: [&str; 4] = ["cue", "gdi", "ccd", "mds"];
/// What holds the data that a sheet names.
const TRACKS: [&str; 5] = ["bin", "img", "iso", "raw", "mdf"];
/// Bytes of a raw sector, and of one with its subchannel.
const RAW_SECTORS: [u64; 2] = [2352, 2448];

/// Whether archives with the extension `ext` are looked into in the folder
/// of `system`, and not taken as games by their name.
pub(crate) fn is_looked_into(ext: &str, system: &System) -> bool {
    system.packed && CONTAINER_EXTS.contains(&ext) && !system.accepts_extension(ext)
}

/// What the files of an archive in the folder of `system` are.
pub(crate) fn judge(system: &System, files: &[Inside]) -> Packed {
    let all: Vec<File> = (files.iter())
        .filter(|(name, _)| !is_metadata_entry(name))
        .map(|&(name, size)| File::of(name, size))
        .collect();
    let bios = all.iter().filter(|f| f.bios).count();
    if bios > 0 && bios == all.len() {
        return Packed::Bios;
    }
    let all: Vec<File> = all.into_iter().filter(|f| !f.bios && f.size > 0).collect();
    let of_system = |f: &&File| system.accepts_extension(&f.ext);
    // The discs of a Dreamcast have `.cue` sheets too.
    if all.iter().any(|f| f.ext == "gdi") && !system.accepts_extension("gdi") {
        return Packed::NoGame;
    }
    let sheets: Vec<&File> = (all.iter())
        .filter(|f| SHEETS.contains(&&*f.ext))
        .filter(of_system)
        .collect();
    let mut images = (all.iter())
        .filter(|f| !SHEETS.contains(&&*f.ext) && f.ext != "m3u")
        .filter(of_system);
    if sheets.is_empty() {
        let discs: Vec<&File> = images.filter(|f| f.may_be_a_disc()).collect();
        return match &discs[..] {
            [] => Packed::NoGame,
            discs => one_title(discs),
        };
    }
    if images.any(|f| !TRACKS.contains(&&*f.ext)) {
        return Packed::Several;
    }
    let mut discs: Vec<&File> = Vec::new();
    for sheet in sheets {
        // A `.cue` and a `.gdi` of the same name are of one disc.
        if !(discs.iter()).any(|d| (&d.dir, &d.stem) == (&sheet.dir, &sheet.stem)) {
            discs.push(sheet);
        }
    }
    let tracks: Vec<&File> = (all.iter()).filter(|f| TRACKS.contains(&&*f.ext)).collect();
    let named = |t: &&File| discs.iter().any(|d| t.is_track_of(d));
    let has_named = |d: &&File| tracks.iter().any(|t| t.is_track_of(d));
    if tracks.iter().all(named) && discs.iter().all(has_named) && !tracks.is_empty() {
        return one_title(&discs);
    }
    match &discs[..] {
        // `track01.bin`: only the sheet says whose it is, and there is one.
        [disc] if !tracks.iter().any(named) => {
            match tracks.iter().filter(|t| t.dir == disc.dir).count() {
                0 => Packed::NoGame,
                n if n == tracks.len() => Packed::Game,
                _ => Packed::Several,
            }
        }
        _ if tracks.is_empty() => Packed::NoGame,
        _ => Packed::Several,
    }
}

/// One disc, or all the ones of a title by their numbers.
fn one_title(discs: &[&File]) -> Packed {
    let mut numbers = Vec::new();
    for disc in discs {
        if discs.len() > 1 && (disc.disc.is_none() || numbers.contains(&disc.disc)) {
            return Packed::Several;
        }
        numbers.push(disc.disc);
    }
    match discs.iter().all(|d| d.title == discs[0].title) {
        true => Packed::Game,
        false => Packed::Several,
    }
}

struct File {
    dir: String,
    stem: String,
    ext: String,
    /// The stem without the number of its disc.
    title: String,
    disc: Option<u32>,
    size: u64,
    bios: bool,
}

impl File {
    fn of(name: &str, size: u64) -> File {
        let (dir, file) = name.rsplit_once('/').unwrap_or(("", name));
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        let (title, disc) = disc_title_text(stem);
        File {
            dir: name_key(dir),
            stem: name_key(stem),
            ext: extension(Path::new(file)),
            title: name_key(&title),
            disc,
            size,
            bios: is_bios_name(file),
        }
    }

    /// Whether it can be a disc without a sheet. A `.bin` is anything: the
    /// ones of discs are whole raw sectors, that no cartridge is.
    fn may_be_a_disc(&self) -> bool {
        let raw = || RAW_SECTORS.iter().any(|s| self.size.is_multiple_of(*s));
        match &*self.ext {
            "bin" => raw(),
            "img" => raw() || self.size.is_multiple_of(2048),
            _ => true,
        }
    }

    /// Whether its name says so: the one of the sheet, and the number of the
    /// track if it has several.
    fn is_track_of(&self, sheet: &File) -> bool {
        let rest = self.stem.strip_prefix(&*sheet.stem);
        self.dir == sheet.dir
            && rest.is_some_and(|rest| {
                let rest = rest.trim_matches([' ', '_', '-', '.', '(', ')']);
                rest.is_empty()
                    || rest.starts_with("track")
                    || (rest.len() > 1 && rest.bytes().all(|b| b.is_ascii_digit()))
            })
    }
}

/// Lists the archive at `path`. An error is one of reading it.
fn look(path: &Path, system: &System) -> std::io::Result<Packed> {
    let archive = match open_archive(path, &Limits::default()) {
        Ok(Some(archive)) => archive,
        Ok(None) => return Ok(Packed::Unreadable),
        Err(ArchiveError::Encrypted) => return Ok(Packed::Encrypted),
        Err(ArchiveError::Io(e))
            if !matches!(
                e.kind(),
                std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::InvalidData
            ) =>
        {
            return Err(e)
        }
        Err(_) => return Ok(Packed::Unreadable),
    };
    let fine = matches!(archive.format(), Format::Zip | Format::SevenZip)
        && archive.listing_complete()
        && (archive.entries().iter())
            .all(|e| e.unsafe_name.is_none() && matches!(e.kind, EntryKind::File | EntryKind::Dir));
    if !fine {
        return Ok(Packed::Unreadable);
    }
    let files: Vec<Inside> = file_entries(&*archive)
        .map(|e| (e.name.as_str(), e.size))
        .collect();
    Ok(match judge(system, &files) {
        Packed::Game if file_entries(&*archive).any(|e| e.encrypted) => Packed::Encrypted,
        says => says,
    })
}

/// The archives of one scan, with what earlier ones wrote down of them in
/// [`ScanOptions::archive_notes`].
pub(super) struct Archives {
    file: Option<PathBuf>,
    /// Opened with the first archive: most libraries have none.
    notes: Option<Cache>,
    learned: Vec<ArchiveNote>,
}

impl Archives {
    pub(super) fn new(opts: &ScanOptions) -> Archives {
        Archives {
            file: opts.archive_notes.clone(),
            notes: None,
            learned: Vec::new(),
        }
    }

    /// Whether the archive at `path` is a game of `system`. If it is not,
    /// `warnings` says why.
    pub(super) fn is_game(
        &mut self,
        path: &Path,
        system: &System,
        memory: &dyn ScanMemory,
        warnings: &mut Vec<ScanWarning>,
    ) -> bool {
        if memory.is_packed_game(path, &system.id) {
            return true;
        }
        let (message, missing_reference) = match self.says(path, system) {
            Ok(says) => match says.reason() {
                None => return says == Packed::Game,
                Some(why) => (why.to_string(), true),
            },
            Err(e) => (e.to_string(), false),
        };
        warnings.push(ScanWarning {
            path: path.to_path_buf(),
            message,
            missing_reference,
        });
        false
    }

    fn says(&mut self, path: &Path, system: &System) -> std::io::Result<Packed> {
        let meta = std::fs::metadata(path)?;
        if let Some(file) = self.file.take() {
            self.notes = Cache::open(&file).ok();
        }
        let note = |says| ArchiveNote {
            path: path.to_path_buf(),
            system: system.id.clone(),
            size: meta.len(),
            mtime_ns: meta.modified().map_or(0, mtime_ns),
            says,
        };
        let known = (self.notes.as_ref()).and_then(|n| n.archive_note(&note(Packed::Game)));
        if let Some(says) = known {
            return Ok(says);
        }
        let says = look(path, system)?;
        if self.notes.is_some() {
            self.learned.push(note(says));
        }
        Ok(says)
    }

    /// Writes down what was learned. Without it the next scan looks again.
    pub(super) fn keep(self) {
        if let (Some(notes), false) = (self.notes, self.learned.is_empty()) {
            let _ = notes.put_archive_notes(&self.learned);
        }
    }
}
