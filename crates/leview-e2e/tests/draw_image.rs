//! Drawing, writing and putting shapes on an image (FR-13 to FR-15), with the pointer and the keyboard of Windows, the real
//! workers and real files. Every test works on copies in a new temporary folder of its own.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;
#[path = "common/editing.rs"]
mod editing;

use std::thread;
use std::time::Duration;

use common::expected;
use editing::{Folder, edited, maximise, name, set, wait_for_title};
use image::RgbaImage;
use leview_e2e::{Leview, Picture};
use leview_win::window::main_screen;
use uiautomation::inputs::Keyboard;
use uiautomation::patterns::{UITogglePattern, UIValuePattern};
use uiautomation::types::ToggleState;

/// What the picture needs to be drawn with all care after the last change.
const REST: Duration = Duration::from_secs(1);
const TEXT: &str = "Ñandú, ¿qué tal? 🙂";

/// The test card, in the largest window and with a tool chosen.
fn with_tool(folder: &Folder, tool: &str) -> Leview {
    let leview = folder.edit();
    maximise(&leview);
    leview.click(tool).unwrap();
    leview
}

#[track_caller]
fn wait_for(leview: &Leview, id: &str) {
    leview.find(id).unwrap();
}

/// Waits until a control is not there any more.
#[track_caller]
fn wait_until_gone(leview: &Leview, id: &str) {
    let is_gone = leview.wait_for(&format!("the end of {id}"), || {
        let parts = leview.parts_of_window(&leview.window().ok()?);
        let is_there = |part: &uiautomation::UIElement| {
            part.get_automation_id().is_ok_and(|found| found == id)
        };
        (!parts.ok()?.iter().any(is_there)).then_some(())
    });
    is_gone.unwrap();
}

/// The left, top, right and bottom of an object on screen. They are counted from 1, in the order in which they were placed.
/// Its handles are only for the pointer, so nobody else is told about them.
#[track_caller]
fn sides(leview: &Leview, object: u32) -> [i32; 4] {
    let object = leview.find(&format!("object-{object}")).unwrap();
    let bounds = object.get_bounding_rectangle().unwrap();
    [
        bounds.get_left(),
        bounds.get_top(),
        bounds.get_right(),
        bounds.get_bottom(),
    ]
}

/// What has been written in the text that has the cursor.
#[track_caller]
fn wait_for_text(leview: &Leview, text: &str) {
    let is_so = leview.wait_for(&format!("the text {text}"), || {
        let typed = leview.find("edit-typing").ok()?;
        let typed = typed.get_pattern::<UIValuePattern>().ok()?;
        (typed.get_value().ok()? == text).then_some(())
    });
    is_so.unwrap();
}

fn write(leview: &Leview, text: &str) {
    leview.focused().unwrap();
    Keyboard::new().send_text(text).unwrap();
}

fn is_on(leview: &Leview, id: &str) -> bool {
    let button = leview.find(id).unwrap();
    let button = button.get_pattern::<UITogglePattern>().unwrap();
    button.get_toggle_state().unwrap() == ToggleState::On
}

/// Saves a PNG and gives what is in it.
fn save(leview: &Leview, folder: &Folder) -> RgbaImage {
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    leview.press("{enter}").unwrap();
    let copy = format!("{}.png", edited());
    wait_for_title(leview, &format!("{copy} - Leview"));
    let saved = image::open(folder.folder.path().join(copy)).unwrap();
    saved.to_rgba8()
}

/// How far the file is from what is on screen at 100 %, with the picture in the middle of the stage.
fn furthest(seen: &Picture, saved: &RgbaImage) -> u8 {
    let sides = [saved.width(), saved.height()];
    let start = [0, 1].map(|axis| (seen.size()[axis] - sides[axis]) / 2);
    let far = saved.enumerate_pixels().map(|(x, y, pixel)| {
        let on_screen = seen.at(start[0] + x, start[1] + y).unwrap();
        let far = (0..3).map(|channel| pixel.0[channel].abs_diff(on_screen[channel]));
        far.max().unwrap()
    });
    far.max().unwrap()
}

