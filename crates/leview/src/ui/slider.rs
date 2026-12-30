//! A rail with a knob: the timeline, the volume, the zoom and the adjustments.

use std::rc::Rc;

use gpui::accesskit::ActionData;
use gpui::prelude::FluentBuilder;
use gpui::{
    AccessibleAction, Anchor, AnyElement, App, Bounds, CursorStyle, DispatchPhase, Entity,
    HitboxBehavior, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce, Rgba, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, anchored, canvas, deferred, div, linear_color_stop,
    linear_gradient, px, relative,
};

use super::announced::disabled;
use super::colour_picker::handle;
use super::focus::{CONTROL, TabOrder, focus_handle, focus_ring};
use super::tokens::{CAPTION, StyledText, Theme, colour, radius, space};
use super::tooltip::Tooltip;

/// Height of the part that answers to the pointer.
pub const HEIGHT: f32 = 20.0;
const TRACK: f32 = 2.0;
const FILL: f32 = 4.0;
const KNOB: f32 = 14.0;
const KNOB_BORDER: f32 = 2.0;
/// From the inner edge of the border of the knob to the outer edge of its ring.
const RING: f32 = KNOB_BORDER + 1.0 + space::S2;
/// The mark under the pointer or in the middle, and where it is.
const MARK: [f32; 2] = [2.0, 12.0];
const MARK_TOP: f32 = 4.0;
/// The rail of the hues and its knob, which are thicker.
const RAINBOW: f32 = 8.0;
const RAINBOW_KNOB: f32 = 16.0;
const HUES: [u32; 7] = [
    0xFF0000, 0xFFFF00, 0x00FF00, 0x00FFFF, 0x0000FF, 0xFF00FF, 0xFF0000,
];
/// Least distance from the label to the edges of the window.
const LABEL_MARGIN: f32 = space::S8;

/// Whether the user is still moving the knob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Going,
    Done,
}

/// Which value each point of the rail has.
#[derive(Clone, Copy, Debug)]
enum Scale {
    /// From 0 to `max`, which the keyboard changes in steps of `step`.
    Even { max: f64, step: f64 },
    /// From `-most` to `most`, with nothing in the middle.
    Centred { most: f64, step: f64 },
    /// From `min` to `max`, where the same distance is always the same proportion. The keyboard multiplies by
    /// `times`.
    Proportional { min: f64, max: f64, times: f64 },
}

impl Scale {
    fn min(self) -> f64 {
        match self {
            Self::Even { .. } => 0.0,
            Self::Centred { most, .. } => -most,
            Self::Proportional { min, .. } => min,
        }
    }

    fn max(self) -> f64 {
        match self {
            Self::Even { max, .. }
            | Self::Centred { most: max, .. }
            | Self::Proportional { max, .. } => max,
        }
    }

    fn clamp(self, value: f64) -> f64 {
        value.max(self.min()).min(self.max())
    }

    /// The value at a fraction of the rail.
    fn value(self, part: f64) -> f64 {
        match self {
            Self::Even { max, .. } => part * max,
            Self::Centred { most, .. } => (part * 2.0 - 1.0) * most,
            Self::Proportional { min, max, .. } => min * (max / min).powf(part),
        }
    }

    fn part(self, value: f64) -> f64 {
        match self {
            Self::Even { max, .. } if max <= 0.0 => 0.0,
            Self::Even { max, .. } => value / max,
            Self::Centred { most, .. } => f64::midpoint(value / most, 1.0),
            Self::Proportional { min, max, .. } => (value / min).ln() / (max / min).ln(),
        }
    }

    fn after(self, value: f64) -> f64 {
        match self {
            Self::Even { step, .. } | Self::Centred { step, .. } => value + step,
            Self::Proportional { times, .. } => value * times,
        }
    }

    fn before(self, value: f64) -> f64 {
        match self {
            Self::Even { step, .. } | Self::Centred { step, .. } => value - step,
            Self::Proportional { times, .. } => value / times,
        }
    }
}

