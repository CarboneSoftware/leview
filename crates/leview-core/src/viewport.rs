//! Which part of an image is seen, and how large (FR-08). Everything is in real pixels of the screen, from the
//! top left corner of the stage: at 100 % a pixel of the image is one of them.

use crate::picture::{Size, fitted};

/// The largest zoom: 3200 %.
pub const MAX_ZOOM: f64 = 32.0;
/// The smallest one, 10 %, unless the whole image needs a smaller one.
const MIN_ZOOM: f64 = 0.1;
/// How much a key, a button or a notch of the wheel changes it.
pub const ZOOM_STEP: f64 = 1.25;
/// What is drawn around the part that is seen, as a part of the stage on each side, so that a drag does
/// not wait.
const MARGIN: f64 = 0.25;
/// Two zooms that differ by less are the same one: it is what the arithmetic loses.
const SAME: f64 = 1e-6;

/// What the zoom follows when the window changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Whole, and never larger than it is. How an image is opened.
    Whole,
    /// As large as the stage lets it be.
    Fit,
    /// What the user has chosen.
    Free,
}

/// A part of the picture (left, top, width and height) and the size with which it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drawing {
    pub region: [u32; 4],
    pub out: Size,
}

impl Drawing {
    pub fn whole([width, height]: Size, out: Size) -> Self {
        Self {
            region: [0, 0, width, height],
            out,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    picture: Size,
    stage: Size,
    /// What is left free around the picture when all of it is seen.
    margin: u32,
    mode: Mode,
    zoom: f64,
    /// Where the top left corner of the picture is.
    origin: [f64; 2],
}

impl Viewport {
    /// An image that has just been opened.
    pub fn new(picture: Size, stage: Size) -> Self {
        let mut this = Self {
            picture: picture.map(|side| side.max(1)),
            stage: stage.map(|side| side.max(1)),
            margin: 0,
            mode: Mode::Whole,
            zoom: 1.0,
            origin: [0.0; 2],
        };
        this.show_whole();
        this
    }

    /// The same with some room around it, for what is drawn over its edges.
    pub fn with_margin(picture: Size, stage: Size, margin: u32) -> Self {
        let mut this = Self {
            margin,
            ..Self::new(picture, stage)
        };
        this.show_whole();
        this
    }

    pub fn stage(&self) -> Size {
        self.stage
    }

    pub fn picture(&self) -> Size {
        self.picture
    }

    /// The picture has another size, because it was edited. Its middle, or the part of it that is seen, stays where it is.
    pub fn set_picture(&mut self, picture: Size) {
        let picture = picture.map(|side| side.max(1));
        if picture == self.picture {
            return;
        }
        let middle = self.middle();
        let seen = [0, 1].map(|axis| {
            (middle[axis] - self.origin[axis]) / (f64::from(self.picture[axis]) * self.zoom)
        });
        self.picture = picture;
        match self.mode {
            Mode::Whole => self.show_whole(),
            Mode::Fit => self.fit(),
            Mode::Free => {
                self.zoom = self.zoom.clamp(self.min_zoom(), MAX_ZOOM);
                self.origin = [0, 1].map(|axis| {
                    middle[axis] - seen[axis] * f64::from(self.picture[axis]) * self.zoom
                });
                self.limit();
            }
        }
    }

    /// Where a point of the picture is on the stage. The edges of the pixels are where [`Self::place`] draws them.
    pub fn on_stage(&self, point: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|axis| (self.origin[axis] + 0.001).floor() + point[axis] * self.zoom)
    }

    /// The other way round: which point of the picture is there. It may be out of it.
    pub fn from_stage(&self, point: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|axis| (point[axis] - (self.origin[axis] + 0.001).floor()) / self.zoom)
    }

    /// 1 is 100 %.
    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    pub fn min_zoom(&self) -> f64 {
        MIN_ZOOM.min(self.whole_zoom())
    }

    /// Whether it is as large as [`fit`](Self::fit) makes it.
    pub fn is_fitted(&self) -> bool {
        is_same(self.zoom, self.fit_zoom())
    }

