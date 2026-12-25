//! Interface components, built from `design/html/foundations-components-*.html` (decision 0007).

pub mod announced;
pub mod button;
pub mod dialog;
pub mod focus;
pub mod frame;
pub mod icon;
pub mod notice;
pub mod slider;
pub mod tokens;
pub mod tooltip;

#[cfg(test)]
pub mod testing {
    use gpui::{KeyUpEvent, Keystroke, VisualTestContext};
    use serde_json::Value;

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

    pub fn focused(cx: &mut VisualTestContext) -> String {
        let tree = accessibility_tree(cx);
        let node = &tree["nodes"][tree["gpui_focus"].as_str().unwrap_or_default()];
        node["aria"]["label"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }
}
