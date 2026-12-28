//! Areas whose content cannot be recognised (FR-17). They look like a mosaic of what is below them, but their blocks are
//! invented: all that is known of what they hide is one [`Tone`], so nothing of it is left to read or to work out. The rest
//! comes from a number that the area had by chance when it was made, so the blocks are always the same.
//!
//! That number can be found by trying all of them, and then the tone is known. So the tone is rough, and comes from what most
//! of the pixels have, which is almost always what is behind the letters: other letters in the same place give the same one.
//!
//! Nothing here comes from what the crop leaves out.

use std::collections::HashMap;
use std::num::NonZero;
use std::ops::Range;
use std::thread;

use leview_core::Error;
use leview_core::edit::{
    Adjust, Affine, Area, Blocks, Geometry, LEAST_BLOCK, Object, Pixelate, Projection,
};
use leview_core::picture::{PIXEL_BYTES, Size};
use leview_core::viewport::Drawing;
use leview_win::drawing::Painter;

use super::objects::{Over, reach};
use super::{Canvas, PIXELS_OF_A_THREAD, Part, Place, Shown, Source, room, whole};

/// The most pixels of an area that are looked at. A larger one is looked at with holes, always the same ones.
const MOST_PIXELS: f64 = (1 << 20) as f64;
/// With fewer pixels that are seen, their colour would be almost what was there.
const LEAST_PIXELS: u64 = (LEAST_BLOCK * LEAST_BLOCK) as u64;
/// How far apart the colours that a tone can have are. Black, white and the grey in the middle are among them.
const COARSE: f64 = 255.0 / 8.0;
/// How far the light of half of the pixels is from the one in the middle, in two of the three kinds of areas: plain ones, and
/// those with some changes. The noise of a photo is less than the first one.
const CHANGES: [u8; 2] = [12, 32];
/// How far the blocks go from the general colour to black and to white in each one, in parts of the way. Also where all is of
/// one colour they are seen.
const REACH: [f64; 3] = [0.25, 0.35, 0.5];
/// How much of that each channel goes on its own, so that not all of them are the same colour with more or less light.
const TINT: f64 = 0.06;

/// All that a drawing knows of what an area hides. Nothing in it says where something was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Tone {
    /// Blue, green and red, in steps of [`COARSE`].
    pub colour: [u8; 3],
    /// Which one of [`REACH`].
    pub changes: u8,
}

/// A grey, if there is nothing to look at.
const UNKNOWN: Tone = Tone {
    colour: [0x80; 3],
    changes: 0,
};

impl Tone {
    /// The colours of the blocks, by rows. They cover all, also where the picture is transparent: how much is seen through it
    /// would have the shape of what is hidden.
    fn blocks(&self, seed: u32, [columns, rows]: [u32; 2]) -> Vec<[u8; PIXEL_BYTES]> {
        let far = REACH[usize::from(self.changes).min(REACH.len() - 1)];
        let colour = |row: u32, column: u32| {
            let chances = chances(seed, [column, row]);
            let mut pixel = [u8::MAX; PIXEL_BYTES];
            for (channel, level) in pixel[..3].iter_mut().enumerate() {
                let base = f64::from(self.colour[channel]);
                let dark = base * (1.0 - far);
                let light = base + (255.0 - base) * far;
                let part = chances[3] * (1.0 - TINT) + chances[channel] * TINT;
                *level = (dark + (light - dark) * part).round() as u8;
            }
            pixel
        };
        let all = (0..rows).flat_map(|row| (0..columns).map(move |column| colour(row, column)));
        all.collect()
    }
}

/// Four numbers from 0 to 1 for a block. They depend only on where it is, counted from the corner, so that it keeps its
/// colour while the area is moved or resized.
fn chances(seed: u32, [column, row]: [u32; 2]) -> [f64; 4] {
    // SplitMix64: its numbers look like chance also for seeds that are almost equal.
    let mut bits = (u64::from(seed) << 32) ^ (u64::from(row) << 16) ^ u64::from(column);
    for _ in 0..2 {
        bits = bits.wrapping_add(0x9E37_79B9_7F4A_7C15);
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        bits ^= bits >> 31;
    }
    let bytes = bits.to_le_bytes();
    [0, 2, 4, 6].map(|at| f64::from(u16::from_le_bytes([bytes[at], bytes[at + 1]])) / 65535.0)
}

