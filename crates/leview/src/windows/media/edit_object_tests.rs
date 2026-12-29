//! Drawing, writing and putting shapes on the image of a window (FR-13 to FR-15). Everything is drawn as in the program, and
//! no file is written.

use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, point, px};
use leview_core::edit::{Affine, Figure, Kind, Object, Shape, Stroke, Text};

use super::edit_tests::{Editor, SCALE, edit, open};
use crate::ui::testing::{announced, assert_announced, can_press, focused};
use crate::windows::MIN_SIZE;

const SHIFT: Modifiers = Modifiers {
    control: false,
    alt: false,
    shift: true,
    platform: false,
    function: false,
};
const NO_KEYS: Modifiers = Modifiers {
    shift: false,
    ..SHIFT
};

impl Editor<'_> {
    /// A point of the picture of 400 × 300, which is seen at 100 %, in the window.
    fn at(&mut self, [x, y]: [f32; 2]) -> gpui::Point<gpui::Pixels> {
        let middle = self.area("edit-stage").center();
        middle + point(px((x - 200.0) / SCALE), px((y - 150.0) / SCALE))
    }

    /// Drags from one point of the picture to others.
    fn draw(&mut self, points: &[[f32; 2]], keys: Modifiers) {
        let points: Vec<_> = points.iter().map(|at| self.at(*at)).collect();
        let (first, last) = (points[0], points[points.len() - 1]);
        self.cx.simulate_mouse_move(first, None, keys);
        self.cx.simulate_mouse_down(first, MouseButton::Left, keys);
        for at in &points[1..] {
            self.cx.simulate_mouse_move(*at, MouseButton::Left, keys);
        }
        self.cx.simulate_mouse_up(last, MouseButton::Left, keys);
        self.cx.run_until_parked();
    }

    /// Drags from a place of the window, but the last movement does not arrive. If `is_sudden`, none does.
    fn jump(
        &mut self,
        from: gpui::Point<gpui::Pixels>,
        by: [f32; 2],
        keys: Modifiers,
        is_sudden: bool,
    ) {
        let by = point(px(by[0] / SCALE), px(by[1] / SCALE));
        self.cx.simulate_mouse_move(from, None, keys);
        self.cx.simulate_mouse_down(from, MouseButton::Left, keys);
        if !is_sudden {
            let near = from + by * 0.5;
            self.cx.simulate_mouse_move(near, MouseButton::Left, keys);
        }
        self.cx
            .simulate_mouse_up(from + by, MouseButton::Left, keys);
        self.cx.run_until_parked();
    }

    fn click_at(&mut self, at: [f32; 2], count: usize) {
        let position = self.at(at);
        for click_count in 1..=count {
            self.cx.simulate_event(MouseDownEvent {
                position,
                modifiers: NO_KEYS,
                button: MouseButton::Left,
                click_count,
                first_mouse: false,
            });
            self.cx.simulate_event(MouseUpEvent {
                position,
                modifiers: NO_KEYS,
                button: MouseButton::Left,
                click_count,
            });
        }
        self.cx.run_until_parked();
    }

    fn write(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    fn objects(&mut self) -> Vec<Object> {
        self.cx.run_until_parked();
        self.with_editor(|editor| editor.objects_for_test().to_vec())
    }

    fn last(&mut self) -> Object {
        self.objects().pop().unwrap()
    }

    fn shape(&mut self) -> Shape {
        match self.last().kind {
            Kind::Shape(shape) => shape,
            other => panic!("{other:?}"),
        }
    }

    fn stroke(&mut self) -> Stroke {
        match self.last().kind {
            Kind::Stroke(stroke) => stroke,
            other => panic!("{other:?}"),
        }
    }

    fn text(&mut self) -> Text {
        match self.last().kind {
            Kind::Text(text) => text,
            other => panic!("{other:?}"),
        }
    }

    /// Left, top, right and bottom of the last object in the original.
    fn frame(&mut self) -> [i32; 4] {
        let frame = self.last().frame();
        let least = |axis: usize| frame.iter().map(|at| at[axis]).fold(f64::MAX, f64::min);
        let most = |axis: usize| frame.iter().map(|at| at[axis]).fold(f64::MIN, f64::max);
        [least(0), least(1), most(0), most(1)].map(|side| side.round() as i32)
    }

    fn go_to(&mut self, name: &str) {
        for _ in 0..60 {
            if focused(self.cx) == name {
                return;
            }
            self.press("tab");
        }
        panic!("Tab does not reach {name}");
    }
}

/// FR-13/AC-1 and FR-13/AC-2.
#[gpui::test]
fn a_stroke_follows_the_pointer_and_the_next_one_looks_as_the_user_wants(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-draw");
    assert!(!editor.sees("object-delete"));
    editor.draw(&[[50.0, 60.0], [80.0, 90.0], [120.0, 60.0]], NO_KEYS);
    let stroke = editor.stroke();
    assert_eq!(
        (stroke.colour, stroke.opacity, stroke.thickness),
        (0xFFD60A, 90, 9)
    );
    let points: Vec<[f32; 2]> = stroke.points.into();
    assert_eq!(points, [[0.0, 0.0], [30.0, 30.0], [70.0, 0.0]]);
    assert_eq!(editor.last().placement, Affine::shift([50.0, 60.0]));
    // The next one may begin over it, and so it is not selected.
    assert!(!editor.sees("object-turn"));
    editor.click("colour-blue");
    editor.drag("edit-thickness", [500.0, 0.0]);
    editor.drag("edit-opacity", [-900.0, 0.0]);
    editor.draw(&[[80.0, 90.0], [200.0, 200.0]], NO_KEYS);
    let stroke = editor.stroke();
    assert_eq!(
        (stroke.colour, stroke.opacity, stroke.thickness),
        (0x1E6FD9, 10, 50)
    );
    assert_eq!(editor.objects().len(), 2);
    // A click is a dot.
    editor.click_at([300.0, 40.0], 1);
    let points: Vec<[f32; 2]> = editor.stroke().points.into();
    assert_eq!(points, [[0.0, 0.0]]);
    for left in [2, 1, 0] {
        editor.press("ctrl-z");
        assert_eq!(editor.objects().len(), left);
    }
    assert!(!editor.has_edits());
}

