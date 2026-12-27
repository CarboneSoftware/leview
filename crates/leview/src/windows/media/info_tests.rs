//! The information panel in the three views, with files that do not exist.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{
    Bounds, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, TestAppContext,
    VisualTestContext, point, px, size,
};
use leview_core::facts::{Capture, Group, Location, MediaFacts, PhotoFacts, PhotoFields, SongTags};
use leview_core::ipc::{MediaCommand, MediaEvent, MediaInfo, PlayState, VideoInfo};

use super::*;
use crate::i18n::Language;
use crate::info::source::Media;
use crate::info::source::testing::FakeFacts;
use crate::opening::testing::{FakeFolder, FakeWorker, Fakes, use_fake_files};
use crate::ui::testing::{announced, assert_announced, can_press, focused, press};
use crate::viewer::image::testing::{Shared, answer_openings};

struct Panel<'a> {
    images: Shared,
    folder: Arc<Mutex<FakeFolder>>,
    facts: Arc<Mutex<FakeFacts>>,
    players: Rc<RefCell<Vec<FakeWorker>>>,
    cx: &'a mut VisualTestContext,
}

/// Opens the first of these files, which are those of its folder.
fn open<'a>(names: &[&'static str], cx: &'a mut TestAppContext) -> Panel<'a> {
    let Fakes {
        images,
        folder,
        players,
        facts,
        ..
    } = cx.update(|cx| {
        app::init(Language::English, cx);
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
    Panel {
        images,
        folder,
        facts,
        players,
        cx,
    }
}

fn photo() -> PhotoFacts {
    let mut photo = PhotoFacts {
        fields: PhotoFields {
            capture: Capture {
                camera: Some("Aurora X100".to_owned()),
                ..Capture::default()
            },
            location: Location::new(-40.6512, -71.4087),
        },
        ..PhotoFacts::default()
    };
    photo.all.add(Group::Exif, "Artist", "Ana Ñandú");
    photo
}

impl Panel<'_> {
    fn facts<T>(&self, change: impl FnOnce(&mut FakeFacts) -> T) -> T {
        change(&mut self.facts.lock().unwrap())
    }

    fn bounds(&mut self, id: &'static str) -> Option<Bounds<Pixels>> {
        self.cx.run_until_parked();
        self.cx.debug_bounds(id)
    }

    fn sees(&mut self, id: &'static str) -> bool {
        self.bounds(id).is_some()
    }

    fn press(&mut self, keys: &'static str) {
        press(self.cx, keys);
        self.cx.run_until_parked();
    }

    fn click(&mut self, id: &'static str) {
        let centre = self.bounds(id).unwrap().center();
        self.cx.simulate_click(centre, Modifiers::default());
        self.cx.run_until_parked();
    }

    fn wait(&mut self, milliseconds: u64) {
        let time = Duration::from_millis(milliseconds);
        self.cx.executor().advance_clock(time);
        self.cx.run_until_parked();
    }

    /// What the panel says, by the names of the details.
    fn details(&mut self) -> Vec<String> {
        let mut said = announced(self.cx);
        said.retain(|(role, _)| role == "ListItem");
        said.into_iter().map(|(_, said)| said).collect()
    }

    fn says(&mut self, detail: &str) -> bool {
        self.details().iter().any(|said| said == detail)
    }

    fn copied(&mut self) -> Option<String> {
        self.cx.read_from_clipboard()?.text()
    }

    /// Where the value of a detail starts.
    fn value(&mut self, id: &'static str) -> Point<Pixels> {
        let row = self.bounds(id).unwrap();
        point(row.left() + px(112.0 + 12.0), row.top() + px(10.0))
    }

    fn pointer_down(&mut self, position: Point<Pixels>, click_count: usize) {
        self.cx.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count,
            ..Default::default()
        });
    }

    fn pointer_up(&mut self, position: Point<Pixels>, click_count: usize) {
        self.cx.simulate_event(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count,
            ..Default::default()
        });
        self.cx.run_until_parked();
    }

    fn event(&mut self, event: MediaEvent) {
        let news = News::Event(event);
        let mut players = self.players.borrow_mut();
        players.last_mut().unwrap().news.try_send(news).unwrap();
        drop(players);
        self.cx.run_until_parked();
    }

    fn told(&mut self) -> Vec<MediaCommand> {
        self.cx.run_until_parked();
        let players = self.players.borrow();
        std::mem::take(&mut *players.last().unwrap().told.lock().unwrap())
    }

    fn play_video(&mut self) {
        let video = VideoInfo {
            width: 1920,
            height: 1080,
            rotation: 0,
            fps: Some(60.0),
        };
        self.event(MediaEvent::Loaded(MediaInfo {
            duration_ms: Some(60_000),
            video: Some(video),
            tracks: Vec::new(),
        }));
        self.event(MediaEvent::FirstFrame);
        self.event(MediaEvent::State(PlayState {
            paused: false,
            ended: false,
            buffering: false,
        }));
        self.told();
    }
}

