//! In-memory sources for the console reader tests: a sparse file with a
//! declared length (far offsets without a real 25 GB file, also on NTFS
//! where `set_len` files are not sparse) and a recorder of every range
//! read (D4 tests: prove a reader never touches a ticket or key range).
//! No byte comes from a real game.

use std::collections::BTreeMap;
use std::io;

use crate::identify::sniff::ReadAt;

/// A sparse file in memory: declared length, bytes at given offsets,
/// zeros elsewhere.
#[derive(Clone, Debug, Default)]
pub struct SparseAt {
    pub len: u64,
    pub parts: BTreeMap<u64, Vec<u8>>,
    /// Byte ranges of the entries a container builder laid out (PFS0,
    /// HFS0), in table order, for the D4 range tests.
    pub entries: Vec<std::ops::Range<u64>>,
}

impl SparseAt {
    pub fn new(len: u64) -> Self {
        SparseAt {
            len,
            parts: BTreeMap::new(),
            entries: Vec::new(),
        }
    }

    /// The bytes of entry `i` of the container a builder laid out.
    pub fn entry_range(&self, i: usize) -> std::ops::Range<u64> {
        self.entries[i].clone()
    }

    /// Puts `bytes` at `offset` (a later part wins where two overlap).
    ///
    /// Reads lay parts out by offset, not by insertion, so the bytes an
    /// older part shares with this one are overwritten here too.
    pub fn put(&mut self, offset: u64, bytes: &[u8]) -> &mut Self {
        let end = offset.saturating_add(bytes.len() as u64);
        for (&start, old) in self.parts.iter_mut() {
            let old_end = start.saturating_add(old.len() as u64);
            if start >= end || old_end <= offset {
                continue;
            }
            let from = start.max(offset);
            let to = old_end.min(end);
            old[(from - start) as usize..(to - start) as usize]
                .copy_from_slice(&bytes[(from - offset) as usize..(to - offset) as usize]);
        }
        self.parts.insert(offset, bytes.to_vec());
        self
    }

    /// Every byte, zeros included, to write a small fixture to disk.
    /// Panics above 64 MiB: far offsets stay in memory.
    pub fn bytes(&self) -> Vec<u8> {
        let len = usize::try_from(self.len)
            .ok()
            .filter(|&l| l <= 64 << 20)
            .expect("a sparse fixture this large stays in memory");
        let mut out = vec![0u8; len];
        let mut copy = self.clone();
        let n = copy.read_at(0, &mut out).expect("in memory");
        assert_eq!(n, len);
        out
    }

    /// The bytes up to the end of the last part, for a small on-disk
    /// fixture whose declared length is huge (a WIA head, an NCSD card):
    /// the file ends there, so a far offset reads as end of file.
    /// Panics above 2 MiB: only heads are written this way.
    pub fn head_bytes(&self) -> Vec<u8> {
        let end = self
            .parts
            .iter()
            .map(|(&at, part)| at.saturating_add(part.len() as u64))
            .max()
            .unwrap_or(0)
            .min(self.len);
        let len = usize::try_from(end)
            .ok()
            .filter(|&l| l <= 2 << 20)
            .expect("only a small head is flattened");
        let mut out = vec![0u8; len];
        let mut copy = self.clone();
        let n = copy.read_at(0, &mut out).expect("in memory");
        assert_eq!(n, len);
        out
    }
}

impl ReadAt for SparseAt {
    /// Zeros between parts; `Ok(0)` at or past `len`.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        if offset >= self.len {
            return Ok(0);
        }
        let left = self.len - offset;
        let n = usize::try_from(left).map_or(buf.len(), |l| l.min(buf.len()));
        let out = &mut buf[..n];
        out.fill(0);
        let end = offset + n as u64;
        for (&start, bytes) in &self.parts {
            let part_end = start.saturating_add(bytes.len() as u64);
            if start >= end || part_end <= offset {
                continue;
            }
            let from = start.max(offset);
            let to = part_end.min(end);
            let src = &bytes[(from - start) as usize..(to - start) as usize];
            out[(from - offset) as usize..(to - offset) as usize].copy_from_slice(src);
        }
        Ok(n)
    }
}

/// Records every range read through it (D4 tests).
pub struct RangeLog<'a> {
    pub inner: &'a mut dyn ReadAt,
    /// `(offset, requested length)` of every read, in order.
    pub ranges: Vec<(u64, usize)>,
}

impl<'a> RangeLog<'a> {
    pub fn new(inner: &'a mut dyn ReadAt) -> Self {
        RangeLog {
            inner,
            ranges: Vec::new(),
        }
    }

    /// Whether any read touched `[start, start + len)`.
    pub fn touched(&self, start: u64, len: u64) -> bool {
        let end = start.saturating_add(len);
        self.ranges.iter().any(|&(o, n)| {
            let o_end = o.saturating_add(n as u64);
            o < end && start < o_end
        })
    }
}

impl ReadAt for RangeLog<'_> {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        self.ranges.push((offset, buf.len()));
        self.inner.read_at(offset, buf)
    }
}

// ---------------------------------------------------------------------
// GameCube and Wii (spec §8.1). Synthetic headers only.
// ---------------------------------------------------------------------

/// A GameCube (or Wii, with `wii`) image is about this large.
const GC_DISC_LEN: u64 = 1_459_978_240;
const WII_DISC_LEN: u64 = 4_699_979_776;

/// The 0x80-byte disc header: `id6`, disc byte 0, version 0, the Wii or
/// the GameCube magic and the title `Test Game`.
pub fn gc_header(id6: &str, wii: bool) -> Vec<u8> {
    let mut h = vec![0u8; 0x80];
    let id = id6.as_bytes();
    h[..id.len().min(6)].copy_from_slice(&id[..id.len().min(6)]);
    if wii {
        h[0x18..0x1C].copy_from_slice(&[0x5D, 0x1C, 0x9E, 0xA3]);
    } else {
        h[0x1C..0x20].copy_from_slice(&[0xC2, 0x33, 0x9F, 0x3D]);
    }
    h[0x20..0x29].copy_from_slice(b"Test Game");
    h
}

/// A plain ISO/GCM image whose disc header names `id6`.
pub fn gc_disc(id6: &str, wii: bool) -> SparseAt {
    let mut s = SparseAt::new(if wii { WII_DISC_LEN } else { GC_DISC_LEN });
    s.put(0, &gc_header(id6, wii));
    s
}

fn le32(v: u32) -> [u8; 4] {
    v.to_le_bytes()
}

fn be32(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

/// A Nintendo CISO (Dolphin `CISOBlob`): `CISO`, block size 2 MiB, map
/// with block 0 present, the disc header at 0x8000.
pub fn ciso(disc: &[u8]) -> SparseAt {
    let mut s = SparseAt::new(0x8000 + 0x20_0000);
    let mut head = Vec::from(*b"CISO");
    head.extend(le32(0x20_0000));
    head.push(1);
    s.put(0, &head).put(0x8000, disc);
    s
}

/// A PSP CSO: same magic, header size 0x18 at 4, image size at 8.
pub fn psp_cso() -> SparseAt {
    let mut head = Vec::from(*b"CISO");
    head.extend(le32(0x18));
    head.extend(0x1000_0000u64.to_le_bytes());
    head.extend(le32(0x800));
    head.extend([1, 0, 0, 0]);
    let mut s = SparseAt::new(0x10_0000);
    s.put(0, &head);
    s
}

/// A GCZ image (Dolphin `CompressedBlob`) of two 0x8000-byte blocks whose
/// first holds `disc`; block 0 stored or zlib-compressed. The sub-type
/// follows the disc magic.
pub fn gcz(disc: &[u8], stored: bool) -> SparseAt {
    let wii = disc.get(0x18..0x1C) == Some(&[0x5D, 0x1C, 0x9E, 0xA3][..]);
    gcz_with(disc, stored, u32::from(wii), 2)
}

/// [`gcz`] with an explicit sub-type and block count (the table is laid
/// out for at most two blocks; a larger count is an adversarial header).
pub fn gcz_with(disc: &[u8], stored: bool, sub_type: u32, blocks: u32) -> SparseAt {
    use std::io::Write;
    const BLOCK: usize = 0x8000;
    let mut block = vec![0u8; BLOCK];
    block[..disc.len()].copy_from_slice(disc);
    let data = if stored {
        block
    } else {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&block).unwrap();
        z.finish().unwrap()
    };
    let flag = if stored { 1u64 << 63 } else { 0 };
    let mut h = Vec::new();
    h.extend(le32(0xB10B_C001));
    h.extend(le32(sub_type));
    h.extend((data.len() as u64 * 2).to_le_bytes());
    h.extend((BLOCK as u64 * 2).to_le_bytes());
    h.extend(le32(BLOCK as u32));
    h.extend(le32(blocks));
    h.extend(flag.to_le_bytes());
    h.extend((data.len() as u64 | flag).to_le_bytes());
    h.extend([0u8; 8]); // two hashes
    let start = h.len() as u64;
    let mut s = SparseAt::new(start + data.len() as u64 * 2);
    s.put(0, &h)
        .put(start, &data)
        .put(start + data.len() as u64, &data);
    s
}

/// A WBFS image (libwbfs `wbfs_head_t`): 512-byte sectors, one disc, its
/// header copy at 0x200.
pub fn wbfs(disc: &[u8]) -> SparseAt {
    wbfs_shift(disc, 9)
}

/// [`wbfs`] with another `hd_sec_sz_s`.
pub fn wbfs_shift(disc: &[u8], shift: u8) -> SparseAt {
    let mut head = Vec::from(*b"WBFS");
    head.extend(be32(0x0010_0000));
    head.extend([shift, 21, 0, 0, 1]);
    let mut s = SparseAt::new(0x1_0000_0000);
    s.put(0, &head);
    if shift < 32 {
        s.put(1u64 << shift, disc);
    }
    s
}

/// A WIA or RVZ image (Dolphin `docs/WiaAndRvz.md`): file head, then
/// `wia_disc_t` at 0x48 with `disc_type` and `dhead` (the disc header) at
/// 0x58.
pub fn wia(disc: &[u8], rvz: bool, disc_type: u32) -> SparseAt {
    let mut s = SparseAt::new(0x4000_0000);
    s.put(0, if rvz { b"RVZ\x01" } else { b"WIA\x01" })
        .put(4, &be32(0x0100_0000))
        .put(0x48, &be32(disc_type))
        .put(0x4C, &be32(5))
        .put(0x58, disc);
    s
}

/// A TGC (Dolphin `TGCBlob`): magic, `tgc_header_size` BE at 8 (0x8000),
/// the disc header right after it.
pub fn tgc(disc: &[u8]) -> SparseAt {
    let mut s = SparseAt::new(0x10_0000);
    s.put(0, &[0xAE, 0x0F, 0x38, 0xA2])
        .put(8, &be32(0x8000))
        .put(0x8000, disc);
    s
}

/// Where the sections of [`wii_wad`] are: `(ticket offset, ticket size,
/// TMD offset)`.
pub const WAD_TICKET: (u64, u64) = (0xA40, 0x2A4);
pub const WAD_TMD: u64 = 0xD00;

/// An installable Wii WAD (wiibrew «WAD files»): header `0x20`/`Is`,
/// certificate chain 0xA00, ticket 0x2A4, TMD 0x208 with title id `tid`,
/// sections 64-byte aligned from 0x40. The ticket is filled with `0xEE`
/// so a test can see it was never read. TMD title version 0.
pub fn wii_wad(tid: u64) -> SparseAt {
    wad_head(tid, 0)
}

