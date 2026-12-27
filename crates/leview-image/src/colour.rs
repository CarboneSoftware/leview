//! Colour profiles: what a file says its numbers mean, turned into sRGB for the screen (FR-05).

use std::sync::Arc;

use moxcms::{
    CicpColorPrimaries, CicpProfile, ColorProfile, DataColorSpace, Layout, MatrixCoefficients,
    ToneReprCurve, TransferCharacteristics, Transform8BitExecutor, TransformOptions,
};

use crate::Channels;

/// Turns the pixels of a picture into red, green, blue and alpha, in sRGB.
pub struct Colour {
    channels: Channels,
    /// None for a file without a profile, whose numbers are taken as sRGB.
    transform: Option<Arc<Transform8BitExecutor>>,
}

impl Colour {
    /// A profile that cannot be read, or that is for other channels, is ignored: the picture is worth more
    /// than its exact colours.
    pub fn new(channels: Channels, profile: Option<&[u8]>) -> Self {
        let transform = profile.and_then(|profile| {
            let profile = read(profile, channels)?;
            profile
                .create_transform_8bit(
                    layout(channels),
                    &ColorProfile::new_srgb(),
                    // The one with alpha, if the source has it.
                    output(channels),
                    TransformOptions::default(),
                )
                .ok()
        });
        Self {
            channels,
            transform,
        }
    }

    /// Converts some pixels. `rgba` has room for them.
    pub fn convert(&self, pixels: &[u8], rgba: &mut [u8]) {
        if let Some(transform) = &self.transform {
            let converted = if output(self.channels) == Layout::Rgba {
                transform.transform(pixels, rgba)
            } else {
                // It writes three channels, which then make room for the fourth, from the last one.
                let count = rgba.len() / 4;
                let result = transform.transform(pixels, &mut rgba[..count * 3]);
                for pixel in (0..count).rev() {
                    rgba.copy_within(pixel * 3..pixel * 3 + 3, pixel * 4);
                    rgba[pixel * 4 + 3] = 255;
                }
                result
            };
            if converted.is_ok() {
                return;
            }
        }
        let rgba = rgba.as_chunks_mut::<4>().0.iter_mut();
        let pixels = pixels.chunks_exact(self.channels.count());
        for (pixel, rgba) in pixels.zip(rgba) {
            rgba.copy_from_slice(&match *pixel {
                [gray] => [gray, gray, gray, 255],
                [gray, alpha] => [gray, gray, gray, alpha],
                [red, green, blue] => [red, green, blue, 255],
                [cyan, magenta, yellow, black] if self.channels == Channels::Cmyk => {
                    let light = |ink| times(255 - ink, 255 - black);
                    [light(cyan), light(magenta), light(yellow), 255]
                }
                [red, green, blue, alpha] => [red, green, blue, alpha],
                _ => [0; 4],
            });
        }
    }
}

/// Turns samples of 16 bits, in the byte order of this computer, into sRGB before they lose half of them,
/// which in a linear or a very wide profile would show as bands. It says whether it did: it does nothing
/// without a profile, or if they are not red, green and blue.
pub fn convert_deep(channels: Channels, profile: Option<&[u8]>, pixels: &mut [u8]) -> bool {
    let (Channels::Rgb | Channels::Rgba, Some(profile)) = (channels, profile) else {
        return false;
    };
    let Some(profile) = read(profile, channels) else {
        return false;
    };
    let layout = layout(channels);
    let options = TransformOptions::default();
    let srgb = ColorProfile::new_srgb();
    let Ok(transform) = profile.create_transform_16bit(layout, &srgb, layout, options) else {
        return false;
    };
    // By parts, so that there is never a second copy of the picture.
    let mut source = vec![0; channels.count() * 4096];
    let mut converted = source.clone();
    pixels.chunks_mut(source.len() * 2).all(|bytes| {
        let source = &mut source[..bytes.len() / 2];
        let converted = &mut converted[..bytes.len() / 2];
        for (sample, bytes) in source.iter_mut().zip(bytes.as_chunks::<2>().0) {
            *sample = u16::from_ne_bytes(*bytes);
        }
        let done = transform.transform(source, converted).is_ok();
        for (sample, bytes) in converted
            .iter()
            .zip(bytes.as_chunks_mut::<2>().0.iter_mut())
        {
            bytes.copy_from_slice(&sample.to_ne_bytes());
        }
        done
    })
}

/// The profile of numbers that are the amount of light, with the colours of sRGB: what the formats with floating
/// point have.
pub fn linear_profile() -> Option<Vec<u8>> {
    const LINEAR: u8 = 8;
    profile_of_numbers(1, LINEAR)
}

