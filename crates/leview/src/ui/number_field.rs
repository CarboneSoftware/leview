//! A field where the user writes a whole number, with its unit. Up and Down change it by one.

use gpui::{
    App, AppContext, Context, Entity, EventEmitter, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, SharedString, Subscription, Window, div,
};

use super::text_field::{FieldEvent, TextField};

#[derive(Clone, Copy, Debug)]
pub enum NumberEvent {
    /// What comes next is another change: an arrow that has just gone down, or writing after an arrow. The same arrow while it
    /// is held down goes on with its own.
    Begun,
    /// The user has changed it. Nothing if what is written is not a number.
    Changed(Option<u32>),
    /// Enter.
    Entered,
    /// The focus is somewhere else.
    Done,
}

impl EventEmitter<NumberEvent> for NumberField {}

pub struct NumberField {
    field: Entity<TextField>,
    most: u32,
    /// The last change was made with an arrow.
    is_by_arrow: bool,
    _events: Subscription,
}

impl NumberField {
    /// `id` is also the identifier that UI Automation reports, `label` the key of the name over the field, and `most` the
    /// largest number that makes sense. The field lets the user write a larger one, so that its view can say why not.
    pub fn new(
        id: &'static str,
        label: &'static str,
        number: u32,
        most: u32,
        unit: SharedString,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let field = TextField::new(id, label, &number.to_string(), window, cx);
        field.update(cx, |field, cx| {
            field.only_number(most);
            field.set_suffix(unit, cx);
        });
        cx.new(|cx: &mut Context<Self>| Self {
            _events: cx.subscribe(&field, |this, _, event, cx| match event {
                FieldEvent::Changed => {
                    if std::mem::take(&mut this.is_by_arrow) {
                        cx.emit(NumberEvent::Begun);
                    }
                    cx.emit(NumberEvent::Changed(this.number(cx)));
                }
                FieldEvent::Entered => cx.emit(NumberEvent::Entered),
                FieldEvent::Done => cx.emit(NumberEvent::Done),
                FieldEvent::Cancelled => {}
            }),
            field,
            most,
            is_by_arrow: false,
        })
    }

    pub fn number(&self, cx: &App) -> Option<u32> {
        let text = self.field.read(cx).text();
        // One that is too long is as wrong as the largest one.
        (!text.is_empty()).then(|| text.parse().unwrap_or(u32::MAX))
    }

    /// Changes the number without the user.
    pub fn set(&self, number: Option<u32>, cx: &mut Context<Self>) {
        // What the user is writing stays as it is, also with a zero before it.
        if self.number(cx) != number {
            let text = number.map_or_else(String::new, |number| number.to_string());
            self.field.update(cx, |field, cx| field.set(&text, cx));
        }
    }

    #[cfg(test)]
    pub fn write_for_test(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| {
            window.focus(field.focus(), cx);
            field.select_all(cx);
            gpui::EntityInputHandler::replace_text_in_range(field, None, text, window, cx);
        });
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.field.read(cx).focus().is_focused(window)
    }

    pub fn disable(&self, disabled: bool, cx: &mut Context<Self>) {
        self.field
            .update(cx, |field, cx| field.disable(disabled, cx));
    }

    fn press_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() || self.field.read(cx).is_disabled() {
            return;
        }
        let number = self.number(cx).unwrap_or(0);
        let next = match event.keystroke.key.as_str() {
            "up" => number.saturating_add(1),
            "down" => number.saturating_sub(1),
            _ => return,
        };
        cx.stop_propagation();
        let next = Some(next.clamp(1, self.most));
        self.set(next, cx);
        self.is_by_arrow = true;
        if !event.is_held {
            cx.emit(NumberEvent::Begun);
        }
        cx.emit(NumberEvent::Changed(next));
    }
}

impl Render for NumberField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .on_key_down(cx.listener(Self::press_key))
            .child(self.field.clone())
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::ui::testing::{accessibility_tree, press, show};

    #[gpui::test]
    fn only_numbers_can_be_written(cx: &mut TestAppContext) {
        struct Form {
            field: Entity<NumberField>,
            said: Vec<Option<u32>>,
            _events: Subscription,
        }
        impl Render for Form {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().child(self.field.clone())
            }
        }
        let (form, cx) = show(cx, |window, cx| {
            let field = NumberField::new("side", "save-width", 40, 500, "px".into(), window, cx);
            Form {
                _events: cx.subscribe(&field, |form: &mut Form, _, event, _| {
                    if let NumberEvent::Changed(number) = event {
                        form.said.push(*number);
                    }
                }),
                field,
                said: Vec::new(),
            }
        });
        let said = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            form.update(cx, |form, _| std::mem::take(&mut form.said))
        };
        press(cx, "tab");
        cx.simulate_input("1x2");
        assert_eq!(said(cx).last(), Some(&Some(12)));
        press(cx, "up");
        assert_eq!(said(cx), [Some(13)]);
        press(cx, "down down");
        assert_eq!(said(cx), [Some(12), Some(11)]);
        press(cx, "ctrl-a delete");
        assert_eq!(said(cx), [None]);
        press(cx, "down");
        assert_eq!(said(cx), [Some(1)]);
        press(cx, "ctrl-a");
        cx.simulate_input("99999999999");
        assert_eq!(said(cx).last(), Some(&Some(u32::MAX)));
        press(cx, "up");
        assert_eq!(said(cx), [Some(500)]);
        let tree = accessibility_tree(cx).to_string();
        assert!(tree.contains("SpinButton") && tree.contains("500"));
    }
}
