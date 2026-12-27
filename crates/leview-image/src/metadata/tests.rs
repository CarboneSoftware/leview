use std::io::{Cursor, Seek, SeekFrom, Write};
use std::path::PathBuf;

use leview_core::facts::{Capture, DateTime, Details};

use super::*;

fn sample(name: &str) -> PhotoFacts {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .join(name);
    let mut file = File::open(path).expect("run `cargo xtask fixtures`");
    // As the UI process leaves it.
    file.seek(SeekFrom::Start(100)).unwrap();
    read(file).unwrap()
}

/// Reads bytes as if they were a file.
fn facts(bytes: &[u8]) -> PhotoFacts {
    let number = std::thread::current().id();
    let path =
        std::env::temp_dir().join(format!("leview-metadata-{}-{number:?}", std::process::id()));
    let mut file = File::options()
        .create(true)
        .truncate(true)
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    file.write_all(bytes).unwrap();
    let facts = read(file).unwrap();
    std::fs::remove_file(path).unwrap();
    facts
}

fn list(details: &Details) -> Vec<(&str, &str)> {
    let list = details.list().iter();
    list.map(|detail| (&detail.name[..], &detail.value[..]))
        .collect()
}

#[test]
fn a_photo_says_how_and_where_it_was_taken() {
    let facts = sample("info/photo.jpg");
    assert_eq!(
        facts.fields.capture,
        Capture {
            taken: DateTime::new([2026, 7, 11, 6, 12, 0]),
            camera: Some("Aurora X100".to_owned()),
            lens: Some("Aurora 35mm F2".to_owned()),
            aperture: Some(5.6),
            exposure: Some(1.0 / 60.0),
            iso: Some(400),
            focal_length: Some(35.0),
        }
    );
    let place = facts.fields.location.unwrap();
    assert!((place.latitude() + 40.6512).abs() < 1e-6);
    assert!((place.longitude() + 71.4087).abs() < 1e-6);
    let all = list(&facts.all);
    for value in [
        ("Artist", "Ana Ñandú"),
        ("Comment", "Sample of Leview"),
        ("Exposure bias value", "-0.3333 EV"),
        ("GPS altitude", "782 meters above sea level"),
        ("IPTC keywords", "patagonia, bosque"),
        ("User comment", "Una nota"),
        ("Windows title", "Orilla del lago"),
        ("XMP rating", "4"),
        ("XMP subject", "lago, otoño"),
        ("XMP title", "Orilla"),
    ] {
        assert!(all.contains(&value), "{value:?} in {all:#?}");
    }
    // Those with a place of their own, and what only the camera understands.
    for name in ["Model", "GPS altitude ref", "GPS latitude", "Maker note"] {
        assert!(all.iter().all(|(of, _)| *of != name), "{name}");
    }
}

#[test]
fn an_impossible_position_is_nowhere() {
    let facts = sample("info/impossible-position.jpg");
    assert_eq!(facts.fields.location, None);
    assert!(facts.fields.capture.camera.is_some());
    let all = list(&facts.all);
    assert!(
        all.iter().all(|(_, value)| !value.contains("200")),
        "{all:?}"
    );
}

#[test]
fn long_texts_are_cut_and_in_one_line() {
    let facts = sample("info/long-texts.jpg");
    let all = list(&facts.all);
    assert!(all.contains(&("Image description", "First line Second line")));
    let (_, artist) = all.iter().find(|(name, _)| *name == "Artist").unwrap();
    assert!(artist.starts_with("Ana Ñandú larguísimo"), "{artist:.40}");
    assert_eq!(artist.chars().count(), 4096);
}

#[test]
fn each_format_has_its_own_places() {
    let texts = sample("info/texts.png");
    assert_eq!(
        list(&texts.all),
        [
            ("Author", "Ana Ñandú"),
            ("Description", "Una carta de colores")
        ]
    );
    let pages = sample("info/pages.tif");
    let all = list(&pages.all);
    assert!(all.contains(&("Image description", "Page 1 of the notebook")));
    assert!(all.iter().all(|(name, _)| !name.contains("Strip offsets")));

    let xmp = br#"<x xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><r:RDF><r:Description
        xmlns:e="http://ns.adobe.com/exif/1.0/" e:GPSLatitude="40,39.072S" e:GPSLongitude="71,24,31.32W"
        e:SceneType="1"/></r:RDF></x>"#;
    let exif = tiff(&[(0x013B, 2, 4, u32::from_be_bytes(*b"Ana\0"))]);
    let riff = |kind: &[u8; 4], bytes: &[u8]| {
        let mut part = kind.to_vec();
        part.extend((bytes.len() as u32).to_le_bytes());
        part.extend(bytes);
        part.resize(part.len() + bytes.len() % 2, 0);
        part
    };
    let webp = [
        riff(b"RIFF", b"WEBP"),
        riff(b"VP8L", &[0; 7]),
        riff(b"EXIF", &exif),
        riff(b"XMP ", xmp),
    ]
    .concat();
    let facts = self::facts(&webp);
    assert_eq!(
        list(&facts.all),
        [("Artist", "Ana"), ("XMP scene type", "1")]
    );
    let place = facts.fields.location.unwrap();
    assert!((place.latitude() + 40.6512).abs() < 1e-6);
    assert!((place.longitude() + 71.4087).abs() < 1e-6);

    let mut gif = b"GIF89a\x01\0\x01\0\0\0\0".to_vec();
    gif.extend(b"\x21\xFE\x03uno\x04 dos\0");
    gif.extend(b"\x21\xFF\x0BXMP DataXMP");
    gif.extend(xmp);
    gif.push(1);
    gif.extend((0..=255).rev());
    gif.extend(b"\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0;");
    let facts = self::facts(&gif);
    assert!(facts.fields.location.is_some());
    assert_eq!(
        list(&facts.all),
        [("Comment", "uno dos"), ("XMP scene type", "1")]
    );
}