/// FR-15/AC-1, FR-15/AC-2 and FR-15/AC-3.
#[gpui::test]
fn a_shape_goes_between_two_points_and_changes_at_once(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-shapes");
    editor.draw(&[[100.0, 80.0], [150.0, 90.0], [220.0, 180.0]], NO_KEYS);
    assert_eq!(editor.frame(), [100, 80, 220, 180]);
    let shape = editor.shape();
    assert_eq!((shape.figure, shape.is_solid), (Figure::Rectangle, false));
    assert!(editor.says("Delete rectangle"));
    editor.click("style-solid");
    assert!(editor.shape().is_solid && !editor.sees("edit-thickness"));
    editor.click("style-outline");
    editor.drag("edit-thickness", [500.0, 0.0]);
    editor.drag("edit-opacity", [-900.0, 0.0]);
    editor.click("colour-purple");
    let shape = editor.shape();
    assert_eq!(
        (shape.colour, shape.opacity, shape.thickness),
        (0x8E44C9, 10, 50)
    );
    // Each one was a step.
    for expected in [
        (0xE5383B, 10, 50, false),
        (0xE5383B, 100, 50, false),
        (0xE5383B, 100, 8, false),
        (0xE5383B, 100, 8, true),
        (0xE5383B, 100, 8, false),
    ] {
        editor.press("ctrl-z");
        let shape = editor.shape();
        let now = (shape.colour, shape.opacity, shape.thickness, shape.is_solid);
        assert_eq!(now, expected);
    }
    editor.press("ctrl-z");
    assert!(editor.objects().is_empty());

    for (id, figure) in [
        ("shape-ellipse", Figure::Ellipse),
        ("shape-triangle", Figure::Triangle),
        ("shape-line", Figure::Line),
        ("shape-arrow", Figure::Arrow),
    ] {
        editor.click(id);
        let has_inside = figure.has_inside();
        assert_eq!(editor.sees("style-solid"), has_inside, "{id}");
        editor.draw(&[[300.0, 200.0], [240.0, 120.0]], NO_KEYS);
        assert_eq!(editor.shape().figure, figure);
        assert_eq!(editor.frame(), [240, 120, 300, 200]);
        editor.press("delete");
        assert!(editor.objects().is_empty());
    }
}

/// FR-15/AC-4.
#[gpui::test]
fn shift_makes_squares_circles_and_steps_of_45_degrees(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-shapes");
    for id in ["shape-rectangle", "shape-ellipse"] {
        editor.click(id);
        editor.draw(&[[100.0, 100.0], [180.0, 130.0]], SHIFT);
        assert_eq!(editor.frame(), [100, 100, 180, 180], "{id}");
        editor.press("delete");
    }
    for id in ["shape-line", "shape-arrow"] {
        editor.click(id);
        editor.draw(&[[100.0, 100.0], [180.0, 104.0]], SHIFT);
        assert_eq!(editor.frame(), [100, 100, 180, 100], "{id}");
        editor.press("delete");
        editor.draw(&[[100.0, 100.0], [180.0, 172.0]], SHIFT);
        assert_eq!(editor.frame(), [100, 100, 176, 176], "{id}");
        editor.press("delete");
    }
    // Also if the key goes down when the pointer is already there.
    editor.click("shape-rectangle");
    let (from, to) = (editor.at([50.0, 50.0]), editor.at([90.0, 60.0]));
    editor
        .cx
        .simulate_mouse_down(from, MouseButton::Left, NO_KEYS);
    editor
        .cx
        .simulate_mouse_move(to, MouseButton::Left, NO_KEYS);
    assert_eq!(editor.frame(), [50, 50, 90, 60]);
    editor.cx.simulate_modifiers_change(SHIFT);
    assert_eq!(editor.frame(), [50, 50, 90, 90]);
    editor.cx.simulate_modifiers_change(NO_KEYS);
    assert_eq!(editor.frame(), [50, 50, 90, 60]);
    editor.cx.simulate_mouse_up(to, MouseButton::Left, NO_KEYS);
}

/// FR-14/AC-1 and FR-45/AC-2.
#[gpui::test]
fn a_text_is_written_where_the_user_clicks(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    let zoom = editor.value("zoom-level");
    editor.click("tool-text");
    editor.click_at([100.0, 80.0], 1);
    assert_announced(editor.cx, "MultilineTextInput", "Text");
    // Without letters there is nothing yet.
    assert!(!editor.has_edits());
    editor.write("Ñandú, ¿qué tal? 🙂");
    editor.press("enter");
    editor.write("IFMe+-= ");
    assert_eq!(editor.text().content, "Ñandú, ¿qué tal? 🙂\nIFMe+-= ");
    editor.press("backspace left left delete");
    assert_eq!(editor.text().content, "Ñandú, ¿qué tal? 🙂\nIFMe+=");
    editor.press("up home delete");
    editor.write("ñ");
    editor.press("down end");
    editor.write("!");
    editor.press("pageup");
    editor.write("¡");
    editor.press("pagedown");
    editor.write("?");
    assert_eq!(editor.text().content, "¡ñandú, ¿qué tal? 🙂\nIFMe+=!?");
    // None of them was a shortcut.
    assert!(editor.is_editing() && !editor.says("Save your changes?"));
    assert_eq!(editor.value("zoom-level"), zoom);
    // The first line has its middle where the click was.
    let text = editor.text();
    let [left, top, ..] = editor.frame();
    assert!((left - 100).abs() <= text.size as i32 / 3, "{left}");
    assert!(
        (80 - top - text.size as i32).abs() <= text.size as i32 / 3,
        "{top}"
    );
    // What is copied is the text, and not the file.
    editor.press("ctrl-a ctrl-c end ctrl-v");
    assert_eq!(
        editor.text().content,
        "¡ñandú, ¿qué tal? 🙂\nIFMe+=!?".repeat(2)
    );
    editor.press("shift-home shift-up ctrl-x");
    assert_eq!(editor.text().content, "¡ñandú, ¿qué tal? 🙂\n");
    assert!(!editor.says("Copied"));
    editor.press("ctrl-a delete");
    assert!(editor.objects().is_empty());
    editor.write("otra vez");
    editor.press("escape");
    assert!(!editor.sees("edit-typing") && editor.says("Delete text"));
    let (_, edits) = editor.save();
    let Kind::Text(saved) = &edits.objects[0].kind else {
        panic!("it is no text")
    };
    assert_eq!(saved.content, "otra vez");
}

/// FR-14/AC-2 and FR-14/AC-3.
#[gpui::test]
fn a_text_changes_at_once_and_is_written_again(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-text");
    editor.click_at([60.0, 80.0], 1);
    // What is chosen before writing is for what is going to be written.
    editor.click("colour-red");
    editor.write("Lago");
    let before = editor.text();
    assert_eq!((before.colour, before.is_bold), (0xE5383B, false));
    editor.click("text-bold");
    editor.click("text-italic");
    // The keys go on writing.
    editor.write("s");
    let text = editor.text();
    assert!(text.is_bold && text.is_italic && text.content == "Lagos");
    assert!(text.extent[0] > before.extent[0]);
    editor.click("text-size");
    editor.press("ctrl-a");
    editor.write("60");
    assert_eq!(editor.text().size, 60);
    editor.press("enter");
    editor.write("!");
    assert_eq!(editor.text().content, "Lagos!");
    editor.click("text-font");
    editor.write("ari");
    editor.press("enter");
    assert_eq!(editor.text().font, "Arial");
    // One step each: the font, the letter, the size, the other letter and the two styles.
    for (content, size, is_italic, is_bold) in [
        ("Lagos!", 60, true, true),
        ("Lagos", 60, true, true),
        ("Lagos", 12, true, true),
        ("Lago", 12, true, true),
        ("Lago", 12, false, true),
        ("Lago", 12, false, false),
    ] {
        editor.press("ctrl-z");
        let text = editor.text();
        let now = (
            text.content.as_str(),
            text.size,
            text.is_italic,
            text.is_bold,
        );
        assert_eq!(now, (content, size, is_italic, is_bold));
        assert_eq!(text.font, "Segoe UI");
    }
    editor.press("escape");
    editor.click_at([300.0, 250.0], 1);
    editor.press("escape");
    assert!(!editor.sees("object-delete"));
    let [left, top, right, bottom] = editor.frame();
    let middle = [(left + right) as f32 / 2.0, (top + bottom) as f32 / 2.0];
    editor.click_at(middle, 2);
    assert!(editor.sees("edit-typing"));
    editor.press("end");
    editor.write(" Traful");
    assert_eq!(editor.text().content, "Lago Traful");
    assert_eq!(editor.objects().len(), 1);
}

