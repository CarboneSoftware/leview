//! Buttons with a border and a text, and those of a bar, which have only an icon or a word.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AccessibleAction, App, ClickEvent, Font, FontWeight, Hsla, InteractiveElement, IntoElement,
    KeyboardClickEvent, ParentElement, Pixels, RenderOnce, Rgba, Role, SharedString,
    StatefulInteractiveElement, Styled, TextRun, Toggled, Window, div, font, px,
};

use super::announced::disabled;
use super::focus::{CONTROL, TabOrder, focus_handle, focus_ring};
use super::icon::{Icon, icon};
use super::reach::reachable;
use super::tokens::{BODY, STRONG, StyledText, Theme, radius, size, space};
use super::tooltip::Tooltip;

/// Thickness of the border of a button, in design pixels.
const BORDER: f32 = 1.0;
/// Distance from the outer edge of a control to the outer edge of its focus ring.
const RING: f32 = space::S4;
/// Side of a small button with an icon, and of its icon.
const SMALL: f32 = 28.0;
const SMALL_ICON: f32 = 16.0;
/// Size of the icon that goes before a text.
const LEADING_ICON: f32 = 18.0;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What a button is for. The main one, one per view at most, carries the accent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonKind {
    #[default]
    Secondary,
    Primary,
    /// It takes something away from the user.
    Danger,
}

