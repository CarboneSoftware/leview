//! Any colour: a square with how pure and how bright it is, a rail with its hue, and its code. Design:
//! `settings-custom-colour`.

use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Bounds, Context, CursorStyle, DispatchPhase, Div, Entity, EventEmitter,
    FocusHandle, HitboxBehavior, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, Rgba, Role,
    StatefulInteractiveElement, Styled, Subscription, Window, canvas, div, linear_color_stop,
    linear_gradient, px, relative,
};
use leview_core::colour::Hsv;
use leview_core::settings::{parse_hex, to_hex};

use super::focus::{CONTROL, focus_ring};
use super::slider::Slider;
use super::text_field::{FieldEvent, TextField};
use super::tokens::{CAPTION, StyledText, Theme, colour, radius, space};
use crate::i18n::{t, t_with_all};

const WIDTH: f32 = 440.0;
const SQUARE: [f32; 2] = [176.0, 132.0];
const HANDLE: f32 = 14.0;
/// What each arrow moves, of 1.
const STEP: f64 = 0.02;
const HUE_STEP: f64 = 2.0;

pub const WHITE: u32 = 0xFFFFFF;
/// Around what is white, so that it is seen over any colour.
pub const OUTLINE: u32 = 0x1A1A1A;

/// The user has chosen this colour, as `0xRRGGBB`.
pub struct Picked(pub u32);

impl EventEmitter<Picked> for ColourPicker {}

/// The user begins to choose another colour: a drag, a key that goes down or a code. The colours until the next one of these
/// are on the way to it.
pub struct Began;

impl EventEmitter<Began> for ColourPicker {}

pub struct ColourPicker {
    chosen: Hsv,
    code: Entity<TextField>,
    focus: FocusHandle,
    dragging: bool,
    /// Where the pointer was the last time that it chose a colour.
    pointer: Point<Pixels>,
    /// The user is writing a code.
    is_writing: bool,
    /// Whether one part is under the other. Without it, only if the window is narrow.
    is_stacked: Option<bool>,
    _code: Subscription,
}

