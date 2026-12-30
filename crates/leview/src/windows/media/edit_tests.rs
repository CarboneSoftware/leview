//! Editing the image of a window. The pixels are drawn as in the program, and no file is written.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    Bounds, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, Pixels, ScrollDelta,
    ScrollEvent, TestAppContext, VisualContext, VisualTestContext, point, px, size,
};
use leview_core::ErrorKind;
use leview_core::edit::{Adjust, EditDoc};
use leview_core::picture::Size;

use super::*;
use crate::editor::ImageEditor;
use crate::editor::save_dialog::testing::{FakeSaver, use_fake_saver};
use crate::i18n::Language;
use crate::opening::testing::{FakeFolder, Fakes, use_fake_files};
use crate::saving::Saved;
use crate::ui::testing::{
    accessibility_tree, announced, assert_announced, assert_tooltip, can_press, focused, press,
};
use crate::viewer::image::testing::{Shared, give_pictures};
use crate::windows::MIN_SIZE;

pub(super) struct Editor<'a> {
    images: Shared,
    folder: Arc<Mutex<FakeFolder>>,
    pub(super) saver: Arc<Mutex<FakeSaver>>,
    media: Entity<MediaWindow>,
    pub(super) cx: &'a mut VisualTestContext,
}

/// That of the windows of the tests.
pub(super) const SCALE: f32 = 2.0;
const WIDE: [f32; 2] = [1280.0, 800.0];

/// Opens the second of three images, all of the size that their names say.
pub(super) fn open<'a>(
    names: [&'static str; 3],
    picture: Size,
    cx: &'a mut TestAppContext,
) -> Editor<'a> {
    open_in(Language::English, names, picture, cx)
}

fn open_in<'a>(
    language: Language,
    names: [&'static str; 3],
    picture: Size,
    cx: &'a mut TestAppContext,
) -> Editor<'a> {
    let (fakes, saver) = cx.update(|cx| {
        app::init(language, cx);
        (use_fake_files(cx), use_fake_saver(cx))
    });
    let Fakes { images, folder, .. } = fakes;
    folder.lock().unwrap().names = names.to_vec();
    images.lock().unwrap().picture_size = Some(picture);
    let path = PathBuf::from(r"C:\Fotos").join(names[1]);
    let (media, cx) = cx.add_window_view(|window, cx| {
        let mut media = MediaWindow::new(window, cx);
        media.show(path.into(), window, cx);
        media
    });
    cx.simulate_accessibility_activation();
    let mut editor = Editor {
        images,
        folder,
        saver,
        media,
        cx,
    };
    editor.resize(WIDE);
    editor
}

const PHOTOS: [&str; 3] = ["400x299.png", "400x300.png", "400x301.png"];

/// One that is already being edited.
pub(super) fn edit(cx: &mut TestAppContext) -> Editor<'_> {
    let mut editor = open(PHOTOS, [400, 300], cx);
    editor.press("e");
    assert!(editor.is_editing());
    editor
}

