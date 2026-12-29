//! What a person does with the settings: choose the theme, the accent and the language while other windows are open,
//! and read what Leview is and what it includes.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;

use std::path::{Path, PathBuf};

use common::expected;
use leview_e2e::{Leview, Picture, SILENT};
use uiautomation::UIElement;
use uiautomation::patterns::{
    UIExpandCollapsePattern, UIInvokePattern, UISelectionItemPattern, UITogglePattern,
    UIValuePattern,
};

const NO_ARGS: [&str; 0] = [];
/// The title bar in light and in dark.
const SURFACES: [u32; 2] = [0xF7F7F7, 0x1B1B1B];

fn sample(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .join(name)
        .canonicalize()
        .unwrap();
    PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\"))
}

#[track_caller]
fn titled_settings(leview: &Leview, title: &str) -> UIElement {
    leview.titled(&format!("{title} - Leview")).unwrap()
}

/// Opens the settings from the start screen.
fn open_settings(leview: &Leview) -> UIElement {
    leview.invoke("settings").unwrap();
    titled_settings(leview, expected("Configuración", "Settings"))
}

fn choose(leview: &Leview, window: &UIElement, id: &str) {
    let choice = leview.find_in(window, id).unwrap();
    let choice = choice.get_pattern::<UISelectionItemPattern>().unwrap();
    choice.select().unwrap();
}

fn invoke(leview: &Leview, window: &UIElement, id: &str) {
    let button = leview.find_in(window, id).unwrap();
    let button = button.get_pattern::<UIInvokePattern>().unwrap();
    button.invoke().unwrap();
}

fn is_chosen(leview: &Leview, window: &UIElement, id: &str) -> bool {
    let choice = leview.find_in(window, id).unwrap();
    let choice = choice.get_pattern::<UISelectionItemPattern>().unwrap();
    choice.is_selected().unwrap()
}

/// Waits until the most of the title bar of a window has this colour.
#[track_caller]
fn wait_for_surface(leview: &Leview, title: &str, colour: u32) {
    let window = leview.titled(title).unwrap();
    // Another window may cover it.
    window.set_focus().unwrap();
    let shown = leview.wait_for(&format!("{title} in {colour:06X}"), || {
        let picture = Picture::of(&window).ok()?;
        let [width, _] = picture.size();
        // Some rows of the title bar, whatever the density of the screen is.
        (picture.count(colour) > width as usize * 10).then_some(())
    });
    shown.unwrap();
}

#[track_caller]
fn wait_for_setting(leview: &Leview, name: &str, value: &serde_json::Value) {
    let kept = leview.wait_for(&format!("{name} in the file"), || {
        (leview.settings().ok()?[name] == *value).then_some(())
    });
    kept.unwrap();
}

/// FR-39/AC-1, FR-40/AC-1, FR-42/AC-2 and FR-44/AC-1.
#[test]
fn every_window_follows_each_choice_and_it_is_kept() {
    let song = sample("bench/song/Marea baja.mp3");
    let image = sample("image/sample.png");
    let video = sample("video/h264-aac.mp4");
    let leview = Leview::start_with_settings(&[&song], SILENT).unwrap();
    leview.titled("Marea baja.mp3 - Leview").unwrap();
    leview.start_later(&[&image]).unwrap();
    leview.start_later(&[&video]).unwrap();
    let others = [
        "Marea baja.mp3 - Leview",
        "sample.png - Leview",
        "h264-aac.mp4 - Leview",
    ];
    // Every view has them in its menu.
    for title in others {
        let window = leview.titled(title).unwrap();
        window.set_focus().unwrap();
        for item in ["more-open", "more-settings"] {
            open_menu(&leview, &window);
            leview.find_in(&window, item).unwrap();
            leview.press("{esc}").unwrap();
        }
    }
    let window = leview.titled(others[1]).unwrap();
    window.set_focus().unwrap();
    open_menu(&leview, &window);
    invoke(&leview, &window, "more-settings");
    let title = expected("Configuración", "Settings");
    let settings = titled_settings(&leview, title);
    let settings_title = format!("{title} - Leview");

    for (theme, colour) in [("light", SURFACES[0]), ("dark", SURFACES[1])] {
        choose(&leview, &settings, &format!("theme-{theme}"));
        for title in others.iter().chain([&settings_title.as_str()]) {
            wait_for_surface(&leview, title, colour);
        }
        wait_for_setting(&leview, "theme", &theme.into());
    }

    // The timeline and the button of the song have the accent.
    let song = leview.titled(others[0]).unwrap();
    let accent_pixels = |colour| {
        song.set_focus().unwrap();
        Picture::of(&song).unwrap().count(colour)
    };
    choose(&leview, &settings, "accent-custom");
    let code = leview.find_in(&settings, "colour-code").unwrap();
    let code = code.get_pattern::<UIValuePattern>().unwrap();
    assert_eq!(accent_pixels(0xFFE08A), 0);
    code.set_value("#ffe08a").unwrap();
    leview
        .wait_for("the accent in the window of the song", || {
            (accent_pixels(0xFFE08A) > 100).then_some(())
        })
        .unwrap();
    wait_for_setting(
        &leview,
        "accent",
        &serde_json::json!({"kind": "custom", "hex": "#FFE08A"}),
    );

    for (language, title, more) in [
        ("spanish", "Configuración", "Más"),
        ("english", "Settings", "More"),
    ] {
        choose(&leview, &settings, &format!("language-{language}"));
        titled_settings(&leview, title);
        for other in others {
            let window = leview.titled(other).unwrap();
            let button = leview.find_in(&window, "more").unwrap();
            leview
                .wait_for(&format!("{more} in {other}"), || {
                    (button.get_name().ok()? == more).then_some(())
                })
                .unwrap();
        }
    }

    // The same data folder in another start.
    wait_for_setting(&leview, "language", &"en".into());
    let kept = leview.settings().unwrap().to_string();
    drop(leview);
    let leview = Leview::start_with_settings(&NO_ARGS, &kept).unwrap();
    wait_for_surface(&leview, "Leview", SURFACES[1]);
    leview.invoke("settings").unwrap();
    let settings = titled_settings(&leview, "Settings");
    for id in ["theme-dark", "accent-custom", "language-english"] {
        assert!(is_chosen(&leview, &settings, id), "{id}");
    }
    let code = leview.find_in(&settings, "colour-code").unwrap();
    let code = code.get_pattern::<UIValuePattern>().unwrap();
    assert_eq!(code.get_value().unwrap(), "#FFE08A");
}

