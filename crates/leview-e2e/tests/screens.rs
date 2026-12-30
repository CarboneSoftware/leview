//! Every screen as a screen reader and the keyboard find it, with room enough and in the smallest window, in Spanish and in
//! English. It leaves a picture of each one in `target/screens`, for a person to look at what no test can: words that are
//! cut, and how it all looks.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use leview_e2e::{Leview, Picture};
use leview_win::window::main_screen;
use uiautomation::UIElement;
use uiautomation::patterns::{
    UIExpandCollapsePattern, UIInvokePattern, UIRangeValuePattern, UISelectionItemPattern,
    UITransformPattern, UIValuePattern,
};
use uiautomation::types::{ControlType, Rect, UIProperty};
use uiautomation::variants::Value;

/// The title that a window is found by, or that of the file.
#[derive(Clone, Copy)]
enum Place {
    Main,
    Settings,
}

struct Screen {
    name: &'static str,
    /// From the folder of the samples. Without one it is the start screen.
    file: Option<&'static str>,
    /// What has to be there before it is opened, and once it is.
    ready: &'static str,
    open: fn(&Leview),
    shown: &'static str,
    place: Place,
}

const CHART: Option<&str> = Some("image/chart.png");
const VIDEO: Option<&str> = Some("video/long.mkv");
const SONG: Option<&str> = Some("music/02 Sal en las ventanas.flac");

fn nothing(_: &Leview) {}

fn edit(leview: &Leview) {
    leview
        .wait_for("a file that can be edited", || {
            leview.find("edit").ok()?.is_enabled().ok()?.then_some(())
        })
        .unwrap();
    leview.press("e").unwrap();
    leview.find("edit-leave").unwrap();
}

fn tool(leview: &Leview, name: &str) {
    edit(leview);
    leview.click(name).unwrap();
}

/// The video stops, so that its controls stay.
fn pause(leview: &Leview) {
    leview.find("mute").unwrap();
    leview.press(" ").unwrap();
}

