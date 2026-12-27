//! Draws an image with what the user has done to it (decision 0006). It is the only code that does so: the editor calls it
//! for the part that is seen, and the export worker for all of it, so the file is what the user saw.

mod source;
#[cfg(test)]
mod tests;

pub use source::Source;

use std::num::NonZero;
use std::thread;

use leview_core::edit::{Adjust, Affine, EditDoc, Geometry, Projection};
use leview_core::picture::{self, PIXEL_BYTES, Size};
use leview_core::viewport::Drawing;
use leview_core::{Error, ErrorKind};
use leview_win::drawing::{Filter, Image, Painter, Target};

use crate::encode::reserve;
use crate::failure;
use source::Level;

/// The side of the parts in which a picture that has to be mixed is drawn. Between one and the next, it can be stopped. With
/// its own size, they are always the same parts of the result, and not of what is seen, so that the preview and the file are
/// equal to the last bit: the first and the last ones are drawn whole although only a piece of them is seen.
const PART: u32 = 512;
/// Pixels around a part that the filters look at.
const AROUND: f64 = 4.0;
/// With fewer pixels, more threads would not help.
const PIXELS_OF_A_THREAD: usize = 1 << 17;
/// What the arithmetic loses.
const LOST: f64 = 1e-4;

/// What is drawn of an edited image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// What would be saved.
    Result,
    /// All of it, also what the crop leaves out. With an angle, there is nothing in the corners.
    Whole,
}

impl Shown {
    /// Where the original goes.
    pub fn of(self, geometry: &Geometry, picture: Size) -> Projection {
        match self {
            Self::Result => geometry.result(picture),
            Self::Whole => geometry.whole(picture),
        }
    }
}

/// A place in memory for a picture, whose rows start every `row` bytes.
struct Canvas<'a> {
    bytes: &'a mut [u8],
    size: Size,
    row: usize,
}

impl Canvas<'_> {
    /// Calls `each` with every row and its number, from several threads.
    fn rows(&mut self, each: impl Fn(usize, &mut [u8]) + Sync) {
        let [width, height] = self.size.map(|side| side as usize);
        let threads = thread::available_parallelism().map_or(1, NonZero::get);
        let threads = threads.min(width * height / PIXELS_OF_A_THREAD).max(1);
        let rows = height.div_ceil(threads);
        let work = |first: usize, part: &mut [u8]| {
            for (number, row) in part.chunks_mut(self.row).enumerate() {
                each(first + number, &mut row[..width * PIXEL_BYTES]);
            }
        };
        let mut parts = self.bytes.chunks_mut(rows * self.row).enumerate();
        let Some((_, own)) = parts.next() else {
            return;
        };
        thread::scope(|scope| {
            for (number, part) in parts {
                scope.spawn(move || work(number * rows, part));
            }
            work(0, own);
        });
    }
}

/// What is drawn: a part of what `geometry` makes of an image, before its colours change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub geometry: Geometry,
    pub shown: Shown,
    /// In pixels of [`Shown::of`].
    pub drawing: Drawing,
    /// It is about to change again, so it matters more that it is soon there than how sharp it is.
    pub is_rough: bool,
}

/// Draws all that would be saved, with its own size. `canvas` has room for exactly that, and `tell` hears how much is done,
/// from 0 to 1.
pub fn compose(
    source: &Source,
    doc: &EditDoc,
    painter: &mut Painter,
    canvas: &mut [u8],
    tell: &dyn Fn(f32),
) -> Result<(), Error> {
    let size = doc.size(source.size());
    let part = Part {
        geometry: doc.geometry,
        shown: Shown::Result,
        drawing: Drawing::whole(size, size),
        is_rough: false,
    };
    let mut canvas = Canvas {
        bytes: canvas,
        size,
        row: size[0] as usize * PIXEL_BYTES,
    };
    let goes_on = |done| {
        tell(done);
        true
    };
    draw(source, &part, painter, &mut canvas, &goes_on)?;
    if !doc.adjust.is_nothing() {
        let tones = doc.adjust.tones();
        canvas.rows(|_, row| tones.apply(row));
    }
    Ok(())
}

