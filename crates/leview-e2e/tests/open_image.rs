//! What a person sees when opening images: the picture itself, the reason when it cannot be shown, and which
//! window each file goes to. The pictures are those of `cargo xtask fixtures`.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use common::expected;
use leview_e2e::{Leview, Picture};
use leview_win::process::{children, memory};
use leview_win::sandbox::is_confined;
use uiautomation::UIElement;
use uiautomation::patterns::UITransformPattern;

const NO_ARGS: [&str; 0] = [];

/// The background of the stage and the two colours of the grid, in light and in dark.
const STAGES: [[u8; 3]; 2] = [[0xE3; 3], [0x10; 3]];
const GRIDS: [[[u8; 3]; 2]; 2] = [[[0xFF; 3], [0xD4; 3]], [[0x3A; 3], [0x2A; 3]]];

/// Points of the picture of the samples, as parts of its width and height, and their colours. The four
/// corners are different, so a turn, a cut or another colour shows. The last ones are next to the edges.
const CARD: [([f64; 2], [u8; 3]); 9] = [
    ([0.0625, 0.1], [220, 40, 40]),
    ([0.9375, 0.1], [40, 170, 70]),
    ([0.0625, 0.9], [50, 80, 210]),
    ([0.9375, 0.9], [245, 245, 245]),
    ([0.5, 0.5], [140, 120, 120]),
    ([0.01, 0.015], [220, 40, 40]),
    ([0.99, 0.015], [40, 170, 70]),
    ([0.01, 0.985], [50, 80, 210]),
    ([0.99, 0.985], [245, 245, 245]),
];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures/image")
        .join(name)
        .canonicalize()
        .map(|path| PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\")))
        .unwrap_or_default()
}

fn title(file: &str) -> String {
    format!("{file} - Leview")
}

fn is_like(one: [u8; 3], other: [u8; 3], tolerance: u8) -> bool {
    one.iter()
        .zip(other)
        .all(|(one, other)| one.abs_diff(other) <= tolerance)
}

/// The picture on screen and where an image of `size` pixels must be in it: whole and in the middle, never
/// larger than it is.
fn place(stage: &Picture, size: [u32; 2]) -> [f64; 4] {
    let [stage_width, stage_height] = stage.size().map(f64::from);
    let [width, height] = size.map(f64::from);
    let scale = (stage_width / width).min(stage_height / height).min(1.0);
    let (width, height) = (width * scale, height * scale);
    [
        (stage_width - width) / 2.0,
        (stage_height - height) / 2.0,
        width,
        height,
    ]
}

/// Checks that a window shows these colours, and the stage right outside the image.
fn check(
    window: &UIElement,
    image: &UIElement,
    size: [u32; 2],
    points: &[([f64; 2], [u8; 3])],
    tolerance: u8,
) -> anyhow::Result<()> {
    window.set_focus()?;
    let stage = Picture::of(image)?;
    let [left, top, width, height] = place(&stage, size);
    for ([across, down], colour) in points {
        let (x, y) = (left + across * width, top + down * height);
        let seen = stage.at(x as u32, y as u32).context("outside the stage")?;
        ensure!(
            is_like(seen, *colour, tolerance),
            "{seen:?} and not {colour:?} at {across}, {down}"
        );
    }
    let (middle_x, middle_y) = (left + width / 2.0, top + height / 2.0);
    for (x, y) in [
        (left - 4.0, middle_y),
        (left + width + 4.0, middle_y),
        (middle_x, top - 4.0),
        (middle_x, top + height + 4.0),
    ] {
        if x < 0.0 || y < 0.0 {
            continue;
        }
        if let Some(seen) = stage.at(x as u32, y as u32) {
            ensure!(STAGES.contains(&seen), "{seen:?} outside the image");
        }
    }
    Ok(())
}

/// Waits until the window of `file` shows these colours.
fn assert_shows(
    leview: &Leview,
    file: &str,
    size: [u32; 2],
    points: &[([f64; 2], [u8; 3])],
    tolerance: u8,
) -> anyhow::Result<()> {
    let window = leview.titled(&title(file))?;
    let image = leview.find_in(&window, "image")?;
    let mut last = Ok(());
    let shown = leview.wait_for(file, || {
        last = check(&window, &image, size, points, tolerance);
        last.is_ok().then_some(())
    });
    if let Err(error) = shown {
        bail!("{file}: {last:?}\n{error}");
    }
    Ok(())
}