impl Editor<'_> {
    /// Another window of the same program, which is being edited too.
    pub(super) fn another(&mut self) -> Editor<'static> {
        let path = PathBuf::from(r"C:\Fotos").join(PHOTOS[1]);
        let before = self.cx.windows();
        self.cx
            .update(|_, cx| MediaWindow::open(Some(path.into()), false, cx));
        self.cx.run_until_parked();
        let mut windows = self.cx.windows().into_iter();
        let window = windows.find(|window| !before.contains(window)).unwrap();
        let media = window.downcast::<MediaWindow>().unwrap();
        let media = self.cx.update(|_, cx| media.entity(cx)).unwrap();
        let cx = VisualTestContext::from_window(window, self.cx).into_mut();
        cx.simulate_accessibility_activation();
        let mut editor = Editor {
            images: self.images.clone(),
            folder: self.folder.clone(),
            saver: self.saver.clone(),
            media,
            cx,
        };
        editor.resize(WIDE);
        editor.press("e");
        assert!(editor.is_editing());
        editor
    }

    pub(super) fn resize(&mut self, [width, height]: [f32; 2]) {
        self.cx.simulate_resize(size(px(width), px(height)));
        self.cx.run_until_parked();
    }

    pub(super) fn area(&mut self, id: &'static str) -> Bounds<Pixels> {
        self.cx.run_until_parked();
        self.cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("there is no {id}"))
    }

    pub(super) fn sees(&mut self, id: &'static str) -> bool {
        self.cx.run_until_parked();
        self.cx.debug_bounds(id).is_some()
    }

    pub(super) fn press(&mut self, keys: &'static str) {
        press(self.cx, keys);
        self.cx.run_until_parked();
    }

    pub(super) fn click(&mut self, id: &'static str) {
        let centre = self.area(id).center();
        self.cx.simulate_click(centre, Modifiers::default());
        self.cx.run_until_parked();
    }

    /// Drags from the middle of something, in steps. The distance is in real pixels, which at 100 % are those of the picture.
    pub(super) fn drag(&mut self, id: &'static str, by: [f32; 2]) {
        let [x, y] = by.map(|side| side / SCALE);
        let from = self.area(id).center();
        let none = Modifiers::default();
        self.cx.simulate_mouse_down(from, MouseButton::Left, none);
        for step in 1..=4 {
            let part = step as f32 / 4.0;
            let to = from + point(px(x * part), px(y * part));
            self.cx.simulate_mouse_move(to, MouseButton::Left, none);
        }
        let to = from + point(px(x), px(y));
        self.cx.simulate_mouse_up(to, MouseButton::Left, none);
        self.cx.run_until_parked();
    }

    pub(super) fn title(&mut self) -> String {
        self.cx.run_until_parked();
        self.cx.window_title().unwrap_or_default()
    }

    pub(super) fn is_editing(&mut self) -> bool {
        self.sees("edit-stage")
    }

    pub(super) fn says(&mut self, text: &str) -> bool {
        self.cx.run_until_parked();
        announced(self.cx).iter().any(|(_, said)| said == text)
    }

    /// The size of what would be saved, as it is on screen.
    pub(super) fn size(&mut self) -> String {
        let tree = accessibility_tree(self.cx);
        let mut nodes = tree["nodes"].as_object().unwrap().values();
        let node = nodes
            .find(|node| node["element_id"] == r#"Name("edit-size")"#)
            .unwrap();
        node["aria"]["label"].as_str().unwrap().to_owned()
    }

    /// What a slider says of its value.
    pub(super) fn value(&mut self, id: &str) -> String {
        let tree = accessibility_tree(self.cx);
        let id = format!("Name(\"{id}\")");
        let mut nodes = tree["nodes"].as_object().unwrap().values();
        let node = nodes.find(|node| node["element_id"] == id).unwrap();
        node["aria"]["value"].as_str().unwrap().to_owned()
    }

    /// Holds a key down until it has been said so many times.
    pub(super) fn hold(&mut self, key: &'static str, times: usize) {
        let keystroke = Keystroke::parse(key).unwrap();
        for time in 0..times {
            self.cx.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: time > 0,
                prefer_character_input: false,
            });
        }
        self.cx.simulate_event(KeyUpEvent { keystroke });
        self.cx.run_until_parked();
    }

    /// Nothing changes for a while.
    pub(super) fn rest(&mut self) {
        self.cx.run_until_parked();
        self.cx.executor().advance_clock(Duration::from_secs(1));
        self.cx.run_until_parked();
    }

    /// What an input method shows until the user has chosen.
    pub(super) fn compose(&mut self, text: &str) {
        let editor = self.media.read_with(self.cx, |media, _| {
            media.editing.as_ref().unwrap().image().clone()
        });
        self.cx.update(|window, cx| {
            editor.update(cx, |editor, cx| {
                gpui::EntityInputHandler::replace_and_mark_text_in_range(
                    editor, None, text, None, window, cx,
                );
            });
        });
        self.cx.run_until_parked();
    }

    /// Chooses several fonts, without anything running in the background between them.
    pub(super) fn choose_fonts(&mut self, fonts: &[&str]) {
        let editor = self.media.read_with(self.cx, |media, _| {
            media.editing.as_ref().unwrap().image().clone()
        });
        editor.update(self.cx, |editor, cx| {
            for font in fonts {
                editor.choose_font_for_test(font, cx);
            }
        });
        self.cx.run_until_parked();
    }

    /// Keys and letters, without anything running in the background between them.
    pub(super) fn at_once(&mut self, keys: &[&'static str]) {
        self.at_once_and(keys, |_, _, _| {});
    }

    /// The same, and then something else before anything runs in the background.
    pub(super) fn at_once_and(
        &mut self,
        keys: &[&'static str],
        then: impl FnOnce(&mut MediaWindow, &mut Window, &mut Context<MediaWindow>),
    ) {
        let media = self.media.clone();
        self.cx.update(|window, cx| {
            let editor = media.read(cx).editing.as_ref().unwrap().image().clone();
            editor.update(cx, |editor, cx| {
                for key in keys {
                    if *key == "new" {
                        // A text in the middle, as with Enter.
                        editor.act_for_test("new", window, cx);
                    } else if key.len() == 1 {
                        gpui::EntityInputHandler::replace_text_in_range(
                            editor, None, key, window, cx,
                        );
                    } else {
                        let event = KeyDownEvent {
                            keystroke: Keystroke::parse(key).unwrap(),
                            is_held: false,
                            prefer_character_input: false,
                        };
                        editor.press_key_for_test(&event, window, cx);
                    }
                }
            });
            assert!(
                keys.first() != Some(&"new") || editor.read(cx).is_busy(),
                "nothing waits"
            );
            // What has the focus is on screen, so that actions reach it.
            window.draw(cx).clear(cx);
            media.update(cx, |media, cx| then(media, window, cx));
        });
        self.cx.run_until_parked();
    }

    /// Does something with the editor, for what a test cannot do with a key.
    pub(super) fn change_editor(
        &mut self,
        act: impl FnOnce(&mut ImageEditor, &mut Window, &mut Context<ImageEditor>),
    ) {
        let media = self.media.clone();
        self.cx.update(|window, cx| {
            let editor = media.read(cx).editing.as_ref().unwrap().image().clone();
            editor.update(cx, |editor, cx| act(editor, window, cx));
        });
    }

    pub(super) fn is_open(&mut self) -> bool {
        self.cx.run_until_parked();
        !self.cx.windows().is_empty()
    }

    pub(super) fn with_editor<T>(&mut self, ask: impl FnOnce(&ImageEditor) -> T) -> T {
        self.media.read_with(self.cx, |media, cx| {
            ask(media.editing.as_ref().unwrap().image().read(cx))
        })
    }

    /// The images that are opened from now on say that they have so many hundredths of dots per inch.
    pub(super) fn set_density(&mut self, density: Option<[u32; 2]>) {
        self.images.lock().unwrap().density = density;
    }

    /// Whether the last metadata that was asked for is that of a picture with something hidden.
    pub(super) fn asks_to_hide(&mut self) -> bool {
        self.cx.run_until_parked();
        self.images.lock().unwrap().hides
    }

    /// Whether something would be lost.
    pub(super) fn has_edits(&mut self) -> bool {
        self.cx.run_until_parked();
        self.media
            .read_with(self.cx, |media, cx| media.has_edits(cx))
    }

    /// The edits of the only save.
    pub(super) fn saved_edits(&mut self) -> EditDoc {
        self.saver.lock().unwrap().edits.remove(0)
    }

    /// Saves a copy and says with which edits.
    pub(super) fn save(&mut self) -> (String, EditDoc) {
        self.press("ctrl-s enter");
        let mut saver = self.saver.lock().unwrap();
        (saver.saved.remove(0), saver.edits.remove(0))
    }
}

/// FR-45 and P12/AC-5: open, E, drag, Ctrl+S and Enter.
#[gpui::test]
fn a_crop_is_saved_as_a_copy_in_a_few_steps(cx: &mut TestAppContext) {
    let mut editor = open(PHOTOS, [400, 300], cx);
    editor.press("e");
    assert!(editor.is_editing() && !editor.has_edits());
    assert_eq!(editor.size(), "400 × 300 px");
    // At 100 %, each pixel of the picture is one of the screen.
    editor.drag("crop-bottom-right", [-100.0, -50.0]);
    assert_eq!(editor.size(), "300 × 250 px");
    let (saved, edits) = editor.save();
    assert_eq!(saved, "400x300 (edited).png png 90 300x250 free");
    assert_eq!(edits.size([400, 300]), [300, 250]);
    assert_eq!(editor.images.lock().unwrap().metadata, [[300, 250]; 2]);
    // The window shows the copy, and it is not being edited.
    assert_eq!(editor.title(), "400x300 (edited).png - Leview");
    assert!(!editor.is_editing());
    assert!(editor.says("Copy saved"));
}

#[gpui::test]
fn the_editor_opens_as_in_the_design(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    for id in ["undo", "redo", "edit-save", "crop-reset", "crop-apply"] {
        assert!(editor.sees(id), "{id}");
    }
    for name in ["Undo", "Redo", "Save", "Reset", "Apply crop"] {
        assert!(!can_press(editor.cx, name), "{name}");
    }
    for name in ["Leave", "Crop", "Rotate", "Adjust", "More", "Zoom in"] {
        assert!(can_press(editor.cx, name), "{name}");
    }
    assert!(!editor.says("Not saved"));
    let panel = editor.area("edit-panel");
    assert_eq!(panel.size.width, px(288.0));
    assert_eq!(panel.right(), px(WIDE[0]));
    let stage = editor.area("edit-stage");
    assert_eq!((stage.left(), stage.right()), (px(0.0), panel.left()));
    // The frame is around the whole picture, in the middle.
    let frame = editor.area("crop-frame");
    assert_eq!(frame.size, size(px(400.0 / SCALE), px(300.0 / SCALE)));
    assert_eq!(frame.center(), stage.center());

    editor.drag("crop-left", [40.0, 0.0]);
    assert!(editor.says("Not saved") && editor.sees("crop-size"));
    for name in ["Undo", "Save", "Reset", "Apply crop"] {
        assert!(can_press(editor.cx, name), "{name}");
    }
}

/// FR-12/AC-1 and P12/AC-3.
#[gpui::test]
fn a_crop_is_applied_and_can_be_changed_later(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.drag("crop-top-left", [100.0, 60.0]);
    assert_eq!(editor.size(), "300 × 240 px");
    editor.drag("crop-frame", [-30.0, -999.0]);
    assert_eq!(editor.size(), "300 × 240 px");
    editor.click("crop-apply");
    assert!(!editor.sees("crop-frame"));
    let image = editor.media.read_with(editor.cx, |media, cx| {
        let editing = media.editing.as_ref().unwrap();
        editing.image().read(cx).shown_size()
    });
    assert_eq!(image, [300, 240]);

    editor.click("tool-crop");
    let (frame, stage) = (editor.area("crop-frame"), editor.area("edit-stage"));
    // The whole picture is in the middle again, and the frame where it was left.
    let corner = stage.center() - point(px(200.0 / SCALE), px(150.0 / SCALE));
    assert_eq!(frame.origin, corner + point(px(70.0 / SCALE), px(0.0)));
    editor.click("crop-reset");
    assert_eq!(editor.size(), "400 × 300 px");
    assert!(!editor.has_edits());
}

/// FR-12/AC-2.
#[gpui::test]
fn the_frame_keeps_the_proportion(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    for (id, expected) in [
        ("crop-1-1", "300 × 300 px"),
        ("crop-16-9", "400 × 225 px"),
        ("crop-3-2", "400 × 267 px"),
        ("crop-4-3", "400 × 300 px"),
        ("crop-original", "400 × 300 px"),
        ("crop-1-1", "300 × 300 px"),
    ] {
        editor.click(id);
        assert_eq!(editor.size(), expected, "{id}");
    }
    editor.drag("crop-right", [-100.0, 0.0]);
    assert_eq!(editor.size(), "200 × 200 px");
    editor.drag("crop-top", [0.0, 50.0]);
    assert_eq!(editor.size(), "150 × 150 px");
    // Free, it goes on from there.
    editor.click("crop-free");
    editor.drag("crop-right", [50.0, 0.0]);
    assert_eq!(editor.size(), "200 × 150 px");
}

/// FR-12/AC-3 and FR-12/AC-4.
#[gpui::test]
fn an_image_is_turned_flipped_and_straightened(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-rotate");
    assert!(!editor.has_edits());
    editor.click("turn-right");
    editor.click("flip-across");
    // From the middle of the rail to its end.
    editor.drag("edit-tilt", [500.0, 0.0]);
    assert_eq!(editor.value("edit-tilt"), "45°");
    editor.click("reset-tilt");
    assert_eq!(editor.value("edit-tilt"), "0°");
    assert!(!can_press(editor.cx, "Reset straighten"));
    let (saved, edits) = editor.save();
    assert_eq!(saved, "400x300 (edited).png png 90 300x400 free");
    let mut expected = EditDoc::default();
    expected.geometry.turn(1);
    expected.geometry.flip_across();
    assert_eq!(edits, expected);
}

#[gpui::test]
fn a_whole_drag_of_a_slider_is_one_step(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-rotate");
    editor.drag("edit-tilt", [60.0, 0.0]);
    let first = editor.value("edit-tilt");
    editor.drag("edit-tilt", [-60.0, 0.0]);
    assert_ne!(editor.value("edit-tilt"), first);
    editor.press("ctrl-z");
    assert_eq!(editor.value("edit-tilt"), first);
    editor.press("ctrl-z");
    assert_eq!(editor.value("edit-tilt"), "0°");
    assert!(!can_press(editor.cx, "Undo"));
}

/// FR-16/AC-1 and FR-16/AC-2.
#[gpui::test]
fn each_adjustment_changes_and_is_reset_alone(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-adjust");
    editor.drag("adjust-brightness", [500.0, 0.0]);
    editor.drag("adjust-contrast", [-500.0, 0.0]);
    editor.drag("adjust-saturation", [500.0, 0.0]);
    assert_eq!(editor.value("adjust-brightness"), "+100");
    assert_eq!(editor.value("adjust-contrast"), "-100");
    editor.click("reset-brightness");
    assert_eq!(editor.value("adjust-brightness"), "0");
    let (_, edits) = editor.save();
    let expected = Adjust {
        brightness: 0,
        contrast: -100,
        saturation: 100,
    };
    assert_eq!(edits.adjust, expected);
}

/// FR-11/AC-1.
#[gpui::test]
fn every_change_can_be_undone_and_done_again(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.drag("crop-right", [-100.0, 0.0]);
    editor.press("enter");
    editor.click("tool-rotate");
    editor.click("turn-left");
    editor.click("flip-down");
    editor.click("tool-adjust");
    editor.drag("adjust-contrast", [40.0, 0.0]);
    let contrast = editor.value("adjust-contrast");
    // The frame, its crop, the turn, the flip and the contrast.
    for left in (0..5).rev() {
        editor.press("ctrl-z");
        assert_eq!(can_press(editor.cx, "Undo"), left > 0, "{left}");
    }
    assert!(!editor.has_edits() && !can_press(editor.cx, "Save"));
    for left in (0..5).rev() {
        editor.press("ctrl-y");
        assert_eq!(can_press(editor.cx, "Redo"), left > 0, "{left}");
    }
    editor.click("tool-adjust");
    assert_eq!(editor.value("adjust-contrast"), contrast);
    let (saved, _) = editor.save();
    assert_eq!(saved, "400x300 (edited).png png 90 300x300 free");
}

/// P12/AC-4.
#[gpui::test]
fn everything_works_with_the_keyboard_alone(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    let go_to = |editor: &mut Editor, name: &str| {
        for _ in 0..40 {
            if focused(editor.cx) == name {
                return;
            }
            editor.press("tab");
        }
        panic!("Tab does not reach {name}");
    };
    go_to(&mut editor, "Crop frame");
    assert!(editor.sees("focus-ring"));
    // Each arrow is 8 pixels of the design, which are 16 of the picture, and with Shift the last edge goes there.
    editor.press("shift-left shift-left shift-up right down");
    assert_eq!(editor.size(), "368 × 284 px");
    editor.press("enter");
    assert!(!editor.sees("crop-frame"));
    // The crop, and then each key that was pressed.
    editor.press("ctrl-z ctrl-z");
    assert_eq!(editor.size(), "368 × 284 px");
    editor.press("ctrl-z");
    assert_eq!(editor.size(), "368 × 284 px");
    editor.press("ctrl-z");
    assert_eq!(editor.size(), "368 × 300 px");
    editor.press("ctrl-z ctrl-z");
    assert_eq!(editor.size(), "400 × 300 px");
    assert!(!can_press(editor.cx, "Undo"));
    editor.press("ctrl-y ctrl-y ctrl-y ctrl-y ctrl-y ctrl-y");

    go_to(&mut editor, "Free");
    editor.press("right right");
    assert_eq!(editor.size(), "284 × 284 px");
    // Out of the controls, Enter applies the crop.
    editor.click("edit-stage");
    editor.press("enter");
    assert!(!editor.sees("crop-frame"));

    go_to(&mut editor, "Rotate");
    editor.press("enter");
    go_to(&mut editor, "Left");
    editor.press("space");
    go_to(&mut editor, "Straighten");
    editor.press("right right right");
    assert_eq!(editor.value("edit-tilt"), "0.3°");
    editor.press("ctrl-z");
    assert_eq!(editor.value("edit-tilt"), "0.2°");
    go_to(&mut editor, "Adjust");
    editor.press("enter");
    go_to(&mut editor, "Saturation");
    editor.press("end home");
    assert_eq!(editor.value("adjust-saturation"), "-100");
    editor.press("ctrl-z");
    assert_eq!(editor.value("adjust-saturation"), "+100");
    go_to(&mut editor, "Leave");
    editor.press("enter");
    assert_announced(editor.cx, "Dialog", "Save your changes?");
    editor.press("escape");
    assert!(editor.is_editing() && editor.has_edits());
}

/// FR-11/AC-1: a key that is held down is a step, and pressing it again is another one.
#[gpui::test]
fn a_key_that_is_held_down_is_one_step(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.drag("crop-right", [-100.0, 0.0]);
    editor.hold("shift-left", 5);
    assert_eq!(editor.size(), "220 × 300 px");
    editor.hold("shift-left", 3);
    assert_eq!(editor.size(), "172 × 300 px");
    editor.press("ctrl-z");
    assert_eq!(editor.size(), "220 × 300 px");
    editor.press("ctrl-z");
    assert_eq!(editor.size(), "300 × 300 px");

    editor.click("tool-adjust");
    while focused(editor.cx) != "Contrast" {
        editor.press("tab");
    }
    editor.hold("right", 4);
    editor.press("right");
    // A drag is not part of what the keys did.
    editor.drag("adjust-contrast", [30.0, 0.0]);
    let dragged = editor.value("adjust-contrast");
    assert_ne!(dragged, "+5");
    editor.press("ctrl-z");
    assert_eq!(editor.value("adjust-contrast"), "+5");
    editor.press("ctrl-z");
    assert_eq!(editor.value("adjust-contrast"), "+4");
    editor.press("ctrl-z");
    assert_eq!(editor.value("adjust-contrast"), "0");
}

/// The picture is seen at once with less care, and as it would be saved when nothing changes for a moment.
#[gpui::test]
fn the_picture_is_drawn_with_all_care_when_it_rests(cx: &mut TestAppContext) {
    // Larger than what is drawn while it moves.
    let names = ["1x1.png", "2400x1500.png", "2x2.png"];
    let mut editor = open(names, [2400, 1500], cx);
    editor.press("e");
    let drawn = |editor: &mut Editor| {
        editor.cx.run_until_parked();
        editor.with_editor(|editor| editor.drawn_size())
    };
    editor.click("tool-rotate");
    editor.drag("edit-tilt", [60.0, 0.0]);
    let (size, is_rough) = drawn(&mut editor);
    assert!(is_rough && size[0] * size[1] <= 1_502_000, "{size:?}");
    editor.rest();
    let (exact, is_rough) = drawn(&mut editor);
    assert!(!is_rough && exact[0] > size[0]);

    // What is kept needs only its colours, so it stays as sharp.
    editor.click("tool-adjust");
    editor.drag("adjust-contrast", [60.0, 0.0]);
    assert_eq!(drawn(&mut editor), (exact, false));

    // The part that is seen, when it is larger than the window.
    for _ in 0..8 {
        editor.click("zoom-in");
    }
    editor.rest();
    editor.drag("adjust-contrast", [-60.0, 0.0]);
    editor.rest();
    assert!(!drawn(&mut editor).1);
}

/// The memory of a large image is not freed by who draws the window.
#[gpui::test]
fn the_pixels_are_freed_in_the_background(cx: &mut TestAppContext) {
    for is_early in [false, true] {
        let mut editor = open(PHOTOS, [400, 300], cx);
        editor.images.lock().unwrap().hold_pictures = is_early;
        editor.press("e");
        if is_early {
            // The pixels arrive when the editor is gone.
            editor.press("pagedown");
            give_pictures(&editor.images);
            editor.cx.run_until_parked();
            assert!(!editor.is_editing());
            continue;
        }
        let canvas = editor.with_editor(|editor| editor.canvas_for_test());
        assert!(canvas.upgrade().is_some());
        editor.media.update_in(editor.cx, |media, window, cx| {
            media.carry_out(Intent::Leave, window, cx);
        });
        // Nobody has it but the background, which has not begun.
        assert_eq!(canvas.strong_count(), 1);
        editor.cx.run_until_parked();
        assert_eq!(canvas.strong_count(), 0);
    }
}

#[gpui::test]
fn a_change_that_cannot_be_shown_is_told(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    let text = "The last change couldn’t be shown. What you see isn’t what would be saved.";
    editor.click("tool-rotate");
    editor.rest();
    let canvas = editor.with_editor(|editor| editor.canvas_for_test());
    let fail = |fails| {
        let canvas = canvas.upgrade().unwrap();
        canvas
            .fails
            .store(fails, std::sync::atomic::Ordering::Relaxed);
    };
    fail(true);
    editor.click("turn-right");
    assert!(editor.says(text));
    editor.rest();
    assert!(editor.says(text) && editor.has_edits());
    // Without the change, what is seen is true again, and nothing has to be drawn.
    editor.press("ctrl-z");
    assert!(!editor.says(text) && !editor.has_edits());
    editor.press("ctrl-y");
    assert!(editor.says(text));
    fail(false);
    editor.click("turn-right");
    assert!(!editor.says(text));
}

/// FR-11/AC-3: what is over the picture goes with it.
#[gpui::test]
fn the_frame_follows_the_picture_when_it_is_zoomed_and_moved(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.drag("crop-top-left", [100.0, 100.0]);
    let before = editor.area("crop-frame");
    let at = before.origin;
    editor.cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Lines(point(0.0, 9.0)),
        ..ScrollEvent::default()
    });
    let after = editor.area("crop-frame");
    let near = |one: Pixels, other: Pixels| (one - other).abs() <= px(1.5);
    // The corner under the pointer stays, and the rest grows from there.
    assert!(near(after.left(), at.x) && near(after.top(), at.y));
    let times = 1.25_f32.powi(3);
    assert!(near(after.size.width, before.size.width * times));
    assert_eq!(editor.size(), "300 × 200 px");
    // The same distance of the pointer is now less of the picture.
    editor.drag("crop-right", [-times * 100.0, 0.0]);
    assert_eq!(editor.size(), "200 × 200 px");

    editor.click("zoom-in");
    editor.click("zoom-in");
    let before = editor.area("crop-frame").origin;
    editor.press("ctrl-right");
    let after = editor.area("crop-frame").origin;
    assert!(after.x < before.x && after.y == before.y);
    editor.click("fit");
    let (frame, stage) = (editor.area("crop-frame"), editor.area("edit-stage"));
    assert!(frame.right() < stage.right() && frame.bottom() < stage.bottom());
}

