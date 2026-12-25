//! The view of an image: whole if it is larger than the stage, otherwise with its own pixels (FR-08).
//! Design: `image-viewer-loading` and `image-viewer-transparent`.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, Corners, InteractiveElement, IntoElement, ParentElement, Pixels, Render,
    RenderImage, Role, SharedString, StatefulInteractiveElement, Styled, Task, Window, canvas,
    checkerboard, div, fill, point, px, relative, size, text,
};
use image::{Frame, RgbaImage};
use leview_core::ipc::ImageInfo;
use leview_core::picture::{Size, fitted};
use leview_core::{Error, ErrorKind, trace};

use super::file_error::file_error;
use crate::i18n::t;
use crate::opening::received;
use crate::ui::tokens::{Theme, radius, size as sizes, space};
use crate::workers::{self, ImageWorker, Opened, Pending};

/// An image that takes less than this shows nothing in the meantime, so that the text does not blink.
pub const LOADING_DELAY: Duration = Duration::from_millis(200);
const LOADING_WIDTH: f32 = 240.0;
/// The line under the text and the thicker part of it.
const RAIL: f32 = 2.0;
const RAIL_MARK: f32 = 4.0;
/// Side of a cell of the grid behind a transparent image, in design pixels.
const GRID_CELL: f32 = 12.0;

/// What draws the images of a window. The tests use another one.
pub trait ImageSource {
    fn render(&self, region: [u32; 4], out: Size) -> Pending<workers::Pixels>;
}

impl ImageSource for ImageWorker {
    fn render(&self, region: [u32; 4], out: Size) -> Pending<workers::Pixels> {
        Self::render(self, region, out)
    }
}

enum State {
    /// `late` once it has taken long enough to say so.
    Loading {
        late: bool,
    },
    Shown(Picture),
    Failed(ErrorKind),
}

struct Picture {
    info: ImageInfo,
    pixels: Arc<RenderImage>,
    /// The size of `pixels`, and the last one that could not be drawn.
    drawn: Size,
    failed: Option<Size>,
}

pub struct ImageView {
    name: SharedString,
    source: Box<dyn ImageSource>,
    state: State,
    /// Room for the image, in real pixels.
    stage: Size,
    /// The drawing in progress. There is only one at a time.
    drawing: Option<Task<()>>,
    _opening: Task<()>,
    _late: Task<()>,
}

impl ImageView {
    /// `opened` is what `source` was asked for this stage. `late` if the user already sees that it is opening.
    pub fn new(
        name: SharedString,
        source: Box<dyn ImageSource>,
        opened: Pending<Opened>,
        late: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            name,
            source,
            state: State::Loading { late },
            stage: whole_stage(window),
            drawing: None,
            _opening: cx.spawn_in(window, async move |this, cx| {
                let opened = received(opened.await);
                let _ = this.update_in(cx, |this, window, cx| this.opened(opened, window, cx));
            }),
            _late: cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOADING_DELAY).await;
                let _ = this.update(cx, |this, cx| {
                    if let State::Loading { late } = &mut this.state {
                        *late = true;
                        cx.notify();
                    }
                });
            }),
        }
    }

    fn opened(
        &mut self,
        opened: Result<Opened, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picture = opened.and_then(|Opened { info, pixels }| {
            Ok(Picture {
                info,
                drawn: pixels.size,
                pixels: to_image(pixels)?,
                failed: None,
            })
        });
        self.state = match picture {
            Ok(picture) => {
                // It is on screen when the frame after the next one starts.
                window.on_next_frame(|window, _| {
                    window.on_next_frame(|_, _| trace::event("image_visible"));
                });
                State::Shown(picture)
            }
            Err(error) => {
                trace::failure("open_failed", &error);
                State::Failed(error.kind)
            }
        };
        cx.notify();
    }

    /// Asks for a new drawing if the one on screen has not the size it should have.
    fn draw(&mut self, stage: Size, window: &mut Window, cx: &mut Context<Self>) {
        self.stage = stage;
        let State::Shown(picture) = &self.state else {
            return;
        };
        let info = &picture.info;
        let wanted = fitted([info.width, info.height], stage);
        if self.drawing.is_some() || wanted == picture.drawn || picture.failed == Some(wanted) {
            return;
        }
        let pixels = self.source.render([0, 0, info.width, info.height], wanted);
        self.drawing = Some(cx.spawn_in(window, async move |this, cx| {
            let pixels = received(pixels.await).and_then(to_image);
            let _ = this.update_in(cx, |this, window, cx| {
                this.drawn(wanted, pixels, window, cx)
            });
        }));
    }

    fn drawn(
        &mut self,
        size: Size,
        pixels: Result<Arc<RenderImage>, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drawing = None;
        let State::Shown(picture) = &mut self.state else {
            return;
        };
        match pixels {
            Ok(pixels) => {
                picture.drawn = size;
                picture.failed = None;
                let old = std::mem::replace(&mut picture.pixels, pixels);
                cx.drop_image(old, Some(window));
            }
            // The one on screen stays, stretched.
            Err(error) => {
                trace::failure("render_failed", &error);
                picture.failed = Some(size);
            }
        }
        // The window may have changed again in the meantime.
        self.draw(self.stage, window, cx);
        cx.notify();
    }
}

