//! The game inside an archive that a console does not open (devices spec V20,
//! plan C1b, Task 8). What an archive says of itself is not trusted: when it
//! is not clear what to take out, nothing is.

use super::plan::{LeftOut, PackedEntry};
use super::whole::extension;
use crate::archive::{file_entries, ArchiveError, ArchiveReader, Entry, EntryKind, Format, Method};
use crate::consoles::never_travels;
use crate::organize::inspect::is_metadata_entry;
use crate::scan::classify::is_bios_name;

/// Deflate makes nothing smaller than this many times.
const DEFLATE_MOST: u64 = 1032;

/// The game that is alone in `archive`, a file of `packed` bytes, and its
/// size out of it. `None`: what is alone there has no extension that
/// `is_game` takes.
pub(super) fn one_game(
    archive: &dyn ArchiveReader,
    packed: u64,
    is_game: impl Fn(&str) -> bool,
) -> Result<Option<(PackedEntry, u64)>, LeftOut> {
    let stays = |e: &Entry| never_travels(e.name.file_name()) || is_bios_name(e.name.file_name());
    if file_entries(archive).any(stays) {
        return Err(LeftOut::Licence);
    }
    if !matches!(archive.format(), Format::Zip | Format::SevenZip) {
        return Ok(None);
    }
    let fine =
        |e: &Entry| e.unsafe_name.is_none() && matches!(e.kind, EntryKind::File | EntryKind::Dir);
    if !archive.listing_complete() || !archive.entries().iter().all(fine) {
        return Err(LeftOut::Unreadable);
    }
    let mut games = file_entries(archive).filter(|e| !is_metadata_entry(e.name.as_str()));
    let Some(game) = games.next() else {
        return Ok(None);
    };
    if games.next().is_some() {
        return Err(LeftOut::NotOneGame);
    }
    if !is_game(&extension(game.name.file_name())) {
        return Ok(None);
    }
    if game.encrypted {
        return Err(LeftOut::Encrypted);
    }
    if !can_be(game) {
        return Err(LeftOut::Unreadable);
    }
    let entry = PackedEntry {
        index: game.index,
        name: game.name.as_str().to_string(),
        crc32: game.crc32,
        packed,
    };
    Ok(Some((entry, game.size)))
}

/// Whether the bytes of `e` can give the size that it says: the room on the
/// card is worked out with it, before anything is decoded.
fn can_be(e: &Entry) -> bool {
    match (&e.method, e.packed) {
        (Method::Other(_), _) => false,
        (Method::Stored, Some(packed)) => e.size == packed,
        (Method::Deflate, Some(packed)) => e.size <= packed.saturating_mul(DEFLATE_MOST),
        _ => true,
    }
}

/// Why an archive that does not open stays.
pub(super) fn not_opened(e: &ArchiveError) -> LeftOut {
    match e {
        ArchiveError::Encrypted => LeftOut::Encrypted,
        _ => LeftOut::Unreadable,
    }
}

/// The name on the card of the game `inner` of the archive `name`: the one
/// of the archive, as when organizing.
pub(super) fn name_out(name: &str, inner: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let ext = inner.rsplit_once('.').map_or("", |(_, ext)| ext);
    match extension(stem) == ext.to_lowercase() {
        true => stem.to_string(),
        false => format!("{stem}.{ext}"),
    }
}

#[cfg(test)]
mod tests {
    use super::name_out;

    #[test]
    fn the_name_is_the_one_of_the_archive() {
        assert_eq!(name_out("Game (USA).zip", "a/x.ISO"), "Game (USA).ISO");
        assert_eq!(name_out("Game v1.1.7z", "x.gba"), "Game v1.1.gba");
        assert_eq!(name_out("Game.iso.zip", "Game.iso"), "Game.iso");
    }
}