/// A profile for the numbers with which videos, HEIC and AVIF say their colours (ITU-T H.273). Nothing if they are
/// those of sRGB, or are not known.
pub fn profile_of_numbers(primaries: u8, transfer: u8) -> Option<Vec<u8>> {
    const UNSPECIFIED: u8 = 2;
    const BT709: u8 = 1;
    const SRGB: u8 = 13;
    const PQ: u8 = 16;
    const HLG: u8 = 18;
    let primaries = if primaries == UNSPECIFIED {
        BT709
    } else {
        primaries
    };
    let transfer = match transfer {
        // A screen shows these like sRGB.
        1 | UNSPECIFIED | 6 | 14 | 15 => SRGB,
        other => other,
    };
    if (primaries, transfer) == (BT709, SRGB) {
        return None;
    }
    let light: Option<fn(f64) -> f64> = match transfer {
        PQ => Some(light_of_pq),
        HLG => Some(light_of_hlg),
        _ => None,
    };
    let mut profile = ColorProfile::new_srgb();
    let numbers = CicpProfile {
        color_primaries: CicpColorPrimaries::try_from(primaries).ok()?,
        transfer_characteristics: TransferCharacteristics::try_from(match light {
            Some(_) => SRGB,
            None => transfer,
        })
        .ok()?,
        matrix_coefficients: MatrixCoefficients::Identity,
        full_range: true,
    };
    ToneReprCurve::try_from(numbers.transfer_characteristics).ok()?;
    // What it returns is not whether it could: it keeps the numbers if it knows their colours.
    profile.cicp = None;
    profile.update_rgb_colorimetry_from_cicp(numbers);
    profile.cicp.take()?;
    if let Some(light) = light {
        const STEPS: u16 = 4095;
        let curve = (0..=STEPS).map(|step| {
            let light = light(f64::from(step) / f64::from(STEPS)) / WHITE;
            (light.clamp(0.0, 1.0) * 65_535.0).round() as u16
        });
        let curve = ToneReprCurve::Lut(curve.collect());
        profile.red_trc = Some(curve.clone());
        profile.green_trc = Some(curve.clone());
        profile.blue_trc = Some(curve);
    }
    profile.encode().ok()
}

/// The light of the white of a page in a picture with more light than a screen, in candelas per square metre (ITU-R
/// BT.2408). What has more is white.
const WHITE: f64 = 203.0;

fn light_of_pq(value: f64) -> f64 {
    let power = value.powf(32.0 / 2523.0);
    let part = (power - 0.835_937_5).max(0.0) / (18.851_562_5 - 18.6875 * power);
    10_000.0 * part.powf(16_384.0 / 2610.0)
}

/// On a screen of 1000 candelas.
fn light_of_hlg(value: f64) -> f64 {
    let scene = if value <= 0.5 {
        value * value / 3.0
    } else {
        (((value - 0.559_910_73) / 0.178_832_77).exp() + 0.284_668_92) / 12.0
    };
    1000.0 * scene.powf(1.2)
}

fn read(profile: &[u8], channels: Channels) -> Option<ColorProfile> {
    let expected = match channels {
        Channels::Gray | Channels::GrayAlpha => DataColorSpace::Gray,
        Channels::Rgb | Channels::Rgba => DataColorSpace::Rgb,
        Channels::Cmyk => DataColorSpace::Cmyk,
    };
    ColorProfile::new_from_slice(profile)
        .ok()
        .filter(|profile| profile.color_space == expected)
}

fn layout(channels: Channels) -> Layout {
    match channels {
        Channels::Gray => Layout::Gray,
        Channels::GrayAlpha => Layout::GrayAlpha,
        Channels::Rgb => Layout::Rgb,
        // For this library, ink also has the four channels of this one.
        Channels::Rgba | Channels::Cmyk => Layout::Rgba,
    }
}

fn output(channels: Channels) -> Layout {
    if channels.alpha().is_some() {
        Layout::Rgba
    } else {
        Layout::Rgb
    }
}

