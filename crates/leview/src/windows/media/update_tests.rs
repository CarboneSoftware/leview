//! An update with something that is not saved, and the windows that come back after it.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use gpui::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, px, size};
use leview_core::ipc::{MediaCommand, MediaEvent, MediaInfo, PlayState};
use leview_core::queue::Repeat;
use leview_core::reopen::{Kind, Reopened};

use leview_core::print::Reason;

use super::edit_tests::{Editor, edit, open};
use super::*;
use crate::app::Underway;
use crate::i18n::Language;
use crate::opening::testing::{FakeWorker, use_fake_files};
use crate::print::testing::use_fake_printers;
use crate::saving::Saved;
use crate::ui::testing::{announced, assert_announced, focused};
use crate::update::testing::{FakeUpdates, use_fake_updates};
use crate::update::{self, Stage, Trouble, Updates};
use crate::windows::MIN_SIZE;
use crate::windows::file_notice::Said;

const PHOTOS: [&str; 3] = ["400x299.png", "400x300.png", "400x301.png"];
const UNSAVED: &str = "Save your changes before updating?";
const WORKING: &str = "Wait for this before updating?";

type Shared = Rc<RefCell<FakeUpdates>>;

/// An image with a crop that nobody has saved, and a new version whose installer is ready.
fn edited(cx: &mut TestAppContext) -> (Editor<'_>, Shared) {
    let mut editor = edit(cx);
    editor.drag("crop-right", [-100.0, 0.0]);
    assert!(editor.has_edits());
    let updates = offer(editor.cx);
    (editor, updates)
}

fn offer(cx: &mut VisualTestContext) -> Shared {
    let updates = cx.update(|_, cx| {
        let updates = use_fake_updates(cx);
        update::check(true, cx);
        updates
    });
    updates.borrow_mut().answer(Ok("1.1.0"));
    cx.run_until_parked();
    updates
}

/// The user accepts the update, which arrives.
fn accept(updates: &Shared, cx: &mut VisualTestContext) {
    cx.update(|window, cx| update::accept(window.window_handle(), cx));
    updates.borrow_mut().end(None);
    cx.run_until_parked();
}

fn stage(cx: &mut VisualTestContext) -> Stage {
    cx.run_until_parked();
    cx.update(|_, cx| Updates::stage(cx))
}

fn has_heading(cx: &mut VisualTestContext, title: &str) -> bool {
    let mut announced = announced(cx).into_iter();
    announced.any(|(role, name)| role == "Heading" && name == title)
}

/// FR-43/AC-2.
#[gpui::test]
fn the_user_is_asked_before_losing_any_edits(cx: &mut TestAppContext) {
    let (mut editor, updates) = edited(cx);
    accept(&updates, editor.cx);
    assert_announced(editor.cx, "Heading", UNSAVED);
    assert!(editor.says(
        "Leview has to restart to install version 1.1. 400x300.png has edits you haven’t saved."
    ));
    assert_eq!(focused(editor.cx), UNSAVED);
    assert!(updates.borrow().installed.is_empty());

    // For later, with Escape too, and everything goes on as it was.
    editor.press("escape");
    assert!(!has_heading(editor.cx, UNSAVED) && editor.has_edits());
    assert_eq!(stage(editor.cx), Stage::Idle);
    editor.press("ctrl-z");
    assert!(!editor.has_edits());
    editor.press("ctrl-y");

    // The installer is still there, and it is not downloaded again.
    editor
        .cx
        .update(|window, cx| update::accept(window.window_handle(), cx));
    assert_announced(editor.cx, "Heading", UNSAVED);
    assert_eq!(updates.borrow().fetched.len(), 1);
    editor.click("update-later");
    assert!(!has_heading(editor.cx, UNSAVED) && editor.has_edits());
    assert!(updates.borrow().installed.is_empty());
}

