//! Writing on the picture: the cursor, what is selected, the lines and the input methods (FR-14). The letters are drawn as
//! those of the file, and what is over them, such as the cursor, goes where they are.
//!
//! Each word is a step that can be undone, and so is each piece that is deleted or pasted, and each break of a line.
//! Moving the cursor or changing how the text looks also begins another step.
//!
//! Where each letter is, and so how large the text is, is worked out on background threads, because the first text with a
//! font reads its file. What the user writes is in the image at once. What needs to know where the letters are waits for them,
//! and what comes after it waits too (`turns.rs`).

use std::collections::HashMap;
use std::io;
use std::ops::Range;

use gpui::{
    AppContext, Bounds, ClipboardItem, Context, EntityInputHandler, FocusHandle, KeyDownEvent,
    Pixels, Point, UTF16Selection, Window, point, px,
};
use leview_core::edit::{Affine, Kind, Object, Text};
use leview_core::text_edit::{Motion, TextEdit};
use leview_core::trace;
use leview_win::fonts::Layout;

use super::ImageEditor;
use super::session::Part;
use super::stage::Drag;

/// What the user did last, to know whether the next thing is part of the same step.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Did {
    /// Letters, and whether they end a word.
    Wrote {
        is_word_over: bool,
    },
    Deleted,
    /// Something that is always a step of its own.
    Other,
}

/// The text that the user is writing.
pub(super) struct Typing {
    /// It is in the image only while it has letters.
    pub(super) object: Object,
    pub(super) edit: TextEdit,
    pub(super) focus: FocusHandle,
    did: Did,
    /// How far from the left the cursor wants to be while it goes up and down.
    goal: Option<f64>,
    /// The cursor should be somewhere else, but it could not be known where. What the user deletes from there would be
    /// something else.
    is_lost: bool,
    /// The last ones that are known.
    marks: Option<TypingMarks>,
}

impl Typing {
    pub(super) fn text(&self) -> Option<&Text> {
        match &self.object.kind {
            Kind::Text(text) => Some(text),
            Kind::Stroke(_) | Kind::Shape(_) | Kind::Pixelate(_) => None,
        }
    }
}

/// How much of a text both have from the beginning, in whole letters.
fn common(one: &str, other: &str) -> usize {
    let mut letters = one.char_indices().zip(other.chars());
    let different = letters.find(|((_, one), other)| one != other);
    different.map_or(one.len().min(other.len()), |((at, _), _)| at)
}

impl ImageEditor {
    /// The user writes in a text, which may not be in the image yet. The cursor goes where the user has pressed, or to the
    /// end.
    pub(super) fn begin_typing(
        &mut self,
        object: Object,
        at: Option<[f64; 2]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_typing(cx);
        let Kind::Text(text) = &object.kind else {
            return;
        };
        let focus = cx.focus_handle().tab_stop(true);
        window.focus(&focus, cx);
        let id = self.session.object(object.id).map(|object| object.id);
        self.session.select(id);
        self.is_ended_by_save = false;
        self.typing = Some(Typing {
            edit: TextEdit::with_lines(&text.content),
            object,
            focus,
            did: Did::Other,
            goal: None,
            is_lost: false,
            marks: None,
        });
        self.follow_texts(cx);
        if let Some(at) = at {
            self.put_cursor(at, false, window, cx);
        }
        self.mark_typing();
        cx.notify();
    }

    /// The text stays as it is, and selected. One without letters is nothing.
    pub(super) fn stop_typing(&mut self, cx: &mut Context<Self>) {
        if self.typing.take().is_some() {
            self.session.settle();
            cx.notify();
        }
    }

    /// Something else has changed the text that is being written: how it looks, its place, or an undo.
    pub(super) fn sync_typing(&mut self, cx: &mut Context<Self>) {
        let next = self.session.style();
        let Some(typing) = &mut self.typing else {
            return;
        };
        let now = self.session.object(typing.object.id).cloned();
        let is_there = now.is_some();
        if let Some(now) = now {
            typing.object = now;
        } else if let (Kind::Text(text), Some(Kind::Text(mut next))) =
            (&mut typing.object.kind, next)
        {
            // It has no letters, so it is as the next one.
            next.width = text.width;
            next.content.clear();
            if *text != next {
                next.extent = next.empty_extent();
                *text = next;
            }
        }
        let Some(content) = typing.text().map(|text| text.content.clone()) else {
            return;
        };
        if content != typing.edit.text() {
            // The cursor goes after what has changed.
            let before = typing.edit.text();
            let start = common(before, &content);
            let rest = |text: &str| text[start..].chars().rev().collect::<String>();
            let same = common(&rest(before), &rest(&content));
            let end = content.len() - same;
            typing.edit = TextEdit::with_lines(&content);
            typing.edit.move_to(end, false);
            typing.did = Did::Other;
        }
        if is_there {
            let id = typing.object.id;
            self.session.hold(id);
        }
        self.follow_texts(cx);
        self.mark_typing();
    }

