//! The settings with other windows around.

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, WindowHandle, point, size};

use leview_core::formats::Family;
use leview_core::history::Video;
use leview_win::default_app::Page;

use super::*;
use crate::app;
use crate::background::testing::use_fake_startup;
use crate::default_app::testing::FakeWindows;
use crate::history::testing::use_fake_memory;
use crate::i18n::Language;
use crate::licences::Licences;
use crate::ui::testing::{announced, assert_announced, can_press, focused, press};
use crate::ui::tokens::Mode;

fn windows(cx: &TestAppContext) -> Vec<WindowHandle<SettingsWindow>> {
    let all = cx.windows().into_iter();
    all.filter_map(|window| window.downcast()).collect()
}

fn show(cx: &mut TestAppContext) -> VisualTestContext {
    cx.update(|cx| {
        app::init(Language::English, cx);
        open(cx);
        // Twice before there is a window.
        open(cx);
    });
    cx.run_until_parked();
    let windows = windows(cx);
    assert_eq!(windows.len(), 1);
    let mut cx = VisualTestContext::from_window(windows[0].into(), cx);
    cx.simulate_accessibility_activation();
    cx
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    cx.run_until_parked();
    let centre = cx.debug_bounds(id).unwrap().center();
    cx.simulate_click(centre, Modifiers::default());
    cx.run_until_parked();
}

fn settings(cx: &mut VisualTestContext) -> leview_core::settings::Settings {
    cx.update(|_, cx| Preferences::of(cx))
}

#[gpui::test]
fn there_is_only_one_window(cx: &mut TestAppContext) {
    let mut settings = show(cx);
    settings.update(|_, cx| open(cx));
    settings.run_until_parked();
    assert_eq!(windows(&settings).len(), 1);
}

#[gpui::test]
fn each_choice_is_used_at_once(cx: &mut TestAppContext) {
    let mut cx = show(cx);
    let cx = &mut cx;
    click(cx, "theme-dark");
    assert_eq!(settings(cx).theme, ThemeChoice::Dark);
    assert_eq!(cx.update(|_, cx| Theme::of(cx)).mode, Mode::Dark);

    click(cx, "accent-red");
    let red = preset(Preset::Red);
    assert_eq!(
        cx.update(|_, cx| Theme::of(cx)),
        Theme::new(Mode::Dark, red)
    );

    click(cx, "language-spanish");
    assert_eq!(settings(cx).language, LanguageChoice::Spanish);
    assert_announced(cx, "RadioGroup", "Idioma");
    assert_eq!(cx.window_title().as_deref(), Some("Configuración - Leview"));
    click(cx, "language-english");
    assert_eq!(cx.window_title().as_deref(), Some("Settings - Leview"));
}

