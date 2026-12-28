//! Hiding a part of an image (FR-17) and printing it (FR-19), with the pointer and the keyboard of Windows, the real workers
//! and real files. What is printed goes to a file, and never to a printer.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;
#[path = "common/editing.rs"]
mod editing;

use std::fs;
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use common::expected;
use editing::{Folder, edited, maximise, name, set, wait_for_title};
use leview_e2e::{Leview, TRIAL_PRINTER, require_trial_printers};
use leview_win::process::is_running;
use uiautomation::patterns::UIValuePattern;

/// FR-17/AC-1, FR-17/AC-2 and BR-04.
#[test]
fn a_plate_is_hidden_in_all_of_the_file() {
    let folder = Folder::of(&[("plate.jpg", "a.jpg")]);
    let leview = folder.edit();
    maximise(&leview);
    leview.click("tool-pixelate").unwrap();
    // It is in the middle of the stage, and this is around the two lines of letters.
    leview.drag_in("image", [0.35, 0.5], [0.75, 0.8]).unwrap();
    leview.find("object-1").unwrap();
    set(&leview, "edit-strength", 1.0);
    leview.press("{ctrl}s").unwrap();
    leview.find("save-less-metadata").unwrap();
    leview.press("{enter}").unwrap();
    let copy = format!("{}.jpg", edited());
    wait_for_title(&leview, &format!("{copy} - Leview"));

    let copy = folder.folder.path().join(copy);
    let bytes = fs::read(&copy).unwrap();
    let pictures = bytes.windows(3).filter(|at| *at == b"\xFF\xD8\xFF");
    assert_eq!(pictures.count(), 1);
    let original = fs::read(&folder.path).unwrap();
    let pictures = original.windows(3).filter(|at| *at == b"\xFF\xD8\xFF");
    assert_eq!(pictures.count(), 3);
    assert!(folder.is_intact());
}

/// FR-17/AC-1 with the keyboard, and what a screen reader is told.
#[test]
fn an_area_is_hidden_without_the_pointer() {
    let folder = Folder::of(&[("plate.jpg", "a.jpg")]);
    let leview = folder.edit();
    leview.toggle("tool-pixelate").unwrap();
    leview.find("edit-canvas").unwrap().set_focus().unwrap();
    leview.press("{enter}").unwrap();
    let area = expected("Zona pixelada", "Pixelated area");
    assert_eq!(leview.focused().unwrap().get_name().unwrap(), area);
    leview.press("{ctrl}s").unwrap();
    leview.find("save-less-metadata").unwrap();
}

/// FR-19/AC-1 and FR-19/AC-2: with the keyboard, and with edits that are not saved.
#[test]
fn an_edited_image_is_printed() {
    require_trial_printers().unwrap();
    let folder = Folder::of(&[("plate.jpg", "a.jpg")]);
    let leview = folder.edit();
    leview.click("tool-pixelate").unwrap();
    leview.drag_in("image", [0.3, 0.3], [0.7, 0.7]).unwrap();
    leview.find("object-1").unwrap();
    leview.press("{ctrl}p").unwrap();
    leview.find("print-preview").unwrap();
    leview.click("print-actual").unwrap();
    let is_ready = leview.wait_for("the printer", || {
        let print = leview.find("dialog-accept").ok()?;
        print.is_enabled().ok()?.then_some(())
    });
    is_ready.unwrap();
    // Nothing goes to any other one.
    let printer = leview.find("print-printer").unwrap();
    let printer = printer.get_pattern::<UIValuePattern>().unwrap();
    assert_eq!(printer.get_value().unwrap(), TRIAL_PRINTER);
    leview.press("{enter}").unwrap();
    leview.printed().unwrap();
    let sent = expected(
        "Se envió a Microsoft Print to PDF",
        "Sent to Microsoft Print to PDF",
    );
    assert_eq!(name(&leview, "file-notice"), sent);
    assert!(folder.is_intact());
    assert_eq!(folder.names(), ["a.jpg"]);
}

