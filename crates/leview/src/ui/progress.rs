//! How much of something is done. Design: `save-image-saving`.

use gpui::{
    App, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, relative,
};

use super::tokens::{Theme, radius};

const HEIGHT: f32 = 4.0;

#[derive(IntoElement)]
pub struct ProgressBar {
    id: &'static str,
    label: SharedString,
    percent: u8,
}

impl ProgressBar {
    /// `id` is also the identifier that UI Automation reports. The text is only for screen readers: the one that is seen
    /// goes beside it.
    pub fn new(id: &'static str, label: SharedString, percent: u8) -> Self {
        Self {
            id,
            label,
            percent: percent.min(100),
        }
    }
}

impl RenderOnce for ProgressBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Theme {
            colours, accent, ..
        } = Theme::of(cx);
        div()
            .id(self.id)
            .debug_selector(|| self.id.to_owned())
            .role(Role::ProgressIndicator)
            .accessibility_id(self.id)
            .aria_label(self.label)
            .aria_numeric_value(self.percent.into())
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(100.0)
            .w_full()
            .h(px(HEIGHT))
            .rounded(px(radius::FULL))
            .bg(colours.line)
            .child(
                div()
                    .h_full()
                    .w(relative(f32::from(self.percent) / 100.0))
                    .rounded(px(radius::FULL))
                    .bg(accent.ui),
            )
    }
}
