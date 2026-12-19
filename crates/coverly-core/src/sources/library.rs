//! The library's art store as a source (tanda 3.3 spec §12.2): it lists
//! nothing and only gives back the images the library keeps, named by a
//! `library:<sha1>.<ext>` URL, so fill can write an upload or a pick
//! without URL that the library pins.

use std::io::Read;
use std::path::PathBuf;

use super::{ArtQuery, ArtSource, Candidate, SourceError};
use crate::library::art_store::path_of;
use crate::profiles::Media;
use crate::systems::System;

/// The id of the library's art in candidates and journals.
pub const LIBRARY_SOURCE_ID: &str = "library";

const EXTS: [&str; 4] = ["png", "jpg", "webp", "gif"];

/// The URL of the kept image `sha1.ext`.
pub fn library_url(sha1: &str, ext: &str) -> String {
    format!("library:{sha1}.{ext}")
}

/// `(sha1, ext)` of a `library:` URL: exactly 40 lowercase hex digits, a
/// dot and a kept type; anything else is `None`.
pub fn parse_library_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("library:")?;
    let (sha1, ext) = rest.split_once('.')?;
    let hex = sha1.len() == 40
        && sha1
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    (hex && EXTS.contains(&ext)).then(|| (sha1.to_string(), ext.to_string()))
}

/// Reads kept images from the store of one library.
#[derive(Clone, Debug)]
pub struct LibraryArtSource {
    library_dir: PathBuf,
}

impl LibraryArtSource {
    pub fn new(library_dir: PathBuf) -> LibraryArtSource {
        LibraryArtSource { library_dir }
    }
}

impl ArtSource for LibraryArtSource {
    fn id(&self) -> &str {
        LIBRARY_SOURCE_ID
    }

    fn candidates(&self, _q: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        Ok(Vec::new())
    }

    fn has_name(&self, _s: &System, _m: Media, _n: &str) -> Result<bool, SourceError> {
        Ok(false)
    }

    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>, SourceError> {
        let missing = || SourceError::NotFound(c.url.clone());
        let (sha1, ext) = parse_library_url(&c.url).ok_or_else(missing)?;
        let path = path_of(&self.library_dir, &sha1, &ext).ok_or_else(missing)?;
        let file = std::fs::File::open(path).map_err(|_| missing())?;
        let cap = crate::art::choices::MAX_ANIMATED_BYTES as u64;
        let mut bytes = Vec::new();
        file.take(cap + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| missing())?;
        if bytes.len() as u64 > cap {
            return Err(missing());
        }
        Ok(bytes)
    }
}
