//! The formats after those that every viewer has: HEIC, AVIF, SVG and the ones without a promise (decision 0015).

use std::io::ErrorKind as IoErrorKind;
use std::net::TcpListener;

use image::{DynamicImage, RgbaImage, imageops};
use leview_core::picture::{Size, byte_length};

use super::tests::{assert_like, fixture, open, reference, seen};
use super::*;

/// A part of a picture with another size, as red, green, blue and alpha.
fn part(decoded: &Decoded, region: [u32; 4], out: Size) -> RgbaImage {
    let mut pixels = vec![0; byte_length(out)];
    decoded.picture.render(region, out, &mut pixels).unwrap();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    RgbaImage::from_raw(out[0], out[1], pixels).unwrap()
}

#[test]
fn every_new_format_shows_the_same_picture() {
    let card = reference("image/sample.png");
    for (name, format, bits, tolerance) in [
        ("sample.heic", FormatId::Heic, 8, 1.5),
        ("deep.heic", FormatId::Heic, 10, 1.5),
        ("tiles.heic", FormatId::Heic, 8, 1.5),
        ("sample.avif", FormatId::Avif, 8, 1.5),
        ("deep.avif", FormatId::Avif, 10, 1.5),
        ("tiles.avif", FormatId::Avif, 8, 1.5),
        ("sample.jxl", FormatId::Jxl, 8, 0.0),
        ("sample.jp2", FormatId::Jpeg2000, 8, 1.5),
        ("sample.j2k", FormatId::Jpeg2000, 8, 1.5),
        ("deep.jp2", FormatId::Jpeg2000, 16, 1.5),
        ("half-colour.jp2", FormatId::Jpeg2000, 8, 1.5),
        ("sample.tga", FormatId::Tga, 8, 0.0),
        ("run-length.tga", FormatId::Tga, 8, 0.0),
        ("forgotten-alpha.tga", FormatId::Tga, 8, 0.0),
        ("sample.dds", FormatId::Dds, 8, 3.0),
        ("smooth.dds", FormatId::Dds, 8, 1.5),
        ("plain.dds", FormatId::Dds, 8, 0.0),
        ("light.dds", FormatId::Dds, 16, 1.0),
        ("sample.exr", FormatId::Exr, 32, 1.0),
        ("sample.hdr", FormatId::Hdr, 32, 1.5),
        ("sample.qoi", FormatId::Qoi, 8, 0.0),
        ("sample.ppm", FormatId::Pnm, 8, 0.0),
        ("deep.ppm", FormatId::Pnm, 16, 0.5),
        ("small.dng", FormatId::Raw, 8, 1.5),
    ] {
        let decoded = assert_like(name, &card, tolerance);
        assert_eq!(
            (decoded.format, decoded.bit_depth),
            (format, bits),
            "{name}"
        );
        assert!(!decoded.picture.is_transparent() && !decoded.animated);
        assert_eq!(decoded.pages, 1, "{name}");
    }
    let gray = DynamicImage::from(DynamicImage::from(card).to_luma8()).to_rgba8();
    // Each program gives its own weight to each colour.
    assert_like("sample.pgm", &gray, 4.0);
    // Black and white in small dots.
    let (_, dots) = seen("sample.pbm");
    assert!(dots.pixels().all(|pixel| [0, 255].contains(&pixel.0[0])));
}

#[test]
fn what_is_behind_can_be_seen_through_the_new_formats() {
    let expected = reference("image/transparent.png");
    for (name, tolerance) in [
        ("transparent.heic", 1.5),
        ("transparent.avif", 1.5),
        ("transparent.jxl", 0.0),
        ("transparent.jp2", 1.5),
        ("transparent.tga", 0.0),
        ("transparent.dds", 1.5),
        ("transparent.qoi", 0.0),
        ("transparent.pam", 0.0),
    ] {
        let decoded = assert_like(name, &expected, tolerance);
        assert!(decoded.picture.is_transparent(), "{name}");
    }
}

/// The same picture, once with its colours multiplied by the alpha.
#[test]
fn a_jpeg_xl_can_have_its_colours_multiplied_by_the_alpha() {
    let (_, straight) = seen("straight-alpha.jxl");
    let decoded = assert_like("product-alpha.jxl", &straight, 0.5);
    assert!(decoded.picture.is_transparent());
}

