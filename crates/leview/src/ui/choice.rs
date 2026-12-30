//! One of several options that are all in view: words side by side, or colours. Tab stops once in the whole group,
//! and the arrows choose inside it.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    App, Div, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    RenderOnce, Rgba, Role, SharedString, Stateful, StatefulInteractiveElement, Styled, Toggled,
    Window, div, px,
};

use super::announced::disabled;
use super::focus::{CONTROL, TabOrder, focus_handle, focus_ring};
use super::icon::{Icon, icon};
use super::reach::reachable;
use super::tokens::{BODY, STRONG, StyledText, Theme, radius, size, space};
use super::tooltip::Tooltip;

const OPTION_HEIGHT: f32 = 30.0;
/// The options touch each other, so their ring is drawn inside.
const OPTION_RING: f32 = -1.0;
const SWATCH_ICON: f32 = 18.0;
/// The same of those of an editor.
const SMALL_SWATCH: f32 = 24.0;
const SMALL_SWATCH_ICON: f32 = 16.0;
const SMALL_MARK: f32 = 1.0 + 3.0;
/// From the inner edge of the border of a swatch to the outer edge of the mark of the chosen one, which is like the
/// focus ring of the other controls. The focus ring goes around the mark, 3 px further.
const MARK: f32 = 1.0 + space::S4;
/// How much of the colours is seen while something else decides.
const UNUSED: f32 = 0.45;

/// Those of a tile, of the drawing in it and of the line of the drawing.
const TILE_HEIGHT: f32 = 64.0;
const SHAPE_HEIGHT: f32 = 20.0;
const SHAPE_LINE: f32 = 1.5;

type ChooseHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The options of a group, and which one is chosen.
struct Group {
    options: Vec<(&'static str, SharedString)>,
    chosen: Option<usize>,
    disabled: bool,
    on_choose: ChooseHandler,
}

impl Group {
    /// The option that Tab stops at.
    fn stop(&self) -> usize {
        self.chosen.unwrap_or(0)
    }

    /// Where a key goes from the option with the focus.
    fn after(&self, key: &str) -> Option<usize> {
        let (last, at) = (self.options.len() - 1, self.stop());
        match key {
            "left" | "up" => Some(at.checked_sub(1).unwrap_or(last)),
            "right" | "down" => Some(if at == last { 0 } else { at + 1 }),
            "home" => Some(0),
            "end" => Some(last),
            _ => None,
        }
    }

    /// What every option has, whatever it looks like.
    fn option(
        &self,
        place: usize,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let (id, label) = self.options[place].clone();
        let choose = self.on_choose.clone();
        let moves: Vec<_> = ["left", "right", "up", "down", "home", "end"]
            .into_iter()
            .filter_map(|key| Some((key, self.after(key)?)))
            .collect();
        let by_key = self.on_choose.clone();
        let option = div().id(id);
        let option = if self.disabled {
            option
        } else {
            reachable(option, id, focus, window, cx)
        };
        option
            .debug_selector(|| id.to_owned())
            .role(Role::RadioButton)
            .accessibility_id(id)
            .aria_label(label)
            .aria_toggled(Toggled::from(self.chosen == Some(place)))
            .aria_position_in_set(place + 1)
            .aria_size_of_set(self.options.len())
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .when(!self.disabled, |option| {
                option
                    .cursor_pointer()
                    .on_click(move |_, window, cx| choose(place, window, cx))
            })
            .when(place == self.stop() && !self.disabled, |option| {
                option.track_focus(focus).key_context(CONTROL).on_key_down(
                    move |event: &KeyDownEvent, window, cx| {
                        if event.keystroke.modifiers.modified() {
                            return;
                        }
                        let key = event.keystroke.key.as_str();
                        if let Some((_, to)) = moves.iter().find(|(name, _)| *name == key) {
                            cx.stop_propagation();
                            by_key(*to, window, cx);
                        }
                    },
                )
            })
    }
}

fn group(id: &'static str, label: SharedString) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(|| id.to_owned())
        .role(Role::RadioGroup)
        .accessibility_id(id)
        .aria_label(label)
        .flex()
}

/// Words side by side, all of the same width.
#[derive(IntoElement)]
pub struct Segments {
    id: &'static str,
    label: SharedString,
    group: Group,
}

impl Segments {
    /// Each option has the identifier that UI Automation reports and its text.
    pub fn new(
        id: &'static str,
        label: SharedString,
        options: Vec<(&'static str, SharedString)>,
        chosen: usize,
        on_choose: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id,
            label,
            group: Group {
                options,
                chosen: Some(chosen),
                disabled: false,
                on_choose: Rc::new(on_choose),
            },
        }
    }
}

impl Segments {
    /// They show what is chosen and cannot be changed.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.group.disabled = disabled;
        self
    }
}