type ChangeHandler = Rc<dyn Fn(f64, Move, &mut Window, &mut App)>;
type BeginHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type HoverText = Rc<dyn Fn(f64) -> SharedString>;
type HoverHandler = Rc<dyn Fn(Option<f64>, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Slider {
    id: &'static str,
    label: SharedString,
    scale: Scale,
    value: f64,
    /// What the value says to a person.
    text: SharedString,
    /// The text for the point under the pointer, and how far above the rail it goes.
    hover: Option<(HoverText, f32)>,
    /// What goes over that text.
    over: Option<AnyElement>,
    /// The keys that move it from anywhere in the window.
    shortcut: Option<SharedString>,
    unseen: bool,
    /// Who follows the pointer.
    on_hover: Option<HoverHandler>,
    /// The colour of the knob, if the rail is that of the hues.
    rainbow: Option<Rgba>,
    disabled: bool,
    on_begin: Option<BeginHandler>,
    on_change: ChangeHandler,
}

/// What a slider remembers between frames.
#[derive(Default)]
struct State {
    dragging: bool,
    /// Where the pointer is, as a fraction of the rail.
    hover: Option<f32>,
}

impl Slider {
    /// A value from 0 to `max` that the keyboard changes in steps of `step`. `id` is also the identifier that
    /// UI Automation reports, whatever the language.
    pub fn new(
        id: &'static str,
        label: SharedString,
        [value, max, step]: [f64; 3],
        text: SharedString,
        on_change: impl Fn(f64, Move, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self::with(id, label, value, Scale::Even { max, step }, text, on_change)
    }

    /// A value from `min` to `max` for which the same distance is always the same proportion. The keyboard
    /// multiplies it by `times`.
    pub fn proportional(
        id: &'static str,
        label: SharedString,
        [value, min, max, times]: [f64; 4],
        text: SharedString,
        on_change: impl Fn(f64, Move, &mut Window, &mut App) + 'static,
    ) -> Self {
        let scale = Scale::Proportional { min, max, times };
        Self::with(id, label, value, scale, text, on_change)
    }

    /// A value from `-most` to `most`. What is filled goes from the middle, which is where nothing changes.
    pub fn centred(
        id: &'static str,
        label: SharedString,
        [value, most, step]: [f64; 3],
        text: SharedString,
        on_change: impl Fn(f64, Move, &mut Window, &mut App) + 'static,
    ) -> Self {
        let scale = Scale::Centred { most, step };
        Self::with(id, label, value, scale, text, on_change)
    }

    fn with(
        id: &'static str,
        label: SharedString,
        value: f64,
        scale: Scale,
        text: SharedString,
        on_change: impl Fn(f64, Move, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id,
            label,
            scale,
            value: scale.clamp(value),
            text,
            hover: None,
            over: None,
            shortcut: None,
            unseen: false,
            on_hover: None,
            rainbow: None,
            disabled: false,
            on_begin: None,
            on_change: Rc::new(on_change),
        }
    }

    /// Makes it the rail of the hues, whose knob has this colour.
    pub fn rainbow(mut self, knob: Rgba) -> Self {
        self.rainbow = Some(knob);
        self
    }

    /// Something else happens before the first change of a drag, of a key that goes down or of what a screen reader asks
    /// for. The rest of the drag, and the same key while it is held down, are the same movement.
    pub fn on_begin(mut self, begin: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_begin = Some(Rc::new(begin));
        self
    }

    /// It shows its value and cannot be moved.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Shows a text for the point under the pointer, `above` design pixels over the rail.
    pub fn hover(mut self, above: f32, text: impl Fn(f64) -> SharedString + 'static) -> Self {
        self.hover = Some((Rc::new(text), above));
        self
    }

    /// Something of the point under the pointer, which goes in the same place as its text.
    pub fn over(mut self, over: Option<AnyElement>) -> Self {
        self.over = over;
        self
    }

    /// Shows the keys that move it from anywhere in the window: after the text for the point under the pointer or, if it
    /// has none, in a tooltip with its name.
    pub fn shortcut(mut self, keys: SharedString) -> Self {
        self.shortcut = Some(keys);
        self
    }

    /// Whether its view hides it for now. GPUI paints the tooltips apart, so this one would stay.
    pub fn unseen(mut self, unseen: bool) -> Self {
        self.unseen = unseen;
        self
    }

    /// Says which value is under the pointer each time that it is another one, and when there is none. While the knob is
    /// dragged there is none: the value itself follows the pointer.
    pub fn on_hover(
        mut self,
        follow: impl Fn(Option<f64>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_hover = Some(Rc::new(follow));
        self
    }
}

/// A rail without a value: it is not known yet, or nothing is `opening` that could have one.
pub fn pending_rail(opening: bool, cx: &App) -> impl IntoElement {
    let Theme {
        colours, accent, ..
    } = Theme::of(cx);
    div()
        .relative()
        .w_full()
        .h(px(HEIGHT))
        .child(line(TRACK).w_full().bg(colours.line_strong))
        .when(opening, |rail| {
            rail.child(
                line(FILL)
                    .debug_selector(|| "timeline-pending".to_owned())
                    .left(relative(0.30))
                    .w(relative(0.22))
                    .bg(accent.ui),
            )
        })
}

fn line(thickness: f32) -> gpui::Div {
    div()
        .absolute()
        .top(px((HEIGHT - thickness) / 2.0))
        .h(px(thickness))
        .rounded(px(radius::FULL))
}

/// A short line across the rail.
fn mark(at: f32) -> gpui::Div {
    div()
        .absolute()
        .left(relative(at))
        .ml(px(-MARK[0] / 2.0))
        .top(px(MARK_TOP))
        .w(px(MARK[0]))
        .h(px(MARK[1]))
}

/// A rail with every hue.
fn hues() -> impl IntoElement {
    let last = HUES.len() - 2;
    line(RAINBOW)
        .w_full()
        .flex()
        .children(HUES.windows(2).enumerate().map(|(place, pair)| {
            let [from, to] = [(pair[0], 0.0), (pair[1], 1.0)]
                .map(|(hue, at)| linear_color_stop(colour(hue), at));
            div()
                .flex_1()
                .h_full()
                .bg(linear_gradient(90.0, from, to))
                .when(place == 0, |part| part.rounded_l(px(radius::FULL)))
                .when(place == last, |part| part.rounded_r(px(radius::FULL)))
        }))
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Theme {
            colours, accent, ..
        } = Theme::of(cx);
        let Self {
            id,
            label,
            scale,
            value,
            text,
            hover,
            over,
            shortcut,
            unseen,
            on_hover,
            rainbow,
            disabled: is_disabled,
            on_begin,
            on_change,
        } = self;
        let begin = move |window: &mut Window, cx: &mut App| {
            if let Some(begin) = &on_begin {
                begin(window, cx);
            }
        };
        let state = window.use_keyed_state((id, 1_usize), cx, |_, _| State::default());
        let focus = focus_handle(id, TabOrder::Content, window, cx);
        let filled = scale.part(value) as f32;
        let is_centred = matches!(scale, Scale::Centred { .. });
        let start = if is_centred { 0.5 } else { 0.0 };
        let (before, after) = (scale.before(value), scale.after(value));
        let hovered = state.read(cx).hover.filter(|_| hover.is_some());

        let set = {
            let on_change = on_change.clone();
            move |value: f64, window: &mut Window, cx: &mut App| {
                on_change(scale.clamp(value), Move::Done, window, cx);
            }
        };
        let accessible = |change: Option<f64>| {
            let (set, begin) = (set.clone(), begin.clone());
            move |data: Option<&ActionData>, window: &mut Window, cx: &mut App| {
                let value = match (change, data) {
                    (Some(value), _) => value,
                    (None, Some(ActionData::NumericValue(value))) => *value,
                    _ => return,
                };
                begin(window, cx);
                set(value, window, cx);
            }
        };

        let has_tooltip = shortcut.is_some() && hover.is_none() && !unseen;
        let slider = div()
            .id(id)
            .debug_selector(|| id.to_owned())
            .role(Role::Slider)
            .accessibility_id(id)
            .aria_label(label.clone())
            .when_some(shortcut.clone(), |slider, keys| {
                slider.aria_keyshortcuts(keys)
            })
            .when(has_tooltip, |slider| {
                slider.tooltip(Tooltip::builder(label, shortcut.clone()))
            })
            .aria_numeric_value(value)
            .aria_min_numeric_value(scale.min())
            .aria_max_numeric_value(scale.max())
            .aria_numeric_value_step(after - value)
            .aria_value(text)
            .when(!is_disabled, |slider| {
                let (set, begin) = (set.clone(), begin.clone());
                slider
                    .on_a11y_action(AccessibleAction::SetValue, accessible(None))
                    .on_a11y_action(AccessibleAction::Increment, accessible(Some(after)))
                    .on_a11y_action(AccessibleAction::Decrement, accessible(Some(before)))
                    .track_focus(&focus)
                    .key_context(CONTROL)
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if event.keystroke.modifiers.modified() {
                            return;
                        }
                        let value = match event.keystroke.key.as_str() {
                            "left" | "down" => before,
                            "right" | "up" => after,
                            "home" => scale.min(),
                            "end" => scale.max(),
                            _ => return,
                        };
                        cx.stop_propagation();
                        if !event.is_held {
                            begin(window, cx);
                        }
                        set(value, window, cx);
                    })
            })
            .relative()
            .w_full()
            .h(px(HEIGHT))
            .map(|rail| match rainbow {
                Some(_) => rail.child(hues()),
                None => rail
                    .child(line(TRACK).w_full().bg(colours.line_strong))
                    .when(is_centred, |rail| {
                        rail.child(mark(0.5).bg(colours.line_strong))
                    })
                    .child(
                        line(FILL)
                            .left(relative(filled.min(start)))
                            .w(relative((filled - start).abs()))
                            .bg(accent.ui),
                    ),
            })
            .when_some(hovered, |rail, at| {
                rail.child(
                    mark(at)
                        .debug_selector(|| "slider-mark".to_owned())
                        .bg(colours.text),
                )
            })
            .child({
                let (knob, side) = match rainbow {
                    Some(colour) => (handle(RAINBOW_KNOB, colour), RAINBOW_KNOB),
                    None => {
                        let knob = div()
                            .absolute()
                            .size(px(KNOB))
                            .rounded(px(radius::FULL))
                            .border(px(KNOB_BORDER))
                            .border_color(colours.surface)
                            .bg(accent.ui);
                        (knob, KNOB)
                    }
                };
                knob.left(relative(filled))
                    .ml(px(-side / 2.0))
                    .top(px((HEIGHT - side) / 2.0))
                    .children(focus_ring(&focus, RING, radius::FULL, window, cx))
            })
            .when(!is_disabled, |rail| {
                rail.child(pointer(state, scale, begin, on_change, on_hover))
            })
            .when_some(hovered.zip(hover), |rail, (at, (text, above))| {
                rail.child(hover_label(
                    at,
                    text(scale.value(f64::from(at))),
                    shortcut,
                    over,
                    above,
                    cx,
                ))
            });
        if is_disabled {
            disabled(slider).into_any_element()
        } else {
            slider.into_any_element()
        }
    }
}

