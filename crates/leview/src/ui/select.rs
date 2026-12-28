//! One of many options, in a list that opens under a field. Design: the font of `image-editor-text-*`, which has the field;
//! the list is as the menus.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    AccessibleAction, App, AppContext, Context, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, Role, ScrollStrategy,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Task, UniformListScrollHandle,
    Window, anchored, deferred, div, px, uniform_list,
};

use super::focus::{CONTROL, WRITING, focus_ring};
use super::icon::{Icon, icon};
use super::menu::behind;
use super::tokens::{BODY, CAPTION, StyledText, Theme, radius, size as sizes, space};
use crate::i18n::t;

const ROW: f32 = 32.0;
/// Rows in view at once.
const ROWS: usize = 9;
const ARROW: f32 = 16.0;
/// Letters that are written one after the other look for one name.
const PAUSE: Duration = Duration::from_secs(1);

/// Something to choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub name: SharedString,
    /// The font in which its name is seen, if it is not that of the interface. Until it is ready, it is that one.
    pub font: Option<SharedString>,
}

/// Gets a font ready out of the UI thread, and says whether it can be used.
type Prepare = Rc<dyn Fn(&SharedString, &App) -> Task<bool>>;

/// The user has chosen the one with this name.
pub struct Chosen(pub SharedString);

impl EventEmitter<Chosen> for Select {}

/// The user has closed the list with the pointer, without choosing.
pub struct PutAway;

impl EventEmitter<PutAway> for Select {}

pub struct Select {
    id: &'static str,
    /// The key of its name.
    label: &'static str,
    choices: Rc<Vec<Choice>>,
    prepare: Option<Prepare>,
    /// The rows whose fonts are ready, and those that somebody has asked for.
    ready: Rc<HashSet<usize>>,
    asked: HashMap<usize, Task<()>>,
    chosen: SharedString,
    /// While it is open, the row that Enter would choose.
    marked: Option<usize>,
    /// What the user is looking for, and since when.
    search: (String, Option<Instant>),
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    _blur: Subscription,
}

