//! The moments of a video: the picture over its timeline, going on from where it was left, and its frames as images. The
//! film of an hour and a half has its time in two bars, so what is on screen and in the images is read from there.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::expected;
use image::RgbImage;
use leview_e2e::{Leview, Picture, SILENT};
use leview_win::process::children;
use leview_win::recycle::TrialFolder;
use leview_win::window::ask_to_end_session;
use serde_json::{Value, json};
use uiautomation::UIElement;
use uiautomation::inputs::get_screen_size;
use uiautomation::patterns::{
    UIExpandCollapsePattern, UIInvokePattern, UIRangeValuePattern, UISelectionItemPattern,
    UITogglePattern, UIValuePattern, UIWindowPattern,
};

/// The length of the film, and the seconds between its key pictures.
const FILM: u64 = 5_400;
const KEYS: u64 = 5;
const FILM_SIZE: [u32; 2] = [320, 180];
/// 43:10.
const LEFT: u64 = 2_590;

/// Copies of the samples of video in a folder of their own.
struct Films(TrialFolder);

impl Films {
    /// Each one is a sample and the name of its copy.
    fn of(files: &[(&str, &str)]) -> Self {
        let folder = TrialFolder::new("e2e-moments").unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures/video");
        for (sample, name) in files {
            fs::copy(samples.join(sample), folder.path().join(name)).unwrap();
        }
        Self(folder)
    }

