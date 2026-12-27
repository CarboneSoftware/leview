//! Turns, flips, the angle that straightens and the crop (FR-12): where each point of the original goes.

use serde::{Deserialize, Serialize};

use crate::limits::IMAGE_SIDE;
use crate::picture::Size;

/// The largest angle that straightens, in tenths of a degree.
pub const MOST_TILT: i16 = 450;
/// What the arithmetic loses, in pixels. What is out of the picture by less than this is inside.
const LOST: f64 = 1e-6;

/// `x' = a x + b y + e`, `y' = c x + d y + f`, with `y` going down.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Affine {
    /// `[[a, b], [c, d]]`.
    pub turn: [[f64; 2]; 2],
    /// `[e, f]`.
    pub shift: [f64; 2],
}

impl Affine {
    pub fn scale([across, down]: [f64; 2]) -> Self {
        Self {
            turn: [[across, 0.0], [0.0, down]],
            shift: [0.0; 2],
        }
    }

    pub fn shift(shift: [f64; 2]) -> Self {
        Self {
            shift,
            ..Self::scale([1.0; 2])
        }
    }

    pub fn apply(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|axis| self.turn[axis][0] * x + self.turn[axis][1] * y + self.shift[axis])
    }

    /// This one first, and then the other one.
    pub fn then(&self, next: &Self) -> Self {
        Self {
            turn: product(next.turn, self.turn),
            shift: next.apply(self.shift),
        }
    }

    /// The way back. None of those of this module flattens the picture, so there always is one.
    pub fn inverse(&self) -> Self {
        let [[a, b], [c, d]] = self.turn;
        let area = a * d - b * c;
        let turn = [[d / area, -b / area], [-c / area, a / area]];
        let back = Self {
            turn,
            shift: [0.0; 2],
        };
        let [x, y] = back.apply(self.shift);
        Self {
            turn,
            shift: [-x, -y],
        }
    }
}

fn product(one: [[f64; 2]; 2], other: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    [0, 1].map(|row| {
        [0, 1].map(|column| one[row][0] * other[0][column] + one[row][1] * other[1][column])
    })
}

/// Where the original goes in a picture of this size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection {
    pub affine: Affine,
    pub size: Size,
}

/// The part of the picture that is kept. It is upright in the result, whatever the angle of the picture is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    /// In the original.
    pub centre: [f64; 2],
    /// Across and down in the result.
    pub size: Size,
}

/// The default leaves the picture as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Geometry {
    /// The picture is mirrored from side to side before anything else. From top to bottom is the same with two turns
    /// more, so there is only one way of saying each thing.
    mirrored: bool,
    /// Quarter turns to the right, after that.
    turns: u8,
    /// Tenths of a degree to the right, at the end.
    tilt: i16,
    /// What the user has asked for. With another angle it may not fit, and then what is kept is smaller, but this stays:
    /// without the angle it is whole again.
    crop: Option<Crop>,
}

impl Geometry {
    pub fn tilt(&self) -> i16 {
        self.tilt
    }

    pub fn set_tilt(&mut self, tilt: i16) {
        self.tilt = tilt.clamp(-MOST_TILT, MOST_TILT);
    }

    pub fn has_crop(&self) -> bool {
        self.crop.is_some()
    }

    pub fn set_crop(&mut self, crop: Option<Crop>) {
        self.crop = crop;
    }

    /// Quarter turns to the right of what is seen, or to the left if it is less than 0.
    pub fn turn(&mut self, quarters: i8) {
        self.turns = (self.turns as i8 + quarters).rem_euclid(4) as u8;
        if quarters % 2 != 0
            && let Some(crop) = &mut self.crop
        {
            crop.size.reverse();
        }
    }

    /// Mirrors what is seen from side to side.
    pub fn flip_across(&mut self) {
        // A turn seen in a mirror goes the other way.
        self.mirrored = !self.mirrored;
        self.turns = (4 - self.turns % 4) % 4;
        self.tilt = -self.tilt;
    }