/// How many of the pixels of an area have each level, each one as much as it is seen.
pub(super) struct Levels {
    /// Blue, green, red and the light.
    of: [[u64; 256]; 4],
    /// How many are seen.
    count: u64,
}

/// The level that half of the pixels do not reach.
fn middle(levels: &[u64; 256]) -> u8 {
    let half = levels.iter().sum::<u64>().div_ceil(2);
    let mut sum = 0;
    let place = levels.iter().position(|count| {
        sum += count;
        sum >= half
    });
    place.unwrap_or(0) as u8
}

impl Levels {
    pub fn new() -> Self {
        Self {
            of: [[0; 256]; 4],
            count: 0,
        }
    }

    pub fn add(&mut self, pixel: &[u8]) {
        let [blue, green, red, alpha] = [0, 1, 2, 3].map(|at| usize::from(pixel[at]));
        let light = (blue * 29 + green * 150 + red * 77) >> 8;
        for (levels, level) in self.of.iter_mut().zip([blue, green, red, light]) {
            levels[level] += alpha as u64;
        }
        self.count += u64::from(alpha > 0);
    }

    fn join(mut self, other: &Self) -> Self {
        let all = self.of.iter_mut().flatten();
        for (count, more) in all.zip(other.of.iter().flatten()) {
            *count += more;
        }
        self.count += other.count;
        self
    }

    pub fn tone(&self) -> Tone {
        if self.count < LEAST_PIXELS {
            return UNKNOWN;
        }
        let [blue, green, red, light] = self.of.each_ref().map(middle);
        let mut far = [0; 256];
        for (level, count) in self.of[3].iter().enumerate() {
            far[level.abs_diff(light.into())] += count;
        }
        let far = middle(&far);
        let coarse = |value: f64| (value / COARSE).round() * COARSE;
        // The channels are compared with the light, or a grey that is between two steps would have a tint.
        let light = f64::from(light);
        let colour = [blue, green, red].map(|level| {
            let level = coarse(light) + coarse(f64::from(level) - light);
            level.round().clamp(0.0, 255.0) as u8
        });
        let changes = CHANGES.iter().filter(|least| far >= **least).count() as u8;
        Tone { colour, changes }
    }
}

/// Where the blocks of an area are in a canvas.
pub(super) struct Grid {
    blocks: Blocks,
    seed: u32,
    /// From the result to the space of the area.
    back: Affine,
    /// How far from the area the middle of a pixel can be, and the pixel still be of it.
    more: [f64; 2],
    place: Place,
    /// What the canvas may have of it.
    columns: Range<usize>,
    rows: Range<usize>,
}

impl Grid {
    pub fn new(object: &Object, pixelate: &Pixelate, place: &Place, size: Size) -> Self {
        let blocks = pixelate.blocks();
        let back = object.placement.then(&place.result).inverse();
        // The side of what a pixel of the canvas shows, in pixels of the result.
        let sides = place.times.map(|times| (1.0 / times).max(1.0));
        // The filters take something of the pixels at the other side of an edge.
        let is_mixed = place.is_tilted || sides.iter().any(|side| *side > 1.0);
        let part = if is_mixed { 1.5 } else { 0.5 };
        // Without what the arithmetic loses, or the pixels that only touch it would be of it too.
        let more = back
            .turn
            .map(|row| (row[0].abs() * sides[0] + row[1].abs() * sides[1]) * part - 1e-6);
        let [left, top, right, bottom] = blocks.area;
        let area = [
            left - more[0],
            top - more[1],
            right + more[0],
            bottom + more[1],
        ];
        let around = reach(area, &object.placement.then(&place.canvas));
        let cut = |axis: usize| {
            let most = f64::from(size[axis]);
            let start = around[axis].floor().clamp(0.0, most) as usize;
            let end = around[axis + 2].ceil().clamp(0.0, most) as usize;
            start..end.max(start)
        };
        Self {
            blocks,
            seed: pixelate.seed,
            back,
            more,
            place: *place,
            columns: cut(0),
            rows: cut(1),
        }
    }

