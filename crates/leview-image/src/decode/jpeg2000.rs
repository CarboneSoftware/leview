//! JPEG 2000. Its decoder gives each channel apart, with any number of bits and maybe with another size.

use jpeg2k::{
    ColorSpace, CoreImageComp, DecodeLimits, DecodeParameters, Error as DecodeError, Image,
};
use leview_core::formats::FormatId;
use leview_core::limits::{IMAGE_SIDE, IMAGE_WORKER_BYTES, check_image_size};
use leview_core::picture::Size;
use leview_core::{Error, ErrorKind};

use super::{Decoded, Samples, finish, reserve};
use crate::{Channels, failure};

pub fn decode(bytes: &[u8]) -> Result<Decoded, Error> {
    // The size is checked before anything is reserved, as in every other format.
    let ([width, height], memory) =
        size(bytes).ok_or_else(|| failure(ErrorKind::Damaged, "no size"))?;
    check_image_size(width, height)?;
    // The decoder would refuse it too, but as it refuses a damaged one.
    const MOST: u64 = IMAGE_WORKER_BYTES as u64 / 2;
    if memory > MOST {
        return Err(failure(ErrorKind::TooLarge, format!("{memory} bytes")));
    }
    let limits = DecodeLimits::new()
        .max_image_size(IMAGE_SIDE, IMAGE_SIDE)
        .max_mem_alloc(MOST);
    // Without a part of the file there would be a picture with a part that is not in it.
    let parameters = DecodeParameters::new().strict(true).limits(limits);
    let image = Image::from_bytes_with(bytes, parameters).map_err(from_jpeg2000)?;

    let size = [image.width(), image.height()];
    let components = image.components();
    let mut colours: Vec<_> = components.iter().filter(|part| part.alpha == 0).collect();
    let mut alpha = components.iter().find(|part| part.alpha != 0);
    let is_ink = image.color_space() == ColorSpace::Cmyk && colours.len() >= 4;
    // Many programs do not say that the last channel is transparency.
    if alpha.is_none() && !is_ink && matches!(colours.len(), 2 | 4) {
        alpha = colours.pop();
    }
    let (channels, count) = match (colours.len(), alpha) {
        (0, _) => return Err(failure(ErrorKind::Damaged, "it has no colours")),
        (4.., _) if is_ink => (Channels::Cmyk, 4),
        (3.., None) => (Channels::Rgb, 3),
        (3.., Some(_)) => (Channels::Rgba, 3),
        (_, None) => (Channels::Gray, 1),
        (_, Some(_)) => (Channels::GrayAlpha, 1),
    };
    let mut parts = colours;
    parts.truncate(count);
    parts.extend(alpha.filter(|_| channels.alpha().is_some()));

    // Brightness and two differences of colour. Some files forget to say it, but not to make the last two smaller.
    let is_ycc = matches!(image.color_space(), ColorSpace::Sycc | ColorSpace::Eycc)
        || (image.color_space() == ColorSpace::Unknown && parts.len() >= 3 && {
            let [first, second, third] = [0, 1, 2].map(|index| (parts[index].dx, parts[index].dy));
            first == (1, 1) && second == third && second != first
        });
    let samples = together(&parts, size, is_ycc && count == 3)?;
    let bit_depth = parts.iter().map(|part| part.prec).max().unwrap_or(8);
    let profile = image.into_core_image().icc_profile_buf;
    finish(
        FormatId::Jpeg2000,
        size,
        channels,
        samples,
        Some(profile).filter(|profile| !profile.is_empty()),
        1,
        bit_depth.min(u8::MAX.into()) as u8,
    )
}

/// The size that the picture says it has, and the memory for the samples of its channels, of 32 bits each.
fn size(bytes: &[u8]) -> Option<(Size, u64)> {
    const START: &[u8] = b"\xFF\x4F\xFF\x51";
    let start = bytes.windows(START.len()).position(|part| part == START)?;
    let number = |place: usize| {
        let bytes = bytes.get(start + place..)?.first_chunk()?;
        Some(u32::from_be_bytes(*bytes))
    };
    let side = |end, first| number(end)?.checked_sub(number(first)?);
    let [width, height] = [side(8, 16)?, side(12, 20)?];
    let count = bytes.get(start + 40..)?.first_chunk()?;
    let count = usize::from(u16::from_be_bytes(*count));
    // Of each channel, its bits and how many pixels have one sample, across and down.
    let channels = bytes.get(start + 42..)?.get(..count * 3)?;
    let samples = channels
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[_, across, down]| {
            let [across, down] = [across, down].map(|step| u32::from(step.max(1)));
            u64::from(width.div_ceil(across)) * u64::from(height.div_ceil(down))
        });
    Some(([width, height], samples.sum::<u64>().checked_mul(4)?))
}

/// The channels of each pixel one after another, with 16 bits each.
fn together(parts: &[&CoreImageComp], size: Size, is_ycc: bool) -> Result<Samples, Error> {
    let [width, height] = size.map(|side| side as usize);
    let mut pixels = reserve(size, parts.len() * 2)?;
    for (channel, part) in parts.iter().enumerate() {
        let [columns, rows] = [part.w, part.h].map(|side| side as usize);
        if columns == 0 || rows == 0 || part.data.len() < columns * rows {
            return Err(failure(ErrorKind::Damaged, "pixels are missing"));
        }
        if !(1..=31).contains(&part.prec) {
            return Err(failure(ErrorKind::Unsupported, "an odd number of bits"));
        }
        let most = (1_i64 << part.prec) - 1;
        let lowest = if part.sgnd == 0 {
            0
        } else {
            -(1_i64 << (part.prec - 1))
        };
        for row in 0..height {
            // A channel can have a part of the pixels of the others.
            let from = &part.data[row * rows / height * columns..][..columns];
            for column in 0..width {
                let value = i64::from(from[column * columns / width]) - lowest;
                let value = value.clamp(0, most) * 65_535 / most;
                let place = ((row * width + column) * parts.len() + channel) * 2;
                pixels[place..place + 2].copy_from_slice(&(value as u16).to_ne_bytes());
            }
        }
    }
    if is_ycc {
        for pixel in pixels.chunks_exact_mut(parts.len() * 2) {
            let sample = |channel: usize| {
                f32::from(u16::from_ne_bytes([
                    pixel[channel * 2],
                    pixel[channel * 2 + 1],
                ]))
            };
            let (light, blue, red) = (sample(0), sample(1) - 32_768.0, sample(2) - 32_768.0);
            let colours = [
                light + 1.402 * red,
                light - 0.344_136 * blue - 0.714_136 * red,
                light + 1.772 * blue,
            ];
            for (sample, colour) in pixel.as_chunks_mut::<2>().0.iter_mut().zip(colours) {
                *sample = (colour.round() as u16).to_ne_bytes();
            }
        }
    }
    Ok(Samples::Deep(pixels))
}

fn from_jpeg2000(error: DecodeError) -> Error {
    let kind = match &error {
        DecodeError::Unsupported(_) => ErrorKind::Unsupported,
        _ => ErrorKind::Damaged,
    };
    failure(kind, error)
}
