//! Console header readers of the modern systems (spec 2026-10-26 batch 2,
//! §8): GameCube, Wii, Wii U, 3DS, Switch, PS3, PS Vita, Xbox, Xbox 360.
//!
//! Every reader is a pure function over a [`Budgeted`] source and reads
//! **only plaintext metadata** within the D24 caps: at most
//! [`MAX_READ`] bytes read, [`MAX_DECODED`] bytes decompressed and
//! [`MAX_SEEKS`] seeks per item. No reader takes a key, derives one or
//! decrypts anything (D4): key and licence files are recognised by name
//! with [`is_key_material`] and never opened.
//!
//! A reader's answer is a [`ConsoleId`]: the system, the serial in the
//! DAT's form (`disc::serial::normalise_console_serial`), the title id,
//! the kind (base, update, DLC, demo), and where an embedded icon is
//! ([`ArtLocator`], never the bytes).

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::identify::names::Region;
use crate::identify::sniff::{NotARom, ReadAt};

pub mod ctr;
pub mod ctr_region;
mod listing;
pub mod loose;
pub mod nintendo_disc;
pub mod nx;
pub mod orbis;
pub mod psf;
pub mod sony;
#[cfg(any(test, feature = "test-util"))]
pub mod testing;
pub mod wad;
pub mod whole;
pub mod wiiu;
pub mod xbox;
pub mod xpr;
pub mod zarchive;

pub use crate::game_folder::FixedFolder;
pub use ctr_region::{Certainty, RegionVerdict};
pub(crate) use listing::MAX_CHILD_ENTRIES;
pub use listing::{identify_dir_on_disk, on_disk, DirListing, DiskFs, EntryMeta, ListingFs};

/// Most bytes read from one item (D24).
pub const MAX_READ: u64 = 4 << 20;
/// Most bytes decompressed (zlib, zstd) for one item (D24).
pub const MAX_DECODED: u64 = 1 << 20;
/// Most seeks (reads that do not continue the previous one) per item.
pub const MAX_SEEKS: u32 = 16;
/// Largest metadata file read whole (`PARAM.SFO`, `meta.xml`, `cnmt.xml`).
pub const MAX_META_FILE: u64 = 64 << 10;

/// What a title is, from its title id or content type (spec §8.0, D11).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TitleKind {
    Base,
    Update,
    Dlc,
    Demo,
    /// Made outside the console maker's programme (NRO, `.3dsx`, a loose
    /// `.rpx`, a Vita homebrew SELF; spec D12).
    Homebrew,
    /// The console's own title (a system update, firmware module or
    /// system application; game folders plan P-1): never a game.
    System,
    #[default]
    Unknown,
}

/// A piece of a game that cannot play alone (spec D12, D13): left where
/// it is with `LeftReason::GamePart`, never moved on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PartKind {
    /// An executable of an unpacked game (`main`, `.nso`, `eboot.bin`).
    ExeFs,
    /// One content archive of a Switch title (`<32 hex>.nca`/`.ncz`).
    Nca,
    /// A shared library (`.rpl`).
    Library,
    /// Title metadata (`.tmd`).
    TitleMeta,
    /// A loadable module (`.xex` DLL, PSP `.prx`).
    Module,
    /// A content-manager backup (`.psvimg`).
    Backup,
}

/// Where the shown title came from, for the «why» line (spec D7, plan
/// P-4); [`IdSource`] says where the id came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TitleSource {
    /// A plaintext header or metadata file (`cnmt.xml`, NRO NACP).
    Header,
    /// The optional `blawar/titledb` catalogue.
    Titledb,
    /// The optional `api.nlib.cc` fallback.
    Nlib,
    /// The file's own name.
    FileName,
}

/// The encoding of an embedded icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArtFormat {
    Png,
    Tga,
    /// A 3DS SMDH block (48×48 RGB565 tiles).
    Smdh,
    /// A Switch NRO's asset-section icon.
    Jpeg,
    /// An original Xbox texture container (`$$XTIMAGE` of an XBE).
    Xpr,
}

/// Where an embedded icon is; never the bytes (spec D17).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ArtLocator {
    /// A byte range of the file itself (STFS thumbnail, CIA meta SMDH).
    Range {
        offset: u64,
        len: u64,
        format: ArtFormat,
    },
    /// A zip entry (VPK `sce_sys/icon0.png`).
    ZipEntry { name: String, format: ArtFormat },
    /// A file inside a folder game, relative to its listing's file
    /// system root (the folder itself on disk, D20).
    File { rel: PathBuf, format: ArtFormat },
    /// A byte range of a file inside a folder game (the thumbnail of a
    /// GOD package, the image of a `default.xbe`).
    Inside {
        rel: PathBuf,
        offset: u64,
        len: u64,
        format: ArtFormat,
    },
}

/// Where a title id came from, for the «why» line (spec §10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IdSource {
    ParamSfo,
    MetaXml,
    AppXml,
    DefaultXbe,
    DefaultXex,
    CnmtXml,
    TicketName,
    FileName,
    Header,
    /// PS5 `sce_sys/param.json` (systems batch 3 §8.2).
    ParamJson,
    /// Xbox GDK `MicrosoftGame.config` (systems batch 3 §8.3).
    MicrosoftGameConfig,
    /// Xbox ERA `AppxManifest.xml` (systems batch 3 §8.3).
    AppxManifest,
    /// A Switch NCA id looked up in the catalogue's `ncas.json` (spec D6).
    NcaCatalog,
    /// A title metadata file (`.tmd`, spec D14).
    Tmd,
    /// A Switch `main.npdm`.
    Npdm,
    /// A loose `.xbe` certificate.
    Xbe,
    /// A loose `.xex` execution info.
    Xex,
    /// A PS3/Vita SELF header (`SCE\0`); the spec's `Self_` (plan P-4).
    SelfHeader,
    /// A PSP `EBOOT.PBP`'s `PARAM.SFO`.
    Pbp,
}

/// A title id and where it came from, as a plan row shows it (spec §10:
/// «Title ID … en PARAM.SFO», «… en el nombre del ticket», «… tomado del
/// nombre del archivo»).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleIdRef {
    pub id: String,
    pub source: IdSource,
}

impl TitleIdRef {
    /// The title id of `c` with its source, when the reader recorded both.
    pub fn of(c: &ConsoleId) -> Option<TitleIdRef> {
        Some(TitleIdRef {
            id: c.title_id.clone()?,
            source: c.id_source?,
        })
    }
}

/// What a console header reader found (spec §8.0).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConsoleId {
    /// System id (`gamecube`, `3ds`, …).
    pub system: String,
    /// 0.95 magic plus a structure that checked out, 0.90 magic only.
    pub confidence: f32,
    /// The serial in the DAT's form (D22).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    /// 16 hex (Nintendo), 8 hex (Xbox 360), `AAAA00000` (Sony).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_id: Option<String>,
    /// Plaintext title, cleaned ([`clean_title`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default)]
    pub kind: TitleKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_no: Option<u8>,
    /// Content encryption, when the header says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub art: Vec<ArtLocator>,
    /// Wide plaintext images of the game, best first (sources tanda 2
    /// §5.4): never a cover.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub backgrounds: Vec<ArtLocator>,
    /// Images that are only an icon: too small for a cover.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<ArtLocator>,
    /// Where the title id came from, for the «why» line (spec §10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id_source: Option<IdSource>,
    /// PS4/PS5 36-character content id; XVC ContentId GUID (systems
    /// batch 3 §8.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
    /// From the first letter of the content id (systems batch 3 D8), a
    /// base's 3DS/Wii U product code, a GameCube/Wii game id or a PS3/PSP
    /// serial (game folders spec D10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<Region>,
    /// A 3DS base or demo whose product code ends in a letter the verified
    /// table does not know (part C §5, P-1): `region` stays `None` and
    /// Organizar notes it. No other system sets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region_letter: Option<RegionLetterFlag>,
    /// GDK StoreId, ERA Identity Name, XVC ProductId GUID (systems
    /// batch 3 D14, D15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_id: Option<String>,
    /// GDK DLC: its single AllowedProduct (systems batch 3 D15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// Xbox 360 STFS media id (0x354) as `{:08X}`: keeps the title
    /// updates of different disc builds apart (game folders spec D11).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_id: Option<String>,
    /// A piece that cannot play alone (spec D12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<PartKind>,
    /// Where `title` came from (spec D7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_source: Option<TitleSource>,
    /// Lower-case 32-hex NCA ids seen by name (loose, PFS0 table, XCI
    /// secure HFS0; spec D6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nca_ids: Vec<String>,
    /// The `m` of a disc `n/m` (Saturn, Dreamcast, XEX), when the header
    /// says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_count: Option<u8>,
    /// Fixed vocabulary («RVZ disc header», «PFS0 ticket name»…).
    pub detail: String,
}

/// The unknown region letter of a 3DS product code (part C P-1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionLetterFlag {
    pub letter: char,
    /// The product code as read, trimmed and upper-cased.
    pub code: String,
}

impl ConsoleId {
    fn with(system: &str, confidence: f32, detail: &str) -> ConsoleId {
        ConsoleId {
            system: system.to_owned(),
            confidence,
            serial: None,
            title_id: None,
            title: None,
            version: None,
            kind: TitleKind::Unknown,
            disc_no: None,
            encrypted: None,
            art: Vec::new(),
            backgrounds: Vec::new(),
            icons: Vec::new(),
            id_source: None,
            content_id: None,
            region: None,
            region_letter: None,
            product_id: None,
            parent_id: None,
            media_id: None,
            part: None,
            title_source: None,
            nca_ids: Vec::new(),
            disc_count: None,
            detail: detail.to_owned(),
        }
    }

