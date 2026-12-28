//! The picture that is being edited, and what is drawn over it: the frame of the crop with its handles, and the grid that
//! helps to straighten. Everything over the picture has the same colours in both themes.

use gpui::prelude::FluentBuilder;
use gpui::{
    App, Bounds, ContentMask, Context, CursorStyle, DispatchPhase, FocusHandle, HitboxBehavior,
    InteractiveElement, IntoElement, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, PinchEvent, Pixels, Point, Rgba, Role,
    ScrollEvent, StatefulInteractiveElement, Styled, Window, canvas, div, fill, px,
};
use leview_core::edit::{Crop, Handle, Object, uncovered};
use leview_core::viewport::{Viewport, ZOOM_STEP};

use super::selection::{Grip, paint_inks, ring};
use super::session::{Session, Tool};
use super::{ImageEditor, Layer, tell_stage};
use crate::i18n::t;
use crate::ui::focus::{CONTROL, TabOrder, focus_handle};
use crate::ui::notice::notices;
use crate::ui::tokens::{CAPTION, StyledText, Theme, colour, radius, space};
use crate::viewer::image::{PAN, notches, real_pixels};
use crate::viewer::paint::{Drawn, Painted, around, on_screen};

pub(super) const WHITE: u32 = 0xFFFFFF;
pub(super) const DARK: u32 = 0x1A1A1A;
/// How much of black there is over what the crop leaves out.
const DIM: f32 = 0.6;
/// How much of white the lines inside the frame and those of the grid have.
const THIRDS: f32 = 0.6;
const GRID: f32 = 0.65;
/// Cells of the grid along the longest side.
const CELLS: f64 = 12.0;

pub(super) const HANDLE: f32 = 12.0;
/// The side of what answers to the pointer around a handle, and the least that it can be in a small frame.
const GRIP: f32 = 24.0;
const LEAST_GRIP: f32 = 8.0;
/// How far an arrow moves the frame, in design pixels of the screen. To be more exact, the user zooms in.
pub(super) const NUDGE: f64 = 8.0;
/// A lower frame has no room for its size.
const LABEL_ROOM: f32 = 64.0;

/// What the pointer is moving.
#[derive(Clone)]
pub(super) enum Drag {
    /// The picture, from the last place where the pointer was.
    Picture(Point<Pixels>),
    Frame {
        handle: Handle,
        /// The frame when it was taken, and where the pointer was.
        start: Crop,
        from: Point<Pixels>,
    },
    /// Nothing yet: it has gone down, maybe over an object.
    Press {
        from: Point<Pixels>,
        there: Option<u32>,
    },
    /// The object that is being drawn, and the last place of the pointer.
    New { id: u32, last: Point<Pixels> },
    /// An object, as it was when it was taken.
    Object {
        grip: Grip,
        start: Object,
        /// Where the pointer took it, in what is on screen at 100 %, so that the zoom can change meanwhile.
        from: [f64; 2],
        /// The same in the window, until the pointer has gone far enough to be more than a click.
        still: Option<Point<Pixels>>,
    },
    /// The end of what is selected in a text.
    Letters,
}

/// The handles with their identifiers, clockwise from the top left corner.
const HANDLES: [(&str, Handle); 8] = [
    (
        "crop-top-left",
        Handle {
            across: -1,
            down: -1,
        },
    ),
    (
        "crop-top",
        Handle {
            across: 0,
            down: -1,
        },
    ),
    (
        "crop-top-right",
        Handle {
            across: 1,
            down: -1,
        },
    ),
    ("crop-right", Handle { across: 1, down: 0 }),
    ("crop-bottom-right", Handle { across: 1, down: 1 }),
    ("crop-bottom", Handle { across: 0, down: 1 }),
    (
        "crop-bottom-left",
        Handle {
            across: -1,
            down: 1,
        },
    ),
    (
        "crop-left",
        Handle {
            across: -1,
            down: 0,
        },
    ),
];