/// A part that is drawn, without the changes of its colours. Its edges are repeated around it, one pixel wide, as the
/// graphics card needs them.
pub struct Mixed {
    bytes: Vec<u8>,
    /// With what is around it.
    size: Size,
}

impl Mixed {
    /// Draws a part. Nothing if `is_needed` says, between a piece of it and the next, that nobody waits for it any more.
    pub fn draw(
        source: &Source,
        part: &Part,
        painter: &mut Painter,
        is_needed: &dyn Fn() -> bool,
    ) -> Result<Option<Self>, Error> {
        let out = part.drawing.out;
        let size = out.map(|side| side.saturating_add(2));
        let row = size[0] as usize * PIXEL_BYTES;
        let mut bytes = room(size)?;
        let start = row + PIXEL_BYTES;
        let end = bytes.len() - row - PIXEL_BYTES;
        let mut canvas = Canvas {
            bytes: &mut bytes[start..end],
            size: out,
            row,
        };
        if !draw(source, part, painter, &mut canvas, &|_| is_needed())? {
            return Ok(None);
        }
        let last = bytes.len() - row;
        for line in bytes[row..last].chunks_exact_mut(row) {
            line.copy_within(PIXEL_BYTES..2 * PIXEL_BYTES, 0);
            line.copy_within(row - 2 * PIXEL_BYTES..row - PIXEL_BYTES, row - PIXEL_BYTES);
        }
        bytes.copy_within(row..2 * row, 0);
        bytes.copy_within(last - row..last, last);
        Ok(Some(Self { bytes, size }))
    }

    /// Its pixels with other colours. This one stays as it is, for the next ones.
    pub fn with(&self, adjust: Adjust) -> Result<Vec<u8>, Error> {
        let mut bytes = room(self.size)?;
        let tones = (!adjust.is_nothing()).then(|| adjust.tones());
        let length = self.size[0] as usize * PIXEL_BYTES;
        whole(&mut bytes, self.size).rows(|number, row| {
            row.copy_from_slice(&self.bytes[number * length..][..length]);
            if let Some(tones) = &tones {
                tones.apply(row);
            }
        });
        Ok(bytes)
    }

    /// The same, if nobody needs this one any more.
    pub fn into_with(mut self, adjust: Adjust) -> Vec<u8> {
        if !adjust.is_nothing() {
            let tones = adjust.tones();
            whole(&mut self.bytes, self.size).rows(|_, row| tones.apply(row));
        }
        self.bytes
    }
}

/// A picture without anything between its rows.
fn whole(bytes: &mut [u8], size: Size) -> Canvas<'_> {
    Canvas {
        bytes,
        size,
        row: size[0] as usize * PIXEL_BYTES,
    }
}

/// Memory for a picture, or an error if there is none.
pub(crate) fn room(size: Size) -> Result<Vec<u8>, Error> {
    let length = picture::byte_length(size);
    let mut bytes = reserve(length)?;
    bytes.resize(length, 0);
    Ok(bytes)
}

/// Draws a part in a canvas that has room for its `out`. `tell` hears how much is done, from 0 to 1, and says whether to go
/// on. It says whether it has finished.
fn draw(
    source: &Source,
    part: &Part,
    painter: &mut Painter,
    canvas: &mut Canvas,
    tell: &dyn Fn(f32) -> bool,
) -> Result<bool, Error> {
    let Part {
        geometry,
        shown,
        drawing: Drawing { region, out },
        is_rough,
    } = *part;
    let Projection { affine, size } = shown.of(&geometry, source.size());
    let [left, top, width, height] = region;
    let is_inside = |start: u32, length: u32, side: u32| {
        length > 0 && start.checked_add(length).is_some_and(|end| end <= side)
    };
    let needed = (out[1] as usize).saturating_sub(1) * canvas.row + out[0] as usize * PIXEL_BYTES;
    if !is_inside(left, width, size[0])
        || !is_inside(top, height, size[1])
        || out.contains(&0)
        || canvas.bytes.len() < needed
    {
        return Err(failure(ErrorKind::Internal, "that part does not exist"));
    }
    let times = [
        f64::from(out[0]) / f64::from(width),
        f64::from(out[1]) / f64::from(height),
    ];
    let affine = affine
        .then(&Affine::shift([-f64::from(left), -f64::from(top)]))
        .then(&Affine::scale(times));

    let is_own_size = times == [1.0; 2];
    if is_own_size && copy(source.original(), &affine, canvas) {
        return Ok(tell(1.0));
    }
    let has_corners = shown == Shown::Whole && geometry.tilt() != 0;
    let level = source.level(times[0].max(times[1]));
    let mix = Mix {
        level,
        affine: level.to_original(source.size()).then(&affine),
        filter: if is_rough {
            Filter::Rough
        } else if times[0].max(times[1]) < 1.0 - LOST {
            Filter::Smaller
        } else {
            Filter::Sharp
        },
        first: if is_own_size && !is_rough {
            [left, top].map(|start| start % PART)
        } else {
            [0; 2]
        },
        is_transparent: source.is_transparent(),
        has_corners,
    };
    if !mix.draw(painter, canvas, tell)? {
        return Ok(false);
    }
    if source.is_transparent() || has_corners {
        canvas.rows(|_, row| divide(row));
    }
    Ok(true)
}

