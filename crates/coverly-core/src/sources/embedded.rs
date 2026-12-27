//! Embedded covers (systems batch 2, spec D17, §8.7): the plaintext icon
//! some games carry (PS3 `ICON0.PNG`, PS Vita `sce_sys/icon0.png`, Wii U
//! `meta/iconTex.tga`, the Xbox 360 STFS thumbnail, the 3DS SMDH large
//! icon) as a last-resort cover; for the current generation (systems
//! batch 3 D21: PS4/PS5 `sce_sys/icon0.png`, the PS4 PKG entry `0x1200`,
//! the GDK and ERA manifest logos) as the first cover tried, where the
//! system has `embedded_first`.
//!
//! Nothing is remembered between the candidate and the fetch: both re-run
//! the budgeted console readers (`consoles`, headers only, D24) on the
//! ROM's path to get the icon's locator, and the fetch reads only a
//! locator the reader gave again, at most [`MAX_ART_BYTES`]. Icons are
//! decoded under `image::Limits` (at most [`MAX_SIDE`] px a side and
//! [`MAX_ALLOC`] bytes) and always answered as a freshly encoded PNG,
//! which the fill pipeline then re-encodes for the profile: raw embedded
//! bytes never reach a card. No key, no network.
//!
//! `Media::Background` takes the wide pictures of PS4, PS5, Xbox One and
//! Series games, and `Media::Icon` the small ones of the Xbox family
//! (sources tanda 2 §5.4).
//!
//! The same readers fill the art slots of a game's updates, DLC and demos
//! (part C D11, `art::children::read_child_art`): [`child_locators`] and
//! [`child_png`] for the icon, [`child_banner_locators`] and
//! [`child_banner_png`] for the plaintext banner of a folder child.

use std::fs::{self, File};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use super::{ArtQuery, ArtSource, Candidate, MatchKind, SourceError};
use crate::consoles::{self, ArtFormat, ArtLocator, Budgeted};
use crate::identify::sniff::FileAt;
use crate::organize::walk::{list_dir, MetaProbe, OsMetaProbe};
use crate::profiles::Media;
use crate::systems::System;

/// Source id, in settings, candidates and journals.
pub const ID: &str = "embedded";
/// Most bytes read for one icon.
pub const MAX_ART_BYTES: u64 = 2 << 20;
/// Largest icon side decoded, in pixels.
pub const MAX_SIDE: u32 = 1024;
/// Most bytes the decoder may allocate for one icon.
pub const MAX_ALLOC: u64 = 16 << 20;
/// The systems whose readers can give an icon locator; any other ROM is
/// never opened by this source. On Switch only a homebrew NRO has one
/// (its plaintext asset section; adjustments §8.2): a cartridge or an
/// eShop dump gives none, and its NCAs are never read.
pub const SYSTEMS: [&str; 10] = [
    "3ds",
    "ps3",
    "ps4",
    "ps5",
    "psvita",
    "switch",
    "wiiu",
    "xbox360",
    "xboxone",
    "xboxseries",
];
/// The systems whose games can carry a background.
pub const BACKGROUND_SYSTEMS: [&str; 4] = ["ps4", "ps5", "xboxone", "xboxseries"];
/// The systems whose games can carry an image that serves as an icon.
pub const ICON_SYSTEMS: [&str; 4] = ["xbox", "xbox360", "xboxone", "xboxseries"];
/// Narrowest background worth keeping, in pixels: what is smaller is a
/// splash logo, not a picture.
pub const MIN_BACKGROUND_WIDTH: u32 = 960;
/// Largest background side decoded, in pixels.
pub const MAX_BACKGROUND_SIDE: u32 = 4096;
/// Most names listed at the root of a folder game.
const MAX_ROOT_NAMES: usize = 4096;
/// The scheme of a candidate URL (never fetched over the network).
const SCHEME: &str = "embedded:";

/// What a candidate URL carries: the ROM, the icon's locator and a stamp
/// of the ROM (size and mtime; for a file inside a folder game, also the
/// icon file's) so a changed icon is not served from the art store under
/// an old URL.
#[derive(Debug, Serialize, Deserialize)]
struct Key {
    path: PathBuf,
    art: ArtLocator,
    stamp: String,
}