fn assert_card(leview: &Leview, file: &str) -> anyhow::Result<()> {
    assert_shows(leview, file, [640, 400], &CARD, 12)
}

fn assert_error(leview: &Leview, file: &str, reason: &str) -> anyhow::Result<()> {
    let window = leview.titled(&title(file))?;
    let error = leview.find_in(&window, "file-error")?;
    assert_eq!(error.get_name()?, reason, "{file}");
    Ok(())
}

fn resize(window: &UIElement, width: f64, height: f64) -> anyhow::Result<()> {
    Ok(window
        .get_pattern::<UITransformPattern>()?
        .resize(width, height)?)
}

fn wait_for_windows(leview: &Leview, count: usize) -> anyhow::Result<()> {
    leview.wait_for(&format!("window number {count}"), || {
        (leview.window_count().ok()? == count).then_some(())
    })
}

/// A BMP of 24 bits with the picture of the samples in another size.
fn large_card(width: u32, height: u32) -> Vec<u8> {
    let row = (width * 3).next_multiple_of(4);
    let mut file = bmp_header(width, height, 24, 0, row * height, 0);
    for y in (0..height).rev() {
        let start = file.len();
        for x in 0..width {
            let (across, down) = (x * 640 / width, y * 400 / height);
            let [r, g, b] = match (across < 80, across >= 560, down < 80, down >= 320) {
                (true, _, true, _) => [220, 40, 40],
                (_, true, true, _) => [40, 170, 70],
                (true, _, _, true) => [50, 80, 210],
                (_, true, _, true) => [245, 245, 245],
                _ => [
                    (60 + across * 160 / 640) as u8,
                    120,
                    (180 - down * 120 / 400) as u8,
                ],
            };
            file.extend([b, g, r]);
        }
        file.resize(start + row as usize, 0);
    }
    file
}

/// A small file with a very large picture of one colour, which takes long to read.
fn slow_picture(side: u32) -> Vec<u8> {
    let mut row = Vec::new();
    let mut left = side;
    while left > 0 {
        let run = left.min(255);
        row.extend([run as u8, 1]);
        left -= run;
    }
    row.extend([0, 0]);
    let pixels = row.repeat(side as usize);
    let mut file = bmp_header(side, side, 8, 1, pixels.len() as u32 + 2, 2);
    file.extend([0, 0, 0, 0, 40, 120, 200, 0]);
    file.extend(pixels);
    file.extend([0, 1]);
    file
}

fn bmp_header(
    width: u32,
    height: u32,
    bits: u16,
    compression: u32,
    bytes: u32,
    colours: u32,
) -> Vec<u8> {
    let start = 54 + colours * 4;
    let mut header = b"BM".to_vec();
    for number in [start + bytes, 0, start, 40, width, height] {
        header.extend(number.to_le_bytes());
    }
    header.extend(1_u16.to_le_bytes());
    header.extend(bits.to_le_bytes());
    for number in [compression, bytes, 0, 0, colours, 0] {
        header.extend(number.to_le_bytes());
    }
    header
}

#[test]
fn each_format_shows_its_picture() {
    for name in [
        "sample.png",
        "sample.jpg",
        "sample.gif",
        "sample.webp",
        "sample.bmp",
        "sample.tif",
        "pages.tif",
        "deep.png",
    ] {
        let leview = Leview::start(&[fixture(name)]).unwrap();
        assert_card(&leview, name).unwrap();
    }
    let leview = Leview::start(&[fixture("sample.ico")]).unwrap();
    assert_shows(&leview, "sample.ico", [256, 256], &CARD, 12).unwrap();
    // An animation passes by its first frame, whose dot is at the left.
    let leview = Leview::start(&[fixture("animated.gif")]).unwrap();
    let dots = [([0.125, 0.5], [230, 60, 60]), ([0.875, 0.5], [30, 40, 60])];
    assert_shows(&leview, "animated.gif", [160, 100], &dots, 12).unwrap();
}