/// How many pixels of the file have more or less this colour.
fn count(saved: &RgbaImage, colour: u32) -> usize {
    let [_, rgb @ ..] = colour.to_be_bytes();
    let is_near = |pixel: &&image::Rgba<u8>| {
        (0..3).all(|channel| pixel.0[channel].abs_diff(rgb[channel]) < 12)
    };
    saved.pixels().filter(is_near).count()
}

/// P13/AC-1, FR-13/AC-1, FR-14/AC-1 and FR-15/AC-1, also in a turned and flipped picture (P13/AC-2 and P13/AC-3).
#[test]
fn the_file_has_what_is_drawn_on_screen() {
    for is_turned in [false, true] {
        let folder = Folder::chart();
        let leview = with_tool(&folder, "tool-rotate");
        if is_turned {
            leview.click("turn-right").unwrap();
            leview.click("flip-across").unwrap();
        }
        leview.click("tool-draw").unwrap();
        leview.click("colour-blue").unwrap();
        leview.drag_in("image", [0.4, 0.3], [0.6, 0.35]).unwrap();
        leview.click("tool-shapes").unwrap();
        leview.click("shape-arrow").unwrap();
        leview.drag_in("image", [0.6, 0.7], [0.45, 0.5]).unwrap();
        leview.click("tool-text").unwrap();
        leview.click_at("image", [0.4, 0.4]).unwrap();
        write(&leview, TEXT);
        leview.press("{enter}").unwrap();
        write(&leview, "primera mañana");
        wait_for_text(&leview, &format!("{TEXT}\nprimera mañana"));
        leview.click("text-bold").unwrap();
        leview.press("{esc}").unwrap();
        // With the colours there is nothing over the picture that is not of it.
        leview.click("tool-adjust").unwrap();
        assert!(name(&leview, "zoom-level").starts_with("100"));
        thread::sleep(REST);
        let seen = Picture::of(&leview.find("image").unwrap()).unwrap();
        let saved = save(&leview, &folder);
        assert!(furthest(&seen, &saved) <= 2, "turned: {is_turned}");
        assert!(count(&saved, 0x1E6FD9) > 500 && count(&saved, 0xE5383B) > 500);
        assert!(folder.is_intact());
    }
}

/// P13/AC-1 and P13/AC-2: what was placed before turning, flipping, cropping and straightening is still on the same point of the
/// picture, it can still be edited, and the file has it as it is seen.
#[test]
fn what_is_placed_goes_with_the_picture_and_can_still_be_edited() {
    let folder = Folder::chart();
    let leview = with_tool(&folder, "tool-text");
    leview.click_at("image", [0.52, 0.55]).unwrap();
    write(&leview, "hola");
    leview.press("{esc}").unwrap();
    leview.click("tool-shapes").unwrap();
    leview.click("style-solid").unwrap();
    leview.click("colour-purple").unwrap();
    leview.drag_in("image", [0.44, 0.42], [0.5, 0.46]).unwrap();
    wait_for(&leview, "object-delete");
    // From the middle of the picture, which is the middle of the stage.
    let from_middle = |object: u32| {
        let stage = leview.find("image").unwrap();
        let stage = stage.get_bounding_rectangle().unwrap();
        let [left, top, right, bottom] = sides(&leview, object);
        [
            left + right - stage.get_left() - stage.get_right(),
            top + bottom - stage.get_top() - stage.get_bottom(),
        ]
        .map(|twice| twice / 2)
    };
    let before = [1, 2].map(from_middle);

    leview.click("tool-rotate").unwrap();
    leview.click("turn-right").unwrap();
    leview.click("flip-across").unwrap();
    leview.click("tool-crop").unwrap();
    leview.click("crop-1-1").unwrap();
    leview.click("crop-apply").unwrap();
    leview.click("tool-shapes").unwrap();
    // Turning to the right and flipping across exchange both axes. The crop has the same middle.
    let is_in_place = leview.wait_for("the objects on their points of the picture", || {
        let far = [1, 2].map(from_middle).into_iter().zip(before);
        let mut far = far.map(|(now, [x, y])| (now[0] - y).abs().max((now[1] - x).abs()));
        far.all(|far| far <= 2).then_some(())
    });
    is_in_place.unwrap();

    leview.click("tool-rotate").unwrap();
    // In tenths of a degree.
    set(&leview, "edit-tilt", 120.0);
    leview.click("tool-shapes").unwrap();
    let click_on = |object: u32, times: u32| {
        let stage = leview.find("image").unwrap();
        let stage = stage.get_bounding_rectangle().unwrap();
        let at = from_middle(object);
        let at = [
            0.5 + f64::from(at[0]) / f64::from(stage.get_width()),
            0.5 + f64::from(at[1]) / f64::from(stage.get_height()),
        ];
        if times == 1 {
            leview.click_at("image", at).unwrap();
        } else {
            leview.double_click_at("image", at).unwrap();
        }
    };
    click_on(2, 1);
    wait_for(&leview, "object-delete");
    leview.click("colour-orange").unwrap();
    click_on(1, 2);
    wait_for_text(&leview, "hola");
    leview.press("{end}").unwrap();
    write(&leview, " y adiós");
    wait_for_text(&leview, "hola y adiós");
    leview.press("{esc}").unwrap();

    leview.click("tool-adjust").unwrap();
    assert!(name(&leview, "zoom-level").starts_with("100"));
    thread::sleep(REST);
    let seen = Picture::of(&leview.find("image").unwrap()).unwrap();
    let saved = save(&leview, &folder);
    assert!(furthest(&seen, &saved) <= 2);
    assert_eq!(count(&saved, 0x8E44C9), 0);
    // Most of its 200 x 76 pixels.
    assert!(count(&saved, 0xF77F00) > 12_000);
    assert!(folder.is_intact());
}

