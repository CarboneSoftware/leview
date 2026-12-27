//! HEIC and AVIF, with libheif. It is the only decoder that is not written in Rust: it runs only in the image
//! worker, which cannot reach anything (decision 0005).

use leview_core::formats::FormatId;
use leview_core::limits::{IMAGE_PIXELS, IMAGE_WORKER_BYTES, check_image_size};
use leview_core::{Error, ErrorKind};
use libheif_rs::{
    ColorProfileNCLX, ColorSpace, DecodingOptions, HeifContext, HeifError, HeifErrorCode,
    HeifErrorSubCode, Image, ImageHandle, LibHeif, RgbChroma,
};

use super::tiff::separate_alpha;
use super::{Decoded, Samples, finish, reserve};
use crate::{Channels, colour, failure};

pub fn decode(bytes: &[u8], format: FormatId) -> Result<Decoded, Error> {
    let library = LibHeif::new();
    let context = open(bytes)?;
    let handle = context.primary_image_handle().map_err(from_heif)?;
    // The size once it is upright, which is how the library gives it.
    check_image_size(handle.width(), handle.height())?;

    let bit_depth = handle.luma_bits_per_pixel().max(8);
    let deep = bit_depth > 8;
    let (channels, chroma) = match (handle.has_alpha_channel(), deep) {
        (false, false) => (Channels::Rgb, RgbChroma::Rgb),
        (false, true) => (Channels::Rgb, RgbChroma::HdrRgbLe),
        (true, false) => (Channels::Rgba, RgbChroma::Rgba),
        (true, true) => (Channels::Rgba, RgbChroma::HdrRgbaLe),
    };
    let mut options = DecodingOptions::new()
        .ok_or_else(|| failure(ErrorKind::Internal, "libheif has no memory"))?;
    // Its colours are converted here, like those of every other format.
    options.set_output_image_nclx_profile_passthrough(true);
    options.set_autocorrect_broken_input(true);
    let image = library
        .decode(&handle, ColorSpace::Rgb(chroma), Some(options))
        .map_err(from_heif)?;

    let size = [image.width(), image.height()];
    let mut samples = copy(&image, size, channels, deep)?;
    if channels.alpha().is_some() && image.is_premultiplied_alpha() {
        separate_alpha(&mut samples, channels);
    }
    let profile = profile(&handle, &image);
    // It is already upright: what its EXIF says about that does not count.
    finish(format, size, channels, samples, profile, 1, bit_depth)
}

/// Reads the structure of a file, and none of its pixels.
fn open(bytes: &[u8]) -> Result<HeifContext<'_>, Error> {
    let mut context = HeifContext::new().map_err(from_heif)?;
    let mut limits = context.security_limits();
    limits.set_max_image_size_pixels(IMAGE_PIXELS);
    limits.set_max_memory_block_size(IMAGE_WORKER_BYTES as u64 / 2);
    limits.set_max_total_memory(IMAGE_WORKER_BYTES as u64 / 2);
    context.set_security_limits(&limits).map_err(from_heif)?;
    context.read_bytes(bytes).map_err(from_heif)?;
    Ok(context)
}

/// What a file says about its photo.
#[derive(Default)]
pub struct Blocks {
    /// With the four bytes that go before it.
    pub exif: Option<Vec<u8>>,
    pub xmp: Option<Vec<u8>>,
    /// It has another block that is too long.
    pub is_partial: bool,
}

pub fn metadata(bytes: &[u8]) -> Result<Blocks, Error> {
    /// More than any photo has.
    const BYTES: usize = 1 << 20;
    const BLOCKS: usize = 32;
    let context = open(bytes)?;
    let handle = context.primary_image_handle().map_err(from_heif)?;
    let mut ids = [0; BLOCKS];
    let count = handle.metadata_block_ids(&mut ids, 0);
    let mut blocks = Blocks::default();
    for id in ids.into_iter().take(count) {
        if handle.metadata_size(id) > BYTES {
            blocks.is_partial = true;
            continue;
        }
        let is_exif = handle.metadata_type(id) == Some("Exif");
        let is_xmp = handle.metadata_content_type(id) == Some("application/rdf+xml");
        if is_exif {
            blocks.exif = blocks.exif.or(handle.metadata(id).ok());
        } else if is_xmp {
            blocks.xmp = blocks.xmp.or(handle.metadata(id).ok());
        }
    }
    Ok(blocks)
}

/// The pixels, without what the library leaves between rows and with the values of 10 or 12 bits spread over 16.
fn copy(image: &Image, size: [u32; 2], channels: Channels, deep: bool) -> Result<Samples, Error> {
    let planes = image.planes();
    let plane = planes
        .interleaved
        .ok_or_else(|| failure(ErrorKind::Internal, "its channels are not together"))?;
    let pixel_bytes = channels.count() * if deep { 2 } else { 1 };
    let mut pixels = reserve(size, pixel_bytes)?;
    let row_bytes = size[0] as usize * pixel_bytes;
    if plane.stride < row_bytes || plane.data.len() < plane.stride * (size[1] as usize) {
        return Err(failure(ErrorKind::Damaged, "pixels are missing"));
    }
    for (row, from) in pixels
        .chunks_exact_mut(row_bytes)
        .zip(plane.data.chunks(plane.stride))
    {
        row.copy_from_slice(&from[..row_bytes]);
    }
    if !deep {
        return Ok(Samples::Bytes(pixels));
    }
    let most = (1_u32 << u32::from(plane.bits_per_pixel).clamp(1, 16)) - 1;
    for sample in pixels.as_chunks_mut::<2>().0 {
        let value = u32::from(u16::from_le_bytes(*sample)).min(most);
        *sample = ((value * 65_535 / most) as u16).to_ne_bytes();
    }
    Ok(Samples::Deep(pixels))
}

/// The colour profile of the file, or one made from the numbers that say its colours.
fn profile(handle: &ImageHandle, image: &Image) -> Option<Vec<u8>> {
    let whole = handle
        .color_profile_raw()
        .map(|profile| profile.data)
        .filter(|profile| !profile.is_empty());
    whole.or_else(|| {
        let numbers: ColorProfileNCLX =
            handle.color_profile_nclx().or(image.color_profile_nclx())?;
        colour::profile_of_numbers(
            numbers.color_primaries() as u8,
            numbers.transfer_characteristics() as u8,
        )
    })
}

fn from_heif(error: HeifError) -> Error {
    let kind = match (error.code, error.sub_code) {
        (HeifErrorCode::MemoryAllocationError, _)
        | (_, HeifErrorSubCode::SecurityLimitExceeded) => ErrorKind::TooLarge,
        (HeifErrorCode::UnsupportedFeature | HeifErrorCode::UnsupportedFileType, _) => {
            ErrorKind::Unsupported
        }
        _ => ErrorKind::Damaged,
    };
    failure(kind, error)
}
