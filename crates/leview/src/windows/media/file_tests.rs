//! What is done with the file of a window, without touching any.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};
use leview_core::ipc::{MediaCommand, MediaEvent, MediaInfo, PlayState, VideoInfo};

use super::*;
use crate::file_actions::Reason;
use crate::file_actions::testing::FakeFiles;
use crate::i18n::Language;
use crate::opening::testing::{FakeFolder, FakeWorker, Fakes, use_fake_files};
use crate::ui::testing::{
    announced, assert_announced, assert_read_with_the_keyboard, can_press, focused, press,
};
use crate::viewer::image::testing::Shared;
use crate::windows::MIN_SIZE;

struct Files<'a> {
    actions: Arc<Mutex<FakeFiles>>,
    images: Shared,
    folder: Arc<Mutex<FakeFolder>>,
    players: Rc<RefCell<Vec<FakeWorker>>>,
    hold_videos: Rc<Cell<bool>>,
    cx: &'a mut VisualTestContext,
}

/// Opens the first of these files, which are those of its folder.
fn open<'a>(names: &[&'static str], cx: &'a mut TestAppContext) -> Files<'a> {
    open_in(Language::English, names, cx)
}

fn open_in<'a>(
    language: Language,
    names: &[&'static str],
    cx: &'a mut TestAppContext,
) -> Files<'a> {
    let Fakes {
        images,
        folder,
        players,
        actions,
        hold_videos,
        ..
    } = cx.update(|cx| {
        app::init(language, cx);
        use_fake_files(cx)
    });
    folder.lock().unwrap().names = names.to_vec();
    let path = PathBuf::from(r"C:\Fotos").join(names[0]);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut media = MediaWindow::new(window, cx);
        media.show(path.into(), window, cx);
        media
    });
    cx.simulate_accessibility_activation();
    cx.simulate_resize(size(px(1000.0), px(696.0)));
    cx.run_until_parked();
    Files {
        actions,
        images,
        folder,
        players,
        hold_videos,
        cx,
    }
}

const IN_USE: Reason = Reason::File(ErrorKind::InUse);
const DELETED: &str = "is in the Recycle Bin";

impl Files<'_> {
    fn title(&mut self) -> String {
        self.cx.run_until_parked();
        self.cx.window_title().unwrap_or_default()
    }

    fn sees(&mut self, id: &'static str) -> bool {
        self.cx.run_until_parked();
        self.cx.debug_bounds(id).is_some()
    }

    fn press(&mut self, keys: &'static str) {
        press(self.cx, keys);
        self.cx.run_until_parked();
    }

    fn click(&mut self, id: &'static str) {
        self.cx.run_until_parked();
        let centre = self.cx.debug_bounds(id).unwrap().center();
        self.cx.simulate_click(centre, Modifiers::default());
        self.cx.run_until_parked();
    }

    /// What was done with the files since the last time.
    fn done(&mut self) -> Vec<String> {
        self.cx.run_until_parked();
        self.actions.lock().unwrap().take()
    }

    fn fails(&self, what: &'static str, reason: Reason) {
        self.actions.lock().unwrap().failures = vec![(what, reason)];
    }

    /// The notices on screen.
    fn notices(&mut self) -> Vec<String> {
        let mut said = announced(self.cx);
        said.retain(|(role, _)| role == "Status");
        said.into_iter().map(|(_, said)| said).collect()
    }

    fn event(&mut self, event: MediaEvent) {
        let mut players = self.players.borrow_mut();
        let news = News::Event(event);
        players.last_mut().unwrap().news.try_send(news).unwrap();
        drop(players);
        self.cx.run_until_parked();
    }

    /// What was asked for plays, and is at that point.
    fn plays(&mut self, video: bool, ms: u64, paused: bool) {
        let video = video.then_some(VideoInfo {
            width: 1920,
            height: 1080,
            rotation: 0,
            fps: Some(60.0),
        });
        self.event(MediaEvent::Loaded(MediaInfo {
            duration_ms: Some(60_000),
            video,
            tracks: Vec::new(),
        }));
        self.event(MediaEvent::FirstFrame);
        self.event(MediaEvent::State(PlayState {
            paused,
            ..PlayState::default()
        }));
        self.event(MediaEvent::Time { ms });
        self.told();
    }

    fn told(&mut self) -> Vec<MediaCommand> {
        self.cx.run_until_parked();
        let players = self.players.borrow();
        std::mem::take(&mut *players.last().unwrap().told.lock().unwrap())
    }

    /// The file that the last player was told to open, from where, and whether it is paused.
    fn loaded(&mut self) -> Option<(String, u64, bool)> {
        self.told().into_iter().find_map(|command| match command {
            MediaCommand::Load {
                path,
                start_ms,
                paused,
                ..
            } => Some((
                file_name(&PathBuf::from(path)).to_string(),
                start_ms,
                paused,
            )),
            _ => None,
        })
    }

    /// Whether the window still listens to a player.
    fn has(&self, player: usize) -> bool {
        !self.players.borrow()[player].news.is_closed()
    }
}

