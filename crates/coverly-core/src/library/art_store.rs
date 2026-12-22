//! Each game's chosen art, kept by the library (tanda B B13–B15): the
//! bytes in a content-addressed store `art/<aa>/<sha1>.<ext>` beside the
//! library database, the choice in `art_assets` (one chosen row per game
//! and slot). A choice follows the game id, so it survives rescans,
//! renames and an offline disk; the store is capped and never evicts.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::params;
use sha1::{Digest, Sha1};

use super::{LibraryDb, LibraryDbError};
use crate::profiles::Media;

/// The store's folder, beside `library.db`.
pub const ART_DIR: &str = "art";
/// Most bytes the store keeps (B15): past it a new image is refused.
pub const MAX_ART_STORE: u64 = 2 * 1024 * 1024 * 1024;
/// Image types the store keeps.
const EXTS: [&str; 4] = ["png", "jpg", "webp", "gif"];
/// Largest single image kept (an animated SteamGridDB original).
pub(super) const MAX_IMAGE_BYTES: usize = crate::art::choices::MAX_ANIMATED_BYTES;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ArtStoreError {
    #[error("the library's art store is full")]
    Full,
    #[error("not an image the library keeps")]
    BadImage,
    #[error("art store: {0}")]
    Io(String),
}

impl From<std::io::Error> for ArtStoreError {
    fn from(e: std::io::Error) -> Self {
        ArtStoreError::Io(e.to_string())
    }
}

fn is_sha1(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Where the image `sha1.ext` lives in the store of `library_dir`; `None`
/// for anything but 40 lowercase hex digits and a kept type (so nothing
/// can walk out of the store).
pub fn path_of(library_dir: &Path, sha1: &str, ext: &str) -> Option<PathBuf> {
    if !is_sha1(sha1) || !EXTS.contains(&ext) {
        return None;
    }
    let shard = sha1.get(..2)?;
    Some(
        library_dir
            .join(ART_DIR)
            .join(shard)
            .join(format!("{sha1}.{ext}")),
    )
}

/// Keeps `bytes` (an image of type `ext`) in the store once and returns
/// its SHA-1; refused past [`MAX_ART_STORE`].
pub fn keep(library_dir: &Path, bytes: &[u8], ext: &str) -> Result<String, ArtStoreError> {
    keep_capped(library_dir, bytes, ext, MAX_ART_STORE)
}

/// Bytes the store of `library_dir` holds now.
pub fn store_used(library_dir: &Path) -> u64 {
    used(&library_dir.join(ART_DIR))
}

/// Bytes the store holds now.
fn used(store: &Path) -> u64 {
    let Ok(shards) = fs::read_dir(store) else {
        return 0;
    };
    shards
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| fs::read_dir(e.path()).ok())
        .flat_map(|d| d.flatten())
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Whether `bytes` are an image the store keeps: a known type, no larger
/// than [`MAX_IMAGE_BYTES`].
pub(super) fn is_image(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes.len() <= MAX_IMAGE_BYTES
        && crate::image::probe_dimensions(bytes).is_some()
}

/// [`keep`] with the cap given (tests).
pub fn keep_capped(
    library_dir: &Path,
    bytes: &[u8],
    ext: &str,
    cap: u64,
) -> Result<String, ArtStoreError> {
    if !is_image(bytes) {
        return Err(ArtStoreError::BadImage);
    }
    let sha1: String = Sha1::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let path = path_of(library_dir, &sha1, ext).ok_or(ArtStoreError::BadImage)?;
    if path.is_file() {
        return Ok(sha1);
    }
    let store = library_dir.join(ART_DIR);
    if used(&store).saturating_add(bytes.len() as u64) > cap {
        return Err(ArtStoreError::Full);
    }
    let dir = path.parent().ok_or(ArtStoreError::BadImage)?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{sha1}.{ext}.tmp"));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, &path)?;
    Ok(sha1)
}

/// One kept or seen image of a game's slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptArt {
    pub slot: Media,
    /// The image in the store (`None` for art only seen on the disk).
    pub sha1: Option<String>,
    pub ext: Option<String>,
    /// Where it came from: an art source id, `upload` or `scan`.
    pub source: String,
    pub url: Option<String>,
    /// SteamGridDB asset id.
    pub asset_id: Option<u64>,
    pub author: Option<String>,
    /// Two-letter language of the image, when its source says.
    pub language: Option<String>,
    /// Size of the kept file.
    pub bytes: Option<u64>,
    pub style: Option<String>,
    pub size: Option<(u32, u32)>,
    pub animated: bool,
    pub chosen_at: Option<i64>,
}

impl KeptArt {
    /// A chosen image kept in the store.
    pub fn stored(slot: Media, sha1: &str, ext: &str, source: &str) -> KeptArt {
        KeptArt {
            slot,
            sha1: Some(sha1.to_string()),
            ext: Some(ext.to_string()),
            source: source.to_string(),
            url: None,
            asset_id: None,
            author: None,
            language: None,
            bytes: None,
            style: None,
            size: None,
            animated: false,
            chosen_at: None,
        }
    }
}

