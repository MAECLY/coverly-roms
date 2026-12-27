//! Every image of the open library («Imágenes»): what is there, what is
//! known about each, a small picture of one, and «Quitar» with its way
//! back.
//!
//! The list tells an image by its length, without opening it: a card takes
//! minutes to read. Only the size of one nothing is known of is read, from
//! its header. [`AppState::library_image`]
//! checks the digest of the one the viewer shows. What is not known is
//! said so, never made up: an image «was there already» only when its
//! file is older than Coverly.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::time::UNIX_EPOCH;

use coverly_core::art::choices::{kept_path, still_path, ArtChoice, CHOICES_DIR};
use coverly_core::image::{
    probe_dimensions, probe_file_dimensions, process_image, Fit, ImageLimits, OutputSpec,
};
use coverly_core::library::art_list::KnownArt;
use coverly_core::library::art_store::KeptArt;
use coverly_core::profiles::{ImageFormat, Media};
use coverly_core::systems::SystemDb;
use coverly_core::write::{filled_files, sha1_hex, FilledFile};
use serde::{Deserialize, Serialize};

use super::art::{inside_root, media_name};
use super::open::Slot;
use super::sheet::rel_of;
use crate::error::IpcError;
use crate::library::refresh::EntryArtUpdate;
use crate::state::AppState;

/// The box of a small picture: twice the largest row of the wall.
const THUMB: (u32, u32) = (640, 480);
/// A file this small is served as it is.
const SMALL_FILE: u64 = 64 * 1024;
/// Where the kept images that were taken away wait, beside the others.
const ASIDE_DIR: &str = "removed";
/// Files read at a time.
const READERS: usize = 8;
/// 2026-10-15, before the first Coverly there was: an older file is not its
/// doing.
const FIRST_COVERLY: i64 = 1_792_022_400;
/// 1980-01-02: a clock nobody set says this or less (FAT starts in 1980).
const NO_CLOCK: i64 = 315_619_200;
/// Card file systems keep times to two seconds.
const CLOCK_SLACK: i64 = 2;

/// One image of the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryImage {
    pub entry: u32,
    pub slot: Media,
    /// Coverly wrote it, or the user gave it.
    pub mine: bool,
    /// It was there before Coverly was. With neither, nobody knows.
    #[serde(skip_serializing_if = "std::ops::Not::not", default)]
    pub before: bool,
    /// An art source id, or `upload`. Absent when it is not known.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub source: Option<String>,
    /// Unix seconds. Absent when it is not known.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub added_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub bytes: Option<u64>,
    /// `png`, `jpg`, `webp` or `gif`, by its name.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub format: Option<String>,
}

/// What «Quitar» answers: the entry's art now, and what brings it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RemovedImage {
    pub entries: Vec<EntryArtUpdate>,
    pub ticket: u32,
    /// A job has it, so it can also be undone from «Trabajos». Not an
    /// image that only Coverly kept.
    pub in_jobs: bool,
}

/// The size in pixels of a file, while its length and its time stay.
type Probed = HashMap<PathBuf, (u64, i64, Option<(u32, u32)>)>;

/// What this screen remembers while the app is open.
#[derive(Default)]
pub struct ImagesState {
    probed: Probed,
    removed: Vec<Removal>,
    tickets: u32,
}

/// A removal, to bring back while the app is open.
struct Removal {
    ticket: u32,
    media: Media,
    rom: PathBuf,
    /// The job that set the file aside (none for an image kept only by
    /// Coverly).
    job: Option<String>,
    choice: Option<ArtChoice>,
    /// The kept files the choice and the one before it name, which go when
    /// they do, and the copy of each.
    kept_files: Vec<(PathBuf, PathBuf)>,
    asset: Option<(String, KeptArt)>,
}

/// A file as the list sees it.
struct OnDisk {
    len: u64,
    mtime: i64,
}

/// An image and its file.
type Found = (LibraryImage, (PathBuf, OnDisk));