    /// Whether a part of it is out of the stage, so that it can be dragged.
    pub fn is_cut(&self) -> bool {
        // Less than half a pixel is what the arithmetic loses.
        (0..2).any(|axis| self.room(axis) < -0.5)
    }

    /// The window has another size. What was in the middle stays there, unless the image follows the window.
    pub fn set_stage(&mut self, stage: Size) {
        let stage = stage.map(|side| side.max(1));
        if stage == self.stage {
            return;
        }
        let middle = self.middle();
        let seen = [0, 1].map(|axis| (middle[axis] - self.origin[axis]) / self.zoom);
        self.stage = stage;
        match self.mode {
            Mode::Whole => self.show_whole(),
            Mode::Fit => self.fit(),
            Mode::Free => {
                let middle = self.middle();
                self.origin = [0, 1].map(|axis| middle[axis] - seen[axis] * self.zoom);
                self.limit();
            }
        }
    }

    /// Leaves another margin around the picture when all of it is seen.
    pub fn set_margin(&mut self, margin: u32) {
        if margin != self.margin {
            self.margin = margin;
            match self.mode {
                Mode::Whole => self.show_whole(),
                Mode::Fit => self.fit(),
                Mode::Free => self.limit(),
            }
        }
    }

    /// All of it, and never larger than it is, as when it was opened.
    pub fn show_whole(&mut self) {
        self.mode = Mode::Whole;
        self.zoom = self.whole_zoom();
        self.centre();
    }

    /// The "Fit" command: whole, and enlarged if it is small.
    pub fn fit(&mut self) {
        self.mode = Mode::Fit;
        self.zoom = self.fit_zoom();
        self.centre();
    }

    /// The "100 %" command.
    pub fn show_actual_size(&mut self) {
        self.zoom_to(1.0, self.middle());
    }

    pub fn middle(&self) -> [f64; 2] {
        self.stage.map(|side| f64::from(side) / 2.0)
    }

    /// Changes the zoom so many times, and leaves the point of the image that is at `at` where it is.
    pub fn zoom_by(&mut self, times: f64, at: [f64; 2]) {
        self.zoom_to(self.zoom * times, at);
    }

    /// The same with the zoom that it will have.
    pub fn zoom_to(&mut self, zoom: f64, at: [f64; 2]) {
        if !zoom.is_finite() {
            return;
        }
        let zoom = zoom.clamp(self.min_zoom(), MAX_ZOOM);
        if is_same(zoom, self.whole_zoom()) {
            return self.show_whole();
        }
        for axis in 0..2 {
            // Out of the image there is nothing to leave in its place: the nearest point of its edge.
            let start = self.origin[axis];
            let at = at[axis].clamp(start, start + f64::from(self.picture[axis]) * self.zoom);
            self.origin[axis] = at - (at - start) * zoom / self.zoom;
        }
        self.mode = Mode::Free;
        self.zoom = zoom;
        self.limit();
    }

    /// Moves the image, but no further than its edges. It says whether it has moved.
    pub fn pan(&mut self, by: [f64; 2]) -> bool {
        let before = self.origin;
        for axis in 0..2 {
            let room = self.room(axis);
            let margin = f64::from(self.margin);
            // Without a part out of the stage there is nowhere to go, except towards the middle.
            let (first, last) = if room < 0.0 {
                (room - margin, margin)
            } else {
                (room / 2.0, room / 2.0)
            };
            let start = self.origin[axis];
            self.origin[axis] = (start + by[axis]).clamp(first.min(start), last.max(start));
        }
        if self.origin != before {
            self.mode = Mode::Free;
        }
        self.origin != before
    }

    /// What has to be drawn: what is seen and a margin around it, or everything if it is not much more.
    pub fn drawing(&self) -> Drawing {
        let size = self.size();
        let is_little = (0..2).all(|axis| {
            f64::from(size[axis]) <= f64::from(self.stage[axis]) * (1.0 + 2.0 * MARGIN)
        });
        if is_little {
            return Drawing::whole(self.picture, size);
        }
        self.scaled(self.seen(MARGIN))
    }

    /// Only what is seen, for a picture that changes so fast that there is no time for the rest.
    pub fn visible_drawing(&self) -> Drawing {
        if self.is_cut() {
            self.scaled(self.seen(0.0))
        } else {
            self.drawing()
        }
    }

