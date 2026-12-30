//! The panel at the side of a file that says what is known of it, whatever it is (FR-10, FR-28, FR-36). Design:
//! `information-panel-*`.

pub mod rows;
pub mod source;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, ClickEvent, ClipboardItem, Context, DispatchPhase, Entity,
    EventEmitter, FocusHandle, HighlightStyle, InteractiveElement, IntoElement, KeyDownEvent,
    ListAlignment, ListOffset, ListState, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, StyledText as SelectableText, Subscription, Task,
    TextLayout, Window, actions, anchored, canvas, deferred, div, list, px,
};
use leview_core::facts::Location;
use leview_core::text_edit::{Motion, TextEdit};
use leview_core::{Error, trace};

use self::rows::{ALL, Item, Known, Row, Subject};
use self::source::{FactSource, InfoTools};
use crate::i18n::{Texts, t, t_with_all};
use crate::opening::received;
use crate::player::bar::is_narrow;
use crate::ui::button::IconButton;
use crate::ui::focus::{CONTROL, TEXT, focus_ring};
use crate::ui::icon::{Icon, icon};
use crate::ui::link::Link;
use crate::ui::menu::{self, Close};
use crate::ui::reach::reachable;
use crate::ui::tokens::{BODY, STRONG, StyledText, Theme, radius, size as sizes, space};
use crate::viewer::image::LOADING_DELAY;

actions!(info, [ShowInformation]);

const HEADER: f32 = 44.0;
/// The width of the names. The values have the rest.
const NAMES: f32 = 112.0;
const ALL_HEIGHT: f32 = 36.0;
const ALL_ICON: f32 = 18.0;
const MENU_WIDTH: f32 = 176.0;
/// How much is drawn above and below what is seen, so that the keyboard finds the next detail.
const OVERDRAW: f32 = 400.0;
/// From the edge of a detail to that of its ring.
const RING: f32 = space::S4;

/// The panel is only seen in a window with its bars: in full screen there is only the file.
pub fn is_seen(window: &Window) -> bool {
    !window.is_fullscreen()
}

/// The width that an open panel takes from what is at its side. In a narrow window it is over it.
pub fn room(window: &Window) -> f32 {
    if is_seen(window) && !is_narrow(window) {
        sizes::SIDE_PANEL
    } else {
        0.0
    }
}

/// The button of the title bar that shows the panel, for a view with that focus.
pub fn button(view: &FocusHandle, is_open: bool, cx: &App) -> IconButton {
    let view = view.clone();
    IconButton::new("info", Icon::Info, t(cx, "info-title"))
        .shortcut(t(cx, "shortcut-info"))
        .toggled(is_open)
        .on_click(move |event: &ClickEvent, window, cx| {
            // The pointer does not leave the focus on it, so that the keys go on being those of the view.
            if !event.is_keyboard() {
                window.focus(&view, cx);
            }
            window.dispatch_action(Box::new(ShowInformation), cx);
        })
}

/// The user closes it from itself.
pub struct Closed;

impl EventEmitter<Closed> for InfoPanel {}

/// The part of a value that the user has marked.
struct Selection {
    row: SharedString,
    text: TextEdit,
    /// The button of the pointer is still down.
    dragging: bool,
}

/// The menu of what is marked.
struct Menu {
    at: Point<Pixels>,
    focus: FocusHandle,
    /// What has the focus when it closes.
    back: FocusHandle,
    _left: Subscription,
}

pub struct InfoPanel {
    source: Rc<dyn FactSource>,
    subject: Subject,
    known: Known,
    /// What is being read.
    asked: Vec<Task<()>>,
    /// How many of them have not answered.
    waiting: usize,
    /// For a moment, the details of the file before this one stay, so that nothing blinks.
    keeping: Option<Task<()>>,
    /// Whether the details without a place of their own are seen. It stays for the next files.
    is_all_open: bool,
    rows: Vec<Row>,
    list: ListState,
    /// That of each row that can have it.
    focuses: HashMap<SharedString, FocusHandle>,
    /// The detail that the keyboard is on. All of them are one stop of Tab, and the arrows move inside.
    cursor: SharedString,
    selection: Option<Selection>,
    menu: Option<Menu>,
}

impl InfoPanel {
    pub fn new(subject: Subject, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Texts>(|this, cx| this.write(cx))
            .detach();
        let mut this = Self {
            source: (cx.global::<InfoTools>().facts.clone())(),
            subject,
            known: Known::default(),
            asked: Vec::new(),
            waiting: 0,
            keeping: None,
            is_all_open: false,
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            focuses: HashMap::new(),
            cursor: SharedString::default(),
            selection: None,
            menu: None,
        };
        this.read(cx);
        this.write(cx);
        this
    }

