//! The picture of a video, which another process draws, and the controls of Leview over it. The video is one
//! of those of `cargo xtask fixtures`.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

use anyhow::{Context, bail, ensure};
use common::expected;
use leview_e2e::{Desktop, Leview, Picture};
use leview_win::process::children;
use uiautomation::UIElement;
use uiautomation::inputs::get_screen_size;
use uiautomation::patterns::{UIRangeValuePattern, UIValuePattern};
use uiautomation::types::Rect;

const VIDEO: [f64; 2] = [640.0, 360.0];
/// The colours of its corners, and where they are as parts of its width and height.
const CORNERS: [([f64; 2], [u8; 3]); 4] = [
    ([0.06, 0.13], [220, 40, 40]),
    ([0.94, 0.13], [40, 170, 70]),
    ([0.06, 0.85], [50, 80, 210]),
    ([0.94, 0.85], [245, 245, 245]),
];
/// The same corners in the HDR samples, as `zscale` of FFmpeg brings them to a common screen. Without that
/// change, the white one would be a grey of about 150.
const HDR_CORNERS: [([f64; 2], [u8; 3]); 4] = [
    ([0.06, 0.13], [237, 58, 37]),
    ([0.94, 0.13], [32, 152, 69]),
    ([0.06, 0.85], [48, 85, 216]),
    ([0.94, 0.85], [245, 245, 245]),
];
/// The background of the bar and of the play button, in light and in dark.
const SURFACES: [[u8; 3]; 2] = [[0xF7; 3], [0x1B; 3]];

fn fixture(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures/video")
        .join(name);
    let path = path.canonicalize().unwrap_or_default();
    PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\"))
}

fn is_like(one: [u8; 3], other: [u8; 3], tolerance: u8) -> bool {
    one.iter()
        .zip(other)
        .all(|(one, other)| one.abs_diff(other) <= tolerance)
}

/// The picture is in the middle and as large as it fits, and the controls cover it.
fn check(leview: &Leview) -> anyhow::Result<()> {
    leview.window()?.set_focus()?;
    let element = leview.find("video")?;
    let whole = element.get_bounding_rectangle()?;
    let picture = Picture::of(&element)?;
    let [width, height] = picture.size().map(f64::from);
    let scale = (width / VIDEO[0]).min(height / VIDEO[1]);
    let shown = VIDEO.map(|side| side * scale);
    let start = [(width - shown[0]) / 2.0, (height - shown[1]) / 2.0];

    for ([across, down], colour) in CORNERS {
        let (x, y) = (start[0] + across * shown[0], start[1] + down * shown[1]);
        let seen = picture.at(x as u32, y as u32).context("outside")?;
        ensure!(
            is_like(seen, colour, 25),
            "the video has {seen:?} and not {colour:?} at {across}, {down}"
        );
    }

    check_bar(leview, &whole, &picture)
}

/// Between the button to mute and the times there is nothing but the bar.
fn check_bar(leview: &Leview, whole: &Rect, picture: &Picture) -> anyhow::Result<()> {
    let play = leview.find("play")?.get_bounding_rectangle()?;
    let mute = leview.find("mute")?.get_bounding_rectangle()?;
    let y = u32::try_from((play.get_top() + play.get_bottom()) / 2 - whole.get_top())?;
    let middle = u32::try_from((play.get_right() + mute.get_left()) / 2 - whole.get_left())?;
    let seen = picture.at(middle, y).context("outside")?;
    ensure!(
        SURFACES.iter().any(|surface| is_like(seen, *surface, 3)),
        "the bar has {seen:?}: is the video over it?"
    );
    Ok(())
}

fn assert_controls_over_the_picture(leview: &Leview, when: &str) -> anyhow::Result<()> {
    let mut last = Ok(());
    let right = leview.wait_for(when, || {
        last = check(leview);
        last.is_ok().then_some(())
    });
    if let Err(error) = right {
        bail!("{when}: {last:?}\n{error}");
    }
    Ok(())
}

