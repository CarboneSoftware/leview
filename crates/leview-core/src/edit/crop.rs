//! The frame of the crop tool: what happens to it when the user pulls from it or picks a proportion (FR-12). All
//! distances are in pixels of the result.

use super::geometry::{Crop, Geometry};
use crate::picture::Size;

/// The steps with which the furthest place that still fits is looked for. After them, the error is far less than a pixel.
const STEPS: u32 = 40;
/// What the arithmetic loses.
const LOST: f64 = 1e-6;

/// The proportion that the frame keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Proportion {
    #[default]
    Free,
    /// That of the picture as it is seen.
    Original,
    Square,
    FourThree,
    ThreeTwo,
    SixteenNine,
}

impl Proportion {
    pub const ALL: [Self; 6] = [
        Self::Free,
        Self::Original,
        Self::Square,
        Self::FourThree,
        Self::ThreeTwo,
        Self::SixteenNine,
    ];

    /// How many times wider than tall. `turned` is the size of the picture after its quarter turns.
    pub fn ratio(self, turned: Size) -> Option<f64> {
        match self {
            Self::Free => None,
            Self::Original => Some(f64::from(turned[0]) / f64::from(turned[1])),
            Self::Square => Some(1.0),
            Self::FourThree => Some(4.0 / 3.0),
            Self::ThreeTwo => Some(3.0 / 2.0),
            Self::SixteenNine => Some(16.0 / 9.0),
        }
    }
}

/// Which edges of the frame are pulled: -1 is the left or the top one, 1 the other one, and 0 none of the two. Without
/// any edge, the whole frame moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle {
    pub across: i8,
    pub down: i8,
}

impl Handle {
    pub const INSIDE: Self = Self { across: 0, down: 0 };
    /// The one that the keyboard pulls.
    pub const LAST: Self = Self { across: 1, down: 1 };
}

/// The edges of a frame from the centre of the one that is pulled: first and last, across and down.
type Edges = [[f64; 2]; 2];

fn sides(edges: Edges) -> [f64; 2] {
    edges.map(|[first, last]| last - first)
}

impl Geometry {
    /// Where what is kept is in [`Geometry::whole`]: left, top, width and height.
    pub fn frame(&self, picture: Size) -> [f64; 4] {
        let Crop { centre, size } = self.kept(picture);
        let [x, y] = self.whole(picture).affine.apply(centre);
        let [width, height] = size.map(f64::from);
        [x - width / 2.0, y - height / 2.0, width, height]
    }

    /// The largest frame with a proportion in the place of another one.
    pub fn with_ratio(&self, picture: Size, frame: Crop, ratio: f64) -> Crop {
        let [width, height] = frame.size.map(f64::from);
        let new_width = (width.min(height * ratio) + LOST).floor().max(1.0);
        let new_height = (new_width / ratio).round().clamp(1.0, height);
        let size = [new_width as u32, new_height as u32];
        self.fitted(picture, Crop { size, ..frame })
    }

    /// The frame after pulling from it. `frame` is how it was before, and `by` how far the pointer has gone since then.
    /// It never leaves the picture, and it keeps the proportion if there is one.
    pub fn pulled(
        &self,
        picture: Size,
        frame: Crop,
        handle: Handle,
        by: [f64; 2],
        ratio: Option<f64>,
    ) -> Crop {
        if handle == Handle::INSIDE {
            return self.fitted_beside(picture, frame, by);
        }
        let half = frame.size.map(|side| f64::from(side) / 2.0);
        let from = half.map(|half| [-half, half]);
        let to = match ratio {
            Some(ratio) => {
                let to = with_proportion(from, handle, by, ratio);
                self.furthest(picture, frame.centre, from, to)
            }
            None => {
                // One after the other, so that it slides along an edge of the picture.
                let across = [pull(from[0], handle.across, by[0]), from[1]];
                let across = self.furthest(picture, frame.centre, from, across);
                let down = [across[0], pull(from[1], handle.down, by[1])];
                self.furthest(picture, frame.centre, across, down)
            }
        };
        let [width, height] = sides(to);
        let whole = |side: f64| (side + LOST).floor().max(1.0);
        let is_led_by_height = handle.across == 0;
        let size = match ratio {
            Some(ratio) if is_led_by_height => {
                let height = whole(height);
                [(height * ratio).round().max(1.0), height]
            }
            Some(ratio) => {
                let width = whole(width);
                [width, (width / ratio).round().max(1.0)]
            }
            None => [whole(width), whole(height)],
        };
        // The edge at the other side stays where it is.
        let edge = [handle.across, handle.down];
        let offset = [0, 1].map(|axis| match edge[axis] {
            1 => to[axis][0] + size[axis] / 2.0,
            -1 => to[axis][1] - size[axis] / 2.0,
            _ => f64::midpoint(to[axis][0], to[axis][1]),
        });
        let wanted = Crop {
            centre: self.beside(frame.centre, offset),
            size: size.map(|side| side as u32),
        };
        self.fitted(picture, wanted)
    }