    /// A magic-only verdict (0.90): system known, nothing else read.
    pub fn magic(system: &str, detail: &str) -> ConsoleId {
        Self::with(system, 0.90, detail)
    }

    /// Magic plus a structure that checked out (0.95).
    pub fn proven(system: &str, detail: &str) -> ConsoleId {
        Self::with(system, 0.95, detail)
    }
}

/// Why a [`Budgeted`] read was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadErr {
    /// Past the end of the file (or an offset that overflows).
    Bounds,
    /// Over one of the D24 caps.
    Budget,
    /// The source failed.
    Io,
}

/// What a [`Budgeted`] source has spent so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Used {
    pub read: u64,
    pub decoded: u64,
    pub seeks: u32,
}

/// A `ReadAt` that refuses reads past the file length or the D24 caps.
///
/// A read that does not start where the previous one ended counts one
/// seek; the first read at offset 0 does not. A refused read spends
/// nothing.
pub struct Budgeted<'a> {
    inner: &'a mut dyn ReadAt,
    len: u64,
    used: Used,
    next: u64,
}

impl<'a> Budgeted<'a> {
    pub fn new(inner: &'a mut dyn ReadAt, len: u64) -> Self {
        Budgeted {
            inner,
            len,
            used: Used::default(),
            next: 0,
        }
    }

    /// The declared length of the file.
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn used(&self) -> Used {
        self.used
    }

    /// Exactly `n` bytes at `offset`, or an error (never a short read).
    pub fn read(&mut self, offset: u64, n: usize) -> Result<Vec<u8>, ReadErr> {
        let want = u64::try_from(n).map_err(|_| ReadErr::Bounds)?;
        let end = offset.checked_add(want).ok_or(ReadErr::Bounds)?;
        if end > self.len {
            return Err(ReadErr::Bounds);
        }
        let read = self
            .used
            .read
            .checked_add(want)
            .filter(|&r| r <= MAX_READ)
            .ok_or(ReadErr::Budget)?;
        let seeks = if offset == self.next {
            self.used.seeks
        } else {
            self.used.seeks + 1
        };
        if seeks > MAX_SEEKS {
            return Err(ReadErr::Budget);
        }
        let mut buf = vec![0u8; n];
        let mut got = 0usize;
        while got < n {
            // `got` ≤ `n`, which fits in u64 (checked above).
            let at = offset + got as u64;
            match self.inner.read_at(at, &mut buf[got..]) {
                Ok(0) => return Err(ReadErr::Bounds),
                Ok(k) => got += k,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return Err(ReadErr::Io),
            }
        }
        self.used.read = read;
        self.used.seeks = seeks;
        self.next = end;
        Ok(buf)
    }

    /// Charges `n` decoded bytes (zlib, zstd) against `MAX_DECODED`.
    pub fn decoded(&mut self, n: u64) -> Result<(), ReadErr> {
        let total = self
            .used
            .decoded
            .checked_add(n)
            .filter(|&d| d <= MAX_DECODED)
            .ok_or(ReadErr::Budget)?;
        self.used.decoded = total;
        Ok(())
    }
}

impl ReadAt for Budgeted<'_> {
    /// Up to `buf.len()` bytes, fewer at the end of the file; a read over
    /// a cap is an error.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.len.saturating_sub(offset);
        let n = usize::try_from(left).map_or(buf.len(), |l| l.min(buf.len()));
        if n == 0 {
            return Ok(0);
        }
        let bytes = self
            .read(offset, n)
            .map_err(|e| io::Error::other(format!("budgeted read refused: {e:?}")))?;
        buf[..n].copy_from_slice(&bytes);
        Ok(n)
    }
}

/// Exact file names (lower-case) of key and licence files. Every one is a
/// global key file (game folders spec D17): it never belongs to one game,
/// so [`licence_matches`] never matches it and it always stays.
const KEY_NAMES: &[&str] = &[
    "prod.keys",
    "title.keys",
    "dev.keys",
    "aes_keys.txt",
    "seeddb.bin",
    "act.dat",
    "work.bin",
    "keys.txt",
    "zrif.txt",
    "otp.bin",
    "ticket.db",
    "eeprom.bin",
    // The Xbox 360 console's key vault (extras spec D12 deny list).
    "kv.bin",
];

/// Extensions (lower-case) of licence and ticket files.
const KEY_EXTS: &[&str] = &["rap", "rif", "dkey", "zrif", "tik", "cetk", "cik", "edat"];

/// Key or licence files: never opened, hashed or uploaded (systems batch 2
/// D4), recognised by name or extension only (game folders spec D17).
///
/// `keys.txt` is listed since the owner's brief for game folders names it:
/// a readme with that name is left in place with the key-material reason,
/// which only makes Coverly stricter (it is never opened).
pub fn is_key_material(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if KEY_NAMES.contains(&lower.as_str()) {
        return true;
    }
    match lower.rsplit_once('.') {
        Some((stem, ext)) => !stem.is_empty() && KEY_EXTS.contains(&ext),
        None => false,
    }
}

/// Endings that make a file a copy or a draft of another one.
const COPY_EXTS: &[&str] = &["txt", "bak", "old", "orig", "tmp"];

/// Whether a file never goes to or comes from a device (devices spec V11):
/// what [`is_key_material`] knows, and the copies of it that a person or a
/// system leaves behind under another name (`x.rap.bak`, `x (1).rap`,
/// `x - copy.rap`, `._x.rap`). By name only.
pub fn never_travels(name: &str) -> bool {
    let lower = name.to_lowercase();
    let mut name = lower.trim_start_matches("._").trim_end_matches('~');
    loop {
        if is_key_material(name) {
            return true;
        }
        let Some((stem, ext)) = name.rsplit_once('.') else {
            return false;
        };
        let original = without_copy_mark(stem);
        if original != stem && is_key_material(&format!("{original}.{ext}")) {
            return true;
        }
        if !COPY_EXTS.contains(&ext) {
            return false;
        }
        name = original;
    }
}

/// `stem` (lower case) without what a copy adds: ` (2)`, ` - copy`,
/// ` copy 2`, ` - copia`.
fn without_copy_mark(stem: &str) -> &str {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let word = |s: &'_ str| -> Option<usize> {
        [" - copy", " copy", " - copia", " copia"]
            .iter()
            .find_map(|m| s.strip_suffix(m).map(str::len))
    };
    let mut rest = stem.trim_end();
    loop {
        let numbered = rest
            .strip_suffix(')')
            .and_then(|s| s.rsplit_once(" ("))
            .filter(|(_, n)| digits(n))
            .map(|(s, _)| s.len());
        let counted = || {
            let (s, n) = rest.rsplit_once(' ')?;
            digits(n).then(|| word(s))?
        };
        match numbered.or_else(|| word(rest)).or_else(counted) {
            Some(len) if len > 0 => rest = &rest[..len],
            _ => return rest,
        }
    }
}

/// Keys an item offers for licence matching (game folders spec D17): its
/// content id, its title id and its file stem.
#[derive(Clone, Copy, Debug, Default)]
pub struct LicenceKeys<'a> {
    /// A PS3/PSP/Vita content id (`UP9000-BLUS30001_00-…`).
    pub content_id: Option<&'a str>,
    /// The item's title id (`BLUS30001`, `0100ABCD12340000`).
    pub title_id: Option<&'a str>,
    /// The item's own file stem (`Game` for `Game.pkg`).
    pub stem: &'a str,
}

/// Whether the licence file `name` belongs to the item `item`: its stem
/// equals, ignoring ASCII case, the item's content id, its title id, its
/// own stem, or (a 32-hex-character Switch rights id) the title id in its
/// first 16 characters. Only per-title licences (by extension) can match;
/// global key files never do. Works on the name alone, never on the file
/// system, so the licence is never opened.
pub fn licence_matches(name: &str, item: &LicenceKeys) -> bool {
    if !is_key_material(name) || KEY_NAMES.contains(&name.to_ascii_lowercase().as_str()) {
        return false;
    }
    let Some((stem, _)) = name.rsplit_once('.') else {
        return false;
    };
    if stem.is_empty() {
        return false;
    }
    let same =
        |want: Option<&str>| want.is_some_and(|w| !w.is_empty() && stem.eq_ignore_ascii_case(w));
    if same(item.content_id) || same(item.title_id) || same(Some(item.stem)) {
        return true;
    }
    stem.len() == 32
        && stem.bytes().all(|b| b.is_ascii_hexdigit())
        && item
            .title_id
            .is_some_and(|t| t.len() == 16 && stem[..16].eq_ignore_ascii_case(t))
}

/// Opens a ROM candidate for reading. Key material is refused by name
/// before the open (D4) with `PermissionDenied`. The walk and the scan
/// already leave it out, but a `.cue`, `.gdi` or `.m3u` is user data and
/// may name one as its track, so a refusal is an ordinary error, never a
/// panic. Under `test-util`, every path is recorded while an open log
/// runs ([`start_open_log`]).
pub fn open_rom(path: &Path) -> io::Result<File> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    if is_key_material(&name) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "key material is never opened",
        ));
    }
    #[cfg(feature = "test-util")]
    open_log::record(path);
    File::open(path)
}

/// Every path [`open_rom`] opened, across threads (rayon workers too).
#[cfg(feature = "test-util")]
mod open_log {
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, PoisonError};

    pub(super) static LOG: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);

    pub(super) fn record(path: &Path) {
        if let Some(log) = LOG.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            log.push(path.to_path_buf());
        }
    }
}

/// Records `path` in the open log as a file Coverly opens outside
/// [`open_rom`] (an extra copied in), so tests see every read.
#[cfg(feature = "test-util")]
pub(crate) fn record_open(path: &Path) {
    open_log::record(path);
}

