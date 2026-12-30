//! A part of a window that scrolls when it does not fit. It keeps in sight the control with the focus, and shows that there
//! is more.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    A11ySubtreeBuilder, AnyElement, App, Bounds, Div, Element, ElementId, FocusHandle,
    GlobalElementId, InspectorElementId, InteractiveElement, IntoElement, KeyDownEvent, LayoutId,
    ParentElement, Pixels, Point, Role, ScrollHandle, SharedString, Size, Stateful,
    StatefulInteractiveElement, Styled, WeakFocusHandle, Window, accesskit, div, point, px, size,
};

use super::focus::{CONTROL, Ring, TabOrder, focus_handle, focus_ring, take_ring};
use super::tokens::{BODY, Theme, radius, space};

/// The key context of an area that the keyboard can scroll, where Enter accepts the dialog.
pub const READING: &str = "Reading";

/// Thickness of the bar and of the line at the bottom edge.
const BAR: f32 = space::S4;
const LINE: f32 = 1.0;
/// What is around a control and is seen with it, such as its name.
const AROUND: f32 = space::S24;
/// How much Up and Down move it.
const STEP: f32 = 2.0 * BODY.line;
/// Less than this out of sight is only rounding.
const LEAST: f32 = 1.0;

/// What does not change while the user only scrolls.
type Sight = (WeakFocusHandle, Size<Pixels>, Pixels);

#[derive(Clone, Default)]
struct Scroll {
    handle: ScrollHandle,
    /// What was put in sight last. The user can scroll away from it.
    seen: Rc<RefCell<Option<Sight>>>,
    overflows: Rc<Cell<bool>>,
}

impl Scroll {
    fn most(&self) -> Pixels {
        self.handle.max_offset().y
    }

    fn move_to(&self, top: Pixels) {
        let x = self.handle.offset().x;
        let top = top.clamp(px(0.0), self.most());
        self.handle.set_offset(point(x, -top));
    }

    fn press_key(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let top = -self.handle.offset().y;
        self.move_to(match event.keystroke.key.as_str() {
            "up" => top - px(STEP),
            "down" => top + px(STEP),
            "home" => px(0.0),
            "end" => self.most(),
            _ => return,
        });
        cx.stop_propagation();
        window.refresh();
    }

    /// Moves it if the control with the focus is out of sight, and says whether it did.
    fn show(&self, ring: Option<Ring>, pointer: Point<Pixels>) -> bool {
        let Some(Ring {
            focus,
            bounds: ring,
            is_seen,
        }) = ring
        else {
            self.seen.replace(None);
            return false;
        };
        let view = self.handle.bounds();
        let sight = Some((focus, view.size, self.most()));
        if self.seen.replace(sight.clone()) == sight {
            return false;
        }
        if !is_seen && ring.contains(&pointer) {
            // What the pointer has just pressed does not move from under it.
            return false;
        }
        let spare = (view.size.height - ring.size.height) / 2.0;
        let around = spare.min(px(AROUND)).max(px(0.0));
        let above = view.top() + around - ring.top();
        let below = ring.bottom() + around - view.bottom();
        let before = self.handle.offset();
        let top = -before.y;
        if above > px(0.0) {
            self.move_to(top - above);
        } else if below > px(0.0) {
            self.move_to(top + below);
        }
        self.handle.offset() != before
    }
}

/// An area that scrolls, which shrinks as far as its `min_h` says.
pub struct Scrolled {
    area: Stateful<Div>,
    scroll: Scroll,
    /// That of the area, if the keyboard can scroll it.
    focus: Option<FocusHandle>,
}