/// FR-05/AC-1 and P09/AC-1.
#[test]
fn each_format_that_came_later_shows_its_picture() {
    for name in [
        "sample.heic",
        "deep.heic",
        "tiles.heic",
        "sample.avif",
        "deep.avif",
        "sample.jxl",
        "sample.jp2",
        "sample.tga",
        "sample.dds",
        "sample.exr",
        "sample.hdr",
        "sample.qoi",
        "sample.ppm",
        "small.dng",
    ] {
        let leview = Leview::start(&[fixture(name)]).unwrap();
        assert_card(&leview, name).unwrap();
    }
}

/// P09/AC-3 and P09/AC-2.
#[test]
fn a_drawing_is_shown_without_what_is_outside_and_its_worker_is_confined() {
    let leview = Leview::start(&[fixture("outside.svg")]).unwrap();
    let green = [40, 170, 70];
    let points = [[0.1, 0.1], [0.75, 0.25], [0.75, 0.75], [0.5, 0.9]].map(|point| (point, green));
    assert_shows(&leview, "outside.svg", [320, 200], &points, 2).unwrap();
    let workers = children(leview.process()).unwrap();
    assert!(!workers.is_empty());
    for worker in workers {
        assert!(is_confined(worker).unwrap(), "process {worker}");
    }
}

#[test]
fn a_photo_is_upright_with_the_colours_of_its_profile_and_its_real_format() {
    for name in [
        "rotated-exif.jpg",
        "profile-adobe-rgb.jpg",
        "png-named.jpg",
        "rotated.heic",
        "rotated.avif",
        "profile-adobe-rgb.heic",
        "profile-adobe-rgb.avif",
    ] {
        let leview = Leview::start(&[fixture(name)]).unwrap();
        assert_card(&leview, name).unwrap();
    }
}

#[test]
fn the_grid_shows_through_a_transparent_image() {
    for name in ["transparent.png", "transparent.heic", "transparent.avif"] {
        assert_grid(name).unwrap();
    }
}

/// P09/AC-1: the same through the formats without a promise.
#[test]
fn the_grid_shows_through_the_formats_that_came_later() {
    for name in [
        "transparent.jxl",
        "transparent.jp2",
        "transparent.tga",
        "transparent.dds",
        "transparent.qoi",
        "transparent.pam",
    ] {
        assert_grid(name).unwrap();
    }
}

/// The edge between two colours in the middle of the drawing, as it is on screen at 1600 %.
#[test]
fn a_drawing_is_sharp_when_it_is_enlarged() {
    const LEFT: [u8; 3] = [220, 40, 40];
    const RIGHT: [u8; 3] = [40, 170, 70];
    let leview = Leview::start(&NO_ARGS).unwrap();
    let file = leview.new_file("edge.svg").unwrap();
    let drawing = r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400">
        <rect width="640" height="400" fill="#28aa46"/><rect width="320" height="400" fill="#dc2828"/></svg>"##;
    fs::write(&file, drawing).unwrap();
    leview.start_later(&[file]).unwrap();
    let halves = [([0.25, 0.5], LEFT), ([0.75, 0.5], RIGHT)];
    assert_shows(&leview, "edge.svg", [640, 400], &halves, 2).unwrap();

    leview.invoke("actual-size").unwrap();
    let percentage = || {
        let name = leview.find("zoom-level").ok()?.get_name().ok()?;
        let digits: String = name.chars().filter(char::is_ascii_digit).collect();
        digits.parse::<u32>().ok()
    };
    leview
        .wait_for("1600 %", || {
            if percentage()? >= 1600 {
                return Some(());
            }
            leview.invoke("zoom-in").ok()?;
            None
        })
        .unwrap();
    let image = leview.find("image").unwrap();
    let mut between = usize::MAX;
    let sharp = leview.wait_for("a sharp edge", || {
        let stage = Picture::of(&image).ok()?;
        let [width, height] = stage.size();
        let row: Vec<_> = (0..width).filter_map(|x| stage.at(x, height / 3)).collect();
        let has = |colour| row.iter().any(|seen| is_like(*seen, colour, 2));
        between = row
            .iter()
            .filter(|seen| !is_like(**seen, LEFT, 2) && !is_like(**seen, RIGHT, 2))
            .count();
        // Enlarged from its size at 100 %, there would be about 16 pixels of other colours.
        (has(LEFT) && has(RIGHT) && between <= 2).then_some(())
    });
    if let Err(error) = sharp {
        panic!("{between} pixels between the two colours\n{error}");
    }
}