/// Starts (or restarts, empty) the process-wide log of [`open_rom`].
#[cfg(feature = "test-util")]
pub fn start_open_log() {
    *open_log::LOG
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Vec::new());
}

/// Stops the log and returns every path opened since [`start_open_log`].
#[cfg(feature = "test-util")]
pub fn take_open_log() -> Vec<PathBuf> {
    open_log::LOG
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
        .unwrap_or_default()
}

/// Every file reader of the batch, in a fixed order; `None` = not a
/// console format this batch knows. `name` is the file name (Switch
/// title-id tokens, spec D10); `""` when unknown.
///
/// The readers join this list, in this order, as their systems land:
/// `nx`, `nintendo_disc`, `wad`, `ctr`, `wiiu`, `sony`, `loose`
/// (adjustments D12), `orbis`, `xbox`. Each is
/// called only when its magic or extension can apply.
///
/// `nx` goes first and reads only 0x10 bytes before it knows: the other
/// readers' first reads (0x100 and 0x200 bytes) would reach into the
/// first entry of a small NSP (a ticket, an NCA) and into an XCI's
/// encrypted gamecard info at 0x190, which are never read (D4).
pub fn identify(src: &mut Budgeted, ext: &str, name: &str) -> Option<ConsoleId> {
    identify_all(src, ext, name).into_iter().next()
}

/// Every verdict [`identify`] weighs: one, except for an XVC/XVD header,
/// which cannot tell Xbox One from Xbox Series and gives one verdict per
/// system (systems batch 3 D19; the sniff turns each into a header hit
/// of equal weight, so the file goes to review). Empty when nothing
/// applies.
///
/// An `.xvc`, `.xvd` or `.msixvc`, and a GUID-named extensionless file
/// (an Xbox package as the console stores it), is read by the XVD reader
/// only, from its magic window on: nothing below 0x200 (the signature)
/// and nothing past the header is read (D19, D24, §8.3).
pub fn identify_all(src: &mut Budgeted, ext: &str, name: &str) -> Vec<ConsoleId> {
    if xbox::is_xvd_candidate(ext, name) {
        return xbox::xvd(src).unwrap_or_default();
    }
    match identify_one(src, ext, name) {
        Some(id) => vec![id],
        None => xbox::xvd(src).unwrap_or_default(),
    }
}

fn identify_one(src: &mut Budgeted, ext: &str, name: &str) -> Option<ConsoleId> {
    // A Vita backup is told by its name and never read (adjustments §8.2).
    if let Some(id) = loose::by_name(ext) {
        return Some(id);
    }
    if let Some(id) = nx::identify(src, ext, name) {
        return Some(id);
    }
    // The disc magics are specific enough for any extension, and so are
    // the 8-byte WAD header and the 3DS magics (`NCSD`/`NCCH` at 0x100,
    // `3DSX`, `Z3DS`); the CIA header only counts under `.cia`.
    nintendo_disc::identify(src)
        .or_else(|| wad::identify(src))
        .or_else(|| ctr::identify(src, ext))
        .or_else(|| wiiu::identify(src, ext))
        .or_else(|| sony::identify(src, ext))
        .or_else(|| loose::identify(src, ext, name))
        .or_else(|| orbis::identify(src, ext, name))
        .or_else(|| xbox::identify(src, ext))
}

/// A folder probe (spec D12, adjustments D20): looks only at `names`,
/// and through the listing's [`ListingFs`] may look at named sub-paths,
/// list one named child (at most 256 entries) and read one probe file
/// (at most [`MAX_META_FILE`]) through [`Budgeted`].
pub type DirProbe = fn(&DirListing) -> Option<FolderMatch>;

/// Why a probe that recognised a folder leaves it in place (systems
/// batch 3 plan P-2): the walk turns it into one left item, not descended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderLeave {
    /// The folder is not a console game (a GDK `PC` build, a console
    /// system folder).
    NotARom(NotARom),
    /// The probe file exists but cannot be read (Windows ACLs).
    Unreadable,
}

/// What a folder probe proved: the game and its probe file.
#[derive(Clone, Debug, PartialEq)]
pub struct FolderMatch {
    pub id: ConsoleId,
    /// The probe file, relative to the folder.
    pub probe: PathBuf,
    /// Set when the folder is recognised but stays where it is.
    pub leave: Option<FolderLeave>,
}

/// Two probes matched one folder and named different systems: it is not
/// a real game, so it goes to review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirConflict {
    /// Every system named, in probe order, each once.
    pub systems: Vec<String>,
}

/// A probe that may name several systems for one folder (the `sce_sys`
/// probe sees a PSF contradiction itself, systems batch 3 D5): each
/// match counts as if a separate probe had made it.
pub type DirProbeMany = fn(&DirListing) -> Vec<FolderMatch>;

/// One entry of the probe list.
#[derive(Clone, Copy)]
enum ProbeFn {
    One(DirProbe),
    Many(DirProbeMany),
}

/// The built-in folder probes, in the fixed order of spec D12 and
/// systems batch 3 §5.1: PS3 JB, PS3 HDD, the `sce_sys` app probe (PS4,
/// PS5 and PS Vita, one listing of `sce_sys`; it replaces the Vita
/// probe), Wii U loadiine then NUS, then Xbox (`default.xbe`), Xbox 360
/// (`default.xex`, GOD/XBLA), Xbox One and Series (GDK
/// `MicrosoftGame.config`, ERA `AppxManifest.xml`), then split Switch
/// files, then a Wii Homebrew Channel `apps/<name>/boot.dol` (adjustments
/// D13).
const DIR_PROBES: &[ProbeFn] = &[
    ProbeFn::One(sony::probe_ps3_jb),
    ProbeFn::One(sony::probe_ps3_hdd),
    ProbeFn::Many(sony::sce_matches),
    ProbeFn::One(wiiu::probe_loadiine),
    ProbeFn::One(wiiu::probe_nus),
    ProbeFn::One(xbox::probe_xbe),
    ProbeFn::One(xbox::probe_xex),
    ProbeFn::One(xbox::probe_god),
    ProbeFn::Many(xbox::probe_gdk),
    ProbeFn::One(xbox::probe_era),
    ProbeFn::One(nx::probe_split),
    ProbeFn::One(loose::probe_apps),
];

