//! TIFF, directly with its decoder: `image` leaves out colour tables, pages, turns and most kinds of
//! transparency.

use std::collections::HashSet;
use std::io::Cursor;

use leview_core::formats::FormatId;
use leview_core::ipc::Unseen;
use leview_core::limits::check_image_size;
use leview_core::{Error, ErrorKind};
use tiff::decoder::{Decoder, Limits};
use tiff::tags::{SampleFormat, Tag};
use tiff::{ColorType, TiffError};

use super::{Decoded, Samples, finish, reserve};
use crate::{Channels, failure};

const PHOTOMETRIC: u16 = 262;
const WHITE_IS_ZERO: u16 = 0;
const BLACK_IS_ZERO: u16 = 1;
const COLOUR_TABLE: u16 = 3;

pub fn decode(bytes: &[u8]) -> Result<Decoded, Error> {
    // The decoder reads neither colour tables nor every kind of inverted grey, but it reads plain grey,
    // so it is told that they are that.
    let structure =
        Structure::read(bytes).ok_or_else(|| failure(ErrorKind::Damaged, "it has no pages"))?;
    let mut copy;
    let mut source = bytes;
    let meaning = structure.photometric.map(|(_, value)| value);
    if let Some((place, WHITE_IS_ZERO | COLOUR_TABLE)) = structure.photometric {
        copy = Vec::new();
        copy.try_reserve_exact(bytes.len())
            .map_err(|error| failure(ErrorKind::TooLarge, error))?;
        copy.extend_from_slice(bytes);
        copy[place..place + 2].copy_from_slice(&structure.order.write(BLACK_IS_ZERO));
        source = &copy;
    }

    let mut limits = Limits::default();
    limits.decoding_buffer_size = usize::MAX;
    limits.intermediate_buffer_size = bytes.len();
    let mut decoder = Decoder::new(Cursor::new(source))
        .map_err(from_tiff)?
        .with_limits(limits);
    let (width, height) = decoder.dimensions().map_err(from_tiff)?;
    let size = [width, height];
    check_image_size(width, height)?;
    let color = decoder.colortype().map_err(from_tiff)?;
    let layout = decoder.image_buffer_layout().map_err(from_tiff)?;
    // The decoder leaves out the channels that are not shown before it undoes the differences between
    // pixels, which count them. The colours would be wrong.
    let mut number = |tag| decoder.find_tag_unsigned::<u16>(tag).ok().flatten();
    let in_each_pixel = number(Tag::SamplesPerPixel).unwrap_or(1);
    if layout.planes <= 1
        && in_each_pixel > color.num_samples()
        && number(Tag::Predictor).unwrap_or(1) != 1
    {
        return Err(failure(
            ErrorKind::Unsupported,
            "differences between pixels with more channels",
        ));
    }
    let channels_in_file = usize::from(color.num_samples());
    let bits = color.bit_depth();
    let pixels = width as usize * height as usize;
    if layout.complete_len > pixels * channels_in_file * usize::from(bits).div_ceil(8) {
        return Err(failure(ErrorKind::Damaged, "its size makes no sense"));
    }
    let mut raw = Vec::new();
    raw.try_reserve_exact(layout.complete_len)
        .map_err(|error| failure(ErrorKind::TooLarge, error))?;
    raw.resize(layout.complete_len, 0);
    decoder.read_image_bytes(&mut raw).map_err(from_tiff)?;

    let channels = match color {
        ColorType::Gray(_) if meaning == Some(COLOUR_TABLE) => Channels::Rgb,
        ColorType::Gray(_) => Channels::Gray,
        ColorType::Multiband { .. } | ColorType::GrayA(_) => {
            if has_alpha(&mut decoder) {
                Channels::GrayAlpha
            } else {
                Channels::Gray
            }
        }
        ColorType::RGB(_) | ColorType::YCbCr(8) => Channels::Rgb,
        ColorType::RGBA(_) => Channels::Rgba,
        ColorType::CMYK(_) | ColorType::CMYKA(_) => Channels::Cmyk,
        other => return Err(failure(ErrorKind::Unsupported, format!("{other:?}"))),
    };
    let source = Source {
        raw,
        samples: channels_in_file,
        bits,
        // The rows of less than 8 bits per channel end in a whole byte.
        row: layout.row_stride.map_or(0, |bytes| bytes.get()),
        plane: (layout.planes > 1).then(|| layout.plane_stride.map_or(0, |bytes| bytes.get())),
        format: layout.sample_format,
    };
    let mut unseen = structure.unseen;
    // The numbers of a colour table are one channel, although they become three.
    let shown = if meaning == Some(COLOUR_TABLE) {
        1
    } else {
        channels.count()
    };
    if usize::from(in_each_pixel) > shown {
        unseen.push(Unseen::Channels);
    }
    let mut samples = if meaning == Some(COLOUR_TABLE) {
        let table = decoder.get_tag_u16_vec(Tag::ColorMap).map_err(from_tiff)?;
        Samples::Bytes(source.look_up(size, &table)?)
    } else {
        source.read(size, channels)?
    };
    if meaning == Some(WHITE_IS_ZERO) {
        invert_gray(&mut samples, channels);
    }
    if let (ColorType::YCbCr(_), Samples::Bytes(pixels)) = (color, &mut samples) {
        pixels
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .for_each(from_ycbcr);
    }
    if channels.alpha().is_some() && alpha_is_associated(&mut decoder) {
        separate_alpha(&mut samples, channels);
    }

    let profile = decoder.get_tag_u8_vec(Tag::IccProfile).ok();
    let orientation = decoder
        .find_tag_unsigned::<u16>(Tag::Orientation)
        .ok()
        .flatten()
        .unwrap_or(1);
    Ok(Decoded {
        pages: structure.pages,
        unseen,
        pixel_bits: u16::from(bits).saturating_mul(in_each_pixel),
        ..finish(
            FormatId::Tiff,
            size,
            channels,
            samples,
            profile,
            orientation,
            bits,
        )?
    })
}