/// What is known of a file.
#[derive(Default)]
struct Known {
    source: Option<String>,
    at: i64,
    size: Option<(u32, u32)>,
}

fn format_of(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(if ext == "jpeg" { "jpg".into() } else { ext })
}

fn look(path: &Path) -> Option<OnDisk> {
    let meta = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or_default();
    Some(OnDisk {
        len: meta.len(),
        mtime,
    })
}

/// Reads the size of each of `todo`, a few files at a time: opening one
/// takes milliseconds, and a library has thousands.
fn probe_all(todo: &[&Path]) -> Vec<Option<(u32, u32)>> {
    let mut sizes = vec![None; todo.len()];
    let share = todo.len().div_ceil(READERS).max(1);
    std::thread::scope(|s| {
        for (paths, out) in todo.chunks(share).zip(sizes.chunks_mut(share)) {
            s.spawn(move || {
                for (path, size) in paths.iter().zip(out) {
                    *size = probe_file_dimensions(path);
                }
            });
        }
    });
    sizes
}

/// What is known about a file: its source, when that is known, and when it
/// was added. `sha1` (the viewer) must match; without it (the list) the
/// length does.
fn known(
    slot: Media,
    file: &OnDisk,
    sha1: Option<&str>,
    rows: &[KnownArt],
    filled: Option<&FilledFile>,
) -> Option<Known> {
    let row = rows.iter().filter(|k| k.slot == slot).find(|k| {
        let same = match (sha1, &k.sha1) {
            (Some(have), Some(want)) => have == want,
            _ => true,
        };
        same && k.bytes == Some(file.len)
    });
    if let Some(k) = row {
        return Some(Known {
            source: Some(k.source.clone()).filter(|s| !s.is_empty()),
            at: k.at,
            size: k.size,
        });
    }
    let f = filled?;
    let same = match sha1 {
        Some(have) => have == f.sha1,
        None => {
            // Another program may write there right after the job: the
            // length of the bytes it left, when that is known, tells.
            let other = rows
                .iter()
                .any(|k| k.sha1.as_deref() == Some(&f.sha1) && k.bytes != Some(file.len));
            !other && (f.from - CLOCK_SLACK..=f.until + CLOCK_SLACK).contains(&file.mtime)
        }
    };
    same.then(|| Known {
        at: f.from,
        ..Known::default()
    })
}

fn view(entry: u32, slot: Media, path: &Path, file: &OnDisk, of: Option<Known>) -> LibraryImage {
    let mine = of.is_some();
    let added_at = of.as_ref().map(|k| k.at);
    let Known { source, size, .. } = of.unwrap_or_default();
    LibraryImage {
        entry,
        slot,
        mine,
        before: !mine && (NO_CLOCK + 1..FIRST_COVERLY).contains(&file.mtime),
        source,
        added_at,
        width: size.map(|s| s.0),
        height: size.map(|s| s.1),
        bytes: Some(file.len),
        format: format_of(path),
    }
}

/// The image with the size its file has.
fn sized(image: LibraryImage, path: &Path) -> LibraryImage {
    let (width, height) = probe_file_dimensions(path).unzip();
    LibraryImage {
        width,
        height,
        ..image
    }
}

/// Where the image of a choice for a slot without a folder is kept.
fn kept(dir: &Path, c: &ArtChoice) -> Option<PathBuf> {
    kept_path(dir, c.sha1.as_deref()?, c.ext.as_deref()?)
}

fn of_choice(c: &ArtChoice) -> Known {
    Known {
        source: Some(c.source.clone()).filter(|s| !s.is_empty()),
        at: c.chosen_at,
        // Of the image as it was offered, not of the one kept.
        size: None,
    }
}

impl AppState {
    /// What is known of the images of `slot`'s location. A library that
    /// cannot be read knows nothing: the images are listed all the same.
    fn known_of(&self, slot: &Slot) -> HashMap<String, Vec<KnownArt>> {
        let Some(id) = slot.part.location.id.as_deref() else {
            return HashMap::new();
        };
        let rows = self
            .open_library_db()
            .and_then(|db| Ok(db.map(|db| db.known_art(id)).transpose()?));
        match rows {
            Ok(rows) => rows.unwrap_or_default(),
            Err(e) => {
                log::warn!("origins of the images not read: {e}");
                HashMap::new()
            }
        }
    }

