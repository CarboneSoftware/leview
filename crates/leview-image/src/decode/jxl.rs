//! JPEG XL. Of an animation, only its first picture is shown.

use jxl_grid::OutOfMemory;
use jxl_oxide::color::{EnumColourEncoding, RenderingIntent};
use jxl_oxide::{AllocTracker, JxlImage};
use leview_core::formats::FormatId;
use leview_core::limits::{IMAGE_WORKER_BYTES, check_image_size};
use leview_core::{Error, ErrorKind};

use super::tiff::separate_alpha;
use super::{Decoded, Samples, finish, reserve};
use crate::{Channels, failure};

pub fn decode(bytes: &[u8]) -> Result<Decoded, Error> {
    let mut waiting = JxlImage::builder()
        .alloc_tracker(AllocTracker::with_limit(IMAGE_WORKER_BYTES / 2))
        .build_uninit();
    let read = waiting.feed_bytes(bytes).map_err(from_jpeg_xl)?;
    let jxl_oxide::InitializeResult::Initialized(mut image) =
        waiting.try_init().map_err(from_jpeg_xl)?
    else {
        return Err(failure(ErrorKind::Damaged, "it ends before its size"));
    };
    // Already upright.
    let size = [image.width(), image.height()];
    check_image_size(size[0], size[1])?;
    let format = image.pixel_format();
    if format.has_black() {
        image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    }
    // The first picture and no more of them.
    let mut rest = &bytes[read..];
    while image.num_loaded_keyframes() == 0 {
        const STEP: usize = 64 << 10;
        let next = &rest[..rest.len().min(STEP)];
        let read = image.feed_bytes(next).map_err(from_jpeg_xl)?;
        if read == 0 {
            // It would be drawn with a part missing.
            return Err(failure(ErrorKind::Damaged, "it is not whole"));
        }
        rest = &rest[read..];
    }
    let render = image.render_frame(0).map_err(from_jpeg_xl)?;
    let mut stream = render.stream();

    let channels = match (format.is_grayscale(), format.has_alpha()) {
        (true, false) => Channels::Gray,
        (true, true) => Channels::GrayAlpha,
        (false, false) => Channels::Rgb,
        (false, true) => Channels::Rgba,
    };
    if [stream.width(), stream.height()] != size || stream.channels() as usize != channels.count() {
        return Err(failure(ErrorKind::Unsupported, "its channels are odd"));
    }
    let bits = image.image_header().metadata.bit_depth.bits_per_sample();
    let mut samples = if bits > 8 {
        let mut pixels = reserve(size, channels.count() * 2)?;
        let mut row = vec![0_u16; size[0] as usize * channels.count()];
        for bytes in pixels.chunks_exact_mut(row.len() * 2) {
            stream.write_to_buffer(&mut row);
            for (sample, bytes) in row.iter().zip(bytes.as_chunks_mut::<2>().0) {
                *bytes = sample.to_ne_bytes();
            }
        }
        Samples::Deep(pixels)
    } else {
        let mut pixels = reserve(size, channels.count())?;
        stream.write_to_buffer(&mut pixels);
        Samples::Bytes(pixels)
    };
    let mut kinds = image.image_header().metadata.ec_info.iter();
    if kinds.find_map(|kind| kind.alpha_associated()) == Some(true) {
        separate_alpha(&mut samples, channels);
    }
    let profile = Some(image.rendered_icc());
    let bits = bits.min(u8::MAX.into()) as u8;
    finish(FormatId::Jxl, size, channels, samples, profile, 1, bits)
}

/// Its parts wrap the errors of the others.
fn from_jpeg_xl(error: Box<dyn std::error::Error + Send + Sync>) -> Error {
    let mut inner: Option<&(dyn std::error::Error + 'static)> = Some(&*error);
    while let Some(cause) = inner {
        if cause.is::<OutOfMemory>() {
            return failure(ErrorKind::TooLarge, error);
        }
        inner = cause.source();
    }
    failure(ErrorKind::Damaged, error)
}
