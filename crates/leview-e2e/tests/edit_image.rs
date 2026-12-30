//! Editing an image in its window (FR-11, FR-12 and FR-16), with the real workers and real files.
//!
//! Every test works on copies in a new temporary folder of its own, and looks at the end at what is left in it.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;
#[path = "common/editing.rs"]
mod editing;

use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use common::expected;
use editing::{Folder, edited, maximise, name, set, wait_for_title};
use leview_e2e::{Leview, Picture};
use leview_win::window::ask_to_end_session;
use uiautomation::UIElement;
use uiautomation::patterns::{
    UIRangeValuePattern, UISelectionItemPattern, UITogglePattern, UIValuePattern,
};
use uiautomation::types::{ControlType, ToggleState};

/// Others can read the file, and they can neither write nor delete it.
const FILE_SHARE_READ: u32 = 1;

#[track_caller]
fn wait_for_name(leview: &Leview, id: &str, name: &str) {
    let named = leview.wait_for(&format!("{id} with the name {name}"), || {
        let said = leview.find(id).ok()?.get_name().ok()?;
        (said == name).then_some(())
    });
    named.unwrap();
}

fn is_enabled(leview: &Leview, id: &str) -> bool {
    leview.find(id).unwrap().is_enabled().unwrap()
}

#[track_caller]
fn wait_until_enabled(leview: &Leview, id: &str, enabled: bool) {
    let is_so = leview.wait_for(&format!("{id} enabled: {enabled}"), || {
        (is_enabled(leview, id) == enabled).then_some(())
    });
    is_so.unwrap();
}

/// The width and the height of a PNG, which are always in the same place.
fn size_of(folder: &Folder, name: &str) -> [u32; 2] {
    let bytes = fs::read(folder.folder.path().join(name)).unwrap();
    [16, 20].map(|start| u32::from_be_bytes(bytes[start..start + 4].try_into().unwrap()))
}

/// Whether the viewer is there again, without the editor.
#[track_caller]
fn wait_for_viewer(leview: &Leview) {
    leview.find("next").unwrap();
}

/// Left, top, right and bottom on the screen.
fn place(leview: &Leview, id: &str) -> [i32; 4] {
    let bounds = leview.find(id).unwrap().get_bounding_rectangle().unwrap();
    [
        bounds.get_left(),
        bounds.get_top(),
        bounds.get_right(),
        bounds.get_bottom(),
    ]
}

/// A point of the screen as parts of the stage, which is what the pointer is told.
fn on_stage(leview: &Leview, [x, y]: [i32; 2]) -> [f64; 2] {
    let [left, top, right, bottom] = place(leview, "image");
    // In the middle of the pixel, so that nothing is lost by rounding.
    [
        (f64::from(x - left) + 0.5) / f64::from(right - left),
        (f64::from(y - top) + 0.5) / f64::from(bottom - top),
    ]
}

/// The width and the height that the crop tool says, whatever separates the thousands.
fn said_size(leview: &Leview) -> [f64; 2] {
    let said = name(leview, "edit-size");
    let mut sides = said.split('×').map(|side| {
        let digits: String = side.chars().filter(char::is_ascii_digit).collect();
        digits.parse().unwrap()
    });
    [sides.next().unwrap(), sides.next().unwrap()]
}

/// The texts of the dialog, one after the other.
fn dialog_text(leview: &Leview) -> String {
    let parts = leview.parts_of("dialog").unwrap();
    let names = parts.iter().filter_map(|part| part.get_name().ok());
    names.collect::<Vec<_>>().join("\n")
}

fn question() -> &'static str {
    expected("¿Guardar los cambios?", "Save your changes?")
}

/// P12/AC-5, FR-12/AC-1 and FR-18/AC-1: E, a drag, Ctrl+S and Enter.
#[test]
fn a_photo_is_cropped_and_saved_as_a_copy_in_four_steps() {
    let folder = Folder::chart();
    let leview = folder.edit();
    let before = name(&leview, "edit-size");
    leview
        .drag_in("crop-frame", [0.998, 0.998], [0.75, 0.6])
        .unwrap();
    assert_ne!(name(&leview, "edit-size"), before);
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    leview.press("{enter}").unwrap();
    wait_for_title(&leview, &format!("{}.png - Leview", edited()));
    wait_for_viewer(&leview);
    let copy = format!("{}.png", edited());
    let [width, height] = size_of(&folder, &copy);
    assert!(
        width.abs_diff(900) < 40 && height.abs_diff(540) < 40,
        "{width} x {height}"
    );
    assert!(folder.is_intact());
    assert_eq!(folder.names(), [copy, "a.png".to_owned()]);
}

