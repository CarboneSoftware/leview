//! Icons of `design/source/src/icons.mjs`: 20 × 20, stroke 1.5, one SVG file each.

use gpui::{Rgba, Styled, Svg, px, svg};

macro_rules! icons {
    ($($name:ident = $file:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon {
            $($name,)*
        }

        impl Icon {
            /// Every icon, which is also what the executable embeds.
            pub const ALL: &[Self] = &[$(Self::$name,)*];

            pub const fn path(self) -> &'static str {
                match self {
                    $(Self::$name => concat!("icons/", $file, ".svg"),)*
                }
            }

            pub const fn bytes(self) -> &'static [u8] {
                match self {
                    $(Self::$name => include_bytes!(
                        concat!("../../assets/icons/", $file, ".svg")
                    ),)*
                }
            }
        }
    };
}

icons! {
    Adjust = "adjust",
    Again = "again",
    Arrow = "arrow",
    Check = "check",
    Close = "close",
    Copy = "copy",
    Crop = "crop",
    Down = "down",
    Draw = "draw",
    Edit = "edit",
    Ellipse = "ellipse",
    Error = "error",
    ExitFullScreen = "exitfull",
    External = "external",
    File = "file",
    FlipHorizontal = "fliph",
    FlipVertical = "flipv",
    Folder = "folder",
    Frame = "frame",
    FullScreen = "full",
    Image = "image",
    Info = "info",
    Line = "line",
    Load = "load",
    Lock = "lock",
    Minus = "minus",
    More = "more",
    Music = "music",
    Mute = "mute",
    Next = "next",
    NextTrack = "nexttrack",
    Open = "open",
    Pause = "pause",
    Pin = "pin",
    Pixelate = "pixel",
    Play = "play",
    Plus = "plus",
    Previous = "prev",
    PreviousTrack = "prevtrack",
    Print = "print",
    Queue = "queue",
    Rectangle = "rect",
    Redo = "redo",
    Repeat = "repeat",
    RepeatOne = "repeat1",
    Reset = "reset",
    Right = "right",
    Rotate = "rotate",
    RotateLeft = "rotl",
    RotateRight = "rotr",
    SaveAs = "saveas",
    Scissors = "scissors",
    SetEnd = "setend",
    SetStart = "setstart",
    Settings = "settings",
    Shapes = "shapes",
    Shuffle = "shuffle",
    Speed = "speed",
    Text = "text",
    Tracks = "tracks",
    Trash = "trash",
    Triangle = "triangle",
    Undo = "undo",
    Unlock = "unlock",
    Up = "up",
    Update = "update",
    Video = "video",
    Volume = "volume",
    Warning = "warning",
    WindowClose = "winclose",
    WindowMaximise = "winmax",
    WindowMinimise = "winmin",
    WindowRestore = "winrestore",
}

/// Draws an icon. It says nothing to a screen reader: the control that holds it has the name.
pub fn icon(icon: Icon, size: f32, colour: Rgba) -> Svg {
    svg()
        .path(icon.path())
        .flex_none()
        .size(px(size))
        .text_color(colour)
}

#[cfg(test)]
mod tests {
    use super::Icon;

    /// The names in the design, taken from the lines `name: 'path'` of `icons.mjs`.
    fn design_paths() -> Vec<String> {
        let source =
            include_str!("../../../../docs/features/001-initial-build/design/source/src/icons.mjs");
        let set = source
            .split("const I = {")
            .nth(1)
            .unwrap()
            .split("\n};")
            .next()
            .unwrap();
        set.split('\'')
            .collect::<Vec<_>>()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| pair[0].trim_matches([',', ':', ' ', '\n']).to_owned())
            .collect()
    }

    #[test]
    fn every_icon_of_the_design_is_embedded() {
        let mut ours: Vec<_> = Icon::ALL
            .iter()
            .map(|icon| {
                icon.path()
                    .trim_start_matches("icons/")
                    .trim_end_matches(".svg")
                    .to_owned()
            })
            .collect();
        let mut design = design_paths();
        ours.sort();
        design.sort();
        assert_eq!(ours, design);
    }

    #[test]
    fn icons_use_the_grid_and_stroke_of_the_design() {
        for icon in Icon::ALL {
            let source = std::str::from_utf8(icon.bytes()).unwrap();
            assert!(source.contains(r#"viewBox="0 0 20 20""#), "{icon:?}");
            let outlined =
                source.contains(r#"fill="none" stroke="currentColor" stroke-width="1.5""#);
            let filled = source.contains(r#"fill="currentColor" stroke="none""#);
            assert!(outlined || filled, "{icon:?}");
        }
    }
}
