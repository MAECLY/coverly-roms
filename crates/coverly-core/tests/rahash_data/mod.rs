//! Test images ported from rcheevos `test/hash/hash_data.c` and
//! `test/hash/test_rc_hash_rom.c` at commit `5af87f64`.
//!
//! Copyright (c) 2018 RetroAchievements.org. MIT License: the above
//! copyright notice and this permission notice shall be included in all
//! copies or substantial portions of the Software (full text in
//! `LICENSES/MIT-rcheevos.txt`).
#![allow(dead_code)]

/// `fill_image`: a deterministic pseudo-random image seeded from its size.
pub fn fill_image(image: &mut [u8]) {
    let size0 = image.len();
    let mut seed: i32 = (size0 ^ (size0 >> 8) ^ (size0.wrapping_sub(1).wrapping_mul(25387))) as i32;
    let mut size = size0;
    let mut pos = 0usize;
    while size > 0 {
        let (mut count, value): (i32, u8) = match seed & 0xFF {
            0 => {
                let mut c = ((seed >> 8) & 0x3F) & !((size & 0x0F) as i32);
                if c == 0 {
                    c = 1;
                }
                (c, 0)
            }
            1 => (((seed >> 8) & 0x07) + 1, ((seed >> 16) & 0xFF) as u8),
            2 => (
                ((seed >> 8) & 0x03) + 1,
                (((seed >> 16) & 0xFF) ^ 0xFF) as u8,
            ),
            3 => (
                ((seed >> 8) & 0x03) + 1,
                (((seed >> 16) & 0xFF) ^ 0xA5) as u8,
            ),
            4 => (
                ((seed >> 8) & 0x03) + 1,
                (((seed >> 16) & 0xFF) ^ 0xC3) as u8,
            ),
            5 => (
                ((seed >> 8) & 0x03) + 1,
                (((seed >> 16) & 0xFF) ^ 0x96) as u8,
            ),
            6 | 7 => (
                ((seed >> 8) & 0x03) + 1,
                (((seed >> 16) & 0xFF) ^ 0x78) as u8,
            ),
            _ => (1, (((seed >> 8) ^ (seed >> 16)) & 0xFF) as u8),
        };
        loop {
            image[pos] = value;
            pos += 1;
            size -= 1;
            if size == 0 {
                break;
            }
            count -= 1;
            if count == 0 {
                break;
            }
        }
        seed = (seed.wrapping_mul(0x41C6_4E6D).wrapping_add(12345)) & 0x7FFF_FFFF;
    }
}

/// `generate_generic_file`.
pub fn generic(size: usize) -> Vec<u8> {
    let mut v = vec![0u8; size];
    fill_image(&mut v);
    v
}

/// `generate_nes_file`.
pub fn nes(kb: usize, header: bool) -> Vec<u8> {
    let mut size = kb * 1024;
    if header {
        size += 16;
    }
    let mut v = vec![0u8; size];
    if header {
        v[..4].copy_from_slice(b"NES\x1a");
        v[4] = (kb / 16) as u8;
        fill_image(&mut v[16..]);
    } else {
        fill_image(&mut v);
    }
    v
}

/// `generate_fds_file`.
pub fn fds(sides: usize, header: bool) -> Vec<u8> {
    let mut size = sides * 65500;
    if header {
        size += 16;
    }
    let mut v = vec![0u8; size];
    if header {
        v[..4].copy_from_slice(b"FDS\x1a");
        v[4] = sides as u8;
        fill_image(&mut v[16..]);
    } else {
        fill_image(&mut v);
    }
    v
}

/// `generate_atari_7800_file`.
pub fn a7800(kb: usize, header: bool) -> Vec<u8> {
    let mut size = kb * 1024;
    if header {
        size += 128;
    }
    let mut v = vec![0u8; size];
    if header {
        v[0] = 3;
        v[1..10].copy_from_slice(b"ATARI7800");
        v[17..25].copy_from_slice(b"GameName");
        v[54] = 3;
        v[55] = 1;
        v[56] = 1;
        v[100..127].copy_from_slice(b"ACTUAL CARTDATA STARTS HERE");
        v[50] = (kb / 4) as u8;
        fill_image(&mut v[128..]);
    } else {
        fill_image(&mut v);
    }
    v
}

/// `generate_nds_file`.
pub fn nds(mb: usize, arm9_size: u32, arm7_size: u32) -> Vec<u8> {
    let mut v = vec![0u8; mb * 1024 * 1024];
    fill_image(&mut v);
    let arm9_addr: u32 = 65536;
    let arm7_addr = arm9_addr + arm9_size;
    let icon_addr = arm7_addr + arm7_size;
    v[0x20..0x24].copy_from_slice(&arm9_addr.to_le_bytes());
    v[0x2C..0x30].copy_from_slice(&arm9_size.to_le_bytes());
    v[0x30..0x34].copy_from_slice(&arm7_addr.to_le_bytes());
    v[0x3C..0x40].copy_from_slice(&arm7_size.to_le_bytes());
    v[0x68..0x6C].copy_from_slice(&icon_addr.to_le_bytes());
    v
}