/// FR-11/AC-2, with each reason to leave and each answer.
#[gpui::test]
fn leaving_with_edits_asks_first(cx: &mut TestAppContext) {
    let reasons: [fn(&mut Editor) -> bool; 3] = [
        |editor| {
            editor.click("edit-leave");
            true
        },
        |editor| {
            editor.press("pagedown");
            true
        },
        |editor| editor.cx.simulate_close(),
    ];
    for (number, leave) in reasons.into_iter().enumerate() {
        fn start(cx: &mut TestAppContext) -> Editor<'_> {
            let mut editor = edit(cx);
            editor.click("tool-rotate");
            editor.click("turn-right");
            editor
        }
        let ask = |editor: &mut Editor| {
            leave(editor);
            assert_announced(editor.cx, "Dialog", "Save your changes?");
            assert!(editor.says("400x300.png has edits you haven’t saved."));
        };
        let has_closed = |editor: &mut Editor| {
            editor.cx.run_until_parked();
            let window = editor.cx.window_handle();
            !editor.cx.windows().contains(&window)
        };

        // To stay leaves everything as it was.
        let mut editor = start(cx);
        ask(&mut editor);
        editor.click("edit-stay");
        assert!(editor.is_editing() && editor.has_edits() && !editor.sees("dialog"));
        // And then to discard them.
        ask(&mut editor);
        editor.click("dialog-other");
        match number {
            0 => assert_eq!(editor.title(), "400x300.png - Leview"),
            1 => assert_eq!(editor.title(), "400x301.png - Leview"),
            _ => assert!(has_closed(&mut editor)),
        }
        assert!(number == 2 || !editor.is_editing());
        assert!(editor.saver.lock().unwrap().saved.is_empty());

        // To save them, and then to do what was asked for.
        let mut editor = start(cx);
        ask(&mut editor);
        editor.click("dialog-accept");
        assert_announced(editor.cx, "Dialog", "Save image");
        editor.press("escape");
        assert!(editor.is_editing() && editor.has_edits());
        ask(&mut editor);
        editor.press("enter");
        editor.click("dialog-accept");
        assert_eq!(editor.saver.lock().unwrap().saved.len(), 1);
        match number {
            0 => assert_eq!(editor.title(), "400x300 (edited).png - Leview"),
            1 => {
                assert_eq!(editor.title(), "400x301.png - Leview");
                assert!(editor.says("Copy saved") && !editor.sees("file-notice-show"));
            }
            _ => assert!(has_closed(&mut editor)),
        }
    }
}

