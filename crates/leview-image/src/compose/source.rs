//! The pixels of the image that is being edited, and smaller versions of them.

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use leview_core::edit::Affine;
use leview_core::picture::{self, Size};
use leview_core::{Error, ErrorKind};

use super::{LOST, room};
use crate::failure;

/// No screen needs a version whose longest side is smaller than this.
const SMALLEST: u32 = 512;

/// Who has the pixels.
type Bytes<'a> = Box<dyn AsRef<[u8]> + Send + Sync + 'a>;

/// The image as it was opened: blue, green, red and alpha, upright and without space between rows.
pub struct Source<'a> {
    original: Level<'a>,
    /// Each one is half of the one before it.
    smaller: Vec<Level<'a>>,
    is_transparent: bool,
}

pub(super) struct Level<'a> {
    pub size: Size,
    bytes: Bytes<'a>,
}

impl Level<'_> {
    pub fn bytes(&self) -> &[u8] {
        (*self.bytes).as_ref()
    }

    /// Where each of its points is in the original.
    pub fn to_original(&self, original: Size) -> Affine {
        Affine::scale([0, 1].map(|axis| f64::from(original[axis]) / f64::from(self.size[axis])))
    }
}

impl<'a> Source<'a> {
    /// `is_transparent` if something can be seen through it.
    pub fn new(
        bytes: impl AsRef<[u8]> + Send + Sync + 'a,
        size: Size,
        is_transparent: bool,
    ) -> Result<Self, Error> {
        if size.contains(&0) || bytes.as_ref().len() != picture::byte_length(size) {
            return Err(failure(ErrorKind::Internal, "pixels are missing"));
        }
        Ok(Self {
            original: Level {
                size,
                bytes: Box::new(bytes),
            },
            smaller: Vec::new(),
            is_transparent,
        })
    }

    /// Adds the smaller versions, with which it is drawn in time when it is seen smaller than it is. They take a third of
    /// the memory of the original.
    pub fn with_smaller(mut self) -> Result<Self, Error> {
        loop {
            let last = self.smaller.last().unwrap_or(&self.original);
            if last
                .size
                .into_iter()
                .max()
                .is_none_or(|side| side <= SMALLEST)
            {
                return Ok(self);
            }
            let half = halved(last, self.is_transparent)?;
            self.smaller.push(half);
        }
    }

    pub fn size(&self) -> Size {
        self.original.size
    }

    pub fn is_transparent(&self) -> bool {
        self.is_transparent
    }

    pub(super) fn original(&self) -> &Level<'a> {
        &self.original
    }

    /// The smallest version that has at least as many pixels as what is drawn, which is so many times the original.
    pub(super) fn level(&self, times: f64) -> &Level<'a> {
        let has_enough = |level: &&Level| {
            (0..2).all(|axis| {
                let wanted = f64::from(self.original.size[axis]) * times;
                f64::from(level.size[axis]) >= wanted * (1.0 - LOST) - 0.5
            })
        };
        let enough = self.smaller.iter().rev().find(has_enough);
        enough.unwrap_or(&self.original)
    }
}

/// Each pixel is what four of the other one have in common.
fn halved(level: &Level, is_transparent: bool) -> Result<Level<'static>, Error> {
    let internal = |error: &dyn std::fmt::Display| failure(ErrorKind::Internal, error);
    let [width, height] = level.size;
    let size = level.size.map(|side| side.div_ceil(2));
    let whole = ImageRef::new(width, height, level.bytes(), PixelType::U8x4)
        .map_err(|error| internal(&error))?;
    let mut half = Image::from_vec_u8(size[0], size[1], room(size)?, PixelType::U8x4)
        .map_err(|error| internal(&error))?;
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Box))
        .use_alpha(is_transparent);
    Resizer::new()
        .resize(&whole, &mut half, &options)
        .map_err(|error| internal(&error))?;
    Ok(Level {
        size,
        bytes: Box::new(half.into_vec()),
    })
}
