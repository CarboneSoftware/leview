//! JPEG, directly with its decoder: through `image` a file that is cut looks whole and ink loses its
//! colour profile.

use leview_core::formats::FormatId;
use leview_core::{Error, ErrorKind};
use zune_jpeg::JpegDecoder;
use zune_jpeg::errors::DecodeErrors;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use super::{Decoded, Samples, finish, reserve};
use crate::{Channels, failure};

pub fn decode(bytes: &[u8]) -> Result<Decoded, Error> {
    decode_turned(bytes, None)
}

/// The same for a picture inside another file, which can say how to turn it.
pub fn decode_turned(bytes: &[u8], turn: Option<u16>) -> Result<Decoded, Error> {
    // The size has its own limits, which are checked before anything is reserved.
    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(usize::MAX)
        .set_max_height(usize::MAX);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    // It tells a file that ends too soon from a whole one.
    decoder.set_incremental_mode(true);
    decoder.decode_headers().map_err(from_jpeg)?;

    let info = decoder
        .info()
        .ok_or_else(|| failure(ErrorKind::Damaged, "it has no size"))?;
    let size = [info.width.into(), info.height.into()];
    let (channels, space) = match decoder.input_colorspace() {
        Some(ColorSpace::Luma) => (Channels::Gray, ColorSpace::Luma),
        Some(ColorSpace::CMYK | ColorSpace::YCCK) => (Channels::Cmyk, ColorSpace::CMYK),
        _ => (Channels::Rgb, ColorSpace::RGB),
    };
    decoder.set_options(options.jpeg_set_out_colorspace(space));
    let mut pixels = reserve(size, channels.count())?;
    if decoder.output_buffer_size() != Some(pixels.len()) {
        return Err(failure(ErrorKind::Unsupported, "an unexpected size"));
    }
    if let Err(error) = decoder.decode_into(&mut pixels) {
        // Only the mark of the end is missing, which some cameras forget.
        let complete =
            error.is_recoverable_eof() && decoder.decoded_scanlines() == Some(size[1] as usize);
        if !complete {
            return Err(from_jpeg(error));
        }
    }
    // Adobe writes how much ink is missing.
    if channels == Channels::Cmyk && adobe_wrote_it(bytes) {
        for ink in &mut pixels {
            *ink = !*ink;
        }
    }
    let orientation = decoder
        .exif()
        .and_then(|exif| image::metadata::Orientation::from_exif_chunk(exif))
        .map_or(1, |turn| turn.to_exif());
    finish(
        FormatId::Jpeg,
        size,
        channels,
        Samples::Bytes(pixels),
        decoder.icc_profile(),
        turn.unwrap_or(orientation.into()),
        8,
    )
}

/// Looks for the `Adobe` segment before the picture.
fn adobe_wrote_it(bytes: &[u8]) -> bool {
    const START_OF_SCAN: u8 = 0xDA;
    const APP14: u8 = 0xEE;
    let mut rest = bytes.get(2..).unwrap_or_default();
    while let [0xFF, marker, after @ ..] = rest {
        if *marker == 0xFF {
            // Filling.
            rest = &rest[1..];
            continue;
        }
        let [high, low, ..] = after else {
            return false;
        };
        if *marker == START_OF_SCAN {
            return false;
        }
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        let Some(segment) = after.get(2..length) else {
            return false;
        };
        if *marker == APP14 && segment.starts_with(b"Adobe") {
            return true;
        }
        rest = &after[length..];
    }
    false
}

fn from_jpeg(error: DecodeErrors) -> Error {
    let kind = match &error {
        DecodeErrors::Unsupported(_) => ErrorKind::Unsupported,
        DecodeErrors::LargeDimensions(_) => ErrorKind::TooLarge,
        _ => ErrorKind::Damaged,
    };
    failure(kind, format!("{error:?}"))
}
