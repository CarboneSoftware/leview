//! The options of what goes over the picture: how a stroke, a text or a shape looks, how much an area hides, and what is done
//! with the selected one. Design: `image-editor-draw-*`, `image-editor-text-*`, `image-editor-shapes-*`,
//! `image-editor-pixelate-*` and `image-editor-selected-*`.

use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Context, Div, Entity, InteractiveElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px, text,
};
use leview_core::edit::{Figure, Kind, LEAST_OPACITY, MOST_THICKNESS, STRENGTHS, TEXT_SIZES};
use leview_core::trace;

use super::ImageEditor;
use super::canvas::Canvas;
use super::panel::{CONTROL_HEAD, caption, column, wide};
use super::selection::{figure_name, help_of, name_of};
use super::session::{Look, Part};
use crate::i18n::{t, t_with};
use crate::ui::button::{Button, IconButton};
use crate::ui::choice::{Custom, Segments, Swatches};
use crate::ui::colour_picker::{Began, ColourPicker, Picked};
use crate::ui::focus::{TabOrder, focus_handle};
use crate::ui::icon::Icon;
use crate::ui::number_field::{NumberEvent, NumberField};
use crate::ui::select::{Choice, Chosen, PutAway, Select};
use crate::ui::slider::Slider;
use crate::ui::tokens::{StyledText, Theme, colour, space};

/// The colours that are offered for what goes over a picture: their identifiers and the keys of their names.
const COLOURS: [(&str, &str, u32); 8] = [
    ("colour-white", "edit-white", 0xFFFFFF),
    ("colour-black", "edit-black", 0x1A1A1A),
    ("colour-red", "edit-red", 0xE5383B),
    ("colour-orange", "edit-orange", 0xF77F00),
    ("colour-yellow", "edit-yellow", 0xFFD60A),
    ("colour-green", "edit-green", 0x2A9D4A),
    ("colour-blue", "edit-blue", 0x1E6FD9),
    ("colour-purple", "edit-purple", 0x8E44C9),
];

const FIGURES: [(&str, Figure, Icon); 5] = [
    ("shape-rectangle", Figure::Rectangle, Icon::Rectangle),
    ("shape-ellipse", Figure::Ellipse, Icon::Ellipse),
    ("shape-triangle", Figure::Triangle, Icon::Triangle),
    ("shape-line", Figure::Line, Icon::Line),
    ("shape-arrow", Figure::Arrow, Icon::Arrow),
];

/// The controls that remember something.
pub(super) struct Controls {
    font: Entity<Select>,
    size: Entity<NumberField>,
    picker: Entity<ColourPicker>,
    _events: [Subscription; 5],
}

impl Controls {
    pub(super) fn new(window: &mut Window, cx: &mut Context<ImageEditor>) -> Self {
        let font = Select::new("text-font", "edit-font", window, cx);
        let [_, most] = TEXT_SIZES;
        let size = NumberField::new(
            "text-size",
            "edit-letter-size",
            most,
            most,
            "px".into(),
            window,
            cx,
        );
        let picker = ColourPicker::new(0, window, cx);
        let events = [
            cx.subscribe_in(&font, window, |this, _, Chosen(name), window, cx| {
                let look = Look::Font(name.to_string());
                this.in_turn(false, window, cx, move |this, window, cx| {
                    this.restyle(&look, None, cx);
                    this.leave_control(window, cx);
                });
            }),
            cx.subscribe_in(&size, window, |this, _, event, window, cx| {
                let event = *event;
                this.in_turn(false, window, cx, move |this, window, cx| match event {
                    NumberEvent::Changed(Some(size)) if is_size(size) => {
                        this.restyle(&Look::LetterSize(size), Some(Part::LetterSize), cx);
                    }
                    // It is on its way to be a size.
                    NumberEvent::Changed(_) => {}
                    NumberEvent::Begun => this.session.settle(),
                    // The next size is another step. The focus may go away late, when something else is already changing.
                    NumberEvent::Done => this.session.settle_part(Part::LetterSize),
                    NumberEvent::Entered => {
                        this.session.settle_part(Part::LetterSize);
                        window.focus(&this.home(), cx);
                    }
                });
            }),
            cx.subscribe_in(&picker, window, |this, _, Picked(colour), window, cx| {
                let look = Look::Colour(*colour);
                this.in_turn(false, window, cx, move |this, _, cx| {
                    this.restyle(&look, Some(Part::Colour), cx);
                });
            }),
            // Each drag, each key and each code is a step.
            cx.subscribe_in(&picker, window, |this, _, _: &Began, window, cx| {
                this.in_turn(false, window, cx, |this, window, cx| {
                    this.session.settle();
                    this.leave_control(window, cx);
                });
            }),
            cx.subscribe_in(&font, window, |this, _, _: &PutAway, window, cx| {
                this.in_turn(false, window, cx, |this, window, cx| {
                    this.leave_control(window, cx);
                });
            }),
        ];
        Self {
            font,
            size,
            picker,
            _events: events,
        }
    }
}

