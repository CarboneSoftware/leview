//! A button of the bar of a player with a menu over it, where one of several things is chosen. Design:
//! `video-player-tracks-*` and `*-speed-*`.

use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, App, AppContext, ClickEvent, Context, Div, Entity, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, Role, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Subscription, Toggled, Window, div, px, relative,
};

use super::button::IconButton;
use super::focus::focus_ring;
use super::icon::{Icon, icon};
use super::menu::{Close, behind, in_window, sheet, step};
use super::scroll::scrolled;
use super::slider;
use super::tokens::{BODY, CAPTION, StyledText, Theme, radius, size, space};
use crate::app::{FocusNext, FocusPrevious};
use crate::i18n::t;

const ITEM_ICON: f32 = 18.0;
const STEP_BUTTON: f32 = 28.0;
const STEP_ICON: f32 = 16.0;
/// Room for a value of the usual length, so that nothing moves when it changes.
const VALUE: f32 = 52.0;
/// From the bottom of the button to that of the menu, which is a little above the bar.
const BOTTOM: f32 =
    size::BAR_PLAYER - (size::BAR_PLAYER - slider::HEIGHT - size::ICON_BUTTON) / 2.0 + space::S8;

pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;
/// What is in the menu now.
type Lines = dyn Fn(&App) -> Vec<Line>;

/// What is in the menu, from its top.
pub enum Line {
    /// What the ones after it are.
    Title(SharedString),
    Separator,
    /// One of several, and whether it is the one that is used.
    Choice {
        /// Also the identifier that UI Automation reports.
        id: SharedString,
        label: SharedString,
        chosen: bool,
        act: Act,
    },
    /// Something that it does.
    Item {
        id: SharedString,
        icon: Icon,
        label: SharedString,
        act: Act,
    },
    /// A value with a button that lowers it and another one that raises it. They do not close the menu.
    Steps {
        label: SharedString,
        value: SharedString,
        less: (&'static str, SharedString, Act),
        more: (&'static str, SharedString, Act),
    },
}

impl Line {
    /// How many of its parts can have the focus.
    fn stops(&self) -> usize {
        match self {
            Self::Title(_) | Self::Separator => 0,
            Self::Choice { .. } | Self::Item { .. } => 1,
            Self::Steps { .. } => 2,
        }
    }
}

/// Where the menu is, beside its button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Centred over it.
    Over,
    /// Its right side is at the end of the bar, with another button between them.
    End,
}

/// How it looks, which does not change.
#[derive(Clone, Copy)]
pub struct Look {
    /// The identifier of the button, and the key of its name.
    pub id: &'static str,
    pub icon: Icon,
    pub label: &'static str,
    pub width: f32,
    pub line: f32,
    pub place: Place,
}

/// How the button is now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Face {
    /// A value that is seen instead of the icon.
    pub text: Option<SharedString>,
    /// There is no button: something else opens the menu.
    pub absent: bool,
    pub disabled: bool,
    /// The view hides its controls for now.
    pub unseen: bool,
}

pub struct BarMenu {
    look: Look,
    face: Face,
    lines: Box<Lines>,
    /// That of each part that can have it.
    stops: Vec<FocusHandle>,
    /// That of the menu, and that of the view.
    focus: FocusHandle,
    view: FocusHandle,
    /// While it is open, what has the focus when it closes.
    back: Option<FocusHandle>,
    _events: [Subscription; 2],
}

