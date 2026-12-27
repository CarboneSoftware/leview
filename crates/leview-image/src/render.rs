//! Draws a part of a picture with the size and the turn with which it is seen.

use fast_image_resize::images::{CroppedImage, Image, ImageRef};
use fast_image_resize::{PixelType, ResizeOptions, Resizer};
use leview_core::picture::{self, PIXEL_BYTES, Size};
use leview_core::{Error, ErrorKind};

use crate::colour::Colour;
use crate::decode::Drawing;
use crate::{Channels, failure};

/// The picture of a file.
pub struct Picture {
    content: Content,
    transparent: bool,
}

enum Content {
    Pixels(Pixels),
    /// It has no pixels until it is drawn.
    Drawing(Box<Drawing>),
}

/// The pixels of a file, as it has them: neither turned nor in the colours of the screen yet, which is
/// done only to what is seen.
struct Pixels {
    size: Size,
    channels: Channels,
    pixels: Vec<u8>,
    colour: Colour,
    turn: Turn,
}

impl Picture {
    /// `pixels` has `size` pixels of `channels`, without space between rows. `orientation` is the number
    /// of EXIF: with another one, the picture is upright.
    pub fn new(
        size: Size,
        channels: Channels,
        pixels: Vec<u8>,
        profile: Option<&[u8]>,
        orientation: u16,
    ) -> Result<Self, Error> {
        let [width, height] = size.map(|side| side as usize);
        if width == 0 || height == 0 || pixels.len() != width * height * channels.count() {
            return Err(failure(ErrorKind::Damaged, "pixels are missing"));
        }
        let transparent = channels.alpha().is_some_and(|alpha| {
            pixels
                .chunks_exact(channels.count())
                .any(|pixel| pixel[alpha] != 255)
        });
        Ok(Self {
            content: Content::Pixels(Pixels {
                size,
                channels,
                colour: Colour::new(channels, profile),
                pixels,
                turn: Turn::of(orientation),
            }),
            transparent,
        })
    }

    pub fn of_drawing(drawing: Drawing) -> Result<Self, Error> {
        Ok(Self {
            transparent: drawing.is_transparent()?,
            content: Content::Drawing(Box::new(drawing)),
        })
    }

    /// The size of the upright picture.
    pub fn size(&self) -> Size {
        match &self.content {
            Content::Pixels(pixels) => pixels.upright(),
            Content::Drawing(drawing) => drawing.size(),
        }
    }

    /// Whether something can be seen through it.
    pub fn is_transparent(&self) -> bool {
        self.transparent
    }

    /// Draws `region` (left, top, width and height in the upright picture) with the size `out` in
    /// `canvas`, which has room for exactly that.
    pub fn render(&self, region: [u32; 4], out: Size, canvas: &mut [u8]) -> Result<(), Error> {
        let [left, top, width, height] = region;
        let [full_width, full_height] = self.size();
        let inside = |start: u32, length: u32, full| {
            length > 0 && start.checked_add(length).is_some_and(|end| end <= full)
        };
        if !inside(left, width, full_width)
            || !inside(top, height, full_height)
            || out.contains(&0)
            || canvas.len() != picture::byte_length(out)
        {
            return Err(failure(ErrorKind::Internal, "that part does not exist"));
        }
        match &self.content {
            Content::Pixels(pixels) => pixels.render(region, out, self.transparent, canvas),
            Content::Drawing(drawing) => drawing.render(region, out, canvas),
        }
    }
}

impl Pixels {
    fn upright(&self) -> Size {
        self.turn.size(self.size)
    }