/// P12/AC-3: the whole picture is there again.
#[test]
fn an_applied_crop_can_be_taken_back_later() {
    let folder = Folder::chart();
    let leview = folder.edit();
    let whole = name(&leview, "edit-size");
    leview.click("crop-1-1").unwrap();
    leview.click("crop-apply").unwrap();
    wait_until_enabled(&leview, "crop-apply", false);
    let square = name(&leview, "edit-size");
    assert_ne!(square, whole);
    leview.click("tool-rotate").unwrap();
    leview.find("edit-tilt").unwrap();
    leview.click("tool-crop").unwrap();
    leview.find("crop-frame").unwrap();
    assert_eq!(name(&leview, "edit-size"), square);
    leview.click("crop-reset").unwrap();
    wait_for_name(&leview, "edit-size", &whole);
}

/// FR-11/AC-1: undoing everything and doing it again gives the same file.
#[test]
fn undoing_and_redoing_everything_changes_nothing() {
    let mut files = Vec::new();
    for undoes in [false, true] {
        let folder = Folder::chart();
        let leview = folder.edit();
        leview.click("crop-16-9").unwrap();
        leview.click("crop-apply").unwrap();
        leview.click("tool-rotate").unwrap();
        leview.click("turn-right").unwrap();
        leview.click("flip-across").unwrap();
        set(&leview, "edit-tilt", -35.0);
        leview.click("tool-adjust").unwrap();
        set(&leview, "adjust-saturation", 32.0);
        if undoes {
            // The proportion, the crop, the turn, the flip, the angle and the saturation.
            for _ in 0..6 {
                assert!(is_enabled(&leview, "undo"));
                leview.press("{ctrl}z").unwrap();
            }
            wait_until_enabled(&leview, "undo", false);
            assert!(!is_enabled(&leview, "edit-save"));
            for _ in 0..6 {
                leview.press("{ctrl}y").unwrap();
            }
            wait_until_enabled(&leview, "redo", false);
        }
        leview.press("{ctrl}s").unwrap();
        leview.find("save-name").unwrap();
        leview.press("{enter}").unwrap();
        wait_for_title(&leview, &format!("{}.png - Leview", edited()));
        let copy = folder.folder.path().join(format!("{}.png", edited()));
        files.push(fs::read(copy).unwrap());
        assert!(folder.is_intact());
    }
    assert!(files[0] == files[1]);
}

/// FR-11/AC-2 and BR-08: each way of leaving, and each answer.
#[test]
fn nobody_leaves_edits_behind_without_being_asked() {
    let leave: [fn(&Leview); 3] = [
        |leview| leview.click("edit-leave").unwrap(),
        |leview| leview.press("{pagedown}").unwrap(),
        |leview| leview.close().unwrap(),
    ];
    for (way, leave) in leave.into_iter().enumerate() {
        for saves in [false, true] {
            let folder = Folder::of(&[("chart.png", "a.png"), ("sample.png", "b.png")]);
            let mut leview = folder.edit();
            leview.click("tool-rotate").unwrap();
            leview.click("turn-right").unwrap();
            leave(&leview);
            wait_for_name(&leview, "dialog", question());
            leview.click("edit-stay").unwrap();
            wait_until_enabled(&leview, "edit-save", true);
            leave(&leview);
            wait_for_name(&leview, "dialog", question());
            if saves {
                leview.click("dialog-accept").unwrap();
                leview.find("save-name").unwrap();
                leview.press("{enter}").unwrap();
            } else {
                leview.click("dialog-other").unwrap();
            }
            match (way, saves) {
                (0, false) => wait_for_viewer(&leview),
                (0, true) => wait_for_title(&leview, &format!("{}.png - Leview", edited())),
                (1, _) => wait_for_title(&leview, "b.png - Leview"),
                _ => assert!(leview.wait_for_exit().unwrap().success()),
            }
            assert!(folder.is_intact());
            let mut names = vec!["a.png".to_owned(), "b.png".to_owned()];
            if saves {
                names.insert(0, format!("{}.png", edited()));
                assert_eq!(size_of(&folder, &names[0]), [900, 1200]);
            }
            assert_eq!(folder.names(), names);
        }
    }
}

/// BR-08: Windows shuts down or signs out.
#[test]
fn the_session_does_not_end_with_edits_that_nobody_has_answered_for() {
    const LIMIT: Duration = Duration::from_secs(5);
    let folder = Folder::chart();
    let mut leview = folder.edit();
    let ask = |leview: &Leview, ends| ask_to_end_session(leview.process(), ends, LIMIT);
    assert!(ask(&leview, false), "there is nothing to lose");
    leview.click("tool-rotate").unwrap();
    leview.click("turn-right").unwrap();
    wait_until_enabled(&leview, "edit-save", true);
    assert!(!ask(&leview, false));
    // The window that has the reason asks, as if it were being closed.
    wait_for_name(&leview, "dialog", question());
    leview.click("edit-stay").unwrap();
    assert!(!ask(&leview, false));
    wait_for_name(&leview, "dialog", question());
    leview.click("edit-stay").unwrap();
    leview.click("undo").unwrap();
    leview
        .wait_for("an image without edits", || {
            ask(&leview, false).then_some(())
        })
        .unwrap();
    ask(&leview, true);
    assert!(leview.wait_for_exit().unwrap().success());
    assert!(folder.is_intact());
}

