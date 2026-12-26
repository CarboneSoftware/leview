//! Design tokens: a mirror of `design/tokens.json`, plus the accent rule of `derive()` in
//! `design/source/src/tokens.mjs`. A test compares both.
#![cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "the whole design is mirrored; later phases use the rest"
    )
)]

use std::sync::Arc;

use gpui::{App, BoxShadow, FontFeatures, FontWeight, Global, Rgba, Styled, WindowAppearance, px};
use leview_core::settings::Preset;

/// Theme in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

impl From<WindowAppearance> for Mode {
    fn from(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
        }
    }
}

const fn hex(value: u32) -> Rgba {
    hex_alpha(value, 1.0)
}

const fn hex_alpha(value: u32, alpha: f32) -> Rgba {
    Rgba {
        r: ((value >> 16) & 0xFF) as f32 / 255.0,
        g: ((value >> 8) & 0xFF) as f32 / 255.0,
        b: (value & 0xFF) as f32 / 255.0,
        a: alpha,
    }
}

/// A set of colours whose names in the design are kept, so a test can compare them.
macro_rules! colours {
    ($(#[$meta:meta])* $set:ident { $($field:ident: $name:literal,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $set {
            $(pub $field: Rgba,)*
        }

        impl $set {
            #[cfg(test)]
            fn named(&self) -> Vec<(&'static str, Rgba)> {
                vec![$(($name, self.$field),)*]
            }
        }
    };
}

colours! {
    /// Colours that do not depend on the accent.
    Palette {
        stage: "stage",
        surface: "surface",
        raised: "raised",
        hover: "hover",
        pressed: "pressed",
        line: "line",
        line_strong: "line-strong",
        text: "text",
        text_2: "text-2",
        text_off: "text-off",
        danger: "danger",
        danger_text: "danger-text",
        on_danger: "on-danger",
        danger_hover: "danger-hover",
        close_hover: "close-hover",
        warning: "warning",
        success: "success",
        scrim: "scrim",
        check_a: "check-a",
        check_b: "check-b",
        shadow: "shadow",
    }
}

const LIGHT: Palette = Palette {
    stage: hex(0xE3E3E3),
    surface: hex(0xF7F7F7),
    raised: hex(0xFFFFFF),
    hover: hex(0xEAEAEA),
    pressed: hex(0xDDDDDD),
    line: hex(0xD2D2D2),
    line_strong: hex(0x7A7A7A),
    text: hex(0x1A1A1A),
    text_2: hex(0x555555),
    text_off: hex(0x9A9A9A),
    danger: hex(0xB3261E),
    danger_text: hex(0xA8221A),
    on_danger: hex(0xFFFFFF),
    danger_hover: hex(0x96201A),
    close_hover: hex(0xC42B1C),
    warning: hex(0x7D4E00),
    success: hex(0x1E6B3A),
    scrim: hex_alpha(0x141414, 0.45),
    check_a: hex(0xFFFFFF),
    check_b: hex(0xD4D4D4),
    shadow: hex_alpha(0x000000, 0.18),
};

const DARK: Palette = Palette {
    stage: hex(0x101010),
    surface: hex(0x1B1B1B),
    raised: hex(0x262626),
    hover: hex(0x313131),
    pressed: hex(0x3C3C3C),
    line: hex(0x3A3A3A),
    line_strong: hex(0x8A8A8A),
    text: hex(0xF3F3F3),
    text_2: hex(0xB4B4B4),
    text_off: hex(0x6E6E6E),
    danger: hex(0xB3261E),
    danger_text: hex(0xFF9C92),
    on_danger: hex(0xFFFFFF),
    danger_hover: hex(0x96201A),
    close_hover: hex(0xC42B1C),
    warning: hex(0xF2C14E),
    success: hex(0x7FD19B),
    scrim: hex_alpha(0x000000, 0.6),
    check_a: hex(0x3A3A3A),
    check_b: hex(0x2A2A2A),
    shadow: hex_alpha(0x000000, 0.5),
};

impl Palette {
    const fn of(mode: Mode) -> Self {
        match mode {
            Mode::Light => LIGHT,
            Mode::Dark => DARK,
        }
    }
}