#[gpui::test]
fn the_edits_are_saved_and_then_it_is_installed(cx: &mut TestAppContext) {
    let (mut editor, updates) = edited(cx);
    accept(&updates, editor.cx);
    editor.click("dialog-accept");
    // The user may change the mind about how to save them, and is asked again.
    assert_announced(editor.cx, "Heading", "Save image");
    editor.press("escape");
    assert_announced(editor.cx, "Heading", UNSAVED);
    editor.click("dialog-accept");
    editor.saver.lock().unwrap().hold = true;
    editor.press("enter");
    assert_eq!(editor.saver.lock().unwrap().saved.len(), 1);
    // Nobody asks whether to wait for what the user has just chosen.
    assert!(!has_heading(editor.cx, WORKING));
    assert!(updates.borrow().installed.is_empty());
    editor.saver.lock().unwrap().end(Saved::DONE);
    editor.cx.run_until_parked();
    let updates = updates.borrow();
    let saved = Path::new(r"C:\Fotos\400x300 (edited).png");
    assert_eq!(updates.installed[0][0].files, [saved]);
}

#[gpui::test]
fn the_edits_are_lost_only_when_the_installer_starts(cx: &mut TestAppContext) {
    let (mut editor, updates) = edited(cx);
    updates.borrow_mut().start = Err(Trouble::NotInstalled);
    accept(&updates, editor.cx);
    editor.click("dialog-other");
    // It could not start, and nothing is lost.
    assert_eq!(updates.borrow().installed.len(), 1);
    assert!(editor.is_editing() && editor.has_edits());
    assert!(!has_heading(editor.cx, UNSAVED));
    assert_eq!(
        focused(editor.cx),
        "",
        "the focus is in the editor, which has no name"
    );
}

/// The save goes on until its end, whatever the user says.
#[gpui::test]
fn a_save_in_progress_is_not_cut(cx: &mut TestAppContext) {
    let (mut editor, updates) = edited(cx);
    editor.saver.lock().unwrap().hold = true;
    editor.press("ctrl-s enter");
    accept(&updates, editor.cx);
    assert_announced(editor.cx, "Heading", WORKING);
    editor.press("escape");
    assert!(!has_heading(editor.cx, WORKING));
    assert!(!editor.saver.lock().unwrap().is_cancelled());

    editor
        .cx
        .update(|window, cx| update::accept(window.window_handle(), cx));
    assert_announced(editor.cx, "Heading", WORKING);
    editor.press("enter");
    assert!(!has_heading(editor.cx, WORKING));
    assert!(updates.borrow().installed.is_empty());
    assert!(!editor.saver.lock().unwrap().is_cancelled());
    editor.saver.lock().unwrap().end(Saved::DONE);
    editor.cx.run_until_parked();
    assert_eq!(updates.borrow().installed.len(), 1);
}

/// Closing the window of the question is not an answer to it.
#[gpui::test]
fn closing_the_window_that_asks_asks_about_its_edits(cx: &mut TestAppContext) {
    let (editor, updates) = edited(cx);
    accept(&updates, editor.cx);
    assert!(!editor.cx.simulate_close());
    assert_announced(editor.cx, "Heading", "Save your changes?");
    assert_eq!(stage(editor.cx), Stage::Idle);
    assert!(updates.borrow().installed.is_empty());
}

/// Each window is asked, one after another, and the ones that have agreed wait.
#[gpui::test]
fn every_window_is_asked(cx: &mut TestAppContext) {
    let (mut editor, updates) = edited(cx);
    // Another one that saves nothing goes on without a word.
    editor.cx.update(|_, cx| MediaWindow::open(None, false, cx));
    editor.cx.run_until_parked();
    accept(&updates, editor.cx);
    assert_eq!(
        editor.cx.update(|_, cx| Updates::stage(cx)),
        Stage::Asking(leview_core::update::Version::parse("1.1.0").unwrap())
    );
    editor.click("dialog-other");
    let updates = updates.borrow();
    let files: Vec<_> = updates.installed[0]
        .iter()
        .map(|was| was.files.len())
        .collect();
    assert_eq!(files.len(), 2);
    assert_eq!(files.iter().sum::<usize>(), 1);
}

