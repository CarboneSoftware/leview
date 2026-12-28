//! Reads, edits and writes images. It runs in the image, export and print workers. Only [`compose`], which reads no file, is
//! also for the UI process.

mod animate;
mod colour;
pub mod compose;
mod decode;
mod encode;
mod export;
mod metadata;
mod print;
mod render;
mod song;
mod worker;

pub use export::run as run_export;
pub use print::run as run_print;
pub use worker::run;

use leview_core::ErrorKind;

/// The channels of each pixel, of 8 bits and in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Channels {
    Gray,
    GrayAlpha,
    Rgb,
    Rgba,
    /// Ink: 0 is none, as in a colour profile.
    Cmyk,
}

impl Channels {
    fn count(self) -> usize {
        match self {
            Self::Gray => 1,
            Self::GrayAlpha => 2,
            Self::Rgb => 3,
            Self::Rgba | Self::Cmyk => 4,
        }
    }

    fn alpha(self) -> Option<usize> {
        match self {
            Self::GrayAlpha => Some(1),
            Self::Rgba => Some(3),
            Self::Gray | Self::Rgb | Self::Cmyk => None,
        }
    }
}

/// Shows the kind of an error of a decoder as the text of the trace.
fn failure(kind: ErrorKind, error: impl std::fmt::Display) -> leview_core::Error {
    leview_core::Error::new(kind, error)
}
