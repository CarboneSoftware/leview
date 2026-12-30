//! A music window whose songs, tags and players do not exist.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Duration;

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use leview_core::ipc::{MediaCommand, MediaEvent, MediaInfo, PlayState, WidePath};

use super::*;
use crate::app;
use crate::i18n::Language;
use crate::media_worker::News;
use crate::opening::Opening;
use crate::opening::testing::{FakeFolder, FakeTags, FakeWorker, Fakes, use_fake_files};
use crate::ui::testing::{
    accessibility_tree, assert_announced, assert_tooltip, can_press, focused, press,
};
use crate::windows::media::MediaWindow;

mod trim;

const TWELVE: [&str; 12] = [
    "1.mp3", "2.mp3", "3.mp3", "4.mp3", "5.mp3", "6.mp3", "7.mp3", "8.mp3", "9.mp3", "10.mp3",
    "11.mp3", "12.mp3",
];
const SONG_MS: u64 = 200_000;

/// FR-45/AC-3.
#[gpui::test]
fn the_tooltips_of_a_song_say_its_keys(cx: &mut TestAppContext) {
    let mut music = open("2.mp3", &["1.mp3", "2.mp3", "3.mp3"], cx);
    music.sounds();
    for (id, name, keys) in [
        ("previous", "Previous", "Page Up"),
        ("next", "Next", "Page Down"),
        ("play", "Pause", "Space"),
        ("mute", "Mute", "M"),
        ("volume", "Volume", "Up / Down"),
        ("info", "Information", "I"),
        ("edit", "Edit", "E"),
        ("copy", "Copy", "Ctrl+C"),
        ("delete", "Delete", "Delete"),
    ] {
        assert_tooltip(music.cx, id, name, keys);
    }
    let rail = music.cx.debug_bounds("timeline").unwrap().center();
    music
        .cx
        .simulate_mouse_move(rail, None, Modifiers::default());
    music.cx.run_until_parked();
    let keys = "slider keys: Left / Right";
    assert!(music.cx.debug_bounds(keys).is_some());
}

struct Music<'a> {
    tags: Arc<Mutex<FakeTags>>,
    folder: Arc<Mutex<FakeFolder>>,
    players: Rc<RefCell<Vec<FakeWorker>>>,
    /// How many files the last player was told to open.
    loads: u64,
    /// The last one of them.
    song: String,
    told: Vec<MediaCommand>,
    cx: &'a mut VisualTestContext,
}

/// Opens a song of a folder with these ones.
fn open<'a>(song: &str, folder: &[&'static str], cx: &'a mut TestAppContext) -> Music<'a> {
    open_with(
        song,
        &[],
        |fakes| fakes.folder.lock().unwrap().names = folder.to_vec(),
        cx,
    )
}

/// `songs` are those that are opened together, if there are several.
fn open_with<'a>(
    first: &str,
    songs: &[&str],
    prepare: impl FnOnce(&Fakes),
    cx: &'a mut TestAppContext,
) -> Music<'a> {
    open_in(Language::English, first, songs, prepare, cx)
}

fn open_in<'a>(
    language: Language,
    first: &str,
    songs: &[&str],
    prepare: impl FnOnce(&Fakes),
    cx: &'a mut TestAppContext,
) -> Music<'a> {
    let fakes = cx.update(|cx| {
        app::init(language, cx);
        use_fake_files(cx)
    });
    prepare(&fakes);
    let path = |name: &str| PathBuf::from(r"C:\Music").join(name);
    let file = Opening {
        songs: songs.iter().map(|name| path(name)).collect(),
        ..Opening::from(path(first))
    };
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut media = MediaWindow::new(window, cx);
        media.show(file, window, cx);
        media
    });
    cx.simulate_accessibility_activation();
    cx.simulate_resize(size(px(1000.0), px(696.0)));
    let mut music = Music {
        tags: fakes.tags,
        folder: fakes.folder,
        players: fakes.players,
        loads: 0,
        song: String::new(),
        told: Vec::new(),
        cx,
    };
    music.listen();
    music
}