/// Without an angle and with its own size, each pixel of the result is one of the original, and nothing has to be mixed:
/// it is copied as it is. It says whether that is so.
fn copy(original: &Level, affine: &Affine, canvas: &mut Canvas) -> bool {
    let is_whole = |value: f64| value.fract() == 0.0;
    let Affine { turn, shift } = affine.inverse();
    if !turn.iter().flatten().chain(&shift).copied().all(is_whole) {
        return false;
    }
    let [width, height] = original.size.map(|side| side as isize);
    let bytes = original.bytes();
    let place = |x: f64, y: f64| {
        let at = |axis: usize| {
            (turn[axis][0] * (x + 0.5) + turn[axis][1] * (y + 0.5) + shift[axis]).floor() as isize
        };
        [at(0), at(1)]
    };
    // From a pixel of a row to the next one.
    let [across, down] = [turn[0][0] as isize, turn[1][0] as isize];
    canvas.rows(|number, row| {
        let [mut x, mut y] = place(0.0, number as f64);
        let is_inside = |x: isize, y: isize| (0..width).contains(&x) && (0..height).contains(&y);
        let start = |x: isize, y: isize| (y * width + x) as usize * PIXEL_BYTES;
        let pixels = row.len() / PIXEL_BYTES;
        if (across, down) == (1, 0) && is_inside(x, y) && is_inside(x + pixels as isize - 1, y) {
            row.copy_from_slice(&bytes[start(x, y)..][..row.len()]);
            return;
        }
        for pixel in row.as_chunks_mut::<PIXEL_BYTES>().0 {
            if is_inside(x, y) {
                pixel.copy_from_slice(&bytes[start(x, y)..][..PIXEL_BYTES]);
            }
            x += across;
            y += down;
        }
    });
    true
}

/// A picture whose pixels fall between those of the original, which Direct2D works out.
struct Mix<'a> {
    level: &'a Level<'a>,
    /// From the level to the canvas.
    affine: Affine,
    filter: Filter,
    /// How much of the first part is before the canvas.
    first: [u32; 2],
    is_transparent: bool,
    /// Out of the picture there is nothing. Otherwise its edges go on, so that nothing is seen through them.
    has_corners: bool,
}