/// The product of two fractions of 255.
pub fn times(one: u8, other: u8) -> u8 {
    let product = u32::from(one) * u32::from(other) + 128;
    ((product + (product >> 8)) >> 8) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn converted(channels: Channels, profile: Option<&ColorProfile>, pixels: &[u8]) -> Vec<u8> {
        let profile = profile.map(|profile| profile.encode().unwrap());
        let mut rgba = vec![0; pixels.len() / channels.count() * 4];
        Colour::new(channels, profile.as_deref()).convert(pixels, &mut rgba);
        rgba
    }

    #[test]
    fn without_a_profile_the_numbers_do_not_change() {
        assert_eq!(converted(Channels::Gray, None, &[7]), [7, 7, 7, 255]);
        assert_eq!(converted(Channels::GrayAlpha, None, &[7, 9]), [7, 7, 7, 9]);
        assert_eq!(converted(Channels::Rgb, None, &[1, 2, 3]), [1, 2, 3, 255]);
        assert_eq!(
            converted(Channels::Rgba, None, &[1, 2, 3, 4, 5, 6, 7, 8]),
            [1, 2, 3, 4, 5, 6, 7, 8]
        );
    }

    #[test]
    fn numbers_can_be_a_profile() {
        let seen = |primaries, transfer, sample: u8| {
            let profile = profile_of_numbers(primaries, transfer).unwrap();
            let mut pixels = [sample; 6].map(|value| u16::from(value) * 257);
            let mut bytes: Vec<u8> = pixels
                .iter()
                .flat_map(|value| value.to_ne_bytes())
                .collect();
            assert!(convert_deep(Channels::Rgb, Some(&profile), &mut bytes));
            for (pixel, bytes) in pixels.iter_mut().zip(bytes.as_chunks::<2>().0) {
                *pixel = u16::from_ne_bytes(*bytes) >> 8;
            }
            assert!(pixels.iter().all(|value| value.abs_diff(pixels[0]) <= 1));
            pixels[0]
        };
        // Half of the light.
        assert!(seen(1, 8, 128).abs_diff(188) <= 1);
        // The white of a page in pictures with more light than a screen, and what has more.
        assert!(seen(9, 16, 148) >= 250);
        assert_eq!(seen(9, 16, 255), 255);
        assert!(seen(9, 18, 191) >= 250);
        assert!(seen(9, 16, 77) < 120);
        // Those of sRGB, and those that nobody knows.
        assert_eq!(profile_of_numbers(1, 13), None);
        assert_eq!(profile_of_numbers(2, 2), None);
        assert_eq!(profile_of_numbers(200, 13), None);
        assert_eq!(profile_of_numbers(9, 200), None);
        // The green of a phone is more vivid than any of sRGB.
        let phone = profile_of_numbers(12, 13).unwrap();
        let phone = Colour::new(Channels::Rgb, Some(&phone));
        let mut pixel = [0; 4];
        phone.convert(&[100, 180, 90], &mut pixel);
        assert!(pixel[0] < 90 && pixel[1] > 180, "{pixel:?}");
    }

    #[test]
    fn ink_darkens() {
        let inks = [0, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0, 255, 0, 255, 0, 128];
        assert_eq!(
            converted(Channels::Cmyk, None, &inks),
            [
                255, 255, 255, 255, 0, 255, 255, 255, 0, 0, 0, 255, 127, 0, 127, 255
            ]
        );
    }

    #[test]
    fn a_profile_changes_the_colours_and_not_the_alpha() {
        let adobe = ColorProfile::new_adobe_rgb();
        // This green of Adobe RGB is more vivid than any of sRGB, and this grey is the same in both.
        for (channels, pixels) in [
            (Channels::Rgb, &[100, 180, 90, 128, 128, 128][..]),
            (Channels::Rgba, &[100, 180, 90, 40, 128, 128, 128, 0]),
        ] {
            let rgba = converted(channels, Some(&adobe), pixels);
            assert!(
                rgba[0] < 70 && rgba[1].abs_diff(181) < 4 && rgba[2] < 90,
                "{rgba:?}"
            );
            assert!(rgba[4..7].iter().all(|value| value.abs_diff(128) < 3));
            let alpha = if channels == Channels::Rgba {
                [40, 0]
            } else {
                [255, 255]
            };
            assert_eq!([rgba[3], rgba[7]], alpha);
        }
    }

    #[test]
    fn a_profile_of_other_channels_or_broken_is_ignored() {
        let gray = ColorProfile::new_gray_with_gamma(1.0);
        assert_eq!(
            converted(Channels::Rgb, Some(&gray), &[1, 2, 3]),
            [1, 2, 3, 255]
        );
        assert!(converted(Channels::Gray, Some(&gray), &[60])[0] > 100);
        let mut rgba = [0; 4];
        Colour::new(Channels::Rgb, Some(b"not a profile")).convert(&[1, 2, 3], &mut rgba);
        assert_eq!(rgba, [1, 2, 3, 255]);
    }

    #[test]
    fn deep_pixels_are_converted_with_all_their_bits() {
        let adobe = ColorProfile::new_adobe_rgb().encode().unwrap();
        let mut pixels = [100, 180, 90, 128, 128, 128]
            .map(|value: u16| (value * 257).to_ne_bytes())
            .concat();
        assert!(convert_deep(Channels::Rgb, Some(&adobe), &mut pixels));
        let sample = |index: usize| u16::from_ne_bytes([pixels[index * 2], pixels[index * 2 + 1]]);
        assert!(sample(0) < 70 * 257 && sample(4).abs_diff(128 * 257) < 3 * 257);
        assert!(!convert_deep(Channels::Rgb, None, &mut pixels));
        assert!(!convert_deep(Channels::Cmyk, Some(&adobe), &mut pixels));
    }
}
