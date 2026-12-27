//! Writes pictures in the formats in which Leview saves (FR-18). Their colours are those of sRGB, and each file says so.

use std::io::{self, Seek, SeekFrom, Write};

use flate2::Compression;
use flate2::write::ZlibEncoder;
use jpeg_encoder::{ChromaSubsamplingMethod, ImageBuffer, JpegColorType, rgb_to_ycbcr};
use leview_core::formats::FormatId;
use leview_core::ipc::ExportMetadata;
use leview_core::picture::{PIXEL_BYTES, Size};
use leview_core::save;
use leview_core::{Error, ErrorKind};
use moxcms::ColorProfile;

use crate::colour::times;
use crate::failure;
use crate::metadata::entries::{self, Entry, Order, Part};
use crate::metadata::saved::{in_order, lay_out};

/// A picture as it comes from the UI process: blue, green, red and alpha, without space between rows.
pub struct Pixels<'a> {
    size: Size,
    bytes: &'a [u8],
    transparent: bool,
}

impl<'a> Pixels<'a> {
    /// Fails if they are not as many as the size says.
    pub fn new(size: Size, bytes: &'a [u8]) -> Result<Self, Error> {
        if size.contains(&0) || bytes.len() != leview_core::picture::byte_length(size) {
            return Err(failure(ErrorKind::Internal, "pixels are missing"));
        }
        let (pixels, _) = bytes.as_chunks::<PIXEL_BYTES>();
        Ok(Self {
            size,
            bytes,
            transparent: pixels.iter().any(|[.., alpha]| *alpha != 255),
        })
    }

    /// Whether something can be seen through it.
    pub fn is_transparent(&self) -> bool {
        self.transparent
    }

    fn row(&self, y: u32) -> &[[u8; PIXEL_BYTES]] {
        let width = self.size[0] as usize;
        let (pixels, _) = self.bytes.as_chunks::<PIXEL_BYTES>();
        &pixels[y as usize * width..][..width]
    }

    /// The red, green and blue of a row, with white behind what is transparent.
    fn over_white(&self, y: u32) -> impl Iterator<Item = [u8; 3]> {
        self.row(y).iter().map(|&[blue, green, red, alpha]| {
            let over = |colour| {
                if alpha == 255 {
                    colour
                } else {
                    times(colour, alpha) + (255 - alpha)
                }
            };
            [red, green, blue].map(over)
        })
    }

    /// Puts a row at the end of `row`, with its alpha only if it has something transparent.
    fn put_row(&self, y: u32, row: &mut Vec<u8>) {
        for &[blue, green, red, alpha] in self.row(y) {
            row.extend([red, green, blue]);
            if self.transparent {
                row.push(alpha);
            }
        }
    }

    /// Red, green and blue, and alpha if there is something transparent.
    fn channels(&self) -> usize {
        if self.transparent { 4 } else { 3 }
    }
}

/// Is told which part is done, from 0 to 1.
pub type Progress<'a> = &'a dyn Fn(f32);

/// Writes a whole file. `quality` goes from 1 to 100, for the formats that have it.
pub fn encode(
    pixels: &Pixels,
    format: FormatId,
    quality: u8,
    metadata: &ExportMetadata,
    out: &mut (impl Write + Seek),
    progress: Progress,
) -> Result<(), Error> {
    if !save::fits(format, pixels.size) {
        return Err(failure(
            ErrorKind::TooLarge,
            "the format has no room for it",
        ));
    }
    let quality = quality.clamp(1, save::BEST_QUALITY);
    let mut out = Heard { out, error: None };
    let written = match format {
        FormatId::Jpeg => jpeg(pixels, quality, metadata, &mut out, progress),
        FormatId::Png => png(pixels, metadata, &mut out, progress),
        FormatId::Webp => webp(pixels, quality, metadata, &mut out, progress),
        FormatId::Tiff => tiff(pixels, metadata, &mut out, progress),
        FormatId::Bmp => bmp(pixels, &mut out, progress),
        _ => Err(failure(ErrorKind::Unsupported, "nobody writes that format")),
    };
    let written = written.and_then(|()| Ok(out.flush()?));
    // Some libraries tell it in words of their own, which do not say that the drive is full.
    match out.error {
        Some(error) => Err(error.into()),
        None => written,
    }
}

/// Keeps the first error of the file.
struct Heard<'a, W> {
    out: &'a mut W,
    error: Option<io::Error>,
}

