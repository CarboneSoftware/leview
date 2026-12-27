//! The offer to make Leview the default application.

use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};
use leview_core::settings::Settings;
use leview_win::default_app::Page;

use super::*;
use crate::default_app::testing::FakeWindows;
use crate::i18n::Language;
use crate::opening::testing::use_fake_files;
use crate::preferences;
use crate::ui::testing::{
    announced, assert_announced, assert_read_with_the_keyboard, focused, press,
};

/// A program that has just started, without the windows of an earlier one.
fn prepare(page: Page, cx: &mut TestAppContext) -> FakeWindows {
    for window in cx.windows() {
        cx.update(|cx| window.update(cx, |_, window, _| window.remove_window()))
            .unwrap();
    }
    cx.run_until_parked();
    cx.update(|cx| {
        app::init(Language::English, cx);
        use_fake_files(cx);
        FakeWindows::install(page, cx)
    })
}

/// Opens one more window, as Leview does without files.
fn start_screen(cx: &mut TestAppContext) -> VisualTestContext {
    let before = cx.windows();
    cx.update(|cx| MediaWindow::open(None, false, cx));
    cx.run_until_parked();
    let window = cx.windows().into_iter().find(|it| !before.contains(it));
    let mut cx = VisualTestContext::from_window(window.unwrap(), cx);
    cx.simulate_accessibility_activation();
    cx.simulate_resize(size(px(960.0), px(640.0)));
    cx.run_until_parked();
    cx
}

fn dialog(cx: &mut VisualTestContext) -> Option<String> {
    let mut all = announced(cx).into_iter();
    all.find_map(|(role, name)| (role == "Dialog").then_some(name))
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let centre = cx.debug_bounds(id).unwrap().center();
    cx.simulate_click(centre, Modifiers::default());
    cx.run_until_parked();
}

fn come_back(cx: &mut VisualTestContext) {
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
}

fn is_done(cx: &mut TestAppContext) -> bool {
    cx.update(|cx| Preferences::of(cx).default_app_offer_done)
}

/// FR-41/AC-5.
#[gpui::test]
fn it_is_made_once(cx: &mut TestAppContext) {
    prepare(Page::Own, cx);
    let mut first = start_screen(cx);
    assert_eq!(
        dialog(&mut first).as_deref(),
        Some("Open your files with Leview?")
    );
    assert!(
        is_done(cx),
        "also if the window is closed without an answer"
    );
    assert_announced(
        &mut first,
        "ListItem",
        "1. Windows Settings will open on Leview’s page.",
    );
    let mut reached = Vec::new();
    for _ in 0..3 {
        press(&mut first, "tab");
        reached.push(focused(&mut first));
    }
    assert_eq!(reached, ["Not now", "Open Windows Settings", "Not now"]);
    press(&mut first, "escape");
    first.run_until_parked();
    assert_eq!(dialog(&mut first), None);
    press(&mut first, "tab");
    assert_eq!(focused(&mut first), "Settings");
    assert_eq!(dialog(&mut start_screen(cx)), None);
}

#[gpui::test]
fn the_user_comes_back_and_sees_how_it_was_left(cx: &mut TestAppContext) {
    let windows = prepare(Page::General, cx);
    let mut cx = start_screen(cx);
    let cx = &mut cx;
    let step = "2. Search for Leview and select it.";
    assert_announced(cx, "ListItem", step);
    come_back(cx);
    assert_announced(cx, "ListItem", step);

    press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(*windows.opened.lock().unwrap(), [Page::General]);
    // The steps can be read while Windows Settings is open.
    assert_announced(cx, "ListItem", step);
    come_back(cx);
    assert_eq!(dialog(cx).as_deref(), Some("Leview isn’t the default yet"));
    assert_announced(cx, "ListItem", "Images: Another application");

    click(cx, "dialog-other");
    assert_announced(cx, "ListItem", step);
    click(cx, "dialog-accept");
    windows.choose(|family, name| family == Family::Image || name == "MP3");
    come_back(cx);
    let some = "Leview opens some of your files";
    assert_eq!(dialog(cx).as_deref(), Some(some));
    assert_announced(cx, "ListItem", "Images: Open with Leview");
    assert_announced(cx, "ListItem", "Videos: Another application");
    assert_announced(cx, "ListItem", "Music: 1 of 14 open with Leview");

    // The user goes on in Windows Settings, which is still open.
    windows.choose(|_, _| true);
    come_back(cx);
    assert_eq!(dialog(cx).as_deref(), Some("Leview now opens your files"));
    assert!(cx.debug_bounds("dialog-other").is_none());
    press(cx, "enter");
    cx.run_until_parked();
    assert_eq!(dialog(cx), None);
}