pub(super) fn media_of(key: &str) -> Option<Media> {
    Media::ALL.into_iter().find(|m| m.key() == key)
}

pub(super) fn clip(s: &Option<String>, max: usize) -> Option<String> {
    s.as_deref()
        .and_then(|t| crate::sources::clean_text(t, max))
}

impl LibraryDb {
    /// Makes `art` the chosen image of its slot for `game_id`; the slot's
    /// previous choice is unset in the same transaction.
    pub fn choose_art(
        &mut self,
        game_id: &str,
        art: &KeptArt,
        now: i64,
    ) -> Result<(), LibraryDbError> {
        let sha1 = art.sha1.as_deref().filter(|s| is_sha1(s));
        let ext = art.ext.as_deref().filter(|e| EXTS.contains(e));
        self.backup_daily()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE art_assets SET chosen = 0 WHERE game_id = ?1 AND slot = ?2 AND chosen = 1",
            params![game_id, art.slot.key()],
        )?;
        tx.execute(
            "INSERT INTO art_assets (game_id, slot, store_sha1, source, chosen, added_at, ext, url,
                asset_id, author, style, width, height, animated, chosen_at, language, bytes)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                game_id,
                art.slot.key(),
                sha1,
                crate::sources::clean_text(&art.source, 32).unwrap_or_else(|| "upload".into()),
                now,
                ext,
                clip(&art.url, 2048),
                art.asset_id.and_then(|a| i64::try_from(a).ok()),
                clip(&art.author, 128),
                clip(&art.style, 32),
                art.size.map(|s| s.0),
                art.size.map(|s| s.1),
                art.animated,
                art.chosen_at.unwrap_or(now),
                clip(&art.language, 16),
                art.bytes.and_then(|b| i64::try_from(b).ok()),
            ],
        )?;
        // Earlier unchosen rows of the slot are history nobody reads.
        tx.execute(
            "DELETE FROM art_assets WHERE game_id = ?1 AND slot = ?2 AND chosen = 0
               AND source <> 'scan'",
            params![game_id, art.slot.key()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Forgets the chosen image of `slot` («Quitar»); `true` when there
    /// was one.
    pub fn unchoose_art(&mut self, game_id: &str, slot: Media) -> Result<bool, LibraryDbError> {
        self.backup_daily()?;
        let n = self.conn().execute(
            "DELETE FROM art_assets WHERE game_id = ?1 AND slot = ?2 AND chosen = 1",
            params![game_id, slot.key()],
        )?;
        Ok(n > 0)
    }

    /// The chosen image of every slot of `game_id`, in slot order.
    pub fn chosen_art(&self, game_id: &str) -> Result<Vec<KeptArt>, LibraryDbError> {
        let mut st = self.conn().prepare(
            "SELECT slot, store_sha1, ext, source, url, asset_id, author, style, width, height,
                    animated, chosen_at, language, bytes
             FROM art_assets WHERE game_id = ?1 AND chosen = 1",
        )?;
        let rows = st.query_map([game_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<u32>>(8)?,
                r.get::<_, Option<u32>>(9)?,
                r.get::<_, bool>(10)?,
                r.get::<_, Option<i64>>(11)?,
                r.get::<_, Option<String>>(12)?,
                r.get::<_, Option<i64>>(13)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (
                slot,
                sha1,
                ext,
                source,
                url,
                asset_id,
                author,
                style,
                w,
                h,
                animated,
                at,
                language,
                bytes,
            ) = row?;
            // A row this version cannot read is skipped, not an error.
            let Some(slot) = media_of(&slot) else {
                continue;
            };
            out.push(KeptArt {
                slot,
                sha1: sha1.filter(|s| is_sha1(s)),
                ext: ext.filter(|e| EXTS.contains(&e.as_str())),
                source: source.unwrap_or_default(),
                url,
                asset_id: asset_id.and_then(|a| u64::try_from(a).ok()),
                author,
                language,
                bytes: bytes.and_then(|b| u64::try_from(b).ok()),
                style,
                size: w.zip(h),
                animated,
                chosen_at: at,
            });
        }
        out.sort_by_key(|a| a.slot);
        Ok(out)
    }

    /// Records which slots have art on the disk (`source = 'scan'`, never
    /// chosen), replacing what the last scan said.
    pub fn record_scan_art(
        &mut self,
        game_id: &str,
        present: &[Media],
        now: i64,
    ) -> Result<(), LibraryDbError> {
        self.backup_daily()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM art_assets WHERE game_id = ?1 AND source = 'scan' AND chosen = 0",
            [game_id],
        )?;
        for slot in present {
            tx.execute(
                "INSERT INTO art_assets (game_id, slot, source, chosen, added_at)
                 VALUES (?1, ?2, 'scan', 0, ?3)",
                params![game_id, slot.key(), now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