impl ColourPicker {
    pub fn new(chosen: u32, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let code = TextField::new("colour-code", "colour-code", &to_hex(chosen), window, cx);
            Self {
                chosen: Hsv::from_rgb(chosen),
                _code: cx.subscribe(&code, |this: &mut Self, _, event, cx| match event {
                    FieldEvent::Changed => {
                        if !std::mem::replace(&mut this.is_writing, true) {
                            cx.emit(Began);
                        }
                        this.read_code(cx);
                    }
                    // What is not a colour goes away.
                    FieldEvent::Done | FieldEvent::Entered | FieldEvent::Cancelled => {
                        this.is_writing = false;
                        this.write_code(cx);
                    }
                }),
                code,
                focus: cx.focus_handle().tab_stop(true),
                dragging: false,
                pointer: Point::default(),
                is_writing: false,
                is_stacked: None,
            }
        })
    }

    pub fn stack(&mut self, is_stacked: bool, cx: &mut Context<Self>) {
        if self.is_stacked != Some(is_stacked) {
            self.is_stacked = Some(is_stacked);
            cx.notify();
        }
    }

    /// Shows another colour, which was not chosen here.
    pub fn follow(&mut self, chosen: u32, cx: &mut Context<Self>) {
        if self.chosen.to_rgb() != chosen {
            self.chosen.follow(chosen);
            self.write_code(cx);
            cx.notify();
        }
    }

    fn read_code(&mut self, cx: &mut Context<Self>) {
        if let Some(code) = parse_hex(self.code.read(cx).text())
            && code != self.chosen.to_rgb()
        {
            self.chosen.follow(code);
            cx.emit(Picked(code));
            cx.notify();
        }
    }

    fn write_code(&self, cx: &mut Context<Self>) {
        let code = to_hex(self.chosen.to_rgb());
        self.code.update(cx, |field, cx| field.set(&code, cx));
    }

    fn choose(&mut self, chosen: Hsv, cx: &mut Context<Self>) {
        let before = self.chosen.to_rgb();
        self.chosen = chosen;
        if chosen.to_rgb() != before {
            self.write_code(cx);
            cx.emit(Picked(chosen.to_rgb()));
        }
        cx.notify();
    }

    fn choose_at(&mut self, at: Point<Pixels>, square: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.pointer = at;
        let part = |from: Pixels, whole: Pixels| f64::from((from / whole).clamp(0.0, 1.0));
        let chosen = Hsv {
            saturation: part(at.x - square.left(), square.size.width),
            brightness: 1.0 - part(at.y - square.top(), square.size.height),
            ..self.chosen
        };
        self.choose(chosen, cx);
    }

    fn press_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let mut chosen = self.chosen;
        match event.keystroke.key.as_str() {
            "left" => chosen.saturation -= STEP,
            "right" => chosen.saturation += STEP,
            "up" => chosen.brightness += STEP,
            "down" => chosen.brightness -= STEP,
            _ => return,
        }
        chosen.saturation = chosen.saturation.clamp(0.0, 1.0);
        chosen.brightness = chosen.brightness.clamp(0.0, 1.0);
        cx.stop_propagation();
        if !event.is_held {
            cx.emit(Began);
        }
        self.choose(chosen, cx);
    }

    fn square(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let pure = Hsv {
            hue: self.chosen.hue,
            saturation: 1.0,
            brightness: 1.0,
        };
        let [width, height] = SQUARE;
        let percent = |part: f64| format!("{:.0}", part * 100.0);
        let value = t_with_all(
            cx,
            "colour-shade-value",
            [
                ("saturation", percent(self.chosen.saturation)),
                ("brightness", percent(self.chosen.brightness)),
            ],
        );
        let layer = |angle: f32, from: Rgba, to: Rgba| {
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius::CONTROL))
                .bg(linear_gradient(
                    angle,
                    linear_color_stop(from, 0.0),
                    linear_color_stop(to, 1.0),
                ))
        };
        let black = colour(0x000000);
        let clear = Rgba { a: 0.0, ..black };
        div()
            .id("colour-shade")
            .debug_selector(|| "colour-shade".to_owned())
            .role(Role::Slider)
            .accessibility_id("colour-shade")
            .aria_label(t(cx, "colour-shade"))
            .aria_value(value)
            .track_focus(&self.focus)
            .key_context(CONTROL)
            .on_key_down(cx.listener(Self::press_key))
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .child(layer(90.0, colour(WHITE), colour(pure.to_rgb())))
            .child(layer(0.0, black, clear))
            .child(
                handle(HANDLE, colour(self.chosen.to_rgb()))
                    .debug_selector(|| "colour-shade-handle".to_owned())
                    .left(relative(self.chosen.saturation as f32))
                    .top(relative(1.0 - self.chosen.brightness as f32))
                    .ml(px(-HANDLE / 2.0))
                    .mt(px(-HANDLE / 2.0)),
            )
            .child(self.pointer(cx))
            .children(focus_ring(
                &self.focus,
                space::S4,
                radius::CONTROL + space::S4,
                window,
                cx,
            ))
    }

    /// Listens to the pointer over the square, and anywhere while the button is down.
    fn pointer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, _| {
                window.set_cursor_style(CursorStyle::Crosshair, &hitbox);
                let pressed = this.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        // Only the keyboard leaves the focus on it, as on a slider.
                        window.prevent_default();
                        let _ = pressed.update(cx, |this, cx| {
                            this.dragging = true;
                            cx.emit(Began);
                            this.choose_at(event.position, bounds, cx);
                        });
                    }
                });
                let moved = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    let _ = moved.update(cx, |this, cx| {
                        if phase == DispatchPhase::Bubble && this.dragging {
                            this.choose_at(event.position, bounds, cx);
                        }
                    });
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        let _ = this.update(cx, |this, cx| {
                            // The last movement may not have arrived.
                            if this.dragging && event.position != this.pointer {
                                this.choose_at(event.position, bounds, cx);
                            }
                            this.dragging = false;
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn hue(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (this, begun) = (cx.weak_entity(), cx.weak_entity());
        let hue = self.chosen.hue;
        Slider::new(
            "colour-hue",
            t(cx, "colour-hue"),
            [hue, 360.0, HUE_STEP],
            format!("{hue:.0}°").into(),
            move |hue, _, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    let chosen = Hsv { hue, ..this.chosen };
                    this.choose(chosen, cx);
                });
            },
        )
        .on_begin(move |_, cx| {
            let _ = begun.update(cx, |_, cx| cx.emit(Began));
        })
        .rainbow(colour(
            Hsv {
                hue,
                saturation: 1.0,
                brightness: 1.0,
            }
            .to_rgb(),
        ))
    }
}

/// The mark of the chosen colour, white with a dark line around.
pub fn handle(side: f32, inside: Rgba) -> Div {
    div()
        .absolute()
        .size(px(side))
        .rounded(px(radius::FULL))
        .border_2()
        .border_color(colour(WHITE))
        .bg(inside)
        .child(
            div()
                .absolute()
                .inset(px(-3.0))
                .rounded(px(radius::FULL))
                .border_1()
                .border_color(colour(OUTLINE)),
        )
}

