//! What Windows is told of what plays, and what its buttons do, with doubles for both (FR-38).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{TestAppContext, VisualTestContext};
use leview_core::ipc::{
    MediaCommand, MediaEvent, MediaInfo, PlayState, SongInfo, VideoInfo, WidePath,
};
use leview_win::smtc::{Button, Status};

use super::*;
use crate::i18n::Language;
use crate::opening::testing::{FakeWorker, Fakes, use_fake_files};
use crate::player::media_controls::testing::{FakeControls, use_fake_controls};
use crate::ui::testing::press;

const LENGTH_MS: u64 = 60_000;

struct Trial {
    fakes: Fakes,
    controls: Rc<RefCell<Vec<FakeControls>>>,
}

/// Files that are together in a folder.
fn start(names: &[&'static str], cx: &mut TestAppContext) -> Trial {
    let (fakes, controls) = cx.update(|cx| {
        app::init(Language::English, cx);
        (use_fake_files(cx), use_fake_controls(cx))
    });
    fakes.folder.lock().unwrap().names = names.to_vec();
    for name in names {
        let info = SongInfo {
            title: Some(format!("Title of {name}")),
            artist: Some("Los Faroles".to_owned()),
            album: None,
            duration_ms: None,
            cover: Some([40, 40]),
        };
        // This one has no tags.
        if *name != "plain.mp3" {
            fakes.tags.lock().unwrap().known.insert(name, info);
        }
    }
    Trial { fakes, controls }
}

impl Trial {
    fn open(&self, name: &str, cx: &mut TestAppContext) -> VisualTestContext {
        let before = cx.windows();
        let path = PathBuf::from(r"C:\Media").join(name);
        cx.update(|cx| MediaWindow::open(Some(path.into()), false, cx));
        cx.run_until_parked();
        let window = cx
            .windows()
            .into_iter()
            .find(|window| !before.contains(window));
        VisualTestContext::from_window(window.unwrap(), cx)
    }

    /// The last worker says this.
    fn say(&self, news: News, cx: &mut TestAppContext) {
        let mut players = self.fakes.players.borrow_mut();
        players.last_mut().unwrap().news.try_send(news).unwrap();
        drop(players);
        cx.run_until_parked();
    }

    fn state(&self, paused: bool, ended: bool, cx: &mut TestAppContext) {
        let state = PlayState {
            paused,
            ended,
            buffering: false,
        };
        self.say(News::Event(MediaEvent::State(state)), cx);
    }

    /// The file that was asked for, of that number, plays.
    fn plays(&self, load: u64, is_video: bool, cx: &mut TestAppContext) {
        self.say(News::Opening(load), cx);
        let video = is_video.then_some(VideoInfo {
            width: 640,
            height: 360,
            rotation: 0,
            fps: None,
        });
        let info = MediaInfo {
            duration_ms: Some(LENGTH_MS),
            video,
            tracks: Vec::new(),
        };
        self.say(News::Event(MediaEvent::Loaded(info)), cx);
        if is_video {
            self.say(News::Event(MediaEvent::FirstFrame), cx);
        }
        self.state(false, false, cx);
    }

    /// What the window of that number has told Windows last.
    fn told(&self, window: usize) -> Option<Status> {
        let controls = self.controls.borrow();
        let told = controls[window].told.borrow();
        told.last().expect("Windows knows nothing").clone()
    }

    fn press(&self, window: usize, button: Button, cx: &mut TestAppContext) {
        let press = self.controls.borrow()[window].press.clone();
        press.unbounded_send(button).unwrap();
        cx.run_until_parked();
    }

    /// The commands for the worker of that number since the last time.
    fn commands(&self, player: usize) -> Vec<MediaCommand> {
        let players = self.fakes.players.borrow();
        let FakeWorker { told, .. } = &players[player];
        std::mem::take(&mut told.lock().unwrap())
    }

    /// The names of the files that it was told to play since the last time.
    fn loads(&self, player: usize) -> Vec<String> {
        let name = |path: WidePath| {
            let path = PathBuf::from(path);
            path.file_name().unwrap().to_str().unwrap().to_owned()
        };
        let commands = self.commands(player).into_iter();
        commands
            .filter_map(|command| match command {
                MediaCommand::Load { path, .. } => Some(name(path)),
                _ => None,
            })
            .collect()
    }
}

/// FR-38/AC-3.
#[gpui::test]
fn windows_is_told_what_a_song_is_and_how_it_goes(cx: &mut TestAppContext) {
    let trial = start(&["1.mp3", "2.mp3", "plain.mp3"], cx);
    let mut window = trial.open("1.mp3", cx);
    assert!(trial.controls.borrow().is_empty(), "nothing plays yet");
    trial.plays(1, false, cx);
    let status = trial.told(0).unwrap();
    assert!(!status.about.is_video);
    assert_eq!(status.about.title, "Title of 1.mp3");
    assert_eq!(status.about.artist.as_deref(), Some("Los Faroles"));
    let cover = status.about.cover.unwrap();
    let cover = image::load_from_memory(&cover).unwrap();
    assert_eq!([cover.width(), cover.height()], [40, 40]);
    assert!(status.is_playing);
    assert_eq!(status.can_go, [true, true]);
    assert_eq!(status.duration_ms, Some(LENGTH_MS));

    // It is not told again what it can count by itself.
    let count = || trial.controls.borrow()[0].told.borrow().len();
    let before = count();
    trial.say(News::Event(MediaEvent::Time { ms: 100 }), cx);
    assert_eq!(count(), before);
    trial.say(News::Event(MediaEvent::Time { ms: 30_000 }), cx);
    assert_eq!(trial.told(0).unwrap().position_ms, 30_000);

    press(&mut window, "space");
    assert!(!trial.told(0).unwrap().is_playing);
    press(&mut window, "space");
    assert!(trial.told(0).unwrap().is_playing);

    // From one song to the next it never goes away, and what is told is never of two songs at once.
    let before = count();
    trial.state(false, true, cx);
    trial.plays(2, false, cx);
    assert_eq!(trial.told(0).unwrap().about.title, "Title of 2.mp3");
    let told = trial.controls.borrow()[0].told.borrow()[before..].to_vec();
    for status in &told {
        let status = status.as_ref().expect("it goes away");
        let is_first = status.about.title == "Title of 1.mp3";
        assert!(status.about.cover.is_some());
        assert!(!is_first || status.position_ms >= 30_000, "{status:?}");
    }

    press(&mut window, "pagedown");
    trial.plays(3, false, cx);
    let status = trial.told(0).unwrap();
    assert_eq!(status.about.title, "plain");
    assert_eq!((status.about.artist, status.about.cover), (None, None));
    assert_eq!(status.can_go, [true, false]);
    trial.state(false, true, cx);
    let status = trial.told(0).unwrap();
    assert!(!status.is_playing, "it has ended");
    assert_eq!(status.position_ms, LENGTH_MS);
}

/// FR-38/AC-2, AC-4 and P15/AC-3.
#[gpui::test]
fn a_button_is_only_for_the_player_of_its_window(cx: &mut TestAppContext) {
    let trial = start(&["1.mp3", "2.mp3", "a.mp4", "b.mp4", "640x400.png"], cx);
    let _song = trial.open("1.mp3", cx);
    trial.plays(1, false, cx);
    let _video = trial.open("a.mp4", cx);
    trial.plays(1, true, cx);
    let status = trial.told(1).unwrap();
    assert!(status.about.is_video);
    assert_eq!(status.about.title, "a.mp4");
    assert_eq!(status.can_go, [false, true]);
    trial.commands(0);
    trial.commands(1);

    trial.press(1, Button::Pause, cx);
    assert_eq!(trial.commands(1), [MediaCommand::Pause]);
    assert!(!trial.told(1).unwrap().is_playing);
    assert!(trial.told(0).unwrap().is_playing, "both are independent");
    // One that comes late does not turn it round.
    trial.press(1, Button::Pause, cx);
    assert_eq!(trial.commands(1), []);

    trial.press(0, Button::Next, cx);
    assert_eq!(trial.loads(0), ["2.mp3"]);
    assert_eq!(trial.commands(1), []);
    assert_eq!(trial.fakes.players.borrow().len(), 2);
    trial.press(1, Button::Play, cx);
    assert_eq!(trial.commands(1), [MediaCommand::Play]);
    assert_eq!(trial.commands(0), []);

    // Another video of the same window, and then something that does not play.
    trial.press(1, Button::Next, cx);
    assert_eq!(trial.loads(2), ["b.mp4"]);
    assert_eq!(trial.told(1).unwrap().about.title, "b.mp4");
    trial.plays(1, true, cx);
    let gone = |told: &Option<Status>| told.is_none();
    assert!(!trial.controls.borrow()[1].told.borrow().iter().any(gone));
    trial.press(1, Button::Next, cx);
    assert_eq!(trial.told(1), None, "an image does not play");
    trial.press(1, Button::Play, cx);
    assert_eq!(trial.told(1), None);
    assert!(trial.told(0).is_some());
}

#[gpui::test]
fn next_counts_while_a_file_takes_long_to_come(cx: &mut TestAppContext) {
    let trial = start(&["a.mp4", "b.mp4", "c.mp4", "640x400.png"], cx);
    let window = trial.open("a.mp4", cx);
    trial.plays(1, true, cx);
    trial.fakes.folder.lock().unwrap().hold = true;
    trial.press(0, Button::Next, cx);
    window
        .executor()
        .advance_clock(LOADING_DELAY + Duration::from_millis(50));
    cx.run_until_parked();
    let media = window.windows()[0].downcast::<MediaWindow>().unwrap();
    let has_player = media.read_with(cx, |media, _| media.player().is_some());
    assert!(!has_player.unwrap(), "it has not taken long");
    assert!(trial.told(0).is_some());
    trial.press(0, Button::Play, cx);
    trial.press(0, Button::Next, cx);
    {
        let mut folder = trial.fakes.folder.lock().unwrap();
        folder.hold = false;
        folder.let_go();
    }
    cx.run_until_parked();
    assert_eq!(trial.loads(1), ["c.mp4"]);
    assert_eq!(trial.told(0).unwrap().about.title, "c.mp4");
    trial.plays(1, true, cx);

    // Once Windows shows nothing, a press that comes late is for nobody.
    trial.press(0, Button::Next, cx);
    assert_eq!(trial.told(0), None);
    trial.press(0, Button::Previous, cx);
    assert_eq!(trial.fakes.players.borrow().len(), 2);
}

#[gpui::test]
fn windows_still_knows_where_a_video_is_when_its_controls_hide(cx: &mut TestAppContext) {
    let trial = start(&["a.mp4"], cx);
    let window = trial.open("a.mp4", cx);
    trial.plays(1, true, cx);
    for second in 1..=12 {
        window.executor().advance_clock(Duration::from_secs(1));
        let ms = second * 1_000;
        trial.say(News::Event(MediaEvent::Time { ms }), cx);
    }
    let player = window.windows()[0].downcast::<MediaWindow>().unwrap();
    let is_hidden = player.read_with(cx, |media, cx| {
        let player = media.player().unwrap();
        player.read(cx).are_controls_hidden()
    });
    assert!(is_hidden.unwrap());
    let position = trial.told(0).unwrap().position_ms;
    // Every five seconds.
    assert!((7_000..=12_000).contains(&position), "{position}");
    let times = trial.controls.borrow()[0].told.borrow().len();
    assert!(times < 8, "it is told {times} times");
}

#[gpui::test]
fn what_does_not_play_any_more_goes_away(cx: &mut TestAppContext) {
    let trial = start(&["a.mp4"], cx);
    let mut window = trial.open("a.mp4", cx);
    trial.plays(1, true, cx);
    assert!(trial.told(0).unwrap().is_playing);
    // Its worker ends when nobody expects it.
    let error = Error::new(ErrorKind::Internal, "a test");
    trial.say(News::Failed(error), cx);
    assert_eq!(trial.told(0), None);
    // A press that was on its way does nothing.
    trial.press(0, Button::Play, cx);
    assert_eq!(trial.told(0), None);

    window.update(|window, _| window.remove_window());
    drop(window);
    cx.run_until_parked();
    let controls = trial.controls.borrow();
    assert_eq!(Rc::strong_count(&controls[0].told), 1, "it is still there");
    assert!(controls[0].press.is_closed());
}

#[gpui::test]
fn a_song_whose_worker_ends_gives_way_to_the_next_one(cx: &mut TestAppContext) {
    let trial = start(&["1.mp3", "2.mp3"], cx);
    let _window = trial.open("1.mp3", cx);
    trial.plays(1, false, cx);
    let error = Error::new(ErrorKind::Internal, "a test");
    trial.say(News::Failed(error), cx);
    assert_eq!(trial.loads(1), ["2.mp3"]);
    trial.plays(1, false, cx);
    assert_eq!(trial.told(0).unwrap().about.title, "Title of 2.mp3");
    // And the last one, which leaves nothing to play.
    let error = Error::new(ErrorKind::Internal, "a test");
    trial.say(News::Failed(error), cx);
    assert!(trial.told(0).is_none_or(|status| !status.is_playing));
}
