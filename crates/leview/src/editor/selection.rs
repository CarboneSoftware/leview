//! What the pointer and the keyboard do to the strokes, texts, shapes and hidden areas, and what is drawn around the one that is selected
//! (FR-11/AC-4). Design: `image-editor-selected-*`, `image-editor-text-*` and `image-editor-pixelate-*`.
//!
//! A click selects what is seen there, with any of their tools. Dragging the selected one moves it. Dragging from
//! anywhere else draws another one, also over the others.

use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, Div, ElementId, ElementInputHandler,
    FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, Modifiers, ModifiersChangedEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, PathBuilder, Pixels, Point, Rgba,
    Role, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, point, px,
};
use leview_core::edit::{Affine, Figure, Handle, Kind, Object};

use super::ImageEditor;
use super::session::{Session, Tool};
use super::stage::{DARK, Drag, HANDLE, NUDGE, WHITE, cursor, grip_of, over_picture};
use crate::i18n::{t, t_with};
use crate::ui::focus::{CONTROL, TabOrder, WRITING, focus_handle, focus_ring};
use crate::ui::tokens::{Theme, colour, radius, space};

/// The key context of a text that is written on the picture.
const TYPING: &str = WRITING;
/// The sides of the handles at the ends of a line, and how much of black there is around them and around the frame.
const END: f32 = 14.0;
const SHADE: f32 = 0.6;
const SHADE_WIDTH: f32 = 2.0;
/// From an object to its frame, which would hide a thin outline.
const GAP: f64 = 5.0;
/// From the frame to the handle that turns it.
const TURN_REACH: f64 = 28.0;
/// How far from a line the pointer still takes it, and how far it goes before something is drawn.
const NEAR: f64 = 6.0;
const STILL: f32 = 3.0;
/// A side with less room than this has no handle in its middle.
const MIDDLE_ROOM: f64 = 36.0;
/// What Alt with an arrow turns, in degrees.
const TURN_STEP: f64 = 1.0;
/// What is put without the pointer has this part of what is seen.
const NEW_PART: f64 = 0.25;
const SELECTION: f32 = 0.4;
const CARET: f32 = 2.0;

/// Something of an object that can be taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Grip {
    /// All of it, to move it.
    Body,
    Side(Handle),
    /// One end of a line.
    End(usize),
    Turn,
}

/// A line over the picture. Points are in real pixels of the stage, and its width in design pixels.
pub(super) struct Ink {
    points: Vec<[f64; 2]>,
    /// Without one, it is filled.
    width: Option<f32>,
    colour: Rgba,
}

/// The eight handles of a frame, with those of the corners first.
const SIDES: [(&str, Handle); 8] = [
    (
        "object-top-left",
        Handle {
            across: -1,
            down: -1,
        },
    ),
    (
        "object-top-right",
        Handle {
            across: 1,
            down: -1,
        },
    ),
    ("object-bottom-right", Handle { across: 1, down: 1 }),
    (
        "object-bottom-left",
        Handle {
            across: -1,
            down: 1,
        },
    ),
    (
        "object-top",
        Handle {
            across: 0,
            down: -1,
        },
    ),
    ("object-right", Handle { across: 1, down: 0 }),
    ("object-bottom", Handle { across: 0, down: 1 }),
    (
        "object-left",
        Handle {
            across: -1,
            down: 0,
        },
    ),
];

/// The key of the name of an object.
pub(super) fn name_of(kind: &Kind) -> &'static str {
    match kind {
        Kind::Stroke(_) => "edit-stroke",
        Kind::Text(_) => "edit-text",
        Kind::Shape(shape) => figure_name(shape.figure),
        Kind::Pixelate(_) => "edit-area",
    }
}

/// The key of what its keys do.
pub(super) fn help_of(kind: &Kind) -> &'static str {
    match kind {
        Kind::Pixelate(_) => "edit-area-help",
        kind if kind.has_ends() => "edit-line-help",
        _ => "edit-object-help",
    }
}

pub(super) fn figure_name(figure: Figure) -> &'static str {
    match figure {
        Figure::Rectangle => "edit-rectangle",
        Figure::Ellipse => "edit-ellipse",
        Figure::Triangle => "edit-triangle",
        Figure::Line => "edit-line",
        Figure::Arrow => "edit-arrow",
    }
}