/// The systems whose games can carry `media`.
fn systems_with(media: Media) -> &'static [&'static str] {
    match media {
        Media::Cover => &SYSTEMS,
        Media::Background => &BACKGROUND_SYSTEMS,
        Media::Icon => &ICON_SYSTEMS,
        _ => &[],
    }
}

/// The art source over icons inside games.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmbeddedSource;

impl ArtSource for EmbeddedSource {
    fn is_local(&self) -> bool {
        true
    }

    fn offers(&self, system: &System, media: Media) -> bool {
        systems_with(media).contains(&system.id.as_str())
    }

    fn id(&self) -> &str {
        ID
    }

    /// One candidate per icon the reader finds that decodes within the
    /// limits; none for other media, without a path, or for systems
    /// without embedded art.
    fn candidates(&self, q: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        let Some(path) = q.rom_path else {
            return Ok(Vec::new());
        };
        if !self.offers(q.system, q.media) {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for (path, art) in game_locators(path, q.media) {
            let path = path.as_path();
            let Some(rom_stamp) = stamp(path) else {
                continue;
            };
            if load_as(path, &art, q.media).is_err() {
                continue;
            }
            let origin = describe(&art);
            // A folder's own metadata does not change when a file deep
            // inside it is replaced: stamp the icon file too.
            let stamp = match &art {
                ArtLocator::File { rel, .. } | ArtLocator::Inside { rel, .. } => {
                    match stamp(&path.join(rel)) {
                        Some(inner) => format!("{rom_stamp}/{inner}"),
                        None => continue,
                    }
                }
                _ => rom_stamp.clone(),
            };
            let key = Key {
                path: path.to_path_buf(),
                art,
                stamp,
            };
            let Ok(json) = serde_json::to_string(&key) else {
                continue; // a path that is not UTF-8
            };
            out.push(Candidate {
                source: ID.to_string(),
                media: q.media,
                name: q.stem.to_string(),
                url: format!("{SCHEME}{json}"),
                fallback_url: None,
                regions: Vec::new(),
                kind: MatchKind::Canonical,
                score: 100,
                votes: None,
                consensus: 0,
                origin,
                ..Default::default()
            });
        }
        Ok(out)
    }

    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }

    /// The icon of `c` as a PNG. The locator must be one the reader gives
    /// for the ROM now; anything else is `NotFound`.
    fn fetch(&self, c: &Candidate) -> Result<Vec<u8>, SourceError> {
        let missing = || SourceError::NotFound(c.url.clone());
        let key: Key = c
            .url
            .strip_prefix(SCHEME)
            .and_then(|json| serde_json::from_str(json).ok())
            .ok_or_else(missing)?;
        if !media_locators(&key.path, c.media).contains(&key.art) {
            return Err(missing());
        }
        let img = load_as(&key.path, &key.art, c.media).map_err(|()| missing())?;
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ::image::ImageFormat::Png)
            .map_err(|_| missing())?;
        Ok(out.into_inner())
    }
}

/// `<size>-<mtime seconds>` of `path` (a folder's own metadata).
fn stamp(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Some(format!("{}-{secs}", meta.len()))
}

/// The locators of `media` for the game at `path` and where each is: a
/// PS4 folder game whose update is unpacked beside it (`<name>-UPDATE`)
/// shows the update's picture first, as the console does.
fn game_locators(path: &Path, media: Media) -> Vec<(PathBuf, ArtLocator)> {
    let own = console_at(path);
    let mut out = Vec::new();
    if media == Media::Background {
        if let Some((update, id)) = own.as_ref().and_then(|own| ps4_update_of(path, own)) {
            // Its `pic1` only: `pic0` comes after the game's own.
            let first = of_media(id, media).into_iter().next();
            out.extend(first.filter(is_pic1).map(|a| (update, a)));
        }
    }
    let own = own.map(|id| of_media(id, media)).unwrap_or_default();
    out.extend(own.into_iter().map(|a| (path.to_path_buf(), a)));
    out
}