#[test]
fn a_jpeg_xl_with_the_colours_of_a_printer_is_shown() {
    let (_, picture) = seen("ink.jxl");
    assert_eq!(picture.dimensions(), (512, 512));
    // Words in black, blue, red and brown over white.
    assert_eq!(picture.get_pixel(4, 4).0, [255; 4]);
    let has = |is_it: fn([u8; 4]) -> bool| {
        let found = picture.pixels().filter(|pixel| is_it(pixel.0)).count();
        found > 1_000
    };
    assert!(has(|[red, green, blue, _]| red.max(green).max(blue) < 80));
    assert!(has(|[red, green, blue, _]| red < 60
        && green > 150
        && blue > 150));
    assert!(has(|[red, green, blue, _]| red > 200
        && green < 80
        && blue < 120));
}

#[test]
fn the_new_formats_are_upright_and_their_profiles_followed() {
    let card = reference("image/sample.png");
    for extension in ["heic", "avif"] {
        assert_like(&format!("rotated.{extension}"), &card, 1.5);
        assert_like(&format!("profile-adobe-rgb.{extension}"), &card, 2.0);
    }
    let (_, upright) = seen("upright.jxl");
    assert_like("rotated.jxl", &imageops::rotate90(&upright), 0.5);
}

#[test]
fn files_of_phones_and_other_programs_open() {
    for (name, format, size) in [
        ("phone.heic", FormatId::Heic, (1280, 854)),
        ("photo.avif", FormatId::Avif, (800, 533)),
        ("dice.jxl", FormatId::Jxl, (800, 600)),
    ] {
        let (decoded, picture) = seen(name);
        assert_eq!((decoded.format, picture.dimensions()), (format, size));
        let first = picture.get_pixel(0, 0);
        assert!(picture.pixels().any(|pixel| pixel != first), "{name}");
    }
}

/// Of each maker, the largest photo that the camera left inside.
#[test]
fn the_photo_inside_the_file_of_each_camera_is_shown() {
    for (name, size) in [
        ("adobe.dng", [3960, 2640]),
        ("canon.cr2", [1936, 1288]),
        ("canon.cr3", [3408, 2272]),
        ("nikon.nef", [3008, 2000]),
        ("sony.arw", [1616, 1080]),
        ("fujifilm.raf", [1280, 960]),
        ("olympus.orf", [1600, 1200]),
        ("panasonic.rw2", [1920, 1920]),
    ] {
        let decoded = open(name).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(decoded.format, FormatId::Raw, "{name}");
        assert_eq!(decoded.picture.size(), size, "{name}");
    }
}

#[test]
fn a_drawing_is_sharp_at_any_size() {
    let decoded = open("sample.svg").unwrap();
    assert_eq!(decoded.format, FormatId::Svg);
    assert_eq!(decoded.picture.size(), [640, 400]);
    assert!(decoded.picture.is_transparent());
    // The edge of the first square is at 160. Drawn 32 times larger there is nothing between it and the rest.
    let near = part(&decoded, [150, 0, 20, 10], [640, 320]);
    for (x, _, pixel) in near.enumerate_pixels() {
        let expected = if x < 320 { [220, 40, 40, 255] } else { [0; 4] };
        assert_eq!(pixel.0, expected, "column {x}");
    }
    // Half of what is behind the disc is seen.
    let middle = part(&decoded, [310, 190, 20, 20], [20, 20]);
    let [red, _, _, alpha] = middle.get_pixel(10, 10).0;
    assert!(red.abs_diff(245) <= 2 && alpha.abs_diff(128) <= 1);
}

#[test]
fn the_text_of_a_drawing_is_seen() {
    let (_, picture) = seen("text.svg");
    let dark = picture.pixels().filter(|pixel| pixel.0[0] < 64).count();
    assert!((500..10_000).contains(&dark), "{dark}");
}

/// P09/AC-3.
#[test]
fn a_drawing_brings_nothing_from_outside() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    port.set_nonblocking(true).unwrap();
    let address = port.local_addr().unwrap();
    let file = fixture("image/sample.png").canonicalize().unwrap();
    let path = file.to_str().unwrap().trim_start_matches(r"\\?\");
    let inside = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let draw = |address: &str| {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">
            <rect width="64" height="64" fill="#28aa46"/>
            <image width="64" height="64" preserveAspectRatio="none" href="{address}"/>
            <script>document.documentElement.remove()</script></svg>"##
        );
        let decoded = decode(svg.as_bytes(), "svg").unwrap();
        let picture = part(&decoded, [0, 0, 64, 64], [64, 64]);
        picture.pixels().all(|pixel| pixel.0 == [40, 170, 70, 255])
    };
    for outside in [
        format!("http://{address}/picture.png"),
        format!("//{address}/picture.png"),
        path.to_owned(),
        format!("file:///{}", path.replace('\\', "/")),
    ] {
        assert!(draw(&outside), "{outside}");
    }
    // One that is in the drawing itself is shown.
    assert!(!draw(inside));
    let nobody = port.accept().map_err(|error| error.kind()).err();
    assert_eq!(nobody, Some(IoErrorKind::WouldBlock));
    assert_like(
        "outside.svg",
        &RgbaImage::from_pixel(320, 200, [40, 170, 70, 255].into()),
        0.0,
    );
}