fn distance(one: [f64; 2], other: [f64; 2]) -> f64 {
    (one[0] - other[0]).hypot(one[1] - other[1])
}

/// Whether the pointer has moved so little that it is only a click.
fn is_still(from: Point<Pixels>, to: Point<Pixels>) -> bool {
    let by = to - from;
    f32::from(by.x).hypot(f32::from(by.y)) < STILL
}

/// The pointer for something that is pulled along that line of the screen.
fn cursor_along([x, y]: [f64; 2]) -> CursorStyle {
    let eighths = (y.atan2(x).to_degrees() / 45.0).round() as i32;
    let handle = match eighths.rem_euclid(4) {
        0 => Handle { across: 1, down: 0 },
        1 => Handle { across: 1, down: 1 },
        2 => Handle { across: 0, down: 1 },
        _ => Handle {
            across: 1,
            down: -1,
        },
    };
    cursor(handle)
}

impl ImageEditor {
    /// A point of the window in real pixels of the stage.
    pub(super) fn on_stage(&self, at: Point<Pixels>, scale: f32) -> [f64; 2] {
        let at = at - self.place.origin;
        [at.x, at.y].map(|side| f64::from(f32::from(side) * scale))
    }

    /// The same in what is on screen, at 100 %.
    fn on_picture(&self, at: Point<Pixels>, scale: f32) -> [f64; 2] {
        self.viewport.from_stage(self.on_stage(at, scale))
    }

    /// The object that has a frame: the one that is written, or the selected one.
    fn active(&self) -> Option<&Object> {
        let typing = self.typing.as_ref().map(|typing| &typing.object);
        typing.or_else(|| self.session.selected())
    }

    /// What has the keyboard when nothing else has it.
    pub fn home(&self) -> FocusHandle {
        if let Some(typing) = &self.typing {
            return typing.focus.clone();
        }
        let selected = self.session.selected();
        let focus = selected.and_then(|object| self.objects.get(&object.id));
        focus.unwrap_or(&self.focus).clone()
    }

    /// Each object has its focus. Tab goes through them without selecting them, because the tool would change.
    pub(super) fn follow_objects(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<_> = self
            .session
            .objects()
            .iter()
            .map(|object| object.id)
            .collect();
        self.objects.retain(|id, _| ids.contains(id));
        for id in &ids {
            let new = || cx.focus_handle().tab_stop(true);
            self.objects.entry(*id).or_insert_with(new);
        }
    }

    /// The object that has the keyboard, which may not be the selected one.
    pub(super) fn focused_object(&self, window: &Window) -> Option<u32> {
        let mut objects = self.objects.iter();
        objects
            .find(|(_, focus)| focus.is_focused(window))
            .map(|(id, _)| *id)
    }