fn is_pic1(art: &ArtLocator) -> bool {
    matches!(art, ArtLocator::File { rel, .. }
        if rel.file_name().is_some_and(|n| n.eq_ignore_ascii_case("pic1.png")))
}

/// The unpacked update beside the PS4 folder game at `path`, when it is of
/// the same title.
fn ps4_update_of(path: &Path, own: &consoles::ConsoleId) -> Option<(PathBuf, consoles::ConsoleId)> {
    if own.system != "ps4" || own.title_id.is_none() {
        return None;
    }
    let name = path.file_name()?.to_str()?;
    consoles::sony::UPDATE_SUFFIXES.iter().find_map(|suffix| {
        let beside = path.with_file_name(format!("{name}{suffix}"));
        let meta = fs::symlink_metadata(&beside).ok()?;
        let id = meta.is_dir().then(|| dir_console(&beside)).flatten()?;
        (id.system == "ps4" && id.title_id == own.title_id).then_some((beside, id))
    })
}

fn media_locators(path: &Path, media: Media) -> Vec<ArtLocator> {
    console_at(path)
        .map(|id| of_media(id, media))
        .unwrap_or_default()
}

/// The locators of `id` that serve as `media`, best first.
fn of_media(id: consoles::ConsoleId, media: Media) -> Vec<ArtLocator> {
    match media {
        Media::Background => id.backgrounds,
        Media::Icon => id.icons.into_iter().chain(id.art).collect(),
        _ => id.art,
    }
}

/// The icon locators the console readers give for the ROM at `path`: a
/// folder game through the folder probes, a VPK through its zip listing,
/// any other file through the budgeted header readers. A cloud
/// placeholder is never read.
fn locators(path: &Path) -> Vec<ArtLocator> {
    console_at(path).map(|id| id.art).unwrap_or_default()
}

fn console_at(path: &Path) -> Option<consoles::ConsoleId> {
    if fs::metadata(path).is_ok_and(|m| m.is_dir()) {
        return dir_console(path);
    }
    console_of(path, false)
}

/// What the console readers say about the game, update, DLC or demo at
/// `path` (part C D3): a folder through the folder probes, a VPK or a
/// `.zip` through its zip listing (a Vita package delivered as a zip), any
/// other file through the budgeted header readers. Only clear headers are
/// read: a key, ticket or licence file ([`consoles::is_key_material`]) is
/// never opened, nor is a cloud placeholder; nothing is decrypted.
pub fn console_on_disk(path: &Path) -> Option<consoles::ConsoleId> {
    let name = path.file_name()?.to_string_lossy();
    if consoles::is_key_material(&name) {
        return None;
    }
    if fs::metadata(path).ok()?.is_dir() {
        return dir_console(path);
    }
    console_of(path, true)
}

/// The console verdict of the file at `path`; a `.zip` is read like a VPK
/// when `zip_as_vpk`.
fn console_of(path: &Path, zip_as_vpk: bool) -> Option<consoles::ConsoleId> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || OsMetaProbe.cloud_only(path, &meta) {
        return None;
    }
    let ext = crate::scan::classify::extension(path);
    if ext == "vpk" || (zip_as_vpk && ext == "zip") {
        let limits = crate::archive::Limits::default();
        return crate::organize::inspect::vpk_console(path, &limits);
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let file = consoles::open_rom(path).ok()?;
    let mut at = FileAt(file);
    let mut src = Budgeted::new(&mut at, meta.len());
    consoles::identify(&mut src, &ext, &name)
}

/// The console verdict of a folder game (the walk's own probes, spec D12).
fn dir_console(dir: &Path) -> Option<consoles::ConsoleId> {
    let listed = list_dir(dir)?;
    if listed.len() > MAX_ROOT_NAMES {
        return None;
    }
    let names: Vec<String> = listed.into_iter().map(|(n, _, _)| n).collect();
    match consoles::identify_dir_on_disk(dir, &names) {
        Ok(Some(found)) => {
            let mut id = found.id;
            // A range is of the file that was read, not of the folder.
            for art in id.art.iter_mut().chain(&mut id.icons) {
                if let ArtLocator::Range {
                    offset,
                    len,
                    format,
                } = *art
                {
                    *art = ArtLocator::Inside {
                        rel: found.probe.clone(),
                        offset,
                        len,
                        format,
                    };
                }
            }
            Some(id)
        }
        _ => None,
    }
}