/// FR-09/AC-3.
#[test]
fn an_animated_image_cannot_be_edited_and_says_why() {
    let folder = Folder::of(&[("animated.gif", "a.gif")]);
    let leview = Leview::start(&[&folder.path]).unwrap();
    leview.find("image").unwrap();
    assert!(!is_enabled(&leview, "edit"));
    leview.press("e").unwrap();
    let said = expected(
        "Las imágenes animadas no se pueden editar",
        "Animated images can’t be edited",
    );
    wait_for_name(&leview, "file-notice", said);
}

/// FR-11/AC-5: a HEIC and a RAW are edited as the others, and only a copy can be saved.
#[test]
fn what_cannot_be_written_is_edited_and_saved_as_a_copy() {
    for (sample, original) in [("sample.heic", "a.heic"), ("adobe.dng", "a.dng")] {
        let folder = Folder::of(&[(sample, original)]);
        let leview = folder.edit();
        leview.click("tool-adjust").unwrap();
        set(&leview, "adjust-contrast", 30.0);
        leview.click("tool-rotate").unwrap();
        leview.click("turn-left").unwrap();
        wait_until_enabled(&leview, "edit-save", true);
        leview.click("edit-save").unwrap();
        leview.find("save-no-replace").unwrap();
        assert!(!is_enabled(&leview, "save-replace"), "{sample}");
        leview.press("{enter}").unwrap();
        wait_for_title(&leview, &format!("{}.jpg - Leview", edited()));
        assert!(folder.is_intact());
        assert_eq!(
            folder.names(),
            [format!("{}.jpg", edited()), original.to_owned()]
        );
    }
}

/// FR-18/AC-3 and AC-8 with edits.
#[test]
fn a_file_in_use_keeps_the_edits_and_then_it_is_replaced() {
    let folder = Folder::chart();
    let leview = folder.edit();
    leview.click("tool-rotate").unwrap();
    leview.click("turn-right").unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&folder.path)
        .unwrap();
    let replace = || {
        leview.press("{ctrl}s").unwrap();
        leview.click("save-replace").unwrap();
        let title = expected("¿Reemplazar a.png?", "Replace a.png?");
        wait_for_name(&leview, "dialog", title);
        leview.click("dialog-accept").unwrap();
    };
    replace();
    let title = expected("La imagen no se guardó", "The image wasn’t saved");
    wait_for_name(&leview, "dialog", title);
    assert!(folder.is_intact());
    leview.click("dialog-cancel").unwrap();
    wait_until_enabled(&leview, "edit-save", true);
    drop(lock);
    replace();
    let said = expected("Se reemplazó a.png", "a.png was replaced");
    wait_for_name(&leview, "file-notice", said);
    assert_eq!(size_of(&folder, "a.png"), [900, 1200]);
    assert_eq!(folder.names(), ["a.png"]);
}

/// P12/AC-4: every tool is chosen, applied and undone without the pointer.
#[test]
fn everything_is_done_with_the_keyboard() {
    let folder = Folder::chart();
    let leview = folder.edit();
    let go_to = |id: &str| {
        for _ in 0..40 {
            if leview.focused().unwrap().get_automation_id().unwrap() == id {
                return;
            }
            leview.press("{tab}").unwrap();
        }
        panic!("Tab does not reach {id}");
    };
    let whole = name(&leview, "edit-size");
    go_to("crop-frame");
    leview.press_shift_arrow("left", 1, false).unwrap();
    leview.press_shift_arrow("up", 1, false).unwrap();
    let is_smaller = leview.wait_for("a smaller frame", || {
        (name(&leview, "edit-size") != whole).then_some(())
    });
    is_smaller.unwrap();
    leview.press("{enter}").unwrap();
    wait_until_enabled(&leview, "crop-apply", false);
    go_to("tool-rotate");
    leview.press("{enter}").unwrap();
    go_to("turn-right");
    leview.press("{enter}").unwrap();
    go_to("edit-tilt");
    leview.press("{right}").unwrap();
    wait_until_enabled(&leview, "reset-tilt", true);
    go_to("tool-adjust");
    leview.press("{enter}").unwrap();
    go_to("adjust-brightness");
    leview.press("{right}").unwrap();
    wait_until_enabled(&leview, "reset-brightness", true);
    // Each key on the frame, the crop, the turn, the angle and the brightness.
    for _ in 0..6 {
        leview.press("{ctrl}z").unwrap();
    }
    wait_until_enabled(&leview, "undo", false);
    assert!(!is_enabled(&leview, "edit-save"));
}