impl<W> Heard<'_, W> {
    fn hear<T>(&mut self, result: io::Result<T>) -> io::Result<T> {
        result.map_err(|error| {
            let kind = error.kind();
            if kind != io::ErrorKind::Interrupted {
                self.error.get_or_insert(error);
            }
            kind.into()
        })
    }
}

impl<W: Write> Write for Heard<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let result = self.out.write(bytes);
        self.hear(result)
    }

    fn flush(&mut self) -> io::Result<()> {
        let result = self.out.flush();
        self.hear(result)
    }
}

impl<W: Seek> Seek for Heard<'_, W> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let result = self.out.seek(to);
        self.hear(result)
    }
}

fn profile() -> Result<Vec<u8>, Error> {
    /// Where a profile says when it was made: the year, the month, the day, the hour, the minute and the second.
    const DATE: std::ops::Range<usize> = 24..36;
    const MADE: [u16; 6] = [2026, 1, 1, 0, 0, 0];
    let mut profile = ColorProfile::new_srgb()
        .encode()
        .map_err(|error| failure(ErrorKind::Internal, error))?;
    // The library always writes that of now, and the same picture would never give the same file twice.
    if let Some(date) = profile.get_mut(DATE) {
        date.copy_from_slice(MADE.map(u16::to_be_bytes).as_flattened());
    }
    Ok(profile)
}

struct Rows<'a> {
    pixels: &'a Pixels<'a>,
    progress: Progress<'a>,
}

impl ImageBuffer for Rows<'_> {
    fn get_jpeg_color_type(&self) -> JpegColorType {
        JpegColorType::Ycbcr
    }

    // Both sides have been checked before.
    fn width(&self) -> u16 {
        self.pixels.size[0] as u16
    }

    fn height(&self) -> u16 {
        self.pixels.size[1] as u16
    }

    fn fill_buffers(&self, y: u16, buffers: &mut [Vec<u8>; 4]) {
        for [red, green, blue] in self.pixels.over_white(y.into()) {
            let (light, blue, red) = rgb_to_ycbcr(red, green, blue);
            buffers[0].push(light);
            buffers[1].push(blue);
            buffers[2].push(red);
        }
        (self.progress)(f32::from(y) / f32::from(self.height()));
    }
}

/// The most bytes of a part of a JPEG, without its length.
const SEGMENT: usize = 65_533;

fn jpeg(
    pixels: &Pixels,
    quality: u8,
    metadata: &ExportMetadata,
    out: &mut impl Write,
    progress: Progress,
) -> Result<(), Error> {
    /// Its tables are made for each picture up to this many pixels, because until then all of it is in memory.
    const FOR_ITSELF: u64 = 64_000_000;
    let mut segments = Vec::new();
    let mut add = |kind: u8, head: &[u8], content: &[u8]| {
        // What does not fit is left out.
        let length = head.len() + content.len();
        if !content.is_empty() && length <= SEGMENT {
            segments.extend([0xFF, kind]);
            segments.extend((length as u16 + 2).to_be_bytes());
            segments.extend(head);
            segments.extend(content);
        }
    };
    add(0xE1, b"Exif\0\0", &metadata.exif);
    add(0xE1, b"http://ns.adobe.com/xap/1.0/\0", &metadata.xmp);
    // The only one of its parts.
    add(0xE2, b"ICC_PROFILE\0\x01\x01", &profile()?);
    let mut records = b"8BIM\x04\x04\0\0".to_vec();
    records.extend((metadata.iptc.len() as u32).to_be_bytes());
    records.extend(&metadata.iptc);
    records.resize(records.len().next_multiple_of(2), 0);
    if !metadata.iptc.is_empty() {
        add(0xED, b"Photoshop 3.0\0", &records);
    }
    for (_, comment) in metadata.texts.iter().filter(|(name, _)| name == "Comment") {
        add(0xFE, b"", comment.as_bytes());
    }

    let mut encoder = jpeg_encoder::Encoder::new(
        Inserted {
            out,
            left: START_OF_JPEG,
            what: segments,
        },
        quality,
    );
    encoder.set_chroma_subsampling_method(ChromaSubsamplingMethod::Average);
    let count = u64::from(pixels.size[0]) * u64::from(pixels.size[1]);
    encoder.set_optimized_huffman_tables(count <= FOR_ITSELF);
    encoder
        .encode_image(Rows { pixels, progress })
        .map_err(|error| match error {
            jpeg_encoder::EncodingError::IoError(error) => error.into(),
            error => failure(ErrorKind::Internal, error),
        })
}