/// The first 64 bytes of a cartridge in the three N64 byte orders.
pub const N64_Z64: [u8; 64] = [
    0x80, 0x37, 0x12, 0x40, 0x00, 0x00, 0x00, 0x0F, 0x80, 0x24, 0x60, 0x00, 0x00, 0x00, 0x14, 0x44,
    0x63, 0x5A, 0x2B, 0xFF, 0x8B, 0x02, 0x23, 0x26, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x53, 0x55, 0x50, 0x45, 0x52, 0x20, 0x4D, 0x41, 0x52, 0x49, 0x4F, 0x20, 0x36, 0x34, 0x20, 0x20,
    0x20, 0x20, 0x20, 0x20, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4E, 0x53, 0x4D, 0x45, 0x00,
];
pub const N64_V64: [u8; 64] = [
    0x37, 0x80, 0x40, 0x12, 0x00, 0x00, 0x0F, 0x00, 0x24, 0x80, 0x00, 0x60, 0x00, 0x00, 0x44, 0x14,
    0x5A, 0x63, 0xFF, 0x2B, 0x02, 0x8B, 0x26, 0x23, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x55, 0x53, 0x45, 0x50, 0x20, 0x52, 0x41, 0x4D, 0x49, 0x52, 0x20, 0x4F, 0x34, 0x36, 0x20, 0x20,
    0x20, 0x20, 0x20, 0x20, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4E, 0x00, 0x4D, 0x53, 0x00, 0x45,
];
pub const N64_N64: [u8; 64] = [
    0x40, 0x12, 0x37, 0x80, 0x0F, 0x00, 0x00, 0x00, 0x00, 0x60, 0x24, 0x80, 0x44, 0x14, 0x00, 0x00,
    0xFF, 0x2B, 0x5A, 0x63, 0x26, 0x23, 0x02, 0x8B, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x45, 0x50, 0x55, 0x53, 0x41, 0x4D, 0x20, 0x52, 0x20, 0x4F, 0x49, 0x52, 0x20, 0x20, 0x34, 0x36,
    0x20, 0x20, 0x20, 0x20, 0x00, 0x00, 0x00, 0x00, 0x4E, 0x00, 0x00, 0x00, 0x00, 0x45, 0x4D, 0x53,
];
pub const N64_NDD: [u8; 64] = [
    0xE8, 0x48, 0xD3, 0x16, 0x10, 0x13, 0x00, 0x45, 0x0C, 0x18, 0x24, 0x30, 0x3C, 0x48, 0x54, 0x60,
    0x6C, 0x78, 0x84, 0x90, 0x9C, 0xA8, 0xB4, 0xC0, 0xFF, 0xFF, 0xFF, 0xFF, 0x80, 0x02, 0x5C, 0x00,
    0x10, 0x16, 0x1C, 0x22, 0x28, 0x2A, 0x31, 0x32, 0x3A, 0x40, 0x46, 0x4C, 0x04, 0x0C, 0x14, 0x1C,
    0x24, 0x2C, 0x34, 0x3C, 0x44, 0x4C, 0x54, 0x5C, 0x04, 0x0C, 0x14, 0x1C, 0x24, 0x2C, 0x34, 0x3C,
];

/// `generate_iso9660_bin`: an ISO 9660 image of 2048-byte sectors.
pub fn iso9660_bin(num_sectors: u32, label: &str) -> Vec<u8> {
    let mut image = vec![0u8; num_sectors as usize * 2048];
    let vd = 16 * 2048;
    image[vd..vd + 8].copy_from_slice(&[0x01, b'C', b'D', b'0', b'0', b'1', 0x01, 0x00]);
    image[vd + 40..vd + 40 + label.len()].copy_from_slice(label.as_bytes());
    image[vd + 80] = (num_sectors & 0xFF) as u8;
    image[vd + 81] = ((num_sectors >> 8) & 0xFF) as u8;
    image[vd + 82] = ((num_sectors >> 16) & 0xFF) as u8;
    image[vd + 83] = ((num_sectors >> 24) & 0xFF) as u8;
    image[87] = (num_sectors & 0xFF) as u8;
    image[86] = ((num_sectors >> 8) & 0xFF) as u8;
    image[85] = ((num_sectors >> 16) & 0xFF) as u8;
    image[84] = ((num_sectors >> 24) & 0xFF) as u8;
    image[vd + 128] = 0x00;
    image[vd + 129] = 0x08;
    image[vd + 158] = 17;
    image[17 * 2048 - 4] = 18;
    image
}

