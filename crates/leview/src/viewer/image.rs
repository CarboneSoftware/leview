//! The view of an image: which part of it is seen and how large (FR-08), and its movement (FR-09).
//! Design: `image-viewer-*`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_channel::oneshot;
use gpui::prelude::FluentBuilder;
use gpui::{
    App, Bounds, ContentMask, Context, Corners, CursorStyle, DispatchPhase, HitboxBehavior,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, PinchEvent, Pixels, Point, Render, RenderImage, Role, ScrollDelta, ScrollEvent,
    SharedString, StatefulInteractiveElement, Styled, Task, Window, canvas, checkerboard, div,
    fill, point, px, relative, rgb, size, text,
};
use image::{Frame, RgbaImage};
use leview_core::ipc::{ExportMetadata, ImageInfo};
use leview_core::picture::Size;
use leview_core::viewport::{Drawing, Viewport, ZOOM_STEP};
use leview_core::{Error, trace};
use leview_win::file::FileId;

use crate::i18n::t;
use crate::opening::received;
use crate::ui::tokens::{Theme, radius, size as sizes, space};
use crate::workers::{self, Frames, ImageWorker, Opened, Pending, Whole};

/// A file that takes less than this shows nothing in the meantime, so that the text does not blink.
pub const LOADING_DELAY: Duration = Duration::from_millis(200);
const LOADING_WIDTH: f32 = 240.0;
/// The line under the text and the thicker part of it.
const RAIL: f32 = 2.0;
const RAIL_MARK: f32 = 4.0;
/// Side of a cell of the grid behind a transparent image, in design pixels.
const GRID_CELL: f32 = 12.0;
/// Behind an image in full screen there is black in both themes.
const BLACK: u32 = 0x000000;

/// Lines that Windows says for a notch of the wheel, unless the user has chosen others.
const NOTCH_LINES: f32 = 3.0;
/// The movement of two fingers over a touchpad that is worth a line, in design pixels.
const LINE: f32 = 20.0;
/// Part of the stage that Ctrl and an arrow move.
const PAN: f64 = 0.125;
/// The largest frames of an animation, in real pixels: they are not drawn again for each zoom.
const FRAME: Size = [2560, 1440];

/// What draws the images of a window. The tests use another one.
pub trait ImageSource: Send + Sync {
    fn open(&self, path: PathBuf, fit: Size) -> Pending<Opened>;
    fn render(&self, region: [u32; 4], out: Size) -> Pending<workers::Pixels>;
    fn prefetch(&self, paths: Vec<PathBuf>, fit: Size);
    fn animate(&self, fit: Size) -> Frames;
    /// The whole picture of the image that is open.
    fn whole(&self) -> Pending<Whole>;
    /// The same for a worker that saves it, or that frame if it moves.
    fn picture(&self, frame: Option<u32>) -> Pending<workers::Picture>;
    /// What goes with it in a file that is saved with that size.
    fn export_metadata(&self, size: Size) -> Pending<ExportMetadata>;
    /// Frees the image that is open.
    fn close(&self);
}

impl ImageSource for ImageWorker {
    fn open(&self, path: PathBuf, fit: Size) -> Pending<Opened> {
        Self::open(self, path, fit)
    }

    fn render(&self, region: [u32; 4], out: Size) -> Pending<workers::Pixels> {
        Self::render(self, region, out)
    }

    fn prefetch(&self, paths: Vec<PathBuf>, fit: Size) {
        Self::prefetch(self, paths, fit);
    }

    fn animate(&self, fit: Size) -> Frames {
        Self::animate(self, fit)
    }

    fn whole(&self) -> Pending<Whole> {
        Self::whole(self)
    }

    fn picture(&self, frame: Option<u32>) -> Pending<workers::Picture> {
        Self::picture(self, frame)
    }

    fn export_metadata(&self, size: Size) -> Pending<ExportMetadata> {
        Self::export_metadata(self, size)
    }

    fn close(&self) {
        Self::close(self);
    }
}