/// [`wii_wad`] with TMD title version `version` (u16 at TMD 0x1DC,
/// wiibrew «Title metadata»).
pub fn wad_head(tid: u64, version: u16) -> SparseAt {
    let mut head = Vec::new();
    head.extend(be32(0x20));
    head.extend(*b"Is\0\0");
    head.extend(be32(0xA00)); // cert
    head.extend(be32(0)); // reserved
    head.extend(be32(WAD_TICKET.1 as u32));
    head.extend(be32(0x208)); // TMD
    head.extend(be32(0x10_0000)); // data
    head.extend(be32(0)); // footer
    let mut tmd = vec![0u8; 0x208];
    tmd[..4].copy_from_slice(&be32(0x0001_0001));
    tmd[0x140..0x14A].copy_from_slice(b"Root-CA000");
    tmd[0x18C..0x194].copy_from_slice(&tid.to_be_bytes());
    tmd[0x1DC..0x1DE].copy_from_slice(&version.to_be_bytes());
    let mut s = SparseAt::new(0xF40 + 0x10_0000);
    s.put(0, &head)
        .put(WAD_TICKET.0, &vec![0xEE; WAD_TICKET.1 as usize])
        .put(WAD_TMD, &tmd);
    s
}

// ---------------------------------------------------------------------
// Nintendo 3DS (spec §8.2, 3dbrew). Synthetic headers only.
// ---------------------------------------------------------------------

/// A 3DS cartridge image is about this large.
const CTR_CART_LEN: u64 = 0x8000_0000;
/// Where an NCSD image's partition 0 starts (media unit 0x20).
pub const NCSD_P0: u64 = 0x4000;
/// ExeFS of a [`ncch_parts`] NoCrypto NCCH: offset in the NCCH and the
/// `icon` file's offset inside the ExeFS data.
pub const EXEFS_AT: u64 = 0x1400;
const EXEFS_ICON: u64 = 0x200;

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// An SMDH (3dbrew «SMDH»): magic, the English short and long titles set
/// to `title`, zero icons.
pub fn smdh(title: &str) -> Vec<u8> {
    let mut s = vec![0u8; crate::consoles::ctr::SMDH_LEN];
    s[..4].copy_from_slice(b"SMDH");
    let t = utf16le(title);
    let short = 0x8 + 0x200;
    s[short..short + t.len().min(0x80)].copy_from_slice(&t[..t.len().min(0x80)]);
    let long = short + 0x80;
    s[long..long + t.len().min(0x100)].copy_from_slice(&t[..t.len().min(0x100)]);
    s
}

/// The parts of an NCCH, relative to its start: the 0x200-byte header
/// (`NCCH`, format version 2, program id `tid`, product code `code`,
/// `NoCrypto` when `no_crypto`) and, when `no_crypto`, an ExeFS whose
/// `icon` is [`smdh`]`("Test Game")`.
pub fn ncch_parts(code: &str, tid: u64, no_crypto: bool) -> Vec<(u64, Vec<u8>)> {
    let mut h = vec![0u8; 0x200];
    h[0x100..0x104].copy_from_slice(b"NCCH");
    h[0x104..0x108].copy_from_slice(&le32(0x10_0000));
    h[0x108..0x110].copy_from_slice(&tid.to_le_bytes());
    h[0x110..0x112].copy_from_slice(b"01");
    h[0x112..0x114].copy_from_slice(&2u16.to_le_bytes()); // format version
    h[0x118..0x120].copy_from_slice(&tid.to_le_bytes());
    let c = code.as_bytes();
    h[0x150..0x150 + c.len().min(16)].copy_from_slice(&c[..c.len().min(16)]);
    let mut parts = Vec::new();
    if no_crypto {
        h[0x188 + 7] = 0x04;
        h[0x1A0..0x1A4].copy_from_slice(&le32((EXEFS_AT / 0x200) as u32));
        h[0x1A4..0x1A8].copy_from_slice(&le32(0x30));
        let mut table = vec![0u8; 0x200];
        table[..5].copy_from_slice(b".code");
        table[12..16].copy_from_slice(&le32(0x200));
        table[0x10..0x14].copy_from_slice(b"icon");
        table[0x18..0x1C].copy_from_slice(&le32(EXEFS_ICON as u32));
        table[0x1C..0x20].copy_from_slice(&le32(0x36C0));
        parts.push((EXEFS_AT, table));
        parts.push((EXEFS_AT + 0x200 + EXEFS_ICON, smdh("Test Game")));
    }
    parts.insert(0, (0, h));
    parts
}

/// A bare NCCH (`.cxi`).
pub fn ncch(code: &str, tid: u64, no_crypto: bool) -> SparseAt {
    let mut s = SparseAt::new(0x10_0000);
    for (o, p) in ncch_parts(code, tid, no_crypto) {
        s.put(o, &p);
    }
    s
}

/// An NCSD cartridge image (`.3ds`, `.cci`): `NCSD` at 0x100, media id
/// `tid`, partition 0 at media unit 0x20 holding [`ncch_parts`].
pub fn ncsd(code: &str, tid: u64, no_crypto: bool) -> SparseAt {
    let mut head = vec![0u8; 0x200];
    head[0x100..0x104].copy_from_slice(b"NCSD");
    head[0x104..0x108].copy_from_slice(&le32((CTR_CART_LEN / 0x200) as u32));
    head[0x108..0x110].copy_from_slice(&tid.to_le_bytes());
    head[0x120..0x124].copy_from_slice(&le32((NCSD_P0 / 0x200) as u32));
    head[0x124..0x128].copy_from_slice(&le32(0x8000));
    let mut s = SparseAt::new(CTR_CART_LEN);
    s.put(0, &head);
    for (o, p) in ncch_parts(code, tid, no_crypto) {
        s.put(NCSD_P0 + o, &p);
    }
    s
}

/// Where the sections of [`cia`] are: the ticket `(offset, size)`, the
/// TMD and content 0.
pub const CIA_TICKET: (u64, u64) = (0x2A40, 0x350);
pub const CIA_TMD: u64 = 0x2DC0;
pub const CIA_CONTENT: u64 = 0x3900;

/// A CIA (3dbrew «CIA»): header 0x2020, certificate chain 0xA00, ticket
/// 0x350 (filled with `0xEE`), TMD with title id `tid`, version 1040 and
/// one content whose type is encrypted when `encrypted`, content 0 of
/// 1 MiB (an NCCH with product code `CTR-P-EKJA` when clear, `0xCD`
/// bytes when encrypted), and a meta section with [`smdh`]`("Test Game")`
/// when `with_meta`.
pub fn cia(tid: u64, encrypted: bool, with_meta: bool) -> SparseAt {
    cia_with_code(tid, "CTR-P-EKJA", encrypted, with_meta)
}

/// A [`cia`] whose clear content 0 carries the product code `code`
/// (region letter variants: `CTR-P-AXXE`, `CTR-P-AXXP`…).
pub fn cia_with_code(tid: u64, code: &str, encrypted: bool, with_meta: bool) -> SparseAt {
    const CONTENT: u64 = 0x10_0000;
    let meta_len: u32 = if with_meta { 0x400 + 0x36C0 } else { 0 };
    let mut head = Vec::new();
    head.extend(le32(0x2020));
    head.extend([0u8; 4]); // type, version
    head.extend(le32(0xA00));
    head.extend(le32(CIA_TICKET.1 as u32));
    head.extend(le32(0xB34));
    head.extend(le32(meta_len));
    head.extend(CONTENT.to_le_bytes());
    let mut tmd = vec![0u8; 0xB34];
    tmd[..4].copy_from_slice(&be32(0x0001_0004));
    tmd[0x140..0x14A].copy_from_slice(b"Root-CA000");
    tmd[0x18C..0x194].copy_from_slice(&tid.to_be_bytes());
    tmd[0x1DC..0x1DE].copy_from_slice(&1040u16.to_be_bytes());
    tmd[0x1DE..0x1E0].copy_from_slice(&1u16.to_be_bytes());
    tmd[0xB04 + 6..0xB04 + 8].copy_from_slice(&u16::from(encrypted).to_be_bytes());
    let meta_off = CIA_CONTENT + CONTENT;
    let mut s = SparseAt::new(meta_off + u64::from(meta_len));
    s.put(0, &head)
        .put(CIA_TICKET.0, &vec![0xEE; CIA_TICKET.1 as usize])
        .put(CIA_TMD, &tmd);
    if encrypted {
        s.put(CIA_CONTENT, &[0xCD; 0x200]);
    } else {
        for (o, p) in ncch_parts(code, tid, false) {
            s.put(CIA_CONTENT + o, &p);
        }
    }
    if with_meta {
        s.put(meta_off + 0x400, &smdh("Test Game"));
    }
    s
}

/// A 3DSX (3dbrew «3DSX Format») with an extended header pointing at
/// [`smdh`]`(title)` at 0x100.
pub fn dsx_with_smdh(title: &str) -> SparseAt {
    let mut head = Vec::from(*b"3DSX");
    head.extend(0x2Cu16.to_le_bytes()); // header size
    head.extend(0x0Cu16.to_le_bytes()); // relocation header size
    head.extend([0u8; 0x18]); // version, flags, segment sizes
    head.extend(le32(0x100)); // SMDH offset
    head.extend(le32(0x36C0)); // SMDH size
    head.extend(le32(0)); // RomFS offset
    let mut s = SparseAt::new(0x100 + 0x36C0 + 0x1000);
    s.put(0, &head).put(0x100, &smdh(title));
    s
}

/// An Azahar `Z3DS` file (`file_derived.h`) around the first 128 KiB of
/// `inner`: the 0x20-byte header with `underlying`, 0x10 bytes of
/// metadata, then one zstd frame.
pub fn z3ds(underlying: &[u8; 4], inner: &SparseAt) -> SparseAt {
    let n = inner.len.min(0x2_0000) as usize;
    let mut plain = vec![0u8; n];
    let mut copy = inner.clone();
    copy.read_at(0, &mut plain).expect("in memory");
    let frame =
        ruzstd::encoding::compress_to_vec(&plain[..], ruzstd::encoding::CompressionLevel::Fastest);
    let mut h = Vec::from(*b"Z3DS");
    h.extend(underlying);
    h.extend([1, 0]);
    h.extend(0x20u16.to_le_bytes());
    h.extend(le32(0x10));
    h.extend((frame.len() as u64).to_le_bytes());
    h.extend(inner.len.to_le_bytes());
    let mut s = SparseAt::new(0x30 + frame.len() as u64);
    s.put(0, &h).put(0x30, &frame);
    s
}

// ---------------------------------------------------------------------
// Nintendo Wii U and ZArchive (spec §8.2). Synthetic data only.
// ---------------------------------------------------------------------

/// A Wii U `meta.xml` (wiiubrew «meta.xml») with a BOM, the fields the
/// reader uses and a two-line `longname_en`, as the console writes it.
pub fn meta_xml(title_id: &str, product: &str, name: &str) -> String {
    format!(
        "\u{FEFF}<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <menu type=\"complex\" access=\"777\">\n  \
         <version type=\"unsignedInt\" length=\"4\">32</version>\n  \
         <product_code type=\"string\" length=\"32\">{product}</product_code>\n  \
         <company_code type=\"string\" length=\"8\">0001</company_code>\n  \
         <title_version type=\"unsignedInt\" length=\"4\">0</title_version>\n  \
         <title_id type=\"hexBinary\" length=\"8\">{title_id}</title_id>\n  \
         <longname_ja type=\"string\" length=\"512\">ゲーム</longname_ja>\n  \
         <longname_en type=\"string\" length=\"512\">{name}\n(Test)</longname_en>\n  \
         <shortname_en type=\"string\" length=\"256\">Short</shortname_en>\n\
         </menu>\n"
    )
}

