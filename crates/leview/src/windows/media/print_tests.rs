//! Printing the image of a window (FR-19). The preview is drawn as in the program, and nothing reaches a printer.

use std::sync::{Arc, Mutex};

use gpui::TestAppContext;
use leview_core::print::{Reason, Trouble};

use super::edit_tests::{Editor, edit, open};
use crate::print::testing::{FakePrinters, use_fake_printers};
use crate::printing::News;
use crate::ui::testing::{accessibility_tree, assert_announced, can_press, focused};
use crate::windows::MIN_SIZE;

const PHOTOS: [&str; 3] = ["400x299.png", "400x300.png", "400x301.png"];

fn printers(editor: &mut Editor) -> Arc<Mutex<FakePrinters>> {
    editor.cx.update(|_, cx| use_fake_printers(cx))
}

/// An image with the dialog open.
fn print(cx: &mut TestAppContext) -> (Editor<'_>, Arc<Mutex<FakePrinters>>) {
    let mut window = open(PHOTOS, [400, 300], cx);
    let printers = printers(&mut window);
    window.press("ctrl-p");
    assert!(window.sees("print-preview"));
    (window, printers)
}

fn printed(printers: &Mutex<FakePrinters>) -> Vec<String> {
    std::mem::take(&mut printers.lock().unwrap().printed)
}

/// FR-19/AC-1, and FR-45: Ctrl+P and Enter are enough.
#[gpui::test]
fn an_image_is_printed_with_what_the_user_chooses(cx: &mut TestAppContext) {
    let (mut window, printers) = print(cx);
    // The default printer, and the paper as the picture lies.
    window.press("enter");
    assert_eq!(
        printed(&printers),
        ["Study printer: 1 landscape fit 400x300 at 96 400x300.png"]
    );
    assert!(!window.sees("print-preview"));
    assert!(window.says("Sent to Study printer"));

    window.press("ctrl-p");
    assert!(!window.says("Sent to Study printer"));
    let lying = window.area("print-preview").size;
    assert!(lying.width > lying.height);
    window.click("print-portrait");
    let upright = window.area("print-preview").size;
    assert!(upright.width < upright.height);
    window.click("print-actual");
    window.click("print-copies");
    window.press("up up");
    window.click("print-printer");
    window.press("down enter");
    window.click("dialog-accept");
    assert_eq!(
        printed(&printers),
        ["Zeta: 3 portrait actual 400x300 at 96 400x300.png"]
    );
}

/// Choosing with the pointer, also what was already chosen, leaves Enter to print.
#[gpui::test]
fn enter_prints_after_clicking_any_option(cx: &mut TestAppContext) {
    let (mut window, printers) = print(cx);
    window.click("print-landscape");
    window.click("print-fit");
    window.press("enter");
    assert_eq!(printed(&printers).len(), 1);
    window.press("ctrl-p");
    window.click("print-portrait");
    window.click("print-portrait");
    window.press("enter");
    assert_eq!(
        printed(&printers),
        ["Study printer: 1 portrait fit 400x300 at 96 400x300.png"]
    );
}

#[gpui::test]
fn everything_is_reached_with_the_keyboard_and_has_a_name(cx: &mut TestAppContext) {
    let (mut window, printers) = print(cx);
    for (role, name) in [
        ("Heading", "Print"),
        ("Image", "Preview"),
        ("ComboBox", "Printer"),
        ("SpinButton", "Copies"),
    ] {
        assert_announced(window.cx, role, name);
    }
    for name in ["Cancel", "Print"] {
        assert!(can_press(window.cx, name), "{name}");
    }
    let mut order = Vec::new();
    for _ in 0..6 {
        window.press("tab");
        order.push(focused(window.cx));
    }
    assert_eq!(
        order,
        [
            "Printer",
            "Copies",
            "Landscape",
            "Fit to page",
            "Cancel",
            "Print"
        ]
    );
    window.press("tab tab tab left tab right shift-tab shift-tab shift-tab");
    // Escape closes the list before the dialog.
    window.press("space");
    assert!(window.sees("select-list"));
    window.press("escape");
    assert!(!window.sees("select-list") && window.sees("print-preview"));
    window.press("tab tab tab tab tab enter");
    assert_eq!(
        printed(&printers),
        ["Study printer: 1 portrait actual 400x300 at 96 400x300.png"]
    );
    window.press("ctrl-p escape");
    assert!(!window.sees("print-preview"));
    assert_eq!(printed(&printers), [] as [&str; 0]);
}

/// P14/AC-3: the density of the file, or 96.
#[gpui::test]
fn the_actual_size_comes_from_the_file(cx: &mut TestAppContext) {
    let mut window = open(PHOTOS, [400, 300], cx);
    let printers = printers(&mut window);
    window.press("ctrl-p");
    window.click("print-actual");
    assert!(!window.sees("print-cut"));
    window.press("escape");

    window.set_density(Some([1000, 1000]));
    window.press("pagedown pageup ctrl-p");
    assert!(!window.sees("print-cut"));
    window.click("print-actual");
    // 40 inches of picture.
    assert!(window.says(
        "At its actual size the picture is larger than the paper. Only the centre will be printed."
    ));
    window.click("dialog-accept");
    assert_eq!(
        printed(&printers),
        ["Study printer: 1 landscape actual 400x300 at 10 400x300.png"]
    );
}