/// Pixels ready to be painted, and the part of the image that they are.
struct Layer {
    pixels: Arc<RenderImage>,
    drawing: Drawing,
}

/// What an animation is doing.
enum Movement {
    Playing(Task<()>),
    /// The task waits for this to go on.
    Paused(Task<()>, Option<oneshot::Sender<()>>),
    /// It has played as many times as its file says.
    Ended,
}

pub struct ImageView {
    name: SharedString,
    source: Arc<dyn ImageSource>,
    info: ImageInfo,
    /// Which file it was when it was opened.
    file: FileId,
    viewport: Viewport,
    /// The whole image. It is under `detail`, so that there is always something to see.
    base: Layer,
    /// The part that is seen, with its exact size.
    detail: Option<Layer>,
    /// The drawing in progress. There is only one at a time.
    drawing: Option<Task<()>>,
    /// The last one that could not be made.
    failed: Option<Drawing>,
    movement: Option<Movement>,
    /// The number of the frame on screen, if it moves.
    frame: Option<u32>,
    /// Where the pointer was, while it drags the image.
    dragged: Option<Point<Pixels>>,
}

impl ImageView {
    /// `opened` is what `source` has just opened, and `beside` the width of what is at the right of the stage.
    pub fn new(
        name: SharedString,
        source: Arc<dyn ImageSource>,
        opened: Opened,
        beside: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Opened { info, pixels, file } = opened;
        let picture = [info.width, info.height];
        // It is on screen when the frame after the next one starts.
        window.on_next_frame(|window, _| {
            window.on_next_frame(|_, _| trace::event("image_visible"));
        });
        let mut this = Self {
            name,
            source,
            viewport: Viewport::new(picture, whole_stage(beside, window)),
            base: Layer {
                drawing: Drawing::whole(picture, pixels.size),
                pixels: to_image(pixels),
            },
            detail: None,
            drawing: None,
            failed: None,
            movement: None,
            frame: None,
            dragged: None,
            info,
            file,
        };
        // Its pixels are also in the memory of the graphics card.
        cx.on_release_in(window, |this, window, cx| {
            let detail = this.detail.take().map(|layer| layer.pixels);
            for pixels in [Some(this.base.pixels.clone()), detail]
                .into_iter()
                .flatten()
            {
                cx.drop_image(pixels, Some(window));
            }
        })
        .detach();
        if this.info.animated {
            this.play(window, cx);
        }
        this
    }

    /// Goes with the window, and asks for a new drawing if the one on screen has not the size it should have.
    /// Whoever shows the view calls it before each frame, with the width of what is at the right of the stage.
    pub fn follow(&mut self, beside: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.viewport.set_stage(whole_stage(beside, window));
        if self.viewport.is_served_by(self.base.drawing)
            && let Some(old) = self.detail.take()
        {
            cx.drop_image(old.pixels, Some(window));
        }
        let mut layers = [Some(&self.base), self.detail.as_ref()]
            .into_iter()
            .flatten();
        let is_exact = layers.any(|layer| self.viewport.is_served_by(layer.drawing));
        // The frames of an animation are never drawn again.
        if is_exact || self.drawing.is_some() || self.movement.is_some() {
            return;
        }
        let wanted = self.viewport.drawing();
        if self.failed == Some(wanted) {
            return;
        }
        let pixels = self.source.render(wanted.region, wanted.out);
        self.drawing = Some(cx.spawn_in(window, async move |this, cx| {
            let pixels = received(pixels.await);
            let _ = this.update_in(cx, |this, window, cx| {
                this.drawn(wanted, pixels, window, cx)
            });
        }));
    }

    fn drawn(
        &mut self,
        drawing: Drawing,
        pixels: Result<workers::Pixels, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drawing = None;
        match pixels {
            Ok(pixels) => {
                self.failed = None;
                let layer = Layer {
                    pixels: to_image(pixels),
                    drawing,
                };
                let is_whole = drawing.region == self.base.drawing.region;
                let old = if is_whole {
                    Some(std::mem::replace(&mut self.base, layer))
                } else {
                    self.detail.replace(layer)
                };
                if let Some(old) = old {
                    cx.drop_image(old.pixels, Some(window));
                }
            }
            // What is on screen stays, stretched.
            Err(error) => {
                trace::failure("render_failed", &error);
                self.failed = Some(drawing);
            }
        }
        // The next frame asks for another one if something has changed in the meantime.
        cx.notify();
    }

    fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut frames = self.source.animate(FRAME);
        let playing = cx.spawn_in(window, async move |this, cx| {
            let mut is_first = true;
            let mut until = cx.background_executor().now();
            while let Ok(frame) = frames.recv().await {
                let clock = cx.background_executor().clone();
                clock
                    .timer(until.saturating_duration_since(clock.now()))
                    .await;
                // Again after each pause, because there may already be another one.
                loop {
                    match this.update(cx, |this, _| this.pause_point()) {
                        Ok(Some(resumed)) => {
                            let _ = resumed.await;
                        }
                        Ok(None) => break,
                        Err(_) => return,
                    }
                }
                // After a pause or a slow frame, the rest keep their own time.
                until = next_time(until, clock.now(), frame.delay);
                let shown = this.update_in(cx, |this, window, cx| {
                    this.frame = Some(frame.index);
                    this.show_frame(frame.pixels, window, cx);
                });
                if shown.is_err() {
                    return;
                }
                is_first = false;
            }
            let _ = this.update(cx, |this, cx| {
                // Without any frame there is nothing to play again: it is a still image.
                this.movement = (!is_first).then_some(Movement::Ended);
                cx.notify();
            });
        });
        self.movement = Some(Movement::Playing(playing));
        cx.notify();
    }

    /// What the next frame has to wait for, if the animation is paused.
    fn pause_point(&mut self) -> Option<oneshot::Receiver<()>> {
        let Some(Movement::Paused(_, resume)) = &mut self.movement else {
            return None;
        };
        let (sender, resumed) = oneshot::channel();
        *resume = Some(sender);
        Some(resumed)
    }

    fn show_frame(&mut self, pixels: workers::Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let layer = Layer {
            drawing: Drawing::whole([self.info.width, self.info.height], pixels.size),
            pixels: to_image(pixels),
        };
        let old = std::mem::replace(&mut self.base, layer);
        cx.drop_image(old.pixels, Some(window));
        cx.notify();
    }

    /// Whether the animation is playing, if the image is one.
    pub fn is_playing(&self) -> Option<bool> {
        self.movement
            .as_ref()
            .map(|movement| matches!(movement, Movement::Playing(_)))
    }

    pub fn play_or_pause(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.movement.take() {
            Some(Movement::Playing(task)) => self.movement = Some(Movement::Paused(task, None)),
            Some(Movement::Paused(task, resume)) => {
                if let Some(resume) = resume {
                    let _ = resume.send(());
                }
                self.movement = Some(Movement::Playing(task));
            }
            Some(Movement::Ended) => self.play(window, cx),
            None => {}
        }
        cx.notify();
    }

    pub fn info(&self) -> &ImageInfo {
        &self.info
    }

    pub fn file(&self) -> FileId {
        self.file
    }

    /// The number of the frame on screen, if it moves.
    pub fn frame(&self) -> Option<u32> {
        self.frame
    }

    /// 1 is 100 %.
    pub fn zoom(&self) -> f64 {
        self.viewport.zoom()
    }

    pub fn min_zoom(&self) -> f64 {
        self.viewport.min_zoom()
    }

    pub fn is_fitted(&self) -> bool {
        self.viewport.is_fitted()
    }

    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.viewport.fit();
        cx.notify();
    }

    pub fn show_actual_size(&mut self, cx: &mut Context<Self>) {
        self.viewport.show_actual_size();
        cx.notify();
    }

    pub fn zoom_to(&mut self, zoom: f64, cx: &mut Context<Self>) {
        self.viewport.zoom_to(zoom, self.viewport.middle());
        cx.notify();
    }

    /// One step larger, or smaller if `steps` is -1.
    pub fn zoom_by_steps(&mut self, steps: i32, cx: &mut Context<Self>) {
        let times = ZOOM_STEP.powi(steps);
        self.viewport.zoom_by(times, self.viewport.middle());
        cx.notify();
    }

    /// Looks further to one side: `towards` is -1, 0 or 1 across and down.
    pub fn pan(&mut self, towards: [f64; 2], cx: &mut Context<Self>) {
        let stage = self.viewport.stage();
        let by = [0, 1].map(|axis| -towards[axis] * PAN * f64::from(stage[axis]));
        if self.viewport.pan(by) {
            cx.notify();
        }
    }

    fn turn_wheel(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<Self>) {
        let notches = match event.delta {
            ScrollDelta::Lines(lines) => lines.y / NOTCH_LINES,
            ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / LINE / NOTCH_LINES,
        };
        // Two fingers can also move only to one side.
        if notches != 0.0 {
            self.zoom_over(ZOOM_STEP.powf(notches.into()), event.position, window, cx);
        }
    }

    fn zoom_over(
        &mut self,
        times: f64,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let at = at - stage_origin(window);
        let scale = window.scale_factor();
        let at = [at.x, at.y].map(|side| f64::from(f32::from(side) * scale));
        self.viewport.zoom_by(times, at);
        cx.notify();
    }

    fn drag(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let Some(from) = self.dragged else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            return self.let_go(cx);
        }
        self.dragged = Some(event.position);
        let by = event.position - from;
        let scale = window.scale_factor();
        let by = [by.x, by.y].map(|side| f64::from(f32::from(side) * scale));
        if self.viewport.pan(by) {
            cx.notify();
        }
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.dragged.take().is_some() {
            cx.notify();
        }
    }

    /// Paints the layers on whole real pixels, so that they stay sharp.
    fn paint(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let layer = |layer: &Layer| {
            let place = self.viewport.place(layer.drawing);
            (layer.pixels.clone(), place, layer.drawing.out)
        };
        let base = layer(&self.base);
        let detail = self.detail.as_ref().map(layer);
        let colours = Theme::of(cx).colours;
        let transparent = self.info.has_alpha;
        let this = cx.weak_entity();
        canvas(
            |stage, window, _| window.insert_hitbox(stage, HitboxBehavior::Normal),
            move |stage, over, window, _| {
                let scale = window.scale_factor();
                let on_screen = |[left, top, width, height]: [f64; 4]| {
                    let start = |stage: Pixels, side: f64| {
                        px(((f32::from(stage) * scale).round() + side as f32) / scale)
                    };
                    Bounds::new(
                        point(start(stage.origin.x, left), start(stage.origin.y, top)),
                        size(px(width as f32 / scale), px(height as f32 / scale)),
                    )
                };
                let place = on_screen(base.1).intersect(&stage);
                if transparent {
                    window.paint_quad(fill(place, colours.check_a));
                    let cell = GRID_CELL * scale;
                    window.paint_quad(fill(place, checkerboard(colours.check_b, cell)));
                }
                // One over another, what is transparent in both would be seen twice.
                let covered = detail
                    .as_ref()
                    .map(|(_, place, _)| on_screen(*place).intersect(&stage));
                for part in around(place, covered) {
                    paint_layer(&base, &on_screen, part, window);
                }
                if let Some((detail, covered)) = detail.as_ref().zip(covered) {
                    paint_layer(detail, &on_screen, covered, window);
                }

                // As the wheel. `on_pinch` does nothing after a key, until the pointer moves.
                let pinched = this.clone();
                window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && over.should_handle_scroll(window) {
                        let times = f64::from(1.0 + event.delta);
                        let _ = pinched.update(cx, |this, cx| {
                            this.zoom_over(times, event.position, window, cx);
                        });
                    }
                });
                let dragging = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = dragging.update(cx, |this, cx| this.drag(event, window, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        let _ = this.update(cx, |this, cx| this.let_go(cx));
                    }
                });
            },
        )
        .size_full()
    }
}