impl ImageEditor {
    /// The fonts are ready, and the user can choose one.
    pub(super) fn give_fonts(&mut self, canvas: &Canvas, cx: &mut Context<Self>) {
        let fonts = canvas.fonts().clone();
        // The interface shows a name in its own font only when its file has already been read.
        let prepare = move |name: &SharedString, cx: &App| {
            let (fonts, name) = (fonts.clone(), name.clone());
            cx.background_spawn(async move {
                let warmed = fonts.warm(&name);
                drop(fonts);
                warmed
                    .inspect_err(|error| trace::failure("font_failed", error))
                    .is_ok()
            })
        };
        let choices = canvas.families().iter().map(|family| {
            let name = SharedString::from(family.name.clone());
            Choice {
                font: family.is_legible.then(|| name.clone()),
                name,
            }
        });
        let choices = choices.collect();
        self.controls
            .font
            .update(cx, |font, cx| font.set_choices(choices, prepare, cx));
    }

    /// The controls show what is selected.
    pub(super) fn follow_options(&mut self, window: &Window, cx: &mut Context<Self>) {
        // What the user has just chosen in them may be waiting, and it would be put back to what it was.
        if self.is_busy() {
            return;
        }
        let Some(style) = self.session.style() else {
            return;
        };
        if let Kind::Text(text) = &style {
            self.controls
                .font
                .update(cx, |font, cx| font.follow(&text.font, cx));
            // While the user writes a number, it stays as it is written.
            self.controls.size.update(cx, |size, cx| {
                if !size.is_focused(window, cx) || size.number(cx).is_some_and(is_size) {
                    size.set(Some(text.size), cx);
                }
            });
        }
        if let Some(colour) = style.colour() {
            self.controls
                .picker
                .update(cx, |picker, cx| picker.follow(colour, cx));
        }
    }

