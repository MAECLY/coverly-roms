//! Values baked in at build time, kept out of plain sight.
//!
//! ScreenScraper gives each app one credential, so every copy of Coverly
//! carries it. Anyone determined can take it out of the program: this is
//! not encryption, and no key inside an app could make it so. It only keeps
//! the value from showing up in a plain search of the binary, like the ones
//! that bots run. What protects the user (their own password) is in the
//! system's keychain, never here.

/// Where the mask starts; each byte uses the next step of it.
const SEED: u32 = 0x9E37_79B9;

const fn step(x: u32) -> u32 {
    let x = x ^ (x << 13);
    let x = x ^ (x >> 17);
    x ^ (x << 5)
}

/// `value` masked, at compile time. `N` is its length.
pub(super) const fn mask<const N: usize>(value: &str) -> [u8; N] {
    let bytes = value.as_bytes();
    let mut out = [0u8; N];
    let mut x = SEED;
    let mut i = 0;
    while i < N {
        x = step(x);
        out[i] = bytes[i] ^ (x >> 24) as u8;
        i += 1;
    }
    out
}

/// The value of [`mask`]. `black_box` keeps the compiler from working it
/// out while it builds, which would leave the plain value in the binary.
pub(super) fn unmask(masked: &[u8]) -> Option<String> {
    let mut x = std::hint::black_box(SEED);
    let bytes = std::hint::black_box(masked)
        .iter()
        .map(|b| {
            x = step(x);
            b ^ (x >> 24) as u8
        })
        .collect();
    String::from_utf8(bytes).ok()
}

/// The environment variable `$name` of the build, or `None`.
macro_rules! baked {
    ($name:literal) => {{
        const PLAIN: &str = match option_env!($name) {
            Some(v) => v,
            None => "",
        };
        static MASKED: [u8; PLAIN.len()] = $crate::credentials::baked::mask(PLAIN);
        $crate::credentials::baked::unmask(&MASKED)
    }};
}
pub(super) use baked;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_masked_value_comes_back_and_does_not_look_like_itself() {
        const PLAIN: &str = "Contraseña-Example_42";
        static MASKED: [u8; PLAIN.len()] = mask(PLAIN);
        assert_eq!(unmask(&MASKED).as_deref(), Some(PLAIN));
        assert!(!MASKED
            .windows(3)
            .any(|w| PLAIN.as_bytes().windows(3).any(|p| p == w)));
        assert_eq!(unmask(&[]).as_deref(), Some(""));
    }
}
