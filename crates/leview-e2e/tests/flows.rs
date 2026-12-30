//! The flows of section 8 of the analysis from beginning to end with the keyboard alone (P20/AC-3), in Spanish with the light
//! theme and in English with the dark one. Each time that Tab brings the focus to a control, its ring has to be seen.
//!
//! What needs Windows Settings (the ninth) or an installer (the tenth) is followed up to there.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use leview_e2e::updates::{Case, UpdateServer};
use leview_e2e::{Leview, Picture};
use leview_win::recycle::TrialFolder;
use uiautomation::UIElement;
use uiautomation::patterns::UIRangeValuePattern;
use uiautomation::types::ControlType;

/// How a flow is followed: language and theme.
#[derive(Clone, Copy)]
struct Look {
    language: &'static str,
    theme: &'static str,
}

const LOOKS: [Look; 2] = [
    Look {
        language: "es",
        theme: "light",
    },
    Look {
        language: "en",
        theme: "dark",
    },
];

/// The colours of the ring, in each theme, and in what has the accent behind.
const RING: [[u8; 3]; 3] = [[0x1A; 3], [0xF3; 3], [0xFF; 3]];

impl Look {
    fn settings(self, more: &str) -> String {
        let Self { language, theme } = self;
        format!(
            r#"{{"version":1,"background":false,"volume":0,"language":"{language}","theme":"{theme}","update_check":false{more}}}"#
        )
    }

    fn start(self, files: &[PathBuf]) -> Leview {
        let settings = self.settings(r#","default_app_offer_done":true"#);
        Leview::start_with_settings(files, &settings).unwrap()
    }

    fn says<'a>(self, spanish: &'a str, english: &'a str) -> &'a str {
        if self.language == "es" {
            spanish
        } else {
            english
        }
    }
}

/// Copies of samples in a folder of their own.
struct Files(TrialFolder);

impl Files {
    fn of(files: &[(&str, &str)]) -> Self {
        let folder = TrialFolder::new("e2e-flows").unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures");
        for (sample, name) in files {
            fs::copy(samples.join(sample), folder.path().join(name)).unwrap();
        }
        Self(folder)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        fs::read(self.path(name)).unwrap()
    }

