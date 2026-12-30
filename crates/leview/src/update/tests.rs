//! What the user sees of the updates, in a start screen and in the settings.

use std::cell::RefCell;
use std::{env, fs};

use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};
use leview_core::reopen::Kind;

use super::testing::{FakeUpdates, use_fake_updates};
use super::*;
use crate::background;
use crate::i18n::Language;
use crate::preferences;
use crate::ui::testing::{announced, assert_announced, can_press, focused, press};
use crate::windows::settings;

const DAY: u64 = 24 * 60 * 60 * 1000;
const NOTICE: &str = "update-notice";

struct Test {
    updates: Rc<RefCell<FakeUpdates>>,
    window: VisualTestContext,
}

/// A start screen, and somebody who gives updates.
fn start_in(language: Language, cx: &mut TestAppContext) -> Test {
    let updates = cx.update(|cx| {
        app::init(language, cx);
        let updates = use_fake_updates(cx);
        MediaWindow::open(None, false, cx);
        updates
    });
    cx.run_until_parked();
    let window = cx.windows()[0];
    let mut window = VisualTestContext::from_window(window, cx);
    window.simulate_accessibility_activation();
    Test { updates, window }
}

fn start_test(cx: &mut TestAppContext) -> Test {
    start_in(Language::English, cx)
}

impl Test {
    fn update<T>(&mut self, act: impl FnOnce(&mut App) -> T) -> T {
        let done = self.window.update(|_, cx| act(cx));
        self.window.run_until_parked();
        done
    }

    /// The day passes, and there is an answer if somebody asks.
    fn check(&mut self, answer: Result<&str, Trouble>) {
        self.update(check_if_due);
        self.updates.borrow_mut().answer(answer);
        self.window.run_until_parked();
    }

    fn sees(&mut self, id: &'static str) -> bool {
        self.window.run_until_parked();
        self.window.debug_bounds(id).is_some()
    }

    fn click(&mut self, id: &'static str) {
        click(&mut self.window, id);
    }

    /// The settings, in a window of their own.
    fn settings(&mut self) -> VisualTestContext {
        self.update(settings::open);
        let mut windows = self.window.windows().into_iter();
        let window = windows.find(|window| window.downcast::<settings::SettingsWindow>().is_some());
        let mut window = VisualTestContext::from_window(window.unwrap(), &self.window);
        window.simulate_accessibility_activation();
        window
    }
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    cx.run_until_parked();
    let centre = cx.debug_bounds(id).unwrap().center();
    cx.simulate_click(centre, Modifiers::default());
    cx.run_until_parked();
}

#[test]
fn the_program_knows_its_version() {
    assert_eq!(current().to_string(), env!("LEVIEW_VERSION"));
}

/// Without anything else, as in the other tests, nobody is asked for updates.
#[gpui::test]
fn nobody_gives_updates_before_the_program_says_so(cx: &mut TestAppContext) {
    cx.update(|cx| {
        app::init(Language::English, cx);
        check_if_due(cx);
        assert_eq!(Updates::stage(cx), Stage::Idle);
    });
}

/// FR-43/AC-4.
#[gpui::test]
fn it_asks_once_a_day_and_never_if_it_is_turned_off(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    test.check(Ok("0.0.1"));
    test.update(check_if_due);
    test.updates.borrow_mut().now += DAY - 1;
    test.update(check_if_due);
    assert_eq!(test.updates.borrow().asked, 1);
    test.updates.borrow_mut().now += 1;
    test.check(Err(Trouble::Unreachable));
    // One without an answer counts too.
    test.update(check_if_due);
    assert_eq!(test.updates.borrow().asked, 2);

    let mut settings = test.settings();
    click(&mut settings, "update-daily");
    test.updates.borrow_mut().now += 9 * DAY;
    test.update(check_if_due);
    assert_eq!(test.updates.borrow().asked, 2);
    let off = "Leview won’t connect to the internet by itself";
    assert_announced(&mut settings, "Status", off);
    // It does as soon as it is turned on.
    click(&mut settings, "update-daily");
    assert_eq!(test.updates.borrow().asked, 3);
}

