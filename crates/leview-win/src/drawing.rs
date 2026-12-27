//! Direct2D without a window, for what is drawn over and with an edited picture (decision 0006). It draws with the
//! processor and never with the graphics card, for two reasons: the worker that saves is in a sandbox that has no access to
//! the card, and two cards do not draw exactly the same, so the file would not be what the user has seen.

use std::ffi::c_void;
use std::{io, ptr};

use leview_core::edit::Affine;
use leview_core::picture::{self, PIXEL_BYTES, Size};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_PROPERTIES1, D2D1_FACTORY_TYPE_MULTI_THREADED, D2D1_INTERPOLATION_MODE_CUBIC,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1CreateFactory,
    ID2D1DeviceContext, ID2D1Factory1,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory, WICBitmapCacheOnLoad, WICRect,
};
use windows::core::{HRESULT, Interface};
use windows_numerics::Matrix3x2;

/// `WINCODEC_SDK_VERSION2` of `wincodec.h`.
const IMAGING_VERSION: u32 = 0x237;
/// With it, a unit of Direct2D is a pixel.
const DPI: f32 = 96.0;

const FORMAT: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT {
    format: DXGI_FORMAT_B8G8R8A8_UNORM,
    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
};

#[link(name = "windowscodecs")]
unsafe extern "system" {
    /// What `CoCreateInstance` ends up calling. It does without COM, which the sandbox does not let work.
    fn WICCreateImagingFactory_Proxy(version: u32, factory: *mut *mut c_void) -> HRESULT;
}

/// How the pixels that fall between those of the picture are worked out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// For a picture that is drawn smaller, up to half its size.
    Smaller,
    /// For one with its own size, or larger. It keeps the edges sharp.
    Sharp,
    /// The fastest one, for a picture that is about to change again. It is softer.
    Rough,
}

/// Pixels of blue, green, red and alpha, with the colours already multiplied by the alpha and no space between rows.
#[derive(Clone, Copy)]
pub struct Image<'a> {
    pub bytes: &'a [u8],
    pub size: Size,
}

/// Where a drawing goes.
pub struct Target<'a> {
    /// Of all that is drawn.
    pub size: Size,
    /// What is written of it: left, top, width and height.
    pub part: [u32; 4],
    pub out: &'a mut [u8],
    /// The bytes from the start of a row of `out` to that of the next one.
    pub row: usize,
}

/// Draws in memory. Making one takes some milliseconds.
pub struct Painter {
    imaging: IWICImagingFactory,
    drawing: ID2D1Factory1,
    /// The last place where something was drawn, which is usually good for the next one.
    paper: Option<Paper>,
}

struct Paper {
    size: Size,
    bitmap: IWICBitmap,
    context: ID2D1DeviceContext,
}

// SAFETY: the factory of Direct2D was asked to work with several threads, and all that it makes does as well. The objects
// of the imaging library do so always. A `Painter` is used by one thread at a time.
unsafe impl Send for Painter {}

