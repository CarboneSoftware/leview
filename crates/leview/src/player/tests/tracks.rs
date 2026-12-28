//! The menus of the tracks and of the speed.

use leview_core::ipc::{TrackKind, WidePath};

use super::*;
use crate::numbers::Numbers;

fn track(kind: TrackKind, id: i64, language: &str) -> Track {
    Track {
        id,
        kind,
        language: Some(language.to_owned()),
        title: None,
        codec: None,
        channels: None,
        external: false,
        selected: false,
    }
}

/// Two sounds, the first one on, and two subtitles, one of them of another file.
fn film() -> Vec<Track> {
    let sound = |id, language, channels, selected| Track {
        channels: Some(channels),
        selected,
        ..track(TrackKind::Audio, id, language)
    };
    vec![
        sound(1, "eng", 6, true),
        sound(2, "spa", 2, false),
        track(TrackKind::Subtitle, 1, "eng"),
        Track {
            external: true,
            ..track(TrackKind::Subtitle, 2, "spa")
        },
    ]
}

fn playing_film(cx: &mut TestAppContext) -> Video {
    let players = start(cx);
    let mut video = open(&players, cx);
    video.load_with(Some(10 * MINUTE), film());
    video.told();
    video
}

impl Video {
    /// The names of what can be chosen in the menu that is open, and whether each one is the one in use.
    fn choices(&mut self) -> Vec<(String, bool)> {
        let tree = accessibility_tree(&mut self.cx);
        let nodes = tree["nodes"].as_object().unwrap().values();
        let mut choices: Vec<_> = nodes
            .filter(|node| node["aria"]["role"] == "MenuItemRadio")
            .map(|node| {
                let aria = &node["aria"];
                let name = aria["label"].as_str().unwrap().to_owned();
                (name, aria["toggled"] == "True")
            })
            .collect();
        choices.sort();
        choices
    }

    fn chosen(&mut self) -> Vec<String> {
        let chosen = self.choices().into_iter().filter(|(_, chosen)| *chosen);
        chosen.map(|(name, _)| name).collect()
    }
}

/// FR-25/AC-1 and AC-2.
#[gpui::test]
fn the_tracks_are_listed_by_name_and_chosen(cx: &mut TestAppContext) {
    let mut video = playing_film(cx);
    video.click("tracks");
    let names: Vec<_> = video.choices().into_iter().map(|(name, _)| name).collect();
    assert_eq!(
        names,
        [
            "English",
            "English · 5.1",
            "None",
            "Spanish (from file)",
            "Spanish · Stereo"
        ]
    );
    assert_eq!(video.chosen(), ["English · 5.1", "None"]);
    assert!(!video.sees("subtitle-later"), "there is nothing to move");

    video.click("audio-2");
    assert_eq!(video.told(), [MediaCommand::AudioTrack { track: Some(2) }]);
    assert!(!video.sees("menu"));
    video.click("tracks");
    assert_eq!(video.chosen(), ["None", "Spanish · Stereo"]);

    // With subtitles on, they go above the bar.
    video.click("subtitle-2");
    assert_eq!(
        video.told(),
        [
            MediaCommand::SubtitleTrack { track: Some(2) },
            MediaCommand::SubtitleRoom { percent: 11 }
        ]
    );
    video.click("tracks");
    video.click("subtitle-none");
    assert_eq!(video.told(), [MediaCommand::SubtitleTrack { track: None }]);

    // What the worker says is what counts: this one has no decoder.
    let mut tracks = film();
    tracks[0].selected = false;
    video.event(MediaEvent::Tracks { tracks });
    video.event(MediaEvent::Warning {
        sound_unsupported: true,
    });
    assert!(video.sees("notice"));
    video.click("tracks");
    assert_eq!(video.chosen(), ["None"]);
    video.click("audio-2");
    video.event(MediaEvent::Tracks { tracks: film() });
    assert!(!video.sees("notice"), "another one is heard");
}