    /// The first key for an object that has the keyboard selects it. It says whether it was not selected before.
    fn select_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let focused = self.focused_object(window);
        let selected = self.session.selected().map(|object| object.id);
        let is_new = focused.is_some() && focused != selected;
        if is_new {
            self.select(focused, window, cx);
        }
        is_new
    }

    pub(super) fn select(&mut self, id: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        self.session.select(id);
        self.is_picking = false;
        // One that has just been drawn has no focus until the next frame.
        if let Some(id) = id {
            let new = || cx.focus_handle().tab_stop(true);
            self.objects.entry(id).or_insert_with(new);
        }
        let home = self.home();
        window.focus(&home, cx);
        cx.notify();
    }

    fn near(&self, scale: f32) -> f64 {
        NEAR * f64::from(scale) / self.viewport.zoom()
    }

    /// The first button goes down over the picture, with a tool that puts something over it.
    pub(super) fn press_picture(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scale = window.scale_factor();
        let at = self.on_picture(event.position, scale);
        if let Some(inside) = self.in_text(event.position, scale)
            && let Some(typing) = &self.typing
        {
            let [left, top, right, bottom] = typing.object.kind.area();
            let is_inside =
                (left..=right).contains(&inside[0]) && (top..=bottom).contains(&inside[1]);
            if is_inside {
                let focus = typing.focus.clone();
                window.focus(&focus, cx);
                match event.click_count {
                    1 => {
                        self.put_cursor(inside, event.modifiers.shift, window, cx);
                        self.drag = Some(Drag::Letters);
                        self.pointer = event.position;
                    }
                    clicks => self.select_around(inside, clicks == 2, window, cx),
                }
                return;
            }
        }
        self.stop_typing(cx);
        let near = self.near(scale);
        let there = self.session.object_at(at, near);
        let there = there.and_then(|id| self.session.object(id)).cloned();
        if event.click_count == 2
            && let Some(object) = there
                .clone()
                .filter(|object| matches!(object.kind, Kind::Text(_)))
        {
            // FR-14/AC-3.
            let inside = self
                .to_stage(&object)
                .inverse()
                .apply(self.on_stage(event.position, scale));
            return self.begin_typing(object, Some(inside), window, cx);
        }
        let back = self.session.view().inverse().apply(at);
        let selected = self.session.selected().cloned();
        if let Some(object) = selected.filter(|object| object.is_at(back, near)) {
            return self.take_object(Grip::Body, object, event.position, window, cx);
        }
        if self.session.tool() != Tool::Text {
            self.pointer = event.position;
            self.drag = Some(Drag::Press {
                from: event.position,
                there: there.map(|object| object.id),
            });
            return cx.notify();
        }
        // Over a solid shape there is room to write.
        let is_solid =
            |object: &Object| matches!(object.kind, Kind::Shape(shape) if shape.is_solid);
        match there.filter(|object| !is_solid(object)) {
            Some(object) => {
                self.select(Some(object.id), window, cx);
                self.take_object(Grip::Body, object, event.position, window, cx);
            }
            // Until the fonts are ready, nobody could see it.
            None if self.canvas.is_some() => {
                let text = self.session.new_text(at);
                self.begin_typing(text, None, window, cx);
            }
            None => {}
        }
    }

    fn take_object(
        &mut self,
        grip: Grip,
        start: Object,
        from: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.session.settle();
        self.pointer = from;
        self.drag = Some(Drag::Object {
            grip,
            start,
            from: self.on_picture(from, window.scale_factor()),
            still: Some(from),
        });
        let home = self.home();
        window.focus(&home, cx);
        cx.notify();
    }

    /// The pointer moves with something taken: an object, a new one or the letters of a text.
    pub(super) fn drag_object(
        &mut self,
        drag: Drag,
        at: Point<Pixels>,
        keys: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scale = window.scale_factor();
        let to = self.on_picture(at, scale);
        // How far from the last point another one says something new: a pixel of the screen.
        let step = 1.0 / self.viewport.zoom();
        match drag {
            Drag::Press { from, .. } => {
                if is_still(from, at) {
                    return;
                }
                let from = self.on_picture(from, scale);
                let mut id = 0;
                self.act(
                    |session| {
                        id = match session.tool() {
                            Tool::Draw => session.begin_stroke(from),
                            Tool::Pixelate => session.begin_area(from),
                            _ => session.begin_shape(from),
                        };
                        session.draw_to(id, to, step, keys.shift);
                    },
                    cx,
                );
                self.drag = Some(Drag::New { id, last: at });
            }
            Drag::New { id, .. } => {
                self.drag = Some(Drag::New { id, last: at });
                self.act(|session| session.draw_to(id, to, step, keys.shift), cx);
            }
            Drag::Letters => {
                if let Some(at) = self.in_text(at, scale) {
                    self.put_cursor(at, true, window, cx);
                }
            }
            Drag::Object {
                still: Some(from), ..
            } if is_still(from, at) => {}
            Drag::Object {
                grip, start, from, ..
            } => {
                if let Some(Drag::Object { still, .. }) = &mut self.drag {
                    *still = None;
                }
                let by = [0, 1].map(|axis| to[axis] - from[axis]);
                let view = self.session.view();
                self.act(
                    |session| match grip {
                        Grip::Body => session.move_object(&start, by),
                        Grip::Side(handle) => {
                            session.pull_object(&start, handle, by, keys.shift);
                        }
                        Grip::End(end) => {
                            // The pointer may have taken it beside its middle.
                            if let Some(ends) = start.ends() {
                                let place = view.apply(ends[end]);
                                let to = [0, 1].map(|axis| place[axis] + by[axis]);
                                session.move_end(&start, end, to, keys.shift);
                            }
                        }
                        Grip::Turn => {
                            let corners = start.frame().map(|corner| view.apply(corner));
                            let middle = [0, 1]
                                .map(|axis| f64::midpoint(corners[0][axis], corners[2][axis]));
                            let angle = |at: [f64; 2]| (at[1] - middle[1]).atan2(at[0] - middle[0]);
                            session.turn_object(&start, angle(to) - angle(from), keys.shift);
                        }
                    },
                    cx,
                );
            }
            Drag::Picture(_) | Drag::Frame { .. } => {}
        }
    }

    /// The button has gone up.
    pub(super) fn drop_object(&mut self, drag: &Drag, window: &mut Window, cx: &mut Context<Self>) {
        match *drag {
            Drag::Press {
                there: Some(id), ..
            } => self.select(Some(id), window, cx),
            Drag::Press { from, there: None } => {
                if self.session.tool() == Tool::Draw && self.session.selected().is_none() {
                    // A dot, such as that of an i.
                    let at = self.on_picture(from, window.scale_factor());
                    self.act(
                        |session| {
                            session.begin_stroke(at);
                            session.settle();
                        },
                        cx,
                    );
                }
                self.select(None, window, cx);
            }
            // The next stroke may begin over this one, and so it is not selected.
            Drag::New { id, .. } => {
                let id = (self.session.tool() != Tool::Draw).then_some(id);
                self.select(id, window, cx);
            }
            _ => {}
        }
    }

    /// Shift goes down or up while a shape or an area is drawn.
    pub(super) fn change_keys(
        &mut self,
        event: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Drag::New { id, last }) = self.drag
            && matches!(self.session.tool(), Tool::Shapes | Tool::Pixelate)
        {
            let drag = Drag::New { id, last };
            self.drag_object(drag, last, event.modifiers, window, cx);
        }
    }

    /// Enter selects the object that has the keyboard, and then writes in it if it is a text. Without a selected object, it
    /// puts a new one in the middle of what is seen.
    pub(super) fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.select_focused(window, cx) {
            return;
        }
        if let Some(object) = self.session.selected().cloned() {
            if matches!(object.kind, Kind::Text(_)) {
                self.begin_typing(object, None, window, cx);
            }
            return;
        }
        let middle = self.viewport.from_stage(self.viewport.middle());
        match self.session.tool() {
            Tool::Text if self.canvas.is_some() => {
                let text = self.session.new_text(middle);
                self.begin_typing(text, None, window, cx);
            }
            tool @ (Tool::Shapes | Tool::Pixelate) => {
                let stage = self.viewport.stage().map(f64::from);
                let half = stage[0].min(stage[1]) * NEW_PART / 2.0 / self.viewport.zoom();
                let ends = [-half, half].map(|by| [middle[0] + by * 1.5, middle[1] + by]);
                let mut id = 0;
                self.act(
                    |session| {
                        id = if tool == Tool::Pixelate {
                            session.begin_area(ends[0])
                        } else {
                            session.begin_shape(ends[0])
                        };
                        session.draw_to(id, ends[1], 0.0, false);
                    },
                    cx,
                );
                self.select(Some(id), window, cx);
            }
            _ => {}
        }
    }

    /// The keys of the selected object. Those of a control that has the keyboard are for the control.
    pub(super) fn press_object_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_of_a_control = window
            .context_stack()
            .iter()
            .any(|context| context.contains(CONTROL));
        let keys = event.keystroke.modifiers;
        if self.typing.is_some() || is_of_a_control || keys.control || keys.platform {
            return;
        }
        let key = event.keystroke.key.as_str();
        let is_for_objects = [
            "left",
            "right",
            "up",
            "down",
            "delete",
            "backspace",
            "space",
        ];
        if is_for_objects.contains(&key) {
            self.select_focused(window, cx);
        }
        let Some(object) = self.session.selected().cloned() else {
            return;
        };
        let towards = match key {
            "left" => [-1.0, 0.0],
            "right" => [1.0, 0.0],
            "up" => [0.0, -1.0],
            "down" => [0.0, 1.0],
            "delete" | "backspace" if !keys.modified() => {
                cx.stop_propagation();
                return self.delete_object(window, cx);
            }
            "escape" if !keys.modified() => {
                cx.stop_propagation();
                return self.select(None, window, cx);
            }
            _ => return,
        };
        cx.stop_propagation();
        // Holding a key down is one step, and pressing it again is another one.
        if !event.is_held {
            self.session.settle();
        }
        let step = NUDGE * f64::from(window.scale_factor()) / self.viewport.zoom();
        let by = towards.map(|side: f64| side * step.round().max(1.0));
        if keys.alt {
            let angle = (towards[0] * TURN_STEP).to_radians();
            if angle != 0.0 && object.kind.can_turn() {
                self.act(|session| session.turn_object(&object, angle, false), cx);
            }
        } else if keys.shift {
            self.act(|session| stretch(session, &object, by), cx);
        } else {
            self.act(|session| session.move_object(&object, by), cx);
        }
    }

    pub(super) fn delete_object(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        self.stop_typing(cx);
        self.act(Session::delete_selected, cx);
        self.select(None, window, cx);
    }

    /// The handles of an object, with their places on the stage in real pixels.
    fn grips(&self, object: &Object, scale: f64) -> Vec<(&'static str, Grip, [f64; 2])> {
        let place = self.to_stage(object);
        if let Kind::Shape(shape) = &object.kind
            && object.kind.has_ends()
        {
            let [start, end] = shape.ends.map(|end| place.apply(end));
            return vec![
                ("object-start", Grip::End(0), start),
                ("object-end", Grip::End(1), end),
            ];
        }
        let [left, top, right, bottom] = self.framed(object, scale);
        let at = |handle: Handle| {
            let along = |towards: i8, first: f64, last: f64| match towards {
                -1 => first,
                0 => f64::midpoint(first, last),
                _ => last,
            };
            place.apply([
                along(handle.across, left, right),
                along(handle.down, top, bottom),
            ])
        };
        let zoom = self.viewport.zoom();
        let room = [right - left, bottom - top].map(|side| side * zoom / scale);
        let mut grips: Vec<_> = SIDES
            .iter()
            .filter(|(_, handle)| {
                (handle.across != 0 || room[0] >= MIDDLE_ROOM)
                    && (handle.down != 0 || room[1] >= MIDDLE_ROOM)
            })
            .map(|(id, handle)| (*id, Grip::Side(*handle), at(*handle)))
            .collect();
        if self.typing.is_none() && object.kind.can_turn() {
            let [_, end] = self.turn_line(object, &place, scale);
            grips.push(("object-turn", Grip::Turn, end));
        }
        grips
    }

    /// Where the frame of an object is in its own space.
    fn framed(&self, object: &Object, scale: f64) -> [f64; 4] {
        // The user has to see exactly what an area hides.
        let gap = match object.kind {
            Kind::Pixelate(_) => 0.0,
            _ => GAP * scale / self.viewport.zoom(),
        };
        let [left, top, right, bottom] = object.kind.area();
        [left - gap, top - gap, right + gap, bottom + gap]
    }

    /// From the frame to the handle that turns it, which is over it, or under it if there is no room.
    fn turn_line(&self, object: &Object, place: &Affine, scale: f64) -> [[f64; 2]; 2] {
        let [left, top, right, bottom] = self.framed(object, scale);
        let middle = f64::midpoint(left, right);
        let stage = self.viewport.stage().map(f64::from);
        let line = |side: f64, up: f64| {
            let from = place.apply([middle, side]);
            let away = place.apply([middle, side + up]);
            let part = TURN_REACH * scale / distance(from, away).max(1e-9);
            [
                from,
                [0, 1].map(|axis| from[axis] + (away[axis] - from[axis]) * part),
            ]
        };
        let over = line(top, -1.0);
        let is_seen = (0..2).all(|axis| (0.0..=stage[axis]).contains(&over[1][axis]));
        if is_seen { over } else { line(bottom, 1.0) }
    }

    /// The frame, the cursor and what is selected of a text, from the lowest to the highest line.
    pub(super) fn inks(&self, scale: f32, cx: &App) -> Vec<Ink> {
        if !self.session.tool().has_objects() {
            return Vec::new();
        }
        let Some(object) = self.active() else {
            return Vec::new();
        };
        let place = self.to_stage(object);
        let white = colour(WHITE);
        let shade = over_picture(0, SHADE);
        let mut inks = Vec::new();
        let mut line = |points: Vec<[f64; 2]>| {
            for (width, colour) in [(3.0, shade), (1.0, white)] {
                inks.push(Ink {
                    points: points.clone(),
                    width: Some(width),
                    colour,
                });
            }
        };
        if !object.kind.has_ends() {
            let [left, top, right, bottom] = self.framed(object, scale.into());
            let corners = [
                [left, top],
                [right, top],
                [right, bottom],
                [left, bottom],
                [left, top],
            ];
            line(corners.map(|corner| place.apply(corner)).to_vec());
            if self.typing.is_none() && object.kind.can_turn() {
                line(self.turn_line(object, &place, scale.into()).to_vec());
            }
        }
        let Some(marks) = self.typing_marks() else {
            return inks;
        };
        let box_of = |[left, top, width, height]: [f64; 4]| {
            let (right, bottom) = (left + width, top + height);
            [[left, top], [right, top], [right, bottom], [left, bottom]]
                .map(|corner| place.apply(corner))
                .to_vec()
        };
        let accent = Theme::of(cx).accent.fill;
        inks.extend(marks.selected.into_iter().map(|area| Ink {
            points: box_of(area),
            width: None,
            colour: Rgba {
                a: SELECTION,
                ..accent
            },
        }));
        let mut line = |points: Vec<[f64; 2]>, width: f32| {
            for (width, colour) in [(width + 2.0, shade), (width, white)] {
                inks.push(Ink {
                    points: points.clone(),
                    width: Some(width),
                    colour,
                });
            }
        };
        for [left, top, width, height] in marks.composed {
            let ends = [[left, top + height], [left + width, top + height]];
            line(ends.map(|end| place.apply(end)).to_vec(), 1.0);
        }
        if let Some(([x, y], height)) = marks.caret {
            let ends = [[x, y], [x, y + height]];
            line(ends.map(|end| place.apply(end)).to_vec(), CARET);
        }
        inks
    }

    /// Everything over the picture with these tools: what the pointer presses, each object for the keyboard, and the
    /// handles of the selected one.
    pub(super) fn objects_layer(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !self.session.tool().has_objects() {
            return Vec::new();
        }
        let scale = window.scale_factor();
        // Under what the pointer presses, which is the first one to know.
        let mut all = Vec::new();
        all.extend(self.desk(window, cx).map(IntoElement::into_any_element));
        let objects: Vec<_> = self.session.objects().to_vec();
        let typed = self.typing.as_ref().map(|typing| typing.object.id);
        for object in objects.iter().filter(|object| Some(object.id) != typed) {
            all.push(self.object(object, window, cx).into_any_element());
        }
        if self.typing.is_some() {
            all.extend(self.typed(window, cx).map(IntoElement::into_any_element));
        }
        all.push(self.surface(cx).into_any_element());
        let is_drawing = matches!(self.drag, Some(Drag::New { .. }));
        if let Some(object) = self.active().filter(|_| !is_drawing) {
            let [left, top, right, bottom] = self.framed(object, scale.into());
            let sides = [right - left, bottom - top]
                .map(|side| (side * self.viewport.zoom() / f64::from(scale)) as f32);
            let grip = if object.kind.has_ends() {
                grip_of([f32::MAX; 2])
            } else {
                grip_of(sides)
            };
            let has_letters =
                object.kind.area() != [0.0; 4] && self.session.object(object.id).is_some();
            if has_letters {
                let place = self.to_stage(object);
                for (id, taken, at) in self.grips(object, scale.into()) {
                    let handle = self.grip(id, taken, at, (object, &place), [grip, scale], cx);
                    all.push(handle.into_any_element());
                }
            }
        }
        all
    }

    /// Where the pointer draws, writes and selects.
    fn surface(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tool = self.session.tool();
        let pointer = match tool {
            _ if matches!(self.drag, Some(Drag::Picture(_))) => CursorStyle::ClosedHand,
            _ if self.is_over_object => CursorStyle::PointingHand,
            Tool::Text => CursorStyle::IBeam,
            _ => CursorStyle::Crosshair,
        };
        div()
            .id("edit-surface")
            .absolute()
            .inset_0()
            .cursor(pointer)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    let event = event.clone();
                    this.in_turn(false, window, cx, move |this, window, cx| {
                        this.press_picture(&event, window, cx);
                    });
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.look_under(event, window, cx);
            }))
    }

    /// Where Enter puts something in the middle of what is seen. Nothing can be drawn by hand without the pointer.
    fn desk(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let help = match self.session.tool() {
            Tool::Text => "edit-new-text-help",
            Tool::Shapes => "edit-new-shape-help",
            Tool::Pixelate => "edit-new-area-help",
            _ => return None,
        };
        let focus = focus_handle("edit-canvas", TabOrder::Content, window, cx);
        Some(
            div()
                .id("edit-canvas")
                .debug_selector(|| "edit-canvas".to_owned())
                .role(Role::Group)
                .accessibility_id("edit-canvas")
                .aria_label(t(cx, "edit-canvas"))
                .aria_description(t(cx, help))
                .track_focus(&focus)
                .absolute()
                .inset_0()
                .children(ring(&focus, -space::S4, window, cx)),
        )
    }

    /// The pointer says what it would take.
    fn look_under(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            return;
        }
        let scale = window.scale_factor();
        let at = self.on_picture(event.position, scale);
        let near = self.near(scale);
        let back = self.session.view().inverse().apply(at);
        let is_over = self.typing.is_none()
            && match self.session.selected() {
                Some(object) if object.is_at(back, near) => true,
                // With the other tools, dragging from there draws something else.
                _ => {
                    self.session.tool() == Tool::Text && self.session.object_at(at, near).is_some()
                }
            };
        if self.is_over_object != is_over {
            self.is_over_object = is_over;
            cx.notify();
        }
    }

    /// The rectangle around an object in the window, from the corner of the stage.
    fn bounds_of(&self, object: &Object, scale: f32) -> Bounds<Pixels> {
        let place = self.to_stage(object);
        let [left, top, right, bottom] = object.kind.area();
        let corners = [[left, top], [right, top], [right, bottom], [left, bottom]];
        let corners = corners.map(|corner| {
            place
                .apply(corner)
                .map(|side| (side / f64::from(scale)) as f32)
        });
        let least = |axis: usize| corners.iter().map(|at| at[axis]).fold(f32::MAX, f32::min);
        let most = |axis: usize| corners.iter().map(|at| at[axis]).fold(f32::MIN, f32::max);
        Bounds::from_corners(
            point(px(least(0)), px(least(1))),
            point(px(most(0)), px(most(1))),
        )
    }

    /// An object for the keyboard and for a screen reader. The pointer goes through it, because it takes only what is seen.
    fn object(
        &self,
        object: &Object,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let bounds = self.bounds_of(object, window.scale_factor());
        let name = self.name_of_object(object, cx);
        let is_selected = self
            .session
            .selected()
            .is_some_and(|one| one.id == object.id);
        let help = help_of(&object.kind);
        let focus = self.objects.get(&object.id).cloned();
        div()
            .absolute()
            .left(bounds.left())
            .top(bounds.top())
            .w(bounds.size.width)
            .h(bounds.size.height)
            .children(focus.map(|focus| {
                let ring = ring(&focus, space::S16, window, cx);
                div()
                    .id(ElementId::from(("object", object.id as usize)))
                    .role(Role::Group)
                    .accessibility_id(SharedString::from(format!("object-{}", object.id)))
                    .aria_label(name)
                    .aria_description(t(cx, help))
                    .aria_selected(is_selected)
                    .track_focus(&focus)
                    .absolute()
                    .inset_0()
                    .children(ring)
            }))
    }

    /// `Text: Lago Traful`, or only what it is.
    fn name_of_object(&self, object: &Object, cx: &App) -> SharedString {
        match &object.kind {
            Kind::Text(text) => t_with(
                cx,
                "edit-text-name",
                "text",
                text.content.replace('\n', " "),
            ),
            kind => t(cx, name_of(kind)),
        }
    }

    /// The text that is being written, where Windows writes.
    fn typed(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let typing = self.typing.as_ref()?;
        let bounds = self.bounds_of(&typing.object, window.scale_factor());
        let focus = typing.focus.clone();
        let this = cx.entity();
        let input = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, this), cx);
            },
        );
        Some(
            div()
                .id("edit-typing")
                .debug_selector(|| "edit-typing".to_owned())
                .role(Role::MultilineTextInput)
                .accessibility_id("edit-typing")
                .aria_label(t(cx, "edit-text"))
                .aria_value(typing.edit.text().to_owned())
                .track_focus(&typing.focus)
                .key_context(TYPING)
                .on_key_down(cx.listener(Self::press_typing_key))
                .absolute()
                .left(bounds.left())
                .top(bounds.top())
                .w(bounds.size.width)
                .h(bounds.size.height)
                .child(input.size_full()),
        )
    }

    fn grip(
        &self,
        id: &'static str,
        grip: Grip,
        at: [f64; 2],
        (object, place): (&Object, &Affine),
        [side, scale]: [f32; 2],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let [x, y] = at.map(|side| (side / f64::from(scale)) as f32);
        let pointer = match grip {
            Grip::Side(handle) => {
                let way = Affine {
                    shift: [0.0; 2],
                    ..*place
                };
                cursor_along(way.apply([handle.across.into(), handle.down.into()]))
            }
            Grip::End(_) => CursorStyle::Crosshair,
            Grip::Turn | Grip::Body => CursorStyle::PointingHand,
        };
        let is_round = !matches!(grip, Grip::Side(_));
        let face = if is_round { END } else { HANDLE };
        let start = object.clone();
        div()
            .id(id)
            .debug_selector(|| id.to_owned())
            .absolute()
            .left(px(x - side / 2.0))
            .top(px(y - side / 2.0))
            .size(px(side))
            .flex()
            .items_center()
            .justify_center()
            .cursor(pointer)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    let (id, from) = (start.id, event.position);
                    this.in_turn(false, window, cx, move |this, window, cx| {
                        // As it is now, and not as it was drawn.
                        if let Some(start) = this.session.object(id).cloned() {
                            this.take_object(grip, start, from, window, cx);
                        }
                    });
                }),
            )
            .child(knob(face, is_round))
    }
}