/// BR-08: Windows is told why the session cannot end, for as long as there is a reason.
#[gpui::test]
fn the_session_waits_for_the_edits(cx: &mut TestAppContext) {
    fn reason(editor: &mut Editor) -> Option<String> {
        editor.cx.run_until_parked();
        let media = editor.media.clone();
        let reason = editor
            .cx
            .update(|_, cx| media.read(cx).session_reason.clone());
        reason.map(String::from)
    }
    let mut editor = edit(cx);
    assert_eq!(reason(&mut editor), None);
    editor.click("tool-rotate");
    editor.click("turn-right");
    let unsaved = Some("400x300.png has edits you haven’t saved.".to_owned());
    assert_eq!(reason(&mut editor), unsaved);
    editor.saver.lock().unwrap().hold = true;
    editor.press("ctrl-s enter");
    let working = Some("400x300.png is still being saved or printed.".to_owned());
    assert_eq!(reason(&mut editor), working);
    editor.saver.lock().unwrap().end(Saved::Cancelled);
    assert_eq!(reason(&mut editor), unsaved);
    editor.press("escape");
    editor.press("ctrl-z");
    assert_eq!(reason(&mut editor), None);
}

/// FR-45/AC-3.
#[gpui::test]
fn the_tooltips_of_the_editor_say_its_keys(cx: &mut TestAppContext) {
    let editor = open(PHOTOS, [400, 300], cx);
    assert_tooltip(editor.cx, "edit", "Edit", "E");
    let mut editor = edit(cx);
    editor.click("tool-rotate");
    editor.click("turn-right");
    editor.click("turn-right");
    editor.press("ctrl-z");
    assert_tooltip(editor.cx, "undo", "Undo", "Ctrl+Z");
    assert_tooltip(editor.cx, "redo", "Redo", "Ctrl+Y");
    assert_tooltip(editor.cx, "edit-save", "Save", "Ctrl+S");
}

