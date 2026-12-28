//! The options of the tool in use: at the right of the picture, or below it in a narrow window. Design: `image-editor-*`
//! and `image-editor-narrow`.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, Div, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use leview_core::edit::{Geometry, MOST, MOST_TILT, Proportion};

use super::session::{Part, Session, Tool};
use super::{ImageEditor, PANEL};
use crate::i18n::{t, t_with};
use crate::player::bar::is_narrow;
use crate::ui::button::{Button, ButtonKind, IconButton};
use crate::ui::choice::{Tile, Tiles};
use crate::ui::focus::{TabOrder, focus_handle};
use crate::ui::icon::Icon;
use crate::ui::scroll::scrolled;
use crate::ui::slider::Slider;
use crate::ui::tokens::{
    CAPTION, STRONG, SUBTITLE, StyledText, TextStyle, Theme, size as sizes, space,
};

/// The height of the name of a control with its value.
pub(super) const CONTROL_HEAD: f32 = 28.0;

/// Each proportion: its identifier, the key of its name, and the size of its drawing.
const TILES: [(&str, &str, [f32; 2]); 6] = [
    ("crop-free", "edit-free", [22.0, 16.0]),
    ("crop-original", "edit-original", [22.0, 16.5]),
    ("crop-1-1", "edit-1-1", [18.0, 18.0]),
    ("crop-4-3", "edit-4-3", [22.0, 16.5]),
    ("crop-3-2", "edit-3-2", [24.0, 16.0]),
    ("crop-16-9", "edit-16-9", [26.0, 14.6]),
];

/// A value that is dragged from the middle.
struct Control {
    id: &'static str,
    label: &'static str,
    reset: [&'static str; 2],
    part: Part,
    /// In the units of the slider.
    value: i16,
    most: i16,
    text: SharedString,
}

const ADJUSTMENTS: [(&str, &str, [&str; 2], Part); 3] = [
    (
        "adjust-brightness",
        "edit-brightness",
        ["reset-brightness", "edit-reset-brightness"],
        Part::Brightness,
    ),
    (
        "adjust-contrast",
        "edit-contrast",
        ["reset-contrast", "edit-reset-contrast"],
        Part::Contrast,
    ),
    (
        "adjust-saturation",
        "edit-saturation",
        ["reset-saturation", "edit-reset-saturation"],
        Part::Saturation,
    ),
];

pub(super) fn caption(text: SharedString, cx: &App) -> Div {
    div()
        .text(CAPTION)
        .text_color(Theme::of(cx).colours.text_2)
        .child(text)
}

pub(super) fn column(gap: f32) -> Div {
    div().flex().flex_col().gap(px(gap))
}

/// Something that takes all the width that there is.
pub(super) fn wide(content: impl IntoElement) -> Div {
    div().flex().flex_col().flex_1().min_w_0().child(content)
}

impl ImageEditor {
    pub(super) fn panel(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_narrow = is_narrow(window);
        let (title, options, foot) = match self.session.tool() {
            Tool::Crop => {
                let options = self.crop_options(is_narrow, window, cx);
                ("edit-crop", options, Some(self.crop_buttons(cx)))
            }
            Tool::Rotate => ("edit-rotate", self.rotate_options(is_narrow, cx), None),
            Tool::Adjust => ("edit-adjust", self.adjust_options(is_narrow, cx), None),
            Tool::Draw => (
                "edit-draw",
                self.object_options(is_narrow, window, cx),
                None,
            ),
            Tool::Text => (
                "edit-text",
                self.object_options(is_narrow, window, cx),
                None,
            ),
            Tool::Shapes => (
                "edit-shapes",
                self.object_options(is_narrow, window, cx),
                None,
            ),
            Tool::Pixelate => (
                "edit-pixelate",
                self.object_options(is_narrow, window, cx),
                None,
            ),
        };
        let colours = Theme::of(cx).colours;
        let title = t(cx, title);
        let panel = div()
            .id("edit-panel")
            .debug_selector(|| "edit-panel".to_owned())
            .role(Role::Group)
            .aria_label(title.clone())
            .flex()
            .flex_none()
            .flex_col()
            .bg(colours.surface)
            .border_color(colours.line);
        if is_narrow {
            return panel
                .w_full()
                .gap(px(space::S12))
                .px(px(space::S16))
                .py(px(space::S12))
                .border_b_1()
                .child(options)
                // Its result is at the other side of the same row.
                .children(foot.map(|foot| {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_end()
                        .justify_between()
                        .gap(px(space::S8))
                        .child(self.result(STRONG, cx))
                        .child(foot)
                }))
                .into_any_element();
        }
        let body = scrolled("edit-options", None, false, window, cx, |body| {
            body.flex_1()
                .flex()
                .flex_col()
                .pt(px(space::S4))
                .px(px(space::S16))
                .pb(px(space::S16))
                .child(options)
        });
        panel
            .w(px(PANEL))
            .border_l_1()
            .child(
                div()
                    .id("edit-title")
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(title.clone())
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(sizes::TITLE_BAR))
                    .px(px(space::S16))
                    .text(STRONG)
                    .child(title),
            )
            .child(body)
            .children(foot.map(|foot| {
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .p(px(space::S16))
                    .border_t_1()
                    .border_color(colours.line)
                    .child(foot)
            }))
            .into_any_element()
    }