/// Changes the size of an object with an arrow: what the user sees at its right, or below, goes further or comes back.
fn stretch(session: &mut Session, object: &Object, by: [f64; 2]) {
    if let Some(ends) = object.ends() {
        let end = session.view().apply(ends[1]);
        let to = [0, 1].map(|axis| end[axis] + by[axis]);
        return session.move_end(object, 1, to, false);
    }
    let back = Affine {
        shift: [0.0; 2],
        ..object.placement.then(&session.view()).inverse()
    };
    // The side of the object that is there, which depends on how it is turned.
    let axis = usize::from(by[0] == 0.0);
    let mut towards = [0.0; 2];
    towards[axis] = 1.0;
    let [across, down] = back.apply(towards);
    let handle = if across.abs() >= down.abs() {
        Handle {
            across: across.signum() as i8,
            down: 0,
        }
    } else {
        Handle {
            across: 0,
            down: down.signum() as i8,
        }
    };
    // All of it goes along that side, also if it is a little turned.
    let own = [f64::from(handle.across), f64::from(handle.down)].map(|side| side * by[axis]);
    let forth = Affine {
        shift: [0.0; 2],
        ..back.inverse()
    };
    session.pull_object(object, handle, forth.apply(own), false);
}

/// A handle over the picture, white with a dark edge.
fn knob(side: f32, is_round: bool) -> Div {
    let knob = div()
        .relative()
        .flex_none()
        .size(px(side))
        .bg(colour(WHITE))
        .border_1()
        .border_color(colour(DARK));
    if !is_round {
        return knob;
    }
    knob.rounded(px(radius::FULL)).child(
        div()
            .absolute()
            .inset(px(-1.0 - SHADE_WIDTH))
            .rounded(px(radius::FULL))
            .border(px(SHADE_WIDTH))
            .border_color(over_picture(0, SHADE)),
    )
}