/// The mark with which a JPEG starts and its first part, which has to be before all the others.
const START_OF_JPEG: usize = 2 + 18;

/// Writes something else once some bytes have passed.
struct Inserted<W> {
    out: W,
    left: usize,
    what: Vec<u8>,
}

impl<W: Write> Write for Inserted<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.left == 0 {
            if !self.what.is_empty() {
                self.out.write_all(&self.what)?;
                self.what.clear();
            }
            return self.out.write(bytes);
        }
        let written = self.out.write(&bytes[..bytes.len().min(self.left)])?;
        self.left -= written;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

fn png(
    pixels: &Pixels,
    metadata: &ExportMetadata,
    out: &mut impl Write,
    progress: Progress,
) -> Result<(), Error> {
    let [width, height] = pixels.size;
    let mut info = ::png::Info::with_size(width, height);
    if !metadata.exif.is_empty() {
        info.exif_metadata = Some(metadata.exif.as_slice().into());
    }
    let mut encoder = ::png::Encoder::with_info(out, info).map_err(from_png)?;
    encoder.set_color(if pixels.transparent {
        ::png::ColorType::Rgba
    } else {
        ::png::ColorType::Rgb
    });
    encoder.set_depth(::png::BitDepth::Eight);
    encoder.set_source_srgb(::png::SrgbRenderingIntent::Perceptual);
    let xmp = String::from_utf8_lossy(&metadata.xmp);
    let packet = (!xmp.is_empty()).then(|| ("XML:com.adobe.xmp".to_owned(), xmp.into_owned()));
    for (name, text) in packet.into_iter().chain(metadata.texts.iter().cloned()) {
        // The names have few letters, and only those of western Europe.
        let is_name = (1..80).contains(&name.chars().count())
            && name.chars().all(|letter| u32::from(letter) < 256);
        if is_name {
            encoder.add_itxt_chunk(name, text).map_err(from_png)?;
        }
    }
    let mut writer = encoder.write_header().map_err(from_png)?;
    let mut stream = writer.stream_writer().map_err(from_png)?;
    let mut row = Vec::new();
    for y in 0..height {
        row.clear();
        pixels.put_row(y, &mut row);
        stream.write_all(&row)?;
        progress(y as f32 / height as f32);
    }
    stream.finish().map_err(from_png)?;
    writer.finish().map_err(from_png)
}

fn from_png(error: ::png::EncodingError) -> Error {
    match error {
        ::png::EncodingError::IoError(error) => error.into(),
        error => failure(ErrorKind::Internal, error),
    }
}

fn webp(
    pixels: &Pixels,
    quality: u8,
    metadata: &ExportMetadata,
    out: &mut impl Write,
    progress: Progress,
) -> Result<(), Error> {
    /// What the file has besides its picture.
    const PROFILE: u8 = 0x20;
    const ALPHA: u8 = 0x10;
    const EXIF: u8 = 0x08;
    const XMP: u8 = 0x04;
    /// The library does not say how far it is.
    const PREPARED: f32 = 0.1;
    let [width, height] = pixels.size;
    let mut all = reserve(width as usize * height as usize * pixels.channels())?;
    for y in 0..height {
        pixels.put_row(y, &mut all);
        progress(PREPARED * y as f32 / height as f32);
    }
    let encoded = compress(&all, pixels.size, pixels.channels(), quality)?;
    drop(all);

    let mut flags = PROFILE;
    let mut parts = Vec::new();
    add_part(&mut parts, b"ICCP", &profile()?);
    let head = parts.len();
    let mut rest = encoded.get(12..).unwrap_or_default();
    while let [a, b, c, d, length @ ..] = rest
        && let Some((length, content)) = length.split_first_chunk::<4>()
    {
        let length = u32::from_le_bytes(*length) as usize;
        let content = content
            .get(..length)
            .ok_or_else(|| failure(ErrorKind::Internal, "the picture is cut"))?;
        let name = [*a, *b, *c, *d];
        // Its own summary is about a file with only the picture.
        if &name != b"VP8X" {
            add_part(&mut parts, &name, content);
        }
        rest = rest
            .get(8 + length.next_multiple_of(2)..)
            .unwrap_or_default();
    }
    if parts.len() == head {
        return Err(failure(ErrorKind::Internal, "there is no picture"));
    }
    if pixels.transparent {
        flags |= ALPHA;
    }
    if !metadata.exif.is_empty() {
        flags |= EXIF;
        add_part(&mut parts, b"EXIF", &metadata.exif);
    }
    if !metadata.xmp.is_empty() {
        flags |= XMP;
        add_part(&mut parts, b"XMP ", &metadata.xmp);
    }
    let mut summary = vec![flags, 0, 0, 0];
    for side in [width, height] {
        summary.extend(&(side - 1).to_le_bytes()[..3]);
    }
    let mut start = Vec::new();
    add_part(&mut start, b"VP8X", &summary);
    let length = 4 + start.len() + parts.len();
    out.write_all(b"RIFF")?;
    out.write_all(&(length as u32).to_le_bytes())?;
    out.write_all(b"WEBP")?;
    out.write_all(&start)?;
    out.write_all(&parts)?;
    Ok(())
}

