//! Every format against the same picture read by other means (FR-05). The files are those of
//! `cargo xtask fixtures`.

use std::path::PathBuf;

use image::{DynamicImage, RgbaImage};
use leview_core::picture::byte_length;

use super::*;

pub fn fixture(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .join(name);
    assert!(
        path.exists(),
        "{name} is missing: run `cargo xtask fixtures`"
    );
    path
}

pub fn open(name: &str) -> Result<Decoded, Error> {
    let bytes = std::fs::read(fixture(&format!("image/{name}"))).unwrap();
    decode(&bytes, name.rsplit('.').next().unwrap())
}

/// The picture as the user sees it, whole and at 100 %.
pub fn seen(name: &str) -> (Decoded, RgbaImage) {
    let decoded = open(name).unwrap_or_else(|error| panic!("{name}: {error}"));
    let size = decoded.picture.size();
    let mut pixels = vec![0; byte_length(size)];
    decoded
        .picture
        .render([0, 0, size[0], size[1]], size, &mut pixels)
        .unwrap();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let picture = RgbaImage::from_raw(size[0], size[1], pixels).unwrap();
    (decoded, picture)
}

pub fn reference(name: &str) -> RgbaImage {
    let bytes = std::fs::read(fixture(name)).unwrap();
    image::load_from_memory(&bytes).unwrap().to_rgba8()
}

/// The mean difference between the channels of two pictures. What cannot be seen does not count.
fn difference(one: &RgbaImage, other: &RgbaImage) -> f64 {
    assert_eq!(one.dimensions(), other.dimensions());
    let mut sum = 0;
    for (one, other) in one.pixels().zip(other.pixels()) {
        let ([r, g, b, a], [s, h, c, d]) = (one.0, other.0);
        let over = |value: u8, alpha: u8| colour::times(value, alpha);
        for (one, other) in [(r, s), (g, h), (b, c)] {
            sum += u64::from(over(one, a).abs_diff(over(other, d)));
        }
        sum += u64::from(a.abs_diff(d));
    }
    sum as f64 / f64::from(one.width() * one.height() * 4)
}

pub fn assert_like(name: &str, expected: &RgbaImage, tolerance: f64) -> Decoded {
    let (decoded, picture) = seen(name);
    let found = difference(&picture, expected);
    assert!(found <= tolerance, "{name} differs by {found:.2}");
    decoded
}

#[test]
fn every_required_format_shows_the_same_picture() {
    let card = reference("image/sample.png");
    for (name, format, tolerance) in [
        ("sample.png", FormatId::Png, 0.0),
        ("sample.bmp", FormatId::Bmp, 0.0),
        ("sample.webp", FormatId::Webp, 0.0),
        ("sample.tif", FormatId::Tiff, 0.0),
        ("sample.jpg", FormatId::Jpeg, 1.5),
        ("sample.gif", FormatId::Gif, 2.0),
        ("deep.png", FormatId::Png, 0.0),
    ] {
        let decoded = assert_like(name, &card, tolerance);
        assert_eq!(decoded.format, format);
        assert!(!decoded.picture.is_transparent() && !decoded.animated);
        assert_eq!(decoded.pages, 1);
        assert_eq!(decoded.bit_depth, if name == "deep.png" { 16 } else { 8 });
    }
}

#[test]
fn the_colour_depth_is_the_one_of_the_file() {
    for (name, bits) in [
        ("sample.png", 24),
        ("transparent.png", 32),
        ("deep.png", 48),
        ("sample.jpg", 24),
        ("cmyk.jpg", 32),
        ("sample.gif", 8),
        ("sample.bmp", 24),
        ("run-length.bmp", 8),
        ("sample.webp", 24),
        ("sample.ico", 32),
        ("colour-16.tif", 48),
        ("table-8.tif", 8),
        ("table-4.tif", 4),
        ("white-is-zero.tif", 1),
        ("ink.tif", 40),
    ] {
        assert_eq!(open(name).unwrap().pixel_bits, bits, "{name}");
    }
}

#[test]
fn files_of_other_programs_look_as_in_them() {
    for (name, tolerance) in [
        ("lossy.webp", 1.0),
        ("lossy-transparent.webp", 1.0),
        ("animated.webp", 1.0),
        ("progressive.jpg", 1.0),
        ("cmyk.jpg", 3.0),
    ] {
        let expected = reference(&format!("reference/{name}.png"));
        let decoded = assert_like(name, &expected, tolerance);
        assert_eq!(decoded.animated, name == "animated.webp");
        assert_eq!(
            decoded.picture.is_transparent(),
            expected.pixels().any(|pixel| pixel.0[3] != 255),
            "{name}"
        );
    }
    // The decoder of `image` reads it by itself, so it is only the right size and not empty.
    let (_, picture) = seen("run-length.bmp");
    assert_eq!(picture.dimensions(), (127, 64));
    assert!(
        picture
            .pixels()
            .any(|pixel| pixel != picture.get_pixel(0, 0))
    );
}