impl Music<'_> {
    /// Takes note of what the last player was told.
    fn listen(&mut self) {
        self.cx.run_until_parked();
        let players = self.players.borrow();
        let told = std::mem::take(&mut *players.last().unwrap().told.lock().unwrap());
        for command in told {
            if let MediaCommand::Load { path, .. } = &command {
                self.loads += 1;
                self.song = name(path);
            }
            self.told.push(command);
        }
    }

    fn say(&mut self, news: News) {
        let sent = self
            .players
            .borrow_mut()
            .last_mut()
            .unwrap()
            .news
            .try_send(news);
        sent.unwrap();
        self.listen();
    }

    fn event(&mut self, event: MediaEvent) {
        self.say(News::Event(event));
    }

    /// The song that was asked for is open and plays.
    fn sounds(&mut self) {
        self.sounds_for(Some(SONG_MS));
    }

    fn sounds_for(&mut self, duration_ms: Option<u64>) {
        self.say(News::Opening(self.loads));
        self.event(MediaEvent::Loaded(MediaInfo {
            duration_ms,
            ..MediaInfo::default()
        }));
        self.event(MediaEvent::State(PlayState::default()));
    }

    fn is_refused(&mut self) {
        self.say(News::Opening(self.loads));
        self.say(News::Refused(Error::new(ErrorKind::Damaged, "a test")));
    }

    fn is_at(&mut self, ms: u64) {
        self.event(MediaEvent::Time { ms });
    }

    /// It plays from the beginning to the end.
    fn plays_whole(&mut self) {
        self.sounds();
        self.is_at(SONG_MS);
        self.ends();
    }

    fn ends(&mut self) {
        self.event(MediaEvent::State(PlayState {
            ended: true,
            ..PlayState::default()
        }));
    }

    /// The song that plays, which the last player was told, the title says and the queue has.
    #[track_caller]
    fn plays(&mut self, name: &str) {
        self.listen();
        assert_eq!(self.song, name);
        let title = self.cx.window_title().unwrap_or_default();
        assert_eq!(title, format!("{name} - Leview"));
    }

    fn told(&mut self) -> Vec<MediaCommand> {
        self.listen();
        std::mem::take(&mut self.told)
    }

    fn wait(&mut self, milliseconds: u64) {
        self.cx.run_until_parked();
        self.cx
            .executor()
            .advance_clock(Duration::from_millis(milliseconds));
        self.cx.run_until_parked();
    }

    fn sees(&mut self, id: &'static str) -> bool {
        self.cx.run_until_parked();
        self.cx.debug_bounds(id).is_some()
    }

    fn click(&mut self, id: &'static str) {
        self.cx.run_until_parked();
        let centre = self.cx.debug_bounds(id).unwrap().center();
        self.cx.simulate_click(centre, Modifiers::default());
        self.listen();
    }

    /// Name, value and description of the rows on screen, in order.
    fn rows(&mut self) -> Vec<[String; 3]> {
        let tree = accessibility_tree(self.cx);
        let mut rows: Vec<_> = tree["nodes"]
            .as_object()
            .unwrap()
            .values()
            .filter_map(|node| {
                let aria = &node["aria"];
                let place = aria["position_in_set"].as_u64()?;
                let text = |field: &str| aria[field].as_str().unwrap_or_default().to_owned();
                Some((place, [text("label"), text("value"), text("description")]))
            })
            .collect();
        rows.sort();
        rows.into_iter().map(|(_, row)| row).collect()
    }
}

fn name(path: &WidePath) -> String {
    let path = PathBuf::from(path.clone());
    path.file_name().unwrap().to_str().unwrap().to_owned()
}

fn tags(title: &str) -> SongInfo {
    SongInfo {
        title: Some(title.to_owned()),
        artist: Some("Los Faroles".to_owned()),
        album: Some("Costa sur".to_owned()),
        duration_ms: Some(185_000),
        cover: Some([432, 432]),
    }
}

#[gpui::test]
fn a_song_plays_before_its_folder_is_known_and_the_next_one_follows(cx: &mut TestAppContext) {
    let mut music = open_with(
        "4.mp3",
        &[],
        |fakes| {
            let mut folder = fakes.folder.lock().unwrap();
            folder.names = [&["cover.png"], &TWELVE[..], &["film.mp4"]].concat();
            folder.hold = true;
        },
        cx,
    );
    music.plays("4.mp3");
    let MediaCommand::Load { paused, video, .. } = music.told().pop().unwrap() else {
        panic!("it was told to do something else")
    };
    assert!(!paused && !video);
    music.sounds();
    assert!(can_press(music.cx, "Pause"));
    assert!(!can_press(music.cx, "Next"), "the folder is not known");

    music.folder.lock().unwrap().let_go();
    assert!(can_press(music.cx, "Next"));
    music.is_at(SONG_MS);
    music.ends();
    music.plays("5.mp3");
    // Its position is not that of the one before it.
    music.sounds();
    assert_announced(music.cx, "Label", "Elapsed time: 0:00");
}