#[gpui::test]
fn i_and_the_button_show_and_hide_the_details_of_an_image(cx: &mut TestAppContext) {
    let mut panel = open(&["4000x3000.png"], cx);
    assert!(!panel.sees("info-panel"));
    assert_eq!(panel.facts(|facts| facts.asked.len()), 0);

    panel.facts(|facts| facts.photos.insert("4000x3000.png", photo()));
    panel.press("i");
    for detail in [
        "Name: 4000x3000.png",
        r"Folder: C:\Fotos",
        "Size on disk: 4.8 MB",
        "Dimensions: 4,000 × 3,000 px",
        "Format: PNG",
        "Colour depth: 32 bits",
        "Camera: Aurora X100",
        "Coordinates: -40.6512, -71.4087",
    ] {
        assert!(panel.says(detail), "{detail} in {:?}", panel.details());
    }
    assert_announced(panel.cx, "Complementary", "Information");
    assert_announced(panel.cx, "Heading", "Photo");
    assert_eq!(panel.bounds("info-panel").unwrap().size.width, px(320.0));

    panel.click("info");
    assert!(!panel.sees("info-panel"));
    panel.click("info");
    assert!(panel.sees("info-panel"));
    // The keys go on being those of the view.
    panel.press("i");
    assert!(!panel.sees("info-panel"));
    panel.press("i");
    panel.click("info-close");
    assert!(!panel.sees("info-panel"));
    panel.press("i");
    assert!(panel.sees("info-panel"));
}

#[gpui::test]
fn the_panel_does_not_wait_for_the_details(cx: &mut TestAppContext) {
    let mut panel = open(&["4000x3000.png"], cx);
    panel.facts(|facts| facts.hold = true);
    panel.press("i");
    assert_eq!(
        panel.details(),
        [r"Folder: C:\Fotos", "Name: 4000x3000.png"]
    );
    panel.facts(FakeFacts::let_go);
    assert!(panel.says("Size on disk: 4.8 MB"));
}

#[gpui::test]
fn it_stays_open_and_follows_the_file(cx: &mut TestAppContext) {
    let mut panel = open(&["400x300.png", "200x100.png", "damaged.png", "a.mp4"], cx);
    panel.press("i");
    panel.facts(|facts| facts.hold = true);
    panel.press("right");
    // For a moment those of the file before it stay, so that nothing blinks.
    assert!(panel.says("Dimensions: 400 × 300 px"));
    panel.wait(200);
    assert_eq!(panel.details(), [r"Folder: C:\Fotos", "Name: 200x100.png"]);
    panel.facts(FakeFacts::let_go);
    assert!(panel.says("Dimensions: 200 × 100 px"));

    // One that cannot be opened has only what the disk says.
    panel.press("right");
    assert!(panel.sees("file-error") && panel.says("Name: damaged.png"));
    assert!(panel.says("Size on disk: 4.8 MB"));
    assert!(!panel.details().iter().any(|said| said.starts_with("Dim")));

    let facts = MediaFacts {
        duration_ms: Some(62_000),
        ..MediaFacts::default()
    };
    let media = Media {
        facts,
        ..Media::default()
    };
    panel.facts(|facts| facts.media.insert("a.mp4", media));
    panel.press("right");
    assert!(panel.sees("video") && panel.says("Name: a.mp4"));
    assert!(panel.says("Duration: 1:02"));
    panel.press("pageup pageup pageup");
    assert!(panel.says("Dimensions: 400 × 300 px"));
}