/// FR-13/AC-2, FR-15/AC-2 and FR-15/AC-3: the next strokes have what was chosen, and a shape changes at once.
#[test]
fn what_is_chosen_is_seen_at_once() {
    const PURPLE: [u8; 3] = [0x8E, 0x44, 0xC9];
    let folder = Folder::chart();
    let leview = with_tool(&folder, "tool-draw");
    assert!(name(&leview, "zoom-level").starts_with("100"));
    // What is in a column of the stage, without anything of the interface over it.
    let column = |across: f64| {
        leview.hover("zoom-level").unwrap();
        thread::sleep(REST);
        let seen = Picture::of(&leview.find("image").unwrap()).unwrap();
        let [width, height] = seen.size();
        let x = (f64::from(width) * across) as u32;
        let column: Vec<_> = (0..height).map(|y| seen.at(x, y).unwrap()).collect();
        column
    };
    let count = |column: &[[u8; 3]], colour| column.iter().filter(|one| **one == colour).count();
    // How many are half of this colour and half of what was there.
    let count_half = |column: &[[u8; 3]], before: &[[u8; 3]], colour: [u8; 3]| {
        let is_half = |(now, before): &(&[u8; 3], &[u8; 3])| {
            (0..3).all(|part| now[part].abs_diff(before[part].midpoint(colour[part])) <= 2)
        };
        let both = column.iter().zip(before);
        both.filter(|(now, before)| now != before)
            .filter(is_half)
            .count()
    };
    let empty = [0.45, 0.6].map(column);

    leview.click("colour-purple").unwrap();
    set(&leview, "edit-thickness", 40.0);
    set(&leview, "edit-opacity", 100.0);
    leview.drag_in("image", [0.4, 0.4], [0.5, 0.4]).unwrap();
    assert!((38..=40).contains(&count(&column(0.45), PURPLE)));
    set(&leview, "edit-opacity", 50.0);
    leview.drag_in("image", [0.4, 0.6], [0.5, 0.6]).unwrap();
    let now = column(0.45);
    // The first one stays as it was.
    assert!((38..=40).contains(&count(&now, PURPLE)));
    assert!((36..=40).contains(&count_half(&now, &empty[0], PURPLE)));

    leview.click("tool-shapes").unwrap();
    leview.click("style-outline").unwrap();
    leview.click("colour-purple").unwrap();
    leview.drag_in("image", [0.55, 0.4], [0.65, 0.6]).unwrap();
    wait_for(&leview, "object-delete");
    set(&leview, "edit-thickness", 20.0);
    let outline = count(&column(0.6), PURPLE);
    assert!((36..=40).contains(&outline), "{outline}");
    leview.click("style-solid").unwrap();
    let solid = count(&column(0.6), PURPLE);
    assert!(solid > 300, "{solid}");
    leview.click("colour-orange").unwrap();
    set(&leview, "edit-opacity", 50.0);
    let now = column(0.6);
    assert_eq!(count(&now, PURPLE), 0);
    let half = count_half(&now, &empty[1], [0xF7, 0x7F, 0x00]);
    assert!(half.abs_diff(solid) <= 4, "{half} of {solid}");
}

