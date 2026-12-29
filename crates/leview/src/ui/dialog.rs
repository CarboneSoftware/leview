//! A question over a whole window, which has to be answered before anything else. Design: `message-*`.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyBinding,
    ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
    actions, div, px, text,
};

use super::announced::modal;
use super::button::{Button, ButtonKind};
use super::focus::CONTROL;
use super::icon::Icon;
use super::scroll::{READING, scrolled};
use super::tokens::{BODY, SUBTITLE, StyledText, Theme, radius, size, space};
use crate::app::{FocusNext, FocusPrevious};
use crate::i18n::t;

actions!(dialog, [Accept, Cancel]);

/// The key context of a dialog.
const DIALOG: &str = "Dialog";
const WIDTH: f32 = 440.0;
/// That of one with more than a text.
const WIDE: f32 = 480.0;
/// The least of the content that is seen when what goes below it needs the room: a control with its name and its ring.
const LEAST: f32 = 2.0 * space::S48;
/// How much sooner than the rest something shrinks when there is not enough room.
const SOONER: f32 = 10_000.0;
/// More controls than any dialog has.
const CONTROLS: usize = 100;

/// Enter accepts, unless it presses the button that has the focus or the user is reading what is about to be lost.
pub fn keys() -> Vec<KeyBinding> {
    let outside = format!("{DIALOG} && !{CONTROL}");
    let reading = format!("{DIALOG} > {READING}");
    vec![
        KeyBinding::new("escape", Cancel, Some(DIALOG)),
        KeyBinding::new("enter", Accept, Some(&outside)),
        KeyBinding::new("enter", Accept, Some(&reading)),
    ]
}