#[gpui::test]
fn an_image_is_copied_with_its_picture(cx: &mut TestAppContext) {
    let mut files = open(&["40x30.png", "2x2.png"], cx);
    files.images.lock().unwrap().whole = Some(Ok(crate::workers::Whole {
        size: [40, 30],
        bytes: vec![0; 40 * 30 * 4],
    }));
    files.press("ctrl-c");
    assert_eq!(files.done(), ["copy 40x30.png with 40x30"]);
    assert_eq!(files.notices(), ["Picture copied"]);
    files.click("file-notice-dismiss");
    assert!(!files.sees("file-notice"));

    // With the button too, and the keys go on being those of the view.
    files.click("copy");
    assert_eq!(files.done(), ["copy 40x30.png with 1x1"]);
    assert!(files.sees("file-notice"));
    files.press("right");
    assert_eq!(files.title(), "2x2.png - Leview");
    assert!(!files.sees("file-notice"), "it was about another file");
}

#[gpui::test]
fn a_video_and_a_song_are_copied_as_files(cx: &mut TestAppContext) {
    for name in ["a.mp4", "a.mp3"] {
        let mut files = open(&[name], cx);
        files.press("ctrl-c");
        assert_eq!(files.done(), [format!("copy {name}")]);
        assert_eq!(files.notices(), ["File copied"]);
        files.click("copy");
        assert_eq!(files.done(), [format!("copy {name}")]);
    }
}

#[gpui::test]
fn a_copy_that_fails_says_why(cx: &mut TestAppContext) {
    let mut files = open(&["1x1.png"], cx);
    files.fails("copy", Reason::Clipboard);
    files.press("ctrl-c");
    assert_eq!(
        files.notices(),
        [
            "1x1.png couldn’t be copied. Another program is using the clipboard. Try again in a moment."
        ]
    );
    // Without its picture, nothing is copied.
    files.done();
    let error = Error::new(ErrorKind::TooLarge, "a test");
    files.images.lock().unwrap().whole = Some(Err(error));
    files.press("ctrl-c");
    assert_eq!(files.done(), [""; 0]);
    assert_eq!(
        files.notices(),
        ["1x1.png couldn’t be copied. There isn’t enough memory."]
    );
}

#[gpui::test]
fn what_is_marked_in_the_details_is_copied_instead_of_the_picture(cx: &mut TestAppContext) {
    let mut files = open(&["40x30.png"], cx);
    files.press("i tab");
    while !focused(files.cx).starts_with("Name") {
        files.press("tab");
    }
    files.press("ctrl-a ctrl-c");
    let copied = files.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("40x30.png"));
    assert_eq!(files.done(), [""; 0]);
    assert!(!files.sees("file-notice"));
}

