//! Interface components, built from `design/html/foundations-components-*.html` (decision 0007).

pub mod button;
pub mod focus;
pub mod frame;
pub mod icon;
pub mod tokens;
pub mod tooltip;

#[cfg(test)]
pub mod testing {
    use gpui::{KeyUpEvent, Keystroke, VisualTestContext};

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
}