#[cfg(any(test, feature = "test-util"))]
thread_local! {
    static EXTRA_PROBES: std::cell::RefCell<Vec<DirProbe>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Test hook (plan P-7): `Some(p)` makes `p` the only extra probe on the
/// calling thread, after the built-in ones; `None` clears the extras.
#[doc(hidden)]
#[cfg(any(test, feature = "test-util"))]
pub fn set_extra_probe(p: Option<DirProbe>) {
    EXTRA_PROBES.with(|c| *c.borrow_mut() = p.into_iter().collect());
}

/// Test hook: adds one more extra probe on the calling thread.
#[doc(hidden)]
#[cfg(any(test, feature = "test-util"))]
pub fn add_extra_probe(p: DirProbe) {
    EXTRA_PROBES.with(|c| c.borrow_mut().push(p));
}

fn probes() -> Vec<ProbeFn> {
    #[allow(unused_mut)]
    let mut all: Vec<ProbeFn> = DIR_PROBES.to_vec();
    #[cfg(any(test, feature = "test-util"))]
    EXTRA_PROBES.with(|c| all.extend(c.borrow().iter().copied().map(ProbeFn::One)));
    all
}

/// Whether `listing` is a folder game (spec D12): the probes run in
/// their fixed order and the first match wins; a later match naming
/// another system makes it a [`DirConflict`] (review).
pub fn identify_dir(listing: &DirListing) -> Result<Option<FolderMatch>, DirConflict> {
    let mut first: Option<FolderMatch> = None;
    let mut systems: Vec<String> = Vec::new();
    for probe in probes() {
        let found = match probe {
            ProbeFn::One(p) => p(listing).into_iter().collect(),
            ProbeFn::Many(p) => p(listing),
        };
        for found in found {
            if !systems.contains(&found.id.system) {
                systems.push(found.id.system.clone());
            }
            first.get_or_insert(found);
        }
    }
    if systems.len() > 1 {
        return Err(DirConflict { systems });
    }
    Ok(first)
}

/// The high 32 bits of a title id.
fn high(title_id: u64) -> u32 {
    (title_id >> 32) as u32
}

/// Whether `title_id` is the console's own title, never a game (game
/// folders spec D14 a, b, d; plan P-1). Plaintext ids only:
/// - 3DS: platform `0004` with the System category bit (`high & 0x10`;
///   3dbrew «Titles»: `00040010` applets and system applications,
///   `0004001B` system data archives, `00040030` applets, `0004009B` and
///   `000400DB` system data, `00040130` system modules, `00040138`
///   firmware);
/// - Switch: every id below the first application,
///   `0100000000010000` (switchbrew «Title list»: system modules, system
///   data, applets, system updates);
/// - Wii: `00000001` essential titles (IOS, boot2, System Menu),
///   `00010002` system channels and `00010008` hidden channels
///   (wiibrew «Title database»). `00010000` is disc data, not system.
pub fn is_console_system_title(system: &str, title_id: u64) -> bool {
    let high = high(title_id);
    match system {
        "3ds" => high >> 16 == 0x0004 && high & 0x10 != 0,
        "switch" => title_id < 0x0100_0000_0001_0000,
        "wii" => matches!(high, 0x0000_0001 | 0x0001_0002 | 0x0001_0008),
        _ => false,
    }
}

/// 3DS title kind by the high word (3dbrew «Titles»: platform 4, content
/// category `0x0` normal, `0x2` demo, `0xE` patch, `0x8C` add-on content;
/// the System category bit first, [`is_console_system_title`]).
pub fn kind_3ds(title_id: u64) -> TitleKind {
    if is_console_system_title("3ds", title_id) {
        return TitleKind::System;
    }
    match high(title_id) {
        0x0004_0000 => TitleKind::Base,
        0x0004_000E => TitleKind::Update,
        0x0004_008C => TitleKind::Dlc,
        0x0004_0002 => TitleKind::Demo,
        _ => TitleKind::Unknown,
    }
}

/// Wii U title kind by the high word (wiiubrew «Title database»:
/// `00050000` games, `0005000E` updates, `0005000C` DLC, `00050002`
/// demos).
pub fn kind_wiiu(title_id: u64) -> TitleKind {
    match high(title_id) {
        0x0005_0000 => TitleKind::Base,
        0x0005_000E => TitleKind::Update,
        0x0005_000C => TitleKind::Dlc,
        0x0005_0002 => TitleKind::Demo,
        _ => TitleKind::Unknown,
    }
}

/// Wii title kind by the high word: system titles first
/// ([`is_console_system_title`]), `00010001` downloaded channels
/// (WiiWare, Virtual Console), `00010005` DLC. `00010004` game channels
/// (a disc's channel) stay unknown and are placed as today (spec D14 d).
pub fn kind_wii(title_id: u64) -> TitleKind {
    if is_console_system_title("wii", title_id) {
        return TitleKind::System;
    }
    match high(title_id) {
        0x0001_0001 => TitleKind::Base,
        0x0001_0005 => TitleKind::Dlc,
        _ => TitleKind::Unknown,
    }
}

/// Switch title kind by the low bits: an application ends in `000` with
/// bit 12 clear, its patch is the application id + `0x800`, its delta
/// fragment the application id + `0xC00`, and its add-on content is
/// `(id & !0xFFF) + 0x1000 + index`; a DataPatch (an add-on's patch,
/// `0x1801..=0x1FD0`) has bit 12 set too and is DLC of the same base
/// (nxdumptool `TITLE_PATCH_ID_OFFSET`, `TITLE_ADDONCONTENT_ID_OFFSET`;
/// game folders spec D14 b). Ids below the first application are the
/// console's own ([`is_console_system_title`]).
pub fn kind_switch(title_id: u64) -> TitleKind {
    if is_console_system_title("switch", title_id) {
        return TitleKind::System;
    }
    match title_id & 0x1FFF {
        0 => TitleKind::Base,
        0x800 | 0xC00 => TitleKind::Update,
        x if x & 0x1000 != 0 => TitleKind::Dlc,
        _ => TitleKind::Unknown,
    }
}

/// `0100000000010800` → base `0100000000010000` (updates and DLC).
pub fn switch_base(title_id: u64) -> u64 {
    title_id & !0x1FFF
}

/// The title id of the base game `id` belongs to (spec D11), for
/// grouping updates and DLC with their base: Switch `id & !0x1FFF`, 3DS
/// and Wii U the base high word with the same low 32 bits, Sony (PS3,
/// Vita, PS4, PS5: systems batch 3 D15) and Xbox 360 the title id
/// itself; Wii the 4-character game code ([`wii_game_code`]); Xbox One
/// and Series GDK folders (systems batch 3 D15) the
/// `StoreId` of a base and the one `AllowedProduct` of a DLC (ERA and
/// XVC identities give no key). `None` for other systems or without a
/// title id.
pub fn base_title_id(id: &ConsoleId) -> Option<String> {
    if matches!(id.system.as_str(), "xboxone" | "xboxseries") {
        if id.id_source != Some(IdSource::MicrosoftGameConfig) {
            return None;
        }
        let key = match id.kind {
            TitleKind::Base => id.product_id.as_deref(),
            TitleKind::Dlc => id.parent_id.as_deref(),
            _ => None,
        };
        return key.map(str::to_ascii_uppercase);
    }
    let tid = id.title_id.as_deref()?.trim();
    let hex = || {
        (tid.len() == 16)
            .then(|| u64::from_str_radix(tid, 16).ok())
            .flatten()
    };
    match id.system.as_str() {
        "switch" => Some(format!("{:016X}", switch_base(hex()?))),
        "3ds" => Some(format!("00040000{:08X}", hex()? as u32)),
        "wiiu" => Some(format!("00050000{:08X}", hex()? as u32)),
        "wii" => wii_game_code(tid),
        // PSP: the `DISC_ID` an update's SFO shares with its game (game
        // folders spec D14 g).
        "ps3" | "psvita" | "psp" | "xbox360" | "ps4" | "ps5" if !tid.is_empty() => {
            Some(tid.to_ascii_uppercase())
        }
        _ => None,
    }
}

/// [`base_title_id`] of a title known only by its id. Of PS4 and PS5, the
/// id may be the one of its content, which has the one of the title in it.
pub fn base_of_title(system: &str, id: &str) -> Option<String> {
    let of_content = (id.split('-').nth(1)).and_then(|rest| rest.split('_').next());
    let title_id = match system {
        "ps4" | "ps5" => of_content.unwrap_or(id),
        _ => id,
    };
    base_title_id(&ConsoleId {
        title_id: Some(title_id.to_string()),
        ..ConsoleId::with(system, 1.0, "")
    })
}

/// The 4-character game code a Wii title belongs to (game folders spec
/// D14 d): a WAD's low 32 bits as ASCII, a disc's first four ID6
/// characters, upper-cased. A DLC's code is its base's with the first
/// letter lower-cased (wiibrew «Title database»: `00010005-wF4E`), so
/// upper-casing it meets both a `00010001` channel and a disc game.
fn wii_game_code(tid: &str) -> Option<String> {
    let code = match tid.len() {
        16 => {
            let low = u64::from_str_radix(tid, 16).ok()? as u32;
            String::from_utf8(low.to_be_bytes().to_vec()).ok()?
        }
        6 => tid.get(..4)?.to_owned(),
        _ => return None,
    };
    code.bytes()
        .all(|b| b.is_ascii_alphanumeric())
        .then(|| code.to_ascii_uppercase())
}

/// The kind a title links as when updates and DLC are grouped with
/// their base: its own kind, except that a Wii disc (an ID6 title id,
/// no kind in its header) is the base its WAD DLC belongs to (game
/// folders spec D14 d: DJ Hero and Rock Band DLC belong to discs).
pub fn link_kind(id: &ConsoleId) -> TitleKind {
    let disc = id.system == "wii"
        && id.kind == TitleKind::Unknown
        && id.title_id.as_deref().is_some_and(|t| t.trim().len() == 6);
    if disc {
        TitleKind::Base
    } else {
        id.kind
    }
}

/// The region of a PS4/PS5 content id, from its first letter, as the
/// shadPS4 launcher's `GameListUtils::GetRegion(content_id[0])` reads it
/// (systems batch 3 D8).
pub fn region_from_content_id(content_id: &str) -> Option<Region> {
    match content_id.as_bytes().first()? {
        b'U' => Some(Region::Usa),
        b'E' => Some(Region::Europe),
        b'J' => Some(Region::Japan),
        b'H' => Some(Region::Asia),
        b'I' => Some(Region::World),
        // Korea, as PSN store content ids write it (`KP…`; game folders
        // spec D10).
        b'K' => Some(Region::Korea),
        _ => None,
    }
}

/// The region of a Nintendo game code letter (game folders spec D10):
/// the letter after the 3-character game code of a 3DS or Wii U product
/// code and of a GameCube/Wii disc id or WAD game code. Sources:
/// `docs/02-research/updates-dlc-per-system.md` verifies `E`, `J`, `P`,
/// `U`, `C`, `K` on DS game codes (dsibrew) and `E`/`P`/`J` on Wii U
/// (wiiubrew `AMKJ`/`AMKE`/`AMKP`); `W`, `A`, `D`, `F`, `S`, `I`, `H` are
/// the GameTDB region letters spec D10 lists. The 3DS uses the same
/// game-code family, but the research does not verify its letters: medium
/// confidence, base titles only.
fn nintendo_region_letter(letter: u8) -> Option<Region> {
    Some(match letter.to_ascii_uppercase() {
        b'E' => Region::Usa,
        b'P' => Region::Europe,
        b'J' => Region::Japan,
        b'K' => Region::Korea,
        b'W' => Region::Taiwan,
        b'C' => Region::China,
        b'A' => Region::World,
        b'D' => Region::Germany,
        b'F' => Region::France,
        b'S' => Region::Spain,
        b'I' => Region::Italy,
        b'U' => Region::Australia,
        b'H' => Region::Netherlands,
        _ => return None,
    })
}

/// The region of a 3DS (`CTR-P-AXXE`, `KTR-…`) or Wii U (`WUP-P-AXXP`,
/// or its ID4/ID6 `AXXP01`) product code: the last letter of the
/// 4-character game code (game folders spec D10). Read for base titles
/// only: the 3DS product-code letters are community knowledge (medium
/// confidence) and the update/DLC product codes are unverified.
pub fn region_from_product_code(code: &str) -> Option<Region> {
    let code = code.trim();
    let game = match code.as_bytes() {
        [a, b, c, b'-', _, b'-', ..] if [a, b, c].iter().all(|x| x.is_ascii_uppercase()) => {
            &code[6..]
        }
        _ => code,
    };
    region_from_game_id(game)
}

/// The region of a GameCube/Wii disc id (`RMCE01`) or a WAD game code
/// (`WAAE`, a DLC's `wF4P`): its 4th character (game folders spec D10).
/// `None` unless the id is 4 or 6 ASCII letters and digits.
pub fn region_from_game_id(id: &str) -> Option<Region> {
    let b = id.trim().as_bytes();
    if !matches!(b.len(), 4 | 6) || !b.iter().all(u8::is_ascii_alphanumeric) {
        return None;
    }
    nintendo_region_letter(b[3])
}

/// The region of a PS3 or PSP serial, disc or PSN (`BLUS30001`,
/// `NPEB00001`, `ULJM05000`, `UCES-00001`): the third letter of a
/// `[BN][LCP]xx` or `U[LC]xx` prefix (game folders spec D10). Vita
/// `PCSx`, PS4 `CUSA` and every other shape give `None`: the research has
/// no letter rule for them.
pub fn region_from_sony_serial(serial: &str) -> Option<Region> {
    let b = serial.trim().as_bytes();
    let prefix = b.get(..4)?;
    if !prefix.iter().all(u8::is_ascii_alphabetic) {
        return None;
    }
    let p: Vec<u8> = prefix.iter().map(u8::to_ascii_uppercase).collect();
    let shaped = matches!(
        (p[0], p[1]),
        (b'B' | b'N', b'L' | b'C' | b'P') | (b'U', b'L' | b'C')
    );
    if !shaped {
        return None;
    }
    Some(match p[2] {
        b'U' => Region::Usa,
        b'E' => Region::Europe,
        b'J' => Region::Japan,
        b'A' => Region::Asia,
        b'K' => Region::Korea,
        b'H' => Region::HongKong,
        _ => return None,
    })
}

/// Human form of a raw `ConsoleId.version` for names and the UI (game
/// folders spec D11). The raw value stays what is stored and compared
/// (`dedupe::keeper::version_order`); this is display only. Empty,
/// unparsable or unknown-system values give `None`.
///
/// - `3ds`: TMD u16 as `major.minor.micro` from 6/6/4 bits (`1040` →
///   `1.1.0`). Medium confidence: the split is the community convention
///   recorded in `docs/02-research/updates-dlc-per-system.md` (3DS
///   «Version»), since 3dbrew's TMD page gives no bit layout.
/// - `wiiu`, `switch`: the raw decimal (`32`, `131072`, the scene form);
///   no documented split is used.
/// - `ps3`, `psvita`, `ps4`, `psp`, `ps5`: `APP_VER`/`VERSION`/
///   `contentVersion` as written (`01.05`, `01.000.000`).
/// - `xbox360`: the hex u32 as `major.minor.build.qfe` from 4/4/16/8 bits
///   (`20000C00` → `2.0.12.0`).
/// - `xboxone`, `xboxseries`: four dot-separated u16, high to low, in
///   canonical decimal (`01.02.0.0` → `1.2.0.0`).
/// - `gamecube`, `wii` disc: `Rev N` when N > 0, `None` for 0. A Wii WAD
///   carries a TMD version instead: see [`display_version_of`].
pub fn display_version(system: &str, raw: &str) -> Option<String> {
    let raw = raw.trim();
    // Rust's integer parsing takes a leading `+`; header text is untrusted,
    // so only plain digits count.
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let dec = |s: &str| digits(s).then(|| s.parse::<u32>().ok()).flatten();
    let dotted = |max_parts: usize| -> Option<String> {
        let parts: Vec<&str> = raw.split('.').collect();
        (parts.len() <= max_parts
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())))
        .then(|| raw.to_owned())
    };
    match system {
        "3ds" => {
            let v = u16::try_from(dec(raw)?).ok()?;
            Some(format!("{}.{}.{}", v >> 10, (v >> 4) & 0x3F, v & 0xF))
        }
        "wiiu" | "switch" => dec(raw).map(|v| v.to_string()),
        "ps3" | "psvita" | "ps4" | "psp" | "ps5" => dotted(4),
        "xbox360" => {
            if raw.is_empty() || raw.len() > 8 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let v = u32::from_str_radix(raw, 16).ok()?;
            Some(format!(
                "{}.{}.{}.{}",
                v >> 28,
                (v >> 24) & 0xF,
                (v >> 8) & 0xFFFF,
                v & 0xFF
            ))
        }
        "xboxone" | "xboxseries" => {
            let parts: Vec<String> = raw
                .split('.')
                .map(|p| {
                    dec(p)
                        .and_then(|v| u16::try_from(v).ok())
                        .map(|v| v.to_string())
                })
                .collect::<Option<_>>()?;
            (parts.len() == 4).then(|| parts.join("."))
        }
        "gamecube" | "wii" => match u8::try_from(dec(raw)?).ok()? {
            0 => None,
            n => Some(format!("Rev {n}")),
        },
        _ => None,
    }
}

