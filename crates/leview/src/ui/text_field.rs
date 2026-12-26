//! A field where the user writes one line of text.

use std::ops::Range;

use gpui::accesskit::ActionData;
use gpui::{
    AccessibleAction, App, AppContext, Bounds, ClipboardItem, Context, CursorStyle,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, Role, ShapedLine, SharedString,
    StatefulInteractiveElement, Styled, Subscription, TextAlign, TextRun, UTF16Selection,
    UnderlineStyle, Window, canvas, div, fill, point, prelude::FluentBuilder, px, size,
};
use leview_core::text_edit::{Motion, TextEdit};

use super::focus::{CONTROL, focus_ring};
use super::tokens::{BODY, CAPTION, StyledText, Theme, radius, size as sizes, space};
use crate::i18n::t;

const CURSOR: f32 = 1.0;

pub enum FieldEvent {
    /// The user has changed the text.
    Changed,
    /// The user has finished with it: Enter, or the focus is somewhere else.
    Done,
    /// Escape.
    Cancelled,
}

impl EventEmitter<FieldEvent> for TextField {}

pub struct TextField {
    id: &'static str,
    /// The key of its name.
    label: &'static str,
    edit: TextEdit,
    focus: FocusHandle,
    /// The user is selecting with the pointer.
    dragging: bool,
    /// What was drawn last: the text, where it began and what part of the window it had.
    drawn: Option<Drawn>,
    /// How much of the beginning is out of view, when the text is longer than the field.
    hidden: Pixels,
    _focus: [Subscription; 2],
}

#[derive(Clone)]
struct Drawn {
    line: ShapedLine,
    bounds: Bounds<Pixels>,
    start: Pixels,
}