#[rustfmt::skip]
const SCREENS: [Screen; 26] = [
    Screen { name: "start", file: None, ready: "open", open: nothing, shown: "open", place: Place::Main },
    Screen { name: "error", file: Some("image/not-an-image.jpg"), ready: "file-error", open: nothing, shown: "file-error", place: Place::Main },
    Screen { name: "image", file: CHART, ready: "zoom-level", open: nothing, shown: "image", place: Place::Main },
    Screen { name: "image-animated", file: Some("image/animated.gif"), ready: "zoom-level", open: nothing, shown: "play", place: Place::Main },
    Screen { name: "image-menu", file: CHART, ready: "zoom-level", open: |leview| leview.click("more").unwrap(), shown: "more-settings", place: Place::Main },
    Screen { name: "image-information", file: CHART, ready: "zoom-level", open: |leview| leview.press("i").unwrap(), shown: "info-panel", place: Place::Main },
    Screen { name: "image-save", file: CHART, ready: "zoom-level", open: |leview| leview.press("{ctrl}s").unwrap(), shown: "save-name", place: Place::Main },
    Screen { name: "image-print", file: CHART, ready: "zoom-level", open: |leview| leview.press("{ctrl}p").unwrap(), shown: "print-preview", place: Place::Main },
    Screen { name: "image-delete", file: CHART, ready: "zoom-level", open: |leview| leview.press("{delete}").unwrap(), shown: "dialog", place: Place::Main },
    Screen { name: "edit-crop", file: CHART, ready: "zoom-level", open: edit, shown: "crop-frame", place: Place::Main },
    Screen { name: "edit-rotate", file: CHART, ready: "zoom-level", open: |leview| tool(leview, "tool-rotate"), shown: "turn-right", place: Place::Main },
    Screen { name: "edit-adjust", file: CHART, ready: "zoom-level", open: |leview| tool(leview, "tool-adjust"), shown: "adjust-contrast", place: Place::Main },
    Screen { name: "edit-draw", file: CHART, ready: "zoom-level", open: |leview| tool(leview, "tool-draw"), shown: "tool-draw", place: Place::Main },
    Screen { name: "edit-text", file: CHART, ready: "zoom-level", open: |leview| tool(leview, "tool-text"), shown: "tool-text", place: Place::Main },
    Screen { name: "edit-shapes", file: CHART, ready: "zoom-level", open: |leview| tool(leview, "tool-shapes"), shown: "tool-shapes", place: Place::Main },
    Screen { name: "edit-pixelate", file: CHART, ready: "zoom-level", open: |leview| tool(leview, "tool-pixelate"), shown: "tool-pixelate", place: Place::Main },
    Screen { name: "video", file: VIDEO, ready: "timeline", open: pause, shown: "play", place: Place::Main },
    Screen { name: "video-information", file: VIDEO, ready: "timeline", open: |leview| { pause(leview); leview.press("i").unwrap(); }, shown: "info-panel", place: Place::Main },
    Screen { name: "video-trim", file: VIDEO, ready: "timeline", open: edit, shown: "trim-start", place: Place::Main },
    Screen { name: "video-save", file: VIDEO, ready: "timeline", open: |leview| {
        edit(leview);
        leview.click("turn-right").unwrap();
        leview.press("{ctrl}s").unwrap();
    }, shown: "save-name", place: Place::Main },
    Screen { name: "song", file: SONG, ready: "timeline", open: pause, shown: "play", place: Place::Main },
    Screen { name: "song-queue", file: SONG, ready: "timeline", open: |leview| { pause(leview); leview.click("show-queue").unwrap(); }, shown: "queue", place: Place::Main },
    Screen { name: "song-trim", file: SONG, ready: "timeline", open: edit, shown: "trim-start", place: Place::Main },
    Screen { name: "settings", file: None, ready: "settings", open: |leview| leview.invoke("settings").unwrap(), shown: "about-licences", place: Place::Settings },
    Screen { name: "settings-colour", file: None, ready: "settings", open: |leview| {
        leview.invoke("settings").unwrap();
        let window = window(leview, Place::Settings);
        let own = leview.find_in(&window, "accent-custom").unwrap();
        own.get_pattern::<UISelectionItemPattern>().unwrap().select().unwrap();
    }, shown: "colour-code", place: Place::Settings },
    Screen { name: "licences", file: None, ready: "settings", open: |leview| {
        leview.invoke("settings").unwrap();
        let window = window(leview, Place::Settings);
        let button = leview.find_in(&window, "about-licences").unwrap();
        button.get_pattern::<UIInvokePattern>().unwrap().invoke().unwrap();
    }, shown: "licences-back", place: Place::Settings },
];

/// In both languages.
const SETTINGS_TITLES: [&str; 2] = ["Configuración - Leview", "Settings - Leview"];

#[track_caller]
fn window(leview: &Leview, place: Place) -> UIElement {
    match place {
        Place::Main => leview.window().unwrap(),
        Place::Settings => leview
            .wait_for("the settings", || {
                let title = leview.titles().ok()?.into_iter();
                let title = title
                    .into_iter()
                    .find(|it| SETTINGS_TITLES.contains(&it.as_str()))?;
                leview.titled(&title).ok()
            })
            .unwrap(),
    }
}

fn sample(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .join(name)
        .canonicalize()
        .unwrap();
    PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\"))
}

impl Screen {
    /// The sizes, in design pixels: one with room enough, and the smallest that Leview allows.
    const SIZES: [(&str, [f64; 2]); 2] = [("wide", [1100.0, 760.0]), ("small", [420.0, 480.0])];

    fn start(&self, language: &str) -> (Leview, UIElement) {
        let settings = format!(
            r#"{{"version":1,"background":false,"volume":0,"default_app_offer_done":true,"update_check":false,"language":"{language}"}}"#
        );
        let files: Vec<_> = self.file.map(sample).into_iter().collect();
        let leview = Leview::start_with_settings(&files, &settings).unwrap();
        leview.find(self.ready).unwrap();
        (self.open)(&leview);
        let window = window(&leview, self.place);
        leview.find_in(&window, self.shown).unwrap();
        (leview, window)
    }
}

