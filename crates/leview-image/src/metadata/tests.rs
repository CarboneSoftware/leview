use std::io::{Cursor, Seek, SeekFrom, Write};
use std::path::PathBuf;

use leview_core::facts::{Capture, DateTime, Details};
use leview_core::formats::FormatId;
use leview_core::ipc::ExportMetadata;
use leview_core::picture::Size;

use super::entries::{Entry, Order, Part};
use super::saved::Original;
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
    let (found, entries) = containers::read(&mut Cursor::new(bytes)).unwrap();
    let tags = entries.map(Tags::from);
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

/// The values of a block, by another reader.
fn values(block: &[u8]) -> Vec<(::exif::Tag, String)> {
    let read = ::exif::Reader::new().read_raw(block.to_vec()).unwrap();
    let list = read.fields().map(|field| {
        assert_eq!(field.ifd_num, ::exif::In::PRIMARY, "a second picture");
        (field.tag, field.display_value().to_string())
    });
    list.collect()
}

fn value_of(block: &[u8], tag: ::exif::Tag) -> Option<String> {
    let mut values = values(block).into_iter();
    values.find(|(of, _)| *of == tag).map(|(_, value)| value)
}

fn file(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .join(name);
    std::fs::read(path).expect("run `cargo xtask fixtures`")
}

fn saved_from(bytes: &[u8], format: FormatId, size: Size) -> ExportMetadata {
    Original::read(bytes, format).for_size(size, false)
}

/// P11/AC-1.
#[test]
fn a_saved_photo_keeps_how_and_where_it_was_taken() {
    let photo = file("info/photo.jpg");
    let saved = saved_from(&photo, FormatId::Jpeg, [320, 200]);
    assert!(!saved.is_partial);
    for (tag, value) in [
        (
            ::exif::Tag::Orientation,
            "row 0 at top and column 0 at left",
        ),
        (::exif::Tag::PixelXDimension, "320"),
        (::exif::Tag::PixelYDimension, "200"),
        (::exif::Tag::ColorSpace, "sRGB"),
        (::exif::Tag::Model, "\"Aurora X100\""),
        (::exif::Tag::DateTimeOriginal, "2026-07-11 06:12:00"),
        (::exif::Tag::GPSLatitudeRef, "S"),
        (::exif::Tag::FNumber, "5.6"),
    ] {
        assert_eq!(value_of(&saved.exif, tag).as_deref(), Some(value), "{tag}");
    }
    let before = sample("info/photo.jpg");
    let (entries, mut all) = (
        entries::read(&mut Cursor::new(&saved.exif)).map(Tags::from),
        Details::default(),
    );
    let (fields, _) = exif::sorted_out(entries.unwrap());
    assert_eq!(fields, before.fields);
    xmp::list(&saved.xmp, &mut all);
    iptc::list(&saved.iptc, &mut all);
    let all = list(&all);
    for value in [
        ("XMP rating", "4"),
        ("XMP title", "Orilla"),
        ("IPTC keywords", "patagonia, bosque"),
    ] {
        assert!(all.contains(&value), "{value:?} in {all:?}");
    }
    assert_eq!(
        saved.texts,
        [("Comment".to_owned(), "Sample of Leview".to_owned())]
    );
}

#[test]
fn the_small_copy_of_a_camera_stays_out() {
    let photo = file("info/preview.jpg");
    let before = ::exif::Reader::new()
        .read_from_container(&mut Cursor::new(&photo))
        .unwrap();
    let is_small = |field: &::exif::Field| field.ifd_num == ::exif::In::THUMBNAIL;
    assert!(before.fields().any(is_small));
    let saved = saved_from(&photo, FormatId::Jpeg, [320, 200]).exif;
    assert_eq!(
        value_of(&saved, ::exif::Tag::Model).unwrap(),
        "\"Aurora X100\""
    );
    assert!(!saved.windows(3).any(|bytes| bytes == b"\xFF\xD8\xFF"));
}

/// A JPEG of this many bytes, with another one inside its first part.
fn small_picture(length: usize) -> Vec<u8> {
    let inside = b"\xFF\xD8\xFF\xDB\0\x04ab\xFF\xDA\0\x02cd\xFF\xD9";
    let mut picture = b"\xFF\xD8\xFF\xE1".to_vec();
    picture.extend((inside.len() as u16 + 2).to_be_bytes());
    picture.extend(inside);
    picture.extend(b"\xFF\xDA\0\x02");
    picture.resize(length - 2, b'p');
    picture.extend(b"\xFF\xD9");
    picture
}

