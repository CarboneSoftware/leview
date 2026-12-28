//! A message over a view that does not stop what the user is doing.

use gpui::{
    App, ClickEvent, Div, InteractiveElement, IntoElement, ParentElement, RenderOnce, Rgba, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px, text,
};

use super::button::{Button, ButtonKind, IconButton};
use super::icon::{Icon, icon};
use super::tokens::{BODY, StyledText, Theme, radius, space};
use crate::i18n::t;

const ICON: f32 = 18.0;
const MIN_HEIGHT: f32 = 44.0;

type DismissHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The place of the notices of a view, at the bottom left and one above the other. The view says how far from its
/// other edges, if it is not all of it.
pub fn notices() -> Div {
    div()
        .absolute()
        .left(px(space::S16))
        .right(px(space::S16))
        .bottom(px(space::S16))
        .flex()
        .flex_col()
        .items_start()
        .gap(px(space::S8))
}

#[derive(IntoElement)]
pub struct Notice {
    id: &'static str,
    dismiss_id: &'static str,
    icon: Option<Icon>,
    tone: Rgba,
    text: SharedString,
    action: Option<Button>,
    on_dismiss: DismissHandler,
}

impl Notice {
    /// Something that is not as it should be.
    pub fn warning(
        text: SharedString,
        on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Self {
        let tone = Theme::of(cx).colours.warning;
        Self::with(Icon::Warning, tone, text, on_dismiss)
    }

    /// Something that the user has asked for and is done.
    pub fn success(
        text: SharedString,
        on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Self {
        let tone = Theme::of(cx).colours.success;
        Self::with(Icon::Check, tone, text, on_dismiss)
    }

    /// The same, when it is not good news.
    pub fn plain(
        icon: Icon,
        text: SharedString,
        on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Self {
        Self::with(icon, Theme::of(cx).colours.text, text, on_dismiss)
    }

    fn with(
        icon: Icon,
        tone: Rgba,
        text: SharedString,
        on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: "notice",
            dismiss_id: "notice-dismiss",
            icon: Some(icon),
            tone,
            text,
            action: None,
            on_dismiss: Box::new(on_dismiss),
        }
    }

    /// Only its text.
    pub fn message(
        text: SharedString,
        on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Self {
        Self {
            icon: None,
            ..Self::plain(Icon::Info, text, on_dismiss, cx)
        }
    }

    /// Something that the user may want to do now.
    pub fn action(mut self, button: Button) -> Self {
        self.action = Some(button.kind(ButtonKind::Primary));
        self
    }

    /// Other identifiers, for one that can be on screen together with that of the view.
    pub fn named(mut self, id: &'static str, dismiss_id: &'static str) -> Self {
        (self.id, self.dismiss_id) = (id, dismiss_id);
        self
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colours = Theme::of(cx).colours;
        div()
            .id(self.id)
            .debug_selector(|| self.id.to_owned())
            .role(Role::Status)
            .accessibility_id(self.id)
            .aria_label(self.text.clone())
            // Clicks on it are not for the picture behind it.
            .occlude()
            .flex()
            .items_center()
            .gap(px(space::S8))
            .min_h(px(MIN_HEIGHT))
            .min_w_0()
            // Its text goes in several lines if it does not fit in one.
            .max_w_full()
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
            .children(self.icon.map(|image| icon(image, ICON, self.tone)))
            .child(div().min_w_0().child(text!(self.text)))
            .children(self.action)
            .child(
                IconButton::new(self.dismiss_id, Icon::Close, t(cx, "notice-dismiss"))
                    .small()
                    .on_click(self.on_dismiss),
            )
    }
}