/// [`display_version`] for a read identity. A Wii WAD (a 16-digit TMD
/// title id) shows its TMD version as the raw decimal, like the Wii U
/// TMD, instead of a disc's `Rev N` (game folders spec D11, D14 d).
pub fn display_version_of(id: &ConsoleId) -> Option<String> {
    let raw = id.version.as_deref()?;
    let wad = id.system == "wii" && id.title_id.as_deref().is_some_and(|t| t.len() == 16);
    if wad {
        return display_version("wiiu", raw);
    }
    display_version(&id.system, raw)
}

/// A plaintext title from a header field: NULs and padding trimmed,
/// controls and bidi overrides removed, at most 128 characters; `None`
/// when nothing printable is left. Used by the readers as they land.
pub(crate) fn clean_title(raw: &str) -> Option<String> {
    crate::sources::clean_text(raw.trim_end_matches('\0').trim(), 128)
}

#[cfg(test)]
mod tests {
    use super::testing::{self, RangeLog, SparseAt};
    use super::*;
    use crate::identify::names::Region;
    use crate::identify::sniff::NotARom;

    #[test]
    fn system_kind_serialises_as_system() {
        assert_eq!(
            serde_json::to_string(&TitleKind::System).unwrap(),
            "\"system\""
        );
        assert_eq!(
            serde_json::from_str::<TitleKind>("\"system\"").unwrap(),
            TitleKind::System
        );
    }

    #[test]
    fn is_key_material_list() {
        for name in [
            "prod.keys",
            "TITLE.KEYS",
            "dev.keys",
            "aes_keys.txt",
            "seeddb.bin",
            "act.dat",
            "work.bin",
            "keys.txt",
            "zRIF.txt",
            "ZRIF.TXT",
            "otp.bin",
            "ticket.db",
            "eeprom.bin",
            "x.edat",
            "NPUB30024.rap",
            "x.rif",
            "game.dkey",
            "a.zrif",
            "0100.tik",
            "t.cetk",
        ] {
            assert!(is_key_material(name), "{name}");
        }
        for name in [
            "prod.keys.txt",
            "game.iso",
            "title.tmd",
            "work.bin.bak",
            "ticket",
        ] {
            assert!(!is_key_material(name), "{name}");
        }
    }

    #[test]
    fn copies_of_keys_never_travel() {
        for name in [
            "prod.keys",
            "PROD.KEYS",
            "prod.keys.txt",
            "prod.keys.bak",
            "prod.keys.bak.old",
            "prod (1).keys",
            "prod (1).keys.txt",
            "prod - copia.keys",
            "prod - Copy (2).keys",
            "prod copy.keys",
            "prod copy 2.keys",
            "title.keys~",
            "game.rap",
            "game.rap.old",
            "game (2).rif",
            "._prod.keys",
        ] {
            assert!(never_travels(name), "{name}");
        }
        for name in [
            "Donkey Kong.gba",
            "Keys of Destiny.zip",
            "map.rapid",
            "key.txt",
            "Game (Rev 1).nsp",
            "Copy.txt",
            "",
            "~",
        ] {
            assert!(!never_travels(name), "{name}");
        }
    }

    #[test]
    fn budgeted_refuses_past_caps() {
        let mut src = SparseAt::new(1 << 40);
        src.put(0, b"HEAD");
        let mut b = Budgeted::new(&mut src, 1 << 40);
        assert_eq!(b.read(0, 4).unwrap(), b"HEAD");
        assert_eq!(b.read((1 << 40) - 2, 4), Err(ReadErr::Bounds));
        assert_eq!(b.read(u64::MAX - 1, 4), Err(ReadErr::Bounds));
        assert_eq!(b.read(8, (MAX_READ + 1) as usize), Err(ReadErr::Budget));
        for i in 0..MAX_SEEKS {
            b.read(u64::from(i) * 4096 + 100, 1).unwrap();
        }
        assert_eq!(b.read(999_999, 1), Err(ReadErr::Budget));
        assert!(b.decoded(MAX_DECODED + 1).is_err());
        assert!(b.used().seeks <= MAX_SEEKS && b.used().read <= MAX_READ);
    }

    #[test]
    fn budgeted_sequential_reads_are_not_seeks() {
        let mut src = SparseAt::new(64);
        src.put(4, b"abcd");
        let mut b = Budgeted::new(&mut src, 64);
        assert_eq!(b.read(0, 4).unwrap(), [0; 4]);
        assert_eq!(b.read(4, 4).unwrap(), b"abcd");
        assert_eq!(b.used().seeks, 0);
        assert_eq!(b.read(16, 2).unwrap(), [0; 2]);
        assert_eq!(
            b.used(),
            Used {
                read: 10,
                decoded: 0,
                seeks: 1
            }
        );
        b.decoded(MAX_DECODED).unwrap();
        assert_eq!(b.decoded(1), Err(ReadErr::Budget));
    }

    #[test]
    fn budgeted_short_source_is_bounds() {
        // The declared length is longer than the bytes behind it.
        let mut src = SparseAt::new(8);
        let mut b = Budgeted::new(&mut src, 16);
        assert_eq!(b.read(4, 8), Err(ReadErr::Bounds));
        assert_eq!(b.used(), Used::default());
    }