#[gpui::test]
fn the_menu_has_the_actions_of_a_narrow_window(cx: &mut TestAppContext) {
    for name in ["40x30.png", "a.mp4", "a.mp3"] {
        let mut files = open(&[name], cx);
        assert!(files.sees("copy") && files.sees("delete"), "{name}");
        files.click("more");
        assert!(!files.sees("more-copy") && !files.sees("more-delete"));
        assert!(files.sees("more-open") && files.sees("more-show"));
        files.press("escape");

        let smallest = size(px(MIN_SIZE.width), px(MIN_SIZE.height));
        files.cx.simulate_resize(smallest);
        assert!(!files.sees("copy") && !files.sees("delete"), "{name}");
        files.click("more");
        for (first, second) in [
            ("more-copy", "more-delete"),
            ("more-delete", "more-open"),
            ("more-open", "more-show"),
            ("more-show", "more-settings"),
        ] {
            let [first, second] = [first, second].map(|id| files.cx.debug_bounds(id).unwrap());
            assert!(first.bottom() <= second.top());
        }
        // The keys of the file are not those of the menu.
        files.press("ctrl-c delete");
        assert_eq!(files.done(), [""; 0]);
        assert!(!files.sees("dialog"));
        files.click("more-copy");
        assert_eq!(files.done().len(), 1, "{name}");
        files.click("more");
        files.click("more-delete");
        assert!(files.sees("dialog"), "{name}");
    }
}

#[gpui::test]
fn the_folder_of_a_file_is_shown(cx: &mut TestAppContext) {
    let mut files = open(&["1x1.png", "damaged.png", "not_found.png"], cx);
    files.click("more");
    files.click("more-show");
    assert_eq!(files.done(), ["show 1x1.png"]);
    assert_eq!(files.notices(), [""; 0]);
    files.fails("show", Reason::File(ErrorKind::NotFound));
    files.click("more");
    files.click("more-show");
    assert_eq!(
        files.notices(),
        ["1x1.png couldn’t be shown in its folder. It’s no longer here."]
    );

    // One that cannot be opened is still in its folder, but there is nothing to copy.
    files.done();
    files.press("right");
    assert!(!files.sees("copy") && !files.sees("delete"));
    files.press("ctrl-c delete");
    assert!(!files.sees("dialog"));
    files.click("more");
    files.click("more-show");
    assert_eq!(files.done(), ["show damaged.png"]);
    files.press("right");
    files.click("more");
    assert!(files.sees("more-open") && !files.sees("more-show"));
}

#[gpui::test]
fn deleting_goes_on_with_the_next_image_and_then_with_the_previous_one(cx: &mut TestAppContext) {
    let mut files = open(&["1x1.png", "2x2.png", "3x3.png"], cx);
    files.press("right delete");
    assert_announced(files.cx, "Dialog", "Delete 2x2.png?");
    assert_announced(files.cx, "Label", "It will go to the Recycle Bin.");
    assert!(can_press(files.cx, "Delete") && can_press(files.cx, "Cancel"));
    files.press("escape");
    assert!(!files.sees("dialog"));
    assert_eq!(files.done(), [""; 0]);
    assert_eq!(files.title(), "2x2.png - Leview");

    files.press("delete enter");
    assert_eq!(files.done(), ["check 2x2.png", "recycle 2x2.png"]);
    assert_eq!(files.title(), "3x3.png - Leview");
    assert_announced(files.cx, "Image", "3x3.png");
    assert_eq!(files.notices(), [format!("2x2.png {DELETED}")]);

    files.click("delete");
    files.press("enter");
    assert_eq!(files.title(), "1x1.png - Leview", "it was the last one");
    assert_eq!(files.notices(), [format!("3x3.png {DELETED}")]);

    files.press("f11 delete enter");
    assert_eq!(files.title(), "Leview");
    assert_announced(files.cx, "Heading", "Drop a file here");
    assert_eq!(files.notices(), [format!("1x1.png {DELETED}")]);
    assert!(!files.cx.update(|window, _| window.is_fullscreen()));
    // It is a start screen like any other.
    files.done();
    files.press("delete ctrl-c i");
    assert_eq!(files.done(), [""; 0]);
    files.press("tab");
    assert_eq!(focused(files.cx), "Settings");
    files.press("ctrl-o");
    assert!(files.cx.did_prompt_for_paths());
}