/// The ring of the keyboard over a picture, which has to be seen over any colour.
pub(super) fn ring(focus: &FocusHandle, outset: f32, window: &Window, cx: &App) -> Option<Div> {
    focus_ring(focus, outset, 0.0, window, cx).map(|ring| {
        if !window.last_input_was_keyboard() {
            return ring;
        }
        let edge = div().absolute().inset(px(-1.0 - space::S2)).border_1();
        ring.border_color(colour(WHITE))
            .child(edge.border_color(colour(DARK)))
    })
}

/// Draws the lines over the picture. `corner` is that of the stage, on whole real pixels.
pub(super) fn paint_inks(inks: &[Ink], corner: Point<Pixels>, scale: f32, window: &mut Window) {
    for ink in inks {
        let mut path = match ink.width {
            Some(width) => PathBuilder::stroke(px(width)),
            None => PathBuilder::fill(),
        };
        let points = ink.points.iter().map(|at| {
            let [x, y] = at.map(|side| px((side / f64::from(scale)) as f32));
            corner + point(x, y)
        });
        for (number, at) in points.enumerate() {
            if number == 0 {
                path.move_to(at);
            } else {
                path.line_to(at);
            }
        }
        if ink.width.is_none() {
            path.close();
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, ink.colour);
        }
    }
}