fn assert_grid(name: &str) -> anyhow::Result<()> {
    let leview = Leview::start(&[fixture(name)])?;
    // The middle of the disc is opaque.
    let disc = [([0.5, 0.5], [240, 120, 30])];
    assert_shows(&leview, name, [640, 400], &disc, 4)?;
    let stage = Picture::of(&leview.find("image")?)?;
    let [left, top, ..] = place(&stage, [640, 400]).map(|side| side as u32);
    // A corner of the image, where nothing of the disc is.
    let corner: Vec<_> = (2..60)
        .flat_map(|y| (2..60).map(move |x| (x, y)))
        .filter_map(|(x, y)| stage.at(left + x, top + y))
        .collect();
    let share = |colour| corner.iter().filter(|seen| **seen == colour).count() * 100 / corner.len();
    let grid = GRIDS.map(|grid| grid.map(share));
    ensure!(
        grid.iter().any(|[a, b]| *a > 30 && *b > 30),
        "{name}, percentages of the grid: {grid:?}"
    );
    Ok(())
}

#[test]
fn a_large_image_is_whole_and_follows_the_size_of_the_window() {
    let leview = Leview::start(&NO_ARGS).unwrap();
    let file = leview.new_file("large.bmp").unwrap();
    fs::write(&file, large_card(4000, 2500)).unwrap();
    leview.start_later(&[file]).unwrap();
    assert_shows(&leview, "large.bmp", [4000, 2500], &CARD, 12).unwrap();
    leview.resize(700.0, 700.0).unwrap();
    assert_shows(&leview, "large.bmp", [4000, 2500], &CARD, 12).unwrap();
}

#[test]
fn a_file_that_cannot_be_opened_says_its_name_and_why() {
    let unsupported = expected(
        "Leview no puede abrir este formato",
        "Leview can’t open this format",
    );
    let damaged = expected("Este archivo está dañado", "This file is damaged");
    let too_large = expected(
        "Este archivo es demasiado grande para Leview",
        "This file is too large for Leview",
    );
    for (name, reason) in [
        ("not-an-image.jpg", unsupported),
        ("truncated.jpg", damaged),
        ("too-large.png", too_large),
    ] {
        let leview = Leview::start(&[fixture(name)]).unwrap();
        assert_error(&leview, name, reason).unwrap();
        let texts: Vec<_> = leview
            .parts_of("file-error")
            .unwrap()
            .iter()
            .filter_map(|part| part.get_name().ok())
            .collect();
        assert!(texts.iter().any(|text| text == name), "{texts:?}");
        // Nothing is reserved for the pixels that a header declares (P02/AC-4).
        for worker in children(leview.process()).unwrap() {
            let peak = memory(worker).unwrap().peak;
            assert!(peak < 64 << 20, "{name} took {} MB", peak >> 20);
        }
    }

    let leview = Leview::start(&NO_ARGS).unwrap();
    let file = leview.new_file("private.png").unwrap();
    fs::copy(fixture("sample.png"), &file).unwrap();
    // Nobody may read it. It goes away with the folder of the test.
    let denied = Command::new("icacls")
        .arg(&file)
        .args(["/deny", "*S-1-1-0:(RD)"])
        .output()
        .unwrap();
    assert!(denied.status.success());
    leview.start_later(&[file]).unwrap();
    let reason = expected(
        "No tienes permiso para abrir este archivo",
        "You don’t have permission to open this file",
    );
    assert_error(&leview, "private.png", reason).unwrap();
}

