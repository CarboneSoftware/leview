//! What the title bar says about a new version, without covering anything or stopping what plays. Design:
//! `message-update-*`.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, text,
};
use leview_core::update::Version;

use super::{Stage, Updates, accept, dismiss};
use crate::i18n::{t, t_with};
use crate::ui::button::IconButton;
use crate::ui::focus::{CONTROL, TabOrder, focus_handle, focus_ring};
use crate::ui::icon::Icon;
use crate::ui::progress::ProgressBar;
use crate::ui::tokens::{BODY, STRONG, StyledText, Theme, radius, space};

const HEIGHT: f32 = 32.0;
const LINK_HEIGHT: f32 = 26.0;
const PROGRESS: f32 = 80.0;
const SMALL_PROGRESS: f32 = 40.0;
/// Room for `100%`.
const PERCENT: f32 = 36.0;
/// In a narrower window, only the buttons are seen, so that the name of the file is too.
const NARROW: f32 = 900.0;

/// What there is to say now, for a title bar. `is_hidden` if it is with controls that hide.
pub fn of(is_hidden: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let is_narrow = window.viewport_size().width < px(NARROW);
    match Updates::stage(cx) {
        Stage::Downloading(version, percent) => {
            Some(downloading(version, percent, is_narrow, cx).into_any_element())
        }
        Stage::Installing(_) => None,
        // The user has accepted it, and can go back to what is asked.
        Stage::Asking(version) => {
            Some(available(version, false, is_narrow, is_hidden, window, cx).into_any_element())
        }
        Stage::Idle | Stage::Checking { .. } => {
            let version = Updates::announced(cx)?;
            Some(available(version, true, is_narrow, is_hidden, window, cx).into_any_element())
        }
    }
}

fn pill(label: SharedString, cx: &App) -> gpui::Stateful<Div> {
    let colours = Theme::of(cx).colours;
    div()
        .id("update-notice")
        .debug_selector(|| "update-notice".to_owned())
        .role(Role::Status)
        .accessibility_id("update-notice")
        .aria_label(label)
        .flex()
        .items_center()
        .whitespace_nowrap()
        .h(px(HEIGHT))
        .bg(colours.raised)
        .border_1()
        .border_color(colours.line_strong)
        .rounded(px(radius::CONTROL))
        .text(BODY)
        .text_color(colours.text)
}

fn available(
    version: Version,
    can_dismiss: bool,
    is_narrow: bool,
    is_hidden: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let text = t_with(cx, "update-available", "version", version.short());
    let dismiss = can_dismiss.then(|| {
        IconButton::new("update-dismiss", Icon::Close, t(cx, "notice-dismiss"))
            .small()
            .unseen(is_hidden)
            .on_click(|_, _, cx| dismiss(cx))
    });
    let pill = pill(text.clone(), cx).px(px(space::S2));
    if is_narrow {
        let label = t_with(cx, "update-to", "version", version.short());
        let update = IconButton::new("update-accept", Icon::Update, label)
            .small()
            .unseen(is_hidden)
            .on_click(|_, window, cx| accept(window.window_handle(), cx));
        return pill.child(update).children(dismiss);
    }
    pill.pl(px(space::S12))
        .gap(px(space::S8))
        .child(text!(text))
        .child(link(window, cx))
        .children(dismiss)
}

/// The button that looks like a part of the text.
fn link(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    const ID: &str = "update-accept";
    let theme = Theme::of(cx);
    let label = t(cx, "update-accept");
    let focus = focus_handle(ID, TabOrder::Content, window, cx);
    div()
        .id(ID)
        .debug_selector(|| ID.to_owned())
        .role(Role::Button)
        .accessibility_id(ID)
        .aria_label(label.clone())
        .track_focus(&focus)
        .key_context(CONTROL)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(LINK_HEIGHT))
        .px(px(space::S8))
        .rounded(px(radius::CONTROL))
        .cursor_pointer()
        .hover(|style| style.bg(theme.colours.hover))
        .active(|style| style.bg(theme.colours.pressed))
        .text(STRONG)
        .text_color(theme.accent.text)
        .whitespace_nowrap()
        .child(div().underline().child(label))
        .on_click(|_, window, cx| accept(window.window_handle(), cx))
        // Inside, because it touches the edge of the notice.
        .children(focus_ring(&focus, 0.0, radius::CONTROL, window, cx))
}

fn downloading(version: Version, percent: u8, is_narrow: bool, cx: &App) -> impl IntoElement {
    let text = t_with(cx, "update-downloading", "version", version.short());
    let width = if is_narrow { SMALL_PROGRESS } else { PROGRESS };
    pill(text.clone(), cx)
        .map(|pill| {
            if is_narrow {
                return pill.pl(px(space::S8)).pr(px(space::S4)).gap(px(space::S4));
            }
            pill.pl(px(space::S12))
                .pr(px(space::S8))
                .gap(px(space::S8))
                .child(text!(text.clone()))
        })
        .child(div().flex_none().w(px(width)).child(ProgressBar::new(
            "update-progress",
            text,
            percent,
        )))
        .child(
            div()
                .flex()
                .flex_none()
                .justify_end()
                .w(px(PERCENT))
                .tabular()
                .child(format!("{percent}%")),
        )
}