/// One with a data folder of its own waits for the user.
#[gpui::test]
fn it_can_wait_for_the_user(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    test.updates.borrow_mut().is_automatic = false;
    test.update(check_if_due);
    assert_eq!(test.updates.borrow().asked, 0);
    test.update(|cx| check(true, cx));
    assert_eq!(test.updates.borrow().asked, 1);
}

/// The user may have turned it off in a file that cannot be read now.
#[gpui::test]
fn it_does_not_ask_if_the_settings_cannot_be_read(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    test.update(preferences::testing::unread);
    test.update(check_if_due);
    assert_eq!(test.updates.borrow().asked, 0);
    // The user still can.
    test.update(|cx| check(true, cx));
    assert_eq!(test.updates.borrow().asked, 1);

    test.update(|cx| cx.set_global(Updates::default()));
    test.updates = test.update(use_fake_updates);
    let settings = test.update(preferences::testing::late);
    drop(settings);
    test.window.run_until_parked();
    test.update(check_if_due);
    assert_eq!(test.updates.borrow().asked, 0, "they were late too");
}

/// The file may say anything.
#[gpui::test]
fn a_last_check_that_is_not_a_time_is_not_said(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    for strange in [u64::MAX, u64::MAX / 2, 0] {
        test.update(|cx| {
            cx.set_global(crate::numbers::Numbers::named("en-US"));
            Preferences::change(cx, |settings| settings.last_update_check = Some(strange));
        });
        let mut settings = test.settings();
        assert!(can_press(&mut settings, "Check now"), "{strange}");
    }
}

/// FR-43/AC-1 and AC-3.
#[gpui::test]
fn a_new_version_is_said_until_it_is_dismissed(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    assert!(!test.sees(NOTICE));
    test.check(Ok("1.1.0"));
    assert_announced(&mut test.window, "Status", "Leview 1.1 is available");
    assert!(can_press(&mut test.window, "Update"));
    test.click("update-dismiss");
    assert!(!test.sees(NOTICE));

    let mut settings = test.settings();
    assert_announced(&mut settings, "Status", "Leview 1.1 is available");
    assert!(can_press(&mut settings, "Update"));

    test.updates.borrow_mut().now += DAY;
    test.check(Ok("1.1.0"));
    assert!(!test.sees(NOTICE), "it has been dismissed");
    test.updates.borrow_mut().now += DAY;
    test.check(Ok("1.1.1"));
    assert_announced(&mut test.window, "Status", "Leview 1.1.1 is available");
    // Who does not want it to look does not want to be told either.
    click(&mut settings, "update-daily");
    assert!(!test.sees(NOTICE));
}

/// FR-43/AC-5.
#[gpui::test]
fn only_a_check_of_the_user_says_that_it_failed(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    let mut settings = test.settings();
    test.check(Err(Trouble::Unreachable));
    let failed = "Couldn’t check. Look at your connection and try again.";
    let says = |settings: &mut VisualTestContext, text: &str| {
        announced(settings).iter().any(|(_, said)| said == text)
    };
    assert!(!says(&mut settings, failed));
    assert!(!test.sees(NOTICE));

    click(&mut settings, "update-check");
    assert_announced(&mut settings, "Status", "Checking…");
    assert!(!can_press(&mut settings, "Check now"));
    test.updates.borrow_mut().answer(Err(Trouble::Unreachable));
    assert_announced(&mut settings, "Alert", failed);
    assert!(can_press(&mut settings, "Check now"));

    click(&mut settings, "update-check");
    // The same version, and an older one.
    for same in [&*current().to_string(), "0.0.1"] {
        test.updates.borrow_mut().answer(Ok(same));
        assert_announced(&mut settings, "Status", "Leview is up to date");
        assert!(!test.sees(NOTICE));
        click(&mut settings, "update-check");
    }
}

/// A check that the user asks for while another one is on its way is that of the user.
#[gpui::test]
fn the_user_takes_over_a_check(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    let mut settings = test.settings();
    test.update(check_if_due);
    test.update(|cx| check(true, cx));
    assert_eq!(test.updates.borrow().asked, 1);
    test.updates.borrow_mut().answer(Err(Trouble::Unreachable));
    let failed = "Couldn’t check. Look at your connection and try again.";
    assert_announced(&mut settings, "Alert", failed);
}

