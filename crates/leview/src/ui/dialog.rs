//! A question over a whole window, which has to be answered before anything else. Design: `message-*`.

use gpui::prelude::FluentBuilder;
use gpui::{
    App, FocusHandle, InteractiveElement, IntoElement, KeyBinding, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, actions, div, px, text,
};

use super::announced::modal;
use super::button::{Button, ButtonKind};
use super::focus::CONTROL;
use super::tokens::{BODY, SUBTITLE, StyledText, Theme, radius, size, space};
use crate::app::{FocusNext, FocusPrevious};
use crate::i18n::t;

actions!(dialog, [Accept, Cancel]);

/// The key context of a dialog.
const DIALOG: &str = "Dialog";
const WIDTH: f32 = 440.0;
/// More controls than any dialog has.
const CONTROLS: usize = 100;

/// Enter accepts, unless it presses the button that has the focus.
pub fn keys() -> Vec<KeyBinding> {
    let outside = format!("{DIALOG} && !{CONTROL}");
    vec![
        KeyBinding::new("escape", Cancel, Some(DIALOG)),
        KeyBinding::new("enter", Accept, Some(&outside)),
    ]
}

type Handler = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Dialog {
    focus: FocusHandle,
    title: SharedString,
    text: SharedString,
    accept: SharedString,
    on_accept: Handler,
    on_cancel: Handler,
}

impl Dialog {
    /// `focus` is that of the dialog, which whoever opens it gives to the window. `accept` is what the main button
    /// says, and the other one cancels.
    pub fn new(
        focus: FocusHandle,
        title: SharedString,
        text: SharedString,
        accept: SharedString,
        on_accept: impl Fn(&mut Window, &mut App) + 'static,
        on_cancel: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            focus,
            title,
            text,
            accept,
            on_accept: std::rc::Rc::new(on_accept),
            on_cancel: std::rc::Rc::new(on_cancel),
        }
    }
}

/// Moves the focus to the next control of the dialog, or to the previous one, and never out of it.
fn move_focus(focus: &FocusHandle, forward: bool, window: &mut Window, cx: &mut App) {
    for _ in 0..CONTROLS {
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        if focus.contains_focused(window, cx) && !focus.is_focused(window) {
            return;
        }
    }
    window.focus(focus, cx);
}

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let colours = theme.colours;
        let Self {
            focus,
            title,
            text,
            accept,
            on_accept,
            on_cancel,
        } = self;
        let (next, previous) = (focus.clone(), focus.clone());
        let press = |handler: &Handler| {
            let handler = handler.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| handler(window, cx)
        };
        let buttons = [
            Button::new("dialog-cancel", t(cx, "dialog-cancel"))
                .shortcut(t(cx, "shortcut-cancel"))
                .on_click(press(&on_cancel)),
            Button::new("dialog-accept", accept)
                .kind(ButtonKind::Primary)
                .shortcut(t(cx, "shortcut-accept"))
                .on_click(press(&on_accept)),
        ];
        let is_narrow = window.viewport_size().width < px(WIDTH + 2.0 * space::S16);
        let dialog = div()
            .id("dialog")
            .debug_selector(|| "dialog".to_owned())
            .role(Role::Dialog)
            .accessibility_id("dialog")
            .aria_label(title.clone())
            .aria_description(text.clone())
            .track_focus(&focus)
            .key_context(DIALOG)
            .on_action(move |_: &Accept, window, cx| on_accept(window, cx))
            .on_action(move |_: &Cancel, window, cx| on_cancel(window, cx))
            .on_action(move |_: &FocusNext, window, cx| move_focus(&next, true, window, cx))
            .on_action(move |_: &FocusPrevious, window, cx| {
                move_focus(&previous, false, window, cx);
            })
            .flex()
            .flex_col()
            .map(|dialog| {
                if is_narrow {
                    dialog.w_full()
                } else {
                    dialog.w(px(WIDTH))
                }
            })
            .bg(colours.raised)
            .border_1()
            .border_color(colours.line)
            .rounded(px(radius::PANEL))
            .shadow(theme.shadow())
            .text(BODY)
            .text_color(colours.text)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::S16))
                    .pt(px(space::S24))
                    .px(px(space::S24))
                    .pb(px(space::S16))
                    .child(
                        div()
                            .id("dialog-title")
                            .role(Role::Heading)
                            .aria_level(1)
                            .aria_label(title.clone())
                            .text(SUBTITLE)
                            .child(title),
                    )
                    .child(div().child(text!(text))),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(space::S8))
                    .pt(px(space::S8))
                    .px(px(space::S24))
                    .pb(px(space::S24))
                    .children(buttons),
            );
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .bg(colours.scrim)
            // The buttons of the window go on working.
            .child(div().flex_none().h(px(size::TITLE_BAR)))
            .child(
                div()
                    .occlude()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .p(px(space::S16))
                    // In the middle of the window, and not of what is left of it.
                    .pb(px(space::S16 + size::TITLE_BAR))
                    .child(modal(dialog)),
            )
    }
}