    fn render(
        &self,
        region: [u32; 4],
        out: Size,
        transparent: bool,
        canvas: &mut [u8],
    ) -> Result<(), Error> {
        let [left, top, width, height] = self.turn.region_in_file(region, self.upright());
        // The size of the drawing before it is turned.
        let [out_width, out_height] = self.turn.size(out);

        let pixel_type = match self.channels {
            Channels::Gray => PixelType::U8,
            Channels::GrayAlpha => PixelType::U8x2,
            Channels::Rgb => PixelType::U8x3,
            Channels::Rgba | Channels::Cmyk => PixelType::U8x4,
        };
        let [file_width, file_height] = self.size;
        let whole = ImageRef::new(file_width, file_height, &self.pixels, pixel_type)
            .map_err(|error| failure(ErrorKind::Internal, error))?;
        // Only what the filter needs: with transparency, it goes through all that it is given.
        let (first_column, columns) = around(left, width, out_width, file_width);
        let (first_row, rows) = around(top, height, out_height, file_height);
        let source = CroppedImage::new(&whole, first_column, first_row, columns, rows)
            .map_err(|error| failure(ErrorKind::Internal, error))?;
        let mut drawn = Image::new(out_width, out_height, pixel_type);
        // The colour of a transparent pixel must not stain those next to it.
        let options = ResizeOptions::new()
            .crop(
                (left - first_column).into(),
                (top - first_row).into(),
                width.into(),
                height.into(),
            )
            .use_alpha(transparent);
        Resizer::new()
            .resize(&source, &mut drawn, &options)
            .map_err(|error| failure(ErrorKind::Internal, error))?;

        let mut rgba = vec![0; out_width as usize * PIXEL_BYTES];
        let row_length = out_width as usize * self.channels.count();
        for (row, pixels) in (0..).zip(drawn.buffer().chunks_exact(row_length)) {
            self.colour.convert(pixels, &mut rgba);
            for (column, pixel) in (0..).zip(rgba.as_chunks::<PIXEL_BYTES>().0) {
                let [x, y] = self.turn.place([column, row], out);
                let start = (y as usize * out[0] as usize + x as usize) * PIXEL_BYTES;
                canvas[start..start + PIXEL_BYTES]
                    .copy_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
            }
        }
        Ok(())
    }
}

/// Where what the filter looks at starts and how long it is, along a side of `whole` pixels, to draw a part of it
/// with `out` pixels. The filter of the resizer, Lanczos, looks at three pixels of the drawing beyond the part.
fn around(start: u32, length: u32, out: u32, whole: u32) -> (u32, u32) {
    let reach = 3 * length.div_ceil(out).max(1) + 1;
    let first = start.saturating_sub(reach);
    let last = (start + length).saturating_add(reach).min(whole);
    (first, last - first)
}

/// How the picture of a file has to be turned to be upright: first its rows become columns, then each
/// side is mirrored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Turn {
    swap: bool,
    mirror_x: bool,
    mirror_y: bool,
}

impl Turn {
    fn of(orientation: u16) -> Self {
        let (swap, mirror_x, mirror_y) = match orientation {
            2 => (false, true, false),
            3 => (false, true, true),
            4 => (false, false, true),
            5 => (true, false, false),
            6 => (true, true, false),
            7 => (true, true, true),
            8 => (true, false, true),
            _ => (false, false, false),
        };
        Self {
            swap,
            mirror_x,
            mirror_y,
        }
    }

    /// The size after the turn, or before it: it is the same operation.
    fn size(self, [width, height]: Size) -> Size {
        if self.swap {
            [height, width]
        } else {
            [width, height]
        }
    }

    /// Where a pixel of the file goes in an upright picture of size `upright`.
    fn place(self, [column, row]: Size, upright: Size) -> Size {
        let [mut x, mut y] = self.size([column, row]);
        if self.mirror_x {
            x = upright[0] - 1 - x;
        }
        if self.mirror_y {
            y = upright[1] - 1 - y;
        }
        [x, y]
    }