    /// The same with fewer pixels, if it has more than `most`. The graphics card stretches it.
    pub fn rough_drawing(&self, most: f64) -> Drawing {
        let drawing = self.visible_drawing();
        let [width, height] = drawing.out.map(f64::from);
        let times = (most / (width * height)).sqrt().min(1.0);
        Drawing {
            out: drawing.out.map(|side| scale(side, times)),
            ..drawing
        }
    }

    /// Whether a drawing has all that is seen now, and at least as many pixels for it as the other one.
    pub fn is_shown_by(&self, drawing: Drawing, least: Drawing) -> bool {
        let times = |drawing: Drawing| f64::from(drawing.out[0]) / f64::from(drawing.region[2]);
        // Half a pixel is lost in each size.
        contains(drawing.region, self.seen(0.0)) && times(drawing) >= times(least) * 0.99
    }

    /// Whether a drawing has the size it should have and all that is seen now.
    pub fn is_covered_by(&self, drawing: Drawing) -> bool {
        self.has(drawing, 0.0)
    }

    /// Whether a drawing is still good: it has the size it should have, and what is around it is not about to
    /// be seen.
    pub fn is_served_by(&self, drawing: Drawing) -> bool {
        self.has(drawing, MARGIN / 2.0)
    }

    fn has(&self, drawing: Drawing, margin: f64) -> bool {
        if drawing.region == Drawing::whole(self.picture, self.stage).region {
            return drawing.out == self.size();
        }
        self.scaled(drawing.region) == drawing && contains(drawing.region, self.seen(margin))
    }

    /// Where a drawing goes: left, top, width and height. One that still has the size of another zoom is
    /// stretched.
    pub fn place(&self, drawing: Drawing) -> [f64; 4] {
        let [left, top, ..] = drawing.region.map(f64::from);
        // On whole pixels, so that it stays sharp.
        let start = |axis: usize, side: f64| (self.origin[axis] + side * self.zoom + 0.001).floor();
        let is_whole = drawing.region == Drawing::whole(self.picture, self.stage).region;
        let [width, height] = if is_whole {
            self.size()
        } else {
            self.scaled(drawing.region).out
        };
        [
            start(0, left),
            start(1, top),
            f64::from(width),
            f64::from(height),
        ]
    }

    /// Size of the whole image on screen.
    fn size(&self) -> Size {
        if is_same(self.zoom, self.whole_zoom()) {
            // Exactly what the worker draws when it opens it.
            return fitted(self.picture, self.room_inside());
        }
        self.picture.map(|side| scale(side, self.zoom))
    }

    /// The part that is seen with a margin around it, on whole pixels of the picture.
    fn seen(&self, margin: f64) -> [u32; 4] {
        let [across, down] = [0, 1].map(|axis| {
            let (side, stage) = (f64::from(self.picture[axis]), f64::from(self.stage[axis]));
            let at = |point: f64| ((point - self.origin[axis]) / self.zoom).clamp(0.0, side);
            // There is always something to draw, also when the image is far from the stage.
            let first = (at(-stage * margin) + SAME).floor().min(side - 1.0);
            let last = (at(stage * (1.0 + margin)) - SAME).ceil().max(first + 1.0);
            [first as u32, (last - first) as u32]
        });
        [across[0], down[0], across[1], down[1]]
    }

    /// A part of the picture with the size that it has with this zoom.
    fn scaled(&self, region: [u32; 4]) -> Drawing {
        Drawing {
            region,
            out: [region[2], region[3]].map(|side| scale(side, self.zoom)),
        }
    }

    fn whole_zoom(&self) -> f64 {
        self.fit_zoom().min(1.0)
    }

    fn fit_zoom(&self) -> f64 {
        let room = self.room_inside();
        let [across, down] =
            [0, 1].map(|axis| f64::from(room[axis]) / f64::from(self.picture[axis]));
        across.min(down).min(MAX_ZOOM)
    }

    /// The stage without its margin.
    fn room_inside(&self) -> Size {
        self.stage
            .map(|side| side.saturating_sub(2 * self.margin).max(1))
    }