/// FR-43/AC-2: a click is all that it takes.
#[gpui::test]
fn it_is_downloaded_and_installed_with_a_click(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    let mut settings = test.settings();
    test.check(Ok("1.1.0"));
    test.click("update-accept");
    test.updates.borrow().tell(62);
    assert_announced(
        &mut test.window,
        "ProgressIndicator",
        "Downloading Leview 1.1",
    );
    assert!(!test.sees("update-accept") && !test.sees("update-dismiss"));
    assert_announced(&mut settings, "Status", "Downloading Leview 1.1");
    assert!(!can_press(&mut settings, "Update"));
    test.updates.borrow_mut().end(None);
    test.window.run_until_parked();
    let updates = test.updates.borrow();
    assert_eq!(updates.fetched, [Version::parse("1.1.0").unwrap()]);
    let windows: Vec<_> = updates.installed[0].iter().map(|was| was.kind).collect();
    assert_eq!(windows.len(), 2);
    assert!(windows.contains(&Kind::Settings) && windows.contains(&Kind::Media));
}

/// In the background, a download outlives the window where it was accepted. There is nothing to open again after it.
#[gpui::test]
fn without_windows_it_is_installed_with_nothing_to_open_again(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    test.update(|cx| background::choose(true, cx));
    test.check(Ok("1.1.0"));
    test.click("update-accept");
    test.window.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
    test.updates.borrow_mut().start = Err(Trouble::NotInstalled);
    test.updates.borrow_mut().end(None);
    cx.run_until_parked();
    assert_eq!(test.updates.borrow().installed, [vec![]]);
    // It did not start, and Leview is as it was.
    cx.update(|cx| {
        assert_eq!(Updates::stage(cx), Stage::Idle);
        assert_eq!(Updates::trouble(cx), Some(Trouble::NotInstalled));
        assert!(background::is_on(cx) && !Updates::is_leaving(cx));
    });
}

/// The button works although it is asking again meanwhile.
#[gpui::test]
fn it_is_accepted_during_a_check(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    test.check(Ok("1.1.0"));
    test.update(|cx| check(true, cx));
    test.click("update-accept");
    assert_eq!(test.updates.borrow().fetched.len(), 1);
}

/// FR-43/AC-6 and P19/AC-2.
#[gpui::test]
fn a_download_that_fails_says_why_and_can_be_tried_again(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    test.check(Ok("1.1.0"));
    for (trouble, text) in [
        (
            Trouble::Unreachable,
            "The update couldn’t be downloaded. Leview keeps working as before.",
        ),
        (
            Trouble::Discarded,
            "The update was discarded because it couldn’t be verified. Leview keeps working as before.",
        ),
    ] {
        test.click("update-accept");
        assert!(!test.sees("file-notice"));
        test.updates.borrow_mut().end(Some(trouble));
        assert_announced(&mut test.window, "Status", text);
        // It can be accepted again in both places.
        assert!(test.sees(NOTICE));
    }
    test.click("update-again");
    assert_eq!(test.updates.borrow().fetched.len(), 3);
    test.updates.borrow_mut().start = Err(Trouble::NotInstalled);
    test.updates.borrow_mut().end(None);
    let text = "The update couldn’t be installed. Leview keeps working as before.";
    assert_announced(&mut test.window, "Status", text);
    assert!(!test.sees("dialog-body"), "the window goes on as it was");
    // It is not downloaded again.
    test.updates.borrow_mut().start = Ok(());
    test.click("update-again");
    assert_eq!(test.updates.borrow().fetched.len(), 3);
    assert_eq!(test.updates.borrow().installed.len(), 2);
}

/// The user is told where the update was accepted, and only there.
#[gpui::test]
fn the_settings_say_that_their_update_failed(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    let mut settings = test.settings();
    test.check(Ok("1.1.0"));
    click(&mut settings, "update-now");
    test.updates.borrow_mut().end(Some(Trouble::Discarded));
    let text =
        "The update was discarded because it couldn’t be verified. Leview keeps working as before.";
    assert_announced(&mut settings, "Alert", text);
    assert!(can_press(&mut settings, "Update"));
    assert!(!test.sees("file-notice"));
}