/// A Wii U `code/app.xml` (wiiubrew «app.xml»).
pub fn app_xml(title_id: &str) -> String {
    format!(
        "\u{FEFF}<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <app type=\"complex\" access=\"777\">\n  \
         <version type=\"unsignedInt\" length=\"4\">14</version>\n  \
         <title_id type=\"hexBinary\" length=\"8\">{title_id}</title_id>\n  \
         <title_version type=\"hexBinary\" length=\"2\">0010</title_version>\n\
         </app>\n"
    )
}

/// A decrypted (loadiine) Wii U title folder in `dir`: `code/app.xml`,
/// `code/game.rpx` (64 bytes), `content/x.bin`, `meta/meta.xml` and the
/// 18-byte header of `meta/iconTex.tga`. Mtimes pinned.
pub fn wiiu_folder(dir: &std::path::Path, title_id: &str, product: &str, name: &str) {
    let mut rpx = vec![0u8; 64];
    rpx[..9].copy_from_slice(&[0x7F, b'E', b'L', b'F', 1, 2, 1, 0xCA, 0xFE]);
    let mut tga = vec![0u8; 18];
    tga[2] = 2;
    let files: [(&str, Vec<u8>); 5] = [
        ("code/app.xml", app_xml(title_id).into_bytes()),
        ("code/game.rpx", rpx),
        ("content/x.bin", vec![0u8; 100]),
        (
            "meta/meta.xml",
            meta_xml(title_id, product, name).into_bytes(),
        ),
        ("meta/iconTex.tga", tga),
    ];
    for (i, (rel, bytes)) in files.iter().enumerate() {
        let path = rel.split('/').fold(dir.to_path_buf(), |p, c| p.join(c));
        std::fs::create_dir_all(path.parent().expect("has a parent")).expect("fixture dir");
        std::fs::write(&path, bytes).expect("fixture file");
        crate::dedupe::testing::pin_mtime(&path, i as u64);
    }
}

/// A TMD head (3dbrew/wiiubrew «Title metadata»): RSA-2048 signature type,
/// title id `tid` at 0x18C, version 32 at 0x1DC, one content.
pub fn tmd(tid: u64) -> Vec<u8> {
    tmd_signed(0x0001_0004, tid, 32)
}

/// The signature and padding length before a TMD header, by signature
/// type (3dbrew «Certificates»): RSA-4096, RSA-2048, ECDSA, HMAC, with
/// SHA-1 (`0x1000x`) or SHA-256 (`0x1000x + 3`). `None` for any other.
pub fn tmd_header_at(sig_type: u32) -> Option<usize> {
    Some(match sig_type {
        0x0001_0000 | 0x0001_0003 => 4 + 0x200 + 0x3C,
        0x0001_0001 | 0x0001_0004 => 4 + 0x100 + 0x3C,
        0x0001_0002 | 0x0001_0005 => 4 + 0x3C + 0x40,
        0x0001_0006 => 4 + 0x14 + 0x28,
        _ => return None,
    })
}

/// A TMD head signed with `sig_type`: title id `tid` at header + 0x4C,
/// `version` at header + 0x9C, one content. An unknown signature type
/// lays the header out as RSA-2048 does.
pub fn tmd_signed(sig_type: u32, tid: u64, version: u16) -> Vec<u8> {
    let at = tmd_header_at(sig_type).unwrap_or(0x140);
    let mut t = vec![0u8; at + 0x9C4 + 0x30];
    t[..4].copy_from_slice(&be32(sig_type));
    t[at..at + 10].copy_from_slice(b"Root-CA000");
    t[at + 0x4C..at + 0x54].copy_from_slice(&tid.to_be_bytes());
    t[at + 0x9C..at + 0x9E].copy_from_slice(&version.to_be_bytes());
    t[at + 0x9E..at + 0xA0].copy_from_slice(&1u16.to_be_bytes());
    t
}

/// A Cafe OS ELF head (decaf-emu `cafe_loader_rpl.h`): ELF32, big-endian,
/// OSABI `0xCA` and ABI version `abi` (`0xFE` for an RPX or RPL), PowerPC.
pub fn rpx(abi: u8) -> Vec<u8> {
    let mut h = vec![0u8; 0x400];
    h[..9].copy_from_slice(&[0x7F, b'E', b'L', b'F', 1, 2, 1, 0xCA, abi]);
    h[0x10..0x12].copy_from_slice(&0xFE01u16.to_be_bytes());
    h[0x12..0x14].copy_from_slice(&20u16.to_be_bytes());
    h
}

/// A NUS download folder in `dir`: `title.tmd` for `tid`, `title.tik`
/// (filled with `0xEE`, never read) and one encrypted `00000000.app`.
pub fn nus_folder(dir: &std::path::Path, tid: u64) {
    std::fs::create_dir_all(dir).expect("fixture dir");
    let files: [(&str, Vec<u8>); 3] = [
        ("title.tmd", tmd(tid)),
        ("title.tik", vec![0xEE; 0x350]),
        ("00000000.app", vec![0xCD; 0x200]),
    ];
    for (i, (name, bytes)) in files.iter().enumerate() {
        let path = dir.join(name);
        std::fs::write(&path, bytes).expect("fixture file");
        crate::dedupe::testing::pin_mtime(&path, i as u64);
    }
}

/// A WUX image (Cemu `wud.h`): `WUX0`, `2E D0 99 10`, sector size 0x8000,
/// uncompressed size 23 GiB, the index table at 0x20 (sector 0 is stored
/// sector 0), the sector array at the next sector boundary.
pub fn wux() -> SparseAt {
    const SECTOR: u64 = 0x8000;
    const SIZE: u64 = 0x5_D3A0_0000;
    let sectors = SIZE.div_ceil(SECTOR);
    let array = (0x20 + 4 * sectors).next_multiple_of(SECTOR);
    let mut h = Vec::from(*b"WUX0");
    h.extend([0x2E, 0xD0, 0x99, 0x10]);
    h.extend(le32(SECTOR as u32));
    h.extend([0u8; 4]);
    h.extend(SIZE.to_le_bytes());
    h.extend([0u8; 8]);
    let mut s = SparseAt::new(array + 64 * SECTOR);
    s.put(0, &h).put(0x20, &le32(0));
    s
}

/// A ZArchive (Exzap/ZArchive layout, see `consoles::zarchive`) holding
/// `files` (`/`-separated paths), written like `zarchivewriter.cpp`: data
/// in 64 KiB blocks, each zstd-compressed (stored when that is not
/// smaller), padding to 8, offset records, names, the breadth-first tree
/// with children sorted case-insensitively, empty meta sections and the
/// footer (zero hash).
pub fn zarchive(files: &[(&str, &[u8])]) -> SparseAt {
    use std::collections::BTreeMap as Map;
    enum T {
        Dir(Map<String, (String, T)>),
        File(u64, u64),
    }
    const BLOCK: usize = 64 << 10;
    let mut stream: Vec<u8> = Vec::new();
    let mut root = T::Dir(Map::new());
    for (path, bytes) in files {
        let offset = stream.len() as u64;
        stream.extend_from_slice(bytes);
        let parts: Vec<&str> = path.split('/').collect();
        let mut at = &mut root;
        for (k, part) in parts.iter().enumerate() {
            let T::Dir(children) = at else {
                panic!("a file is used as a folder")
            };
            let leaf = k + 1 == parts.len();
            at = &mut children
                .entry(part.to_ascii_lowercase())
                .or_insert_with(|| {
                    let node = if leaf {
                        T::File(offset, bytes.len() as u64)
                    } else {
                        T::Dir(Map::new())
                    };
                    ((*part).to_owned(), node)
                })
                .1;
        }
    }
    stream.resize(stream.len().next_multiple_of(BLOCK).max(BLOCK), 0);
    let mut out: Vec<u8> = Vec::new();
    let mut records: Vec<u8> = Vec::new();
    for (i, block) in stream.chunks(BLOCK).enumerate() {
        let z =
            ruzstd::encoding::compress_to_vec(block, ruzstd::encoding::CompressionLevel::Fastest);
        let stored = if z.len() < BLOCK { z } else { block.to_vec() };
        if i % 16 == 0 {
            records.extend((out.len() as u64).to_be_bytes());
            records.extend([0u8; 32]);
        }
        let at = records.len() - 32 + (i % 16) * 2;
        records[at..at + 2].copy_from_slice(&((stored.len() - 1) as u16).to_be_bytes());
        out.extend(stored);
    }
    let data = (0u64, out.len() as u64);
    out.resize(out.len().next_multiple_of(8), 0);
    let recs = (out.len() as u64, records.len() as u64);
    out.extend(&records);
    // Breadth-first order, root first.
    let mut order: Vec<(&str, &T)> = vec![("", &root)];
    let mut starts: Vec<u32> = Vec::new();
    let mut i = 0;
    while i < order.len() {
        let node = order[i].1;
        starts.push(order.len() as u32);
        if let T::Dir(children) = node {
            for (name, child) in children.values() {
                order.push((name.as_str(), child));
            }
        }
        i += 1;
    }
    let mut names: Vec<u8> = Vec::new();
    let mut name_at: Vec<u32> = Vec::new();
    for (name, _) in &order {
        name_at.push(names.len() as u32);
        assert!(name.len() < 0x80, "short names only");
        names.push(name.len() as u8);
        names.extend(name.as_bytes());
    }
    let names_sec = (out.len() as u64, names.len() as u64);
    out.extend(&names);
    let tree_at = out.len() as u64;
    for (k, (_, node)) in order.iter().enumerate() {
        let name = if k == 0 { 0x7FFF_FFFF } else { name_at[k] };
        match node {
            T::Dir(children) => {
                out.extend(be32(name));
                out.extend(be32(starts[k]));
                out.extend(be32(children.len() as u32));
                out.extend(be32(0));
            }
            T::File(off, size) => {
                out.extend(be32(name | 0x8000_0000));
                out.extend(be32(*off as u32));
                out.extend(be32(*size as u32));
                out.extend(be32(
                    (((*size >> 32) as u32) << 16) | ((*off >> 32) as u32 & 0xFFFF),
                ));
            }
        }
    }
    let tree = (tree_at, out.len() as u64 - tree_at);
    let meta = out.len() as u64;
    let total = meta + 0x90;
    for (o, sz) in [data, recs, names_sec, tree, (meta, 0), (meta, 0)] {
        out.extend(o.to_be_bytes());
        out.extend(sz.to_be_bytes());
    }
    out.extend([0u8; 32]);
    out.extend(total.to_be_bytes());
    out.extend(be32(0x61BF_3A01));
    out.extend(be32(0x169F_52D6));
    let mut s = SparseAt::new(out.len() as u64);
    s.put(0, &out);
    s
}

/// A Cemu `.wua` holding a base game (`0005000010145d00_v0`) and its
/// update (`0005000e10145d00_v32`), each with `meta/meta.xml`.
pub fn wua() -> SparseAt {
    let base = meta_xml("0005000010145D00", "WUP-P-ARDP", "Super Mario 3D World");
    let update = meta_xml("0005000E10145D00", "WUP-P-ARDP", "Super Mario 3D World");
    zarchive(&[
        (
            "0005000010145d00_v0/code/app.xml",
            app_xml("0005000010145D00").as_bytes(),
        ),
        ("0005000010145d00_v0/meta/meta.xml", base.as_bytes()),
        ("0005000e10145d00_v32/meta/meta.xml", update.as_bytes()),
    ])
}

// ---------------------------------------------------------------------
// Nintendo Switch (spec §8.3). Synthetic tables only: no NCA, ticket or
// key byte of a real title; entry bodies are filler.
// ---------------------------------------------------------------------