/// What one window has given up is there again if another one leaves the update for later.
#[gpui::test]
fn one_window_can_stop_the_update_of_all(cx: &mut TestAppContext) {
    let (mut first, updates) = edited(cx);
    let mut second = first.another();
    second.drag("crop-right", [-100.0, 0.0]);
    accept(&updates, first.cx);
    // The one that is asked depends on which one is in front.
    if !has_heading(first.cx, UNSAVED) {
        std::mem::swap(&mut first.cx, &mut second.cx);
    }
    assert!(!has_heading(second.cx, UNSAVED), "one at a time");
    first.click("dialog-other");
    assert!(!has_heading(first.cx, UNSAVED));
    assert_announced(second.cx, "Heading", UNSAVED);
    second.click("update-later");
    assert_eq!(stage(first.cx), Stage::Idle);
    for editor in [&mut first, &mut second] {
        assert!(editor.has_edits() && editor.is_editing());
        assert!(!editor.sees("dialog-body"));
    }
    assert!(updates.borrow().installed.is_empty());

    // Both are asked again.
    first
        .cx
        .update(|window, cx| update::accept(window.window_handle(), cx));
    first.cx.run_until_parked();
    if !has_heading(first.cx, UNSAVED) {
        std::mem::swap(&mut first.cx, &mut second.cx);
    }
    first.click("dialog-other");
    assert!(updates.borrow().installed.is_empty());
    second.click("dialog-other");
    assert_eq!(updates.borrow().installed.len(), 1);
    assert_eq!(updates.borrow().installed[0].len(), 2);
    assert_eq!(updates.borrow().fetched.len(), 1);
}

fn open_files(names: &[String], cx: &mut VisualTestContext) {
    let paths = names.iter().map(|name| Path::new(r"C:\Fotos").join(name));
    let paths = paths.collect();
    cx.update(|_, cx| app::open(paths, Origin::Outside, cx));
    cx.run_until_parked();
}

/// The other window, which has just opened.
fn newest(before: &[gpui::AnyWindowHandle], cx: &mut VisualTestContext) -> VisualTestContext {
    let mut windows = cx.windows().into_iter();
    let window = windows.find(|window| !before.contains(window)).unwrap();
    let mut cx = VisualTestContext::from_window(window, cx);
    cx.simulate_accessibility_activation();
    cx
}

const ENDING: &str = "Updating Leview";

/// While something is still being done, a file may arrive from File Explorer.
#[gpui::test]
fn a_window_that_opens_during_the_update_comes_back_too(cx: &mut TestAppContext) {
    let (mut editor, updates) = edited(cx);
    let underway = editor.cx.update(|_, cx| Underway::new(cx));
    accept(&updates, editor.cx);
    editor.click("dialog-other");
    assert!(matches!(stage(editor.cx), Stage::Installing(_)));
    let before = editor.cx.windows();
    open_files(&["40x30.png".to_owned()], editor.cx);
    // Nobody can begin to edit it.
    let mut other = newest(&before, editor.cx);
    assert_announced(&mut other, "Heading", ENDING);
    assert!(!other.simulate_close());
    assert!(updates.borrow().installed.is_empty());

    drop(underway);
    editor
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(1));
    editor.cx.run_until_parked();
    let files = |windows: &[Reopened]| {
        let files = windows.iter().flat_map(|was| was.files.clone());
        let mut files: Vec<_> = files.collect();
        files.sort();
        files
    };
    let expected = [r"C:\Fotos\400x300.png", r"C:\Fotos\40x30.png"].map(PathBuf::from);
    assert_eq!(files(&updates.borrow().installed[0]), expected);
}