/// FR-45: the keys of the viewer do nothing to the file while it is edited.
#[test]
fn the_keys_of_the_viewer_leave_the_file_alone() {
    let folder = Folder::of(&[("chart.png", "a.png"), ("sample.png", "b.png")]);
    let leview = folder.edit();
    for keys in ["{right}", "{delete}", "{f11}"] {
        leview.press(keys).unwrap();
    }
    leview.find("crop-frame").unwrap();
    wait_for_title(&leview, "a.png - Leview");
    assert_eq!(folder.names(), ["a.png", "b.png"]);
    assert!(folder.is_intact());
}

/// P12/AC-2: what is on screen at 100 % is what is in the file, pixel by pixel. Also if the original has to be turned to be
/// seen, and where something is seen through it.
#[test]
fn the_file_has_the_pixels_that_are_on_screen() {
    for (sample, original, tilt) in [
        ("chart.png", "a.png", 73.0),
        ("rotated-exif.jpg", "a.jpg", -450.0),
        ("transparent.png", "a.png", 200.0),
    ] {
        let folder = Folder::of(&[(sample, original)]);
        let leview = folder.edit();
        maximise(&leview);
        leview
            .drag_in("crop-frame", [0.998, 0.998], [0.7, 0.6])
            .unwrap();
        leview.click("tool-rotate").unwrap();
        leview.click("turn-right").unwrap();
        leview.click("flip-across").unwrap();
        set(&leview, "edit-tilt", tilt);
        // There, nothing is drawn over the picture.
        leview.click("tool-adjust").unwrap();
        let level = name(&leview, "zoom-level");
        assert!(level.starts_with("100"), "{level}");
        // The rest that it needs to be drawn with all care.
        std::thread::sleep(std::time::Duration::from_secs(1));
        let seen = Picture::of(&leview.find("image").unwrap()).unwrap();

        leview.press("{ctrl}s").unwrap();
        leview.find("save-name").unwrap();
        leview.click("save-png").unwrap();
        leview.click("dialog-accept").unwrap();
        let copy = format!("{}.png", edited());
        wait_for_title(&leview, &format!("{copy} - Leview"));
        let saved = image::open(folder.folder.path().join(copy)).unwrap();
        let saved = saved.to_rgba8();

        // The picture is in the middle of the stage.
        let sides = [saved.width(), saved.height()];
        let start = [0, 1].map(|axis| (seen.size()[axis] - sides[axis]) / 2);
        let mut furthest = 0.0_f64;
        for (x, y, pixel) in saved.enumerate_pixels() {
            let [colour @ .., alpha] = pixel.0.map(f64::from);
            let on_screen = seen.at(start[0] + x, start[1] + y).unwrap();
            let alpha = alpha / 255.0;
            // Behind it there is one of the two colours of the squares.
            let far = [0xFF, 0xD4].map(|behind| {
                (0..3)
                    .map(|channel| {
                        let mixed = colour[channel] * alpha + f64::from(behind) * (1.0 - alpha);
                        (mixed - f64::from(on_screen[channel])).abs()
                    })
                    .fold(0.0, f64::max)
            });
            furthest = furthest.max(far[0].min(far[1]));
            // The angle leaves no empty corner.
            assert!(sample == "transparent.png" || alpha == 1.0, "{sample}");
        }
        assert!(furthest <= 2.0, "{sample}: {furthest}");
        assert!(folder.is_intact());
    }
}

/// FR-12/AC-1: each handle takes its own edges with it, and from inside the whole frame moves.
#[test]
fn the_pointer_takes_each_handle_and_the_frame() {
    let folder = Folder::chart();
    let leview = folder.edit();
    leview
        .drag_in("crop-frame", [0.002, 0.002], [0.2, 0.2])
        .unwrap();
    leview
        .drag_in("crop-frame", [0.998, 0.998], [0.8, 0.8])
        .unwrap();
    let drag = |[across, down]: [i32; 2], by: [i32; 2]| {
        let before = place(&leview, "crop-frame");
        let [left, top, right, bottom] = before;
        // A side is taken from a quarter of it, because it can be taken from anywhere.
        let at = |edge: i32, first: i32, last: i32| match edge {
            -1 => first + 1,
            1 => last - 1,
            _ => first + (last - first) / 4,
        };
        let from = [at(across, left, right), at(down, top, bottom)];
        let to = [from[0] + by[0], from[1] + by[1]];
        leview
            .drag_in("image", on_stage(&leview, from), on_stage(&leview, to))
            .unwrap();
        // The pointer has been let go of, and the last frame may still be on its way.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let after = place(&leview, "crop-frame");
        [0, 1, 2, 3].map(|edge| after[edge] - before[edge])
    };
    for across in [-1, 0, 1] {
        for down in [-1, 0, 1] {
            let by = [26, -22];
            let moved = drag([across, down], by);
            let expected = if [across, down] == [0, 0] {
                [by[0], by[1], by[0], by[1]]
            } else {
                [
                    if across == -1 { by[0] } else { 0 },
                    if down == -1 { by[1] } else { 0 },
                    if across == 1 { by[0] } else { 0 },
                    if down == 1 { by[1] } else { 0 },
                ]
            };
            let is_near = moved.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2);
            assert!(is_near, "{across} {down}: {moved:?} {expected:?}");
        }
    }
    // It never leaves the picture.
    let size = said_size(&leview);
    let [frame, stage] = ["crop-frame", "image"].map(|id| place(&leview, id));
    // As far as the pointer can go without leaving the window.
    let taken = frame[0] + (frame[2] - frame[0]) / 4;
    drag([0, 0], [stage[0] + 10 - taken, 0]);
    let [frame, stage] = ["crop-frame", "image"].map(|id| place(&leview, id));
    assert!(frame[0] > stage[0]);
    assert_eq!(said_size(&leview), size);
}