/// A partition table (`PFS0` with 0x18-byte entries, `HFS0` with 0x40)
/// of `entries` at `at` in `s`; the bodies follow the string table (padded
/// to 0x20) and their ranges are recorded in `s.entries`. Returns the end.
fn partition(
    s: &mut SparseAt,
    at: u64,
    magic: &[u8; 4],
    entry: usize,
    entries: &[(&str, &[u8])],
) -> u64 {
    let mut strings = Vec::new();
    let mut name_offs = Vec::new();
    for (name, _) in entries {
        name_offs.push(strings.len() as u32);
        strings.extend_from_slice(name.as_bytes());
        strings.push(0);
    }
    let header = 0x10 + entry * entries.len();
    while !(header + strings.len()).is_multiple_of(0x20) {
        strings.push(0);
    }
    let mut h = Vec::from(*magic);
    h.extend(le32(entries.len() as u32));
    h.extend(le32(strings.len() as u32));
    h.extend(le32(0));
    let data = at + (header + strings.len()) as u64;
    let first = s.entries.len();
    let mut off = 0u64;
    for ((_, body), name_off) in entries.iter().zip(&name_offs) {
        let mut e = vec![0u8; entry];
        e[..8].copy_from_slice(&off.to_le_bytes());
        e[8..16].copy_from_slice(&(body.len() as u64).to_le_bytes());
        e[16..20].copy_from_slice(&le32(*name_off));
        h.extend(e);
        s.entries.push(data + off..data + off + body.len() as u64);
        off += body.len() as u64;
    }
    h.extend(strings);
    s.put(at, &h);
    for (i, (_, body)) in entries.iter().enumerate() {
        let start = s.entries[first + i].start;
        s.put(start, body);
    }
    data + off
}

/// An NSP: a `PFS0` of `entries` (name, body), nothing else.
pub fn nsp(entries: &[(&str, &[u8])]) -> SparseAt {
    let mut s = SparseAt::new(0);
    s.len = u64::MAX;
    let end = partition(&mut s, 0, b"PFS0", 0x18, entries);
    s.len = end;
    s
}

/// An NSZ: an NSP whose NCAs are `.ncz` entries.
pub fn nsz(entries: &[(&str, &[u8])]) -> SparseAt {
    nsp(entries)
}

/// Start of the root HFS0 of [`xci`] (as in real dumps).
pub const XCI_HFS0: u64 = 0xF000;
/// The encrypted gamecard info of the card header (never read).
pub const XCI_CARD_INFO: (u64, u64) = (0x190, 0x70);

/// An XCI: a card header (`HEAD` at 0x100, the root HFS0 address at 0x130
/// and its size at 0x138, filler where the encrypted gamecard info is)
/// and a root HFS0 whose entries are `names`, each a 0x200-byte filler
/// body. `s.entries` holds the bodies' ranges.
pub fn xci(names: &[&str]) -> SparseAt {
    let mut s = SparseAt::new(u64::MAX);
    let mut head = vec![0u8; 0x200];
    head[..0x100].fill(0x5A);
    head[0x100..0x104].copy_from_slice(b"HEAD");
    head[0x10D] = 0xE0;
    head[0x130..0x138].copy_from_slice(&XCI_HFS0.to_le_bytes());
    head[0x190..0x200].fill(0xC3);
    let body = [0xA5u8; 0x200];
    let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, &body[..])).collect();
    let end = partition(&mut s, XCI_HFS0, b"HFS0", 0x40, &entries);
    let size = 0x10 + 0x40 * names.len() as u64;
    head[0x138..0x140].copy_from_slice(&size.to_le_bytes());
    s.put(0, &head);
    s.len = end.max(0x1_0000);
    s
}

/// An NSP whose PFS0 lists `names`, each a 0x200-byte filler body (no
/// ticket, no `cnmt.xml` unless named): the NCA-ids-by-name case (D6).
pub fn nsp_pfs0(names: &[&str]) -> SparseAt {
    let body = [0x55u8; 0x200];
    let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, &body[..])).collect();
    nsp(&entries)
}

/// An XCI whose root HFS0 holds `update`, `normal` and `secure`, the
/// `secure` body being an HFS0 of `names` (each a 0x200-byte filler NCA
/// body). `s.entries` holds the three root bodies' ranges, then the secure
/// entries' bodies (adjustments D6).
pub fn xci_with_secure(names: &[&str]) -> SparseAt {
    let body = [0xA5u8; 0x200];
    let mut inner = SparseAt::new(u64::MAX);
    let inner_entries: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, &body[..])).collect();
    let inner_end = partition(&mut inner, 0, b"HFS0", 0x40, &inner_entries);
    inner.len = inner_end;
    let secure = inner.bytes();
    let mut s = SparseAt::new(u64::MAX);
    let mut head = vec![0u8; 0x200];
    head[..0x100].fill(0x5A);
    head[0x100..0x104].copy_from_slice(b"HEAD");
    head[0x10D] = 0xE0;
    head[0x130..0x138].copy_from_slice(&XCI_HFS0.to_le_bytes());
    head[0x190..0x200].fill(0xC3);
    let root: Vec<(&str, &[u8])> = vec![
        ("update", &body[..]),
        ("normal", &body[..]),
        ("secure", &secure[..]),
    ];
    let end = partition(&mut s, XCI_HFS0, b"HFS0", 0x40, &root);
    head[0x138..0x140].copy_from_slice(&(0x10u64 + 0x40 * 3).to_le_bytes());
    s.put(0, &head);
    let at = s.entries[2].start;
    s.entries
        .extend(inner.entries.iter().map(|r| at + r.start..at + r.end));
    s.len = end.max(0x1_0000);
    s
}

/// Where [`nro`] puts its asset section (the NRO's own size).
pub const NRO_SIZE: u64 = 0x1000;
/// Offset of the NACP's `DisplayVersion` (switchbrew «NACP»).
const NACP_DISPLAY_VERSION: usize = 0x3060;
const NACP_LEN: usize = 0x4000;

/// A homebrew NRO (switchbrew «NRO»): `NRO0` at 0x10, its size at 0x18,
/// then an `ASET` asset section with `icon` (when not empty) and a NACP
/// whose first language entry is empty and the second holds `title`, with
/// `DisplayVersion` = `version`.
pub fn nro(title: &str, version: &str, icon: &[u8]) -> SparseAt {
    let mut s = SparseAt::new(u64::MAX);
    let mut h = vec![0u8; 0x20];
    h[0x10..0x14].copy_from_slice(b"NRO0");
    h[0x18..0x1C].copy_from_slice(&le32(NRO_SIZE as u32));
    s.put(0, &h);
    let mut aset = vec![0u8; 0x38];
    aset[..4].copy_from_slice(b"ASET");
    let icon_at = 0x38u64;
    let nacp_at = icon_at + icon.len() as u64;
    if !icon.is_empty() {
        aset[0x08..0x10].copy_from_slice(&icon_at.to_le_bytes());
        aset[0x10..0x18].copy_from_slice(&(icon.len() as u64).to_le_bytes());
    }
    aset[0x18..0x20].copy_from_slice(&nacp_at.to_le_bytes());
    aset[0x20..0x28].copy_from_slice(&(NACP_LEN as u64).to_le_bytes());
    s.put(NRO_SIZE, &aset);
    if !icon.is_empty() {
        s.put(NRO_SIZE + icon_at, icon);
    }
    let mut nacp = vec![0u8; NACP_LEN];
    nacp[0x300..0x300 + title.len()].copy_from_slice(title.as_bytes());
    nacp[NACP_DISPLAY_VERSION..NACP_DISPLAY_VERSION + version.len()]
        .copy_from_slice(version.as_bytes());
    s.put(NRO_SIZE + nacp_at, &nacp);
    s.len = NRO_SIZE + nacp_at + NACP_LEN as u64;
    s
}

/// A Switch executable (`NSO0` at 0) of a game's ExeFS.
pub fn nso() -> SparseAt {
    let mut s = SparseAt::new(0x100);
    s.put(0, b"NSO0");
    s
}

/// A source that panics on any read touching one of `ranges` (D1, D6
/// tests: a ticket, an NCA body, the XCI gamecard info).
pub struct PanicOn<'a> {
    pub inner: &'a mut dyn ReadAt,
    pub ranges: Vec<std::ops::Range<u64>>,
}

impl ReadAt for PanicOn<'_> {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let end = offset.saturating_add(buf.len() as u64);
        for r in &self.ranges {
            assert!(
                !(offset < r.end && r.start < end),
                "read {offset:#x}..{end:#x} touches the forbidden {r:?}"
            );
        }
        self.inner.read_at(offset, buf)
    }
}

// ---------------------------------------------------------------------
// PS3 and PS Vita (spec §8.4). Synthetic metadata only.
// ---------------------------------------------------------------------

/// A `PARAM.SFO` (psdevwiki layout) with `texts` as UTF-8 values
/// (`fmt` 0x0204, NUL-terminated, padded to 4) in this order, then
/// `PARENTAL_LEVEL` = 5 as a u32 (`fmt` 0x0404).
pub fn param_sfo(texts: &[(&str, &str)]) -> Vec<u8> {
    param_sfo_with(texts, &[])
}

/// [`param_sfo`] plus `ints` as u32 values (`fmt` 0x0404, stored bytes
/// `04 04`) after the texts and before `PARENTAL_LEVEL`.
pub fn param_sfo_with(texts: &[(&str, &str)], ints: &[(&str, u32)]) -> Vec<u8> {
    let mut keys = Vec::new();
    let mut data = Vec::new();
    // (key offset, fmt, len, max len, data offset)
    let mut table: Vec<(u16, u16, u32, u32, u32)> = Vec::new();
    for (key, value) in texts {
        let key_off = keys.len() as u16;
        keys.extend_from_slice(key.as_bytes());
        keys.push(0);
        let len = value.len() as u32 + 1;
        let max = len.next_multiple_of(4);
        let off = data.len() as u32;
        data.extend_from_slice(value.as_bytes());
        data.resize(data.len() + (max - len + 1) as usize, 0);
        table.push((key_off, 0x0204, len, max, off));
    }
    for (key, value) in ints {
        let key_off = keys.len() as u16;
        keys.extend_from_slice(key.as_bytes());
        keys.push(0);
        table.push((key_off, 0x0404, 4, 4, data.len() as u32));
        data.extend_from_slice(&value.to_le_bytes());
    }
    let key_off = keys.len() as u16;
    keys.extend_from_slice(b"PARENTAL_LEVEL\0");
    table.push((key_off, 0x0404, 4, 4, data.len() as u32));
    data.extend_from_slice(&5u32.to_le_bytes());
    keys.resize(keys.len().next_multiple_of(4), 0);
    let key_start = 0x14 + 16 * table.len();
    let data_start = key_start + keys.len();
    let mut out = Vec::new();
    out.extend_from_slice(b"\0PSF");
    out.extend_from_slice(&0x0101u32.to_le_bytes());
    out.extend_from_slice(&(key_start as u32).to_le_bytes());
    out.extend_from_slice(&(data_start as u32).to_le_bytes());
    out.extend_from_slice(&(table.len() as u32).to_le_bytes());
    for (k, fmt, len, max, off) in table {
        out.extend_from_slice(&k.to_le_bytes());
        out.extend_from_slice(&fmt.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&max.to_le_bytes());
        out.extend_from_slice(&off.to_le_bytes());
    }
    out.extend(keys);
    out.extend(data);
    out
}

