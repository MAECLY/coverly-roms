//! The art choice store (art slots spec §6.4). Everything under target/.

use std::path::{Path, PathBuf};

use coverly_core::art::choices::{
    keep_animated, keep_bytes, keep_bytes_capped, kept_path, sniff_animated, still_path,
    AnimatedKind, ArtChoice, ArtChoices, ChoiceError, SgdbGameRef, CHOICES_DIR, CHOICES_FILE,
    MAX_ANIMATED_BYTES,
};
use coverly_core::profiles::Media;
use tempfile::TempDir;

fn tmp() -> TempDir {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
    std::fs::create_dir_all(&base).unwrap();
    TempDir::new_in(base).unwrap()
}

fn choice(id: u64) -> ArtChoice {
    ArtChoice {
        source: "steamgriddb".into(),
        asset_id: Some(id),
        url: format!("https://cdn2.steamgriddb.com/logo/{id}.png"),
        style: Some("official".into()),
        size: Some((800, 310)),
        author: Some("Pixel Smith".into()),
        chosen_at: 1_700_000_000,
        ..ArtChoice::default()
    }
}

fn rom(dir: &TempDir) -> PathBuf {
    dir.path().join("ROMS/GBA/Golden Sun.gba")
}

#[test]
fn round_trip() {
    let d = tmp();
    let path = d.path().join(CHOICES_FILE);
    let mut c = ArtChoices::default();
    c.pin(&rom(&d), Media::Logo, choice(1));
    c.set_sgdb_game(
        &rom(&d),
        Some(SgdbGameRef {
            id: 5248,
            name: "Golden Sun".into(),
            verified: true,
        }),
    );
    c.save(&path).unwrap();
    let back = ArtChoices::read(&path);
    assert_eq!(back, c);
    assert_eq!(back.slot(&rom(&d), Media::Logo).unwrap().asset_id, Some(1));
    assert_eq!(
        back.get(&rom(&d)).unwrap().sgdb_game.as_ref().unwrap().id,
        5248
    );
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("\"logo\""),
        "media keys are wire names: {text}"
    );
}

#[test]
fn bounded_read_over_8_mb_is_empty() {
    let d = tmp();
    let path = d.path().join(CHOICES_FILE);
    let f = std::fs::File::create(&path).unwrap();
    f.set_len(8 * 1024 * 1024 + 1).unwrap();
    assert!(ArtChoices::read(&path).is_empty());
    assert!(path.exists(), "read never touches the file");
}

#[test]
fn bad_file_is_renamed_aside_before_save() {
    let d = tmp();
    let path = d.path().join(CHOICES_FILE);
    std::fs::write(&path, "{ not json").unwrap();
    let mut c = ArtChoices::load_for_update(&path);
    assert!(c.is_empty());
    c.pin(&rom(&d), Media::Logo, choice(2));
    c.save(&path).unwrap();
    let aside: Vec<_> = std::fs::read_dir(d.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("art-choices.json.bad-"))
        .collect();
    assert_eq!(aside.len(), 1);
    assert_eq!(
        std::fs::read_to_string(d.path().join(&aside[0])).unwrap(),
        "{ not json"
    );
}

#[test]
fn save_is_atomic_and_removes_unreferenced_kept_files() {
    let d = tmp();
    let path = d.path().join(CHOICES_FILE);
    let kept = d.path().join(CHOICES_DIR);
    let a = keep_bytes(&kept, b"image a", "png").unwrap();
    let b = keep_bytes(&kept, b"image b", "png").unwrap();
    let mut c = ArtChoices::default();
    c.pin(
        &rom(&d),
        Media::Logo,
        ArtChoice {
            sha1: Some(a.clone()),
            ext: Some("png".into()),
            ..choice(3)
        },
    );
    c.save(&path).unwrap();
    assert!(!path.with_extension("json.tmp").exists());
    assert!(kept_path(&kept, &a, "png").unwrap().exists());
    assert!(
        !kept_path(&kept, &b, "png").unwrap().exists(),
        "b was unreferenced"
    );
}