impl Mix<'_> {
    /// The colours are left multiplied by the alpha. It says whether it has finished.
    fn draw(
        &self,
        painter: &mut Painter,
        canvas: &mut Canvas,
        tell: &dyn Fn(f32) -> bool,
    ) -> Result<bool, Error> {
        let end = [0, 1].map(|axis| self.first[axis] + canvas.size[axis]);
        let parts = end.map(|end| end.div_ceil(PART));
        let mut cut = Vec::new();
        for number in 0..parts[0] * parts[1] {
            // From the start of the first part.
            let part = [number % parts[0], number / parts[0]].map(|place| place * PART);
            let from = [0, 1].map(|axis| part[axis].max(self.first[axis]));
            let to = [0, 1].map(|axis| (part[axis] + PART).min(end[axis]));
            let [left, top] = [0, 1].map(|axis| from[axis] - self.first[axis]);
            let out = &mut canvas.bytes[top as usize * canvas.row + left as usize * PIXEL_BYTES..];
            let affine = self.affine.then(&Affine::shift(
                [0, 1].map(|axis| f64::from(self.first[axis]) - f64::from(part[axis])),
            ));
            let seen = [
                from[0] - part[0],
                from[1] - part[1],
                to[0] - from[0],
                to[1] - from[1],
            ];
            match self.around(&affine) {
                Some(edges) => {
                    let [first, last] = edges;
                    self.cut(edges, &mut cut)?;
                    let image = Image {
                        bytes: &cut,
                        size: [0, 1].map(|axis| (last[axis] - first[axis]) as u32),
                    };
                    let place = Affine::shift(first.map(|side| side as f64)).then(&affine);
                    let target = Target {
                        size: [PART; 2],
                        part: seen,
                        out,
                        row: canvas.row,
                    };
                    painter.draw(image, &place, self.filter, target)?;
                }
                // It is all corner.
                None => {
                    for row in out.chunks_mut(canvas.row).take(seen[3] as usize) {
                        row[..seen[2] as usize * PIXEL_BYTES].fill(0);
                    }
                }
            }
            if !tell((number + 1) as f32 / (parts[0] * parts[1]) as f32) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// What a part of the canvas needs from the level: its first column and row, and those after the last ones. They may be
    /// out of it. Nothing if none is of use.
    fn around(&self, affine: &Affine) -> Option<[[i64; 2]; 2]> {
        let back = affine.inverse();
        let side = f64::from(PART);
        let corners = [[0.0, 0.0], [side, 0.0], [0.0, side], [side, side]];
        let corners = corners.map(|corner| back.apply(corner));
        let mut first = [0, 1].map(|axis| {
            let least = corners.iter().map(|corner| corner[axis]);
            (least.fold(f64::INFINITY, f64::min) - AROUND).floor() as i64
        });
        let mut last = [0, 1].map(|axis| {
            let most = corners.iter().map(|corner| corner[axis]);
            (most.fold(f64::NEG_INFINITY, f64::max) + AROUND).ceil() as i64
        });
        if self.has_corners {
            for axis in 0..2 {
                first[axis] = first[axis].max(0);
                last[axis] = last[axis].min(self.level.size[axis].into());
            }
        }
        (0..2)
            .all(|axis| first[axis] < last[axis])
            .then_some([first, last])
    }

    /// Copies a part of the level, with its edges repeated out of it, and multiplies it by its alpha.
    fn cut(&self, [first, last]: [[i64; 2]; 2], cut: &mut Vec<u8>) -> Result<(), Error> {
        let [columns, rows] = [0, 1].map(|axis| (last[axis] - first[axis]) as usize);
        let [width, height] = self.level.size.map(i64::from);
        let length = columns * rows * PIXEL_BYTES;
        cut.clear();
        cut.try_reserve_exact(length)
            .map_err(|error| failure(ErrorKind::TooLarge, error))?;
        let bytes = self.level.bytes();
        // How many columns are before the picture, in it and after it.
        let before = (-first[0]).clamp(0, columns as i64) as usize;
        let after = (last[0] - width).clamp(0, columns as i64) as usize;
        let inside = columns - (before + after).min(columns);
        for y in first[1]..last[1] {
            let row = y.clamp(0, height - 1) as usize * width as usize;
            let pixel = |x: i64| {
                let start = (row + x.clamp(0, width - 1) as usize) * PIXEL_BYTES;
                &bytes[start..start + PIXEL_BYTES]
            };
            for _ in 0..before {
                cut.extend_from_slice(pixel(0));
            }
            let start = (row + first[0].max(0) as usize) * PIXEL_BYTES;
            if inside > 0 {
                cut.extend_from_slice(&bytes[start..start + inside * PIXEL_BYTES]);
            }
            for _ in 0..columns - before - inside {
                cut.extend_from_slice(pixel(width - 1));
            }
        }
        if self.is_transparent {
            multiply(cut);
        }
        Ok(())
    }
}

/// Multiplies the colours by the alpha, so that those of what cannot be seen do not count.
pub(crate) fn multiply(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<PIXEL_BYTES>().0 {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
}

/// The other way round.
pub(crate) fn divide(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<PIXEL_BYTES>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 {
            *pixel = [0; PIXEL_BYTES];
        } else if alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
}