/// A button with a menu has no Invoke for a screen reader, but Expand.
fn open_menu(leview: &Leview, window: &UIElement) {
    let button = leview.find_in(window, "more").unwrap();
    let button = button.get_pattern::<UIExpandCollapsePattern>().unwrap();
    button.expand().unwrap();
}

/// FR-40/AC-1: that of Windows, and back to the one there was.
#[test]
fn the_accent_of_windows_is_a_switch() {
    let leview = Leview::start(&NO_ARGS).unwrap();
    let settings = open_settings(&leview);
    choose(&leview, &settings, "accent-red");
    let red = serde_json::json!({"kind": "preset", "name": "red"});
    wait_for_setting(&leview, "accent", &red);
    let switch = leview.find_in(&settings, "accent-windows").unwrap();
    let switch = switch.get_pattern::<UITogglePattern>().unwrap();
    switch.toggle().unwrap();
    wait_for_setting(&leview, "accent", &serde_json::json!({"kind": "windows"}));
    assert!(!is_chosen(&leview, &settings, "accent-red"));
    switch.toggle().unwrap();
    wait_for_setting(&leview, "accent", &red);
    assert!(is_chosen(&leview, &settings, "accent-red"));
}

/// FR-39/AC-3, FR-42/AC-1 and FR-44/AC-2.
#[test]
fn a_first_run_and_a_damaged_file_have_the_choices_of_windows() {
    for content in [SILENT, "{\"theme\": \"dark\", \"volu", "[]", "\u{0}\u{0}"] {
        let leview = Leview::start_with_settings(&NO_ARGS, content).unwrap();
        let open = leview.find("open").unwrap();
        assert_eq!(open.get_name().unwrap(), expected("Abrir…", "Open…"));
        let settings = open_settings(&leview);
        for id in ["theme-system", "accent-teal", "language-system"] {
            assert!(is_chosen(&leview, &settings, id), "{id} with {content:?}");
        }
        // The file is good again with the first change.
        choose(&leview, &settings, "theme-dark");
        wait_for_setting(&leview, "theme", &"dark".into());
    }
}

/// P06/AC-4.
#[test]
fn there_is_one_window_and_it_comes_to_the_front() {
    let leview = Leview::start(&NO_ARGS).unwrap();
    let title = expected("Configuración - Leview", "Settings - Leview");
    open_settings(&leview);
    for _ in 0..2 {
        let start = leview.titled("Leview").unwrap();
        start.set_focus().unwrap();
        invoke(&leview, &start, "settings");
        leview
            .wait_for("the settings in front", || {
                // Windows gives them from the front to the back.
                let front = leview.window().ok()?.get_name().ok()?;
                (front == title).then_some(())
            })
            .unwrap();
        assert_eq!(leview.window_count().unwrap(), 2);
    }
}

/// P06/AC-1 and AC-2.
#[test]
fn about_has_the_maker_and_the_licences() {
    let leview = Leview::start(&NO_ARGS).unwrap();
    let settings = open_settings(&leview);
    let text = |id| leview.find_in(&settings, id).unwrap().get_name().unwrap();
    assert_eq!(
        text("about-version"),
        format!("Leview {}", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        text("about-maker"),
        expected("Hecho por Servaltek", "Made by Servaltek")
    );
    // It may be out of view, where a press does nothing. The keyboard brings it into view.
    settings.set_focus().unwrap();
    let is_there = (0..40).any(|_| {
        leview.press("{Tab}").unwrap();
        let focused = leview.focused().unwrap();
        focused.get_automation_id().unwrap() == "about-licences"
    });
    assert!(is_there);
    let whole = settings.get_bounding_rectangle().unwrap();
    leview
        .wait_for("the licences button in view", || {
            let button = leview.find_in(&settings, "about-licences").ok()?;
            let bottom = button.get_bounding_rectangle().ok()?.get_bottom();
            (bottom <= whole.get_bottom()).then_some(())
        })
        .unwrap();
    invoke(&leview, &settings, "about-licences");
    let mpv = leview.find_in(&settings, "licence-libmpv-0.42.0").unwrap();
    let is_shown = |text: &str| {
        let parts = leview.parts_of_window(&settings).ok()?;
        let mut names = parts.iter().filter_map(|part| part.get_name().ok());
        names.any(|name| name.contains(text)).then_some(())
    };
    assert!(is_shown("GNU GENERAL PUBLIC LICENSE").is_none());
    let mpv = mpv.get_pattern::<UIExpandCollapsePattern>().unwrap();
    mpv.expand().unwrap();
    leview
        .wait_for("the licence of mpv", || {
            is_shown("GNU GENERAL PUBLIC LICENSE")
        })
        .unwrap();
    invoke(&leview, &settings, "licences-back");
    leview.find_in(&settings, "about-licences").unwrap();
}