#[gpui::test]
fn next_and_previous_go_through_the_queue(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &TWELVE, cx);
    music.sounds();
    press(music.cx, "pagedown");
    music.plays("2.mp3");
    music.sounds();
    music.click("next");
    music.plays("3.mp3");
    music.sounds();
    // In its first moments, the one before it.
    music.is_at(2_900);
    music.click("previous");
    music.plays("2.mp3");
    music.sounds();
    music.is_at(3_000);
    music.told();
    press(music.cx, "pageup");
    music.plays("2.mp3");
    assert_eq!(music.told(), [MediaCommand::Seek { ms: 0, exact: true }]);
    // Before the first one there is nothing, so it starts again.
    music.say(News::Arrived);
    music.click("previous");
    music.sounds();
    music.is_at(100);
    music.told();
    music.click("previous");
    assert_eq!(music.told(), [MediaCommand::Seek { ms: 0, exact: true }]);
}

#[gpui::test]
fn the_end_of_the_queue_depends_on_repeat(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &["1.mp3", "2.mp3"], cx);
    music.sounds();
    music.click("next");
    music.told();
    music.plays_whole();
    assert_eq!(music.told(), [], "it stops");
    assert!(can_press(music.cx, "Play again"));
    assert!(!can_press(music.cx, "Next"));
    assert_announced(music.cx, "Label", "Elapsed time: 3:20");

    assert!(can_press(music.cx, "Repeat off"));
    music.click("repeat");
    assert!(can_press(music.cx, "Repeat all"));
    assert!(can_press(music.cx, "Next"), "it goes round");
    press(music.cx, "space");
    assert_eq!(music.told(), [MediaCommand::Play]);
    music.event(MediaEvent::State(PlayState::default()));
    music.is_at(SONG_MS);
    music.ends();
    music.plays("1.mp3");

    music.click("repeat");
    assert!(can_press(music.cx, "Repeat this song"));
    let before = music.loads;
    music.plays_whole();
    music.plays("1.mp3");
    music.plays_whole();
    music.plays("1.mp3");
    assert_eq!(music.loads, before + 2);
    // The user can still go to another one.
    music.sounds();
    music.click("next");
    music.plays("2.mp3");
    music.click("repeat");
    assert!(can_press(music.cx, "Repeat off"));
}

#[gpui::test]
fn shuffle_plays_every_song_once(cx: &mut TestAppContext) {
    let mut music = open("4.mp3", &TWELVE, cx);
    music.click("shuffle");
    let mut played = vec![music.song.clone()];
    for _ in 1..TWELVE.len() {
        music.plays_whole();
        played.push(music.song.clone());
    }
    let different: BTreeSet<_> = played.iter().collect();
    assert_eq!(different.len(), TWELVE.len(), "{played:?}");
    let loads = music.loads;
    music.plays_whole();
    assert_eq!(music.loads, loads, "the round has ended");
    // Without it, the queue is again that of the folder.
    let last = played.pop().unwrap();
    music.click("shuffle");
    let place = TWELVE.iter().position(|name| *name == last).unwrap();
    assert_eq!(can_press(music.cx, "Next"), place + 1 < TWELVE.len());
}

#[gpui::test]
fn a_song_that_cannot_be_played_is_skipped_and_told(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &["1.mp3", "2.mp3", "3.mp3", "4.mp3", "5.mp3"], cx);
    music.plays_whole();
    music.is_refused();
    music.plays("3.mp3");
    let one = "2 can’t be played, so it was skipped";
    assert_announced(music.cx, "Status", one);
    music.sounds();
    assert_announced(music.cx, "Status", one);
    music.click("notice-dismiss");
    assert!(!music.sees("notice"));

    // Two in a row, one of them with something that ends the process.
    music.is_at(SONG_MS);
    music.ends();
    music.told();
    music.say(News::Failed(Error::new(ErrorKind::Internal, "a test")));
    assert_eq!(music.players.borrow().len(), 2, "there is another player");
    assert_eq!(music.song, "5.mp3");
    // It starts with the volume that the window had.
    assert!(matches!(
        music.told()[..],
        [MediaCommand::Volume { .. }, MediaCommand::Load { .. }]
    ));
    music.loads = 1;
    music.is_refused();
    assert_announced(
        music.cx,
        "Status",
        "2 songs can’t be played, so they were skipped",
    );
    assert!(
        !can_press(music.cx, "Play"),
        "there is nothing else after it"
    );
    // The ones that failed are passed over.
    music.click("previous");
    music.plays("3.mp3");
    music.sounds();
    assert!(!music.sees("notice"));
    assert!(!can_press(music.cx, "Next"));
}