type Reader<'a> = Decoder<Cursor<&'a [u8]>>;

fn extra_samples(decoder: &mut Reader) -> Option<u16> {
    let extra = decoder.find_tag_unsigned_vec::<u16>(Tag::ExtraSamples);
    extra.ok().flatten()?.first().copied()
}

fn has_alpha(decoder: &mut Reader) -> bool {
    matches!(extra_samples(decoder), Some(1 | 2))
}

/// Whether each colour is already multiplied by its alpha.
fn alpha_is_associated(decoder: &mut Reader) -> bool {
    extra_samples(decoder) == Some(1)
}

/// The channels as the decoder leaves them.
struct Source {
    raw: Vec<u8>,
    /// Channels of each pixel, also those that are not shown.
    samples: usize,
    bits: u8,
    /// Bytes of a row.
    row: usize,
    /// Bytes of each channel if they are one after another, instead of together in each pixel.
    plane: Option<usize>,
    format: SampleFormat,
}

impl Source {
    /// The channels that are shown, together in each pixel.
    fn read(mut self, size: [u32; 2], channels: Channels) -> Result<Samples, Error> {
        let bytes = usize::from(self.bits) / 8;
        let wanted = channels.count();
        if self.samples < wanted {
            return Err(failure(ErrorKind::Damaged, "channels are missing"));
        }
        if self.bits < 8 {
            if self.samples != 1 {
                return Err(failure(ErrorKind::Unsupported, "a few bits per channel"));
            }
            let most = (1_u32 << self.bits) - 1;
            let mut pixels = self.unpack(size)?;
            for value in &mut pixels {
                *value = (u32::from(*value) * 255 / most) as u8;
            }
            return Ok(Samples::Bytes(pixels));
        }
        // As it comes in almost every file.
        let together = self.plane.is_none() && self.samples == wanted;
        if together && self.format == SampleFormat::Uint && bytes <= 2 {
            self.raw
                .truncate(size[0] as usize * size[1] as usize * wanted * bytes);
            return Ok(if bytes == 1 {
                Samples::Bytes(self.raw)
            } else {
                Samples::Deep(self.raw)
            });
        }

        // Anything with more than 8 bits stays with 16, so that its profile finds them.
        let deep = bytes > 1;
        let count = size[0] as usize * size[1] as usize;
        let mut output = reserve(size, wanted * if deep { 2 } else { 1 })?;
        let read = reader(self.format, bytes)?;
        for channel in 0..wanted {
            let (start, step) = match self.plane {
                Some(plane) => (channel * plane, bytes),
                None => (channel * bytes, self.samples * bytes),
            };
            for pixel in 0..count {
                let place = start + pixel * step;
                let sample = self
                    .raw
                    .get(place..place + bytes)
                    .ok_or_else(|| failure(ErrorKind::Damaged, "pixels are missing"))?;
                let value = read(sample);
                let place = pixel * wanted + channel;
                if deep {
                    output[place * 2..place * 2 + 2].copy_from_slice(&value.to_ne_bytes());
                } else {
                    output[place] = (value >> 8) as u8;
                }
            }
        }
        Ok(if deep {
            Samples::Deep(output)
        } else {
            Samples::Bytes(output)
        })
    }

