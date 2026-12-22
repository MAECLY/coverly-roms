//! The RetroAchievements hash (tanda D spec §4, T1): a Rust port of the
//! rules of `rc_hash_generate` in rcheevos (`src/hash/rc_hash.c`,
//! `rc_hash_rom.c`, `rc_hash_disc.c`, read at commit `5af87f64`). It is an
//! MD5, lowercase hex, of at most 64 MiB chosen per console: the whole file,
//! the file without a copier header, an N64 image in big-endian order, the
//! parts of an NDS image, an arcade set's name, or a disc's boot executable.
//!
//! These rules are their own: they differ from Coverly's DAT hashing (for
//! example the SNES copier header, RD1), so nothing here reuses
//! `HeaderRule`. Names are handled through `Path` and `char`s, never by
//! slicing a `&str` at byte offsets.
//!
//! Ported from rcheevos, Copyright (c) 2018 RetroAchievements.org.
//!
//! Permission is hereby granted, free of charge, to any person obtaining a
//! copy of this software and associated documentation files (the
//! "Software"), to deal in the Software without restriction, including
//! without limitation the rights to use, copy, modify, merge, publish,
//! distribute, sublicense, and/or sell copies of the Software, and to permit
//! persons to whom the Software is furnished to do so, subject to the
//! following conditions:
//!
//! The above copyright notice and this permission notice shall be included
//! in all copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS
//! OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
//! MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN
//! NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
//! DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
//! OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE
//! USE OR OTHER DEALINGS IN THE SOFTWARE.
//!
//! (Full text in `LICENSES/MIT-rcheevos.txt`.)

use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};

/// Bumped when a rule changes: every memoised hash is computed again.
pub const RA_HASH_VERSION: u32 = 1;
/// rcheevos' `MAX_BUFFER_SIZE`: no hash reads more than this.
pub const RA_MAX_BUFFER: u64 = 64 * 1024 * 1024;

/// A RetroAchievements console id (`include/rc_consoles.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RaConsole(pub u16);

/// Coverly system ids → RA console ids.
const CONSOLES: &[(&str, u16)] = &[
    ("megadrive", 1),
    ("n64", 2),
    ("n64dd", 2),
    ("snes", 3),
    ("satellaview", 3),
    ("sufami", 3),
    ("gb", 4),
    ("gba", 5),
    ("gbc", 6),
    ("nes", 7),
    ("pcengine", 8),
    ("supergrafx", 8),
    ("segacd", 9),
    ("sega32x", 10),
    ("mastersystem", 11),
    ("psx", 12),
    ("lynx", 13),
    ("ngp", 14),
    ("ngpc", 14),
    ("gamegear", 15),
    ("gamecube", 16),
    ("jaguar", 17),
    ("nds", 18),
    ("wii", 19),
    ("wiiu", 20),
    ("ps2", 21),
    ("odyssey2", 23),
    ("pokemini", 24),
    ("a2600", 25),
    ("dos", 26),
    ("mame", 27),
    ("fbneo", 27),
    ("hbmame", 27),
    ("cps1", 27),
    ("cps2", 27),
    ("cps3", 27),
    ("neogeo", 27),
    ("naomi", 27),
    ("atomiswave", 27),
    ("virtualboy", 28),
    ("msx", 29),
    ("msx2", 29),
    ("c64", 30),
    ("zx81", 31),
    ("sg1000", 33),
    ("vic20", 34),
    ("amiga", 35),
    ("atarist", 36),
    ("amstradcpc", 37),
    ("apple2", 38),
    ("saturn", 39),
    ("dreamcast", 40),
    ("psp", 41),
    ("cdi", 42),
    ("3do", 43),
    ("colecovision", 44),
    ("intellivision", 45),
    ("vectrex", 46),
    ("pc88", 47),
    ("pc98", 48),
    ("pcfx", 49),
    ("a5200", 50),
    ("a7800", 51),
    ("x68000", 52),
    ("wonderswan", 53),
    ("wonderswancolor", 53),
    ("scv", 55),
    ("neocd", 56),
    ("channelf", 57),
    ("fmtowns", 58),
    ("zxspectrum", 59),
    ("gw", 60),
    ("3ds", 62),
    ("supervision", 63),
    ("x1", 64),
    ("tic80", 65),
    ("thomson", 66),
    ("pico", 68),
    ("megaduck", 69),
    ("arduboy", 71),
    ("wasm4", 72),
    ("arcadia", 73),
    ("pcenginecd", 76),
    ("jaguarcd", 77),
    ("uzebox", 80),
    ("fds", 81),
    ("ps3", 82),
];