impl RenderOnce for Segments {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Theme {
            colours, accent, ..
        } = Theme::of(cx);
        let Self {
            id,
            label,
            group: options,
        } = self;
        let focus = focus_handle(id, TabOrder::Content, window, cx);
        let last = options.options.len() - 1;
        let is_disabled = options.disabled;
        let all = (0..=last).map(|place| {
            let text = options.options[place].1.clone();
            let is_chosen = options.chosen == Some(place);
            let option = options
                .option(place, &focus, window, cx)
                .flex_1()
                .min_w_0()
                .min_h(px(OPTION_HEIGHT))
                .px(px(space::S12))
                .whitespace_nowrap()
                .text(if is_chosen { STRONG } else { BODY })
                .when(place > 0, |option| {
                    option.border_l_1().border_color(colours.line)
                })
                // The corners of the group do not cut what is in them.
                .when(place == 0, |option| {
                    option.rounded_l(px(radius::CONTROL - 1.0))
                })
                .when(place == last, |option| {
                    option.rounded_r(px(radius::CONTROL - 1.0))
                })
                .map(|option| {
                    if is_chosen {
                        option
                            .bg(accent.fill)
                            .text_color(accent.on_fill)
                            .when(!is_disabled, |option| {
                                option
                                    .hover(|style| style.bg(accent.fill_hover))
                                    .active(|style| style.bg(accent.fill_pressed))
                            })
                            .child(edge(accent.ui))
                    } else if is_disabled {
                        option
                    } else {
                        option
                            .hover(|style| style.bg(colours.hover))
                            .active(|style| style.bg(colours.pressed))
                    }
                })
                .child(text)
                .children(
                    (place == options.stop())
                        .then(|| {
                            let ring =
                                focus_ring(&focus, OPTION_RING, radius::CONTROL, window, cx)?;
                            // Its colour has to be seen over the accent.
                            Some(ring.when(is_chosen, |ring| ring.border_color(accent.on_fill)))
                        })
                        .flatten(),
                );
            if is_disabled {
                disabled(option).into_any_element()
            } else {
                option.into_any_element()
            }
        });
        group(id, label)
            .w_full()
            .border_1()
            .border_color(colours.line_strong)
            .rounded(px(radius::CONTROL))
            .bg(colours.raised)
            .children(all.collect::<Vec<_>>())
    }
}

/// A tile with a small drawing of a rectangle and a word.
pub struct Tile {
    pub id: &'static str,
    pub label: SharedString,
    /// Width and height of the drawing, in design pixels.
    pub shape: [f32; 2],
    pub is_dashed: bool,
}

/// Proportions to choose from, in rows.
#[derive(IntoElement)]
pub struct Tiles {
    id: &'static str,
    label: SharedString,
    shapes: Vec<([f32; 2], bool)>,
    columns: u16,
    group: Group,
}

impl Tiles {
    /// `columns` is how many there are in each row.
    pub fn new(
        id: &'static str,
        label: SharedString,
        tiles: Vec<Tile>,
        columns: u16,
        chosen: usize,
        on_choose: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        let shape = |tile: &Tile| (tile.shape, tile.is_dashed);
        Self {
            id,
            label,
            shapes: tiles.iter().map(shape).collect(),
            columns,
            group: Group {
                options: tiles
                    .into_iter()
                    .map(|tile| (tile.id, tile.label))
                    .collect(),
                chosen: Some(chosen),
                disabled: false,
                on_choose: Rc::new(on_choose),
            },
        }
    }
}