/// P13/AC-5: each size that is written, and each press of an arrow, is undone alone.
#[gpui::test]
fn each_size_is_undone_alone(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-text");
    editor.click_at([60.0, 80.0], 1);
    editor.write("Lago");
    let sizes = |editor: &mut Editor, sizes: &[u32]| {
        for size in sizes {
            assert_eq!(editor.text().size, *size);
            editor.press("ctrl-z");
        }
    };
    editor.click("text-size");
    editor.press("ctrl-a");
    editor.write("30");
    editor.press("enter");
    editor.click("text-size");
    editor.press("ctrl-a");
    editor.write("50");
    editor.press("enter");
    sizes(&mut editor, &[50, 30, 12]);
    editor.press("ctrl-y ctrl-y ctrl-y");
    // Without Enter, when something else has the focus.
    editor.click("text-size");
    editor.press("ctrl-a");
    editor.write("70");
    editor.click("text-bold");
    editor.click("text-size");
    editor.press("ctrl-a");
    editor.write("80");
    editor.press("up up");
    editor.press("ctrl-a");
    editor.write("90");
    sizes(&mut editor, &[90, 82, 81, 80, 70, 70, 50, 30]);
}

/// P13/AC-5: so is each colour of the picker: a drag, a key that is held down and a code.
#[gpui::test]
fn each_colour_of_the_picker_is_undone_alone(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-shapes");
    editor.draw(&[[150.0, 120.0], [250.0, 180.0]], NO_KEYS);
    editor.click("colour-custom");
    let mut colours = vec![editor.shape().colour];
    let mut note = |editor: &mut Editor| {
        let colour = editor.shape().colour;
        assert_ne!(Some(&colour), colours.last());
        colours.push(colour);
        colours.clone()
    };
    editor.drag("colour-shade", [60.0, -40.0]);
    note(&mut editor);
    editor.drag("colour-shade", [-50.0, 30.0]);
    note(&mut editor);
    editor.drag("colour-hue", [40.0, 0.0]);
    note(&mut editor);
    editor.drag("colour-hue", [-60.0, 0.0]);
    note(&mut editor);
    for code in ["#102030", "#405060"] {
        editor.click("colour-code");
        editor.press("ctrl-a");
        editor.write(code);
        editor.press("enter");
        note(&mut editor);
    }
    editor.go_to("Saturation and brightness");
    editor.hold("right", 5);
    note(&mut editor);
    editor.hold("up", 5);
    let colours = note(&mut editor);
    for expected in colours.iter().rev() {
        assert_eq!(editor.shape().colour, *expected);
        editor.press("ctrl-z");
    }
    assert!(editor.objects().is_empty());
}

/// The lines are cut by the width of the text, in different places.
#[gpui::test]
fn the_cursor_goes_through_lines_that_are_cut(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-text");
    editor.click_at([60.0, 80.0], 1);
    editor.write("ab larguisimas cd");
    editor.click("text-size");
    editor.press("ctrl-a");
    editor.write("40");
    editor.press("enter");
    // Only the long word fits.
    let width = editor.text().extent[0] as f32;
    editor.drag("object-right", [-0.27 * width, 0.0]);
    let mark = |editor: &mut Editor, keys: &'static str| {
        editor.press("pagedown");
        editor.press(keys);
        editor.write("|");
        let content = editor.text().content;
        editor.press("ctrl-z");
        content
    };
    // Under the end of the last line, somewhere near the beginning of the long one.
    let place = mark(&mut editor, "up").find('|').unwrap();
    assert!((4..9).contains(&place), "{place}");
    assert_eq!(mark(&mut editor, "up end"), "ab larguisimas| cd");
    // From the end of the long line, over a shorter one.
    assert_eq!(mark(&mut editor, "up end up"), "ab| larguisimas cd");
    assert_eq!(mark(&mut editor, "up end up down"), "ab larguisimas| cd");
    assert_eq!(mark(&mut editor, "up end down"), "ab larguisimas cd|");
    assert_eq!(mark(&mut editor, "up up up"), "|ab larguisimas cd");

    // Beyond the end of the first line, but inside of the frame.
    let area = editor.area("edit-typing");
    let beside = point(area.right() - px(3.0), area.top() + area.size.height / 6.0);
    editor.cx.simulate_click(beside, NO_KEYS);
    editor.write("|");
    assert_eq!(editor.text().content, "ab| larguisimas cd");
}

/// The keys do not wait for the fonts, and what they do is done in its order.
#[gpui::test]
fn what_is_written_fast_is_in_its_order(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-text");
    editor.click_at([60.0, 80.0], 1);
    // Nothing runs in the background until all of this ends.
    editor.at_once(&["b", "home", "a", "end", "c", "enter", "d", "up", "x"]);
    assert_eq!(editor.text().content, "axbc\nd");
    editor.at_once(&["shift-home", "ctrl-x", "end", "ctrl-v"]);
    assert_eq!(editor.text().content, "bcax\nd");
    // Who ends before that has the same.
    editor.at_once(&["end", "z", "escape"]);
    assert_eq!(editor.text().content, "bcaxz\nd");
    assert!(!editor.sees("edit-typing"));
}

/// A new text in an image without other edits, whose first layout has not arrived.
fn new_text(cx: &mut TestAppContext) -> Editor<'_> {
    let mut editor = edit(cx);
    editor.click("tool-text");
    editor.click_at([60.0, 80.0], 1);
    editor
}

/// Whatever comes after a key that waits is done after it.
#[gpui::test]
fn everything_waits_for_what_was_before(cx: &mut TestAppContext) {
    let abc = ["a", "b", "c", "shift-home"];
    let mut editor = new_text(cx);
    editor
        .cx
        .write_to_clipboard(gpui::ClipboardItem::new_string("OLD".to_owned()));
    editor.at_once(&[&abc[..], &["ctrl-x", "ctrl-v"]].concat());
    assert_eq!(editor.text().content, "abc");
    editor.at_once(&["x", "shift-home", "ctrl-c", "end", "ctrl-v"]);
    assert_eq!(editor.text().content, "abcxabcx");
    // What is selected is what is written over, deleted or taken away.
    for (keys, expected) in [
        (["x", "escape"], "x"),
        (["delete", "y"], "y"),
        (["backspace", "z"], "z"),
        (["enter", "w"], "\nw"),
    ] {
        editor.press("ctrl-a delete");
        editor.at_once(&[&abc[..], &keys[..]].concat());
        assert_eq!(editor.text().content, expected);
        if keys[1] == "escape" {
            assert!(!editor.sees("edit-typing") && editor.says("Delete text"));
            editor.press("enter");
        }
    }
    // Escape and then a key for the object.
    editor.press("ctrl-a delete");
    editor.at_once(&[&abc[..], &["escape", "delete"]].concat());
    assert!(editor.objects().is_empty());
}