/// The icon locators of a folder game (the walk's own probes, spec D12).
fn dir_art(dir: &Path) -> Vec<ArtLocator> {
    dir_console(dir).map(|id| id.art).unwrap_or_default()
}

/// Most bytes read for one banner of a folder child (part C D11): a PS4
/// `sce_sys/pic1.png` (1920×1080) or a Wii U `meta/bootTvTex.tga`
/// (1280×720, uncompressed) is larger than an icon.
pub const MAX_BANNER_BYTES: u64 = 8 << 20;
/// Largest banner side decoded, in pixels.
pub const MAX_BANNER_SIDE: u32 = 2048;
/// Most bytes the decoder may allocate for one banner.
pub const MAX_BANNER_ALLOC: u64 = 32 << 20;

/// The plaintext banner files of a folder child, relative to it (part C
/// D11): PS3 `PIC1.PNG`, PS Vita/PS4/PS5 `sce_sys/pic1.png`, Wii U
/// `meta/bootTvTex.tga`.
const BANNER_FILES: [(&[&str], ArtFormat); 3] = [
    (&["PIC1.PNG"], ArtFormat::Png),
    (&["sce_sys", "pic1.png"], ArtFormat::Png),
    (&["meta", "bootTvTex.tga"], ArtFormat::Tga),
];

/// The icon locators of a game's update, DLC or demo at `path` (part C
/// D11): the same readers as a top-level game, plus a `.zip` child read
/// like a VPK (a Vita package delivered as a zip). The caller has already
/// refused key material by name; nothing here decrypts anything.
pub(crate) fn child_locators(path: &Path) -> Vec<ArtLocator> {
    if crate::scan::classify::extension(path) == "zip" && path.is_file() {
        return console_of(path, true).map(|id| id.art).unwrap_or_default();
    }
    locators(path)
}

/// The banner locators of a folder child that a folder probe recognises
/// as a console title: the [`BANNER_FILES`] present in it as regular
/// files. A file child has none (its banners, if any, are encrypted or
/// not in a fixed plaintext place).
pub(crate) fn child_banner_locators(path: &Path) -> Vec<ArtLocator> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) || dir_art(path).is_empty() {
        return Vec::new();
    }
    BANNER_FILES
        .iter()
        .map(|(parts, format)| ArtLocator::File {
            rel: parts.iter().collect(),
            format: *format,
        })
        .filter(|art| match art {
            ArtLocator::File { rel, .. } => {
                fs::symlink_metadata(path.join(rel)).is_ok_and(|m| m.is_file())
            }
            _ => false,
        })
        .collect()
}

/// The icon at `art` inside the child at `path` as a freshly encoded PNG,
/// under the icon limits ([`MAX_ART_BYTES`], [`MAX_SIDE`], [`MAX_ALLOC`]).
pub(crate) fn child_png(path: &Path, art: &ArtLocator) -> Result<Vec<u8>, ()> {
    encode_png(&load(path, art)?)
}

/// The banner at `art` (a [`child_banner_locators`] locator) inside the
/// folder child at `path`, read and decoded under the banner limits and
/// scaled down to at most [`MAX_SIDE`] px a side, as a fresh PNG.
pub(crate) fn child_banner_png(path: &Path, art: &ArtLocator) -> Result<Vec<u8>, ()> {
    let ArtLocator::File { rel, format } = art else {
        return Err(());
    };
    let bytes = read_inside_capped(path, rel, MAX_BANNER_BYTES)?;
    let img = decode_within(&bytes, *format, MAX_BANNER_SIDE, MAX_BANNER_ALLOC)?;
    let img = if img.width() > MAX_SIDE || img.height() > MAX_SIDE {
        img.resize(MAX_SIDE, MAX_SIDE, ::image::imageops::FilterType::Triangle)
    } else {
        img
    };
    encode_png(&img)
}