#[gpui::test]
fn a_queue_where_nothing_plays_says_so_and_stops(cx: &mut TestAppContext) {
    let mut music = open_with(
        "broken.mp3",
        &[],
        |fakes| {
            let mut folder = fakes.folder.lock().unwrap();
            folder.names = vec!["broken.mp3", "2.mp3", "3.mp3"];
            folder.hold = true;
        },
        cx,
    );
    // The first one is known to be broken before mpv sees it, and it waits for the others.
    assert_eq!(music.loads, 0);
    music.folder.lock().unwrap().let_go();
    music.plays("2.mp3");
    music.click("repeat");
    assert!(music.sees("timeline-pending"));
    for _ in 0..2 {
        music.is_refused();
    }
    assert!(!music.sees("timeline-pending"), "nothing is opening");
    assert_eq!(music.loads, 2, "it does not go round for ever");
    assert_announced(music.cx, "Status", "None of these songs can be played");
    assert!(!can_press(music.cx, "Play") && !can_press(music.cx, "Next"));
    music.wait(1_000);
    assert!(!music.sees("loading"), "it does not wait for anything");

    // The user can try one again.
    music.click("show-queue");
    music.click("song-2");
    music.plays("2.mp3");
    music.sounds();
    assert!(!music.sees("notice"));
}

#[gpui::test]
fn the_earlier_songs_are_tried_if_nothing_has_played(cx: &mut TestAppContext) {
    let mut music = open("3.mp3", &["1.mp3", "2.mp3", "3.mp3", "4.mp3"], cx);
    let mut tried = vec![music.song.clone()];
    for _ in 0..4 {
        music.is_refused();
        tried.push(music.song.clone());
    }
    assert_eq!(tried, ["3.mp3", "4.mp3", "1.mp3", "2.mp3", "2.mp3"]);
    assert_eq!(music.loads, 4);
    assert_announced(music.cx, "Status", "None of these songs can be played");
}

#[gpui::test]
fn an_earlier_song_that_can_be_played_plays(cx: &mut TestAppContext) {
    let mut music = open("3.mp3", &["1.mp3", "2.mp3", "3.mp3"], cx);
    music.is_refused();
    music.plays("1.mp3");
    music.plays_whole();
    music.plays("2.mp3");
    music.plays_whole();
    assert_eq!(music.loads, 3, "it does not start again");
    assert!(can_press(music.cx, "Play again"));
}

#[gpui::test]
fn songs_that_open_and_stop_at_once_are_counted_together(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &["1.mp3", "2.mp3", "3.mp3", "4.mp3"], cx);
    let fails = |music: &mut Music| {
        music.sounds();
        music.event(MediaEvent::Stopped {
            ms: 0,
            kind: ErrorKind::Damaged,
        });
    };
    fails(&mut music);
    fails(&mut music);
    music.plays("3.mp3");
    let two = "2 songs can’t be played, so they were skipped";
    assert_announced(music.cx, "Status", two);
    // One that has played breaks the row.
    music.sounds();
    music.is_at(1_000);
    music.ends();
    music.plays("4.mp3");
    fails(&mut music);
    assert_announced(music.cx, "Status", "4 can’t be played, so it was skipped");
}

#[gpui::test]
fn the_last_song_is_closed_if_it_opens_and_stops_at_once(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &["1.mp3", "2.mp3"], cx);
    music.plays_whole();
    music.sounds();
    music.told();
    music.event(MediaEvent::Stopped {
        ms: 0,
        kind: ErrorKind::Damaged,
    });
    assert_eq!(music.told(), [MediaCommand::Stop]);
    assert!(!can_press(music.cx, "Play"));
    // What its worker still says does not open it again.
    music.event(MediaEvent::State(PlayState::default()));
    assert!(!can_press(music.cx, "Play") && !music.sees("timeline-pending"));
    music.click("previous");
    music.plays("1.mp3");
    music.sounds();
    assert!(can_press(music.cx, "Pause"));
}

