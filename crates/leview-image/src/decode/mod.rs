//! Reads the pixels of an image file. Its contents can be anything: nothing here trusts them.

mod dds;
pub mod heif;
mod ico;
mod jpeg;
mod jpeg2000;
mod jxl;
#[cfg(test)]
mod new_tests;
mod raw;
mod svg;
#[cfg(test)]
mod tests;
mod tiff;

use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};

use image::codecs::bmp::BmpDecoder;
use image::codecs::gif::GifDecoder;
use image::codecs::hdr::HdrDecoder;
use image::codecs::openexr::OpenExrDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::pnm::PnmDecoder;
use image::codecs::qoi::QoiDecoder;
use image::codecs::tga::TgaDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::LoopCount;
use image::{AnimationDecoder, ColorType, ExtendedColorType, ImageDecoder, ImageError};
use leview_core::formats::{self, FormatId, HEAD_BYTES};
use leview_core::ipc::Unseen;
use leview_core::limits::{IMAGE_WORKER_BYTES, check_image_size};
use leview_core::picture::Size;
use leview_core::{Error, ErrorKind};

pub use svg::Drawing;

use crate::render::Picture;
use crate::{Channels, colour, failure};

/// A file that could be read.
pub struct Decoded {
    pub format: FormatId,
    pub picture: Picture,
    /// Bits of each channel in the file.
    pub bit_depth: u8,
    /// Bits of each pixel in the file, with all its channels. Those of a colour table are the ones of its places.
    pub pixel_bits: u16,
    pub pages: u32,
    pub animated: bool,
    /// What it has and is not in the picture.
    pub unseen: Vec<Unseen>,
}

/// Reads the first picture of a file. `extension` only helps to explain an error.
pub fn decode(bytes: &[u8], extension: &str) -> Result<Decoded, Error> {
    let head = &bytes[..bytes.len().min(HEAD_BYTES)];
    let format = formats::identify(head, extension)
        .map_err(|kind| failure(kind, "its first bytes are of no known format"))?
        .id;
    let file = Cursor::new(bytes);
    // Some broken files make a decoder panic. That is one more way to say that they are damaged.
    catch_unwind(AssertUnwindSafe(|| match format {
        FormatId::Jpeg => jpeg::decode(bytes),
        FormatId::Png => png(bytes),
        FormatId::Gif => gif(bytes),
        FormatId::Webp => webp(bytes),
        FormatId::Bmp => {
            let decoder = BmpDecoder::new(Cursor::new(bytes)).map_err(from_image)?;
            let picture = still(FormatId::Bmp, decoder)?;
            Ok(Decoded {
                pixel_bits: bitmap_bits(&bytes[BITMAP_HEADER..]).unwrap_or(picture.pixel_bits),
                ..picture
            })
        }
        FormatId::Tiff => tiff::decode(bytes),
        FormatId::Ico => ico::decode(bytes),
        FormatId::Heic | FormatId::Avif => heif::decode(bytes, format),
        FormatId::Svg => svg::decode(bytes),
        FormatId::Raw => raw::decode(bytes),
        FormatId::Jxl => jxl::decode(bytes),
        FormatId::Jpeg2000 => jpeg2000::decode(bytes),
        FormatId::Tga => still(format, TgaDecoder::new(file).map_err(from_image)?),
        FormatId::Dds => dds::decode(bytes),
        FormatId::Exr => still(format, OpenExrDecoder::new(file).map_err(from_image)?),
        FormatId::Hdr => still(format, HdrDecoder::new(file).map_err(from_image)?),
        FormatId::Qoi => still(format, QoiDecoder::new(file).map_err(from_image)?),
        FormatId::Pnm => still(format, PnmDecoder::new(file).map_err(from_image)?),
        _ => Err(failure(ErrorKind::Unsupported, "it is not an image")),
    }))
    .unwrap_or_else(|panic| {
        let text = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("no text");
        Err(failure(ErrorKind::Damaged, format!("panic: {text}")))
    })
}