/// A button with a text.
#[derive(IntoElement)]
pub struct Button {
    id: &'static str,
    label: SharedString,
    icon: Option<Icon>,
    shortcut: Option<SharedString>,
    kind: ButtonKind,
    large: bool,
    /// Only its icon is seen, where there is no room for its text.
    compact: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl Button {
    /// `id` is also the identifier that UI Automation reports, whatever the language.
    pub fn new(id: &'static str, label: SharedString) -> Self {
        Self {
            id,
            label,
            icon: None,
            shortcut: None,
            kind: ButtonKind::default(),
            large: false,
            compact: false,
            disabled: false,
            on_click: None,
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// What one with only this text takes, to know whether it fits.
    pub fn width_of(label: &SharedString, window: &Window) -> Pixels {
        let run = TextRun {
            len: label.len(),
            font: Font {
                weight: FontWeight(STRONG.weight),
                ..font(STRONG.family)
            },
            color: Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let system = window.text_system();
        let line = system.shape_line(label.clone(), px(STRONG.size), &[run], None);
        line.width + px(2.0 * (space::S16 + BORDER))
    }

    /// The keys that do the same, shown in the tooltip.
    pub fn shortcut(mut self, keys: SharedString) -> Self {
        self.shortcut = Some(keys);
        self
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    /// The size of the only button of an empty view.
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    /// Leaves only its icon. Its text goes to the tooltip.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

/// The colours of a button in each state.
struct Look {
    fill: Option<Rgba>,
    hover: Rgba,
    pressed: Rgba,
    border: Rgba,
    text: Rgba,
}

impl Look {
    fn of(kind: ButtonKind, disabled: bool, theme: &Theme) -> Self {
        let Theme {
            colours, accent, ..
        } = theme;
        match kind {
            _ if disabled => Self {
                fill: None,
                hover: colours.hover,
                pressed: colours.pressed,
                border: colours.line,
                text: colours.text_off,
            },
            ButtonKind::Secondary => Self {
                fill: Some(colours.raised),
                hover: colours.hover,
                pressed: colours.pressed,
                border: colours.line_strong,
                text: colours.text,
            },
            ButtonKind::Primary => Self {
                fill: Some(accent.fill),
                hover: accent.fill_hover,
                pressed: accent.fill_pressed,
                border: accent.ui,
                text: accent.on_fill,
            },
            ButtonKind::Danger => Self {
                fill: Some(colours.danger),
                hover: colours.danger_hover,
                pressed: colours.danger_hover,
                border: colours.danger_text,
                text: colours.on_danger,
            },
        }
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = Look::of(self.kind, self.disabled, &Theme::of(cx));
        let (height, padding) = if self.large {
            (size::PLAY, space::S24)
        } else {
            (size::BUTTON, space::S16)
        };
        let button = div()
            .id(self.id)
            .debug_selector(|| self.id.to_owned())
            .role(Role::Button)
            .accessibility_id(self.id)
            .aria_label(self.label.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(space::S8))
            .min_h(px(height))
            .px(px(padding))
            .border(px(BORDER))
            .border_color(look.border)
            .rounded(px(radius::CONTROL))
            .when_some(look.fill, |button, fill| button.bg(fill))
            .text(STRONG)
            .text_color(look.text)
            .whitespace_nowrap()
            .children(self.icon.map(|name| icon(name, LEADING_ICON, look.text)))
            .when(!self.compact, |button| button.child(self.label.clone()));
        if self.disabled {
            // Nothing else says what it is for.
            let button = button.when(self.compact, |button| {
                button.tooltip(Tooltip::builder(self.label, self.shortcut))
            });
            return disabled(button).into_any_element();
        }

        let focus = focus_handle(self.id, TabOrder::Content, window, cx);
        reachable(button, self.id, &focus, window, cx)
            .track_focus(&focus)
            .key_context(CONTROL)
            .cursor_pointer()
            .hover(|style| style.bg(look.hover))
            .active(|style| style.bg(look.pressed))
            .when(self.compact || self.shortcut.is_some(), |button| {
                button.tooltip(Tooltip::builder(self.label, self.shortcut.clone()))
            })
            .when_some(self.shortcut, |button, keys| button.aria_keyshortcuts(keys))
            .when_some(self.on_click, |button, press| {
                button.on_click(move |event, window, cx| press(event, window, cx))
            })
            .children(focus_ring(
                &focus,
                BORDER + RING,
                radius::CONTROL + RING,
                window,
                cx,
            ))
            .into_any_element()
    }
}

/// What is seen of a button of a bar.
enum Face {
    Icon(Icon),
    Text(SharedString),
    Both(Icon, SharedString),
    /// One letter that looks as what it does, and whether it is slanted.
    Letter(SharedString, bool),
}

/// A button with only an icon, or a word. Its name is in the tooltip and in the accessibility tree.
#[derive(IntoElement)]
pub struct IconButton {
    id: &'static str,
    face: Face,
    label: SharedString,
    shortcut: Option<SharedString>,
    small: bool,
    /// It goes beside a field.
    beside_field: bool,
    main: bool,
    active: bool,
    pressed: Option<bool>,
    expanded: Option<bool>,
    disabled: bool,
    /// Why it is disabled.
    reason: Option<SharedString>,
    unseen: bool,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    /// `id` is also the identifier that UI Automation reports, whatever the language.
    pub fn new(id: &'static str, icon: Icon, label: SharedString) -> Self {
        Self::with(id, Face::Icon(icon), label)
    }

    /// One with a word that is shorter than its name.
    pub fn text(id: &'static str, text: SharedString, label: SharedString) -> Self {
        Self::with(id, Face::Text(text), label)
    }

    /// One whose name is also seen.
    pub fn named(id: &'static str, icon: Icon, label: SharedString) -> Self {
        Self::with(id, Face::Both(icon, label.clone()), label)
    }

    /// One with a bold or slanted letter, for a text that is so. It goes beside a field.
    pub fn letter(
        id: &'static str,
        letter: SharedString,
        is_slanted: bool,
        label: SharedString,
    ) -> Self {
        Self::with(id, Face::Letter(letter, is_slanted), label).beside_field()
    }

    fn with(id: &'static str, face: Face, label: SharedString) -> Self {
        Self {
            id,
            face,
            label,
            shortcut: None,
            small: false,
            beside_field: false,
            main: false,
            active: false,
            pressed: None,
            expanded: None,
            disabled: false,
            reason: None,
            unseen: false,
            on_click: None,
        }
    }

    /// The keys that do the same, shown in the tooltip.
    pub fn shortcut(mut self, keys: SharedString) -> Self {
        self.shortcut = Some(keys);
        self
    }

    /// The size of the button that closes a notice.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// The size of the fields, for one that is beside them.
    pub fn beside_field(mut self) -> Self {
        self.beside_field = true;
        self
    }

    /// The one of a player that plays: round, larger and with the accent.
    pub fn main(mut self) -> Self {
        self.main = true;
        self
    }

    /// Whether its view hides it for now. GPUI paints the tooltips apart, so this one would stay.
    pub fn unseen(mut self, unseen: bool) -> Self {
        self.unseen = unseen;
        self
    }

    /// Marks that what the button does or opens is what is on screen.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// One that opens a menu, and whether it is open.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    /// One that stays pressed until it is pressed again. Then it is also active.
    pub fn toggled(mut self, pressed: bool) -> Self {
        self.pressed = Some(pressed);
        self.active(pressed)
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Disables it and says why, in the place of its name and its keys.
    pub fn impossible(mut self, reason: SharedString) -> Self {
        self.reason = Some(reason);
        self.disabled(true)
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let Theme {
            colours, accent, ..
        } = theme;
        let look = if self.main {
            Look::of(ButtonKind::Primary, self.disabled, &theme)
        } else {
            Look {
                fill: None,
                hover: colours.hover,
                pressed: colours.pressed,
                border: Rgba::default(),
                text: if self.disabled {
                    colours.text_off
                } else {
                    colours.text
                },
            }
        };
        let (side, image) = match (self.main, self.small) {
            (true, _) => (size::PLAY, size::ICON),
            (false, true) => (SMALL, SMALL_ICON),
            (false, false) if self.beside_field => (size::BUTTON, size::ICON),
            (false, false) => (size::ICON_BUTTON, size::ICON),
        };
        let (corner, border) = if self.main {
            (radius::FULL, BORDER)
        } else {
            (radius::CONTROL, 0.0)
        };
        let leading = match &self.face {
            Face::Both(name, _) => Some(*name),
            Face::Icon(_) | Face::Text(_) | Face::Letter(..) => None,
        };
        let (tip, keys) = match self.reason.clone() {
            Some(reason) => (reason, None),
            None => (self.label.clone(), self.shortcut.clone()),
        };
        let button = div()
            .id(self.id)
            .debug_selector(|| self.id.to_owned())
            .role(Role::Button)
            .accessibility_id(self.id)
            .aria_label(self.label)
            .when_some(self.reason, |button, reason| {
                button.aria_description(reason)
            })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .map(|button| match self.face {
                Face::Icon(name) => button.size(px(side)).child(icon(name, image, look.text)),
                Face::Letter(letter, is_slanted) => button
                    .size(px(side))
                    .text(if is_slanted { BODY } else { STRONG })
                    .when(is_slanted, Styled::italic)
                    .text_color(look.text)
                    .child(letter),
                Face::Text(text) | Face::Both(_, text) => button
                    .h(px(side))
                    .px(px(space::S8))
                    .gap(px(space::S8))
                    .text(BODY)
                    .text_color(look.text)
                    .whitespace_nowrap()
                    .children(leading.map(|name| icon(name, image, look.text)))
                    .child(text),
            })
            .rounded(px(corner))
            .border(px(border))
            .border_color(look.border)
            .when_some(look.fill, |button, fill| button.bg(fill))
            .when(!self.unseen, |button| {
                button.tooltip(Tooltip::builder(tip, keys))
            })
            .when_some(self.shortcut, |button, keys| button.aria_keyshortcuts(keys))
            .when_some(self.pressed, |button, pressed| {
                button.aria_toggled(Toggled::from(pressed))
            })
            .when(self.active, |button| {
                button.bg(colours.hover).child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(space::S2))
                        .rounded_b(px(radius::CONTROL))
                        .bg(accent.ui),
                )
            });
        if self.disabled {
            return disabled(button).into_any_element();
        }

        let focus = focus_handle(self.id, TabOrder::Content, window, cx);
        reachable(button, self.id, &focus, window, cx)
            .track_focus(&focus)
            .key_context(CONTROL)
            .cursor_pointer()
            .hover(|style| style.bg(look.hover))
            .active(|style| style.bg(look.pressed))
            .when_some(
                self.expanded.zip(self.on_click.clone()),
                |button, (expanded, press)| {
                    let action = if expanded {
                        AccessibleAction::Collapse
                    } else {
                        AccessibleAction::Expand
                    };
                    button
                        .aria_expanded(expanded)
                        .on_a11y_action(action, move |_, window, cx| {
                            let event = ClickEvent::Keyboard(KeyboardClickEvent::default());
                            press(&event, window, cx);
                        })
                },
            )
            .when_some(self.on_click, |button, press| {
                button.on_click(move |event, window, cx| press(event, window, cx))
            })
            .children(focus_ring(&focus, border + RING, corner + RING, window, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::{
        Context, Modifiers, Render, TestAppContext, VisualTestContext, point, size as extent,
    };

    use super::*;
    use crate::app;
    use crate::i18n::Language;
    use crate::ui::testing::{assert_tooltip, press};

    /// Two buttons of each kind: one works and the other is disabled.
    #[derive(Default)]
    struct Gallery {
        clicks: Vec<&'static str>,
    }

    impl Render for Gallery {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let gallery = cx.entity();
            let listener = |id: &'static str| {
                let gallery = gallery.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    gallery.update(cx, |gallery, _| gallery.clicks.push(id));
                }
            };
            div()
                .flex()
                .items_start()
                .gap(px(space::S24))
                .p(px(space::S24))
                .child(Button::new("save", "Save".into()).on_click(listener("save")))
                .child(
                    Button::new("save-off", "Save".into())
                        .disabled(true)
                        .on_click(listener("save-off")),
                )
                .child(
                    IconButton::new("info", Icon::Info, "Information".into())
                        .shortcut("I".into())
                        .active(true)
                        .on_click(listener("info")),
                )
                .child(
                    IconButton::new("info-off", Icon::Info, "Information".into())
                        .disabled(true)
                        .on_click(listener("info-off")),
                )
        }
    }

    fn gallery(cx: &mut TestAppContext) -> (gpui::Entity<Gallery>, &mut VisualTestContext) {
        cx.update(|cx| app::init(Language::English, cx));
        cx.add_window_view(|_, _| Gallery::default())
    }

    const ALL: [&str; 4] = ["save", "save-off", "info", "info-off"];

    #[gpui::test]
    fn a_click_reaches_only_the_buttons_that_work(cx: &mut TestAppContext) {
        let (gallery, cx) = gallery(cx);
        for id in ALL {
            let centre = cx.debug_bounds(id).unwrap().center();
            cx.simulate_click(centre, Modifiers::default());
        }
        gallery.read_with(cx, |gallery, _| {
            assert_eq!(gallery.clicks, ["save", "info"])
        });
    }

    #[gpui::test]
    fn the_keyboard_reaches_only_the_buttons_that_work(cx: &mut TestAppContext) {
        let (gallery, cx) = gallery(cx);
        cx.update(|window, cx| window.focus_next(cx));
        press(cx, "enter");
        cx.update(|window, cx| window.focus_next(cx));
        press(cx, "space");
        // After the last one comes the first one again.
        cx.update(|window, cx| window.focus_next(cx));
        press(cx, "space");
        gallery.read_with(cx, |gallery, _| {
            assert_eq!(gallery.clicks, ["save", "info", "save"])
        });
    }

    #[gpui::test]
    fn sizes_are_those_of_the_design(cx: &mut TestAppContext) {
        let (_, cx) = gallery(cx);
        for id in ["save", "save-off"] {
            assert_eq!(cx.debug_bounds(id).unwrap().size.height, px(size::BUTTON));
        }
        for id in ["info", "info-off"] {
            let side = px(size::ICON_BUTTON);
            assert_eq!(cx.debug_bounds(id).unwrap().size, extent(side, side));
        }
    }

    #[gpui::test]
    fn the_name_of_an_icon_appears_when_the_pointer_rests_on_it(cx: &mut TestAppContext) {
        let (_, cx) = gallery(cx);
        let centre = cx.debug_bounds("info").unwrap().center();
        cx.simulate_mouse_move(centre, None, Modifiers::default());
        assert!(cx.debug_bounds("tooltip").is_none());
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert!(cx.debug_bounds("tooltip").is_some());
        assert_tooltip(cx, "info", "Information", "I");
    }

    #[gpui::test]
    fn the_ring_surrounds_the_button_only_with_the_keyboard(cx: &mut TestAppContext) {
        let (_, cx) = gallery(cx);
        for id in ["save", "info"] {
            // A key press is what makes the focus visible.
            press(cx, "escape");
            cx.update(|window, cx| window.focus_next(cx));
            cx.run_until_parked();
            let button = cx.debug_bounds(id).unwrap();
            let ring = cx.debug_bounds("focus-ring").unwrap();
            assert_eq!(
                ring.origin,
                button.origin - point(px(RING), px(RING)),
                "{id}"
            );
            assert_eq!(
                ring.size,
                button.size + extent(px(2.0 * RING), px(2.0 * RING)),
                "{id}"
            );
        }

        let centre = cx.debug_bounds("save").unwrap().center();
        cx.simulate_click(centre, Modifiers::default());
        assert!(cx.debug_bounds("focus-ring").is_none());
    }
}