    /// The colours of a table: all its reds, then all its greens, then all its blues.
    fn look_up(self, size: [u32; 2], table: &[u16]) -> Result<Vec<u8>, Error> {
        if self.samples != 1 || self.bits > 8 {
            return Err(failure(ErrorKind::Unsupported, "a very long colour table"));
        }
        let colours = 1_usize << self.bits;
        if table.len() < colours * 3 {
            return Err(failure(ErrorKind::Damaged, "its colour table is cut"));
        }
        // Some programs write 8 bits where there should be 16.
        let shift = if table.iter().all(|value| *value < 256) {
            0
        } else {
            8
        };
        let indexes = if self.bits == 8 {
            self.raw
        } else {
            self.unpack(size)?
        };
        let mut output = reserve(size, 3)?;
        for (pixel, index) in output.as_chunks_mut::<3>().0.iter_mut().zip(indexes) {
            for (channel, value) in pixel.iter_mut().enumerate() {
                *value = (table[channel * colours + usize::from(index)] >> shift) as u8;
            }
        }
        Ok(output)
    }

    /// Gives a byte to each value of less than 8 bits. The first one is in the high bits.
    fn unpack(&self, size: [u32; 2]) -> Result<Vec<u8>, Error> {
        let mut output = reserve(size, 1)?;
        let bits = usize::from(self.bits);
        let mask = (1_u16 << bits) - 1;
        let rows = output.chunks_exact_mut(size[0] as usize);
        for (pixels, packed) in rows.zip(self.raw.chunks_exact(self.row.max(1))) {
            for (column, pixel) in pixels.iter_mut().enumerate() {
                let place = column * bits;
                let byte = |index: usize| u16::from(packed.get(index).copied().unwrap_or(0));
                let two = (byte(place / 8) << 8) | byte(place / 8 + 1);
                *pixel = ((two >> (16 - bits - place % 8)) & mask) as u8;
            }
        }
        Ok(output)
    }
}

/// How to turn a channel of this kind into 16 bits. One of 8 bits ends in the high ones.
fn reader(format: SampleFormat, bytes: usize) -> Result<fn(&[u8]) -> u16, Error> {
    Ok(match (format, bytes) {
        (SampleFormat::Uint, 1) => |sample| u16::from(sample[0]) << 8,
        (SampleFormat::Uint, 2) => |sample| u16::from_ne_bytes([sample[0], sample[1]]),
        // This computer keeps the high bits at the end.
        (SampleFormat::Uint, 4 | 8) => {
            |sample| u16::from_ne_bytes([sample[sample.len() - 2], sample[sample.len() - 1]])
        }
        (SampleFormat::Int, 1) => |sample| u16::from(sample[0] ^ 0x80) << 8,
        (SampleFormat::Int, 2) => |sample| u16::from_ne_bytes([sample[0], sample[1]]) ^ 0x8000,
        (SampleFormat::IEEEFP, 4) => |sample| {
            let value = f32::from_ne_bytes([sample[0], sample[1], sample[2], sample[3]]);
            (value.clamp(0.0, 1.0) * 65_535.0).round() as u16
        },
        (format, bytes) => {
            return Err(failure(
                ErrorKind::Unsupported,
                format!("{format:?} of {bytes} bytes"),
            ));
        }
    })
}