colours! {
    /// The user's accent and the five colours that come from it.
    Accent {
        fill: "accent",
        on_fill: "on-accent",
        fill_hover: "accent-hover",
        fill_pressed: "accent-pressed",
        ui: "accent-ui",
        text: "accent-text",
    }
}

/// Accents offered in Settings, in the order of [`Preset`].
pub const ACCENT_PRESETS: [(&str, u32); 9] = [
    ("Teal", 0x017F89),
    ("Blue", 0x2872CF),
    ("Violet", 0x835CCF),
    ("Magenta", 0xC13E95),
    ("Red", 0xD2393E),
    ("Orange", 0xBA550D),
    ("Olive", 0x787612),
    ("Green", 0x078443),
    ("Graphite", 0x727272),
];

/// An accent of Leview, as `0xRRGGBB`.
pub const fn preset(name: Preset) -> u32 {
    ACCENT_PRESETS[name as usize].1
}

/// A colour that is data and not part of the design, such as one that the user can choose.
pub fn colour(value: u32) -> Rgba {
    hex(value)
}

impl Accent {
    /// Works out the accent colours of `0xRRGGBB`, so that text and controls stay legible with any
    /// colour the user chooses.
    pub fn derive(accent: u32, mode: Mode) -> Self {
        let colour = accent::split(accent);
        let on_white = accent::contrast(accent::WHITE, colour) >= 4.5;
        let (on, other) = if on_white {
            (accent::WHITE, accent::BLACK)
        } else {
            (accent::BLACK, accent::WHITE)
        };
        // Hover moves away from the label colour; colours already at that extreme move towards it.
        let away = if accent::contrast(colour, other) < 1.6 {
            on
        } else {
            other
        };
        Self {
            fill: accent::join(colour),
            on_fill: accent::join(on),
            fill_hover: accent::join(accent::mix(colour, away, 0.14)),
            fill_pressed: accent::join(accent::mix(colour, away, 0.24)),
            ui: accent::join(accent::pull(colour, mode, 3.0)),
            text: accent::join(accent::pull(colour, mode, 4.5)),
        }
    }
}

/// Port of the colour arithmetic in `design/source/src/tokens.mjs`.
mod accent {
    use super::{Mode, Palette, Rgba, hex};

    pub type Rgb = [u8; 3];

    pub const WHITE: Rgb = [255; 3];
    pub const BLACK: Rgb = [0; 3];

    pub fn split(value: u32) -> Rgb {
        let [_, r, g, b] = value.to_be_bytes();
        [r, g, b]
    }

    pub fn join([r, g, b]: Rgb) -> Rgba {
        hex(u32::from_be_bytes([0, r, g, b]))
    }

    fn linear(value: f64) -> f64 {
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }

    fn gamma(value: f64) -> f64 {
        if value <= 0.0031308 {
            value * 12.92
        } else {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        }
    }

    fn linear_channels(colour: Rgb) -> [f64; 3] {
        colour.map(|channel| linear(f64::from(channel) / 255.0))
    }