/// The button says that it can be done, so the key is not lost.
#[gpui::test]
fn an_image_that_is_about_to_come_is_edited_when_it_does(cx: &mut TestAppContext) {
    let mut editor = open(PHOTOS, [400, 300], cx);
    editor.cx.run_until_parked();
    editor.folder.lock().unwrap().hold = true;
    editor.images.lock().unwrap().picture_size = Some([400, 301]);
    let release = |editor: &mut Editor| {
        editor.folder.lock().unwrap().let_go();
        editor.cx.run_until_parked();
    };
    editor.press("right e");
    assert!(!editor.is_editing(), "the image of before is not the one");
    release(&mut editor);
    assert!(editor.is_editing());
    assert_eq!(editor.title(), "400x301.png - Leview");
    editor.click("edit-leave");
    assert!(!editor.is_editing());

    // Whoever goes on to another one has changed their mind.
    editor.press("left e left");
    release(&mut editor);
    release(&mut editor);
    assert_eq!(editor.title(), "400x299.png - Leview");
    assert!(!editor.is_editing());
}

#[gpui::test]
fn without_edits_nobody_is_asked(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("edit-leave");
    assert!(!editor.is_editing() && !editor.sees("dialog"));
    editor.press("e pageup");
    assert_eq!(editor.title(), "400x299.png - Leview");
    assert!(!editor.is_editing());
    // There is nothing before the first one, and so nothing to ask.
    editor.images.lock().unwrap().picture_size = Some([400, 299]);
    editor.press("e");
    editor.click("tool-rotate");
    editor.click("turn-right");
    editor.press("pageup");
    assert!(editor.is_editing() && !editor.sees("dialog"));
}