    fn filled(&self) -> HashMap<PathBuf, FilledFile> {
        filled_files(&self.fill_config().data_dir).unwrap_or_else(|e| {
            log::warn!("fill journals not read: {e}");
            HashMap::new()
        })
    }

    /// Every image of the connected locations of the open library, in the
    /// order of its entries.
    pub fn library_images(&self, generation: u64) -> Result<Vec<LibraryImage>, IpcError> {
        let (mut images, files): (Vec<_>, Vec<_>) =
            self.walk_images(generation)?.into_iter().unzip();
        // The sizes nothing says are read once, while the files stay.
        let mut todo = Vec::new();
        {
            let state = self.images_state();
            for (i, (image, (path, file))) in images.iter_mut().zip(&files).enumerate() {
                if image.width.is_some() {
                    continue;
                }
                match state.probed.get(path) {
                    Some((len, mtime, size)) if (*len, *mtime) == (file.len, file.mtime) => {
                        (image.width, image.height) = size.unzip();
                    }
                    _ => todo.push(i),
                }
            }
        }
        // Not under the lock: a removal never waits for a card.
        let paths: Vec<&Path> = todo.iter().map(|&i| files[i].0.as_path()).collect();
        let sizes = probe_all(&paths);
        let mut state = self.images_state();
        for (i, size) in todo.into_iter().zip(sizes) {
            let (path, file) = &files[i];
            (images[i].width, images[i].height) = size.unzip();
            state
                .probed
                .insert(path.clone(), (file.len, file.mtime, size));
        }
        Ok(images)
    }

    /// How many of them the user added, for the sidebar: no file is opened.
    pub fn count_library_images(&self, generation: u64) -> Result<usize, IpcError> {
        let all = self.walk_images(generation)?;
        Ok(all.iter().filter(|(i, _)| i.mine).count())
    }

    /// Every image and its file, no file opened.
    fn walk_images(&self, generation: u64) -> Result<Vec<Found>, IpcError> {
        let library = self.open_library(generation)?;
        let choices = self.read_choices();
        let kept_dir = self.fill_config().overrides_dir.join(CHOICES_DIR);
        let filled = self.filled();
        let mut out = Vec::new();
        for slot in &library.slots {
            let Some(session) = slot.part.session() else {
                continue;
            };
            let known_rows = self.known_of(slot);
            for (local, e) in (0u32..).zip(&session.entries) {
                let entry = slot.global(local);
                let rows = known_rows
                    .get(&rel_of(&e.rom.path, &session.root))
                    .map_or(&[][..], Vec::as_slice);
                for (&media, path) in &e.art {
                    let Some(file) = look(path) else {
                        continue;
                    };
                    let of = known(media, &file, None, rows, filled.get(path));
                    let image = view(entry, media, path, &file, of);
                    out.push((image, (path.clone(), file)));
                }
                // The slots the layout has no folder for (D26).
                let Some(game) = choices.get(&e.rom.path) else {
                    continue;
                };
                for (&media, c) in game.slots.iter().filter(|(m, _)| !e.art.contains_key(m)) {
                    let Some(path) = kept(&kept_dir, c) else {
                        continue;
                    };
                    if let Some(file) = look(&path) {
                        let image = view(entry, media, &path, &file, Some(of_choice(c)));
                        out.push((image, (path, file)));
                    }
                }
            }
        }
        Ok(out)
    }

