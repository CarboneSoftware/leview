//! The components by others that Leview includes. Choosing one shows its licence. Design: `settings-licences`.

use std::mem;
use std::ops::Range;

use gpui::{
    AccessibleAction, AnyElement, App, AppContext, ClickEvent, Context, Entity, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, ListAlignment, ListState, MouseButton,
    ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled, Window, div,
    list, px, relative, text,
};

use crate::i18n::t;
use crate::licences::Licences;
use crate::ui::focus::{CONTROL, focus_ring};
use crate::ui::icon::{Icon, icon};
use crate::ui::reach::reachable;
use crate::ui::tokens::{BODY, STRONG, StyledText, Theme, radius, space};

const ICON: f32 = 18.0;
const ROW: f32 = 36.0;
/// What is prepared out of view.
const OVERDRAW: f32 = 400.0;
/// How much of a row the short name of a licence takes at most.
const LICENCE: f32 = 0.45;
/// How much of the view the page keys move.
const PAGE: f32 = 0.8;

/// What there is in each place of the list.
#[derive(Clone)]
enum Row {
    Intro,
    Component(usize),
    /// A paragraph of the licence of the component before it. The last one leaves space after it.
    Text(SharedString, bool),
}

pub struct LicencesView {
    all: &'static Licences,
    rows: Vec<Row>,
    /// The components whose licence is shown, in no order.
    expanded: Vec<usize>,
    list: ListState,
    /// The component that the keyboard is on. The list is one stop of Tab, and the arrows move inside it.
    cursor: usize,
    /// One for each component: the list keeps the one with the keyboard even while it is out of view.
    focus: Vec<FocusHandle>,
    /// The one that has the keyboard, as it was last drawn.
    focused: Option<usize>,
    /// The pointer has just pressed one, which does not move from under it.
    is_pressed: bool,
}