#[gpui::test]
fn the_texts_of_a_file_do_not_disturb_the_menu(cx: &mut TestAppContext) {
    let players = start(cx);
    let mut video = open(&players, cx);
    let titled = |id, title: &str| Track {
        title: Some(title.to_owned()),
        ..track(TrackKind::Subtitle, id, "en\u{202E}g\n")
    };
    let hostile = || {
        vec![
            titled(1, "One\r\ntwo \u{202E}three"),
            titled(2, &"a".repeat(10_000)),
        ]
    };
    let shown = ["None".to_owned(), "English · One two three".to_owned()];
    let long = format!("English · {}", "a".repeat(200));
    video.load_with(Some(MINUTE), hostile());
    video.click("tracks");
    for _ in 0..2 {
        let names: Vec<_> = video.choices().into_iter().map(|(name, _)| name).collect();
        assert_eq!(names.len(), 3);
        assert!(shown.iter().chain([&long]).all(|name| names.contains(name)));
        // The same when they come later.
        video.event(MediaEvent::Tracks { tracks: hostile() });
    }

    let tracks = (1..=5_000).map(|id| titled(id, "a")).collect();
    video.event(MediaEvent::Tracks { tracks });
    assert_eq!(video.choices().len(), 1 + 256);
}

/// FR-25/AC-5.
#[gpui::test]
fn the_delay_goes_by_steps_with_the_menu_open(cx: &mut TestAppContext) {
    let mut video = playing_film(cx);
    video.click("tracks");
    video.click("subtitle-1");
    video.told();
    video.click("tracks");
    assert_announced(&mut video.cx, "Status", "Subtitle delay: 0 s");
    for ms in [100, 200] {
        video.click("subtitle-later");
        assert_eq!(video.told(), [MediaCommand::SubtitleDelay { ms }]);
    }
    assert_announced(&mut video.cx, "Status", "Subtitle delay: +0.2 s");
    for ms in [100, 0, -100] {
        video.click("subtitle-earlier");
        assert_eq!(video.told(), [MediaCommand::SubtitleDelay { ms }]);
    }
    cx.update(|cx| cx.set_global(Numbers::named("es-AR")));
    video.click("subtitle-earlier");
    assert_announced(&mut video.cx, "Status", "Subtitle delay: -0,2 s");
    video.told();

    // A press outside only closes it.
    let picture = point(px(300.0), px(300.0));
    video.cx.simulate_click(picture, Modifiers::default());
    assert!(!video.sees("menu"));
    assert_eq!(video.told(), []);
}

/// FR-25/AC-4.
#[gpui::test]
fn a_file_of_subtitles_goes_to_the_worker_and_its_failure_is_said(cx: &mut TestAppContext) {
    let mut video = playing_film(cx);
    video.click("tracks");
    video.click("subtitle-load");
    assert!(video.cx.did_prompt_for_paths());
    let path = PathBuf::from(r"C:\other.srt");
    let answer = path.clone();
    video
        .cx
        .simulate_path_prompt_response(move |_| Some(vec![answer]));
    assert_eq!(
        video.told(),
        [MediaCommand::AddSubtitle {
            path: WidePath::from(path.as_path())
        }]
    );
    video.say(News::NotAdded);
    let text = "That file of subtitles can’t be opened. Leview reads SRT, ASS, SSA, VTT.";
    assert_announced(&mut video.cx, "Status", text);

    let mut tracks = film();
    tracks.push(Track {
        external: true,
        selected: true,
        ..track(TrackKind::Subtitle, 3, "fra")
    });
    video.event(MediaEvent::Tracks { tracks });
    assert!(!video.sees("notice"));
    video.click("tracks");
    assert_eq!(video.chosen(), ["English · 5.1", "French (from file)"]);

    // Nobody chose anything.
    video.told();
    video.click("subtitle-load");
    video.cx.simulate_path_prompt_response(|_| None);
    assert_eq!(video.told(), []);
}

/// P15/AC-1.
#[gpui::test]
fn the_controls_stay_with_a_menu_and_give_the_subtitles_their_place_back(cx: &mut TestAppContext) {
    let mut video = playing_film(cx);
    video.click("tracks");
    video.click("subtitle-1");
    video.told();
    for menu in ["tracks", "speed"] {
        video.click(menu);
        video.wait(10_000);
        assert!(!video.is_hidden() && video.sees("menu"), "{menu}");
        // It is over the bar, all of it in the window.
        let [menu, bar] = ["menu", "player-bar"].map(|id| video.cx.debug_bounds(id).unwrap());
        assert_eq!(menu.bottom(), bar.top() - px(space::S8));
        assert!(menu.right() <= bar.right() - px(space::S12));
        press(&mut video.cx, "escape");
        assert!(!video.sees("menu"));
    }
    video.wait(3_100);
    assert!(video.is_hidden());
    assert_eq!(video.told(), [MediaCommand::SubtitleRoom { percent: 0 }]);
    press(&mut video.cx, "right");
    assert!(
        video
            .told()
            .contains(&MediaCommand::SubtitleRoom { percent: 11 })
    );
}

