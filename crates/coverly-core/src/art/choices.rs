//! The user's art choices (art slots spec §6.4): an image picked in the
//! gallery for one slot of one ROM, and the SteamGridDB game the user
//! said the ROM is. Kept in the app data dir beside the manual identities,
//! keyed the same way (the ROM's NFC absolute path), read bounded, written
//! atomically. Images kept for slots a layout lacks (D26) live in
//! `art-choices/<sha1>.<ext>`.
//!
//! Never stores a key, a steam64, an avatar URL or a ROM's bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use crate::identify::overrides::rom_key;
use crate::profiles::Media;

pub const CHOICES_FILE: &str = "art-choices.json";
pub const CHOICES_DIR: &str = "art-choices";
pub const MAX_CHOICES_BYTES: u64 = 8 * 1024 * 1024;
/// Total size of the kept images; past it a new one is refused, never an
/// older one evicted.
pub const MAX_KEPT_TOTAL: u64 = 1024 * 1024 * 1024;
const VERSION: u32 = 1;
const KEPT_EXTS: [&str; 3] = ["png", "webp", "gif"];

/// The SteamGridDB game the user picked for a ROM (D8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SgdbGameRef {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub verified: bool,
}

/// One image the user chose for one slot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtChoice {
    pub source: String,
    #[serde(default)]
    pub asset_id: Option<u64>,
    pub url: String,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub size: Option<(u32, u32)>,
    #[serde(default)]
    pub animated: bool,
    #[serde(default)]
    pub author: Option<String>,
    /// The kept bytes (`art-choices/<sha1>.<ext>`), when the layout lacks
    /// the slot or the image is animated.
    #[serde(default)]
    pub sha1: Option<String>,
    /// Extension of the kept bytes.
    #[serde(default)]
    pub ext: Option<String>,
    /// Unix seconds.
    pub chosen_at: i64,
    /// One level, for «Deshacer».
    #[serde(default)]
    pub previous: Option<Box<ArtChoice>>,
}

/// What the user chose for one ROM.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameChoices {
    #[serde(default)]
    pub sgdb_game: Option<SgdbGameRef>,
    #[serde(default)]
    pub slots: BTreeMap<Media, ArtChoice>,
}