    /// The size of what would be saved.
    fn result(&self, style: TextStyle, cx: &App) -> Div {
        let size = self.size_text(cx);
        column(space::S4)
            .child(caption(t(cx, "edit-size"), cx))
            .child(
                div()
                    .id("edit-size")
                    .debug_selector(|| "edit-size".to_owned())
                    .role(Role::Status)
                    .accessibility_id("edit-size")
                    .aria_label(size.clone())
                    .text(style)
                    .tabular()
                    .whitespace_nowrap()
                    .child(size),
            )
    }

    fn crop_options(&self, is_narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let tiles = TILES
            .iter()
            .map(|(id, label, shape)| Tile {
                id,
                label: t(cx, label),
                shape: *shape,
                is_dashed: *id == TILES[0].0,
            })
            .collect();
        let chosen = Proportion::ALL
            .iter()
            .position(|proportion| *proportion == self.session.proportion());
        let this = cx.weak_entity();
        let tiles = Tiles::new(
            "crop-proportion",
            t(cx, "edit-proportion"),
            tiles,
            if is_narrow { 6 } else { 3 },
            chosen.unwrap_or(0),
            move |place, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.leave_control(window, cx);
                    this.act(|session| session.keep(Proportion::ALL[place]), cx);
                });
            },
        );
        if is_narrow {
            return column(space::S8).child(tiles);
        }
        let frame = focus_handle("crop-frame", TabOrder::Content, window, cx);
        let is_on_frame = self.session.is_framing() && Self::is_on_frame(&frame, window);
        column(space::S16)
            .child(tiles)
            .child(self.result(SUBTITLE, cx))
            .when(is_on_frame, |options| {
                options.child(caption(t(cx, "edit-frame-help"), cx))
            })
    }

    fn crop_buttons(&self, cx: &mut Context<Self>) -> Div {
        let reset = Button::new("crop-reset", t(cx, "edit-reset"))
            .disabled(!self.session.is_cropped())
            .on_click(Self::press(cx, |this, cx| {
                this.act(Session::reset_crop, cx);
            }));
        let can_apply = self.session.has_moved_frame();
        let apply = Button::new("crop-apply", t(cx, "edit-apply"))
            .kind(if can_apply {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            })
            .shortcut(t(cx, "shortcut-accept"))
            .disabled(!can_apply)
            .on_click(Self::press(cx, |this, cx| this.act(Session::apply, cx)));
        div().flex().gap(px(space::S8)).child(reset).child(apply)
    }

    fn rotate_options(&self, is_narrow: bool, cx: &mut Context<Self>) -> Div {
        let button = |id, icon, label, act: fn(&mut Geometry), cx: &mut Context<Self>| {
            let label = t(cx, label);
            let press = Self::press(cx, move |this, cx| {
                this.act(|session| session.turn(act), cx);
            });
            wide(Button::new(id, label).icon(icon).on_click(press))
        };
        let left = button(
            "turn-left",
            Icon::RotateLeft,
            "edit-left",
            |geometry| geometry.turn(-1),
            cx,
        );
        let right = button(
            "turn-right",
            Icon::RotateRight,
            "edit-right",
            |geometry| geometry.turn(1),
            cx,
        );
        let across = button(
            "flip-across",
            Icon::FlipHorizontal,
            "edit-across",
            Geometry::flip_across,
            cx,
        );
        let down = button(
            "flip-down",
            Icon::FlipVertical,
            "edit-down",
            Geometry::flip_down,
            cx,
        );
        let row = || div().flex().gap(px(space::S8));
        let group = |id, label, buttons: Div, cx: &App| {
            let label = t(cx, label);
            let group = div()
                .id(id)
                .role(Role::Group)
                .aria_label(label.clone())
                .flex()
                .flex_col()
                .gap(px(space::S8));
            group
                .when(!is_narrow, |group| group.child(caption(label, cx)))
                .child(buttons)
        };
        let turns = group("edit-turn", "edit-turn", row().child(left).child(right), cx);
        let flips = if is_narrow {
            row().child(across).child(down)
        } else {
            column(space::S8).child(across).child(down)
        };
        let flips = group("edit-flip", "edit-flip", flips, cx);
        let tilt = self.session.tilt();
        let straighten = self.control(
            Control {
                id: "edit-tilt",
                label: "edit-straighten",
                reset: ["reset-tilt", "edit-reset-straighten"],
                part: Part::Tilt,
                value: tilt,
                most: MOST_TILT,
                text: self.angle(tilt, cx),
            },
            cx,
        );
        let ends = caption(self.angle(-MOST_TILT, cx), cx)
            .flex()
            .justify_between()
            .tabular()
            .child(self.angle(0, cx))
            .child(self.angle(MOST_TILT, cx));
        column(if is_narrow { space::S8 } else { space::S16 })
            .child(turns)
            .child(flips)
            .child(
                column(space::S4)
                    .child(straighten)
                    .when(!is_narrow, |straighten| straighten.child(ends)),
            )
    }

    /// `-3.5°`, from tenths of a degree.
    fn angle(&self, tilt: i16, cx: &App) -> SharedString {
        let angle = f64::from(tilt) / 10.0;
        let angle = match &self.regional {
            Some(regional) => regional.decimal(angle, 1),
            None => angle.to_string(),
        };
        t_with(cx, "edit-angle", "angle", angle)
    }

    fn adjust_options(&self, is_narrow: bool, cx: &mut Context<Self>) -> Div {
        let adjust = self.session.adjust();
        let controls = ADJUSTMENTS.map(|(id, label, reset, part)| {
            let value = match part {
                Part::Brightness => adjust.brightness,
                Part::Contrast => adjust.contrast,
                _ => adjust.saturation,
            };
            let text = if value == 0 {
                "0".into()
            } else {
                format!("{value:+}").into()
            };
            self.control(
                Control {
                    id,
                    label,
                    reset,
                    part,
                    value: value.into(),
                    most: MOST.into(),
                    text,
                },
                cx,
            )
        });
        column(if is_narrow { space::S4 } else { space::S16 }).children(controls)
    }

    fn set(&mut self, part: Part, value: f64, cx: &mut Context<Self>) {
        let value = value.round();
        self.act(
            |session| match part {
                Part::Tilt => session.set_tilt(value as i16),
                part => session.set_adjust(part, value as i8),
            },
            cx,
        );
    }

    fn control(&self, control: Control, cx: &mut Context<Self>) -> Div {
        let Control {
            id,
            label,
            reset: [reset, reset_label],
            part,
            value,
            most,
            text,
        } = control;
        let label = t(cx, label);
        let this = cx.weak_entity();
        let begun = this.clone();
        let slider = Slider::centred(
            id,
            label.clone(),
            [value.into(), most.into(), 1.0],
            text.clone(),
            move |value, _, _, cx| {
                let _ = this.update(cx, |this, cx| this.set(part, value, cx));
            },
        )
        // Each drag is a step, and each key until it goes up.
        .on_begin(move |_, cx| {
            let _ = begun.update(cx, |this, _| this.session.settle());
        });
        let reset = IconButton::new(reset, Icon::Reset, t(cx, reset_label))
            .small()
            .disabled(value == 0)
            .on_click(Self::press(cx, move |this, cx| {
                this.session.settle();
                this.set(part, 0.0, cx);
                this.session.settle();
            }));
        column(space::S4)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .min_h(px(CONTROL_HEAD))
                    .child(caption(label, cx))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::S4))
                            .child(div().tabular().child(text))
                            .child(reset),
                    ),
            )
            .child(slider)
    }
}