    /// The window has another file, or knows more of the one it has.
    pub fn follow(&mut self, subject: Subject, cx: &mut Context<Self>) {
        if self.subject == subject {
            return;
        }
        self.subject = subject;
        self.read_again(cx);
    }

    /// The file has other contents.
    pub fn read_again(&mut self, cx: &mut Context<Self>) {
        self.known = Known::default();
        self.keeping = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOADING_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                this.keeping = None;
                this.write(cx);
            });
        }));
        self.read(cx);
    }

    /// Asks for everything that the file says. What was asked for another one is needed no more.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.asked.clear();
        self.waiting = 0;
        let path = &self.subject.path;
        let basics = cx.background_spawn(self.source.basics(path.clone()));
        let basics = async move { Ok(basics.await) };
        let (photo, media) = match self.subject.kind {
            rows::Kind::Image(_) => (Some(self.source.photo(path.clone())), None),
            rows::Kind::Video | rows::Kind::Song => (None, Some(self.source.media(path.clone()))),
            rows::Kind::Unknown => (None, None),
        };
        self.wait(basics, |known, basics| known.basics = Some(basics), cx);
        if let Some(photo) = photo {
            let photo = async move { received(photo.await) };
            self.wait(photo, |known, photo| known.photo = Some(photo), cx);
        }
        if let Some(media) = media {
            let media = async move { received(media.await) };
            self.wait(media, |known, media| known.media = Some(media), cx);
        }
    }

    fn wait<T: 'static>(
        &mut self,
        answer: impl Future<Output = Result<T, Error>> + 'static,
        keep: fn(&mut Known, T),
        cx: &mut Context<Self>,
    ) {
        self.waiting += 1;
        self.asked.push(cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(answer) => keep(&mut this.known, answer),
                    // The rest is still true.
                    Err(error) => trace::failure("details_failed", &error),
                }
                this.waiting -= 1;
                if this.waiting == 0 {
                    this.keeping = None;
                    trace::event("details_shown");
                }
                if this.keeping.is_none() {
                    this.write(cx);
                }
            });
        }));
    }

    /// Writes the rows again with what is known now. Those that are the same stay where they are.
    fn write(&mut self, cx: &mut Context<Self>) {
        let texts = cx.global::<Texts>();
        let rows = rows::rows(&self.subject, &self.known, self.is_all_open, texts);
        let old = std::mem::replace(&mut self.rows, rows);
        let rows = &self.rows;
        let is_same = |(one, other): &(&Row, &Row)| one.id == other.id;
        let start = old.iter().zip(rows).take_while(is_same).count();
        let rest = (old[start..].iter().rev()).zip(rows[start..].iter().rev());
        let end = rest.take_while(is_same).count();

        let ids: HashSet<_> = rows.iter().map(|row| &row.id).collect();
        self.focuses.retain(|id, _| ids.contains(id));
        for row in rows {
            if matches!(row.item, Item::Detail { .. } | Item::Map(_) | Item::All)
                && !self.focuses.contains_key(&row.id)
            {
                self.focuses.insert(row.id.clone(), cx.focus_handle());
            }
        }
        let focuses = rows[start..rows.len() - end]
            .iter()
            .map(|row| self.focuses.get(&row.id).cloned());
        self.list.splice_focusable(start..old.len() - end, focuses);
        let changed = |place: usize, before: usize| rows[place] != old[before];
        for place in 0..start {
            if changed(place, place) {
                self.list.remeasure_items(place..place + 1);
            }
        }
        for from_end in 1..=end {
            let place = rows.len() - from_end;
            if changed(place, old.len() - from_end) {
                self.list.remeasure_items(place..place + 1);
            }
        }

        if self.value(&self.cursor).is_none() {
            let first = rows
                .iter()
                .find(|row| matches!(row.item, Item::Detail { .. }));
            self.cursor = first.map(|row| row.id.clone()).unwrap_or_default();
        }
        // What was marked may say something else now.
        let selection = self.selection.take();
        self.selection = selection.filter(|selection| {
            self.value(&selection.row)
                .is_some_and(|value| value == selection.text.text())
        });
        cx.notify();
    }

    fn value(&self, id: &str) -> Option<&SharedString> {
        self.rows.iter().find_map(|row| match &row.item {
            Item::Detail { value, .. } if row.id == id => Some(value),
            _ => None,
        })
    }

    fn turn_all(&mut self, cx: &mut Context<Self>) {
        self.is_all_open = !self.is_all_open;
        self.write(cx);
    }

    fn show_on_map(&self, place: Location, cx: &App) {
        let open = Arc::clone(&cx.global::<InfoTools>().open_page);
        cx.background_spawn(async move {
            if let Err(error) = open(place.map()) {
                trace::failure("map_failed", &error);
            }
        })
        .detach();
    }

    /// Marks something of a value, which `mark` says.
    fn select(&mut self, id: &SharedString, mark: impl FnOnce(&mut TextEdit)) {
        let Some(value) = self.value(id).cloned() else {
            return;
        };
        let mut text = match self.selection.take() {
            Some(selection) if selection.row == *id => selection.text,
            _ => TextEdit::new(&value),
        };
        mark(&mut text);
        self.cursor = id.clone();
        self.selection = Some(Selection {
            row: id.clone(),
            text,
            dragging: false,
        });
    }

    /// What is marked, if it is of this value and it is something.
    fn selected(&self, id: &SharedString) -> Option<&TextEdit> {
        let selection = self.selection.as_ref()?;
        let is_something = !selection.text.selection().is_empty();
        (selection.row == *id && is_something).then_some(&selection.text)
    }

    /// Copies what is marked in the detail of the keyboard, or all of it.
    fn copy(&self, cx: &mut App) {
        let marked = self.selected(&self.cursor).map(TextEdit::selected);
        let text = marked.or_else(|| self.value(&self.cursor).map(SharedString::as_str));
        if let Some(text) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        }
    }

    fn press_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let modifiers = keys.modifiers;
        if modifiers.alt || modifiers.platform {
            return;
        }
        let (word, extend) = (modifiers.control, modifiers.shift);
        let id = self.cursor.clone();
        let motion = match keys.key.as_str() {
            "left" if word => Some(Motion::WordLeft),
            "right" if word => Some(Motion::WordRight),
            "left" => Some(Motion::Left),
            "right" => Some(Motion::Right),
            "home" => Some(Motion::Start),
            "end" => Some(Motion::End),
            _ => None,
        };
        match keys.key.as_str() {
            "a" if word => self.select(&id, TextEdit::select_all),
            "c" if word => self.copy(cx),
            _ if extend => {
                let Some(motion) = motion else {
                    return;
                };
                self.select(&id, |text| text.move_by(motion, true));
            }
            "up" | "down" | "home" | "end" if !word => self.move_to(&keys.key, window, cx),
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
    }

    /// Goes to another detail, whose value is marked.
    fn move_to(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let is_detail = |row: &Row| matches!(row.item, Item::Detail { .. });
        let mut details = (0..self.rows.len()).filter(|place| is_detail(&self.rows[*place]));
        let at = self.rows.iter().position(|row| row.id == self.cursor);
        let at = at.unwrap_or_default();
        let to = match key {
            "up" => details.take_while(|place| *place < at).last(),
            "down" => details.find(|place| *place > at),
            "home" => details.next(),
            _ => details.next_back(),
        };
        let Some(to) = to else {
            return;
        };
        match key {
            // Not everything in between has been measured.
            "home" => self.list.scroll_to(ListOffset::default()),
            "end" => self.list.scroll_to_end(),
            _ => self.list.scroll_to_reveal_item(to),
        }
        let id = self.rows[to].id.clone();
        if let Some(focus) = self.focuses.get(&id) {
            window.focus(focus, cx);
        }
        self.select(&id, TextEdit::select_all);
    }

    /// The pointer goes down on a value.
    fn press(
        &mut self,
        id: &SharedString,
        layout: &TextLayout,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = nearest(layout, event.position);
        self.select(id, |text| match event.click_count {
            1 => text.move_to(place, event.modifiers.shift),
            2 => text.select_word_at(place),
            _ => text.select_all(),
        });
        if let Some(selection) = &mut self.selection {
            selection.dragging = event.click_count == 1;
        }
        self.focus_on(id, window, cx);
    }

    fn focus_on(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = self.focuses.get(id) {
            window.focus(focus, cx);
        }
        // Nothing behind it has to take it.
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn drag(&mut self, layout: &TextLayout, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(selection) = &mut self.selection else {
            return;
        };
        if event.pressed_button == Some(MouseButton::Left) {
            let place = nearest(layout, event.position);
            selection.text.move_to(place, true);
        } else {
            selection.dragging = false;
        }
        cx.notify();
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some(selection) = &mut self.selection {
            selection.dragging = false;
            cx.notify();
        }
    }

    /// Without anything marked in the value, it is for all of it.
    fn open_menu(
        &mut self,
        id: &SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected(id).is_none() {
            self.select(id, TextEdit::select_all);
        }
        self.focus_on(id, window, cx);
        let Some(back) = self.focuses.get(id).cloned() else {
            return;
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.menu = Some(Menu {
            at,
            back,
            _left: cx.on_focus_out(&focus, window, |this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }),
            focus,
        });
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.take() {
            window.focus(&menu.back, cx);
            cx.notify();
        }
    }

    fn menu(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let Menu { at, focus, .. } = self.menu.as_ref()?;
        let this = cx.weak_entity();
        let close = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.close_menu(window, cx));
        };
        let (label, keys) = (t(cx, "info-copy"), t(cx, "shortcut-copy"));
        let copy = menu::line_of(
            "info-copy",
            Icon::Copy,
            label,
            Some(keys),
            focus,
            window,
            cx,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.copy(cx);
            this.close_menu(window, cx);
        }));
        let sheet = menu::sheet(t(cx, "info-selection"), MENU_WIDTH, window, cx)
            .on_action(cx.listener(|this, _: &Close, window, cx| this.close_menu(window, cx)))
            .child(copy);
        let sheet = anchored()
            .position(*at)
            .snap_to_window_with_margin(px(space::S8))
            .child(sheet);
        Some(
            div()
                .absolute()
                .child(menu::behind(window, close))
                .child(deferred(sheet).with_priority(1)),
        )
    }

    fn row(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(Row { id, above, item }) = self.rows.get(place).cloned() else {
            return div().into_any_element();
        };
        let colours = Theme::of(cx).colours;
        let row = match item {
            Item::Rule => div().h(px(1.0)).bg(colours.line).into_any_element(),
            Item::Heading { text, level } => div()
                .id(id.clone())
                .role(Role::Heading)
                .accessibility_id(id)
                .aria_level(level)
                .aria_label(text.clone())
                .text(STRONG)
                .child(text)
                .into_any_element(),
            Item::Detail { name, value } => {
                self.detail(id, name, value, window, cx).into_any_element()
            }
            Item::Map(place) => {
                let this = cx.weak_entity();
                let link = Link::new(rows::MAP, t(cx, rows::MAP), move |cx| {
                    let _ = this.read_with(cx, |this, cx| this.show_on_map(place, cx));
                });
                let focus = self.focuses.get(&id).cloned();
                let focus = focus.unwrap_or_else(|| cx.focus_handle());
                div()
                    .flex()
                    .pl(px(NAMES + space::S12))
                    .child(link.focus(focus.tab_stop(true)))
                    .into_any_element()
            }
            Item::All => self.all_button(id, window, cx).into_any_element(),
        };
        div().pt(px(above)).child(row).into_any_element()
    }

    fn all_button(
        &self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colours = Theme::of(cx).colours;
        let label = t(cx, ALL);
        let focus = self.focuses.get(&id).cloned();
        let focus = focus.unwrap_or_else(|| cx.focus_handle()).tab_stop(true);
        let chevron = if self.is_all_open {
            Icon::Up
        } else {
            Icon::Down
        };
        reachable(div().id(id), ALL, &focus, window, cx)
            .debug_selector(|| ALL.to_owned())
            .role(Role::Button)
            .accessibility_id(ALL)
            .aria_label(label.clone())
            .aria_expanded(self.is_all_open)
            .track_focus(&focus)
            .key_context(CONTROL)
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .min_h(px(ALL_HEIGHT))
            .p(px(space::S8))
            .mx(px(-space::S8))
            .rounded(px(radius::CONTROL))
            .cursor_pointer()
            .hover(|style| style.bg(colours.hover))
            .active(|style| style.bg(colours.pressed))
            .text(STRONG)
            .child(label)
            .child(icon(chevron, ALL_ICON, colours.text))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.turn_all(cx)))
            .children(focus_ring(&focus, 0.0, radius::CONTROL, window, cx))
    }

    fn detail(
        &self,
        id: SharedString,
        name: SharedString,
        value: SharedString,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = Theme::of(cx);
        let focus = self.focuses.get(&id).cloned();
        let focus = focus.unwrap_or_else(|| cx.focus_handle());
        let focus = focus.tab_stop(id == self.cursor);
        let marked = self.selected(&id).map(|text| {
            let style = HighlightStyle {
                color: Some(theme.accent.on_fill.into()),
                background_color: Some(theme.accent.fill.into()),
                ..HighlightStyle::default()
            };
            (text.selection(), style)
        });
        let said = t_with_all(
            cx,
            "info-detail",
            [("name", name.to_string()), ("value", value.to_string())],
        );
        let text = SelectableText::new(value).with_highlights(marked);
        let layout = text.layout().clone();
        let is_dragged = self
            .selection
            .as_ref()
            .is_some_and(|selection| selection.dragging && selection.row == id);
        let dragging = is_dragged.then(|| dragging(layout.clone(), cx));
        let (pressed, asked) = (id.clone(), id.clone());
        div()
            .id(id.clone())
            .debug_selector({
                let id = id.to_string();
                || id
            })
            .role(Role::ListItem)
            .accessibility_id(id)
            .aria_label(said)
            .track_focus(&focus)
            // Space and the arrows to the sides are still those of the view.
            .key_context(TEXT)
            .on_key_down(cx.listener(Self::press_key))
            .relative()
            .flex()
            .gap(px(space::S12))
            .child(
                div()
                    .flex_none()
                    .w(px(NAMES))
                    .text_color(theme.colours.text_2)
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .tabular()
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event, window, cx| {
                            this.press(&pressed, &layout, event, window, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.open_menu(&asked, event.position, window, cx);
                        }),
                    )
                    .child(text)
                    .children(dragging),
            )
            .children(focus_ring(&focus, RING, radius::CONTROL, window, cx))
    }
}