impl TextField {
    /// `id` is also the identifier that UI Automation reports, and `label` the key of the name over the field.
    pub fn new(
        id: &'static str,
        label: &'static str,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let focus = cx.focus_handle().tab_stop(true);
            Self {
                id,
                label,
                edit: TextEdit::new(text),
                _focus: [
                    cx.on_focus(&focus, window, |this, window, cx| {
                        if window.last_input_was_keyboard() {
                            this.edit.select_all();
                        }
                        cx.notify();
                    }),
                    cx.on_blur(&focus, window, |this, _, cx| {
                        this.dragging = false;
                        this.edit.unmark();
                        cx.emit(FieldEvent::Done);
                        cx.notify();
                    }),
                ],
                focus,
                dragging: false,
                drawn: None,
                hidden: px(0.0),
            }
        })
    }

    pub fn text(&self) -> &str {
        self.edit.text()
    }

    /// Changes the text without the user.
    pub fn set(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.edit.text() != text {
            self.edit = TextEdit::new(text);
            cx.notify();
        }
    }

    fn edited(&mut self, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Changed);
        cx.notify();
    }

    fn press_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let modifiers = keys.modifiers;
        if modifiers.alt || modifiers.platform {
            return;
        }
        let word = modifiers.control;
        let motion = match keys.key.as_str() {
            "left" if word => Some(Motion::WordLeft),
            "right" if word => Some(Motion::WordRight),
            "left" => Some(Motion::Left),
            "right" => Some(Motion::Right),
            "home" => Some(Motion::Start),
            "end" => Some(Motion::End),
            _ => None,
        };
        if let Some(motion) = motion {
            self.edit.move_by(motion, modifiers.shift);
        } else {
            match keys.key.as_str() {
                "backspace" | "delete" => {
                    self.edit.delete(match (keys.key.as_str(), word) {
                        ("backspace", false) => Motion::Left,
                        ("backspace", true) => Motion::WordLeft,
                        (_, false) => Motion::Right,
                        (_, true) => Motion::WordRight,
                    });
                    self.edited(cx);
                }
                "enter" => cx.emit(FieldEvent::Done),
                "escape" => cx.emit(FieldEvent::Cancelled),
                "a" if word => self.edit.select_all(),
                "c" | "x" if word => {
                    let selected = self.edit.selected();
                    if !selected.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(selected.to_owned()));
                        if keys.key == "x" {
                            self.edit.replace(None, "");
                            self.edited(cx);
                        }
                    }
                }
                "v" if word => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        self.edit.replace(None, &text);
                        self.edited(cx);
                    }
                }
                _ => return,
            }
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
    }

    /// The position in the text of a point of the window.
    fn position(&self, at: Point<Pixels>) -> usize {
        self.drawn.as_ref().map_or(0, |drawn| {
            drawn.line.closest_index_for_x(at.x - drawn.start)
        })
    }

    fn press(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let position = self.position(event.position);
        match event.click_count {
            2 => self.edit.select_word_at(position),
            3.. => self.edit.select_all(),
            _ => {
                self.edit.move_to(position, event.modifiers.shift);
                self.dragging = true;
            }
        }
        cx.notify();
    }

    fn drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.dragging {
            self.edit.move_to(self.position(event.position), true);
            cx.notify();
        }
    }

    /// The text with what is selected and what is being composed marked.
    fn shape(&self, window: &Window, cx: &App) -> ShapedLine {
        let accent = Theme::of(cx).accent;
        let style = window.text_style();
        let text: SharedString = self.edit.text().to_owned().into();
        let (selection, marked) = (self.edit.selection(), self.edit.marked());
        let is_focused = self.focus.is_focused(window);
        let mut cuts = vec![0, selection.start, selection.end, text.len()];
        cuts.extend(marked.iter().flat_map(|marked| [marked.start, marked.end]));
        cuts.sort_unstable();
        cuts.dedup();
        let runs: Vec<_> = cuts
            .windows(2)
            .map(|cut| {
                let is_selected = is_focused && selection.contains(&cut[0]);
                let is_marked = marked.as_ref().is_some_and(|at| at.contains(&cut[0]));
                let colour: Hsla = if is_selected {
                    accent.on_fill.into()
                } else {
                    style.color
                };
                TextRun {
                    len: cut[1] - cut[0],
                    font: style.font(),
                    color: colour,
                    background_color: None,
                    underline: is_marked.then_some(UnderlineStyle {
                        color: Some(colour),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    strikethrough: None,
                }
            })
            .collect();
        let font_size = style.font_size.to_pixels(window.rem_size());
        window
            .text_system()
            .shape_line(text, font_size, &runs, None)
    }

    /// Draws the text, and makes Windows write in it.
    fn line(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (this, drawing) = (cx.entity(), cx.entity());
        canvas(
            move |bounds, window, cx| {
                this.update(cx, |this, cx| {
                    let line = this.shape(window, cx);
                    // The cursor is always in view, and the text leaves no empty space that it could use.
                    let cursor = line.x_for_index(this.edit.cursor());
                    let room = bounds.size.width - px(CURSOR);
                    this.hidden = this
                        .hidden
                        .min(cursor)
                        .max(cursor - room)
                        .min((line.width() - room).max(px(0.0)));
                    let drawn = Drawn {
                        line,
                        bounds,
                        start: bounds.left() - this.hidden,
                    };
                    this.drawn = Some(drawn.clone());
                    drawn
                })
            },
            move |_, drawn, window, cx| {
                let this = drawing.read(cx);
                let focus = this.focus.clone();
                let accent = Theme::of(cx).accent;
                let text = Theme::of(cx).colours.text;
                let (selection, cursor) = (this.edit.selection(), this.edit.cursor());
                window.handle_input(
                    &focus,
                    ElementInputHandler::new(drawn.bounds, drawing.clone()),
                    cx,
                );
                if focus.is_focused(window) && !selection.is_empty() {
                    let area = drawn.area(selection.clone());
                    window.paint_quad(fill(area, accent.fill));
                }
                let origin = point(drawn.start, drawn.bounds.top());
                let height = drawn.bounds.size.height;
                let _ = drawn
                    .line
                    .paint(origin, height, TextAlign::Left, None, window, cx);
                if focus.is_focused(window) && selection.is_empty() {
                    let at = drawn.area(cursor..cursor).origin;
                    let bounds = Bounds::new(at, size(px(CURSOR), height));
                    window.paint_quad(fill(bounds, text));
                }

                // The pointer goes on selecting out of the field.
                let moved = drawing.downgrade();
                window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                    let _ = moved.update(cx, |this, cx| this.drag(event, cx));
                });
                let released = drawing.downgrade();
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    let _ = released.update(cx, |this, _| this.dragging = false);
                });
            },
        )
        .size_full()
    }
}