/// Without the change of `vendor/gpui_renderer_d3d11`, the video covers the controls (decision 0003).
#[test]
fn the_controls_are_over_the_picture_in_every_size() {
    let leview = Leview::start(&[fixture("h264-aac.mp4")]).unwrap();
    // At its end it stays on its last frame, with the controls on screen.
    leview.find("play-again").unwrap();
    assert_controls_over_the_picture(&leview, "in its first window").unwrap();
    leview.resize(1000.0, 900.0).unwrap();
    assert_controls_over_the_picture(&leview, "after a change of size").unwrap();
    let before = leview.window().unwrap().get_bounding_rectangle().unwrap();
    leview.invoke("full-screen").unwrap();
    leview
        .wait_for("full screen", || {
            let now = leview.window().ok()?.get_bounding_rectangle().ok()?;
            (now.get_right() - now.get_left() > before.get_right() - before.get_left())
                .then_some(())
        })
        .unwrap();
    assert_controls_over_the_picture(&leview, "in full screen").unwrap();
    leview.invoke("full-screen").unwrap();
    leview
        .wait_for("the window again", || {
            let now = leview.window().ok()?.get_bounding_rectangle().ok()?;
            (now.to_string() == before.to_string()).then_some(())
        })
        .unwrap();
    assert_controls_over_the_picture(&leview, "back in its window").unwrap();
}

/// `1:05` or `0:01:05`, at the end of a text, in seconds.
fn seconds(text: &str) -> anyhow::Result<u64> {
    let clock = text.rsplit([' ', '-']).next().unwrap_or(text);
    clock.split(':').try_fold(0, |total, part| {
        Ok(total * 60 + part.parse::<u64>().with_context(|| text.to_owned())?)
    })
}

/// The elapsed time that a window shows.
fn elapsed(leview: &Leview, window: &UIElement) -> anyhow::Result<u64> {
    let timeline = leview.find_in(window, "timeline")?;
    seconds(&timeline.get_pattern::<UIValuePattern>()?.get_value()?)
}

fn number(leview: &Leview, window: &UIElement, id: &str) -> anyhow::Result<f64> {
    Ok(leview
        .find_in(window, id)?
        .get_pattern::<UIRangeValuePattern>()?
        .get_value()?)
}

fn wait_for_name(leview: &Leview, id: &str, name: &str) -> anyhow::Result<()> {
    leview.wait_for(&format!("{id} with the name {name}"), || {
        (leview.find(id).ok()?.get_name().ok()? == name).then_some(())
    })
}

/// Waits until it plays, and then stops it.
fn pause(leview: &Leview) -> anyhow::Result<()> {
    leview.wait_for("playback", || {
        (elapsed(leview, &leview.window().ok()?).ok()? > 0).then_some(())
    })?;
    leview.press(" ")?;
    wait_for_name(leview, "play", expected("Reproducir", "Play"))
}

fn title(file: &str) -> String {
    format!("{file} - Leview")
}

/// The corners of the card in the middle of the picture, whatever covers it above and below.
fn check_card(leview: &Leview, window: &UIElement, size: [f64; 2]) -> anyhow::Result<()> {
    window.set_focus()?;
    let picture = Picture::of(&leview.find_in(window, "video")?)?;
    check_corners(&picture, window, size)
}

fn check_corners(picture: &Picture, window: &UIElement, size: [f64; 2]) -> anyhow::Result<()> {
    let [width, height] = picture.size().map(f64::from);
    let scale = (width / size[0]).min(height / size[1]);
    let shown = size.map(|side| side * scale);
    let start = [(width - shown[0]) / 2.0, (height - shown[1]) / 2.0];
    // Each player turns HDR into the colours of the screen in its own way.
    let name = window.get_name()?;
    let (corners, tolerance) = if name.starts_with("hdr10.") || name.starts_with("hlg.") {
        (HDR_CORNERS, 35)
    } else {
        (CORNERS, 25)
    };
    for ([across, down], colour) in corners {
        let (x, y) = (start[0] + across * shown[0], start[1] + down * shown[1]);
        let seen = picture.at(x as u32, y as u32).context("outside")?;
        ensure!(
            is_like(seen, colour, tolerance),
            "the video has {seen:?} and not {colour:?} at {across}, {down}"
        );
    }
    Ok(())
}

