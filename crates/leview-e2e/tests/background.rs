//! Leview without windows (decision 0016). None of these is the Leview of the user, so Windows is told nothing.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use common::expected;
use leview_e2e::{IN_BACKGROUND, Leview, SILENT};
use leview_win::process::{children, is_running, memory};
use leview_win::sandbox::is_confined;
use leview_win::startup::BACKGROUND_ARGUMENT;
use leview_win::window::{ask_to_end_session, front_program};
use uiautomation::UIElement;
use uiautomation::patterns::{UIInvokePattern, UITogglePattern, UIWindowPattern};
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

/// The processes that work for it now.
fn workers(leview: &Leview) -> Vec<u32> {
    let workers = children(leview.process()).unwrap();
    workers.into_iter().filter(|it| is_running(*it)).collect()
}

/// Waits until this many work for it.
#[track_caller]
fn wait_for_workers(leview: &Leview, count: usize) -> Vec<u32> {
    let found = leview.wait_for(&format!("{count} workers"), || {
        let workers = workers(leview);
        (workers.len() == count).then_some(workers)
    });
    found.unwrap()
}

/// The only one that waits for the next image, without windows.
#[track_caller]
fn spare(leview: &Leview) -> u32 {
    wait_for_workers(leview, 1)[0]
}

/// Opens an image as a double click does, and gives its window once it is on screen and another worker waits.
#[track_caller]
fn open_sample(leview: &Leview) -> UIElement {
    let shown = leview.times_of("image_visible").unwrap().len();
    leview.start_later(&[sample("image/sample.png")]).unwrap();
    let window = leview.titled("sample.png - Leview").unwrap();
    leview.wait_for_event("image_visible", shown + 1).unwrap();
    wait_for_workers(leview, 2);
    window
}