#[gpui::test]
fn a_colour_of_the_user_begins_with_the_one_there_was(cx: &mut TestAppContext) {
    let mut cx = show(cx);
    let cx = &mut cx;
    click(cx, "accent-red");
    assert!(cx.debug_bounds("colour-picker").is_none());
    click(cx, "accent-custom");
    let red = preset(Preset::Red);
    assert_eq!(settings(cx).accent, AccentChoice::Custom { hex: red });

    let shade = cx.debug_bounds("colour-shade").unwrap();
    let corner = point(shade.right() - px(0.1), shade.top() + px(0.1));
    cx.simulate_mouse_down(corner, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(corner, MouseButton::Left, Modifiers::default());
    let AccentChoice::Custom { hex } = settings(cx).accent else {
        panic!("it is not a colour of the user");
    };
    assert_ne!(hex, red);
    assert_eq!(cx.update(|_, cx| appearance::accent(cx)), hex);

    // The accent of Windows leaves it aside, and comes back to it.
    click(cx, "accent-windows");
    assert_eq!(settings(cx).accent, AccentChoice::Windows);
    assert!(cx.debug_bounds("colour-picker").is_none());
    click(cx, "accent-windows");
    assert_eq!(settings(cx).accent, AccentChoice::Custom { hex });
    assert!(cx.debug_bounds("colour-picker").is_some());
    click(cx, "accent-windows");
    click(cx, "accent-blue");
    let name = Preset::Blue;
    assert_eq!(settings(cx).accent, AccentChoice::Preset { name });
}

#[gpui::test]
fn the_keyboard_reaches_everything_and_brings_it_into_view(cx: &mut TestAppContext) {
    let mut cx = show(cx);
    let cx = &mut cx;
    cx.simulate_resize(size(px(420.0), px(480.0)));
    cx.run_until_parked();
    let mut reached = Vec::new();
    for _ in 0..11 {
        press(cx, "tab");
        reached.push(focused(cx));
    }
    assert_eq!(
        reached,
        [
            "System",
            "Teal",
            "Use Windows accent colour",
            "System",
            "Open Windows Settings",
            "Keep Leview in the background",
            "Remember where I left long videos",
            "Check for updates once a day",
            "Check now",
            "github.com/CarboneSoftware/leview",
            "Third-party licences",
        ]
    );
    cx.run_until_parked();
    let button = cx.debug_bounds("about-licences").unwrap();
    assert!(button.bottom() <= px(480.0), "{button:?}");
    assert!(button.right() <= px(420.0), "{button:?}");
}

/// A screen reader takes the focus without the keyboard, and presses what it finds.
#[gpui::test]
fn what_gets_the_focus_in_any_way_comes_into_view(cx: &mut TestAppContext) {
    let mut cx = show(cx);
    let cx = &mut cx;
    cx.simulate_resize(size(px(420.0), px(480.0)));
    let middle = point(px(210.0), px(240.0));
    cx.simulate_mouse_move(middle, None, Modifiers::default());
    let is_in_sight = |cx: &mut VisualTestContext, id: &'static str| {
        cx.run_until_parked();
        let button = cx.debug_bounds(id).unwrap();
        let view = cx.debug_bounds("settings").unwrap();
        view.contains(&button.origin) && view.contains(&button.bottom_right())
    };
    assert!(!is_in_sight(cx, "about-licences"));
    cx.update(|window, cx| window.focus_prev(cx));
    // The last ones of the window are the buttons of its title bar.
    for _ in 0..20 {
        cx.run_until_parked();
        if is_in_sight(cx, "about-licences") {
            break;
        }
        cx.update(|window, cx| window.focus_prev(cx));
    }
    assert!(is_in_sight(cx, "about-licences"));
    // It is not said to be the keyboard, so it has no ring.
    assert!(cx.debug_bounds("focus-ring").is_none());

    // It is where it was on the way back.
    let before = cx.debug_bounds("about-licences").unwrap();
    click(cx, "about-licences");
    assert!(cx.debug_bounds("settings").is_none());
    click(cx, "licences-back");
    assert_eq!(cx.debug_bounds("about-licences").unwrap(), before);
}

/// FR-41/AC-2, AC-3 and AC-4.
#[gpui::test]
fn it_says_which_formats_open_with_leview_and_is_up_to_date(cx: &mut TestAppContext) {
    let mut cx = show(cx);
    let cx = &mut cx;
    let windows = cx.update(|_, cx| FakeWindows::install(Page::Own, cx));
    let come_back = |cx: &mut VisualTestContext| {
        cx.deactivate_window();
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
    };
    windows.choose(|family, name| family == Family::Video || name == "JPEG");
    come_back(cx);
    assert_announced(cx, "Heading", "Default application");
    assert_announced(cx, "Label", "1 of 19 open with Leview");
    assert_announced(cx, "Label", "12 of 12 open with Leview");
    assert_announced(cx, "Label", "0 of 14 open with Leview");
    assert_announced(cx, "ListItem", "JPEG: opens with Leview");
    assert_announced(cx, "ListItem", "PNG: opens with another application");
    assert_announced(cx, "ListItem", "Opus: opens with another application");
    let how = |cx: &mut VisualTestContext, start: &str| {
        let mut all = announced(cx).into_iter();
        all.any(|(_, text)| text.starts_with(start))
    };
    assert!(how(cx, "On the page that opens, select a file type"));
    click(cx, "default-open");
    assert_eq!(*windows.opened.lock().unwrap(), [Page::Own]);

    windows.choose(|_, _| true);
    come_back(cx);
    assert_announced(cx, "Label", "19 of 19 open with Leview");
    assert_announced(cx, "Label", "Leview opens every format it supports.");
    assert!(cx.debug_bounds("default-open").is_none());

    // Where Windows has no page for each application.
    let windows = cx.update(|_, cx| FakeWindows::install(Page::General, cx));
    come_back(cx);
    assert!(how(cx, "On the page that opens, search for Leview"));
    click(cx, "default-open");
    assert_eq!(*windows.opened.lock().unwrap(), [Page::General]);
}