fn png(bytes: &[u8]) -> Result<Decoded, Error> {
    let decoder = PngDecoder::with_limits(Cursor::new(bytes), limits()).map_err(from_image)?;
    let animated = decoder.is_apng().unwrap_or(false);
    let picture = still(FormatId::Png, decoder)?;
    // The first part of every PNG says it.
    let pixel_bits = match bytes.get(24..26) {
        Some([bits, kind]) => {
            u16::from(*bits)
                * match kind {
                    2 => 3,
                    4 => 2,
                    6 => 4,
                    _ => 1,
                }
        }
        _ => picture.pixel_bits,
    };
    Ok(Decoded {
        animated,
        pixel_bits,
        ..picture
    })
}

/// Bytes of a BMP before the header of its bitmap.
const BITMAP_HEADER: usize = 14;

/// The bits of each pixel, by the header of a bitmap. The one of 12 bytes has smaller numbers.
fn bitmap_bits(bitmap: &[u8]) -> Option<u16> {
    let place = if bitmap.first() == Some(&12) { 10 } else { 14 };
    let bits = u16::from_le_bytes(*bitmap.get(place..)?.first_chunk()?);
    (bits > 0).then_some(bits)
}

fn gif(bytes: &[u8]) -> Result<Decoded, Error> {
    let decoder = GifDecoder::new(Cursor::new(bytes)).map_err(from_image)?;
    let picture = still(FormatId::Gif, decoder)?;
    let mut options = ::gif::DecodeOptions::new();
    options.skip_frame_decoding(true);
    let mut frames = options
        .read_info(Cursor::new(bytes))
        .map_err(|error| failure(ErrorKind::Damaged, error))?;
    // What comes after the first frame does not matter to show it.
    let mut another = || matches!(frames.read_next_frame(), Ok(Some(_)));
    // The most that its colour tables can have.
    Ok(Decoded {
        pixel_bits: 8,
        animated: another() && another(),
        ..picture
    })
}

fn webp(bytes: &[u8]) -> Result<Decoded, Error> {
    let decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(from_image)?;
    let animated = decoder.has_animation();
    Ok(Decoded {
        animated,
        ..still(FormatId::Webp, decoder)?
    })
}

/// The frames of a file, one after another: only the last one is in memory.
pub struct Frames<'a> {
    frames: image::Frames<'a>,
    profile: Option<Vec<u8>>,
    orientation: u16,
    /// How many times the file says that it plays. Nothing if it never ends.
    pub times: Option<u32>,
}

/// Starts to read an animation from its beginning. A broken file may make it panic, also later.
pub fn frames(bytes: &[u8], format: FormatId) -> Result<Frames<'_>, Error> {
    let bytes = Cursor::new(bytes);
    match format {
        FormatId::Gif => all_frames(GifDecoder::new(bytes).map_err(from_image)?, Ok),
        FormatId::Webp => all_frames(WebPDecoder::new(bytes).map_err(from_image)?, |webp| {
            Ok(webp)
        }),
        FormatId::Png => {
            let decoder = PngDecoder::with_limits(bytes, limits()).map_err(from_image)?;
            all_frames(decoder, |png| png.apng().map_err(from_image))
        }
        _ => Err(failure(ErrorKind::Internal, "it has only one picture")),
    }
}

fn all_frames<'a, D: ImageDecoder, A: AnimationDecoder<'a>>(
    mut decoder: D,
    animated: impl FnOnce(D) -> Result<A, Error>,
) -> Result<Frames<'a>, Error> {
    let (width, height) = decoder.dimensions();
    check_image_size(width, height)?;
    decoder.set_limits(limits()).map_err(from_image)?;
    let profile = decoder.icc_profile().ok().flatten();
    let orientation = decoder.orientation().map_or(1, |turn| turn.to_exif());
    let decoder = animated(decoder)?;
    Ok(Frames {
        profile,
        orientation: orientation.into(),
        times: match decoder.loop_count() {
            LoopCount::Infinite => None,
            LoopCount::Finite(times) => Some(times.get()),
        },
        frames: decoder.into_frames(),
    })
}

