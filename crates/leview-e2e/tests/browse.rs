//! Going through a folder, looking closely at an image and playing an animation, with the real workers. The
//! files are those of `cargo xtask fixtures`.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{env, fs};

use anyhow::{Context, bail, ensure};
use common::expected;
use leview_e2e::{Leview, Picture, Sample, Watch};
use leview_win::process::{children, memory};
use uiautomation::patterns::UIValuePattern;

/// The four corners of the samples, as parts of the width and height, and their colours.
const CORNERS: [([f64; 2], [u8; 3]); 4] = [
    ([0.06, 0.13], [220, 40, 40]),
    ([0.94, 0.13], [40, 170, 70]),
    ([0.06, 0.85], [50, 80, 210]),
    ([0.94, 0.85], [245, 245, 245]),
];
const IMAGE: [f64; 2] = [640.0, 400.0];
const VIDEO: [f64; 2] = [640.0, 360.0];
/// P04/AC-3.
const RESPONSE: Duration = Duration::from_millis(100);
const LONGEST_BLANK: Duration = Duration::from_millis(200);

/// A folder of a test, which ends with this value.
struct Folder(PathBuf);

impl Folder {
    /// With copies of these samples of `target/fixtures`, each one with its new name.
    fn with(files: &[(&str, &str)]) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("leview-e2e-browse-{}-{count}", std::process::id());
        let folder = Self(env::temp_dir().join(name));
        fs::create_dir_all(&folder.0).unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures");
        for (sample, name) in files {
            fs::copy(samples.join(sample), folder.file(name)).unwrap();
        }
        folder
    }

    fn mixed() -> Self {
        let files = ["a.jpg", "b.mp4", "c.mp3", "d.png"];
        let samples = files.map(|name| format!("folder-mixed/{name}"));
        let pairs: Vec<_> = samples.iter().map(String::as_str).zip(files).collect();
        Self::with(&pairs)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn is_like(one: [u8; 3], other: [u8; 3], tolerance: u8) -> bool {
    one.iter()
        .zip(other)
        .all(|(one, other)| one.abs_diff(other) <= tolerance)
}

/// The corners of the samples in the middle of a control. An image is never enlarged, and a video is.
fn check_corners(leview: &Leview, id: &str, size: [f64; 2], enlarge: bool) -> anyhow::Result<()> {
    let picture = Picture::of(&leview.find(id)?)?;
    let [width, height] = picture.size().map(f64::from);
    let fitted = (width / size[0]).min(height / size[1]);
    let scale = if enlarge { fitted } else { fitted.min(1.0) };
    let shown = size.map(|side| side * scale);
    for ([across, down], colour) in CORNERS {
        let x = (width - shown[0]) / 2.0 + across * shown[0];
        let y = (height - shown[1]) / 2.0 + down * shown[1];
        let seen = picture.at(x as u32, y as u32).context("outside")?;
        ensure!(
            is_like(seen, colour, 25),
            "{seen:?} and not {colour:?} at {across}, {down}"
        );
    }
    Ok(())
}

/// Waits until the only window has the name of this file and `check` is right.
fn wait_until_shown(
    leview: &Leview,
    file: &str,
    mut check: impl FnMut() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let title = format!("{file} - Leview");
    let mut last = Ok(());
    let shown = leview.wait_for(file, || {
        let name = leview.window().ok()?.get_name().ok()?;
        last = if name == title {
            check()
        } else {
            Err(anyhow::anyhow!("the title is {name}"))
        };
        last.is_ok().then_some(())
    });
    if let Err(error) = shown {
        bail!("{file}: {last:?}\n{error}");
    }
    ensure!(
        leview.window_count()? == 1,
        "{file} has a window of its own"
    );
    Ok(())
}

fn assert_image(leview: &Leview, file: &str) {
    wait_until_shown(leview, file, || {
        check_corners(leview, "image", IMAGE, false)
    })
    .unwrap();
}

/// It is on screen and its time goes on.
fn assert_plays(leview: &Leview, file: &str) {
    wait_until_shown(leview, file, || {
        check_corners(leview, "video", VIDEO, true)?;
        let time = leview.find("timeline")?.get_pattern::<UIValuePattern>()?;
        let time = time.get_value()?;
        ensure!(!time.starts_with("0:00"), "it is still at {time}");
        Ok(())
    })
    .unwrap();
}

fn assert_error(leview: &Leview, file: &str, reason: &str) {
    wait_until_shown(leview, file, || {
        let name = leview.find("file-error")?.get_name()?;
        ensure!(name == reason, "it says {name}");
        Ok(())
    })
    .unwrap();
}

/// Whether Previous and Next can be used.
fn assert_can_go(leview: &Leview, can_go: [bool; 2]) {
    leview
        .wait_for(&format!("Previous and Next as {can_go:?}"), || {
            let is_enabled = |id| leview.find(id).ok()?.is_enabled().ok();
            ([is_enabled("previous")?, is_enabled("next")?] == can_go).then_some(())
        })
        .unwrap();
}

fn percentage(leview: &Leview) -> anyhow::Result<u32> {
    let name = leview.find("zoom-level")?.get_name()?;
    let digits: String = name.chars().filter(char::is_ascii_digit).collect();
    digits.parse().with_context(|| name)
}

fn wait_for_percentage(leview: &Leview, wanted: u32) {
    leview
        .wait_for(&format!("{wanted} %"), || {
            (percentage(leview).ok()? == wanted).then_some(())
        })
        .unwrap();
}

#[test]
fn next_goes_through_images_and_videos_in_the_same_window() {
    let folder = Folder::mixed();
    let leview = Leview::start(&[folder.file("a.jpg")]).unwrap();
    assert_image(&leview, "a.jpg");
    assert_can_go(&leview, [false, true]);
    let place = leview.window().unwrap().get_bounding_rectangle().unwrap();

    leview.click("next").unwrap();
    assert_plays(&leview, "b.mp4");
    assert_can_go(&leview, [true, true]);
    leview.click("next").unwrap();
    // The song is not in the way.
    assert_image(&leview, "d.png");
    assert_can_go(&leview, [true, false]);

    // And back, with the keys.
    leview.press("{Left}").unwrap();
    assert_plays(&leview, "b.mp4");
    leview.press("{PageUp}").unwrap();
    assert_image(&leview, "a.jpg");
    assert_can_go(&leview, [false, true]);
    leview.press("{Right}").unwrap();
    assert_plays(&leview, "b.mp4");
    leview.press("{PageDown}").unwrap();
    assert_image(&leview, "d.png");
    let now = leview.window().unwrap().get_bounding_rectangle().unwrap();
    assert_eq!(now.to_string(), place.to_string());
}

#[test]
fn a_file_that_was_deleted_outside_is_passed_over() {
    let folder = Folder::mixed();
    let leview = Leview::start(&[folder.file("a.jpg")]).unwrap();
    assert_image(&leview, "a.jpg");
    assert_can_go(&leview, [false, true]);
    fs::remove_file(folder.file("b.mp4")).unwrap();
    leview.click("next").unwrap();
    assert_image(&leview, "d.png");
    leview.click("previous").unwrap();
    assert_image(&leview, "a.jpg");
    drop(leview);

    // The same with an image that is already prepared, and with one that is moved.
    let folder = Folder::with(&[
        ("image/sample.png", "1.png"),
        ("image/animated.gif", "2.gif"),
        ("image/sample.jpg", "3.jpg"),
        ("image/animated.gif", "4.gif"),
        ("image/sample.bmp", "5.bmp"),
    ]);
    let leview = Leview::start(&[folder.file("1.png")]).unwrap();
    assert_image(&leview, "1.png");
    assert_can_go(&leview, [false, true]);
    sleep(Duration::from_secs(1));
    fs::remove_file(folder.file("2.gif")).unwrap();
    leview.click("next").unwrap();
    assert_image(&leview, "3.jpg");
    sleep(Duration::from_secs(1));
    fs::rename(folder.file("4.gif"), folder.file("4.moved")).unwrap();
    leview.click("next").unwrap();
    assert_image(&leview, "5.bmp");
    assert_can_go(&leview, [true, false]);
}

#[test]
fn a_file_that_cannot_be_opened_does_not_stop_the_way() {
    let folder = Folder::with(&[
        ("image/sample.jpg", "a.jpg"),
        ("image/truncated.jpg", "b.jpg"),
        ("image/sample.png", "c.png"),
        ("image/not-an-image.jpg", "d.mp4"),
        ("image/sample.bmp", "e.bmp"),
    ]);
    let damaged = expected("Este archivo está dañado", "This file is damaged");
    let leview = Leview::start(&[folder.file("a.jpg")]).unwrap();
    assert_image(&leview, "a.jpg");
    assert_can_go(&leview, [false, true]);
    leview.click("next").unwrap();
    assert_error(&leview, "b.jpg", damaged);
    assert_can_go(&leview, [true, true]);
    leview.click("previous").unwrap();
    assert_image(&leview, "a.jpg");
    leview.click("next").unwrap();
    assert_error(&leview, "b.jpg", damaged);
    leview.click("next").unwrap();
    assert_image(&leview, "c.png");

    // A video that is not one.
    leview.click("next").unwrap();
    wait_until_shown(&leview, "d.mp4", || {
        leview.find("file-error")?;
        Ok(())
    })
    .unwrap();
    assert_can_go(&leview, [true, true]);
    leview.press("{Right}").unwrap();
    assert_image(&leview, "e.bmp");
}

#[test]
fn the_folder_is_in_the_order_of_the_explorer_without_hidden_files() {
    let folder = Folder::with(&[
        ("image/sample.jpg", "IMG_2.jpg"),
        ("image/sample.jpg", "IMG_3.jpg"),
        ("image/sample.jpg", "IMG_10.jpg"),
    ]);
    let hidden = Command::new("attrib")
        .arg("+h")
        .arg(folder.file("IMG_3.jpg"))
        .status()
        .unwrap();
    assert!(hidden.success());
    let leview = Leview::start(&[folder.file("IMG_2.jpg")]).unwrap();
    assert_image(&leview, "IMG_2.jpg");
    assert_can_go(&leview, [false, true]);
    leview.click("next").unwrap();
    assert_image(&leview, "IMG_10.jpg");
    assert_can_go(&leview, [true, false]);
}

/// Size of the picture in which each place has its own colour.
const MAP: [u32; 2] = [4000, 3000];
/// Side of the squares that share their red and their green.
const CELL: u32 = 16;

/// A BMP in which red and green say the square of each pixel, and blue which one of the square it is.
fn write_map(path: &Path) {
    let [width, height] = MAP;
    let mut file = b"BM".to_vec();
    for number in [54 + width * height * 3, 0, 54, 40, width, height] {
        file.extend(number.to_le_bytes());
    }
    file.extend([1, 0, 24, 0]);
    file.extend([0; 24]);
    for y in (0..height).rev() {
        for x in 0..width {
            let inside = (x % CELL) << 4 | (y % CELL);
            file.extend([inside, y / CELL, x / CELL].map(|part| part as u8));
        }
    }
    fs::write(path, file).unwrap();
}

/// The pixel of the map with this colour, when it is drawn at 100 %.
fn place_of([r, g, b]: [u8; 3]) -> [i32; 2] {
    let cell = CELL as i32;
    [
        i32::from(r) * cell + i32::from(b >> 4),
        i32::from(g) * cell + i32::from(b & 15),
    ]
}

/// Opens the map and shows it at 100 %.
fn open_map(folder: &Folder) -> Leview {
    let file = folder.file("map.bmp");
    write_map(&file);
    let leview = Leview::start_optimised(&[file]).unwrap();
    leview.find("image").unwrap();
    leview.invoke("actual-size").unwrap();
    wait_for_percentage(&leview, 100);
    wait_for_exact(&leview);
    leview
}

/// Waits until the middle of the stage has the pixels of the file, not some that are stretched.
fn wait_for_exact(leview: &Leview) -> [i32; 2] {
    leview
        .wait_for("the exact picture", || {
            let picture = Picture::of(&leview.find("image").ok()?).ok()?;
            let [x, y] = picture.size().map(|side| side / 2);
            let place = place_of(picture.at(x, y)?);
            let next = place_of(picture.at(x + 1, y + 1)?);
            (next == [place[0] + 1, place[1] + 1]).then_some(place)
        })
        .unwrap()
}

/// The point of the map that is on a pixel of the screen, found by the next edge of a square.
fn point_under(picture: &Picture, at: [u32; 2], zoom: f64) -> anyhow::Result<[f64; 2]> {
    let mut point = [0.0; 2];
    for axis in 0..2 {
        let seen = |step: u32| {
            let mut at = at;
            at[axis] += step;
            Some(picture.at(at[0], at[1])?[axis])
        };
        let here = seen(0).context("outside")?;
        // What is between two squares has a colour between theirs, only for a pixel or two.
        let furthest = (f64::from(CELL) * zoom) as u32 + 3;
        let edge = (1..=furthest)
            .find(|step| seen(*step).is_some_and(|colour| colour > here))
            .context("there is no edge")?;
        point[axis] = (f64::from(here) + 1.0) * f64::from(CELL) - (f64::from(edge) - 0.5) / zoom;
    }
    Ok(point)
}

#[test]
fn the_wheel_leaves_the_point_that_is_under_the_pointer() {
    let folder = Folder::with(&[]);
    let file = folder.file("map.bmp");
    write_map(&file);
    let leview = Leview::start_optimised(&[file]).unwrap();
    leview.find("image").unwrap();
    sleep(Duration::from_millis(500));

    let mut report = Vec::new();
    for at in [[0.35, 0.3], [0.62, 0.72]] {
        leview.invoke("fit").unwrap();
        sleep(Duration::from_millis(500));
        leview.hover_at("image", at).unwrap();
        let mut before: Option<([f64; 2], f64)> = None;
        for notches in [0, 3, 4, 3, -5, -2] {
            if notches != 0 {
                leview.turn_wheel(notches).unwrap();
            }
            // For the exact picture to come.
            sleep(Duration::from_millis(700));
            let percent = percentage(&leview).unwrap();
            let zoom = f64::from(percent) / 100.0;
            let picture = Picture::of(&leview.find("image").unwrap()).unwrap();
            let [width, height] = picture.size().map(f64::from);
            let place = [(width * at[0]) as u32, (height * at[1]) as u32];
            let seen = point_under(&picture, place, zoom).unwrap();
            let (last, last_zoom) = before.replace((seen, zoom)).unwrap_or((seen, zoom));
            // The place is known to about a pixel of the screen in each of the two sizes. In the smaller one it
            // is worth more of the image.
            let smaller = zoom.min(last_zoom);
            let moved = [0, 1].map(|axis| (seen[axis] - last[axis]).abs() * smaller);
            report.push(format!("{percent} %: {seen:?}, moved {moved:?} px"));
            assert!(
                moved.iter().all(|moved| *moved <= 2.0),
                "{at:?}: {report:#?}"
            );
            assert!(
                match notches {
                    0 => true,
                    1.. => zoom > last_zoom,
                    _ => zoom < last_zoom,
                },
                "{notches} notches: {report:#?}"
            );
        }
    }
    println!("{report:#?}");
}

/// How long the picture took to be where the pointer was, at the worst moment, and how far it was from it at
/// the end.
fn drag_delay(samples: &[Sample]) -> anyhow::Result<(Duration, [i32; 2], usize)> {
    let first = samples.first().context("nothing was seen")?;
    let start = place_of(first.middle[0])[0];
    let pointer = |sample: &Sample| sample.pointer[0] - first.pointer[0];
    let towards = pointer(samples.last().context("nothing was seen")?).signum();
    let mut worst = Duration::ZERO;
    let mut late = 0;
    for (index, sample) in samples.iter().enumerate() {
        let [here, next] = sample.middle.map(|colour| place_of(colour)[0]);
        let is_exact = next == here + 1;
        // A stretched picture says only the square, and here the worst part of it is taken.
        let moved = if is_exact {
            (start - here) * towards
        } else {
            late += 1;
            let left = i32::from(sample.middle[0][0]) * CELL as i32;
            (start - left) * towards - CELL as i32
        };
        // When the pointer went further than that for the first time.
        let gone = samples[..index]
            .iter()
            .find(|before| pointer(before) * towards > moved + 1);
        if let Some(gone) = gone {
            worst = worst.max(sample.from.saturating_duration_since(gone.from));
        }
    }
    let last = samples.last().context("nothing was seen")?;
    let picture = place_of(last.middle[0]);
    let origin = place_of(first.middle[0]);
    let left = [0, 1]
        .map(|axis| (origin[axis] - picture[axis]) - (last.pointer[axis] - first.pointer[axis]));
    Ok((worst, left, late))
}

/// The longest time in which a part of the stage had nothing.
fn longest_blank(watched: &[leview_e2e::Coverage]) -> (Duration, f64) {
    let mut longest = Duration::ZERO;
    let mut since: Option<Instant> = None;
    let mut largest = 0.0_f64;
    for seen in watched {
        largest = largest.max(seen.blank);
        if seen.blank > 0.002 {
            let since = *since.get_or_insert(seen.at);
            longest = longest.max(seen.at - since);
        } else {
            since = None;
        }
    }
    (longest, largest)
}

/// How far from the middle a drag can start to end as far on the other side, as parts of the stage: no more than
/// what is left of the image, which is little on a large screen, so that it can go as far as the pointer.
fn furthest_drag(leview: &Leview) -> anyhow::Result<[f64; 2]> {
    const FURTHEST: f64 = 0.2;
    let middle = wait_for_exact(leview);
    let stage = Picture::of(&leview.find("image")?)?.size();
    let far = [0, 1].map(|axis| {
        let stage = f64::from(stage[axis]);
        // The pointer goes to whole pixels.
        let left = f64::from(MAP[axis]) - f64::from(middle[axis]) - stage / 2.0 - 4.0;
        (left / stage / 2.0).min(FURTHEST)
    });
    ensure!(
        far.iter().all(|far| *far > 0.0),
        "the image has no room to be dragged"
    );
    Ok(far)
}

/// Drags and pans at 100 % and checks both limits of P04/AC-3.
fn assert_follows(leview: &Leview, when: &str) {
    let far = furthest_drag(leview).unwrap();
    let [start, end] = [far.map(|part| 0.5 + part), far.map(|part| 0.5 - part)];
    for (from, to) in [(start, end), (end, start)] {
        wait_for_exact(leview);
        leview.hover_at("image", from).unwrap();
        sleep(Duration::from_millis(200));
        let watch = leview.watch("image").unwrap();
        leview.drag_in("image", from, to).unwrap();
        sleep(Duration::from_millis(400));
        let (samples, coverages) = watch.stop().unwrap();
        let (worst, left, late) = drag_delay(&samples).unwrap();
        let (blank, part) = longest_blank(&coverages);
        println!(
            "{when}, drag: at most {worst:?} behind, {left:?} px away at the end, blank for {blank:?} \
             ({part:.4} of it); {} looks, {late} not exact, {} whole",
            samples.len(),
            coverages.len()
        );
        assert!(worst < RESPONSE, "{when}: {worst:?} behind the pointer");
        assert!(
            left.iter().all(|left| left.abs() <= 2),
            "{when}: {left:?} px from the pointer"
        );
        assert!(blank <= LONGEST_BLANK, "{when}: blank for {blank:?}");
    }
    // Once to see whether a part is blank, and again to measure how soon it moves.
    for (whole, (key, axis, towards)) in [true, false].into_iter().flat_map(|whole| {
        [
            ("Right", 0, 1),
            ("Left", 0, -1),
            ("Down", 1, 1),
            ("Up", 1, -1),
        ]
        .map(|key| (whole, key))
    }) {
        let before = wait_for_exact(leview);
        let watch: Watch = if whole {
            leview.watch("image").unwrap()
        } else {
            leview.watch_middle("image").unwrap()
        };
        sleep(Duration::from_millis(100));
        let sent = leview.press_at_once(&format!("{{Ctrl}}{{{key}}}")).unwrap();
        sleep(Duration::from_millis(500));
        let (samples, coverages) = watch.stop().unwrap();
        let changed = samples
            .iter()
            .find(|sample| sample.from > sent && sample.middle != samples[0].middle)
            .map(|sample| sample.to - sent);
        let after = wait_for_exact(leview);
        let (blank, _) = longest_blank(&coverages);
        println!(
            "{when}, Ctrl + {key}: {before:?} to {after:?} in {changed:?}, blank for {blank:?}"
        );
        assert!((after[axis] - before[axis]) * towards > 50, "{when}: {key}");
        assert_eq!(after[1 - axis], before[1 - axis], "{when}: {key}");
        assert!(
            changed.is_some_and(|changed| whole || changed < RESPONSE),
            "{when}: {key} took {changed:?}"
        );
        assert!(blank <= LONGEST_BLANK, "{when}: blank for {blank:?}");
    }
}

#[test]
fn the_image_follows_the_pointer_and_the_keys() {
    let folder = Folder::with(&[]);
    let leview = open_map(&folder);
    assert_follows(&leview, "in a window");
    leview.press("{F11}").unwrap();
    wait_for_full_screen(&leview, true);
    leview.press("{F11}").unwrap();
    wait_for_full_screen(&leview, false);
    leview.invoke("full-screen").unwrap();
    wait_for_full_screen(&leview, true);
    assert_follows(&leview, "in full screen");
}

fn is_full_screen(leview: &Leview) -> anyhow::Result<bool> {
    let (width, height) = uiautomation::inputs::get_screen_size()?;
    let image = leview.find("image")?.get_bounding_rectangle()?;
    Ok([image.get_left(), image.get_top()] == [0, 0]
        && [image.get_right(), image.get_bottom()] == [width, height])
}

fn wait_for_full_screen(leview: &Leview, wanted: bool) {
    leview
        .wait_for(&format!("full screen: {wanted}"), || {
            (is_full_screen(leview).ok()? == wanted).then_some(())
        })
        .unwrap();
    sleep(Duration::from_millis(300));
}

#[test]
fn full_screen_shows_only_the_image_and_escape_goes_back() {
    let folder = Folder::with(&[("image/sample.png", "1.png"), ("image/sample.jpg", "2.jpg")]);
    let leview = Leview::start(&[folder.file("1.png")]).unwrap();
    assert_image(&leview, "1.png");
    assert_can_go(&leview, [false, true]);
    let before = leview.window().unwrap().get_bounding_rectangle().unwrap();

    for press in ["{F11}", "button"] {
        if press == "button" {
            leview.click("full-screen").unwrap();
        } else {
            leview.press(press).unwrap();
        }
        wait_for_full_screen(&leview, true);
        let parts = leview
            .parts_of_window(&leview.window().unwrap())
            .unwrap()
            .iter()
            .filter_map(|part| part.get_automation_id().ok())
            .filter(|id| !id.is_empty() && id != "image")
            .collect::<Vec<_>>();
        assert!(parts.is_empty(), "besides the image there is {parts:?}");
        check_corners(&leview, "image", IMAGE, false).unwrap();
        // All the rest is black.
        let picture = Picture::of(&leview.find("image").unwrap()).unwrap();
        let [width, height] = picture.size();
        let black = picture.count(0) as f64;
        let around = f64::from(width * height) - IMAGE[0] * IMAGE[1];
        assert!(black >= around * 0.999, "{black} of {around} are black");

        leview.press("{Esc}").unwrap();
        leview
            .wait_for("the window again", || {
                let now = leview.window().ok()?.get_bounding_rectangle().ok()?;
                (now.to_string() == before.to_string()).then_some(())
            })
            .unwrap();
        leview.find("next").unwrap();
        assert_image(&leview, "1.png");
    }

    leview.press("{F11}").unwrap();
    wait_for_full_screen(&leview, true);
    leview.press("{Right}").unwrap();
    assert_image(&leview, "2.jpg");
    assert!(is_full_screen(&leview).unwrap());
}

#[test]
fn each_zoom_can_be_reached_and_is_said() {
    let folder = Folder::with(&[("image/photo-12mp.jpg", "photo.jpg")]);
    let leview = Leview::start_optimised(&[folder.file("photo.jpg")]).unwrap();
    leview.find("image").unwrap();
    let fitted = percentage(&leview).unwrap();
    assert!(fitted < 50, "{fitted} %");
    leview.click("actual-size").unwrap();
    wait_for_percentage(&leview, 100);
    for _ in 0..16 {
        leview.invoke("zoom-in").unwrap();
    }
    wait_for_percentage(&leview, 3200);
    leview.click("actual-size").unwrap();
    wait_for_percentage(&leview, 100);
    leview.press("+").unwrap();
    wait_for_percentage(&leview, 125);
    leview.press("-").unwrap();
    wait_for_percentage(&leview, 100);
    leview.click("fit").unwrap();
    wait_for_percentage(&leview, fitted);
    for _ in 0..16 {
        leview.invoke("zoom-out").unwrap();
    }
    wait_for_percentage(&leview, 10);
}

/// Which step of the moving dot of the animated samples is on screen.
fn dot_step(leview: &Leview) -> anyhow::Result<u32> {
    let picture = Picture::of(&leview.find("image")?)?;
    let [width, height] = picture.size();
    let left = (width - 160) / 2;
    (0..6)
        .find(|step| {
            picture
                .at(left + 20 + step * 24, height / 2)
                .is_some_and(|seen| is_like(seen, [230, 60, 60], 12))
        })
        .context("there is no dot")
}

/// The middle of the image, without the names of the buttons that come out over its lower part.
fn middle_seen(leview: &Leview) -> Vec<u8> {
    let picture = Picture::of(&leview.find("image").unwrap()).unwrap();
    let [width, height] = picture.size();
    (height / 2 - 50..height / 2 + 50)
        .flat_map(|y| (width / 2 - 80..width / 2 + 80).map(move |x| (x, y)))
        .filter_map(|(x, y)| picture.at(x, y))
        .flatten()
        .collect()
}

#[test]
fn an_animation_plays_and_stays_still_while_it_is_paused() {
    let folder = Folder::with(&[
        ("image/animated.gif", "1.gif"),
        ("image/animated.png", "2.png"),
        ("image/animated.webp", "3.webp"),
    ]);
    let leview = Leview::start(&[folder.file("1.gif")]).unwrap();
    for (name, has_dot) in [("1.gif", true), ("2.png", true), ("3.webp", false)] {
        wait_until_shown(&leview, name, || {
            leview.find("play")?;
            Ok(())
        })
        .unwrap();
        if has_dot {
            // Six frames of 100 ms.
            let (start, mut last, mut steps) = (Instant::now(), None, 0);
            while start.elapsed() < Duration::from_secs(3) {
                let step = dot_step(&leview).unwrap();
                if let Some(last) = last {
                    steps += (step + 6 - last) % 6;
                }
                last = Some(step);
            }
            let each = start.elapsed().as_millis() / u128::from(steps.max(1));
            println!("{name}: a frame every {each} ms");
            assert!(
                (90..=112).contains(&each),
                "{name}: a frame every {each} ms"
            );
        } else {
            let first = middle_seen(&leview);
            leview
                .wait_for("another frame", || {
                    (middle_seen(&leview) != first).then_some(())
                })
                .unwrap();
        }
        for with_key in [true, false] {
            let toggle = |state| {
                if with_key {
                    leview.press(" ").unwrap();
                } else {
                    leview.click("play").unwrap();
                }
                leview
                    .wait_for(state, || {
                        (leview.find("play").ok()?.get_name().ok()? == state).then_some(())
                    })
                    .unwrap();
            };
            toggle(expected("Reproducir", "Play"));
            sleep(Duration::from_millis(200));
            let still = middle_seen(&leview);
            for _ in 0..8 {
                sleep(Duration::from_millis(150));
                assert!(middle_seen(&leview) == still, "{name} moved in its pause");
            }
            toggle(expected("Pausa", "Pause"));
            leview
                .wait_for("the movement again", || {
                    (middle_seen(&leview) != still).then_some(())
                })
                .unwrap();
        }
        if name != "3.webp" {
            leview.click("next").unwrap();
        }
    }
}

/// P04/AC-5: 500 frames of 160 x 100 would be 32 MB if they were kept.
#[test]
fn a_long_animation_takes_no_more_memory_with_each_frame() {
    let folder = Folder::with(&[("image/many-frames.gif", "many.gif")]);
    let leview = Leview::start_optimised(&[folder.file("many.gif")]).unwrap();
    leview.find("play").unwrap();
    let all = children(leview.process()).unwrap();
    let [worker] = all[..] else {
        panic!("{all:?}");
    };
    sleep(Duration::from_secs(2));
    let mut private = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(62) {
        private.push(memory(worker).unwrap().private >> 10);
        sleep(Duration::from_secs(4));
    }
    println!("KB of the worker, every 4 s: {private:?}");
    let first = private[0];
    let largest = private.iter().max().copied().unwrap();
    assert!(largest < first + 4096, "{private:?}");
    let before = middle_seen(&leview);
    leview
        .wait_for("that it still plays", || {
            (middle_seen(&leview) != before).then_some(())
        })
        .unwrap();
}

/// Nothing is prepared while an animation plays, so this is slower than going from one photograph to another.
#[test]
fn a_photograph_after_an_animation_is_shown() {
    let folder = Folder::with(&[
        ("image/animated.gif", "1.gif"),
        ("image/photo-12mp.jpg", "2.jpg"),
    ]);
    let leview = Leview::start_optimised(&[folder.file("1.gif")]).unwrap();
    assert_can_go(&leview, [false, true]);
    let mut changes = Vec::new();
    for round in 0..7 {
        sleep(Duration::from_secs(1));
        leview.invoke("next").unwrap();
        let shown = leview
            .wait_for("the photograph", || {
                leview
                    .times_of("image_visible")
                    .ok()?
                    .get(round * 2 + 1)
                    .copied()
            })
            .unwrap();
        let asked = leview.times_of("input").unwrap()[round * 2];
        changes.push((shown - asked) / 1000);
        sleep(Duration::from_millis(300));
        leview.invoke("previous").unwrap();
        leview
            .wait_for("the animation", || {
                leview
                    .times_of("image_visible")
                    .ok()?
                    .get(round * 2 + 2)
                    .copied()
            })
            .unwrap();
    }
    println!("ms from an animation to a photograph of 12 megapixels: {changes:?}");
    changes.sort_unstable();
    // There is no target for this change. This only says that it does not stop.
    assert!(changes[3] < 1000, "{changes:?}");
}