    /// Mirrors what is seen from top to bottom.
    pub fn flip_down(&mut self) {
        self.flip_across();
        self.turn(2);
    }

    pub(super) fn is_on_its_side(&self) -> bool {
        self.turns % 2 == 1
    }

    /// The size of the picture after its quarter turns.
    pub fn turned(&self, picture: Size) -> Size {
        let [width, height] = picture;
        if self.is_on_its_side() {
            [height, width]
        } else {
            picture
        }
    }

    /// From the original to the result, around the same point.
    pub(super) fn linear(&self) -> Affine {
        let mirror = Affine::scale([if self.mirrored { -1.0 } else { 1.0 }, 1.0]);
        let quarter = match self.turns % 4 {
            0 => [[1.0, 0.0], [0.0, 1.0]],
            1 => [[0.0, -1.0], [1.0, 0.0]],
            2 => [[-1.0, 0.0], [0.0, -1.0]],
            _ => [[0.0, 1.0], [-1.0, 0.0]],
        };
        let tilt = if self.tilt == 0 {
            [[1.0, 0.0], [0.0, 1.0]]
        } else {
            let (sin, cos) = (f64::from(self.tilt) / 10.0).to_radians().sin_cos();
            [[cos, -sin], [sin, cos]]
        };
        Affine {
            turn: product(product(tilt, quarter), mirror.turn),
            shift: [0.0; 2],
        }
    }

    /// How far a rectangle of the result goes from its centre in the original, across and down.
    pub(super) fn reach(&self, size: [f64; 2]) -> [f64; 2] {
        let back = self.linear().inverse().turn;
        [0, 1].map(|axis| (back[axis][0].abs() * size[0] + back[axis][1].abs() * size[1]) / 2.0)
    }

    /// Whether all of a rectangle of the result is in the picture.
    pub(super) fn is_inside(&self, picture: Size, centre: [f64; 2], size: [f64; 2]) -> bool {
        let reach = self.reach(size);
        (0..2).all(|axis| {
            let side = f64::from(picture[axis]);
            centre[axis] - reach[axis] >= -LOST && centre[axis] + reach[axis] <= side + LOST
        })
    }

    /// What is kept: what the user has asked for or, if it does not fit, the largest one with its proportion.
    pub fn kept(&self, picture: Size) -> Crop {
        let wanted = self.crop.unwrap_or(Crop {
            centre: picture.map(|side| f64::from(side) / 2.0),
            size: self.turned(picture),
        });
        self.fitted(picture, wanted)
    }

    pub(super) fn fitted(&self, picture: Size, wanted: Crop) -> Crop {
        let size = wanted.size.map(|side| f64::from(side.max(1)));
        // Only a crop that comes from elsewhere has its centre out of the picture.
        let mut centre =
            [0, 1].map(|axis| wanted.centre[axis].clamp(0.5, f64::from(picture[axis]) - 0.5));
        let reach = self.reach(size);
        let part = (0..2)
            .map(|axis| {
                let room = centre[axis].min(f64::from(picture[axis]) - centre[axis]);
                (room + LOST) / reach[axis]
            })
            .fold(1.0, f64::min);
        // A whole pixel less at most, and never none.
        let mut size = size.map(|side| ((side * part + LOST).floor() as u32).clamp(1, IMAGE_SIDE));
        if size.contains(&1) {
            // The side that could not be smaller leaves less room for the other one.
            let long = usize::from(size[1] > size[0]);
            let room = centre.map(|at| at * 2.0);
            let [thin, one] = [1 - long, long].map(|side| {
                let mut unit = [0.0; 2];
                unit[side] = 1.0;
                self.reach(unit).map(|reach| reach * 2.0)
            });
            // Without an angle, a side of the result goes along only one of the original.
            for axis in (0..2).filter(|axis| one[*axis] > LOST) {
                let room = room[axis].min(2.0 * f64::from(picture[axis]) - room[axis]);
                let most = ((room - thin[axis] + LOST) / one[axis]).floor();
                size[long] = size[long].min(most.max(1.0) as u32);
            }
        }
        let reach = self.reach(size.map(f64::from));
        for axis in 0..2 {
            let (first, last) = (reach[axis], f64::from(picture[axis]) - reach[axis]);
            // In a picture of one pixel nothing fits with an angle, and then it is in the middle.
            centre[axis] = if first < last {
                centre[axis].clamp(first, last)
            } else {
                f64::from(picture[axis]) / 2.0
            };
        }
        if self.tilt == 0 {
            // On whole pixels, so that nothing is mixed.
            let sides = if self.is_on_its_side() {
                [size[1], size[0]]
            } else {
                size
            };
            for axis in 0..2 {
                let half = f64::from(sides[axis]) / 2.0;
                let last = f64::from(picture[axis].saturating_sub(sides[axis]));
                centre[axis] = (centre[axis] - half).round().clamp(0.0, last) + half;
            }
        }
        Crop { centre, size }
    }