/// When the frame that comes after one that is shown `now` has to be. `due` is when this one had to be.
fn next_time(due: Instant, now: Instant, delay: Duration) -> Instant {
    // The clock is late by some milliseconds, which would add up.
    let is_late = now.saturating_duration_since(due) > delay;
    (if is_late { now } else { due }) + delay
}

fn paint_layer(
    (pixels, place, out): &(Arc<RenderImage>, [f64; 4], Size),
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
        window.paint_image(whole, whole, Corners::default(), pixels.clone(), 0, false)
    });
    if let Err(error) = painted {
        trace::failure("paint_failed", &error);
    }
}

/// The parts of `whole` that `covered` leaves in sight: above, below, at the left and at the right.
fn around(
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

/// Pixels for GPUI, which takes blue, green and red in the place of red, green and blue. It copies nothing.
pub fn to_image(pixels: workers::Pixels) -> Arc<RenderImage> {
    let [width, height] = pixels.whole_size();
    let pixels = RgbaImage::from_raw(width, height, pixels.bytes).unwrap_or_default();
    Arc::new(RenderImage::new([Frame::new(pixels)]))
}

/// Where the stage of a window starts. In full screen it is the whole window.
fn stage_origin(window: &Window) -> Point<Pixels> {
    let top = if window.is_fullscreen() {
        0.0
    } else {
        sizes::TITLE_BAR
    };
    point(px(0.0), px(top))
}

/// The real pixels of the stage of a window: all of it except its two bars and what is at its right, which has the
/// width `beside`.
pub fn whole_stage(beside: f32, window: &Window) -> Size {
    let bounds = window.viewport_size();
    let bars = if window.is_fullscreen() {
        0.0
    } else {
        sizes::TITLE_BAR + sizes::BAR_IMAGE
    };
    real_pixels(
        size(bounds.width - px(beside), bounds.height - px(bars)),
        window,
    )
}

pub fn real_pixels(room: gpui::Size<Pixels>, window: &Window) -> Size {
    [room.width, room.height]
        .map(|side| (f32::from(side) * window.scale_factor()).round().max(1.0) as u32)
}

impl Render for ImageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cursor = match self.dragged {
            Some(_) => Some(CursorStyle::ClosedHand),
            None => self.viewport.is_cut().then_some(CursorStyle::OpenHand),
        };
        div()
            .id("image")
            .debug_selector(|| "image".to_owned())
            .role(Role::Image)
            .accessibility_id("image")
            .aria_label(self.name.clone())
            .size_full()
            .overflow_hidden()
            .when(window.is_fullscreen(), |view| view.bg(rgb(BLACK)))
            .when_some(cursor, |view, cursor| view.cursor(cursor))
            .on_scroll(cx.listener(|this, event, window, cx| {
                this.turn_wheel(event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if this.viewport.is_cut() {
                        this.dragged = Some(event.position);
                        cx.notify();
                    }
                }),
            )
            .child(self.paint(cx))
    }
}

