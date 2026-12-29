//! The timeline of an editor: the part that is kept, with a handle at each of its ends, and where playback is. Design:
//! `video-editor-*`.

use std::rc::Rc;

use gpui::accesskit::ActionData;
use gpui::prelude::FluentBuilder;
use gpui::{
    AccessibleAction, App, Bounds, CursorStyle, DispatchPhase, Div, ElementId, Entity, FocusHandle,
    HitboxBehavior, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, px, relative, size,
};

use crate::i18n::t;
use crate::ui::focus::{CONTROL, TabOrder, focus_handle, focus_ring};
use crate::ui::slider::Move;
use crate::ui::tokens::{Theme, radius, space};

const HEIGHT: f32 = 40.0;
/// Each handle is out of the part that is kept, so the whole file fits between both.
const HANDLE: f32 = 14.0;
/// The line in the middle of a handle.
const GRIP: [f32; 2] = [2.0, 14.0];
/// The edge over and under the part that is kept.
const EDGE: f32 = 3.0;
/// The line where playback is, how far it goes out of the strip, and the dot over it.
const LINE: f32 = 2.0;
const OUT: f32 = 6.0;
const DOT: f32 = 10.0;
const DOT_TOP: f32 = -10.0;
/// How much more than what is seen of a handle takes the pointer.
const REACH: f32 = 4.0;
const RING: f32 = 1.0 + space::S2;
/// How far the arrows move something, alone and with Shift, in milliseconds.
const STEP_MS: i64 = 100;
const LONG_STEP_MS: i64 = 1_000;

/// What the user moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Start,
    End,
    Position,
}

impl Grip {
    /// The identifier that UI Automation reports, and the key of its name.
    fn names(self) -> [&'static str; 2] {
        match self {
            Self::Start => ["trim-start", "trim-start"],
            Self::End => ["trim-end", "trim-end"],
            Self::Position => ["trim-position", "trim-position"],
        }
    }
}

type MoveHandler = Rc<dyn Fn(Grip, u64, Move, &mut Window, &mut App)>;
type BeginHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A moment, in milliseconds, and what it says to a person.
pub type Moment = (u64, SharedString);

#[derive(IntoElement)]
pub struct Strip {
    length_ms: u64,
    start: Moment,
    end: Moment,
    position: Moment,
    on_begin: BeginHandler,
    on_move: MoveHandler,
}

impl Strip {
    /// `on_begin` is called before the first move of a drag or of a key that goes down. The rest of the drag, and the same
    /// key while it is held down, are the same movement.
    pub fn new(
        length_ms: u64,
        [start, end, position]: [Moment; 3],
        on_begin: impl Fn(&mut Window, &mut App) + 'static,
        on_move: impl Fn(Grip, u64, Move, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            length_ms,
            start,
            end,
            position,
            on_begin: Rc::new(on_begin),
            on_move: Rc::new(on_move),
        }
    }

    fn part(&self, ms: u64) -> f32 {
        (ms as f64 / self.length_ms.max(1) as f64).clamp(0.0, 1.0) as f32
    }