    /// Asks for the places of the letters of each text that has changed. There is one question at a time for each one, and
    /// the next one is of how it is then, so an older answer never takes the place of a newer one.
    pub(super) fn follow_texts(&mut self, cx: &mut Context<Self>) {
        let Some(canvas) = &self.canvas else {
            return;
        };
        let typed = self.typing.as_ref().map(|typing| &typing.object);
        let objects = self.session.objects().iter();
        let texts = objects
            .chain(typed)
            .filter_map(|object| match &object.kind {
                Kind::Text(text) => Some((object.id, text)),
                Kind::Stroke(_) | Kind::Shape(_) | Kind::Pixelate(_) => None,
            });
        let texts: HashMap<u32, &Text> = texts.collect();
        self.layouts.retain(|id, _| texts.contains_key(id));
        self.laying.retain(|id, _| texts.contains_key(id));
        // Who has changed the text may have begun from one whose size was not known yet, such as a drag.
        let mut sizes = Vec::new();
        #[cfg(test)]
        let fails = self.fails_to_lay_out;
        for (id, text) in texts {
            if let Some((of, layout)) = self.layouts.get(&id)
                && of == text
            {
                let extent = layout.as_ref().map(|(extent, _)| *extent);
                if let Some(extent) = extent.filter(|extent| *extent != text.extent) {
                    sizes.push((id, text.clone(), extent));
                }
                continue;
            }
            if self.laying.contains_key(&id) {
                continue;
            }
            let (fonts, of, window) = (canvas.fonts().clone(), text.clone(), self.window);
            let task = cx.spawn(async move |this, cx| {
                let made = cx.background_spawn(async move {
                    let layout = fonts.lay_out(&of);
                    let layout = layout.and_then(|layout| Ok((layout.extent()?, layout)));
                    #[cfg(test)]
                    let layout = layout.and_then(|layout| {
                        let failure = fails.then(|| io::Error::other("a test"));
                        failure.map_or(Ok(layout), Err)
                    });
                    // Here, because it may be the last one who has them.
                    drop(fonts);
                    (of, layout)
                });
                let (of, layout) = made.await;
                let _ = cx.update_window(window, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.laid_out(id, of, layout, window, cx));
                });
            });
            self.laying.insert(id, task);
        }
        for (id, of, extent) in sizes {
            self.give_size(id, &of, extent);
        }
    }

    /// It is known what a text takes: it goes wherever that text is.
    fn give_size(&mut self, id: u32, of: &Text, extent: [f64; 2]) {
        self.session.measured(id, of, extent);
        let typed = self.typing.as_mut().map(|typing| &mut typing.object);
        let taken = match &mut self.drag {
            Some(Drag::Object { start, .. }) => Some(start),
            _ => None,
        };
        for object in typed.into_iter().chain(taken) {
            if object.id == id
                && let Kind::Text(text) = &mut object.kind
                && text == of
            {
                text.extent = extent;
            }
        }
    }

    fn laid_out(
        &mut self,
        id: u32,
        of: Text,
        layout: io::Result<([f64; 2], Layout)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.laying.remove(&id);
        let layout = layout
            .inspect_err(|error| trace::failure("text_failed", error))
            .ok();
        if let Some((extent, _)) = &layout {
            self.give_size(id, &of, *extent);
        }
        self.layouts.insert(id, (of, layout));
        self.follow_texts(cx);
        self.go_on(window, cx);
        self.mark_typing();
        cx.notify();
    }

    /// Where the letters are as they are now. Nothing until it is known.
    fn layout(&self) -> Option<&Layout> {
        let typing = self.typing.as_ref()?;
        let (of, layout) = self.layouts.get(&typing.object.id)?;
        let (_, layout) = layout.as_ref()?;
        (typing.text() == Some(of)).then_some(layout)
    }

    /// Whether nobody is going to know more about it soon.
    pub(super) fn is_laid_out(&self) -> bool {
        self.typing.as_ref().is_none_or(|typing| {
            let known = self.layouts.get(&typing.object.id);
            known.is_some_and(|(of, _)| typing.text() == Some(of))
        })
    }

    /// Changes the letters. `did` is what the user does.
    fn write(&mut self, did: Did, act: impl FnOnce(&mut TextEdit), cx: &mut Context<Self>) {
        let Some(typing) = &mut self.typing else {
            return;
        };
        let is_same_step = match (typing.did, did) {
            (
                Did::Wrote { is_word_over },
                Did::Wrote {
                    is_word_over: is_space,
                },
            ) => !is_word_over || is_space,
            (before, now) => before == now && now != Did::Other,
        };
        if !is_same_step {
            self.pieces += 1;
        }
        typing.did = did;
        typing.goal = None;
        act(&mut typing.edit);
        if let Kind::Text(text) = &mut typing.object.kind {
            typing.edit.text().clone_into(&mut text.content);
        }
        let (object, part) = (typing.object.clone(), Part::Words(self.pieces));
        self.act(|session| session.put(object, Some(part)), cx);
    }

    /// Moves the cursor, and nothing else.
    fn move_cursor(&mut self, act: impl FnOnce(&mut TextEdit), cx: &mut Context<Self>) {
        if let Some(typing) = &mut self.typing {
            act(&mut typing.edit);
            typing.did = Did::Other;
            self.mark_typing();
            cx.notify();
        }
    }

    /// Moves the cursor to a place that does not depend on where it was, or nowhere if the place is not known.
    fn take_cursor(&mut self, to: Option<impl FnOnce(&mut TextEdit)>, cx: &mut Context<Self>) {
        if let Some(typing) = &mut self.typing {
            typing.is_lost = to.is_none();
        }
        if let Some(to) = to {
            self.move_cursor(to, cx);
        }
    }

    /// Puts the cursor at the letter that is nearest to a point of the text.
    pub(super) fn put_cursor(
        &mut self,
        at: [f64; 2],
        selecting: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_turn(true, window, cx, move |this, _, cx| {
            this.forget_goal();
            let position = this.layout().and_then(|layout| layout.at(at).ok());
            let to = position
                .map(|position| move |edit: &mut TextEdit| edit.move_to(position, selecting));
            this.take_cursor(to, cx);
        });
    }

    /// Selects a word, or everything.
    pub(super) fn select_around(
        &mut self,
        at: [f64; 2],
        is_word: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_turn(is_word, window, cx, move |this, _, cx| {
            this.forget_goal();
            if !is_word {
                return this.take_cursor(Some(TextEdit::select_all), cx);
            }
            let position = this.layout().and_then(|layout| layout.at(at).ok());
            let to =
                position.map(|position| move |edit: &mut TextEdit| edit.select_word_at(position));
            this.take_cursor(to, cx);
        });
    }

    fn forget_goal(&mut self) {
        if let Some(typing) = &mut self.typing {
            typing.goal = None;
        }
    }

    /// Where the cursor goes with a key that depends on the lines.
    fn position_after(&mut self, key: &str) -> Option<usize> {
        let layout = self.layout()?;
        let typing = self.typing.as_ref()?;
        let cursor = typing.edit.cursor();
        let lines = layout.lines();
        // Where a line is cut without a break, its end is also the beginning of the next one.
        let number = lines
            .iter()
            .rposition(|line| line.range.start <= cursor)
            .unwrap_or(0);
        let line = &lines[number];
        let next = match key {
            "home" => return Some(line.range.start),
            "end" => return Some(line.last),
            "up" => number.checked_sub(1),
            _ => Some(number + 1),
        };
        let ([x, _], _) = layout.caret(cursor).ok()?;
        let goal = typing.goal.unwrap_or(x);
        let Some(next) = next.and_then(|next| lines.get(next)) else {
            // There is no other line: as everywhere, it goes to the end of the text.
            return Some(if key == "up" {
                0
            } else {
                typing.edit.text().len()
            });
        };
        let ([_, top], height) = layout.caret(next.range.start).ok()?;
        let position = layout.at([goal, top + height / 2.0]).ok()?;
        if let Some(typing) = &mut self.typing {
            typing.goal = Some(goal);
        }
        Some(position)
    }

    /// While a text is written, every key is for it (FR-45/AC-2).
    pub(super) fn press_typing_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keys = event.keystroke.modifiers;
        if keys.alt || keys.platform {
            return;
        }
        let needs_places = match event.keystroke.key.as_str() {
            "up" | "down" => true,
            "home" | "end" => !keys.control,
            "left" | "right" | "pageup" | "pagedown" | "backspace" | "delete" | "enter"
            | "escape" => false,
            "a" | "c" | "x" | "v" if keys.control => false,
            _ => return,
        };
        cx.stop_propagation();
        window.prevent_default();
        let event = event.clone();
        self.in_turn(needs_places, window, cx, move |this, window, cx| {
            this.do_typing_key(&event, window, cx);
        });
    }

    fn do_typing_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let Some(typing) = &self.typing else {
            // The text was ended by a key before this one, which was still waiting.
            return match key {
                // It was for the dialog, which is about to open.
                _ if self.is_ended_by_save => {}
                "enter" => self.accept(window, cx),
                _ => self.press_object_key(event, window, cx),
            };
        };
        let is_lost = typing.is_lost;
        let is_word = event.keystroke.modifiers.control;
        let selecting = event.keystroke.modifiers.shift;
        let go = |motion: Motion| move |edit: &mut TextEdit| edit.move_by(motion, selecting);
        match key {
            "up" | "down" => {
                let position = self.position_after(key);
                let to = position
                    .map(|position| move |edit: &mut TextEdit| edit.move_to(position, selecting));
                self.take_cursor(to, cx);
            }
            "home" | "end" if !is_word => {
                self.forget_goal();
                let position = self.position_after(key);
                let to = position
                    .map(|position| move |edit: &mut TextEdit| edit.move_to(position, selecting));
                self.take_cursor(to, cx);
            }
            "home" | "pageup" => {
                self.forget_goal();
                self.take_cursor(Some(go(Motion::Start)), cx);
            }
            "end" | "pagedown" => {
                self.forget_goal();
                self.take_cursor(Some(go(Motion::End)), cx);
            }
            "a" => {
                self.forget_goal();
                self.take_cursor(Some(TextEdit::select_all), cx);
            }
            "left" | "right" => {
                self.forget_goal();
                let motion = match (key, is_word) {
                    ("left", false) => Motion::Left,
                    ("left", true) => Motion::WordLeft,
                    (_, false) => Motion::Right,
                    (_, true) => Motion::WordRight,
                };
                self.move_cursor(go(motion), cx);
            }
            // Nobody knows what it would be.
            "backspace" | "delete" | "c" | "x" if is_lost => {}
            "backspace" | "delete" => {
                let motion = match (key, is_word) {
                    ("backspace", false) => Motion::Left,
                    ("backspace", true) => Motion::WordLeft,
                    (_, false) => Motion::Right,
                    (_, true) => Motion::WordRight,
                };
                self.write(Did::Deleted, |edit| edit.delete(motion), cx);
            }
            "enter" => self.write(Did::Other, |edit| edit.replace(None, "\n"), cx),
            "escape" => {
                self.is_ended_by_save = false;
                self.stop_typing(cx);
                window.focus(&self.home(), cx);
            }
            "c" | "x" => {
                let selected = typing.edit.selected().to_owned();
                if !selected.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(selected));
                    if key == "x" {
                        self.write(Did::Other, |edit| edit.replace(None, ""), cx);
                    }
                }
            }
            // What was copied just before is there by now.
            "v" => {
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                if let Some(text) = text.filter(|text| !text.is_empty()) {
                    self.write(Did::Other, |edit| edit.replace(None, &text), cx);
                }
            }
            _ => {}
        }
    }

    /// The cursor, what is selected and what an input method is still composing, from the corner of the text. While it is not
    /// known where the letters are, they stay where they were, as the picture does.
    pub(super) fn typing_marks(&self) -> Option<TypingMarks> {
        self.typing.as_ref()?.marks.clone()
    }

    fn mark_typing(&mut self) {
        let Some((layout, typing)) = self.layout().zip(self.typing.as_ref()) else {
            return;
        };
        let selection = typing.edit.selection();
        let caret = selection
            .is_empty()
            .then(|| layout.caret(typing.edit.cursor()));
        let marked = typing.edit.marked().unwrap_or(0..0);
        let marks = TypingMarks {
            caret: caret.and_then(Result::ok),
            selected: layout.areas(selection).unwrap_or_default(),
            composed: layout.areas(marked).unwrap_or_default(),
        };
        if let Some(typing) = &mut self.typing {
            typing.marks = Some(marks);
        }
    }

    /// From a text to the stage, in real pixels.
    pub(super) fn to_stage(&self, object: &Object) -> Affine {
        let zoom = self.viewport.zoom();
        object
            .placement
            .then(&self.session.view())
            .then(&Affine::scale([zoom; 2]))
            .then(&Affine::shift(self.viewport.on_stage([0.0; 2])))
    }

    /// The point of the text that is at a point of the window.
    pub(super) fn in_text(&self, at: Point<Pixels>, scale: f32) -> Option<[f64; 2]> {
        let typing = self.typing.as_ref()?;
        let at = self.on_stage(at, scale);
        Some(self.to_stage(&typing.object).inverse().apply(at))
    }

    fn bytes_of(&self, range: Range<usize>) -> Range<usize> {
        let edit = self.typing.as_ref().map(|typing| &typing.edit);
        edit.map_or(0..0, |edit| {
            edit.from_utf16(range.start)..edit.from_utf16(range.end)
        })
    }

    fn units_of(&self, range: Range<usize>) -> Range<usize> {
        let edit = self.typing.as_ref().map(|typing| &typing.edit);
        edit.map_or(0..0, |edit| {
            edit.to_utf16(range.start)..edit.to_utf16(range.end)
        })
    }
}