#[gpui::test]
fn files_that_are_gone_do_not_take_the_place_of_a_deleted_one(cx: &mut TestAppContext) {
    let mut files = open(&["1x1.png", "2x2.png", "3x3.png"], cx);
    files.folder.lock().unwrap().gone = vec!["2x2.png"];
    files.press("delete enter");
    assert_eq!(files.title(), "3x3.png - Leview");
}

#[gpui::test]
fn without_a_recycle_bin_it_is_said_that_it_is_for_ever(cx: &mut TestAppContext) {
    let mut files = open(&["1x1.png", "2x2.png"], cx);
    files.actions.lock().unwrap().has_no_bin = true;
    files.press("delete");
    assert_announced(files.cx, "Dialog", "Delete 1x1.png permanently?");
    let text = "It can’t go to the Recycle Bin, so you won’t be able to recover it.";
    assert_announced(files.cx, "Label", text);
    assert!(can_press(files.cx, "Delete permanently"));
    files.press("enter");
    assert_eq!(files.done(), ["check 1x1.png", "destroy 1x1.png"]);
    assert_eq!(files.title(), "2x2.png - Leview");
    assert_eq!(files.notices(), ["1x1.png was deleted permanently"]);
}

/// Enter is not for whoever only goes to read the text.
#[gpui::test]
fn a_deletion_that_does_not_fit_is_not_accepted_while_it_is_read(cx: &mut TestAppContext) {
    let mut files = open(&["1x1.png", "2x2.png"], cx);
    files.cx.simulate_resize(size(px(420.0), px(200.0)));
    for has_no_bin in [false, true] {
        files.actions.lock().unwrap().has_no_bin = has_no_bin;
        let (title, accept) = if has_no_bin {
            ("Delete 1x1.png permanently?", "Delete permanently")
        } else {
            ("Delete 1x1.png?", "Delete")
        };
        files.press("delete");
        assert_read_with_the_keyboard(files.cx, title, &["Cancel", accept]);
        files.press("enter");
        assert!(files.sees("dialog"));
        files.press("escape");
        assert!(!files.sees("dialog"));

        files.press("delete tab enter");
        assert!(files.sees("dialog"));
        files.press("escape");
        assert!(!files.sees("dialog"));
        assert_eq!(files.done(), [""; 0]);
    }
    assert_eq!(files.title(), "1x1.png - Leview");
}

#[gpui::test]
fn it_is_asked_again_if_there_is_no_recycle_bin_after_all(cx: &mut TestAppContext) {
    let mut files = open(&["a.mp4", "2x2.png"], cx);
    files.plays(true, 12_000, false);
    files.actions.lock().unwrap().loses_bin = true;
    files.press("delete");
    assert_announced(files.cx, "Dialog", "Delete a.mp4?");
    files.press("enter");
    assert_eq!(files.done(), ["check a.mp4", "recycle a.mp4"]);
    assert_announced(files.cx, "Dialog", "Delete a.mp4 permanently?");
    // Behind it, the video goes on.
    assert_eq!(files.loaded(), Some(("a.mp4".into(), 12_000, false)));
    // The keys are still those of the question.
    files.press("escape");
    assert!(!files.sees("dialog"));
    assert_eq!(files.done(), [""; 0]);
    assert_eq!(files.title(), "a.mp4 - Leview");
    files.press("delete enter enter");
    let done = files.done();
    assert_eq!(done.last().map(String::as_str), Some("destroy a.mp4"));
    assert_eq!(files.title(), "2x2.png - Leview");
}