#[gpui::test]
fn closing_while_the_edits_are_about_to_be_saved_asks_too(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.drag("crop-right", [-100.0, 0.0]);
    editor.click("edit-save");
    assert_announced(editor.cx, "Dialog", "Save image");
    assert!(!editor.cx.simulate_close());
    assert_announced(editor.cx, "Dialog", "Save your changes?");
    editor.press("escape");
    assert!(editor.is_editing() && editor.has_edits());

    // During the save, it says what would be lost.
    editor.saver.lock().unwrap().hold = true;
    editor.press("ctrl-s enter");
    assert!(!editor.cx.simulate_close());
    assert!(editor.says(
        "Closing now would cancel the save and discard your edits. The original won’t change either way."
    ));
}

/// To wait would change the original, so the question cannot say that it never changes.
#[gpui::test]
fn closing_during_a_replacement_says_that_the_original_stays(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.drag("crop-right", [-100.0, 0.0]);
    editor.saver.lock().unwrap().hold = true;
    editor.press("ctrl-s");
    editor.click("save-replace");
    editor.press("enter");
    assert!(!editor.cx.simulate_close());
    assert!(editor.says(
        "Closing now would cancel the save and discard your edits, and the original would stay as it was."
    ));
}

/// FR-18/AC-8 with edits.
#[gpui::test]
fn a_save_that_fails_keeps_the_edits(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.drag("crop-right", [-100.0, 0.0]);
    editor.saver.lock().unwrap().ending = Some(Err(ErrorKind::DiskFull));
    editor.press("ctrl-s enter");
    assert_announced(editor.cx, "Dialog", "The image wasn’t saved");
    assert!(editor.says("Your edits are still here and the original hasn’t changed."));
    editor.click("dialog-cancel");
    assert!(editor.is_editing() && editor.has_edits());
    assert_eq!(editor.size(), "300 × 300 px");
    editor.saver.lock().unwrap().saved.clear();
    editor.saver.lock().unwrap().edits.clear();
    assert_eq!(editor.save().0, "400x300 (edited).png png 90 300x300 free");
}

