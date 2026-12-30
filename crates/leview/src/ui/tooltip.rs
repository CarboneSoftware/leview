//! The name of a control and its shortcut, shown when the pointer rests on it.

use gpui::{
    AnyView, App, AppContext, Context, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, Styled, Window, div, px,
};

use super::tokens::{CAPTION, StyledText, Theme, radius, space};

/// Distance from the tip of the pointer, so that the pointer does not cover the text.
const POINTER_HEIGHT: f32 = space::S24;

pub struct Tooltip {
    text: SharedString,
    shortcut: Option<SharedString>,
}

impl Tooltip {
    /// The builder that `tooltip()` of an element expects.
    pub fn builder(
        text: SharedString,
        shortcut: Option<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| {
            let (text, shortcut) = (text.clone(), shortcut.clone());
            cx.new(|_| Self { text, shortcut }).into()
        }
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colours = Theme::of(cx).colours;
        div().pt(px(POINTER_HEIGHT)).child(
            div()
                .debug_selector(|| "tooltip".to_owned())
                .flex()
                .gap(px(space::S8))
                .px(px(space::S8))
                .py(px(space::S4))
                .bg(colours.raised)
                .border_1()
                .border_color(colours.line)
                .rounded(px(radius::CONTROL))
                .shadow(Theme::of(cx).shadow())
                .text(CAPTION)
                .text_color(colours.text)
                .whitespace_nowrap()
                .child(
                    div()
                        .debug_selector(|| format!("tooltip: {}", self.text))
                        .child(self.text.clone()),
                )
                .children(self.shortcut.clone().map(|keys| {
                    div()
                        .debug_selector(|| format!("tooltip keys: {keys}"))
                        .text_color(colours.text_2)
                        .child(keys)
                })),
        )
    }
}