    #[test]
    fn sparse_later_put_wins_where_parts_overlap() {
        // A field patched into a header block, at a lower and at a higher
        // offset than the block: the later `put` wins either way.
        let mut src = SparseAt::new(16);
        src.put(4, b"BBBB").put(2, b"aaa").put(7, b"cc");
        let mut buf = [0u8; 10];
        assert_eq!(src.read_at(0, &mut buf).unwrap(), 10);
        assert_eq!(&buf, b"\0\0aaaBBcc\0");
    }

    #[test]
    fn range_log_records_reads() {
        let mut src = SparseAt::new(32);
        src.put(8, b"xy");
        let mut log = RangeLog::new(&mut src);
        let mut buf = [0u8; 4];
        assert_eq!(log.read_at(7, &mut buf).unwrap(), 4);
        assert_eq!(buf, [0, b'x', b'y', 0]);
        assert_eq!(log.read_at(40, &mut buf).unwrap(), 0);
        assert_eq!(log.ranges, vec![(7, 4), (40, 4)]);
    }

    #[test]
    fn title_kinds() {
        assert_eq!(kind_3ds(0x0004_0000_0003_0800), TitleKind::Base);
        assert_eq!(kind_3ds(0x0004_000E_0003_0800), TitleKind::Update);
        assert_eq!(kind_3ds(0x0004_008C_0003_0800), TitleKind::Dlc);
        assert_eq!(kind_3ds(0x0004_0002_0003_0800), TitleKind::Demo);
        assert_eq!(kind_3ds(0x0004_0010_0003_0800), TitleKind::System);
        assert_eq!(kind_wiiu(0x0005_000E_1010_ED00), TitleKind::Update);
        assert_eq!(kind_wiiu(0x0005_0000_1010_ED00), TitleKind::Base);
        assert_eq!(kind_wiiu(0x0005_000C_1010_ED00), TitleKind::Dlc);
        assert_eq!(kind_wiiu(0x0005_0002_1010_ED00), TitleKind::Demo);
        assert_eq!(kind_wii(0x0001_0001_5741_4145), TitleKind::Base);
        assert_eq!(kind_wii(0x0001_0005_5741_4145), TitleKind::Dlc);
        assert_eq!(kind_wii(0x0001_0002_4841_4141), TitleKind::System);
        assert_eq!(kind_wii(0x0001_0004_5241_4141), TitleKind::Unknown);
        assert_eq!(kind_switch(0x0100_0000_0001_0000), TitleKind::Base);
        assert_eq!(kind_switch(0x0100_0000_0001_0800), TitleKind::Update);
        assert_eq!(kind_switch(0x0100_0000_0001_1001), TitleKind::Dlc);
        assert_eq!(kind_switch(0x0100_0000_0001_0001), TitleKind::Unknown);
        assert_eq!(switch_base(0x0100_0000_0001_1001), 0x0100_0000_0001_0000);
        assert_eq!(switch_base(0x0100_0000_0001_0800), 0x0100_0000_0001_0000);
    }

    /// Game folders spec D14 (a): the System category bit of a 3DS title
    /// id is the console's own title, whatever else the high word says.
    #[test]
    fn kind_3ds_system_titles_are_system() {
        for high in [
            0x0004_0010u64,
            0x0004_001B,
            0x0004_0030,
            0x0004_009B,
            0x0004_00DB,
            0x0004_0130,
            0x0004_0138,
        ] {
            let tid = (high << 32) | 0x0002_0300;
            assert_eq!(kind_3ds(tid), TitleKind::System, "{high:08X}");
            assert!(is_console_system_title("3ds", tid), "{high:08X}");
        }
        for high in [0x0004_0000u64, 0x0004_000E, 0x0004_008C, 0x0004_0002] {
            assert!(!is_console_system_title("3ds", (high << 32) | 0x0003_0800));
        }
        // Another platform's high word is never a 3DS system title.
        assert!(!is_console_system_title("3ds", 0x0005_0010_1010_ED00));
        assert_eq!(kind_3ds(0x0005_0010_1010_ED00), TitleKind::Unknown);
    }

    /// Game folders spec D14 (b): a DataPatch is DLC of the base its
    /// `switch_base` gives, a Delta is an update.
    #[test]
    fn kind_switch_datapatch_and_delta() {
        for tid in [0x0100_0000_0001_1801u64, 0x0100_0000_0001_1FD0] {
            assert_eq!(kind_switch(tid), TitleKind::Dlc, "{tid:016X}");
            assert_eq!(
                switch_base(tid),
                ((tid - 0x800) - 0x1000) & !0xFFF,
                "{tid:016X}"
            );
            assert_eq!(switch_base(tid), 0x0100_0000_0001_0000);
        }
        assert_eq!(kind_switch(0x0100_0000_0001_0C00), TitleKind::Update);
        assert_eq!(switch_base(0x0100_0000_0001_0C00), 0x0100_0000_0001_0000);
    }

    /// Game folders spec D14 (b): ids below the first application are the
    /// console's own (firmware modules, system applets, system data).
    #[test]
    fn switch_system_titles() {
        for tid in [
            0x0100_0000_0000_0809u64,
            0x0100_0000_0000_1000,
            0x0100_0000_0000_FFFF,
        ] {
            assert_eq!(kind_switch(tid), TitleKind::System, "{tid:016X}");
            assert!(is_console_system_title("switch", tid));
        }
        assert!(!is_console_system_title("switch", 0x0100_0000_0001_0000));
        assert_eq!(kind_switch(0x0100_0000_0001_0000), TitleKind::Base);
    }

    /// Game folders spec D14 (d): a WAD DLC's code is its base's code
    /// with the first letter lower-cased; upper-casing it meets both a
    /// `00010001` channel and a disc game's ID6.
    #[test]
    fn base_title_id_wii_wad_dlc_meets_disc_and_channel() {
        let with = |tid: &str| {
            let mut id = ConsoleId::proven("wii", "x");
            id.title_id = Some(tid.into());
            base_title_id(&id)
        };
        // `00010005-wF4E` (DLC) → `WF4E`.
        assert_eq!(with("0001000577463445").as_deref(), Some("WF4E"));
        // A channel with that code.
        assert_eq!(with("0001000157463445").as_deref(), Some("WF4E"));
        // A disc game: the first four characters of its ID6.
        assert_eq!(with("SXBE52").as_deref(), Some("SXBE"));
        let mut disc = ConsoleId::proven("wii", "disc");
        disc.title_id = Some("sxbe52".into());
        assert_eq!(base_title_id(&disc).as_deref(), Some("SXBE"));
        assert_eq!(
            base_title_id(&{
                let mut d = ConsoleId::proven("wii", "x");
                d.title_id = Some("0001000573584245".into()); // `sXBE`
                d
            })
            .as_deref(),
            Some("SXBE")
        );
        // The disc links as the base, the DLC as DLC, a game channel as
        // nothing.
        assert_eq!(link_kind(&disc), TitleKind::Base);
        let mut dlc = ConsoleId::proven("wii", "WAD TMD");
        dlc.title_id = Some("0001000573584245".into());
        dlc.kind = TitleKind::Dlc;
        assert_eq!(link_kind(&dlc), TitleKind::Dlc);
        let mut channel = ConsoleId::proven("wii", "WAD TMD");
        channel.title_id = Some("0001000452414141".into());
        assert_eq!(link_kind(&channel), TitleKind::Unknown);
        let mut gc = ConsoleId::proven("gamecube", "disc");
        gc.title_id = Some("GM8E01".into());
        assert_eq!(link_kind(&gc), TitleKind::Unknown);
        // A code that is not text, or an id of another shape: no key.
        assert_eq!(with("0001000500000002"), None);
        assert_eq!(with("RM"), None);
        // Wii system ids: essential titles, system and hidden channels.
        for tid in [
            0x0000_0001_0000_0002u64,
            0x0001_0002_4841_4241,
            0x0001_0008_4841_4B45,
        ] {
            assert_eq!(kind_wii(tid), TitleKind::System, "{tid:016X}");
            assert!(is_console_system_title("wii", tid));
        }
        // Disc data titles (`00010000`) are not system titles.
        assert!(!is_console_system_title("wii", 0x0001_0000_5241_4141));
        assert!(!is_console_system_title("gamecube", 0x0000_0001_0000_0002));
    }

    #[test]
    fn base_title_ids() {
        let with = |system: &str, tid: &str| {
            let mut id = ConsoleId::proven(system, "x");
            id.title_id = Some(tid.into());
            base_title_id(&id)
        };
        assert_eq!(
            with("switch", "0100000000011001").as_deref(),
            Some("0100000000010000")
        );
        assert_eq!(
            with("3ds", "0004000E00055D00").as_deref(),
            Some("0004000000055D00")
        );
        assert_eq!(
            with("wiiu", "0005000C10145D00").as_deref(),
            Some("0005000010145D00")
        );
        assert_eq!(with("ps3", "blus30001").as_deref(), Some("BLUS30001"));
        // Systems batch 3 D15: the PS4/PS5 title id itself, upper-cased.
        assert_eq!(with("ps4", "cusa00900").as_deref(), Some("CUSA00900"));
        assert_eq!(with("ps5", "PPSA01234").as_deref(), Some("PPSA01234"));
        assert_eq!(with("ps4", " "), None);
        assert_eq!(with("switch", "nothex"), None);
        assert_eq!(with("gamecube", "0100000000010000"), None);
    }