/// FR-27/AC-3 and FR-44/AC-1.
#[gpui::test]
fn the_history_of_the_videos_is_turned_off_and_cleared(cx: &mut TestAppContext) {
    let mut cx = show(cx);
    let cx = &mut cx;
    assert_announced(cx, "Heading", "Video history");
    assert!(!can_press(cx, "Clear history"), "there is nothing");
    let memory = cx.update(|_, cx| use_fake_memory(cx));
    let leave = || {
        let video = Video {
            path: "a".to_owned(),
            size: 1,
        };
        let mut memory = memory.lock().unwrap();
        memory.history.leave(video, 60_000, 3_600_000, 1);
    };
    let come_back = |cx: &mut VisualTestContext| {
        cx.deactivate_window();
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
    };
    leave();
    come_back(cx);
    assert!(can_press(cx, "Clear history"));
    memory.lock().unwrap().is_locked = true;
    click(cx, "history-clear");
    let failure = "The history couldn’t be cleared. Try again in a moment.";
    assert_announced(cx, "Status", failure);
    assert!(can_press(cx, "Clear history"));
    memory.lock().unwrap().is_locked = false;
    click(cx, "history-clear");
    assert!(memory.lock().unwrap().history.is_empty());
    assert_announced(cx, "Status", "History cleared");
    assert!(!can_press(cx, "Clear history"));
    // Another video has been left since then.
    leave();
    come_back(cx);
    assert!(cx.debug_bounds("history-status").is_none());
    assert!(can_press(cx, "Clear history"));

    assert!(settings(cx).video_history);
    click(cx, "history-remember");
    assert!(!settings(cx).video_history);
    click(cx, "history-remember");
    assert!(settings(cx).video_history);
}

/// P1/AC-1 and AC-5 of the change that brought the background.
#[gpui::test]
fn the_background_is_on_until_the_user_turns_it_off(cx: &mut TestAppContext) {
    let mut cx = show(cx);
    let cx = &mut cx;
    let windows = cx.update(|_, cx| use_fake_startup(cx));
    let told = || std::mem::take(&mut windows.lock().unwrap().told);
    assert_announced(cx, "Heading", "Background");
    assert!(settings(cx).background);
    for on in [false, true] {
        click(cx, "background-keep");
        assert_eq!(settings(cx).background, on);
        assert_eq!(told(), [on]);
        assert!(cx.debug_bounds("background-status").is_none());
    }

    windows.lock().unwrap().is_locked = true;
    for text in [
        "Windows couldn’t be told to stop starting Leview. Turn this on and off again to retry.",
        "Windows couldn’t be told to start Leview. Turn this off and on again to retry.",
    ] {
        click(cx, "background-keep");
        assert_announced(cx, "Status", text);
    }
    windows.lock().unwrap().is_locked = false;
    click(cx, "background-keep");
    assert!(cx.debug_bounds("background-status").is_none());
    assert_eq!(told(), [false]);
}

