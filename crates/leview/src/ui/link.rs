//! A text that opens something outside of Leview.

use std::rc::Rc;

use gpui::{
    App, FocusHandle, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use super::focus::{CONTROL, TabOrder, focus_handle, focus_ring};
use super::icon::{Icon, icon};
use super::reach::reachable;
use super::tokens::{BODY, StyledText, Theme, radius, space};

const ICON: f32 = 16.0;

/// A link to a page, which opens in the browser of the user.
#[derive(IntoElement)]
pub struct Link {
    id: &'static str,
    label: SharedString,
    focus: Option<FocusHandle>,
    open: Rc<dyn Fn(&mut App)>,
}

impl Link {
    pub fn new(id: &'static str, label: SharedString, open: impl Fn(&mut App) + 'static) -> Self {
        Self {
            id,
            label,
            focus: None,
            open: Rc::new(open),
        }
    }

    /// For one whose view has to know whether it has the focus.
    pub fn focus(mut self, focus: FocusHandle) -> Self {
        self.focus = Some(focus);
        self
    }
}

impl RenderOnce for Link {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            label,
            focus,
            open,
        } = self;
        let colour = Theme::of(cx).accent.text;
        let focus = focus.unwrap_or_else(|| focus_handle(id, TabOrder::Content, window, cx));
        reachable(div().id(id), id, &focus, window, cx)
            .debug_selector(|| id.to_owned())
            .role(Role::Link)
            .accessibility_id(id)
            .aria_label(label.clone())
            .track_focus(&focus)
            .key_context(CONTROL)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S4))
            .cursor_pointer()
            .text(BODY)
            .text_color(colour)
            .child(div().underline().child(label))
            .child(icon(Icon::External, ICON, colour))
            .on_click(move |_, _, cx| open(cx))
            .children(focus_ring(&focus, space::S4, radius::CONTROL, window, cx))
    }
}