#[gpui::test]
fn nothing_is_opening_if_the_process_ends_with_the_last_song(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &["1.mp3", "2.mp3"], cx);
    music.plays_whole();
    assert!(music.sees("timeline-pending"));
    music.say(News::Failed(Error::new(ErrorKind::Internal, "a test")));
    assert!(!can_press(music.cx, "Play") && !music.sees("timeline-pending"));
}

#[gpui::test]
fn it_is_drawn_again_only_if_the_time_changes_something(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &["1.mp3"], cx);
    music.sounds();
    let window = music.cx.update(|window, _| window.window_handle());
    let window = window.downcast::<MediaWindow>().unwrap();
    let view = window.read_with(music.cx, |media, _| media.music().unwrap().clone());
    let view = view.unwrap();
    let drawn = Rc::new(RefCell::new(0));
    let count = drawn.clone();
    music.cx.update(|_, cx| {
        cx.observe(&view, move |_, _| *count.borrow_mut() += 1)
            .detach();
    });
    let mut times = |from: u64, to: u64| {
        *drawn.borrow_mut() = 0;
        for ms in (from..to).step_by(100) {
            music.is_at(ms);
        }
        *drawn.borrow()
    };
    // A pixel is about a tenth of a second here, and there are 100 positions in the ten seconds.
    let scale = 2.0;
    let pixels = 10_000.0 / SONG_MS as f64 * 968.0 * scale;
    let count = times(100, 10_000);
    assert!(count >= 9, "{count} for ten seconds");
    assert!(
        f64::from(count) <= pixels + 10.0,
        "{count} for {pixels} pixels"
    );
    // Within a second and a pixel, nothing.
    *drawn.borrow_mut() = 0;
    music.is_at(20_000);
    let once = *drawn.borrow();
    music.is_at(20_010);
    assert_eq!((once, *drawn.borrow()), (1, 1));
}

#[gpui::test]
fn a_song_without_others_that_cannot_be_played_is_an_error(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &["1.mp3"], cx);
    music.is_refused();
    assert_announced(music.cx, "Alert", "This file is damaged");
    assert!(!music.sees("player-bar"));
}

#[gpui::test]
fn a_song_without_any_sound_does_not_go_round_for_ever(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &["1.mp3", "2.mp3"], cx);
    music.click("repeat");
    for _ in 0..2 {
        music.sounds_for(None);
        music.ends();
    }
    assert_announced(music.cx, "Status", "None of these songs can be played");
    assert_eq!(music.loads, 2);
}

#[gpui::test]
fn a_damaged_song_plays_until_there_and_the_next_one_follows(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &["1.mp3", "2.mp3", "3.mp3"], cx);
    let stopped = |ms| MediaEvent::Stopped {
        ms,
        kind: ErrorKind::Damaged,
    };
    music.sounds();
    music.is_at(65_000);
    music.event(stopped(65_000));
    music.plays("2.mp3");
    let text = "1 is damaged from 1:05, so the rest of it was skipped";
    assert_announced(music.cx, "Status", text);
    // One that stops at once has not played.
    music.sounds();
    music.event(stopped(300));
    music.plays("3.mp3");
    assert_announced(music.cx, "Status", "2 can’t be played, so it was skipped");
    music.sounds();
    music.event(stopped(5_000));
    music.plays("3.mp3");
    assert_announced(
        music.cx,
        "Status",
        "3 is damaged from 0:05 and can’t continue",
    );
}

#[gpui::test]
fn it_shows_what_the_tags_say(cx: &mut TestAppContext) {
    let mut music = open_with(
        "4.mp3",
        &[],
        |fakes| {
            fakes.folder.lock().unwrap().names = TWELVE.to_vec();
            let mut all = fakes.tags.lock().unwrap();
            all.known.insert("4.mp3", tags("Marea baja"));
        },
        cx,
    );
    music.sounds();
    assert_announced(music.cx, "Heading", "Marea baja");
    assert_announced(music.cx, "Label", "Los Faroles");
    assert_announced(music.cx, "Label", "Costa sur");
    assert_announced(music.cx, "Image", "Cover of Costa sur");
    // The name of the file is in the title bar.
    music.plays("4.mp3");
    let (asked, fit) = music.tags.lock().unwrap().asked[0].clone();
    let scale = music.cx.update(|window, _| window.scale_factor());
    assert_eq!(asked, "4.mp3");
    assert_eq!(fit, Some([(COVER * scale) as u32; 2]));

    // The next one has no tags.
    music.click("next");
    music.sounds();
    assert_announced(music.cx, "Heading", "5");
    assert_announced(music.cx, "Image", "No cover");
    assert!(!music.sees("song-artist"));
}

