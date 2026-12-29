//! The windows of Leview.

mod bar;
mod default_app;
pub mod file_notice;
mod licences;
pub mod media;
pub mod more;
pub mod music;
mod queue_panel;
pub mod settings;
mod start;

use gpui::{
    App, Bounds, SharedString, Size, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};

const APP_NAME: &str = "Leview";

/// The smallest size of every window, in design pixels.
const MIN_SIZE: Size<f32> = Size {
    width: 420.0,
    height: 480.0,
};

/// A window in the middle of the screen, of this size or what fits.
fn window_options(first_size: Size<f32>, title: SharedString, cx: &App) -> WindowOptions {
    let mut first_size = size(px(first_size.width), px(first_size.height));
    if let Some(screen) = cx.primary_display() {
        first_size = first_size.min(&screen.visible_bounds().size);
    }
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None, first_size, cx,
        ))),
        window_min_size: Some(size(px(MIN_SIZE.width), px(MIN_SIZE.height))),
        titlebar: Some(TitlebarOptions {
            title: Some(title),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    }
}