/// Follows the pointer all over the window while it marks a value.
fn dragging(layout: TextLayout, cx: &mut Context<InfoPanel>) -> impl IntoElement + use<> {
    let this = cx.weak_entity();
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            let moving = this.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    let _ = moving.update(cx, |this, cx| this.drag(&layout, event, cx));
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    let _ = this.update(cx, |this, cx| this.let_go(cx));
                }
            });
        },
    )
    .absolute()
}

/// The place of the text that is nearest to a point.
fn nearest(layout: &TextLayout, at: Point<Pixels>) -> usize {
    match layout.index_for_position(at) {
        Ok(place) | Err(place) => place,
    }
}

impl Render for InfoPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colours = Theme::of(cx).colours;
        let title = t(cx, "info-title");
        div()
            .id("info-panel")
            .debug_selector(|| "info-panel".to_owned())
            .role(Role::Complementary)
            .accessibility_id("info-panel")
            .aria_label(title.clone())
            // Clicks on it are not for what is behind it.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    // One out of the values leaves nothing marked.
                    this.selection = None;
                    cx.notify();
                }),
            )
            .flex()
            .flex_col()
            .flex_none()
            .w(px(sizes::SIDE_PANEL))
            .h_full()
            .bg(colours.surface)
            .border_l_1()
            .border_color(colours.line)
            .text(BODY)
            .text_color(colours.text)
            .when(is_narrow(window), |panel| {
                panel.absolute().top_0().right_0().bottom_0().max_w_full()
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(px(HEADER))
                    .pl(px(space::S16))
                    .pr(px(space::S4))
                    .child(
                        div()
                            .id("info-title")
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(title.clone())
                            .text(STRONG)
                            .child(title.clone()),
                    )
                    .child(
                        IconButton::new("info-close", Icon::Close, t(cx, "info-close"))
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(Closed))),
                    ),
            )
            .child(
                div()
                    .id("info-details")
                    .role(Role::List)
                    .aria_label(title)
                    .flex_1()
                    .min_h_0()
                    .child(
                        list(self.list.clone(), {
                            let row = cx.processor(Self::row);
                            move |place, window, cx| row(place, window, cx)
                        })
                        .size_full()
                        .pt(px(space::S4))
                        .pb(px(space::S16))
                        .px(px(space::S16)),
                    ),
            )
            .children(self.menu(window, cx))
    }
}

/// Opens a panel about a file, which tells `closed` when the user closes it.
pub fn open<V: 'static>(
    subject: Subject,
    closed: fn(&mut V, &mut Window, &mut Context<V>),
    window: &Window,
    cx: &mut Context<V>,
) -> (Entity<InfoPanel>, Subscription) {
    let panel = cx.new(|cx| InfoPanel::new(subject, cx));
    let events = cx.subscribe_in(&panel, window, move |this, _, _: &Closed, window, cx| {
        closed(this, window, cx);
    });
    (panel, events)
}