    /// Where a part of an upright picture of size `upright` is in the file.
    fn region_in_file(self, [left, top, width, height]: [u32; 4], upright: Size) -> [u32; 4] {
        let left = if self.mirror_x {
            upright[0] - left - width
        } else {
            left
        };
        let top = if self.mirror_y {
            upright[1] - top - height
        } else {
            top
        };
        let [left, top] = self.size([left, top]);
        let [width, height] = self.size([width, height]);
        [left, top, width, height]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two rows of three grey pixels.
    fn picture(orientation: u16) -> Picture {
        let pixels = vec![1, 2, 3, 4, 5, 6];
        Picture::new([3, 2], Channels::Gray, pixels, None, orientation).unwrap()
    }

    fn drawn(picture: &Picture, region: [u32; 4], out: Size) -> Vec<u8> {
        let mut canvas = vec![0; picture::byte_length(out)];
        picture.render(region, out, &mut canvas).unwrap();
        canvas.chunks(4).map(|pixel| pixel[0]).collect()
    }

    #[test]
    fn each_orientation_is_shown_upright() {
        for (orientation, size, upright) in [
            (1, [3, 2], [1, 2, 3, 4, 5, 6]),
            (2, [3, 2], [3, 2, 1, 6, 5, 4]),
            (3, [3, 2], [6, 5, 4, 3, 2, 1]),
            (4, [3, 2], [4, 5, 6, 1, 2, 3]),
            (5, [2, 3], [1, 4, 2, 5, 3, 6]),
            (6, [2, 3], [4, 1, 5, 2, 6, 3]),
            (7, [2, 3], [6, 3, 5, 2, 4, 1]),
            (8, [2, 3], [3, 6, 2, 5, 1, 4]),
            (0, [3, 2], [1, 2, 3, 4, 5, 6]),
            (99, [3, 2], [1, 2, 3, 4, 5, 6]),
        ] {
            let picture = picture(orientation);
            assert_eq!(picture.size(), size);
            let whole = drawn(&picture, [0, 0, size[0], size[1]], size);
            assert_eq!(whole, upright, "orientation {orientation}");
            // Every pixel by itself is the same one as in the whole picture.
            for y in 0..size[1] {
                for x in 0..size[0] {
                    let index = (y * size[0] + x) as usize;
                    assert_eq!(drawn(&picture, [x, y, 1, 1], [1, 1]), [upright[index]]);
                }
            }
        }
    }

    #[test]
    fn channels_come_out_as_blue_green_red_and_alpha() {
        let picture = Picture::new([1, 1], Channels::Rgba, vec![10, 20, 30, 40], None, 1).unwrap();
        assert!(picture.is_transparent());
        let mut canvas = [0; 4];
        picture.render([0, 0, 1, 1], [1, 1], &mut canvas).unwrap();
        assert_eq!(canvas, [30, 20, 10, 40]);
    }

    #[test]
    fn a_transparent_colour_does_not_stain_the_others() {
        // White next to a red that cannot be seen.
        let pixels = [[255; 4], [255, 0, 0, 0]].concat().repeat(8);
        let picture = Picture::new([4, 4], Channels::Rgba, pixels, None, 1).unwrap();
        let mut canvas = [0; 4];
        picture.render([0, 0, 4, 4], [1, 1], &mut canvas).unwrap();
        assert!(canvas[..3].iter().all(|value| *value > 250), "{canvas:?}");
        assert!(canvas[3].abs_diff(128) < 3);
    }

    #[test]
    fn a_part_is_drawn_like_the_same_part_of_the_whole() {
        // Every pixel is different, and some are transparent.
        let pixels = (0..64 * 64)
            .flat_map(|index: u32| index.wrapping_mul(2_654_435_769).to_le_bytes())
            .collect();
        let picture = Picture::new([64, 64], Channels::Rgba, pixels, None, 1).unwrap();
        for (scale, side) in [(2, 32), (1, 32), (4, 8)] {
            let whole = 64 * scale / 4;
            let mut all = vec![0; picture::byte_length([whole, whole])];
            picture
                .render([0, 0, 64, 64], [whole, whole], &mut all)
                .unwrap();
            let out = side * scale / 4;
            let mut part = vec![0; picture::byte_length([out, out])];
            picture
                .render([16, 24, side, side], [out, out], &mut part)
                .unwrap();
            let (left, top) = ((16 * scale / 4) as usize, (24 * scale / 4) as usize);
            for (row, seen) in part.chunks(out as usize * PIXEL_BYTES).enumerate() {
                let start = ((top + row) * whole as usize + left) * PIXEL_BYTES;
                let same = &all[start..start + seen.len()];
                // The resizer rounds the last pixels of a row in another way.
                let near = seen.iter().zip(same).all(|(a, b)| a.abs_diff(*b) < 4);
                assert!(near, "{scale} row {row}: {seen:?} and {same:?}");
            }
        }
    }

    #[test]
    fn only_what_is_around_a_part_is_read() {
        assert_eq!(around(1000, 400, 400, 4000), (996, 408));
        assert_eq!(around(1000, 400, 100, 4000), (987, 426));
        assert_eq!(around(0, 400, 800, 402), (0, 402));
        assert_eq!(around(0, 4000, 1000, 4000), (0, 4000));
    }

    #[test]
    fn a_part_that_does_not_exist_is_refused() {
        let picture = picture(6);
        let mut canvas = [0; 4];
        for region in [
            [0, 0, 0, 1],
            [2, 0, 1, 1],
            [0, 3, 1, 1],
            [u32::MAX, 0, 2, 1],
        ] {
            assert!(picture.render(region, [1, 1], &mut canvas).is_err());
        }
        assert!(picture.render([0, 0, 1, 1], [0, 1], &mut []).is_err());
        assert!(picture.render([0, 0, 1, 1], [2, 1], &mut canvas).is_err());
        assert!(Picture::new([2, 2], Channels::Rgb, vec![0; 11], None, 1).is_err());
    }
}
