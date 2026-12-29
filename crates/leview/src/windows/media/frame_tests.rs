//! Saving a frame of a video, without writing any file.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};
use leview_core::ipc::{MediaCommand, MediaEvent, MediaInfo, VideoInfo};
use leview_win::file::FileId;
use leview_win::shm::Section;

use super::*;
use crate::editor::save_dialog::testing::{FakeSaver, use_fake_saver};
use crate::file_actions::testing::FakeFiles;
use crate::i18n::Language;
use crate::opening::testing::{FakeWorker, Fakes, use_fake_files};
use crate::saving::Saved;
use crate::ui::testing::{announced, assert_announced, press};
use crate::windows::MIN_SIZE;
use crate::workers::Picture;

pub(super) struct Window<'a> {
    pub(super) saver: Arc<Mutex<FakeSaver>>,
    pub(super) actions: Arc<Mutex<FakeFiles>>,
    pub(super) players: Rc<RefCell<Vec<FakeWorker>>>,
    pub(super) cx: &'a mut VisualTestContext,
}

/// A video of ten minutes that plays, at 4:00.
pub(super) fn open(cx: &mut TestAppContext) -> Window<'_> {
    open_in(Language::English, cx)
}

pub(super) fn open_in(language: Language, cx: &mut TestAppContext) -> Window<'_> {
    let (fakes, saver) = cx.update(|cx| {
        app::init(language, cx);
        (use_fake_files(cx), use_fake_saver(cx))
    });
    let Fakes {
        folder,
        actions,
        players,
        ..
    } = fakes;
    folder.lock().unwrap().names = vec!["Bay crossing.mp4", "1x1.png"];
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut media = MediaWindow::new(window, cx);
        let path = PathBuf::from(r"C:\Fotos\Bay crossing.mp4");
        media.show(path.into(), window, cx);
        media
    });
    cx.simulate_accessibility_activation();
    cx.simulate_resize(size(px(1000.0), px(800.0)));
    let mut window = Window {
        saver,
        actions,
        players,
        cx,
    };
    assert!(!window.sees("save-frame"), "there is no picture yet");
    window.press("ctrl-shift-s");
    window.say(News::Event(MediaEvent::Loaded(MediaInfo {
        duration_ms: Some(600_000),
        video: Some(VideoInfo {
            width: 40,
            height: 30,
            rotation: 0,
            fps: None,
        }),
        tracks: Vec::new(),
    })));
    window.say(News::Event(MediaEvent::FirstFrame));
    window.say(News::Event(MediaEvent::Time { ms: 240_900 }));
    assert!(!window.told().contains(&MediaCommand::SaveFrame));
    window
}

impl Window<'_> {
    pub(super) fn sees(&mut self, id: &'static str) -> bool {
        self.cx.run_until_parked();
        self.cx.debug_bounds(id).is_some()
    }

    pub(super) fn press(&mut self, keys: &'static str) {
        press(self.cx, keys);
        self.cx.run_until_parked();
    }

    pub(super) fn click(&mut self, id: &'static str) {
        self.cx.run_until_parked();
        let centre = self.cx.debug_bounds(id).unwrap().center();
        self.cx.simulate_click(centre, Modifiers::default());
        self.cx.run_until_parked();
    }

    pub(super) fn say(&mut self, news: News) {
        let mut players = self.players.borrow_mut();
        players.last_mut().unwrap().news.try_send(news).unwrap();
        drop(players);
        self.cx.run_until_parked();
    }

    pub(super) fn told(&mut self) -> Vec<MediaCommand> {
        self.cx.run_until_parked();
        let players = self.players.borrow();
        std::mem::take(&mut *players.last().unwrap().told.lock().unwrap())
    }

    /// The worker gives the picture that is on screen.
    pub(super) fn give(&mut self) {
        assert_eq!(self.told(), [MediaCommand::SaveFrame]);
        self.say(News::Frame(Ok(Picture {
            size: [40, 30],
            has_alpha: false,
            section: Section::new(40 * 30 * 4).unwrap(),
        })));
    }

    pub(super) fn saved(&mut self) -> Vec<String> {
        self.cx.run_until_parked();
        std::mem::take(&mut self.saver.lock().unwrap().saved)
    }

    pub(super) fn fails(&self, kind: ErrorKind) {
        self.saver.lock().unwrap().ending = Some(Err(kind));
    }

    pub(super) fn choose_in_more(&mut self, id: &'static str) {
        self.click("more");
        self.click(id);
    }

    pub(super) fn says(&mut self, text: &str) -> bool {
        let said = announced(self.cx);
        said.iter().any(|(_, said)| said == text)
    }
}

