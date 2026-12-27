//! What a screen reader has to know of an element and GPUI has no way to say.

use gpui::{
    A11ySubtreeBuilder, App, Bounds, Div, Element, ElementId, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, Stateful, Window, accesskit,
};

type Control = Stateful<Div>;

/// The same element, with more to say.
pub struct Announced {
    control: Control,
    say: fn(&mut accesskit::Node),
}

/// A control that cannot be used now.
pub fn disabled(control: Control) -> Announced {
    Announced {
        control,
        say: accesskit::Node::set_disabled,
    }
}

/// A dialog that has to be answered before anything else.
pub fn modal(control: Control) -> Announced {
    Announced {
        control,
        say: accesskit::Node::set_modal,
    }
}

impl Element for Announced {
    type RequestLayoutState = <Control as Element>::RequestLayoutState;
    type PrepaintState = <Control as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        self.control.id()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.control.source_location()
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        self.control.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        self.control.write_a11y_info(node);
        (self.say)(node);
    }

    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut A11ySubtreeBuilder,
    ) {
        self.control.a11y_synthetic_children(prepaint, builder);
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.control.request_layout(id, inspector_id, window, cx)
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
        self.control
            .prepaint(id, inspector_id, bounds, layout, window, cx)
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
        self.control
            .paint(id, inspector_id, bounds, layout, prepaint, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::{InteractiveElement, div};

    use super::*;

    #[test]
    fn a_control_says_that_it_is_disabled() {
        let mut node = accesskit::Node::new(accesskit::Role::TextInput);
        disabled(div().id("field")).write_a11y_info(&mut node);
        assert!(node.is_disabled());
    }
}