/// So do the buttons, and an undo takes away what was done last.
#[gpui::test]
fn the_buttons_wait_too(cx: &mut TestAppContext) {
    let mut editor = new_text(cx);
    let act = |what: &'static str| {
        move |media: &mut super::MediaWindow,
              window: &mut gpui::Window,
              cx: &mut gpui::Context<super::MediaWindow>| {
            let editor = media.editing.as_ref().unwrap().image().clone();
            editor.update(cx, |editor, cx| editor.act_for_test(what, window, cx));
        }
    };
    editor.at_once_and(&["a", "b", "shift-home", "x"], act("bold"));
    let text = editor.text();
    assert_eq!((text.content.as_str(), text.is_bold), ("x", true));
    editor.press("ctrl-z");
    assert!(editor.text().content == "x" && !editor.text().is_bold);
    editor.press("ctrl-z");
    assert_eq!(editor.text().content, "ab");
    editor.press("ctrl-a");
    editor.at_once_and(&["c", "d", "shift-home", "y"], act("undo"));
    assert_eq!(editor.text().content, "cd");
    editor.at_once_and(&["end", "e", "home", "z"], act("draw"));
    assert_eq!(editor.text().content, "zcde");
    assert!(!editor.sees("edit-typing") && editor.sees("edit-thickness"));
    // A press of the pointer elsewhere ends the text, after what was written in it.
    editor.click("tool-text");
    editor.click_at([60.0, 80.0], 2);
    let away = editor.at([350.0, 280.0]);
    editor.at_once_and(&["end", "f", "home", "w"], |_, window, cx| {
        let event = MouseDownEvent {
            position: away,
            modifiers: NO_KEYS,
            button: MouseButton::Left,
            click_count: 1,
            first_mouse: false,
        };
        window.defer(cx, move |window, cx| {
            window.dispatch_event(gpui::PlatformInput::MouseDown(event), cx);
        });
    });
    assert_eq!(editor.objects().len(), 1);
    assert_eq!(editor.text().content, "wzcdef");
    editor.at_once_and(&["g", "home", "h"], act("delete"));
    assert_eq!(editor.text().content, "wzcdef");
}

fn with_text_tool(cx: &mut TestAppContext) -> Editor<'_> {
    let mut editor = edit(cx);
    editor.click("tool-text");
    editor
}

/// FR-11/AC-2: letters that wait are edits. Leaving, closing and changing file ask, and Save saves them.
#[gpui::test]
fn letters_that_wait_are_not_lost(cx: &mut TestAppContext) {
    use super::edit::Intent;
    let keys = ["new", "home", "x"];
    for intent in [
        Intent::Leave,
        Intent::Close,
        Intent::Browse(1),
        Intent::Browse(-1),
    ] {
        let mut editor = with_text_tool(cx);
        editor.at_once_and(&keys, move |media, window, cx| match intent {
            Intent::Close => assert!(!media.may_close(window, cx)),
            Intent::Browse(steps) => media.browse(steps, window, cx),
            Intent::Leave => media.finish_editing(intent, window, cx),
        });
        assert!(
            editor.is_editing() && editor.says("Save your changes?"),
            "{intent:?}"
        );
        editor.click("edit-stay");
        assert_eq!(editor.text().content, "x");
    }
    let mut editor = with_text_tool(cx);
    editor.at_once_and(&keys, |_, window, cx| {
        window.dispatch_action(Box::new(super::SaveAs), cx);
    });
    editor.press("enter");
    let saved = editor.saved_edits();
    let Kind::Text(text) = &saved.objects[0].kind else {
        panic!("it is no text")
    };
    assert_eq!(text.content, "x");

    // The answer Save to the question waits as well, for what is written while it is there.
    let mut editor = with_text_tool(cx);
    editor.at_once_and(&["new", "a", "b", "home", "c"], |media, window, cx| {
        media.save_edits(Some(Intent::Leave), window, cx);
    });
    editor.press("enter");
    let saved = editor.saved_edits();
    assert!(matches!(&saved.objects[0].kind, Kind::Text(text) if text.content == "cab"));
}

/// FR-45/AC-2: a text that is still being written has the keyboard again, wherever it was meanwhile.
#[gpui::test]
fn the_text_has_the_keyboard_again_after_anything_else(cx: &mut TestAppContext) {
    let mut editor = new_text(cx);
    editor.write("a");
    let zoom = editor.value("zoom-level");
    let mut expected = "a".to_owned();
    let mut goes_on = |editor: &mut Editor, what: &str| {
        editor.write("+");
        editor.write("b");
        expected.push_str("+b");
        assert_eq!(editor.text().content, expected, "{what}");
        assert_eq!(editor.value("zoom-level"), zoom, "{what}");
        assert!(editor.sees("edit-typing"), "{what}");
    };
    goes_on(&mut editor, "nothing");
    type Leave = fn(&mut Editor);
    let leaves: [(&str, Leave); 4] = [
        ("leave", |editor| editor.click("edit-leave")),
        ("close", |editor| assert!(!editor.cx.simulate_close())),
        ("next", |editor| {
            editor.at_once_and(&[], |media, window, cx| media.browse(1, window, cx));
        }),
        ("previous", |editor| {
            editor.at_once_and(&[], |media, window, cx| media.browse(-1, window, cx));
        }),
    ];
    for (what, leave) in leaves {
        for stays_with_a_key in [false, true] {
            leave(&mut editor);
            assert!(editor.says("Save your changes?"), "{what}");
            if stays_with_a_key {
                editor.press("escape");
            } else {
                editor.click("edit-stay");
            }
            goes_on(&mut editor, what);
        }
    }
    // Each one opens and is put away with the pointer.
    editor.click("more");
    editor.click("more");
    goes_on(&mut editor, "the menu");
    editor.click("text-font");
    editor.click_at([390.0, 290.0], 1);
    assert!(!editor.sees("select-list"));
    goes_on(&mut editor, "the list of fonts");
    editor.click("text-font");
    editor.click("text-font");
    goes_on(&mut editor, "the field of the fonts");
    editor.click("colour-custom");
    goes_on(&mut editor, "the picker");
    editor.drag("colour-shade", [30.0, 20.0]);
    goes_on(&mut editor, "a colour");
    editor.click("colour-code");
    editor.drag("colour-hue", [30.0, 0.0]);
    goes_on(&mut editor, "a hue");
    // The control that has the focus goes away with the picker.
    editor.click("colour-code");
    editor.click("colour-custom");
    goes_on(&mut editor, "without the picker");
    editor.at_once_and(&[], |media, _, cx| {
        media.say(Some(crate::windows::file_notice::Said::NotEditable), cx);
    });
    editor.click("file-notice-dismiss");
    goes_on(&mut editor, "a notice");
    editor.press("escape");
    assert!(!editor.sees("edit-typing") && editor.says("Delete text"));
}