/// Listens to the pointer over the rail, and anywhere while the button is down.
fn pointer(
    state: Entity<State>,
    scale: Scale,
    begin: impl Fn(&mut Window, &mut App) + Clone + 'static,
    on_change: ChangeHandler,
    on_hover: Option<HoverHandler>,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
            let value = move |x: Pixels| scale.value(fraction(x, bounds));

            let (dragged, change) = (state.clone(), on_change.clone());
            let (over, begin) = (hitbox.clone(), begin.clone());
            let leave = on_hover.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Left
                    && over.is_hovered(window)
                {
                    dragged.update(cx, |state, _| state.dragging = true);
                    // Only the keyboard leaves the focus on it.
                    window.prevent_default();
                    cx.stop_propagation();
                    if let Some(leave) = &leave {
                        leave(None, window, cx);
                    }
                    begin(window, cx);
                    change(value(event.position.x), Move::Going, window, cx);
                }
            });

            let (dragged, change) = (state.clone(), on_change.clone());
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let dragging = dragged.read(cx).dragging;
                let at = (dragging || hitbox.is_hovered(window))
                    .then(|| fraction(event.position.x, bounds) as f32);
                let is_other = dragged.update(cx, |state, cx| {
                    let is_other = state.hover != at;
                    if is_other {
                        state.hover = at;
                        cx.notify();
                    }
                    is_other
                });
                if let Some(follow) = on_hover.as_ref().filter(|_| is_other) {
                    let at = at.filter(|_| !dragging);
                    follow(at.map(|at| scale.value(f64::from(at))), window, cx);
                }
                if dragging {
                    change(value(event.position.x), Move::Going, window, cx);
                }
            });

            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture
                    && event.button == MouseButton::Left
                    && state.read(cx).dragging
                {
                    state.update(cx, |state, _| state.dragging = false);
                    on_change(value(event.position.x), Move::Done, window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// How far along the rail a point is, from 0 to 1.
fn fraction(x: Pixels, bounds: Bounds<Pixels>) -> f64 {
    let width = f32::from(bounds.size.width).max(1.0);
    f64::from((f32::from(x - bounds.left()) / width).clamp(0.0, 1.0))
}

/// Centred on the pointer, but whole inside the window.
fn hover_label(
    at: f32,
    text: SharedString,
    keys: Option<SharedString>,
    over: Option<AnyElement>,
    above: f32,
    cx: &App,
) -> impl IntoElement {
    let colours = Theme::of(cx).colours;
    let label = div()
        .debug_selector(|| "slider-label".to_owned())
        .flex()
        .flex_col()
        .items_center()
        .bg(colours.raised)
        .border_1()
        .border_color(colours.line)
        .rounded(px(radius::CONTROL))
        .shadow(Theme::of(cx).shadow())
        .text_color(colours.text)
        .tabular()
        .whitespace_nowrap()
        .children(over)
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(space::S8))
                .px(px(space::S8))
                .py(px(space::S4))
                .child(text)
                .children(keys.map(|keys| {
                    div()
                        .debug_selector(|| format!("slider keys: {keys}"))
                        .text(CAPTION)
                        .text_color(colours.text_2)
                        .child(keys)
                })),
        );
    div()
        .absolute()
        .left(relative(at))
        .top(px(-above))
        .child(deferred(
            anchored()
                .anchor(Anchor::BottomCenter)
                .snap_to_window_with_margin(px(LABEL_MARGIN))
                .child(label),
        ))
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Modifiers, Render, TestAppContext, VisualTestContext, point, size};

    use super::*;
    use crate::app;
    use crate::i18n::Language;
    use crate::ui::testing::press;

    struct Rail {
        value: f64,
        moves: Vec<(f64, Move)>,
    }

    impl Render for Rail {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let this = cx.entity();
            let slider = Slider::new(
                "rail",
                "Position".into(),
                [self.value, 200.0, 5.0],
                "a text".into(),
                move |value, moved, _, cx| {
                    this.update(cx, |this, cx| {
                        this.value = value;
                        this.moves.push((value, moved));
                        cx.notify();
                    });
                },
            )
            .hover(10.0, |value| format!("{value}").into());
            div().pt(px(100.0)).w(px(400.0)).child(slider)
        }
    }

    fn rail(cx: &mut TestAppContext) -> (Entity<Rail>, &mut VisualTestContext) {
        cx.update(|cx| app::init(Language::English, cx));
        let (rail, cx) = cx.add_window_view(|_, _| Rail {
            value: 50.0,
            moves: Vec::new(),
        });
        cx.simulate_resize(size(px(400.0), px(300.0)));
        (rail, cx)
    }

    fn at(x: f32) -> gpui::Point<Pixels> {
        point(px(x), px(110.0))
    }

    #[gpui::test]
    fn it_follows_the_pointer_until_the_button_goes_up(cx: &mut TestAppContext) {
        let (rail, cx) = rail(cx);
        let none = Modifiers::default();
        cx.simulate_mouse_down(at(100.0), MouseButton::Left, none);
        cx.simulate_mouse_move(at(300.0), MouseButton::Left, none);
        // Out of the rail, and out of the window.
        cx.simulate_mouse_move(point(px(900.0), px(5.0)), MouseButton::Left, none);
        cx.simulate_mouse_up(point(px(200.0), px(5.0)), MouseButton::Left, none);
        cx.simulate_mouse_move(at(20.0), None, none);
        rail.read_with(cx, |rail, _| {
            assert_eq!(
                rail.moves,
                [
                    (50.0, Move::Going),
                    (150.0, Move::Going),
                    (200.0, Move::Going),
                    (100.0, Move::Done),
                ]
            );
        });
        press(cx, "right");
        assert_eq!(
            rail.read_with(cx, |rail, _| rail.moves.len()),
            4,
            "no focus"
        );
    }

    #[gpui::test]
    fn the_keyboard_moves_it_in_steps_and_to_the_ends(cx: &mut TestAppContext) {
        let (rail, cx) = rail(cx);
        cx.update(|window, cx| window.focus_next(cx));
        for (key, value) in [
            ("right", 55.0),
            ("up", 60.0),
            ("left", 55.0),
            ("down", 50.0),
            ("end", 200.0),
            ("right", 200.0),
            ("home", 0.0),
            ("left", 0.0),
        ] {
            press(cx, key);
            assert_eq!(rail.read_with(cx, |rail, _| rail.value), value, "{key}");
        }
        assert!(cx.debug_bounds("focus-ring").is_some());
    }

    #[test]
    fn a_centred_rail_has_nothing_in_its_middle() {
        let scale = Scale::Centred {
            most: 100.0,
            step: 1.0,
        };
        for (part, value) in [(0.0, -100.0), (0.5, 0.0), (0.57, 14.0), (1.0, 100.0)] {
            assert!((scale.value(part) - value).abs() < 1e-9);
            assert!((scale.part(value) - part).abs() < 1e-9);
        }
        assert_eq!((scale.before(0.0), scale.after(0.0)), (-1.0, 1.0));
        assert_eq!((scale.clamp(-101.0), scale.clamp(101.0)), (-100.0, 100.0));
    }

    #[test]
    fn a_proportional_rail_has_the_same_distance_for_the_same_proportion() {
        let scale = Scale::Proportional {
            min: 10.0,
            max: 1000.0,
            times: 2.0,
        };
        for (part, value) in [(0.0, 10.0), (0.5, 100.0), (1.0, 1000.0)] {
            assert!((scale.value(part) - value).abs() < 1e-9);
            assert!((scale.part(value) - part).abs() < 1e-9);
        }
        assert_eq!((scale.before(100.0), scale.after(100.0)), (50.0, 200.0));
        assert_eq!((scale.clamp(1.0), scale.clamp(5e3)), (10.0, 1000.0));
    }

    #[gpui::test]
    fn the_label_goes_with_the_pointer_and_stays_in_the_window(cx: &mut TestAppContext) {
        let (rail, cx) = rail(cx);
        assert!(cx.debug_bounds("slider-label").is_none());
        for (x, centred) in [(200.0, true), (1.0, false), (399.0, false)] {
            cx.simulate_mouse_move(at(x), None, Modifiers::default());
            cx.run_until_parked();
            let label = cx.debug_bounds("slider-label").unwrap();
            assert!(label.left() >= px(LABEL_MARGIN), "{label:?}");
            assert!(label.right() <= px(400.0 - LABEL_MARGIN), "{label:?}");
            assert!((label.bottom() - px(90.0)).abs() < px(1.0), "{label:?}");
            let distance = (label.center().x - px(x)).abs();
            assert_eq!(distance < px(1.0), centred, "{label:?}");
        }
        assert!(rail.read_with(cx, |rail, _| rail.moves.is_empty()));
        cx.simulate_mouse_move(point(px(200.0), px(20.0)), None, Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("slider-label").is_none());
    }
}