/// Coverly systems RetroAchievements has no console for (state
/// `unknown-system`). Every built-in system is either in [`CONSOLES`] or
/// here (test `console_map_covers_every_system`).
pub const RA_UNSUPPORTED: &[&str] = &[
    "a800",
    "atarixe",
    "easyrpg",
    "ons",
    "openbor",
    "pgm2",
    "pico8",
    "scummvm",
    "varcade",
    "amigacd32",
    "cdtv",
    "gamecom",
    "bbcmicro",
    "dragon",
    "coco",
    "ti99",
    "plus4",
    "pet",
    "c128",
    "msxturbor",
    "lowresnx",
    "vircon32",
    "doom",
    "quake",
    "cavestory",
    "wolf3d",
    "mrboom",
    "dinothawr",
    "lutro",
    "solarus",
    "flashback",
    "xrick",
    "model2",
    "model3",
    "naomi2",
    "triforce",
    "cave3rd",
    "typex",
    "switch",
    "psvita",
    "xbox",
    "xbox360",
    "ps4",
    "ps5",
    "xboxone",
    "xboxseries",
];

/// The RA console of a Coverly system, `None` when RA has none.
pub fn ra_console(system_id: &str) -> Option<RaConsole> {
    let key = system_id.trim().to_lowercase();
    CONSOLES
        .iter()
        .find(|(id, _)| *id == key)
        .map(|(_, c)| RaConsole(*c))
}

/// How a file is hashed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RaAlgo {
    /// The whole file (≤ 64 MiB).
    Full,
    /// Without a 16-byte `NES\x1a` / `FDS\x1a` header.
    Nes,
    /// Without 512 bytes when `size % 0x2000 == 512`.
    Snes,
    /// Without 512 bytes when `size & 512`.
    Pce,
    /// Without a 64-byte `LYNX\0` header.
    Lynx,
    /// Without a 128-byte `ATARI7800` header.
    A7800,
    /// Without a 32-byte `EmuSCV` header.
    Scv,
    /// Big-endian order (z64) whatever the file's order.
    N64,
    /// Header, ARM9 and ARM7 code, icon block.
    Nds,
    /// The set's name (and an FBNeo subsystem folder).
    Arcade,
    /// PlayStation: the boot executable named in `SYSTEM.CNF`.
    Psx,
    /// PlayStation 2: the `BOOT2` executable.
    Ps2,
    /// Sega CD and Saturn: the first 512 bytes of the disc.
    SegaCdSaturn,
}

impl RaAlgo {
    /// Cartridge rules hash a buffer of the file (or its zip entry).
    pub fn is_cartridge(self) -> bool {
        !matches!(
            self,
            RaAlgo::Arcade | RaAlgo::Psx | RaAlgo::Ps2 | RaAlgo::SegaCdSaturn
        )
    }

    /// Disc rules read an image or its sheet.
    pub fn is_disc(self) -> bool {
        matches!(self, RaAlgo::Psx | RaAlgo::Ps2 | RaAlgo::SegaCdSaturn)
    }
}