    fn images_state(&self) -> std::sync::MutexGuard<'_, ImagesState> {
        self.images.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One image, its digest checked: what is known is about this very
    /// file. The viewer asks for it.
    pub fn library_image(
        &self,
        generation: u64,
        id: u32,
        media: Media,
    ) -> Result<LibraryImage, IpcError> {
        let (session, local) = self.entry_session(generation, id)?;
        let e = &session.entries[local as usize];
        let missing = || IpcError::ArtMissing(media_name(media));
        let Some(path) = e.art.get(&media) else {
            let choice = self.read_choices().slot(&e.rom.path, media).cloned();
            let c = choice.ok_or_else(missing)?;
            let dir = self.fill_config().overrides_dir.join(CHOICES_DIR);
            let path = kept(&dir, &c).ok_or_else(missing)?;
            let file = look(&path).ok_or_else(missing)?;
            return Ok(sized(
                view(id, media, &path, &file, Some(of_choice(&c))),
                &path,
            ));
        };
        inside_root(&session, path)?;
        let file = look(path).ok_or_else(missing)?;
        let sha1 = sha1_hex(&self.read_entry_art(generation, id, media)?).to_ascii_lowercase();
        let library = self.open_library(generation)?;
        let rows = library
            .slot_of(id)
            .and_then(|(k, _)| {
                self.known_of(&library.slots[k])
                    .remove(&rel_of(&e.rom.path, &session.root))
            })
            .unwrap_or_default();
        let filled = self.filled();
        let of = known(media, &file, Some(&sha1), &rows, filled.get(path));
        Ok(sized(view(id, media, path, &file, of), path))
    }

    /// A small picture of an image, never larger than it is; a file that
    /// is small already, or that cannot be made smaller, as it is.
    pub fn library_image_thumb(
        &self,
        generation: u64,
        id: u32,
        media: Media,
    ) -> Result<Vec<u8>, IpcError> {
        let bytes = self.read_entry_art_with(generation, id, media, true)?;
        let fits = probe_dimensions(&bytes).is_some_and(|(w, h)| w <= THUMB.0 && h <= THUMB.1);
        if fits || bytes.len() as u64 <= SMALL_FILE {
            return Ok(bytes);
        }
        // A JPEG has no transparency to lose; anything else may.
        let jpeg = bytes.starts_with(&[0xff, 0xd8]);
        let spec = OutputSpec {
            format: if jpeg {
                ImageFormat::Jpg
            } else {
                ImageFormat::Png
            },
            max_size: Some(THUMB),
            fit: Fit::Contain,
            jpeg_quality: 82,
        };
        Ok(process_image(&bytes, &spec, &ImageLimits::default()).map_or(bytes, |img| img.bytes))
    }

    /// Copies the kept files of `choice` to where no sweep looks, for a way
    /// back. The copies of an earlier run of the app go first.
    fn set_kept_aside(
        &self,
        dir: &Path,
        choice: Option<&ArtChoice>,
        ticket: u32,
    ) -> Result<Vec<(PathBuf, PathBuf)>, IpcError> {
        let io = |e: std::io::Error| IpcError::Io(e.to_string());
        let aside = dir.join(ASIDE_DIR);
        if ticket == 1 {
            let _ = fs::remove_dir_all(&aside);
        }
        let mut out = Vec::new();
        let mut next = choice;
        while let Some(c) = next {
            let still = c.sha1.as_deref().and_then(|s| still_path(dir, s));
            for path in kept(dir, c).into_iter().chain(still) {
                let Some(name) = path.file_name().filter(|_| path.is_file()) else {
                    continue;
                };
                let copy = aside.join(format!("{ticket}-{}", name.to_string_lossy()));
                fs::create_dir_all(&aside).map_err(io)?;
                fs::copy(&path, &copy).map_err(io)?;
                out.push((path, copy));
            }
            next = c.previous.as_deref();
        }
        Ok(out)
    }