/// FR-11/AC-4 and P13/AC-5: the pointer moves, resizes and turns what is selected, and each time is undone on its own.
#[test]
fn the_pointer_takes_the_handles_of_an_object() {
    let folder = Folder::chart();
    let leview = with_tool(&folder, "tool-shapes");
    let scale = f64::from(main_screen().unwrap().scale);
    let gap = (5.0 * scale).round() as i32;
    let drag = |from: [i32; 2], by: [i32; 2]| {
        let stage = leview.find("image").unwrap();
        let stage = stage.get_bounding_rectangle().unwrap();
        let at = |[x, y]: [i32; 2]| {
            [
                f64::from(x - stage.get_left()) / f64::from(stage.get_width()),
                f64::from(y - stage.get_top()) / f64::from(stage.get_height()),
            ]
        };
        let to = [from[0] + by[0], from[1] + by[1]];
        leview.drag_in("image", at(from), at(to)).unwrap();
    };
    let wait_for_sides = |object: u32, wanted: [i32; 4]| {
        let is_so = leview.wait_for(&format!("the sides {wanted:?}"), || {
            let now = sides(&leview, object).into_iter().zip(wanted);
            let mut far = now.map(|(now, wanted)| now.abs_diff(wanted));
            far.all(|far| far <= 3).then_some(())
        });
        is_so.unwrap();
    };
    leview.click("style-solid").unwrap();
    leview.drag_in("image", [0.45, 0.45], [0.53, 0.52]).unwrap();
    wait_for(&leview, "object-delete");
    let first = sides(&leview, 1);
    let [left, top, right, bottom] = first;
    let [x, y] = [(left + right) / 2, (top + bottom) / 2];

    drag([x, y], [70, -50]);
    wait_for_sides(1, [left + 70, top - 50, right + 70, bottom - 50]);
    leview.click("undo").unwrap();
    wait_for_sides(1, first);
    drag([right + gap, bottom + gap], [60, 40]);
    wait_for_sides(1, [left, top, right + 60, bottom + 40]);
    leview.click("undo").unwrap();
    wait_for_sides(1, first);
    // A quarter of a turn, from over the shape to its right.
    let reach = y - top + gap + (28.0 * scale).round() as i32;
    drag([x, y - reach], [reach, reach]);
    let half = [(right - left) / 2, (bottom - top) / 2];
    wait_for_sides(1, [x - half[1], y - half[0], x + half[1], y + half[0]]);
    leview.click("undo").unwrap();
    wait_for_sides(1, first);

    // A corner of a text changes its letters, and its right side changes only where its lines are cut.
    leview.click("tool-text").unwrap();
    leview.click_at("image", [0.4, 0.65]).unwrap();
    write(&leview, "Lago Traful");
    leview.press("{esc}").unwrap();
    wait_for(&leview, "object-delete");
    let size = || {
        let size = leview.find("text-size").unwrap();
        let size = size.get_pattern::<UIValuePattern>().unwrap();
        size.get_value().unwrap().parse::<u32>().unwrap()
    };
    let (small, [left, top, right, bottom]) = (size(), sides(&leview, 2));
    drag([right + gap, bottom + gap], [right - left, bottom - top]);
    let is_double = leview.wait_for("letters of twice the size", || {
        (size().abs_diff(small * 2) <= 2).then_some(())
    });
    is_double.unwrap();
    let (large, [left, top, right, bottom]) = (size(), sides(&leview, 2));
    drag([right + gap, (top + bottom) / 2], [(left - right) / 3, 0]);
    let has_two_lines = leview.wait_for("two lines", || {
        let [_, top_now, _, bottom_now] = sides(&leview, 2);
        ((bottom_now - top_now) * 2 > (bottom - top) * 3).then_some(())
    });
    has_two_lines.unwrap();
    assert_eq!(size(), large);
}