/// FR-12/AC-2.
#[test]
fn a_dragged_frame_keeps_its_proportion() {
    let folder = Folder::chart();
    let leview = folder.edit();
    for (id, ratio) in [
        ("crop-original", 4.0 / 3.0),
        ("crop-1-1", 1.0),
        ("crop-4-3", 4.0 / 3.0),
        ("crop-3-2", 1.5),
        ("crop-16-9", 16.0 / 9.0),
    ] {
        leview.click("crop-free").unwrap();
        leview.click(id).unwrap();
        for (from, to) in [([0.998, 0.998], [0.8, 0.9]), ([0.5, 0.998], [0.5, 0.9])] {
            let before = said_size(&leview);
            leview.drag_in("crop-frame", from, to).unwrap();
            let smaller = leview.wait_for("a smaller frame", || {
                let size = said_size(&leview);
                (size[0] < before[0] && size[1] < before[1]).then_some(size)
            });
            let [width, height] = smaller.unwrap();
            assert!(
                (width - height * ratio).abs() <= ratio,
                "{id}: {width} {height}"
            );
        }
    }
    leview.click("crop-free").unwrap();
    let [width, height] = said_size(&leview);
    leview
        .drag_in("crop-frame", [0.998, 0.5], [0.7, 0.5])
        .unwrap();
    let narrower = leview.wait_for("a narrower frame", || {
        (said_size(&leview)[0] < width).then_some(())
    });
    narrower.unwrap();
    assert_eq!(said_size(&leview)[1], height);
}

/// FR-11/AC-3: the frame stays where it was in the picture, whose line at 200 pixels is 50 pixels inside a square one.
#[test]
fn zooming_and_moving_leave_the_frame_in_its_place() {
    let folder = Folder::chart();
    let leview = folder.edit();
    maximise(&leview);
    leview.click("crop-1-1").unwrap();
    let is_in_place = |zoom: f64| {
        let [left, top, _, bottom] = place(&leview, "crop-frame");
        let stage = place(&leview, "image");
        let seen = Picture::of(&leview.find("image").unwrap()).unwrap();
        let light = |x: f64| {
            let column = f64::from(left - stage[0]) + x * zoom;
            // Away from the lines across, of the picture and of the frame.
            let row = f64::from(top - stage[1]) + f64::from(bottom - top) / 900.0 * 450.0;
            let [r, g, b] = seen.at(column as u32, row as u32 + 9).unwrap();
            u32::from(r) + u32::from(g) + u32::from(b)
        };
        light(50.5) < 100 && light(40.0) > 200 && light(60.0) > 200
    };
    let wait = |zoom: f64| {
        let is_so = leview.wait_for(&format!("the frame in its place at {zoom}"), || {
            is_in_place(zoom).then_some(())
        });
        is_so.unwrap();
    };
    wait(1.0);
    let [left, top, right, bottom] = place(&leview, "crop-frame");
    let middle = (top + bottom) / 2;
    leview
        .hover_at("image", on_stage(&leview, [left, middle]))
        .unwrap();
    leview.turn_wheel(4).unwrap();
    let larger = leview.wait_for("a larger frame", || {
        let [left, _, new_right, _] = place(&leview, "crop-frame");
        (new_right - left > (right - left) * 5 / 4).then_some(())
    });
    larger.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let before = place(&leview, "crop-frame");
    // The bottom of the frame may be out of the stage, but its place is known.
    let zoom = f64::from(before[2] - before[0]) / 900.0;
    wait(zoom);

    // Out of the frame, the pointer moves the picture.
    let from = [before[0] - 60, middle];
    let to = [from[0] + 40, from[1] + 30];
    leview
        .drag_in("image", on_stage(&leview, from), on_stage(&leview, to))
        .unwrap();
    wait(zoom);
    let after = place(&leview, "crop-frame");
    let moved = [0, 1].map(|axis| after[axis] - before[axis]);
    assert!(moved != [0, 0], "nothing moved");
    assert_eq!(said_size(&leview), [900.0, 900.0]);
}