/// `label` is for one without controls: the keyboard goes to it while it does not fit, because there is no other way of
/// reading the rest. `accepts` is whether Enter accepts the dialog there. The area is what `build` makes of it.
pub fn scrolled(
    id: impl Into<ElementId>,
    label: Option<SharedString>,
    accepts: bool,
    window: &mut Window,
    cx: &mut App,
    build: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> Scrolled {
    let handle = ScrollHandle::new();
    scrolled_by(handle, id, label, accepts, window, cx, build)
}

/// The same with a handle of the view, for one that goes away for a while and comes back where it was.
pub fn scrolled_by(
    handle: ScrollHandle,
    id: impl Into<ElementId>,
    label: Option<SharedString>,
    accepts: bool,
    window: &mut Window,
    cx: &mut App,
    build: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> Scrolled {
    let id = id.into();
    let state = window.use_keyed_state(id.clone(), cx, |_, _| Scroll {
        handle,
        ..Scroll::default()
    });
    let scroll = state.read(cx).clone();
    let area = div()
        .id(id.clone())
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&scroll.handle);
    let mut area = build(area);
    let mut focus = None;
    if let Some(label) = label {
        let own = focus_handle(id, TabOrder::Content, window, cx);
        // It does not lose the keyboard when there is room again.
        if scroll.overflows.get() || own.is_focused(window) {
            let keys = scroll.clone();
            let context = if accepts {
                format!("{CONTROL} {READING}")
            } else {
                CONTROL.to_owned()
            };
            area = area
                .role(Role::Group)
                .aria_label(label)
                .track_focus(&own)
                .key_context(context.as_str())
                .on_key_down(move |event, window, cx| keys.press_key(event, window, cx));
            focus = Some(own);
        }
    }
    Scrolled {
        area,
        scroll,
        focus,
    }
}

impl Scrolled {
    /// What is drawn over the area and does not move with it.
    fn cues(&self, bounds: Bounds<Pixels>, window: &Window, cx: &App) -> Option<Div> {
        let most = self.scroll.most();
        let ring = self.focus.as_ref().and_then(|focus| {
            let inside = -space::S2;
            focus_ring(focus, inside, radius::CONTROL, window, cx)
        });
        let overflows = most >= px(LEAST);
        if !overflows && ring.is_none() {
            return None;
        }
        let colours = Theme::of(cx).colours;
        let top = -self.scroll.handle.offset().y;
        let height = bounds.size.height;
        let rail = height - px(2.0 * space::S4);
        let thumb = (rail * (height / (height + most))).max(px(space::S24));
        let place = (rail - thumb) * (top / most.max(px(LEAST)));
        let cues = div()
            .relative()
            .w(bounds.size.width)
            .h(height)
            .when(overflows, |cues| {
                cues.child(
                    div()
                        .debug_selector(|| "scroll-bar".to_owned())
                        .absolute()
                        .right(px(space::S4))
                        .top(px(space::S4) + place)
                        .w(px(BAR))
                        .h(thumb)
                        .rounded(px(radius::FULL))
                        .bg(colours.line_strong),
                )
            })
            // What goes below hides something.
            .when(most - top >= px(LEAST), |cues| {
                let line = div().absolute().left_0().right_0().bottom_0();
                cues.child(line.h(px(LINE)).bg(colours.line))
            })
            .children(ring);
        Some(cues)
    }
}

impl Element for Scrolled {
    type RequestLayoutState = <Stateful<Div> as Element>::RequestLayoutState;
    type PrepaintState = (
        <Stateful<Div> as Element>::PrepaintState,
        Option<AnyElement>,
    );

    fn id(&self) -> Option<ElementId> {
        Element::id(&self.area)
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.area.source_location()
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        self.area.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        self.area.write_a11y_info(node);
    }

    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut A11ySubtreeBuilder,
    ) {
        Element::a11y_synthetic_children(&mut self.area, &mut prepaint.0, builder);
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.area.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        // That of something out of it.
        take_ring(cx);
        let area = self
            .area
            .prepaint(id, inspector_id, bounds, layout, window, cx);
        let has_moved = self.scroll.show(take_ring(cx), window.mouse_position());
        let overflows = self.scroll.most() >= px(LEAST);
        if self.scroll.overflows.replace(overflows) != overflows || has_moved {
            // Its place is known only now, so it is right in the next frame.
            window.defer(cx, |window, _| window.refresh());
        }
        let mut cues = self
            .cues(bounds, window, cx)
            .map(IntoElement::into_any_element);
        if let Some(cues) = &mut cues {
            let room = size(bounds.size.width.into(), bounds.size.height.into());
            cues.prepaint_as_root(bounds.origin, room, window, cx);
        }
        (area, cues)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (area, cues) = prepaint;
        self.area
            .paint(id, inspector_id, bounds, layout, area, window, cx);
        if let Some(cues) = cues {
            cues.paint(window, cx);
        }
    }
}