    /// Left, top, right and bottom of what the canvas has of it.
    fn region(&self) -> [f64; 4] {
        [
            self.columns.start,
            self.rows.start,
            self.columns.end,
            self.rows.end,
        ]
        .map(|side| side as f64)
    }

    fn is_empty(&self) -> bool {
        self.columns.is_empty() || self.rows.is_empty()
    }

    /// Where the middle of a pixel of the canvas is in the result. If the canvas is larger than the result, it is the middle
    /// of the pixel that is seen there, so that the blocks end where they do in the file.
    fn in_result(&self, axis: usize, pixel: usize) -> f64 {
        let times = self.place.times[axis];
        let skipped = [0, self.place.skipped][axis];
        let at = (pixel as f64 + f64::from(skipped) + 0.5) / times + self.place.start[axis];
        if times >= 1.0 { at.floor() + 0.5 } else { at }
    }

    /// Calls `each` with the pixels of a row that are of the area, and the number of their block.
    fn row(&self, number: usize, mut each: impl FnMut(usize, usize)) {
        let [left, top, right, bottom] = self.blocks.area;
        let (across, down) = (
            left - self.more[0]..=right + self.more[0],
            top - self.more[1]..=bottom + self.more[1],
        );
        let y = self.in_result(1, number);
        for column in self.columns.clone() {
            let point = self.back.apply([self.in_result(0, column), y]);
            if across.contains(&point[0]) && down.contains(&point[1]) {
                each(column, self.blocks.at(point));
            }
        }
    }

    /// Counts the pixels of a canvas that are of the area.
    fn levels(&self, canvas: &Canvas) -> Levels {
        if self.is_empty() {
            return Levels::new();
        }
        let threads = thread::available_parallelism().map_or(1, NonZero::get);
        let count = self.columns.len() * self.rows.len();
        let threads = threads.min(count / PIXELS_OF_A_THREAD).max(1);
        let each = self.rows.len().div_ceil(threads);
        let work = |rows: Range<usize>| {
            let mut levels = Levels::new();
            for number in rows {
                let pixels = &canvas.bytes[number * canvas.row..];
                self.row(number, |column, _| {
                    levels.add(&pixels[column * PIXEL_BYTES..][..PIXEL_BYTES]);
                });
            }
            levels
        };
        let work = &work;
        thread::scope(|scope| {
            let starts = self.rows.clone().step_by(each);
            let parts = starts.map(|start| start..(start + each).min(self.rows.end));
            let running: Vec<_> = parts.map(|part| scope.spawn(move || work(part))).collect();
            let done = running.into_iter().map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            });
            done.fold(Levels::new(), |all, part| all.join(&part))
        })
    }

    /// Paints the blocks in the place of what is below them. If nobody knows how that is, which should never happen, they are
    /// grey.
    pub fn paint(&self, tone: Option<Tone>, canvas: &mut Canvas) {
        let tone = tone.unwrap_or(UNKNOWN);
        let colours = tone.blocks(self.seed, self.blocks.count);
        canvas.rows(|number, row| {
            if self.rows.contains(&number) {
                self.row(number, |column, block| {
                    row[column * PIXEL_BYTES..][..PIXEL_BYTES].copy_from_slice(&colours[block]);
                });
            }
        });
    }
}

/// How the picture below the areas is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub geometry: Geometry,
    pub shown: Shown,
    pub adjust: Adjust,
}

/// A tone, and all that it depends on: the picture, where the area is, and what is below it that changes it.
struct Known {
    look: Look,
    place: (Affine, Area),
    below: Vec<Object>,
    tone: Tone,
}