/// The `PARAM.SFO` of a PS3 title.
pub fn ps3_sfo(title_id: &str, category: &str) -> Vec<u8> {
    param_sfo(&[
        ("APP_VER", "01.00"),
        ("CATEGORY", category),
        ("TITLE", "Test Game"),
        ("TITLE_ID", title_id),
        ("VERSION", "01.00"),
    ])
}

/// The `param.sfo` of a PS Vita title (category `gd`, two-line title).
pub fn vita_sfo(title_id: &str) -> Vec<u8> {
    param_sfo(&[
        ("APP_VER", "01.02"),
        ("CATEGORY", "gd"),
        (
            "CONTENT_ID",
            &format!("EP0001-{title_id}_00-0000000000000000"),
        ),
        ("TITLE", "Test\nGame"),
        ("TITLE_ID", title_id),
    ])
}

/// Writes `files` under `dir`, mtimes pinned in order.
fn write_tree(dir: &std::path::Path, files: &[(&str, Vec<u8>)]) {
    for (i, (rel, bytes)) in files.iter().enumerate() {
        let path = rel.split('/').fold(dir.to_path_buf(), |p, c| p.join(c));
        std::fs::create_dir_all(path.parent().expect("has a parent")).expect("fixture dir");
        std::fs::write(&path, bytes).expect("fixture file");
        crate::dedupe::testing::pin_mtime(&path, i as u64);
    }
}

/// A PS3 JB folder: `PS3_DISC.SFB`, `PS3_GAME/PARAM.SFO`, an icon and
/// `PS3_GAME/USRDIR/EBOOT.BIN`.
pub fn ps3_jb(dir: &std::path::Path, title_id: &str, category: &str) {
    write_tree(
        dir,
        &[
            ("PS3_DISC.SFB", b".SFB".to_vec()),
            ("PS3_GAME/PARAM.SFO", ps3_sfo(title_id, category)),
            ("PS3_GAME/ICON0.PNG", vec![0x89, b'P', b'N', b'G']),
            ("PS3_GAME/USRDIR/EBOOT.BIN", vec![0u8; 64]),
        ],
    );
}

/// A PS3 HDD/PSN folder: `PARAM.SFO`, `ICON0.PNG`, `USRDIR/EBOOT.BIN`.
pub fn ps3_hdd(dir: &std::path::Path, title_id: &str, category: &str) {
    write_tree(
        dir,
        &[
            ("PARAM.SFO", ps3_sfo(title_id, category)),
            ("ICON0.PNG", vec![0x89, b'P', b'N', b'G']),
            ("USRDIR/EBOOT.BIN", vec![0u8; 64]),
        ],
    );
}

/// A decrypted PS Vita app folder: `eboot.bin`, `sce_sys/param.sfo`,
/// `sce_sys/icon0.png` and the licence `sce_sys/package/work.bin`.
pub fn vita_app(dir: &std::path::Path, title_id: &str) {
    write_tree(
        dir,
        &[
            ("eboot.bin", vec![0u8; 64]),
            ("sce_sys/param.sfo", vita_sfo(title_id)),
            ("sce_sys/icon0.png", vec![0x89, b'P', b'N', b'G']),
            ("sce_sys/package/work.bin", vec![0x77; 512]),
        ],
    );
}

/// An 8×8 opaque PNG (synthetic, a flat colour).
pub fn png_8x8() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([0x20, 0x40, 0x80, 0xFF]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .expect("png fixture");
    out.into_inner()
}

/// A PS4 `param.sfo` (systems batch 3 D5, D7): texts `APP_VER`,
/// `CATEGORY`, `CONTENT_ID`, `TITLE`, `TITLE_ID`, `VERSION` and the
/// integers `APP_TYPE` and `PUBTOOLVER`, the keys LibOrbisPkg writes.
/// An empty `category` is left out.
pub fn ps4_sfo(title_id: &str, category: &str, content_id: &str, app_type: u32) -> Vec<u8> {
    let mut texts = vec![("APP_VER", "01.09")];
    if !category.is_empty() {
        texts.push(("CATEGORY", category));
    }
    texts.extend([
        ("CONTENT_ID", content_id),
        ("TITLE", "Test Game"),
        ("TITLE_ID", title_id),
        ("VERSION", "01.00"),
    ]);
    param_sfo_with(
        &texts,
        &[("APP_TYPE", app_type), ("PUBTOOLVER", 0x0289_0000)],
    )
}

/// A decrypted PS4 app folder: `eboot.bin` (64 zero bytes: never
/// opened), `sce_sys/param.sfo` ([`ps4_sfo`], `APP_TYPE` 1),
/// `sce_sys/icon0.png` (8×8 PNG) and the licence `sce_sys/license.dat`
/// (8 bytes); mtimes pinned.
pub fn ps4_app(dir: &std::path::Path, title_id: &str, category: &str, content_id: &str) {
    write_tree(
        dir,
        &[
            ("eboot.bin", vec![0u8; 64]),
            (
                "sce_sys/param.sfo",
                ps4_sfo(title_id, category, content_id, 1),
            ),
            ("sce_sys/icon0.png", png_8x8()),
            ("sce_sys/license.dat", vec![0x4C; 8]),
        ],
    );
}

/// Writes one file of a folder fixture (`rel` with `/`), mtime pinned.
pub fn put_file(dir: &std::path::Path, rel: &str, bytes: &[u8]) {
    write_tree(dir, &[(rel, bytes.to_vec())]);
}

/// LBAs of [`ps3_iso`]: root, `PS3_GAME`, `PARAM.SFO`, `PS3_DISC.SFB`,
/// `ICON0.PNG`.
pub const PS3_ISO_LBAS: [u32; 5] = [20, 21, 22, 23, 24];

/// A 25 GB PS3 disc image (sparse): an ISO 9660 PVD with system and
/// volume id `PS3VOLUME`, a root holding `PS3_DISC.SFB` and `PS3_GAME/`,
/// which holds `ICON0.PNG` and `PARAM.SFO` = `sfo`.
pub fn ps3_iso_with(sfo: &[u8]) -> SparseAt {
    use crate::identify::sniff::fixtures::dir_record;
    const S: u64 = 2048;
    let [root, game, param, sfb, icon] = PS3_ISO_LBAS;
    let mut s = SparseAt::new(25_025_314_816);
    let mut pvd = vec![0u8; 2048];
    pvd[0] = 1;
    pvd[1..6].copy_from_slice(b"CD001");
    pvd[6] = 1;
    pvd[8..72].fill(b' ');
    pvd[8..17].copy_from_slice(b"PS3VOLUME");
    pvd[40..49].copy_from_slice(b"PS3VOLUME");
    dir_record(&mut pvd[156..190], root, 2048, b"\0");
    pvd[156 + 25] = 0x02;
    s.put(16 * S, &pvd);
    let mut end = vec![0u8; 2048];
    end[0] = 255;
    end[1..6].copy_from_slice(b"CD001");
    s.put(17 * S, &end);
    let dir = |records: &[(u32, u32, &[u8], bool)]| {
        let mut d = vec![0u8; 2048];
        let mut at = 0;
        for &(lba, size, name, is_dir) in records {
            let n = dir_record(&mut d[at..], lba, size, name);
            if is_dir {
                d[at + 25] = 0x02;
            }
            at += n;
        }
        d
    };
    s.put(
        u64::from(root) * S,
        &dir(&[
            (root, 2048, b"\0", true),
            (root, 2048, b"\x01", true),
            (sfb, 4, b"PS3_DISC.SFB;1", false),
            (game, 2048, b"PS3_GAME", true),
        ]),
    );
    s.put(
        u64::from(game) * S,
        &dir(&[
            (game, 2048, b"\0", true),
            (root, 2048, b"\x01", true),
            (icon, 4, b"ICON0.PNG;1", false),
            (param, sfo.len() as u32, b"PARAM.SFO;1", false),
        ]),
    );
    s.put(u64::from(param) * S, sfo);
    s.put(u64::from(sfb) * S, b".SFB");
    s.put(u64::from(icon) * S, &[0x89, b'P', b'N', b'G']);
    s
}

/// [`ps3_iso_with`] a disc-game `PARAM.SFO` for `title_id`.
pub fn ps3_iso(title_id: &str) -> SparseAt {
    ps3_iso_with(&ps3_sfo(title_id, "DG"))
}

/// A PKG head (psdevwiki «PKG files»): magic `7F 50 4B 47`, revision
/// 0x8000 (retail), `kind` (1 PS3, 2 PSP/Vita) at 6, `content_id` at
/// 0x30; the encrypted body is filler.
pub fn pkg(kind: u16, content_id: &str) -> SparseAt {
    let mut h = vec![0u8; 0xC0];
    h[..4].copy_from_slice(&[0x7F, b'P', b'K', b'G']);
    h[4..6].copy_from_slice(&0x8000u16.to_be_bytes());
    h[6..8].copy_from_slice(&kind.to_be_bytes());
    h[0x30..0x30 + content_id.len()].copy_from_slice(content_id.as_bytes());
    let mut s = SparseAt::new(0x10_0000);
    s.put(0, &h).put(0xC0, &[0xE7; 0x400]);
    s
}

/// Where [`cnt_pkg`] puts the entry table (a realistic offset).
pub const CNT_ENTRY_TABLE: u64 = 0x2A80;

/// A PS4 CNT package head (LibOrbisPkg `PkgReader.ReadHeader`, big-endian):
/// magic `7F 43 4E 54`, `entry_count` at 0x10, the entry table offset
/// ([`CNT_ENTRY_TABLE`]) at 0x18, `content_id` at 0x40, the content type at
/// 0x74 and flags at 0x78. Each entry is `(id, flags1, data)` as a 32-byte
/// `MetaEntry` (id, name offset, flags1, flags2, data offset, data size,
/// 8 padding); the data follow the table, 16-byte aligned, and
/// [`SparseAt::entries`] records each data range. The PFS body after
/// them is filler.
pub fn cnt_pkg(
    content_id: &str,
    ctype: u32,
    flags: u32,
    entries: &[(u32, u32, Vec<u8>)],
) -> SparseAt {
    let mut h = vec![0u8; 0x100];
    h[..4].copy_from_slice(&[0x7F, b'C', b'N', b'T']);
    h[0x10..0x14].copy_from_slice(&(entries.len() as u32).to_be_bytes());
    h[0x18..0x1C].copy_from_slice(&(CNT_ENTRY_TABLE as u32).to_be_bytes());
    let cid = content_id.as_bytes();
    let n = cid.len().min(0x30);
    h[0x40..0x40 + n].copy_from_slice(&cid[..n]);
    h[0x74..0x78].copy_from_slice(&ctype.to_be_bytes());
    h[0x78..0x7C].copy_from_slice(&flags.to_be_bytes());
    let mut table = Vec::with_capacity(entries.len() * 32);
    let mut at = CNT_ENTRY_TABLE + entries.len() as u64 * 32;
    let mut data = Vec::new();
    let mut ranges = Vec::new();
    for (id, flags1, bytes) in entries {
        at = at.next_multiple_of(16);
        let mut e = [0u8; 32];
        e[0..4].copy_from_slice(&id.to_be_bytes());
        e[8..12].copy_from_slice(&flags1.to_be_bytes());
        e[16..20].copy_from_slice(&(at as u32).to_be_bytes());
        e[20..24].copy_from_slice(&(bytes.len() as u32).to_be_bytes());
        table.extend_from_slice(&e);
        ranges.push(at..at + bytes.len() as u64);
        data.push((at, bytes.clone()));
        at += bytes.len() as u64;
    }
    let body = at.next_multiple_of(0x1000);
    let mut s = SparseAt::new(body + 0x1_0000);
    s.put(0, &h).put(CNT_ENTRY_TABLE, &table);
    for (at, bytes) in &data {
        s.put(*at, bytes);
    }
    s.put(body, &[0xE7; 0x400]);
    s.entries = ranges;
    s
}

