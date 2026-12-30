//! Jumps to another point of a video or a song, with the keyboard and with the timeline (FR-21, FR-22): where each one ends,
//! and whether it plays then. The worker waits for what mpv says of each jump, so many of them in a row are asked for too.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use leview_e2e::Leview;
use uiautomation::patterns::UIRangeValuePattern;

struct Sample {
    file: &'static str,
    seconds: f64,
}

/// Pictures apart from each other, one per second, many per second, and a song.
const SAMPLES: [Sample; 4] = [
    Sample {
        file: "video/keyframes-10s.mp4",
        seconds: 60.0,
    },
    Sample {
        file: "video/long.mkv",
        seconds: 3900.0,
    },
    Sample {
        file: "bench/1080p60.mp4",
        seconds: 0.0,
    },
    Sample {
        file: "bench/song/Marea baja.mp3",
        seconds: 150.0,
    },
];

/// How far from its point a jump can be seen: the frames of `long.mkv` last a second.
const NEAR: f64 = 1.1;

fn start(sample: &Sample) -> Leview {
    let file: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .join(sample.file);
    let settings = r#"{"version":1,"background":false,"volume":0,"language":"en","update_check":false,"default_app_offer_done":true}"#;
    Leview::start_with_settings(&[file], settings).unwrap()
}

fn slider(leview: &Leview) -> Option<UIRangeValuePattern> {
    leview.find("timeline").ok()?.get_pattern().ok()
}

fn now(leview: &Leview) -> f64 {
    slider(leview).unwrap().get_value().unwrap()
}

fn length(leview: &Leview) -> f64 {
    slider(leview).unwrap().get_maximum().unwrap()
}

fn button(leview: &Leview) -> String {
    let window = leview.window().unwrap();
    let parts = leview.parts_of_window(&window).unwrap();
    let ids = ["play", "play-again"];
    let of_playback = |id: String| ids.contains(&id.as_str());
    let names: Vec<_> = parts
        .iter()
        .filter(|part| part.get_automation_id().is_ok_and(of_playback))
        .map(|part| part.get_name().unwrap_or_default())
        .collect();
    names.join(" + ")
}

/// It goes there, and nothing takes it to another point later.
#[track_caller]
fn is_paused_at(leview: &Leview, point: f64, what: &str) {
    let arrived = leview.wait_for(what, || ((now(leview) - point).abs() < NEAR).then_some(()));
    assert!(
        arrived.is_ok(),
        "{what}: at {} and not {point}",
        now(leview)
    );
    let at = now(leview);
    sleep(Duration::from_millis(1_500));
    assert!((now(leview) - point).abs() < NEAR, "{what}: it moved away");
    assert!((now(leview) - at).abs() < 0.3, "{what}: it plays");
    assert_eq!(button(leview), "Play", "{what}");
}

/// It plays from about there.
#[track_caller]
fn plays_after(leview: &Leview, point: f64, what: &str) {
    sleep(Duration::from_millis(1_500));
    let first = now(leview);
    assert!(
        (point - NEAR..point + 8.0).contains(&first),
        "{what}: at {first} and not {point}"
    );
    sleep(Duration::from_millis(2_500));
    let second = now(leview);
    assert!(
        (0.9..5.0).contains(&(second - first)),
        "{what}: from {first} to {second}"
    );
    assert_eq!(button(leview), "Pause", "{what}");
}

/// Many keys without waiting for each one.
fn press_all(leview: &Leview, key: &str, times: usize) {
    leview.press(&key.repeat(times)).unwrap();
}

#[test]
fn jumps_end_where_they_were_asked_and_change_nothing_else() {
    for sample in &SAMPLES {
        println!("{}", sample.file);
        let leview = start(sample);
        // Just after opening.
        leview
            .wait_for("the timeline", || (length(&leview) > 1.0).then_some(()))
            .unwrap();
        press_all(&leview, "{right}", 2);
        plays_after(&leview, 10.0, "just after opening");
        let long = length(&leview);
        if sample.seconds > 0.0 {
            assert!((long - sample.seconds).abs() < 0.5, "{long}");
        }

        // Playing.
        let at = now(&leview);
        press_all(&leview, "{right}", 1);
        plays_after(&leview, at + 5.0, "once");
        press_all(&leview, "{left}", 30);
        plays_after(&leview, 0.0, "to the start");
        press_all(&leview, "{right}{left}", 10);
        plays_after(&leview, 4.0, "to and fro");

        // Paused. A click on the timeline leaves Space as it was.
        leview.click("timeline").unwrap();
        plays_after(&leview, long / 2.0, "a click on the timeline");
        leview.press(" ").unwrap();
        leview
            .wait_for("a pause", || (button(&leview) == "Play").then_some(()))
            .unwrap();
        slider(&leview).unwrap().set_value(5.0).unwrap();
        is_paused_at(&leview, 5.0, "the timeline, paused");
        press_all(&leview, "{right}", 1);
        is_paused_at(&leview, 10.0, "right, paused");
        press_all(&leview, "{right}", 2);
        is_paused_at(&leview, 20.0, "twice, paused");
        press_all(&leview, "{left}", 3);
        is_paused_at(&leview, 5.0, "back, paused");
        for point in [3.0, 12.0, 7.0, 15.0, 9.0] {
            slider(&leview).unwrap().set_value(point).unwrap();
        }
        is_paused_at(&leview, 9.0, "several points of the timeline");

        // To the end and back.
        leview.find("timeline").unwrap().set_focus().unwrap();
        for (key, point) in [("{left}", long - 5.0), ("{home}", 0.0)] {
            leview.press("{end}").unwrap();
            sleep(Duration::from_millis(1_500));
            assert!(long - now(&leview) < NEAR, "at {} of {long}", now(&leview));
            leview.press(key).unwrap();
            is_paused_at(&leview, point, &format!("the end and {key}, paused"));
        }
        // Without time to arrive.
        leview.press("{end}{left}").unwrap();
        is_paused_at(&leview, long - 5.0, "the end and back at once, paused");

        // The same while it plays.
        leview.press("{home}").unwrap();
        is_paused_at(&leview, 0.0, "the start");
        // Space is of the control that has the focus.
        leview.invoke("play").unwrap();
        plays_after(&leview, 0.0, "from the start");
        leview.find("timeline").unwrap().set_focus().unwrap();
        leview.press("{end}").unwrap();
        leview
            .wait_for("the end", || (button(&leview) != "Pause").then_some(()))
            .unwrap();
        println!("  at the end: {:?}", button(&leview));
        leview.press("{home}").unwrap();
        plays_after(&leview, 0.0, "the end and the start, playing");
    }
}