/// The original has changed or is gone, and nobody can read what goes with the picture.
#[gpui::test]
fn edits_can_be_saved_without_the_original(cx: &mut TestAppContext) {
    let lost = "Some metadata of the original won’t be saved.";
    let mut editor = edit(cx);
    editor.drag("crop-right", [-100.0, 0.0]);
    editor.press("ctrl-s");
    editor.images.lock().unwrap().no_metadata = true;
    // What is known is of this size.
    editor.press("enter");
    assert_eq!(editor.saver.lock().unwrap().saved.len(), 1);

    let mut editor = edit(cx);
    editor.drag("crop-right", [-100.0, 0.0]);
    editor.press("ctrl-s");
    assert!(!editor.says(lost));
    editor.images.lock().unwrap().no_metadata = true;
    editor.click("save-width");
    editor.press("ctrl-a");
    editor.cx.simulate_input("150");
    editor.press("enter");
    // First it is said, and then it is saved.
    assert!(editor.says(lost) && editor.saver.lock().unwrap().saved.is_empty());
    editor.press("enter");
    assert_eq!(
        editor.saver.lock().unwrap().saved,
        ["400x300 (edited).png png 90 150x150 free"]
    );
}

/// FR-18/AC-3 with edits.
#[gpui::test]
fn an_edited_image_replaces_the_original_after_asking(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.click("tool-rotate");
    editor.click("turn-left");
    editor.click("edit-save");
    editor.click("save-replace");
    assert_announced(editor.cx, "Dialog", "Replace 400x300.png?");
    let text = "The original will be overwritten with your edits. You can’t undo this.";
    assert!(editor.says(text));
    editor.click("dialog-accept");
    assert_eq!(
        editor.saver.lock().unwrap().saved,
        ["400x300.png png 90 300x400 replace"]
    );
    assert!(!editor.is_editing());
}

/// FR-09/AC-3.
#[gpui::test]
fn an_animated_image_says_that_it_cannot_be_edited(cx: &mut TestAppContext) {
    let names = ["400x299.png", "400x300.gif", "400x301.png"];
    let mut editor = open(names, [400, 300], cx);
    assert!(!can_press(editor.cx, "Edit"));
    let text = "Animated images can’t be edited";
    assert!(accessibility_tree(editor.cx).to_string().contains(text));
    let centre = editor.area("edit").center();
    editor
        .cx
        .simulate_mouse_move(centre, None, Modifiers::default());
    editor.cx.executor().advance_clock(Duration::from_secs(1));
    assert!(editor.sees("tooltip"));
    editor.press("e");
    assert!(!editor.is_editing());
    assert!(editor.says(text));
    editor.press("right");
    assert!(can_press(editor.cx, "Edit"));
}