type Handler = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Dialog {
    focus: FocusHandle,
    title: SharedString,
    text: SharedString,
    /// Something less important, after the text.
    more: Option<SharedString>,
    width: Option<f32>,
    /// A button at the other end.
    aside: Option<Button>,
    accept: SharedString,
    /// Without it, there is nothing to accept.
    has_accept: bool,
    /// The main button does nothing for now.
    is_waiting: bool,
    accept_kind: ButtonKind,
    accept_icon: Option<Icon>,
    /// The button before the main one, with what it does if it is not to cancel.
    other: Option<(SharedString, Option<Handler>)>,
    content: Option<AnyElement>,
    /// Whether the content has controls.
    is_form: bool,
    /// What has to be known before accepting, and what it is called.
    notes: Option<(SharedString, Vec<AnyElement>)>,
    /// What goes just over the buttons.
    foot: Option<AnyElement>,
    /// What is at the left of all the rest, with the width that the rest has then and the least height of both.
    beside: Option<(AnyElement, [f32; 2])>,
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
            more: None,
            width: None,
            aside: None,
            accept,
            has_accept: true,
            is_waiting: false,
            accept_kind: ButtonKind::Primary,
            accept_icon: None,
            other: Some((t(cx, "dialog-cancel"), None)),
            content: None,
            is_form: false,
            notes: None,
            foot: None,
            beside: None,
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

    /// Only the button that cancels, while the user can only wait. Enter does nothing.
    pub fn only_cancel(mut self) -> Self {
        self.has_accept = false;
        self
    }

    /// No buttons at all, when nobody can stop what comes. The keyboard does nothing either.
    pub fn no_buttons(mut self) -> Self {
        (self.has_accept, self.other) = (false, None);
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

    /// Something less important, after the text.
    pub fn more(mut self, text: SharedString) -> Self {
        self.more = Some(text);
        self
    }

    /// In design pixels, if there is room.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// A button apart from the others.
    pub fn aside(mut self, button: Button) -> Self {
        self.aside = Some(button);
        self
    }

    /// Whether the main button does nothing for now.
    pub fn waiting(mut self, is_waiting: bool) -> Self {
        self.is_waiting = is_waiting;
        self
    }

    /// What goes below the text, in a wider dialog. It is only to be read.
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }

    /// The same, with controls.
    pub fn form(self, content: impl IntoElement) -> Self {
        Self {
            is_form: true,
            ..self.content(content)
        }
    }

    /// What has to be known before accepting. It stays in sight when the content has to scroll. `label` is what a screen
    /// reader calls it.
    pub fn notes(mut self, label: SharedString, notes: Vec<AnyElement>) -> Self {
        self.notes = (!notes.is_empty()).then_some((label, notes));
        self
    }

    /// Something to look at, at the left of all the rest or, without room for both, over it.
    pub fn beside(mut self, picture: impl IntoElement, width: f32, height: f32) -> Self {
        self.beside = Some((picture.into_any_element(), [width, height]));
        self
    }

    /// What goes just over the buttons, always in sight.
    pub fn foot(mut self, foot: impl IntoElement) -> Self {
        self.foot = Some(foot.into_any_element());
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
            more,
            width,
            aside,
            accept,
            has_accept,
            is_waiting,
            accept_kind,
            accept_icon,
            other,
            content,
            is_form,
            notes,
            foot,
            beside,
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
            .disabled(is_waiting)
            .shortcut(t(cx, "shortcut-accept"))
            .on_click(press(&on_accept));
        let accept = match accept_icon {
            Some(icon) => accept.icon(icon),
            None => accept,
        };
        let width = width.unwrap_or(if content.is_some() { WIDE } else { WIDTH });
        let has_notes = notes.is_some();
        // Whoever only goes to read what is about to be lost does not lose it.
        let accepts = accept_kind != ButtonKind::Danger;
        // Another dialog in the same place begins at its top.
        let body = ElementId::Name(format!("dialog-body-{title}").into());
        let name = (!is_form).then(|| title.clone());
        let body = scrolled(body, name, accepts, window, cx, |body| {
            body.debug_selector(|| "dialog-body".to_owned())
                .flex_shrink(SOONER)
                .when(has_notes, |body| body.min_h(px(LEAST)))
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
                        .child(title.clone()),
                )
                .when(!text.is_empty(), |body| {
                    body.child(div().flex_none().child(text!(text.clone())))
                })
                .children(more.map(|more| {
                    let more = div().flex_none().child(text!(more));
                    more.text_color(colours.text_2)
                }))
                .children(content)
        });
        // Its distance to the content is the one between the parts of the content.
        let notes = notes.map(|(label, notes)| {
            scrolled("dialog-notes", Some(label), accepts, window, cx, |area| {
                area.debug_selector(|| "dialog-notes".to_owned())
                    .flex()
                    .flex_col()
                    .gap(px(space::S16))
                    .px(px(space::S24))
                    .pb(px(space::S16))
                    .children(notes)
            })
        });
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
            .on_action(move |_: &Accept, window, cx| {
                if has_accept && !is_waiting {
                    on_accept(window, cx);
                }
            })
            .on_action(move |_: &Cancel, window, cx| on_cancel(window, cx))
            .on_action(move |_: &FocusNext, window, cx| move_focus(&next, true, window, cx))
            .on_action(move |_: &FocusPrevious, window, cx| {
                move_focus(&previous, false, window, cx);
            })
            .flex()
            .map(|dialog| {
                if is_narrow {
                    dialog.w_full()
                } else {
                    dialog.w(px(width))
                }
            })
            .max_h_full()
            .min_h_0()
            .bg(colours.raised)
            .border_1()
            .border_color(colours.line)
            .rounded(px(radius::PANEL))
            .shadow(theme.shadow())
            .text(BODY)
            .text_color(colours.text);
        let foot = foot.map(|foot| {
            let area = div().flex_none().px(px(space::S24)).pb(px(space::S16));
            area.child(foot)
        });
        let buttons = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .justify_end()
            .gap(px(space::S8))
            .pt(px(space::S8))
            .px(px(space::S24))
            .pb(px(space::S24))
            .children(aside.map(|aside| div().mr_auto().child(aside)))
            .children(other)
            .children(has_accept.then_some(accept));
        let dialog = match beside {
            None => dialog
                .flex_col()
                .child(body)
                .children(notes)
                .children(foot)
                .child(buttons),
            Some((picture, [least_width, least_height])) => {
                let window = window.viewport_size();
                // Without room for a picture as wide as the rest, it goes over it.
                let is_low = window.width < px(2.0 * (least_width + space::S16));
                let most = window.height - px(size::TITLE_BAR + 2.0 * space::S16);
                let picture = div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .bg(colours.stage)
                    .p(px(space::S24))
                    .child(picture);
                let rest = div()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .child(body)
                    .children(notes)
                    // The buttons are at the bottom also when there is little to say.
                    .child(div().flex_1())
                    .children(foot)
                    .child(buttons);
                // Inside the edge of the dialog.
                let corner = px(radius::PANEL - 1.0);
                if is_low {
                    let picture = picture.flex_none().rounded_t(corner);
                    dialog.flex_col().child(picture).child(rest)
                } else {
                    let rest = rest
                        .flex_none()
                        .w(px(least_width))
                        .min_h(px(least_height).min(most))
                        .max_h(most);
                    let picture = picture.flex_1().min_w_0().rounded_l(corner);
                    dialog.child(picture).child(rest)
                }
            }
        };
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
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .p(px(space::S16))
                    .child(modal(dialog))
                    // In the middle of the window, and not of what is left of it, unless it needs the room.
                    .child(div().h(px(size::TITLE_BAR)).flex_shrink(SOONER)),
            )
    }
}