/// FR-16.
#[test]
fn each_adjustment_is_seen_and_taken_back() {
    let folder = Folder::chart();
    let leview = folder.edit();
    leview.click("tool-adjust").unwrap();
    let middle = || {
        let picture = Picture::of(&leview.find("image").unwrap()).unwrap();
        let [width, height] = picture.size();
        // Not on one of its lines.
        picture.at(width / 2 + 30, height / 2 + 30).unwrap()
    };
    std::thread::sleep(std::time::Duration::from_millis(500));
    let original = middle();
    for (slider, reset) in [
        ("adjust-brightness", "reset-brightness"),
        ("adjust-contrast", "reset-contrast"),
        ("adjust-saturation", "reset-saturation"),
    ] {
        leview.drag_in(slider, [0.5, 0.5], [0.9, 0.5]).unwrap();
        let has_changed =
            leview.wait_for("another colour", || (middle() != original).then_some(()));
        has_changed.unwrap();
        leview.click(reset).unwrap();
        let is_back = leview.wait_for("the first colour", || (middle() == original).then_some(()));
        is_back.unwrap();
        wait_until_enabled(&leview, reset, false);
    }
    wait_until_enabled(&leview, "edit-save", false);
}

/// FR-18/AC-8 with edits: nobody may write in the folder.
#[test]
fn a_folder_without_permission_keeps_the_edits() {
    let folder = Folder::chart();
    let leview = folder.edit();
    leview.click("tool-rotate").unwrap();
    leview.click("turn-right").unwrap();
    let permission = |arguments: [&str; 2]| {
        let done = Command::new("icacls")
            .arg(folder.folder.path())
            .args(arguments)
            .output()
            .unwrap();
        assert!(done.status.success());
    };
    permission(["/deny", "*S-1-1-0:(WD)"]);
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    leview.press("{enter}").unwrap();
    let title = expected("La imagen no se guardó", "The image wasn’t saved");
    let is_said = leview.wait_for(title, || {
        (name(&leview, "dialog") == title).then(|| dialog_text(&leview))
    });
    // Before anything can fail, so that the folder can be removed.
    permission(["/remove:d", "*S-1-1-0"]);
    let said = is_said.unwrap();
    let reason = expected("No tienes permiso", "You don’t have permission");
    let kept = expected("Tus cambios siguen aquí", "Your edits are still here");
    assert!(said.contains(reason) && said.contains(kept), "{said}");
    assert!(folder.is_intact());
    assert_eq!(folder.names(), ["a.png"]);
    leview.click("dialog-cancel").unwrap();
    wait_until_enabled(&leview, "edit-save", true);

    // Now it can be saved.
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    leview.press("{enter}").unwrap();
    wait_for_title(&leview, &format!("{}.png - Leview", edited()));
    assert_eq!(size_of(&folder, &format!("{}.png", edited())), [900, 1200]);
    assert!(folder.is_intact());
}

/// BR-08: closing while the edits are being saved.
#[test]
fn closing_while_the_edits_are_saved_asks_first() {
    for waits in [true, false] {
        let folder = Folder::of(&[("photo-12mp.jpg", "a.jpg")]);
        let mut leview = folder.edit();
        leview.click("tool-rotate").unwrap();
        set(&leview, "edit-tilt", 50.0);
        wait_until_enabled(&leview, "edit-save", true);
        leview.press("{ctrl}s").unwrap();
        leview.find("save-name").unwrap();
        // It takes some seconds.
        leview.click("save-png").unwrap();
        leview.click("dialog-accept").unwrap();
        leview.find("save-progress").unwrap();
        leview.close().unwrap();
        let title = expected("Todavía se está guardando", "Still saving");
        wait_for_name(&leview, "dialog", title);
        if waits {
            leview.click("dialog-accept").unwrap();
            wait_for_title(&leview, &format!("{}.png - Leview", edited()));
            assert_eq!(
                folder.names(),
                [format!("{}.png", edited()), "a.jpg".to_owned()]
            );
        } else {
            leview.click("save-leave").unwrap();
            assert!(leview.wait_for_exit().unwrap().success());
            assert_eq!(folder.names(), ["a.jpg"]);
        }
        assert!(folder.is_intact());
    }
}