fn assert_card(leview: &Leview, file: &str, size: [f64; 2]) -> anyhow::Result<()> {
    let window = leview.titled(&title(file))?;
    let mut last = Ok(());
    let right = leview.wait_for(file, || {
        last = check_card(leview, &window, size);
        last.is_ok().then_some(())
    });
    if let Err(error) = right {
        bail!("{file}: {last:?}\n{error}");
    }
    Ok(())
}

/// How many pixels are not the same, without counting what the graphics card rounds.
fn differences(one: &Picture, other: &Picture) -> anyhow::Result<usize> {
    ensure!(one.size() == other.size(), "they have other sizes");
    let [width, height] = one.size();
    Ok((0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|(x, y)| match (one.at(*x, *y), other.at(*x, *y)) {
            (Some(one), Some(other)) => !is_like(one, other, 4),
            _ => true,
        })
        .count())
}

/// FR-20/AC-1, AC-2 and AC-3: the right picture, whoever decodes it. The sound of each one is in the tests of
/// `leview`.
#[test]
fn every_kind_of_video_shows_its_picture_upright_and_with_its_colours() {
    let mut names: Vec<_> = fs::read_dir(fixture("h264-aac.mp4").parent().unwrap())
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        // Those that are damaged, that have another picture or that last too long.
        .filter(|name| {
            ![
                "empty.mp4",
                "header-only.mp4",
                "truncated.mp4",
                "truncated.avi",
                "truncated.wmv",
                "truncated-subtitles.mkv",
                "damaged-middle.mpg",
                "long.mkv",
                "wmv3.wmv",
                // Of the tests of the timeline, the tracks and the cuts.
                "counter-1080p60.mp4",
                "keyframes-10bit.mp4",
                "keyframes-10s.flv",
                "keyframes-10s.mp4",
                "long-90min.mkv",
                "several-tracks.mkv",
                "variable-rate.mp4",
            ]
            .contains(&name.as_str())
        })
        .collect();
    names.sort();
    assert!(names.len() >= 34, "{names:?}");
    let mut wrong = Vec::new();
    for name in names {
        let leview = Leview::start(&[fixture(&name)]).unwrap();
        if let Err(error) = assert_card(&leview, &name, VIDEO) {
            wrong.push(format!("{error:#}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// What the window says of a video that cannot go on.
fn damage(leview: &Leview) -> Option<String> {
    let start = expected(
        "El video está dañado a partir de",
        "The video is damaged from",
    );
    let parts = leview.parts_of_window(&leview.window().ok()?).ok()?;
    parts
        .iter()
        .filter_map(|part| part.get_name().ok())
        .find(|name| name.starts_with(start))
}

/// Whether the control is in the window now.
fn has(leview: &Leview, id: &str) -> anyhow::Result<bool> {
    let parts = leview.parts_of_window(&leview.window()?)?;
    Ok(parts
        .iter()
        .any(|part| part.get_automation_id().is_ok_and(|found| found == id)))
}

/// Those whose length could be taken for the one of a cut file.
#[test]
fn a_whole_file_ends_well() {
    for name in [
        "divx-mp3.avi",
        "xvid-ac3.avi",
        "wmv1-wma.wmv",
        "wmv2-wma.wmv",
        "vc1-wma.wmv",
        "wmv3.wmv",
        "no-length.wmv",
        "late-subtitles.mkv",
    ] {
        let leview = Leview::start(&[fixture(name)]).unwrap();
        leview.find("play-again").unwrap();
        assert_eq!(damage(&leview), None, "{name}");
    }
}

/// What a screen reader finds, also while the controls are hidden.
#[test]
fn the_elapsed_time_has_a_name_and_the_hidden_timeline_goes_on() {
    let leview = Leview::start(&[fixture("long.mkv")]).unwrap();
    let window = leview.window().unwrap();
    leview.hover_at("video", [0.5, 0.4]).unwrap();
    let named = || leview.find("elapsed").unwrap().get_name().unwrap();
    let start = expected("Tiempo transcurrido: ", "Elapsed time: ");
    assert!(named().starts_with(start), "{}", named());
    sleep(Duration::from_millis(4_000));
    assert!(
        !Desktop::now().unwrap().shows_pointer,
        "they are not hidden"
    );
    let hidden = elapsed(&leview, &window).unwrap();
    sleep(Duration::from_millis(3_000));
    let later = elapsed(&leview, &window).unwrap();
    assert!(
        (hidden + 2..=hidden + 5).contains(&later),
        "{hidden} s and {later} s"
    );
    assert!(
        !Desktop::now().unwrap().shows_pointer,
        "they have come back"
    );
    pause(&leview).unwrap();
    let shown = elapsed(&leview, &window).unwrap();
    assert_eq!(seconds(&named()).unwrap(), shown);
}

/// FR-20/AC-4 and FR-06/AC-4.
#[test]
fn sound_without_a_decoder_and_a_file_cut_short_are_said_over_the_picture() {
    let leview = Leview::start(&[fixture("unknown-sound.avi")]).unwrap();
    leview
        .find_named(expected(
            "El sonido de este video no es compatible. Solo se verá la imagen.",
            "The sound of this video isn’t supported. Only the picture will play.",
        ))
        .unwrap();
    assert_card(&leview, "unknown-sound.avi", VIDEO).unwrap();
    leview.find("play-again").unwrap();
    drop(leview);

    for name in ["truncated.mp4", "truncated.avi", "truncated.wmv"] {
        let leview = Leview::start(&[fixture(name)]).unwrap();
        let notice = leview.wait_for("the notice", || damage(&leview)).unwrap();
        assert!(notice.contains("0:04"), "{name}: {notice}");
        wait_for_name(&leview, "play", expected("Reproducir", "Play")).unwrap();
        assert!(
            !has(&leview, "play-again").unwrap(),
            "{name} ends as if it were whole"
        );
    }

    // Past the noise in its middle, to its end.
    let leview = Leview::start(&[fixture("damaged-middle.mpg")]).unwrap();
    leview.find("play-again").unwrap();
    assert_eq!(elapsed(&leview, &leview.window().unwrap()).unwrap(), 9);
}

/// FR-21/AC-5: nothing is left over the picture, wherever the pointer rests, and it all comes back.
#[test]
fn the_controls_and_the_pointer_hide_when_it_is_still_and_come_back_when_it_moves() {
    const LONG: [f64; 2] = [320.0, 200.0];
    let leview = Leview::start(&[fixture("long.mkv")]).unwrap();
    assert_card(&leview, "long.mkv", LONG).unwrap();
    let window = leview.window().unwrap();
    let mut clean: Option<Picture> = None;
    for control in [
        "video",
        "timeline",
        "play",
        "second-time",
        "mute",
        "volume",
        "full-screen",
    ] {
        leview.hover_at(control, [0.4, 0.4]).unwrap();
        let moved = Instant::now();
        // To ask for it takes a second or more, and three seconds after the movement there is no pointer. So it is asked for at
        // the same time as the rest.
        let desktop = thread::spawn(Desktop::now);
        let before = elapsed(&leview, &window).unwrap();
        // The label of the timeline and the names of the buttons have come out.
        sleep(Duration::from_millis(1_500).saturating_sub(moved.elapsed()));
        let element = leview.find("video").unwrap();
        let shown = Picture::of(&element).unwrap();
        let desktop = desktop.join().unwrap().unwrap();
        assert!(
            desktop.shows_pointer,
            "over {control}, {:?} after it moved",
            moved.elapsed()
        );
        sleep(Duration::from_millis(4_500).saturating_sub(moved.elapsed()));
        let hidden = Picture::of(&element).unwrap();
        assert!(!Desktop::now().unwrap().shows_pointer, "over {control}");
        let reference = clean.get_or_insert_with(|| Picture::of(&element).unwrap());
        // With the bar, the title and the label there is much more than this.
        assert!(
            differences(&shown, reference).unwrap() > 20_000,
            "the controls were not there before, over {control}"
        );
        let left = differences(&hidden, reference).unwrap();
        assert!(
            left < 50,
            "{left} pixels are left over the picture by {control}"
        );
        // One small movement.
        leview.hover_at(control, [0.45, 0.45]).unwrap();
        sleep(Duration::from_millis(300));
        let back = Picture::of(&element).unwrap();
        assert!(
            differences(&back, reference).unwrap() > 20_000,
            "the controls do not come back over {control}"
        );
        assert!(
            elapsed(&leview, &window).unwrap() > before + 2,
            "it does not go on playing"
        );
        assert!(Desktop::now().unwrap().shows_pointer, "over {control}");
    }
    // Of the picture without controls, the bar has none of its colour.
    let clean = clean.unwrap();
    let [width, height] = clean.size();
    let surface = (0..width)
        .filter_map(|x| clean.at(x, height - 20))
        .filter(|seen| SURFACES.contains(seen))
        .count();
    assert!(surface < 20, "{surface} pixels of the bar");

    // While it is paused, they stay.
    pause(&leview).unwrap();
    leview.hover_at("video", [0.5, 0.4]).unwrap();
    sleep(Duration::from_millis(4_500));
    let paused = Picture::of(&leview.find("video").unwrap()).unwrap();
    assert!(differences(&paused, &clean).unwrap() > 20_000);
    assert!(Desktop::now().unwrap().shows_pointer);
}

/// FR-21/AC-4.
#[test]
fn full_screen_comes_with_the_pointer_and_with_the_keys_and_escape_leaves_it() {
    let leview = Leview::start(&[fixture("long.mkv")]).unwrap();
    pause(&leview).unwrap();
    let bounds = || leview.window().unwrap().get_bounding_rectangle().unwrap();
    let before = bounds().to_string();
    let screen = get_screen_size().unwrap();
    let is_full = |wanted: bool, how: &str| {
        leview
            .wait_for(&format!("full screen {wanted} with {how}"), || {
                let now = leview.window().ok()?.get_bounding_rectangle().ok()?;
                let full = (
                    now.get_left(),
                    now.get_top(),
                    now.get_right(),
                    now.get_bottom(),
                ) == (0, 0, screen.0, screen.1);
                (full == wanted && (wanted || now.to_string() == before)).then_some(())
            })
            .unwrap();
        // The time to go to another double click, and for Windows to end its animation.
        sleep(Duration::from_millis(700));
    };
    is_full(false, "nothing");

    leview.double_click_at("video", [0.5, 0.4]).unwrap();
    is_full(true, "a double click");
    leview.press("{esc}").unwrap();
    is_full(false, "Escape");
    leview.press("{esc}").unwrap();
    is_full(false, "Escape again");
    leview.double_click_at("video", [0.5, 0.4]).unwrap();
    is_full(true, "a double click");
    leview.double_click_at("video", [0.5, 0.4]).unwrap();
    is_full(false, "a double click");
    for keys in ["f", "{F11}"] {
        leview.press(keys).unwrap();
        is_full(true, keys);
        leview.press(keys).unwrap();
        is_full(false, keys);
        leview.press(keys).unwrap();
        is_full(true, keys);
        leview.press("{esc}").unwrap();
        is_full(false, "Escape");
    }
    leview.click("full-screen").unwrap();
    is_full(true, "its button");
    leview.click("full-screen").unwrap();
    is_full(false, "its button");
    // None of the clicks was taken for another thing.
    wait_for_name(&leview, "play", expected("Reproducir", "Play")).unwrap();
}

/// FR-21/AC-1, AC-2 and AC-3, FR-45.
#[test]
fn the_keys_play_jump_and_change_the_volume() {
    let leview = Leview::start(&[fixture("long.mkv")]).unwrap();
    let window = leview.window().unwrap();
    let time = || elapsed(&leview, &window).unwrap();
    let moves_to = |wanted: u64, how: &str| {
        leview
            .wait_for(&format!("{wanted} s with {how}"), || {
                (elapsed(&leview, &window).ok()? == wanted).then_some(())
            })
            .unwrap();
    };
    pause(&leview).unwrap();
    let stopped = time();
    sleep(Duration::from_millis(2_200));
    assert_eq!(time(), stopped, "it is paused");
    leview.press("{right}").unwrap();
    moves_to(stopped + 5, "Right");
    leview.press("{right}").unwrap();
    moves_to(stopped + 10, "Right again");
    leview.press("{left}").unwrap();
    moves_to(stopped + 5, "Left");
    wait_for_name(&leview, "play", expected("Reproducir", "Play")).unwrap();
    // It goes on from the same point.
    leview.press(" ").unwrap();
    wait_for_name(&leview, "play", expected("Pausa", "Pause")).unwrap();
    let resumed = time();
    assert!((stopped + 5..stopped + 7).contains(&resumed), "{resumed} s");
    leview
        .wait_for("playback", || (time() > resumed).then_some(()))
        .unwrap();
    // The button does the same.
    leview.click("play").unwrap();
    wait_for_name(&leview, "play", expected("Reproducir", "Play")).unwrap();

    let volume_is = |wanted: f64, how: &str| {
        leview
            .wait_for(&format!("volume {wanted} with {how}"), || {
                (number(&leview, &window, "volume").ok()? == wanted).then_some(())
            })
            .unwrap();
    };
    volume_is(0.0, "nothing");
    leview.press("{up}").unwrap();
    volume_is(5.0, "Up");
    leview.press("m").unwrap();
    wait_for_name(&leview, "mute", expected("Activar el sonido", "Unmute")).unwrap();
    volume_is(0.0, "M");
    leview.press("m").unwrap();
    wait_for_name(&leview, "mute", expected("Silenciar", "Mute")).unwrap();
    volume_is(5.0, "M again");
    leview.press("{down}").unwrap();
    volume_is(0.0, "Down");
}

/// FR-22 and FR-23/AC-2. The label is not for screen readers, so what is checked is that something is drawn.
#[test]
fn the_timeline_goes_where_it_is_clicked_or_dragged_and_only_shows_the_time_under_the_pointer() {
    const HOUR_AND_5: u64 = 3_900;
    let leview = Leview::start(&[fixture("long.mkv")]).unwrap();
    let window = leview.window().unwrap();
    let time = || elapsed(&leview, &window).unwrap();
    pause(&leview).unwrap();
    let is_near = |part: f64, how: &str| {
        let wanted = part * HOUR_AND_5 as f64;
        leview
            .wait_for(&format!("{wanted} s with {how}"), || {
                let seen = elapsed(&leview, &window).ok()? as f64;
                // Some pixels of the rail.
                ((seen - wanted).abs() < 20.0).then_some(())
            })
            .unwrap();
    };
    leview.click_at("timeline", [0.5, 0.5]).unwrap();
    is_near(0.5, "a click");
    leview.drag_in("timeline", [0.5, 0.5], [0.8, 0.5]).unwrap();
    is_near(0.8, "a drag");
    leview.drag_in("timeline", [0.8, 0.5], [0.2, 0.5]).unwrap();
    is_near(0.2, "a drag back");

    // The jump ends in the frame of that moment, which can be of the next second.
    sleep(Duration::from_secs(1));
    let before = time();
    let video = leview.find("video").unwrap();
    leview.hover_at("video", [0.5, 0.4]).unwrap();
    sleep(Duration::from_millis(500));
    let without = Picture::of(&video).unwrap();
    let mut labels = Vec::new();
    for part in [0.3, 0.7] {
        leview.hover_at("timeline", [part, 0.5]).unwrap();
        sleep(Duration::from_millis(500));
        let with = Picture::of(&video).unwrap();
        let drawn = differences(&with, &without).unwrap();
        assert!(drawn > 300, "only {drawn} pixels of the label at {part}");
        labels.push(with);
    }
    assert!(differences(&labels[0], &labels[1]).unwrap() > 300);
    assert_eq!(time(), before, "the pointer alone does not move it");

    // Playback goes on from the point.
    leview.press(" ").unwrap();
    leview
        .wait_for("playback", || (time() > before).then_some(()))
        .unwrap();
    assert!(time() < before + 5);

    let second = || {
        leview
            .find("second-time")
            .unwrap()
            .get_pattern::<UIValuePattern>()
            .unwrap()
            .get_value()
            .unwrap()
    };
    let left = second();
    assert!(left.starts_with("-0:5"), "{left}");
    leview.click("second-time").unwrap();
    leview
        .wait_for("the total", || (second() == "1:05:00").then_some(()))
        .unwrap();
}

/// FR-21/AC-3 and FR-23/AC-3.
#[test]
fn the_volume_is_of_each_window_and_the_next_one_has_the_last_choices() {
    let leview = Leview::start(&[fixture("long.mkv")]).unwrap();
    let first = leview.titled(&title("long.mkv")).unwrap();
    let volume_is = |window: &UIElement, wanted: f64| {
        leview
            .wait_for(&format!("volume {wanted}"), || {
                (number(&leview, window, "volume").ok()? == wanted).then_some(())
            })
            .unwrap();
    };
    pause(&leview).unwrap();
    leview.press("{up}").unwrap();
    volume_is(&first, 5.0);
    leview.click("second-time").unwrap();

    // It has no sound at all, so its volume does not matter.
    leview.start_later(&[fixture("silent.mp4")]).unwrap();
    let second = leview.titled(&title("silent.mp4")).unwrap();
    leview.find_in(&second, "play-again").unwrap();
    volume_is(&second, 5.0);
    let total = expected(
        "Tiempo total. Haz clic para ver el restante",
        "Total time. Click to show the remaining",
    );
    let choice = leview.find_in(&second, "second-time").unwrap();
    assert_eq!(choice.get_name().unwrap(), total);
    second.set_focus().unwrap();
    leview.press("{up}{up}").unwrap();
    volume_is(&second, 15.0);
    leview.press("m").unwrap();
    volume_is(&second, 0.0);
    volume_is(&first, 5.0);
    let mute = leview.find_in(&first, "mute").unwrap();
    assert_eq!(mute.get_name().unwrap(), expected("Silenciar", "Mute"));
    let settings = leview
        .wait_for("the settings", || {
            let settings = leview.settings().ok()?;
            (settings["volume"] == 15).then_some(settings)
        })
        .unwrap();
    assert_eq!(settings["time_display"], "total");
    drop(leview);

    // The next time that Leview starts.
    let settings = r#"{"version":1,"background":false,"volume":5,"time_display":"total"}"#;
    let leview = Leview::start_with_settings(&[fixture("silent.mp4")], settings).unwrap();
    let window = leview.window().unwrap();
    leview
        .wait_for("volume 5", || {
            (number(&leview, &window, "volume").ok()? == 5.0).then_some(())
        })
        .unwrap();
    assert_eq!(
        leview.find("second-time").unwrap().get_name().unwrap(),
        total
    );
}

/// P03/AC-4.
#[test]
fn a_media_worker_ended_from_outside_is_an_error_only_in_its_window() {
    let leview = Leview::start(&[fixture("long.mkv")]).unwrap();
    assert_card(&leview, "long.mkv", [320.0, 200.0]).unwrap();
    let [worker] = children(leview.process()).unwrap()[..] else {
        panic!("the workers are not one");
    };
    let copy = leview.new_file("other.mkv").unwrap();
    fs::copy(fixture("long.mkv"), &copy).unwrap();
    leview.start_later(&[copy]).unwrap();
    assert_card(&leview, "other.mkv", [320.0, 200.0]).unwrap();
    let ended = Command::new("taskkill")
        .args(["/F", "/PID", &worker.to_string()])
        .output()
        .unwrap();
    assert!(ended.status.success());

    let first = leview.titled(&title("long.mkv")).unwrap();
    let error = leview.find_in(&first, "file-error").unwrap();
    assert_eq!(
        error.get_name().unwrap(),
        expected("Este archivo está dañado", "This file is damaged")
    );
    let other = leview.titled(&title("other.mkv")).unwrap();
    let moves = |at| {
        // Its controls come back, with the time.
        other.set_focus().unwrap();
        leview.hover_at("video", at).unwrap();
        sleep(Duration::from_millis(500));
        elapsed(&leview, &other).unwrap()
    };
    let before = moves([0.5, 0.4]);
    sleep(Duration::from_secs(2));
    assert!(moves([0.5, 0.5]) > before, "the other window has stopped");
    assert_card(&leview, "other.mkv", [320.0, 200.0]).unwrap();
}

/// FR-21/AC-6. Windows only says it for the whole desktop, so nothing else may be keeping the screen on.
#[test]
fn the_screen_is_kept_on_only_while_it_plays() {
    let keeps_on = || Desktop::now().unwrap().keeps_screen_on;
    assert!(!keeps_on(), "another program keeps the screen on");
    let leview = Leview::start(&[fixture("long.mkv")]).unwrap();
    let becomes = |wanted: bool, when: &str| {
        leview
            .wait_for(&format!("screen kept on {wanted}, {when}"), || {
                (keeps_on() == wanted).then_some(())
            })
            .unwrap();
    };
    becomes(true, "while it plays");
    pause(&leview).unwrap();
    becomes(false, "while it is paused");
    leview.press(" ").unwrap();
    becomes(true, "when it plays again");
    drop(leview);

    let leview = Leview::start(&[fixture("h264-aac.mp4")]).unwrap();
    leview.find("play-again").unwrap();
    leview
        .wait_for("the screen free at the end", || (!keeps_on()).then_some(()))
        .unwrap();
}

/// P03/AC-6, while it plays.
#[test]
fn a_video_that_plays_follows_the_window_under_its_controls() {
    let leview = Leview::start(&[fixture("long.mkv")]).unwrap();
    let window = leview.window().unwrap();
    let assert_both = |when: &str| {
        let look = || {
            window.set_focus()?;
            // The controls come back, if they were hidden. They hide again soon, and looking at a large screen takes
            // long, so both things are looked for in the same picture.
            leview.hover_at("video", [0.5, 0.4])?;
            leview.hover_at("video", [0.5, 0.5])?;
            let element = leview.find("video")?;
            let picture = Picture::of(&element)?;
            check_corners(&picture, &window, [320.0, 200.0])?;
            check_bar(&leview, &element.get_bounding_rectangle()?, &picture)
        };
        let mut last = Ok(());
        let right = leview.wait_for(when, || {
            last = look();
            last.is_ok().then_some(())
        });
        assert!(right.is_ok(), "{when}: {last:?}");
    };
    let time = || elapsed(&leview, &window).unwrap();
    assert_both("in its first window");
    let start = time();
    for (width, height) in [(900.0, 900.0), (1400.0, 700.0), (700.0, 600.0)] {
        leview.resize(width, height).unwrap();
        assert_both(&format!("with {width} x {height}"));
    }
    leview.press("f").unwrap();
    sleep(Duration::from_millis(700));
    assert_both("in full screen");
    leview.press("f").unwrap();
    sleep(Duration::from_millis(700));
    assert_both("back in its window");
    assert!(time() > start + 2, "it has not gone on playing");
}