/// A PS5 `param.json` (KytyPS5 `systemContent.cpp` field names):
/// `titleId`, `contentId` (`UP9000-<tid>_00-SAMPLEGAME000000`),
/// `contentVersion`, `attribute3` (bit 22 with `pro`) and an `en-US`
/// `titleName` under `localizedParameters` (default language `en-US`).
pub fn ps5_param_json(title_id: &str, title: &str, pro: bool) -> Vec<u8> {
    let attribute3: i64 = if pro { 1 << 22 } else { 0 };
    serde_json::to_vec_pretty(&serde_json::json!({
        "titleId": title_id,
        "contentId": format!("UP9000-{title_id}_00-SAMPLEGAME000000"),
        "contentVersion": "01.000.000",
        "attribute3": attribute3,
        "localizedParameters": {
            "defaultLanguage": "en-US",
            "en-US": { "titleName": title },
        },
    }))
    .expect("param.json fixture")
}

/// A decrypted PS5 app folder: `eboot.bin` (never opened) when `eboot`,
/// `sce_sys/param.json` = `param`, `sce_sys/icon0.png` and the licence
/// `sce_sys/license.dat`; mtimes pinned.
pub fn ps5_app(dir: &std::path::Path, param: &[u8], eboot: bool) {
    let mut files = vec![
        ("sce_sys/param.json", param.to_vec()),
        ("sce_sys/icon0.png", png_8x8()),
        ("sce_sys/license.dat", vec![0x4C; 8]),
    ];
    if eboot {
        files.insert(0, ("eboot.bin", vec![0u8; 64]));
    }
    write_tree(dir, &files);
}

/// Where [`fih_pkg`] puts the CNT header (the LE u64 at 0x58).
pub const FIH_CNT: u64 = 0x1000;

/// A PS5 store package head: magic `7F 46 49 48`, the CNT offset
/// ([`FIH_CNT`]) as a little-endian u64 at 0x58, and there a CNT header
/// (content id at +0x40, content type at +0x74) followed by bytes where
/// an entry table would be (recorded as entry 0 of [`SparseAt::entries`]:
/// never read).
pub fn fih_pkg(content_id: &str, ctype: u32) -> SparseAt {
    let mut fih = vec![0u8; 0x60];
    fih[..4].copy_from_slice(&[0x7F, b'F', b'I', b'H']);
    fih[0x58..0x60].copy_from_slice(&FIH_CNT.to_le_bytes());
    let mut cnt = vec![0u8; 0x80];
    cnt[..4].copy_from_slice(&[0x7F, b'C', b'N', b'T']);
    cnt[0x10..0x14].copy_from_slice(&4u32.to_be_bytes());
    cnt[0x18..0x1C].copy_from_slice(&0x2A80u32.to_be_bytes());
    let cid = content_id.as_bytes();
    let n = cid.len().min(0x30);
    cnt[0x40..0x40 + n].copy_from_slice(&cid[..n]);
    cnt[0x74..0x78].copy_from_slice(&ctype.to_be_bytes());
    let table = FIH_CNT + 0x2A80;
    let mut s = SparseAt::new(0x10_0000);
    s.put(0, &fih)
        .put(FIH_CNT, &cnt)
        .put(table, &[0x10; 4 * 32])
        .put(0x8_0000, &[0xE7; 0x400]);
    s.entries.push(table..table + 4 * 32);
    s
}

/// A `.ffpkg` head: the UFS2 superblock magic `0x19540119` (little-endian)
/// at 0x10000 + 0x55C (FreeBSD `fs.h`), or none.
pub fn ufs2_image(magic: bool) -> SparseAt {
    let mut s = SparseAt::new(0x2_0000);
    s.put(0, &[0u8; 16]);
    if magic {
        s.put(0x1_055C, &0x1954_0119u32.to_le_bytes());
    }
    s
}

/// An exFAT boot sector head: jump `EB 76 90`, the file system name
/// `EXFAT   ` at byte 3 and the `55 AA` signature at 510.
pub fn exfat_image() -> SparseAt {
    let mut s = SparseAt::new(0x1_0000);
    s.put(0, &[0xEB, 0x76, 0x90])
        .put(3, b"EXFAT   ")
        .put(510, &[0x55, 0xAA]);
    s
}

/// A VPK at `path`: a zip with `eboot.bin`, `sce_sys/param.sfo` and
/// `sce_sys/icon0.png`.
pub fn vpk(path: &std::path::Path, title_id: &str) {
    use std::io::Write;
    let file = std::fs::File::create(path).expect("fixture vpk");
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in [
        ("eboot.bin", vec![0u8; 256]),
        ("sce_sys/param.sfo", vita_sfo(title_id)),
        ("sce_sys/icon0.png", vec![0x89, b'P', b'N', b'G']),
    ] {
        zip.start_file(name, opts).expect("zip entry");
        zip.write_all(&bytes).expect("zip bytes");
    }
    zip.finish().expect("zip end");
}

// ---------------------------------------------------------------------
// Xbox and Xbox 360 (spec §8.5). Synthetic headers only.
// ---------------------------------------------------------------------

/// The Redump XGD1 game partition offset (an Xbox image of about 7 GB).
pub const XGD1: u64 = 0x1830_0000;
/// The XBE base address the builder uses.
const XBE_BASE: u32 = 0x0001_0000;
/// Where the builder puts the XBE certificate (just after the header).
pub const XBE_CERT: usize = 0x178;

