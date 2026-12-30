//! Start screen: invites the user to open or drop a file.
//! Design: `start-screen`, `start-screen-drop` and `start-screen-narrow`.

use gpui::{
    App, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, text,
};

use super::settings;
use crate::app::OpenFiles;
use crate::i18n::{t, t_with};
use crate::ui::button::{Button, ButtonKind, IconButton};
use crate::ui::icon::{Icon, icon};
use crate::ui::tokens::{CAPTION, DISPLAY, StyledText, Theme, radius, space};

/// Icons that say which kinds of file Leview opens.
const KIND_ICON: f32 = 28.0;
const DROP_ICON: f32 = 40.0;

/// The start screen has no menu, so its bar opens the settings.
pub fn settings_button(cx: &App) -> IconButton {
    IconButton::new("settings", Icon::Settings, t(cx, "menu-settings"))
        .on_click(|_, _, cx| settings::open(cx))
}

pub fn start_screen(cx: &App) -> impl IntoElement {
    let colours = Theme::of(cx).colours;
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(space::S24))
        .p(px(space::S24))
        .text_center()
        .child(
            div().flex().gap(px(space::S16)).children(
                [Icon::Image, Icon::Video, Icon::Music]
                    .map(|kind| icon(kind, KIND_ICON, colours.text_2)),
            ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(space::S4))
                .child(heading("start-title", t(cx, "start-title")))
                .child(
                    div()
                        .text_color(colours.text_2)
                        .child(text!(t(cx, "start-subtitle"))),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S12))
                .child(
                    Button::new("open", t(cx, "start-open"))
                        .kind(ButtonKind::Primary)
                        .large()
                        .icon(Icon::Open)
                        .shortcut(t(cx, "shortcut-open"))
                        .on_click(|_, window: &mut Window, cx| {
                            window.dispatch_action(Box::new(OpenFiles), cx);
                        }),
                )
                .child(
                    div()
                        .text(CAPTION)
                        .text_color(colours.text_2)
                        .child(text!(t(cx, "shortcut-open"))),
                ),
        )
}

/// The start screen while `files` files are held over the window.
pub fn drop_screen(files: usize, cx: &App) -> impl IntoElement {
    let theme = Theme::of(cx);
    div().size_full().p(px(space::S16)).child(
        div()
            .id("drop")
            .role(Role::Status)
            .accessibility_id("drop")
            .aria_label(t(cx, "start-drop-title"))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(space::S8))
            .size_full()
            .border(px(space::S2))
            .border_color(theme.accent.ui)
            .rounded(px(radius::PANEL))
            .text_center()
            .child(icon(Icon::Open, DROP_ICON, theme.colours.text))
            .child(heading("drop-title", t(cx, "start-drop-title")))
            .child(div().text_color(theme.colours.text_2).child(text!(t_with(
                cx,
                "start-drop-count",
                "count",
                files
            )))),
    )
}

fn heading(id: &'static str, text: SharedString) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(1)
        .aria_label(text.clone())
        .text(DISPLAY)
        .child(text)
}