/// FR-19/AC-2: what is printed is what is on screen, and it is still not saved.
#[gpui::test]
fn the_edits_are_printed_without_being_saved(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    let printers = printers(&mut editor);
    editor.drag("crop-bottom-right", [-300.0, -50.0]);
    editor.press("ctrl-p");
    editor.press("enter");
    // The frame counts although it is not applied, and the paper follows the new form.
    assert_eq!(
        printed(&printers),
        ["Study printer: 1 portrait fit 100x250 at 96 400x300.png"]
    );
    assert!(editor.is_editing() && editor.has_edits() && editor.says("Sent to Study printer"));
    assert_eq!(editor.size(), "100 × 250 px");

    // Also what is being written, and an area that hides something.
    editor.click("tool-pixelate");
    editor.press("enter");
    editor.click("tool-text");
    editor.press("enter");
    editor.cx.simulate_input("Hola");
    editor.press("ctrl-p");
    editor.press("enter");
    let edits = printers.lock().unwrap().edits.pop().unwrap();
    assert!(edits.hides() && edits.objects.len() == 2);
    editor.press("escape");
    assert!(editor.is_editing());
}

/// FR-19/AC-3.
#[gpui::test]
fn without_a_printer_it_says_so(cx: &mut TestAppContext) {
    let mut window = open(PHOTOS, [400, 300], cx);
    let printers = printers(&mut window);
    printers.lock().unwrap().names = Ok(Vec::new());
    window.press("ctrl-p");
    assert!(window.says("No printer is available."));
    assert!(window.sees("print-preview") && !window.sees("print-printer"));
    assert!(can_press(window.cx, "Close") && !window.sees("dialog-cancel"));
    window.press("enter");
    assert!(!window.sees("print-preview"));
    printers.lock().unwrap().names = Err(Reason::NoService);
    window.press("ctrl-p");
    assert!(window.says("No printer is available."));
    window.press("escape");
    assert_eq!(printed(&printers), [] as [&str; 0]);
}

/// P14/AC-4.
#[gpui::test]
fn a_failure_says_why(cx: &mut TestAppContext) {
    let (mut window, printers) = print(cx);
    printers.lock().unwrap().ending = Some(Reason::Gone);
    window.press("enter");
    assert!(!window.sees("print-preview"));
    assert!(
        window
            .says("Study printer couldn’t print the picture. The printer is no longer available.")
    );
    // The user has said no to the printer, and may try with another one.
    window.press("ctrl-p");
    printers.lock().unwrap().ending = Some(Reason::Cancelled);
    window.press("enter");
    assert!(window.sees("print-preview") && can_press(window.cx, "Print"));
    window.press("escape");

    // One that does not answer cannot print.
    printers.lock().unwrap().is_deaf = true;
    window.press("ctrl-p");
    assert!(window.says("The printer is no longer available."));
    assert!(!can_press(window.cx, "Print"));
    window.press("escape");
    let mut state = printers.lock().unwrap();
    state.is_deaf = false;
    state.trouble = Some(Trouble::NoPaper);
    drop(state);
    window.press("ctrl-p");
    assert!(window.says("The printer has no paper.") && can_press(window.cx, "Print"));
}

#[gpui::test]
fn only_a_right_number_of_copies_is_printed(cx: &mut TestAppContext) {
    let (mut window, printers) = print(cx);
    for wrong in ["0", "100", ""] {
        window.click("print-copies");
        window.press("ctrl-a delete");
        window.cx.simulate_input(wrong);
        window.press("enter");
        assert!(window.says("Write a number from 1 to 99."), "{wrong}");
        assert!(!can_press(window.cx, "Print"));
    }
    window.cx.simulate_input("99");
    window.press("enter");
    assert_eq!(printed(&printers).len(), 1);
}