    /// Writes in the size field, and says what it has when it is drawn again.
    #[cfg(test)]
    pub fn write_size_for_test(
        &mut self,
        size: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<u32> {
        let field = self.controls.size.clone();
        field.update(cx, |field, cx| field.write_for_test(size, window, cx));
        self.follow_options(window, cx);
        field.read(cx).number(cx)
    }

    pub(super) fn restyle(&mut self, look: &Look, part: Option<Part>, cx: &mut Context<Self>) {
        if part.is_none() {
            self.session.settle();
        }
        self.act(|session| session.restyle(look, part), cx);
        // A text without letters is not in the session yet.
        self.sync_typing(cx);
        cx.notify();
    }

    pub(super) fn object_options(
        &self,
        is_narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(style) = self.session.style() else {
            return div();
        };
        let gap = if is_narrow { space::S8 } else { space::S16 };
        let colours = style.colour();
        let colours = colours.map(|colour| self.colours(colour, is_narrow, cx));
        if is_narrow
            && self.is_picking
            && let Some(colours) = colours
        {
            // There is no room for the rest until the user has chosen.
            return colours;
        }
        let options = match &style {
            Kind::Stroke(stroke) => {
                let thickness = self.thickness("edit-thickness", stroke.thickness, cx);
                let opacity = self.opacity(stroke.opacity, cx);
                column(gap)
                    .children(colours)
                    .map(|options| pair(options, thickness, opacity, is_narrow))
            }
            Kind::Shape(shape) => {
                let figures = self.figures(shape.figure, is_narrow, cx);
                let has_inside = shape.figure.has_inside();
                let style = has_inside.then(|| self.solidity(shape.is_solid, is_narrow, cx));
                let opacity = self.opacity(shape.opacity, cx);
                // What is solid has no outline.
                let is_outlined = !(has_inside && shape.is_solid);
                let thickness = is_outlined
                    .then(|| self.thickness("edit-outline-thickness", shape.thickness, cx));
                let head = if is_narrow {
                    let row = div().flex().items_center().gap(px(space::S16));
                    row.child(figures).children(style.map(wide))
                } else {
                    column(gap).child(figures).children(style)
                };
                let options = column(gap).child(head).children(colours);
                match thickness {
                    Some(thickness) => pair(options, opacity, thickness, is_narrow),
                    None => options.child(opacity),
                }
            }
            Kind::Text(text) => {
                let letter =
                    |id, letter, is_slanted, label, look: Look, is_on, cx: &mut Context<Self>| {
                        IconButton::letter(id, t(cx, letter), is_slanted, t(cx, label))
                            .toggled(is_on)
                            .on_click(Self::press(cx, move |this, cx| {
                                this.restyle(&look, None, cx);
                            }))
                    };
                let bold = letter(
                    "text-bold",
                    "edit-bold-letter",
                    false,
                    "edit-bold",
                    Look::Bold(!text.is_bold),
                    text.is_bold,
                    cx,
                );
                let italic = letter(
                    "text-italic",
                    "edit-italic-letter",
                    true,
                    "edit-italic",
                    Look::Italic(!text.is_italic),
                    text.is_italic,
                    cx,
                );
                let size = div()
                    .flex()
                    .items_end()
                    .gap(px(space::S8))
                    .child(wide(self.controls.size.clone()))
                    .child(bold)
                    .child(italic);
                let font = self.controls.font.clone();
                let head = if is_narrow {
                    let row = div().flex().gap(px(space::S8));
                    row.child(wide(font)).child(wide(size))
                } else {
                    column(gap).child(font).child(size)
                };
                column(gap).child(head).children(colours)
            }
            Kind::Pixelate(pixelate) => {
                let help = div().text_color(Theme::of(cx).colours.text_2);
                column(gap)
                    .child(help.child(text!(t(cx, "edit-pixelate-help"))))
                    .child(self.strength(pixelate.strength, cx))
            }
        };
        let is_selected = self.session.selected().is_some();
        options
            .when(is_selected, |options| {
                options.child(self.deeds(&style, is_narrow, cx))
            })
            .children(self.help(&style, is_narrow, window, cx))
    }

    fn colours(&self, now: u32, is_narrow: bool, cx: &mut Context<Self>) -> Div {
        let offered = COLOURS.iter().position(|(_, _, value)| *value == now);
        let chosen = offered.filter(|_| !self.is_picking);
        let colours = COLOURS
            .iter()
            .map(|(id, label, value)| (*id, t(cx, label), colour(*value)))
            .collect();
        let custom = Custom {
            id: "colour-custom",
            label: t(cx, "accent-custom"),
        };
        let this = cx.weak_entity();
        let label = t(cx, "edit-colour");
        let swatches = Swatches::new(
            "edit-colours",
            label.clone(),
            colours,
            custom,
            Some(chosen.unwrap_or(COLOURS.len())),
            move |place, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.in_turn(false, window, cx, move |this, window, cx| {
                        this.choose_colour(place, cx);
                        this.leave_control(window, cx);
                    });
                });
            },
        )
        .small(colour(now));
        let picker = self.controls.picker.clone();
        if self.is_picking {
            picker.update(cx, |picker, cx| picker.stack(!is_narrow, cx));
        }
        column(space::S8)
            .when(!is_narrow, |colours| colours.child(caption(label, cx)))
            .child(swatches)
            .when(self.is_picking, |colours| colours.child(picker))
    }

    /// Chooses one of those that are offered or, after the last one, opens the picker for any other one.
    fn choose_colour(&mut self, place: usize, cx: &mut Context<Self>) {
        let colour = COLOURS.get(place).map(|(_, _, value)| *value);
        // Pressing the last one again puts the picker away.
        self.is_picking = colour.is_none() && !self.is_picking;
        if let Some(colour) = colour {
            self.restyle(&Look::Colour(colour), None, cx);
        }
        cx.notify();
    }

    fn figures(&self, now: Figure, is_narrow: bool, cx: &mut Context<Self>) -> Div {
        let label = t(cx, "edit-shape");
        let buttons = FIGURES.map(|(id, figure, icon)| {
            IconButton::new(id, icon, t(cx, figure_name(figure)))
                .toggled(figure == now)
                .on_click(Self::press(cx, move |this, cx| {
                    this.act(|session| session.choose_figure(figure), cx);
                }))
        });
        let row = div()
            .id("edit-figures")
            .role(Role::Group)
            .aria_label(label.clone())
            .flex()
            .gap(px(space::S4))
            .children(buttons);
        column(space::S8)
            .when(!is_narrow, |figures| figures.child(caption(label, cx)))
            .child(row)
    }

    fn solidity(&self, is_solid: bool, is_narrow: bool, cx: &mut Context<Self>) -> Div {
        let label = t(cx, "edit-style");
        let this = cx.weak_entity();
        let options = vec![
            ("style-outline", t(cx, "edit-outline")),
            ("style-solid", t(cx, "edit-solid")),
        ];
        let segments = Segments::new(
            "edit-solidity",
            label.clone(),
            options,
            usize::from(is_solid),
            move |place, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.in_turn(false, window, cx, move |this, window, cx| {
                        this.restyle(&Look::Solid(place == 1), None, cx);
                        this.leave_control(window, cx);
                    });
                });
            },
        );
        column(space::S8)
            .when(!is_narrow, |style| style.child(caption(label, cx)))
            .child(segments)
    }

    fn thickness(&self, label: &'static str, now: u32, cx: &mut Context<Self>) -> Div {
        let text = t_with(cx, "edit-pixels", "pixels", now);
        let range = [now.into(), MOST_THICKNESS.into()];
        let look = |value: f64| Look::Thickness((value.round() as u32).max(1));
        self.measure(
            "edit-thickness",
            label,
            range,
            text,
            Part::Thickness,
            look,
            cx,
        )
    }

    fn opacity(&self, now: u8, cx: &mut Context<Self>) -> Div {
        let text = t_with(cx, "image-percentage", "percent", now.to_string());
        let look = |value: f64| Look::Opacity((value.round() as u8).max(LEAST_OPACITY));
        self.measure(
            "edit-opacity",
            "edit-opacity",
            [now.into(), 100.0],
            text,
            Part::Opacity,
            look,
            cx,
        )
    }

    fn strength(&self, now: u8, cx: &mut Context<Self>) -> Div {
        let [least, most] = STRENGTHS;
        let look = |value: f64| Look::Strength((value.round() as u8).max(STRENGTHS[0]));
        self.measure(
            "edit-strength",
            "edit-strength",
            [now.max(least).into(), most.into()],
            now.to_string().into(),
            Part::Strength,
            look,
            cx,
        )
    }

    /// A value from nothing to the most, with its name and its text over the rail.
    #[allow(clippy::too_many_arguments, reason = "each one is of the control")]
    fn measure(
        &self,
        id: &'static str,
        label: &'static str,
        [now, most]: [f64; 2],
        text: SharedString,
        part: Part,
        look: fn(f64) -> Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let label = t(cx, label);
        let (this, begun) = (cx.weak_entity(), cx.weak_entity());
        let slider = Slider::new(
            id,
            label.clone(),
            [now, most, 1.0],
            text.clone(),
            move |value, _, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.in_turn(false, window, cx, move |this, _, cx| {
                        this.restyle(&look(value), Some(part), cx);
                    });
                });
            },
        )
        // Each drag is a step, and each key until it goes up.
        .on_begin(move |window, cx| {
            let _ = begun.update(cx, |this, cx| {
                this.in_turn(false, window, cx, |this, _, _| this.session.settle());
            });
        });
        column(space::S4)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .min_h(px(CONTROL_HEAD))
                    .child(caption(label, cx))
                    .child(div().tabular().child(text)),
            )
            .child(slider)
    }

    /// What is done with the selected object.
    fn deeds(&self, style: &Kind, is_narrow: bool, cx: &mut Context<Self>) -> Div {
        let [is_under, is_over] = self.session.can_reorder();
        let kind = t(cx, &format!("{}-inside", name_of(style)));
        let delete = t_with(cx, "edit-delete", "object", kind.to_string());
        let (front, back) = (t(cx, "edit-to-front"), t(cx, "edit-to-back"));
        let reorder = |to_front: bool, cx: &mut Context<Self>| {
            Self::press(cx, move |this, cx| {
                this.act(|session| session.reorder(to_front), cx);
            })
        };
        let remove = cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
            this.in_turn(false, window, cx, Self::delete_object);
        });
        if is_narrow {
            return div()
                .flex()
                .items_center()
                .gap(px(space::S4))
                .child(
                    IconButton::new("object-front", Icon::Up, front)
                        .disabled(!is_under)
                        .on_click(reorder(true, cx)),
                )
                .child(
                    IconButton::new("object-back", Icon::Down, back)
                        .disabled(!is_over)
                        .on_click(reorder(false, cx)),
                )
                .child(
                    IconButton::new("object-delete", Icon::Trash, delete)
                        .shortcut(t(cx, "shortcut-delete"))
                        .on_click(remove),
                );
        }
        column(space::S8)
            .pt(px(space::S16))
            .border_t_1()
            .border_color(Theme::of(cx).colours.line)
            .child(
                Button::new("object-front", front)
                    .icon(Icon::Up)
                    .disabled(!is_under)
                    .on_click(reorder(true, cx)),
            )
            .child(
                Button::new("object-back", back)
                    .icon(Icon::Down)
                    .disabled(!is_over)
                    .on_click(reorder(false, cx)),
            )
            .child(
                Button::new("object-delete", delete)
                    .icon(Icon::Trash)
                    .shortcut(t(cx, "shortcut-delete"))
                    .on_click(remove),
            )
    }

    /// What the keys do, for who uses the keyboard.
    fn help(
        &self,
        style: &Kind,
        is_narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if is_narrow || !window.last_input_was_keyboard() || self.typing.is_some() {
            return None;
        }
        let focused = self.focused_object(window);
        let focused = focused.and_then(|id| self.session.object(id));
        let canvas = focus_handle("edit-canvas", TabOrder::Content, window, cx);
        let key = match style {
            _ if let Some(object) = focused => help_of(&object.kind),
            Kind::Text(_) if canvas.is_focused(window) => "edit-new-text-help",
            Kind::Shape(_) if canvas.is_focused(window) => "edit-new-shape-help",
            Kind::Pixelate(_) if canvas.is_focused(window) => "edit-new-area-help",
            _ => return None,
        };
        Some(caption(t(cx, key), cx))
    }
}

fn is_size(size: u32) -> bool {
    (TEXT_SIZES[0]..=TEXT_SIZES[1]).contains(&size)
}

/// Two controls, one under the other or side by side.
fn pair(options: Div, one: Div, other: Div, is_narrow: bool) -> Div {
    if is_narrow {
        let row = div().flex().gap(px(space::S16));
        options.child(row.child(wide(one)).child(wide(other)))
    } else {
        options.child(one).child(other)
    }
}