#[test]
fn a_window_keeps_its_image_when_another_file_is_opened_in_each_way() {
    let leview = Leview::start(&[fixture("sample.png")]).unwrap();
    assert_card(&leview, "sample.png").unwrap();
    let first = leview.titled(&title("sample.png")).unwrap();
    let place = first.get_bounding_rectangle().unwrap().to_string();

    // Dropped on it.
    let dropped = fixture("sample.jpg");
    leview.drop_files(&[&dropped], "image", || Ok(())).unwrap();
    wait_for_windows(&leview, 2).unwrap();
    assert_card(&leview, "sample.jpg").unwrap();
    assert_card(&leview, "sample.png").unwrap();

    // With the Open command, from the first window, which the check has just left in front.
    leview.press("{Ctrl}o").unwrap();
    leview.choose(&fixture("sample.bmp")).unwrap();
    wait_for_windows(&leview, 3).unwrap();
    assert_card(&leview, "sample.bmp").unwrap();

    // Two from the command line.
    leview
        .start_later(&[fixture("sample.webp"), fixture("truncated.jpg")])
        .unwrap();
    wait_for_windows(&leview, 5).unwrap();
    assert_card(&leview, "sample.webp").unwrap();
    let damaged = expected("Este archivo está dañado", "This file is damaged");
    assert_error(&leview, "truncated.jpg", damaged).unwrap();

    // An error in one of them leaves the others as they were, and working (FR-06/AC-3).
    for name in ["sample.jpg", "sample.bmp", "sample.webp", "sample.png"] {
        assert_card(&leview, name).unwrap();
    }
    assert_eq!(first.get_bounding_rectangle().unwrap().to_string(), place);
    resize(&first, 600.0, 700.0).unwrap();
    assert_card(&leview, "sample.png").unwrap();
}

#[test]
fn a_start_screen_is_used_for_the_first_file() {
    let from_command_line = Leview::start(&NO_ARGS).unwrap();
    from_command_line.find("open").unwrap();
    from_command_line
        .start_later(&[fixture("sample.png")])
        .unwrap();
    assert_card(&from_command_line, "sample.png").unwrap();
    assert_eq!(from_command_line.window_count().unwrap(), 1);
    drop(from_command_line);

    let with_the_dialog = Leview::start(&NO_ARGS).unwrap();
    with_the_dialog.invoke("open").unwrap();
    with_the_dialog.choose(&fixture("sample.png")).unwrap();
    assert_card(&with_the_dialog, "sample.png").unwrap();
    assert_eq!(with_the_dialog.window_count().unwrap(), 1);
    drop(with_the_dialog);

    // The second file that is dropped does not fit in it.
    let dropped = Leview::start(&NO_ARGS).unwrap();
    let files = [fixture("sample.png"), fixture("sample.jpg")];
    dropped
        .drop_files(&[&files[0], &files[1]], "open", || Ok(()))
        .unwrap();
    wait_for_windows(&dropped, 2).unwrap();
    assert_card(&dropped, "sample.png").unwrap();
    assert_card(&dropped, "sample.jpg").unwrap();
}

#[test]
fn both_windows_go_on_if_a_worker_is_ended_from_outside() {
    let leview = Leview::start(&[fixture("sample.png")]).unwrap();
    assert_card(&leview, "sample.png").unwrap();
    let first_workers = children(leview.process()).unwrap();
    let [worker] = first_workers[..] else {
        panic!("{first_workers:?}");
    };
    leview.start_later(&[fixture("sample.jpg")]).unwrap();
    assert_card(&leview, "sample.jpg").unwrap();

    let ended = Command::new("taskkill")
        .args(["/F", "/PID", &worker.to_string()])
        .output()
        .unwrap();
    assert!(ended.status.success());
    assert_card(&leview, "sample.png").unwrap();
    assert_card(&leview, "sample.jpg").unwrap();
    // Smaller than the images, so that both have to be drawn again.
    for name in ["sample.png", "sample.jpg"] {
        let window = leview.titled(&title(name)).unwrap();
        resize(&window, 600.0, 700.0).unwrap();
        assert_card(&leview, name).unwrap();
    }
    leview.start_later(&[fixture("sample.bmp")]).unwrap();
    assert_card(&leview, "sample.bmp").unwrap();
    assert_eq!(leview.window_count().unwrap(), 3);
}

#[test]
fn nothing_remains_if_the_window_closes_while_a_file_is_loading() {
    let mut leview = Leview::start(&NO_ARGS).unwrap();
    let file = leview.new_file("slow.bmp").unwrap();
    fs::write(&file, slow_picture(16_000)).unwrap();
    leview.start_later(&[file]).unwrap();
    leview
        .find_named(expected("Abriendo…", "Opening…"))
        .unwrap();
    let process = leview.process();
    assert!(!children(process).unwrap().is_empty());
    leview.close().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    leview
        .wait_for("the end of the workers", || {
            children(process).ok()?.is_empty().then_some(())
        })
        .unwrap();
    let events = leview.events().unwrap();
    assert!(!events.iter().any(|event| event == "image_visible"));
    std::thread::sleep(Duration::from_millis(200));
    assert!(children(process).unwrap().is_empty());
}