#[test]
fn every_kind_of_tiff_shows_the_same_picture() {
    let expected = reference("image/colour-8.tif");
    for (name, bits, tolerance) in [
        ("colour-8.tif", 8, 0.0),
        ("colour-16.tif", 16, 1.0),
        ("table-8.tif", 8, 8.0),
        ("table-4.tif", 4, 25.0),
        ("ink.tif", 8, 3.0),
    ] {
        assert_eq!(assert_like(name, &expected, tolerance).bit_depth, bits);
    }
    let gray = DynamicImage::from(expected).to_luma8();
    let gray = DynamicImage::from(gray).to_rgba8();
    assert_like("gray.tif", &gray, 8.0);
    // Black and white in small dots, so it is only as light as the picture.
    let light = |picture: &RgbaImage| {
        let sum: u64 = picture.pixels().map(|pixel| u64::from(pixel.0[0])).sum();
        sum as f64 / f64::from(picture.width() * picture.height())
    };
    let (_, dots) = seen("white-is-zero.tif");
    assert!((light(&dots) - light(&gray)).abs() < 40.0);
    assert!(seen("gray-transparent.tif").0.picture.is_transparent());
    seen("planes.tif");
    seen("jpeg-tiles.tif");
}

#[test]
fn the_picture_is_upright_and_its_profile_followed() {
    let card = reference("image/sample.png");
    assert_like("rotated-exif.jpg", &card, 1.5);
    assert_like("profile-adobe-rgb.jpg", &card, 2.0);
}

#[test]
fn an_icon_shows_its_largest_picture() {
    assert_eq!(seen("sample.ico").1.dimensions(), (256, 256));
    let (_, picture) = seen("several-sizes.ico");
    assert!(picture.width() >= 48, "{:?}", picture.dimensions());
}

#[test]
fn an_icon_can_have_any_png() {
    for (name, bits) in [("rgb-png.ico", 8), ("gray-png.ico", 16)] {
        let expected = reference(&format!("reference/{name}.png"));
        let decoded = assert_like(name, &expected, 0.0);
        assert_eq!(decoded.format, FormatId::Ico);
        assert_eq!((decoded.bit_depth, decoded.pages), (bits, 1));
        assert!(!decoded.picture.is_transparent() && !decoded.animated);
    }
}

#[test]
fn an_icon_whose_entry_has_another_size_is_shown() {
    let mut bytes = std::fs::read(fixture("image/several-sizes.ico")).unwrap();
    let before = decode(&bytes, "ico").unwrap();
    let count = usize::from(bytes[4]);
    let largest = (0..count)
        .map(|index| 6 + index * 16)
        .max_by_key(|entry| u32::from(bytes[*entry]) * u32::from(bytes[*entry + 1]))
        .unwrap();
    let start = u32::from_le_bytes(*bytes[largest + 12..].first_chunk().unwrap()) as usize;
    assert_eq!(bytes[start], 40, "its largest picture is not a bitmap");
    bytes[largest] += 7;
    let after = decode(&bytes, "ico").unwrap();
    assert_eq!(after.picture.size(), before.picture.size());
}