pub fn loading(cx: &App) -> impl IntoElement {
    let theme = Theme::of(cx);
    let label = t(cx, "file-loading");
    div()
        .id("loading")
        .debug_selector(|| "loading".to_owned())
        .role(Role::Status)
        .aria_label(label.clone())
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S12))
        .w(px(LOADING_WIDTH))
        .child(div().text_color(theme.colours.text_2).child(text!(label)))
        .child(
            div()
                .relative()
                .w_full()
                .h(px(RAIL))
                .rounded(px(radius::FULL))
                .bg(theme.colours.line_strong)
                .child(
                    div()
                        .absolute()
                        .top(px((RAIL - RAIL_MARK) / 2.0))
                        .left(relative(0.22))
                        .w(relative(0.34))
                        .h(px(RAIL_MARK))
                        .rounded(px(radius::FULL))
                        .bg(theme.accent.ui),
                ),
        )
}

/// Images without workers or files, for the tests.
#[cfg(test)]
pub mod testing {
    use std::sync::Mutex;

    use futures_channel::mpsc::{UnboundedSender, unbounded};
    use leview_core::ErrorKind;
    use leview_core::formats::FormatId;
    use leview_core::picture::{byte_length, fitted};
    use leview_win::shm::Section;

    use super::*;

    type Answer = Result<Opened, Error>;

