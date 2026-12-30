//! Something that is on or off.

use gpui::prelude::FluentBuilder;
use gpui::{
    App, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Toggled, Window, div, px,
};

use super::focus::{CONTROL, TabOrder, focus_handle, focus_ring};
use super::reach::reachable;
use super::tokens::{Theme, radius, space};

const WIDTH: f32 = 40.0;
const HEIGHT: f32 = 20.0;
const KNOB: f32 = 12.0;
const MARGIN: f32 = 3.0;

type ChangeHandler = Box<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Switch {
    id: &'static str,
    label: SharedString,
    on: bool,
    on_change: ChangeHandler,
}

impl Switch {
    /// `id` is also the identifier that UI Automation reports. The text is only for screen readers: the one that is
    /// seen goes beside it.
    pub fn new(
        id: &'static str,
        label: SharedString,
        on: bool,
        on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id,
            label,
            on,
            on_change: Box::new(on_change),
        }
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Theme {
            colours, accent, ..
        } = Theme::of(cx);
        let Self {
            id,
            label,
            on,
            on_change,
        } = self;
        let focus = focus_handle(id, TabOrder::Content, window, cx);
        let knob = div()
            .absolute()
            .top(px(MARGIN))
            .size(px(KNOB))
            .rounded(px(radius::FULL));
        reachable(div().id(id), id, &focus, window, cx)
            .debug_selector(|| id.to_owned())
            .role(Role::Switch)
            .accessibility_id(id)
            .aria_label(label)
            .aria_toggled(Toggled::from(on))
            .track_focus(&focus)
            .key_context(CONTROL)
            .relative()
            .flex_none()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .border_1()
            .rounded(px(radius::FULL))
            .cursor_pointer()
            .map(|switch| {
                if on {
                    switch
                        .bg(accent.fill)
                        .border_color(accent.ui)
                        .hover(|style| style.bg(accent.fill_hover))
                        .child(knob.right(px(MARGIN)).bg(accent.on_fill))
                } else {
                    switch
                        .bg(colours.raised)
                        .border_color(colours.line_strong)
                        .hover(|style| style.bg(colours.hover))
                        .child(knob.left(px(MARGIN)).bg(colours.line_strong))
                }
            })
            .on_click(move |_, window, cx| on_change(!on, window, cx))
            .children(focus_ring(
                &focus,
                1.0 + space::S4,
                radius::FULL,
                window,
                cx,
            ))
    }
}