/// What the installer left undone is said after the start, and what is not new any more is forgotten.
#[gpui::test]
fn the_start_after_an_update_looks_at_how_it_went(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    test.check(Ok("1.1.0"));
    test.update(|cx| look_back(false, cx));
    assert!(!test.sees("file-notice"));
    test.update(|cx| look_back(true, cx));
    let text = "The update couldn’t be installed. Leview keeps working as before.";
    assert_announced(&mut test.window, "Status", text);

    test.click("file-notice-dismiss");
    test.update(|cx| {
        Preferences::change(cx, |settings| {
            settings.available_update = Some(current());
            settings.dismissed_update = Some(current());
        });
        look_back(true, cx);
        let settings = Preferences::of(cx);
        assert_eq!(settings.available_update, None);
        assert_eq!(settings.dismissed_update, None);
    });
    assert!(!test.sees("file-notice"));
}

#[gpui::test]
fn the_notice_fits_in_every_window(cx: &mut TestAppContext) {
    for language in [Language::English, Language::Spanish] {
        let mut test = start_in(language, cx);
        test.update(|cx| check(true, cx));
        test.updates.borrow_mut().answer(Ok("10.20.30"));
        for width in [420.0, 640.0, 899.0, 900.0, 1280.0] {
            test.window.simulate_resize(size(px(width), px(640.0)));
            for id in ["update-accept", "update-dismiss"] {
                assert!(test.sees(id), "{id} at {width}");
            }
            let mut end = px(0.0);
            for id in [NOTICE, "settings", "window-minimise", "window-close"] {
                let bounds = test.window.debug_bounds(id).unwrap();
                assert!(bounds.left() >= end, "{id} at {width}");
                end = bounds.right();
            }
            assert!(end <= px(width));
            let notice = test.window.debug_bounds(NOTICE).unwrap();
            assert!(notice.left() >= px(60.0), "the name is not seen at {width}");
            let dismiss = test.window.debug_bounds("update-dismiss").unwrap();
            assert!(dismiss.right() <= notice.right());
        }
        test.window.simulate_resize(size(px(420.0), px(640.0)));
        test.click("update-accept");
        test.updates.borrow().tell(100);
        test.window.run_until_parked();
        let notice = test.window.debug_bounds(NOTICE).unwrap();
        let next = test.window.debug_bounds("settings").unwrap();
        assert!(notice.left() >= px(60.0) && notice.right() <= next.left());
        test.update(|cx| {
            for window in cx.windows() {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            }
        });
    }
}

#[gpui::test]
fn everything_works_with_the_keyboard(cx: &mut TestAppContext) {
    let mut test = start_test(cx);
    test.check(Ok("1.1.0"));
    let mut seen = Vec::new();
    for _ in 0..8 {
        press(&mut test.window, "tab");
        seen.push(focused(&mut test.window));
        if seen.last().is_some_and(|name| name == "Update") {
            break;
        }
    }
    assert_eq!(seen.last().unwrap(), "Update", "{seen:?}");
    assert!(test.sees("focus-ring"));
    press(&mut test.window, "tab");
    assert_eq!(focused(&mut test.window), "Dismiss");
    press(&mut test.window, "shift-tab");
    press(&mut test.window, "enter");
    assert_eq!(test.updates.borrow().fetched.len(), 1);
}

#[test]
fn what_an_update_leaves_is_deleted() {
    let data = env::temp_dir().join(format!("leview-clean-{}", std::process::id()));
    let folder = data.join(FOLDER);
    fs::create_dir_all(&folder).unwrap();
    let (old, list) = (
        folder.join("Leview-0.0.1-setup.exe"),
        data.join(reopen::FILE),
    );
    fs::write(&old, "old").unwrap();
    fs::write(&list, "{}").unwrap();
    let now = SystemTime::now();
    assert!(clean_once(&data, now - Duration::from_secs(60)));
    assert!(old.exists(), "it is of a download of now");
    // Windows does not let it go while the installer runs.
    let running = leview_win::installer::lock(&old).unwrap();
    assert!(!clean_once(&data, now + Duration::from_secs(60)));
    drop(running);
    assert!(clean_once(&data, now + Duration::from_secs(60)));
    assert!(!old.exists());
    assert!(list.exists(), "the installer may be about to end");
    assert!(clean_once(&data, now + 2 * LIST_LIFE));
    assert!(!list.exists());
    fs::remove_dir_all(data).unwrap();
}