/// Extensions of disc images and sheets.
const DISC_EXTS: &[&str] = &[
    "cue", "chd", "iso", "gdi", "cdi", "ccd", "m3u", "toc", "img", "mds", "nrg", "cso", "pbp",
    "rvz", "wbfs", "gcz", "wia", "ciso", "wux", "wua", "rpx", "cia", "3ds", "cci", "cxi",
];

/// The rule for a file of `console` with extension `ext` (any case, no
/// dot); `None` when Coverly does not port that case (state
/// `unsupported`): disc consoles other than PlayStation, PlayStation 2,
/// Sega CD and Saturn, CHD and other compressed discs, `.neo` carts,
/// Arduboy text images, 7z and the consoles whose rule needs more than one
/// file (MS-DOS, Zeebo, FM Towns).
pub fn algo_of(console: RaConsole, ext: &str) -> Option<RaAlgo> {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    if ext == "7z" || ext == "rar" {
        return None;
    }
    match console.0 {
        27 => (ext != "neo").then_some(RaAlgo::Arcade),
        12 | 21 | 9 | 39 => {
            if !matches!(ext.as_str(), "cue" | "iso" | "bin" | "img") {
                return None;
            }
            Some(match console.0 {
                12 => RaAlgo::Psx,
                21 => RaAlgo::Ps2,
                _ => RaAlgo::SegaCdSaturn,
            })
        }
        // Disc consoles and multi-file rules not ported in tanda D.
        16 | 19 | 20 | 22 | 26 | 40 | 41 | 42 | 43 | 49 | 56 | 58 | 62 | 70 | 76 | 77 | 82 => None,
        _ if DISC_EXTS.contains(&ext.as_str()) => None,
        71 => None,
        7 | 81 => Some(RaAlgo::Nes),
        3 => Some(RaAlgo::Snes),
        8 => Some(RaAlgo::Pce),
        13 => Some(RaAlgo::Lynx),
        51 => Some(RaAlgo::A7800),
        55 => Some(RaAlgo::Scv),
        2 => Some(RaAlgo::N64),
        18 | 78 => Some(RaAlgo::Nds),
        _ => Some(RaAlgo::Full),
    }
}

/// The outcome of a hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind", content = "hash")]
pub enum RaHash {
    /// The MD5, lowercase hex.
    Hashed(String),
    /// Coverly does not hash this file (format, size limits, a broken
    /// image).
    Unsupported,
    /// An N64 file whose first byte is no known order.
    NotConsoleRom,
}

impl RaHash {
    /// The cache's `outcome` word.
    pub fn outcome(&self) -> &'static str {
        match self {
            RaHash::Hashed(_) => "hashed",
            RaHash::Unsupported => "unsupported",
            RaHash::NotConsoleRom => "not-console-rom",
        }
    }

    /// The hash, when there is one.
    pub fn hash(&self) -> Option<&str> {
        match self {
            RaHash::Hashed(h) => Some(h),
            _ => None,
        }
    }
}