impl BarMenu {
    /// `view` is the focus of the view where it is. `lines` says what is in the menu each time that it is drawn.
    pub fn new(
        look: Look,
        view: &FocusHandle,
        lines: impl Fn(&App) -> Vec<Line> + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let focus = cx.focus_handle();
            Self {
                look,
                face: Face::default(),
                lines: Box::new(lines),
                stops: Vec::new(),
                _events: [
                    // Something else has it now, or the menu is not on screen any more.
                    cx.on_focus_out(&focus, window, |this, _, _, cx| {
                        this.back = None;
                        cx.notify();
                    }),
                    cx.observe_window_activation(window, |this, window, cx| {
                        if !window.is_window_active() {
                            this.close(window, cx);
                        }
                    }),
                ],
                focus,
                view: view.clone(),
                back: None,
            }
        })
    }

    /// Whoever draws it says it each time, so nobody is told.
    pub fn set_face(&mut self, face: Face) {
        self.face = face;
    }

    pub fn is_open(&self) -> bool {
        self.back.is_some()
    }

    pub fn open(&mut self, by_keyboard: bool, window: &mut Window, cx: &mut Context<Self>) {
        let button = window
            .focused(cx)
            .filter(|_| by_keyboard && !self.face.absent);
        self.back = Some(button.unwrap_or_else(|| self.view.clone()));
        window.focus(&self.focus, cx);
        if by_keyboard {
            let lines = (self.lines)(cx);
            self.follow(&lines, cx);
            // From the one that is used, or from the first one.
            let is_chosen = |line: &&Line| matches!(line, Line::Choice { chosen: true, .. });
            let before = lines.iter().take_while(|line| !is_chosen(line));
            let at: usize = before.map(Line::stops).sum();
            if let Some(focus) = self.stops.get(at).or(self.stops.first()) {
                window.focus(focus, cx);
            }
        }
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
            cx.notify();
        }
    }

    fn press(&mut self, by_keyboard: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            self.close(window, cx);
        } else {
            self.open(by_keyboard, window, cx);
        }
    }

    /// Has as many focus handles as these lines need.
    fn follow(&mut self, lines: &[Line], cx: &mut Context<Self>) {
        let count = lines.iter().map(Line::stops).sum();
        self.stops.resize_with(count, || cx.focus_handle());
    }

    fn press_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(to) = step(event.keystroke.key.as_str())
            .filter(|_| !event.keystroke.modifiers.modified() && !self.stops.is_empty())
        else {
            return;
        };
        cx.stop_propagation();
        let at = self.stops.iter().position(|stop| stop.is_focused(window));
        if let Some(stop) = self.stops.get(to(at, self.stops.len())) {
            window.focus(stop, cx);
        }
        cx.notify();
    }

    /// What can be pressed. `closes` is whether the menu goes away then.
    fn stop(
        &self,
        id: SharedString,
        focus: &FocusHandle,
        act: Act,
        closes: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colours = Theme::of(cx).colours;
        let name = id.clone();
        div()
            .id(id.clone())
            .debug_selector(move || name.to_string())
            .accessibility_id(id)
            .track_focus(focus)
            .relative()
            .flex()
            .items_center()
            .rounded(px(radius::CONTROL))
            .cursor_pointer()
            .hover(|style| style.bg(colours.hover))
            .active(|style| style.bg(colours.pressed))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if closes {
                    this.close(window, cx);
                } else if !event.is_keyboard() {
                    window.focus(&this.focus, cx);
                }
                // Later, when the view has the focus and this menu is not busy.
                let act = act.clone();
                window.defer(cx, move |window, cx| act(window, cx));
            }))
            // Inside, because they touch each other.
            .children(focus_ring(focus, 0.0, radius::CONTROL, window, cx))
    }

    fn row(
        &self,
        row: Stateful<Div>,
        image: Option<Icon>,
        label: SharedString,
        cx: &App,
    ) -> Stateful<Div> {
        let colour = Theme::of(cx).colours.text;
        let padding = (self.look.line - BODY.line) / 2.0;
        row.aria_label(label.clone())
            .gap(px(space::S12))
            .min_h(px(self.look.line))
            .px(px(space::S8))
            .py(px(padding.max(0.0)))
            .child(
                div()
                    .flex_none()
                    .size(px(ITEM_ICON))
                    .children(image.map(|name| icon(name, ITEM_ICON, colour))),
            )
            .child(div().min_w_0().truncate().child(label))
    }

    fn step_button(
        &self,
        (id, label, act): (&'static str, SharedString, Act),
        image: Icon,
        focus: &FocusHandle,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colour = Theme::of(cx).colours.text;
        self.stop(id.into(), focus, act, false, window, cx)
            .role(Role::Button)
            .aria_label(label.clone())
            .tooltip(super::tooltip::Tooltip::builder(label, None))
            .flex_none()
            .justify_center()
            .size(px(STEP_BUTTON))
            .child(icon(image, STEP_ICON, colour))
    }

    fn line(
        &self,
        line: Line,
        stops: &[FocusHandle],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colours = Theme::of(cx).colours;
        match (line, stops) {
            (Line::Title(text), _) => div()
                .px(px(space::S8))
                .pt(px(space::S8))
                .pb(px(space::S4))
                .text(CAPTION)
                .text_color(colours.text_2)
                .child(text)
                .into_any_element(),
            (Line::Separator, _) => div()
                .flex_none()
                .h(px(1.0))
                .mx(px(space::S8))
                .my(px(space::S4))
                .bg(colours.line)
                .into_any_element(),
            (
                Line::Choice {
                    id,
                    label,
                    chosen,
                    act,
                },
                [focus, ..],
            ) => {
                let row = self
                    .stop(id, focus, act, true, window, cx)
                    .role(Role::MenuItemRadio)
                    .aria_toggled(Toggled::from(chosen));
                let image = chosen.then_some(Icon::Check);
                self.row(row, image, label, cx).into_any_element()
            }
            (
                Line::Item {
                    id,
                    icon,
                    label,
                    act,
                },
                [focus, ..],
            ) => {
                let row = self
                    .stop(id, focus, act, true, window, cx)
                    .role(Role::MenuItem);
                self.row(row, Some(icon), label, cx).into_any_element()
            }
            (
                Line::Steps {
                    label,
                    value,
                    less,
                    more,
                },
                [first, second, ..],
            ) => {
                let value = div()
                    .id("menu-value")
                    .debug_selector(|| "menu-value".to_owned())
                    .role(Role::Status)
                    .accessibility_id("menu-value")
                    .aria_label(format!("{label}: {value}"))
                    .min_w(px(VALUE))
                    .text_center()
                    .tabular()
                    .child(value);
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::S8))
                    .px(px(space::S8))
                    .py(px(space::S4))
                    .child(label)
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(space::S4))
                            .child(self.step_button(less, Icon::Minus, first, window, cx))
                            .child(value)
                            .child(self.step_button(more, Icon::Plus, second, window, cx)),
                    )
                    .into_any_element()
            }
            _ => div().into_any_element(),
        }
    }

    fn menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let lines = (self.lines)(cx);
        self.follow(&lines, cx);
        let mut at = 0;
        let lines: Vec<_> = lines
            .into_iter()
            .map(|line| {
                let stops = &self.stops[at..at + line.stops()];
                at += stops.len();
                self.line(line, stops, window, cx)
            })
            .collect();
        let room = window.viewport_size().height - px(BOTTOM + size::TITLE_BAR + space::S16);
        let lines = scrolled("menu-lines", None, false, window, cx, |area| {
            area.flex().flex_col().children(lines)
        });
        sheet(t(cx, self.look.label), self.look.width, window, cx)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Close, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &FocusPrevious, window, cx| this.close(window, cx)))
            .on_key_down(cx.listener(Self::press_key))
            .flex_none()
            .w(px(self.look.width))
            .max_h(room.max(px(0.0)))
            .child(lines)
    }
}