    /// What was asked of every source, in order.
    #[derive(Default)]
    pub struct Asked {
        pub opened: Vec<Size>,
        pub rendered: Vec<Drawing>,
        pub prefetched: Vec<Vec<String>>,
        /// Who receives the frames of each animation.
        pub animations: Vec<UnboundedSender<workers::Frame>>,
        /// Answers that a test holds back.
        pub waiting: Vec<oneshot::Sender<Result<workers::Pixels, Error>>>,
        pub hold: bool,
        pub closed: usize,
        /// How many times the whole picture was asked for, and the next answer if it is not a single pixel.
        pub wholes: usize,
        pub whole: Option<Result<Whole, Error>>,
        /// The frames whose picture was asked for to save it.
        pub pictures: Vec<Option<u32>>,
        /// Why it cannot be given.
        pub picture_failure: Option<ErrorKind>,
        /// Whether something can be seen through the picture that is saved, if it is not as in the file.
        pub picture_alpha: Option<bool>,
        /// The pictures do not arrive until this is empty.
        pub hold_pictures: bool,
        pub waiting_pictures: Vec<oneshot::Sender<Result<workers::Picture, Error>>>,
        /// What goes with the picture.
        pub carried: ExportMetadata,
        /// It cannot be read.
        pub no_metadata: bool,
        /// What the files that are opened from now on say, instead of being a PNG of 8 bits.
        pub info: Option<ImageInfo>,
        /// The sizes for which the metadata was asked for.
        pub metadata: Vec<Size>,
        /// The same with files.
        pub opening: Vec<(oneshot::Sender<Answer>, Answer)>,
        pub hold_opening: bool,
    }

    pub type Shared = Arc<Mutex<Asked>>;

    pub struct FakeSource(pub Shared);

    pub fn pixels(size: Size) -> workers::Pixels {
        workers::Pixels {
            size,
            bytes: vec![0; byte_length(size.map(|side| side + 2))],
        }
    }

    pub fn now<T>(answer: Result<T, Error>) -> Pending<T> {
        let (sender, pending) = oneshot::channel();
        let _ = sender.send(answer);
        pending
    }

    /// An answer that never comes, but that someone still has to give.
    pub fn never<T>() -> Pending<T> {
        let (sender, pending) = oneshot::channel();
        std::mem::forget(sender);
        pending
    }

    /// The name of a file says what it is: `4000x3000.png`, or the reason of an error. A GIF moves.
    fn answer_of(name: &str, animated: bool, fit: Size) -> Answer {
        let Some((width, height)) = name.split_once('x') else {
            let kind = serde_json::from_value(serde_json::Value::from(name)).unwrap();
            return Err(Error::new(kind, "a test"));
        };
        let [width, height] = [width, height].map(|side| side.parse().unwrap());
        let rendered = fitted([width, height], fit);
        Ok(Opened {
            info: ImageInfo {
                format: FormatId::Png,
                width,
                height,
                bit_depth: 8,
                pixel_bits: 32,
                has_alpha: false,
                pages: 1,
                animated,
                unseen: Vec::new(),
                attached: Vec::new(),
                rendered,
            },
            pixels: pixels(rendered),
            file: FileId::default(),
        })
    }

    impl ImageSource for FakeSource {
        fn open(&self, path: PathBuf, fit: Size) -> Pending<Opened> {
            let mut asked = self.0.lock().unwrap();
            asked.opened.push(fit);
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            match name.as_str() {
                "slow" => return never(),
                "nobody" => return oneshot::channel().1,
                _ => {}
            }
            let animated = path.extension().is_some_and(|extension| extension == "gif");
            let mut answer = answer_of(&name, animated, fit);
            if let (Ok(opened), Some(info)) = (&mut answer, &asked.info) {
                opened.info = ImageInfo {
                    width: opened.info.width,
                    height: opened.info.height,
                    rendered: opened.info.rendered,
                    ..info.clone()
                };
            }
            if !asked.hold_opening {
                return now(answer);
            }
            let (sender, pending) = oneshot::channel();
            asked.opening.push((sender, answer));
            pending
        }