#[gpui::test]
fn it_is_asked_again_if_another_file_has_the_same_name(cx: &mut TestAppContext) {
    let mut files = open(&["1x1.png", "2x2.png"], cx);
    files.press("delete");
    files.actions.lock().unwrap().is_replaced = true;
    files.press("enter");
    assert_announced(files.cx, "Dialog", "Delete 1x1.png?");
    assert_eq!(files.title(), "1x1.png - Leview");
    files.press("enter");
    assert_eq!(files.title(), "2x2.png - Leview");
    assert_eq!(files.notices(), [format!("1x1.png {DELETED}")]);
}

#[gpui::test]
fn what_windows_deletes_for_ever_is_said_and_is_not_opened_again(cx: &mut TestAppContext) {
    let mut files = open(&["a.mp4", "2x2.png"], cx);
    files.plays(true, 5_000, false);
    files.actions.lock().unwrap().breaks_word = true;
    files.press("delete enter");
    assert_eq!(files.done(), ["check a.mp4", "recycle a.mp4"]);
    assert_eq!(files.title(), "2x2.png - Leview");
    assert_eq!(files.notices(), ["a.mp4 was deleted permanently"]);
    assert_eq!(files.players.borrow().len(), 1);
}

#[gpui::test]
fn the_place_of_a_video_is_not_that_of_the_next_one(cx: &mut TestAppContext) {
    let mut files = open(&["a.mp4", "b.mp4"], cx);
    files.plays(true, 7_000, true);
    files.fails("recycle", Reason::File(ErrorKind::NoPermission));
    files.hold_videos.set(true);
    files.press("delete enter");
    assert!(!files.has(0));
    // While it opens again, the user goes to the next one.
    let late = LOADING_DELAY + Duration::from_millis(1);
    files.cx.executor().advance_clock(late);
    files.hold_videos.set(false);
    files.press("pagedown");
    assert_eq!(files.title(), "b.mp4 - Leview");
    assert_eq!(files.loaded(), Some(("b.mp4".into(), 0, false)));
}

#[gpui::test]
fn a_video_is_let_go_of_before_it_is_deleted(cx: &mut TestAppContext) {
    let mut files = open(&["a.mp4", "b.mp4"], cx);
    files.plays(true, 5_000, false);
    files.press("delete");
    assert!(files.has(0), "it plays until there is an answer");
    files.press("enter");
    assert!(!files.has(0));
    assert_eq!(files.title(), "b.mp4 - Leview");
    assert_eq!(files.loaded(), Some(("b.mp4".into(), 0, false)));
    assert_eq!(files.notices(), [format!("a.mp4 {DELETED}")]);
}

#[gpui::test]
fn a_file_that_another_program_uses_stays_open(cx: &mut TestAppContext) {
    for name in ["40x30.png", "a.mp4", "a.mp3"] {
        let mut files = open(&[name, "z.mp4"], cx);
        files.fails("check", IN_USE);
        files.press("delete enter");
        assert_eq!(files.done(), [format!("check {name}")]);
        let notice = format!("{name} couldn’t be deleted. Another program is using it.");
        assert_eq!(files.notices(), [notice]);
        assert_eq!(files.title(), format!("{name} - Leview"));
        assert!(files.players.borrow().len() < 2 && (name == "40x30.png" || files.has(0)));
    }
}

#[gpui::test]
fn what_could_not_be_deleted_goes_on_where_it_was(cx: &mut TestAppContext) {
    for (name, paused) in [("a.mp4", false), ("a.mp4", true), ("a.mp3", true)] {
        let mut files = open(&[name], cx);
        files.plays(name == "a.mp4", 7_000, paused);
        files.fails("recycle", Reason::File(ErrorKind::NoPermission));
        files.press("delete enter");
        assert!(!files.has(0) && files.has(1), "{name}");
        assert_eq!(files.loaded(), Some((name.into(), 7_000, paused)));
        assert_eq!(files.title(), format!("{name} - Leview"));
        let notice = format!("{name} couldn’t be deleted. You don’t have permission.");
        assert_eq!(files.notices(), [notice]);
    }
}