    /// What a screen reader and the keyboard have of something that moves.
    fn slider(&self, grip: Grip, moment: &Moment, focus: &FocusHandle, cx: &App) -> Stateful<Div> {
        let (now, text) = moment.clone();
        let [id, name] = grip.names();
        let length = self.length_ms;
        let seconds = |ms: u64| ms as f64 / 1000.0;
        let after = move |by: i64| now.saturating_add_signed(by).min(length);
        let accessible = |to: Option<u64>| {
            let (begin, on_move) = (self.on_begin.clone(), self.on_move.clone());
            move |data: Option<&ActionData>, window: &mut Window, cx: &mut App| {
                let ms = match (to, data) {
                    (Some(ms), _) => ms,
                    (None, Some(ActionData::NumericValue(value))) => {
                        ((value.max(0.0) * 1000.0).round() as u64).min(length)
                    }
                    _ => return,
                };
                begin(window, cx);
                on_move(grip, ms, Move::Done, window, cx);
            }
        };
        let (begin, on_move) = (self.on_begin.clone(), self.on_move.clone());
        div()
            .id(ElementId::Name(id.into()))
            .debug_selector(|| id.to_owned())
            .role(Role::Slider)
            .accessibility_id(id)
            .aria_label(t(cx, name))
            .aria_numeric_value(seconds(now))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(seconds(length))
            .aria_numeric_value_step(seconds(STEP_MS as u64))
            .aria_value(text)
            .on_a11y_action(AccessibleAction::SetValue, accessible(None))
            .on_a11y_action(
                AccessibleAction::Increment,
                accessible(Some(after(STEP_MS))),
            )
            .on_a11y_action(
                AccessibleAction::Decrement,
                accessible(Some(after(-STEP_MS))),
            )
            .track_focus(focus)
            .key_context(CONTROL)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                if modifiers.control || modifiers.alt || modifiers.platform {
                    return;
                }
                let step = if modifiers.shift {
                    LONG_STEP_MS
                } else {
                    STEP_MS
                };
                let ms = match event.keystroke.key.as_str() {
                    "left" | "down" => after(-step),
                    "right" | "up" => after(step),
                    "home" => 0,
                    "end" => length,
                    _ => return,
                };
                cx.stop_propagation();
                if !event.is_held {
                    begin(window, cx);
                }
                on_move(grip, ms, Move::Done, window, cx);
            })
    }
}

/// What is being dragged.
#[derive(Clone, Copy)]
struct Taken {
    grip: Grip,
    /// Where the pointer took it, and how far from the middle of the thing.
    from: Pixels,
    apart: Pixels,
    /// To press a handle is not to move it.
    has_moved: bool,
}

/// What the strip remembers between frames.
type Held = Option<Taken>;

impl RenderOnce for Strip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Theme {
            colours, accent, ..
        } = Theme::of(cx);
        let held = window.use_keyed_state("trim-held", cx, |_, _| Held::None);
        let [start, end, position] =
            [&self.start, &self.end, &self.position].map(|(ms, _)| self.part(*ms));
        let focus = |grip: Grip, window: &mut Window, cx: &mut App| {
            focus_handle(grip.names()[0], TabOrder::Content, window, cx)
        };
        let handle = |grip: Grip, moment, at: f32, window: &mut Window, cx: &mut App| {
            let focus = focus(grip, window, cx);
            let handle = self.slider(grip, moment, &focus, cx);
            let corner = px(radius::CONTROL);
            handle
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(at))
                .w(px(HANDLE))
                .map(|handle| match grip {
                    Grip::Start => handle.ml(px(-HANDLE)).rounded_l(corner),
                    _ => handle.rounded_r(corner),
                })
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(accent.ui)
                .bg(accent.fill)
                .child(
                    div()
                        .w(px(GRIP[0]))
                        .h(px(GRIP[1]))
                        .rounded(px(radius::FULL))
                        .bg(accent.on_fill),
                )
                .children(focus_ring(
                    &focus,
                    RING,
                    radius::CONTROL + space::S2,
                    window,
                    cx,
                ))
        };
        let first = handle(Grip::Start, &self.start, start, window, cx);
        let last = handle(Grip::End, &self.end, end, window, cx);
        let playhead = {
            let focus = focus(Grip::Position, window, cx);
            let playhead = self.slider(Grip::Position, &self.position, &focus, cx);
            playhead
                .absolute()
                .top(px(-OUT))
                .bottom(px(-OUT))
                .left(relative(position))
                .ml(px(-LINE / 2.0))
                .w(px(LINE))
                .bg(colours.text)
                .child(
                    div()
                        .absolute()
                        .top(px(DOT_TOP + OUT))
                        .left(px((LINE - DOT) / 2.0))
                        .size(px(DOT))
                        .rounded(px(radius::FULL))
                        .bg(colours.text),
                )
                .children(focus_ring(&focus, space::S4, radius::CONTROL, window, cx))
        };
        let rail = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(HANDLE))
            .right(px(HANDLE))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(start))
                    .w(relative(end - start))
                    .border_t(px(EDGE))
                    .border_b(px(EDGE))
                    .border_color(accent.ui)
                    .bg(colours.raised),
            )
            .child(first)
            .child(last)
            .child(playhead);
        div()
            .id("trim")
            .debug_selector(|| "trim".to_owned())
            .role(Role::Group)
            .aria_label(t(cx, "trim-range"))
            .relative()
            .flex_none()
            .w_full()
            .h(px(HEIGHT))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .border_1()
                    .border_color(colours.line_strong)
                    .rounded(px(radius::CONTROL))
                    .bg(colours.stage),
            )
            .child(rail)
            .child(pointer(
                held,
                self.length_ms,
                [start, end],
                self.on_begin.clone(),
                self.on_move.clone(),
            ))
    }
}

