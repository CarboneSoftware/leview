//! A colour as a person chooses it: its hue, how pure it is and how bright.

/// Hue from 0 to 360, saturation and brightness from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsv {
    pub hue: f64,
    pub saturation: f64,
    pub brightness: f64,
}

impl Hsv {
    /// From `0xRRGGBB`. The hue of a grey is 0.
    pub fn from_rgb(colour: u32) -> Self {
        let [_, red, green, blue] = colour.to_be_bytes().map(|part| f64::from(part) / 255.0);
        let most = red.max(green).max(blue);
        let range = most - red.min(green).min(blue);
        let sixth = if range == 0.0 {
            0.0
        } else if most == red {
            (green - blue) / range
        } else if most == green {
            (blue - red) / range + 2.0
        } else {
            (red - green) / range + 4.0
        };
        Self {
            hue: (sixth * 60.0).rem_euclid(360.0),
            saturation: if most == 0.0 { 0.0 } else { range / most },
            brightness: most,
        }
    }

    pub fn to_rgb(self) -> u32 {
        let part = |offset: f64| {
            let at = (offset + self.hue / 60.0) % 6.0;
            let away = at.min(4.0 - at).clamp(0.0, 1.0);
            let part = self.brightness * (1.0 - self.saturation * away);
            (part * 255.0).round() as u8
        };
        u32::from_be_bytes([0, part(5.0), part(3.0), part(1.0)])
    }

    /// Takes another colour. What it does not say, such as the hue of a grey, stays as it was, so that the user
    /// does not lose it.
    pub fn follow(&mut self, colour: u32) {
        if self.to_rgb() == colour {
            return;
        }
        let new = Self::from_rgb(colour);
        *self = Self {
            hue: if new.saturation == 0.0 {
                self.hue
            } else {
                new.hue
            },
            saturation: if new.brightness == 0.0 {
                self.saturation
            } else {
                new.saturation
            },
            brightness: new.brightness,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_comes_back_as_it_was() {
        for red in (0..=255).step_by(15) {
            for green in (0..=255).step_by(15) {
                for blue in (0..=255).step_by(15) {
                    let colour = u32::from_be_bytes([0, red, green, blue]);
                    assert_eq!(Hsv::from_rgb(colour).to_rgb(), colour, "{colour:06X}");
                }
            }
        }
    }

    #[test]
    fn the_hue_goes_round_the_known_colours() {
        for (hue, colour) in [
            (0.0, 0xFF0000),
            (60.0, 0xFFFF00),
            (120.0, 0x00FF00),
            (180.0, 0x00FFFF),
            (240.0, 0x0000FF),
            (300.0, 0xFF00FF),
            (360.0, 0xFF0000),
        ] {
            let pure = Hsv {
                hue,
                saturation: 1.0,
                brightness: 1.0,
            };
            assert_eq!(pure.to_rgb(), colour, "{hue}");
            assert_eq!(Hsv::from_rgb(colour).hue, hue % 360.0);
        }
    }

    #[test]
    fn a_grey_does_not_lose_the_hue() {
        let mut chosen = Hsv::from_rgb(0xC13E95);
        let before = chosen;
        chosen.follow(0x808080);
        assert_eq!((chosen.hue, chosen.saturation), (before.hue, 0.0));
        chosen.follow(0x000000);
        assert_eq!((chosen.hue, chosen.brightness), (before.hue, 0.0));
        // What it already is does not move it.
        let mut same = Hsv {
            hue: 360.0,
            saturation: 1.0,
            brightness: 1.0,
        };
        same.follow(0xFF0000);
        assert_eq!(same.hue, 360.0);
    }
}
