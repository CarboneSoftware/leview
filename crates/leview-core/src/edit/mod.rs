//! What the user does to an image, as data (decision 0006). Nothing here touches a pixel: the preview and the file that
//! is saved are drawn from the same [`EditDoc`].
//!
//! Every coordinate is in pixels of the original, upright. So undoing a crop never moves anything.

mod adjust;
mod crop;
mod geometry;
mod history;
mod objects;

pub use adjust::{Adjust, MOST};
pub use crop::{Handle, Proportion};
pub use geometry::{Affine, Crop, Geometry, MOST_TILT, Projection};
pub use history::History;
pub use objects::{
    Area, Blocks, Figure, Kind, LEAST_BLOCK, LEAST_OPACITY, MOST_THICKNESS, Object, Path, Pen,
    Pixelate, Points, STRENGTHS, Shape, Step, Stroke, TEXT_ROOM, TEXT_SIZES, Text, regular,
    uncovered,
};

use serde::{Deserialize, Serialize};

use crate::picture::Size;

/// Everything that was done to an image. The default is nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EditDoc {
    pub geometry: Geometry,
    /// They change the picture, and not what is over it.
    pub adjust: Adjust,
    /// What is over the picture, from the lowest to the highest one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<Object>,
}

impl EditDoc {
    /// Whether something of the picture is hidden, and then nothing of it can be anywhere else in what is saved (BR-04).
    pub fn hides(&self) -> bool {
        let is_area = |object: &Object| matches!(object.kind, Kind::Pixelate(_));
        self.objects.iter().any(is_area)
    }

    /// The size of what an image of this size turns into.
    pub fn size(&self, picture: Size) -> Size {
        self.geometry.result(picture).size
    }
}
