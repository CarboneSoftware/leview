//! Strokes, texts and shapes over a picture (FR-13 to FR-15). They are drawn apart, over nothing, and then put over the
//! pixels of the picture, which stay as they are where there is nothing.

use std::sync::Arc;

use leview_core::edit::{Affine, Area, Kind, Object, Text};
use leview_core::picture::PIXEL_BYTES;
use leview_core::{Error, ErrorKind};
use leview_win::drawing::{Form, Mark, Painter, Target};
use leview_win::letters::Letters;

use super::{Canvas, PART, Piece};
use crate::failure;

/// The objects of an image, with the letters of their texts. Whoever makes it says where the letters come from.
#[derive(Default)]
pub struct Over(Vec<(Object, Option<Arc<Letters>>)>);

impl Over {
    pub fn new(
        objects: &[Object],
        mut letters: impl FnMut(&Object, &Text) -> Result<Arc<Letters>, Error>,
    ) -> Result<Self, Error> {
        let all = objects.iter().map(|object| {
            let letters = match &object.kind {
                Kind::Text(text) => Some(letters(object, text)?),
                Kind::Stroke(_) | Kind::Shape(_) => None,
            };
            Ok((object.clone(), letters))
        });
        all.collect::<Result<_, _>>().map(Self)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Draws them in a canvas. `place` takes the original to it, and `first` is how much of the first part is before it.
    /// `tell` hears how much is done, from 0 to 1, and says whether to go on. It says whether it has finished.
    pub(super) fn draw(
        &self,
        place: &Affine,
        first: [u32; 2],
        painter: &mut Painter,
        canvas: &mut Canvas,
        tell: &dyn Fn(f32) -> bool,
    ) -> Result<bool, Error> {
        if self.is_empty() {
            return Ok(true);
        }
        let marks = self.0.iter().map(|(object, letters)| {
            let place = object.placement.then(place);
            let form = match letters {
                Some(letters) => Form::Letters(letters),
                None => {
                    let (paths, pen) = object.kind.paths();
                    Form::Lines(painter.lines(&paths, pen)?)
                }
            };
            let mark = Mark {
                place,
                colour: object.kind.colour(),
                opacity: f32::from(object.kind.opacity().min(100)) / 100.0,
                form,
            };
            // That of a text is known with its letters, wherever its extent comes from.
            let reaches = match letters {
                Some(letters) => letters.areas(),
                None => object.kind.reaches(),
            };
            let reaches = reaches.into_iter();
            let reaches: Vec<_> = reaches.map(|area| reach(area, &place)).collect();
            Ok((mark, reaches))
        });
        let marks: Vec<_> = marks.collect::<Result<_, Error>>()?;
        let pieces = Piece::all(first, canvas.size);
        let count = pieces.len() as f32;
        let mut over = Vec::new();
        for (number, piece) in pieces.into_iter().enumerate() {
            // One by one, so that those below can be kept while the ones over them change, with the same result.
            for (mark, reaches) in &marks {
                let Some(piece) = piece.near_any(reaches) else {
                    continue;
                };
                let row = piece.seen[2] as usize * PIXEL_BYTES;
                let length = row * piece.seen[3] as usize;
                if over.len() < length {
                    over.try_reserve_exact(length - over.len())
                        .map_err(|error| failure(ErrorKind::TooLarge, error))?;
                    over.resize(length, 0);
                }
                let target = Target {
                    size: [PART; 2],
                    part: piece.seen,
                    out: &mut over[..length],
                    row,
                };
                painter.draw_mark(mark, piece.shift(first), target)?;
                let start = piece.start(canvas.row);
                let rows = canvas.bytes[start..].chunks_mut(canvas.row);
                for (below, over) in rows.zip(over[..length].chunks_exact(row)) {
                    put_over(&mut below[..row], over);
                }
            }
            if !tell((number + 1) as f32 / count) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// The rectangle of the canvas that an area of an object is in.
fn reach([left, top, right, bottom]: Area, place: &Affine) -> [f64; 4] {
    let corners = [[left, top], [right, top], [right, bottom], [left, bottom]];
    let corners = corners.map(|corner| place.apply(corner));
    let least = |axis: usize| {
        let sides = corners.iter().map(|corner| corner[axis]);
        sides.fold(f64::INFINITY, f64::min) - 1.0
    };
    let most = |axis: usize| {
        let sides = corners.iter().map(|corner| corner[axis]);
        sides.fold(f64::NEG_INFINITY, f64::max) + 1.0
    };
    [least(0), least(1), most(0), most(1)]
}

/// Puts pixels whose colours are multiplied by their alpha over others whose colours are not.
fn put_over(below: &mut [u8], over: &[u8]) {
    let below = below.as_chunks_mut::<PIXEL_BYTES>().0;
    for (below, over) in below.iter_mut().zip(over.as_chunks::<PIXEL_BYTES>().0) {
        let [_, _, _, alpha] = over.map(u32::from);
        if alpha == 255 {
            *below = *over;
        } else if alpha > 0 {
            // What is left of what is below, of 255.
            let left = (u32::from(below[3]) * (255 - alpha) + 127) / 255;
            let whole = alpha + left;
            for channel in 0..3 {
                let sum = u32::from(over[channel]) * 255 + u32::from(below[channel]) * left;
                below[channel] = ((sum + whole / 2) / whole).min(255) as u8;
            }
            below[3] = whole as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_over_covers_what_it_hides() {
        let put = |below: [u8; 4], over: [u8; 4]| {
            let mut pixel = below;
            put_over(&mut pixel, &over);
            pixel
        };
        assert_eq!(put([10, 20, 30, 77], [0; 4]), [10, 20, 30, 77]);
        assert_eq!(put([10, 20, 30, 255], [1, 2, 3, 255]), [1, 2, 3, 255]);
        // Half of white over black, and over nothing.
        assert_eq!(
            put([0, 0, 0, 255], [128, 128, 128, 128]),
            [128, 128, 128, 255]
        );
        assert_eq!(
            put([9, 9, 9, 0], [128, 128, 128, 128]),
            [255, 255, 255, 128]
        );
        assert_eq!(
            put([0, 0, 0, 128], [128, 128, 128, 128]),
            [170, 170, 170, 192]
        );
        for level in 0..=255 {
            // The same colour over itself.
            for alpha in [1, 100, 254_u32] {
                let part = ((u32::from(level) * alpha + 127) / 255) as u8;
                let pixel = put([level, level, level, 255], [part, part, part, alpha as u8]);
                assert!(pixel[0].abs_diff(level) <= 1, "{level} {alpha} {pixel:?}");
                assert_eq!(pixel[3], 255);
            }
        }
    }
}
