//! A window that goes through a folder, and what can be done with each image.

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use futures_channel::oneshot;
use gpui::{
    Modifiers, MouseButton, Point, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
    point, px, size,
};
use leview_core::ipc::{MediaCommand, MediaEvent, MediaInfo, VideoInfo};
use leview_core::viewport::Drawing;

use super::*;
use crate::i18n::Language;
use crate::media_worker::News;
use crate::opening::testing::{FakeFolder, FakeWorker, Fakes, use_fake_files};
use crate::ui::testing::{assert_announced, assert_tooltip, can_press, focused, press};
use crate::viewer::image::testing::{Shared, answer_openings, pixels};
use crate::windows::MIN_SIZE;
use crate::workers::Frame;

struct Folder<'a> {
    images: Shared,
    folder: Arc<Mutex<FakeFolder>>,
    players: Rc<std::cell::RefCell<Vec<FakeWorker>>>,
    cx: &'a mut VisualTestContext,
}

/// Opens the first file of a folder with these ones, in this order.
fn open<'a>(names: &[&'static str], cx: &'a mut TestAppContext) -> Folder<'a> {
    open_in(Language::English, names, cx)
}

fn open_in<'a>(
    language: Language,
    names: &[&'static str],
    cx: &'a mut TestAppContext,
) -> Folder<'a> {
    open_with(language, names, false, cx)
}

/// `hold` says whether the disk waits for the test.
fn open_with<'a>(
    language: Language,
    names: &[&'static str],
    hold: bool,
    cx: &'a mut TestAppContext,
) -> Folder<'a> {
    let Fakes {
        images,
        folder,
        players,
        ..
    } = cx.update(|cx| {
        app::init(language, cx);
        use_fake_files(cx)
    });
    folder.lock().unwrap().names = names.to_vec();
    folder.lock().unwrap().hold = hold;
    let path = PathBuf::from(r"C:\Fotos").join(names[0]);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut media = MediaWindow::new(window, cx);
        media.show(path.into(), window, cx);
        media
    });
    cx.simulate_accessibility_activation();
    cx.simulate_resize(size(px(1000.0), px(696.0)));
    cx.run_until_parked();
    Folder {
        images,
        folder,
        players,
        cx,
    }
}