    /// «Quitar»: the file is set aside by a job, or the kept image is
    /// forgotten. [`Self::undo_remove_library_image`] brings it back, with
    /// the pin and the library's row that go with it.
    pub fn remove_library_image(
        &self,
        generation: u64,
        id: u32,
        media: Media,
    ) -> Result<RemovedImage, IpcError> {
        let (session, local) = self.entry_session(generation, id)?;
        let e = &session.entries[local as usize];
        let choice = self.read_choices().slot(&e.rom.path, media).cloned();
        let dir = self.fill_config().overrides_dir.join(CHOICES_DIR);
        let ticket = {
            let mut state = self.images_state();
            state.tickets += 1;
            state.tickets
        };
        let kept_files = self.set_kept_aside(&dir, choice.as_ref(), ticket)?;
        let library = self.open_library(generation)?;
        let asset = super::sheet::game_ref(&library, id)
            .and_then(|r| self.game_row(&r))
            .ok()
            .flatten()
            .and_then(|(db, game)| {
                let all = db.chosen_art(&game.id).ok()?;
                Some((game.id, all.into_iter().find(|a| a.slot == media)?))
            });
        let (entries, job) = if e.art.contains_key(&media) {
            self.remove_entry_art_job(generation, id, media)?
        } else {
            (self.forget_entry_choice(generation, id, media)?, None)
        };
        let in_jobs = job.is_some();
        self.images_state().removed.push(Removal {
            ticket,
            media,
            rom: e.rom.path.clone(),
            job,
            choice,
            kept_files,
            asset,
        });
        Ok(RemovedImage {
            entries,
            ticket,
            in_jobs,
        })
    }

    /// «Recuperar» of removal `ticket`, in the library as it is read now
    /// (`generation`). `nothing-to-undo` while something newer was written
    /// in the library, and the job can still be undone from «Trabajos»; or,
    /// of an image only Coverly kept, when another was chosen since.
    pub fn undo_remove_library_image(
        &self,
        generation: u64,
        ticket: u32,
    ) -> Result<Vec<EntryArtUpdate>, IpcError> {
        let library = self.open_library(generation)?;
        let removal = {
            let mut state = self.images_state();
            let at = state.removed.iter().position(|r| r.ticket == ticket);
            state.removed.remove(at.ok_or(IpcError::NothingToUndo)?)
        };
        // Its game may have another number since.
        let entry = library.slots.iter().find_map(|slot| {
            let entries = &slot.part.any_session()?.entries;
            let local = entries.iter().position(|e| e.rom.path == removal.rom)?;
            Some(slot.global(u32::try_from(local).ok()?))
        });
        let back = entry
            .ok_or(IpcError::NothingToUndo)
            .and_then(|_| self.bring_back(generation, &removal));
        if let Err(e) = back {
            // It can be asked again (a card that was out, a running job).
            self.images_state().removed.push(removal);
            return Err(e);
        }
        for (_, copy) in &removal.kept_files {
            let _ = fs::remove_file(copy);
        }
        self.refresh_entries(generation, entry.as_slice(), &SystemDb::builtin())
    }

    fn bring_back(&self, generation: u64, r: &Removal) -> Result<(), IpcError> {
        if let Some(job) = &r.job {
            self.undo_newest_job(generation, Some(job))?;
        } else if self.read_choices().slot(&r.rom, r.media).is_some() {
            // Another image was chosen since.
            return Err(IpcError::NothingToUndo);
        }
        let cfg = self.fill_config();
        if let Some(choice) = &r.choice {
            for (path, copy) in &r.kept_files {
                if !path.is_file() {
                    fs::copy(copy, path).map_err(|e| IpcError::Io(e.to_string()))?;
                }
            }
            self.update_choices(&cfg, |c| {
                c.clear(&r.rom, r.media);
                // The one before it first: a pin keeps what it replaces.
                if let Some(before) = &choice.previous {
                    c.pin(&r.rom, r.media, (**before).clone());
                }
                c.pin(&r.rom, r.media, choice.clone());
            })?;
        }
        if let Some((game, art)) = &r.asset {
            let at = art.chosen_at.unwrap_or_else(coverly_core::time::now_unix);
            let back = self
                .open_library_db()
                .and_then(|db| Ok(db.map(|mut db| db.choose_art(game, art, at)).transpose()?));
            if let Err(e) = back {
                log::warn!("the choice of a recovered image not recorded: {e}");
            }
        }
        Ok(())
    }
}