/// Windows leaves a border around a window that nobody sees.
fn resize(window: &UIElement, [width, height]: [f64; 2]) {
    let scale = f64::from(main_screen().unwrap().scale);
    let size = window.get_pattern::<UITransformPattern>().unwrap();
    size.resize(width * scale, height * scale).unwrap();
    sleep(Duration::from_millis(500));
}

fn is_inside(window: &Rect, part: &Rect) -> bool {
    part.get_left() >= window.get_left()
        && part.get_right() <= window.get_right()
        && part.get_top() >= window.get_top()
        && part.get_bottom() <= window.get_bottom()
}

/// What somebody can do something with.
const CONTROLS: [ControlType; 9] = [
    ControlType::Button,
    ControlType::CheckBox,
    ControlType::ComboBox,
    ControlType::Edit,
    ControlType::Hyperlink,
    ControlType::MenuItem,
    ControlType::RadioButton,
    ControlType::Slider,
    ControlType::Spinner,
];

/// What is wrong with one control. Its name, its kind and its state are what Narrator says.
fn faults(control: &UIElement, kind: ControlType) -> Vec<&'static str> {
    let mut faults = Vec::new();
    if control.get_name().unwrap_or_default().trim().is_empty() {
        faults.push("has no name");
    }
    if control.get_automation_id().unwrap_or_default().is_empty() {
        faults.push("has no identifier");
    }
    let has_state = match kind {
        ControlType::RadioButton => control.get_pattern::<UISelectionItemPattern>().is_ok(),
        // The square of a colour has two numbers, which it says as a text.
        ControlType::Slider => {
            control.get_pattern::<UIRangeValuePattern>().is_ok()
                || control
                    .get_pattern::<UIValuePattern>()
                    .is_ok_and(|value| value.get_value().is_ok_and(|text| !text.is_empty()))
        }
        ControlType::ComboBox => control.get_pattern::<UIExpandCollapsePattern>().is_ok(),
        _ => true,
    };
    if !has_state {
        faults.push("does not say its state");
    }
    faults
}