#[gpui::test]
fn what_is_said_of_two_files_is_never_mixed(cx: &mut TestAppContext) {
    let mut panel = open(&["400x300.png", "200x100.png"], cx);
    panel.images.lock().unwrap().hold_opening = true;
    panel.press("right");
    // The next one is on its way, and the one before it is still on screen.
    panel.press("i");
    assert_announced(panel.cx, "Image", "400x300.png");
    assert!(panel.says("Name: 200x100.png") && panel.says("Size on disk: 4.8 MB"));
    assert!(!panel.details().iter().any(|said| said.starts_with("Dim")));
    answer_openings(&panel.images);
    assert_announced(panel.cx, "Image", "200x100.png");
    assert!(panel.says("Dimensions: 200 × 100 px"));

    // Until it is known which one is next, it is still about the one on screen.
    panel.press("i");
    panel.folder.lock().unwrap().hold = true;
    panel.press("left i");
    assert!(panel.says("Name: 200x100.png") && panel.says("Dimensions: 200 × 100 px"));
    panel.folder.lock().unwrap().let_go();
    panel.cx.run_until_parked();
    assert!(!panel.says("Name: 400x300.png"));
    answer_openings(&panel.images);
    assert!(panel.says("Name: 400x300.png") && panel.says("Dimensions: 400 × 300 px"));
}

#[gpui::test]
fn a_marked_value_leaves_the_view_its_keys(cx: &mut TestAppContext) {
    let mut panel = open(&["400x300.png", "200x100.png", "a.mp4"], cx);
    panel.press("i");
    let mark = |panel: &mut Panel| {
        let folder = panel.value("info-folder");
        for count in 1..=3 {
            panel.pointer_down(folder, count);
            panel.pointer_up(folder, count);
        }
    };
    mark(&mut panel);
    panel.press("right");
    assert_announced(panel.cx, "Image", "200x100.png");
    panel.press("left");
    assert_announced(panel.cx, "Image", "400x300.png");
    panel.press("ctrl-c");
    assert_eq!(panel.copied().as_deref(), Some(r"C:\Fotos"));

    panel.press("pagedown pagedown");
    panel.play_video();
    mark(&mut panel);
    panel.press("space");
    assert_eq!(panel.told(), [MediaCommand::Pause]);
    panel.press("right");
    let told = panel.told();
    assert!(
        matches!(told[..], [MediaCommand::Seek { ms: 5_000, .. }]),
        "{told:?}"
    );
    // Those that go to another detail or mark the value are its own.
    panel.press("shift-left ctrl-c");
    assert_eq!(panel.copied().as_deref(), Some(r"C:\Foto"));
    panel.press("up");
    assert_eq!(focused(panel.cx), "Name: a.mp4");
    assert_eq!(panel.told(), []);
}

#[gpui::test]
fn the_image_has_the_place_that_the_panel_leaves(cx: &mut TestAppContext) {
    let mut panel = open(&["4000x3000.png", "3000x3000.png"], cx);
    let scale = panel.cx.update(|window, _| window.scale_factor());
    panel.press("i");
    assert_eq!(panel.bounds("image").unwrap().right(), px(680.0));
    let drawn = panel.images.lock().unwrap().rendered.last().unwrap().out;
    assert_eq!(drawn[0], (680.0 * scale) as u32);
    panel.press("right");
    let fit = *panel.images.lock().unwrap().opened.last().unwrap();
    assert_eq!(fit[0], (680.0 * scale) as u32);

    // In a narrow window it is over it.
    panel.cx.simulate_resize(size(px(600.0), px(600.0)));
    assert_eq!(panel.bounds("image").unwrap().right(), px(600.0));
    let place = panel.bounds("info-panel").unwrap();
    assert_eq!(place.right(), px(600.0));
    assert!(place.top() > px(0.0) && place.bottom() < px(600.0));
}

