//! The title image of an original Xbox game (sources tanda 2 §5.4): the
//! `$$XTIMAGE` section of its XBE is an `XPR0` container with one texture
//! (xboxdevwiki «XBE», «XPR»; Cxbx-Reloaded documents the same register
//! layout). Only what those images use is read: DXT1, DXT5 and swizzled
//! 32-bit colour, a power of two up to [`MAX_SIDE`] a side, the first
//! mipmap. Anything else gives no image.

use image::{Rgba, RgbaImage};

/// Largest side read, in pixels (the console's own are 128 or 64).
pub const MAX_SIDE: u32 = 256;
/// Header of the container plus the one texture resource in it.
const HEAD: usize = 0x20;

const FMT_ARGB: u32 = 0x06;
const FMT_XRGB: u32 = 0x07;
const FMT_DXT1: u32 = 0x0C;
const FMT_DXT5: u32 = 0x0F;

fn le16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(o..o.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn le32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(o..o.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// The first texture of an `XPR0` container.
pub fn decode_xpr(bytes: &[u8]) -> Option<RgbaImage> {
    if bytes.get(..4)? != b"XPR0" {
        return None;
    }
    let data_at = usize::try_from(le32(bytes, 8)?).ok()?;
    if data_at < HEAD {
        return None;
    }
    // D3DTexture: Common, Data, Lock, Format, Size.
    let start = data_at.checked_add(usize::try_from(le32(bytes, 0x10)?).ok()?)?;
    let format = le32(bytes, 0x18)?;
    let (log_w, log_h) = ((format >> 20) & 0xF, (format >> 24) & 0xF);
    let (w, h) = (1u32 << log_w, 1u32 << log_h);
    if w > MAX_SIDE || h > MAX_SIDE || w < 4 || h < 4 {
        return None;
    }
    let data = bytes.get(start..)?;
    match (format >> 8) & 0xFF {
        FMT_DXT1 => dxt(data, w, h, false),
        FMT_DXT5 => dxt(data, w, h, true),
        FMT_ARGB => argb(data, w, h, true),
        FMT_XRGB => argb(data, w, h, false),
        _ => None,
    }
}

/// Swizzled 32-bit pixels: the bits of x and y are interleaved while both
/// have some left, then the longer side takes the rest.
fn argb(data: &[u8], w: u32, h: u32, alpha: bool) -> Option<RgbaImage> {
    let len = usize::try_from(w * h * 4).ok()?;
    let data = data.get(..len)?;
    let mut img = RgbaImage::new(w, h);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let (mut at, mut out_bit, mut bit) = (0u32, 0, 1u32);
        while bit < w || bit < h {
            if bit < w {
                at |= u32::from(x & bit != 0) << out_bit;
                out_bit += 1;
            }
            if bit < h {
                at |= u32::from(y & bit != 0) << out_bit;
                out_bit += 1;
            }
            bit <<= 1;
        }
        let o = usize::try_from(at).ok()? * 4;
        let p = data.get(o..o + 4)?;
        *px = Rgba([p[2], p[1], p[0], if alpha { p[3] } else { 255 }]);
    }
    Some(img)
}

fn rgb565(c: u16) -> [u16; 3] {
    let (r, g, b) = (c >> 11, (c >> 5) & 0x3F, c & 0x1F);
    [
        (r << 3) | (r >> 2),
        (g << 2) | (g >> 4),
        (b << 3) | (b >> 2),
    ]
}

/// The four colours of a DXT colour block. `five` blocks never use the
/// three-colour mode.
fn palette(block: &[u8], five: bool) -> Option<[[u8; 4]; 4]> {
    let (c0, c1) = (le16(block, 0)?, le16(block, 2)?);
    let (a, b) = (rgb565(c0), rgb565(c1));
    let mix = |x: u16, y: u16| {
        let mut out = [0u8, 0, 0, 255];
        for i in 0..3 {
            // Weighted means of values up to 255.
            out[i] = ((a[i] * x + b[i] * y) / (x + y)) as u8;
        }
        out
    };
    Some(if c0 > c1 || five {
        [mix(1, 0), mix(0, 1), mix(2, 1), mix(1, 2)]
    } else {
        [mix(1, 0), mix(0, 1), mix(1, 1), [0, 0, 0, 0]]
    })
}

/// The eight alphas of a DXT5 block.
fn alphas(block: &[u8]) -> Option<[u8; 8]> {
    let (a, b) = (u16::from(*block.first()?), u16::from(*block.get(1)?));
    let mut out = [a as u8, b as u8, 0, 0, 0, 0, 0, 255];
    let steps: u16 = if a > b { 7 } else { 5 };
    for i in 1..steps {
        out[usize::from(i) + 1] = (((steps - i) * a + i * b) / steps) as u8;
    }
    Some(out)
}

fn dxt(data: &[u8], w: u32, h: u32, five: bool) -> Option<RgbaImage> {
    let size = if five { 16 } else { 8 };
    let blocks = usize::try_from((w / 4) * (h / 4)).ok()?;
    let data = data.get(..blocks.checked_mul(size)?)?;
    let mut img = RgbaImage::new(w, h);
    for (at, block) in (0u32..).zip(data.chunks_exact(size)) {
        let (bx, by) = ((at % (w / 4)) * 4, (at / (w / 4)) * 4);
        let colour = &block[size - 8..];
        let colours = palette(colour, five)?;
        let picks = le32(colour, 4)?;
        let alpha = five.then(|| alphas(block)).flatten();
        let mut alpha_picks = 0u64;
        if five {
            for (i, b) in block[2..8].iter().enumerate() {
                alpha_picks |= u64::from(*b) << (8 * i);
            }
        }
        for i in 0..16u32 {
            let mut px = colours[((picks >> (2 * i)) & 3) as usize];
            if let Some(a) = &alpha {
                px[3] = a[((alpha_picks >> (3 * i)) & 7) as usize];
            }
            img.put_pixel(bx + i % 4, by + i / 4, Rgba(px));
        }
    }
    Some(img)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::consoles::testing::xpr0;

    #[test]
    fn dxt1_block_decodes() {
        // Red and blue ends; the first row picks each of the four colours.
        let block = [0x00, 0xF8, 0x1F, 0x00, 0b1110_0100, 0, 0, 0];
        let img = decode_xpr(&xpr0(FMT_DXT1, 2, 2, &block)).unwrap();
        assert_eq!(img.dimensions(), (4, 4));
        assert_eq!(img.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(1, 0).0, [0, 0, 255, 255]);
        assert_eq!(img.get_pixel(2, 0).0, [170, 0, 85, 255]);
        assert_eq!(img.get_pixel(3, 0).0, [85, 0, 170, 255]);
        // The other order has a transparent colour.
        let block = [0x1F, 0x00, 0x00, 0xF8, 0b11, 0, 0, 0];
        let img = decode_xpr(&xpr0(FMT_DXT1, 2, 2, &block)).unwrap();
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
    }

    #[test]
    fn dxt5_alpha_decodes() {
        // Alpha 255..0, first pixel takes the second value.
        let block = [255, 0, 1, 0, 0, 0, 0, 0, 0x00, 0xF8, 0x1F, 0x00, 0, 0, 0, 0];
        let img = decode_xpr(&xpr0(FMT_DXT5, 2, 2, &block)).unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [255, 0, 0, 0]);
        assert_eq!(img.get_pixel(1, 0).0, [255, 0, 0, 255]);
    }

    #[test]
    fn swizzled_argb_decodes() {
        // 8 x 4: each pixel's blue is its own index in memory.
        let mut data = Vec::new();
        for i in 0..32u8 {
            data.extend([i, 0, 0, 200]);
        }
        let img = decode_xpr(&xpr0(FMT_ARGB, 3, 2, &data)).unwrap();
        let blue = |x, y| img.get_pixel(x, y).0[2];
        assert_eq!(
            (blue(0, 0), blue(1, 0), blue(0, 1), blue(1, 1)),
            (0, 1, 2, 3)
        );
        assert_eq!((blue(2, 0), blue(0, 2), blue(4, 0)), (4, 8, 16));
        assert_eq!(img.get_pixel(0, 0).0[3], 200);
        let img = decode_xpr(&xpr0(FMT_XRGB, 3, 2, &data)).unwrap();
        assert_eq!(img.get_pixel(0, 0).0[3], 255);
    }

    #[test]
    fn odd_containers_give_no_image() {
        let data = vec![0u8; 512 * 512];
        assert!(decode_xpr(&xpr0(FMT_DXT1, 9, 2, &data)).is_none(), "512 px");
        assert!(decode_xpr(&xpr0(0x12, 3, 3, &data)).is_none(), "linear");
        assert!(decode_xpr(&xpr0(FMT_DXT1, 7, 7, &data[..100])).is_none());
        let mut far = xpr0(FMT_DXT1, 2, 2, &data[..8]);
        far[0x10..0x14].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode_xpr(&far).is_none());
    }

    #[test]
    fn random_bytes_never_panic() {
        // A fixed xorshift stream: the same bytes on every run.
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        for round in 0..5_000usize {
            let mut b: Vec<u8> = (0..round % 300)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    x as u8
                })
                .collect();
            if b.len() > 0x20 {
                b[..4].copy_from_slice(b"XPR0");
                b[8..12].copy_from_slice(&0x20u32.to_le_bytes());
                b[0x10..0x14].copy_from_slice(&[0; 4]);
            }
            let _ = decode_xpr(&b);
        }
    }
}