impl Render for ColourPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colours = Theme::of(cx).colours;
        let is_window_narrow = window.viewport_size().width < px(WIDTH);
        let is_narrow = self.is_stacked.unwrap_or(is_window_narrow);
        div()
            .id("colour-picker")
            .debug_selector(|| "colour-picker".to_owned())
            .role(Role::Group)
            .accessibility_id("colour-picker")
            .aria_label(t(cx, "accent-custom"))
            .flex()
            .when(is_narrow, |picker| picker.flex_col())
            .w_full()
            .max_w(px(WIDTH))
            .gap(px(space::S16))
            .p(px(space::S16))
            .bg(colours.raised)
            .border_1()
            .border_color(colours.line)
            .rounded(px(radius::PANEL))
            .child(self.square(window, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .justify_between()
                    .gap(px(space::S12))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(space::S4))
                            .child(
                                div()
                                    .text(CAPTION)
                                    .text_color(colours.text_2)
                                    .child(t(cx, "colour-hue")),
                            )
                            .child(self.hue(cx)),
                    )
                    .child(self.code.clone()),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, TestAppContext, VisualTestContext, point};

    use super::*;
    use crate::ui::testing::{assert_announced, focused, press, show};

    struct Form {
        picker: Entity<ColourPicker>,
        picked: Vec<u32>,
        _events: Subscription,
    }

    impl Render for Form {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.picker.clone()
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Form>, &mut VisualTestContext) {
        show(cx, |window, cx| {
            let picker = ColourPicker::new(0xC13E95, window, cx);
            Form {
                _events: cx.subscribe(&picker, |form: &mut Form, _, Picked(colour), _| {
                    form.picked.push(*colour);
                }),
                picker,
                picked: Vec::new(),
            }
        })
    }

    fn state(form: &Entity<Form>, cx: &mut VisualTestContext) -> (u32, String) {
        form.read_with(cx, |form, cx| {
            let picker = form.picker.read(cx);
            let code = picker.code.read(cx).text().to_owned();
            (form.picked.last().copied().unwrap_or_default(), code)
        })
    }

    #[gpui::test]
    fn the_square_and_the_rail_choose_with_the_pointer(cx: &mut TestAppContext) {
        let (form, cx) = open(cx);
        let square = cx.debug_bounds("colour-shade").unwrap();
        let corner = point(square.right() + px(30.0), square.top() - px(30.0));
        cx.simulate_mouse_down(square.center(), MouseButton::Left, Modifiers::default());
        assert_eq!(state(&form, cx).1, to_hex(state(&form, cx).0));
        cx.simulate_mouse_move(corner, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(corner, MouseButton::Left, Modifiers::default());
        let (picked, _) = state(&form, cx);
        assert_eq!(Hsv::from_rgb(picked).saturation, 1.0);
        assert_eq!(Hsv::from_rgb(picked).brightness, 1.0);
        cx.simulate_mouse_move(square.center(), None, Modifiers::default());
        assert_eq!(state(&form, cx).0, picked, "nothing is pressed");
        // The last movement does not arrive.
        cx.simulate_mouse_down(square.center(), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(corner, MouseButton::Left, Modifiers::default());
        assert_eq!(state(&form, cx).0, picked);

        let rail = cx.debug_bounds("colour-hue").unwrap();
        let third = point(rail.left() + rail.size.width / 3.0, rail.center().y);
        cx.simulate_click(third, Modifiers::default());
        assert_eq!(state(&form, cx), (0x00FF00, "#00FF00".to_owned()));
    }

    #[gpui::test]
    fn the_keyboard_reaches_every_part(cx: &mut TestAppContext) {
        let (form, cx) = open(cx);
        assert_announced(cx, "Slider", "Saturation and brightness");
        assert_announced(cx, "Slider", "Hue");
        press(cx, "tab");
        assert_eq!(focused(cx), "Saturation and brightness");
        press(cx, "up right");
        let (picked, _) = state(&form, cx);
        let (before, after) = (Hsv::from_rgb(0xC13E95), Hsv::from_rgb(picked));
        assert!(after.brightness > before.brightness && after.saturation > before.saturation);
        press(cx, "tab home");
        assert_eq!(focused(cx), "Hue");
        press(cx, "tab");
        assert_eq!(focused(cx), "Colour code");
        // Only a whole code is a colour.
        cx.simulate_input("ffe");
        let before = state(&form, cx).0;
        cx.simulate_input("08a");
        assert_eq!(state(&form, cx), (0xFFE08A, "ffe08a".to_owned()));
        assert_ne!(before, 0xFFE08A);
        press(cx, "enter");
        assert_eq!(state(&form, cx).1, "#FFE08A");
        press(cx, "ctrl-a");
        cx.simulate_input("nothing");
        press(cx, "escape");
        assert_eq!(state(&form, cx), (0xFFE08A, "#FFE08A".to_owned()));
    }
}