#[gpui::test]
fn it_is_not_made_if_it_makes_no_sense(cx: &mut TestAppContext) {
    // Leview is not installed.
    let windows = prepare(Page::General, cx);
    windows.defaults.lock().unwrap().is_registered = false;
    assert_eq!(dialog(&mut start_screen(cx)), None);
    assert!(!is_done(cx), "it may be installed later");

    let windows = prepare(Page::Own, cx);
    windows.choose(|_, _| true);
    assert_eq!(dialog(&mut start_screen(cx)), None);
    assert!(is_done(cx));

    // Nobody interrupts who opens a file.
    prepare(Page::Own, cx);
    let file = PathBuf::from(r"C:\10x10.png").into();
    cx.update(|cx| MediaWindow::open(Some(file), false, cx));
    cx.run_until_parked();
    assert!(!is_done(cx));
}

#[gpui::test]
fn it_waits_for_the_settings(cx: &mut TestAppContext) {
    prepare(Page::Own, cx);
    let late = cx.update(preferences::testing::late);
    let mut window = start_screen(cx);
    assert_eq!(dialog(&mut window), None);
    let mut settings = Settings::default();
    settings.default_app_offer_done = true;
    late.send(settings).unwrap();
    cx.run_until_parked();
    assert_eq!(dialog(&mut window), None);

    prepare(Page::Own, cx);
    let late = cx.update(preferences::testing::late);
    let mut window = start_screen(cx);
    late.send(Settings::default()).unwrap();
    cx.run_until_parked();
    assert!(dialog(&mut window).is_some());
}

#[gpui::test]
fn a_file_from_outside_does_not_go_under_it(cx: &mut TestAppContext) {
    prepare(Page::Own, cx);
    let mut window = start_screen(cx);
    cx.update(|cx| {
        let file = PathBuf::from(r"C:\10x10.png");
        app::open(vec![file], Origin::Outside, cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);
    assert!(dialog(&mut window).is_some());
}

#[gpui::test]
fn it_is_read_with_the_keyboard_when_it_does_not_fit(cx: &mut TestAppContext) {
    prepare(Page::General, cx);
    let mut cx = start_screen(cx);
    let cx = &mut cx;
    cx.simulate_resize(size(px(420.0), px(260.0)));
    let title = "Open your files with Leview?";
    assert_read_with_the_keyboard(cx, title, &["Not now", "Open Windows Settings"]);
    press(cx, "escape");
    cx.run_until_parked();
    assert_eq!(dialog(cx), None);
}

#[gpui::test]
fn it_fits_in_the_smallest_window(cx: &mut TestAppContext) {
    for language in [Language::English, Language::Spanish] {
        prepare(Page::General, cx);
        cx.update(|cx| cx.set_global(crate::i18n::Texts::new(language)));
        let mut cx = start_screen(cx);
        cx.simulate_resize(size(px(420.0), px(480.0)));
        cx.run_until_parked();
        let dialog = cx.debug_bounds("dialog").unwrap();
        assert!(dialog.top() >= px(sizes::TITLE_BAR), "{dialog:?}");
        assert!(dialog.bottom() <= px(480.0), "{dialog:?}");
        for id in ["dialog-cancel", "dialog-accept"] {
            let button = cx.debug_bounds(id).unwrap();
            assert!(
                button.bottom() < dialog.bottom() && button.right() < dialog.right(),
                "{id}: {button:?} in {dialog:?}"
            );
        }
    }
}
