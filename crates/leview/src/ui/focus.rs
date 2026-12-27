//! Keyboard focus: a stable handle for each control and the ring that shows it.

use std::cell::RefCell;

use gpui::{
    App, Bounds, Div, ElementId, FocusHandle, Global, InteractiveElement, ParentElement, Pixels,
    Styled, WeakFocusHandle, Window, canvas, div, px,
};

use super::tokens::{Theme, space};

/// The key context of a control. While one has the focus, the keys that move or press it are not shortcuts
/// of the view.
pub const CONTROL: &str = "Control";

/// The key context of a control where the user writes, besides that of any control. Every key is for it.
pub const WRITING: &str = "Writing";

/// The key context of a text that can be marked, among others. Only the keys that go to another one are not shortcuts
/// of the view while it has the focus.
pub const TEXT: &str = "Text";

/// Thickness of the ring, in design pixels.
const WIDTH: f32 = space::S2;

/// Order of the controls when Tab moves between them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabOrder {
    #[default]
    Content,
    /// Minimise, maximise and close come after everything else.
    WindowControls,
}

/// The focus handle of the control `id`, the same one while the control stays on screen.
pub fn focus_handle(
    id: impl Into<ElementId>,
    order: TabOrder,
    window: &mut Window,
    cx: &mut App,
) -> FocusHandle {
    let state = window.use_keyed_state(id, cx, |_, cx| cx.focus_handle());
    state
        .read(cx)
        .clone()
        .tab_stop(true)
        .tab_index(order as isize)
}

/// Where the last ring was drawn, and around what. What scrolls uses it to keep the ring in sight.
#[derive(Default)]
pub struct RingPlace(RefCell<Option<(WeakFocusHandle, Bounds<Pixels>)>>);

impl Global for RingPlace {}

/// The ring that was drawn since the last time.
pub fn take_ring(cx: &App) -> Option<(WeakFocusHandle, Bounds<Pixels>)> {
    cx.global::<RingPlace>().0.take()
}

/// The ring around a control, or nothing if the keyboard did not focus it.
///
/// It is a child of the control, which must be positioned `relative`. `outset` is the distance from the
/// inner edge of the control's border to the outer edge of the ring, and `radius` is the radius of the
/// ring. A negative `outset` draws it inside.
pub fn focus_ring(
    focus: &FocusHandle,
    outset: f32,
    radius: f32,
    window: &Window,
    cx: &App,
) -> Option<Div> {
    (focus.is_focused(window) && window.last_input_was_keyboard()).then(|| {
        let focus = focus.downgrade();
        let place = canvas(
            move |bounds, _, cx| {
                cx.global::<RingPlace>().0.replace(Some((focus, bounds)));
            },
            |_, (), _, _| {},
        );
        div()
            .debug_selector(|| "focus-ring".to_owned())
            .absolute()
            .inset(px(-outset))
            .rounded(px(radius))
            .border(px(WIDTH))
            .border_color(Theme::of(cx).colours.text)
            .child(place.absolute().inset(px(-WIDTH)))
    })
}