/// The selected object has it as well, also after the dialog that saves.
#[gpui::test]
fn the_selected_object_has_the_keyboard_again(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-shapes");
    editor.draw(&[[100.0, 80.0], [160.0, 140.0]], NO_KEYS);
    let mut left = 100;
    let mut goes_on = |editor: &mut Editor| {
        assert_eq!(focused(editor.cx), "Rectangle");
        editor.press("right");
        left += 16;
        assert_eq!(editor.frame()[0], left);
    };
    editor.click("edit-leave");
    editor.click("edit-stay");
    goes_on(&mut editor);
    editor.press("ctrl-s");
    editor.press("escape");
    goes_on(&mut editor);
    editor.click("edit-save");
    editor.press("escape");
    goes_on(&mut editor);
    editor.click("edit-leave");
    editor.click("dialog-accept");
    editor.press("escape");
    goes_on(&mut editor);
}

/// A step that goes back to the frame of the crop has no place for the text.
#[gpui::test]
fn undoing_as_far_as_the_crop_ends_the_text(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.drag("crop-right", [-100.0, 0.0]);
    editor.click("tool-text");
    editor.click_at([150.0, 100.0], 1);
    editor.write("a");
    editor.press("ctrl-z ctrl-z");
    assert!(editor.sees("crop-frame") && !editor.sees("edit-typing"));
    editor.press("ctrl-z");
    assert!(!editor.has_edits());
}

/// What comes after Ctrl+S is for the dialog, and what came before is in the file.
#[gpui::test]
fn a_save_ends_the_text_before_what_comes_after(cx: &mut TestAppContext) {
    let mut editor = with_text_tool(cx);
    editor.at_once_and(&["new", "a", "b", "home", "x"], |media, window, cx| {
        let editor = media.editing.as_ref().unwrap().image().clone();
        editor.update(cx, |editor, cx| {
            editor.act_for_test("save", window, cx);
            for key in ["enter", "delete"] {
                let event = gpui::KeyDownEvent {
                    keystroke: gpui::Keystroke::parse(key).unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                };
                editor.press_key_for_test(&event, window, cx);
            }
        });
    });
    assert!(editor.says("Save image") && !editor.sees("edit-typing"));
    assert_eq!(editor.text().content, "xab");
    editor.press("enter");
    let saved = editor.saved_edits();
    assert!(matches!(&saved.objects[0].kind, Kind::Text(text) if text.content == "xab"));
}

/// The size that the user writes while something waits stays in its field.
#[gpui::test]
fn a_size_is_not_put_back_while_something_waits(cx: &mut TestAppContext) {
    let mut editor = with_text_tool(cx);
    editor.at_once_and(&["new", "a", "home", "x"], |media, window, cx| {
        let editor = media.editing.as_ref().unwrap().image().clone();
        let shown = editor.update(cx, |editor, cx| {
            editor.write_size_for_test("30", window, cx)
        });
        assert_eq!(shown, Some(30));
    });
    let text = editor.text();
    assert_eq!((text.content.as_str(), text.size), ("xa", 30));
}

/// If what waits is no edit in the end, nobody is asked.
#[gpui::test]
fn nobody_is_asked_about_nothing(cx: &mut TestAppContext) {
    use super::edit::Intent;
    let mut editor = with_text_tool(cx);
    editor.at_once_and(&["new", "home", "up"], |media, window, cx| {
        media.finish_editing(Intent::Leave, window, cx);
    });
    assert!(!editor.is_editing() && !editor.says("Save your changes?"));
}

#[gpui::test]
fn the_window_closes_when_nothing_was_written(cx: &mut TestAppContext) {
    let mut editor = with_text_tool(cx);
    editor.at_once_and(&["new", "home"], |media, window, cx| {
        assert!(!media.may_close(window, cx), "it waits");
    });
    assert!(!editor.is_open());
}

/// Without the places of the letters, what is written stays, and nothing is deleted from a place that nobody knows.
#[gpui::test]
fn nothing_is_deleted_where_the_cursor_is_not_known_to_be(cx: &mut TestAppContext) {
    let mut editor = new_text(cx);
    editor.change_editor(|editor, _, _| editor.fails_to_lay_out = true);
    editor.at_once(&["a", "b", "shift-home", "delete", "backspace", "ctrl-x", "c"]);
    assert_eq!(editor.text().content, "abc");
    // From an end that is known, it goes on.
    editor.at_once(&["up", "backspace", "pagedown", "backspace"]);
    assert_eq!(editor.text().content, "ab");
    editor.at_once(&["home", "ctrl-a", "delete"]);
    assert!(editor.objects().is_empty());
}

/// The size of a text can arrive when the pointer already has it.
#[gpui::test]
fn a_drag_keeps_the_size_that_arrives_meanwhile(cx: &mut TestAppContext) {
    let mut editor = new_text(cx);
    editor.write("Lago Traful");
    editor.press("escape");
    editor.choose_fonts(&["Courier New"]);
    let expected = editor.text().extent;
    editor.press("ctrl-z");
    let before = editor.text().extent;
    assert_ne!(before, expected);
    for handle in [None, Some("object-turn")] {
        let from = match handle {
            Some(handle) => editor.area(handle).center(),
            None => {
                let [left, top, right, bottom] = editor.frame();
                editor.at([(left + right) as f32 / 2.0, (top + bottom) as f32 / 2.0])
            }
        };
        editor.change_editor(|editor, window, cx| {
            editor.choose_font_for_test("Courier New", cx);
            // Before the answer, with the old size.
            let press = MouseDownEvent {
                position: from,
                modifiers: NO_KEYS,
                button: MouseButton::Left,
                click_count: 1,
                first_mouse: false,
            };
            window.defer(cx, move |window, cx| {
                window.dispatch_event(gpui::PlatformInput::MouseDown(press), cx);
            });
        });
        for by in [10.0, 20.0, 30.0] {
            let to = from + point(px(by), px(by / 2.0));
            editor
                .cx
                .simulate_mouse_move(to, MouseButton::Left, NO_KEYS);
            assert_eq!(editor.text().extent, expected, "{handle:?}");
        }
        let last = from + point(px(30.0), px(15.0));
        editor
            .cx
            .simulate_mouse_up(last, MouseButton::Left, NO_KEYS);
        assert_eq!(editor.text().extent, expected);
        editor.press("ctrl-z ctrl-z");
        assert_eq!(
            (editor.text().extent, editor.text().font.as_str()),
            (before, "Segoe UI")
        );
    }
}

/// The places of the letters are always those of the last font, whichever was read first.
#[gpui::test]
fn the_last_font_is_the_one_that_counts(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-text");
    editor.click_at([60.0, 80.0], 1);
    editor.write("Lago Traful");
    let extent = |editor: &mut Editor| editor.text().extent;
    let mut each = Vec::new();
    for font in ["Courier New", "Arial"] {
        editor.choose_fonts(&[font]);
        each.push(extent(&mut editor));
    }
    assert_ne!(each[0], each[1]);
    editor.choose_fonts(&["Courier New", "Arial", "Georgia", "Courier New"]);
    assert_eq!(
        (editor.text().font.as_str(), extent(&mut editor)),
        ("Courier New", each[0])
    );
    editor.choose_fonts(&["Georgia", "Courier New", "Arial"]);
    assert_eq!(
        (editor.text().font.as_str(), extent(&mut editor)),
        ("Arial", each[1])
    );
    // One that was never measured is, when it comes back.
    for _ in 0..2 {
        editor.press("ctrl-z");
    }
    let georgia = extent(&mut editor);
    assert_eq!(editor.text().font, "Georgia");
    assert!(georgia != each[0] && georgia != each[1]);
}