impl Select {
    /// `id` is also the identifier that UI Automation reports, and `label` the key of the name over the field.
    pub fn new(
        id: &'static str,
        label: &'static str,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let focus = cx.focus_handle().tab_stop(true);
            Self {
                id,
                label,
                choices: Rc::default(),
                prepare: None,
                ready: Rc::default(),
                asked: HashMap::new(),
                chosen: SharedString::default(),
                marked: None,
                search: (String::new(), None),
                _blur: cx.on_blur(&focus, window, |this, _, cx| this.close(cx)),
                focus,
                scroll: UniformListScrollHandle::new(),
            }
        })
    }

    /// `prepare` gets the font of a row ready when the row is about to be seen.
    pub fn set_choices(
        &mut self,
        choices: Vec<Choice>,
        prepare: impl Fn(&SharedString, &App) -> Task<bool> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.choices = Rc::new(choices);
        self.prepare = Some(Rc::new(prepare));
        self.ready = Rc::default();
        self.asked.clear();
        cx.notify();
    }

    fn get_ready(&mut self, rows: Range<usize>, cx: &mut Context<Self>) {
        let Some(prepare) = self.prepare.clone() else {
            return;
        };
        for place in rows {
            let font = self
                .choices
                .get(place)
                .and_then(|choice| choice.font.as_ref());
            let Some(font) = font.filter(|_| !self.asked.contains_key(&place)) else {
                continue;
            };
            let is_ready = prepare(font, cx);
            let task = cx.spawn(async move |this, cx| {
                if is_ready.await {
                    let _ = this.update(cx, |this, cx| {
                        Rc::make_mut(&mut this.ready).insert(place);
                        cx.notify();
                    });
                }
            });
            self.asked.insert(place, task);
        }
    }

    /// Shows another one without the user.
    pub fn follow(&mut self, chosen: &str, cx: &mut Context<Self>) {
        if *self.chosen != *chosen {
            self.chosen = chosen.to_owned().into();
            cx.notify();
        }
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        let is_chosen = |choice: &Choice| choice.name == self.chosen;
        let place = self.choices.iter().position(is_chosen).unwrap_or(0);
        self.mark(place, ScrollStrategy::Center, cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.marked.take().is_some() {
            cx.notify();
        }
    }

    /// Closes the list, if it is open. It says whether it was.
    pub fn put_away(&mut self, cx: &mut Context<Self>) -> bool {
        let is_open = self.marked.is_some();
        self.close(cx);
        is_open
    }

    fn mark(&mut self, place: usize, strategy: ScrollStrategy, cx: &mut Context<Self>) {
        let Some(last) = self.choices.len().checked_sub(1) else {
            return;
        };
        let place = place.min(last);
        self.marked = Some(place);
        self.scroll.scroll_to_item(place, strategy);
        cx.notify();
    }

    fn choose(&mut self, place: usize, cx: &mut Context<Self>) {
        if let Some(choice) = self.choices.get(place) {
            self.chosen = choice.name.clone();
            cx.emit(Chosen(choice.name.clone()));
        }
        self.close(cx);
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.marked.is_some() {
            self.close(cx);
        } else {
            self.open(cx);
        }
    }

    /// Goes to the first name that begins with what the user has just written.
    fn look_for(&mut self, letters: &str, cx: &mut Context<Self>) {
        let now = Instant::now();
        let (text, since) = &mut self.search;
        if since.is_none_or(|since| now - since > PAUSE) {
            text.clear();
        }
        *since = Some(now);
        text.push_str(&letters.to_lowercase());
        let begins = |choice: &Choice| choice.name.to_lowercase().starts_with(text.as_str());
        if let Some(place) = self.choices.iter().position(begins) {
            self.mark(place, ScrollStrategy::Center, cx);
        }
    }

    fn press_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keys = event.keystroke.modifiers;
        if keys.control || keys.platform {
            return;
        }
        let key = event.keystroke.key.as_str();
        let last = self.choices.len().saturating_sub(1);
        match (key, self.marked) {
            ("enter" | "space", Some(marked)) => self.choose(marked, cx),
            ("enter" | "space" | "down" | "up", None) => self.open(cx),
            ("escape", Some(_)) => self.close(cx),
            (_, Some(marked)) => {
                let to = match key {
                    "down" => marked + 1,
                    "up" => marked.saturating_sub(1),
                    "pagedown" => marked + ROWS - 1,
                    "pageup" => marked.saturating_sub(ROWS - 1),
                    "home" => 0,
                    "end" => last,
                    _ => {
                        let letters = event.keystroke.key_char.clone();
                        let Some(letters) = letters.filter(|_| !keys.alt) else {
                            return;
                        };
                        cx.stop_propagation();
                        return self.look_for(&letters, cx);
                    }
                };
                self.mark(to, ScrollStrategy::Nearest, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn list(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = Theme::of(cx);
        let colours = theme.colours;
        let (choices, marked) = (self.choices.clone(), self.marked);
        let chosen = self.chosen.clone();
        let ready = self.ready.clone();
        let this = cx.weak_entity();
        let count = choices.len();
        let rows = uniform_list("select-rows", count, move |range, _, cx| {
            let (seen, rows) = (this.clone(), range.clone());
            cx.defer(move |cx| {
                let _ = seen.update(cx, |this, cx| this.get_ready(rows, cx));
            });
            let colours = Theme::of(cx).colours;
            range
                .map(|place| {
                    let choice = &choices[place];
                    let is_chosen = choice.name == chosen;
                    let font = choice.font.clone().filter(|_| ready.contains(&place));
                    let this = this.clone();
                    div()
                        .id(place)
                        .role(Role::ListBoxOption)
                        .aria_label(choice.name.clone())
                        .aria_selected(is_chosen)
                        .aria_position_in_set(place + 1)
                        .aria_size_of_set(count)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(space::S8))
                        .h(px(ROW))
                        .px(px(space::S8))
                        .rounded(px(radius::CONTROL))
                        .cursor_pointer()
                        .when(marked == Some(place), |row| row.bg(colours.hover))
                        .hover(|style| style.bg(colours.hover))
                        .active(|style| style.bg(colours.pressed))
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |this, cx| this.choose(place, cx));
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .when_some(font, |name, font| name.font_family(font))
                                .child(choice.name.clone()),
                        )
                        .when(is_chosen, |row| {
                            row.child(icon(Icon::Check, ARROW, colours.text))
                        })
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .h(px(ROW * count.min(ROWS) as f32));
        div()
            .id("select-list")
            .debug_selector(|| "select-list".to_owned())
            .role(Role::ListBox)
            .accessibility_id("select-list")
            .aria_label(t(cx, self.label))
            .occlude()
            .w(px(width))
            .p(px(space::S4))
            .bg(colours.raised)
            .border_1()
            .border_color(colours.line)
            .rounded(px(radius::PANEL))
            .shadow(theme.shadow())
            .text(BODY)
            .text_color(colours.text)
            .child(rows)
    }
}

/// The width of the list.
const LIST: f32 = 256.0;

impl Render for Select {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Theme {
            colours, accent, ..
        } = Theme::of(cx);
        let label = t(cx, self.label);
        let is_open = self.marked.is_some();
        let (this, outside) = (cx.weak_entity(), cx.weak_entity());
        let action = if is_open {
            AccessibleAction::Collapse
        } else {
            AccessibleAction::Expand
        };
        let field = div()
            .id(self.id)
            .debug_selector(|| self.id.to_owned())
            .role(Role::ComboBox)
            .accessibility_id(self.id)
            .aria_label(label.clone())
            .aria_value(self.chosen.clone())
            .aria_expanded(is_open)
            .on_a11y_action(action, move |_, _, cx| {
                let _ = this.update(cx, |this, cx| this.toggle(cx));
            })
            .track_focus(&self.focus)
            // The letters look for a name.
            .key_context(format!("{CONTROL} {WRITING}").as_str())
            .on_key_down(cx.listener(Self::press_key))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                // Its keys are in `press_key`.
                if !event.is_keyboard() {
                    this.toggle(cx);
                    if this.marked.is_none() {
                        cx.emit(PutAway);
                    }
                }
            }))
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S8))
            .h(px(sizes::BUTTON))
            .px(px(space::S8))
            .border_1()
            .border_color(if is_open {
                accent.ui
            } else {
                colours.line_strong
            })
            .rounded(px(radius::CONTROL))
            .bg(colours.raised)
            .text(BODY)
            .text_color(colours.text)
            .cursor_pointer()
            .hover(|style| style.bg(colours.hover))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.chosen.clone()),
            )
            .child(icon(Icon::Down, ARROW, colours.text))
            .children(focus_ring(
                &self.focus,
                1.0 + space::S4,
                radius::CONTROL + space::S4,
                window,
                cx,
            ));
        let list = is_open.then(|| {
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = outside.update(cx, |this, cx| {
                    this.close(cx);
                    cx.emit(PutAway);
                });
            };
            let list = anchored()
                .snap_to_window_with_margin(px(space::S8))
                .child(self.list(LIST, cx));
            div()
                .absolute()
                .left_0()
                .bottom(px(-space::S4))
                .child(behind(window, close))
                .child(deferred(list).with_priority(1))
        });
        div()
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(space::S4))
            .child(div().text(CAPTION).text_color(colours.text_2).child(label))
            .child(field)
            .children(list)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    use crate::ui::testing::{accessibility_tree, assert_announced, focused, press, show};

    struct Form {
        select: Entity<Select>,
        chosen: Vec<SharedString>,
        _events: Subscription,
    }

    impl Render for Form {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(256.0)).child(self.select.clone())
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Form>, &mut VisualTestContext) {
        show(cx, |window, cx| {
            let select = Select::new("font", "edit-font", window, cx);
            select.update(cx, |select, cx| {
                let choice = |number: u32| Choice {
                    name: format!("Font {number}").into(),
                    font: None,
                };
                let zapf = Choice {
                    name: "Zapf".into(),
                    font: Some("Arial".into()),
                };
                let broken = Choice {
                    name: "Zz".into(),
                    font: Some("Broken".into()),
                };
                let choices = (0..60).map(choice).chain([zapf, broken]).collect();
                // One of them cannot be used.
                let prepare = |font: &SharedString, _: &App| Task::ready(font != "Broken");
                select.set_choices(choices, prepare, cx);
                select.follow("Font 3", cx);
            });
            Form {
                _events: cx.subscribe(&select, |form: &mut Form, _, Chosen(name), _| {
                    form.chosen.push(name.clone());
                }),
                select,
                chosen: Vec::new(),
            }
        })
    }

    fn chosen(form: &Entity<Form>, cx: &mut VisualTestContext) -> Vec<SharedString> {
        cx.run_until_parked();
        form.read_with(cx, |form, _| form.chosen.clone())
    }

    #[gpui::test]
    fn the_keyboard_opens_it_and_chooses(cx: &mut TestAppContext) {
        let (form, cx) = open(cx);
        assert_announced(cx, "ComboBox", "Font");
        press(cx, "tab");
        assert_eq!(focused(cx), "Font");
        press(cx, "down");
        assert!(cx.debug_bounds("select-list").is_some());
        assert_announced(cx, "ListBoxOption", "Font 3");
        press(cx, "down down up enter");
        assert_eq!(chosen(&form, cx), ["Font 4"]);
        assert!(cx.debug_bounds("select-list").is_none());
        // One far away is found by its name.
        press(cx, "enter z a enter");
        assert_eq!(chosen(&form, cx), ["Font 4", "Zapf"]);
        press(cx, "space home escape");
        assert_eq!(chosen(&form, cx).len(), 2);
        assert!(cx.debug_bounds("select-list").is_none());
        press(cx, "space end pageup enter");
        assert_eq!(chosen(&form, cx)[2], "Font 53");
        let tree = accessibility_tree(cx).to_string();
        assert!(tree.contains("Font 53"), "a screen reader knows it");
    }

    /// The font of a name may have to be read, and the interface does not wait for it.
    #[gpui::test]
    fn a_name_is_in_its_own_font_only_when_it_is_ready(cx: &mut TestAppContext) {
        let (form, cx) = open(cx);
        let ready = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            form.read_with(cx, |form, cx| {
                let select = form.select.read(cx);
                (
                    select.ready.iter().copied().collect::<Vec<_>>(),
                    select.asked.len(),
                )
            })
        };
        press(cx, "tab space");
        assert_eq!(ready(cx), (vec![], 0), "nobody has seen them");
        press(cx, "end");
        assert_eq!(ready(cx), (vec![60], 2));
    }

    #[gpui::test]
    fn the_pointer_chooses_and_a_press_outside_closes(cx: &mut TestAppContext) {
        let (form, cx) = open(cx);
        let field = cx.debug_bounds("font").unwrap();
        cx.simulate_click(field.center(), Modifiers::default());
        cx.run_until_parked();
        let list = cx.debug_bounds("select-list").unwrap();
        assert!(list.top() >= field.bottom());
        // The chosen one is in view, and so is one that is above it.
        let row = list.origin + gpui::point(px(40.0), px(space::S4 + ROW / 2.0));
        cx.simulate_click(row, Modifiers::default());
        assert_eq!(chosen(&form, cx), ["Font 0"]);
        cx.simulate_click(field.center(), Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("select-list").is_some());
        cx.simulate_click(gpui::point(px(600.0), px(500.0)), Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("select-list").is_none());
        assert_eq!(chosen(&form, cx).len(), 1);
    }
}