#[gpui::test]
fn what_was_on_screen_stays_until_the_tags_arrive_or_it_takes_long(cx: &mut TestAppContext) {
    let mut music = open_with(
        "4.mp3",
        &[],
        |fakes| {
            fakes.folder.lock().unwrap().names = TWELVE.to_vec();
            let mut all = fakes.tags.lock().unwrap();
            all.known.insert("4.mp3", tags("Marea baja"));
            all.known.insert("5.mp3", tags("Boya"));
            all.hold = true;
        },
        cx,
    );
    assert!(
        !music.sees("song-title"),
        "nothing yet, so that it does not blink"
    );
    music.wait(200);
    assert_announced(music.cx, "Heading", "4");
    assert_announced(music.cx, "Status", "Opening…");
    assert_announced(music.cx, "Image", "No cover");
    assert!(!can_press(music.cx, "Pause") && !music.sees("elapsed"));
    music.sounds();
    assert!(!music.sees("loading"));
    music.tags.lock().unwrap().let_go();
    assert_announced(music.cx, "Heading", "Marea baja");

    music.tags.lock().unwrap().hold = true;
    music.click("next");
    assert_announced(music.cx, "Heading", "Marea baja");
    music.wait(200);
    assert_announced(music.cx, "Heading", "5");
    music.tags.lock().unwrap().let_go();
    assert_announced(music.cx, "Heading", "Boya");
}

#[gpui::test]
fn the_controls_do_the_same_as_in_a_video(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &["1.mp3", "2.mp3"], cx);
    music.sounds();
    music.is_at(60_000);
    assert_announced(music.cx, "Label", "Elapsed time: 1:00");
    music.told();
    let seek = |ms| MediaCommand::Seek { ms, exact: true };
    for (key, command) in [
        ("space", MediaCommand::Pause),
        ("space", MediaCommand::Play),
        ("right", seek(65_000)),
        ("left", seek(60_000)),
        ("down", MediaCommand::Volume { value: 95 }),
        ("up", MediaCommand::Volume { value: 100 }),
        ("m", MediaCommand::Mute { value: true }),
    ] {
        press(music.cx, key);
        assert_eq!(music.told(), [command], "{key}");
    }
    assert!(can_press(music.cx, "Unmute"));
    // The volume goes to the next song, which is the same player.
    music.click("next");
    assert!(matches!(music.told()[..], [MediaCommand::Load { .. }]));
    // There is no full screen: nothing would be seen in it.
    assert!(!music.sees("full-screen"));
    press(music.cx, "f");
    assert!(!music.cx.update(|window, _| window.is_fullscreen()));
}

#[gpui::test]
fn the_queue_lists_the_songs_in_the_order_in_which_they_play(cx: &mut TestAppContext) {
    let mut music = open_with(
        "2.mp3",
        &[],
        |fakes| {
            fakes.folder.lock().unwrap().names = vec!["1.mp3", "2.mp3", "3.mp3", "4.mp3"];
            let mut all = fakes.tags.lock().unwrap();
            all.known.insert("1.mp3", tags("Bruma"));
            all.known.insert("2.mp3", tags("Marea baja"));
        },
        cx,
    );
    music.sounds();
    let normal = music.cx.debug_bounds("cover").unwrap().size;
    music.click("show-queue");
    let row = |name: &str, time: &str, state: &str| [name, time, state].map(str::to_owned);
    assert_eq!(
        music.rows(),
        [
            row("Bruma", "3:05", ""),
            // The player knows it better than the tags.
            row("Marea baja", "3:20", "Now playing"),
            row("3", "", ""),
            row("4", "", ""),
        ]
    );
    assert!(music.cx.debug_bounds("cover").unwrap().size.width < normal.width);

    music.click("song-3");
    music.plays("3.mp3");
    music.is_refused();
    music.plays("4.mp3");
    let rows = music.rows();
    assert_eq!(rows[1][2], "");
    assert_eq!(rows[2][2], "Can’t be played");
    assert_eq!(rows[3][2], "Now playing");
    // The rows change with the order.
    music.sounds();
    music.click("shuffle");
    assert_eq!(music.rows()[0][0], "4");

    music.click("queue-close");
    assert!(!music.sees("queue"));
    // The keys are again those of the player.
    music.told();
    press(music.cx, "space");
    assert_eq!(music.told(), [MediaCommand::Pause]);
}