impl Render for BarMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_open = self.is_open();
        let Look {
            id, icon, label, ..
        } = self.look;
        let label = t(cx, label);
        let button = (!self.face.absent).then(|| {
            let button = match self.face.text.clone() {
                Some(text) => IconButton::text(id, text.clone(), format!("{label}: {text}").into()),
                None => IconButton::new(id, icon, label),
            };
            button
                .active(is_open)
                .expanded(is_open)
                .disabled(self.face.disabled)
                // Its name would be over the menu.
                .unseen(is_open || self.face.unseen)
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    this.press(event.is_keyboard(), window, cx);
                }))
        });
        let wrap = div()
            .relative()
            .flex_none()
            // The menu is in the same place without the button.
            .h(px(size::ICON_BUTTON))
            .children(button);
        if !is_open {
            return wrap;
        }
        let this = cx.weak_entity();
        let close = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        };
        let place = div().absolute().bottom(px(BOTTOM));
        let (place, anchor) = match self.look.place {
            Place::Over => (place.left(relative(0.5)), Anchor::BottomCenter),
            Place::End => {
                let place = place.right(px(-(size::ICON_BUTTON + space::S4)));
                (place, Anchor::BottomRight)
            }
        };
        let menu = in_window(anchor, self.menu(window, cx));
        wrap.child(behind(window, close)).child(place.child(menu))
    }
}