/// Where the rail begins, and how long it is.
fn rail(bounds: Bounds<Pixels>) -> (Pixels, Pixels) {
    let length = bounds.size.width - px(2.0 * HANDLE);
    (bounds.left() + px(HANDLE), length.max(px(1.0)))
}

/// Listens to the pointer over the strip, and anywhere while the button is down.
fn pointer(
    held: Entity<Held>,
    length_ms: u64,
    ends: [f32; 2],
    begin: BeginHandler,
    on_move: MoveHandler,
) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let (left, width) = rail(bounds);
            let area = |from: Pixels| {
                let handle = Bounds::new(
                    point(from, bounds.top()),
                    size(px(HANDLE + REACH), bounds.size.height),
                );
                window.insert_hitbox(handle, HitboxBehavior::Normal)
            };
            let [start, end] = ends.map(|end| left + width * end);
            // What they have beyond what is seen is out of the part that is kept.
            let handles = [start - px(HANDLE + REACH), end].map(area);
            let whole = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            (whole, handles)
        },
        move |bounds, (whole, handles), window, _| {
            let (left, width) = rail(bounds);
            window.set_cursor_style(CursorStyle::PointingHand, &whole);
            for handle in &handles {
                window.set_cursor_style(CursorStyle::ResizeLeftRight, handle);
            }
            let value = move |x: Pixels| {
                let part = f64::from(((x - left) / width).clamp(0.0, 1.0));
                (part * length_ms as f64).round() as u64
            };

            let (taken, change) = (held.clone(), on_move.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                let is_over = |area: &gpui::Hitbox| area.bounds.contains(&event.position);
                if phase != DispatchPhase::Bubble
                    || event.button != MouseButton::Left
                    || !(whole.is_hovered(window)
                        || handles.iter().any(|area| area.is_hovered(window)))
                {
                    return;
                }
                let x = event.position.x;
                let grip = match [0, 1].map(|place| is_over(&handles[place])) {
                    [true, _] => Grip::Start,
                    [_, true] => Grip::End,
                    _ => Grip::Position,
                };
                let apart = match grip {
                    Grip::Start => x - (left + width * ends[0]),
                    Grip::End => x - (left + width * ends[1]),
                    Grip::Position => px(0.0),
                };
                taken.update(cx, |held, _| {
                    *held = Some(Taken {
                        grip,
                        from: x,
                        apart,
                        has_moved: grip == Grip::Position,
                    });
                });
                // Only the keyboard leaves the focus on it.
                window.prevent_default();
                cx.stop_propagation();
                begin(window, cx);
                if grip == Grip::Position {
                    change(grip, value(x), Move::Going, window, cx);
                }
            });

            let (dragged, change) = (held.clone(), on_move.clone());
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                let x = event.position.x;
                let taken = dragged.update(cx, |held, _| {
                    let taken = held.as_mut()?;
                    taken.has_moved |= x != taken.from;
                    Some(*taken).filter(|taken| taken.has_moved)
                });
                if phase == DispatchPhase::Bubble
                    && let Some(Taken { grip, apart, .. }) = taken
                {
                    change(grip, value(x - apart), Move::Going, window, cx);
                }
            });

            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture
                    && event.button == MouseButton::Left
                    && let Some(taken) = held.update(cx, |held, _| held.take())
                    && taken.has_moved
                {
                    let Taken { grip, apart, .. } = taken;
                    let ms = value(event.position.x - apart);
                    on_move(grip, ms, Move::Done, window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}
