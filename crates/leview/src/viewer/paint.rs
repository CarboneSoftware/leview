//! Puts the pixels of an image on the stage, on whole real pixels so that they stay sharp. The viewer and the editor do it
//! in the same way.

use std::sync::Arc;

use gpui::{
    Bounds, ContentMask, Corners, PathBuilder, Pixels, RenderImage, Window, checkerboard, fill,
    point, px, size,
};
use leview_core::picture::Size;
use leview_core::trace;

use crate::ui::tokens::{Palette, colour};

/// Side of a cell of the grid behind a transparent image, in design pixels.
const GRID_CELL: f32 = 12.0;
/// What is over a part that has to be hidden until it is drawn as it should be.
const COVER: u32 = 0x808080;

/// Pixels and where they go on the stage: left, top, width and height, in real pixels.
pub struct Painted {
    pub pixels: Arc<RenderImage>,
    pub place: [f64; 4],
    /// The size of the pixels without their border.
    pub out: Size,
    /// What the pixels show and nobody has to see any more: the corners of each part, in real pixels of the stage.
    pub covers: Vec<[[f64; 2]; 4]>,
}

/// All that is seen of an image.
pub struct Drawn {
    /// The whole image, and the part of it that is seen, with its exact size.
    pub base: Option<Painted>,
    pub detail: Option<Painted>,
    pub is_transparent: bool,
}

impl Drawn {
    pub fn paint(&self, stage: Bounds<Pixels>, colours: Palette, window: &mut Window) {
        let scale = window.scale_factor();
        let on_screen = |place| on_screen(stage, scale, place);
        // One over another, what is transparent in both would be seen twice.
        let place = |layer: &Option<Painted>| {
            let layer = layer.as_ref();
            layer.map(|layer| on_screen(layer.place).intersect(&stage))
        };
        let (whole, covered) = (place(&self.base), place(&self.detail));
        if let Some(place) = whole.or(covered).filter(|_| self.is_transparent) {
            window.paint_quad(fill(place, colours.check_a));
            let cell = GRID_CELL * scale;
            window.paint_quad(fill(place, checkerboard(colours.check_b, cell)));
        }
        if let Some((base, whole)) = self.base.as_ref().zip(whole) {
            for part in around(whole, covered) {
                paint_layer(base, &on_screen, part, window);
            }
        }
        if let Some((detail, covered)) = self.detail.as_ref().zip(covered) {
            paint_layer(detail, &on_screen, covered, window);
        }
    }
}

/// Where a place of the stage is in the window.
pub fn on_screen(
    stage: Bounds<Pixels>,
    scale: f32,
    [left, top, width, height]: [f64; 4],
) -> Bounds<Pixels> {
    let start =
        |stage: Pixels, side: f64| px(((f32::from(stage) * scale).round() + side as f32) / scale);
    Bounds::new(
        point(start(stage.origin.x, left), start(stage.origin.y, top)),
        size(px(width as f32 / scale), px(height as f32 / scale)),
    )
}

fn paint_layer(
    Painted {
        pixels,
        place,
        out,
        covers,
    }: &Painted,
    on_screen: &impl Fn([f64; 4]) -> Bounds<Pixels>,
    part: Bounds<Pixels>,
    window: &mut Window,
) {
    // The border of the pixels goes out of the place of the image.
    let [left, top, width, height] = *place;
    let [across, down] = [width / f64::from(out[0]), height / f64::from(out[1])];
    let whole = on_screen([
        left - across,
        top - down,
        width + 2.0 * across,
        height + 2.0 * down,
    ]);
    let mask = Some(ContentMask { bounds: part });
    let painted = window.with_content_mask(mask, |window| {
        let painted =
            window.paint_image(whole, whole, Corners::default(), pixels.clone(), 0, false);
        for corners in covers {
            let mut path = PathBuilder::fill();
            let corners = corners.map(|[x, y]| on_screen([x, y, 0.0, 0.0]).origin);
            path.move_to(corners[0]);
            for corner in &corners[1..] {
                path.line_to(*corner);
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, colour(COVER));
            }
        }
        painted
    });
    if let Err(error) = painted {
        trace::failure("paint_failed", &error);
    }
}

/// The parts of `whole` that `covered` leaves in sight: above, below, at the left and at the right.
pub fn around(
    whole: Bounds<Pixels>,
    covered: Option<Bounds<Pixels>>,
) -> impl Iterator<Item = Bounds<Pixels>> {
    let parts = match covered.map(|covered| covered.intersect(&whole)) {
        Some(hole) if hole.size.width > px(0.0) && hole.size.height > px(0.0) => {
            let (left, top) = (whole.left(), whole.top());
            let (right, bottom) = (whole.right(), whole.bottom());
            vec![
                Bounds::from_corners(point(left, top), point(right, hole.top())),
                Bounds::from_corners(point(left, hole.bottom()), point(right, bottom)),
                Bounds::from_corners(point(left, hole.top()), point(hole.left(), hole.bottom())),
                Bounds::from_corners(point(hole.right(), hole.top()), point(right, hole.bottom())),
            ]
        }
        _ => vec![whole],
    };
    parts
        .into_iter()
        .filter(|part| part.size.width > px(0.0) && part.size.height > px(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_around_a_drawing_leave_nothing_out_and_repeat_nothing() {
        let area = |left: f32, top: f32, right: f32, bottom: f32| {
            Bounds::from_corners(point(px(left), px(top)), point(px(right), px(bottom)))
        };
        let whole = area(10.0, 10.0, 110.0, 60.0);
        let surface = |parts: Vec<Bounds<Pixels>>| -> f32 {
            let sides =
                |part: Bounds<Pixels>| f32::from(part.size.width) * f32::from(part.size.height);
            parts.into_iter().map(sides).sum()
        };
        for (hole, left) in [
            (None, 5000.0),
            (Some(area(20.0, 20.0, 30.0, 30.0)), 4900.0),
            (Some(area(0.0, 0.0, 200.0, 200.0)), 0.0),
            (Some(area(60.0, 0.0, 200.0, 200.0)), 2500.0),
            (Some(area(300.0, 0.0, 400.0, 60.0)), 5000.0),
        ] {
            let parts: Vec<_> = around(whole, hole).collect();
            for part in &parts {
                assert!(hole.is_none_or(|hole| {
                    let both = part.intersect(&hole);
                    both.size.width <= px(0.0) || both.size.height <= px(0.0)
                }));
            }
            assert_eq!(surface(parts), left, "{hole:?}");
        }
    }
}