/// FR-11/AC-4 and P13/AC-5: one object of each kind is selected and changed, and everything is undone and done again.
#[test]
fn each_object_is_selected_changed_undone_and_done_again() {
    let folder = Folder::chart();
    let leview = with_tool(&folder, "tool-draw");
    leview.drag_in("image", [0.3, 0.3], [0.4, 0.4]).unwrap();
    leview.click("tool-shapes").unwrap();
    leview.drag_in("image", [0.5, 0.3], [0.6, 0.45]).unwrap();
    wait_for(&leview, "object-delete");
    leview.click("tool-text").unwrap();
    leview.click_at("image", [0.4, 0.7]).unwrap();
    write(&leview, "uno");
    leview.press("{esc}").unwrap();
    wait_for(&leview, "object-delete");
    let mut steps = 3;

    // The stroke, whose tool comes with it.
    leview.click_at("image", [0.35, 0.35]).unwrap();
    wait_for(&leview, "edit-thickness");
    assert!(is_on(&leview, "tool-draw"));
    leview.click("colour-green").unwrap();
    leview.drag_in("image", [0.35, 0.35], [0.33, 0.45]).unwrap();
    set(&leview, "edit-thickness", 30.0);
    // The rectangle, from its upper side.
    leview.click_at("image", [0.55, 0.302]).unwrap();
    wait_for(&leview, "style-solid");
    leview.click("style-solid").unwrap();
    set(&leview, "edit-opacity", 40.0);
    leview.drag_in("image", [0.55, 0.4], [0.6, 0.5]).unwrap();
    // The text.
    leview.double_click_at("image", [0.41, 0.7]).unwrap();
    wait_for(&leview, "edit-typing");
    leview.press("{end}").unwrap();
    write(&leview, "!");
    wait_for_text(&leview, "uno!");
    leview.press("{esc}").unwrap();
    leview.click("text-italic").unwrap();
    leview.press("{delete}").unwrap();
    steps += 9;

    thread::sleep(REST);
    let after = Picture::of(&leview.find("image").unwrap()).unwrap();
    for _ in 0..steps {
        assert!(leview.find("undo").unwrap().is_enabled().unwrap());
        leview.click("undo").unwrap();
    }
    let is_undone = leview.wait_for("everything undone", || {
        let undo = leview.find("undo").ok()?;
        (!undo.is_enabled().ok()?).then_some(())
    });
    is_undone.unwrap();
    assert!(!leview.find("edit-save").unwrap().is_enabled().unwrap());
    for _ in 0..steps {
        leview.click("redo").unwrap();
    }
    // Its name does not come out over the picture.
    leview.hover("zoom-level").unwrap();
    thread::sleep(REST);
    let again = Picture::of(&leview.find("image").unwrap()).unwrap();
    let [width, height] = after.size();
    let is_same = (0..height).all(|y| (0..width).all(|x| after.at(x, y) == again.at(x, y)));
    assert!(is_same);
}

