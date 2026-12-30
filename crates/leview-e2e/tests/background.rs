//! Leview without windows (decision 0016). None of these is the Leview of the user, so Windows is told nothing.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;

use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use common::expected;
use leview_e2e::{IN_BACKGROUND, Leview, SILENT};
use leview_win::process::{children, is_running};
use leview_win::startup::BACKGROUND_ARGUMENT;
use leview_win::window::{ask_to_end_session, front_program};
use uiautomation::UIElement;
use uiautomation::patterns::{UITogglePattern, UIWindowPattern};
use uiautomation::types::ToggleState;

const NO_ARGS: [&str; 0] = [];
/// More than what a Leview without anything to do takes to end.
const REST: Duration = Duration::from_secs(2);

fn sample(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .join(name)
        .canonicalize()
        .unwrap();
    PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\"))
}

/// Opens the settings from the start screen, and gives them with their switch.
fn open_settings(leview: &Leview) -> (UIElement, UITogglePattern) {
    leview.invoke("settings").unwrap();
    let title = expected("Configuración - Leview", "Settings - Leview");
    let settings = leview.titled(title).unwrap();
    // It may be out of view, where a press does nothing. The keyboard brings it into view.
    settings.set_focus().unwrap();
    let is_there = (0..40).any(|_| {
        leview.press("{Tab}").unwrap();
        let focused = leview.focused().unwrap();
        focused.get_automation_id().unwrap() == "background-keep"
    });
    assert!(is_there);
    let switch = leview.find_in(&settings, "background-keep").unwrap();
    let switch = switch.get_pattern::<UITogglePattern>().unwrap();
    (settings, switch)
}

fn close(window: &UIElement) {
    let window = window.get_pattern::<UIWindowPattern>().unwrap();
    window.close().unwrap();
}

#[track_caller]
fn wait_for_setting(leview: &Leview, on: bool) {
    let kept = leview.wait_for(&format!("background {on} in the file"), || {
        (leview.settings().ok()?["background"] == on).then_some(())
    });
    kept.unwrap();
}

/// Waits until there are no windows, and then some more: the process goes on.
#[track_caller]
fn assert_stays_without_windows(leview: &Leview) {
    let closed = leview.wait_for("the end of the windows", || {
        (leview.window_count().ok()? == 0).then_some(())
    });
    closed.unwrap();
    sleep(REST);
    assert!(leview.is_running());
    assert_eq!(leview.window_count().unwrap(), 0);
}

#[track_caller]
fn wait_for_front(leview: &Leview) {
    let is_front = leview.wait_for("Leview in front", || {
        (front_program()?.1 == leview.process()).then_some(())
    });
    is_front.unwrap();
}

/// P1/AC-1, AC-3 and AC-6.
#[test]
fn it_goes_on_without_windows_only_while_the_user_wants_it() {
    let mut leview = Leview::start(&NO_ARGS).unwrap();
    let (settings, switch) = open_settings(&leview);
    assert_eq!(switch.get_toggle_state().unwrap(), ToggleState::Off);
    switch.toggle().unwrap();
    wait_for_setting(&leview, true);
    let start = leview.titled("Leview").unwrap();
    close(&start);
    close(&settings);
    assert_stays_without_windows(&leview);

    // A file, and then nothing, as the shortcut of the Start menu does.
    let image = sample("image/sample.png");
    leview.start_later(&[&image]).unwrap();
    let window = leview.titled("sample.png - Leview").unwrap();
    leview.find_in(&window, "image").unwrap();
    wait_for_front(&leview);
    close(&window);
    assert_stays_without_windows(&leview);
    leview.start_later(&NO_ARGS).unwrap();
    leview.titled("Leview").unwrap();
    wait_for_front(&leview);

    let (settings, switch) = open_settings(&leview);
    assert_eq!(switch.get_toggle_state().unwrap(), ToggleState::On);
    switch.toggle().unwrap();
    wait_for_setting(&leview, false);
    close(&settings);
    leview
        .wait_for("one window", || {
            (leview.window_count().ok()? == 1).then_some(())
        })
        .unwrap();
    leview.close().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
}

/// P1/AC-2: those that open the file too, such as the one of the images.
#[test]
fn without_the_setting_every_process_ends_with_the_last_window() {
    let mut leview = Leview::start(&[sample("image/sample.png")]).unwrap();
    leview.find("image").unwrap();
    let workers = children(leview.process()).unwrap();
    assert!(!workers.is_empty());
    leview.close().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    let ended = leview.wait_for("the end of the workers", || {
        (!workers.iter().any(|worker| is_running(*worker))).then_some(())
    });
    ended.unwrap();
}

/// P1/AC-1: it is still on the next time.
#[test]
fn the_choice_is_kept_after_a_restart() {
    let leview = Leview::start_with_settings(&NO_ARGS, IN_BACKGROUND).unwrap();
    let (_, switch) = open_settings(&leview);
    assert_eq!(switch.get_toggle_state().unwrap(), ToggleState::On);
}

/// P1/AC-3 and AC-4.
#[test]
fn windows_starts_it_without_showing_anything() {
    let leview = Leview::start_hidden(IN_BACKGROUND).unwrap();
    leview.wait_for_event("background_started", 1).unwrap();
    assert_stays_without_windows(&leview);
    // Another one like it changes nothing.
    leview.start_later(&[BACKGROUND_ARGUMENT]).unwrap();
    leview.wait_for_event("already_running", 1).unwrap();
    assert_stays_without_windows(&leview);

    let image = sample("image/sample.png");
    leview.start_later(&[&image]).unwrap();
    let window = leview.titled("sample.png - Leview").unwrap();
    leview.find_in(&window, "image").unwrap();
    wait_for_front(&leview);
    leview.start_later(&[BACKGROUND_ARGUMENT]).unwrap();
    leview.wait_for_event("already_running", 2).unwrap();
    assert_eq!(leview.titles().unwrap(), ["sample.png - Leview"]);
}

/// P1/AC-4: also if nobody can know what the user wants.
#[test]
fn without_the_setting_windows_starts_nothing() {
    for settings in [SILENT, "{\"background\": true, \"volu", "[]"] {
        let mut leview = Leview::start_hidden(settings).unwrap();
        assert!(leview.wait_for_exit().unwrap().success());
        let events = leview.events().unwrap();
        assert_eq!(events, ["process_start", "identified", "background_off"]);
        assert_eq!(leview.window_count().unwrap(), 0);
    }
}

/// What the installer asks for (P1/AC-7), and what Windows says when the user signs out.
#[test]
fn without_windows_it_ends_when_it_is_asked_to() {
    let mut leview = Leview::start_hidden(IN_BACKGROUND).unwrap();
    leview.wait_for_event("background_started", 1).unwrap();
    leview.leave_background().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());

    let mut leview = Leview::start_hidden(IN_BACKGROUND).unwrap();
    leview.wait_for_event("background_started", 1).unwrap();
    assert!(ask_to_end_session(leview.process(), true, REST));
    assert!(leview.wait_for_exit().unwrap().success());

    // A window is not closed for that, but it is the last one.
    let mut leview = Leview::start_with_settings(&NO_ARGS, IN_BACKGROUND).unwrap();
    leview.leave_background().unwrap();
    leview.wait_for_event("background_left", 1).unwrap();
    sleep(REST);
    assert_eq!(leview.window_count().unwrap(), 1);
    leview.close().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
}