#[test]
fn an_enormous_or_an_old_drawing_opens() {
    let enormous = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4e9" height="2e9"/>"#;
    let size = decode(enormous, "svg").unwrap().picture.size();
    assert!(check_image_size(size[0], size[1]).is_ok(), "{size:?}");
    assert_eq!(size[0], size[1] * 2);
    // With one byte for each letter.
    let old = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\"><title>Se\xF1al</title></svg>";
    assert_eq!(decode(old, "svg").unwrap().picture.size(), [8, 8]);
}

#[test]
fn a_cut_file_of_a_new_format_is_damaged() {
    for name in [
        "sample.heic",
        "sample.avif",
        "sample.svg",
        "sample.jxl",
        "sample.jp2",
        "sample.j2k",
        "sample.tga",
        "sample.dds",
        "sample.exr",
        "sample.hdr",
        "sample.qoi",
        "sample.ppm",
        "small.dng",
    ] {
        let bytes = std::fs::read(fixture(&format!("image/{name}"))).unwrap();
        let extension = name.rsplit('.').next().unwrap();
        let error = decode(&bytes[..bytes.len() / 2], extension).err();
        assert_eq!(
            error.map(|error| error.kind),
            Some(ErrorKind::Damaged),
            "{name}"
        );
    }
}

/// The size is refused before there is memory for it.
#[test]
fn a_new_format_that_says_it_is_enormous_is_too_large() {
    let altered = |name: &str, change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = std::fs::read(fixture(&format!("image/{name}"))).unwrap();
        change(&mut bytes);
        let error = decode(&bytes, name.rsplit('.').next().unwrap()).err();
        assert_eq!(
            error.map(|error| error.kind),
            Some(ErrorKind::TooLarge),
            "{name}"
        );
    };
    let after = |bytes: &[u8], mark: &[u8]| {
        bytes
            .windows(mark.len())
            .position(|part| part == mark)
            .unwrap()
            + mark.len()
    };
    let most = u32::MAX / 65_537 - 1;
    for name in ["sample.heic", "sample.avif"] {
        altered(name, &|bytes| {
            let size = after(bytes, b"ispe") + 4;
            bytes[size..size + 4].copy_from_slice(&most.to_be_bytes());
            bytes[size + 4..size + 8].copy_from_slice(&most.to_be_bytes());
        });
    }
    for name in ["sample.jp2", "sample.j2k"] {
        altered(name, &|bytes| {
            let size = after(bytes, b"\xFF\x4F\xFF\x51") + 4;
            bytes[size..size + 4].copy_from_slice(&most.to_be_bytes());
            bytes[size + 4..size + 8].copy_from_slice(&most.to_be_bytes());
        });
    }
    // Of a size that is accepted, but that needs too much memory to read.
    altered("large.jxl", &|_| {});
    for name in ["sample.jp2", "sample.j2k"] {
        altered(name, &|bytes| {
            let size = after(bytes, b"\xFF\x4F\xFF\x51") + 4;
            bytes[size..size + 4].copy_from_slice(&14_000_u32.to_be_bytes());
            bytes[size + 4..size + 8].copy_from_slice(&10_000_u32.to_be_bytes());
        });
    }
    altered("sample.tga", &|bytes| bytes[12..16].fill(0xFF));
    altered("plain.dds", &|bytes| {
        bytes[12..16].copy_from_slice(&most.to_le_bytes());
        bytes[16..20].copy_from_slice(&most.to_le_bytes());
    });
    altered("sample.qoi", &|bytes| {
        // With more, its decoder says that it is damaged.
        bytes[4..8].copy_from_slice(&17_000_u32.to_be_bytes());
        bytes[8..12].copy_from_slice(&17_000_u32.to_be_bytes());
    });
    altered("sample.ppm", &|bytes| {
        *bytes = b"P6 65000 65000 255\n".to_vec()
    });
    altered("sample.hdr", &|bytes| {
        *bytes = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 65000 +X 65000\n".to_vec();
    });
}
