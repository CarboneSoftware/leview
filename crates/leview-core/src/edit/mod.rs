//! What the user does to an image, as data (decision 0006). Nothing here touches a pixel: the preview and the file that
//! is saved are drawn from the same [`EditDoc`].
//!
//! Every coordinate is in pixels of the original, upright. So undoing a crop never moves anything.

mod adjust;
mod crop;
mod geometry;
mod history;

pub use adjust::{Adjust, MOST};
pub use crop::{Handle, Proportion};
pub use geometry::{Affine, Crop, Geometry, MOST_TILT, Projection};
pub use history::History;

use serde::{Deserialize, Serialize};

use crate::picture::Size;

/// Everything that was done to an image. The default is nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EditDoc {
    pub geometry: Geometry,
    pub adjust: Adjust,
}

impl EditDoc {
    /// The size of what an image of this size turns into.
    pub fn size(&self, picture: Size) -> Size {
        self.geometry.result(picture).size
    }
}