fn encode_png(img: &::image::DynamicImage) -> Result<Vec<u8>, ()> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ::image::ImageFormat::Png)
        .map_err(drop)?;
    Ok(out.into_inner())
}

/// A short, fixed description of where the icon is, for the candidate.
fn describe(art: &ArtLocator) -> Option<String> {
    let text = match art {
        ArtLocator::Range {
            format: ArtFormat::Smdh,
            ..
        } => "SMDH icon".to_string(),
        ArtLocator::Range { .. } | ArtLocator::Inside { .. } => {
            "icon in the file header".to_string()
        }
        ArtLocator::ZipEntry { name, .. } => name.clone(),
        ArtLocator::File { rel, .. } => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
    };
    super::clean_text(&text, 80)
}

/// The image at `art`, read and decoded under the limits of `media`.
fn load_as(path: &Path, art: &ArtLocator, media: Media) -> Result<::image::DynamicImage, ()> {
    if media != Media::Background {
        return load(path, art);
    }
    let (bytes, format) = match art {
        ArtLocator::Range {
            offset,
            len,
            format,
        } => (read_range(path, *offset, *len, MAX_BANNER_BYTES)?, *format),
        ArtLocator::File { rel, format } => {
            (read_inside_capped(path, rel, MAX_BANNER_BYTES)?, *format)
        }
        ArtLocator::ZipEntry { .. } | ArtLocator::Inside { .. } => return Err(()),
    };
    let img = decode_within(&bytes, format, MAX_BACKGROUND_SIDE, MAX_BANNER_ALLOC)?;
    (img.width() >= MIN_BACKGROUND_WIDTH)
        .then_some(img)
        .ok_or(())
}

/// The icon at `art` inside the ROM at `path`, decoded within the limits.
fn load(path: &Path, art: &ArtLocator) -> Result<::image::DynamicImage, ()> {
    let (bytes, format) = match art {
        ArtLocator::Range {
            offset,
            len,
            format,
        } => (read_range(path, *offset, *len, MAX_ART_BYTES)?, *format),
        ArtLocator::Inside {
            rel,
            offset,
            len,
            format,
        } => (
            read_range(&inside(path, rel)?, *offset, *len, MAX_ART_BYTES)?,
            *format,
        ),
        ArtLocator::ZipEntry { name, format } => (
            crate::organize::inspect::vpk_entry(path, name, MAX_ART_BYTES).ok_or(())?,
            *format,
        ),
        ArtLocator::File { rel, format } => (read_inside(path, rel)?, *format),
    };
    decode(&bytes, format)
}

/// `len` bytes at `offset` of the file, at most `cap`.
fn read_range(path: &Path, offset: u64, len: u64, cap: u64) -> Result<Vec<u8>, ()> {
    if len == 0 || len > cap {
        return Err(());
    }
    let meta = fs::metadata(path).map_err(drop)?;
    if !meta.is_file() || OsMetaProbe.cloud_only(path, &meta) {
        return Err(());
    }
    if offset.checked_add(len).is_none_or(|end| end > meta.len()) {
        return Err(());
    }
    // One read of a range the caller has bounded: larger than the header
    // readers' own budget, for a background.
    let mut file = consoles::open_rom(path).map_err(drop)?;
    file.seek(SeekFrom::Start(offset)).map_err(drop)?;
    let mut bytes = vec![0u8; usize::try_from(len).map_err(drop)?];
    file.read_exact(&mut bytes).map_err(drop)?;
    Ok(bytes)
}

/// The whole file `rel` inside the folder game `dir`: a plain relative
/// path, a regular file (never a link) reached through real folders
/// (never a linked one), local, at most `MAX_ART_BYTES`.
fn read_inside(dir: &Path, rel: &Path) -> Result<Vec<u8>, ()> {
    read_inside_capped(dir, rel, MAX_ART_BYTES)
}

