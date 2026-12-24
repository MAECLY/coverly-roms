//! Whether a file is all there (devices spec V51). Two copies cut in the
//! same place are equal byte by byte, so being equal does not answer it.
//! What a file says of its own size is read, and never the whole file.

use std::io;
use std::path::Path;

use super::evidence::{open_archive, Watched};
use crate::archive::ArchiveError;
use crate::consoles::whole::{is_whole_at, read_at};
use crate::disc::iso9660::read_pvd;
use crate::disc::source::{AtSource, SectorSource};
use crate::identify::sniff::ReadAt;

/// Sectors a disc image may lack: some good dumps end before the size that
/// their volume declares.
pub const ISO_TOLERANCE: u64 = 300;

/// Systems whose loose images are tracks of a disc with a volume.
const DISC_SYSTEMS: [&str; 16] = [
    "psx",
    "ps2",
    "psp",
    "ps3",
    "saturn",
    "segacd",
    "dreamcast",
    "neocd",
    "pcenginecd",
    "3do",
    "pcfx",
    "cdi",
    "amigacd32",
    "cdtv",
    "jaguarcd",
    "fmtowns",
];

/// The extension of `name`, in lower case.
pub(super) fn extension(name: &str) -> String {
    let ext = Path::new(name).extension();
    ext.map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// A file of `system` with this extension is a track of a disc. A `.bin`
/// of a cartridge system is not.
pub(super) fn reads_disc(system: &str, ext: &str) -> bool {
    DISC_SYSTEMS.contains(&system) && matches!(ext, "iso" | "bin" | "img")
}

/// `Some(false)`: it says it holds more than there is. `None`: nobody
/// knows. `only_track`: it is the only track of its disc.
pub fn looks_whole(
    system: &str,
    name: &str,
    bytes: &mut (dyn ReadAt + Send),
    size: u64,
    only_track: bool,
) -> io::Result<Option<bool>> {
    let mut watch = Watched::new(bytes);
    let whole = whole_of(system, name, &mut watch, size, only_track);
    match watch.failed {
        Some(e) => Err(e),
        None => whole,
    }
}

fn whole_of(
    system: &str,
    name: &str,
    bytes: &mut Watched,
    size: u64,
    only_track: bool,
) -> io::Result<Option<bool>> {
    match extension(name).as_str() {
        "chd" => chd_is_whole(bytes, size),
        // Its list is at its end, and says where each file lies.
        ext @ ("zip" | "7z") => Ok(match open_archive(ext, bytes, size) {
            Ok(_) => Some(true),
            Err(ArchiveError::Damaged { .. }) => Some(false),
            Err(_) => None,
        }),
        ext if reads_disc(system, ext) => match only_track {
            true => disc_is_whole(bytes, size),
            false => Ok(None),
        },
        _ => is_whole_at(name, bytes, size),
    }
}

/// A disc image against the size its volume declares.
fn disc_is_whole(bytes: &mut dyn ReadAt, size: u64) -> io::Result<Option<bool>> {
    let mut track = AtSource::new(bytes, size)?;
    let sectors = size / track.layout().sector_size() as u64;
    let volume = read_pvd(&mut track)?;
    Ok(volume.map(|v| sectors + ISO_TOLERANCE >= u64::from(v.space_size)))
}

/// Parts of a CHD that describe it, at most.
const MAX_METADATA: usize = 256;

/// Whether a CHD reaches the end of its map, which is written last, and of
/// its metadata. `None` for the kinds whose end is not declared: the ones
/// before version 5, and the ones without compression.
///
/// Offsets of the version 5 header and of the map from MAME's `chd.h`, read
/// on 2026-12-22:
/// <https://github.com/mamedev/mame/blob/master/src/lib/util/chd.h>.
pub(super) fn chd_is_whole(bytes: &mut dyn ReadAt, size: u64) -> io::Result<Option<bool>> {
    match chd_parts(bytes, size) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(Some(false)),
        other => other,
    }
}

fn chd_parts(bytes: &mut dyn ReadAt, size: u64) -> io::Result<Option<bool>> {
    let head = read_at(bytes, 0, 124)?;
    let be32 = |b: &[u8], at: usize| {
        let b = b[at..at + 4].try_into().unwrap_or_default();
        u64::from(u32::from_be_bytes(b))
    };
    let be64 =
        |b: &[u8], at: usize| u64::from_be_bytes(b[at..at + 8].try_into().unwrap_or_default());
    if &head[..8] != b"MComprHD" {
        return Ok(Some(false));
    }
    if be32(&head, 12) != 5 || be32(&head, 16) == 0 {
        return Ok(None);
    }
    let ends_inside = |at: u64, len: u64| {
        let end = at.checked_add(16).and_then(|at| at.checked_add(len));
        end.is_some_and(|end| end <= size)
    };
    let map = be64(&head, 40);
    if map == 0 || !ends_inside(map, 0) {
        // Without a map, it was never finished.
        return Ok(Some(false));
    }
    if !ends_inside(map, be32(&read_at(bytes, map, 16)?, 0)) {
        return Ok(Some(false));
    }
    let mut next = be64(&head, 48);
    for _ in 0..MAX_METADATA {
        if next == 0 {
            break;
        }
        if !ends_inside(next, 0) {
            return Ok(Some(false));
        }
        let part = read_at(bytes, next, 16)?;
        // One byte of flags and three of length.
        if !ends_inside(next, be32(&part, 4) & 0x00FF_FFFF) {
            return Ok(Some(false));
        }
        next = be64(&part, 8);
    }
    Ok(Some(true))
}