fn to_image(pixels: workers::Pixels) -> Result<Arc<RenderImage>, Error> {
    let [width, height] = pixels.size;
    // GPUI takes blue, green and red in the place of red, green and blue.
    let pixels = RgbaImage::from_raw(width, height, pixels.bytes)
        .ok_or_else(|| Error::new(ErrorKind::Internal, "pixels are missing"))?;
    Ok(Arc::new(RenderImage::new([Frame::new(pixels)])))
}

/// The real pixels of the stage of a window: all of it except its title bar.
pub fn whole_stage(window: &Window) -> Size {
    let bounds = window.viewport_size();
    let room = size(bounds.width, bounds.height - px(sizes::TITLE_BAR));
    real_pixels(room, window)
}

pub fn real_pixels(room: gpui::Size<Pixels>, window: &Window) -> Size {
    [room.width, room.height]
        .map(|side| (f32::from(side) * window.scale_factor()).round().max(1.0) as u32)
}

impl Render for ImageView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = div()
            .flex()
            .flex_1()
            .min_w_0()
            .size_full()
            .items_center()
            .justify_center();
        match &self.state {
            State::Loading { late: false } => view,
            State::Loading { late: true } => view.child(loading(cx)),
            State::Failed(reason) => view.child(file_error(self.name.clone(), *reason, cx)),
            State::Shown(picture) => view.child(
                div()
                    .id("image")
                    .debug_selector(|| "image".to_owned())
                    .role(Role::Image)
                    .accessibility_id("image")
                    .aria_label(self.name.clone())
                    .size_full()
                    .child(paint(picture, cx)),
            ),
        }
    }
}

/// Paints the picture in the middle of the stage, on whole real pixels so that it stays sharp.
fn paint(picture: &Picture, cx: &mut Context<ImageView>) -> impl IntoElement {
    let this = cx.entity().downgrade();
    let whole = [picture.info.width, picture.info.height];
    let pixels = picture.pixels.clone();
    let colours = Theme::of(cx).colours;
    let transparent = picture.info.has_alpha;
    canvas(
        move |bounds, window, cx| {
            let stage = real_pixels(bounds.size, window);
            let _ = this.update(cx, |this, cx| this.draw(stage, window, cx));
            centred(fitted(whole, stage), stage, bounds, window.scale_factor())
        },
        move |_, place, window, _| {
            if transparent {
                let cell = GRID_CELL * window.scale_factor();
                window.paint_quad(fill(place, colours.check_a));
                window.paint_quad(fill(place, checkerboard(colours.check_b, cell)));
            }
            let painted = window.paint_image(place, place, Corners::default(), pixels, 0, false);
            if let Err(error) = painted {
                trace::failure("paint_failed", &error);
            }
        },
    )
    .size_full()
}

