//! A button of a title bar that opens a menu under it. Design: `*-more`.

use gpui::prelude::FluentBuilder;
use gpui::{
    Anchor, App, AppContext, ClickEvent, Context, Div, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyBinding, KeyDownEvent, ParentElement, Render, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Subscription, Window, actions, anchored, deferred, div,
    point, px,
};

use super::button::IconButton;
use super::focus::{CONTROL, focus_ring};
use super::icon::{Icon, icon};
use super::reach::reachable;
use super::scroll::scrolled;
use super::tokens::{BODY, CAPTION, StyledText, Theme, radius, size, space};
use crate::app::{FocusNext, FocusPrevious};
use crate::i18n::t;

actions!(menu, [Close]);

/// The key context of an open menu.
pub const MENU: &str = "Menu";
const WIDTH: f32 = 240.0;
const ITEM_HEIGHT: f32 = 36.0;
const ITEM_ICON: f32 = 18.0;
/// From the top of the button to that of the menu, which touches the title bar.
const TOP: f32 = size::ICON_BUTTON + (size::TITLE_BAR - size::ICON_BUTTON) / 2.0;
/// Least distance from a menu to the edges of its window.
const MARGIN: f32 = space::S8;

pub fn keys() -> Vec<KeyBinding> {
    vec![KeyBinding::new("escape", Close, Some(MENU))]
}

/// Something that a menu does.
#[derive(Clone, Copy)]
pub struct Item {
    /// Also the identifier that UI Automation reports.
    pub id: &'static str,
    pub icon: Icon,
    /// The keys of its text and of the name of its shortcut.
    pub label: &'static str,
    pub shortcut: Option<&'static str>,
    pub act: fn(&mut Window, &mut App),
}

#[derive(Clone, Copy)]
pub enum Entry {
    Item(Item),
    Separator,
}

