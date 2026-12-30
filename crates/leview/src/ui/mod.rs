//! Interface components, built from `design/html/foundations-components-*.html` (decision 0007).

pub mod announced;
pub mod bar_menu;
pub mod button;
pub mod choice;
pub mod colour_picker;
pub mod dialog;
pub mod focus;
pub mod frame;
pub mod icon;
pub mod link;
pub mod menu;
pub mod notice;
pub mod number_field;
pub mod progress;
pub mod reach;
pub mod scroll;
pub mod select;
pub mod slider;
pub mod switch;
pub mod text_field;
pub mod tokens;
pub mod tooltip;

#[cfg(test)]
pub mod testing {
    use std::time::Duration;

    use gpui::{
        AnyView, AppContext, Context, FocusHandle, InteractiveElement, IntoElement, KeyUpEvent,
        Keystroke, Modifiers, ParentElement, Render, Styled, TestAppContext, VisualTestContext,
        Window, div, px,
    };
    use serde_json::Value;

    use super::tokens::space;
    use crate::app::{self, FocusNext};
    use crate::i18n::Language;

    /// A window with one view, which Tab goes through.
    struct Host {
        focus: FocusHandle,
        view: AnyView,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .track_focus(&self.focus)
                .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
                .size_full()
                .p(px(space::S24))
                .child(self.view.clone())
        }
    }

    /// Opens a window with the view that `view` makes.
    pub fn show<V: Render>(
        cx: &mut TestAppContext,
        view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> (gpui::Entity<V>, &mut VisualTestContext) {
        cx.update(|cx| app::init(Language::English, cx));
        let mut shown = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| view(window, cx));
            shown = Some(view.clone());
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            // Only in the active one something hears that it has the focus.
            window.activate_window();
            Host {
                focus,
                view: view.into(),
            }
        });
        cx.simulate_accessibility_activation();
        (shown.unwrap(), cx)
    }

    /// Presses and releases keys. A button acts when its key is released, and GPUI's
    /// `simulate_keystrokes` never releases them.
    pub fn press(cx: &mut VisualTestContext, keys: &'static str) {
        for key in keys.split(' ') {
            cx.simulate_keystrokes(key);
            cx.simulate_event(KeyUpEvent {
                keystroke: Keystroke::parse(key).unwrap(),
            });
        }
    }

    pub fn accessibility_tree(cx: &mut VisualTestContext) -> Value {
        cx.run_until_parked();
        let tree = cx
            .update(|window, _| window.debug_a11y_tree_json())
            .unwrap();
        serde_json::from_str(&tree).unwrap()
    }

    /// Role and name of what a screen reader finds, in order.
    pub fn announced(cx: &mut VisualTestContext) -> Vec<(String, String)> {
        let tree = accessibility_tree(cx);
        let nodes = tree["nodes"].as_object().unwrap();
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let mut all: Vec<_> = nodes
            .values()
            .filter_map(|node| {
                let aria = &node["aria"];
                let role = text(&aria["role"])?;
                // As Windows does it: the name of a label is its value, and an `aria_label` is not read.
                let name = text(&aria[if role == "Label" { "value" } else { "label" }])?;
                Some((role, name))
            })
            .collect();
        all.sort();
        all
    }

    pub fn assert_announced(cx: &mut VisualTestContext, role: &str, name: &str) {
        let announced = announced(cx);
        assert!(
            announced.iter().any(|(r, n)| r == role && n == name),
            "no {role} \"{name}\" in {announced:?}"
        );
    }

    /// Leaves the pointer over a control for long enough, and checks what its tooltip says of it.
    #[track_caller]
    pub fn assert_tooltip(cx: &mut VisualTestContext, id: &'static str, name: &str, keys: &str) {
        cx.run_until_parked();
        let centre = cx.debug_bounds(id).unwrap().center();
        cx.simulate_mouse_move(centre, None, Modifiers::default());
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        let mut sees = |text: String| cx.debug_bounds(text.leak()).is_some();
        assert!(sees(format!("tooltip: {name}")), "{id} does not say {name}");
        assert!(
            sees(format!("tooltip keys: {keys}")),
            "{id} does not say {keys}"
        );
    }

    /// Whether a screen reader can press the button with that name. A disabled one is there, but it does nothing.
    pub fn can_press(cx: &mut VisualTestContext, name: &str) -> bool {
        let tree = accessibility_tree(cx);
        let mut nodes = tree["nodes"].as_object().unwrap().values();
        let button = nodes.find(|node| {
            node["aria"]["role"] == "Button" && node["aria"]["label"].as_str() == Some(name)
        });
        let button = button.unwrap_or_else(|| panic!("there is no button {name}"));
        let actions = button["aria"]["on_action"].as_array();
        actions.is_some_and(|actions| actions.iter().any(|action| action == "Click"))
    }

    /// Checks a dialog that has just opened, whose text does not fit: the focus is in none of its controls, and Tab goes
    /// to the text and then to these buttons.
    pub fn assert_read_with_the_keyboard(
        cx: &mut VisualTestContext,
        title: &str,
        buttons: &[&str],
    ) {
        let is_in_the_text = |cx: &mut VisualTestContext| {
            let ring = cx.debug_bounds("focus-ring");
            let body = cx.debug_bounds("dialog-body").unwrap();
            ring.is_some_and(|ring| ring.top() >= body.top() && ring.bottom() <= body.bottom())
        };
        cx.run_until_parked();
        assert!(cx.debug_bounds("scroll-bar").is_some(), "{title} fits");
        assert_eq!(focused(cx), title);
        assert!(cx.debug_bounds("focus-ring").is_none());
        press(cx, "tab");
        assert_eq!(focused(cx), title);
        assert!(is_in_the_text(cx));
        for button in buttons {
            press(cx, "tab");
            assert_eq!(focused(cx), *button);
            assert!(!is_in_the_text(cx));
        }
        press(cx, "tab");
        assert_eq!(focused(cx), title);
        assert!(is_in_the_text(cx));
    }

    pub fn focused(cx: &mut VisualTestContext) -> String {
        let tree = accessibility_tree(cx);
        let node = &tree["nodes"][tree["gpui_focus"].as_str().unwrap_or_default()];
        node["aria"]["label"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }
}
