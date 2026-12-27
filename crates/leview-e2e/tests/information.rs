//! The information panel with the real workers and the real FFprobe. The files are those of `cargo xtask fixtures`,
//! with invented devices and places. No test presses the command that opens the map, because it would open the browser
//! of the user.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;

use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;
use std::{env, fs};

use common::expected;
use leview_e2e::Leview;
use uiautomation::patterns::UIValuePattern;

/// P08/AC-1.
const APPEARS: u64 = 100_000;

fn sample(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .join(name)
        .canonicalize()
        .unwrap();
    PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\"))
}

/// A window where all the details of a sample are seen: those further down than its bottom are not in the tree.
fn make_tall(leview: &Leview) {
    leview.resize(1_100.0, 1_000.0).unwrap();
}

/// A copy of a sample alone in a folder, removed at the end, so that no other song comes after it.
struct Alone(PathBuf);

impl Alone {
    fn with(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("leview-e2e-info-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::copy(sample(&format!("info/{name}")), folder.join(name)).unwrap();
        Self(folder)
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Waits until a detail says this, whatever its name in the language of Windows is.
#[track_caller]
fn wait_for_detail(leview: &Leview, id: &str, value: &str) {
    let end = format!(": {value}");
    let said = leview.wait_for(&format!("{id} with {value}"), || {
        let said = leview.find(id).ok()?.get_name().ok()?;
        said.ends_with(&end).then_some(())
    });
    said.unwrap();
}

#[track_caller]
fn wait_until_gone(leview: &Leview, id: &str) {
    let gone = leview.wait_for(&format!("no {id}"), || {
        let parts = leview.parts_of_window(&leview.window().ok()?).ok()?;
        let is_there = parts
            .iter()
            .any(|part| part.get_automation_id().is_ok_and(|other| other == id));
        (!is_there).then_some(())
    });
    gone.unwrap();
}

/// FR-10/AC-1 to AC-4, FR-05/AC-5 and P08/AC-4.
#[test]
fn an_image_says_what_is_known_of_it() {
    let leview = Leview::start(&[sample("info/photo.jpg")]).unwrap();
    leview.find("image").unwrap();
    leview.press("i").unwrap();
    for (id, value) in [
        ("info-name", "photo.jpg"),
        ("info-format", "JPEG"),
        ("info-colour-depth", "24 bits"),
        ("info-camera", "Aurora X100"),
        ("info-lens", "Aurora 35mm F2"),
        ("info-aperture", "f/5.6"),
        ("info-exposure", "1/60 s"),
        ("info-iso", "400"),
        ("info-focal-length", "35 mm"),
    ] {
        wait_for_detail(&leview, id, value);
    }
    for id in [
        "info-folder",
        "info-size",
        "info-dimensions",
        "info-created",
        "info-modified",
        "info-taken",
    ] {
        leview.find(id).unwrap();
    }
    leview.find("info-coordinates").unwrap();
    let map = leview.find("info-map").unwrap();
    assert_eq!(
        map.get_name().unwrap(),
        expected("Ver en un mapa", "See on a map")
    );
    drop(leview);

    let leview = Leview::start(&[sample("info/pages.tif")]).unwrap();
    leview.find("image").unwrap();
    leview.press("i").unwrap();
    let pages = expected("3 (se muestra la primera)", "3 (showing the first)");
    wait_for_detail(&leview, "info-pages", pages);
    drop(leview);

    let leview = Leview::start(&[sample("info/impossible-position.jpg")]).unwrap();
    leview.find("image").unwrap();
    leview.press("i").unwrap();
    wait_for_detail(&leview, "info-camera", "Aurora X100");
    wait_until_gone(&leview, "info-coordinates");
    wait_until_gone(&leview, "info-map");
}

/// FR-10/AC-4: the rest of the details are seen when they are asked for.
#[test]
fn the_rest_of_the_details_open_and_close() {
    let leview = Leview::start(&[sample("info/texts.png")]).unwrap();
    leview.find("image").unwrap();
    leview.press("i").unwrap();
    leview.find("info-all").unwrap();
    leview.click("info-all").unwrap();
    wait_for_detail(&leview, "info-all-1", "Ana Ñandú");
    leview.click("info-all").unwrap();
    wait_until_gone(&leview, "info-all-1");
}

/// FR-10/AC-5.
#[test]
fn the_panel_stays_open_from_a_file_to_another() {
    let leview = Leview::start(&[sample("folder-mixed/a.jpg")]).unwrap();
    leview.find("image").unwrap();
    leview.press("i").unwrap();
    wait_for_detail(&leview, "info-name", "a.jpg");
    for (key, name) in [("{PageDown}", "b.mp4"), ("{PageUp}", "a.jpg")] {
        leview.press(key).unwrap();
        wait_for_detail(&leview, "info-name", name);
    }
    leview.press("i").unwrap();
    wait_until_gone(&leview, "info-panel");
}

/// FR-28.
#[test]
fn a_video_says_its_tracks_and_goes_on_playing() {
    let leview = Leview::start(&[sample("info/tracks.mkv")]).unwrap();
    leview.find("timeline").unwrap();
    make_tall(&leview);
    leview.press("i").unwrap();
    for (id, value) in [
        ("info-container", "Matroska (MKV)"),
        ("info-video-codec", "H.264"),
        ("info-audio-1-codec", "AC-3"),
        ("info-audio-1-channels", "5.1"),
        ("info-audio-2-codec", "AAC"),
        ("info-subtitles-1", "SubRip"),
        ("info-subtitles-2", "ASS"),
    ] {
        wait_for_detail(&leview, id, value);
    }
    drop(leview);

    let leview = Leview::start(&[sample("info/phone.mov")]).unwrap();
    leview.find("timeline").unwrap();
    let position = || {
        let timeline = leview.find("timeline").unwrap();
        let value = timeline.get_pattern::<UIValuePattern>().unwrap();
        value.get_value().unwrap()
    };
    let before = position();
    leview.press("i").unwrap();
    wait_for_detail(&leview, "info-device", "Aurora Phone-3");
    leview.find("info-map").unwrap();
    let moved = leview.wait_for("the video goes on", || (position() != before).then_some(()));
    moved.unwrap();
}

/// A click on a value leaves the keyboard on it, and the keys that a value does not use are still those of the file.
#[test]
fn the_keys_of_the_file_go_on_after_a_click_on_a_value() {
    let (pause, play) = (expected("Pausa", "Pause"), expected("Reproducir", "Play"));
    let press_value = |leview: &Leview, id: &str| {
        leview.click_at(id, [0.5, 0.5]).unwrap();
        let focused = leview.focused().unwrap().get_automation_id();
        assert_eq!(focused.unwrap(), id);
    };
    let wait_for_play = |leview: &Leview, name: &str| {
        let named = leview.wait_for(name, || {
            (leview.find("play").ok()?.get_name().ok()? == name).then_some(())
        });
        named.unwrap();
    };
    let seconds = |leview: &Leview| {
        let timeline = leview.find("timeline").unwrap();
        let value = timeline.get_pattern::<UIValuePattern>().unwrap();
        let value = value.get_value().unwrap();
        value
            .split(':')
            .fold(0, |all, part| all * 60 + part.parse::<u32>().unwrap())
    };
    for (file, value) in [
        ("video/long.mkv", "info-container"),
        ("bench/song/Marea baja.mp3", "info-duration"),
    ] {
        let leview = Leview::start(&[sample(file)]).unwrap();
        leview.find("timeline").unwrap();
        leview.press("i").unwrap();
        leview.find(value).unwrap();
        press_value(&leview, value);
        wait_for_play(&leview, pause);
        leview.press(" ").unwrap();
        wait_for_play(&leview, play);
        let before = seconds(&leview);
        leview.press("{Right}").unwrap();
        let moved = leview.wait_for("5 s later", || {
            (seconds(&leview) >= before + 4).then_some(())
        });
        moved.unwrap();
        leview.press("{Left}").unwrap();
        let moved = leview.wait_for("5 s earlier", || {
            (seconds(&leview) <= before + 1).then_some(())
        });
        moved.unwrap();
        // This one is of the values.
        leview.press("{Home}").unwrap();
        let focused = leview.focused().unwrap().get_automation_id();
        assert_eq!(focused.unwrap(), "info-name");
        leview.press(" ").unwrap();
        wait_for_play(&leview, pause);
    }

    let leview = Leview::start(&[sample("info/photo.jpg")]).unwrap();
    leview.find("image").unwrap();
    leview.press("i").unwrap();
    leview.find("info-camera").unwrap();
    for (key, name) in [("{Right}", "plain.jpg"), ("{Left}", "photo.jpg")] {
        press_value(&leview, "info-format");
        leview.press(key).unwrap();
        wait_for_detail(&leview, "info-name", name);
        leview.find("info-format").unwrap();
    }
}

/// FR-36, and there is only one panel at a time.
#[test]
fn a_song_says_its_tags() {
    let song = Alone::with("tagged.mp3");
    let leview = Leview::start(&[song.0.join("tagged.mp3")]).unwrap();
    leview.find("song-title").unwrap();
    make_tall(&leview);
    leview.toggle("show-queue").unwrap();
    leview.find("queue").unwrap();
    leview.press("i").unwrap();
    wait_until_gone(&leview, "queue");
    for (id, value) in [
        ("info-format", "MP3"),
        ("info-bit-rate", "192 kb/s"),
        ("info-song-title", "Sal en las ventanas"),
        ("info-artist", "Los Faroles"),
        ("info-album", "Costa sur"),
        ("info-album-artist", "Varios"),
        ("info-track", "2/12"),
        ("info-year", "2019"),
        ("info-genre", "Folk"),
    ] {
        wait_for_detail(&leview, id, value);
    }
    leview.click("info-all").unwrap();
    wait_for_detail(&leview, "info-all-1", "Ana Ñandú");
}

/// P08/AC-1 and P08/AC-2.
#[test]
fn the_panel_appears_at_once_also_with_endless_texts() {
    let leview = Leview::start_optimised(&[sample("info/long-texts.jpg")]).unwrap();
    leview.find("image").unwrap();
    sleep(Duration::from_millis(500));
    let mut times = Vec::new();
    for round in 0..5 {
        leview.press("i").unwrap();
        let shown = leview.wait_for("the panel", || {
            leview.times_of("info_visible").ok()?.get(round).copied()
        });
        let asked = leview.times_of("input").unwrap()[round];
        times.push(shown.unwrap() - asked);
        leview.find("info-size").unwrap();
        leview.press("i").unwrap();
        wait_until_gone(&leview, "info-panel");
    }
    times.sort_unstable();
    println!("The panel appears in {times:?} µs");
    assert!(times[times.len() / 2] < APPEARS, "{times:?}");
}