/// FR-45/AC-2.
#[test]
fn the_keys_write_in_the_text_and_do_nothing_else() {
    let folder = Folder::of(&[("chart.png", "a.png"), ("transparent.png", "b.png")]);
    let leview = with_tool(&folder, "tool-text");
    let zoom = name(&leview, "zoom-level");
    leview.click_at("image", [0.4, 0.4]).unwrap();
    write(&leview, TEXT);
    leview.press("{enter}").unwrap();
    leview.press("ifme +-").unwrap();
    wait_for_text(&leview, &format!("{TEXT}\nifme +-"));
    leview.press("{left}{left}{delete}{home}").unwrap();
    leview.press("x{space}").unwrap();
    wait_for_text(&leview, &format!("{TEXT}\nx ifme -"));
    leview.press("{up}{home}{delete}{pagedown}.").unwrap();
    let rest: String = TEXT.chars().skip(1).collect();
    wait_for_text(&leview, &format!("{rest}\nx ifme -."));
    leview.press_shift_arrow("left", 2, false).unwrap();
    leview.press("{delete}").unwrap();
    wait_for_text(&leview, &format!("{rest}\nx ifme "));
    assert_eq!(name(&leview, "zoom-level"), zoom);
    assert!(is_on(&leview, "tool-text"));
    assert_eq!(folder.names(), ["a.png", "b.png"]);
    assert!(folder.is_intact());
}

/// FR-15/AC-4: with Shift, a square, a circle and a line of 45°.
#[test]
fn shift_makes_regular_shapes() {
    let folder = Folder::chart();
    let leview = with_tool(&folder, "tool-shapes");
    let mut keyboard = Keyboard::new();
    let mut draw = |leview: &Leview, from, to| {
        leview.focused().unwrap();
        keyboard.begin_hold_keys("{shift}").unwrap();
        let drawn = leview.drag_in("image", from, to);
        keyboard.end_hold_keys().unwrap();
        drawn.unwrap();
    };
    leview.click("style-solid").unwrap();
    leview.click("colour-purple").unwrap();
    for (object, id, part) in [
        (1, "shape-rectangle", 1.0),
        (2, "shape-ellipse", std::f64::consts::FRAC_PI_4),
    ] {
        leview.click(id).unwrap();
        draw(&leview, [0.4, 0.4], [0.5, 0.45]);
        wait_for(&leview, "object-delete");
        let [left, top, right, bottom] = sides(&leview, object);
        let (width, height) = (right - left, bottom - top);
        assert!(
            width > 50 && (width - height).abs() <= 1,
            "{width} x {height}"
        );
        thread::sleep(REST);
        let seen = Picture::of(&leview.find("image").unwrap()).unwrap();
        let area = f64::from(width) * f64::from(height) * part;
        // Its edges are mixed with the picture.
        let part = f64::from(u32::try_from(seen.count(0x8E44C9)).unwrap()) / area;
        assert!((0.9..=1.02).contains(&part), "{id}: {part}");
        leview.press("{delete}").unwrap();
    }
    leview.click("shape-line").unwrap();
    draw(&leview, [0.4, 0.4], [0.48, 0.52]);
    let [left, top, right, bottom] = sides(&leview, 3);
    let (width, height) = (right - left, bottom - top);
    assert!(
        width > 50 && (width - height).abs() <= 1,
        "{width} x {height}"
    );
}

/// FR-11/AC-3: at any zoom, the frame is around what was drawn.
#[test]
fn zooming_leaves_each_object_in_its_place() {
    let folder = Folder::chart();
    let leview = with_tool(&folder, "tool-shapes");
    leview.click("style-solid").unwrap();
    leview.click("colour-purple").unwrap();
    leview.drag_in("image", [0.48, 0.48], [0.52, 0.52]).unwrap();
    let check = || {
        leview.hover("tool-shapes").unwrap();
        thread::sleep(REST);
        let stage = leview.find("image").unwrap();
        let seen = Picture::of(&stage).unwrap();
        let stage = stage.get_bounding_rectangle().unwrap();
        let [left, top, right, bottom] = sides(&leview, 1);
        let (left, right) = (left - stage.get_left(), right - stage.get_left());
        let (top, bottom) = (top - stage.get_top(), bottom - stage.get_top());
        let at = |x: i32, y: i32| seen.at(x as u32, y as u32).unwrap();
        // Away from the handles, looking from outside, first there is the white frame and then the shape.
        let [x, y] = [left + (right - left) / 4, top + (bottom - top) / 4];
        let reach = 30;
        let look = |towards: &dyn Fn(i32) -> [u8; 3]| {
            // Its line is so thin that it may be between two pixels, but nothing is as light around it.
            let frame = (-reach..-3).max_by_key(|by| towards(*by).into_iter().min());
            let shape = (-reach..reach).find(|by| towards(*by) == [0x8E, 0x44, 0xC9]);
            [frame.unwrap(), shape.unwrap()]
        };
        let found = [
            look(&|by| at(left + by, y)),
            look(&|by| at(right - by, y)),
            look(&|by| at(x, top + by)),
            look(&|by| at(x, bottom - by)),
        ];
        let gap = (5.0 * main_screen().unwrap().scale).round() as i32;
        for [frame, shape] in found {
            assert!((frame + gap).abs() <= 2 && shape.abs() <= 2, "{found:?}");
        }
        right - left
    };
    let before = check();
    for _ in 0..40 {
        let level: String = name(&leview, "zoom-level")
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        if level.parse::<u32>().unwrap() >= 400 {
            break;
        }
        leview.click("zoom-in").unwrap();
    }
    assert!(check() > before * 3);
    leview.click("fit").unwrap();
    check();
}