    /// The point of the original that is so far from another one in the result.
    fn beside(&self, centre: [f64; 2], by: [f64; 2]) -> [f64; 2] {
        let [x, y] = self.linear().inverse().apply(by);
        [centre[0] + x, centre[1] + y]
    }

    /// The same frame in another place, or as near to it as it fits.
    fn fitted_beside(&self, picture: Size, frame: Crop, by: [f64; 2]) -> Crop {
        let reach = self.reach(frame.size.map(f64::from));
        let to = self.beside(frame.centre, by);
        let centre = [0, 1].map(|axis| {
            let last = f64::from(picture[axis]) - reach[axis];
            to[axis].min(last).max(reach[axis].min(last))
        });
        self.fitted(picture, Crop { centre, ..frame })
    }

    /// How far a frame that is inside can go towards another one.
    fn furthest(&self, picture: Size, centre: [f64; 2], from: Edges, to: Edges) -> Edges {
        let between = |part: f64| {
            [0, 1].map(|axis| {
                [0, 1].map(|edge| from[axis][edge] + (to[axis][edge] - from[axis][edge]) * part)
            })
        };
        let fits = |edges: Edges| {
            let middle = edges.map(|[first, last]| f64::midpoint(first, last));
            self.is_inside(picture, self.beside(centre, middle), sides(edges))
        };
        if fits(to) {
            return to;
        }
        let (mut inside, mut outside) = (0.0, 1.0);
        for _ in 0..STEPS {
            let middle = f64::midpoint(inside, outside);
            if fits(between(middle)) {
                inside = middle;
            } else {
                outside = middle;
            }
        }
        between(inside)
    }
}

/// Two edges after pulling from one of them, which never goes past the other one.
fn pull([first, last]: [f64; 2], edge: i8, by: f64) -> [f64; 2] {
    match edge {
        1 => [first, (last + by).max(first + 1.0)],
        -1 => [(first + by).min(last - 1.0), last],
        _ => [first, last],
    }
}

