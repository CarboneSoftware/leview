//! Brightness, contrast and saturation (FR-16).

use serde::{Deserialize, Serialize};

use crate::picture::PIXEL_BYTES;

/// The furthest that each value goes, up and down.
pub const MOST: i8 = 100;

/// Bits after the point in the arithmetic of the colours.
const POINT: u32 = 12;
const ONE: f32 = (1 << POINT) as f32;
/// How much blue, green and red count for how light a colour is (Rec. 709). They add up to one.
const WEIGHTS: [i32; 3] = [296, 2929, 871];

/// From -100 to 100 each. 0 leaves the image as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adjust {
    pub brightness: i8,
    pub contrast: i8,
    pub saturation: i8,
}

impl Adjust {
    pub fn is_nothing(self) -> bool {
        self == Self::default()
    }

    /// What it does to pixels of blue, green, red and alpha.
    pub fn tones(self) -> Tones {
        let part = |value: i8| f32::from(value.clamp(-MOST, MOST)) / f32::from(MOST);
        let (brightness, contrast, saturation) = (
            part(self.brightness),
            part(self.contrast),
            part(self.saturation),
        );
        // At -100: black, a flat grey and no colour. At 100: twice as bright, and the other two as far as is still of use.
        let gain = 1.0 + brightness;
        let slope = 1.0 + contrast * if contrast > 0.0 { 2.0 } else { 1.0 };
        let colour = 1.0 + saturation * if saturation > 0.0 { 1.5 } else { 1.0 };
        Tones {
            levels: std::array::from_fn(|level| {
                let level = level as f32 / 255.0 * gain;
                // What goes beyond white or black here may come back with the saturation.
                (((level - 0.5) * slope + 0.5) * 255.0 * 16.0).round() as i32
            }),
            colour: (colour * ONE).round() as i32,
        }
    }
}

/// The arithmetic of an [`Adjust`], ready to be applied. It is the same in every process, bit by bit.
pub struct Tones {
    /// Each level after the brightness and the contrast, in sixteenths.
    levels: [i32; 256],
    colour: i32,
}

impl Tones {
    pub fn apply(&self, pixels: &mut [u8]) {
        for pixel in pixels.as_chunks_mut::<PIXEL_BYTES>().0 {
            let [blue, green, red, _] = *pixel;
            let levels = [blue, green, red].map(|level| self.levels[usize::from(level)]);
            let light =
                (levels[0] * WEIGHTS[0] + levels[1] * WEIGHTS[1] + levels[2] * WEIGHTS[2]) >> POINT;
            for (channel, level) in pixel.iter_mut().zip(levels) {
                let level = light + (((level - light) * self.colour) >> POINT);
                *channel = ((level + 8) >> 4).clamp(0, 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adjusted(adjust: Adjust, pixel: [u8; 4]) -> [u8; 4] {
        let mut pixels = pixel;
        adjust.tones().apply(&mut pixels);
        pixels
    }

    fn with(brightness: i8, contrast: i8, saturation: i8) -> Adjust {
        Adjust {
            brightness,
            contrast,
            saturation,
        }
    }

    #[test]
    fn nothing_changes_nothing() {
        assert!(Adjust::default().is_nothing() && !with(0, 0, 1).is_nothing());
        for level in 0..=255_u8 {
            let pixel = [level, 255 - level, level / 2, level];
            let same = adjusted(Adjust::default(), pixel);
            for (one, other) in same.iter().zip(pixel) {
                assert!(one.abs_diff(other) <= 1, "{same:?} {pixel:?}");
            }
        }
    }

    #[test]
    fn each_control_does_what_its_name_says() {
        let pixel = [60, 100, 180, 77];
        let [blue, green, red, alpha] = adjusted(with(30, 0, 0), pixel);
        assert!(blue > 60 && green > 100 && red > 180);
        assert_eq!(alpha, 77);
        assert_eq!(adjusted(with(-100, 0, 0), pixel), [0, 0, 0, 77]);

        let [blue, _, red, _] = adjusted(with(0, 40, 0), pixel);
        assert!(blue < 60 && red > 180);
        let [blue, green, red, _] = adjusted(with(0, -100, 0), pixel);
        assert!(
            [blue, green, red]
                .iter()
                .all(|level| level.abs_diff(128) <= 1)
        );

        let [blue, _, red, _] = adjusted(with(0, 0, 50), pixel);
        assert!(blue < 60 && red > 180);
        let [blue, green, red, _] = adjusted(with(0, 0, -100), pixel);
        assert!(blue == green && green == red);
    }

    #[test]
    fn grey_stays_grey_with_any_saturation() {
        for saturation in [-100, -30, 30, 100] {
            for level in 0..=255 {
                let [blue, green, red, _] =
                    adjusted(with(0, 0, saturation), [level, level, level, 255]);
                assert!(blue == green && green == red && blue.abs_diff(level) <= 1);
            }
        }
    }

    #[test]
    fn more_is_never_less() {
        for value in -100..100 {
            for level in [10, 128, 240] {
                let light = |adjust| adjusted(adjust, [level; 4])[0];
                assert!(light(with(value, 0, 0)) <= light(with(value + 1, 0, 0)));
            }
        }
        // Values that nobody should write are the nearest right ones.
        assert_eq!(
            adjusted(with(127, 0, -128), [9, 80, 7, 1]),
            adjusted(with(100, 0, -100), [9, 80, 7, 1])
        );
    }
}