/// What UI Automation gives to a screen reader.
#[test]
fn a_screen_reader_knows_what_each_control_is_and_has() {
    let folder = Folder::chart();
    let leview = folder.edit();
    let is_pressed = |id: &str| {
        let button = leview.find(id).unwrap();
        let button = button.get_pattern::<UITogglePattern>().unwrap();
        button.get_toggle_state().unwrap() == ToggleState::On
    };
    let kind = |id: &str| leview.find(id).unwrap().get_control_type().unwrap();
    assert_eq!(kind("crop-frame"), ControlType::Group);
    assert_eq!(kind("edit-size"), ControlType::StatusBar);
    leview.click("crop-16-9").unwrap();
    for (id, said) in [
        ("crop-free", expected("Libre", "Free")),
        ("crop-original", "Original"),
        ("crop-1-1", "1:1"),
        ("crop-4-3", "4:3"),
        ("crop-3-2", "3:2"),
        ("crop-16-9", "16:9"),
    ] {
        assert_eq!(
            (kind(id), name(&leview, id).as_str()),
            (ControlType::RadioButton, said)
        );
        let is_right = leview.wait_for(&format!("the state of {id}"), || {
            let choice = leview.find(id).ok()?;
            let choice = choice.get_pattern::<UISelectionItemPattern>().ok()?;
            (choice.is_selected().ok()? == (id == "crop-16-9")).then_some(())
        });
        is_right.unwrap();
    }
    for tool in ["tool-rotate", "tool-adjust", "tool-crop"] {
        leview.toggle(tool).unwrap();
        let is_on = leview.wait_for(tool, || is_pressed(tool).then_some(()));
        is_on.unwrap();
        for other in ["tool-rotate", "tool-adjust", "tool-crop"] {
            assert_eq!(is_pressed(other), other == tool);
            assert_eq!(kind(other), ControlType::Button);
        }
        let sliders: &[(&str, &str, f64, &str)] = match tool {
            "tool-rotate" => &[(
                "edit-tilt",
                expected("Enderezar", "Straighten"),
                450.0,
                "-45°",
            )],
            "tool-adjust" => &[
                (
                    "adjust-brightness",
                    expected("Brillo", "Brightness"),
                    100.0,
                    "-100",
                ),
                (
                    "adjust-contrast",
                    expected("Contraste", "Contrast"),
                    100.0,
                    "-100",
                ),
                (
                    "adjust-saturation",
                    expected("Saturación", "Saturation"),
                    100.0,
                    "-100",
                ),
            ],
            _ => &[],
        };
        for (id, said, most, least) in sliders {
            assert_eq!(
                (kind(id), name(&leview, id).as_str()),
                (ControlType::Slider, *said)
            );
            let slider = leview.find(id).unwrap();
            let range = slider.get_pattern::<UIRangeValuePattern>().unwrap();
            assert_eq!(
                [range.get_minimum().unwrap(), range.get_maximum().unwrap()],
                [-most, *most]
            );
            set(&leview, id, -most);
            let has_it = leview.wait_for(&format!("{id} at {least}"), || {
                let value = slider.get_pattern::<UIValuePattern>().ok()?;
                (value.get_value().ok()? == *least).then_some(())
            });
            has_it.unwrap();
        }
    }
}

/// In the smallest window, everything of each tool can be reached with the pointer.
#[test]
fn every_tool_works_in_the_smallest_window() {
    let folder = Folder::chart();
    let leview = folder.edit();
    leview.resize(480.0, 400.0).unwrap();
    let is_under = leview.wait_for("the options under the picture", || {
        let [picture, options] = ["image", "crop-proportion"].map(|id| place(&leview, id));
        (options[1] >= picture[3]).then_some(())
    });
    is_under.unwrap();
    let window = leview.window().unwrap().get_bounding_rectangle().unwrap();
    let is_inside = |id: &str| {
        let [left, top, right, bottom] = place(&leview, id);
        assert!(
            left >= window.get_left()
                && top >= window.get_top()
                && right <= window.get_right()
                && bottom <= window.get_bottom(),
            "{id} is out of the window"
        );
    };
    leview.click("crop-1-1").unwrap();
    wait_until_enabled(&leview, "crop-apply", true);
    leview
        .drag_in("crop-frame", [0.99, 0.99], [0.7, 0.7])
        .unwrap();
    leview.click("crop-apply").unwrap();
    wait_until_enabled(&leview, "crop-apply", false);
    let [width, height] = said_size(&leview);
    assert!(width == height && width < 900.0, "{width} {height}");
    for id in [
        "crop-reset",
        "edit-size",
        "crop-16-9",
        "undo",
        "redo",
        "edit-leave",
        "edit-save",
    ] {
        is_inside(id);
    }
    leview.click("tool-rotate").unwrap();
    for id in ["turn-left", "flip-down", "flip-across", "turn-right"] {
        leview.click(id).unwrap();
    }
    leview.drag_in("edit-tilt", [0.5, 0.5], [0.6, 0.5]).unwrap();
    wait_until_enabled(&leview, "reset-tilt", true);
    leview.click("tool-adjust").unwrap();
    for (slider, reset) in [
        ("adjust-brightness", "reset-brightness"),
        ("adjust-contrast", "reset-contrast"),
        ("adjust-saturation", "reset-saturation"),
    ] {
        leview.drag_in(slider, [0.5, 0.5], [0.6, 0.5]).unwrap();
        wait_until_enabled(&leview, reset, true);
    }
    leview.click("edit-save").unwrap();
    leview.find("save-name").unwrap();
    leview.press("{enter}").unwrap();
    wait_for_title(&leview, &format!("{}.png - Leview", edited()));
    let [width, height] = size_of(&folder, &format!("{}.png", edited()));
    assert!(width == height && width < 900, "{width} {height}");
    assert!(folder.is_intact());
}