/// The path of `rel` inside `dir`, reached through real folders only.
fn inside(dir: &Path, rel: &Path) -> Result<PathBuf, ()> {
    if rel.as_os_str().is_empty() || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(());
    }
    // Every folder on the way is a real one: a linked `meta/` or
    // `sce_sys/` would read a file from outside the game.
    let mut walked = dir.to_path_buf();
    let mut parts = rel.components().peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            break;
        }
        walked.push(part);
        if !fs::symlink_metadata(&walked).is_ok_and(|m| m.file_type().is_dir()) {
            return Err(());
        }
    }
    let path = dir.join(rel);
    let real = fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
    real.then_some(path).ok_or(())
}

/// [`read_inside`] with at most `cap` bytes.
fn read_inside_capped(dir: &Path, rel: &Path, cap: u64) -> Result<Vec<u8>, ()> {
    let path = inside(dir, rel)?;
    let meta = fs::symlink_metadata(&path).map_err(drop)?;
    if !meta.is_file() || meta.len() > cap || OsMetaProbe.cloud_only(&path, &meta) {
        return Err(());
    }
    let file: File = consoles::open_rom(&path).map_err(drop)?;
    let mut bytes = Vec::new();
    file.take(cap + 1).read_to_end(&mut bytes).map_err(drop)?;
    if bytes.len() as u64 > cap {
        return Err(());
    }
    Ok(bytes)
}

/// Decodes an icon: SMDH through the 3DS tile decoder (always 48×48),
/// PNG, TGA and JPEG through `image` under [`MAX_SIDE`] and [`MAX_ALLOC`].
fn decode(bytes: &[u8], format: ArtFormat) -> Result<::image::DynamicImage, ()> {
    decode_within(bytes, format, MAX_SIDE, MAX_ALLOC)
}

/// [`decode`] under `max_side` px a side and `max_alloc` bytes.
fn decode_within(
    bytes: &[u8],
    format: ArtFormat,
    max_side: u32,
    max_alloc: u64,
) -> Result<::image::DynamicImage, ()> {
    let format = match format {
        ArtFormat::Smdh => {
            return consoles::ctr::smdh_icon_png(bytes)
                .map(::image::DynamicImage::ImageRgba8)
                .ok_or(());
        }
        ArtFormat::Xpr => {
            return consoles::xpr::decode_xpr(bytes)
                .map(::image::DynamicImage::ImageRgba8)
                .ok_or(());
        }
        ArtFormat::Png => ::image::ImageFormat::Png,
        ArtFormat::Tga => ::image::ImageFormat::Tga,
        ArtFormat::Jpeg => ::image::ImageFormat::Jpeg,
    };
    let mut limits = ::image::Limits::default();
    limits.max_image_width = Some(max_side);
    limits.max_image_height = Some(max_side);
    limits.max_alloc = Some(max_alloc);
    let mut reader = ::image::ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    reader.decode().map_err(drop)
}

// Symlinks need unix; Windows has no test here (and no unused import).
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// An art file is read only when every folder on the way to it is a
    /// real folder inside the game: a symlinked `meta/` or `sce_sys/`
    /// pointing outside the library is never followed, not just a
    /// symlinked file.
    #[test]
    fn read_inside_never_follows_a_linked_folder() {
        let outside = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(outside.path().join("meta")).unwrap();
        fs::write(outside.path().join("meta").join("bootTvTex.tga"), b"tga").unwrap();
        let game = tempfile::TempDir::new().unwrap();
        let rel: PathBuf = ["meta", "bootTvTex.tga"].iter().collect();
        std::os::unix::fs::symlink(outside.path().join("meta"), game.path().join("meta")).unwrap();
        assert_eq!(read_inside_capped(game.path(), &rel, 1024), Err(()));

        // The same file in a real folder is read.
        fs::remove_file(game.path().join("meta")).unwrap();
        fs::create_dir_all(game.path().join("meta")).unwrap();
        fs::write(game.path().join(&rel), b"tga").unwrap();
        assert_eq!(
            read_inside_capped(game.path(), &rel, 1024),
            Ok(b"tga".to_vec())
        );
    }
}