impl Frames<'_> {
    /// Only the picture of the frame with that number, without preparing those before it.
    pub fn picture(mut self, index: u32) -> Result<Picture, Error> {
        let frame = self
            .frames
            .nth(index as usize)
            .ok_or_else(|| failure(ErrorKind::Damaged, "it has not that many frames"))?
            .map_err(from_image)?;
        self.prepared(frame.into_buffer())
    }

    fn prepared(&self, pixels: image::RgbaImage) -> Result<Picture, Error> {
        let size = pixels.dimensions().into();
        let profile = self.profile.as_deref();
        Picture::new(
            size,
            Channels::Rgba,
            pixels.into_raw(),
            profile,
            self.orientation,
        )
    }
}

/// A frame, and the milliseconds that it stays.
impl Iterator for Frames<'_> {
    type Item = Result<(Picture, u32), Error>;

    fn next(&mut self) -> Option<Self::Item> {
        let frame = match self.frames.next()? {
            Ok(frame) => frame,
            Err(error) => return Some(Err(from_image(error))),
        };
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let picture = self.prepared(frame.into_buffer());
        Some(picture.map(|picture| (picture, numerator / denominator.max(1))))
    }
}

/// Reads one picture with a decoder of the `image` library.
fn still(format: FormatId, mut decoder: impl ImageDecoder) -> Result<Decoded, Error> {
    let size = decoder.dimensions().into();
    // It cannot reserve anything before this.
    let color = decoder.color_type();
    let mut pixels = reserve(size, color.bytes_per_pixel().into())?;
    decoder.set_limits(limits()).map_err(from_image)?;
    let bit_depth = bits_per_channel(decoder.original_color_type());
    // Information that cannot be read is as if it were not there.
    let profile = decoder.icc_profile().ok().flatten();
    let orientation = decoder.orientation().map_or(1, |turn| turn.to_exif());
    decoder.read_image(&mut pixels).map_err(from_image)?;
    if format == FormatId::Tga && color == ColorType::Rgba8 {
        show_forgotten_alpha(&mut pixels);
    }

    let (channels, deep) = match color {
        ColorType::L8 => (Channels::Gray, false),
        ColorType::La8 => (Channels::GrayAlpha, false),
        ColorType::Rgb8 => (Channels::Rgb, false),
        ColorType::Rgba8 => (Channels::Rgba, false),
        ColorType::L16 => (Channels::Gray, true),
        ColorType::La16 => (Channels::GrayAlpha, true),
        ColorType::Rgb16 => (Channels::Rgb, true),
        ColorType::Rgba16 => (Channels::Rgba, true),
        ColorType::Rgb32F | ColorType::Rgba32F => {
            let channels = if color == ColorType::Rgb32F {
                Channels::Rgb
            } else {
                Channels::Rgba
            };
            let samples = from_floats(pixels, channels, format == FormatId::Exr);
            let profile = profile.or_else(colour::linear_profile);
            return finish(format, size, channels, samples, profile, 1, bit_depth);
        }
        other => return Err(failure(ErrorKind::Unsupported, format!("{other:?}"))),
    };
    finish(
        format,
        size,
        channels,
        if deep {
            Samples::Deep(pixels)
        } else {
            Samples::Bytes(pixels)
        },
        profile,
        orientation.into(),
        bit_depth,
    )
}

/// Some programs leave the transparency of every pixel at zero, without meaning that nothing is to be seen.
fn show_forgotten_alpha(pixels: &mut [u8]) {
    let pixels = pixels.as_chunks_mut::<4>().0;
    if pixels.iter().all(|pixel| pixel[3] == 0) {
        for pixel in pixels {
            pixel[3] = 255;
        }
    }
}

