use std::io::Cursor;

use exif::{In, Tag};
use leview_core::save::OUTPUTS;

use super::*;
use crate::decode::decode;

/// A picture where every pixel is different from the next ones, a little transparent if it is asked for.
fn picture([width, height]: Size, transparent: bool) -> Vec<u8> {
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let alpha = if transparent {
                (x * 9 + y * 5) as u8
            } else {
                255
            };
            [(x * 3) as u8, (y * 4) as u8, ((x + y) * 2) as u8, alpha]
        })
        .collect()
}

fn encoded(size: Size, bytes: &[u8], format: FormatId, metadata: &ExportMetadata) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let pixels = Pixels::new(size, bytes).unwrap();
    encode(&pixels, format, 95, metadata, &mut out, &|done| {
        assert!((0.0..=1.0).contains(&done));
    })
    .unwrap();
    // What is written next goes at its end.
    assert_eq!(out.position(), out.get_ref().len() as u64);
    out.into_inner()
}

/// The pixels as they were given: blue, green, red and alpha.
fn seen(file: &[u8]) -> (Size, Vec<u8>) {
    let picture = decode(file, "").unwrap().picture;
    let size = picture.size();
    let mut canvas = vec![0; leview_core::picture::byte_length(size)];
    picture
        .render([0, 0, size[0], size[1]], size, &mut canvas)
        .unwrap();
    (size, canvas)
}

fn over_white(bytes: &[u8]) -> Vec<u8> {
    let blend = |pixel: &[u8]| {
        let alpha = u32::from(pixel[3]);
        let over = |colour: u8| ((u32::from(colour) * alpha + 127) / 255 + 255 - alpha) as u8;
        [over(pixel[0]), over(pixel[1]), over(pixel[2]), 255]
    };
    bytes.chunks(4).flat_map(blend).collect()
}

#[test]
fn what_is_saved_is_what_was_seen() {
    for size in [[64, 48], [1, 1], [7, 3], [3, 200], [301, 2]] {
        for transparent in [false, true] {
            let bytes = picture(size, transparent);
            for format in OUTPUTS {
                let file = encoded(size, &bytes, format, &ExportMetadata::default());
                let read = decode(&file, "").unwrap();
                assert_eq!(read.format, format);
                assert_eq!((read.pages, read.animated, read.bit_depth), (1, false, 8));
                let (read_size, canvas) = seen(&file);
                assert_eq!(read_size, size, "{format:?}");
                let expected = if save::has_transparency(format) {
                    bytes.clone()
                } else {
                    over_white(&bytes)
                };
                let is_exact = !save::has_quality(format);
                let mut difference = 0.0;
                for (one, other) in canvas.chunks(4).zip(expected.chunks(4)) {
                    let alpha = f64::from(other[3]) / 255.0;
                    assert!(
                        one[3].abs_diff(other[3]) <= u8::from(!is_exact),
                        "{format:?}"
                    );
                    for (one, other) in one[..3].iter().zip(&other[..3]) {
                        // The profile of each file is that of sRGB, which may round.
                        assert!(!is_exact || one.abs_diff(*other) <= 1, "{format:?}");
                        difference += f64::from(one.abs_diff(*other)) * alpha;
                    }
                }
                let mean = difference / (canvas.len() / 4 * 3) as f64;
                assert!(mean < 6.0, "{format:?} {size:?} {transparent}: {mean}");
            }
        }
    }
}

/// Another program reads the same.
#[test]
fn others_can_read_what_is_saved() {
    let size = [120, 90];
    let bytes = picture(size, true);
    for format in OUTPUTS {
        let file = encoded(size, &bytes, format, &ExportMetadata::default());
        let read = image::load_from_memory(&file).unwrap();
        assert_eq!([read.width(), read.height()], size, "{format:?}");
        assert_eq!(read.color().has_alpha(), save::has_transparency(format));
        if format == FormatId::Tiff || format == FormatId::Png {
            let mut pixels = read.to_rgba8().into_raw();
            pixels
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .for_each(|pixel| pixel.swap(0, 2));
            assert!(pixels == bytes, "{format:?}");
        }
    }
}

#[test]
fn each_file_says_that_its_colours_are_those_of_srgb() {
    use image::ImageDecoder;
    use image::codecs::{jpeg::JpegDecoder, tiff::TiffDecoder, webp::WebPDecoder};

    let bytes = picture([20, 20], false);
    let file = |format| {
        Cursor::new(encoded(
            [20, 20],
            &bytes,
            format,
            &ExportMetadata::default(),
        ))
    };
    let profiles = [
        JpegDecoder::new(file(FormatId::Jpeg))
            .unwrap()
            .icc_profile(),
        WebPDecoder::new(file(FormatId::Webp))
            .unwrap()
            .icc_profile(),
        TiffDecoder::new(file(FormatId::Tiff))
            .unwrap()
            .icc_profile(),
    ];
    for profile in profiles {
        assert_eq!(profile.unwrap().unwrap(), super::profile().unwrap());
    }
    let png = file(FormatId::Png).into_inner();
    assert!(png.windows(4).any(|part| part == b"sRGB"));
    let bmp = file(FormatId::Bmp).into_inner();
    assert_eq!(bmp[70..74], *b"BGRs");
}

#[test]
fn the_same_picture_gives_the_same_file_at_any_time() {
    let bytes = picture([20, 20], true);
    let all = || OUTPUTS.map(|format| encoded([20, 20], &bytes, format, &metadata()));
    let first = all();
    // Until the clock of the computer has another second.
    std::thread::sleep(std::time::Duration::from_millis(1_100));
    assert!(all() == first);
}