/// Changes the values of a channel, whatever its size.
fn change(samples: &mut Samples, pixel_change: impl Fn(&mut [u16]), count: usize) {
    let mut pixel = [0; 4];
    let pixel = &mut pixel[..count];
    match samples {
        Samples::Bytes(bytes) => {
            for bytes in bytes.chunks_exact_mut(count) {
                for (value, byte) in pixel.iter_mut().zip(&*bytes) {
                    *value = u16::from(*byte) * 257;
                }
                pixel_change(pixel);
                for (value, byte) in pixel.iter().zip(bytes) {
                    *byte = (*value >> 8) as u8;
                }
            }
        }
        Samples::Deep(bytes) => {
            for bytes in bytes.chunks_exact_mut(count * 2) {
                for (value, bytes) in pixel.iter_mut().zip(bytes.as_chunks::<2>().0) {
                    *value = u16::from_ne_bytes(*bytes);
                }
                pixel_change(pixel);
                for (value, bytes) in pixel.iter().zip(bytes.as_chunks_mut::<2>().0.iter_mut()) {
                    bytes.copy_from_slice(&value.to_ne_bytes());
                }
            }
        }
    }
}

fn invert_gray(samples: &mut Samples, channels: Channels) {
    change(samples, |pixel| pixel[0] = !pixel[0], channels.count());
}

/// Undoes the product of each colour with its alpha.
pub fn separate_alpha(samples: &mut Samples, channels: Channels) {
    let separate = |pixel: &mut [u16]| {
        if let [colours @ .., alpha] = pixel
            && *alpha > 0
        {
            for colour in colours {
                let whole = u32::from(*colour) * 65_535 / u32::from(*alpha);
                *colour = whole.min(65_535) as u16;
            }
        }
    };
    change(samples, separate, channels.count());
}

/// Brightness and two differences of colour, as JPEG has them.
fn from_ycbcr(pixel: &mut [u8; 3]) {
    let [y, cb, cr] = pixel.map(f32::from);
    let (cb, cr) = (cb - 128.0, cr - 128.0);
    pixel[0] = (y + 1.402 * cr).round() as u8;
    pixel[1] = (y - 0.344_136 * cb - 0.714_136 * cr).round() as u8;
    pixel[2] = (y + 1.772 * cb).round() as u8;
}

/// What the decoder does not say about the pages of a file.
struct Structure {
    order: ByteOrder,
    pages: u32,
    /// Where the first page says how its numbers are to be understood, and what it says.
    photometric: Option<(usize, u16)>,
    /// What the first page has besides its picture.
    unseen: Vec<Unseen>,
}

#[derive(Clone, Copy)]
pub enum ByteOrder {
    Little,
    Big,
}

impl ByteOrder {
    pub fn read(self, bytes: &[u8], place: usize, length: usize) -> Option<u64> {
        let bytes = bytes.get(place..place.checked_add(length)?)?;
        let join = |number: u64, byte: &u8| (number << 8) | u64::from(*byte);
        Some(match self {
            Self::Little => bytes.iter().rev().fold(0, join),
            Self::Big => bytes.iter().fold(0, join),
        })
    }

    fn write(self, value: u16) -> [u8; 2] {
        match self {
            Self::Little => value.to_le_bytes(),
            Self::Big => value.to_be_bytes(),
        }
    }
}