#[gpui::test]
fn deleting_a_song_goes_on_with_the_queue(cx: &mut TestAppContext) {
    let mut files = open(&["a.mp3", "b.mp3", "c.mp3"], cx);
    files.plays(false, 3_000, false);
    files.press("pagedown");
    assert_eq!(files.title(), "b.mp3 - Leview");
    files.told();
    files.press("delete enter");
    assert_eq!(files.done(), ["check b.mp3", "recycle b.mp3"]);
    assert_eq!(files.title(), "c.mp3 - Leview");
    assert_eq!(files.loaded(), Some(("c.mp3".into(), 0, false)));
    assert_eq!(files.notices(), [format!("b.mp3 {DELETED}")]);
    files.press("delete enter");
    assert_eq!(files.title(), "a.mp3 - Leview");
    files.press("delete enter");
    assert_eq!(files.title(), "Leview");
    assert_announced(files.cx, "Heading", "Drop a file here");
}

#[gpui::test]
fn a_song_that_ends_during_the_question_is_the_one_that_is_deleted(cx: &mut TestAppContext) {
    let mut files = open(&["a.mp3", "b.mp3"], cx);
    files.plays(false, 60_000, false);
    files.press("delete");
    files.event(MediaEvent::State(PlayState {
        ended: true,
        ..PlayState::default()
    }));
    assert_eq!(files.title(), "b.mp3 - Leview");
    assert_announced(files.cx, "Dialog", "Delete a.mp3?");
    files.press("enter");
    assert_eq!(files.done(), ["check a.mp3", "recycle a.mp3"]);
    // The other one does not stop.
    assert!(files.has(0));
    assert_eq!(files.title(), "b.mp3 - Leview");
    files.press("delete enter");
    assert_eq!(files.title(), "Leview");
}

#[gpui::test]
fn a_long_name_fits_in_the_smallest_window(cx: &mut TestAppContext) {
    const LONG: &str =
        "sesionsesionsesionsesionsesionsesionsesionsesionsesionsesionsesionsesionsesion.mp4";
    let mut files = open_in(Language::Spanish, &[LONG], cx);
    let smallest = size(px(MIN_SIZE.width), px(MIN_SIZE.height));
    files.cx.simulate_resize(smallest);
    files.actions.lock().unwrap().has_no_bin = true;
    let is_inside = |files: &mut Files, id: &'static str| {
        files.cx.run_until_parked();
        let bounds = files.cx.debug_bounds(id).unwrap();
        assert!(
            bounds.left() >= px(0.0) && bounds.right() <= smallest.width,
            "{id}: {bounds:?}"
        );
        assert!(
            bounds.top() >= px(0.0) && bounds.bottom() <= smallest.height,
            "{id}: {bounds:?}"
        );
    };
    files.press("delete");
    for id in ["dialog", "dialog-accept", "dialog-cancel"] {
        is_inside(&mut files, id);
    }
    files.fails("check", IN_USE);
    files.press("enter");
    for id in ["file-notice", "file-notice-dismiss"] {
        is_inside(&mut files, id);
    }
}

#[gpui::test]
fn the_texts_are_in_spanish_too(cx: &mut TestAppContext) {
    let mut files = open_in(Language::Spanish, &["1x1.png", "2x2.png"], cx);
    files.press("delete");
    assert_announced(files.cx, "Dialog", "¿Eliminar 1x1.png?");
    assert_announced(files.cx, "Label", "Irá a la Papelera de reciclaje.");
    files.press("enter");
    let notice = "1x1.png está en la Papelera de reciclaje";
    assert_eq!(files.notices(), [notice]);
}