/// A WebP with only the picture. `pixels` has red, green and blue, and alpha if `channels` is 4.
#[allow(unsafe_code, reason = "libwebp is written in C")]
fn compress(
    pixels: &[u8],
    [width, height]: Size,
    channels: usize,
    quality: u8,
) -> Result<Vec<u8>, Error> {
    let stride = width as usize * channels;
    let sides = [width as usize, height as usize, stride].map(i32::try_from);
    let [Ok(width), Ok(rows), Ok(stride_bytes)] = sides else {
        return Err(failure(ErrorKind::TooLarge, "libwebp has no room for it"));
    };
    if pixels.len() != stride * height as usize || !matches!(channels, 3 | 4) {
        return Err(failure(ErrorKind::Internal, "pixels are missing"));
    }
    let encode = if channels == 4 {
        libwebp_sys::WebPEncodeRGBA
    } else {
        libwebp_sys::WebPEncodeRGB
    };
    let mut written = std::ptr::null_mut();
    // SAFETY: the slice has all the rows that are said, which has just been checked. The library writes only the place of
    // its own memory, which has as many bytes as it returns, and that is freed as it asks once they are copied.
    unsafe {
        let length = encode(
            pixels.as_ptr(),
            width,
            rows,
            stride_bytes,
            quality.into(),
            &mut written,
        );
        let copied = if length == 0 || written.is_null() {
            // The size and the quality are right, so what is missing is memory.
            Err(failure(ErrorKind::TooLarge, "libwebp has failed"))
        } else {
            reserve(length).map(|mut copy| {
                copy.extend_from_slice(std::slice::from_raw_parts(written, length));
                copy
            })
        };
        libwebp_sys::WebPFree(written.cast());
        copied
    }
}

/// A part of a WebP, which takes an even number of bytes.
fn add_part(parts: &mut Vec<u8>, name: &[u8; 4], content: &[u8]) {
    parts.extend(name);
    parts.extend((content.len() as u32).to_le_bytes());
    parts.extend(content);
    parts.resize(parts.len().next_multiple_of(2), 0);
}

/// Memory for a picture, if there is.
pub fn reserve(length: usize) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|error| failure(ErrorKind::TooLarge, error))?;
    Ok(bytes)
}