pub(super) fn cursor(handle: Handle) -> CursorStyle {
    match (handle.across, handle.down) {
        (0, 0) => CursorStyle::OpenHand,
        (0, _) => CursorStyle::ResizeUpDown,
        (_, 0) => CursorStyle::ResizeLeftRight,
        (across, down) if across == down => CursorStyle::ResizeUpLeftDownRight,
        _ => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// The side of what answers to the pointer around a handle of a frame of this size.
pub(super) fn grip_of([width, height]: [f32; 2]) -> f32 {
    (width.min(height) / 3.0).clamp(LEAST_GRIP, GRIP)
}

pub(super) fn over_picture(value: u32, alpha: f32) -> Rgba {
    Rgba {
        a: alpha,
        ..colour(value)
    }
}

impl ImageEditor {
    /// Looks further to one side: `towards` is -1, 0 or 1 across and down.
    pub(super) fn pan(&mut self, towards: [f64; 2], cx: &mut Context<Self>) {
        let stage = self.viewport.stage();
        let by = [0, 1].map(|axis| -towards[axis] * PAN * f64::from(stage[axis]));
        if self.viewport.pan(by) {
            cx.notify();
        }
    }

    fn zoom_over(&mut self, times: f64, at: Point<Pixels>, scale: f32, cx: &mut Context<Self>) {
        let at = at - self.place.origin;
        let at = [at.x, at.y].map(|side| f64::from(f32::from(side) * scale));
        self.zoom(|view| view.zoom_by(times, at), cx);
    }

    fn turn_wheel(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<Self>) {
        let notches = notches(event);
        // Two fingers can also move only to one side.
        if notches != 0.0 {
            let times = ZOOM_STEP.powf(notches.into());
            self.zoom_over(times, event.position, window.scale_factor(), cx);
        }
    }

    fn take_picture(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.viewport.is_cut() {
            self.drag = Some(Drag::Picture(at));
            self.pointer = at;
            cx.notify();
        }
    }

    fn take_frame(&mut self, handle: Handle, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.session.settle();
        self.pointer = at;
        self.drag = Some(Drag::Frame {
            handle,
            start: self.session.frame(),
            from: at,
        });
        cx.notify();
    }

    fn move_pointer(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button.is_none() {
            self.let_go(window, cx);
        } else {
            self.drag_to(event.position, event.modifiers, window, cx);
        }
    }

    /// The button goes up. The last movement may not have arrived, so what is taken goes first to where that happens.
    fn release(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Without any movement it is only a click.
        if event.position != self.pointer {
            self.drag_to(event.position, event.modifiers, window, cx);
        }
        self.let_go(window, cx);
    }

    fn drag_to(
        &mut self,
        at: Point<Pixels>,
        keys: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.drag.clone() else {
            return;
        };
        self.pointer = at;
        let scale = window.scale_factor();
        let far = |from: Point<Pixels>| {
            let by = at - from;
            [by.x, by.y].map(|side| f64::from(f32::from(side) * scale))
        };
        match drag {
            Drag::Picture(from) => {
                self.drag = Some(Drag::Picture(at));
                if self.viewport.pan(far(from)) {
                    cx.notify();
                }
            }
            Drag::Frame {
                handle,
                start,
                from,
            } => {
                let by = far(from).map(|side| side / self.viewport.zoom());
                self.act(|session| session.pull(start, handle, by), cx);
            }
            drag => self.drag_object(drag, at, keys, window, cx),
        }
    }

    fn let_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            self.session.settle();
            self.drop_object(&drag, window, cx);
            cx.notify();
        }
    }

    /// The arrows move the frame, and with Shift they pull from its last corner.
    fn press_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = event.keystroke.modifiers;
        if keys.control || keys.alt || keys.platform {
            return;
        }
        let towards = match event.keystroke.key.as_str() {
            "left" => [-1.0, 0.0],
            "right" => [1.0, 0.0],
            "up" => [0.0, -1.0],
            "down" => [0.0, 1.0],
            "enter" if !keys.shift => {
                cx.stop_propagation();
                self.act(Session::apply, cx);
                // The frame that had the keyboard is gone.
                return window.focus(&self.focus, cx);
            }
            _ => return,
        };
        cx.stop_propagation();
        let step = NUDGE * f64::from(window.scale_factor()) / self.viewport.zoom();
        let by = towards.map(|side: f64| side * step.round().max(1.0));
        let handle = if !keys.shift {
            Handle::INSIDE
        } else if towards[0] != 0.0 {
            Handle { across: 1, down: 0 }
        } else {
            Handle { across: 0, down: 1 }
        };
        // Holding a key down is one step, and pressing it again is another one.
        if !event.is_held {
            self.session.settle();
        }
        self.act(|session| session.pull(session.frame(), handle, by), cx);
    }

    /// It is known where the stage is. It says whether it was somewhere else.
    fn set_place(&mut self, place: Bounds<Pixels>, window: &Window) -> bool {
        let before = (self.place, self.viewport.stage());
        self.place = place;
        self.viewport.set_stage(real_pixels(place.size, window));
        let stage = self.viewport.stage();
        if before.1 != stage {
            tell_stage(stage);
        }
        before != (self.place, stage)
    }

    /// The frame on the stage: left, top, width and height, on whole real pixels.
    fn frame_place(&self) -> [f64; 4] {
        let [left, top, width, height] = self.session.frame_on_screen();
        let [first, last] = [[left, top], [left + width, top + height]]
            .map(|corner| self.viewport.on_stage(corner).map(f64::round));
        [first[0], first[1], last[0] - first[0], last[1] - first[1]]
    }

    fn layers(&self) -> Drawn {
        let now = self.session.shown();
        let size = self.viewport.picture();
        let painted = |layer: &Layer| {
            // Until the new picture is drawn, the one before it stays where it was.
            let view = if layer.view.picture() == size {
                &self.viewport
            } else {
                &layer.view
            };
            Painted {
                pixels: layer.pixels.clone(),
                place: view.place(layer.drawing),
                out: layer.drawing.out,
                covers: self.covers(layer, view),
            }
        };
        let detail = self.detail.as_ref();
        let base = self.base.as_ref().filter(|base| {
            // Under a part of the new picture, one of another size would be in another place.
            let is_new = |detail: &Layer| detail.look == now;
            base.view.picture() == size || !detail.is_some_and(is_new)
        });
        let detail = detail.filter(|detail| {
            detail.look == now || base.is_some_and(|base| base.look == detail.look)
        });
        Drawn {
            base: base.map(painted),
            detail: detail.map(painted),
            is_transparent: self.info.has_alpha,
        }
    }

    /// What a drawing of before shows and a hidden area has to cover now. Until the new one is there, nobody can read it.
    pub(super) fn covers(&self, layer: &Layer, view: &Viewport) -> Vec<[[f64; 2]; 4]> {
        let (doc, shown) = &layer.look;
        let place = shown.of(&doc.geometry, [self.info.width, self.info.height]);
        // A pixel of the screen, so that nothing is seen at the edges.
        let covers = uncovered(self.session.objects(), &doc.objects, 1.0 / view.zoom());
        let on_stage = |corner| view.on_stage(place.affine.apply(corner));
        covers
            .into_iter()
            .map(|corners| corners.map(on_stage))
            .collect()
    }

    /// The lines over the picture, each one with its colour. In real pixels of the stage.
    fn lines(&self, line: f64) -> Vec<([f64; 4], Rgba)> {
        let across = |[left, top, width, height]: [f64; 4], part: f64, colour| {
            ([left + (width * part).round(), top, line, height], colour)
        };
        let down = |[left, top, width, height]: [f64; 4], part: f64, colour| {
            ([left, top + (height * part).round(), width, line], colour)
        };
        let around = |[left, top, width, height]: [f64; 4]| {
            let edge = colour(WHITE);
            [
                ([left - line, top - line, width + 2.0 * line, line], edge),
                ([left - line, top + height, width + 2.0 * line, line], edge),
                ([left - line, top, line, height], edge),
                ([left + width, top, line, height], edge),
            ]
        };
        if self.session.is_framing() {
            let frame = self.frame_place();
            let inside = over_picture(WHITE, THIRDS);
            let thirds = [1.0 / 3.0, 2.0 / 3.0];
            let inside = thirds
                .map(|part| [across(frame, part, inside), down(frame, part, inside)])
                .concat();
            return inside.into_iter().chain(around(frame)).collect();
        }
        if self.session.tool() == Tool::Rotate {
            let size = self.viewport.picture().map(f64::from);
            let [first, last] =
                [[0.0; 2], size].map(|corner| self.viewport.on_stage(corner).map(f64::round));
            let place = [first[0], first[1], last[0] - first[0], last[1] - first[1]];
            let white = over_picture(WHITE, GRID);
            let cell = place[2].max(place[3]) / CELLS;
            // From the middle, so that both sides are equal.
            let parts = |side: f64| {
                let count = (side / cell / 2.0).ceil() as i32;
                (-count..=count)
                    .map(move |number| 0.5 + f64::from(number) * cell / side)
                    // Those of the edges are apart.
                    .filter(|part| (0.001..0.999).contains(part))
            };
            let columns = parts(place[2]).map(|part| across(place, part, white));
            let rows = parts(place[3]).map(|part| down(place, part, white));
            return columns.chain(rows).chain(around(place)).collect();
        }
        Vec::new()
    }

    fn paint(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let drawn = self.layers();
        let scale = window.scale_factor();
        let lines = self.lines(f64::from(scale.round().max(1.0)));
        let frame = self.session.is_framing().then(|| self.frame_place());
        let inks = self.inks(scale, cx);
        let colours = Theme::of(cx).colours;
        let this = cx.weak_entity();
        let measured = this.clone();
        canvas(
            move |stage, window, cx| {
                let has_moved = measured.update(cx, |this, _| this.set_place(stage, window));
                if has_moved.unwrap_or(false) {
                    // It is known only now, so it is right in the next frame.
                    window.defer(cx, |window, _| window.refresh());
                }
                window.insert_hitbox(stage, HitboxBehavior::Normal)
            },
            move |stage, over, window, _| {
                let place = |place| on_screen(stage, scale, place);
                drawn.paint(stage, colours, window);
                if let (Some(frame), Some(base)) = (frame, &drawn.base) {
                    let whole = place(base.place).intersect(&stage);
                    for part in around(whole, Some(place(frame))) {
                        window.paint_quad(fill(part, over_picture(0, DIM)));
                    }
                }
                for (line, colour) in &lines {
                    window.paint_quad(fill(place(*line).intersect(&stage), *colour));
                }
                let corner = place([0.0; 4]).origin;
                let mask = Some(ContentMask { bounds: stage });
                window.with_content_mask(mask, |window| {
                    paint_inks(&inks, corner, scale, window);
                });

                let pinched = this.clone();
                window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && over.should_handle_scroll(window) {
                        let times = f64::from(1.0 + event.delta);
                        let at = event.position;
                        let _ = pinched.update(cx, |this, cx| {
                            this.in_turn(false, window, cx, move |this, _, cx| {
                                this.zoom_over(times, at, scale, cx);
                            });
                        });
                    }
                });
                let dragging = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let event = event.clone();
                        let _ = dragging.update(cx, |this, cx| {
                            this.in_turn(false, window, cx, move |this, window, cx| {
                                this.move_pointer(&event, window, cx);
                            });
                        });
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let event = event.clone();
                        let _ = this.update(cx, |this, cx| {
                            this.in_turn(false, window, cx, move |this, window, cx| {
                                this.release(&event, window, cx);
                            });
                        });
                    }
                });
            },
        )
        .size_full()
    }

    /// What answers to the pointer and to the keyboard over the picture while it is cropped.
    fn frame(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let scale = f64::from(window.scale_factor());
        let [left, top, width, height] = self.frame_place().map(|side| (side / scale) as f32);
        let focus = focus_handle("crop-frame", TabOrder::Content, window, cx);
        let ring = ring(&focus, 1.0 + space::S2, window, cx);
        let label = (self.session.has_moved_frame() && height >= LABEL_ROOM).then(|| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(space::S12))
                .flex()
                .justify_center()
                .child(
                    div()
                        .debug_selector(|| "crop-size".to_owned())
                        .flex_none()
                        .px(px(space::S8))
                        .py(px(space::S4))
                        .rounded(px(radius::CONTROL))
                        .bg(colour(DARK))
                        .text_color(colour(WHITE))
                        .text(CAPTION)
                        .tabular()
                        .whitespace_nowrap()
                        .child(self.size_text(cx)),
                )
        });
        let handles =
            HANDLES.map(|(id, handle)| self.handle(id, handle, [width, height], &focus, cx));
        let is_moving = matches!(
            self.drag,
            Some(Drag::Frame {
                handle: Handle::INSIDE,
                ..
            })
        );
        div()
            .id("crop-frame")
            .debug_selector(|| "crop-frame".to_owned())
            .role(Role::Group)
            .accessibility_id("crop-frame")
            .aria_label(t(cx, "edit-frame"))
            .aria_description(t(cx, "edit-frame-help"))
            .track_focus(&focus)
            .key_context(CONTROL)
            .on_key_down(cx.listener(Self::press_key))
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .cursor(if is_moving {
                CursorStyle::ClosedHand
            } else {
                cursor(Handle::INSIDE)
            })
            .on_mouse_down(MouseButton::Left, Self::take(Handle::INSIDE, &focus, cx))
            .children(ring)
            .children(label)
            .children(handles)
    }

    /// `focus` is that of the frame, whose arrows go on from where the pointer leaves it.
    fn take(
        handle: Handle,
        focus: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        let focus = focus.clone();
        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            // What is behind would move as well.
            cx.stop_propagation();
            window.focus(&focus, cx);
            this.take_frame(handle, event.position, cx);
        })
    }

    /// One of the handles of a frame of this size. Those of the sides can be taken along all of the side.
    fn handle(
        &self,
        id: &'static str,
        handle: Handle,
        [width, height]: [f32; 2],
        focus: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let grip = grip_of([width, height]);
        // The start and the length of what answers to the pointer along a side.
        let along = |edge: i8, side: f32| match edge {
            -1 => (-grip / 2.0, grip),
            1 => (side - grip / 2.0, grip),
            _ => (grip / 2.0, (side - grip).max(0.0)),
        };
        let (left, across) = along(handle.across, width);
        let (top, down) = along(handle.down, height);
        div()
            .id(id)
            .debug_selector(|| id.to_owned())
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(across))
            .h(px(down))
            .flex()
            .items_center()
            .justify_center()
            .cursor(cursor(handle))
            .on_mouse_down(MouseButton::Left, Self::take(handle, focus, cx))
            .child(
                div()
                    .flex_none()
                    .size(px(HANDLE))
                    .bg(colour(WHITE))
                    .border_1()
                    .border_color(colour(DARK)),
            )
    }

    /// The part of the window with the picture.
    pub(super) fn stage(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let frame = self
            .session
            .is_framing()
            .then(|| self.frame(window, cx).into_any_element());
        let theme = Theme::of(cx);
        let preparing = (self.is_slow && self.canvas.is_none()).then(|| {
            let text = t(cx, "save-preparing");
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(space::S16))
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("edit-preparing")
                        .debug_selector(|| "edit-preparing".to_owned())
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .px(px(space::S12))
                        .py(px(space::S8))
                        .rounded(px(radius::PANEL))
                        .bg(theme.colours.raised)
                        .border_1()
                        .border_color(theme.colours.line)
                        .shadow(theme.shadow())
                        .child(text),
                )
        });
        let cursor = match self.drag {
            Some(Drag::Picture(_)) => Some(CursorStyle::ClosedHand),
            _ => self.viewport.is_cut().then_some(CursorStyle::OpenHand),
        };
        div()
            .id("edit-stage")
            .debug_selector(|| "edit-stage".to_owned())
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(theme.colours.stage)
            .when_some(cursor, |stage, cursor| stage.cursor(cursor))
            // Also in its turn, because a press that is waiting is where the picture was then.
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let event = event.clone();
                this.in_turn(false, window, cx, move |this, window, cx| {
                    this.turn_wheel(&event, window, cx);
                });
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    let at = event.position;
                    this.in_turn(false, window, cx, move |this, _, cx| {
                        this.take_picture(at, cx)
                    });
                }),
            )
            // Over the frame, the first button moves the frame.
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    let at = event.position;
                    this.in_turn(false, window, cx, move |this, _, cx| {
                        this.take_picture(at, cx)
                    });
                }),
            )
            .child(
                div()
                    .id("image")
                    .debug_selector(|| "image".to_owned())
                    .role(Role::Image)
                    .accessibility_id("image")
                    .aria_label(self.name.clone())
                    .absolute()
                    .inset_0()
                    .child(self.paint(window, cx)),
            )
            .children(frame)
            .children(self.objects_layer(window, cx))
            .children(preparing)
            .child(notices().child(self.notice.clone()))
    }

    /// Whether the keyboard is on the frame, which then says what its keys do.
    pub(super) fn is_on_frame(focus: &FocusHandle, window: &Window) -> bool {
        focus.is_focused(window) && window.last_input_was_keyboard()
    }
}
