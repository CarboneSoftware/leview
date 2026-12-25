//! A message over a view that does not stop what the user is doing.

use gpui::{
    App, ClickEvent, InteractiveElement, IntoElement, ParentElement, RenderOnce, Rgba, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px, text,
};

use super::button::IconButton;
use super::icon::{Icon, icon};
use super::tokens::{BODY, StyledText, Theme, radius, space};
use crate::i18n::t;

const ICON: f32 = 18.0;
const MIN_HEIGHT: f32 = 44.0;

type DismissHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Notice {
    icon: Icon,
    tone: Rgba,
    text: SharedString,
    on_dismiss: DismissHandler,
}

impl Notice {
    /// Something that is not as it should be.
    pub fn warning(
        text: SharedString,
        on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Self {
        Self {
            icon: Icon::Warning,
            tone: Theme::of(cx).colours.warning,
            text,
            on_dismiss: Box::new(on_dismiss),
        }
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colours = Theme::of(cx).colours;
        div()
            .id("notice")
            .debug_selector(|| "notice".to_owned())
            .role(Role::Status)
            .accessibility_id("notice")
            .aria_label(self.text.clone())
            // Clicks on it are not for the picture behind it.
            .occlude()
            .flex()
            .items_center()
            .gap(px(space::S8))
            .min_h(px(MIN_HEIGHT))
            .min_w_0()
            .py(px(space::S4))
            .pl(px(space::S12))
            .pr(px(space::S4))
            .bg(colours.raised)
            .border_1()
            .border_color(colours.line)
            .rounded(px(radius::PANEL))
            .shadow(Theme::of(cx).shadow())
            .text(BODY)
            .text_color(colours.text)
            .child(icon(self.icon, ICON, self.tone))
            .child(div().min_w_0().child(text!(self.text)))
            .child(
                IconButton::new("notice-dismiss", Icon::Close, t(cx, "notice-dismiss"))
                    .small()
                    .on_click(self.on_dismiss),
            )
    }
}