/// An object that goes away while the pointer has it does not come back.
#[gpui::test]
fn a_drag_ends_when_its_object_goes_away(cx: &mut TestAppContext) {
    for keys in ["delete", "ctrl-z", "ctrl-z ctrl-z"] {
        let mut editor = edit(cx);
        editor.click("tool-shapes");
        editor.click("style-solid");
        editor.draw(&[[100.0, 80.0], [220.0, 180.0]], NO_KEYS);
        let from = editor.at([160.0, 130.0]);
        editor
            .cx
            .simulate_mouse_down(from, MouseButton::Left, NO_KEYS);
        let step = |by: f32| from + point(px(by), px(0.0));
        editor
            .cx
            .simulate_mouse_move(step(20.0), MouseButton::Left, NO_KEYS);
        assert_eq!(editor.frame()[0], 140);
        editor.press(keys);
        let (count, can_redo) = (editor.objects().len(), can_press(editor.cx, "Redo"));
        assert_eq!(
            (count, can_redo),
            (usize::from(keys == "ctrl-z"), keys != "delete")
        );
        let place = (count > 0).then(|| editor.frame());
        editor
            .cx
            .simulate_mouse_move(step(40.0), MouseButton::Left, NO_KEYS);
        editor
            .cx
            .simulate_mouse_up(step(40.0), MouseButton::Left, NO_KEYS);
        assert_eq!(editor.objects().len(), count, "{keys}");
        assert_eq!((count > 0).then(|| editor.frame()), place);
        assert_eq!(can_press(editor.cx, "Redo"), can_redo, "{keys}");
    }
}

/// P13/AC-5 while writing: a word, a break and what is deleted are steps.
#[gpui::test]
fn each_word_is_undone_alone(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-text");
    editor.click_at([60.0, 80.0], 1);
    editor.write("uno dos  tres");
    editor.press("enter");
    editor.write("a");
    editor.press("backspace backspace");
    let steps = [
        "uno dos  tres\na",
        "uno dos  tres\n",
        "uno dos  tres",
        "uno dos  ",
        "uno ",
    ];
    for expected in steps {
        editor.press("ctrl-z");
        assert_eq!(editor.text().content, expected);
    }
    editor.press("ctrl-z");
    assert!(editor.objects().is_empty() && !can_press(editor.cx, "Undo"));
    // The cursor is still there.
    editor.press("ctrl-y ctrl-y");
    assert_eq!(editor.text().content, "uno dos  ");
    editor.write("x");
    assert_eq!(editor.text().content, "uno dos  x");
}

/// What an input method composes is seen, and it is not a step of its own.
#[gpui::test]
fn what_is_composed_is_written_in_its_place(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-text");
    editor.click_at([60.0, 80.0], 1);
    editor.write("a");
    editor.compose("ni");
    assert_eq!(editor.text().content, "ani");
    editor.compose("に");
    assert_eq!(editor.text().content, "aに");
    editor.write("二");
    assert_eq!(editor.text().content, "a二");
    editor.press("ctrl-z");
    assert!(editor.objects().is_empty());
}

/// FR-11/AC-4 with the pointer.
#[gpui::test]
fn what_is_placed_is_selected_moved_resized_and_deleted(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-draw");
    editor.draw(&[[40.0, 40.0], [100.0, 80.0]], NO_KEYS);
    editor.click("tool-shapes");
    editor.click("shape-arrow");
    editor.draw(&[[200.0, 200.0], [300.0, 260.0]], NO_KEYS);
    assert!(editor.sees("object-start") && !editor.sees("object-top-left"));
    editor.drag("object-end", [20.0, -60.0]);
    assert_eq!(editor.frame(), [200, 200, 320, 200]);
    // A click that trembles moves nothing.
    editor.draw(&[[260.0, 201.0], [262.0, 203.0]], NO_KEYS);
    assert_eq!(editor.frame(), [200, 200, 320, 200]);
    // From its middle, all of it.
    editor.draw(&[[260.0, 201.0], [250.0, 151.0]], NO_KEYS);
    assert_eq!(editor.frame(), [190, 150, 310, 150]);
    assert_eq!(editor.objects().len(), 2);

    // The stroke is selected with a click, and its tool is the one in use.
    editor.click_at([70.0, 60.0], 1);
    assert!(editor.says("Delete stroke") && editor.sees("edit-thickness"));
    assert!(can_press(editor.cx, "Bring to front") && !can_press(editor.cx, "Send to back"));
    editor.click("object-front");
    assert!(!can_press(editor.cx, "Bring to front"));
    let before = editor.frame();
    editor.drag("object-bottom-right", [40.0, 10.0]);
    let after = editor.frame();
    assert_eq!(after[..2], before[..2]);
    assert_eq!([after[2] - before[2], after[3] - before[3]], [40, 10]);
    assert_eq!(editor.stroke().thickness, 9);
    editor.click("colour-black");
    assert_eq!(editor.stroke().colour, 0x1A1A1A);
    editor.drag("object-turn", [60.0, 60.0]);
    assert_ne!(editor.last().placement.turn[0][1], 0.0);
    editor.click("object-delete");
    assert_eq!(editor.objects().len(), 1);
    assert!(!editor.sees("object-delete"));
    // A click where there is nothing leaves nothing selected.
    editor.click("tool-shapes");
    editor.click_at([250.0, 150.0], 1);
    assert!(editor.sees("object-delete"));
    editor.click_at([20.0, 280.0], 1);
    assert!(!editor.sees("object-delete"));
    assert_eq!(editor.objects().len(), 1);
}

/// P13/AC-2 and P13/AC-3.
#[gpui::test]
fn a_text_is_upright_in_a_turned_image_and_goes_with_it(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-rotate");
    editor.click("turn-right");
    editor.click("tool-text");
    // The middle of the picture is still in the middle of the stage.
    editor.click_at([200.0, 150.0], 1);
    editor.write("arriba");
    let area = editor.area("edit-typing");
    assert!(area.size.width > area.size.height, "{area:?}");
    let turn = editor.last().placement.turn;
    assert_eq!(
        turn.map(|row| row.map(f64::round)),
        [[0.0, 1.0], [-1.0, 0.0]]
    );
    editor.click("tool-rotate");
    editor.click("turn-left");
    editor.click("flip-across");
    editor.click("tool-text");
    // It is on its side now, and it can still be written.
    editor.click_at([200.0, 120.0], 2);
    let area = editor.area("edit-typing");
    assert!(area.size.width < area.size.height, "{area:?}");
    editor.press("end");
    editor.write("!");
    assert_eq!(editor.text().content, "arriba!");
}