/// One that asks something is answered first, and the others go on as they were meanwhile.
#[gpui::test]
fn a_question_that_comes_during_the_update_is_answered_first(cx: &mut TestAppContext) {
    let (mut editor, updates) = edited(cx);
    let underway = editor.cx.update(|_, cx| Underway::new(cx));
    accept(&updates, editor.cx);
    editor.click("dialog-other");
    let before = editor.cx.windows();
    let many: Vec<_> = (1..=11).map(|side| format!("{side}x9.png")).collect();
    open_files(&many, editor.cx);
    drop(underway);
    editor
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(1));
    assert!(matches!(stage(editor.cx), Stage::Asking(_)));
    assert!(updates.borrow().installed.is_empty());
    assert!(!has_heading(editor.cx, ENDING) && editor.has_edits());

    let mut asking = newest(&before, editor.cx);
    let accept = asking.debug_bounds("dialog-accept").unwrap().center();
    asking.simulate_click(accept, Modifiers::default());
    asking.run_until_parked();
    // The start screen that asked has one of them.
    assert_eq!(updates.borrow().installed.len(), 1);
    let installed = &updates.borrow().installed[0];
    assert_eq!(installed.len(), 12);
    assert!(installed.iter().all(|was| was.files.len() == 1));
}

/// The list is already with the installer, and nothing that opens is lost.
#[gpui::test]
fn a_window_that_opens_at_the_last_moment_is_written_down_too(cx: &mut TestAppContext) {
    let (mut editor, updates) = edited(cx);
    updates.borrow_mut().hold = true;
    accept(&updates, editor.cx);
    editor.click("dialog-other");
    assert_eq!(updates.borrow().installed.len(), 1);
    assert!(editor.cx.update(|_, cx| Updates::is_leaving(cx)));
    let before = editor.cx.windows();
    open_files(&["40x30.png".to_owned()], editor.cx);
    let mut other = newest(&before, editor.cx);
    assert_announced(&mut other, "Heading", ENDING);
    updates.borrow_mut().start_now();
    editor.cx.run_until_parked();
    let installed = &updates.borrow().installed;
    assert_eq!([installed[0].len(), installed[1].len()], [1, 2]);
    assert_eq!(installed.len(), 2);
}

/// The whole text that has those words.
fn what_says(words: &str, cx: &mut VisualTestContext) -> String {
    let all = announced(cx);
    let found = all.iter().find(|(_, said)| said.contains(words));
    found.unwrap_or_else(|| panic!("{all:?}")).1.clone()
}

/// What the user sees when the work that was waited for goes wrong: that, and the update for another moment.
fn assert_put_off(text: &str, editor: &mut Editor, updates: &Shared) {
    assert!(editor.says(text), "{:?}", announced(editor.cx));
    assert_eq!(stage(editor.cx), Stage::Idle);
    assert!(!editor.sees("dialog-body"));
    assert!(updates.borrow().installed.is_empty());
    // Whoever has seen it can go on.
    let window = editor.cx.update(|window, _| window.window_handle());
    editor.cx.update(|_, cx| update::accept(window, cx));
    editor.cx.run_until_parked();
    assert_eq!(updates.borrow().installed.len(), 1);
}

#[gpui::test]
fn a_print_that_fails_is_seen_before_the_update(cx: &mut TestAppContext) {
    for is_following in [false, true] {
        let mut editor = open(PHOTOS, [400, 300], cx);
        let printers = editor.cx.update(|_, cx| use_fake_printers(cx));
        let updates = offer(editor.cx);
        printers.lock().unwrap().hold = true;
        editor.press("ctrl-p enter");
        accept(&updates, editor.cx);
        assert_announced(editor.cx, "Heading", WORKING);
        if is_following {
            editor.press("enter");
        }
        printers.lock().unwrap().end(Err(Reason::Gone));
        editor.cx.run_until_parked();
        let said = what_says("Study printer", editor.cx);
        assert_put_off(&said, &mut editor, &updates);
    }
}