    fn centre(&mut self) {
        self.origin = [0, 1].map(|axis| self.room(axis) / 2.0);
    }

    /// What is left of the stage on an axis. Less than nothing if the image is larger.
    fn room(&self, axis: usize) -> f64 {
        f64::from(self.stage[axis]) - f64::from(self.picture[axis]) * self.zoom
    }

    /// Keeps the image where a change of zoom may leave it: no edge goes further inside the stage than where
    /// it is with the whole image in the middle. Zooming in from there over any point never reaches this
    /// limit, so that the point stays in its place, and going back ends in the middle.
    fn limit(&mut self) {
        for axis in 0..2 {
            let whole = f64::from(self.picture[axis]) * self.whole_zoom();
            let edge = (f64::from(self.stage[axis]) - whole) / 2.0;
            let other = self.room(axis) - edge;
            self.origin[axis] = self.origin[axis].clamp(edge.min(other), edge.max(other));
        }
    }
}

/// Whether all of a part of the picture is in another one.
fn contains(one: [u32; 4], [left, top, width, height]: [u32; 4]) -> bool {
    one[0] <= left
        && one[1] <= top
        && one[0] + one[2] >= left + width
        && one[1] + one[3] >= top + height
}

fn scale(side: u32, zoom: f64) -> u32 {
    (f64::from(side) * zoom).round().max(1.0) as u32
}

