//! Where the images a fill wrote came from (sources tanda 2 §4.5). One
//! row per written file, told apart by its content: the row of a slot
//! speaks about the image in the folder only while their digests match.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use rusqlite::params;

use super::art_store::{clip, media_of};
use super::pins::{below, locations_under, Under};
use super::{LibraryDb, LibraryDbError};
use crate::identify::overrides::rom_key;
use crate::image::ProcessedImage;
use crate::jobs::Written;
use crate::profiles::{ImageFormat, Media};
use crate::sources::Candidate;
use crate::volumes::VolumeResolver;

/// Rows kept per slot of a game, the newest: an undo reaches back a few
/// images, not forever.
const KEPT_PER_SLOT: i64 = 4;
/// Largest art file hashed to find its row.
const MAX_FILE_BYTES: u64 = 64 << 20;
/// Query names of an account: an address with one is never stored.
const SECRET_PARAMS: [&str; 6] = [
    "devid=",
    "devpassword=",
    "ssid=",
    "sspassword=",
    "key=",
    "token=",
];

/// Where one written image came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtOrigin {
    pub slot: Media,
    /// Of the file written, lower-case hex.
    pub sha1: String,
    /// An art source id.
    pub source: String,
    /// The image's public address; `None` for one read from the game or
    /// the library itself.
    pub url: Option<String>,
    pub author: Option<String>,
    pub language: Option<String>,
    /// `png` or `jpg`, as written.
    pub format: String,
    pub size: (u32, u32),
    pub bytes: u64,
    pub written_at: i64,
}

fn hex_sha1(bytes: &[u8]) -> String {
    crate::write::sha1_hex(bytes).to_ascii_lowercase()
}

/// The address of `c` as it may be stored: a web one, without the part
/// Coverly adds for itself and never with an account in it.
fn public_url(url: &str) -> Option<String> {
    let url = url.split('#').next()?;
    let web = url.starts_with("https://") || url.starts_with("http://");
    let lower = url.to_ascii_lowercase();
    (web && !SECRET_PARAMS.iter().any(|p| lower.contains(p))).then(|| url.to_string())
}

impl ArtOrigin {
    /// The origin of `img`, made from `c` and written as `format`.
    pub fn of(c: &Candidate, slot: Media, format: ImageFormat, img: &ProcessedImage) -> ArtOrigin {
        ArtOrigin {
            slot,
            sha1: hex_sha1(&img.bytes),
            source: c.source.clone(),
            url: public_url(&c.url),
            author: c.author.clone(),
            language: c.language.clone(),
            format: match format {
                ImageFormat::Png => "png",
                ImageFormat::Jpg => "jpg",
            }
            .to_string(),
            size: (img.width, img.height),
            bytes: img.bytes.len() as u64,
            written_at: crate::time::now_unix(),
        }
    }
}

/// What is known about the image in a slot's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileOrigin {
    Known(ArtOrigin),
    /// Coverly wrote an image here, and the file is another one now.
    Changed,
}

/// The origin of the file at `path` among a game's `rows`; `None` when
/// Coverly never wrote that slot or the file cannot be read.
pub fn origin_of_file(rows: &[ArtOrigin], slot: Media, path: &Path) -> Option<FileOrigin> {
    let mut of_slot = rows.iter().filter(|o| o.slot == slot).peekable();
    of_slot.peek()?;
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    // The digest only when a size matches: most changed files differ.
    let same_size: Vec<&ArtOrigin> = of_slot.filter(|o| o.bytes == meta.len()).collect();
    if same_size.is_empty() {
        return Some(FileOrigin::Changed);
    }
    let sha1 = hex_sha1(&fs::read(path).ok()?);
    Some(
        same_size
            .into_iter()
            .find(|o| o.sha1 == sha1)
            .map_or(FileOrigin::Changed, |o| FileOrigin::Known(o.clone())),
    )
}