#[test]
fn pin_keeps_one_previous_and_unpin_restores_it() {
    let d = tmp();
    let mut c = ArtChoices::default();
    c.pin(&rom(&d), Media::Logo, choice(1));
    c.pin(&rom(&d), Media::Logo, choice(2));
    c.pin(&rom(&d), Media::Logo, choice(3));
    let cur = c.slot(&rom(&d), Media::Logo).unwrap();
    assert_eq!(cur.asset_id, Some(3));
    let prev = cur.previous.as_deref().unwrap();
    assert_eq!(prev.asset_id, Some(2));
    assert!(prev.previous.is_none(), "one level only");
    let removed = c.unpin(&rom(&d), Media::Logo).unwrap();
    assert_eq!(removed.asset_id, Some(3));
    assert_eq!(c.slot(&rom(&d), Media::Logo).unwrap().asset_id, Some(2));
    c.unpin(&rom(&d), Media::Logo).unwrap();
    assert!(c.slot(&rom(&d), Media::Logo).is_none());
    assert!(c.is_empty());
}

#[test]
fn keep_bytes_refuses_past_the_cap() {
    let d = tmp();
    let kept = d.path().join(CHOICES_DIR);
    keep_bytes_capped(&kept, &[1u8; 60], "png", 100).unwrap();
    // The same bytes again are not stored twice and never refused.
    keep_bytes_capped(&kept, &[1u8; 60], "png", 100).unwrap();
    assert!(matches!(
        keep_bytes_capped(&kept, &[2u8; 60], "png", 100),
        Err(ChoiceError::Full)
    ));
    assert_eq!(
        std::fs::read_dir(&kept).unwrap().count(),
        1,
        "nothing evicted"
    );
}

#[test]
fn kept_path_refuses_non_hex_and_traversal() {
    let dir = Path::new("/x");
    let ok = "0123456789abcdef0123456789abcdef01234567";
    assert!(kept_path(dir, ok, "png").is_some());
    assert!(kept_path(dir, ok, "exe").is_none());
    assert!(kept_path(dir, "../../etc/passwd", "png").is_none());
    assert!(kept_path(dir, &ok.to_uppercase(), "png").is_none());
    assert!(kept_path(dir, &ok[..39], "png").is_none());
    assert!(kept_path(dir, "g123456789abcdef0123456789abcdef01234567", "png").is_none());
}

#[test]
fn no_secret_looking_field_is_serialised() {
    let d = tmp();
    let mut c = ArtChoices::default();
    c.pin(&rom(&d), Media::Icon, choice(9));
    c.set_sgdb_game(
        &rom(&d),
        Some(SgdbGameRef {
            id: 1,
            name: "X".into(),
            verified: false,
        }),
    );
    let json = serde_json::to_string(&c).unwrap();
    for word in ["steam64", "avatar", "key", "token"] {
        assert!(!json.contains(word), "{word} in {json}");
    }
}

#[test]
fn rekey_moves_the_entry() {
    let d = tmp();
    let from = d.path().join("ROMS/gba/a.gba");
    let to = d.path().join("ROMS/GBA/A.gba");
    let mut c = ArtChoices::default();
    c.pin(&from, Media::Logo, choice(4));
    assert!(c.rekey(&from, &to));
    assert!(c.get(&from).is_none());
    assert_eq!(c.slot(&to, Media::Logo).unwrap().asset_id, Some(4));
    assert!(!c.rekey(&from, &to), "nothing left to move");
}

/// A two-frame 4×2 GIF: red, then blue.
fn animated_gif() -> Vec<u8> {
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame, Rgba, RgbaImage};
    let mut out = Vec::new();
    {
        let mut enc = GifEncoder::new(&mut out);
        for px in [Rgba([255, 0, 0, 255]), Rgba([0, 0, 255, 255])] {
            let frame = Frame::from_parts(
                RgbaImage::from_pixel(4, 2, px),
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            );
            enc.encode_frame(frame).unwrap();
        }
    }
    out
}

fn still_png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 2, image::Rgba([0, 255, 0, 255]))
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