/// `generate_iso9660_file`: adds `name` (with `\` folders) and returns the
/// offset of its contents.
pub fn iso9660_file(
    image: &mut [u8],
    filename: &str,
    contents: Option<&[u8]>,
    size: usize,
) -> usize {
    let root = 17 * 2048;
    let mut entry = root;
    let mut next_free = image[root - 4] as usize
        | (image[root - 3] as usize) << 8
        | (image[root - 2] as usize) << 16;
    let mut name = filename.strip_prefix('\\').unwrap_or(filename);
    while let Some((dir, rest)) = name.split_once('\\') {
        let len = dir.len();
        let mut found = false;
        while image[entry] != 0 {
            if image[entry + 25] != 0
                && image[entry + 33 + len] == 0
                && &image[entry + 33..entry + 33 + len] == dir.as_bytes()
            {
                entry = image[entry + 2] as usize * 2048;
                found = true;
                break;
            }
            entry += image[entry] as usize;
        }
        if !found {
            image[entry] = (len + 48) as u8;
            image[entry + 2] = (next_free & 0xFF) as u8;
            image[entry + 3] = ((next_free >> 8) & 0xFF) as u8;
            image[entry + 25] = 2;
            image[entry + 32] = len as u8;
            image[entry + 33..entry + 33 + len].copy_from_slice(dir.as_bytes());
            image[entry + 33 + len] = 0;
            entry = next_free * 2048;
            next_free += 1;
        }
        name = rest;
    }
    while image[entry] != 0 {
        entry += image[entry] as usize;
    }
    let len = name.len();
    image[entry] = (len + 48) as u8;
    image[entry + 2] = (next_free & 0xFF) as u8;
    image[entry + 3] = ((next_free >> 8) & 0xFF) as u8;
    image[entry + 10] = (size & 0xFF) as u8;
    image[entry + 11] = ((size >> 8) & 0xFF) as u8;
    image[entry + 12] = ((size >> 16) & 0xFF) as u8;
    image[entry + 32] = (len + 2) as u8;
    image[entry + 33..entry + 33 + len].copy_from_slice(name.as_bytes());
    image[entry + 33 + len] = b';';
    image[entry + 34 + len] = b'1';
    let start = next_free * 2048;
    match contents {
        Some(c) => image[start..start + size].copy_from_slice(c),
        None => fill_image(&mut image[start..start + size]),
    }
    next_free += size.div_ceil(2048);
    image[root - 4] = (next_free & 0xFF) as u8;
    image[root - 3] = ((next_free >> 8) & 0xFF) as u8;
    image[root - 2] = ((next_free >> 16) & 0xFF) as u8;
    start
}

/// `generate_psx_bin`.
pub fn psx_bin(binary_name: &str, binary_size: u32) -> Vec<u8> {
    let sectors = binary_size.div_ceil(2048) + 20;
    let cnf = format!("BOOT=cdrom:\\{binary_name};1\nTCB=4\nEVENT=10\nSTACK=801FFFF0\n");
    let mut image = iso9660_bin(sectors, "TEST");
    iso9660_file(&mut image, "SYSTEM.CNF", Some(cnf.as_bytes()), cnf.len());
    let exe = iso9660_file(&mut image, binary_name, None, binary_size as usize);
    image[exe..exe + 8].copy_from_slice(b"PS-X EXE");
    let s = binary_size - 2048;
    image[exe + 28..exe + 32].copy_from_slice(&s.to_le_bytes());
    image
}

/// `generate_ps2_bin`.
pub fn ps2_bin(binary_name: &str, binary_size: u32) -> Vec<u8> {
    let sectors = binary_size.div_ceil(2048) + 20;
    let cnf = format!("BOOT2 = cdrom0:\\{binary_name};1\nVER = 1.0\nVMODE = NTSC\n");
    let mut image = iso9660_bin(sectors, "TEST");
    iso9660_file(&mut image, "SYSTEM.CNF", Some(cnf.as_bytes()), cnf.len());
    let exe = iso9660_file(&mut image, binary_name, None, binary_size as usize);
    image[exe..exe + 4].copy_from_slice(b"\x7fELF");
    image
}

/// 2048-byte sectors as raw Mode 2 Form 1 2352-byte sectors (sync,
/// header, subheader, user data at 24).
pub fn to_mode2_2352(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() / 2048 * 2352);
    for (i, s) in input.chunks(2048).enumerate() {
        let mut sec = vec![0u8; 2352];
        sec[..12].copy_from_slice(&[
            0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0,
        ]);
        let lba = i as u32 + 150;
        let bcd = |v: u32| (((v / 10) << 4) | (v % 10)) as u8;
        sec[12] = bcd(lba / 75 / 60);
        sec[13] = bcd(lba / 75 % 60);
        sec[14] = bcd(lba % 75);
        sec[15] = 2;
        sec[24..24 + s.len()].copy_from_slice(s);
        out.extend_from_slice(&sec);
    }
    out
}