/// How what each area of an image hides is. It stays while that does not change, whatever the part that is seen and its zoom
/// are. The editor, the file and the paper work it out in the same way, so their blocks are equal.
#[derive(Default)]
pub struct Mosaics(HashMap<u32, Known>);

impl Mosaics {
    pub(super) fn get(&self, id: u32) -> Option<Tone> {
        self.0.get(&id).map(|known| known.tone)
    }

    /// Works out those that are not known. It says whether it has finished: `is_needed` may say that nobody waits for them any
    /// more.
    pub fn follow(
        &mut self,
        source: &Source,
        look: &Look,
        over: &Over,
        painter: &mut Painter,
        is_needed: &dyn Fn() -> bool,
    ) -> Result<bool, Error> {
        self.0
            .retain(|id, _| over.pixelates().any(|(_, one, _)| one.id == *id));
        let Projection { affine, size } = look.shown.of(&look.geometry, source.size());
        let part = |region: [u32; 4], out: Size| Part {
            geometry: look.geometry,
            shown: look.shown,
            drawing: Drawing { region, out },
            is_rough: true,
        };
        let all = part([0, 0, size[0], size[1]], size).place(source.size());
        for (number, object, pixelate) in over.pixelates() {
            let grid = Grid::new(object, pixelate, &all, size);
            if grid.is_empty() {
                // All of it is out of what is kept.
                self.0.remove(&object.id);
                continue;
            }
            let needed = over.below(number, &affine, grid.region());
            let below: Vec<_> = needed
                .iter()
                .map(|below| over.object(*below).clone())
                .collect();
            let place = (object.placement, grid.blocks.area);
            let is_same =
                |known: &Known| known.look == *look && known.place == place && known.below == below;
            if self.0.get(&object.id).is_some_and(is_same) {
                continue;
            }
            if !is_needed() {
                return Ok(false);
            }
            let [left, top] = [grid.columns.start, grid.rows.start].map(|side| side as u32);
            let sides = [grid.columns.len(), grid.rows.len()].map(|side| side as u32);
            let count = f64::from(sides[0]) * f64::from(sides[1]);
            let times = (MOST_PIXELS / count).sqrt().min(1.0);
            let out = sides.map(|side| ((f64::from(side) * times).ceil() as u32).max(1));
            let part = part([left, top, sides[0], sides[1]], out);
            let at = part.place(source.size());
            let mut bytes = room(out)?;
            let mut canvas = whole(&mut bytes, out);
            pick(source, &at.canvas, &mut canvas);
            if !look.adjust.is_nothing() {
                let tones = look.adjust.tones();
                canvas.rows(|_, row| tones.apply(row));
            }
            let goes_on = |_| is_needed();
            if !over.draw(&needed, self, &at, painter, &mut canvas, &goes_on)? {
                return Ok(false);
            }
            let tone = Grid::new(object, pixelate, &at, out).levels(&canvas).tone();
            let known = Known {
                look: *look,
                place,
                below,
                tone,
            };
            self.0.insert(object.id, known);
        }
        Ok(true)
    }
}

/// Copies to each pixel of a canvas the one of the original that is in its middle, without mixing any. What is out of the
/// picture stays transparent. Only the original is used: who saves has no smaller versions, and has to find the same.
fn pick(source: &Source, to_canvas: &Affine, canvas: &mut Canvas) {
    let original = source.original();
    let bytes = original.bytes();
    let back = to_canvas.inverse();
    let [width, height] = original.size;
    canvas.rows(|number, row| {
        for (column, pixel) in row.as_chunks_mut::<PIXEL_BYTES>().0.iter_mut().enumerate() {
            let [x, y] = back.apply([column as f64 + 0.5, number as f64 + 0.5]);
            if (0.0..f64::from(width)).contains(&x) && (0.0..f64::from(height)).contains(&y) {
                let start = (y as usize * width as usize + x as usize) * PIXEL_BYTES;
                pixel.copy_from_slice(&bytes[start..][..PIXEL_BYTES]);
            }
        }
    });
}