    fn luminance(colour: Rgb) -> f64 {
        let [r, g, b] = linear_channels(colour);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    pub fn contrast(a: Rgb, b: Rgb) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    pub fn mix(from: Rgb, to: Rgb, amount: f64) -> Rgb {
        std::array::from_fn(|i| {
            let (from, to) = (f64::from(from[i]), f64::from(to[i]));
            (from + (to - from) * amount).round() as u8
        })
    }

    /// Lightness, chroma and hue in OKLCH.
    fn to_oklch(colour: Rgb) -> [f64; 3] {
        let [r, g, b] = linear_channels(colour);
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        let lightness = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
        let a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
        let b = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
        [lightness, a.hypot(b), b.atan2(a)]
    }

    fn oklch_to_linear(lightness: f64, chroma: f64, hue: f64) -> [f64; 3] {
        let (a, b) = (chroma * hue.cos(), chroma * hue.sin());
        let l = (lightness + 0.3963377774 * a + 0.2158037573 * b).powi(3);
        let m = (lightness - 0.1055613458 * a - 0.0638541728 * b).powi(3);
        let s = (lightness - 0.0894841775 * a - 1.291485548 * b).powi(3);
        [
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
        ]
    }

    /// Reduces the chroma until the colour exists in sRGB.
    fn from_oklch(lightness: f64, mut chroma: f64, hue: f64) -> Rgb {
        for _ in 0..60 {
            let channels = oklch_to_linear(lightness, chroma, hue);
            if channels
                .iter()
                .all(|value| (-0.0005..=1.0005).contains(value))
            {
                break;
            }
            chroma *= 0.94;
        }
        oklch_to_linear(lightness, chroma, hue)
            .map(|value| (255.0 * gamma(value.clamp(0.0, 1.0)).clamp(0.0, 1.0)).round() as u8)
    }

    /// Moves the lightness until the colour reaches `minimum` contrast on every background.
    pub fn pull(colour: Rgb, mode: Mode, minimum: f64) -> Rgb {
        let palette = Palette::of(mode);
        let backgrounds = [palette.stage, palette.surface, palette.raised]
            .map(|background| split(u32::from(background) >> 8));
        let legible = |colour| {
            backgrounds
                .iter()
                .all(|background| contrast(colour, *background) >= minimum)
        };
        if legible(colour) {
            return colour;
        }
        let [mut lightness, chroma, hue] = to_oklch(colour);
        let (step, limit) = match mode {
            Mode::Light => (-0.004, BLACK),
            Mode::Dark => (0.004, WHITE),
        };
        for _ in 0..260 {
            lightness += step;
            let candidate = from_oklch(lightness.clamp(0.0, 1.0), chroma, hue);
            if legible(candidate) {
                return candidate;
            }
        }
        limit
    }
}

/// The colours every view paints with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub mode: Mode,
    pub colours: Palette,
    pub accent: Accent,
}

impl Global for Theme {}

impl Theme {
    /// `accent` is `0xRRGGBB`.
    pub fn new(mode: Mode, accent: u32) -> Self {
        Self {
            mode,
            colours: Palette::of(mode),
            accent: Accent::derive(accent, mode),
        }
    }

    pub fn of(cx: &App) -> Self {
        *cx.global::<Self>()
    }

    /// The shadow of what is over a view.
    pub fn shadow(&self) -> Vec<BoxShadow> {
        vec![
            BoxShadow::new(px(0.0), px(space::S2), self.colours.shadow.into())
                .blur_radius(px(space::S8)),
        ]
    }
}

/// Spacing, in design pixels.
pub mod space {
    pub const S2: f32 = 2.0;
    pub const S4: f32 = 4.0;
    pub const S8: f32 = 8.0;
    pub const S12: f32 = 12.0;
    pub const S16: f32 = 16.0;
    pub const S24: f32 = 24.0;
    pub const S32: f32 = 32.0;
    pub const S48: f32 = 48.0;
    pub const ALL: [f32; 8] = [S2, S4, S8, S12, S16, S24, S32, S48];
}

/// Corner radii, in design pixels.
pub mod radius {
    pub const CONTROL: f32 = 4.0;
    pub const PANEL: f32 = 8.0;
    pub const FULL: f32 = 999.0;
}

/// Sizes of icons and controls, in design pixels.
pub mod size {
    pub const ICON: f32 = 20.0;
    pub const ICON_STROKE: f32 = 1.5;
    pub const BUTTON: f32 = 32.0;
    pub const ICON_BUTTON: f32 = 36.0;
    pub const PLAY: f32 = 40.0;
    pub const TITLE_BAR: f32 = 44.0;
    pub const BAR_IMAGE: f32 = 52.0;
    pub const BAR_PLAYER: f32 = 72.0;
    pub const SIDE_PANEL: f32 = 320.0;
}

pub const FONT_TEXT: &str = "Segoe UI Variable Text";
pub const FONT_DISPLAY: &str = "Segoe UI Variable Display";

/// A text style of the design.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub line: f32,
    pub weight: f32,
    pub family: &'static str,
}

const fn text_style(size: f32, line: f32, weight: f32, family: &'static str) -> TextStyle {
    TextStyle {
        size,
        line,
        weight,
        family,
    }
}

