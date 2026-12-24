//! `cargo xtask icon`: makes the icon of the application from its SVG.

use std::fs;
use std::io::BufWriter;

use anyhow::Context;
use image::ExtendedColorType;
use image::codecs::ico::{IcoEncoder, IcoFrame};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Resolvers, Tree};

/// The sizes Windows asks for between 100 % and 400 % of scale, in pixels.
const SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];

pub fn run() -> anyhow::Result<()> {
    let folder = crate::root().join("crates/leview/assets/icon");
    let source = fs::read(folder.join("leview.svg")).context("leview.svg cannot be read")?;
    let frames = frames(&source)?;

    let target = folder.join("leview.ico");
    let file = fs::File::create(&target).context("leview.ico cannot be written")?;
    IcoEncoder::new(BufWriter::new(file)).encode_images(&frames)?;
    println!("{} ({} sizes)", target.display(), frames.len());
    Ok(())
}

fn frames(source: &[u8]) -> anyhow::Result<Vec<IcoFrame<'static>>> {
    let tree = Tree::from_data(source, &Options::default(), &Resolvers::default())?;
    SIZES.into_iter().map(|size| frame(&tree, size)).collect()
}

fn frame(tree: &Tree, size: u32) -> anyhow::Result<IcoFrame<'static>> {
    let mut pixels = Pixmap::new(size, size).context("the size of the icon is not valid")?;
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    let rgba = pixels.take_demultiplied();
    Ok(IcoFrame::as_png(
        &rgba,
        size,
        size,
        ExtendedColorType::Rgba8,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_has_a_frame_of_each_size() {
        let source = fs::read(crate::root().join("crates/leview/assets/icon/leview.svg")).unwrap();
        assert_eq!(frames(&source).unwrap().len(), SIZES.len());
    }
}