/// The user said no in the window of the printer, and may want another one: its dialog is still there.
#[gpui::test]
fn a_print_that_the_user_stops_leaves_its_dialog(cx: &mut TestAppContext) {
    let mut editor = open(PHOTOS, [400, 300], cx);
    let printers = editor.cx.update(|_, cx| use_fake_printers(cx));
    let updates = offer(editor.cx);
    printers.lock().unwrap().hold = true;
    editor.press("ctrl-p enter");
    accept(&updates, editor.cx);
    assert_announced(editor.cx, "Heading", WORKING);
    printers.lock().unwrap().end(Err(Reason::Cancelled));
    editor.cx.run_until_parked();
    assert!(!has_heading(editor.cx, WORKING) && editor.sees("print-preview"));
    assert!(updates.borrow().installed.is_empty());
    editor.press("escape");
    assert_eq!(updates.borrow().installed.len(), 1);
}

#[gpui::test]
fn a_save_with_a_warning_is_seen_before_the_update(cx: &mut TestAppContext) {
    let old = || Some(PathBuf::from(r"C:\Fotos\.a.1.leview-tmp"));
    for is_following in [false, true] {
        for (leftover, is_exposed) in [(None, true), (old(), false), (old(), true)] {
            let (mut editor, updates) = edited(cx);
            editor.saver.lock().unwrap().hold = true;
            editor.press("ctrl-s enter");
            accept(&updates, editor.cx);
            assert_announced(editor.cx, "Heading", WORKING);
            if is_following {
                editor.press("enter");
            }
            let what = if is_exposed {
                "may still have"
            } else {
                ".a.1.leview-tmp"
            };
            let done = Saved::Done {
                leftover: leftover.clone(),
                is_exposed,
            };
            editor.saver.lock().unwrap().end(done);
            editor.cx.run_until_parked();
            let said = what_says(what, editor.cx);
            assert_put_off(&said, &mut editor, &updates);
        }
    }
}

/// Its dialog says it, and the user decides there.
#[gpui::test]
fn a_save_that_fails_is_seen_before_the_update(cx: &mut TestAppContext) {
    let mut editor = open(PHOTOS, [400, 300], cx);
    let updates = offer(editor.cx);
    // Nothing would be lost of this one, which has no edits.
    editor.saver.lock().unwrap().ending = Some(Err(ErrorKind::DiskFull));
    editor.press("ctrl-s enter");
    assert!(editor.sees("dialog-body"));
    accept(&updates, editor.cx);
    assert!(editor.sees("dialog-body"));
    assert!(updates.borrow().installed.is_empty());
    editor.press("escape");
    editor.press("escape");
    assert_eq!(updates.borrow().installed.len(), 1);
}

/// Something that ends when Leview was already about to do it.
#[gpui::test]
fn a_failure_at_the_last_moment_is_seen_too(cx: &mut TestAppContext) {
    let (mut editor, updates) = edited(cx);
    let underway = editor.cx.update(|_, cx| Underway::new(cx));
    accept(&updates, editor.cx);
    editor.click("dialog-other");
    let media = editor.cx.windows()[0].downcast::<MediaWindow>().unwrap();
    editor.cx.update(|_, cx| {
        cx.defer(move |cx| {
            let said = Said::Exposed("a.png".into(), None);
            let _ = media.update(cx, |media, _, cx| media.say(Some(said), cx));
        });
    });
    drop(underway);
    editor
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(1));
    assert_eq!(stage(editor.cx), Stage::Idle);
    assert!(updates.borrow().installed.is_empty());
    assert!(!has_heading(editor.cx, ENDING) && editor.has_edits());
    assert!(editor.sees("file-notice"));
}

#[gpui::test]
fn the_question_fits_in_the_smallest_window(cx: &mut TestAppContext) {
    let (mut editor, updates) = edited(cx);
    editor.resize([MIN_SIZE.width, MIN_SIZE.height]);
    accept(&updates, editor.cx);
    for id in ["update-later", "dialog-other", "dialog-accept"] {
        let button = editor.area(id);
        assert!(button.left() >= px(0.0) && button.right() <= px(MIN_SIZE.width));
        assert!(button.bottom() <= px(MIN_SIZE.height), "{id}");
    }
}