impl GameChoices {
    fn is_empty(&self) -> bool {
        self.sgdb_game.is_none() && self.slots.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtChoices {
    pub version: u32,
    #[serde(default)]
    entries: BTreeMap<String, GameChoices>,
}

impl Default for ArtChoices {
    fn default() -> Self {
        ArtChoices {
            version: VERSION,
            entries: BTreeMap::new(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ChoiceError {
    #[error("the kept images would pass {} MB", MAX_KEPT_TOTAL / (1024 * 1024))]
    Full,
    #[error("not a kept image type: {0}")]
    BadExtension(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl ArtChoices {
    fn parse(path: &Path) -> Result<ArtChoices, ()> {
        let meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(ArtChoices::default()),
            Err(_) => return Err(()),
        };
        if !meta.is_file() || meta.len() > MAX_CHOICES_BYTES {
            return Err(());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .and_then(|f| f.take(MAX_CHOICES_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|_| ())?;
        if bytes.len() as u64 > MAX_CHOICES_BYTES {
            return Err(());
        }
        let mut c: ArtChoices = serde_json::from_slice(&bytes).map_err(|_| ())?;
        if c.version != VERSION {
            return Err(());
        }
        for g in c.entries.values_mut() {
            for choice in g.slots.values_mut() {
                sanitise(choice);
            }
        }
        Ok(c)
    }

    /// The choices at `path`; empty when missing or unreadable. Never
    /// touches the file.
    pub fn read(path: &Path) -> ArtChoices {
        ArtChoices::parse(path).unwrap_or_default()
    }

    /// Like [`ArtChoices::read`], but a file that cannot be read is
    /// renamed aside (`.bad-<unix>`) first, so saving never loses it.
    pub fn load_for_update(path: &Path) -> ArtChoices {
        match ArtChoices::parse(path) {
            Ok(c) => c,
            Err(()) => {
                if path.exists() {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| CHOICES_FILE.to_string());
                    let aside =
                        path.with_file_name(format!("{name}.bad-{}", crate::time::now_unix()));
                    let _ = fs::rename(path, aside);
                }
                ArtChoices::default()
            }
        }
    }

    /// Writes the choices atomically (temporary file, then rename), then
    /// removes kept images no choice refers to any more.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
        if let Some(dir) = dir {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        fs::write(&tmp, text)?;
        fs::rename(&tmp, path)?;
        if let Some(dir) = dir {
            self.sweep(&dir.join(CHOICES_DIR));
        }
        Ok(())
    }

    /// Removes the kept files no choice (or previous choice) names.
    fn sweep(&self, kept: &Path) {
        let mut used: BTreeSet<String> = BTreeSet::new();
        for g in self.entries.values() {
            for c in g.slots.values() {
                let mut cur = Some(c);
                while let Some(x) = cur {
                    if let Some(s) = &x.sha1 {
                        used.insert(s.clone());
                    }
                    cur = x.previous.as_deref();
                }
            }
        }
        let Ok(rd) = fs::read_dir(kept) else {
            return;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let stem = name.split('.').next().unwrap_or_default();
            if is_sha1(stem) && !used.contains(stem) && e.path().is_file() {
                let _ = fs::remove_file(e.path());
            }
        }
    }

    pub fn get(&self, rom: &Path) -> Option<&GameChoices> {
        self.entries.get(&rom_key(rom))
    }

    /// The pinned choice of one slot.
    pub fn slot(&self, rom: &Path, media: Media) -> Option<&ArtChoice> {
        self.get(rom).and_then(|g| g.slots.get(&media))
    }

    /// Pins `choice` for a slot; the pin it replaces becomes its
    /// `previous` (one level).
    pub fn pin(&mut self, rom: &Path, media: Media, mut choice: ArtChoice) {
        sanitise(&mut choice);
        let g = self.entries.entry(rom_key(rom)).or_default();
        let old = g.slots.remove(&media).map(|mut o| {
            o.previous = None;
            Box::new(o)
        });
        choice.previous = old;
        g.slots.insert(media, choice);
    }

    /// Removes the pin of a slot and restores its previous pin, if any;
    /// returns the removed pin.
    pub fn unpin(&mut self, rom: &Path, media: Media) -> Option<ArtChoice> {
        let key = rom_key(rom);
        let g = self.entries.get_mut(&key)?;
        let mut removed = g.slots.remove(&media)?;
        if let Some(prev) = removed.previous.take() {
            g.slots.insert(media, *prev);
        }
        if g.is_empty() {
            self.entries.remove(&key);
        }
        Some(removed)
    }

    /// Forgets the pin of a slot and its previous one (another image was
    /// written there by hand or the art was removed).
    pub fn clear(&mut self, rom: &Path, media: Media) -> bool {
        let key = rom_key(rom);
        let Some(g) = self.entries.get_mut(&key) else {
            return false;
        };
        let removed = g.slots.remove(&media).is_some();
        if g.is_empty() {
            self.entries.remove(&key);
        }
        removed
    }

    /// Sets (or clears) the SteamGridDB game the user picked.
    pub fn set_sgdb_game(&mut self, rom: &Path, game: Option<SgdbGameRef>) {
        let key = rom_key(rom);
        match game {
            Some(mut g) => {
                g.name = crate::sources::clean_text(&g.name, 200).unwrap_or_default();
                self.entries.entry(key).or_default().sgdb_game = Some(g);
            }
            None => {
                if let Some(e) = self.entries.get_mut(&key) {
                    e.sgdb_game = None;
                    if e.is_empty() {
                        self.entries.remove(&key);
                    }
                }
            }
        }
    }

    /// Moves the choices of `from` to `to` (Organizar moved the ROM);
    /// `false` when `from` had none. An entry already at `to` is kept.
    pub fn rekey(&mut self, from: &Path, to: &Path) -> bool {
        let (f, t) = (rom_key(from), rom_key(to));
        if f == t || self.entries.contains_key(&t) {
            return false;
        }
        match self.entries.remove(&f) {
            Some(g) => {
                self.entries.insert(t, g);
                true
            }
            None => false,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Drops what a hand-edited file must not carry: a bad sha1 or extension,
/// control characters in text.
fn sanitise(c: &mut ArtChoice) {
    if c.sha1.as_deref().is_some_and(|s| !is_sha1(s)) {
        c.sha1 = None;
    }
    if c.ext.as_deref().is_some_and(|e| !KEPT_EXTS.contains(&e)) {
        c.ext = None;
    }
    c.style = c
        .style
        .as_deref()
        .and_then(|s| crate::sources::clean_text(s, 32));
    c.author = c
        .author
        .as_deref()
        .and_then(|s| crate::sources::clean_text(s, 64));
    if let Some(p) = c.previous.as_deref_mut() {
        p.previous = None;
        sanitise(p);
    }
}

fn is_sha1(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// The path of a kept image, or `None` for a name that is not a lowercase
/// SHA-1 with a kept extension (no traversal).
pub fn kept_path(dir: &Path, sha1: &str, ext: &str) -> Option<PathBuf> {
    (is_sha1(sha1) && KEPT_EXTS.contains(&ext)).then(|| dir.join(format!("{sha1}.{ext}")))
}

/// Keeps `bytes` as `dir/<sha1>.<ext>` (once: the same image is not
/// stored twice) and returns the SHA-1; refused past [`MAX_KEPT_TOTAL`].
pub fn keep_bytes(dir: &Path, bytes: &[u8], ext: &str) -> Result<String, ChoiceError> {
    keep_bytes_capped(dir, bytes, ext, MAX_KEPT_TOTAL)
}

/// [`keep_bytes`] with the cap given.
pub fn keep_bytes_capped(
    dir: &Path,
    bytes: &[u8],
    ext: &str,
    cap: u64,
) -> Result<String, ChoiceError> {
    let sha1: String = Sha1::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let path = kept_path(dir, &sha1, ext).ok_or_else(|| ChoiceError::BadExtension(ext.into()))?;
    if path.is_file() {
        return Ok(sha1);
    }
    fs::create_dir_all(dir)?;
    let used: u64 = fs::read_dir(dir)?
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum();
    if used.saturating_add(bytes.len() as u64) > cap {
        return Err(ChoiceError::Full);
    }
    let tmp = dir.join(format!("{sha1}.{ext}.tmp"));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, &path)?;
    Ok(sha1)
}