/// A TIFF of 2 x 1 pixels with red, green, blue and a channel that is not transparency.
fn tiff_with_another_channel(predictor: u16, pixels: [u8; 8]) -> Vec<u8> {
    let entries: [(u16, u16, u32, u32); 12] = [
        (256, 3, 1, 2),
        (257, 3, 1, 1),
        // The bits of each channel do not fit in the entry.
        (258, 3, 4, 158),
        (259, 3, 1, 1),
        (262, 3, 1, 2),
        (273, 4, 1, 166),
        (277, 3, 1, 4),
        (278, 3, 1, 1),
        (279, 4, 1, 8),
        (284, 3, 1, 1),
        (317, 3, 1, predictor.into()),
        (338, 3, 1, 0),
    ];
    let mut bytes = b"II\x2A\0\x08\0\0\0\x0C\0".to_vec();
    for (tag, kind, count, value) in entries {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(kind.to_le_bytes());
        bytes.extend(count.to_le_bytes());
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend([0; 4]);
    bytes.extend([8, 0, 8, 0, 8, 0, 8, 0]);
    bytes.extend(pixels);
    bytes
}

#[test]
fn a_tiff_that_the_decoder_reads_wrongly_is_unsupported() {
    let plain = tiff_with_another_channel(1, [10, 20, 30, 99, 40, 50, 60, 99]);
    let decoded = decode(&plain, "tif").unwrap();
    let mut pixels = [0; 8];
    decoded
        .picture
        .render([0, 0, 2, 1], [2, 1], &mut pixels)
        .unwrap();
    assert_eq!(pixels, [30, 20, 10, 255, 60, 50, 40, 255]);
    // The same picture, whose second pixel is the difference with the first.
    let differences = tiff_with_another_channel(2, [10, 20, 30, 99, 30, 30, 30, 0]);
    let error = decode(&differences, "tif").err().unwrap();
    assert_eq!(error.kind, ErrorKind::Unsupported);
}

#[test]
fn pages_and_frames_are_counted() {
    let decoded = assert_like("pages.tif", &reference("image/sample.png"), 0.0);
    assert_eq!((decoded.pages, decoded.animated), (3, false));
    let (decoded, picture) = seen("animated.gif");
    assert!(decoded.animated);
    // The first frame, whose dot is on the left.
    assert!(picture.get_pixel(20, 50).0[0] > 200 && picture.get_pixel(140, 50).0[0] < 60);
}

#[test]
fn transparency_and_names_are_as_in_the_file() {
    let decoded = assert_like("transparent.png", &reference("image/transparent.png"), 0.0);
    assert!(decoded.picture.is_transparent());
    let decoded = assert_like("png-named.jpg", &reference("image/sample.png"), 0.0);
    assert_eq!(decoded.format, FormatId::Png);
}

#[test]
fn what_cannot_be_shown_says_why() {
    for (name, kind) in [
        ("truncated.jpg", ErrorKind::Damaged),
        ("empty.jpg", ErrorKind::Damaged),
        ("not-an-image.jpg", ErrorKind::Unsupported),
        ("too-large.png", ErrorKind::TooLarge),
    ] {
        let error = open(name).err().map(|error| error.kind);
        assert_eq!(error, Some(kind), "{name}");
    }
}

#[test]
fn a_cut_file_of_any_format_is_damaged() {
    for name in [
        "sample.png",
        "sample.bmp",
        "sample.webp",
        "sample.tif",
        "sample.gif",
        "sample.ico",
        "lossy.webp",
        "progressive.jpg",
        "cmyk.jpg",
    ] {
        let bytes = std::fs::read(fixture(&format!("image/{name}"))).unwrap();
        let error = decode(&bytes[..bytes.len() / 2], "").err();
        assert_eq!(
            error.map(|error| error.kind),
            Some(ErrorKind::Damaged),
            "{name}"
        );
    }
}

/// BR-02: a new file in its place would not have it.
#[test]
fn what_a_tiff_has_besides_its_picture_is_known() {
    use ::tiff::encoder::{TiffEncoder, colortype::RGB8};
    use ::tiff::tags::{ExtraSamples, Tag};
    use leview_core::ipc::Unseen;

    #[derive(Default)]
    struct More<'a> {
        layers: Option<&'a [u8]>,
        /// What each of the other pictures says that it is.
        others: Vec<Option<u32>>,
        channel: Option<ExtraSamples>,
    }
    let unseen = |more: More| {
        let mut file = std::io::Cursor::new(Vec::new());
        let mut encoder = TiffEncoder::new(&mut file).unwrap();
        let mut places = Vec::new();
        for kind in more.others {
            let mut other = encoder.extra_directory().unwrap();
            other.write_tag(Tag::ImageWidth, 1_u32).unwrap();
            if let Some(kind) = kind {
                other.write_tag(Tag::NewSubfileType, kind).unwrap();
            }
            places.push(other.finish_with_offsets().unwrap().offset);
        }
        let mut image = encoder.new_image::<RGB8>(2, 2).unwrap();
        if let Some(layers) = more.layers {
            let tag = Tag::Unknown(37_724);
            image.encoder().write_tag(tag, layers).unwrap();
        }
        if !places.is_empty() {
            let tag = Tag::Unknown(330);
            image.encoder().write_tag(tag, &places[..]).unwrap();
        }
        let mut channels = 3;
        if let Some(kind) = more.channel {
            image.extra_samples(&[kind]).unwrap();
            channels = 4;
        }
        image.write_data(&vec![200; 4 * channels]).unwrap();
        decode(&file.into_inner(), "").unwrap().unseen
    };
    let none: [Unseen; 0] = [];
    assert_eq!(unseen(More::default()), none);
    let name = b"Adobe Photoshop Document Data Block\0";
    let layers = [&name[..], b"8BIMLayr"].concat();
    for (more, expected) in [
        (
            More {
                layers: Some(name),
                ..More::default()
            },
            None,
        ),
        (
            More {
                layers: Some(&layers),
                ..More::default()
            },
            Some(Unseen::Layers),
        ),
        // Two smaller copies.
        (
            More {
                others: vec![Some(1), Some(1)],
                ..More::default()
            },
            None,
        ),
        (
            More {
                others: vec![Some(1), None],
                ..More::default()
            },
            Some(Unseen::Pictures),
        ),
        (
            More {
                others: vec![Some(0)],
                ..More::default()
            },
            Some(Unseen::Pictures),
        ),
        (
            More {
                channel: Some(ExtraSamples::Unspecified),
                ..More::default()
            },
            Some(Unseen::Channels),
        ),
        (
            More {
                channel: Some(ExtraSamples::UnassociatedAlpha),
                ..More::default()
            },
            None,
        ),
    ] {
        assert_eq!(unseen(more), expected.into_iter().collect::<Vec<_>>());
    }
}