    fn count(&self) -> usize {
        fs::read_dir(self.0.path()).unwrap().count()
    }
}

fn id(part: &UIElement) -> String {
    part.get_automation_id().unwrap_or_default()
}

fn has(leview: &Leview, wanted: &str) -> bool {
    let window = leview.window().unwrap();
    let parts = leview.parts_of_window(&window).unwrap_or_default();
    parts.iter().any(|part| id(part) == wanted)
}

#[track_caller]
fn wait(leview: &Leview, what: &str, is_so: impl Fn() -> Option<bool>) {
    leview.wait_for(what, || is_so()?.then_some(())).unwrap();
}

#[track_caller]
fn wait_for_title(leview: &Leview, file: &str) {
    wait(leview, &format!("the title of {file}"), || {
        Some(leview.titles().ok()? == [format!("{file} - Leview")])
    });
}

fn number(leview: &Leview, id: &str) -> Option<f64> {
    let slider = leview.find(id).ok()?;
    let slider = slider.get_pattern::<UIRangeValuePattern>().ok()?;
    slider.get_value().ok()
}

fn name(leview: &Leview, id: &str) -> Option<String> {
    leview.find(id).ok()?.get_name().ok()
}

/// How many pixels in and just around a control of a window are not as they were, and have the colour that the ring has in a
/// theme now. The icons have that colour too.
fn new_ring(window: &UIElement, part: &UIElement, before: &Picture) -> Option<usize> {
    const AROUND: i32 = 14;
    let whole = window.get_bounding_rectangle().ok()?;
    let bounds = part.get_bounding_rectangle().ok()?;
    let now = Picture::of(window).ok()?;
    let side = |from: i32, to: i32, start: i32| {
        let at = |place: i32| u32::try_from(place - start).unwrap_or_default();
        at(from - AROUND)..at(to + AROUND)
    };
    let columns = side(bounds.get_left(), bounds.get_right(), whole.get_left());
    let rows = side(bounds.get_top(), bounds.get_bottom(), whole.get_top());
    let changed = columns
        .flat_map(|x| rows.clone().map(move |y| (x, y)))
        .filter(|(x, y)| {
            let pixel = now.at(*x, *y);
            pixel != before.at(*x, *y) && pixel.is_some_and(|pixel| RING.contains(&pixel))
        });
    Some(changed.count())
}

/// The ring of the smallest control, the handle of a slider, has more.
const LEAST: usize = 90;

/// The icon of a button has more.
const ICON: usize = 20;

/// Goes with a key to a control. Each one on the way has to show that it has the focus, also those without an identifier.
#[track_caller]
fn go_with(leview: &Leview, key: &str, wanted: &str) {
    go_in(leview, &leview.window().unwrap(), key, wanted);
}

/// The same in one of several windows.
#[track_caller]
fn go_in(leview: &Leview, window: &UIElement, key: &str, wanted: &str) {
    let mut way = Vec::new();
    for _ in 0..70 {
        let part = leview.focused().unwrap();
        if id(&part) == wanted {
            return;
        }
        let before = Picture::of(window).unwrap();
        leview.press(key).unwrap();
        // It may have to scroll first.
        sleep(Duration::from_millis(120));
        let part = leview.focused().unwrap();
        let called = match id(&part) {
            id if id.is_empty() => format!("({})", part.get_name().unwrap()),
            id => id,
        };
        way.push(called.clone());
        // The window itself has it when no control does.
        if part.get_control_type().unwrap() == ControlType::Window {
            continue;
        }
        let is_seen = leview.wait_for("the ring", || {
            (new_ring(window, &part, &before)? >= LEAST).then_some(())
        });
        if is_seen.is_err() {
            let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/flows");
            fs::create_dir_all(&folder).unwrap();
            let picture = folder.join(format!("no-ring-{}.png", way.len()));
            Picture::of(window).unwrap().save(&picture).unwrap();
            panic!("no ring around {called} in {}", picture.display());
        }
    }
    panic!("{key} does not reach {wanted}: {way:?}");
}

#[track_caller]
fn go(leview: &Leview, wanted: &str) {
    go_with(leview, "{tab}", wanted);
}

/// Goes to a button and presses it.
#[track_caller]
fn push(leview: &Leview, wanted: &str) {
    go(leview, wanted);
    leview.press("{enter}").unwrap();
}

#[track_caller]
fn wait_until_enabled(leview: &Leview, id: &str) {
    wait(leview, &format!("{id}, enabled"), || {
        leview.find(id).ok()?.is_enabled().ok()
    });
}

/// A picture that moves would hide what changes around a control.
#[track_caller]
fn pause(leview: &Leview, look: Look) {
    let play = look.says("Reproducir", "Play");
    wait(leview, "playback", || {
        Some(number(leview, "timeline")? > 0.0)
    });
    leview.press(" ").unwrap();
    wait(leview, "a pause", || Some(name(leview, "play")? == play));
}

/// 1. View a photo.
#[test]
fn a_photo_is_looked_at_and_the_next_ones_too() {
    for look in LOOKS {
        let files = Files::of(&[
            ("image/chart.png", "1.png"),
            ("image/not-an-image.jpg", "2.jpg"),
            ("video/silent.mp4", "3.mp4"),
        ]);
        let leview = look.start(&[files.path("1.png")]);
        wait_until_enabled(&leview, "next");
        let before = name(&leview, "zoom-level").unwrap();
        push(&leview, "zoom-in");
        push(&leview, "zoom-in");
        wait(&leview, "more zoom", || {
            Some(name(&leview, "zoom-level")? != before)
        });
        for keys in ["{ctrl}({right})", "{ctrl}({down})"] {
            let seen = leview.screenshot().unwrap();
            leview.press(keys).unwrap();
            wait(&leview, "another part of the image", || {
                let now = leview.screenshot().ok()?;
                let [width, height] = now.size();
                let other = (0..width)
                    .step_by(7)
                    .flat_map(|x| (0..height).step_by(7).map(move |y| (x, y)))
                    .filter(|(x, y)| seen.at(*x, *y) != now.at(*x, *y));
                Some(other.count() > 500)
            });
        }
        push(&leview, "next");
        wait_for_title(&leview, "2.jpg");
        leview.find("file-error").unwrap();
        push(&leview, "next");
        wait_for_title(&leview, "3.mp4");
        leview.find("timeline").unwrap();
        push(&leview, "previous");
        wait_for_title(&leview, "2.jpg");
    }
}

/// 2. Edit a photo, with a copy, then replacing it, and then leaving without saving.
#[test]
fn a_photo_is_edited_saved_and_replaced() {
    for look in LOOKS {
        let files = Files::of(&[("image/chart.png", "a.png")]);
        let before = files.bytes("a.png");
        let leview = look.start(&[files.path("a.png")]);
        wait_until_enabled(&leview, "edit");
        push(&leview, "edit");
        leview.find("crop-frame").unwrap();
        push(&leview, "tool-rotate");
        push(&leview, "turn-right");
        wait_until_enabled(&leview, "edit-save");
        push(&leview, "edit-save");
        leview.find("save-name").unwrap();
        push(&leview, "dialog-accept");
        let copy = look.says("a (editada).png", "a (edited).png");
        wait_for_title(&leview, copy);
        assert!(files.bytes("a.png") == before);
        assert_eq!(files.count(), 2);

        // The other branch, with the copy.
        let first = files.bytes(copy);
        wait_until_enabled(&leview, "edit");
        leview.press("e").unwrap();
        leview.find("crop-frame").unwrap();
        push(&leview, "tool-rotate");
        push(&leview, "turn-right");
        wait_until_enabled(&leview, "edit-save");
        leview.press("{ctrl}s").unwrap();
        leview.find("save-name").unwrap();
        push(&leview, "save-replace");
        wait(&leview, "the question", || {
            Some(name(&leview, "dialog")?.contains('?'))
        });
        push(&leview, "dialog-accept");
        leview.find("file-notice").unwrap();
        assert!(files.bytes(copy) != first);
        assert_eq!(files.count(), 2);

        // Leaving with edits: stay, and then give them up.
        wait_until_enabled(&leview, "edit");
        leview.press("e").unwrap();
        leview.find("crop-frame").unwrap();
        push(&leview, "tool-rotate");
        push(&leview, "turn-left");
        wait_until_enabled(&leview, "undo");
        push(&leview, "edit-leave");
        leview.find("dialog").unwrap();
        push(&leview, "edit-stay");
        wait(&leview, "the editor", || Some(!has(&leview, "dialog")));
        leview.find("edit-leave").unwrap();
        push(&leview, "edit-leave");
        leview.find("dialog").unwrap();
        push(&leview, "dialog-other");
        wait(&leview, "the viewer", || Some(!has(&leview, "edit-leave")));
    }
}

/// 3. Convert and resize a photo.
#[test]
fn a_photo_is_saved_smaller() {
    for look in LOOKS {
        let files = Files::of(&[("image/sample.png", "a.png")]);
        let leview = look.start(&[files.path("a.png")]);
        leview.find("zoom-level").unwrap();
        wait_until_enabled(&leview, "save-as");
        push(&leview, "save-as");
        leview.find("save-name").unwrap();
        go(&leview, "save-width");
        leview.press("{ctrl}a").unwrap();
        leview.press("32{tab}").unwrap();
        go(&leview, "save-name");
        leview.press("{ctrl}a").unwrap();
        leview.press("b").unwrap();
        push(&leview, "dialog-accept");
        wait_for_title(&leview, "b.png");
        assert_eq!(files.bytes("b.png")[16..20], 32_u32.to_be_bytes());
    }
}

/// 4. Watch a video: go on from where it was, the timeline, the subtitles, the speed and the end.
#[test]
fn a_video_is_watched_to_its_end() {
    for look in LOOKS {
        let files = Files::of(&[("video/several-tracks.mkv", "a.mkv")]);
        let leview = look.start(&[files.path("a.mkv")]);
        wait(&leview, "playback", || {
            Some(number(&leview, "timeline")? > 0.0)
        });
        pause(&leview, look);
        go(&leview, "timeline");
        let at = number(&leview, "timeline").unwrap();
        leview.press("{home}").unwrap();
        wait(&leview, "the start", || {
            Some(number(&leview, "timeline")? < at.max(0.5))
        });
        for menu in ["tracks", "speed"] {
            push(&leview, menu);
            leview.find("menu").unwrap();
            leview.press("{down}{down}{enter}").unwrap();
            wait(&leview, "no menu", || Some(!has(&leview, "menu")));
        }
        push(&leview, "play");
        // Back, because it is just before.
        go_with(&leview, "{shift}({tab})", "timeline");
        leview.press("{end}").unwrap();
        leview.find("play-again").unwrap();
        push(&leview, "play-again");
        wait(&leview, "the video again", || {
            Some(!has(&leview, "play-again"))
        });
    }
}

/// 4, its branch: go on from where it was.
#[test]
fn a_long_video_goes_on_from_where_it_was() {
    for look in LOOKS {
        let files = Files::of(&[("video/long-90min.mkv", "a.mkv")]);
        let mut leview = look.start(&[files.path("a.mkv")]);
        pause(&leview, look);
        go(&leview, "timeline");
        leview.press("{pagedown}").unwrap();
        for _ in 0..30 {
            leview.press("{right}").unwrap();
        }
        wait(&leview, "two minutes", || {
            Some(number(&leview, "timeline")? > 120.0)
        });
        sleep(Duration::from_secs(2));
        leview.restart(&[files.path("a.mkv")]).unwrap();
        leview.find("resume").unwrap();
        leview.press(" ").unwrap();
        push(&leview, "resume");
        wait(&leview, "the place of before", || {
            Some(number(&leview, "timeline")? > 120.0)
        });
    }
}

/// 5 and 7. Trim a video and a song, looking at the part first, and cancel once.
#[test]
fn a_video_and_a_song_are_trimmed() {
    for look in LOOKS {
        for (sample, name) in [
            ("video/keyframes-10s.mp4", "a.mp4"),
            ("bench/song/Marea baja.mp3", "a.mp3"),
        ] {
            let files = Files::of(&[(sample, name)]);
            let before = files.bytes(name);
            let leview = look.start(&[files.path(name)]);
            pause(&leview, look);
            wait_until_enabled(&leview, "edit");
            push(&leview, "edit");
            wait_until_enabled(&leview, "trim-start-here");
            go(&leview, "trim-end");
            leview.press("{left}{left}{left}").unwrap();
            wait_until_enabled(&leview, "undo");
            push(&leview, "trim-play");
            sleep(Duration::from_secs(1));
            // To the dialog and back.
            leview.press("{ctrl}s").unwrap();
            leview.find("save-name").unwrap();
            push(&leview, "dialog-cancel");
            wait(&leview, "the editor", || Some(!has(&leview, "save-name")));
            assert_eq!(files.count(), 1);
            push(&leview, "edit-save");
            leview.find("save-name").unwrap();
            push(&leview, "dialog-accept");
            let (stem, extension) = name.split_once('.').unwrap();
            let trimmed = look.says("recortado", "trimmed");
            wait_for_title(&leview, &format!("{stem} ({trimmed}).{extension}"));
            assert!(files.bytes(name) == before);
            assert_eq!(files.count(), 2);
        }
    }
}

/// 6. Listen to a folder where one song cannot be played.
#[test]
fn a_folder_is_listened_to() {
    for look in LOOKS {
        let files = Files::of(&[
            ("music/01 Costa sur.mp3", "1.mp3"),
            ("image/not-an-image.jpg", "2.mp3"),
            ("music/02 Sal en las ventanas.flac", "3.flac"),
            ("music/03 Bruma.ogg", "4.ogg"),
        ]);
        let leview = look.start(&[files.path("1.mp3")]);
        pause(&leview, look);
        wait_until_enabled(&leview, "next");
        push(&leview, "next");
        // The second one is not a song.
        wait_for_title(&leview, "3.flac");
        push(&leview, "show-queue");
        leview.find("queue").unwrap();
        for button in ["shuffle", "repeat"] {
            push(&leview, button);
        }
        push(&leview, "show-queue");
        wait(&leview, "no queue", || Some(!has(&leview, "queue")));
    }
}

/// 8. Many files at once.
#[test]
fn many_files_are_asked_about() {
    for look in LOOKS {
        let names: Vec<_> = (1..=11).map(|place| format!("{place}.png")).collect();
        let files: Vec<_> = names
            .iter()
            .map(|name| ("image/sample.png", name.as_str()))
            .collect();
        let files = Files::of(&files);
        let paths: Vec<_> = names.iter().map(|name| files.path(name)).collect();
        let leview = look.start(&paths);
        leview.find("dialog").unwrap();
        assert_eq!(leview.window_count().unwrap(), 1);
        push(&leview, "dialog-accept");
        wait(&leview, "eleven windows", || {
            Some(leview.window_count().ok()? == 11)
        });
    }
}

/// 9, up to the button that opens Windows Settings. The offer of the first start has interface tests in `leview`: Leview only
/// makes it once it is installed.
#[test]
fn the_default_application_is_in_the_settings() {
    for look in LOOKS {
        let leview = look.start(&[]);
        push(&leview, "settings");
        let title = look.says("Configuración - Leview", "Settings - Leview");
        let settings = leview.titled(title).unwrap();
        leview.find_in(&settings, "theme-dark").unwrap();
        go_in(&leview, &settings, "{tab}", "default-open");
    }
}

/// 4 again. The controls of a video that plays are hidden after a while, and Tab brings them back: otherwise nobody knows
/// what has the focus.
#[test]
fn the_focus_is_seen_over_a_video_that_plays() {
    for look in LOOKS {
        let files = Files::of(&[("video/long.mkv", "a.mkv")]);
        let leview = look.start(&[files.path("a.mkv")]);
        wait(&leview, "playback", || {
            Some(number(&leview, "timeline")? > 1.0)
        });
        leview.hover_at("video", [0.5, 0.4]).unwrap();
        sleep(Duration::from_millis(4_500));
        let window = leview.window().unwrap();
        let hidden = Picture::of(&window).unwrap();
        // The first one brings the controls back.
        leview.press("{tab}").unwrap();
        sleep(Duration::from_millis(500));
        // One that does not have the focus, or its ring would count.
        let other = match id(&leview.focused().unwrap()).as_str() {
            "play" => "mute",
            _ => "play",
        };
        let icon = new_ring(&window, &leview.find(other).unwrap(), &hidden).unwrap();
        assert!(icon >= ICON, "{icon} pixels of the icon of {other}");
        // From here on the icons are already there, and only the ring is new.
        for _ in 0..3 {
            let visible = Picture::of(&window).unwrap();
            let last = id(&leview.focused().unwrap());
            leview.press("{tab}").unwrap();
            sleep(Duration::from_millis(500));
            let part = leview.focused().unwrap();
            assert_ne!(id(&part), last);
            let ring = new_ring(&window, &part, &visible).unwrap();
            assert!(ring >= LEAST, "{ring} pixels around {}", id(&part));
        }
    }
}

/// 4 again: with the controls hidden, going back shows them too, and so does a key that presses what has the focus.
#[test]
fn a_key_shows_the_hidden_controls_of_a_video() {
    for look in LOOKS {
        let files = Files::of(&[("video/long.mkv", "a.mkv")]);
        let leview = look.start(&[files.path("a.mkv")]);
        wait(&leview, "playback", || {
            Some(number(&leview, "timeline")? > 1.0)
        });
        let window = leview.window().unwrap();
        let hide = || {
            leview.hover_at("video", [0.5, 0.4]).unwrap();
            sleep(Duration::from_millis(4_500));
            Picture::of(&window).unwrap()
        };
        let sound = [
            look.says("Silenciar", "Mute"),
            look.says("Activar el sonido", "Unmute"),
        ];
        let is_muted = || name(&leview, "mute").unwrap() == sound[1];
        // Without volume it is already silent.
        leview.press("{up}").unwrap();
        wait(&leview, "some volume", || {
            Some(number(&leview, "volume")? > 0.0)
        });
        go(&leview, "mute");
        for key in [" ", "{enter}"] {
            let was_muted = is_muted();
            let hidden = hide();
            assert_eq!(id(&leview.focused().unwrap()), "mute");
            leview.press(key).unwrap();
            wait(&leview, "the button", || Some(is_muted() != was_muted));
            sleep(Duration::from_millis(400));
            for part in ["play", "mute"] {
                let seen = new_ring(&window, &leview.find(part).unwrap(), &hidden).unwrap();
                let least = if part == "mute" { LEAST } else { ICON };
                assert!(seen >= least, "{key:?}: {seen} pixels of {part}");
            }
        }
        let hidden = hide();
        leview.press("{shift}({tab})").unwrap();
        sleep(Duration::from_millis(500));
        let part = leview.focused().unwrap();
        assert_ne!(id(&part), "mute");
        let ring = new_ring(&window, &part, &hidden).unwrap();
        assert!(ring >= LEAST, "{ring} pixels around {}", id(&part));
    }
}

/// 10, up to the installer: with edits, the update asks first, and "Later" goes back to them. What is installed is in
/// `updates.rs`.
#[test]
fn an_update_asks_about_the_edits() {
    for look in LOOKS {
        let files = Files::of(&[("image/chart.png", "a.png"), ("image/sample.png", "b.png")]);
        let installer = files.path("Leview-update-trial-9.0.0-setup.exe");
        fs::write(&installer, vec![7; 200_000]).unwrap();
        let server = UpdateServer::start(&installer, Case::Good).unwrap();
        let settings = look
            .settings(r#","default_app_offer_done":true"#)
            .replace("\"update_check\":false", "\"update_check\":true");
        let both = [files.path("a.png"), files.path("b.png")];
        let leview = Leview::start_for_updates(&both, &settings, &server).unwrap();
        let edited = leview.titled("a.png - Leview").unwrap();
        edited.set_focus().unwrap();
        leview
            .wait_for("a file that can be edited", || {
                let edit = leview.find_in(&edited, "edit").ok()?;
                edit.is_enabled().ok()?.then_some(())
            })
            .unwrap();
        leview.press("e").unwrap();
        leview.find_in(&edited, "crop-frame").unwrap();
        push(&leview, "tool-rotate");
        push(&leview, "turn-right");
        wait_until_enabled(&leview, "undo");

        let other = leview.titled("b.png - Leview").unwrap();
        other.set_focus().unwrap();
        leview.find_in(&other, "update-accept").unwrap();
        push(&leview, "update-accept");
        leview.find_in(&edited, "update-later").unwrap();
        // It comes to the front by itself.
        go(&leview, "dialog-accept");
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/flows");
        fs::create_dir_all(&folder).unwrap();
        let picture = folder.join(format!("update-question-{}.png", look.language));
        leview.screenshot().unwrap().save(&picture).unwrap();
        push(&leview, "update-later");
        wait(&leview, "the editor", || Some(!has(&leview, "dialog")));
        leview.find_in(&edited, "turn-right").unwrap();
    }
}