/// BR-04: they could show what the user has cut.
#[test]
fn no_small_copy_of_the_picture_goes_with_it() {
    for order in [Order::Little, Order::Big] {
        let entry = |part, number, kind, bytes| Entry {
            part,
            number,
            kind,
            bytes,
            place: None,
        };
        // The notes of the camera have one between two texts, and what comes at the end is where they say.
        let notes = [&b"Notes "[..], &small_picture(300), b" end"].concat();
        let list = vec![
            entry(Part::Image, 0x0110, 2, b"X100\0".to_vec()),
            entry(Part::Image, 0x0112, 3, order.short(6).to_vec()),
            entry(Part::Capture, 0x927C, 7, notes.clone()),
            entry(Part::Interop, 0x0001, 2, b"R03\0".to_vec()),
        ];
        let (_, mut content) = saved::lay_out(order, list, 8, None);
        // After its values, a second picture with a JPEG.
        let next = 8 + content.len();
        let count = order.number(&content[..2]) as usize;
        content[2 + count * 12..][..4].copy_from_slice(&order.long(next as u32));
        let small = small_picture(500);
        content.extend(order.short(2));
        for (number, value) in [(0x0201_u16, next + 30), (0x0202, small.len())] {
            content.extend(order.short(number));
            content.extend(order.short(4));
            content.extend(order.long(1));
            content.extend(order.long(value as u32));
        }
        content.extend([0; 4]);
        content.extend(&small);
        let mut block = match order {
            Order::Little => b"II\x2A\0\x08\0\0\0".to_vec(),
            Order::Big => b"MM\0\x2A\0\0\0\x08".to_vec(),
        };
        block.extend(content);
        let thumbnail = ::exif::Reader::new().read_raw(block.clone()).unwrap();
        assert!(
            thumbnail
                .fields()
                .any(|field| field.ifd_num == ::exif::In::THUMBNAIL)
        );

        let mut jpeg = b"\xFF\xD8\xFF\xE1".to_vec();
        jpeg.extend((block.len() as u16 + 8).to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(&block);
        jpeg.extend(b"\xFF\xD9");
        let saved = saved_from(&jpeg, FormatId::Jpeg, [10, 20]).exif;
        let has = |part: &[u8]| saved.windows(part.len()).any(|bytes| bytes == part);
        assert!(!has(b"\xFF\xD8\xFF") && !has(b"pppp"));
        assert!(has(b"Notes ") && has(b" end"));
        // Where they were.
        let place = |bytes: &[u8]| bytes.windows(6).position(|bytes| bytes == b"Notes ");
        assert_eq!(place(&saved), place(&block));
        assert_eq!(
            value_of(&saved, ::exif::Tag::Orientation).unwrap(),
            "row 0 at top and column 0 at left"
        );
        // Those rules of colour are not those of the new file.
        assert_eq!(value_of(&saved, ::exif::Tag::InteroperabilityIndex), None);
    }

    let records = b"\x1C\x01\x5A\0\x03\x1B%G\x1C\x02\x5A\0\x01V\x1C\x02\xCA\0\x03abc\x1C\x07\x0A\0\x01x\x1C\x02\x69\0\x01T";
    let original = with_blocks(None, Some(records));
    assert!(!original.for_size([1, 1], false).is_partial);
    assert_eq!(
        original.for_size([1, 1], false).iptc,
        b"\x1C\x01\x5A\0\x03\x1B%G\x1C\x02\x5A\0\x01V\x1C\x02\x69\0\x01T"
    );
}

/// A JPEG with these blocks and nothing else.
fn with_blocks(xmp: Option<&str>, iptc: Option<&[u8]>) -> Original {
    let mut jpeg = b"\xFF\xD8".to_vec();
    let mut add = |kind: u8, content: Vec<u8>| {
        jpeg.extend([0xFF, kind]);
        jpeg.extend((content.len() as u16 + 2).to_be_bytes());
        jpeg.extend(content);
    };
    if let Some(xmp) = xmp {
        add(
            0xE1,
            [b"http://ns.adobe.com/xap/1.0/\0", xmp.as_bytes()].concat(),
        );
    }
    if let Some(iptc) = iptc {
        let length = (iptc.len() as u32).to_be_bytes();
        add(
            0xED,
            [b"Photoshop 3.0\x008BIM\x04\x04\0\0", &length[..], iptc].concat(),
        );
    }
    jpeg.extend(b"\xFF\xD9");
    Original::read(&jpeg, FormatId::Jpeg)
}

#[test]
fn only_what_is_not_true_any_more_changes_in_xmp() {
    let packet = |orientation: &str, width: &str, extra: &str| {
        format!(
            r#"<?xpacket begin="" id="W5M0"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about="" xmlns:tiff="http://ns.adobe.com/tiff/1.0/" xmlns:exif="http://ns.adobe.com/exif/1.0/"
 xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:xmpGImg="http://ns.adobe.com/xap/1.0/g/img/"
 xmlns:GCamera="http://ns.google.com/photos/1.0/camera/" tiff:Orientation="{orientation}" xmp:Rating="5"{extra}>
<exif:PixelXDimension>{width}</exif:PixelXDimension><exif:Note>Ñandú &amp; 6</exif:Note>
"#
        )
    };
    let end = "</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>";
    let small = "<xmp:Thumbnails><rdf:Alt><rdf:li xmpGImg:width=\"9\"><xmpGImg:image>AAAA</xmpGImg:image><tiff:Orientation>6</tiff:Orientation></rdf:li></rdf:Alt></xmp:Thumbnails>";
    let before = format!(
        "{}{small}{end}",
        packet("6", "4032", " GCamera:MotionPhoto=\"1\"")
    );
    let after = format!("{}{end}", packet("1", "1600", " "));
    let saved = with_blocks(Some(&before), None).for_size([1600, 1200], false);
    assert!(!saved.is_partial);
    assert_eq!(String::from_utf8(saved.xmp).unwrap(), after);

    // What cannot be understood could have anything inside.
    for broken in ["<a>", "<!DOCTYPE a [<!ENTITY b \"c\">]><a>&b;</a>"] {
        let saved = with_blocks(Some(broken), None).for_size([1, 1], false);
        assert!(saved.xmp.is_empty() && saved.is_partial);
    }
    // One that goes on in other parts, and one with nothing.
    let long = format!(
        "{}{end}",
        packet(
            "6",
            "4032",
            " xmlns:n=\"http://ns.adobe.com/xmp/note/\" n:HasExtendedXMP=\"A1\""
        )
    );
    assert!(
        with_blocks(Some(&long), None)
            .for_size([1, 1], false)
            .is_partial
    );
    let spaces = with_blocks(Some(" \n "), None).for_size([1, 1], false);
    assert_eq!(spaces, ExportMetadata::default());
}

#[test]
fn blocks_that_are_too_long_are_left_out_and_the_rest_stays() {
    // Eight long values, which do not fit together, and a short one.
    let mut values = vec![(0x0110, 2, 5, 2000)];
    values.extend((0x9C9B..0x9CA0).map(|tag| (tag, 1, 30_000, 2000)));
    let mut bytes = tiff(&values);
    bytes.resize(2000, 0);
    bytes.extend([b'a'; 40_000]);
    let saved = saved_from(&bytes, FormatId::Tiff, [30, 40]);
    assert!(saved.exif.len() <= ExportMetadata::EXIF_BYTES && saved.is_partial);
    let kept = self::values(&saved.exif);
    assert!(kept.iter().any(|(tag, _)| *tag == ::exif::Tag::Model));
    assert_eq!(
        value_of(&saved.exif, ::exif::Tag::PixelYDimension).unwrap(),
        "40"
    );

    let mut png = b"\x89PNG\r\n\x1A\n".to_vec();
    for number in 0..20 {
        let mut block = format!("Text {number}\0\0\0\0\0").into_bytes();
        block.resize(block.len() + 30_000, 1);
        png.extend((block.len() as u32).to_be_bytes());
        png.extend(b"iTXt");
        png.extend(block);
        png.extend([0; 4]);
    }
    let saved = saved_from(&png, FormatId::Png, [1, 1]);
    assert!(saved.texts.len() == 1 && saved.is_partial);

    // The way in which some programs write EXIF in a PNG, which is not read.
    let block = b"Raw profile type exif\0\0x";
    let mut png = b"\x89PNG\r\n\x1A\n".to_vec();
    png.extend((block.len() as u32).to_be_bytes());
    png.extend(b"zTXt");
    png.extend(block);
    png.extend([0; 4]);
    let saved = saved_from(&png, FormatId::Png, [1, 1]);
    assert!(saved.is_partial && saved.texts.is_empty());

    // The size of a pixel on the ground, and the number of the ink of a print.
    for (tag, is_partial) in [
        (33_550, true),
        (42_113, true),
        (0x0103, false),
        (0x0128, false),
    ] {
        let bytes = tiff(&[(0x0110, 2, 4, 0x4142_4300), (tag, 3, 1, 1 << 16)]);
        let saved = saved_from(&bytes, FormatId::Tiff, [1, 1]);
        assert_eq!(saved.is_partial, is_partial, "{tag}");
        // A camera writes many that nobody misses.
        assert!(!saved_from(&bytes, FormatId::Raw, [1, 1]).is_partial);
    }
    for name in [
        "image/sample.tif",
        "image/pages.tif",
        "image/gray-transparent.tif",
    ] {
        assert!(
            !saved_from(&file(name), FormatId::Tiff, [1, 1]).is_partial,
            "{name}"
        );
    }
    // Where the pixels are does not go to the new file, so it is not missed. A long title is.
    for (tag, is_partial) in [(0x0111, false), (0x010E, true)] {
        let mut bytes = tiff(&[(0x0110, 2, 4, 0x4142_4300), (tag, 2, 70_000, 100)]);
        bytes.resize(80_000, b'a');
        let saved = saved_from(&bytes, FormatId::Tiff, [1, 1]);
        assert_eq!(saved.is_partial, is_partial, "{tag:x}");
    }
    let length = serde_json::to_vec(&saved.texts).unwrap().len();
    assert!(length <= ExportMetadata::TEXTS_BYTES);
}

#[test]
fn an_image_without_metadata_has_none_when_it_is_saved() {
    for (name, format) in [
        ("info/plain.jpg", FormatId::Jpeg),
        ("image/sample.png", FormatId::Png),
        ("image/sample.bmp", FormatId::Bmp),
        ("image/sample.svg", FormatId::Svg),
    ] {
        let saved = saved_from(&file(name), format, [1, 1]);
        assert_eq!(saved, ExportMetadata::default(), "{name}");
    }
}

/// Those of a phone and of a camera are the ones that people convert.
#[test]
fn the_metadata_of_other_formats_goes_to_the_new_file_too() {
    let photo = file("info/photo.jpg");
    let block = {
        let (found, _) = containers::read(&mut Cursor::new(&photo)).unwrap();
        assert!(found.xmp.is_some());
        let start = photo
            .windows(6)
            .position(|part| part == b"Exif\0\0")
            .unwrap();
        let length = u16::from_be_bytes([photo[start - 2], photo[start - 1]]) as usize - 2;
        photo[start + 6..start + length].to_vec()
    };
    let is_whole = |saved: &ExportMetadata| {
        let model = value_of(&saved.exif, ::exif::Tag::Model);
        let taken = value_of(&saved.exif, ::exif::Tag::DateTimeOriginal);
        let place = value_of(&saved.exif, ::exif::Tag::GPSLatitudeRef);
        model.is_some() && taken.is_some() && place.is_some()
    };

    for (name, format) in [
        ("image/details.heic", FormatId::Heic),
        ("image/details.avif", FormatId::Avif),
    ] {
        assert!(is_whole(&saved_from(&file(name), format, [1, 1])), "{name}");
    }

    let part = |name: &[u8; 4], content: &[u8]| {
        let mut part = (content.len() as u32 + 8).to_be_bytes().to_vec();
        part.extend(name);
        part.extend(content);
        part
    };
    let jxl = [
        part(b"JXL ", b"\r\n\x87\n"),
        part(b"jxlc", &[0; 9]),
        part(b"Exif", &[&[0; 4][..], &block].concat()),
        part(b"xml ", b"<a/>"),
    ]
    .concat();
    let saved = saved_from(&jxl, FormatId::Jxl, [1, 1]);
    assert!(is_whole(&saved));
    assert_eq!(saved.xmp, b"<a/>");

    // Some cameras have it only in the photo that is inside.
    let raw = [&b"FUJIFILMCCD-RAW "[..], &[0; 200], &photo].concat();
    assert!(is_whole(&saved_from(&raw, FormatId::Raw, [1, 1])));
    // And others have a TIFF for each part.
    let canon = [
        &b"\0\0\0\x18ftypcrx "[..],
        &[0; 40],
        b"CMT1",
        &tiff(&[(0x0110, 2, 4, u32::from_be_bytes(*b"R5C\0"))]),
        b"CMT2",
        &tiff(&[(0x8827, 3, 1, 400 << 16)]),
    ]
    .concat();
    let saved = saved_from(&canon, FormatId::Raw, [1, 1]).exif;
    assert_eq!(value_of(&saved, ::exif::Tag::Model).unwrap(), "\"R5C\"");
    assert_eq!(
        value_of(&saved, ::exif::Tag::PhotographicSensitivity).unwrap(),
        "400"
    );
}

#[test]
fn what_is_saved_from_a_spoiled_file_never_fails() {
    for (name, format) in [
        ("info/photo.jpg", FormatId::Jpeg),
        ("info/pages.tif", FormatId::Tiff),
        ("image/canon.cr3", FormatId::Raw),
        ("image/sample.jxl", FormatId::Jxl),
    ] {
        let mut bytes = file(name);
        bytes.truncate(6_000);
        for length in (0..bytes.len()).step_by(31) {
            saved_from(&bytes[..length], format, [7, 7]);
        }
        let mut number = 1_u32;
        for _ in 0..3_000 {
            number = number.wrapping_mul(0x915F_77F5).wrapping_add(1);
            let mut spoiled = bytes.clone();
            for at in [number >> 7, number >> 13, number >> 19] {
                // Most of them where the values are.
                let at = at as usize % spoiled.len().min(1_500);
                spoiled[at] = (number >> 5) as u8;
            }
            let saved = saved_from(&spoiled, format, [7, 7]);
            assert!(saved.exif.len() <= ExportMetadata::EXIF_BYTES);
            // Whatever it had, what is written is in order.
            if !saved.exif.is_empty() {
                assert!(entries::read(&mut Cursor::new(&saved.exif)).is_some());
            }
        }
    }
}

/// BR-04: when something is hidden, what may be a copy of the picture goes, in whatever form it is. What people read stays.
#[test]
fn nothing_that_may_be_a_picture_goes_with_a_hidden_one() {
    // As bytes are written in a text, all together or in short lines.
    let code = "iVBORw0KGgoAAAANSUhEUgAA".repeat(60);
    let lines: Vec<_> = code.as_bytes().chunks(76).map(<[u8]>::to_vec).collect();
    let lines = String::from_utf8(lines.join(&b'\n')).unwrap();
    let words = "Una tarde en la orilla del lago, con viento. ".repeat(40);
    for hidden in [&code, &lines] {
        let packet = format!(
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:own="http://example.com/" own:Short="{hidden}" own:Title="Orilla"><own:Copy><rdf:Seq><rdf:li>{hidden}</rdf:li></rdf:Seq></own:Copy><own:Words>{words}</own:Words></rdf:Description></rdf:RDF></x:xmpmeta>"#
        );
        let record = |number: u8, text: &str| {
            let length = (text.len() as u16).to_be_bytes();
            [&[0x1C, 2, number][..], &length, text.as_bytes()].concat()
        };
        let long = "x ".repeat(1500);
        let records = [record(120, "Orilla"), record(230, &long)].concat();
        let original = with_blocks(Some(&packet), Some(&records));
        let whole = original.for_size([10, 10], false);
        assert!(!whole.is_partial);
        assert!(
            String::from_utf8(whole.xmp)
                .unwrap()
                .contains(hidden.as_str())
        );
        assert_eq!(whole.iptc, records);

        let saved = original.for_size([10, 10], true);
        assert!(saved.is_partial);
        let xmp = String::from_utf8(saved.xmp).unwrap();
        assert!(!xmp.contains("iVBOR") && xmp.contains(&words) && xmp.contains("Orilla"));
        assert_eq!(saved.iptc, record(120, "Orilla"));
    }
    // With nothing of that, nothing is lost.
    let photo = file("info/photo.jpg");
    let original = Original::read(&photo, FormatId::Jpeg);
    let (whole, saved) = (
        original.for_size([10, 10], false),
        original.for_size([10, 10], true),
    );
    assert_eq!((&saved.xmp, &saved.iptc), (&whole.xmp, &whole.iptc));
    assert_eq!(saved.texts, whole.texts);
    // Only the notes of the camera, which nobody but its maker understands.
    assert!(saved.is_partial && saved.exif.len() < whole.exif.len());
    assert_eq!(
        value_of(&saved.exif, ::exif::Tag::Model),
        value_of(&whole.exif, ::exif::Tag::Model)
    );
}