fn hex(digest: &[u8]) -> String {
    use std::fmt::Write;
    digest.iter().fold(String::with_capacity(32), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn md5_of(bytes: &[u8]) -> String {
    hex(&Md5::digest(bytes))
}

fn cap(len: usize) -> usize {
    len.min(RA_MAX_BUFFER as usize)
}

/// Hashes `bytes` (a whole cartridge file or a zip entry) with `algo`.
/// `Arcade` and disc rules need a path: they answer `Unsupported` here.
pub fn hash_buffer(algo: RaAlgo, bytes: &[u8]) -> RaHash {
    // rcheevos buffers at most 64 MiB, then applies the header rules to
    // that buffer.
    let buf = &bytes[..cap(bytes.len())];
    let skip = |n: usize| RaHash::Hashed(md5_of(&buf[n..]));
    match algo {
        RaAlgo::Full => RaHash::Hashed(md5_of(buf)),
        RaAlgo::Nes => {
            if buf.len() > 16 && (buf.starts_with(b"NES\x1a") || buf.starts_with(b"FDS\x1a")) {
                skip(16)
            } else {
                skip(0)
            }
        }
        RaAlgo::Snes => {
            let size = buf.len() as u64;
            if size - (size / 0x2000) * 0x2000 == 512 {
                skip(512)
            } else {
                skip(0)
            }
        }
        RaAlgo::Pce => {
            if buf.len() & 512 != 0 {
                skip(512)
            } else {
                skip(0)
            }
        }
        RaAlgo::Lynx => {
            if buf.len() > 64 && buf.starts_with(b"LYNX\0") {
                skip(64)
            } else {
                skip(0)
            }
        }
        RaAlgo::A7800 => {
            if buf.len() > 128 && buf.get(1..10) == Some(b"ATARI7800".as_slice()) {
                skip(128)
            } else {
                skip(0)
            }
        }
        RaAlgo::Scv => {
            if buf.len() > 32 && buf.starts_with(b"EmuSCV") {
                skip(32)
            } else {
                skip(0)
            }
        }
        RaAlgo::N64 => {
            n64(&mut Cursor::new(bytes), bytes.len() as u64).unwrap_or(RaHash::Unsupported)
        }
        RaAlgo::Nds => nds(&mut Cursor::new(bytes)).unwrap_or(RaHash::Unsupported),
        RaAlgo::Arcade | RaAlgo::Psx | RaAlgo::Ps2 | RaAlgo::SegaCdSaturn => RaHash::Unsupported,
    }
}

/// N64: detect the order by the first byte, stream ≤ 64 MiB in 64 KiB
/// chunks, swapping into z64 order.
fn n64<R: Read + Seek>(r: &mut R, len: u64) -> io::Result<RaHash> {
    let mut first = [0u8; 1];
    r.seek(SeekFrom::Start(0))?;
    if r.read(&mut first)? == 0 {
        return Ok(RaHash::NotConsoleRom);
    }
    #[derive(PartialEq)]
    enum Order {
        Z64,
        V64,
        N64,
    }
    let order = match first[0] {
        0x80 | 0xE8 | 0x22 => Order::Z64,
        0x37 => Order::V64,
        0x40 => Order::N64,
        _ => return Ok(RaHash::NotConsoleRom),
    };
    let mut remaining = len.min(RA_MAX_BUFFER);
    r.seek(SeekFrom::Start(0))?;
    let mut md5 = Md5::new();
    let mut buf = vec![0u8; 65536];
    while remaining > 0 {
        let want = (remaining as usize).min(buf.len());
        let chunk = &mut buf[..want];
        let got = read_full(r, chunk)?;
        // A short read hashes zeros, like an uninitialised C buffer never
        // could; files never shrink under a read here (stamps are checked).
        chunk[got..].fill(0);
        match order {
            Order::Z64 => {}
            Order::V64 => {
                for pair in chunk.as_chunks_mut::<2>().0 {
                    pair.swap(0, 1);
                }
            }
            Order::N64 => {
                for word in chunk.as_chunks_mut::<4>().0 {
                    word.reverse();
                }
            }
        }
        md5.update(&*chunk);
        remaining -= want as u64;
    }
    Ok(RaHash::Hashed(hex(&md5.finalize())))
}

/// Reads until `buf` is full or the end; the count read.
fn read_full<R: Read>(r: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// NDS / DSi: header (0x160 bytes), ARM9 code, ARM7 code and the 0xA00
/// icon block, after an optional 512-byte SuperCard header.
fn nds<R: Read + Seek>(r: &mut R) -> io::Result<RaHash> {
    let mut header = [0u8; 512];
    r.seek(SeekFrom::Start(0))?;
    if read_full(r, &mut header)? != 512 {
        return Ok(RaHash::Unsupported);
    }
    let mut offset = 0u64;
    if header[0] == 0x2E
        && header[1] == 0
        && header[2] == 0
        && header[3] == 0xEA
        && header[0xB0] == 0x44
        && header[0xB1] == 0x46
        && header[0xB2] == 0x96
        && header[0xB3] == 0
    {
        offset = 512;
        r.seek(SeekFrom::Start(offset))?;
        let got = read_full(r, &mut header)?;
        header[got..].fill(0);
    }
    let arm9_addr = le32(&header, 0x20);
    let arm9_size = le32(&header, 0x2C);
    let arm7_addr = le32(&header, 0x30);
    let arm7_size = le32(&header, 0x3C);
    let icon_addr = le32(&header, 0x68);
    if u64::from(arm9_size) + u64::from(arm7_size) > 16 * 1024 * 1024 {
        return Ok(RaHash::Unsupported);
    }
    let mut md5 = Md5::new();
    md5.update(&header[..0x160]);
    let mut part = |r: &mut R, addr: u32, size: usize| -> io::Result<()> {
        let mut buf = vec![0u8; size];
        r.seek(SeekFrom::Start(u64::from(addr) + offset))?;
        let got = read_full(r, &mut buf)?;
        buf[got..].fill(0);
        md5.update(&buf);
        Ok(())
    };
    part(r, arm9_addr, arm9_size as usize)?;
    part(r, arm7_addr, arm7_size as usize)?;
    part(r, icon_addr, 0xA00)?;
    Ok(RaHash::Hashed(hex(&md5.finalize())))
}

/// FBNeo subsystem folders whose name joins the set name in the hash.
const FBNEO_FOLDERS: &[&str] = &[
    "nes",
    "fds",
    "sms",
    "msx",
    "ngp",
    "pce",
    "chf",
    "sgx",
    "tg16",
    "msx1",
    "neocd",
    "coleco",
    "sg1000",
    "genesis",
    "gamegear",
    "megadriv",
    "pcengine",
    "channelf",
    "spectrum",
    "megadrive",
    "supergrafx",
    "zxspectrum",
    "mastersystem",
    "colecovision",
];

/// Arcade: MD5 of the file name without its extension, or of
/// `<folder>_<name>` when the parent folder is an FBNeo subsystem folder.
pub fn arcade_hash(file_name: &str, parent_folder: Option<&str>) -> String {
    let path = Path::new(file_name);
    let stem = if path.extension().is_some() {
        path.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        file_name.to_string()
    };
    if let Some(folder) = parent_folder {
        let lower: String = folder.chars().map(|c| c.to_ascii_lowercase()).collect();
        if FBNEO_FOLDERS.contains(&lower.as_str()) {
            return md5_of(format!("{lower}_{stem}").as_bytes());
        }
    }
    md5_of(stem.as_bytes())
}

/// Hashes the file at `path` with `algo`. Cartridge rules read at most
/// 64 MiB (N64 streamed, NDS by offsets); arcade hashes the name; disc
/// rules read the image or its sheet.
pub fn hash_path(algo: RaAlgo, path: &Path) -> io::Result<RaHash> {
    match algo {
        RaAlgo::Arcade => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let parent = path
                .parent()
                .and_then(Path::file_name)
                .map(|n| n.to_string_lossy().into_owned());
            Ok(RaHash::Hashed(arcade_hash(&name, parent.as_deref())))
        }
        RaAlgo::N64 => {
            let mut f = File::open(path)?;
            let len = f.metadata()?.len();
            n64(&mut f, len)
        }
        RaAlgo::Nds => nds(&mut File::open(path)?),
        RaAlgo::Psx | RaAlgo::Ps2 | RaAlgo::SegaCdSaturn => disc::hash_disc_path(algo, path),
        _ => {
            let f = File::open(path)?;
            let mut buf = Vec::new();
            f.take(RA_MAX_BUFFER).read_to_end(&mut buf)?;
            Ok(hash_buffer(algo, &buf))
        }
    }
}

/// Hashes the single entry of the zip at `path` (≤ 64 MiB) as the
/// emulator's buffer (RetroArch decompresses before hashing). Two or more
/// entries, a bigger entry, an entry that does not inflate to its stated
/// size, or an arcade/disc rule answer `Unsupported`.
pub fn hash_zip_entry(algo: RaAlgo, path: &Path) -> io::Result<RaHash> {
    if !algo.is_cartridge() {
        return Ok(RaHash::Unsupported);
    }
    let file = File::open(path)?;
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return Ok(RaHash::Unsupported);
    };
    if archive.len() > 1024 {
        return Ok(RaHash::Unsupported);
    }
    let mut found = None;
    for i in 0..archive.len() {
        let Ok(entry) = archive.by_index_raw(i) else {
            return Ok(RaHash::Unsupported);
        };
        if entry.is_dir() {
            continue;
        }
        if found.is_some() {
            return Ok(RaHash::Unsupported);
        }
        found = Some((i, entry.size()));
    }
    let Some((index, size)) = found else {
        return Ok(RaHash::Unsupported);
    };
    if size > RA_MAX_BUFFER {
        return Ok(RaHash::Unsupported);
    }
    let Ok(entry) = archive.by_index(index) else {
        return Ok(RaHash::Unsupported);
    };
    let mut buf = Vec::with_capacity(size as usize);
    // One byte past the stated size shows an entry that inflates to more.
    if entry.take(size + 1).read_to_end(&mut buf).is_err() || buf.len() as u64 != size {
        return Ok(RaHash::Unsupported);
    }
    Ok(hash_buffer(algo, &buf))
}

mod disc {
    //! PlayStation, PlayStation 2, Sega CD and Saturn (`rc_hash_disc.c`):
    //! track 1 of the image (or of the cue sheet), read through Coverly's
    //! sector sources so 2048- and 2352-byte layouts both work.

    use super::*;
    use crate::disc::sheets::{parse_sheet, SheetKind};
    use crate::disc::source::{FileSource, SectorSource, USER_BYTES};

    /// Longest boot name kept (rcheevos' `exe_name[64]`).
    const EXE_NAME_MAX: usize = 63;
    /// Deepest folder walked for a boot file.
    const MAX_DEPTH: usize = 8;
    /// Most directory sectors read per folder.
    const MAX_DIR_SECTORS: u32 = 64;

    pub(super) fn hash_disc_path(algo: RaAlgo, path: &Path) -> io::Result<RaHash> {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let track = if ext == "cue" {
            match track_one(path)? {
                Some(p) => p,
                None => return Ok(RaHash::Unsupported),
            }
        } else {
            path.to_path_buf()
        };
        let mut src = FileSource::open(&track)?;
        Ok(match algo {
            RaAlgo::Psx => playstation(&mut src, "BOOT", "cdrom:", true)?,
            RaAlgo::Ps2 => playstation(&mut src, "BOOT2", "cdrom0:", false)?,
            RaAlgo::SegaCdSaturn => sega(&mut src)?,
            _ => RaHash::Unsupported,
        })
    }

    /// The file of track 1 of a cue sheet, beside the sheet (a relative
    /// name only, never one climbing out of its folder).
    fn track_one(cue: &Path) -> io::Result<Option<std::path::PathBuf>> {
        let mut text = Vec::new();
        File::open(cue)?
            .take(crate::disc::sheets::MAX_SHEET_BYTES as u64 + 1)
            .read_to_end(&mut text)?;
        let Ok(sheet) = parse_sheet(SheetKind::Cue, &text) else {
            return Ok(None);
        };
        let Some(track) = sheet
            .tracks
            .iter()
            .find(|t| t.number == 1)
            .or(sheet.tracks.first())
        else {
            return Ok(None);
        };
        let Some(name) = sheet.files.get(track.file) else {
            return Ok(None);
        };
        let rel = std::path::PathBuf::from(name.replace('\\', "/"));
        let plain = !name.is_empty()
            && rel
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)));
        if !plain {
            return Ok(None);
        }
        Ok(Some(cue.parent().unwrap_or(Path::new("")).join(rel)))
    }

    fn sector(src: &mut dyn SectorSource, lba: u32) -> io::Result<Option<[u8; USER_BYTES]>> {
        let mut out = [0u8; USER_BYTES];
        Ok(src.read_user(lba, &mut out)?.then_some(out))
    }

    /// Sega CD / Saturn: the first 512 bytes of sector 0, with the marker.
    fn sega(src: &mut dyn SectorSource) -> io::Result<RaHash> {
        let Some(s) = sector(src, 0)? else {
            return Ok(RaHash::Unsupported);
        };
        let head = &s[..512];
        if !head.starts_with(b"SEGADISCSYSTEM  ") && !head.starts_with(b"SEGA SEGASATURN ") {
            return Ok(RaHash::Unsupported);
        }
        Ok(RaHash::Hashed(md5_of(head)))
    }

    /// The directory walk of `rc_cd_find_file_sector`: from the PVD's root
    /// record, folder by folder (`\` separated), names compared without
    /// case, a file name matching up to its `;` version. `(sector, size)`.
    pub(super) fn find_file(
        src: &mut dyn SectorSource,
        path: &str,
    ) -> io::Result<Option<(u32, u32)>> {
        let Some(pvd) = sector(src, 16)? else {
            return Ok(None);
        };
        if &pvd[..6] != b"\x01CD001" {
            return Ok(None);
        }
        let block = u32::from(u16::from_le_bytes([pvd[128], pvd[129]])).max(1);
        let mut dir_sector = u32::from_le_bytes([pvd[158], pvd[159], pvd[160], 0]);
        let mut dir_size = u32::from_le_bytes([pvd[166], pvd[167], pvd[168], pvd[169]]);
        let path = path.strip_prefix('\\').unwrap_or(path);
        let parts: Vec<&str> = path.split('\\').collect();
        if parts.len() > MAX_DEPTH + 1 || parts.iter().any(|p| p.is_empty()) {
            return Ok(None);
        }
        for (i, part) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            let found = scan_dir(src, dir_sector, dir_size, block, part.as_bytes(), last)?;
            match found {
                Some((sec, size)) if last => return Ok(Some((sec, size))),
                // A folder's own size is not used by rcheevos when walking
                // into it (it reads one sector, or more while the size says
                // so): keep that.
                Some((sec, _)) => {
                    dir_sector = sec;
                    dir_size = 0;
                }
                None => return Ok(None),
            }
        }
        Ok(None)
    }

    /// One folder's records: `(sector, size)` of the entry named `name`.
    fn scan_dir(
        src: &mut dyn SectorSource,
        first: u32,
        size: u32,
        block: u32,
        name: &[u8],
        is_file: bool,
    ) -> io::Result<Option<(u32, u32)>> {
        let mut remaining = size;
        let mut lba = first;
        for _ in 0..MAX_DIR_SECTORS {
            let Some(buf) = sector(src, lba)? else {
                return Ok(None);
            };
            let mut at = 0usize;
            loop {
                if at >= USER_BYTES - 34 || buf[at] == 0 {
                    break;
                }
                let len = buf[at] as usize;
                let name_len = buf[at + 32] as usize;
                let rec_start = at;
                at += len;
                if at > USER_BYTES {
                    continue;
                }
                let fname = buf.get(rec_start + 33..).unwrap_or(&[]);
                let matches = if is_file {
                    (name_len == name.len() || fname.get(name.len()) == Some(&b';'))
                        && fname.len() >= name.len()
                        && fname[..name.len()].eq_ignore_ascii_case(name)
                } else {
                    name_len == name.len()
                        && fname.len() >= name.len()
                        && fname[..name.len()].eq_ignore_ascii_case(name)
                };
                if matches {
                    let e = &buf[rec_start..];
                    let sec = u32::from_le_bytes([e[2], e[3], e[4], 0]);
                    let sz = u32::from_le_bytes([e[10], e[11], e[12], e[13]]);
                    return Ok(Some((sec, sz)));
                }
            }
            if remaining > block {
                remaining -= block;
                lba = lba.saturating_add(1);
            } else {
                return Ok(None);
            }
        }
        Ok(None)
    }

    /// The boot file named by `key` in `SYSTEM.CNF` (`rc_hash_find_playstation_executable`).
    fn boot_name(
        src: &mut dyn SectorSource,
        key: &str,
        prefix: &str,
    ) -> io::Result<Option<String>> {
        let Some((sec, _)) = find_file(src, "SYSTEM.CNF")? else {
            return Ok(None);
        };
        let Some(buf) = sector(src, sec)? else {
            return Ok(None);
        };
        // rcheevos reads 2 047 bytes and stops at the first NUL.
        let text = &buf[..USER_BYTES - 1];
        let text = &text[..text.iter().position(|b| *b == 0).unwrap_or(text.len())];
        for line in text.split(|b| *b == b'\n') {
            let Some(rest) = line.strip_prefix(key.as_bytes()) else {
                continue;
            };
            let rest = trim_start(rest);
            let Some(rest) = rest.strip_prefix(b"=") else {
                continue;
            };
            let mut rest = trim_start(rest);
            if let Some(r) = rest.strip_prefix(prefix.as_bytes()) {
                rest = r;
            }
            while let Some(r) = rest.strip_prefix(b"\\") {
                rest = r;
            }
            let end = rest
                .iter()
                .position(|b| b.is_ascii_whitespace() || *b == b';')
                .unwrap_or(rest.len());
            let name = &rest[..end.min(EXE_NAME_MAX)];
            // Boot names are ASCII; anything else is no boot file.
            return Ok(std::str::from_utf8(name).ok().map(str::to_string));
        }
        Ok(None)
    }

    fn trim_start(b: &[u8]) -> &[u8] {
        let n = b.iter().take_while(|c| c.is_ascii_whitespace()).count();
        &b[n..]
    }

    /// PlayStation (`psx`) and PlayStation 2: MD5 of the boot name bytes,
    /// then the boot file (≤ 64 MiB). PlayStation takes the size from a
    /// `PS-X EXE` header and falls back to `PSX.EXE`.
    fn playstation(
        src: &mut dyn SectorSource,
        key: &str,
        prefix: &str,
        psx: bool,
    ) -> io::Result<RaHash> {
        let mut name = boot_name(src, key, prefix)?;
        let mut found = match &name {
            Some(n) if !n.is_empty() => find_file(src, n)?,
            _ => None,
        };
        if found.is_none() && psx {
            found = find_file(src, "PSX.EXE")?;
            if found.is_some() {
                name = Some("PSX.EXE".into());
            }
        }
        let (Some(name), Some((sec, mut size))) = (name, found) else {
            return Ok(RaHash::Unsupported);
        };
        if sec == 0 {
            return Ok(RaHash::Unsupported);
        }
        let Some(first) = sector(src, sec)? else {
            return Ok(RaHash::Unsupported);
        };
        if psx && first.starts_with(b"PS-X EX") {
            size =
                u32::from_le_bytes([first[28], first[29], first[30], first[31]]).wrapping_add(2048);
        }
        let mut md5 = Md5::new();
        md5.update(name.as_bytes());
        let mut left = u64::from(size).min(RA_MAX_BUFFER);
        let mut lba = sec;
        let mut buf = first;
        loop {
            let take = left.min(USER_BYTES as u64) as usize;
            md5.update(&buf[..take]);
            left -= take as u64;
            if left == 0 {
                break;
            }
            lba = lba.saturating_add(1);
            match sector(src, lba)? {
                Some(next) => buf = next,
                None => break,
            }
        }
        Ok(RaHash::Hashed(hex(&md5.finalize())))
    }
}