/// NFR-11, P20/AC-4 and P20/AC-5. In the smallest window, what does not fit at first comes into view when it gets the focus.
#[test]
fn every_control_of_every_screen_is_said_and_can_be_seen() {
    let pictures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screens");
    let _ = fs::remove_dir_all(&pictures);
    fs::create_dir_all(&pictures).unwrap();
    let mut wrong = Vec::new();
    for screen in &SCREENS {
        for language in ["es", "en"] {
            let (leview, window) = screen.start(language);
            for (size, sides) in Screen::SIZES {
                let at = format!("{}-{language}-{size}", screen.name);
                resize(&window, sides);
                let picture = Picture::of(&window).unwrap();
                picture.save(&pictures.join(format!("{at}.png"))).unwrap();
                let bounds = window.get_bounding_rectangle().unwrap();
                let mut seen = BTreeSet::new();
                for part in leview.parts_of_window(&window).unwrap() {
                    let Ok(kind) = part.get_control_type() else {
                        // It went away meanwhile.
                        continue;
                    };
                    // Windows adds the buttons of the title bar that it would draw, out of the window. Leview has its own.
                    let is_own = part.get_framework_id().is_ok_and(|of| of == "AccessKit");
                    if !CONTROLS.contains(&kind) || !is_own {
                        continue;
                    }
                    let id = part.get_automation_id().unwrap_or_default();
                    let said = part.get_name().unwrap_or_default();
                    for fault in faults(&part, kind) {
                        wrong.push(format!("{at}: {kind} {id:?} {said:?} {fault}"));
                    }
                    if !id.is_empty() && !seen.insert(id.clone()) {
                        wrong.push(format!("{at}: {id:?} is there twice"));
                    }
                    let place = |part: &UIElement| part.get_bounding_rectangle().ok();
                    let is_seen = |part: &UIElement| {
                        place(part).is_some_and(|place| is_inside(&bounds, &place))
                    };
                    if is_seen(&part) {
                        continue;
                    }
                    if part.is_keyboard_focusable().unwrap_or_default() {
                        part.set_focus().unwrap();
                        sleep(Duration::from_millis(300));
                    }
                    // One of a group follows the one that has the focus, so it is only looked at from side to side.
                    let is_across = place(&part).is_some_and(|place| {
                        place.get_left() >= bounds.get_left()
                            && place.get_right() <= bounds.get_right()
                    });
                    let is_alone = part.is_keyboard_focusable().unwrap_or_default();
                    if !is_across || is_alone && !is_seen(&part) {
                        wrong.push(format!("{at}: {id:?} {said:?} is out of the window"));
                    }
                }
                if seen.is_empty() {
                    wrong.push(format!("{at}: there is nothing"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// P20/AC-3. Tab goes through all that can have the focus, and comes back to where it began. What has it is in the window.
#[test]
fn the_keyboard_reaches_every_control_of_every_screen() {
    /// More than any screen has.
    const MOST: usize = 80;
    let mut wrong = Vec::new();
    for screen in &SCREENS {
        let (leview, window) = screen.start("en");
        for (size, sides) in Screen::SIZES {
            let at = format!("{}-{size}", screen.name);
            resize(&window, sides);
            let bounds = window.get_bounding_rectangle().unwrap();
            let is_menu = screen.name == "image-menu";
            if !is_menu {
                window.set_focus().unwrap();
            }
            let wanted: BTreeSet<_> = leview
                .parts_of_window(&window)
                .unwrap()
                .into_iter()
                .filter(|part| {
                    let kind = part.get_control_type();
                    kind.is_ok_and(|kind| CONTROLS.contains(&kind))
                        && part.is_enabled().unwrap_or_default()
                        && part.is_keyboard_focusable().unwrap_or_default()
                })
                .filter_map(|part| part.get_automation_id().ok())
                // Tab goes to the list of the licences, and then the arrows move in it.
                .filter(|id| !id.is_empty() && !id.starts_with("licence-"))
                .collect();
            let mut reached = BTreeSet::new();
            // In a menu, Down does what Tab does elsewhere.
            let key = if is_menu { "{down}" } else { "{tab}" };
            let mut again = 0;
            let mut seen = BTreeSet::new();
            for _ in 0..MOST {
                leview.press(key).unwrap();
                sleep(Duration::from_millis(40));
                let part = leview.focused().unwrap();
                let id = part.get_automation_id().unwrap_or_default();
                let place = part.get_bounding_rectangle().unwrap();
                if CONTROLS.contains(&part.get_control_type().unwrap())
                    && !is_inside(&bounds, &place)
                {
                    wrong.push(format!("{at}: {id:?} has the focus out of the window"));
                }
                reached.insert(id.clone());
                // Some have no identifier, such as the corners of a crop.
                let name = part.get_name().unwrap_or_default();
                again = if seen.insert((id, name)) {
                    0
                } else {
                    again + 1
                };
                if again > 3 {
                    break;
                }
            }
            // A dialog and a menu keep the keyboard inside, and the rest of the window waits.
            let is_over = [
                "image-menu",
                "image-save",
                "image-print",
                "image-delete",
                "video-save",
            ];
            if is_over.contains(&screen.name) {
                if reached.len() < 2 {
                    wrong.push(format!("{at}: only {reached:?} can be reached"));
                }
                continue;
            }
            for id in wanted.difference(&reached) {
                wrong.push(format!("{at}: Tab does not reach {id:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// P20/AC-4. A screen reader says by itself only what is marked as live: nothing takes the focus to a notice, or to an
/// error that arrives.
#[test]
#[ignore = "announcements for Narrator are postponed to a later version"]
fn notices_and_errors_are_said_when_they_appear() {
    let mut silent = Vec::new();
    for (file, ready, key, notice) in [
        ("image/animated.gif", "zoom-level", Some("e"), "file-notice"),
        ("image/not-an-image.jpg", "file-error", None, "file-error"),
    ] {
        let leview = Leview::start(&[sample(file)]).unwrap();
        leview.find(ready).unwrap();
        if let Some(key) = key {
            leview.press(key).unwrap();
        }
        let part = leview.find(notice).unwrap();
        let live = part.get_property_value(UIProperty::LiveSetting).unwrap();
        // 0 is off.
        if matches!(live.get_value().unwrap(), Value::I4(0)) {
            silent.push(notice);
        }
    }
    assert!(silent.is_empty(), "they are not live: {silent:?}");
}