/// FR-11/AC-3: what is drawn at any zoom is where the pointer is.
#[gpui::test]
fn objects_are_where_the_pointer_is_at_any_zoom(cx: &mut TestAppContext) {
    let mut editor = open(["a.png", "4000x3000.png", "b.png"], [4000, 3000], cx);
    editor.press("e");
    editor.click("tool-shapes");
    editor.draw(&[[150.0, 120.0], [250.0, 180.0]], NO_KEYS);
    let fitted = editor.frame();
    for _ in 0..12 {
        editor.click("zoom-in");
    }
    editor.press("delete");
    editor.draw(&[[150.0, 120.0], [250.0, 180.0]], NO_KEYS);
    let near = editor.frame();
    let times = f64::from(fitted[2] - fitted[0]) / f64::from(near[2] - near[0]);
    assert!(times > 5.0, "{times}");
    let handle = editor.area("object-top-left").center();
    let corner = editor.at([150.0, 120.0]);
    // The frame leaves a gap of 5 px, so that it does not hide an outline.
    let gap = corner - handle;
    assert!((gap.x - px(5.0)).abs() < px(1.0) && (gap.y - px(5.0)).abs() < px(1.0));
}

/// FR-11/AC-4 without the pointer.
#[gpui::test]
fn objects_are_put_and_changed_with_the_keyboard_alone(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.go_to("Shapes");
    editor.press("enter");
    editor.go_to("Picture");
    assert!(editor.sees("focus-ring"));
    editor.press("enter");
    let start = editor.frame();
    assert!(start[2] > start[0] && start[3] > start[1]);
    assert_eq!(focused(editor.cx), "Rectangle");
    // Each arrow is 8 pixels of the design, which are 16 of the picture.
    editor.press("right down down");
    assert_eq!(editor.frame()[..2], [start[0] + 16, start[1] + 32]);
    editor.press("shift-right shift-up");
    let frame = editor.frame();
    assert_eq!(frame[2] - frame[0], start[2] - start[0] + 16);
    assert_eq!(frame[3] - frame[1], start[3] - start[1] - 16);
    editor.press("alt-right");
    assert_ne!(editor.last().placement.turn[0][1], 0.0);
    // A key that is held is one step.
    editor.hold("left", 9);
    for _ in 0..2 {
        editor.press("ctrl-z");
    }
    assert_eq!(editor.frame(), frame);
    // The options, with the object still selected.
    editor.go_to("Opacity");
    editor.press("home");
    assert_eq!(editor.shape().opacity, 10);
    // Arrows are of the control that has the keyboard.
    assert_eq!(editor.frame(), frame);

    editor.go_to("Text");
    editor.press("enter");
    editor.go_to("Picture");
    editor.press("enter");
    editor.write("hola");
    editor.press("escape");
    assert_eq!(focused(editor.cx), "Text: hola");
    editor.press("enter");
    editor.write("!");
    editor.press("escape delete");
    assert_eq!(editor.objects().len(), 1);
    // Tab reaches the one that is left, and the tool changes only when a key is for it.
    editor.go_to("Rectangle");
    assert!(editor.says("Font") && !editor.says("Delete rectangle"));
    editor.press("space");
    assert!(editor.says("Delete rectangle"));
    editor.press("delete");
    assert!(editor.objects().is_empty());
}

/// The options of the three tools fit in the smallest window, also with an object selected.
#[gpui::test]
fn the_options_fit_in_the_smallest_window(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.resize([MIN_SIZE.width, MIN_SIZE.height]);
    let check = |editor: &mut Editor, ids: &[&'static str]| {
        let panel = editor.area("edit-panel");
        for id in ids {
            let area = editor.area(id);
            assert!(
                area.left() >= px(0.0) && area.right() <= px(MIN_SIZE.width),
                "{id}"
            );
            assert!(
                area.top() >= panel.top() && area.bottom() <= panel.bottom(),
                "{id}"
            );
        }
        assert!(editor.area("edit-stage").size.height > px(60.0));
    };
    editor.click("tool-shapes");
    editor.draw(&[[150.0, 120.0], [250.0, 180.0]], NO_KEYS);
    check(
        &mut editor,
        &[
            "shape-arrow",
            "style-solid",
            "colour-custom",
            "edit-opacity",
            "edit-thickness",
            "object-delete",
        ],
    );
    editor.click("tool-draw");
    check(
        &mut editor,
        &["colour-white", "edit-thickness", "edit-opacity"],
    );
    editor.click("tool-text");
    check(
        &mut editor,
        &["text-font", "text-size", "text-italic", "colour-custom"],
    );
    editor.click("colour-custom");
    check(&mut editor, &["colour-picker"]);
    editor.click("colour-custom");
    check(&mut editor, &["text-font"]);
}

#[gpui::test]
fn any_colour_can_be_chosen(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-shapes");
    editor.draw(&[[150.0, 120.0], [250.0, 180.0]], NO_KEYS);
    editor.click("colour-custom");
    assert!(editor.sees("colour-picker"));
    let steps = |editor: &mut Editor| {
        let mut steps = 0;
        while can_press(editor.cx, "Undo") {
            editor.press("ctrl-z");
            steps += 1;
        }
        steps
    };
    editor.drag("colour-shade", [60.0, -40.0]);
    let colour = editor.shape().colour;
    assert_ne!(colour, 0xE5383B);
    // The shape and its colour.
    assert_eq!(steps(&mut editor), 2);
    editor.press("ctrl-y ctrl-y");
    assert_eq!(editor.shape().colour, colour);
    editor.click("colour-green");
    assert!(!editor.sees("colour-picker"));
    assert!(
        announced(editor.cx)
            .iter()
            .any(|(role, name)| role == "RadioButton" && name == "Green")
    );
}

impl Editor<'_> {
    fn strength(&mut self) -> u8 {
        match self.last().kind {
            Kind::Pixelate(area) => area.strength,
            other => panic!("{other:?}"),
        }
    }
}

/// The blocks of an area stay the same whatever is done to it, and no other one has them.
#[gpui::test]
fn each_area_keeps_its_own_blocks(cx: &mut TestAppContext) {
    let seeds = |editor: &mut Editor| -> Vec<u32> {
        let areas = editor
            .objects()
            .into_iter()
            .map(|object| match object.kind {
                Kind::Pixelate(area) => area.seed,
                other => panic!("{other:?}"),
            });
        areas.collect()
    };
    let mut editor = edit(cx);
    editor.click("tool-pixelate");
    editor.draw(&[[100.0, 80.0], [220.0, 180.0]], NO_KEYS);
    let first = seeds(&mut editor);
    editor.drag("edit-strength", [900.0, 0.0]);
    editor.draw(&[[150.0, 130.0], [160.0, 120.0]], NO_KEYS);
    editor.drag("object-bottom-right", [20.0, 40.0]);
    assert_eq!(seeds(&mut editor), first);
    editor.press("escape");
    editor.draw(&[[300.0, 200.0], [340.0, 240.0]], NO_KEYS);
    let both = seeds(&mut editor);
    assert!(both.len() == 2 && both[0] == first[0] && both[1] != first[0]);
    editor.press("ctrl-z ctrl-z ctrl-z ctrl-z ctrl-z");
    assert!(editor.objects().is_empty());
    editor.press("ctrl-y ctrl-y ctrl-y ctrl-y ctrl-y");
    assert_eq!(seeds(&mut editor), both);
}