    /// The transform T of the architecture: what is saved.
    pub fn result(&self, picture: Size) -> Projection {
        let Crop { centre, size } = self.kept(picture);
        self.around(centre, size)
    }

    /// The whole picture with its turns and its angle, and nothing cropped. With an angle, the corners have nothing.
    pub fn whole(&self, picture: Size) -> Projection {
        let centre = picture.map(|side| f64::from(side) / 2.0);
        let turn = self.linear().turn;
        let size = [0, 1].map(|axis| {
            let [across, down] =
                [0, 1].map(|side| turn[axis][side].abs() * f64::from(picture[side]));
            ((across + down - LOST).ceil() as u32).max(1)
        });
        self.around(centre, size)
    }

    fn around(&self, centre: [f64; 2], size: Size) -> Projection {
        let affine = Affine::shift(centre.map(|side| -side))
            .then(&self.linear())
            .then(&Affine::shift(size.map(|side| f64::from(side) / 2.0)));
        Projection { affine, size }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: Size = [400, 300];

    fn near(one: [f64; 2], other: [f64; 2]) -> bool {
        (0..2).all(|axis| (one[axis] - other[axis]).abs() < 1e-6)
    }

    /// Every combination of turns and flips, each one reached by pressing the buttons.
    fn orientations() -> Vec<Geometry> {
        let mut all = Vec::new();
        for turns in 0..4 {
            for (across, down) in [(false, false), (true, false), (false, true), (true, true)] {
                let mut geometry = Geometry::default();
                geometry.turn(turns);
                if across {
                    geometry.flip_across();
                }
                if down {
                    geometry.flip_down();
                }
                all.push(geometry);
            }
        }
        all
    }

    #[test]
    fn each_button_turns_what_is_seen() {
        // Where the top left corner of the original goes, and then the top right one.
        let corners = |geometry: &Geometry| {
            let Projection { affine, size } = geometry.result(PICTURE);
            (affine.apply([0.0, 0.0]), affine.apply([400.0, 0.0]), size)
        };
        let mut right = Geometry::default();
        right.turn(1);
        assert_eq!(corners(&right), ([300.0, 0.0], [300.0, 400.0], [300, 400]));
        let mut left = Geometry::default();
        left.turn(-1);
        assert_eq!(corners(&left), ([0.0, 400.0], [0.0, 0.0], [300, 400]));
        let mut across = Geometry::default();
        across.flip_across();
        assert_eq!(corners(&across), ([400.0, 0.0], [0.0, 0.0], [400, 300]));
        let mut down = Geometry::default();
        down.flip_down();
        assert_eq!(corners(&down), ([0.0, 300.0], [400.0, 300.0], [400, 300]));

        // What is flipped is what is seen, after a turn too: the corner at the right goes to the left.
        right.flip_across();
        assert_eq!(corners(&right).0, [0.0, 0.0]);
    }

    #[test]
    fn what_is_undone_by_hand_is_as_at_the_beginning() {
        for start in orientations() {
            for tilt in [0, 35, -450] {
                let mut start = start;
                start.set_tilt(tilt);
                start.set_crop(Some(Crop {
                    centre: [100.0, 90.0],
                    size: [60, 40],
                }));
                let mut geometry = start;
                for _ in 0..4 {
                    geometry.turn(1);
                }
                assert_eq!(geometry, start);
                geometry.turn(-1);
                geometry.turn(1);
                assert_eq!(geometry, start);
                geometry.flip_across();
                assert_ne!(geometry, start);
                geometry.flip_across();
                assert_eq!(geometry, start);
                geometry.flip_down();
                geometry.flip_down();
                assert_eq!(geometry, start);
                // Both flips are half a turn.
                geometry.flip_across();
                geometry.flip_down();
                let mut half = start;
                half.turn(2);
                assert_eq!(geometry, half);
            }
        }
    }

    #[test]
    fn a_turn_or_a_flip_moves_what_is_seen_and_nothing_else() {
        // With any crop and angle, each point of the result goes where the button says.
        for start in orientations() {
            for tilt in [0, 1, 123, -300, 450] {
                for crop in [None, Some([60, 40])] {
                    let mut start = start;
                    start.set_tilt(tilt);
                    start.set_crop(crop.map(|size| Crop {
                        centre: [150.0, 120.0],
                        size,
                    }));
                    let before = start.result(PICTURE);
                    let [width, height] = before.size.map(f64::from);
                    let point = [160.0, 131.0];
                    let [x, y] = before.affine.apply(point);
                    let check = |act: fn(&mut Geometry), expected: [f64; 2]| {
                        let mut geometry = start;
                        act(&mut geometry);
                        let place = geometry.result(PICTURE).affine.apply(point);
                        assert!(near(place, expected), "{start:?}: {place:?} {expected:?}");
                    };
                    check(|geometry| geometry.turn(1), [height - y, x]);
                    check(|geometry| geometry.turn(-1), [y, width - x]);
                    check(Geometry::flip_across, [width - x, y]);
                    check(Geometry::flip_down, [x, height - y]);
                }
            }
        }
    }

    #[test]
    fn an_angle_turns_to_the_right_and_leaves_no_empty_corner() {
        let mut geometry = Geometry::default();
        geometry.set_tilt(100);
        let Projection { affine, .. } = geometry.result(PICTURE);
        // What was at the right of the middle goes down.
        let ([middle, right], up) = (
            [[200.0, 150.0], [210.0, 150.0]].map(|at| affine.apply(at)),
            1,
        );
        assert!(right[up] > middle[up] && right[0] > middle[0]);

        for picture in [
            PICTURE,
            [300, 400],
            [4032, 3024],
            [5000, 7],
            [1, 1],
            [1, 900],
        ] {
            for start in orientations() {
                for tilt in (-450..=450).step_by(7) {
                    let mut geometry = start;
                    geometry.set_tilt(tilt);
                    let Projection { affine, size } = geometry.result(picture);
                    let back = affine.inverse();
                    let [width, height] = size.map(f64::from);
                    for corner in [[0.0, 0.0], [width, 0.0], [0.0, height], [width, height]] {
                        let place = back.apply(corner);
                        // In a picture of one pixel across, not even one fits.
                        let slack = if picture.contains(&1) { 0.3 } else { 1e-3 };
                        assert!(
                            (0..2).all(|axis| place[axis] >= -slack
                                && place[axis] <= f64::from(picture[axis]) + slack),
                            "{picture:?} {geometry:?}: {place:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn an_angle_keeps_the_proportion_and_all_that_fits() {
        let picture = [4000, 3000];
        for crop in [
            None,
            Some(Crop {
                centre: [1000.0, 800.0],
                size: [1600, 900],
            }),
        ] {
            let mut geometry = Geometry::default();
            geometry.set_crop(crop);
            let [width, height] = geometry.result(picture).size.map(f64::from);
            for tilt in [-450, -35, 1, 200] {
                geometry.set_tilt(tilt);
                let kept = geometry.kept(picture);
                let [new_width, new_height] = kept.size.map(f64::from);
                assert!((new_width / new_height - width / height).abs() < 0.003);
                assert_eq!(
                    kept.centre,
                    crop.map_or([2000.0, 1500.0], |crop| crop.centre)
                );
                // With two pixels more, it would be out of the picture, unless it is all that was asked for.
                let more = [new_width + 3.0, new_height + 3.0];
                assert!(
                    !geometry.is_inside(picture, kept.centre, more) || new_width == width,
                    "{tilt} {kept:?}"
                );
            }
            // Without the angle, it is whole again.
            geometry.set_tilt(0);
            assert_eq!(
                geometry.result(picture).size.map(f64::from),
                [width, height]
            );
        }
    }

    #[test]
    fn without_an_angle_every_pixel_goes_to_a_whole_pixel() {
        for start in orientations() {
            for (centre, size) in [([100.0, 90.0], [60, 41]), ([33.3, 77.7], [7, 9])] {
                let mut geometry = start;
                geometry.set_crop(Some(Crop { centre, size }));
                let Projection { affine, size: out } = geometry.result(PICTURE);
                assert_eq!(out, size);
                for corner in [[0.0, 0.0], [f64::from(out[0]), f64::from(out[1])]] {
                    let place = affine.inverse().apply(corner);
                    for axis in 0..2 {
                        assert_eq!(place[axis].fract(), 0.0, "{geometry:?}");
                        assert!((0.0..=f64::from(PICTURE[axis])).contains(&place[axis]));
                    }
                }
            }
        }
    }

    #[test]
    fn the_whole_picture_is_there_with_any_crop() {
        for start in orientations() {
            let mut geometry = start;
            geometry.set_crop(Some(Crop {
                centre: [100.0, 90.0],
                size: [60, 40],
            }));
            assert_eq!(geometry.whole(PICTURE).size, geometry.turned(PICTURE));
            geometry.set_tilt(-137);
            let Projection { affine, size } = geometry.whole(PICTURE);
            for corner in [[0.0, 0.0], [400.0, 0.0], [0.0, 300.0], [400.0, 300.0]] {
                let place = affine.apply(corner);
                assert!((0..2).all(
                    |axis| place[axis] >= -1e-6 && place[axis] <= f64::from(size[axis]) + 1e-6
                ));
            }
        }
    }

    #[test]
    fn it_survives_the_trip_to_another_process() {
        let mut geometry = Geometry::default();
        geometry.turn(3);
        geometry.flip_across();
        geometry.set_tilt(-35);
        geometry.set_crop(Some(Crop {
            centre: [100.5, 90.0],
            size: [61, 40],
        }));
        let text = serde_json::to_string(&geometry).unwrap();
        assert_eq!(
            text,
            r#"{"mirrored":true,"turns":1,"tilt":-35,"crop":{"centre":[100.5,90.0],"size":[61,40]}}"#
        );
        assert_eq!(serde_json::from_str::<Geometry>(&text).unwrap(), geometry);
    }

    #[test]
    fn a_crop_that_makes_no_sense_still_gives_a_picture() {
        for centre in [[-50.0, 1e9], [0.0, 0.0], [400.0, 300.0]] {
            for size in [[0, 0], [u32::MAX, 1], [9000, 9000]] {
                let mut geometry = Geometry::default();
                geometry.set_crop(Some(Crop { centre, size }));
                for tilt in [0, 33] {
                    geometry.set_tilt(tilt);
                    let [width, height] = geometry.result(PICTURE).size;
                    assert!((1..=500).contains(&width) && (1..=500).contains(&height));
                }
            }
        }
    }
}