#[gpui::test]
fn full_screen_shows_only_the_file(cx: &mut TestAppContext) {
    let mut panel = open(&["4000x3000.png"], cx);
    panel.press("i f11");
    assert!(panel.sees("image") && !panel.sees("info-panel"));
    // What nobody would see does not change.
    panel.press("i");
    panel.press("escape");
    assert!(panel.sees("info-panel"));
}

#[gpui::test]
fn a_file_that_is_not_there_has_no_information(cx: &mut TestAppContext) {
    let mut panel = open(&["not_found.png"], cx);
    assert!(panel.sees("file-error"));
    assert!(!can_press(panel.cx, "Information"));
    panel.press("i");
    assert!(!panel.sees("info-panel"));
}

#[gpui::test]
fn the_map_opens_only_if_it_is_asked_for(cx: &mut TestAppContext) {
    let mut panel = open(&["400x300.png", "200x100.png"], cx);
    panel.facts(|facts| facts.photos.insert("400x300.png", photo()));
    panel.press("i");
    panel.press("down down end");
    panel.wait(60_000);
    assert_eq!(panel.facts(|facts| facts.opened.len()), 0);

    assert_announced(panel.cx, "Link", "See on a map");
    panel.click("info-map");
    let page = "https://www.openstreetmap.org/?mlat=-40.651200&mlon=-71.408700\
                #map=16/-40.651200/-71.408700";
    assert_eq!(panel.facts(|facts| facts.opened.clone()), [page]);
    panel.press("pagedown");
    assert!(panel.says("Name: 200x100.png") && !panel.sees("info-map"));
}

#[gpui::test]
fn everything_else_is_seen_when_it_is_asked_for(cx: &mut TestAppContext) {
    let mut panel = open(&["400x300.png", "200x100.png"], cx);
    panel.facts(|facts| {
        for name in ["400x300.png", "200x100.png"] {
            facts.photos.insert(name, photo());
        }
    });
    panel.press("i");
    assert_announced(panel.cx, "Button", "All metadata");
    assert!(!panel.says("Artist: Ana Ñandú"));
    panel.click("info-all");
    assert!(panel.says("Artist: Ana Ñandú"));
    // It stays for the next file.
    panel.press("pagedown");
    assert!(panel.says("Name: 200x100.png") && panel.says("Artist: Ana Ñandú"));
    panel.click("info-all");
    assert!(!panel.says("Artist: Ana Ñandú"));
}

#[gpui::test]
fn a_value_is_marked_and_copied_with_the_pointer(cx: &mut TestAppContext) {
    let mut panel = open(&["400x300.png"], cx);
    panel.press("i");
    // One click marks nothing, so all of it is copied.
    let start = panel.value("info-folder");
    panel.pointer_down(start, 1);
    panel.pointer_up(start, 1);
    panel.press("ctrl-c");
    assert_eq!(panel.copied().as_deref(), Some(r"C:\Fotos"));

    // Dragging goes on out of the text.
    panel.pointer_down(start, 1);
    panel.cx.run_until_parked();
    let end = point(start.x + px(900.0), start.y);
    let left = Some(MouseButton::Left);
    panel
        .cx
        .simulate_mouse_move(end, left, Modifiers::default());
    panel.cx.run_until_parked();
    let middle = point(start.x + px(16.0), start.y);
    panel
        .cx
        .simulate_mouse_move(middle, left, Modifiers::default());
    panel.pointer_up(middle, 1);
    panel.press("ctrl-c");
    let copied = panel.copied().unwrap();
    assert!(!copied.is_empty() && copied.len() < 8, "{copied}");
    assert!(r"C:\Fotos".starts_with(&copied), "{copied}");
    // Letting go is the end of it.
    panel
        .cx
        .simulate_mouse_move(end, None, Modifiers::default());
    panel.press("ctrl-c");
    assert_eq!(panel.copied(), Some(copied));

    let word = panel.value("info-dimensions") + point(px(4.0), px(0.0));
    for count in [1, 2] {
        panel.pointer_down(word, count);
        panel.pointer_up(word, count);
    }
    panel.press("ctrl-c");
    assert_eq!(panel.copied().as_deref(), Some("400"));
}