/// FR-31/AC-1.
#[gpui::test]
fn the_frame_goes_beside_the_video_and_playback_goes_on(cx: &mut TestAppContext) {
    let mut window = open(cx);
    window.press("ctrl-shift-s");
    // Until it is saved, once is enough.
    window.click("save-frame");
    window.give();
    assert_eq!(window.saved(), ["Bay crossing 4.00 40x30 beside"]);
    assert_eq!(window.told(), []);
    assert_announced(window.cx, "Status", "Frame saved as Bay crossing 4.00.png");
    window.actions.lock().unwrap().take();
    window.click("file-notice-show");
    let done = window.actions.lock().unwrap().take();
    assert_eq!(done, ["show Bay crossing 4.00.png"]);

    // With the button too.
    window.click("save-frame");
    window.give();
    assert_eq!(window.saved().len(), 1);
}

#[gpui::test]
fn a_frame_that_cannot_be_saved_says_why(cx: &mut TestAppContext) {
    let mut window = open(cx);
    window.fails(ErrorKind::DiskFull);
    window.press("ctrl-shift-s");
    window.give();
    let text =
        "The frame of Bay crossing.mp4 couldn’t be saved. There isn’t enough space on the drive.";
    assert!(window.says(text));
    assert!(!window.sees("dialog-accept"));

    window.press("ctrl-shift-s");
    window.told();
    window.say(News::Frame(Err(Error::new(ErrorKind::Internal, "a test"))));
    assert!(window.sees("file-notice"));
    // The next one works.
    window.press("ctrl-shift-s");
    window.give();
    assert!(window.says("Frame saved as Bay crossing 4.00.png"));
}

/// P16/AC-3.
#[gpui::test]
fn without_permission_the_user_chooses_where_it_goes(cx: &mut TestAppContext) {
    let mut window = open(cx);
    window.fails(ErrorKind::NoPermission);
    window.press("ctrl-shift-s");
    window.give();
    assert_announced(window.cx, "Dialog", "Save frame");
    assert!(!window.sees("file-notice"));
    // The video waits, and it is the same frame.
    assert_eq!(window.told(), [MediaCommand::Pause]);
    window.saved();
    window.click("dialog-accept");
    assert_eq!(window.saved(), ["Bay crossing 4.00.png png 90 40x30 free"]);
    assert!(!window.sees("dialog-accept"));
    assert!(window.says("Frame saved as Bay crossing 4.00.png"));
    assert_eq!(window.told(), [MediaCommand::Play]);
    assert_eq!(
        window.cx.window_title().as_deref(),
        Some("Bay crossing.mp4 - Leview")
    );
}

/// Nobody can be asked where it goes, but the user has to know that it is nowhere.
#[gpui::test]
fn without_permission_and_with_another_file_on_screen_it_is_a_notice(cx: &mut TestAppContext) {
    let mut window = open(cx);
    let (sender, looked) = futures_channel::oneshot::channel();
    window.saver.lock().unwrap().looking = Some(looked);
    window.fails(ErrorKind::NoPermission);
    window.press("ctrl-shift-s");
    window.give();
    window.press("pagedown");
    let _ = sender.send(Ok(None));
    window.cx.run_until_parked();
    assert!(!window.sees("dialog-accept"));
    let text = "The frame of Bay crossing.mp4 couldn’t be saved. You don’t have permission.";
    assert!(window.says(text));
}