/// A printer may take long, or never answer. Nothing waits for it.
#[gpui::test]
fn a_slow_printer_can_be_left(cx: &mut TestAppContext) {
    let (mut window, printers) = print(cx);
    printers.lock().unwrap().hold = true;
    window.press("enter");
    printers.lock().unwrap().tell(40);
    window.cx.run_until_parked();
    let tree = accessibility_tree(window.cx).to_string();
    assert!(tree.contains(r#""numeric_value":40"#), "{tree}");
    assert!(!can_press(window.cx, "Print"));
    // Another Enter does not print again.
    window.press("enter");
    assert_eq!(printed(&printers).len(), 1);
    window.press("escape");
    assert!(!window.sees("print-preview") && printers.lock().unwrap().is_cancelled());
    // What it says afterwards is not for anybody.
    printers.lock().unwrap().end(Err(Reason::Cancelled));
    assert!(!window.says("Sent to Study printer"));
}

/// The user knows why nothing moves: another job goes first, or the printer has a question.
#[gpui::test]
fn it_says_what_it_is_waiting_for(cx: &mut TestAppContext) {
    const SENDS: &str = "Sending to the printer…";
    const WAITS: &str = "Waiting for the picture before this one to be sent to the printer…";
    const ASKS: &str = "The printer is asking you something in its own window…";
    let (mut window, printers) = print(cx);
    printers.lock().unwrap().hold = true;
    window.press("enter");
    for (news, expected) in [
        (None, SENDS),
        (Some(News::Queued(true)), WAITS),
        (Some(News::Queued(false)), SENDS),
        (Some(News::Asking(Some(7))), ASKS),
        (Some(News::Asking(None)), SENDS),
    ] {
        if let Some(news) = news {
            printers.lock().unwrap().say(news);
        }
        window.cx.run_until_parked();
        let tree = accessibility_tree(window.cx).to_string();
        for text in [SENDS, WAITS, ASKS] {
            assert_eq!(tree.contains(text), text == expected, "{news:?} {text}");
        }
    }
    // Whoever has lost sight of the question can go back to it.
    assert!(!window.sees("print-show"));
    printers.lock().unwrap().say(News::Asking(Some(7)));
    window.click("print-show");
    assert_eq!(printers.lock().unwrap().brought, [7]);
    assert!(can_press(window.cx, "Show") && can_press(window.cx, "Cancel"));
    window.press("escape");
    assert!(!window.sees("print-preview") && printers.lock().unwrap().is_cancelled());
}

/// A printer that cannot ask until the user helps says what to do, and only what is not done yet.
#[gpui::test]
fn it_says_how_to_let_the_printer_ask(cx: &mut TestAppContext) {
    const COME_BACK: &str = "The printer needs to ask you something. Come back to this window.";
    const SHOW: &str = "The printer needs to ask you something. Press Show to see it.";
    const ASKS: &str = "The printer is asking you something in its own window…";
    const SENDS: &str = "Sending to the printer…";
    let (mut window, printers) = print(cx);
    window.cx.update(|window, _| window.activate_window());
    printers.lock().unwrap().hold = true;
    window.press("enter");
    let check = |window: &mut Editor, expected: &str| {
        window.cx.run_until_parked();
        let tree = accessibility_tree(window.cx).to_string();
        for text in [COME_BACK, SHOW, ASKS, SENDS] {
            assert_eq!(tree.contains(text), text == expected, "{expected}: {text}");
        }
    };
    let say = |news| printers.lock().unwrap().say(news);
    window.cx.deactivate_window();
    say(News::NeedsUser(Some(7)));
    check(&mut window, COME_BACK);
    window.cx.update(|window, _| window.activate_window());
    check(&mut window, SHOW);
    window.click("print-show");
    assert_eq!(printers.lock().unwrap().brought, [7]);
    say(News::Asking(Some(7)));
    check(&mut window, ASKS);
    say(News::Asking(None));
    check(&mut window, SENDS);
    // Or it had nothing to ask.
    say(News::NeedsUser(Some(7)));
    say(News::NeedsUser(None));
    check(&mut window, SENDS);
}

/// The program of the maker of a printer may fail. Leview and the edits go on.
#[gpui::test]
fn a_driver_that_fails_takes_nothing_with_it(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    let printers = printers(&mut editor);
    editor.drag("crop-bottom-right", [-100.0, -50.0]);
    for (reason, text) in [
        (
            Reason::Crashed,
            "Study printer couldn’t print the picture. The printer’s driver, made by its manufacturer, stopped working.",
        ),
        (
            Reason::Silent,
            "Study printer couldn’t print the picture. The printer’s driver, made by its manufacturer, isn’t answering.",
        ),
    ] {
        printers.lock().unwrap().ending = Some(reason);
        editor.press("ctrl-p");
        editor.press("enter");
        assert!(editor.says(text));
        assert!(editor.is_editing() && editor.has_edits());
    }
}

#[gpui::test]
fn the_window_waits_for_the_printer_the_first_time(cx: &mut TestAppContext) {
    let (mut window, printers) = print(cx);
    printers.lock().unwrap().hold = true;
    window.press("enter");
    assert!(!window.cx.simulate_close());
    assert!(window.sees("print-leaving") && !printers.lock().unwrap().is_cancelled());
    printers.lock().unwrap().end(Ok(()));
    assert!(!window.is_open());
}

#[gpui::test]
fn the_window_closes_the_second_time(cx: &mut TestAppContext) {
    let (mut window, printers) = print(cx);
    printers.lock().unwrap().hold = true;
    window.press("enter");
    assert!(!window.cx.simulate_close());
    assert!(window.cx.simulate_close());
    assert!(printers.lock().unwrap().is_cancelled());
}

#[gpui::test]
fn it_fits_in_the_smallest_window(cx: &mut TestAppContext) {
    let (mut window, _) = print(cx);
    window.resize([MIN_SIZE.width, MIN_SIZE.height]);
    let (dialog, sheet) = (window.area("dialog"), window.area("print-preview"));
    assert!(dialog.contains(&sheet.origin) && dialog.contains(&sheet.bottom_right()));
    let button = window.area("dialog-accept");
    assert!(dialog.contains(&button.origin) && dialog.contains(&button.bottom_right()));
    assert!(sheet.bottom() < button.top());
}