fn utf16be(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

/// An XBE (xboxdevwiki «XBE»): `XBEH`, base address 0x10000, the
/// certificate right after the 0x178-byte header with title id `tid`,
/// title `name` (UTF-16LE, at most 40 characters) and version 1.
pub fn xbe(tid: u32, name: &str) -> Vec<u8> {
    let mut h = vec![0u8; XBE_CERT + 0x1D0 + 0x100];
    h[..4].copy_from_slice(b"XBEH");
    h[0x104..0x108].copy_from_slice(&le32(XBE_BASE));
    h[0x108..0x10C].copy_from_slice(&le32(0x1000));
    h[0x118..0x11C].copy_from_slice(&le32(XBE_BASE + XBE_CERT as u32));
    let c = XBE_CERT;
    h[c..c + 4].copy_from_slice(&le32(0x1D0));
    h[c + 8..c + 12].copy_from_slice(&le32(tid));
    let title = utf16le(name);
    let n = title.len().min(0x50);
    h[c + 0xC..c + 0xC + n].copy_from_slice(&title[..n]);
    h[c + 0xAC..c + 0xB0].copy_from_slice(&le32(1));
    h
}

/// An `XPR0` container with one texture of format `format`, `1 << log_w`
/// by `1 << log_h` pixels, and `data` as its pixels.
pub fn xpr0(format: u32, log_w: u32, log_h: u32, data: &[u8]) -> Vec<u8> {
    let mut b = b"XPR0".to_vec();
    b.extend(le32((0x20 + data.len()) as u32));
    b.extend(le32(0x20));
    b.extend([0u8; 12]);
    b.extend(le32((format << 8) | (log_w << 20) | (log_h << 24)));
    b.extend([0u8; 4]);
    b.extend(data);
    b
}

/// [`xbe`] with `sections` (name, bytes) after a 0x2000-byte header.
pub fn xbe_with_sections(tid: u32, sections: &[(&str, Vec<u8>)]) -> Vec<u8> {
    const TABLE: usize = 0x800;
    const NAMES: usize = 0x1800;
    let mut h = xbe(tid, "Section Test");
    h.resize(0x2000, 0);
    h[0x108..0x10C].copy_from_slice(&le32(0x2000));
    h[0x11C..0x120].copy_from_slice(&le32(sections.len() as u32));
    h[0x120..0x124].copy_from_slice(&le32(XBE_BASE + TABLE as u32));
    let mut name_at = NAMES;
    for (i, (name, bytes)) in sections.iter().enumerate() {
        let s = TABLE + i * 0x38;
        let raw = h.len() as u32;
        h[s + 0x0C..s + 0x10].copy_from_slice(&le32(raw));
        h[s + 0x10..s + 0x14].copy_from_slice(&le32(bytes.len() as u32));
        h[s + 0x14..s + 0x18].copy_from_slice(&le32(XBE_BASE + name_at as u32));
        h[name_at..name_at + name.len()].copy_from_slice(name.as_bytes());
        name_at += name.len() + 1;
        h.extend(bytes);
    }
    h
}

/// The XBE `AllowedMedia` bits (xboxdevwiki «XBE»).
pub const XBE_MEDIA_HARD_DISK: u32 = 0x0000_0001;
pub const XBE_MEDIA_DVD_X2: u32 = 0x0000_0002;
pub const XBE_MEDIA_NONSECURE_HARD_DISK: u32 = 0x4000_0000;

/// A loose XBE: [`xbe`] named «Loose Test» with title id `tid`,
/// `AllowedMedia` `media` (cert + 0x9C) and `DiscNumber` `disc` (cert +
/// 0xA8).
pub fn xbe_loose(tid: u32, media: u32, disc: u32) -> Vec<u8> {
    let mut h = xbe(tid, "Loose Test");
    let c = XBE_CERT;
    h[c + 0x9C..c + 0xA0].copy_from_slice(&le32(media));
    h[c + 0xA8..c + 0xAC].copy_from_slice(&le32(disc));
    h
}

/// The XEX2 `module_flags` bits (xenia `xex2_info.h`).
pub const XEX_MODULE_TITLE: u32 = 0x01;
pub const XEX_MODULE_DLL: u32 = 0x08;
pub const XEX_MODULE_PATCH: u32 = 0x10;
pub const XEX_PATCH_FULL: u32 = 0x20;
pub const XEX_PATCH_DELTA: u32 = 0x40;

/// A loose XEX2: [`xex2`] with `module_flags` `flags`, title id `tid` and
/// disc `disc` of `count`.
pub fn xex_loose(flags: u32, tid: u32, disc: u8, count: u8) -> Vec<u8> {
    let mut h = xex2(tid);
    h[4..8].copy_from_slice(&be32(flags));
    h[XEX_EXEC_INFO + 0x12] = disc;
    h[XEX_EXEC_INFO + 0x13] = count;
    h
}

/// Where [`xex2`] puts its execution info.
pub const XEX_EXEC_INFO: usize = 0x100;

/// An XEX2 head (xenia `xex2_info.h`): two optional headers, the second
/// the execution info (key `0x00040006`) with title id `tid`, version
/// `0x20000100`, disc 1 of 1, `module_flags` TITLE. No PE image.
pub fn xex2(tid: u32) -> Vec<u8> {
    let mut h = vec![0u8; 0x200];
    h[..4].copy_from_slice(b"XEX2");
    h[4..8].copy_from_slice(&be32(XEX_MODULE_TITLE));
    h[8..12].copy_from_slice(&be32(0x200));
    h[0x14..0x18].copy_from_slice(&be32(2));
    h[0x18..0x1C].copy_from_slice(&be32(0x0001_00FF));
    h[0x1C..0x20].copy_from_slice(&be32(0));
    h[0x20..0x24].copy_from_slice(&be32(0x0004_0006));
    h[0x24..0x28].copy_from_slice(&be32(XEX_EXEC_INFO as u32));
    let e = XEX_EXEC_INFO;
    h[e..e + 4].copy_from_slice(&be32(0x1234_5678));
    h[e + 4..e + 8].copy_from_slice(&be32(0x2000_0100));
    h[e + 0xC..e + 0x10].copy_from_slice(&be32(tid));
    h[e + 0x12] = 1;
    h[e + 0x13] = 1;
    h
}

/// Length of an [`stfs`] header (one 0xB000 header block).
pub const STFS_LEN: usize = 0xB000;

/// An STFS package header (free60 «STFS», metadata v1): `magic`
/// (`CON `, `LIVE`, `PIRS`), content type, title id, display name
/// «Test Arcade Game», title name «Test Title» and a thumbnail.
pub fn stfs(magic: &[u8; 4], tid: u32, ctype: u32, thumb: &[u8]) -> Vec<u8> {
    let mut h = vec![0u8; STFS_LEN];
    h[..4].copy_from_slice(magic);
    h[0x344..0x348].copy_from_slice(&be32(ctype));
    h[0x360..0x364].copy_from_slice(&be32(tid));
    let name = utf16be("Test Arcade Game");
    h[0x411..0x411 + name.len()].copy_from_slice(&name);
    let title = utf16be("Test Title");
    h[0x1691..0x1691 + title.len()].copy_from_slice(&title);
    h[0x1712..0x1716].copy_from_slice(&be32(thumb.len() as u32));
    h[0x171A..0x171A + thumb.len()].copy_from_slice(thumb);
    h
}

/// An [`stfs`] `LIVE` package of `ctype` for `title_id` (no
/// thumbnail) with the embedded execution info's `media_id` at 0x354 and
/// `version` at 0x358 (free60 «STFS» metadata, game folders spec D14 i).
pub fn stfs_head(ctype: u32, title_id: u32, media_id: u32, version: u32) -> SparseAt {
    let mut h = stfs(b"LIVE", title_id, ctype, &[]);
    h[0x354..0x358].copy_from_slice(&be32(media_id));
    h[0x358..0x35C].copy_from_slice(&be32(version));
    let mut s = SparseAt::new(h.len() as u64);
    s.put(0, &h);
    s
}

/// A 40-hex STFS file name of the fixtures.
pub const STFS_HASH: &str = "0123456789ABCDEF0123456789ABCDEF01234567";

/// A GOD/XBLA folder `dir/<tid>/<ctype>/<40hex>` (plus the GOD data
/// folder for `00007000`); returns the `<tid>` folder.
pub fn god_folder(
    dir: &std::path::Path,
    tid: u32,
    ctype: u32,
    magic: &[u8; 4],
) -> std::path::PathBuf {
    let top = dir.join(format!("{tid:08X}"));
    let sub = format!("{ctype:08X}");
    let mut files = vec![(
        format!("{sub}/{STFS_HASH}"),
        stfs(magic, tid, ctype, &[0x89, b'P', b'N', b'G']),
    )];
    if ctype == 0x0000_7000 {
        files.push((format!("{sub}/{STFS_HASH}.data/Data0000"), vec![0u8; 256]));
    }
    let owned: Vec<(&str, Vec<u8>)> = files.iter().map(|(p, b)| (p.as_str(), b.clone())).collect();
    write_tree(&top, &owned);
    top
}

/// An XDVDFS volume (xboxdevwiki «XDVDFS») at `partition`: the volume
/// descriptor at partition + 0x10000, a root table at sector 33 whose
/// entries chain through their right pointers, and each file from sector
/// 40 on. The image is sparse: an XGD1 one costs a few KiB.
pub fn xiso_at(partition: u64, files: &[(&str, Vec<u8>)]) -> SparseAt {
    const SECTOR: u64 = 2048;
    let root_sector = 33u32;
    let mut table: Vec<u8> = Vec::new();
    let mut sector = 40u32;
    let mut placed: Vec<(u32, &Vec<u8>)> = Vec::new();
    for (i, (name, bytes)) in files.iter().enumerate() {
        let len = (14 + name.len()).next_multiple_of(4);
        let next = if i + 1 < files.len() {
            ((table.len() + len) / 4) as u16
        } else {
            0
        };
        let mut e = vec![0xFFu8; len];
        e[0..2].copy_from_slice(&0u16.to_le_bytes());
        e[2..4].copy_from_slice(&next.to_le_bytes());
        e[4..8].copy_from_slice(&le32(sector));
        e[8..12].copy_from_slice(&le32(bytes.len() as u32));
        e[12] = 0x20;
        e[13] = name.len() as u8;
        e[14..14 + name.len()].copy_from_slice(name.as_bytes());
        table.extend(e);
        placed.push((sector, bytes));
        sector += (bytes.len() as u64).div_ceil(SECTOR).max(1) as u32;
    }
    let size = table
        .len()
        .next_multiple_of(SECTOR as usize)
        .max(SECTOR as usize);
    table.resize(size, 0xFF);
    let mut vd = vec![0u8; SECTOR as usize];
    vd[..20].copy_from_slice(b"MICROSOFT*XBOX*MEDIA");
    vd[0x14..0x18].copy_from_slice(&le32(root_sector));
    vd[0x18..0x1C].copy_from_slice(&le32(size as u32));
    vd[0x7EC..0x800].copy_from_slice(b"MICROSOFT*XBOX*MEDIA");
    let mut s = SparseAt::new(partition + u64::from(sector) * SECTOR + SECTOR);
    s.put(partition + 0x10000, &vd);
    s.put(partition + u64::from(root_sector) * SECTOR, &table);
    for (at, bytes) in placed {
        s.put(partition + u64::from(at) * SECTOR, bytes);
    }
    s
}

/// The fields of a synthetic GDK `MicrosoftGame.config` (systems batch 3
/// D18; element and attribute names as in Microsoft's `Xbox-GDK-Samples`
/// configs). `Default` is an Xbox One game with a title id, a store id
/// and the three logos.
#[derive(Clone, Debug)]
pub struct GdkSpec<'a> {
    pub name: &'a str,
    pub version: &'a str,
    pub title_id: &'a str,
    pub store_id: &'a str,
    pub display_name: &'a str,
    /// One `Executable` per family (`XboxOne`, `Scarlett`, `PC`).
    pub families: &'a [&'a str],
    /// `TargetDeviceFamilyForDLC`, as an element unless `dlc_attr`.
    pub dlc_family: Option<&'a str>,
    pub dlc_attr: bool,
    pub allowed: &'a [&'a str],
    /// `XboxCompatibility` on the first executable (never read).
    pub compat: Option<&'a str>,
    /// `Square480x480Logo`, `StoreLogo`, `Square150x150Logo`.
    pub logos: [&'a str; 3],
}

impl Default for GdkSpec<'_> {
    fn default() -> Self {
        GdkSpec {
            name: "41336MicrosoftATG.SampleGame",
            version: "1.2.3.0",
            title_id: "6B9D1A2C",
            store_id: "9NSAMPLE0001",
            display_name: "Sample Game",
            families: &["XboxOne"],
            dlc_family: None,
            dlc_attr: false,
            allowed: &[],
            compat: None,
            logos: ["LargeLogo.png", "StoreLogo.png", "Logo.png"],
        }
    }
}

/// A synthetic `MicrosoftGame.config` from `spec` (UTF-8, no BOM).
pub fn gdk_config(spec: &GdkSpec) -> String {
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    let root_attr = match (spec.dlc_family, spec.dlc_attr) {
        (Some(f), true) => format!(" TargetDeviceFamilyForDLC=\"{f}\""),
        _ => String::new(),
    };
    x.push_str(&format!("<Game configVersion=\"1\"{root_attr}>\n"));
    x.push_str(&format!(
        "  <Identity Name=\"{}\" Publisher=\"CN=Sample\" Version=\"{}\"/>\n",
        spec.name, spec.version
    ));
    if !spec.families.is_empty() {
        x.push_str("  <ExecutableList>\n");
        for (i, f) in spec.families.iter().enumerate() {
            let compat = match spec.compat {
                Some(c) if i == 0 => format!(" XboxCompatibility=\"{c}\""),
                _ => String::new(),
            };
            x.push_str(&format!(
                "    <Executable Name=\"Game{i}.exe\" TargetDeviceFamily=\"{f}\" Id=\"Game\"{compat}/>\n"
            ));
        }
        x.push_str("  </ExecutableList>\n");
    }
    let [l480, store, l150] = spec.logos;
    x.push_str(&format!(
        "  <ShellVisuals DefaultDisplayName=\"{}\" PublisherDisplayName=\"Sample\" \
         Square480x480Logo=\"{l480}\" StoreLogo=\"{store}\" Square150x150Logo=\"{l150}\" \
         Square44x44Logo=\"SmallLogo.png\" SplashScreenImage=\"SplashScreen.png\" \
         Description=\"Sample\" ForegroundText=\"light\" BackgroundColor=\"#000040\"/>\n",
        spec.display_name
    ));
    x.push_str(&format!(
        "  <MSAAppId>0000000040ABCDEF</MSAAppId>\n  <TitleId>{}</TitleId>\n",
        spec.title_id
    ));
    if !spec.store_id.is_empty() {
        x.push_str(&format!("  <StoreId>{}</StoreId>\n", spec.store_id));
    }
    if !spec.allowed.is_empty() {
        x.push_str("  <AllowedProducts>\n");
        for p in spec.allowed {
            x.push_str(&format!("    <AllowedProduct>{p}</AllowedProduct>\n"));
        }
        x.push_str("  </AllowedProducts>\n");
    }
    if let (Some(f), false) = (spec.dlc_family, spec.dlc_attr) {
        x.push_str(&format!(
            "  <TargetDeviceFamilyForDLC>{f}</TargetDeviceFamilyForDLC>\n"
        ));
    }
    x.push_str("</Game>\n");
    x
}

/// A GDK game folder: `MicrosoftGame.config` ([`gdk_config`]), one
/// `GameN.exe` per family (64 zero bytes, never opened),
/// `resources.pri` and the three logos as 8×8 PNGs; mtimes pinned.
pub fn gdk_folder(dir: &std::path::Path, spec: &GdkSpec) {
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("MicrosoftGame.config".into(), gdk_config(spec).into_bytes()),
        ("resources.pri".into(), b"mrm_pri2".to_vec()),
    ];
    for i in 0..spec.families.len() {
        files.push((format!("Game{i}.exe"), vec![0u8; 64]));
    }
    for logo in spec.logos {
        files.push((logo.replace('\\', "/"), png_8x8()));
    }
    let owned: Vec<(&str, Vec<u8>)> = files.iter().map(|(p, b)| (p.as_str(), b.clone())).collect();
    write_tree(dir, &owned);
}

/// A synthetic ERA `AppxManifest.xml` (systems batch 3 D18; shape of the
/// XDK manifests in Microsoft's `Xbox-ATG-Samples`): the Xbox manifest
/// namespace under the `mx` prefix when `xbox`, `Properties/DisplayName`
/// = `display`, `VisualElements/@DisplayName` = `visual`, logos
/// `StoreLogo.png` (Properties) and `Logo.png` (VisualElements).
pub fn era_manifest(name: &str, display: &str, visual: &str, xbox: bool) -> String {
    let ns = if xbox {
        " xmlns:mx=\"http://schemas.microsoft.com/appx/2013/xbox/manifest\" IgnorableNamespaces=\"mx\""
    } else {
        ""
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <Package xmlns=\"http://schemas.microsoft.com/appx/2010/manifest\"{ns}>\n\
         \x20 <Identity Name=\"{name}\" Publisher=\"CN=Sample\" Version=\"1.0.4.0\" ProcessorArchitecture=\"x64\"/>\n\
         \x20 <Properties>\n\
         \x20   <DisplayName>{display}</DisplayName>\n\
         \x20   <PublisherDisplayName>Sample</PublisherDisplayName>\n\
         \x20   <Logo>StoreLogo.png</Logo>\n\
         \x20 </Properties>\n\
         \x20 <Applications>\n\
         \x20   <Application Id=\"App\" Executable=\"Game.exe\" EntryPoint=\"Game.App\">\n\
         \x20     <VisualElements DisplayName=\"{visual}\" Logo=\"Logo.png\" SmallLogo=\"SmallLogo.png\" \
         Description=\"Sample\" ForegroundText=\"light\" BackgroundColor=\"#464646\">\n\
         \x20       <SplashScreen Image=\"SplashScreen.png\"/>\n\
         \x20     </VisualElements>\n\
         \x20   </Application>\n\
         \x20 </Applications>\n\
         </Package>\n"
    )
}