#[gpui::test]
fn the_file_that_it_replaced_and_is_still_there_is_told(cx: &mut TestAppContext) {
    let mut window = open(cx);
    window.choose_in_more("more-save-frame-as");
    window.give();
    window.saver.lock().unwrap().ending = Some(Ok(Saved::Done {
        leftover: Some(PathBuf::from(r"C:\Fotos\.old.leview-tmp")),
        is_exposed: false,
    }));
    window.click("dialog-accept");
    assert!(window.says(
        "Frame saved as Bay crossing 4.00.png. The file it replaced couldn’t be deleted and is still in the folder \
         as .old.leview-tmp."
    ));
    assert!(window.sees("file-notice-show"));
}

#[gpui::test]
fn save_frame_as_has_jpeg_and_the_size_of_the_video(cx: &mut TestAppContext) {
    let mut window = open(cx);
    window.press("space");
    window.told();
    window.choose_in_more("more-save-frame-as");
    window.give();
    for id in ["save-replace", "save-width", "save-webp", "save-quality"] {
        assert!(!window.sees(id), "{id}");
    }
    window.click("save-jpeg");
    assert!(window.sees("save-quality"));
    window.click("dialog-accept");
    assert_eq!(window.saved(), ["Bay crossing 4.00.jpg jpeg 90 40x30 free"]);
    assert_eq!(window.told(), [], "it was paused");

    // The name of another file is asked about, and leaving it does nothing.
    let there = ("Bay crossing 4.00.png", FileId::with_number(5));
    window.saver.lock().unwrap().there = vec![there];
    window.choose_in_more("more-save-frame-as");
    window.give();
    window.click("dialog-accept");
    assert_announced(window.cx, "Dialog", "That name is already in use");
    window.press("escape");
    window.press("escape");
    assert!(!window.sees("dialog-accept"));
    assert_eq!(window.saved(), [] as [String; 0]);
}

#[gpui::test]
fn in_a_narrow_window_it_is_in_more(cx: &mut TestAppContext) {
    let mut window = open(cx);
    window.cx.simulate_resize(size(px(520.0), px(560.0)));
    assert!(!window.sees("save-frame"));
    window.choose_in_more("more-save-frame");
    window.give();
    assert_eq!(window.saved().len(), 1);
}

#[gpui::test]
fn it_is_saved_although_the_user_goes_to_another_file(cx: &mut TestAppContext) {
    let mut window = open(cx);
    window.press("ctrl-shift-s");
    window.give();
    window.press("pagedown");
    assert_eq!(window.saved().len(), 1);
    // One that its player had not given yet ends with it, and the image has no frames.
    window.press("ctrl-shift-s");
    assert!(!window.sees("save-frame"));
    assert_eq!(window.saved(), [] as [String; 0]);
}

#[gpui::test]
fn the_more_menu_is_whole_in_every_narrow_window(cx: &mut TestAppContext) {
    let mut window = open_in(Language::Spanish, cx);
    for width in [MIN_SIZE.width, 440.0, 460.0, 480.0, 520.0, 560.0, 630.0] {
        window
            .cx
            .simulate_resize(size(px(width), px(MIN_SIZE.height)));
        window.click("more");
        assert_announced(window.cx, "MenuItem", "Guardar fotograma como imagen");
        let menu = window.cx.debug_bounds("menu").unwrap();
        assert!(
            menu.left() >= px(8.0) && menu.right() <= px(width - 8.0),
            "{menu:?} in {width}"
        );
        assert!(menu.bottom() <= px(MIN_SIZE.height - 8.0), "{menu:?}");
        for id in ["more-save-frame", "more-copy", "more-open", "more-settings"] {
            let line = window.cx.debug_bounds(id).unwrap();
            assert!(
                line.left() > menu.left()
                    && line.right() < menu.right()
                    && line.bottom() < menu.bottom(),
                "{id}: {line:?} in {menu:?}"
            );
        }
        window.press("escape");
    }
}