fn was(kind: Kind, files: &[&str]) -> Reopened {
    Reopened {
        kind,
        files: files.iter().map(PathBuf::from).collect(),
        current: 0,
        position_ms: 0,
        bounds: Some([100.0, 50.0, 700.0, 600.0]),
        is_maximised: false,
        order: None,
        repeat: Repeat::Off,
    }
}

struct Again<'a> {
    players: Rc<RefCell<Vec<FakeWorker>>>,
    cx: &'a mut TestAppContext,
}

impl Again<'_> {
    /// Opens these windows as after an update.
    fn open(cx: &mut TestAppContext, windows: Vec<Reopened>) -> Again<'_> {
        let players = cx.update(|cx| {
            app::init(Language::English, cx);
            let players = use_fake_files(cx).players;
            app::open_again(windows, cx);
            players
        });
        cx.run_until_parked();
        Again { players, cx }
    }

    /// The path, the start and whether it is paused of what that player was told to open.
    fn loaded(&self, player: usize) -> (PathBuf, u64, bool) {
        let players = self.players.borrow();
        let told = players[player].told.lock().unwrap();
        let mut loads = told.iter().filter_map(|command| match command {
            MediaCommand::Load {
                path,
                start_ms,
                paused,
                ..
            } => Some((PathBuf::from(path.clone()), *start_ms, *paused)),
            _ => None,
        });
        loads.next().unwrap()
    }

    fn bounds(&mut self) -> Vec<Bounds<Pixels>> {
        let windows = self.cx.windows();
        let bounds = |window: gpui::AnyWindowHandle| {
            let bounds = window.update(self.cx, |_, window, _| window.window_bounds());
            bounds.unwrap().get_bounds()
        };
        windows.into_iter().map(bounds).collect()
    }

    /// The windows as another update would leave them.
    fn as_they_are(&mut self) -> Vec<Reopened> {
        let windows = self.cx.windows();
        let as_it_is = |window| self.cx.update(|cx| app::as_it_is(window, cx));
        windows.into_iter().filter_map(as_it_is).collect()
    }
}

/// P19/AC-1: an image, a video at 4:00 and a queue at its third song.
#[gpui::test]
fn the_windows_come_back_as_they_were(cx: &mut TestAppContext) {
    let songs = [r"C:\Music\1.mp3", r"C:\Music\2.mp3", r"C:\Music\3.mp3"];
    let windows = vec![
        was(Kind::Media, &[r"C:\Fotos\40x30.png"]),
        Reopened {
            position_ms: 240_000,
            ..was(Kind::Media, &[r"C:\Videos\a.mp4"])
        },
        Reopened {
            current: 2,
            position_ms: 61_000,
            order: Some(vec![1, 2, 0]),
            repeat: Repeat::All,
            ..was(Kind::Music, &songs)
        },
        was(Kind::Settings, &[]),
        was(Kind::Media, &[]),
    ];
    let mut again = Again::open(cx, windows.clone());
    assert_eq!(again.loaded(0), (r"C:\Videos\a.mp4".into(), 240_000, true));
    assert_eq!(again.loaded(1), (r"C:\Music\3.mp3".into(), 61_000, true));
    let place = Bounds::new(gpui::point(px(100.0), px(50.0)), size(px(700.0), px(600.0)));
    assert_eq!(again.bounds(), [place; 5]);
    // Although nothing of it is open yet.
    assert_eq!(again.as_they_are(), windows);
}