#[gpui::test]
fn the_keyboard_goes_through_the_queue(cx: &mut TestAppContext) {
    let mut music = open("2.mp3", &TWELVE, cx);
    music.sounds();
    music.click("show-queue");
    // The first stop after the title bar is not known, so it goes on until the list.
    for _ in 0..20 {
        press(music.cx, "tab");
        if focused(music.cx) == "2" {
            break;
        }
    }
    assert_eq!(focused(music.cx), "2");
    assert!(music.sees("focus-ring"));
    music.told();
    press(music.cx, "down down");
    assert_eq!(focused(music.cx), "4");
    press(music.cx, "end");
    assert_eq!(focused(music.cx), "12");
    press(music.cx, "down home up down");
    assert_eq!(focused(music.cx), "2");
    assert_eq!(music.told(), [], "they are not the keys of the player");
    press(music.cx, "down enter");
    music.plays("3.mp3");
    // The whole list is one stop.
    press(music.cx, "shift-tab");
    assert_eq!(focused(music.cx), "Close panel");
    press(music.cx, "enter");
    assert!(!music.sees("queue"));
}

#[gpui::test]
fn only_the_songs_on_screen_are_read(cx: &mut TestAppContext) {
    let names: Vec<&'static str> = (1..=5_000)
        .map(|number| &*format!("{number}.mp3").leak())
        .collect();
    let mut music = open("2500.mp3", &names, cx);
    music.sounds();
    assert_eq!(music.tags.lock().unwrap().asked.len(), 1);
    music.click("show-queue");
    let asked = |music: &Music<'_>| -> BTreeSet<usize> {
        let tags = music.tags.lock().unwrap();
        let rows = tags.asked.iter().filter(|(_, fit)| fit.is_none());
        rows.map(|(name, _)| name.trim_end_matches(".mp3").parse().unwrap())
            .collect()
    };
    let first = asked(&music);
    assert!((10..40).contains(&first.len()), "{} songs", first.len());
    assert!(first.contains(&2500), "the current one is on screen");
    let count = music.rows().len();
    assert_eq!(count, first.len());

    // The end of the list is as near as any other place.
    music.click("song-2503");
    music.sounds();
    press(music.cx, "tab");
    for _ in 0..30 {
        if focused(music.cx) == "2503" {
            break;
        }
        press(music.cx, "tab");
    }
    press(music.cx, "end");
    assert!(music.rows().iter().any(|row| row[0] == "5000"));
    let all = asked(&music);
    assert!(
        all.contains(&5000) && all.len() < 100,
        "{} songs",
        all.len()
    );
}

#[gpui::test]
fn tags_that_end_the_process_are_asked_for_once(cx: &mut TestAppContext) {
    let mut music = open_with(
        "1.mp3",
        &[],
        |fakes| {
            fakes.folder.lock().unwrap().names = vec!["1.mp3", "2.mp3", "3.mp3"];
            let mut all = fakes.tags.lock().unwrap();
            all.traps = vec!["2.mp3"];
            all.known.insert("3.mp3", tags("Boya"));
        },
        cx,
    );
    music.sounds();
    music.click("show-queue");
    for ms in 1..5 {
        music.is_at(ms * 1_000);
    }
    let names: Vec<_> = music.rows().into_iter().map(|[name, ..]| name).collect();
    assert_eq!(names, ["1", "2", "Boya"]);
    let tags = music.tags.lock().unwrap();
    let asked = tags.asked.iter().filter(|(name, _)| name == "2.mp3");
    assert_eq!(asked.count(), 1);
}

#[gpui::test]
fn the_other_songs_play_if_the_first_file_is_something_else(cx: &mut TestAppContext) {
    // A player without its test has ended, and the window before would take another one.
    let mut before = Vec::new();
    for first in ["film.mp4", "10x10.png", "notes.txt"] {
        let mut music = open_with(first, &[first, "1.mp3", "2.mp3"], |_| {}, cx);
        before.push(music.players.clone());
        // The text is known not to be a song before mpv sees it.
        if first != "notes.txt" {
            music.plays(first);
            music.is_refused();
        }
        music.plays("1.mp3");
        music.sounds();
        let name = first.split('.').next().unwrap();
        let text = format!("{name} can’t be played, so it was skipped");
        assert_announced(music.cx, "Status", &text);
        assert!(can_press(music.cx, "Next"));
    }
}