#[gpui::test]
fn a_value_is_copied_from_its_menu(cx: &mut TestAppContext) {
    let mut panel = open(&["400x300.png"], cx);
    panel.press("i");
    let ask = |panel: &mut Panel| {
        let at = panel.value("info-size");
        let right = MouseButton::Right;
        panel
            .cx
            .simulate_mouse_down(at, right, Modifiers::default());
        panel.cx.simulate_mouse_up(at, right, Modifiers::default());
        panel.cx.run_until_parked();
    };
    ask(&mut panel);
    assert_announced(panel.cx, "Menu", "Selection");
    panel.press("escape");
    assert!(!panel.sees("menu") && panel.sees("info-panel"));
    ask(&mut panel);
    panel.click("info-copy");
    assert!(!panel.sees("menu"));
    assert_eq!(panel.copied().as_deref(), Some("4.8 MB"));
    ask(&mut panel);
    panel.click("image");
    assert!(!panel.sees("menu"));
}

#[gpui::test]
fn the_keyboard_goes_through_the_details_and_copies_them(cx: &mut TestAppContext) {
    let mut panel = open(&["400x300.png"], cx);
    panel.facts(|facts| facts.photos.insert("400x300.png", photo()));
    panel.press("i");
    let mut stops = Vec::new();
    while stops.last().map(String::as_str) != Some("All metadata") {
        panel.press("tab");
        stops.push(focused(panel.cx));
        assert!(panel.sees("focus-ring"), "{stops:?}");
        assert!(stops.len() < 30, "{stops:?}");
    }
    let end = [
        "Close panel",
        "Name: 400x300.png",
        "See on a map",
        "All metadata",
    ];
    assert!(stops.ends_with(&end.map(str::to_owned)), "{stops:?}");

    panel.press("enter");
    assert!(panel.says("Artist: Ana Ñandú"));
    panel.press("shift-tab shift-tab down");
    assert_eq!(focused(panel.cx), r"Folder: C:\Fotos");
    panel.press("ctrl-c");
    assert_eq!(panel.copied().as_deref(), Some(r"C:\Fotos"));
    panel.press("shift-left shift-left ctrl-c");
    assert_eq!(panel.copied().as_deref(), Some(r"C:\Fot"));
    panel.press("ctrl-a ctrl-c");
    assert_eq!(panel.copied().as_deref(), Some(r"C:\Fotos"));
    // The last one, and there is no other after it.
    panel.press("end down");
    assert_eq!(focused(panel.cx), "Artist: Ana Ñandú");
    panel.press("home");
    assert_eq!(focused(panel.cx), "Name: 400x300.png");

    // When the panel closes, the keys are again those of the view.
    panel.press("i");
    assert!(!panel.sees("info-panel"));
    panel.press("i");
    assert!(panel.sees("info-panel"));
}