/// A TIFF of only values with their number, kind, count and content or place.
fn tiff(values: &[(u16, u16, u32, u32)]) -> Vec<u8> {
    let mut all = b"MM\0\x2A\0\0\0\x08".to_vec();
    all.extend((values.len() as u16).to_be_bytes());
    for (tag, kind, count, place) in values {
        all.extend(tag.to_be_bytes());
        all.extend(kind.to_be_bytes());
        all.extend(count.to_be_bytes());
        all.extend(place.to_be_bytes());
    }
    all.extend([0; 4]);
    all
}

#[test]
fn a_file_that_asks_for_too_much_gets_little() {
    // Every value is the same long text, which would be gigabytes.
    let mut same: Vec<_> = (0..60_000).map(|_| (0x013B, 2, 60_000, 8)).collect();
    // The EXIF of this one is itself.
    same.insert(0, (0x8769, 4, 1, 8));
    let mut bytes = tiff(&same);
    bytes.resize(bytes.len() + 100_000, b'a');
    let facts = facts(&bytes);
    assert!(facts.all.list().len() <= VALUES);
    let length: usize = list(&facts.all).iter().map(|(_, value)| value.len()).sum();
    assert!(length < 1 << 20);

    // Longer than the file, and without an end.
    for values in [
        &[(0x013B, 2, u32::MAX, 8)][..],
        &[(0x013B, 12, u32::MAX, 8)],
        &[(0x013B, 2, 100, 0xFFFF_FFF0)],
        &[(0x8769, 4, 1, 0xFFFF_FFFF)],
    ] {
        assert!(self::facts(&tiff(values)).all.list().is_empty());
    }
}

#[test]
fn a_file_that_is_cut_or_spoiled_never_fails() {
    for name in ["info/photo.jpg", "info/texts.png", "info/pages.tif"] {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/fixtures")
            .join(name);
        let mut bytes = std::fs::read(path).unwrap();
        // Before its pixels, which nobody reads here.
        bytes.truncate(6_000);
        for length in (0..bytes.len()).step_by(7) {
            containers_of(&bytes[..length]);
        }
        let mut number = 1_u32;
        for _ in 0..3_000 {
            number = number.wrapping_mul(0x915F_77F5).wrapping_add(1);
            let mut spoiled = bytes.clone();
            for at in [number >> 7, number >> 13, number >> 19] {
                let at = at as usize % spoiled.len();
                spoiled[at] = (number >> 5) as u8;
            }
            containers_of(&spoiled);
        }
    }
}

#[test]
fn the_texts_of_a_png_have_a_limit_each_one_and_all_together() {
    let texts = |count: usize, length: usize| {
        let mut png = b"\x89PNG\r\n\x1A\n".to_vec();
        for number in 0..count {
            // Not compressed, and without a language.
            let mut block = format!("Text {number}\0\0\0\0\0").into_bytes();
            block.resize(block.len() + length, b'a');
            png.extend((block.len() as u32).to_be_bytes());
            png.extend(b"iTXt");
            png.extend(block);
            png.extend([0; 4]);
        }
        let (found, _) = containers::read(&mut Cursor::new(png)).unwrap();
        found.texts
    };
    let long = texts(1, 500_000);
    assert_eq!(long[0].1.len(), 64 << 10);

    let many = texts(100, 500_000);
    let bytes: usize = many
        .iter()
        .map(|(name, text)| name.len() + text.len())
        .sum();
    assert_eq!(many.len(), 15);
    assert!(bytes <= TEXTS_BYTES);
    // The short ones are all there.
    assert_eq!(texts(100, 10).len(), 100);
    assert_eq!(texts(VALUES + 1, 1).len(), VALUES);
}

/// All the readers, without a file on the disk.
fn containers_of(bytes: &[u8]) {
    let (found, tags) = containers::read(&mut Cursor::new(bytes)).unwrap();
    let (_, mut all) = tags.map(exif::sorted_out).unwrap_or_default();
    xmp::list(&found.xmp.unwrap_or_default(), &mut all);
    iptc::list(&found.iptc.unwrap_or_default(), &mut all);
}

#[test]
fn a_packet_of_values_inside_of_others_ends() {
    let start = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><r:Description>"#;
    let end = "</r:Description></r:RDF>";
    let deep = format!(
        "{start}{}x{}{end}",
        "<a>".repeat(20_000),
        "</a>".repeat(20_000)
    );
    xmp::list(deep.as_bytes(), &mut Details::default());
    // Each one is ten of the one before.
    let bomb = r#"<!DOCTYPE x [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;">]><x>&b;</x>"#;
    let mut all = Details::default();
    assert_eq!(xmp::list(bomb.as_bytes(), &mut all), None);
    assert!(all.list().is_empty());
}

#[test]
fn names_are_written_in_words() {
    for (name, words) in [
        ("WhiteBalance", "White balance"),
        ("GPSAltitude", "GPS altitude"),
        ("FNumber", "F number"),
        ("XResolution", "X resolution"),
        ("OECF", "OECF"),
        ("DocumentID", "Document ID"),
        ("FocalLengthIn35mmFilm", "Focal length in 35mm film"),
        ("rating", "Rating"),
        ("", ""),
    ] {
        assert_eq!(as_title(name), words);
    }
}