impl Drawn {
    /// Where a part of the text is in the window.
    fn area(&self, range: Range<usize>) -> Bounds<Pixels> {
        let x = |position| self.start + self.line.x_for_index(position);
        Bounds::from_corners(
            point(x(range.start), self.bounds.top()),
            point(x(range.end), self.bounds.bottom()),
        )
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Theme {
            colours, accent, ..
        } = Theme::of(cx);
        let label = t(cx, self.label);
        let is_focused = self.focus.is_focused(window);
        let this = cx.weak_entity();
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(space::S4))
            .child(
                div()
                    .text(CAPTION)
                    .text_color(colours.text_2)
                    .child(label.clone()),
            )
            .child(
                div()
                    .id(self.id)
                    .debug_selector(|| self.id.to_owned())
                    .role(Role::TextInput)
                    .accessibility_id(self.id)
                    .aria_label(label)
                    .aria_value(self.edit.text().to_owned())
                    .on_a11y_action(AccessibleAction::SetValue, move |data, _, cx| {
                        if let Some(ActionData::Value(text)) = data {
                            let _ = this.update(cx, |this, cx| {
                                this.edit = TextEdit::new(text);
                                this.edited(cx);
                            });
                        }
                    })
                    .track_focus(&self.focus)
                    .key_context(CONTROL)
                    .on_key_down(cx.listener(Self::press_key))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
                    .relative()
                    .h(px(sizes::BUTTON))
                    .px(px(space::S8))
                    .py(px((sizes::BUTTON - 2.0 - BODY.line) / 2.0))
                    .border_1()
                    .border_color(if is_focused {
                        accent.ui
                    } else {
                        colours.line_strong
                    })
                    .rounded(px(radius::CONTROL))
                    .bg(colours.raised)
                    .text(BODY)
                    .tabular()
                    .text_color(colours.text)
                    .cursor(CursorStyle::IBeam)
                    .child(div().size_full().overflow_hidden().child(Self::line(cx)))
                    .when(is_focused, |field| {
                        field.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(px(1.0))
                                .bg(accent.ui),
                        )
                    })
                    .children(focus_ring(
                        &self.focus,
                        1.0 + space::S4,
                        radius::CONTROL + space::S4,
                        window,
                        cx,
                    )),
            )
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.edit.from_utf16(range.start)..self.edit.from_utf16(range.end);
        *adjusted = Some(self.edit.to_utf16(range.start)..self.edit.to_utf16(range.end));
        self.edit.text().get(range).map(str::to_owned)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.edit.selection();
        Some(UTF16Selection {
            range: self.edit.to_utf16(selection.start)..self.edit.to_utf16(selection.end),
            reversed: self.edit.is_reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let marked = self.edit.marked()?;
        Some(self.edit.to_utf16(marked.start)..self.edit.to_utf16(marked.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.edit.unmark();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range =
            range.map(|range| self.edit.from_utf16(range.start)..self.edit.from_utf16(range.end));
        self.edit.replace(range, text);
        self.edited(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range =
            range.map(|range| self.edit.from_utf16(range.start)..self.edit.from_utf16(range.end));
        let inside = TextEdit::new(text);
        let selection =
            selection.map(|range| inside.from_utf16(range.start)..inside.from_utf16(range.end));
        self.edit.compose(range, text, selection);
        self.edited(cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.edit.from_utf16(range.start)..self.edit.from_utf16(range.end);
        Some(self.drawn.as_ref()?.area(range))
    }

    fn character_index_for_point(
        &mut self,
        at: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.edit.to_utf16(self.position(at)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    use crate::ui::testing::{accessibility_tree, assert_announced, press, show};

    struct Form {
        field: Entity<TextField>,
        events: Vec<&'static str>,
        _events: Subscription,
    }

    impl Render for Form {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(120.0)).child(self.field.clone())
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Form>, &mut VisualTestContext) {
        show(cx, |window, cx| {
            let field = TextField::new("code", "colour-code", "#017F89", window, cx);
            Form {
                _events: cx.subscribe(&field, |form: &mut Form, _, event, _| {
                    form.events.push(match event {
                        FieldEvent::Changed => "changed",
                        FieldEvent::Done => "done",
                        FieldEvent::Cancelled => "cancelled",
                    });
                }),
                field,
                events: Vec::new(),
            }
        })
    }

    fn text(form: &Entity<Form>, cx: &mut VisualTestContext) -> String {
        form.read_with(cx, |form, cx| form.field.read(cx).text().to_owned())
    }

    #[gpui::test]
    fn writing_with_the_keyboard(cx: &mut TestAppContext) {
        let (form, cx) = open(cx);
        assert_announced(cx, "TextInput", "Colour code");
        press(cx, "tab");
        // Tab selects everything, so that writing replaces it.
        cx.simulate_input("abc def");
        assert_eq!(text(&form, cx), "abc def");
        press(cx, "ctrl-backspace backspace left shift-home");
        press(cx, "ctrl-x end");
        assert_eq!(text(&form, cx), "c");
        press(cx, "ctrl-v");
        assert_eq!(text(&form, cx), "cab");
        press(cx, "ctrl-a ctrl-c home ctrl-v delete");
        assert_eq!(text(&form, cx), "cabab");
        let tree = accessibility_tree(cx).to_string();
        assert!(tree.contains("cabab"), "a screen reader knows the text");
        press(cx, "enter escape");
        let events = form.read_with(cx, |form, _| form.events.clone());
        assert_eq!(events[events.len() - 2..], ["done", "cancelled"]);
    }

    #[gpui::test]
    fn selecting_with_the_pointer(cx: &mut TestAppContext) {
        let (form, cx) = open(cx);
        let bounds = cx.debug_bounds("code").unwrap();
        let start = point(bounds.left() + px(1.0), bounds.center().y);
        let end = point(bounds.right() + px(50.0), bounds.center().y);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        cx.simulate_input("x");
        assert_eq!(text(&form, cx), "x");
        // A long text moves so that the cursor stays in view.
        cx.simulate_input(&"0123456789".repeat(8));
        cx.run_until_parked();
        let hidden =
            |cx: &mut VisualTestContext| form.read_with(cx, |form, cx| form.field.read(cx).hidden);
        assert!(hidden(cx) > px(0.0));
        press(cx, "home");
        cx.run_until_parked();
        assert_eq!(hidden(cx), px(0.0));
    }
}