#[gpui::test]
fn songs_that_were_opened_together_are_the_queue(cx: &mut TestAppContext) {
    let mut music = open_with(
        "7.mp3",
        &["7.mp3", "2.mp3", "5.mp3"],
        |fakes| fakes.folder.lock().unwrap().names = TWELVE.to_vec(),
        cx,
    );
    assert_eq!(music.folder.lock().unwrap().reads, 0);
    let mut played = vec![music.song.clone()];
    for _ in 0..2 {
        music.plays_whole();
        played.push(music.song.clone());
    }
    assert_eq!(played, ["7.mp3", "2.mp3", "5.mp3"]);
    music.plays_whole();
    assert_eq!(music.loads, 3);
}

#[gpui::test]
fn a_video_without_picture_is_a_song(cx: &mut TestAppContext) {
    let mut music = open("film.mp4", &["1.mp3", "2.mp3"], cx);
    music.sounds();
    assert!(!music.sees("video"));
    assert_announced(music.cx, "Heading", "film");
    assert!(can_press(music.cx, "Pause"), "it goes on playing");
    assert_eq!(music.loads, 1);
    // It has a place among the songs of its folder.
    assert!(music.sees("shuffle"));
    music.click("show-queue");
    assert_eq!(music.rows().len(), 3);
}

#[gpui::test]
fn everything_fits_in_the_narrowest_window(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &TWELVE, cx);
    music.sounds_for(Some(36_000_000));
    music.cx.simulate_resize(size(px(420.0), px(560.0)));
    let bar = music.cx.debug_bounds("player-bar").unwrap();
    for id in [
        "previous",
        "play",
        "next",
        "elapsed",
        "shuffle",
        "repeat",
        "mute",
        "show-queue",
    ] {
        let bounds = music.cx.debug_bounds(id).unwrap();
        assert!(bounds.right() <= bar.right(), "{id} is out of the window");
    }
    let [cover, title] = ["no-cover", "song-title"].map(|id| music.cx.debug_bounds(id).unwrap());
    assert!(cover.bottom() < title.top(), "the title is below the cover");
    // The queue covers what plays, and not its controls.
    music.click("show-queue");
    let queue = music.cx.debug_bounds("queue").unwrap();
    assert_eq!(queue.right(), bar.right());
    assert!(queue.bottom() <= bar.top());
}

/// FR-26/AC-2.
#[gpui::test]
fn the_speed_goes_on_with_the_next_song_and_fits_in_a_narrow_window(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &TWELVE, cx);
    music.sounds_for(Some(10 * 3_600_000));
    music.told();
    music.click("speed");
    let [menu, bar] = ["menu", "player-bar"].map(|id| music.cx.debug_bounds(id).unwrap());
    assert_eq!(menu.bottom(), bar.top() - px(space::S8));
    music.click("speed-1.5");
    assert_eq!(music.told(), [MediaCommand::Speed { value: 1.5 }]);
    press(music.cx, "pagedown");
    music.plays("2.mp3");
    assert_announced(music.cx, "Button", "Speed: 1.5x");

    music.sounds_for(Some(10 * 3_600_000));
    for width in [420.0, 480.0, 640.0] {
        music.cx.simulate_resize(size(px(width), px(480.0)));
        music.cx.run_until_parked();
        let [elapsed, shuffle, queue] =
            ["elapsed", "shuffle", "show-queue"].map(|id| music.cx.debug_bounds(id).unwrap());
        assert!(elapsed.right() <= shuffle.left(), "at {width}");
        assert!(queue.right() <= px(width), "at {width}: {queue:?}");
        if music.sees("second-time") {
            let second = music.cx.debug_bounds("second-time").unwrap();
            assert!(second.right() <= shuffle.left(), "at {width}");
        }
    }
    music.cx.simulate_resize(size(px(420.0), px(480.0)));
    music.click("more");
    music.click("more-speed");
    music.click("speed-1");
    assert!(!music.sees("speed"), "it is in More");
    assert!(music.sees("second-time"));
}