/// FR-45: the keys of the viewer do nothing to the file.
#[gpui::test]
fn the_keys_of_the_viewer_do_not_reach_the_file(cx: &mut TestAppContext) {
    let mut editor = edit(cx);
    editor.press("left right delete ctrl-c i f11 space e");
    assert!(editor.is_editing() && !editor.sees("dialog"));
    assert_eq!(editor.title(), "400x300.png - Leview");
    assert!(!editor.sees("info-panel"));
    assert_eq!(editor.images.lock().unwrap().wholes, 0);
    assert!(!editor.cx.update(|window, _| window.is_fullscreen()));
    // The menu has only what does nothing to the file.
    editor.click("more");
    for id in ["more-save-as", "more-copy", "more-delete"] {
        assert!(!editor.sees(id), "{id}");
    }
    assert!(editor.sees("more-open") && editor.sees("more-settings"));
}

#[gpui::test]
fn the_tools_are_there_before_the_pixels(cx: &mut TestAppContext) {
    let mut editor = open(PHOTOS, [400, 300], cx);
    editor.images.lock().unwrap().hold_pictures = true;
    editor.press("e");
    assert!(editor.is_editing() && !editor.sees("edit-preparing"));
    editor.cx.executor().advance_clock(LOADING_DELAY);
    assert!(editor.sees("edit-preparing"));
    editor.drag("crop-right", [-100.0, 0.0]);
    assert_eq!(editor.size(), "300 × 300 px");
    assert!(!can_press(editor.cx, "Save"));
    // The edits are asked about, and they can be saved as soon as the pixels are there.
    editor.click("edit-leave");
    assert_announced(editor.cx, "Dialog", "Save your changes?");
    assert!(!can_press(editor.cx, "Save…") && can_press(editor.cx, "Discard"));
    editor.press("enter");
    editor.click("dialog-accept");
    assert_announced(editor.cx, "Dialog", "Save your changes?");
    give_pictures(&editor.images);
    assert!(!editor.sees("edit-preparing"));
    assert!(can_press(editor.cx, "Save…"));
    editor.press("enter");
    assert_announced(editor.cx, "Dialog", "Save image");
}

#[gpui::test]
fn an_image_whose_pixels_do_not_come_says_so(cx: &mut TestAppContext) {
    let mut editor = open(PHOTOS, [400, 300], cx);
    editor.images.lock().unwrap().picture_failure = Some(ErrorKind::Damaged);
    editor.press("e");
    assert!(!editor.is_editing());
    let text =
        "400x300.png couldn’t be edited. It’s damaged, or it has changed since it was opened.";
    assert!(editor.says(text));
    // Another file with its name.
    editor.images.lock().unwrap().picture_failure = None;
    editor.images.lock().unwrap().picture_size = Some([40, 30]);
    editor.press("e");
    assert!(!editor.is_editing() && editor.says(text));
}

/// The same bar as that of a video.
#[gpui::test]
fn the_title_bar_is_whole_in_every_narrow_window(cx: &mut TestAppContext) {
    for language in [Language::English, Language::Spanish] {
        let mut editor = open_in(language, PHOTOS, [400, 300], cx);
        editor.press("e");
        for width in (420..=700).step_by(20).map(|width| width as f32) {
            editor.resize([width, MIN_SIZE.height]);
            let ids = ["undo", "redo", "edit-leave", "edit-save", "window-close"];
            for id in ids {
                let area = editor.area(id);
                let is_inside = area.left() >= px(0.0) && area.right() <= px(width);
                assert!(is_inside, "{id}: {area:?} in {width}");
            }
        }
    }
}

#[gpui::test]
fn in_a_narrow_window_the_options_are_under_the_picture(cx: &mut TestAppContext) {
    for language in [Language::English, Language::Spanish] {
        let mut editor = open_in(language, PHOTOS, [400, 300], cx);
        editor.press("e");
        let least = [MIN_SIZE.width, MIN_SIZE.height];
        for [width, height] in [[520.0, 640.0], least] {
            editor.resize([width, height]);
            for tool in ["tool-crop", "tool-rotate", "tool-adjust"] {
                editor.click(tool);
                let (stage, panel) = (editor.area("edit-stage"), editor.area("edit-panel"));
                assert_eq!(stage.bottom(), panel.top());
                assert_eq!(panel.size.width, px(width));
                assert!(
                    stage.size.height > px(100.0),
                    "{tool} {}",
                    stage.size.height
                );
                assert!(panel.bottom() <= editor.area("bar").top());
                // The buttons of the window are not pushed out of it.
                assert!(editor.area("edit-save").right() < px(width));
            }
            editor.click("tool-crop");
            for id in ["crop-16-9", "crop-apply"] {
                let right = editor.area(id).right();
                assert!(right <= px(width - 15.0), "{id} {right} {width}");
            }
            editor.click("tool-rotate");
            for id in ["turn-right", "flip-down", "reset-tilt"] {
                assert!(editor.area(id).right() <= px(width - 15.0), "{id}");
            }
        }
        // The tools have only their icons, and the names stay for a screen reader.
        assert_eq!(editor.area("tool-crop").size.width, px(36.0));
    }
}