/// FR-19/AC-3.
#[test]
fn without_a_printer_the_dialog_says_so() {
    let folder = Folder::chart();
    let leview = Leview::start_without_printers(&[&folder.path]).unwrap();
    leview.find("image").unwrap();
    leview.press("{ctrl}p").unwrap();
    let text = expected(
        "No hay ninguna impresora disponible.",
        "No printer is available.",
    );
    assert_eq!(name(&leview, "print-no-printer"), text);
    leview.press("{enter}").unwrap();
    leview.find("image").unwrap();
}

/// P14/AC-4: the program of the printer ends while it has a window open, which had disabled the one of Leview.
#[test]
fn a_printer_that_fails_while_it_asks_leaves_the_window_working() {
    let folder = Folder::chart();
    let leview = Leview::start_with_printer_that_asks(&[&folder.path]).unwrap();
    leview.find("image").unwrap();
    leview.press("{ctrl}p").unwrap();
    let is_ready = leview.wait_for("the printer", || {
        let print = leview.find("dialog-accept").ok()?;
        print.is_enabled().ok()?.then_some(())
    });
    is_ready.unwrap();
    leview.press("{enter}").unwrap();
    let printer = leview.asking_printer().unwrap().to_string();
    let ended = Command::new("taskkill")
        .args(["/F", "/PID", &printer])
        .output();
    assert!(ended.unwrap().status.success());
    leview.find("file-notice").unwrap();
    // Without its own window, Windows puts that of another program in front.
    leview.window().unwrap().set_focus().unwrap();
    leview.click("window-maximise").unwrap();
    let is_maximised = leview.wait_for("the maximised window", || {
        leview.is_maximised().ok()?.then_some(())
    });
    is_maximised.unwrap();
}

/// Presses Print with a printer that will ask for the name of a file.
fn print_and_be_asked(leview: &Leview) {
    leview.find("image").unwrap();
    leview.press("{ctrl}p").unwrap();
    let is_ready = leview.wait_for("the printer", || {
        let print = leview.find("dialog-accept").ok()?;
        print.is_enabled().ok()?.then_some(())
    });
    is_ready.unwrap();
    leview.press("{enter}").unwrap();
}

#[track_caller]
fn wait_until_working(leview: &Leview) {
    let is_so = leview.wait_for("a window that works", || {
        leview.window().ok()?.is_enabled().ok()?.then_some(())
    });
    is_so.unwrap();
}

/// While the printer asks, its window does not stop that of Leview: its Cancel is a click away, and closes both.
#[test]
fn a_printer_that_asks_can_be_cancelled_with_the_pointer() {
    let folder = Folder::chart();
    let leview = Leview::start_with_printer_that_asks(&[&folder.path]).unwrap();
    print_and_be_asked(&leview);
    let printer = leview.asking_printer().unwrap();
    assert!(leview.window().unwrap().is_enabled().unwrap());
    leview.find("print-show").unwrap();
    leview.window().unwrap().set_focus().unwrap();
    leview.click("dialog-cancel").unwrap();
    let has_ended = leview.wait_for("the end of the printer", || {
        (!is_running(printer)).then_some(())
    });
    has_ended.unwrap();
    wait_until_working(&leview);
    leview.click("window-maximise").unwrap();
}

/// The user goes to another program just after pressing Print. The printer waits, and that program goes on working.
#[test]
fn a_printer_never_takes_the_window_of_another_program() {
    let folder = Folder::chart();
    let other = Leview::start::<&str>(&[]).unwrap();
    let leview = Leview::start_with_printer_that_asks(&[&folder.path]).unwrap();
    print_and_be_asked(&leview);
    other.window().unwrap().set_focus().unwrap();
    // Longer than the printer needs to ask.
    for _ in 0..30 {
        assert!(other.window().unwrap().is_enabled().unwrap());
        sleep(Duration::from_millis(100));
    }
    leview.window().unwrap().set_focus().unwrap();
    leview.asking_printer().unwrap();
    assert!(other.window().unwrap().is_enabled().unwrap());
    leview.invoke("dialog-cancel").unwrap();
    wait_until_working(&leview);
    assert!(other.window().unwrap().is_enabled().unwrap());
}