fn metadata() -> ExportMetadata {
    let text = |part, number, text: &str| Entry {
        part,
        number,
        kind: 2,
        bytes: format!("{text}\0").into_bytes(),
        place: None,
    };
    let list = vec![
        text(Part::Image, 0x0110, "Aurora X100"),
        text(Part::Capture, 0x9003, "2026:07:11 06:12:00"),
        Entry {
            part: Part::Capture,
            number: 0x829A,
            kind: 5,
            bytes: [1_u32.to_be_bytes(), 60_u32.to_be_bytes()].concat(),
            place: None,
        },
        text(Part::Place, 1, "S"),
    ];
    let mut exif = b"MM\0\x2A\0\0\0\x08".to_vec();
    exif.extend(lay_out(Order::Big, list, 8, None).1);
    ExportMetadata {
        exif,
        xmp: b"<x:xmpmeta xmlns:x='adobe:ns:meta/'/>".to_vec(),
        iptc: b"\x1C\x02\x5A\0\x05Lugar".to_vec(),
        texts: vec![
            ("Author".to_owned(), "Ana Ñandú 日本".to_owned()),
            ("Comment".to_owned(), "a note".to_owned()),
            // Nobody could read a name like this one.
            (String::new(), "lost".to_owned()),
        ],
        is_partial: false,
    }
}

#[test]
fn the_metadata_goes_where_each_format_has_it() {
    let bytes = picture([40, 30], false);
    let metadata = metadata();
    for format in OUTPUTS {
        let file = encoded([40, 30], &bytes, format, &metadata);
        // The picture is still there.
        assert_eq!(seen(&file).0, [40, 30]);
        if format == FormatId::Bmp {
            // It has no place for it.
            continue;
        }
        let read = exif::Reader::new()
            .read_from_container(&mut Cursor::new(&file))
            .unwrap();
        let value = |tag| {
            let field = read.get_field(tag, In::PRIMARY).unwrap();
            field.display_value().to_string()
        };
        assert_eq!(value(Tag::Model), "\"Aurora X100\"", "{format:?}");
        assert_eq!(value(Tag::DateTimeOriginal), "2026-07-11 06:12:00");
        assert_eq!(value(Tag::ExposureTime), "1/60");
        assert_eq!(value(Tag::GPSLatitudeRef), "S");

        let (found, _) = crate::metadata::found(&file);
        assert_eq!(found.xmp.as_ref(), Some(&metadata.xmp), "{format:?}");
        let has_iptc = matches!(format, FormatId::Jpeg | FormatId::Tiff);
        assert_eq!(found.iptc, has_iptc.then(|| metadata.iptc.clone()));
        let texts = match format {
            FormatId::Png => &metadata.texts[..2],
            FormatId::Jpeg => &metadata.texts[1..2],
            _ => &[],
        };
        assert_eq!(found.texts, texts, "{format:?}");
    }
}

/// A drive that gets full after some bytes.
struct Full {
    left: usize,
}

impl Write for Full {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.left == 0 {
            // As Windows says it.
            return Err(io::Error::from_raw_os_error(112));
        }
        let written = bytes.len().min(self.left);
        self.left -= written;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Full {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Ok(0)
    }
}

#[test]
fn a_full_drive_is_said_at_any_moment() {
    let bytes = picture([200, 100], true);
    let pixels = Pixels::new([200, 100], &bytes).unwrap();
    for format in OUTPUTS {
        let whole = encoded([200, 100], &bytes, format, &metadata()).len();
        for left in [0, 1, 30, whole / 3, whole - 1] {
            let mut out = io::BufWriter::with_capacity(64, Full { left });
            let error = encode(&pixels, format, 95, &metadata(), &mut out, &|_| {}).unwrap_err();
            assert_eq!(error.kind, ErrorKind::DiskFull, "{format:?} {left}");
        }
    }
}

#[test]
fn a_picture_that_does_not_fit_in_the_format_is_refused() {
    let bytes = picture([16_384, 1], false);
    let pixels = Pixels::new([16_384, 1], &bytes).unwrap();
    let mut out = Cursor::new(Vec::new());
    let mut encode = |format| {
        encode(
            &pixels,
            format,
            90,
            &ExportMetadata::default(),
            &mut out,
            &|_| {},
        )
        .map_err(|error| error.kind)
    };
    assert_eq!(encode(FormatId::Webp), Err(ErrorKind::TooLarge));
    assert_eq!(encode(FormatId::Jpeg), Ok(()));
    assert_eq!(encode(FormatId::Gif), Err(ErrorKind::Unsupported));
    assert!(Pixels::new([2, 2], &[0; 15]).is_err());
    assert!(Pixels::new([0, 2], &[]).is_err());
}

#[test]
fn a_better_quality_takes_more() {
    let size = [256, 256];
    let bytes: Vec<u8> = (0..256 * 256_u32)
        .flat_map(|at| {
            let [a, b, c, _] = at.wrapping_mul(2_654_435_769).to_le_bytes();
            [a, b, c, 255]
        })
        .collect();
    let pixels = Pixels::new(size, &bytes).unwrap();
    for format in [FormatId::Jpeg, FormatId::Webp] {
        let length = |quality| {
            let mut out = Cursor::new(Vec::new());
            let metadata = ExportMetadata::default();
            encode(&pixels, format, quality, &metadata, &mut out, &|_| {}).unwrap();
            out.into_inner().len()
        };
        let lengths = [1, 50, 100].map(length);
        assert!(
            lengths.is_sorted() && lengths[0] < lengths[2],
            "{lengths:?}"
        );
    }
}