/// Windows may not say the last movement before the button goes up. What is dragged ends where that happens, and all of it is
/// one step.
#[gpui::test]
fn a_drag_ends_where_the_button_goes_up(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    for is_sudden in [false, true] {
        for tool in ["tool-pixelate", "tool-shapes"] {
            editor.click(tool);
            let from = editor.at([100.0, 80.0]);
            editor.jump(from, [120.0, 100.0], NO_KEYS, is_sudden);
            assert_eq!(editor.frame(), [100, 80, 220, 180], "{tool}");
            // From its edge, because a shape has nothing inside, and between two handles.
            let from = editor.at([130.0, 81.0]);
            editor.jump(from, [30.0, 20.0], NO_KEYS, is_sudden);
            assert_eq!(editor.frame(), [130, 100, 250, 200], "{tool}");
            let from = editor.area("object-bottom-right").center();
            editor.jump(from, [40.0, 10.0], NO_KEYS, is_sudden);
            assert_eq!(editor.frame(), [130, 100, 290, 210], "{tool}");
            for expected in [[130, 100, 250, 200], [100, 80, 220, 180]] {
                editor.press("ctrl-z");
                assert_eq!(editor.frame(), expected, "{tool}");
            }
            editor.press("ctrl-z");
            assert!(editor.objects().is_empty());
            let from = editor.at([100.0, 80.0]);
            editor.jump(from, [40.0, 10.0], SHIFT, is_sudden);
            assert_eq!(editor.frame(), [100, 80, 140, 120], "{tool}");
            editor.press("ctrl-z");
        }

        editor.click("tool-draw");
        let from = editor.at([50.0, 60.0]);
        editor.jump(from, [80.0, 40.0], NO_KEYS, is_sudden);
        let points: Vec<[f32; 2]> = editor.stroke().points.into();
        assert_eq!(points.last(), Some(&[80.0, 40.0]));
        // From its handle, half a turn.
        editor.click_at([90.0, 80.0], 1);
        let handle = editor.area("object-turn").center();
        let middle = editor.at([90.0, 80.0]);
        let by =
            [middle.x - handle.x, middle.y - handle.y].map(|side| f32::from(side) * 2.0 * SCALE);
        // Not through its middle, where there is no angle.
        editor.jump(handle, by, NO_KEYS, true);
        let turn = editor.last().placement.turn;
        assert!((turn[0][0] + 1.0).abs() < 0.01, "{turn:?}");
        editor.press("ctrl-z");
        assert_eq!(editor.last().placement.turn, Affine::shift([0.0; 2]).turn);
        editor.press("ctrl-z");
        assert!(editor.objects().is_empty());

        // The end of what is selected in a text.
        editor.click("tool-text");
        editor.click_at([60.0, 200.0], 1);
        editor.write("Lago Traful");
        let [left, top, right, bottom] = editor.frame().map(|side| side as f32);
        let from = editor.at([right - 1.0, f32::midpoint(top, bottom)]);
        editor.jump(from, [left - right, 0.0], NO_KEYS, is_sudden);
        editor.write("A");
        assert_eq!(editor.text().content, "A");
        while !editor.objects().is_empty() {
            editor.press("ctrl-z");
        }
    }

    editor.click("tool-crop");
    for is_sudden in [false, true] {
        let from = editor.area("crop-bottom-right").center();
        editor.jump(from, [-100.0, -60.0], NO_KEYS, is_sudden);
        assert_eq!(editor.size(), "300 × 240 px");
        editor.press("ctrl-z");
        assert_eq!(editor.size(), "400 × 300 px");
    }
    // Without any movement, nothing has changed.
    editor.click("crop-bottom-right");
    editor.click("crop-frame");
    assert!(!editor.has_edits());
}

/// FR-17/AC-1.
#[gpui::test]
fn an_area_is_hidden_moved_resized_and_deleted(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-pixelate");
    assert!(editor.says("Drag over the area to hide.") && !editor.sees("object-delete"));
    editor.draw(&[[100.0, 80.0], [150.0, 90.0], [220.0, 180.0]], NO_KEYS);
    assert_eq!(editor.frame(), [100, 80, 220, 180]);
    assert_eq!(editor.strength(), 10);
    assert!(editor.says("Delete area") && editor.sees("object-top-left"));
    // It only turns with the picture.
    assert!(!editor.sees("object-turn"));
    editor.press("alt-right");
    assert_eq!(editor.last().placement, Affine::shift([100.0, 80.0]));

    editor.drag("edit-strength", [900.0, 0.0]);
    assert_eq!(
        (editor.strength(), editor.value("edit-strength")),
        (20, "20".to_owned())
    );
    editor.drag("edit-strength", [-900.0, 0.0]);
    assert_eq!(editor.strength(), 1);
    editor.draw(&[[150.0, 130.0], [160.0, 120.0]], NO_KEYS);
    assert_eq!(editor.frame(), [110, 70, 230, 170]);
    editor.drag("object-bottom-right", [20.0, 40.0]);
    assert_eq!(editor.frame(), [110, 70, 250, 210]);
    for expected in [[110, 70, 230, 170], [100, 80, 220, 180]] {
        editor.press("ctrl-z");
        assert_eq!(editor.frame(), expected);
    }
    editor.press("ctrl-z");
    assert_eq!(editor.strength(), 20);
    // The next one hides as much as the last one that was chosen, and Shift makes it square.
    editor.press("escape");
    editor.draw(&[[300.0, 200.0], [340.0, 210.0]], SHIFT);
    assert_eq!(
        (editor.frame(), editor.objects().len()),
        ([300, 200, 340, 240], 2)
    );
    editor.click("object-delete");
    assert_eq!(editor.objects().len(), 1);
    // A click hides nothing.
    editor.click_at([20.0, 20.0], 1);
    assert_eq!(editor.objects().len(), 1);
}

#[gpui::test]
fn an_area_is_hidden_with_the_keyboard_alone(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.go_to("Pixelate");
    editor.press("enter");
    editor.go_to("Picture");
    editor.press("enter");
    assert_announced(editor.cx, "Group", "Pixelated area");
    assert_eq!(focused(editor.cx), "Pixelated area");
    let [left, top, right, bottom] = editor.frame();
    assert_eq!([left + right, top + bottom], [400, 300]);
    editor.press("right down");
    assert_eq!(
        editor.frame(),
        [left + 16, top + 16, right + 16, bottom + 16]
    );
    editor.press("shift-right shift-up");
    assert_eq!(editor.frame(), [left + 16, top + 16, right + 32, bottom]);
    editor.go_to("Strength");
    editor.press("right right");
    assert_eq!(editor.strength(), 12);
    editor.go_to("Pixelated area");
    editor.press("delete");
    assert!(editor.objects().is_empty());
    editor.press("ctrl-z");
    assert_eq!(editor.objects().len(), 1);
}

/// BR-04: whoever saves it asks for metadata without any copy of what is hidden.
#[gpui::test]
fn what_is_hidden_is_said_when_saving(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.drag("crop-bottom-right", [-100.0, -50.0]);
    editor.press("ctrl-s");
    assert!(!editor.asks_to_hide());
    editor.press("escape");
    editor.click("tool-pixelate");
    editor.press("enter");
    editor.press("ctrl-s");
    assert!(editor.asks_to_hide());
    editor.press("enter");
    let edits = editor.saved_edits();
    assert!(edits.hides());
}