impl Structure {
    fn read(bytes: &[u8]) -> Option<Self> {
        let order = if bytes.starts_with(b"II") {
            ByteOrder::Little
        } else {
            ByteOrder::Big
        };
        let big = order.read(bytes, 2, 2)? == 43;
        // Sizes of the number of entries, of an entry and of a place in the file.
        let (count_size, entry_size, place_size) = if big { (8, 20, 8) } else { (2, 12, 4) };
        let mut next = order.read(bytes, if big { 8 } else { 4 }, place_size)?;
        let mut seen = HashSet::new();
        let mut photometric = None;
        let mut unseen = Vec::new();
        while next != 0 && seen.insert(next) {
            let start = usize::try_from(next).ok()?;
            let Some(count) = order.read(bytes, start, count_size) else {
                break;
            };
            let entries = start + count_size;
            let Some(end) = usize::try_from(count)
                .ok()
                .and_then(|count| count.checked_mul(entry_size))
                .and_then(|length| entries.checked_add(length))
            else {
                break;
            };
            if seen.len() == 1 {
                photometric = (entries..end)
                    .step_by(entry_size)
                    .map_while(|entry| Some((entry, order.read(bytes, entry, 2)?)))
                    .find(|(_, tag)| *tag == u64::from(PHOTOMETRIC))
                    .map(|(entry, _)| entry + entry_size - place_size)
                    .and_then(|place| Some((place, order.read(bytes, place, 2)? as u16)));
                unseen = Page {
                    bytes,
                    order,
                    entries: start,
                    big,
                }
                .unseen();
            }
            next = order.read(bytes, end, place_size).unwrap_or(0);
        }
        (!seen.is_empty()).then_some(Self {
            order,
            pages: seen.len() as u32,
            photometric,
            unseen,
        })
    }
}

/// The values of a picture of a file.
struct Page<'a> {
    bytes: &'a [u8],
    order: ByteOrder,
    /// Where they start, with how many they are.
    entries: usize,
    big: bool,
}

impl Page<'_> {
    /// The numbers of a value, up to a limit. Nothing if it is not there.
    fn numbers(&self, wanted: u16) -> Option<Vec<u64>> {
        const NUMBERS: usize = 1024;
        let (count_size, entry_size, place_size) = if self.big { (8, 20, 8) } else { (2, 12, 4) };
        let read = |place, length| self.order.read(self.bytes, place, length);
        let count = usize::try_from(read(self.entries, count_size)?).ok()?;
        let entry = (0..count)
            .map_while(|index| {
                let entry = self.entries + count_size + index.checked_mul(entry_size)?;
                Some((entry, read(entry, 2)?))
            })
            .find(|(_, tag)| *tag == u64::from(wanted))?
            .0;
        let size = match read(entry + 2, 2)? {
            3 => 2,
            4 | 13 => 4,
            16 | 18 => 8,
            // Only its length matters.
            _ => 1,
        };
        let count = usize::try_from(read(entry + 4, place_size)?).ok()?;
        let here = entry + 4 + place_size;
        let start = if count.checked_mul(size)? <= place_size {
            here
        } else {
            usize::try_from(read(here, place_size)?).ok()?
        };
        let numbers =
            (0..count.min(NUMBERS)).map_while(|index| read(start.checked_add(index * size)?, size));
        Some(numbers.collect())
    }

    fn unseen(&self) -> Vec<Unseen> {
        /// Where Photoshop keeps the layers. Its name comes before them, and has 36 bytes.
        const LAYERS: u16 = 37_724;
        const NAME: usize = 36;
        const OTHER_PICTURES: u16 = 330;
        let mut unseen = Vec::new();
        if self.numbers(LAYERS).is_some_and(|bytes| bytes.len() > NAME) {
            unseen.push(Unseen::Layers);
        }
        let others = self.numbers(OTHER_PICTURES).unwrap_or_default();
        let is_other = |place: &u64| {
            usize::try_from(*place).is_ok_and(|entries| {
                let other = Page { entries, ..*self };
                !other.is_smaller_copy()
            })
        };
        if others.iter().any(is_other) {
            unseen.push(Unseen::Pictures);
        }
        unseen
    }

    /// Whether it says that it is another one with less detail.
    fn is_smaller_copy(&self) -> bool {
        const KIND: u16 = 254;
        const OLD_KIND: u16 = 255;
        let first = |tag| self.numbers(tag)?.first().copied();
        first(KIND).is_some_and(|kind| kind & 1 == 1) || first(OLD_KIND) == Some(2)
    }
}

fn from_tiff(error: TiffError) -> Error {
    match error {
        TiffError::IoError(error) => error.into(),
        TiffError::UnsupportedError(error) => failure(ErrorKind::Unsupported, error),
        TiffError::LimitsExceeded => failure(ErrorKind::TooLarge, "its parts are too large"),
        error => failure(ErrorKind::Damaged, error),
    }
}