    /// Systems batch 3 D15: a GDK base is keyed by its `StoreId`, a GDK
    /// DLC by its one `AllowedProduct`; ERA and XVC give no key.
    #[test]
    fn xbox_grouping_keys() {
        let gdk = |system: &str, kind: TitleKind, source: IdSource| {
            let mut id = ConsoleId::proven(system, "MicrosoftGame.config");
            id.kind = kind;
            id.id_source = Some(source);
            id.title_id = Some("6B9D1A2C".into());
            id.product_id = Some("9nbase000001".into());
            id.parent_id = Some("9NPARENT0001".into());
            id
        };
        let gdk_source = IdSource::MicrosoftGameConfig;
        assert_eq!(
            base_title_id(&gdk("xboxone", TitleKind::Base, gdk_source)).as_deref(),
            Some("9NBASE000001")
        );
        assert_eq!(
            base_title_id(&gdk("xboxseries", TitleKind::Dlc, gdk_source)).as_deref(),
            Some("9NPARENT0001")
        );
        let mut several = gdk("xboxseries", TitleKind::Dlc, gdk_source);
        several.parent_id = None;
        assert_eq!(base_title_id(&several), None);
        assert_eq!(
            base_title_id(&gdk("xboxone", TitleKind::Unknown, gdk_source)),
            None
        );
        assert_eq!(
            base_title_id(&gdk("xboxone", TitleKind::Base, IdSource::AppxManifest)),
            None
        );
        assert_eq!(
            base_title_id(&gdk("xboxseries", TitleKind::Base, IdSource::Header)),
            None
        );
    }

    #[test]
    fn identify_zeros_is_nothing() {
        let mut src = SparseAt::new(0x8000);
        let mut b = Budgeted::new(&mut src, 0x8000);
        assert_eq!(identify(&mut b, "iso", "Game.iso"), None);
    }

    #[test]
    fn identify_discs_and_wads() {
        let mut disc = testing::gc_disc("GM8E01", false);
        let len = disc.len;
        let id = identify(&mut Budgeted::new(&mut disc, len), "iso", "").unwrap();
        assert_eq!(id.system, "gamecube");
        let mut wad = testing::wii_wad(0x0001_0001_5741_4145);
        let len = wad.len;
        let mut log = RangeLog::new(&mut wad);
        let id = identify(&mut Budgeted::new(&mut log, len), "wad", "").unwrap();
        assert_eq!(
            (id.system.as_str(), id.serial.as_deref()),
            ("wii", Some("WAAE"))
        );
        assert!(!log.touched(testing::WAD_TICKET.0, testing::WAD_TICKET.1));
    }

    fn probe_gb(l: &DirListing) -> Option<FolderMatch> {
        l.names.iter().any(|n| n == "A").then(|| FolderMatch {
            id: ConsoleId::proven("gb", "a"),
            probe: PathBuf::from("A"),
            leave: None,
        })
    }

    fn probe_gb_too(l: &DirListing) -> Option<FolderMatch> {
        l.names.iter().any(|n| n == "B").then(|| FolderMatch {
            id: ConsoleId::proven("gb", "b"),
            probe: PathBuf::from("B"),
            leave: None,
        })
    }

    fn probe_gba(l: &DirListing) -> Option<FolderMatch> {
        l.names.iter().any(|n| n == "B").then(|| FolderMatch {
            id: ConsoleId::proven("gba", "b"),
            probe: PathBuf::from("B"),
            leave: None,
        })
    }

    #[test]
    fn identify_dir_first_match_wins_and_systems_conflict() {
        let dir = Path::new("x");
        let names = ["A".to_string(), "B".to_string()];
        set_extra_probe(None);
        assert_eq!(identify_dir_on_disk(dir, &names), Ok(None));
        set_extra_probe(Some(probe_gb));
        add_extra_probe(probe_gb_too);
        let found = identify_dir_on_disk(dir, &names).unwrap().unwrap();
        assert_eq!((found.id.detail.as_str(), found.probe), ("a", "A".into()));
        add_extra_probe(probe_gba);
        assert_eq!(
            identify_dir_on_disk(dir, &names),
            Err(DirConflict {
                systems: vec!["gb".into(), "gba".into()]
            })
        );
        let only_a = ["A".to_string()];
        assert_eq!(
            identify_dir_on_disk(dir, &only_a)
                .unwrap()
                .unwrap()
                .id
                .system,
            "gb"
        );
        set_extra_probe(None);
    }