impl RenderOnce for Tiles {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Theme {
            colours, accent, ..
        } = Theme::of(cx);
        let focus = focus_handle(self.id, TabOrder::Content, window, cx);
        let options = self.group;
        let all = self.shapes.into_iter().enumerate().map(|(place, shape)| {
            let ([width, height], is_dashed) = shape;
            let is_chosen = options.chosen == Some(place);
            let (edge, text) = if is_chosen {
                (accent.ui, accent.on_fill)
            } else {
                (colours.line_strong, colours.text)
            };
            let drawing = div()
                .w(px(width))
                .h(px(height))
                .border(px(SHAPE_LINE))
                .border_color(text)
                .when(is_dashed, |shape| shape.border_dashed());
            options
                .option(place, &focus, window, cx)
                .flex_col()
                .gap(px(space::S4))
                .min_w_0()
                .h(px(TILE_HEIGHT))
                .border_1()
                .border_color(edge)
                .rounded(px(radius::CONTROL))
                .whitespace_nowrap()
                .text_color(text)
                .text(if is_chosen { STRONG } else { BODY })
                .map(|tile| {
                    let [fill, hover, pressed] = if is_chosen {
                        [accent.fill, accent.fill_hover, accent.fill_pressed]
                    } else {
                        [colours.raised, colours.hover, colours.pressed]
                    };
                    tile.bg(fill)
                        .hover(|style| style.bg(hover))
                        .active(|style| style.bg(pressed))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(SHAPE_HEIGHT))
                        .child(drawing),
                )
                .child(options.options[place].1.clone())
                .children(
                    (place == options.stop())
                        .then(|| {
                            let ring = 1.0 + space::S4;
                            let corner = radius::CONTROL + space::S4;
                            focus_ring(&focus, ring, corner, window, cx)
                        })
                        .flatten(),
                )
        });
        group(self.id, self.label)
            .grid()
            .grid_cols(self.columns)
            .gap(px(space::S8))
            .children(all.collect::<Vec<_>>())
    }
}

/// The edge of the chosen option, which is seen even if its accent is like the background.
fn edge(colour: Rgba) -> Div {
    div()
        .absolute()
        .inset(px(-1.0))
        .border_1()
        .border_color(colour)
        .rounded(px(radius::CONTROL))
}

/// What the last swatch is, which opens the way to any other colour.
#[derive(Clone)]
pub struct Custom {
    pub id: &'static str,
    pub label: SharedString,
}

/// Colours to choose from, and one more option for any other colour.
#[derive(IntoElement)]
pub struct Swatches {
    id: &'static str,
    label: SharedString,
    colours: Vec<Rgba>,
    group: Group,
    /// Those of an editor are smaller, and the last one has the colour that was chosen with it.
    small: Option<Rgba>,
}

impl Swatches {
    /// Without a chosen one, something else decides the colour, and these are only offered.
    pub fn new(
        id: &'static str,
        label: SharedString,
        colours: Vec<(&'static str, SharedString, Rgba)>,
        custom: Custom,
        chosen: Option<usize>,
        on_choose: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        let mut options: Vec<_> = colours
            .iter()
            .map(|(id, label, _)| (*id, label.clone()))
            .collect();
        options.push((custom.id, custom.label));
        Self {
            id,
            label,
            colours: colours.into_iter().map(|(_, _, colour)| colour).collect(),
            group: Group {
                options,
                chosen,
                disabled: false,
                on_choose: Rc::new(on_choose),
            },
            small: None,
        }
    }

    /// The size of those of an editor. `chosen` is the colour in use, which the last one shows if it is none of the others.
    pub fn small(mut self, chosen: Rgba) -> Self {
        self.small = Some(chosen);
        self
    }
}

impl RenderOnce for Swatches {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Theme {
            colours, accent, ..
        } = Theme::of(cx);
        let Self {
            id,
            label,
            colours: swatches,
            group: options,
            small,
        } = self;
        let focus = focus_handle(id, TabOrder::Content, window, cx);
        let all = (0..options.options.len()).map(|place| {
            let is_chosen = options.chosen == Some(place);
            let colour = swatches.get(place).copied();
            let (side, mark, image_side) = match small {
                Some(_) => (SMALL_SWATCH, SMALL_MARK, SMALL_SWATCH_ICON),
                None => (size::BUTTON, MARK, SWATCH_ICON),
            };
            let (fill, over) = match colour {
                // Every accent of Leview is legible under white.
                Some(colour) => (Some(colour), super::tokens::colour(0xFFFFFF)),
                None if is_chosen => (Some(small.unwrap_or(accent.fill)), accent.on_fill),
                None => (None, colours.text),
            };
            let image = match (is_chosen, colour) {
                // The mark around it is enough, over a colour that can be any.
                (true, _) if small.is_some() => None,
                (true, _) => Some(Icon::Check),
                (false, None) => Some(Icon::Plus),
                (false, Some(_)) => None,
            };
            let face = div()
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .border_1()
                .border_color(colours.line_strong)
                .rounded(px(radius::CONTROL))
                .when(fill.is_none(), |face| face.border_dashed())
                .when_some(fill, |face, fill| face.bg(fill))
                .when(options.chosen.is_none(), |face| face.opacity(UNUSED))
                .children(image.map(|image| icon(image, image_side, over)));
            let ring = if is_chosen { mark + 3.0 } else { mark };
            options
                .option(place, &focus, window, cx)
                .flex_none()
                .size(px(side))
                .tooltip(Tooltip::builder(options.options[place].1.clone(), None))
                .child(face)
                .when(is_chosen, |swatch| {
                    swatch.child(
                        div()
                            .absolute()
                            .inset(px(-mark + 1.0))
                            .border_2()
                            .border_color(colours.text)
                            .rounded(px(radius::CONTROL + mark - 1.0)),
                    )
                })
                .children(
                    (place == options.stop())
                        .then(|| focus_ring(&focus, ring - 1.0, radius::CONTROL + ring, window, cx))
                        .flatten(),
                )
        });
        group(id, label)
            .flex_wrap()
            .gap(px(if small.is_some() {
                space::S4
            } else {
                space::S8
            }))
            .children(all.collect::<Vec<_>>())
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Modifiers, Render, TestAppContext, VisualTestContext};

