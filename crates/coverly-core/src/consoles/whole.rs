//! Whether a console package is all there, by what its own header says it
//! holds. A copy cut short keeps its name, its title id and its version:
//! nothing else tells it from a good one without reading it whole.
//!
//! Only the header is read and, in a Switch package, the last bytes of its
//! largest file: a program that sets the size of a file before it copies
//! it leaves zeros there, and what is encrypted or compressed never ends
//! in them.

use std::io;
use std::path::Path;

use super::{open_rom, zarchive, Budgeted};
use crate::identify::sniff::{FileAt, ReadAt};

/// Most entries and bytes of names believed of a package.
const MAX_ENTRIES: u64 = 4096;
const MAX_NAMES: u64 = 1 << 20;
/// Bytes at the end of an entry that are not all zero.
const TAIL: u64 = 4096;

/// `Some(false)`: the header says it holds more than there is. `None`: not
/// a package this module reads.
pub fn is_whole(path: &Path) -> io::Result<Option<bool>> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if !is_package(&name) {
        return Ok(None);
    }
    let file = open_rom(path)?;
    let len = file.metadata()?.len();
    is_whole_at(&name, &mut FileAt(file), len)
}

fn is_package(name: &str) -> bool {
    matches!(
        extension(name).as_str(),
        "nsp" | "nsz" | "xci" | "xcz" | "cia" | "3ds" | "cci" | "wua"
    )
}

fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// [`is_whole`] of the `len` bytes behind `bytes`, whose file is `name`.
pub fn is_whole_at(name: &str, bytes: &mut dyn ReadAt, len: u64) -> io::Result<Option<bool>> {
    if !is_package(name) {
        return Ok(None);
    }
    let whole = match extension(name).as_str() {
        "wua" => {
            // `Budgeted` keeps a failed read to itself.
            read_at(bytes, len.saturating_sub(1), len.min(1) as usize)
                .map(|_| zarchive::footer(&mut Budgeted::new(bytes, len)))
                .map(|footer| matches!(footer, Some(Some(_))))
        }
        "nsp" | "nsz" => partition(bytes, 0, b"PFS0", 0x18, len),
        "xci" | "xcz" => card(bytes, len),
        "cia" => cia(bytes, len),
        _ => ncsd(bytes, len),
    };
    match whole {
        Ok(whole) => Ok(Some(whole)),
        // The header itself is cut.
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(Some(false)),
        Err(e) => Err(e),
    }
}

/// Exactly `n` bytes at `at`; `UnexpectedEof` when they are not there.
pub(crate) fn read_at(bytes: &mut dyn ReadAt, at: u64, n: usize) -> io::Result<Vec<u8>> {
    let mut out = vec![0; n];
    let mut got = 0;
    while got < n {
        match bytes.read_at(at + got as u64, &mut out[got..]) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(k) => got += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

fn le32(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 4)
        .and_then(|b| b.try_into().ok())
        .map_or(0, |b| u64::from(u32::from_le_bytes(b)))
}

fn le64(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u64::from_le_bytes)
}

/// The PFS0 or HFS0 at `base`: every file of its table ends inside `len`.
fn partition(
    file: &mut dyn ReadAt,
    base: u64,
    magic: &[u8; 4],
    entry: u64,
    len: u64,
) -> io::Result<bool> {
    let head = read_at(file, base, 0x10)?;
    let (count, names) = (le32(&head, 4), le32(&head, 8));
    if &head[..4] != magic || count == 0 || count > MAX_ENTRIES || names > MAX_NAMES {
        return Ok(false);
    }
    let table = read_at(file, base + 0x10, (count * entry) as usize)?;
    let data = base + 0x10 + count * entry + names;
    let mut largest = (0, 0);
    for e in table.chunks_exact(entry as usize) {
        let (at, size) = (le64(e, 0), le64(e, 8));
        let end = data
            .checked_add(at)
            .and_then(|start| start.checked_add(size));
        let Some(end) = end.filter(|end| *end <= len) else {
            return Ok(false);
        };
        if size > largest.0 {
            largest = (size, end);
        }
    }
    let (size, end) = largest;
    let tail = size.min(TAIL);
    if tail == 0 {
        return Ok(false);
    }
    let last = read_at(file, end - tail, tail as usize)?;
    Ok(last.iter().any(|b| *b != 0))
}

/// A game card: its root table says where each of its parts ends.
fn card(file: &mut dyn ReadAt, len: u64) -> io::Result<bool> {
    let head = read_at(file, 0, 0x140)?;
    if &head[0x100..0x104] != b"HEAD" {
        return Ok(false);
    }
    let root = le64(&head, 0x130);
    if root < 0x200 || root > len {
        return Ok(false);
    }
    partition(file, root, b"HFS0", 0x40, len)
}

/// A CIA: its sections one after another, each on a multiple of 64.
fn cia(file: &mut dyn ReadAt, len: u64) -> io::Result<bool> {
    let head = read_at(file, 0, 0x20)?;
    if le32(&head, 0) != 0x2020 {
        return Ok(false);
    }
    let content = le64(&head, 0x18);
    let mut end = 0x2020u64;
    for size in [
        le32(&head, 0x08),
        le32(&head, 0x0C),
        le32(&head, 0x10),
        content,
        le32(&head, 0x14),
    ] {
        if size == 0 {
            continue;
        }
        end = match end
            .checked_next_multiple_of(64)
            .and_then(|at| at.checked_add(size))
        {
            Some(end) => end,
            None => return Ok(false),
        };
    }
    Ok(content > 0 && end <= len)
}

/// A 3DS card: each partition of its table ends inside the file. A dump
/// without the unused space of the card is whole.
fn ncsd(file: &mut dyn ReadAt, len: u64) -> io::Result<bool> {
    let head = read_at(file, 0, 0x160)?;
    if &head[0x100..0x104] != b"NCSD" {
        return Ok(false);
    }
    let ends = (0..8).map(|n| (le32(&head, 0x120 + n * 8) + le32(&head, 0x124 + n * 8)) * 0x200);
    let end = ends.max().unwrap_or(0);
    Ok(end > 0 && end <= len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::consoles::testing as t;

    fn whole(name: &str, bytes: &[u8]) -> Option<bool> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        is_whole(&path).unwrap()
    }

    #[test]
    fn a_package_cut_short_is_not_whole() {
        let nsp = t::nsp(&[("a.tik", &[1; 704]), ("b.nca", &[5; 50_000])]).bytes();
        let cia = t::cia(0x0004_000E_0012_3400, true, true).bytes();
        let xci = t::xci(&["update", "secure"]).bytes();
        for (name, bytes) in [("a.nsp", &nsp), ("a.cia", &cia), ("a.xci", &xci)] {
            assert_eq!(whole(name, bytes), Some(true), "{name}");
            for left in [0, 8, 0x180, bytes.len() / 3, bytes.len() - 1] {
                let cut = whole(name, &bytes[..left]);
                // The filler after the last part of a card is not the game.
                if name != "a.xci" || left < 0xF000 {
                    assert_eq!(cut, Some(false), "{name} {left}");
                }
            }
        }
        assert_eq!(whole("a.gba", b"rom"), None);
    }

    #[test]
    fn a_package_whose_end_was_never_written_is_not_whole() {
        let mut nsp = t::nsp(&[("a.tik", &[1; 704]), ("b.nca", &[5; 50_000])]).bytes();
        let half = nsp.len() / 2;
        nsp[half..].fill(0);
        assert_eq!(whole("a.nsp", &nsp), Some(false));
    }
}