/// How much of the rectangle of a window, at each of its sides, is only for Windows to resize it. In a window with room
/// enough, the last button ends where the rest begins.
fn border(leview: &Leview) -> i32 {
    leview.resize(800.0, 560.0).unwrap();
    sleep(Duration::from_millis(500));
    let bounds = |part: UIElement| part.get_bounding_rectangle().unwrap();
    let close = bounds(leview.find("window-close").unwrap());
    let border = bounds(leview.window().unwrap()).get_right() - close.get_right();
    assert!((0..30).contains(&border), "{border}");
    border
}

/// The least window, in both languages. Leave and Save go on doing the same without their words.
#[test]
fn everything_is_inside_the_narrowest_window() {
    let folder = Folder::chart();
    let mut outside = Vec::new();
    for language in ["es", "en"] {
        let settings = format!(
            r#"{{"version":1,"background":false,"volume":0,"default_app_offer_done":true,"language":"{language}"}}"#
        );
        let leview = Leview::start_with_settings(&[&folder.path], &settings).unwrap();
        leview.find("image").unwrap();
        leview.press("e").unwrap();
        leview.find("crop-frame").unwrap();
        let border = border(&leview);
        for tool in ["tool-rotate", "tool-adjust", "tool-crop"] {
            leview.click(tool).unwrap();
            for width in [420.0, 440.0, 480.0] {
                leview.resize(width, 560.0).unwrap();
                sleep(Duration::from_millis(400));
                let window = leview.window().unwrap().get_bounding_rectangle().unwrap();
                let parts = leview.parts_of_window(&leview.window().unwrap()).unwrap();
                for part in parts {
                    let id = part.get_automation_id().unwrap_or_default();
                    let bounds = part.get_bounding_rectangle().unwrap();
                    let is_out = bounds.get_left() < window.get_left() + border
                        || bounds.get_right() > window.get_right() - border;
                    // The handles of the frame are around the picture, and have no identifier.
                    if is_out && !id.is_empty() {
                        outside.push(format!(
                            "{id} at {width} in {language}, {tool}: {bounds} of {window}"
                        ));
                    }
                }
            }
        }
        leview.resize(420.0, 560.0).unwrap();
        leview.click("tool-rotate").unwrap();
        leview.click("turn-right").unwrap();
        wait_until_enabled(&leview, "edit-save", true);
        leview.click("edit-save").unwrap();
        leview.find("save-name").unwrap();
        leview.press("{esc}").unwrap();
        leview.click("edit-leave").unwrap();
        leview.find("edit-stay").unwrap();
        leview.invoke("dialog-other").unwrap();
        leview.find("edit").unwrap();
    }
    assert!(outside.is_empty(), "{outside:#?}");
    assert!(folder.is_intact());
}

/// FR-18/AC-3 with edits, in each format that can be written. The file is opened again by editing it.
#[test]
fn an_edited_image_takes_the_place_of_its_original_in_each_format() {
    for (extension, start) in [
        ("jpg", &b"\xFF\xD8\xFF"[..]),
        ("png", b"\x89PNG"),
        ("webp", b"RIFF"),
        ("tif", b"II"),
        ("bmp", b"BM"),
    ] {
        let original = format!("a.{extension}");
        let folder = Folder::of(&[(&format!("sample.{extension}"), &original)]);
        let leview = folder.edit();
        let [width, height] = said_size(&leview);
        assert_ne!(width, height);
        leview.click("tool-rotate").unwrap();
        leview.click("turn-right").unwrap();
        leview.press("{ctrl}s").unwrap();
        leview.click("save-replace").unwrap();
        let title = expected("¿Reemplazar {}?", "Replace {}?").replace("{}", &original);
        wait_for_name(&leview, "dialog", &title);
        leview.click("dialog-accept").unwrap();
        let said = expected("Se reemplazó {}", "{} was replaced").replace("{}", &original);
        wait_for_name(&leview, "file-notice", &said);
        assert!(!folder.is_intact());
        assert!(fs::read(&folder.path).unwrap().starts_with(start));
        assert_eq!(folder.names(), [original]);
        leview.find("image").unwrap();
        leview.find("zoom-in").unwrap();
        leview.press("e").unwrap();
        leview.find("crop-frame").unwrap();
        assert_eq!(said_size(&leview), [height, width], "{extension}");
    }
}
