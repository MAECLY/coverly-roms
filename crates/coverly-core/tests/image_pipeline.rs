use coverly_core::image::{
    probe_dimensions, process_image, Fit, ImageError, ImageLimits, OutputSpec,
};
use coverly_core::net::testing::png_bytes;
use coverly_core::profiles::{builtin_profiles, ImageFormat, Media};

fn spec(format: ImageFormat, fit: Fit) -> OutputSpec {
    OutputSpec {
        format,
        max_size: Some((250, 360)),
        fit,
        jpeg_quality: 90,
    }
}

#[test]
fn shrinks_into_the_box_keeping_aspect() {
    let out = process_image(
        &png_bytes(1000, 500),
        &spec(ImageFormat::Png, Fit::Contain),
        &ImageLimits::default(),
    )
    .unwrap();
    assert_eq!((out.width, out.height), (250, 125));
    assert_eq!(probe_dimensions(&out.bytes), Some((250, 125)));
    assert!(out.bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[test]
fn never_upscales() {
    let out = process_image(
        &png_bytes(100, 80),
        &spec(ImageFormat::Png, Fit::Contain),
        &ImageLimits::default(),
    )
    .unwrap();
    assert_eq!((out.width, out.height), (100, 80));
}

#[test]
fn pad_fills_the_whole_box() {
    let out = process_image(
        &png_bytes(1000, 500),
        &spec(ImageFormat::Png, Fit::Pad { rgba: [0, 0, 0, 0] }),
        &ImageLimits::default(),
    )
    .unwrap();
    assert_eq!(probe_dimensions(&out.bytes), Some((250, 360)));
}

#[test]
fn encodes_jpeg_when_the_slot_asks() {
    let out = process_image(
        &png_bytes(400, 400),
        &spec(ImageFormat::Jpg, Fit::Contain),
        &ImageLimits::default(),
    )
    .unwrap();
    assert!(out.bytes.starts_with(&[0xFF, 0xD8]));
    assert_eq!(probe_dimensions(&out.bytes), Some((250, 250)));
}

#[test]
fn rejects_non_images() {
    let err = process_image(
        b"<html><body>404 Not Found</body></html>",
        &spec(ImageFormat::Png, Fit::Contain),
        &ImageLimits::default(),
    )
    .unwrap_err();
    assert_eq!(err, ImageError::NotAnImage);
}

#[test]
fn rejects_truncated_images() {
    let png = png_bytes(64, 64);
    let err = process_image(
        &png[..60],
        &spec(ImageFormat::Png, Fit::Contain),
        &ImageLimits::default(),
    )
    .unwrap_err();
    assert!(matches!(err, ImageError::Decode(_)), "{err:?}");
}

#[test]
fn rejects_oversized_dimensions() {
    let err = process_image(
        &png_bytes(9000, 1),
        &spec(ImageFormat::Png, Fit::Contain),
        &ImageLimits::default(),
    )
    .unwrap_err();
    assert_eq!(
        err,
        ImageError::Dimensions {
            width: 9000,
            height: 1
        }
    );
}

#[test]
fn rejects_oversized_downloads() {
    let limits = ImageLimits {
        max_input_bytes: 10,
        ..ImageLimits::default()
    };
    assert!(matches!(
        process_image(
            &png_bytes(8, 8),
            &spec(ImageFormat::Png, Fit::Contain),
            &limits
        ),
        Err(ImageError::TooLarge { .. })
    ));
}

#[test]
fn output_spec_from_the_anbernic_slot() {
    let p = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "anbernic-stock")
        .unwrap();
    let s = OutputSpec::for_slot(p.slot(Media::Cover).unwrap(), Fit::Contain, 90);
    assert_eq!((s.format, s.max_size), (ImageFormat::Png, Some((250, 360))));
}

#[test]
fn crop_cuts_the_centre_to_the_ratio_then_fits_the_box() {
    // A 3:1 hero (1920x620) cropped to 16:9 keeps the full height and the
    // centre 1102 px; it is never upscaled to the 1920x1080 box.
    let crop = Fit::Crop { w: 16, h: 9 };
    let hero = OutputSpec {
        format: ImageFormat::Png,
        max_size: Some((1920, 1080)),
        fit: crop,
        jpeg_quality: 90,
    };
    let out = process_image(&png_bytes(1920, 620), &hero, &ImageLimits::default()).unwrap();
    assert_eq!((out.width, out.height), (1102, 620));
    // A 4K hero is cropped, then shrunk into the box.
    let out = process_image(&png_bytes(3840, 1240), &hero, &ImageLimits::default()).unwrap();
    assert_eq!((out.width, out.height), (1920, 1080));
    // Taller than 16:9: the centre rows are kept.
    let out = process_image(&png_bytes(1600, 1600), &hero, &ImageLimits::default()).unwrap();
    assert_eq!((out.width, out.height), (1600, 900));
    // Already 16:9: untouched; no box: only the crop.
    let out = process_image(&png_bytes(1280, 720), &hero, &ImageLimits::default()).unwrap();
    assert_eq!((out.width, out.height), (1280, 720));
    let free = OutputSpec {
        max_size: None,
        ..hero
    };
    let out = process_image(&png_bytes(900, 300), &free, &ImageLimits::default()).unwrap();
    assert_eq!((out.width, out.height), (533, 300));
}

#[test]
fn crop_keeps_the_middle_of_the_image() {
    // Left third red, middle green, right third blue: a 16:9 crop of a
    // 3:1 image shows only green at its edges' middle.
    use image::{ImageBuffer, Rgba};
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(300, 100, |x, _| {
        if x < 100 {
            Rgba([255, 0, 0, 255])
        } else if x < 200 {
            Rgba([0, 255, 0, 255])
        } else {
            Rgba([0, 0, 255, 255])
        }
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let out = process_image(
        bytes.get_ref(),
        &OutputSpec {
            format: ImageFormat::Png,
            max_size: None,
            fit: Fit::Crop { w: 1, h: 1 },
            jpeg_quality: 90,
        },
        &ImageLimits::default(),
    )
    .unwrap();
    assert_eq!((out.width, out.height), (100, 100));
    let back = image::load_from_memory(&out.bytes).unwrap().to_rgba8();
    assert_eq!(back.get_pixel(0, 50), &Rgba([0, 255, 0, 255]));
    assert_eq!(back.get_pixel(99, 50), &Rgba([0, 255, 0, 255]));
}

#[test]
fn fit_for_media_follows_the_slot_kind() {
    use coverly_core::image::fit_for_media;
    let crop = Fit::Crop { w: 16, h: 9 };
    assert_eq!(fit_for_media(Fit::Stretch, crop, Media::Background), crop);
    assert_eq!(
        fit_for_media(Fit::Stretch, Fit::Contain, Media::Background),
        Fit::Contain
    );
    for m in [Media::Logo, Media::Icon] {
        assert_eq!(fit_for_media(Fit::Stretch, crop, m), Fit::Contain);
    }
    for m in [Media::Cover, Media::CoverWide, Media::Screenshot] {
        assert_eq!(fit_for_media(Fit::Stretch, crop, m), Fit::Stretch);
    }
}

#[test]
fn transparent_slots_keep_alpha() {
    let mut clear = image::RgbaImage::new(40, 40);
    clear.put_pixel(20, 20, image::Rgba([200, 10, 10, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    clear.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let library = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap();
    for media in [Media::Box3d, Media::Physical, Media::Bezel] {
        let slot = library.slot(media).unwrap();
        let fit = coverly_core::image::fit_for_media(Fit::Stretch, Fit::Contain, media);
        assert_eq!(fit, Fit::Contain, "{media:?} is never stretched");
        let spec = OutputSpec::for_slot(slot, fit, 90);
        let out = process_image(png.get_ref(), &spec, &ImageLimits::default()).unwrap();
        let back = image::load_from_memory(&out.bytes).unwrap().to_rgba8();
        assert_eq!(back.get_pixel(0, 0).0[3], 0, "{media:?}");
        assert_eq!(back.get_pixel(20, 20).0[3], 255, "{media:?}");
    }
}
