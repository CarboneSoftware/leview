//! The shortest walk through the real program: it opens, shows its start screen, and closes.

mod common;

use common::expected;
use leview_e2e::Leview;
use uiautomation::types::ControlType;

const NO_ARGS: [&str; 0] = [];

/// Fill of the main button, the same in light and dark.
const ACCENT: u32 = 0x017F89;
/// The same while the pointer happens to be over it.
const ACCENT_HOVER: u32 = 0x016D76;

#[test]
fn the_start_screen_opens_and_nothing_remains_after_closing_it() {
    let mut leview = Leview::start(&NO_ARGS).unwrap();
    assert_eq!(leview.window().unwrap().get_name().unwrap(), "Leview");

    let open = leview.find("open").unwrap();
    assert_eq!(open.get_control_type().unwrap(), ControlType::Button);
    assert_eq!(open.get_name().unwrap(), expected("Abrir…", "Open…"));

    // UI Automation knows the window before its first frame is on screen.
    leview
        .wait_for("the main button on screen", || {
            leview
                .screenshot()
                .ok()
                .filter(|picture| picture.count(ACCENT) + picture.count(ACCENT_HOVER) > 1_000)
        })
        .unwrap();

    leview.close().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    assert_eq!(
        leview.events().unwrap(),
        ["process_start", "identified", "window_visible"]
    );
}

#[test]
fn a_file_of_the_command_line_shows_the_file_error_screen() {
    let leview = Leview::start(&[r"C:\Leview tests\Holiday.jpg"]).unwrap();
    let error = leview.find("file-error").unwrap();
    assert_eq!(
        error.get_name().unwrap(),
        expected(
            "Este archivo ya no está aquí",
            "This file is no longer here"
        )
    );
    assert_eq!(
        leview.window().unwrap().get_name().unwrap(),
        "Holiday.jpg - Leview"
    );
}

#[test]
fn the_window_buttons_answer_to_the_pointer_and_without_it() {
    let mut leview = Leview::start(&NO_ARGS).unwrap();
    // Windows itself acts on the pointer, if it knows where each button is.
    leview.click("window-maximise").unwrap();
    leview
        .wait_for("the maximised window", || {
            leview.is_maximised().unwrap().then_some(())
        })
        .unwrap();

    leview.invoke("window-maximise").unwrap();
    leview
        .wait_for("the window in its size", || {
            (!leview.is_maximised().unwrap()).then_some(())
        })
        .unwrap();

    leview.click("window-close").unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
}