/// An ERA game folder: `AppxManifest.xml` = `manifest`, `Game.exe`
/// (never opened), `StoreLogo.png` and `Logo.png`; mtimes pinned.
pub fn era_folder(dir: &std::path::Path, manifest: &str) {
    write_tree(
        dir,
        &[
            ("AppxManifest.xml", manifest.as_bytes().to_vec()),
            ("Game.exe", vec![0u8; 64]),
            ("StoreLogo.png", png_8x8()),
            ("Logo.png", png_8x8()),
        ],
    );
}

/// The ContentId (VDUID) of [`xvd_head`], as xvdtool prints it.
pub const XVD_CONTENT_ID: &str = "4f0b3e0a-1c2d-4e5f-8a9b-c1d2e3f4a5b6";
/// The ProductId of [`xvd_head`], as xvdtool prints it.
pub const XVD_PRODUCT_ID: &str = "7d9a2c11-5b3e-4f60-9a8b-0123456789ab";

/// The 16 bytes of a GUID written `8-4-4-4-12`, in the Windows `GUID`
/// layout (first three groups little-endian), as `new Guid(bytes)` in
/// xvdtool reads them back.
pub fn guid_bytes(text: &str) -> [u8; 16] {
    let hex: String = text.chars().filter(|c| *c != '-').collect();
    assert_eq!(hex.len(), 32, "{text}");
    let mut b = [0u8; 16];
    for (i, out) in b.iter_mut().enumerate() {
        *out = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).expect("hex");
    }
    b[0..4].reverse();
    b[4..6].reverse();
    b[6..8].reverse();
    b
}

/// An XVC/XVD head (systems batch 3 D19, xvdtool `XVDStructs.cs`): 0x200
/// bytes standing for the RSA signature, `msft-xvd` at 0x200, then at
/// file offsets VolumeFlags 0x208, ContentId 0x220, ContentType 0x284,
/// ProductId 0x39C and PackageVersion1..4 at 0x3BC. Bytes past the header
/// stand for the encrypted data (recorded as entry 0 of
/// [`SparseAt::entries`]: never read). `len` bytes in all.
pub fn xvd_head_with(
    content_id: &str,
    product_id: &str,
    ctype: u32,
    flags: u32,
    version: [u16; 4],
    len: u64,
) -> SparseAt {
    let mut s = SparseAt::new(len);
    s.put(0, &[0xA5; 0x200])
        .put(0x200, b"msft-xvd")
        .put(0x208, &flags.to_le_bytes())
        .put(0x20C, &3u32.to_le_bytes())
        .put(0x220, &guid_bytes(content_id))
        .put(0x284, &ctype.to_le_bytes())
        .put(0x39C, &guid_bytes(product_id));
    for (i, v) in version.iter().enumerate() {
        s.put(0x3BC + 2 * i as u64, &v.to_le_bytes());
    }
    if len > 0x1000 {
        s.put(0x1000, &[0xE7; 0x100]);
        s.entries.push(0x1000..0x1100);
    }
    s
}

/// [`xvd_head_with`] for an encrypted package of 64 KiB with the ids
/// [`XVD_CONTENT_ID`] and [`XVD_PRODUCT_ID`] and version 1.2.3.4 (as
/// xvdtool prints it).
pub fn xvd_head(ctype: u32) -> SparseAt {
    xvd_head_with(
        XVD_CONTENT_ID,
        XVD_PRODUCT_ID,
        ctype,
        0,
        [4, 3, 2, 1],
        0x1_0000,
    )
}

// ---------------------------------------------------------------------
// Loose executables (adjustments §8.2). Synthetic headers only.
// ---------------------------------------------------------------------

/// A Switch `main.npdm` (switchbrew «NPDM»): `META`, AciOffset 0x80 at
/// 0x70, then `ACI0` with `program_id` at +0x10.
pub fn npdm(program_id: u64) -> Vec<u8> {
    let mut out = vec![0u8; 0xC0];
    out[..4].copy_from_slice(b"META");
    out[0x20..0x2B].copy_from_slice(b"Application");
    out[0x70..0x74].copy_from_slice(&le32(0x80));
    out[0x74..0x78].copy_from_slice(&le32(0x40));
    out[0x80..0x84].copy_from_slice(b"ACI0");
    out[0x90..0x98].copy_from_slice(&program_id.to_le_bytes());
    out
}

/// Size of each text section of [`dol`].
pub const DOL_TEXT: u32 = 0x100;

/// A DOL (wiibrew «DOL») with `texts` text sections of [`DOL_TEXT`]
/// bytes of `nop` and one data section, every address in main RAM; the
/// last text word is `mtspr HID4, r3` when `wii_word`.
pub fn dol(texts: usize, wii_word: bool) -> Vec<u8> {
    let mut h = vec![0u8; 0x100];
    let mut body = Vec::new();
    let mut at = 0x100u32;
    for i in 0..texts {
        h[i * 4..i * 4 + 4].copy_from_slice(&be32(at));
        h[0x48 + i * 4..0x4C + i * 4].copy_from_slice(&be32(0x8000_3100 + i as u32 * 0x1000));
        h[0x90 + i * 4..0x94 + i * 4].copy_from_slice(&be32(DOL_TEXT));
        let mut text: Vec<u8> = std::iter::repeat_n(be32(0x6000_0000), DOL_TEXT as usize / 4)
            .flatten()
            .collect();
        if wii_word && i + 1 == texts {
            let n = text.len();
            text[n - 4..].copy_from_slice(&be32(0x7C73_FBA6));
        }
        body.extend(text);
        at += DOL_TEXT;
    }
    // One data section.
    h[0x1C..0x20].copy_from_slice(&be32(at));
    h[0x64..0x68].copy_from_slice(&be32(0x8040_0000));
    h[0xAC..0xB0].copy_from_slice(&be32(0x40));
    body.extend([0xD0u8; 0x40]);
    h[0xE0..0xE4].copy_from_slice(&be32(0x8000_3100));
    h.extend(body);
    h
}

/// A SELF head (scetool `sce.h`, vita-make-fself): `SCE\0`, the four
/// `version` bytes (`00 00 00 02` PS3 big-endian, `03 00 00 00` Vita
/// little-endian), header type 1 and an app info at 0x70 with `authid`
/// and `self_type`.
pub fn self_header(version: [u8; 4], self_type: u32, authid: u64) -> Vec<u8> {
    let big = version == [0, 0, 0, 2];
    let mut out = vec![0u8; 0x100];
    out[..4].copy_from_slice(b"SCE\0");
    out[4..8].copy_from_slice(&version);
    let u16b = |v: u16| {
        if big {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    };
    let u32b = |v: u32| {
        if big {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    };
    let u64b = |v: u64| {
        if big {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    };
    out[0xA..0xC].copy_from_slice(&u16b(1));
    let info_field = if big { 0x28 } else { 0x38 };
    out[info_field..info_field + 8].copy_from_slice(&u64b(0x70));
    out[0x70..0x78].copy_from_slice(&u64b(authid));
    out[0x78..0x7C].copy_from_slice(&u32b(0x0100_0002));
    out[0x7C..0x80].copy_from_slice(&u32b(self_type));
    out
}

/// A PS3 NPDRM SELF (`self_type` 8) whose control info at 0x100 holds
/// one type 3 entry with `NPD\0` and `content_id`.
pub fn ps3_npdrm_self(content_id: &str) -> Vec<u8> {
    let mut out = self_header([0, 0, 0, 2], 8, 0x1010_0000_0100_0003);
    out.resize(0x100, 0);
    out[0x58..0x60].copy_from_slice(&0x100u64.to_be_bytes());
    out[0x60..0x68].copy_from_slice(&0x90u64.to_be_bytes());
    let mut e = vec![0u8; 0x90];
    e[0..4].copy_from_slice(&be32(3));
    e[4..8].copy_from_slice(&be32(0x90));
    e[0x10..0x14].copy_from_slice(b"NPD\0");
    e[0x20..0x20 + content_id.len()].copy_from_slice(content_id.as_bytes());
    out.extend(e);
    out
}

/// A PSP `EBOOT.PBP` (PPSSPP `PBPReader.cpp`): `\0PBP`, a `PARAM.SFO`
/// with `CATEGORY`, `DISC_ID` and a title, then a PSAR opening with
/// `psar_magic` (none when empty).
pub fn pbp(category: &str, disc_id: &str, psar_magic: &[u8]) -> Vec<u8> {
    pbp_with_sfo(
        param_sfo(&[
            ("CATEGORY", category),
            ("DISC_ID", disc_id),
            ("TITLE", "Test Game"),
        ]),
        psar_magic,
    )
}

/// A PSP PBP of `category` for `disc_id` whose `PARAM.SFO` also carries
/// `APP_VER` = `version` and `DISC_VERSION` `1.00` (game folders spec
/// D14 g: `PG` is an update, `UG`/`EG` a game).
pub fn psp_pbp(category: &str, disc_id: &str, version: &str) -> Vec<u8> {
    pbp_with_sfo(
        param_sfo(&[
            ("APP_VER", version),
            ("CATEGORY", category),
            ("DISC_ID", disc_id),
            ("DISC_VERSION", "1.00"),
            ("TITLE", "Test Game"),
        ]),
        b"",
    )
}

/// A PBP holding `sfo`, then a PSAR opening with `psar_magic`.
fn pbp_with_sfo(sfo: Vec<u8>, psar_magic: &[u8]) -> Vec<u8> {
    let sfo_at = 0x28u32;
    let after = sfo_at + sfo.len() as u32;
    let mut out = vec![0u8; 0x28];
    out[..4].copy_from_slice(b"\0PBP");
    out[4..8].copy_from_slice(&le32(0x0001_0000));
    out[8..12].copy_from_slice(&le32(sfo_at));
    // ICON0 … DATA.PSP all empty, right after the SFO; PSAR last.
    for i in 1..7 {
        out[8 + i * 4..12 + i * 4].copy_from_slice(&le32(after));
    }
    out[0x24..0x28].copy_from_slice(&le32(after));
    out.extend(sfo);
    out.extend_from_slice(psar_magic);
    out.resize(out.len() + 0x40, 0);
    out
}

/// A PBP whose `PARAM.SFO` spans 128 KiB, over the metadata budget.
pub fn pbp_big_sfo() -> SparseAt {
    let mut h = vec![0u8; 0x28];
    h[..4].copy_from_slice(b"\0PBP");
    h[8..12].copy_from_slice(&le32(0x28));
    for i in 1..8 {
        h[8 + i * 4..12 + i * 4].copy_from_slice(&le32(0x2_0028));
    }
    let mut s = SparseAt::new(0x2_0100);
    s.put(0, &h);
    s.put(0x28, b"\0PSF");
    s
}

/// A PSP module (PPSSPP `PrxDecrypter.h`): `~PSP`, then `modname` at
/// 0x0A.
pub fn prx(modname: &str) -> Vec<u8> {
    let mut out = vec![0u8; 0x150];
    out[..4].copy_from_slice(b"~PSP");
    out[0x0A..0x0A + modname.len()].copy_from_slice(modname.as_bytes());
    out
}