fn tiff(
    pixels: &Pixels,
    metadata: &ExportMetadata,
    out: &mut (impl Write + Seek),
    progress: Progress,
) -> Result<(), Error> {
    /// About how many bytes are compressed together.
    const STRIP: usize = 256 << 10;
    const ORDER: Order = Order::Little;
    let [width, height] = pixels.size;
    let channels = pixels.channels();
    let row_length = width as usize * channels;
    let rows = (STRIP / row_length).clamp(1, height as usize);

    // Where the values are is written at the end.
    out.write_all(b"II\x2A\0\0\0\0\0")?;
    let mut place = 8_u32;
    let (mut places, mut lengths) = (Vec::new(), Vec::new());
    let mut row = Vec::with_capacity(row_length);
    let mut strip = ZlibEncoder::new(Vec::new(), Compression::default());
    for y in 0..height {
        row.clear();
        pixels.put_row(y, &mut row);
        // Each sample is what it differs from that of the pixel before it, which takes less.
        for at in (channels..row.len()).rev() {
            row[at] = row[at].wrapping_sub(row[at - channels]);
        }
        strip.write_all(&row)?;
        if (y as usize + 1).is_multiple_of(rows) || y + 1 == height {
            let bytes = strip.reset(Vec::new())?;
            out.write_all(&bytes)?;
            places.push(place);
            lengths.push(bytes.len() as u32);
            place = u32::try_from(bytes.len())
                .ok()
                .and_then(|length| place.checked_add(length))
                .ok_or_else(|| failure(ErrorKind::TooLarge, "it does not fit in a TIFF"))?;
        }
        progress(y as f32 / height as f32);
    }

    let mut list = entries::read(&mut io::Cursor::new(&metadata.exif))
        .map(|entries| in_order(entries, ORDER))
        .unwrap_or_default();
    let mut add = |number, kind, bytes: Vec<u8>| {
        list.retain(|entry| (entry.part, entry.number) != (Part::Image, number));
        list.push(Entry {
            part: Part::Image,
            number,
            kind,
            bytes,
            place: None,
        });
    };
    let shorts = |numbers: &[u16]| numbers.iter().flat_map(|&n| ORDER.short(n)).collect();
    let longs = |numbers: &[u32]| numbers.iter().flat_map(|&n| ORDER.long(n)).collect();
    const BYTE: u16 = 1;
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    const UNDEFINED: u16 = 7;
    add(256, LONG, longs(&[width]));
    add(257, LONG, longs(&[height]));
    add(258, SHORT, shorts(&vec![8; channels]));
    // Compressed as in a ZIP.
    add(259, SHORT, shorts(&[8]));
    // Red, green and blue.
    add(262, SHORT, shorts(&[2]));
    add(273, LONG, longs(&places));
    add(277, SHORT, shorts(&[channels as u16]));
    add(278, LONG, longs(&[rows as u32]));
    add(279, LONG, longs(&lengths));
    add(284, SHORT, shorts(&[1]));
    add(317, SHORT, shorts(&[2]));
    if pixels.transparent {
        // The colours are not multiplied by their alpha.
        add(338, SHORT, shorts(&[2]));
    }
    add(34_675, UNDEFINED, profile()?);
    if !metadata.xmp.is_empty() {
        add(700, BYTE, metadata.xmp.clone());
    }
    if !metadata.iptc.is_empty() {
        add(33_723, UNDEFINED, metadata.iptc.clone());
    }
    let start = place.next_multiple_of(2);
    out.write_all(&[0][..(start - place) as usize])?;
    let (first, values) = lay_out(ORDER, list, start as usize, None);
    out.write_all(&values)?;
    out.seek(SeekFrom::Start(4))?;
    out.write_all(&(first as u32).to_le_bytes())?;
    out.seek(SeekFrom::End(0))?;
    Ok(())
}

fn bmp(pixels: &Pixels, out: &mut impl Write, progress: Progress) -> Result<(), Error> {
    const FILE_HEADER: u32 = 14;
    /// That of the fourth version, which says which colours they are.
    const HEADER: u32 = 108;
    const PER_METRE: u32 = 2_835;
    let [width, height] = pixels.size;
    let row_length = (width * 3).next_multiple_of(4);
    let length = u64::from(row_length) * u64::from(height);
    let start = FILE_HEADER + HEADER;
    let whole = u32::try_from(length + u64::from(start))
        .map_err(|error| failure(ErrorKind::TooLarge, error))?;
    let mut head = b"BM".to_vec();
    for number in [
        whole,
        0,
        start,
        HEADER,
        width,
        // From the lowest row up.
        height,
        // One plane of 24 bits.
        1 | 24 << 16,
        0,
        length as u32,
        PER_METRE,
        PER_METRE,
        0,
        0,
    ] {
        head.extend(number.to_le_bytes());
    }
    // The masks, which only other kinds use.
    head.extend([0; 16]);
    head.extend(u32::from_be_bytes(*b"sRGB").to_le_bytes());
    head.resize(start as usize, 0);
    out.write_all(&head)?;
    let mut row = Vec::with_capacity(row_length as usize);
    for y in (0..height).rev() {
        row.clear();
        for [red, green, blue] in pixels.over_white(y) {
            row.extend([blue, green, red]);
        }
        row.resize(row_length as usize, 0);
        out.write_all(&row)?;
        progress((height - 1 - y) as f32 / height as f32);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