/// FR-14/AC-2: the list of fonts, the size and the styles.
#[test]
fn a_text_takes_the_font_that_the_user_chooses() {
    let folder = Folder::chart();
    let leview = with_tool(&folder, "tool-text");
    leview.click_at("image", [0.4, 0.4]).unwrap();
    write(&leview, "Lago Traful");
    let font = |leview: &Leview| {
        let font = leview.find("text-font").unwrap();
        let font = font.get_pattern::<UIValuePattern>().unwrap();
        font.get_value().unwrap()
    };
    assert_eq!(font(&leview), "Segoe UI");
    leview.click("text-font").unwrap();
    wait_for(&leview, "select-list");
    leview.press("georgia{enter}").unwrap();
    wait_until_gone(&leview, "select-list");
    assert_eq!(font(&leview), "Georgia");
    leview.click("text-size").unwrap();
    leview.press("{ctrl}a").unwrap();
    leview.press("90{enter}").unwrap();
    leview.click("text-bold").unwrap();
    leview.click("text-italic").unwrap();
    assert!(is_on(&leview, "text-bold") && is_on(&leview, "text-italic"));
    // The keys go on writing.
    write(&leview, "!");
    wait_for_text(&leview, "Lago Traful!");
    let height = leview.find("edit-typing").unwrap();
    let height = height.get_bounding_rectangle().unwrap().get_height();
    assert!(height > 90, "{height}");
    leview.press("{esc}").unwrap();
    wait_until_gone(&leview, "edit-typing");
}

/// FR-11/AC-4 with the keyboard, and what a screen reader is told.
#[test]
fn everything_is_done_without_the_pointer() {
    let folder = Folder::chart();
    let leview = folder.edit();
    leview.toggle("tool-shapes").unwrap();
    leview.find("edit-canvas").unwrap().set_focus().unwrap();
    leview.press("{enter}").unwrap();
    let rectangle = expected("Rectángulo", "Rectangle");
    assert_eq!(leview.focused().unwrap().get_name().unwrap(), rectangle);
    let place = || sides(&leview, 1);
    let before = place();
    leview.press("{right}{right}{down}").unwrap();
    let is_moved = leview.wait_for("the shape in another place", || {
        let now = place();
        (now[0] > before[0] && now[1] > before[1]).then_some(())
    });
    is_moved.unwrap();
    leview.press_shift_arrow("right", 3, true).unwrap();
    leview.press("{delete}").unwrap();
    wait_until_gone(&leview, "object-delete");
    leview.toggle("tool-text").unwrap();
    leview.find("edit-canvas").unwrap().set_focus().unwrap();
    leview.press("{enter}").unwrap();
    write(&leview, "hola");
    wait_for_text(&leview, "hola");
    leview.press("{esc}").unwrap();
    let text = expected("Texto: hola", "Text: hola");
    assert_eq!(leview.focused().unwrap().get_name().unwrap(), text);
    let saved = save(&leview, &folder);
    assert!(count(&saved, 0xFFFFFF) > 0);
}