impl Painter {
    pub fn new() -> io::Result<Self> {
        let mut imaging = ptr::null_mut();
        // SAFETY: the address is that of a pointer of ours. If the call works, there is an object in it that is ours.
        let imaging = unsafe {
            WICCreateImagingFactory_Proxy(IMAGING_VERSION, &mut imaging).ok()?;
            IWICImagingFactory::from_raw(imaging)
        };
        // SAFETY: it takes no memory of ours.
        let drawing = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)? };
        Ok(Self {
            imaging,
            drawing,
            paper: None,
        })
    }

    /// Draws `image` where `place` puts it, over nothing. The colours are left multiplied by the alpha.
    ///
    /// The same `image`, `place` and [`Target::size`] always give the same bytes, whatever the part is.
    pub fn draw(
        &mut self,
        image: Image,
        place: &Affine,
        filter: Filter,
        target: Target,
    ) -> io::Result<()> {
        let Target {
            size,
            part,
            out,
            row,
        } = target;
        let [left, top, columns, rows] = part;
        let width = columns as usize * PIXEL_BYTES;
        let is_inside = |start: u32, length: u32, side: u32| {
            start.checked_add(length).is_some_and(|end| end <= side)
        };
        let needed = (rows as usize)
            .checked_sub(1)
            .map(|rows| rows * row + width);
        if image.bytes.len() != picture::byte_length(image.size)
            || image.bytes.is_empty()
            || row < width
            || width == 0
            || !is_inside(left, columns, size[0])
            || !is_inside(top, rows, size[1])
            || needed.is_none_or(|needed| out.len() < needed)
        {
            let error = io::Error::new(io::ErrorKind::InvalidInput, "pixels are missing");
            return Err(error);
        }
        let Paper {
            bitmap, context, ..
        } = self.paper(size)?;
        let [[a, b], [c, d]] = place.turn.map(|row| row.map(|value| value as f32));
        let [e, f] = place.shift.map(|value| value as f32);
        // Direct2D multiplies the point by the left.
        let matrix = Matrix3x2 {
            M11: a,
            M12: c,
            M21: b,
            M22: d,
            M31: e,
            M32: f,
        };
        let filter = match filter {
            Filter::Smaller => D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR,
            Filter::Sharp => D2D1_INTERPOLATION_MODE_CUBIC,
            Filter::Rough => D2D1_INTERPOLATION_MODE_LINEAR,
        };
        let properties = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: FORMAT,
            dpiX: DPI,
            dpiY: DPI,
            ..Default::default()
        };
        let part = WICRect {
            X: left as i32,
            Y: top as i32,
            Width: columns as i32,
            Height: rows as i32,
        };
        // SAFETY: the image has as many bytes as its size says, which was checked, and Direct2D copies them. The matrix
        // and the properties live until the calls return.
        unsafe {
            let picture = context.CreateBitmap(
                D2D_SIZE_U {
                    width: image.size[0],
                    height: image.size[1],
                },
                Some(image.bytes.as_ptr().cast()),
                image.size[0] * PIXEL_BYTES as u32,
                &properties,
            )?;
            context.BeginDraw();
            context.Clear(None);
            context.SetTransform(&matrix);
            context.DrawBitmap(&picture, None, 1.0, filter, None, None);
            context.EndDraw(None, None)?;
            // It writes only in the slice, whose length it gets.
            bitmap.CopyPixels(&part, row as u32, out)?;
        }
        Ok(())
    }

    fn paper(&mut self, size: Size) -> io::Result<&Paper> {
        if self.paper.as_ref().is_none_or(|paper| paper.size != size) {
            self.paper = None;
            let properties = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: FORMAT,
                dpiX: DPI,
                dpiY: DPI,
                ..Default::default()
            };
            // SAFETY: the properties live until the call returns, and the target keeps the bitmap alive.
            let (bitmap, context) = unsafe {
                let bitmap = self.imaging.CreateBitmap(
                    size[0],
                    size[1],
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapCacheOnLoad,
                )?;
                let target = self
                    .drawing
                    .CreateWicBitmapRenderTarget(&bitmap, &properties)?;
                (bitmap, target.cast()?)
            };
            self.paper = Some(Paper {
                size,
                bitmap,
                context,
            });
        }
        self.paper
            .as_ref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// A picture of 64 x 48 in which every pixel is different.
    pub fn image() -> Vec<u8> {
        (0..48_u32)
            .flat_map(|y| (0..64_u32).map(move |x| [x * 4, y * 5, (x * y) % 256, 255]))
            .flat_map(|pixel| pixel.map(|level| level as u8))
            .collect()
    }

    /// What several drawings give.
    pub fn marks() -> Vec<Vec<u8>> {
        let mut painter = Painter::new().unwrap();
        let bytes = image();
        let image = Image {
            bytes: &bytes,
            size: [64, 48],
        };
        let (sin, cos) = 0.3_f64.sin_cos();
        [(1.0, Filter::Sharp), (0.6, Filter::Smaller)]
            .into_iter()
            .map(|(times, filter)| {
                let place = Affine {
                    turn: [[cos, -sin], [sin, cos]].map(|row| row.map(|value| value * times)),
                    shift: [11.3, -4.1],
                };
                let mut out = vec![1; 60 * 50 * 4];
                painter
                    .draw(
                        image,
                        &place,
                        filter,
                        Target {
                            size: [60, 50],
                            part: [0, 0, 60, 50],
                            out: &mut out,
                            row: 240,
                        },
                    )
                    .unwrap();
                out
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::image;
    use super::*;

    #[test]
    fn a_picture_in_its_place_is_as_it_was() {
        let bytes = image();
        let picture = Image {
            bytes: &bytes,
            size: [64, 48],
        };
        let mut painter = Painter::new().unwrap();
        // Rows with something more at their end, which stays as it is.
        let row = 64 * 4 + 8;
        let mut out = vec![9; 48 * row];
        let nowhere = Affine::shift([0.0; 2]);
        painter
            .draw(
                picture,
                &nowhere,
                Filter::Sharp,
                Target {
                    size: [64, 48],
                    part: [0, 0, 64, 48],
                    out: &mut out,
                    row,
                },
            )
            .unwrap();
        for (drawn, original) in out.chunks(row).zip(bytes.chunks(64 * 4)) {
            let far = drawn.iter().zip(original).any(|(a, b)| a.abs_diff(*b) > 1);
            assert!(!far);
            assert_eq!(drawn[64 * 4..], [9; 8]);
        }

        // A quarter turn to the right: the first row ends as the last column, and the rest is empty.
        let turn = Affine {
            turn: [[0.0, -1.0], [1.0, 0.0]],
            shift: [48.0, 0.0],
        };
        let mut out = vec![9; 70 * 70 * 4];
        painter
            .draw(
                picture,
                &turn,
                Filter::Sharp,
                Target {
                    size: [70, 70],
                    part: [0, 0, 70, 70],
                    out: &mut out,
                    row: 280,
                },
            )
            .unwrap();
        for y in 0..64 {
            let at = (y * 70 + 47) * 4;
            let far = (0..4).any(|channel| out[at + channel].abs_diff(bytes[y * 4 + channel]) > 1);
            assert!(!far, "{y}");
            assert_eq!(out[(y * 70 + 60) * 4..][..4], [0; 4]);
        }

        // Only a part of it.
        let mut few = vec![9; 20 * 10 * 4];
        painter
            .draw(
                picture,
                &turn,
                Filter::Sharp,
                Target {
                    size: [70, 70],
                    part: [30, 40, 20, 10],
                    out: &mut few,
                    row: 80,
                },
            )
            .unwrap();
        for y in 0..10 {
            assert_eq!(few[y * 80..][..80], out[((40 + y) * 70 + 30) * 4..][..80]);
        }
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let bytes = image();
        let picture = |size| Image {
            bytes: &bytes,
            size,
        };
        let place = Affine::shift([0.0; 2]);
        let mut painter = Painter::new().unwrap();
        let mut try_with = |image, length: usize, size: Size, row| {
            let mut out = vec![0; length];
            painter
                .draw(
                    image,
                    &place,
                    Filter::Sharp,
                    Target {
                        size: [20, 20],
                        part: [5, 5, size[0], size[1]],
                        out: &mut out,
                        row,
                    },
                )
                .is_ok()
        };
        assert!(try_with(picture([64, 48]), 400, [10, 10], 40));
        assert!(!try_with(picture([64, 48]), 399, [10, 10], 40));
        assert!(!try_with(picture([64, 48]), 400, [10, 10], 39));
        assert!(!try_with(picture([64, 49]), 400, [10, 10], 40));
        assert!(!try_with(picture([64, 48]), 9000, [16, 10], 64));
        assert!(!try_with(picture([64, 48]), 400, [0, 10], 40));
        assert!(!try_with(picture([64, 48]), 400, [10, 0], 40));
    }
}