/// Samples of 32 bits with floating point, in the byte order of this computer. More light than the screen has is
/// white. `is_associated` says whether each colour is already multiplied by its alpha.
fn from_floats(mut pixels: Vec<u8>, channels: Channels, is_associated: bool) -> Samples {
    let count = channels.count();
    let samples = pixels.len() / 4;
    let mut pixel = [0.0; 4];
    for start in (0..samples).step_by(count) {
        for (channel, value) in pixel[..count].iter_mut().enumerate() {
            let place = (start + channel) * 4;
            let bytes = pixels[place..place + 4].try_into().unwrap_or_default();
            *value = f32::from_ne_bytes(bytes);
        }
        if let Some(alpha) = channels.alpha()
            && is_associated
            && pixel[alpha] > 0.0
        {
            let part = pixel[alpha];
            pixel[..alpha].iter_mut().for_each(|value| *value /= part);
        }
        for (channel, value) in pixel[..count].iter().enumerate() {
            let place = (start + channel) * 2;
            let value = (value.clamp(0.0, 1.0) * 65_535.0).round() as u16;
            pixels[place..place + 2].copy_from_slice(&value.to_ne_bytes());
        }
    }
    pixels.truncate(samples * 2);
    pixels.shrink_to_fit();
    Samples::Deep(pixels)
}

/// The channels of a picture, one after another.
enum Samples {
    Bytes(Vec<u8>),
    /// Of 16 bits, in the byte order of this computer.
    Deep(Vec<u8>),
}

/// Makes a still picture of one page, with 8 bits per channel.
fn finish(
    format: FormatId,
    size: Size,
    channels: Channels,
    samples: Samples,
    profile: Option<Vec<u8>>,
    orientation: u16,
    bit_depth: u8,
) -> Result<Decoded, Error> {
    let (pixels, profile) = match samples {
        Samples::Bytes(pixels) => (pixels, profile),
        Samples::Deep(mut pixels) => {
            let converted = colour::convert_deep(channels, profile.as_deref(), &mut pixels);
            for index in 0..pixels.len() / 2 {
                let sample = u16::from_ne_bytes([pixels[index * 2], pixels[index * 2 + 1]]);
                pixels[index] = ((u32::from(sample) * 255 + 32_895) >> 16) as u8;
            }
            pixels.truncate(pixels.len() / 2);
            pixels.shrink_to_fit();
            (pixels, profile.filter(|_| !converted))
        }
    };
    Ok(Decoded {
        format,
        picture: Picture::new(size, channels, pixels, profile.as_deref(), orientation)?,
        bit_depth,
        pixel_bits: u16::from(bit_depth) * channels.count() as u16,
        pages: 1,
        animated: false,
        unseen: Vec::new(),
    })
}

/// Memory for the pixels of a file, once its size has been checked.
fn reserve([width, height]: Size, pixel_bytes: usize) -> Result<Vec<u8>, Error> {
    check_image_size(width, height)?;
    let length = width as usize * height as usize * pixel_bytes;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(length)
        .map_err(|error| failure(ErrorKind::TooLarge, error))?;
    pixels.resize(length, 0);
    Ok(pixels)
}

/// For the decoders that reserve memory by themselves.
fn limits() -> image::Limits {
    let mut limits = image::Limits::no_limits();
    limits.max_alloc = Some(IMAGE_WORKER_BYTES as u64 / 2);
    limits
}

fn bits_per_channel(color: ExtendedColorType) -> u8 {
    let bits = color.bits_per_pixel() / u16::from(color.channel_count()).max(1);
    bits.try_into().unwrap_or(u8::MAX)
}

fn from_image(error: ImageError) -> Error {
    match error {
        ImageError::IoError(error) => error.into(),
        ImageError::Unsupported(error) => failure(ErrorKind::Unsupported, error),
        ImageError::Limits(error) => failure(ErrorKind::TooLarge, error),
        error => failure(ErrorKind::Damaged, error),
    }
}