/// The same with a proportion: the pointer decides one side, and the other one follows.
fn with_proportion(from: Edges, handle: Handle, by: [f64; 2], ratio: f64) -> Edges {
    let [width, height] = sides([
        pull(from[0], handle.across, by[0]),
        pull(from[1], handle.down, by[1]),
    ]);
    let width = match (handle.across, handle.down) {
        (_, 0) => width,
        (0, _) => height * ratio,
        // From a corner, the frame reaches the pointer on the axis where it is further.
        _ => width.max(height * ratio),
    };
    let new = [width, width / ratio];
    let edge = [handle.across, handle.down];
    [0, 1].map(|axis| {
        let [first, last] = from[axis];
        match edge[axis] {
            1 => [first, first + new[axis]],
            -1 => [last - new[axis], last],
            _ => {
                let middle = f64::midpoint(first, last);
                [middle - new[axis] / 2.0, middle + new[axis] / 2.0]
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: Size = [4000, 3000];

    fn corners() -> impl Iterator<Item = Handle> {
        [-1, 0, 1]
            .into_iter()
            .flat_map(|across| [-1, 0, 1].map(|down| Handle { across, down }))
    }

    /// Left, top, right and bottom of a frame in the picture with its turns.
    fn edges(geometry: &Geometry, frame: Crop) -> [f64; 4] {
        let mut with = *geometry;
        with.set_crop(Some(frame));
        let [left, top, width, height] = with.frame(PICTURE);
        [left, top, left + width, top + height]
    }

    fn frame() -> Crop {
        Crop {
            centre: [2000.0, 1500.0],
            size: [1000, 600],
        }
    }

    #[test]
    fn each_handle_moves_only_its_edges() {
        let geometry = Geometry::default();
        let before = edges(&geometry, frame());
        assert_eq!(before, [1500.0, 1200.0, 2500.0, 1800.0]);
        for handle in corners() {
            let after = edges(
                &geometry,
                geometry.pulled(PICTURE, frame(), handle, [30.0, 20.0], None),
            );
            let moved: [f64; 4] = std::array::from_fn(|edge| after[edge] - before[edge]);
            let expected = match (handle.across, handle.down) {
                (0, 0) => [30.0, 20.0, 30.0, 20.0],
                (across, down) => [
                    if across == -1 { 30.0 } else { 0.0 },
                    if down == -1 { 20.0 } else { 0.0 },
                    if across == 1 { 30.0 } else { 0.0 },
                    if down == 1 { 20.0 } else { 0.0 },
                ],
            };
            assert_eq!(moved, expected, "{handle:?}");
        }
    }

    #[test]
    fn it_never_leaves_the_picture() {
        for turns in 0..4 {
            for tilt in [0, 60, -450] {
                let mut geometry = Geometry::default();
                geometry.turn(turns);
                geometry.set_tilt(tilt);
                let start = geometry.fitted(PICTURE, frame());
                for handle in corners() {
                    for by in [[9e4, 9e4], [-9e4, 50.0], [700.5, -9e4], [-3000.0, 0.0]] {
                        for ratio in [None, Some(1.0), Some(16.0 / 9.0)] {
                            let pulled = geometry.pulled(PICTURE, start, handle, by, ratio);
                            let size = pulled.size.map(f64::from);
                            assert!(size[0] >= 1.0 && size[1] >= 1.0);
                            assert!(
                                geometry.is_inside(PICTURE, pulled.centre, size),
                                "{geometry:?} {handle:?} {by:?} {pulled:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn it_slides_along_the_edges() {
        let geometry = Geometry::default();
        let bottom_right = Handle::LAST;
        let pulled = geometry.pulled(PICTURE, frame(), bottom_right, [9e4, 100.0], None);
        assert_eq!(edges(&geometry, pulled), [1500.0, 1200.0, 4000.0, 1900.0]);
        let moved = geometry.pulled(PICTURE, frame(), Handle::INSIDE, [-9e4, 100.0], None);
        assert_eq!(edges(&geometry, moved), [0.0, 1300.0, 1000.0, 1900.0]);
        // Past the other edge there is nothing: it stays as small as it can be.
        let small = geometry.pulled(PICTURE, frame(), bottom_right, [-9e4, -9e4], None);
        assert_eq!(edges(&geometry, small), [1500.0, 1200.0, 1501.0, 1201.0]);
    }

    #[test]
    fn it_keeps_its_proportion() {
        for proportion in Proportion::ALL {
            let Some(ratio) = proportion.ratio(PICTURE) else {
                assert_eq!(proportion, Proportion::Free);
                continue;
            };
            for tilt in [0, 77] {
                let mut geometry = Geometry::default();
                geometry.set_tilt(tilt);
                let start = geometry.with_ratio(PICTURE, geometry.kept(PICTURE), ratio);
                let start =
                    geometry.pulled(PICTURE, start, Handle::LAST, [-900.0, -900.0], Some(ratio));
                for handle in corners() {
                    for by in [[100.0, 40.0], [-300.0, 10.0], [5e4, 5e4]] {
                        let [width, height] = geometry
                            .pulled(PICTURE, start, handle, by, Some(ratio))
                            .size
                            .map(f64::from);
                        // It is as near as whole pixels allow.
                        assert!(
                            (width - height * ratio).abs() <= ratio.max(1.0) + 0.5,
                            "{proportion:?} {tilt} {handle:?} {by:?}: {width} x {height}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_proportion_is_the_largest_one_in_its_place() {
        let geometry = Geometry::default();
        let whole = geometry.kept(PICTURE);
        for (proportion, size) in [
            (Proportion::Original, [4000, 3000]),
            (Proportion::Square, [3000, 3000]),
            (Proportion::FourThree, [4000, 3000]),
            (Proportion::ThreeTwo, [4000, 2667]),
            (Proportion::SixteenNine, [4000, 2250]),
        ] {
            let ratio = proportion.ratio(PICTURE).unwrap();
            assert_eq!(geometry.with_ratio(PICTURE, whole, ratio).size, size);
        }
        let placed = Crop {
            centre: [700.0, 700.0],
            size: [900, 1200],
        };
        let square = geometry.with_ratio(PICTURE, placed, 1.0);
        assert_eq!(edges(&geometry, square), [250.0, 250.0, 1150.0, 1150.0]);
        // The original one follows the turns.
        let ratio = Proportion::Original.ratio([3000, 4000]).unwrap();
        assert_eq!(ratio, 0.75);
    }

    #[test]
    fn with_a_turn_the_pointer_still_pulls_from_what_it_sees() {
        let mut geometry = Geometry::default();
        geometry.turn(1);
        geometry.flip_across();
        let before = edges(&geometry, frame());
        let right = Handle { across: 1, down: 0 };
        let pulled = geometry.pulled(PICTURE, frame(), right, [50.0, 0.0], None);
        let after = edges(&geometry, pulled);
        assert_eq!(after, [before[0], before[1], before[2] + 50.0, before[3]]);
    }
}