#[gpui::test]
fn many_tracks_scroll_in_the_smallest_window(cx: &mut TestAppContext) {
    let players = start(cx);
    let mut video = open(&players, cx);
    let tracks = (1..=40).map(|id| track(TrackKind::Subtitle, id, "eng"));
    video.load_with(Some(MINUTE), tracks.collect());
    video.cx.simulate_resize(size(px(420.0), px(480.0)));
    video.click("tracks");
    let menu = video.cx.debug_bounds("menu").unwrap();
    assert!(menu.top() >= px(sizes::TITLE_BAR) && menu.left() >= px(0.0));
    assert!(video.sees("scroll-bar"));
    press(&mut video.cx, "end");
    video.cx.run_until_parked();
    let last = video.cx.debug_bounds("subtitle-load").unwrap();
    assert!(last.bottom() <= menu.bottom() && last.top() >= menu.top());
    assert_eq!(focused(&mut video.cx), "Load from file…");
}

/// FR-26/AC-1 and AC-2.
#[gpui::test]
fn the_speed_belongs_to_the_window_and_is_shown(cx: &mut TestAppContext) {
    let players = start(cx);
    let mut video = open(&players, cx);
    video.load(Some(10 * MINUTE));
    video.told();
    video.click("speed");
    let names: Vec<_> = video.choices().into_iter().map(|(name, _)| name).collect();
    assert_eq!(
        names,
        [
            "0.25x", "0.5x", "0.75x", "1.25x", "1.5x", "1.75x", "1x", "2x"
        ]
    );
    assert_eq!(video.chosen(), ["1x"]);
    video.click("speed-1.5");
    assert_eq!(video.told(), [MediaCommand::Speed { value: 1.5 }]);
    assert_announced(&mut video.cx, "Button", "Speed: 1.5x");

    let mut other = open(&players, cx);
    let told = other.told();
    assert!(
        !told
            .iter()
            .any(|command| matches!(command, MediaCommand::Speed { .. })),
        "{told:?}"
    );
    assert_announced(&mut other.cx, "Button", "Speed");
}

#[gpui::test]
fn the_speed_is_chosen_with_the_keyboard(cx: &mut TestAppContext) {
    let mut video = playing(cx);
    while focused(&mut video.cx) != "Speed" {
        press(&mut video.cx, "tab");
    }
    press(&mut video.cx, "enter");
    assert_eq!(focused(&mut video.cx), "1x");
    press(&mut video.cx, "down down");
    assert_eq!(focused(&mut video.cx), "1.5x");
    assert_eq!(video.told(), [], "the arrows are for the menu");
    press(&mut video.cx, "enter");
    assert_eq!(video.told(), [MediaCommand::Speed { value: 1.5 }]);
    assert_eq!(focused(&mut video.cx), "Speed: 1.5x");
    press(&mut video.cx, "space");
    assert_eq!(focused(&mut video.cx), "1.5x");
    press(&mut video.cx, "escape");
    assert_eq!(focused(&mut video.cx), "Speed: 1.5x");
    assert!(!video.sees("menu"));
}

#[gpui::test]
fn in_a_narrow_window_more_has_the_speed(cx: &mut TestAppContext) {
    let players = start(cx);
    let mut video = open(&players, cx);
    video.load_with(Some(10 * 60 * MINUTE), film());
    video.told();
    video.click("more");
    assert!(!video.sees("more-speed"), "it is in the bar");
    press(&mut video.cx, "escape");
    video.cx.simulate_resize(size(px(420.0), px(480.0)));
    assert!(!video.sees("speed"));
    video.click("more");
    video.click("more-speed");
    assert!(video.sees("speed-2"));
    let menu = video.cx.debug_bounds("menu").unwrap();
    assert!(menu.left() >= px(0.0) && menu.right() <= px(420.0));
    video.click("speed-2");
    assert_eq!(video.told(), [MediaCommand::Speed { value: 2.0 }]);

    for (width, both) in [(420.0, false), (480.0, true)] {
        video.cx.simulate_resize(size(px(width), px(480.0)));
        assert_eq!(video.sees("second-time"), both, "at {width}");
        let [elapsed, speed, last] =
            ["elapsed", "speed", "full-screen"].map(|id| video.cx.debug_bounds(id).unwrap());
        assert!(elapsed.right() <= speed.left(), "at {width}");
        assert!(last.right() <= px(width), "at {width}: {last:?}");
    }
}
