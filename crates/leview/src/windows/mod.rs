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
mod updates;

use gpui::{
    App, Bounds, DisplayId, Pixels, PlatformDisplay, SharedString, Size, TitlebarOptions, Window,
    WindowBounds, WindowOptions, point, px, size,
};
use leview_core::reopen::Reopened;

const APP_NAME: &str = "Leview";

/// The smallest size of every window, in design pixels.
const MIN_SIZE: Size<f32> = Size {
    width: 420.0,
    height: 480.0,
};

/// A window in the middle of the screen, of this size or what fits.
fn window_options(first_size: Size<f32>, title: SharedString, cx: &App) -> WindowOptions {
    let first_size = fitting(first_size, cx);
    let place = WindowBounds::Windowed(Bounds::centered(None, first_size, cx));
    options(place, None, title)
}

/// A window where it was before an update, if that is still in a screen. Otherwise, in the middle of it.
fn options_again(
    was: &Reopened,
    first_size: Size<f32>,
    title: SharedString,
    cx: &App,
) -> WindowOptions {
    let bounds = was.bounds.map(|[left, top, width, height]| Bounds {
        origin: point(px(left), px(top)),
        size: size(px(width), px(height)).max(&size(px(MIN_SIZE.width), px(MIN_SIZE.height))),
    });
    let displays = cx.displays();
    let screen = bounds.and_then(|bounds| {
        let is_there = |screen: &&_| -> bool {
            let screen: &std::rc::Rc<dyn PlatformDisplay> = screen;
            screen.visible_bounds().contains(&bounds.center())
        };
        displays.iter().find(is_there)
    });
    let (place, screen) = match (bounds, screen) {
        (Some(bounds), Some(screen)) => (bounds, Some(screen.id())),
        (Some(bounds), None) => {
            let size = Size {
                width: f32::from(bounds.size.width),
                height: f32::from(bounds.size.height),
            };
            (Bounds::centered(None, fitting(size, cx), cx), None)
        }
        (None, _) => (Bounds::centered(None, fitting(first_size, cx), cx), None),
    };
    let place = if was.is_maximised {
        WindowBounds::Maximized(place)
    } else {
        WindowBounds::Windowed(place)
    };
    options(place, screen, title)
}

/// Where a window is, to open it again there, and whether it is maximised. In full screen, where it was before.
fn place_of(window: &Window) -> (Option<[f32; 4]>, bool) {
    let place = window.window_bounds();
    let is_maximised = matches!(place, WindowBounds::Maximized(_));
    let Bounds { origin, size } = place.get_bounds();
    let place = [origin.x, origin.y, size.width, size.height].map(f32::from);
    (Some(place), is_maximised)
}

/// That size, or what fits in the screen.
fn fitting(first_size: Size<f32>, cx: &App) -> Size<Pixels> {
    let mut first_size = size(px(first_size.width), px(first_size.height));
    if let Some(screen) = cx.primary_display() {
        first_size = first_size.min(&screen.visible_bounds().size);
    }
    first_size
}

fn options(
    place: WindowBounds,
    display_id: Option<DisplayId>,
    title: SharedString,
) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(place),
        display_id,
        window_min_size: Some(size(px(MIN_SIZE.width), px(MIN_SIZE.height))),
        titlebar: Some(TitlebarOptions {
            title: Some(title),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    }
}