fn end(process: u32) {
    // Windows lists it before it has finished to start it, and one that ends then is started again at once.
    sleep(Duration::from_millis(300));
    let ended = Command::new("taskkill")
        .args(["/F", "/PID", &process.to_string()])
        .output()
        .unwrap();
    assert!(ended.status.success());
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

/// P1/AC-4. A damaged file has the values of the first time, and there the background is on.
#[test]
fn without_the_setting_windows_starts_nothing() {
    let mut leview = Leview::start_hidden(SILENT).unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    let events = leview.events().unwrap();
    assert_eq!(events, ["process_start", "identified", "background_off"]);
    assert_eq!(leview.window_count().unwrap(), 0);

    for settings in ["{}", "{\"background\": false, \"volu", "[]"] {
        let leview = Leview::start_hidden(settings).unwrap();
        leview.wait_for_event("background_started", 1).unwrap();
        assert_stays_without_windows(&leview);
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

/// P2/AC-1.
#[test]
fn one_worker_waits_for_the_next_image_only_in_the_background() {
    let leview = Leview::start(&NO_ARGS).unwrap();
    sleep(REST);
    assert!(workers(&leview).is_empty());
    let (_settings, switch) = open_settings(&leview);
    switch.toggle().unwrap();
    let waiting = spare(&leview);
    assert!(is_confined(waiting).unwrap());
    sleep(REST);
    assert_eq!(workers(&leview), [waiting]);
    switch.toggle().unwrap();
    wait_for_workers(&leview, 0);
    sleep(REST);
    assert!(workers(&leview).is_empty());

    // The one that waited opens the image, and another one waits after it.
    let mut leview = Leview::start_hidden(IN_BACKGROUND).unwrap();
    let waiting = spare(&leview);
    let window = open_sample(&leview);
    let both = workers(&leview);
    assert!(both.contains(&waiting));
    assert!(both.iter().all(|worker| is_confined(*worker).unwrap()));
    close(&window);
    let next = spare(&leview);
    assert_ne!(next, waiting);

    // The installer needs the program, and both run it.
    leview.leave_background().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    leview
        .wait_for("the end of the worker", || {
            (!is_running(next)).then_some(())
        })
        .unwrap();
}

/// P2/AC-3: with its end noticed, and without time for that.
#[test]
fn an_image_opens_although_the_worker_that_waited_has_ended() {
    let leview = Leview::start_hidden(IN_BACKGROUND).unwrap();
    end(spare(&leview));
    close(&open_sample(&leview));
    end(spare(&leview));
    wait_for_workers(&leview, 0);
    // Another one takes its place, without an image.
    spare(&leview);
    close(&open_sample(&leview));
    spare(&leview);
}

/// P2/AC-3: again and again, each time right before the image.
#[test]
fn images_open_although_every_worker_that_waits_crashes() {
    let leview = Leview::start_hidden(IN_BACKGROUND).unwrap();
    for _ in 0..5 {
        end(spare(&leview));
        close(&open_sample(&leview));
    }
    spare(&leview);
    assert_eq!(leview.window_count().unwrap(), 0);
}

/// P2/AC-1: turned off while the process of the worker is about to start, starting or just started.
#[test]
fn no_worker_is_left_when_it_is_turned_off_at_once() {
    let leview = Leview::start(&NO_ARGS).unwrap();
    let (_settings, switch) = open_settings(&leview);
    let turn = |on: ToggleState| {
        switch.toggle().unwrap();
        // It is drawn before it is pressed again, or both presses would ask for the same.
        let turned = leview.wait_for(&format!("the switch {on:?}"), || {
            (switch.get_toggle_state().ok()? == on).then_some(())
        });
        turned.unwrap();
    };
    for wait in [0, 800, 900, 950, 1000, 1050, 1100, 1200] {
        turn(ToggleState::On);
        sleep(Duration::from_millis(wait));
        turn(ToggleState::Off);
        sleep(REST);
        assert!(workers(&leview).is_empty(), "after {wait} ms");
    }
}

/// P2/AC-4.
#[test]
fn twenty_images_leave_nothing_behind() {
    let leview = Leview::start_hidden(IN_BACKGROUND).unwrap();
    spare(&leview);
    let mut private = Vec::new();
    for _ in 0..20 {
        close(&open_sample(&leview));
        spare(&leview);
        private.push(memory(leview.process()).unwrap().private >> 10);
    }
    sleep(REST);
    assert_eq!(workers(&leview).len(), 1);
    assert_eq!(leview.window_count().unwrap(), 0);
    println!("KB of the interface after each image: {private:?}");
    let middle = |part: &[usize]| {
        let mut part = part.to_vec();
        part.sort_unstable();
        part[part.len() / 2]
    };
    // The first ones fill what is kept for the next windows.
    let (before, after) = (middle(&private[5..10]), middle(&private[15..]));
    assert!(after < before + 4096, "{private:?}");
}

/// What plays ends with its window, however it was: nothing goes on where nobody sees it.
#[test]
fn a_video_and_a_song_end_with_their_windows() {
    let leview = Leview::start_hidden(IN_BACKGROUND).unwrap();
    let waiting = spare(&leview);
    for (file, is_paused) in [
        ("tracks/film.mp4", false),
        ("tracks/film.mp4", true),
        ("bench/song/Marea baja.mp3", false),
        ("bench/song/Marea baja.mp3", true),
    ] {
        let path = sample(file);
        leview.start_later(&[&path]).unwrap();
        let name = path.file_name().unwrap().to_str().unwrap();
        let window = leview.titled(&format!("{name} - Leview")).unwrap();
        let play = leview.find_in(&window, "play").unwrap();
        sleep(REST);
        if is_paused {
            let play = play.get_pattern::<UIInvokePattern>().unwrap();
            play.invoke().unwrap();
            sleep(REST);
        }
        close(&window);
        assert_stays_without_windows(&leview);
        assert_eq!(
            wait_for_workers(&leview, 1),
            [waiting],
            "{name}, {is_paused}"
        );
    }
}