/// Stores the origins of what a job wrote under `root`, for the games the
/// library at `library_dir` knows; the others are left out. Returns how
/// many were stored. Never creates a library.
pub fn record(
    library_dir: &Path,
    root: &Path,
    written: &[Written],
    resolver: &dyn VolumeResolver,
) -> Result<usize, LibraryDbError> {
    if written.is_empty() {
        return Ok(0);
    }
    let Some(mut db) = LibraryDb::open_existing(library_dir)? else {
        return Ok(0);
    };
    let Some(Under {
        root,
        croot,
        locations,
    }) = locations_under(&db, root, resolver)
    else {
        return Ok(0);
    };
    let mut wanted: HashMap<String, Vec<&ArtOrigin>> = HashMap::new();
    for w in written {
        wanted.entry(rom_key(&w.rom)).or_default().push(&w.origin);
    }
    let mut rows: Vec<(String, ArtOrigin)> = Vec::new();
    for (loc, at) in locations {
        let mut st = db.conn().prepare(
            "SELECT id, rel_path FROM games WHERE root_id = ?1 AND missing_since IS NULL",
        )?;
        let games = st.query_map([&loc], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        for game in games {
            let (id, rel) = game?;
            let Some(inside) = below(&at.join(rel), &croot) else {
                continue;
            };
            for o in wanted
                .get(&rom_key(&root.join(inside)))
                .into_iter()
                .flatten()
            {
                rows.push((id.clone(), (*o).clone()));
            }
        }
    }
    db.set_art_origins(&rows)?;
    Ok(rows.len())
}

impl LibraryDb {
    /// Adds `rows` (game id, origin) in one transaction.
    pub fn set_art_origins(&mut self, rows: &[(String, ArtOrigin)]) -> Result<(), LibraryDbError> {
        if rows.is_empty() {
            return Ok(());
        }
        self.backup_daily()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for (game, o) in rows {
            tx.execute(
                "INSERT OR REPLACE INTO art_origins (game_id, slot, sha1, source, url, author,
                    language, format, width, height, bytes, written_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    game,
                    o.slot.key(),
                    o.sha1,
                    crate::sources::clean_text(&o.source, 32).unwrap_or_default(),
                    clip(&o.url, 2048),
                    clip(&o.author, 128),
                    clip(&o.language, 16),
                    o.format,
                    o.size.0,
                    o.size.1,
                    i64::try_from(o.bytes).unwrap_or(i64::MAX),
                    o.written_at,
                ],
            )?;
            tx.execute(
                "DELETE FROM art_origins WHERE game_id = ?1 AND slot = ?2 AND sha1 NOT IN (
                   SELECT sha1 FROM art_origins WHERE game_id = ?1 AND slot = ?2
                   ORDER BY written_at DESC, rowid DESC LIMIT ?3)",
                params![game, o.slot.key(), KEPT_PER_SLOT],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Every stored origin of `game_id`, by slot, the newest first.
    pub fn art_origins(&self, game_id: &str) -> Result<Vec<ArtOrigin>, LibraryDbError> {
        let mut st = self.conn().prepare(
            "SELECT slot, sha1, source, url, author, language, format, width, height, bytes,
                    written_at
             FROM art_origins WHERE game_id = ?1 ORDER BY slot, written_at DESC, rowid DESC",
        )?;
        let rows = st.query_map([game_id], |r| {
            let slot: String = r.get(0)?;
            // A slot this version does not know is skipped below.
            Ok(media_of(&slot).map(|slot| -> rusqlite::Result<ArtOrigin> {
                Ok(ArtOrigin {
                    slot,
                    sha1: r.get(1)?,
                    source: r.get(2)?,
                    url: r.get(3)?,
                    author: r.get(4)?,
                    language: r.get(5)?,
                    format: r.get(6)?,
                    size: (r.get(7)?, r.get(8)?),
                    bytes: u64::try_from(r.get::<_, i64>(9)?).unwrap_or_default(),
                    written_at: r.get(10)?,
                })
            }))
        })?;
        let mut by_slot: BTreeMap<Media, Vec<ArtOrigin>> = BTreeMap::new();
        for row in rows {
            if let Some(o) = row? {
                let o = o?;
                by_slot.entry(o.slot).or_default().push(o);
            }
        }
        Ok(by_slot.into_values().flatten().collect())
    }
}