pub const CAPTION: TextStyle = text_style(12.0, 16.0, 400.0, FONT_TEXT);
pub const BODY: TextStyle = text_style(14.0, 20.0, 400.0, FONT_TEXT);
pub const STRONG: TextStyle = text_style(14.0, 20.0, 600.0, FONT_TEXT);
pub const SUBTITLE: TextStyle = text_style(18.0, 24.0, 600.0, FONT_DISPLAY);
pub const TITLE: TextStyle = text_style(24.0, 32.0, 600.0, FONT_DISPLAY);
pub const DISPLAY: TextStyle = text_style(32.0, 40.0, 600.0, FONT_DISPLAY);

/// Applies a [`TextStyle`] to an element.
pub trait StyledText: Styled + Sized {
    fn text(self, style: TextStyle) -> Self {
        self.font_family(style.family)
            .text_size(px(style.size))
            .line_height(px(style.line))
            .font_weight(FontWeight(style.weight))
    }

    /// Digits of the same width, so that a time does not move while it changes.
    fn tabular(self) -> Self {
        self.font_features(FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)])))
    }
}

impl<E: Styled> StyledText for E {}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::Mode::{Dark, Light};
    use super::*;

    fn design() -> Value {
        serde_json::from_str(include_str!(
            "../../../../docs/features/001-initial-build/design/tokens.json"
        ))
        .unwrap()
    }

    fn to_hex(colour: Rgba) -> String {
        format!("#{:06X}", u32::from(colour) >> 8)
    }

    /// Reads `#RRGGBB`, `rgba(…)` and the shadow, whose offset and blur are the same in both themes.
    fn parse_css(value: &str) -> Rgba {
        if let Some(digits) = value.strip_prefix('#') {
            return hex(u32::from_str_radix(digits, 16).unwrap());
        }
        let colour = value.strip_prefix("0 2px 8px ").unwrap_or(value);
        let numbers: Vec<f32> = colour
            .trim_start_matches("rgba(")
            .trim_end_matches(')')
            .split(',')
            .map(|number| number.parse().unwrap())
            .collect();
        let [r, g, b, a] = numbers[..] else {
            panic!("not a colour: {value}")
        };
        Rgba {
            r: r / 255.0,
            g: g / 255.0,
            b: b / 255.0,
            a,
        }
    }

    #[test]
    fn colours_match_the_design() {
        let design = design();
        for (mode, name) in [(Light, "light"), (Dark, "dark")] {
            let theme = Theme::new(mode, preset(Preset::default()));
            let mut ours = theme.colours.named();
            ours.extend(theme.accent.named());
            let expected = design["color"][name].as_object().unwrap();
            assert_eq!(ours.len(), expected.len(), "number of colours in {name}");
            for (token, colour) in ours {
                assert_eq!(
                    colour,
                    parse_css(expected[token].as_str().unwrap()),
                    "{name} {token}"
                );
            }
        }
    }

    #[test]
    fn accent_presets_match_the_design() {
        let ours: Vec<_> = ACCENT_PRESETS
            .iter()
            .map(
                |(name, accent)| serde_json::json!({"name": name, "hex": format!("#{accent:06X}")}),
            )
            .collect();
        assert_eq!(Value::from(ours), design()["accentPresets"]);
        for (preset, (name, _)) in Preset::ALL.into_iter().zip(ACCENT_PRESETS) {
            assert_eq!(format!("{preset:?}"), name);
        }
    }

    #[test]
    fn sizes_match_the_design() {
        let design = design();
        assert_eq!(
            serde_json::json!(space::ALL.map(|size| size as u32)),
            design["spacing"]
        );
        let radii = [
            ("r-control", radius::CONTROL),
            ("r-panel", radius::PANEL),
            ("r-full", radius::FULL),
        ];
        assert_eq!(radii.len(), design["radii"].as_object().unwrap().len());
        for (name, value) in radii {
            assert_eq!(
                format!("{value}px"),
                design["radii"][name].as_str().unwrap()
            );
        }
        assert_eq!(
            f64::from(size::ICON),
            design["icon"]["grid"].as_f64().unwrap()
        );
        assert_eq!(
            f64::from(size::ICON_STROKE),
            design["icon"]["stroke"].as_f64().unwrap()
        );
        let controls = [
            ("button", size::BUTTON),
            ("iconButton", size::ICON_BUTTON),
            ("play", size::PLAY),
            ("titleBar", size::TITLE_BAR),
            ("barImage", size::BAR_IMAGE),
            ("barPlayer", size::BAR_PLAYER),
            ("sidePanel", size::SIDE_PANEL),
        ];
        assert_eq!(controls.len(), design["control"].as_object().unwrap().len());
        for (name, value) in controls {
            assert_eq!(
                f64::from(value),
                design["control"][name].as_f64().unwrap(),
                "{name}"
            );
        }
    }

    #[test]
    fn typography_matches_the_design() {
        let design = design();
        let typography = &design["typography"];
        for (name, family) in [("font", FONT_TEXT), ("font-display", FONT_DISPLAY)] {
            let families = typography["families"][name].as_str().unwrap();
            assert!(families.starts_with(&format!("'{family}'")), "{name}");
        }
        let styles = [
            ("caption", CAPTION),
            ("body", BODY),
            ("strong", STRONG),
            ("subtitle", SUBTITLE),
            ("title", TITLE),
            ("display", DISPLAY),
        ];
        let expected = typography["styles"].as_object().unwrap();
        assert_eq!(styles.len(), expected.len());
        for (name, style) in styles {
            for (field, value) in [
                ("size", style.size),
                ("line", style.line),
                ("weight", style.weight),
            ] {
                assert_eq!(
                    f64::from(value),
                    expected[name][field].as_f64().unwrap(),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn everything_is_legible_with_any_accent() {
        let rgb = |colour: Rgba| accent::split(u32::from(colour) >> 8);
        let extremes = [0xFFFFFF, 0x000000, 0xFFF7C2];
        for value in ACCENT_PRESETS
            .map(|(_, value)| value)
            .into_iter()
            .chain(extremes)
        {
            for mode in [Light, Dark] {
                let Theme {
                    colours, accent, ..
                } = Theme::new(mode, value);
                for fill in [accent.fill, accent.fill_hover, accent.fill_pressed] {
                    let contrast = accent::contrast(rgb(accent.on_fill), rgb(fill));
                    assert!(contrast >= 4.5, "{value:06X} {mode:?}: text {contrast}");
                }
                for background in [colours.stage, colours.surface, colours.raised] {
                    let ui = accent::contrast(rgb(accent.ui), rgb(background));
                    let text = accent::contrast(rgb(accent.text), rgb(background));
                    assert!(ui >= 3.0, "{value:06X} {mode:?}: controls {ui}");
                    assert!(text >= 4.5, "{value:06X} {mode:?}: links {text}");
                }
            }
        }
    }

    /// Values printed by `derive()` of the design: on, hover, pressed, ui and text.
    const DERIVED: [(u32, Mode, [&str; 5]); 32] = [
        (
            0x017F89,
            Light,
            ["#FFFFFF", "#016D76", "#016168", "#017F89", "#0F7079"],
        ),
        (
            0x017F89,
            Dark,
            ["#FFFFFF", "#016D76", "#016168", "#017F89", "#339AA4"],
        ),
        (
            0x2872CF,
            Light,
            ["#FFFFFF", "#2262B2", "#1E579D", "#2872CF", "#1864C0"],
        ),
        (
            0x2872CF,
            Dark,
            ["#FFFFFF", "#2262B2", "#1E579D", "#2872CF", "#458DED"],
        ),
        (
            0x835CCF,
            Light,
            ["#FFFFFF", "#714FB2", "#64469D", "#835CCF", "#764EC0"],
        ),
        (
            0x835CCF,
            Dark,
            ["#FFFFFF", "#714FB2", "#64469D", "#835CCF", "#9D77ED"],
        ),
        (
            0xC13E95,
            Light,
            ["#FFFFFF", "#A63580", "#932F71", "#C13E95", "#B12D86"],
        ),
        (
            0xC13E95,
            Dark,
            ["#FFFFFF", "#A63580", "#932F71", "#C13E95", "#E05BB0"],
        ),
        (
            0xD2393E,
            Light,
            ["#FFFFFF", "#B53135", "#A02B2F", "#D2393E", "#C12630"],
        ),
        (
            0xD2393E,
            Dark,
            ["#FFFFFF", "#B53135", "#A02B2F", "#D2393E", "#F25858"],
        ),
        (
            0xBA550D,
            Light,
            ["#FFFFFF", "#A0490B", "#8D410A", "#BA550D", "#A64902"],
        ),
        (
            0xBA550D,
            Dark,
            ["#FFFFFF", "#A0490B", "#8D410A", "#BA550D", "#D87033"],
        ),
        (
            0x787612,
            Light,
            ["#FFFFFF", "#67650F", "#5B5A0E", "#787612", "#6A6806"],
        ),
        (
            0x787612,
            Dark,
            ["#FFFFFF", "#67650F", "#5B5A0E", "#787612", "#929135"],
        ),
        (
            0x078443,
            Light,
            ["#FFFFFF", "#06723A", "#056433", "#078443", "#0F733B"],
        ),
        (
            0x078443,
            Dark,
            ["#FFFFFF", "#06723A", "#056433", "#078443", "#359F5C"],
        ),
        (
            0x727272,
            Light,
            ["#FFFFFF", "#626262", "#575757", "#727272", "#656565"],
        ),
        (
            0x727272,
            Dark,
            ["#FFFFFF", "#626262", "#575757", "#727272", "#8C8C8C"],
        ),
        (
            0xFFFFFF,
            Light,
            ["#000000", "#DBDBDB", "#C2C2C2", "#818181", "#656565"],
        ),
        (
            0xFFFFFF,
            Dark,
            ["#000000", "#DBDBDB", "#C2C2C2", "#FFFFFF", "#FFFFFF"],
        ),
        (
            0x000000,
            Light,
            ["#FFFFFF", "#242424", "#3D3D3D", "#000000", "#000000"],
        ),
        (
            0x000000,
            Dark,
            ["#FFFFFF", "#242424", "#3D3D3D", "#6F6F6F", "#8C8C8C"],
        ),
        (
            0xFFFBCC,
            Light,
            ["#000000", "#DBD8AF", "#C2BF9B", "#878358", "#6B673D"],
        ),
        (
            0xFFFBCC,
            Dark,
            ["#000000", "#DBD8AF", "#C2BF9B", "#FFFBCC", "#FFFBCC"],
        ),
        (
            0x1A0033,
            Light,
            ["#FFFFFF", "#3A2450", "#513D64", "#1A0033", "#1A0033"],
        ),
        (
            0x1A0033,
            Dark,
            ["#FFFFFF", "#3A2450", "#513D64", "#7C64A0", "#9A82C0"],
        ),
        (
            0x00FF00,
            Light,
            ["#000000", "#00DB00", "#00C200", "#169613", "#10750E"],
        ),
        (
            0x00FF00,
            Dark,
            ["#000000", "#00DB00", "#00C200", "#00FF00", "#00FF00"],
        ),
        (
            0x0000FF,
            Light,
            ["#FFFFFF", "#0000DB", "#0000C2", "#0000FF", "#0000FF"],
        ),
        (
            0x0000FF,
            Dark,
            ["#FFFFFF", "#0000DB", "#0000C2", "#2A64F8", "#5588FA"],
        ),
        (
            0x7F7F7F,
            Light,
            ["#000000", "#919191", "#9E9E9E", "#7F7F7F", "#656565"],
        ),
        (
            0x7F7F7F,
            Dark,
            ["#000000", "#919191", "#9E9E9E", "#7F7F7F", "#8C8C8C"],
        ),
    ];

    #[test]
    fn the_accent_rule_gives_the_values_of_the_design() {
        for (accent, mode, expected) in DERIVED {
            let derived = Accent::derive(accent, mode);
            let ours = [
                derived.on_fill,
                derived.fill_hover,
                derived.fill_pressed,
                derived.ui,
                derived.text,
            ]
            .map(to_hex);
            assert_eq!(ours, expected, "#{accent:06X} in {mode:?}");
            assert_eq!(to_hex(derived.fill), format!("#{accent:06X}"));
        }
    }
}