#[gpui::test]
fn a_player_that_comes_back_waits_for_the_user(cx: &mut TestAppContext) {
    let video = Reopened {
        position_ms: 240_000,
        ..was(Kind::Media, &[r"C:\Videos\a.mp4"])
    };
    let again = Again::open(cx, vec![video]);
    let mut cx = VisualTestContext::from_window(again.cx.windows()[0], again.cx);
    cx.simulate_accessibility_activation();
    let mut players = again.players.borrow_mut();
    for event in [
        MediaEvent::Loaded(MediaInfo {
            duration_ms: Some(3_600_000),
            video: Some(leview_core::ipc::VideoInfo {
                width: 1920,
                height: 1080,
                rotation: 0,
                fps: Some(60.0),
            }),
            tracks: Vec::new(),
        }),
        MediaEvent::FirstFrame,
        MediaEvent::State(PlayState {
            paused: true,
            ..PlayState::default()
        }),
        MediaEvent::Time { ms: 240_000 },
    ] {
        players[0].news.try_send(News::Event(event)).unwrap();
        cx.run_until_parked();
    }
    drop(players);
    assert_announced(&mut cx, "Button", "Play");
    // It is already there, so nobody offers to go on from another point.
    assert!(cx.debug_bounds("notice").is_none());
    let play = cx.debug_bounds("play").unwrap().center();
    cx.simulate_click(play, Modifiers::default());
    cx.run_until_parked();
    let players = again.players.borrow();
    let told = players[0].told.lock().unwrap();
    assert!(told.contains(&MediaCommand::Play), "{told:?}");
}

/// What the file says is not trusted: a window that would not be seen, and an order that is not one.
#[gpui::test]
fn a_strange_list_opens_what_makes_sense(cx: &mut TestAppContext) {
    let mut again = Again::open(
        cx,
        vec![
            Reopened {
                bounds: Some([-90_000.0, 50.0, 700.0, 600.0]),
                ..was(Kind::Media, &[r"C:\Fotos\40x30.png"])
            },
            Reopened {
                bounds: Some([100.0, 50.0, 1.0, 1.0]),
                ..was(Kind::Media, &[])
            },
            Reopened {
                current: 1,
                order: Some(vec![0, 0]),
                ..was(Kind::Music, &[r"C:\Music\1.mp3", r"C:\Music\2.mp3"])
            },
        ],
    );
    let bounds = again.bounds();
    assert!(bounds[0].left() >= px(0.0) && bounds[0].size.width == px(700.0));
    assert!(bounds[1].size.width >= px(MIN_SIZE.width));
    assert_eq!(again.loaded(0).0, Path::new(r"C:\Music\2.mp3"));
}

/// The title bars have all that they had, in the smallest window too, and what is said fits in them.
#[gpui::test]
fn the_notice_fits_with_every_kind_of_file(cx: &mut TestAppContext) {
    for language in [Language::English, Language::Spanish] {
        for name in ["40x30.png", "a.mp4", "1.mp3"] {
            cx.update(|cx| {
                app::init(language, cx);
                use_fake_files(cx);
            });
            let path = Path::new(r"C:\Fotos").join(name);
            let (_, cx) = cx.add_window_view(|window, cx| {
                let mut media = MediaWindow::new(window, cx);
                media.show(path.into(), window, cx);
                media
            });
            let updates = offer(cx);
            for width in [MIN_SIZE.width, 640.0, 899.0, 900.0, 1280.0] {
                cx.simulate_resize(size(px(width), px(640.0)));
                cx.run_until_parked();
                let mut end = px(40.0);
                for id in [
                    "update-accept",
                    "update-dismiss",
                    "edit",
                    "info",
                    "more",
                    "window-close",
                ] {
                    let area = cx.debug_bounds(id);
                    let area = area.unwrap_or_else(|| panic!("no {id} for {name} at {width}"));
                    assert!(area.left() >= end, "{id} for {name} at {width}: {area:?}");
                    end = area.right();
                }
                assert!(end <= px(width), "{name} at {width}");
            }
            cx.update(|window, cx| update::accept(window.window_handle(), cx));
            updates.borrow().tell(100);
            cx.simulate_resize(size(px(MIN_SIZE.width), px(640.0)));
            cx.run_until_parked();
            let notice = cx.debug_bounds("update-notice").unwrap();
            let edit = cx.debug_bounds("edit").unwrap();
            let is_whole = notice.left() >= px(40.0) && notice.right() <= edit.left();
            assert!(is_whole, "{name}: {notice:?} {edit:?}");
        }
    }
}