/// The place of an image of that many real pixels, in design pixels.
fn centred(image: Size, stage: Size, bounds: Bounds<Pixels>, scale: f32) -> Bounds<Pixels> {
    let start = |bounds: Pixels, stage: u32, image: u32| {
        let start = (f32::from(bounds) * scale).round() + (stage.saturating_sub(image) / 2) as f32;
        px(start / scale)
    };
    Bounds::new(
        point(
            start(bounds.origin.x, stage[0], image[0]),
            start(bounds.origin.y, stage[1], image[1]),
        ),
        size(px(image[0] as f32 / scale), px(image[1] as f32 / scale)),
    )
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
    use std::path::PathBuf;
    use std::sync::Mutex;

    use futures_channel::oneshot;
    use leview_core::formats::FormatId;
    use leview_core::picture::byte_length;

    use super::*;

    /// What was asked of every source, in order.
    #[derive(Default)]
    pub struct Asked {
        pub opened: Vec<Size>,
        pub rendered: Vec<Size>,
        /// Answers that a test holds back.
        pub waiting: Vec<oneshot::Sender<Result<workers::Pixels, Error>>>,
        pub hold: bool,
    }

    pub type Shared = Arc<Mutex<Asked>>;

    pub struct FakeSource(pub Shared);

    fn pixels(size: Size) -> workers::Pixels {
        workers::Pixels {
            size,
            bytes: vec![0; byte_length(size)],
        }
    }

    pub fn now<T>(answer: Result<T, Error>) -> Pending<T> {
        let (sender, pending) = oneshot::channel();
        let _ = sender.send(answer);
        pending
    }

    impl FakeSource {
        /// The name of the file says what it is: `4000x3000.png`, or the reason of an error.
        pub fn open(&self, path: PathBuf, fit: Size) -> Pending<Opened> {
            self.0.lock().unwrap().opened.push(fit);
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let failed = |kind| now(Err(Error::new(kind, "a test")));
            if path.extension().is_none_or(|extension| extension != "png") {
                return failed(ErrorKind::Unsupported);
            }
            let Some((width, height)) = name.split_once('x') else {
                return match name.as_str() {
                    "slow" => {
                        // An answer that never comes, but that someone still has to give.
                        let (sender, pending) = oneshot::channel();
                        std::mem::forget(sender);
                        pending
                    }
                    "nobody" => oneshot::channel().1,
                    name => failed(serde_json::from_value(serde_json::Value::from(name)).unwrap()),
                };
            };
            let [width, height] = [width, height].map(|side| side.parse().unwrap());
            let rendered = fitted([width, height], fit);
            now(Ok(Opened {
                info: ImageInfo {
                    format: FormatId::Png,
                    width,
                    height,
                    bit_depth: 8,
                    has_alpha: false,
                    pages: 1,
                    animated: false,
                    rendered,
                },
                pixels: pixels(rendered),
            }))
        }
    }

    impl ImageSource for FakeSource {
        fn render(&self, _: [u32; 4], out: Size) -> Pending<workers::Pixels> {
            let mut asked = self.0.lock().unwrap();
            asked.rendered.push(out);
            if asked.hold {
                let (sender, pending) = oneshot::channel();
                asked.waiting.push(sender);
                pending
            } else {
                now(Ok(pixels(out)))
            }
        }
    }

    /// The answer to a drawing that a test holds back.
    pub fn answer(asked: &Mutex<Asked>, answer: impl FnOnce(Size) -> Result<Size, ErrorKind>) {
        let mut asked = asked.lock().unwrap();
        let sender = asked.waiting.remove(0);
        let size = asked.rendered[asked.rendered.len() - 1 - asked.waiting.len()];
        let answer = answer(size)
            .map(pixels)
            .map_err(|kind| Error::new(kind, "a test"));
        let _ = sender.send(answer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_in_the_middle_on_whole_pixels() {
        let bounds = Bounds::new(point(px(0.0), px(44.0)), size(px(1000.0), px(701.0)));
        let place = centred([333, 100], [1500, 1052], bounds, 1.5);
        let real = |value: Pixels| f32::from(value) * 1.5;
        assert!((real(place.origin.x) - 583.0).abs() < 0.01);
        assert!((real(place.origin.y) - (66.0 + 476.0)).abs() < 0.01);
        assert!((real(place.size.width) - 333.0).abs() < 0.01);
    }
}
