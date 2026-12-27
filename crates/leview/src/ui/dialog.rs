//! A question over a whole window, which has to be answered before anything else. Design: `message-*`.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, FocusHandle, InteractiveElement, IntoElement, KeyBinding, ParentElement,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window, actions, div, px,
    text,
};

use super::announced::modal;
use super::button::{Button, ButtonKind};
use super::focus::CONTROL;
use super::icon::Icon;
use super::tokens::{BODY, SUBTITLE, StyledText, Theme, radius, size, space};
use crate::app::{FocusNext, FocusPrevious};
use crate::i18n::t;

actions!(dialog, [Accept, Cancel]);

/// The key context of a dialog.
const DIALOG: &str = "Dialog";
const WIDTH: f32 = 440.0;
/// That of one with more than a text.
const WIDE: f32 = 480.0;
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
    accept_kind: ButtonKind,
    accept_icon: Option<Icon>,
    /// The button before the main one, with what it does if it is not to cancel.
    other: Option<(SharedString, Option<Handler>)>,
    content: Option<AnyElement>,
    on_accept: Handler,
    on_cancel: Handler,
}

impl Dialog {
    /// `focus` is that of the dialog, which whoever opens it gives to the window. `accept` is what the main button
    /// says. The other one says "Cancel", unless [`Self::cancel`] or [`Self::other`] change it.
    pub fn new(
        focus: FocusHandle,
        title: SharedString,
        text: SharedString,
        accept: SharedString,
        on_accept: impl Fn(&mut Window, &mut App) + 'static,
        on_cancel: impl Fn(&mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Self {
        Self {
            focus,
            title,
            text,
            accept,
            accept_kind: ButtonKind::Primary,
            accept_icon: None,
            other: Some((t(cx, "dialog-cancel"), None)),
            content: None,
            on_accept: std::rc::Rc::new(on_accept),
            on_cancel: std::rc::Rc::new(on_cancel),
        }
    }

    /// What the button that cancels says.
    pub fn cancel(mut self, label: SharedString) -> Self {
        self.other = Some((label, None));
        self
    }

    /// Another button in the place of the one that cancels, which only Escape does then.
    pub fn other(
        mut self,
        label: SharedString,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.other = Some((label, Some(std::rc::Rc::new(on_click))));
        self
    }

    /// Only the main button, when there is nothing to choose.
    pub fn only_accept(mut self) -> Self {
        self.other = None;
        self
    }

    /// The main button takes something away from the user.
    pub fn danger(mut self) -> Self {
        self.accept_kind = ButtonKind::Danger;
        self
    }

    pub fn accept_icon(mut self, icon: Icon) -> Self {
        self.accept_icon = Some(icon);
        self
    }

    /// What goes below the text, in a wider dialog.
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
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
            accept_kind,
            accept_icon,
            other,
            content,
            on_accept,
            on_cancel,
        } = self;
        let (next, previous) = (focus.clone(), focus.clone());
        let press = |handler: &Handler| {
            let handler = handler.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| handler(window, cx)
        };
        let other = other.map(|(label, handler)| match handler {
            Some(handler) => Button::new("dialog-other", label).on_click(press(&handler)),
            None => Button::new("dialog-cancel", label)
                .shortcut(t(cx, "shortcut-cancel"))
                .on_click(press(&on_cancel)),
        });
        let accept = Button::new("dialog-accept", accept)
            .kind(accept_kind)
            .shortcut(t(cx, "shortcut-accept"))
            .on_click(press(&on_accept));
        let accept = match accept_icon {
            Some(icon) => accept.icon(icon),
            None => accept,
        };
        let width = if content.is_some() { WIDE } else { WIDTH };
        let is_narrow = window.viewport_size().width < px(width + 2.0 * space::S16);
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
                    dialog.w(px(width))
                }
            })
            .max_h_full()
            .bg(colours.raised)
            .border_1()
            .border_color(colours.line)
            .rounded(px(radius::PANEL))
            .shadow(theme.shadow())
            .text(BODY)
            .text_color(colours.text)
            .child(
                div()
                    .id("dialog-body")
                    // In the smallest window it may not fit.
                    .min_h_0()
                    .overflow_y_scroll()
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
                            .flex_none()
                            .text(SUBTITLE)
                            .child(title),
                    )
                    .when(!text.is_empty(), |body| {
                        body.child(div().flex_none().child(text!(text)))
                    })
                    .children(content),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(space::S8))
                    .pt(px(space::S8))
                    .px(px(space::S24))
                    .pb(px(space::S24))
                    .children(other)
                    .child(accept),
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
