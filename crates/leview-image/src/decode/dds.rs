//! DDS: the textures of games. The first picture is shown, at its full size.

use std::io::Cursor;

use dds::header::ParseOptions;
use dds::{Channels as Kind, ColorFormat, Decoder, DecodingError, ImageViewMut, Precision};
use leview_core::formats::FormatId;
use leview_core::limits::{IMAGE_WORKER_BYTES, check_image_size};
use leview_core::{Error, ErrorKind};

use super::{Decoded, Samples, finish, from_floats, reserve};
use crate::{Channels, colour, failure};

pub fn decode(bytes: &[u8]) -> Result<Decoded, Error> {
    let options = ParseOptions::new_permissive(Some(bytes.len() as u64));
    let mut decoder = Decoder::new_with_options(Cursor::new(bytes), &options).map_err(from_dds)?;
    decoder.options.memory_limit = IMAGE_WORKER_BYTES / 2;
    let whole = decoder.main_size();
    let size = [whole.width, whole.height];
    check_image_size(size[0], size[1])?;

    let native = decoder.native_color();
    let (channels, kind) = match native.channels {
        // With floating point it is converted like the colours.
        Kind::Grayscale if native.precision != Precision::F32 => (Channels::Gray, Kind::Grayscale),
        Kind::Grayscale | Kind::Rgb => (Channels::Rgb, Kind::Rgb),
        Kind::Alpha | Kind::Rgba => (Channels::Rgba, Kind::Rgba),
    };
    let color = ColorFormat::new(kind, native.precision);
    let mut pixels = reserve(size, usize::from(color.bytes_per_pixel()))?;
    let view = ImageViewMut::new(&mut pixels, whole, color)
        .ok_or_else(|| failure(ErrorKind::Internal, "an unexpected size"))?;
    decoder.read_surface(view).map_err(from_dds)?;
    let (samples, profile, bit_depth) = match native.precision {
        Precision::U8 => (Samples::Bytes(pixels), None, 8),
        Precision::U16 => (Samples::Deep(pixels), None, 16),
        // Those with floating point have more light than a screen.
        Precision::F32 => {
            let samples = from_floats(pixels, channels, false);
            (samples, colour::linear_profile(), 16)
        }
    };
    finish(
        FormatId::Dds,
        size,
        channels,
        samples,
        profile,
        1,
        bit_depth,
    )
}

fn from_dds(error: DecodingError) -> Error {
    let kind = match &error {
        DecodingError::MemoryLimitExceeded => ErrorKind::TooLarge,
        DecodingError::Format(_) => ErrorKind::Unsupported,
        _ => ErrorKind::Damaged,
    };
    failure(kind, error)
}
