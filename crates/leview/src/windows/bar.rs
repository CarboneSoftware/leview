//! The bar under an image or an error, to go through the folder and to change the zoom. Design:
//! `image-viewer-*` and `file-error`.

use gpui::prelude::FluentBuilder;
use gpui::{
    App, ClickEvent, Context, Entity, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use leview_core::viewport::{MAX_ZOOM, ZOOM_STEP};

use super::media::MediaWindow;
use crate::i18n::{t, t_with};
use crate::ui::button::IconButton;
use crate::ui::icon::Icon;
use crate::ui::slider::Slider;
use crate::ui::tokens::{StyledText, Theme, size as sizes, space};
use crate::viewer::image::ImageView;

const ZOOM_WIDTH: f32 = 140.0;
const PERCENTAGE_WIDTH: f32 = 52.0;
const SEPARATOR_HEIGHT: f32 = 20.0;
/// In a narrower window, the zoom has only its buttons.
const NARROW: f32 = 640.0;
/// In one still narrower, there is no space between them.
const NARROWEST: f32 = 480.0;

/// What a button does. The pointer does not leave the focus on it, so that the keys go on being those of the view.
fn press(
    cx: &mut Context<MediaWindow>,
    act: impl Fn(&mut MediaWindow, &mut Window, &mut Context<MediaWindow>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |media, event: &ClickEvent, window, cx| {
        if !event.is_keyboard() {
            window.focus(media.focus(), cx);
        }
        act(media, window, cx);
    })
}

/// What a button does to the image.
fn change(
    cx: &mut Context<MediaWindow>,
    image: &Entity<ImageView>,
    act: impl Fn(&mut ImageView, &mut Window, &mut Context<ImageView>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let image = image.downgrade();
    press(cx, move |_, window, cx| {
        let _ = image.update(cx, |image, cx| act(image, window, cx));
    })
}

/// `can_go` says whether there is a previous file and a next one. Without an image, only they can be used.
pub fn bar(
    image: Option<&Entity<ImageView>>,
    can_go: [bool; 2],
    window: &mut Window,
    cx: &mut Context<MediaWindow>,
) -> impl IntoElement {
    let [has_previous, has_next] = can_go;
    let width = window.viewport_size().width;
    let is_playing = image.and_then(|image| image.read(cx).is_playing());
    div()
        .debug_selector(|| "bar".to_owned())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(if width < px(NARROWEST) {
            0.0
        } else {
            space::S4
        }))
        .h(px(sizes::BAR_IMAGE))
        .px(px(space::S12))
        .bg(Theme::of(cx).colours.surface)
        .child(
            IconButton::new("previous", Icon::Previous, t(cx, "media-previous"))
                .shortcut(t(cx, "shortcut-left"))
                .disabled(!has_previous)
                .on_click(press(cx, |media, window, cx| media.browse(-1, window, cx))),
        )
        .children(image.zip(is_playing).map(|(image, is_playing)| {
            let (icon, label) = if is_playing {
                (Icon::Pause, "player-pause")
            } else {
                (Icon::Play, "player-play")
            };
            IconButton::new("play", icon, t(cx, label))
                .shortcut(t(cx, "shortcut-play"))
                .on_click(change(cx, image, ImageView::play_or_pause))
        }))
        .child(
            IconButton::new("next", Icon::Next, t(cx, "media-next"))
                .shortcut(t(cx, "shortcut-right"))
                .disabled(!has_next)
                .on_click(press(cx, |media, window, cx| media.browse(1, window, cx))),
        )
        .child(div().flex_1())
        .when_some(image, |bar, image| {
            let separator = || (width >= px(NARROWEST)).then(|| separator(cx));
            let separators = [separator(), separator()];
            let [first, second] = separators;
            bar.child(
                IconButton::text("fit", t(cx, "image-fit"), t(cx, "image-fit-name"))
                    .active(image.read(cx).is_fitted())
                    .on_click(change(cx, image, |image, _, cx| image.fit(cx))),
            )
            .child(
                IconButton::text(
                    "actual-size",
                    percentage(1.0, cx),
                    t(cx, "image-actual-size"),
                )
                .on_click(change(cx, image, |image, _, cx| image.show_actual_size(cx))),
            )
            .children(first)
            .child(
                IconButton::new("zoom-out", Icon::Minus, t(cx, "image-zoom-out"))
                    .shortcut(t(cx, "shortcut-zoom-out"))
                    .on_click(change(cx, image, |image, _, cx| {
                        image.zoom_by_steps(-1, cx)
                    })),
            )
            .when(width >= px(NARROW), |bar| bar.child(zoom(image, cx)))
            .child(
                IconButton::new("zoom-in", Icon::Plus, t(cx, "image-zoom-in"))
                    .shortcut(t(cx, "shortcut-zoom-in"))
                    .on_click(change(cx, image, |image, _, cx| image.zoom_by_steps(1, cx))),
            )
            .child(level(image, cx))
            .children(second)
            .child(
                IconButton::new("full-screen", Icon::FullScreen, t(cx, "player-full-screen"))
                    .shortcut(t(cx, "shortcut-full-screen"))
                    .on_click(press(cx, |_, window, _| window.toggle_fullscreen())),
            )
        })
}

fn separator(cx: &App) -> impl IntoElement + use<> {
    div()
        .flex_none()
        .w(px(1.0))
        .h(px(SEPARATOR_HEIGHT))
        .mx(px(space::S4))
        .bg(Theme::of(cx).colours.line)
}

fn zoom(image: &Entity<ImageView>, cx: &App) -> impl IntoElement + use<> {
    let view = image.read(cx);
    let zoom = [view.zoom(), view.min_zoom(), MAX_ZOOM].map(|zoom| zoom * 100.0);
    let text = percentage(view.zoom(), cx);
    let image = image.downgrade();
    div().w(px(ZOOM_WIDTH)).child(Slider::proportional(
        "zoom",
        t(cx, "image-zoom"),
        [zoom[0], zoom[1], zoom[2], ZOOM_STEP],
        text,
        move |percent, _, _, cx| {
            let _ = image.update(cx, |image, cx| image.zoom_to(percent / 100.0, cx));
        },
    ))
}

fn level(image: &Entity<ImageView>, cx: &App) -> impl IntoElement + use<> {
    let shown = percentage(image.read(cx).zoom(), cx);
    div()
        .id("zoom-level")
        .debug_selector(|| "zoom-level".to_owned())
        .role(Role::Label)
        .accessibility_id("zoom-level")
        // AccessKit names a label by its value.
        .aria_value(shown.clone())
        .flex()
        .flex_none()
        .justify_end()
        .min_w(px(PERCENTAGE_WIDTH))
        .tabular()
        .child(shown)
}

fn percentage(zoom: f64, cx: &App) -> SharedString {
    let percent = format!("{:.0}", zoom * 100.0);
    t_with(cx, "image-percentage", "percent", percent)
}