/// `still_png` with an `acTL` chunk after IHDR: an APNG header.
fn apng_header() -> Vec<u8> {
    let png = still_png();
    // signature (8) + IHDR chunk (4 len + 4 type + 13 data + 4 crc).
    let at = 8 + 25;
    let mut out = png[..at].to_vec();
    out.extend_from_slice(&[0, 0, 0, 8]);
    out.extend_from_slice(b"acTL");
    out.extend_from_slice(&[0, 0, 0, 2, 0, 0, 0, 0]);
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&png[at..]);
    out
}

fn webp_header(animated: bool) -> Vec<u8> {
    let mut b = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
    b.extend_from_slice(&[10, 0, 0, 0, if animated { 0x02 } else { 0 }, 0, 0, 0]);
    b
}

#[test]
fn sniff_accepts_webp_apng_gif_only() {
    assert_eq!(sniff_animated(&animated_gif()), Some(AnimatedKind::Gif));
    assert_eq!(sniff_animated(&apng_header()), Some(AnimatedKind::Apng));
    assert_eq!(sniff_animated(&webp_header(true)), Some(AnimatedKind::WebP));
    assert_eq!(sniff_animated(&webp_header(false)), None);
    assert_eq!(sniff_animated(&still_png()), None);
    assert_eq!(sniff_animated(b"\xff\xd8\xff\xe0 jpeg"), None);
    assert_eq!(sniff_animated(b""), None);
    // A truncated PNG never reads past its end.
    assert_eq!(sniff_animated(&still_png()[..20]), None);
}

#[test]
fn animated_over_24_mb_is_refused() {
    let dir = tmp();
    let mut big = animated_gif();
    big.resize(MAX_ANIMATED_BYTES + 1, 0);
    assert!(matches!(
        keep_animated(dir.path(), &big),
        Err(ChoiceError::TooLarge)
    ));
    assert!(matches!(
        keep_animated(dir.path(), &still_png()),
        Err(ChoiceError::NotAnimated)
    ));
    assert_eq!(
        std::fs::read_dir(dir.path())
            .map(|d| d.count())
            .unwrap_or(0),
        0
    );
}

#[test]
fn still_is_first_frame_png() {
    let dir = tmp();
    let gif = animated_gif();
    let (sha1, ext) = keep_animated(dir.path(), &gif).unwrap();
    assert_eq!(ext, "gif");
    let original = kept_path(dir.path(), &sha1, "gif").unwrap();
    assert_eq!(std::fs::read(&original).unwrap(), gif);
    let still = still_path(dir.path(), &sha1).unwrap();
    let img = image::load_from_memory(&std::fs::read(&still).unwrap()).unwrap();
    assert_eq!(
        image::guess_format(&std::fs::read(&still).unwrap()).unwrap(),
        image::ImageFormat::Png
    );
    // The first frame is red.
    assert_eq!(img.to_rgba8().get_pixel(0, 0).0, [255, 0, 0, 255]);
    // Kept once: a second keep is a no-op.
    assert_eq!(keep_animated(dir.path(), &gif).unwrap().0, sha1);
}

#[test]
fn undoing_a_job_takes_back_only_its_pins() {
    let d = tmp();
    let r = rom(&d);
    let mut c = ArtChoices::default();
    c.pin(&r, Media::Cover, choice(1));
    c.pin(
        &r,
        Media::Cover,
        ArtChoice {
            job: Some("job-b".into()),
            ..choice(2)
        },
    );
    c.pin(
        &r,
        Media::Logo,
        ArtChoice {
            job: Some("job-a".into()),
            ..choice(3)
        },
    );
    assert!(!c.unpin_job("job-z"), "no pin of that job");
    assert!(c.unpin_job("job-b"));
    // The previous pin is back; the other job's pin stays.
    assert_eq!(c.slot(&r, Media::Cover).unwrap().asset_id, Some(1));
    assert_eq!(c.slot(&r, Media::Logo).unwrap().asset_id, Some(3));
    assert!(c.unpin_job("job-a"));
    assert!(c.slot(&r, Media::Logo).is_none());
}