fn is_same(one: f64, other: f64) -> bool {
    (one - other).abs() <= SAME * other
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAGE: Size = [1280, 704];
    const PHOTO: Size = [4000, 3000];

    /// The point of the image that is at `at`, as parts of its sides.
    fn point(view: &Viewport, at: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|axis| {
            (at[axis] - view.origin[axis]) / (f64::from(view.picture[axis]) * view.zoom)
        })
    }

    fn assert_near(one: [f64; 2], other: [f64; 2], what: &str) {
        let far = (0..2).any(|axis| (one[axis] - other[axis]).abs() > 0.002);
        assert!(!far, "{what}: {one:?} and {other:?}");
    }

    #[test]
    fn an_image_opens_whole_and_never_larger_than_it_is() {
        let large = Viewport::new(PHOTO, STAGE);
        assert_eq!(large.drawing(), Drawing::whole(PHOTO, [939, 704]));
        assert_eq!(large.place(large.drawing()), [170.0, 0.0, 939.0, 704.0]);
        assert!(large.is_fitted() && !large.is_cut());

        let small = Viewport::new([333, 100], STAGE);
        assert_eq!(small.zoom(), 1.0);
        assert_eq!(small.place(small.drawing()), [473.0, 302.0, 333.0, 100.0]);
        assert!(!small.is_fitted());
    }

    #[test]
    fn fit_enlarges_a_small_image_and_both_commands_follow_the_window() {
        let mut view = Viewport::new([320, 176], STAGE);
        view.fit();
        assert_eq!(view.zoom(), 4.0);
        assert!(view.is_fitted());
        view.set_stage([640, 704]);
        assert_eq!(view.zoom(), 2.0);

        let mut view = Viewport::new(PHOTO, STAGE);
        view.set_stage([400, 704]);
        assert_eq!(view.drawing().out, [400, 300]);
        view.show_actual_size();
        assert_eq!(view.zoom(), 1.0);
        // From here on it stays, with the same point in the middle.
        view.set_stage(STAGE);
        assert_eq!(view.zoom(), 1.0);
        assert_near(point(&view, view.middle()), [0.5, 0.5], "the middle");
        view.fit();
        assert_eq!(view.drawing().out, [939, 704]);
    }

    #[test]
    fn zooming_in_and_back_leaves_the_point_in_its_place() {
        for picture in [PHOTO, [3000, 4000], [640, 400], [9000, 300], [30, 30]] {
            let start = Viewport::new(picture, STAGE);
            let [left, top] = start.origin;
            let [width, height] = picture.map(|side| f64::from(side) * start.zoom);
            for part in [[0.0, 0.0], [0.99, 0.02], [0.3, 0.6], [1.0, 1.0]] {
                let at = [left + width * part[0], top + height * part[1]];
                let mut view = start;
                let seen = point(&view, at);
                for step in [1.25, 1.25, 1.1, 3.0, 0.5, 1.7, 0.8, 0.9, 1.3] {
                    view.zoom_by(step, at);
                    assert_near(point(&view, at), seen, &format!("{picture:?} {part:?}"));
                }
                view.zoom_to(start.zoom(), at);
                assert_eq!(view, start, "it is whole and in the middle again");
            }
        }
    }

    #[test]
    fn the_zoom_has_limits() {
        for (picture, least) in [(PHOTO, 0.1), ([64_000, 1000], 0.02), ([50, 50], 0.1)] {
            let mut view = Viewport::new(picture, STAGE);
            view.zoom_by(1e9, [600.0, 300.0]);
            assert_eq!(view.zoom(), MAX_ZOOM);
            view.zoom_by(0.0, [600.0, 300.0]);
            assert!(
                is_same(view.zoom(), least),
                "{} of {picture:?}",
                view.zoom()
            );
            view.zoom_by(f64::NAN, [600.0, 300.0]);
            assert!(is_same(view.zoom(), least));
        }
        // One pixel cannot fill the window.
        let mut dot = Viewport::new([1, 1], STAGE);
        dot.fit();
        assert_eq!(dot.zoom(), MAX_ZOOM);
    }

    #[test]
    fn it_moves_with_the_pointer_up_to_its_edges() {
        let mut view = Viewport::new(PHOTO, STAGE);
        assert!(!view.pan([50.0, 50.0]), "all of it is already seen");
        view.show_actual_size();
        assert!(view.is_cut());
        let before = view.origin;
        assert!(view.pan([-30.0, 45.0]));
        assert_eq!(view.origin, [before[0] - 30.0, before[1] + 45.0]);
        view.pan([1e6, 1e6]);
        assert_eq!(view.origin, [0.0, 0.0]);
        view.pan([-1e6, -1e6]);
        assert_eq!(view.origin, [1280.0 - 4000.0, 704.0 - 3000.0]);
        assert!(!view.pan([-1.0, 0.0]));
    }

    #[test]
    fn a_side_that_is_seen_whole_does_not_move() {
        let mut view = Viewport::new([4000, 500], STAGE);
        view.show_actual_size();
        view.pan([-100.0, -100.0]);
        assert_eq!(view.origin, [-1460.0, 102.0]);
        // What a zoom over a point has left aside can only go towards the middle.
        let mut view = Viewport::new(PHOTO, STAGE);
        view.zoom_by(1.2, [170.0, 100.0]);
        let aside = view.origin[0];
        assert!(aside > 100.0);
        view.pan([10.0, 0.0]);
        assert_eq!(view.origin[0], aside);
        view.pan([-500.0, 0.0]);
        assert!((view.origin[0] - view.room(0) / 2.0).abs() < 0.001);
    }

    #[test]
    fn only_what_is_seen_and_a_margin_is_drawn() {
        let mut view = Viewport::new(PHOTO, STAGE);
        view.show_actual_size();
        let drawing = view.drawing();
        assert_eq!(drawing.region, [1040, 972, 1920, 1056]);
        assert_eq!(drawing.out, [1920, 1056]);
        assert_eq!(view.place(drawing), [-320.0, -176.0, 1920.0, 1056.0]);

        // It serves until half of the margin is used.
        assert!(view.is_served_by(drawing));
        view.pan([150.0, 0.0]);
        assert!(view.is_served_by(drawing));
        view.pan([20.0, 0.0]);
        assert!(!view.is_served_by(drawing));
        assert!(view.is_served_by(view.drawing()));
        // At the edges there is no margin to miss.
        view.pan([1e6, 1e6]);
        assert_eq!(view.drawing().region, [0, 0, 1600, 880]);
        assert!(view.is_served_by(view.drawing()));
        // Another zoom needs another drawing, which meanwhile is this one stretched.
        let drawing = view.drawing();
        view.zoom_by(2.0, [0.0, 0.0]);
        assert!(!view.is_served_by(drawing));
        assert_eq!(view.place(drawing), [0.0, 0.0, 3200.0, 1760.0]);
    }

    #[test]
    fn every_drawing_is_a_part_of_the_picture_of_a_reasonable_size() {
        for picture in [PHOTO, [1, 1], [65_535, 1], [1, 65_535], [16_000, 16_000]] {
            let mut view = Viewport::new(picture, STAGE);
            for step in 0..400_u32 {
                match step % 4 {
                    0 => view.zoom_by(1.9, [f64::from(step * 3), 10.0]),
                    1 => view.zoom_by(0.6, [5.0, f64::from(step)]),
                    2 => {
                        view.pan([
                            f64::from(step) * 7.0 - 1300.0,
                            900.0 - f64::from(step) * 5.0,
                        ]);
                    }
                    _ => view.set_stage([STAGE[0] - step, STAGE[1] + step]),
                }
                let Drawing { region, out } = view.drawing();
                let [left, top, width, height] = region;
                assert!(width > 0 && height > 0, "{view:?}");
                assert!(left + width <= picture[0] && top + height <= picture[1]);
                for axis in 0..2 {
                    let most = view.stage[axis] * 3 / 2 + 2 * MAX_ZOOM as u32;
                    assert!((1..=most).contains(&out[axis]), "{out:?} in {view:?}");
                }
                assert!(view.is_served_by(view.drawing()), "{view:?}");
            }
        }
    }

    #[test]
    fn a_margin_stays_free_around_the_whole_picture() {
        let mut view = Viewport::with_margin(PHOTO, STAGE, 24);
        assert_eq!(view.drawing().out, [875, 656]);
        assert_eq!(view.place(view.drawing())[1], 24.0);
        assert!(view.is_fitted() && !view.is_cut());
        assert_near(
            view.on_stage([0.0, 3000.0]),
            [202.0, 680.0],
            "the bottom left corner",
        );
        // Its corners can also be seen with some room around them when it is larger than the stage.
        view.zoom_to(1.0, view.middle());
        view.pan([9e9, 9e9]);
        assert_eq!(view.origin, [24.0, 24.0]);
        view.pan([-9e9, -9e9]);
        assert_eq!(view.on_stage([4000.0, 3000.0]), [1256.0, 680.0]);
        view.show_whole();
        assert_eq!(view.drawing().out, [875, 656]);
        view.set_margin(0);
        assert_eq!(view, Viewport::new(PHOTO, STAGE));
    }

    #[test]
    fn a_picture_that_changes_fast_is_drawn_without_its_margin() {
        let mut view = Viewport::new(PHOTO, STAGE);
        assert_eq!(view.visible_drawing(), view.drawing());
        view.zoom_to(1.0, view.middle());
        let visible = view.visible_drawing();
        assert_eq!(visible.out, STAGE);
        assert!(view.is_covered_by(visible) && !view.is_served_by(visible));
        assert!(view.is_covered_by(view.drawing()) && view.is_served_by(view.drawing()));
        let rough = view.rough_drawing(90_112.0);
        assert_eq!(rough.region, visible.region);
        assert_eq!(rough.out, [405, 223]);
        assert!(view.is_shown_by(rough, rough) && !view.is_covered_by(rough));
        assert!(view.is_shown_by(visible, rough) && !view.is_shown_by(rough, visible));
        assert_eq!(view.rough_drawing(9e9), visible);
        view.pan([-10.0, 0.0]);
        assert!(!view.is_covered_by(visible) && !view.is_shown_by(rough, rough));
    }

    #[test]
    fn another_picture_takes_the_place_of_the_one_before() {
        let mut view = Viewport::new(PHOTO, STAGE);
        view.set_picture([3000, 4000]);
        assert_eq!(view, Viewport::new([3000, 4000], STAGE));
        view.fit();
        view.set_picture([100, 100]);
        assert!(view.is_fitted());

        // What was seen of it stays in the middle.
        let mut view = Viewport::new(PHOTO, STAGE);
        view.zoom_to(1.0, [300.0, 200.0]);
        let before = point(&view, view.middle());
        view.set_picture([3800, 2850]);
        assert_eq!(view.zoom(), 1.0);
        assert_near(point(&view, view.middle()), before, "the middle");
        view.set_picture([10, 10]);
        assert!(!view.is_cut());
    }
}