    /// The long one alone.
    fn long() -> Self {
        Self::of(&[("long-90min.mkv", "Film.mkv")])
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(self.0.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

/// A folder where this user cannot make files, until its end.
struct Locked<'a>(&'a Path);

impl<'a> Locked<'a> {
    fn new(folder: &'a Path) -> Self {
        let user = format!("{}:(WD,AD)", std::env::var("USERNAME").unwrap());
        icacls(folder, &["/deny", &user]);
        let locked = Self(folder);
        assert!(fs::write(folder.join("trial"), "").is_err());
        locked
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        let user = std::env::var("USERNAME").unwrap();
        icacls(self.0, &["/remove:d", &user]);
    }
}

fn icacls(folder: &Path, args: &[&str]) {
    let output = Command::new("icacls.exe")
        .arg(folder)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// The second that the bars of a picture of the film say. They are 12 of its 180 rows each, and have 3 pixels for each
/// minute and 5 for each second of its 320, and one more.
fn second_in(size: [u32; 2], at: impl Fn(u32, u32) -> [u8; 3]) -> u64 {
    let [width, height] = size;
    let length = |row: u32| {
        let y = row * height / FILM_SIZE[1];
        // Both bars have much red and the background has little.
        let lit = (0..width).filter(|x| at(*x, y)[0] > 140).count();
        lit as f64 * f64::from(FILM_SIZE[0]) / f64::from(width) - 1.0
    };
    let (minutes, seconds) = (length(7) / 3.0, length(18) / 5.0);
    minutes.round() as u64 * 60 + seconds.round() as u64
}

fn second_of(image: &RgbImage) -> u64 {
    second_in([image.width(), image.height()], |x, y| {
        image.get_pixel(x, y).0
    })
}

fn open_image(path: &Path) -> RgbImage {
    image::open(path).unwrap().to_rgb8()
}

fn elapsed(leview: &Leview, window: &UIElement) -> Option<u64> {
    let timeline = leview.find_in(window, "timeline").ok()?;
    let text = timeline.get_pattern::<UIValuePattern>().ok()?;
    let text = text.get_value().ok()?;
    let clock = text.rsplit(' ').next()?;
    clock.split(':').try_fold(0, |total, part| {
        Some(total * 60 + part.parse::<u64>().ok()?)
    })
}

#[track_caller]
fn wait_for_name(leview: &Leview, window: &UIElement, id: &str, name: &str) {
    let named = leview.wait_for(&format!("{id} with the name {name}"), || {
        (leview.find_in(window, id).ok()?.get_name().ok()? == name).then_some(())
    });
    named.unwrap();
}

/// Whether it is there now, without waiting.
fn has(leview: &Leview, window: &UIElement, id: &str) -> bool {
    let parts = leview.parts_of_window(window).unwrap();
    parts
        .iter()
        .any(|part| part.get_automation_id().is_ok_and(|its| its == id))
}

fn invoke(leview: &Leview, window: &UIElement, id: &str) {
    let button = leview.find_in(window, id).unwrap();
    let button = button.get_pattern::<UIInvokePattern>().unwrap();
    button.invoke().unwrap();
}

/// Stops a video that plays and takes it to a second.
#[track_caller]
fn stop_at(leview: &Leview, window: &UIElement, second: u64) {
    leview
        .wait_for("playback", || {
            elapsed(leview, window).filter(|time| *time > 0)
        })
        .unwrap();
    invoke(leview, window, "play");
    wait_for_name(leview, window, "play", expected("Reproducir", "Play"));
    go_to(leview, window, second);
}

#[track_caller]
fn go_to(leview: &Leview, window: &UIElement, second: u64) {
    let timeline = leview.find_in(window, "timeline").unwrap();
    let timeline = timeline.get_pattern::<UIRangeValuePattern>().unwrap();
    timeline.set_value(second as f64).unwrap();
    leview
        .wait_for(&format!("second {second}"), || {
            (elapsed(leview, window)? == second).then_some(())
        })
        .unwrap();
    // The number is there before the picture.
    sleep(Duration::from_millis(500));
}

fn close(window: &UIElement) {
    let window = window.get_pattern::<UIWindowPattern>().unwrap();
    window.close().unwrap();
}

/// What `history.json` has.
fn history(leview: &Leview) -> Value {
    let text = fs::read_to_string(leview.history_file()).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// The names of the videos in the history, with the second where each one was left.
fn left(leview: &Leview) -> Vec<(String, u64)> {
    let all = history(leview);
    let one = |entry: &Value| {
        let path = Path::new(entry["path"].as_str().unwrap());
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        (name, entry["position_ms"].as_u64().unwrap() / 1000)
    };
    all["entries"].as_array().unwrap().iter().map(one).collect()
}

fn titled(leview: &Leview, file: &str) -> UIElement {
    leview.titled(&format!("{file} - Leview")).unwrap()
}

fn is_offered(leview: &Leview) -> bool {
    let window = leview.window().unwrap();
    // The offer comes with the first picture or never.
    leview
        .wait_for("playback", || {
            elapsed(leview, &window).filter(|time| *time > 1)
        })
        .unwrap();
    has(leview, &window, "resume-notice")
}

/// Leaves the pointer over a part of the timeline, and gives the second under it and the one in the picture over it.
#[track_caller]
fn look_at(leview: &Leview, part: f64) -> (u64, u64) {
    let before = leview.times_of("preview_visible").unwrap().len();
    leview.hover_at("timeline", [part, 0.5]).unwrap();
    leview
        .wait_for(&format!("the picture at {part}"), || {
            (leview.times_of("preview_visible").ok()?.len() > before).then_some(())
        })
        .unwrap();
    // The one of the point before may be there for a while.
    sleep(Duration::from_millis(400));
    let picture = leview.find("timeline-picture").unwrap();
    let seen = Picture::of(&picture).unwrap();
    let second = second_in(seen.size(), |x, y| seen.at(x, y).unwrap());
    ((part * FILM as f64) as u64, second)
}

/// FR-24/AC-1, in its window, in full screen and at both ends.
#[test]
fn the_picture_over_the_timeline_is_of_that_moment_and_inside_the_window() {
    let films = Films::long();
    let leview = Leview::start(&[films.path("Film.mkv")]).unwrap();
    let window = leview.window().unwrap();
    let is_right = |part: f64| {
        let (wanted, seen) = look_at(&leview, part);
        // Some pixels of the rail, and the key picture before.
        assert!(
            seen <= wanted + 12 && wanted <= seen + KEYS + 12,
            "{seen} s and not {wanted}"
        );
        let picture = leview.find("timeline-picture").unwrap();
        let picture = picture.get_bounding_rectangle().unwrap();
        let bounds = window.get_bounding_rectangle().unwrap();
        let rail = leview.find("timeline").unwrap();
        let rail = rail.get_bounding_rectangle().unwrap();
        assert!(
            picture.get_left() >= bounds.get_left() && picture.get_right() <= bounds.get_right(),
            "{picture} is not inside {bounds}"
        );
        assert!(picture.get_bottom() <= rail.get_top());
        let sides = [
            picture.get_right() - picture.get_left(),
            picture.get_bottom() - picture.get_top(),
        ];
        assert!(
            (f64::from(sides[0]) / f64::from(sides[1]) - 16.0 / 9.0).abs() < 0.03,
            "{sides:?}"
        );
    };
    for part in [0.002, 0.25, 0.5, 0.77, 0.998] {
        is_right(part);
    }
    // It plays on from its beginning.
    assert!(elapsed(&leview, &window).unwrap() < 60);

    leview.press("f").unwrap();
    let screen = get_screen_size().unwrap();
    leview
        .wait_for("full screen", || {
            let now = window.get_bounding_rectangle().ok()?;
            (now.get_right() - now.get_left() == screen.0).then_some(())
        })
        .unwrap();
    sleep(Duration::from_millis(700));
    for part in [0.002, 0.6, 0.998] {
        is_right(part);
    }
    leview.press("{esc}").unwrap();

    // Without the pointer there is nothing over the timeline, and the second player ends.
    leview.hover_at("video", [0.5, 0.4]).unwrap();
    leview
        .wait_for("the end of the second player", || {
            let ended = leview.times_of("preview_ended").ok()?.len();
            (ended == leview.times_of("preview_started").ok()?.len()).then_some(())
        })
        .unwrap();
    assert!(!has(&leview, &window, "timeline-picture"));
}

/// FR-24/AC-2: while it is dragged there is only the time.
#[test]
fn a_drag_asks_for_no_picture_and_a_song_has_none() {
    let films = Films::long();
    let leview = Leview::start(&[films.path("Film.mkv")]).unwrap();
    let window = leview.window().unwrap();
    look_at(&leview, 0.3);
    let asked = leview.times_of("preview_asked").unwrap().len();
    leview.drag_in("timeline", [0.3, 0.5], [0.6, 0.5]).unwrap();
    // When the button goes up, it looks again only if the pointer moves.
    let after = leview.times_of("preview_asked").unwrap().len();
    assert!(after <= asked + 1, "{} in the drag", after - asked);
    let time = elapsed(&leview, &window).unwrap();
    assert!(time.abs_diff(FILM * 6 / 10) < 30, "{time} s");
    drop(leview);

    let song = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures/bench/song/Marea baja.mp3");
    let leview = Leview::start(&[song]).unwrap();
    let window = leview.window().unwrap();
    leview.find("timeline").unwrap();
    for part in [0.2, 0.5, 0.8] {
        leview.hover_at("timeline", [part, 0.5]).unwrap();
        sleep(Duration::from_millis(500));
        assert!(!has(&leview, &window, "timeline-picture"));
    }
    for event in ["preview_asked", "preview_started"] {
        assert!(leview.times_of(event).unwrap().is_empty(), "{event}");
    }
}

/// FR-27/AC-1, with the keyboard.
#[test]
fn a_film_left_halfway_begins_again_and_offers_to_go_on() {
    let films = Films::long();
    let film = films.path("Film.mkv");
    let mut leview = Leview::start(&[&film]).unwrap();
    stop_at(&leview, &leview.window().unwrap(), LEFT);
    leview.restart(&[&film]).unwrap();

    let window = leview.window().unwrap();
    let name = expected("Continuar desde 43:10", "Continue from 43:10");
    wait_for_name(&leview, &window, "resume", name);
    let since = Instant::now();
    let first = elapsed(&leview, &window).unwrap();
    assert!(first < 5, "it begins at {first} s");
    let said = expected(
        "Dejaste este video en 43:10",
        "You left this video at 43:10",
    );
    wait_for_name(&leview, &window, "resume-notice", said);
    // It is on screen for ten seconds, and the film plays under it.
    leview
        .wait_for("the end of the offer", || {
            (!has(&leview, &window, "resume-notice")).then_some(())
        })
        .unwrap();
    let shown = since.elapsed().as_secs_f64();
    assert!((9.5..13.0).contains(&shown), "{shown} s");
    let offered = leview.times_of("resume_offered").unwrap();
    assert_eq!(offered.len(), 1);
    let went = elapsed(&leview, &window).unwrap();
    assert!(went >= first + 8, "from {first} to {went} s");

    // It was closed at its beginning, which forgets it.
    stop_at(&leview, &window, LEFT);
    leview.restart(&[&film]).unwrap();
    let window = leview.window().unwrap();
    wait_for_name(&leview, &window, "resume", name);
    let reached = (0..30).any(|_| {
        leview.press("{tab}").unwrap();
        sleep(Duration::from_millis(50));
        leview.focused().unwrap().get_automation_id().unwrap() == "resume"
    });
    assert!(reached, "Tab does not reach it");
    leview.press("{enter}").unwrap();
    leview
        .wait_for("the film from where it was", || {
            let time = elapsed(&leview, &window)?;
            (LEFT..LEFT + 20).contains(&time).then_some(())
        })
        .unwrap();
    assert!(!has(&leview, &window, "resume-notice"));
    // The keys are those of the player again.
    leview.press(" ").unwrap();
    wait_for_name(&leview, &window, "play", expected("Reproducir", "Play"));
}

/// FR-27/AC-2. The film had a position before, which is not true any more.
#[test]
fn a_film_left_at_its_beginning_or_its_end_is_not_offered() {
    let films = Films::long();
    let film = films.path("Film.mkv");
    let mut leview = Leview::start(&[&film]).unwrap();
    for (second, offered) in [(20, false), (31, true), (88 * 60, false), (LEFT, true)] {
        stop_at(&leview, &leview.window().unwrap(), second);
        leview.restart(&[&film]).unwrap();
        assert_eq!(is_offered(&leview), offered, "left at {second} s");
        let expected = if offered {
            vec![("Film.mkv".to_owned(), second)]
        } else {
            Vec::new()
        };
        if leview.history_file().exists() {
            assert_eq!(left(&leview), expected);
        } else {
            assert!(!offered);
        }
    }
}

#[test]
fn the_end_of_the_session_keeps_the_place_of_the_film() {
    let films = Films::long();
    let mut leview = Leview::start(&[films.path("Film.mkv")]).unwrap();
    let window = titled(&leview, "Film.mkv");
    stop_at(&leview, &window, 900);
    let limit = Duration::from_secs(5);
    assert!(ask_to_end_session(leview.process(), true, limit));
    leview.wait_for_exit().unwrap();
    assert_eq!(left(&leview), [("Film.mkv".to_owned(), 900)]);
}

/// The position is kept when the window goes to another file and when one of several windows closes. The file has only what
/// is needed to offer it.
#[test]
fn each_window_keeps_the_place_of_its_film() {
    let films = Films::of(&[
        ("long-90min.mkv", "A.mkv"),
        ("silent.mp4", "B.mp4"),
        ("long-90min.mkv", "C.mkv"),
    ]);
    let leview = Leview::start(&[films.path("A.mkv")]).unwrap();
    let first = titled(&leview, "A.mkv");
    stop_at(&leview, &first, 600);
    leview.start_later(&[films.path("C.mkv")]).unwrap();
    let second = titled(&leview, "C.mkv");
    stop_at(&leview, &second, 1_200);
    first.set_focus().unwrap();
    invoke(&leview, &first, "next");
    let short = titled(&leview, "B.mp4");
    leview
        .wait_for("the place of the first film", || {
            leview.history_file().exists().then_some(())
        })
        .unwrap();
    leview
        .wait_for("the first film in the history", || {
            (left(&leview) == [("A.mkv".to_owned(), 600)]).then_some(())
        })
        .unwrap();
    close(&second);
    leview
        .wait_for("the second film in the history", || {
            let both = [("A.mkv".to_owned(), 600), ("C.mkv".to_owned(), 1_200)];
            (left(&leview) == both).then_some(())
        })
        .unwrap();
    // The short one leaves nothing, and going back offers the first one.
    invoke(&leview, &short, "previous");
    let first = titled(&leview, "A.mkv");
    let name = expected("Continuar desde 10:00", "Continue from 10:00");
    wait_for_name(&leview, &first, "resume", name);

    let history = history(&leview);
    let keys = |value: &Value| -> Vec<String> {
        let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };
    assert_eq!(keys(&history), ["entries", "version"]);
    for entry in history["entries"].as_array().unwrap() {
        assert_eq!(
            keys(entry),
            ["duration_ms", "path", "position_ms", "saved_at", "size"]
        );
    }
}

/// FR-27/AC-3, FR-44/AC-1 and P16/AC-5.
#[test]
fn the_history_is_cleared_and_turned_off_in_the_settings() {
    let films = Films::long();
    let film = films.path("Film.mkv");
    let mut leview = Leview::start(&[&film]).unwrap();
    stop_at(&leview, &leview.window().unwrap(), LEFT);
    leview.restart(&[&film]).unwrap();
    let window = leview.window().unwrap();
    leview.find_in(&window, "resume").unwrap();

    let open_settings = |leview: &Leview, window: &UIElement| {
        let more = leview.find_in(window, "more").unwrap();
        let more = more.get_pattern::<UIExpandCollapsePattern>().unwrap();
        more.expand().unwrap();
        invoke(leview, window, "more-settings");
        titled(leview, expected("Configuración", "Settings"))
    };
    let settings = open_settings(&leview, &window);
    let remember = |leview: &Leview, settings: &UIElement| {
        let switch = leview.find_in(settings, "history-remember").unwrap();
        switch.get_pattern::<UITogglePattern>().unwrap()
    };
    let is_off = |leview: &Leview, wanted: bool| {
        leview
            .wait_for("the choice in the file", || {
                (leview.settings().ok()?["video_history"] == !wanted).then_some(())
            })
            .unwrap();
    };
    // What is offered goes away at once.
    remember(&leview, &settings).toggle().unwrap();
    is_off(&leview, true);
    assert!(!has(&leview, &window, "resume-notice"));

    // While it is off, the file stays as it was.
    let kept = fs::read(leview.history_file()).unwrap();
    let time = || {
        leview
            .history_file()
            .metadata()
            .unwrap()
            .modified()
            .unwrap()
    };
    let written = time();
    stop_at(&leview, &window, 1_000);
    close(&settings);
    leview
        .wait_for("the closed settings", || {
            (leview.window_count().ok()? == 1).then_some(())
        })
        .unwrap();
    leview.restart(&[&film]).unwrap();
    assert!(!is_offered(&leview));
    assert_eq!(fs::read(leview.history_file()).unwrap(), kept);
    assert_eq!(
        leview
            .history_file()
            .metadata()
            .unwrap()
            .modified()
            .unwrap(),
        written
    );

    // What was there before is still there until it is cleared.
    let window = leview.window().unwrap();
    let settings = open_settings(&leview, &window);
    let clear = leview.find_in(&settings, "history-clear").unwrap();
    leview
        .wait_for("something to clear", || {
            clear.is_enabled().ok()?.then_some(())
        })
        .unwrap();
    invoke(&leview, &settings, "history-clear");
    let cleared = expected("Historial borrado", "History cleared");
    wait_for_name(&leview, &settings, "history-status", cleared);
    assert_eq!(left(&leview), []);
    assert!(!clear.is_enabled().unwrap());
    let text = fs::read_to_string(leview.history_file()).unwrap();
    assert!(!text.contains("Film"));

    // On again, without starting again.
    remember(&leview, &settings).toggle().unwrap();
    is_off(&leview, false);
    stop_at(&leview, &window, LEFT);
    close(&settings);
    leview
        .wait_for("the closed settings", || {
            (leview.window_count().ok()? == 1).then_some(())
        })
        .unwrap();
    leview.restart(&[&film]).unwrap();
    assert!(is_offered(&leview));
}

/// FR-27/AC-4, and a file that is not good.
#[test]
fn the_oldest_film_is_forgotten_and_a_damaged_history_is_repaired() {
    let films = Films::long();
    let film = films.path("Film.mkv");
    let mut leview = Leview::start(&[&film]).unwrap();
    let old = |number: u64| {
        json!({
            "path": format!(r"C:\old\{number}.mkv"),
            "size": 5,
            "position_ms": 1_000_000,
            "duration_ms": 5_400_000,
            "saved_at": 1_000 + number,
        })
    };
    let entries: Vec<_> = (1..=200).map(old).collect();
    let full = json!({"version": 1, "entries": entries}).to_string();
    let half = &full[..full.len() / 2];
    for (text, others) in [
        (full.as_str(), 199),
        (half, 0),
        ("", 0),
        ("[1, 2]", 0),
        ("\u{0}\u{0}\u{0}", 0),
        (
            r#"{"version":1,"entries":[{"path":7},{"path":"C:\\secret.mkv"}]}"#,
            0,
        ),
    ] {
        // Leview reads it when it opens the film.
        leview.close().unwrap();
        leview.wait_for_exit().unwrap();
        fs::write(leview.history_file(), text).unwrap();
        leview.reopen(&[&film]).unwrap();
        stop_at(&leview, &leview.window().unwrap(), LEFT);
        leview.close().unwrap();
        leview.wait_for_exit().unwrap();
        let left = left(&leview);
        assert_eq!(left.len(), others + 1);
        assert_eq!(left.last().unwrap(), &("Film.mkv".to_owned(), LEFT));
        assert!(!left.iter().any(|(name, _)| name == "1.mkv"));
        assert_eq!(left.iter().any(|(name, _)| name == "2.mkv"), others > 0);
        leview.reopen(&[&film]).unwrap();
        leview.find("resume").unwrap();
    }
}

/// The white letters of the subtitles over the bar of the player.
fn letters(leview: &Leview) -> usize {
    let video = leview.find("video").unwrap();
    let picture = Picture::of(&video).unwrap();
    let [width, height] = picture.size();
    // The time of the film is over the middle, and the bar is lower.
    (height * 7 / 10..height * 88 / 100)
        .flat_map(|y| (width / 4..width * 3 / 4).map(move |x| (x, y)))
        .filter(|(x, y)| picture.at(*x, *y).is_some_and(|colour| colour >= [240; 3]))
        .count()
}

/// FR-31/AC-1, AC-2 and P16/AC-4.
#[test]
fn a_frame_has_the_size_of_the_film_and_no_subtitles_and_replaces_nothing() {
    const MIDDLE: u64 = LEFT + 5;
    let films = Films::long();
    let bytes = fs::read(films.path("Film.mkv")).unwrap();
    let leview = Leview::start(&[films.path("Film.mkv")]).unwrap();
    let window = leview.window().unwrap();
    // In the middle of a subtitle.
    stop_at(&leview, &window, MIDDLE);
    assert_eq!(letters(&leview), 0);
    let save = |name: &str| {
        leview.press("{ctrl}{shift}s").unwrap();
        let said = format!(
            "{} {name}",
            expected("Fotograma guardado como", "Frame saved as")
        );
        wait_for_name(&leview, &window, "file-notice", &said);
        leview.find("file-notice-show").unwrap();
        let image = open_image(&films.path(name));
        assert_eq!([image.width(), image.height()], FILM_SIZE);
        image
    };
    let clean = save("Film 43.15.png");
    assert_eq!(second_of(&clean), MIDDLE);

    let menu = leview.find("tracks").unwrap();
    let menu = menu.get_pattern::<UIExpandCollapsePattern>().unwrap();
    menu.expand().unwrap();
    let subtitle = leview.find("subtitle-1").unwrap();
    let subtitle = subtitle.get_pattern::<UISelectionItemPattern>().unwrap();
    subtitle.select().unwrap();
    leview
        .wait_for("the subtitles", || (letters(&leview) > 50).then_some(()))
        .unwrap();
    let first = fs::read(films.path("Film 43.15.png")).unwrap();
    // The same picture, although the screen has something else.
    assert!(save("Film 43.15 (2).png") == clean);
    assert!(letters(&leview) > 50, "the subtitles are still on screen");
    assert_eq!(fs::read(films.path("Film 43.15.png")).unwrap(), first);

    // While it plays, it is what is on screen in that moment.
    invoke(&leview, &window, "play");
    wait_for_name(&leview, &window, "play", expected("Pausa", "Pause"));
    leview
        .wait_for("playback", || {
            elapsed(&leview, &window).filter(|time| *time > MIDDLE + 2)
        })
        .unwrap();
    let before = elapsed(&leview, &window).unwrap();
    leview.press("{ctrl}{shift}s").unwrap();
    let new = leview
        .wait_for("a third frame", || {
            films
                .names()
                .into_iter()
                .find(|name| name.ends_with(".png") && !name.starts_with("Film 43.15"))
        })
        .unwrap();
    sleep(Duration::from_millis(300));
    let second = second_of(&open_image(&films.path(&new)));
    assert!((before..before + 4).contains(&second), "{second} s");
    let named = format!("Film {}.{:02}.png", second / 60, second % 60);
    assert_eq!(new, named, "its name has the time of its picture");
    assert_eq!(fs::read(films.path("Film.mkv")).unwrap(), bytes);
}

/// FR-31/AC-1 as JPEG, and P16/AC-3.
#[test]
fn without_permission_the_user_chooses_where_the_frame_goes() {
    let films = Films::long();
    let other = TrialFolder::new("e2e-moments-other").unwrap();
    let leview = Leview::start(&[films.path("Film.mkv")]).unwrap();
    let window = leview.window().unwrap();
    stop_at(&leview, &window, LEFT);
    let locked = Locked::new(films.0.path());
    leview.press("{ctrl}{shift}s").unwrap();
    let title = expected("Guardar fotograma", "Save frame");
    wait_for_name(&leview, &window, "dialog", title);
    let write = |id: &str, text: &str| {
        let field = leview.find(id).unwrap();
        let field = field.get_pattern::<UIValuePattern>().unwrap();
        field.set_value(text).unwrap();
    };
    let value = |id: &str| {
        let field = leview.find(id).unwrap();
        let field = field.get_pattern::<UIValuePattern>().unwrap();
        field.get_value().unwrap()
    };
    assert_eq!(value("save-name"), "Film 43.10");
    write("save-folder", other.path().to_str().unwrap());
    let jpeg = leview.find("save-jpeg").unwrap();
    let jpeg = jpeg.get_pattern::<UISelectionItemPattern>().unwrap();
    jpeg.select().unwrap();
    leview.invoke("dialog-accept").unwrap();
    let path = other.path().join("Film 43.10.jpg");
    let name = expected(
        "Fotograma guardado como Film 43.10.jpg",
        "Frame saved as Film 43.10.jpg",
    );
    wait_for_name(&leview, &window, "file-notice", name);
    assert!(fs::read(&path).unwrap().starts_with(b"\xFF\xD8\xFF"));
    let image = open_image(&path);
    assert_eq!([image.width(), image.height()], FILM_SIZE);
    assert_eq!(second_of(&image), LEFT);
    drop(locked);
    assert_eq!(films.names(), ["Film.mkv"]);
}

/// The settings of this test say that the history is off from the start.
#[test]
fn with_the_history_off_nothing_is_written_nor_offered() {
    let films = Films::long();
    let film = films.path("Film.mkv");
    let settings = SILENT.replacen('{', r#"{"video_history":false,"#, 1);
    let mut leview = Leview::start_with_settings(&[&film], &settings).unwrap();
    stop_at(&leview, &leview.window().unwrap(), LEFT);
    leview.restart(&[&film]).unwrap();
    assert!(!is_offered(&leview));
    assert!(!leview.history_file().exists());
    // The second player has not been started by anything of this.
    assert!(leview.times_of("preview_started").unwrap().is_empty());
    assert!(!children(leview.process()).unwrap().is_empty());
}

/// The design `video-player-narrow`, with the longest texts and in the smallest window.
#[test]
fn the_menu_of_a_narrow_window_is_whole_in_both_languages() {
    let films = Films::long();
    for language in ["en", "es"] {
        let settings = SILENT.replacen('{', &format!(r#"{{"language":"{language}","#), 1);
        let leview = Leview::start_with_settings(&[films.path("Film.mkv")], &settings).unwrap();
        let window = leview.window().unwrap();
        leview.find("elapsed").unwrap();
        leview.resize(420.0, 560.0).unwrap();
        sleep(Duration::from_millis(500));
        let more = leview.find("more").unwrap();
        let more = more.get_pattern::<UIExpandCollapsePattern>().unwrap();
        more.expand().unwrap();
        let bounds = window.get_bounding_rectangle().unwrap();
        let menu = leview.find("menu").unwrap();
        let menu = menu.get_bounding_rectangle().unwrap();
        for id in ["more-save-frame", "more-save-frame-as", "more-copy"] {
            leview.find(id).unwrap();
        }
        assert!(
            menu.get_left() >= bounds.get_left() && menu.get_right() <= bounds.get_right(),
            "in {language}, the menu {menu} is not inside the window {bounds}"
        );
    }
}

/// The offer with a time of hours, which is the longest one, in the smallest window.
#[test]
fn the_offer_is_whole_in_a_narrow_window_in_both_languages() {
    let films = Films::long();
    let film = films.path("Film.mkv");
    for language in ["en", "es"] {
        let settings = SILENT.replacen('{', &format!(r#"{{"language":"{language}","#), 1);
        let mut leview = Leview::start_with_settings(&[&film], &settings).unwrap();
        leview.find("elapsed").unwrap();
        // The names of the controls are not in the language of Windows.
        invoke(&leview, &leview.window().unwrap(), "play");
        go_to(&leview, &leview.window().unwrap(), 4_210);
        leview.restart(&[&film]).unwrap();
        leview.find("resume").unwrap();
        leview.resize(420.0, 560.0).unwrap();
        sleep(Duration::from_millis(500));
        let window = leview.window().unwrap();
        let bounds = window.get_bounding_rectangle().unwrap();
        let offer = leview.find("resume-notice").unwrap();
        let offer = offer.get_bounding_rectangle().unwrap();
        assert!(
            offer.get_left() >= bounds.get_left() && offer.get_right() <= bounds.get_right(),
            "in {language}, the offer {offer} is not inside the window {bounds}"
        );
    }
}
