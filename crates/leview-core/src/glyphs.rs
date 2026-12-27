//! A text once it is known which letter of which font goes where. The UI process works it out only once, and the preview
//! and the file are drawn from it, so they cannot choose different fonts (decision 0006).

use serde::{Deserialize, Serialize};

/// A font as it is used: a variant of one of the fonts of a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FaceKey {
    /// The place of its file in a list that goes apart.
    pub file: usize,
    /// Which one it is of those of the file.
    pub index: u32,
    /// What Windows makes up when the font has no bold or no italic: the `DWRITE_FONT_SIMULATIONS`.
    pub simulations: i32,
    /// Those of a font that has every weight in one. The name of each axis is a number.
    pub axes: Vec<(u32, f32)>,
}

/// Letters of one font, one after the other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// The place of its font in a list that goes apart.
    pub face: usize,
    pub size: f32,
    /// Where its base line begins, from the corner of the text.
    pub at: [f32; 2],
    /// Odd if it goes from right to left.
    pub level: u32,
    pub is_sideways: bool,
    pub ids: Vec<u16>,
    pub advances: Vec<f32>,
    /// How much each one is moved along its line and up.
    pub offsets: Vec<[f32; 2]>,
}

/// All the texts of an image, for another process. The files of the fonts go apart.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lettering {
    pub faces: Vec<FaceKey>,
    /// The letters of each object that has them, by its number.
    pub texts: Vec<(u32, Vec<Run>)>,
}

impl Run {
    /// Whether there is all of each letter.
    pub fn is_whole(&self) -> bool {
        self.advances.len() == self.ids.len() && self.offsets.len() == self.ids.len()
    }
}