impl Folder<'_> {
    fn title(&mut self) -> String {
        self.cx.run_until_parked();
        let title = self.cx.window_title().unwrap_or_default();
        title.trim_end_matches(" - Leview").to_owned()
    }

    fn sees(&mut self, id: &'static str) -> bool {
        self.cx.run_until_parked();
        self.cx.debug_bounds(id).is_some()
    }

    fn click(&mut self, id: &'static str) {
        self.cx.run_until_parked();
        let centre = self.cx.debug_bounds(id).unwrap().center();
        self.cx.simulate_click(centre, Modifiers::default());
        self.cx.run_until_parked();
    }

    fn wait(&mut self, milliseconds: u64) {
        self.cx.run_until_parked();
        self.cx
            .executor()
            .advance_clock(Duration::from_millis(milliseconds));
        self.cx.run_until_parked();
    }

    /// Whether Previous and Next can be used.
    fn can_go(&mut self) -> [bool; 2] {
        ["Previous", "Next"].map(|name| can_press(self.cx, name))
    }

    fn is_full(&mut self) -> bool {
        self.cx.update(|window, _| window.is_fullscreen())
    }

    fn percentage(&mut self, expected: &str) {
        assert_announced(self.cx, "Label", expected);
    }

    /// What was asked to be drawn since the last time.
    fn drawn(&mut self) -> Vec<Drawing> {
        self.cx.run_until_parked();
        std::mem::take(&mut self.images.lock().unwrap().rendered)
    }

    /// The scale of the screen of the tests.
    fn scale(&mut self) -> f32 {
        self.cx.update(|window, _| window.scale_factor())
    }

    fn turn_wheel(&mut self, at: Point<gpui::Pixels>, delta: ScrollDelta) {
        self.cx.simulate_event(ScrollEvent {
            position: at,
            delta,
            ..Default::default()
        });
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn the_same_window_goes_through_images_and_videos(cx: &mut TestAppContext) {
    let mut window = open(&["640x480.png", "trip.mp4", "30x20.png"], cx);
    let windows = window.cx.windows().len();
    assert_eq!(window.can_go(), [false, true]);
    window.click("previous");
    assert_eq!(window.title(), "640x480.png");

    window.click("next");
    assert_eq!(window.title(), "trip.mp4");
    assert_announced(window.cx, "Video", "trip.mp4");
    assert_eq!(window.can_go(), [true, true]);
    let player = window.players.borrow_mut().pop().unwrap();
    assert!(matches!(
        player.told.lock().unwrap()[1],
        MediaCommand::Load { .. }
    ));

    window.click("next");
    assert_eq!(window.title(), "30x20.png");
    assert_announced(window.cx, "Image", "30x20.png");
    assert_eq!(window.can_go(), [true, false]);
    // The video has stopped: only the test still knows its worker.
    assert_eq!(Arc::strong_count(&player.told), 1);
    assert_eq!(window.cx.windows().len(), windows);
}

#[gpui::test]
fn the_keys_go_through_the_folder(cx: &mut TestAppContext) {
    let mut window = open(&["1x1.png", "2x2.png", "trip.mp4", "3x3.png"], cx);
    for (keys, title) in [
        ("right", "2x2.png"),
        ("left", "1x1.png"),
        ("left", "1x1.png"),
        ("pagedown", "2x2.png"),
        ("pagedown", "trip.mp4"),
        // In a video they go through its time.
        ("right", "trip.mp4"),
        ("pagedown", "3x3.png"),
        ("pagedown", "3x3.png"),
        ("pageup", "trip.mp4"),
        ("pageup", "2x2.png"),
    ] {
        press(window.cx, keys);
        assert_eq!(window.title(), title, "{keys}");
    }
    // While a control has the focus, the arrows are its own.
    for control in [
        "Edit",
        "Save as",
        "Copy",
        "Delete",
        "Information",
        "More",
        "Previous",
    ] {
        press(window.cx, "tab");
        assert_eq!(focused(window.cx), control);
    }
    press(window.cx, "right");
    assert_eq!(window.title(), "2x2.png");
    press(window.cx, "space");
    assert_eq!(window.title(), "1x1.png");
    // It cannot be used any more, so the keys are those of the window again.
    press(window.cx, "right");
    assert_eq!(window.title(), "2x2.png");
    // The pointer does not take them away.
    window.click("next");
    window.click("previous");
    press(window.cx, "left");
    assert_eq!(window.title(), "1x1.png");
}

#[gpui::test]
fn files_that_are_gone_are_passed_over(cx: &mut TestAppContext) {
    let mut window = open(&["1x1.png", "2x2.png", "3x3.png", "4x4.png"], cx);
    window.folder.lock().unwrap().gone = vec!["2x2.png"];
    press(window.cx, "right");
    assert_eq!(window.title(), "3x3.png");
    press(window.cx, "left");
    assert_eq!(window.title(), "1x1.png");
    window.folder.lock().unwrap().gone = vec!["3x3.png", "4x4.png"];
    press(window.cx, "right");
    assert_eq!(window.title(), "1x1.png", "nothing is left on that side");
    assert_eq!(window.can_go(), [false, false]);
    assert_announced(window.cx, "Image", "1x1.png");
}

#[gpui::test]
fn a_file_that_cannot_be_opened_does_not_stop_the_way(cx: &mut TestAppContext) {
    let mut window = open(&["1x1.png", "damaged.png", "2x2.png"], cx);
    press(window.cx, "f11 right");
    assert_eq!(window.title(), "damaged.png");
    assert_announced(window.cx, "Alert", "This file is damaged");
    assert!(!window.is_full(), "its controls are in the bars");
    assert!(!window.sees("zoom-in") && !window.sees("full-screen"));
    press(window.cx, "f11 +");
    assert!(!window.is_full());
    assert_eq!(window.can_go(), [true, true]);
    window.click("next");
    assert_eq!(window.title(), "2x2.png");
    window.click("previous");
    window.click("previous");
    assert_announced(window.cx, "Image", "1x1.png");
}

#[gpui::test]
fn a_video_that_fails_leaves_the_controls_of_the_folder(cx: &mut TestAppContext) {
    let mut window = open(&["trip.mp4", "1x1.png"], cx);
    let mut player = window.players.borrow_mut().pop().unwrap();
    let failure = Error::new(ErrorKind::Damaged, "a test");
    player.news.try_send(News::Failed(failure)).unwrap();
    assert_announced(window.cx, "Alert", "This file is damaged");
    assert_eq!(window.can_go(), [false, true]);
    press(window.cx, "right");
    assert_announced(window.cx, "Image", "1x1.png");
}

#[gpui::test]
fn a_video_that_fails_while_the_next_file_opens_does_not_blame_it(cx: &mut TestAppContext) {
    let mut window = open(&["trip.mp4", "1x1.png"], cx);
    let mut player = window.players.borrow_mut().pop().unwrap();
    window.images.lock().unwrap().hold_opening = true;
    press(window.cx, "pagedown");
    let failure = Error::new(ErrorKind::Damaged, "a test");
    player.news.try_send(News::Failed(failure)).unwrap();
    window.cx.run_until_parked();
    assert!(!window.sees("file-error"));
    answer_openings(&window.images);
    assert_announced(window.cx, "Image", "1x1.png");
}

#[gpui::test]
fn the_folder_is_read_again_when_the_user_comes_back(cx: &mut TestAppContext) {
    let mut window = open(&["2x2.png"], cx);
    assert_eq!(window.can_go(), [false, false]);
    window.folder.lock().unwrap().names = vec!["1x1.png", "2x2.png", "3x3.png"];
    window.cx.deactivate_window();
    window.cx.run_until_parked();
    let reads = window.folder.lock().unwrap().reads;
    window.cx.update(|window, _| window.activate_window());
    assert_eq!(window.can_go(), [true, true]);
    assert_eq!(window.folder.lock().unwrap().reads, reads + 1);
    assert_announced(window.cx, "Image", "2x2.png");
}

#[gpui::test]
fn the_file_before_stays_until_the_next_one_is_ready(cx: &mut TestAppContext) {
    let mut window = open(&["1x1.png", "2x2.png", "3x3.png", "4x4.png"], cx);
    window.images.lock().unwrap().hold_opening = true;
    press(window.cx, "right");
    window.wait(150);
    assert_announced(window.cx, "Image", "1x1.png");
    // What is asked for meanwhile comes after it.
    press(window.cx, "right right left");
    assert_eq!(window.images.lock().unwrap().opening.len(), 1);
    answer_openings(&window.images);
    assert_eq!(window.title(), "2x2.png");
    window.cx.run_until_parked();
    assert_eq!(window.images.lock().unwrap().opening.len(), 1);
    answer_openings(&window.images);
    assert_eq!(window.title(), "3x3.png");

    // One that takes long says so, and the user does not have to wait for it.
    press(window.cx, "right");
    window.wait(250);
    assert_announced(window.cx, "Status", "Opening…");
    assert_eq!(window.title(), "4x4.png");
    assert!(!window.sees("zoom-in"));
    press(window.cx, "left");
    assert_announced(window.cx, "Status", "Opening…");
    assert!(window.images.lock().unwrap().opening[0].0.is_canceled());
    answer_openings(&window.images);
    assert_announced(window.cx, "Image", "3x3.png");
    assert!(!window.sees("loading"));
}

#[gpui::test]
fn a_file_that_is_left_before_it_opens_is_opened_if_there_is_nothing_else(cx: &mut TestAppContext) {
    let mut window = open(&["1x1.png", "2x2.png", "3x3.png"], cx);
    window.images.lock().unwrap().hold_opening = true;
    press(window.cx, "right");
    window.wait(250);
    window.folder.lock().unwrap().gone = vec!["3x3.png"];
    press(window.cx, "right");
    window.cx.run_until_parked();
    drop(window.images.lock().unwrap().opening.remove(0));
    answer_openings(&window.images);
    assert_announced(window.cx, "Image", "2x2.png");
}

#[gpui::test]
fn no_step_is_lost_while_the_disk_is_slow(cx: &mut TestAppContext) {
    let names = ["1x1.png", "2x2.png", "3x3.png", "4x4.png", "5x5.png"];
    let mut window = open(&names, cx);
    window.folder.lock().unwrap().hold = true;
    press(window.cx, "right");
    window.wait(250);
    assert_announced(window.cx, "Status", "Opening…");
    // It is still not known whether the second one is there.
    press(window.cx, "right right");
    window.cx.run_until_parked();
    assert_eq!(window.folder.lock().unwrap().waiting.len(), 1);
    window.folder.lock().unwrap().let_go();
    window.cx.run_until_parked();
    assert_announced(window.cx, "Status", "Opening…");
    window.folder.lock().unwrap().let_go();
    assert_eq!(window.title(), "4x4.png");
    assert_announced(window.cx, "Image", "4x4.png");

    // Before it takes long, each one is seen on the way.
    press(window.cx, "left left");
    window.wait(100);
    window.folder.lock().unwrap().let_go();
    assert_eq!(window.title(), "3x3.png");
    window.folder.lock().unwrap().let_go();
    assert_eq!(window.title(), "2x2.png");
}

#[gpui::test]
fn the_first_image_does_not_wait_for_its_folder(cx: &mut TestAppContext) {
    let mut window = open_with(Language::English, &["1x1.png", "2x2.png"], true, cx);
    window.wait(3_000);
    assert_announced(window.cx, "Image", "1x1.png");
    assert_eq!(window.can_go(), [false, false]);
    press(window.cx, "right");
    assert_eq!(window.title(), "1x1.png");
    window.folder.lock().unwrap().hold = false;
    window.folder.lock().unwrap().let_go();
    assert_eq!(window.can_go(), [false, true]);
    press(window.cx, "right");
    assert_eq!(window.title(), "2x2.png");
    assert_announced(window.cx, "Image", "2x2.png");
}

#[gpui::test]
fn an_image_is_freed_when_a_video_takes_its_place(cx: &mut TestAppContext) {
    let mut window = open(&["1x1.png", "2x2.png", "trip.mp4"], cx);
    press(window.cx, "right");
    assert_eq!(window.title(), "2x2.png");
    assert_eq!(window.images.lock().unwrap().closed, 0);
    press(window.cx, "right");
    assert_eq!(window.title(), "trip.mp4");
    assert_eq!(window.images.lock().unwrap().closed, 1);
}

#[gpui::test]
fn the_images_on_both_sides_are_prepared(cx: &mut TestAppContext) {
    let mut window = open(
        &["1x1.png", "2x2.png", "3x3.png", "trip.mp4", "4x4.png"],
        cx,
    );
    let last = |window: &mut Folder| {
        window.cx.run_until_parked();
        std::mem::take(&mut window.images.lock().unwrap().prefetched).pop()
    };
    assert_eq!(last(&mut window), None, "the first one has no competition");
    window.wait(600);
    assert_eq!(last(&mut window).unwrap(), ["2x2.png"]);
    press(window.cx, "right");
    assert_eq!(last(&mut window).unwrap(), ["3x3.png", "1x1.png"]);
    press(window.cx, "right");
    assert_eq!(last(&mut window).unwrap(), ["2x2.png"]);
    press(window.cx, "left");
    assert_eq!(last(&mut window).unwrap(), ["1x1.png", "3x3.png"]);
    // Also those around a video.
    press(window.cx, "right right");
    assert_eq!(last(&mut window).unwrap(), ["4x4.png", "3x3.png"]);
}

#[gpui::test]
fn the_volume_goes_from_one_video_to_the_next(cx: &mut TestAppContext) {
    let mut window = open(&["a.mp4", "1x1.png", "b.mp4"], cx);
    press(window.cx, "down m pagedown");
    assert_eq!(window.title(), "1x1.png");
    press(window.cx, "right");
    assert_eq!(window.title(), "b.mp4");
    let told = window.players.borrow().last().unwrap().told.clone();
    assert_eq!(
        told.lock().unwrap()[..2],
        [
            MediaCommand::Volume { value: 95 },
            MediaCommand::Mute { value: true }
        ]
    );
    assert_announced(window.cx, "Button", "Unmute");
}

#[gpui::test]
fn full_screen_shows_only_the_image_and_goes_on_through_the_folder(cx: &mut TestAppContext) {
    let mut window = open(&["400x300.png", "trip.mp4", "20x30.png"], cx);
    window.click("full-screen");
    assert!(window.is_full());
    assert!(window.sees("image") && !window.sees("bar") && !window.sees("window-close"));
    press(window.cx, "right");
    assert_eq!(window.title(), "trip.mp4");
    let mut player = window.players.borrow_mut().pop().unwrap();
    for event in [
        MediaEvent::Loaded(MediaInfo::default()),
        MediaEvent::FirstFrame,
    ] {
        player.news.try_send(News::Event(event)).unwrap();
    }
    press(window.cx, "pagedown");
    assert!(window.is_full());
    assert_announced(window.cx, "Image", "20x30.png");
    press(window.cx, "escape");
    assert!(!window.is_full());
    assert!(window.sees("bar") && window.sees("window-close"));
    press(window.cx, "escape");
    assert!(!window.is_full(), "Escape only leaves it");
    press(window.cx, "f11");
    assert!(window.is_full());
    press(window.cx, "f11");
    assert!(!window.is_full());
}

/// The stage of these tests has 1000 x 600 design pixels, and this image is five times larger.
const LARGE: &str = "10000x6000.png";

#[gpui::test]
fn the_zoom_has_a_button_a_key_and_a_slider(cx: &mut TestAppContext) {
    let mut window = open(&[LARGE], cx);
    let scale = window.scale();
    let fitted = format!("{:.0}%", 10.0 * scale);
    window.percentage(&fitted);
    window.click("actual-size");
    window.percentage("100%");
    window.click("zoom-in");
    window.percentage("125%");
    press(window.cx, "- -");
    window.percentage("80%");
    press(window.cx, "+");
    press(window.cx, "=");
    window.percentage("125%");
    window.click("fit");
    window.percentage(&fitted);

    // The ends of the slider are the least and the most.
    for (key, percentage) in [("end", "3200%"), ("home", "10%")] {
        while focused(window.cx) != "Zoom" {
            press(window.cx, "tab");
        }
        press(window.cx, key);
        window.percentage(percentage);
    }
    let rail = window.cx.debug_bounds("zoom").unwrap();
    let middle = point(rail.center().x, rail.center().y);
    window.cx.simulate_click(middle, Modifiers::default());
    // Halfway in proportion.
    window.percentage("179%");
}

#[gpui::test]
fn a_small_image_is_enlarged_only_if_it_is_asked_for(cx: &mut TestAppContext) {
    let mut window = open(&["10x6.png"], cx);
    window.percentage("100%");
    assert_eq!(window.drawn(), []);
    window.click("fit");
    window.percentage("3200%");
    assert_eq!(window.drawn(), [Drawing::whole([10, 6], [320, 192])]);
}

#[gpui::test]
fn the_wheel_zooms_over_the_pointer(cx: &mut TestAppContext) {
    let mut window = open(&[LARGE], cx);
    window.drawn();
    // The top left corner of the stage, where the corner of the image is.
    let corner = point(px(0.0), px(44.0));
    let notches = |notches: f32| ScrollDelta::Lines(point(0.0, notches * 3.0));
    window.turn_wheel(corner, notches(10.0));
    let zoom = 1.25_f64.powi(10) * 0.1 * f64::from(window.scale());
    window.percentage(&format!("{:.0}%", zoom * 100.0));
    // What is drawn begins there, and is not all of it.
    let [left, top, width, height] = window.drawn().pop().unwrap().region;
    assert_eq!([left, top], [0, 0]);
    assert!(width < 10_000 && height < 6_000);

    // Several movements between two frames ask for one drawing, and the rest wait for it.
    window.images.lock().unwrap().hold = true;
    for _ in 0..5 {
        window.turn_wheel(corner, notches(-0.5));
    }
    assert_eq!(window.drawn().len(), 1);
    // Two fingers that move only to one side are not a zoom.
    let before = window.cx.debug_bounds("zoom-level").unwrap();
    let aside = ScrollDelta::Pixels(point(px(80.0), px(0.0)));
    window.turn_wheel(corner, aside);
    assert_eq!(window.cx.debug_bounds("zoom-level").unwrap(), before);
}

#[gpui::test]
fn a_large_image_goes_with_the_pointer_and_with_the_keys(cx: &mut TestAppContext) {
    let mut window = open(&[LARGE], cx);
    window.click("actual-size");
    let scale = window.scale();
    let start = window.drawn().pop().unwrap().region;
    // More than the margin around what is seen, so that it is drawn again.
    let none = Modifiers::default();
    let at = |x: f32, y: f32| point(px(x), px(y));
    let left = MouseButton::Left;
    window.cx.simulate_mouse_down(at(700.0, 400.0), left, none);
    window.cx.simulate_mouse_move(at(500.0, 300.0), left, none);
    // Also out of the window.
    window.cx.simulate_mouse_move(at(-100.0, 300.0), left, none);
    window.cx.simulate_mouse_up(at(-100.0, 300.0), left, none);
    let moved = window.drawn().pop().unwrap().region;
    let by = |side: usize| i64::from(moved[side]) - i64::from(start[side]);
    let real = |side: f32| (side * scale) as i64;
    assert_eq!([by(0), by(1)], [real(800.0), real(100.0)]);
    window.cx.simulate_mouse_move(at(300.0, 300.0), None, none);
    assert_eq!(window.drawn(), [], "the button is up");

    // Each time, an eighth of what is seen.
    press(window.cx, "ctrl-left ctrl-left");
    press(window.cx, "ctrl-up ctrl-up");
    let keys = window.drawn().pop().unwrap().region;
    assert!(keys[0] < moved[0] && keys[1] < moved[1]);
    press(window.cx, "ctrl-right ctrl-right ctrl-down ctrl-down");
    assert_eq!(window.drawn().pop().unwrap().region, moved);
}

#[gpui::test]
fn an_animation_plays_at_its_speed_and_stops_when_it_is_asked(cx: &mut TestAppContext) {
    let mut window = open(&["160x100.gif", "1x1.png"], cx);
    let frames = window.images.lock().unwrap().animations.pop().unwrap();
    assert_announced(window.cx, "Button", "Pause");
    // Each one says to the test that it has been shown, or left behind.
    let send = |delay: u64| {
        let (gone, shown) = oneshot::channel::<()>();
        let mut frame = Frame::free(pixels([160, 100]), Duration::from_millis(delay));
        frame.tell_when_gone(gone);
        frames.unbounded_send(frame).unwrap();
        shown
    };
    let is_shown = |shown: &mut oneshot::Receiver<()>| shown.try_recv().is_err();
    let mut first = send(100);
    let mut second = send(100);
    let mut third = send(100);
    window.cx.run_until_parked();
    assert!(is_shown(&mut first) && !is_shown(&mut second));
    window.wait(100);
    assert!(is_shown(&mut second) && !is_shown(&mut third));

    press(window.cx, "space");
    assert_announced(window.cx, "Button", "Play");
    window.wait(5_000);
    assert!(!is_shown(&mut third), "the second one stays");
    window.click("play");
    assert_announced(window.cx, "Button", "Pause");
    assert!(is_shown(&mut third));
    // The zoom does not draw it again.
    press(window.cx, "+");
    assert_eq!(window.drawn(), []);

    // It has ended, and can be played again.
    drop(frames);
    window.wait(100);
    assert_announced(window.cx, "Button", "Play");
    press(window.cx, "space");
    assert_announced(window.cx, "Button", "Pause");
    assert_eq!(window.images.lock().unwrap().animations.len(), 1);
    press(window.cx, "right");
    assert!(window.images.lock().unwrap().animations[0].is_closed());
    assert!(!window.sees("play"));
}

/// FR-45/AC-3.
#[gpui::test]
fn the_tooltips_of_an_image_say_its_keys(cx: &mut TestAppContext) {
    let english = [
        ("previous", "Previous", "Left"),
        ("next", "Next", "Right"),
        ("play", "Pause", "Space"),
        ("zoom-out", "Zoom out", "-"),
        ("zoom-in", "Zoom in", "+"),
        ("full-screen", "Full screen", "F11"),
        ("info", "Information", "I"),
        ("save-as", "Save as", "Ctrl+S"),
        ("copy", "Copy", "Ctrl+C"),
        ("delete", "Delete", "Delete"),
    ];
    let spanish = [
        ("previous", "Anterior", "Izquierda"),
        ("next", "Siguiente", "Derecha"),
        ("play", "Pausa", "Espacio"),
        ("zoom-out", "Alejar", "-"),
        ("zoom-in", "Acercar", "+"),
        ("full-screen", "Pantalla completa", "F11"),
        ("info", "Información", "I"),
        ("save-as", "Guardar como", "Ctrl+S"),
        ("copy", "Copiar", "Ctrl+C"),
        ("delete", "Eliminar", "Supr"),
    ];
    for (language, controls) in [(Language::English, english), (Language::Spanish, spanish)] {
        let mut window = open_in(language, &["1x1.png", "160x100.gif", "2x2.png"], cx);
        window.cx.simulate_resize(size(px(1100.0), px(760.0)));
        press(window.cx, "right");
        // One that moves, and that has files on both sides.
        assert_eq!(window.title(), "160x100.gif");
        for (id, name, keys) in controls {
            assert_tooltip(window.cx, id, name, keys);
        }
    }
}

/// FR-45/AC-3.
#[gpui::test]
fn the_tooltips_of_a_video_say_its_keys(cx: &mut TestAppContext) {
    let english = [
        ("previous", "Previous", "Page Up"),
        ("next", "Next", "Page Down"),
        ("play", "Pause", "Space"),
        ("mute", "Mute", "M"),
        ("volume", "Volume", "Up / Down"),
        ("full-screen", "Full screen", "F11 / F"),
        ("info", "Information", "I"),
        ("edit", "Edit", "E"),
        ("save-frame", "Save frame as image", "Ctrl+Shift+S"),
        ("copy", "Copy", "Ctrl+C"),
        ("delete", "Delete", "Delete"),
    ];
    let spanish = [
        ("previous", "Anterior", "Re Pág"),
        ("next", "Siguiente", "Av Pág"),
        ("play", "Pausa", "Espacio"),
        ("mute", "Silenciar", "M"),
        ("volume", "Volumen", "Arriba / Abajo"),
        ("full-screen", "Pantalla completa", "F11 / F"),
        ("info", "Información", "I"),
        ("edit", "Editar", "E"),
        (
            "save-frame",
            "Guardar fotograma como imagen",
            "Ctrl+Mayús+S",
        ),
        ("copy", "Copiar", "Ctrl+C"),
        ("delete", "Eliminar", "Supr"),
    ];
    for (language, controls) in [(Language::English, english), (Language::Spanish, spanish)] {
        let mut window = open_in(language, &["1x1.png", "trip.mp4", "2x2.png"], cx);
        window.cx.simulate_resize(size(px(1100.0), px(760.0)));
        press(window.cx, "right");
        assert_eq!(window.title(), "trip.mp4");
        for event in [
            MediaEvent::Loaded(MediaInfo {
                duration_ms: Some(600_000),
                video: Some(VideoInfo {
                    width: 40,
                    height: 30,
                    rotation: 0,
                    fps: None,
                }),
                ..MediaInfo::default()
            }),
            MediaEvent::FirstFrame,
        ] {
            let mut players = window.players.borrow_mut();
            let news = &mut players.last_mut().unwrap().news;
            news.try_send(News::Event(event)).unwrap();
        }
        for (id, name, keys) in controls {
            assert_tooltip(window.cx, id, name, keys);
        }
    }
}

#[gpui::test]
fn an_animation_that_cannot_be_played_is_a_still_image(cx: &mut TestAppContext) {
    let mut window = open(&["160x100.gif"], cx);
    window.images.lock().unwrap().animations.clear();
    assert!(!window.sees("play"));
    window.drawn();
    press(window.cx, "+");
    assert_eq!(window.drawn(), [Drawing::whole([160, 100], [200, 125])]);
}

#[gpui::test]
fn the_bar_fits_in_the_smallest_window(cx: &mut TestAppContext) {
    for language in [Language::English, Language::Spanish] {
        let window = open_in(language, &["160x100.gif", "1x1.png"], cx);
        window
            .cx
            .simulate_resize(size(px(MIN_SIZE.width), px(MIN_SIZE.height)));
        window.cx.run_until_parked();
        window.cx.update(|_, _| {});
        assert!(window.cx.debug_bounds("zoom").is_none());
        let ids = [
            "previous",
            "play",
            "next",
            "fit",
            "actual-size",
            "zoom-out",
            "zoom-in",
            "zoom-level",
            "full-screen",
        ];
        let mut end = px(0.0);
        for id in ids {
            let bounds = window.cx.debug_bounds(id).unwrap();
            assert!(bounds.left() >= end, "{id} is over the one before it");
            end = bounds.right();
        }
        assert!(end <= px(MIN_SIZE.width), "it ends at {end:?}");
    }
}