/// The button and its menu.
pub struct MenuButton {
    id: &'static str,
    icon: Icon,
    label: &'static str,
    /// Each item, with its focus.
    entries: Vec<(Entry, FocusHandle)>,
    /// The items that are of no use now.
    left_out: Vec<&'static str>,
    /// What some items have now, by their identifiers.
    values: Vec<(&'static str, SharedString)>,
    /// That of the menu.
    focus: FocusHandle,
    /// That of the view, which has it again after an item is chosen with the pointer.
    view: FocusHandle,
    /// While it is open, what has the focus when it closes.
    back: Option<FocusHandle>,
    _events: [Subscription; 2],
}

impl MenuButton {
    /// `label` is the key of its text, and `view` the focus of the view where it is.
    pub fn new(
        id: &'static str,
        icon: Icon,
        label: &'static str,
        entries: &[Entry],
        view: &FocusHandle,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let focus = cx.focus_handle();
            Self {
                id,
                icon,
                label,
                entries: entries
                    .iter()
                    .map(|entry| (*entry, cx.focus_handle()))
                    .collect(),
                left_out: Vec::new(),
                values: Vec::new(),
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

    /// Leaves these items out, by their identifiers, instead of those that were out before. Whoever draws the button
    /// says it each time, so nobody is told.
    pub fn leave_out(&mut self, items: Vec<&'static str>) {
        self.left_out = items;
    }

    /// Says what these items have now, which is seen at their end. Whoever draws the button says it each time.
    pub fn set_values(&mut self, values: Vec<(&'static str, SharedString)>) {
        self.values = values;
    }

    /// Another part of the view has the focus after an item is chosen with the pointer. Whoever draws the button says it each
    /// time.
    pub fn set_view(&mut self, view: FocusHandle) {
        self.view = view;
    }

    /// The entries that are of use now, without lines that separate nothing.
    fn useful(&self) -> Vec<&(Entry, FocusHandle)> {
        let mut useful: Vec<&(Entry, FocusHandle)> = Vec::new();
        for entry in &self.entries {
            let is_needed = match entry.0 {
                Entry::Item(item) => !self.left_out.contains(&item.id),
                Entry::Separator => {
                    matches!(useful.last(), Some((Entry::Item(_), _)))
                }
            };
            if is_needed {
                useful.push(entry);
            }
        }
        if matches!(useful.last(), Some((Entry::Separator, _))) {
            useful.pop();
        }
        useful
    }

    pub fn is_open(&self) -> bool {
        self.back.is_some()
    }

    fn open(&mut self, by_keyboard: bool, window: &mut Window, cx: &mut Context<Self>) {
        let button = window.focused(cx).filter(|_| by_keyboard);
        self.back = Some(button.unwrap_or_else(|| self.view.clone()));
        window.focus(&self.focus, cx);
        if by_keyboard {
            self.move_to(|_, _| 0, window, cx);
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

    fn choose(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        // Later, when the view has the focus and this menu is not busy.
        window.defer(cx, move |window, cx| (item.act)(window, cx));
    }

    /// Takes the focus to the item that `to` says, from the place of the one that has it and how many there are.
    fn move_to(
        &self,
        to: impl FnOnce(Option<usize>, usize) -> usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items: Vec<_> = self
            .useful()
            .into_iter()
            .filter(|(entry, _)| matches!(entry, Entry::Item(_)))
            .map(|(_, focus)| focus)
            .collect();
        let at = items.iter().position(|focus| focus.is_focused(window));
        if let Some(focus) = items.get(to(at, items.len())) {
            window.focus(focus, cx);
        }
        cx.notify();
    }

    fn press_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let Some(to) = step(event.keystroke.key.as_str()) else {
            return;
        };
        cx.stop_propagation();
        self.move_to(to, window, cx);
    }

    fn menu(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let line = Theme::of(cx).colours.line;
        let entries: Vec<_> = self
            .useful()
            .into_iter()
            .map(|(entry, focus)| match entry {
                Entry::Item(item) => self.item(*item, focus, window, cx).into_any_element(),
                Entry::Separator => div()
                    .flex_none()
                    .h(px(1.0))
                    .mx(px(space::S8))
                    .my(px(space::S4))
                    .bg(line)
                    .into_any_element(),
            })
            .collect();
        let room = window.viewport_size().height - px(size::TITLE_BAR + MARGIN);
        let lines = scrolled("menu-lines", None, false, window, cx, |area| {
            area.flex().flex_col().children(entries)
        });
        sheet(t(cx, self.label), WIDTH, window, cx)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Close, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &FocusPrevious, window, cx| this.close(window, cx)))
            .on_key_down(cx.listener(Self::press_key))
            .max_h(room.max(px(0.0)))
            .child(lines)
    }

    fn item(
        &self,
        item: Item,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (label, shortcut) = (t(cx, item.label), item.shortcut.map(|keys| t(cx, keys)));
        let mut values = self.values.iter();
        let value = values.find(|(id, _)| *id == item.id);
        line_of(item.id, item.icon, label, shortcut, focus, window, cx)
            .when_some(value, |line, (_, value)| {
                line.aria_value(value.clone())
                    .child(at_the_end(value.clone(), cx))
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.choose(item, window, cx);
            }))
    }
}

/// To which item a key goes, from the place of the one that has the focus and how many there are.
type Step = fn(Option<usize>, usize) -> usize;

pub fn step(key: &str) -> Option<Step> {
    Some(match key {
        "down" => |at, count| at.map_or(0, |at| (at + 1) % count),
        "up" => |at, count| at.map_or(count - 1, |at| (at + count - 1) % count),
        "home" => |_, _| 0,
        "end" => |_, count| count - 1,
        _ => return None,
    })
}

/// What is written at the end of a line.
fn at_the_end(text: SharedString, cx: &App) -> Div {
    div()
        .debug_selector(|| "menu-end".to_owned())
        .flex_none()
        .ml_auto()
        .pl(px(space::S16))
        .text(CAPTION)
        .text_color(Theme::of(cx).colours.text_2)
        .child(text)
}

/// Shows a menu with that corner, or the middle of that side, where its parent is. If it does not fit there, it moves as
/// little as it can so that all of it is in the window, with a margin.
pub fn in_window(anchor: Anchor, menu: impl IntoElement) -> impl IntoElement {
    // GPUI only looks at whether it is out of the window, so the margin goes with the menu. Its corner stays in its place.
    let margin = px(MARGIN);
    let across = match anchor {
        Anchor::TopRight | Anchor::BottomRight => margin,
        Anchor::TopCenter | Anchor::BottomCenter => px(0.0),
        _ => -margin,
    };
    let down = match anchor {
        Anchor::BottomLeft | Anchor::BottomCenter | Anchor::BottomRight => margin,
        _ => -margin,
    };
    let menu = anchored()
        .anchor(anchor)
        .offset(point(across, down))
        .snap_to_window()
        .child(div().flex().p(margin).child(menu));
    deferred(menu).with_priority(1)
}

/// An empty menu, which is never wider than the window. Whoever shows it says where, and listens to `Close`.
pub fn sheet(label: SharedString, width: f32, window: &Window, cx: &App) -> Stateful<Div> {
    let theme = Theme::of(cx);
    let colours = theme.colours;
    div()
        .id("menu")
        .debug_selector(|| "menu".to_owned())
        .role(Role::Menu)
        .accessibility_id("menu")
        .aria_label(label)
        // The keys of the menu are not shortcuts of the view.
        .key_context(format!("{MENU} {CONTROL}").as_str())
        .occlude()
        .flex()
        .flex_col()
        .min_w(px(width))
        .max_w((window.viewport_size().width - px(2.0 * MARGIN)).max(px(width)))
        .p(px(space::S4))
        .bg(colours.raised)
        .border_1()
        .border_color(colours.line)
        .rounded(px(radius::PANEL))
        .shadow(theme.shadow())
        .text(BODY)
        .text_color(colours.text)
}

/// Something that a menu does, which has the focus of `focus`.
pub fn line_of(
    id: &'static str,
    image: Icon,
    label: SharedString,
    shortcut: Option<SharedString>,
    focus: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let colours = Theme::of(cx).colours;
    reachable(div().id(id), id, focus, window, cx)
        .debug_selector(|| id.to_owned())
        .role(Role::MenuItem)
        .accessibility_id(id)
        .aria_label(label.clone())
        .when_some(shortcut.clone(), |item, keys| item.aria_keyshortcuts(keys))
        .track_focus(focus)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(space::S12))
        .min_h(px(ITEM_HEIGHT))
        .p(px(space::S8))
        .rounded(px(radius::CONTROL))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|style| style.bg(colours.hover))
        .active(|style| style.bg(colours.pressed))
        .child(icon(image, ITEM_ICON, colours.text))
        // The whole name is always there for a screen reader.
        .child(
            div()
                .debug_selector(|| "menu-name".to_owned())
                .min_w_0()
                .truncate()
                .child(label),
        )
        .children(shortcut.map(|keys| at_the_end(keys, cx)))
        // Inside, because the items touch each other.
        .children(focus_ring(focus, 0.0, radius::CONTROL, window, cx))
}