#[gpui::test]
fn endless_details_stay_in_their_place(cx: &mut TestAppContext) {
    let mut panel = open(&["400x300.png"], cx);
    let mut photo = photo();
    let long = "sin\nfin\u{202E}".repeat(2_000) + &"W".repeat(5_000);
    photo.fields.capture.lens = leview_core::facts::value(&long);
    while photo.all.add(Group::Xmp, &long, &long) && photo.all.list().len() < 100 {}
    for _ in 0..1_000 {
        photo.all.add(Group::File, "More", "text");
    }
    let count = photo.all.list().len();
    panel.facts(|facts| facts.photos.insert("400x300.png", photo));
    panel.press("i");
    let place = panel.bounds("info-panel").unwrap();
    let lens = panel.bounds("info-lens").unwrap();
    assert!(lens.left() > place.left() && lens.right() < place.right());
    assert!(lens.size.height > px(1_000.0));

    // The last one is reached at once, and nothing in between has to be drawn.
    let last = panel.value("info-folder");
    panel.pointer_down(last, 1);
    panel.pointer_up(last, 1);
    panel.press("end");
    // The coordinates, because the rest is closed.
    assert!(focused(panel.cx).starts_with("Coordinates"));
    panel.click("info-all");
    panel.press("tab");
    let last = panel.value("info-coordinates");
    panel.pointer_down(last, 1);
    panel.pointer_up(last, 1);
    panel.press("end");
    assert_eq!(focused(panel.cx), "More: text");
    let id: &'static str = Box::leak(format!("info-all-{count}").into_boxed_str());
    let end = panel.bounds(id).unwrap();
    assert!(end.bottom() <= place.bottom() && end.top() > place.top());
}

#[gpui::test]
fn a_video_goes_on_playing_beside_the_panel(cx: &mut TestAppContext) {
    let mut panel = open(&["a.mp4"], cx);
    panel.play_video();
    panel.press("i");
    assert!(panel.sees("info-panel"));
    assert_eq!(panel.told(), []);
    assert_eq!(panel.players.borrow().len(), 1);
    assert_eq!(panel.bounds("video").unwrap().right(), px(680.0));

    // The controls hide, and the panel stays.
    panel.wait(3_000);
    assert!(panel.sees("info-panel") && panel.says("Name: a.mp4"));
    let is_hidden = panel.cx.update(|window, cx| {
        let media = window.root::<MediaWindow>().flatten().unwrap();
        media
            .read(cx)
            .player()
            .unwrap()
            .read(cx)
            .are_controls_hidden()
    });
    assert!(is_hidden);
    // The keys of a detail are not those of the volume.
    let name = panel.value("info-name");
    panel.pointer_down(name, 1);
    panel.pointer_up(name, 1);
    panel.press("down");
    assert_eq!(panel.told(), []);
    panel.press("i");
    assert!(!panel.sees("info-panel"));
    panel.press("space");
    assert_eq!(panel.told(), [MediaCommand::Pause]);
    assert_eq!(panel.bounds("video").unwrap().right(), px(1000.0));
}

#[gpui::test]
fn a_song_has_one_panel_at_a_time(cx: &mut TestAppContext) {
    let mut panel = open(&["1.mp3", "2.mp3"], cx);
    let song = |title: &str| {
        let song = SongTags {
            title: Some(title.to_owned()),
            ..SongTags::default()
        };
        let facts = MediaFacts {
            song,
            ..MediaFacts::default()
        };
        Media {
            facts,
            ..Media::default()
        }
    };
    panel.facts(|facts| {
        facts.media.insert("1.mp3", song("Marea baja"));
        facts.media.insert("2.mp3", song("Marea alta"));
    });
    panel.click("show-queue");
    assert!(panel.sees("queue"));
    panel.press("i");
    assert!(panel.sees("info-panel") && !panel.sees("queue"));
    assert!(panel.says("Title: Marea baja"));
    assert_eq!(panel.bounds("no-cover").unwrap().size.width, px(208.0));
    panel.press("pagedown");
    assert!(panel.says("Name: 2.mp3") && panel.says("Title: Marea alta"));

    panel.click("show-queue");
    assert!(panel.sees("queue") && !panel.sees("info-panel"));
    panel.click("info");
    assert!(panel.sees("info-panel") && !panel.sees("queue"));
    panel.click("info-close");
    assert!(!panel.sees("info-panel") && !panel.sees("queue"));
    assert_eq!(panel.bounds("no-cover").unwrap().size.width, px(288.0));
}