impl LicencesView {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let all = Licences::all();
            let components = (0..all.components.len()).map(Row::Component);
            let rows: Vec<_> = [Row::Intro].into_iter().chain(components).collect();
            let focus: Vec<_> = all.components.iter().map(|_| cx.focus_handle()).collect();
            // Without the height of every row it would not know how far the last one is.
            let list = ListState::new(0, ListAlignment::Top, px(OVERDRAW)).measure_all();
            let handles = [None].into_iter().chain(focus.iter().cloned().map(Some));
            list.splice_focusable(0..0, handles);
            Self {
                all,
                list,
                rows,
                expanded: Vec::new(),
                cursor: 0,
                focus,
                focused: None,
                is_pressed: false,
            }
        })
    }

    /// As a screen reader does it.
    #[cfg(test)]
    pub fn give_focus(&self, component: usize, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus[component], cx);
    }

    fn place(&self, component: usize) -> usize {
        let is_it = |row: &Row| matches!(row, Row::Component(this) if *this == component);
        self.rows.iter().position(is_it).unwrap_or(0)
    }

    /// A screen reader can give the keyboard to any of them, also to one that is not in view.
    fn follow_focus(&mut self, window: &Window) {
        let focused = self.focus.iter().position(|it| it.is_focused(window));
        let is_pressed = mem::take(&mut self.is_pressed);
        if focused == self.focused {
            return;
        }
        self.focused = focused;
        if let Some(component) = focused {
            self.cursor = component;
            if !is_pressed {
                self.list.scroll_to_reveal_item(self.place(component));
            }
        }
    }

    /// Where the licence of a component is, if it is shown.
    fn texts(&self, component: usize) -> Range<usize> {
        let start = self.place(component) + 1;
        let is_text = |row: &&Row| matches!(row, Row::Text(..));
        let count = self.rows[start..].iter().take_while(is_text).count();
        start..start + count
    }

    /// Shows the licence of a component, or hides it.
    fn turn(&mut self, component: usize, cx: &mut Context<Self>) {
        self.cursor = component;
        let before = self.texts(component);
        let texts = if self.expanded.contains(&component) {
            self.expanded.retain(|this| *this != component);
            Vec::new()
        } else {
            self.expanded.push(component);
            self.all.paragraphs(&self.all.components[component])
        };
        let count = texts.len();
        let texts = texts
            .into_iter()
            .enumerate()
            .map(|(place, text)| Row::Text(text.into(), place + 1 == count));
        self.list.splice(before.clone(), count);
        // Also those that are not in view, or the end would not be where it is.
        let _ = self.list.clone().measure_all();
        self.rows.splice(before, texts);
        cx.notify();
    }

    fn press_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let last = self.all.components.len().saturating_sub(1);
        let page = self.list.viewport_bounds().size.height * PAGE;
        let to = match event.keystroke.key.as_str() {
            "up" => Some(self.cursor.saturating_sub(1)),
            "down" => Some((self.cursor + 1).min(last)),
            "home" => Some(0),
            "end" => Some(last),
            "pageup" => {
                self.list.scroll_by(-page);
                None
            }
            "pagedown" => {
                self.list.scroll_by(page);
                None
            }
            _ => return,
        };
        cx.stop_propagation();
        if let Some(to) = to {
            self.cursor = to;
            // With the introduction, the first one is at the top.
            let place = if to == 0 { 0 } else { self.place(to) };
            self.list.scroll_to_reveal_item(place);
            window.focus(&self.focus[to], cx);
        }
        cx.notify();
    }

    fn row(&self, place: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colours = Theme::of(cx).colours;
        let row = div()
            .id(("licence-row", place))
            .px(px(space::S24))
            .text_color(colours.text_2);
        match self.rows.get(place) {
            None => row.into_any_element(),
            Some(Row::Intro) => row
                .pt(px(space::S8))
                .pb(px(space::S12))
                .child(text!(t(cx, "licences-intro")))
                .into_any_element(),
            Some(Row::Component(component)) => row
                .child(self.component(*component, window, cx))
                .into_any_element(),
            Some(Row::Text(text, is_last)) => row
                .pb(px(if *is_last { space::S16 } else { space::S12 }))
                .child(text!(text.clone()))
                .into_any_element(),
        }
    }

    fn component(
        &self,
        place: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colours = Theme::of(cx).colours;
        let component = &self.all.components[place];
        let name = SharedString::from(format!("{} {}", component.name, component.version));
        let licence = SharedString::from(component.licence.clone());
        let is_expanded = self.expanded.contains(&place);
        let focus = self.focus[place].clone().tab_stop(place == self.cursor);
        let this = cx.weak_entity();
        let id = SharedString::from(format!("licence-{}-{}", component.name, component.version));
        let name_id = format!("{id} name");
        let (image, action) = if is_expanded {
            (Icon::Up, AccessibleAction::Collapse)
        } else {
            (Icon::Down, AccessibleAction::Expand)
        };
        div().border_t_1().border_color(colours.line).child(
            reachable(div().id(id.clone()), id.clone(), &focus, window, cx)
                .debug_selector({
                    let id = id.to_string();
                    || id
                })
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(name.clone())
                .aria_description(licence.clone())
                .aria_expanded(is_expanded)
                .on_a11y_action(action, move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.turn(place, cx));
                })
                .aria_position_in_set(place + 1)
                .aria_size_of_set(self.all.components.len())
                .track_focus(&focus)
                .key_context(CONTROL)
                .relative()
                .flex()
                .items_center()
                .gap(px(space::S12))
                .mx(px(-space::S8))
                .p(px(space::S8))
                .min_h(px(ROW))
                .rounded(px(radius::CONTROL))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.is_pressed = true),
                )
                .hover(|style| style.bg(colours.hover))
                .active(|style| style.bg(colours.pressed))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.turn(place, cx)))
                .child(
                    div()
                        .debug_selector(|| name_id)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text(STRONG)
                        .text_color(colours.text)
                        .child(name),
                )
                // Some have many, and the name is what is looked for.
                .child(
                    div()
                        .max_w(relative(LICENCE))
                        .min_w_0()
                        .truncate()
                        .child(licence),
                )
                .child(icon(image, ICON, colours.text))
                .children(focus_ring(&focus, 0.0, radius::CONTROL, window, cx)),
        )
    }
}

impl Render for LicencesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_focus(window);
        let this = cx.entity();
        div()
            .id("licences")
            .debug_selector(|| "licences".to_owned())
            .role(Role::Group)
            .accessibility_id("licences")
            .aria_label(t(cx, "about-licences"))
            .on_key_down(cx.listener(Self::press_key))
            .size_full()
            .text(BODY)
            .child(
                list(self.list.clone(), move |place, window, cx| {
                    this.update(cx, |this, cx| this.row(place, window, cx))
                })
                .size_full(),
            )
    }
}
