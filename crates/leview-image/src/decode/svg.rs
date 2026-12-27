//! SVG: a drawing, not pixels. It is drawn again with the size of each zoom level. It opens nothing: neither files,
//! nor addresses, nor scripts.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::LazyLock;

use leview_core::formats::FormatId;
use leview_core::limits::{IMAGE_PIXELS, IMAGE_SIDE};
use leview_core::picture::{self, Size};
use leview_core::{Error, ErrorKind};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{FontdbResolver, ImageHrefResolver, Options, Resolvers, Tree};

use super::Decoded;
use crate::failure;
use crate::render::Picture;

/// The fonts of Windows. They are read when the first text needs one, which most drawings do not have, and it takes
/// about a second: once for each worker.
static FONTS: LazyLock<FontdbResolver> = LazyLock::new(FontdbResolver::system);
/// Groups inside groups. The drawing goes through them one inside another, and more could fill the stack.
const DEPTH: u32 = 128;
/// The side of the drawing that is only made to know whether something can be seen through it.
const TRIAL: Size = [128, 128];

pub fn decode(bytes: &[u8]) -> Result<Decoded, Error> {
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            // A picture inside the file can be shown, one that is somewhere else cannot.
            resolve_string: Box::new(|_, _, _| None),
            ..ImageHrefResolver::default()
        },
        font: &*FONTS,
    };
    let options = Options {
        max_depth: DEPTH,
        ..Options::default()
    };
    let text = text(bytes);
    let tree = Tree::from_str(&text, &options, &resolvers)
        .map_err(|error| failure(ErrorKind::Damaged, error))?;
    let picture = Picture::of_drawing(Drawing::new(tree)?)?;
    Ok(Decoded {
        format: FormatId::Svg,
        picture,
        bit_depth: 8,
        pixel_bits: 32,
        pages: 1,
        unseen: Vec::new(),
        animated: false,
    })
}

/// Old programs write it with one byte for each character.
fn text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().copied().map(char::from).collect(),
    }
}

pub struct Drawing {
    tree: Tree,
    size: Size,
}

impl Drawing {
    fn new(tree: Tree) -> Result<Self, Error> {
        let sides = [tree.size().width(), tree.size().height()].map(f64::from);
        // It has no size of its own that matters: one that is too large is seen smaller.
        let [width, height] = sides;
        let by_side = f64::from(IMAGE_SIDE) / width.max(height);
        let by_area = (IMAGE_PIXELS as f64 / (width * height)).sqrt();
        let scale = by_side.min(by_area).min(1.0);
        let size = sides.map(|side| (side * scale).floor().max(1.0));
        if !size.iter().all(|side| side.is_finite()) {
            return Err(failure(ErrorKind::Damaged, "its size makes no sense"));
        }
        // The nearest whole size, unless it was reduced.
        let size = if scale < 1.0 {
            size
        } else {
            sides.map(|side| side.round().max(1.0))
        };
        Ok(Self {
            tree,
            size: size.map(|side| side as u32),
        })
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// Whether something can be seen through it, judging by a small drawing of it.
    pub fn is_transparent(&self) -> Result<bool, Error> {
        let out = picture::fitted(self.size, TRIAL);
        let drawn = self.draw([0, 0, self.size[0], self.size[1]], out)?;
        Ok(drawn.pixels().iter().any(|pixel| pixel.alpha() != 255))
    }

    /// Draws a part of it, which exists, with the size `out`, as blue, green, red and alpha.
    pub fn render(&self, region: [u32; 4], out: Size, canvas: &mut [u8]) -> Result<(), Error> {
        let drawn = self.draw(region, out)?;
        for (pixel, seen) in drawn.pixels().iter().zip(canvas.as_chunks_mut::<4>().0) {
            let colour = pixel.demultiply();
            *seen = [colour.blue(), colour.green(), colour.red(), colour.alpha()];
        }
        Ok(())
    }

    fn draw(&self, [left, top, width, height]: [u32; 4], out: Size) -> Result<Pixmap, Error> {
        let mut canvas = Pixmap::new(out[0], out[1])
            .ok_or_else(|| failure(ErrorKind::TooLarge, "there is no room for it"))?;
        let scale = |out: u32, part: u32, whole: u32, side: f32| {
            f64::from(out) / f64::from(part) * f64::from(whole) / f64::from(side)
        };
        let size = self.tree.size();
        let transform = Transform::from_row(
            scale(out[0], width, self.size[0], size.width()) as f32,
            0.0,
            0.0,
            scale(out[1], height, self.size[1], size.height()) as f32,
            (-f64::from(left) * f64::from(out[0]) / f64::from(width)) as f32,
            (-f64::from(top) * f64::from(out[1]) / f64::from(height)) as f32,
        );
        catch_unwind(AssertUnwindSafe(|| {
            resvg::render(&self.tree, transform, &mut canvas.as_mut());
        }))
        .map_err(|_| failure(ErrorKind::Damaged, "it cannot be drawn"))?;
        Ok(canvas)
    }
}