/// What is under an open menu, all over the window. A press on it closes the menu and does nothing more.
pub fn behind(
    window: &Window,
    close: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let whole = window.viewport_size();
    let behind = div()
        .id("menu-behind")
        .occlude()
        .w(whole.width)
        .h(whole.height)
        .on_any_mouse_down(move |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            close(window, cx);
        });
    deferred(anchored().position(point(px(0.0), px(0.0))).child(behind))
}

impl Render for MenuButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_open = self.is_open();
        let press = cx.listener(|this, event: &ClickEvent, window, cx| {
            this.press(event.is_keyboard(), window, cx);
        });
        let button = IconButton::new(self.id, self.icon, t(cx, self.label))
            .active(is_open)
            .expanded(is_open)
            // It would be over the menu.
            .unseen(is_open)
            .on_click(press);
        let wrap = div().relative().flex_none().child(button);
        if !is_open {
            return wrap;
        }
        let this = cx.weak_entity();
        let close = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        };
        wrap.child(behind(window, close)).child(
            div()
                .absolute()
                .top(px(TOP))
                .right_0()
                .child(in_window(Anchor::TopRight, self.menu(window, cx))),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, relative, size};

    use super::*;
    use crate::app;
    use crate::i18n::Language;
    use crate::ui::testing::announced;

    /// A menu that opens at a part of the width of the window, with one line.
    struct Opened {
        anchor: Anchor,
        at: f32,
        label: SharedString,
        focus: FocusHandle,
    }

    impl Render for Opened {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (label, focus) = (self.label.clone(), &self.focus);
            // The same text where nothing shortens it.
            let whole = div()
                .debug_selector(|| "whole-name".to_owned())
                .absolute()
                .text(BODY)
                .whitespace_nowrap()
                .child(label.clone());
            let keys = Some("Ctrl+S".into());
            let line = line_of("line", Icon::Copy, label, keys, focus, window, cx);
            let menu = sheet("Menu".into(), 144.0, window, cx).child(line);
            div().size_full().relative().child(whole).child(
                div()
                    .absolute()
                    .top(px(200.0))
                    .left(relative(self.at))
                    .child(in_window(self.anchor, menu)),
            )
        }
    }

    #[gpui::test]
    fn a_menu_is_always_whole_in_its_window(cx: &mut TestAppContext) {
        cx.update(|cx| app::init(Language::English, cx));
        let (opened, cx) = cx.add_window_view(|_, cx| Opened {
            anchor: Anchor::TopRight,
            at: 0.0,
            label: SharedString::default(),
            focus: cx.focus_handle(),
        });
        cx.simulate_accessibility_activation();
        let long = "A name that is much longer than what fits ".repeat(4);
        for width in [160.0, 420.0, 1280.0] {
            cx.simulate_resize(size(px(width), px(480.0)));
            for label in ["Copy", "A name that is not short", long.trim()] {
                for anchor in [Anchor::TopRight, Anchor::BottomRight, Anchor::BottomCenter] {
                    for at in [0.0, 0.02, 0.3, 0.5, 0.66, 0.99, 1.0] {
                        opened.update(cx, |opened, cx| {
                            (opened.anchor, opened.at) = (anchor, at);
                            opened.label = SharedString::from(label.to_owned());
                            cx.notify();
                        });
                        cx.run_until_parked();
                        let case = format!("{label:.10} at {at} of {width}, {anchor:?}");
                        let [menu, line, keys] =
                            ["menu", "line", "menu-end"].map(|id| cx.debug_bounds(id).unwrap());
                        // GPUI moves it a whole number of pixels, from a place that may not be one.
                        let (least, most) = (px(MARGIN - 0.5), px(width - MARGIN + 0.5));
                        assert!(
                            menu.left() >= least && menu.right() <= most,
                            "{case}: {menu:?}"
                        );
                        // The keys are whole, whatever happens to the name.
                        assert!(line.left() > menu.left() && line.right() < menu.right());
                        assert!(keys.left() > line.left() && keys.right() <= line.right());
                        assert!(keys.size.width > px(space::S16 + 10.0), "{case}");
                        let [name, whole] =
                            ["menu-name", "whole-name"].map(|id| cx.debug_bounds(id).unwrap());
                        // Only the long one is shortened, and only as much as it needs.
                        let is_whole = (name.size.width - whole.size.width).abs() < px(1.0);
                        if width > 1000.0 && label != long.trim() {
                            assert!(is_whole, "{case}: {name:?} and not {whole:?}");
                        }
                        assert!(is_whole || menu.size.width > px(width - 2.0 * MARGIN - 1.0));
                        assert!(name.right() <= keys.left(), "{case}");
                        // Where there is room it does not move.
                        let fits = menu.left() > px(MARGIN + 0.5) && menu.right() < most - px(1.0);
                        let there = match anchor {
                            Anchor::BottomCenter => menu.center().x,
                            _ => menu.right(),
                        };
                        assert!(!fits || (there - px(width * at)).abs() < px(1.0), "{case}");
                        let edge = if anchor == Anchor::TopRight {
                            menu.top()
                        } else {
                            menu.bottom()
                        };
                        assert_eq!(edge, px(200.0), "{case}");
                    }
                }
            }
        }
        let name = ("MenuItem".to_owned(), long.trim().to_owned());
        assert!(announced(cx).contains(&name));
    }
}