#[derive(Clone, Default)]
pub(super) struct TypingMarks {
    /// Its top and how high it is. Nothing while something is selected.
    pub(super) caret: Option<([f64; 2], f64)>,
    /// Left, top, width and height of each piece.
    pub(super) selected: Vec<[f64; 4]>,
    pub(super) composed: Vec<[f64; 4]>,
}

impl EntityInputHandler for ImageEditor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.bytes_of(range);
        *adjusted = Some(self.units_of(range.clone()));
        let text = self.typing.as_ref()?.edit.text();
        text.get(range).map(str::to_owned)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let edit = &self.typing.as_ref()?.edit;
        Some(UTF16Selection {
            range: self.units_of(edit.selection()),
            reversed: edit.is_reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let marked = self.typing.as_ref()?.edit.marked()?;
        Some(self.units_of(marked))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.in_turn(false, window, cx, |this, _, cx| {
            if let Some(typing) = &mut this.typing {
                typing.edit.unmark();
                this.mark_typing();
                cx.notify();
            }
        });
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.to_owned();
        self.in_turn(false, window, cx, move |this, _, cx| {
            let range = range.map(|range| this.bytes_of(range));
            let did = Did::Wrote {
                is_word_over: text.ends_with(char::is_whitespace),
            };
            this.write(did, |edit| edit.replace(range, &text), cx);
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.to_owned();
        self.in_turn(false, window, cx, move |this, _, cx| {
            let range = range.map(|range| this.bytes_of(range));
            let inside = TextEdit::with_lines(&text);
            let selection =
                selection.map(|range| inside.from_utf16(range.start)..inside.from_utf16(range.end));
            let did = Did::Wrote {
                is_word_over: false,
            };
            this.write(did, |edit| edit.compose(range, &text, selection), cx);
        });
    }

    /// Where the window of an input method goes.
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let start = self.bytes_of(range).start;
        let known = self.layout().and_then(|layout| layout.caret(start).ok());
        let last = || self.typing_marks().and_then(|marks| marks.caret);
        let ([x, y], height) = known.or_else(last)?;
        let place = self.to_stage(&self.typing.as_ref()?.object);
        let scale = f64::from(window.scale_factor());
        let ends = [[x, y], [x, y + height]].map(|end| {
            let [x, y] = place.apply(end).map(|side| px((side / scale) as f32));
            self.place.origin + point(x, y)
        });
        let first = point(ends[0].x.min(ends[1].x), ends[0].y.min(ends[1].y));
        let last = point(ends[0].x.max(ends[1].x), ends[0].y.max(ends[1].y));
        Some(Bounds::from_corners(first, last))
    }

    fn character_index_for_point(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let at = self.in_text(at, window.scale_factor())?;
        let position = self.layout()?.at(at).ok()?;
        Some(self.units_of(position..position).start)
    }
}

#[cfg(test)]
mod tests {
    use super::common;

    #[test]
    fn what_two_texts_have_in_common() {
        assert_eq!(common("Ñandú", "Ñandubay"), 5);
        assert_eq!(common("", "a"), 0);
        assert_eq!(common("ab", "ab"), 2);
        assert_eq!(common("ñ", "n"), 0);
    }
}