    #[test]
    fn console_id_verdicts_and_serde() {
        let m = ConsoleId::magic("gamecube", "GCM disc header");
        assert_eq!((m.confidence, m.kind), (0.90, TitleKind::Unknown));
        let mut p = ConsoleId::proven("3ds", "NCSD header");
        assert_eq!(p.confidence, 0.95);
        let bare = serde_json::to_string(&p).unwrap();
        assert_eq!(
            bare,
            r#"{"system":"3ds","confidence":0.95,"kind":"unknown","detail":"NCSD header"}"#
        );
        p.kind = TitleKind::Dlc;
        p.id_source = Some(IdSource::TicketName);
        p.art.push(ArtLocator::Range {
            offset: 0x171A,
            len: 64,
            format: ArtFormat::Png,
        });
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains(r#""kind":"dlc""#), "{json}");
        assert!(json.contains(r#""id_source":"ticket-name""#), "{json}");
        assert!(json.contains(r#""kind":"range""#), "{json}");
        let back: ConsoleId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p);
    }

    #[test]
    fn cik_is_key_material() {
        assert!(is_key_material("x.cik"));
        assert!(is_key_material("X.CIK"));
        // Spec D4: `sce_sys/license.dat` moves with its folder and is
        // never opened, but it is not listed as key material.
        assert!(!is_key_material("license.dat"));
    }

    #[test]
    fn console_id_new_fields_serde() {
        let bare = ConsoleId::proven("ps4", "PKG header");
        assert_eq!(
            (
                &bare.content_id,
                bare.region,
                &bare.product_id,
                &bare.parent_id
            ),
            (&None, None, &None, &None)
        );
        assert_eq!(
            serde_json::to_string(&bare).unwrap(),
            r#"{"system":"ps4","confidence":0.95,"kind":"unknown","detail":"PKG header"}"#
        );
        let old: ConsoleId = serde_json::from_str(
            r#"{"system":"ps3","confidence":0.9,"kind":"base","detail":"PARAM.SFO"}"#,
        )
        .unwrap();
        assert_eq!(
            (&old.content_id, old.region, &old.product_id, &old.parent_id),
            (&None, None, &None, &None)
        );
        let mut full = bare.clone();
        full.content_id = Some("UP9000-CUSA00900_00-BLOODBORNE000000".into());
        full.region = Some(Region::Usa);
        full.product_id = Some("9NBLGGH4R315".into());
        full.parent_id = Some("9N5SZL6TKX1Z".into());
        full.id_source = Some(IdSource::MicrosoftGameConfig);
        let json = serde_json::to_string(&full).unwrap();
        assert!(
            json.contains(r#""content_id":"UP9000-CUSA00900_00-BLOODBORNE000000""#),
            "{json}"
        );
        assert!(json.contains(r#""region":"usa""#), "{json}");
        assert!(json.contains(r#""product_id":"9NBLGGH4R315""#), "{json}");
        assert!(json.contains(r#""parent_id":"9N5SZL6TKX1Z""#), "{json}");
        assert!(
            json.contains(r#""id_source":"microsoft-game-config""#),
            "{json}"
        );
        let back: ConsoleId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, full);
        for (src, text) in [
            (IdSource::ParamJson, "\"param-json\""),
            (IdSource::MicrosoftGameConfig, "\"microsoft-game-config\""),
            (IdSource::AppxManifest, "\"appx-manifest\""),
        ] {
            assert_eq!(serde_json::to_string(&src).unwrap(), text);
        }
    }

    #[test]
    fn adjustment_types_serde() {
        use serde_json::{from_str, to_string};
        assert_eq!(to_string(&TitleKind::Homebrew).unwrap(), "\"homebrew\"");
        assert_eq!(
            from_str::<TitleKind>("\"homebrew\"").unwrap(),
            TitleKind::Homebrew
        );
        for (part, text) in [
            (PartKind::ExeFs, "\"exe-fs\""),
            (PartKind::Nca, "\"nca\""),
            (PartKind::Library, "\"library\""),
            (PartKind::TitleMeta, "\"title-meta\""),
            (PartKind::Module, "\"module\""),
            (PartKind::Backup, "\"backup\""),
        ] {
            assert_eq!(to_string(&part).unwrap(), text);
            assert_eq!(from_str::<PartKind>(text).unwrap(), part);
        }
        for (src, text) in [
            (TitleSource::Header, "\"header\""),
            (TitleSource::Titledb, "\"titledb\""),
            (TitleSource::Nlib, "\"nlib\""),
            (TitleSource::FileName, "\"file-name\""),
        ] {
            assert_eq!(to_string(&src).unwrap(), text);
            assert_eq!(from_str::<TitleSource>(text).unwrap(), src);
        }
        for (src, text) in [
            (IdSource::NcaCatalog, "\"nca-catalog\""),
            (IdSource::Tmd, "\"tmd\""),
            (IdSource::Npdm, "\"npdm\""),
            (IdSource::Xbe, "\"xbe\""),
            (IdSource::Xex, "\"xex\""),
            (IdSource::SelfHeader, "\"self-header\""),
            (IdSource::Pbp, "\"pbp\""),
        ] {
            assert_eq!(to_string(&src).unwrap(), text);
            assert_eq!(from_str::<IdSource>(text).unwrap(), src);
        }
    }

    #[test]
    fn console_id_adjustment_fields() {
        // Absent fields stay out of the JSON and default on read, so facts
        // and plans written before them still load.
        let bare = ConsoleId::proven("switch", "NRO header");
        assert_eq!(
            (
                bare.part,
                bare.title_source,
                bare.nca_ids.len(),
                bare.disc_count
            ),
            (None, None, 0, None)
        );
        assert_eq!(
            serde_json::to_string(&bare).unwrap(),
            r#"{"system":"switch","confidence":0.95,"kind":"unknown","detail":"NRO header"}"#
        );
        let mut full = bare.clone();
        full.kind = TitleKind::Homebrew;
        full.part = Some(PartKind::ExeFs);
        full.title_source = Some(TitleSource::Titledb);
        full.nca_ids = vec!["0123456789abcdef0123456789abcdef".into()];
        full.disc_count = Some(2);
        let json = serde_json::to_string(&full).unwrap();
        for piece in [
            r#""kind":"homebrew""#,
            r#""part":"exe-fs""#,
            r#""title_source":"titledb""#,
            r#""nca_ids":["0123456789abcdef0123456789abcdef"]"#,
            r#""disc_count":2"#,
        ] {
            assert!(json.contains(piece), "{piece} in {json}");
        }
        assert_eq!(serde_json::from_str::<ConsoleId>(&json).unwrap(), full);
    }

    #[test]
    fn region_letters() {
        for (id, region) in [
            ("UP9000-CUSA00900_00-BLOODBORNE000000", Region::Usa),
            ("EP9000-CUSA00207_00-BLOODBORNE000000", Region::Europe),
            ("JP9000-CUSA00208_00-BLOODBORNE000000", Region::Japan),
            ("HP9000-CUSA01363_00-BLOODBORNE000000", Region::Asia),
            ("IP9000-CUSA00001_00-TESTTEST00000000", Region::World),
        ] {
            assert_eq!(region_from_content_id(id), Some(region), "{id}");
        }
        assert_eq!(
            region_from_content_id("KP9000-CUSA00001_00-X"),
            Some(Region::Korea)
        );
        for id in ["XP9000-CUSA00001_00-X", "X", ""] {
            assert_eq!(region_from_content_id(id), None, "{id}");
        }
    }

    #[test]
    fn region_from_product_codes_and_game_ids() {
        // Wii U product codes and GameCube/Wii ids keep their table; 3DS
        // codes go through the verified `ctr_region` table instead.
        for (letter, region) in [
            ('E', Region::Usa),
            ('P', Region::Europe),
            ('J', Region::Japan),
            ('K', Region::Korea),
            ('W', Region::Taiwan),
            ('C', Region::China),
            ('A', Region::World),
            ('D', Region::Germany),
            ('F', Region::France),
            ('S', Region::Spain),
            ('I', Region::Italy),
            ('U', Region::Australia),
            ('H', Region::Netherlands),
        ] {
            let code = format!("WUP-P-AXX{letter}");
            assert_eq!(region_from_product_code(&code), Some(region), "{code}");
            let id = format!("RMC{letter}01");
            assert_eq!(region_from_game_id(&id), Some(region), "{id}");
        }
        assert_eq!(
            region_from_product_code("WUP-P-AXXU"),
            Some(Region::Australia)
        );
        assert_eq!(region_from_product_code("AXXC01"), Some(Region::China));
        assert_eq!(region_from_product_code("WUP-P-ARDP"), Some(Region::Europe));
        assert_eq!(region_from_product_code("WUP-N-ARDE"), Some(Region::Usa));
        assert_eq!(region_from_product_code("ARDP01"), Some(Region::Europe));
        assert_eq!(region_from_game_id("RMCE01"), Some(Region::Usa));
        assert_eq!(region_from_game_id("WAAE"), Some(Region::Usa));
        assert_eq!(
            region_from_game_id("wF4P"),
            Some(Region::Europe),
            "Wii DLC code"
        );
        for bad in [
            "WUP-P-AXXZ",
            "WUP-P-AX",
            "",
            "WUP",
            "RMCQ01",
            "RM",
            "RMC-01",
        ] {
            assert_eq!(region_from_product_code(bad), None, "{bad}");
            assert_eq!(region_from_game_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn region_from_sony_serials() {
        for (serial, region) in [
            ("BLUS30001", Region::Usa),
            ("BLES00001", Region::Europe),
            ("BLJM60001", Region::Japan),
            ("BCAS20001", Region::Asia),
            ("BLKS20001", Region::Korea),
            ("BLHS20001", Region::HongKong),
            ("NPUB30001", Region::Usa),
            ("NPEB00001", Region::Europe),
            ("ULJM05000", Region::Japan),
            ("ULUS10041", Region::Usa),
            ("UCES00001", Region::Europe),
            ("BLUS-30001", Region::Usa),
        ] {
            assert_eq!(region_from_sony_serial(serial), Some(region), "{serial}");
        }
        for serial in [
            "PCSE00123",
            "PCSB00001",
            "CUSA00900",
            "SLUS00001",
            "BLXS00001",
            "UP",
            "",
        ] {
            assert_eq!(region_from_sony_serial(serial), None, "{serial}");
        }
    }

    #[test]
    fn folder_leave_is_carried_by_a_match() {
        let m = FolderMatch {
            id: ConsoleId::proven("xboxone", "MicrosoftGame.config"),
            probe: PathBuf::from("MicrosoftGame.config"),
            leave: Some(FolderLeave::NotARom(NotARom::PcGameData)),
        };
        assert_eq!(m.leave, Some(FolderLeave::NotARom(NotARom::PcGameData)));
        assert_ne!(Some(FolderLeave::Unreadable), m.leave);
    }

    #[test]
    fn clean_title_trims_padding_and_controls() {
        assert_eq!(
            clean_title("Metroid Prime\0\0\0").as_deref(),
            Some("Metroid Prime")
        );
        assert_eq!(clean_title("  A\u{202E}B \0").as_deref(), Some("AB"));
        assert_eq!(clean_title("\0\0"), None);
    }

    /// Game folders spec D11: each system's community form of the raw
    /// header version; empty or unparsable raw values give `None`.
    #[test]
    fn display_version_per_system() {
        for (system, raw, want) in [
            // 3DS TMD u16, 6/6/4 bits (research: community convention).
            ("3ds", "1040", Some("1.1.0")),
            ("3ds", "1024", Some("1.0.0")),
            ("3ds", "2069", Some("2.1.5")),
            ("3ds", "0", Some("0.0.0")),
            ("3ds", "70000", None),
            ("3ds", "1.0", None),
            ("wiiu", "32", Some("32")),
            ("wiiu", " 080 ", Some("80")),
            ("wiiu", "x", None),
            ("switch", "131072", Some("131072")),
            ("switch", "0", Some("0")),
            ("switch", "-1", None),
            ("ps3", "01.05", Some("01.05")),
            ("psvita", "01.00", Some("01.00")),
            ("ps4", "01.09", Some("01.09")),
            ("psp", "1.00", Some("1.00")),
            ("ps5", "01.000.000", Some("01.000.000")),
            ("ps3", "01..05", None),
            ("ps4", "1.0a", None),
            ("ps4", ".", None),
            // XEX/STFS u32 as eight hex digits, 4/4/16/8 bits.
            ("xbox360", "20000C00", Some("2.0.12.0")),
            ("xbox360", "2000c00", Some("0.2.12.0")),
            ("xbox360", "FFFFFFFF", Some("15.15.65535.255")),
            ("xbox360", "123456789", None),
            ("xbox360", "zz", None),
            // XVD PackageVersion as stored, four u16 high to low.
            ("xboxone", "4.3.2.1", Some("4.3.2.1")),
            ("xboxseries", "1.0.0.0", Some("1.0.0.0")),
            ("xboxone", "1.0.0", None),
            ("xboxone", "70000.0.0.0", None),
            // Manifest text is untrusted: shown in canonical decimal, never
            // with a sign or padding that would land in a file name.
            ("xboxone", "01.02.0.0", Some("1.2.0.0")),
            ("xboxone", "+1.0.0.0", None),
            ("xboxone", "1.0.-0.0", None),
            ("3ds", "+1040", None),
            ("wiiu", "+32", None),
            ("switch", "+1", None),
            ("gamecube", "+1", None),
            ("xbox360", "+2000C00", None),
            // Disc revision byte: Redump form, none for the first release.
            ("gamecube", "1", Some("Rev 1")),
            ("wii", "2", Some("Rev 2")),
            ("gamecube", "0", None),
            ("wii", "256", None),
            // Retro and other systems have no header version form.
            ("nes", "1", None),
            ("3ds", "", None),
            ("ps4", "  ", None),
        ] {
            assert_eq!(
                display_version(system, raw).as_deref(),
                want,
                "{system} {raw:?}"
            );
        }
    }

    /// A Wii WAD's TMD version is not a disc revision byte: it shows as
    /// its raw decimal, like the Wii U TMD (game folders spec D11, D14 d).
    #[test]
    fn display_version_of_tells_wii_wads_from_discs() {
        let mut wad = ConsoleId::proven("wii", "WAD TMD");
        wad.title_id = Some("0001000157414145".into());
        wad.version = Some("513".into());
        assert_eq!(display_version_of(&wad).as_deref(), Some("513"));
        let mut disc = ConsoleId::proven("wii", "disc header");
        disc.title_id = Some("RSPE01".into());
        disc.version = Some("1".into());
        assert_eq!(display_version_of(&disc).as_deref(), Some("Rev 1"));
        disc.version = None;
        assert_eq!(display_version_of(&disc), None);
        let mut ctr = ConsoleId::proven("3ds", "CIA TMD");
        ctr.version = Some("1040".into());
        assert_eq!(display_version_of(&ctr).as_deref(), Some("1.1.0"));
    }
}