    use super::*;
    use crate::ui::testing::{accessibility_tree, assert_announced, focused, press, show};

    struct Gallery {
        word: usize,
        colour: Option<usize>,
    }

    impl Render for Gallery {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (words, colours) = (cx.entity(), cx.entity());
            let custom = Custom {
                id: "custom",
                label: "Custom".into(),
            };
            div()
                .flex()
                .flex_col()
                .gap(px(space::S24))
                .child(Segments::new(
                    "words",
                    "Words".into(),
                    vec![
                        ("one", "One".into()),
                        ("two", "Two".into()),
                        ("three", "Three".into()),
                    ],
                    self.word,
                    move |place, _, cx| {
                        words.update(cx, |gallery, cx| {
                            gallery.word = place;
                            cx.notify();
                        });
                    },
                ))
                .child(Swatches::new(
                    "colours",
                    "Colours".into(),
                    vec![
                        ("red", "Red".into(), Rgba::default()),
                        ("blue", "Blue".into(), Rgba::default()),
                    ],
                    custom,
                    self.colour,
                    move |place, _, cx| {
                        colours.update(cx, |gallery, cx| {
                            gallery.colour = Some(place);
                            cx.notify();
                        });
                    },
                ))
        }
    }

    fn chosen(
        gallery: &gpui::Entity<Gallery>,
        cx: &mut VisualTestContext,
    ) -> (usize, Option<usize>) {
        gallery.read_with(cx, |gallery, _| (gallery.word, gallery.colour))
    }

    #[gpui::test]
    fn the_keyboard_and_the_pointer_choose(cx: &mut TestAppContext) {
        let (gallery, cx) = show(cx, |_, _| Gallery {
            word: 1,
            colour: None,
        });
        assert_announced(cx, "RadioGroup", "Words");
        assert_announced(cx, "RadioButton", "Two");
        // One stop in each group, at what is chosen.
        press(cx, "tab");
        assert_eq!(focused(cx), "Two");
        assert!(cx.debug_bounds("focus-ring").is_some());
        press(cx, "right");
        assert_eq!((focused(cx).as_str(), chosen(&gallery, cx).0), ("Three", 2));
        press(cx, "right");
        assert_eq!(chosen(&gallery, cx).0, 0, "it goes round");
        press(cx, "end home left");
        assert_eq!(chosen(&gallery, cx).0, 2);
        press(cx, "tab");
        assert_eq!(focused(cx), "Red");
        assert_eq!(chosen(&gallery, cx).1, None, "the focus chooses nothing");
        press(cx, "space");
        assert_eq!(chosen(&gallery, cx).1, Some(0));
        press(cx, "left");
        assert_eq!(
            (focused(cx).as_str(), chosen(&gallery, cx).1),
            ("Custom", Some(2))
        );

        let blue = cx.debug_bounds("blue").unwrap().center();
        cx.simulate_click(blue, Modifiers::default());
        assert_eq!(chosen(&gallery, cx).1, Some(1));
        let tree = accessibility_tree(cx).to_string();
        assert!(tree.contains("Custom"));
        // With the pointer there is no ring.
        assert!(cx.debug_bounds("focus-ring").is_none());
    }
}
