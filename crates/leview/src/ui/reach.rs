//! What a screen reader presses may be in a part that has scrolled out of sight, where GPUI would press whatever there is at
//! that place, or nothing. It is brought into sight first.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AccessibleAction, App, Bounds, ElementId, FocusHandle, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, ParentElement, Pixels, PlatformInput, Point, StatefulInteractiveElement, Styled,
    Window, canvas,
};

/// How many frames it can take to come into sight. What scrolls needs two: one to know where it is, and another to move.
const FRAMES: usize = 5;

/// Where the middle of a control is, if it is in sight.
#[derive(Clone, Default)]
struct Middle(Rc<Cell<Option<Point<Pixels>>>>);

/// Makes a control answer to the press of a screen reader wherever it is. `focus` is what brings it into sight: its own, or
/// that of its group.
pub fn reachable<E>(
    control: E,
    id: impl Into<ElementId>,
    focus: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    let state = window.use_keyed_state(id, cx, |_, _| Middle::default());
    let middle = state.read(cx).clone();
    let (drawn, focus) = (middle.clone(), focus.clone());
    control
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            if let Some(at) = middle.0.get() {
                return press(at, window, cx);
            }
            window.focus(&focus, cx);
            window.refresh();
            press_when_seen(middle.clone(), FRAMES, window);
        })
        .child(
            canvas(
                move |bounds: Bounds<Pixels>, window, _| {
                    let at = bounds.center();
                    let is_seen = window.content_mask().bounds.contains(&at);
                    drawn.0.set(is_seen.then_some(at));
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_full(),
        )
}

fn press_when_seen(middle: Middle, frames: usize, window: &Window) {
    window.on_next_frame(move |window, cx| match middle.0.get() {
        Some(at) => press(at, window, cx),
        None if frames > 0 => {
            window.refresh();
            press_when_seen(middle, frames - 1, window);
        }
        None => {}
    });
}

/// As GPUI does it: with the pointer, so that what covers the control, such as a dialog, goes on protecting it.
fn press(position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    let down = MouseDownEvent {
        button,
        position,
        modifiers,
        click_count: 1,
        first_mouse: false,
    };
    let up = MouseUpEvent {
        button,
        position,
        modifiers,
        click_count: 1,
    };
    window.dispatch_event(PlatformInput::MouseDown(down), cx);
    window.dispatch_event(PlatformInput::MouseUp(up), cx);
}