        fn render(&self, region: [u32; 4], out: Size) -> Pending<workers::Pixels> {
            let mut asked = self.0.lock().unwrap();
            asked.rendered.push(Drawing { region, out });
            if asked.hold {
                let (sender, pending) = oneshot::channel();
                asked.waiting.push(sender);
                pending
            } else {
                now(Ok(pixels(out)))
            }
        }

        fn prefetch(&self, paths: Vec<PathBuf>, _: Size) {
            let name = |path: PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
            let names = paths.into_iter().map(name).collect();
            self.0.lock().unwrap().prefetched.push(names);
        }

        fn animate(&self, _: Size) -> Frames {
            let (sender, frames) = unbounded();
            self.0.lock().unwrap().animations.push(sender);
            frames
        }

        fn whole(&self) -> Pending<Whole> {
            let mut asked = self.0.lock().unwrap();
            asked.wholes += 1;
            now(asked.whole.take().unwrap_or_else(|| {
                Ok(Whole {
                    size: [1, 1],
                    bytes: vec![3, 2, 1, 255],
                })
            }))
        }

        fn picture(&self, frame: Option<u32>) -> Pending<workers::Picture> {
            let mut asked = self.0.lock().unwrap();
            asked.pictures.push(frame);
            if asked.hold_pictures {
                let (sender, pending) = oneshot::channel();
                asked.waiting_pictures.push(sender);
                return pending;
            }
            now(match asked.picture_failure {
                Some(kind) => Err(Error::new(kind, "a test")),
                None => Ok(picture_for_saving(&asked)),
            })
        }

        fn export_metadata(&self, size: Size) -> Pending<ExportMetadata> {
            let mut asked = self.0.lock().unwrap();
            asked.metadata.push(size);
            now(if asked.no_metadata {
                Err(Error::new(ErrorKind::Damaged, "a test"))
            } else {
                Ok(asked.carried.clone())
            })
        }

        fn close(&self) {
            self.0.lock().unwrap().closed += 1;
        }
    }

    fn picture_for_saving(asked: &Asked) -> workers::Picture {
        let of_file = asked.info.as_ref().is_some_and(|info| info.has_alpha);
        workers::Picture {
            size: [1, 1],
            has_alpha: asked.picture_alpha.unwrap_or(of_file),
            section: Section::new(4).unwrap(),
        }
    }

    /// The pictures to be saved arrive.
    pub fn give_pictures(asked: &Mutex<Asked>) {
        let mut asked = asked.lock().unwrap();
        asked.hold_pictures = false;
        for sender in std::mem::take(&mut asked.waiting_pictures) {
            let _ = sender.send(Ok(picture_for_saving(&asked)));
        }
    }

    /// The answer to a drawing that a test holds back.
    pub fn answer(asked: &Mutex<Asked>, answer: impl FnOnce(Size) -> Result<Size, ErrorKind>) {
        let mut asked = asked.lock().unwrap();
        let sender = asked.waiting.remove(0);
        let size = asked.rendered[asked.rendered.len() - 1 - asked.waiting.len()].out;
        let answer = answer(size)
            .map(pixels)
            .map_err(|kind| Error::new(kind, "a test"));
        let _ = sender.send(answer);
    }

    /// The answer to every file that a test holds back.
    pub fn answer_openings(asked: &Mutex<Asked>) {
        let opening = std::mem::take(&mut asked.lock().unwrap().opening);
        for (sender, answer) in opening {
            let _ = sender.send(answer);
        }
    }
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

    #[test]
    fn frames_keep_their_time_when_the_clock_is_a_little_late() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let delay = Duration::from_millis(40);
        assert_eq!(next_time(at(0), at(12), delay), at(40));
        // After a pause it does not run to make up for it.
        assert_eq!(next_time(at(40), at(5_000), delay), at(5_040));
    }
}