#[gpui::test]
fn about_says_who_made_it(cx: &mut TestAppContext) {
    let mut cx = show(cx);
    let cx = &mut cx;
    assert_announced(cx, "Label", &format!("Leview {VERSION}"));
    assert_announced(cx, "Label", "Made by Servaltek");
    click(cx, "language-spanish");
    assert_announced(cx, "Label", "Hecho por Servaltek");
}

#[gpui::test]
fn a_component_with_many_licences_still_says_its_name(cx: &mut TestAppContext) {
    let mut cx = show(cx);
    let cx = &mut cx;
    click(cx, "about-licences");
    let all = &Licences::all().components;
    let (place, longest) = all
        .iter()
        .enumerate()
        .max_by_key(|(_, component)| component.licence.len())
        .unwrap();
    let window = windows(cx)[0];
    window
        .update(cx, |settings, window, cx| {
            let licences = settings.licences.clone().unwrap();
            licences.update(cx, |licences, cx| licences.give_focus(place, window, cx));
        })
        .unwrap();
    cx.run_until_parked();
    let id = format!("licence-{}-{}", longest.name, longest.version);
    let name: &str = format!("{id} name").leak();
    let (name, row) = (
        cx.debug_bounds(name).unwrap(),
        cx.debug_bounds(id.leak()).unwrap(),
    );
    assert!(
        name.size.width > row.size.width * 0.4,
        "{name:?} in {row:?}"
    );
}

#[gpui::test]
fn the_licence_of_each_component_can_be_read(cx: &mut TestAppContext) {
    let mut cx = show(cx);
    let cx = &mut cx;
    click(cx, "about-licences");
    let is_read = |cx: &mut VisualTestContext, start: &str| {
        let mut all = announced(cx).into_iter();
        all.any(|(_, name)| name.contains(start))
    };
    let gpl = "The GNU General Public License is a free, copyleft license";
    assert!(!is_read(cx, gpl));
    // With the pointer.
    click(cx, "licence-libmpv-0.42.0");
    assert!(is_read(cx, "GNU GENERAL PUBLIC LICENSE"));
    click(cx, "licence-libmpv-0.42.0");
    assert!(!is_read(cx, "GNU GENERAL PUBLIC LICENSE"));
    // With the keyboard, from the button that goes back.
    press(cx, "shift-tab");
    assert_eq!(focused(cx), "Back to settings");
    press(cx, "tab");
    assert_eq!(focused(cx), "libmpv 0.42.0");
    press(cx, "down enter");
    assert_eq!(focused(cx), "FFmpeg 9.1");
    assert!(is_read(cx, "GNU GENERAL PUBLIC LICENSE"));
    press(cx, "end");
    cx.run_until_parked();
    let last = Licences::all().components.last().unwrap();
    assert_eq!(focused(cx), format!("{} {}", last.name, last.version));
    let id: &str = format!("licence-{}-{}", last.name, last.version).leak();
    let (row, whole) = (
        cx.debug_bounds(id).unwrap(),
        cx.debug_bounds("licences").unwrap(),
    );
    assert!(
        row.bottom() <= whole.bottom(),
        "{row:?} is out of {whole:?}"
    );
    press(cx, "home");
    cx.run_until_parked();
    assert_eq!(focused(cx), "libmpv 0.42.0");
    // One that is not in view, without the keyboard.
    let place = 40;
    let far = &Licences::all().components[place];
    let id: &str = format!("licence-{}-{}", far.name, far.version).leak();
    let window = windows(cx)[0];
    window
        .update(cx, |settings, window, cx| {
            let licences = settings.licences.clone().unwrap();
            licences.update(cx, |licences, cx| licences.give_focus(place, window, cx));
        })
        .unwrap();
    cx.run_until_parked();
    let row = cx.debug_bounds(id).unwrap();
    assert!(row.top() >= whole.top() && row.bottom() <= whole.bottom());
    press(cx, "down");
    let next = &Licences::all().components[place + 1];
    assert_eq!(focused(cx), format!("{} {}", next.name, next.version));
    click(cx, "licences-back");
    assert_announced(cx, "RadioGroup", "Theme");
}
