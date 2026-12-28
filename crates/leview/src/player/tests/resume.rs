//! Going on from where the user left a long video (FR-27).

use leview_core::history::Video as Known;

use super::*;
use crate::history::testing::{FakeMemory, SIZE, use_fake_memory};

const FILM: u64 = 90 * MINUTE;
/// 43:10.
const LEFT: u64 = 43 * MINUTE + 10_000;
const TRIP: &str = r"C:\trip.mp4";

type Memory = Arc<Mutex<FakeMemory>>;

fn begin(cx: &mut TestAppContext) -> (Rc<RefCell<Vec<FakeWorker>>>, Memory) {
    let players = start(cx);
    (players, cx.update(use_fake_memory))
}

/// The video was left at that point the last time.
fn left_at(memory: &Memory, position: u64, duration: u64) {
    let video = Known {
        path: TRIP.to_owned(),
        size: SIZE,
    };
    let mut memory = memory.lock().unwrap();
    memory.history.leave(video, position, duration, 1);
}

fn close(mut video: Video) {
    video.cx.update(|window, _| window.remove_window());
    video.cx.run_until_parked();
}

/// FR-27/AC-1.
#[gpui::test]
fn it_plays_from_the_beginning_and_offers_to_go_on(cx: &mut TestAppContext) {
    let (players, memory) = begin(cx);
    left_at(&memory, LEFT, FILM);
    let mut video = open(&players, cx);
    assert!(video.told().iter().any(|command| matches!(
        command,
        MediaCommand::Load {
            start_ms: 0,
            paused: false,
            ..
        }
    )));
    assert!(!video.sees("resume-notice"), "it is not on screen yet");
    video.load(Some(FILM));
    assert_announced(&mut video.cx, "Status", "You left this video at 43:10");
    assert_announced(&mut video.cx, "Button", "Continue from 43:10");
    let [notice, bar] =
        ["resume-notice", "player-bar"].map(|id| video.cx.debug_bounds(id).unwrap());
    assert!(notice.bottom() <= bar.top());
    assert_eq!(video.told(), [], "it goes on playing");
    // The keys are still those of the view, and the offer waits also when the controls hide.
    press(&mut video.cx, "m");
    assert_eq!(video.told(), [MediaCommand::Mute { value: true }]);
    video.wait(10_000);
    assert!(video.sees("resume-notice"));
    video.click("resume");
    let seek = MediaCommand::Seek {
        ms: LEFT,
        exact: true,
    };
    assert_eq!(video.told(), [seek]);
    assert!(!video.sees("resume-notice"));
    press(&mut video.cx, "space");
    assert_eq!(video.told(), [MediaCommand::Pause]);
}

#[gpui::test]
fn the_offer_goes_away_by_itself_or_when_it_is_dismissed(cx: &mut TestAppContext) {
    let (players, memory) = begin(cx);
    left_at(&memory, LEFT, FILM);
    let mut video = open(&players, cx);
    video.load(Some(FILM));
    video.wait(10_000);
    assert!(video.sees("resume-notice"));
    video.wait(1_000);
    assert!(!video.sees("resume-notice"));

    let mut video = open(&players, cx);
    video.load(Some(FILM));
    video.click("resume-dismiss");
    assert!(!video.sees("resume-notice"));
    // The keys are those of the view again.
    video.told();
    press(&mut video.cx, "space");
    assert_eq!(video.told(), [MediaCommand::Pause]);
}

#[gpui::test]
fn a_time_of_hours_says_them(cx: &mut TestAppContext) {
    let (players, memory) = begin(cx);
    left_at(&memory, 62 * MINUTE + 3_000, FILM);
    let mut video = open(&players, cx);
    video.load(Some(FILM));
    assert_announced(&mut video.cx, "Button", "Continue from 1:02:03");
}

/// FR-27/AC-2.
#[gpui::test]
fn what_was_left_at_its_beginning_or_its_end_is_not_offered(cx: &mut TestAppContext) {
    let (players, memory) = begin(cx);
    for (position, duration, is_offered) in [
        (LEFT, FILM, true),
        (20_000, FILM, false),
        (LEFT, FILM, true),
        (88 * MINUTE, FILM, false),
        (5 * MINUTE, 9 * MINUTE, false),
    ] {
        let mut video = open(&players, cx);
        video.load(Some(duration));
        video.event(MediaEvent::Time { ms: position });
        close(video);

        let mut video = open(&players, cx);
        video.load(Some(duration));
        assert_eq!(video.sees("resume-notice"), is_offered, "{position}");
        close(video);
        left_at(&memory, LEFT, FILM);
    }
    // One that has ended is at its end, whatever the last position was.
    let mut video = open(&players, cx);
    video.load(Some(FILM));
    video.event(MediaEvent::Time { ms: LEFT });
    video.state(false, true);
    close(video);
    assert_eq!(
        memory.lock().unwrap().left.last(),
        Some(&(TRIP.to_owned(), FILM))
    );
}

/// The file with that name and that size is another one, which is shorter.
#[gpui::test]
fn a_point_that_the_video_does_not_have_is_not_offered(cx: &mut TestAppContext) {
    let (players, memory) = begin(cx);
    for (duration, is_offered) in [
        (20 * MINUTE, false),
        // It would be in its last 5 %.
        (LEFT + MINUTE, false),
        (60 * MINUTE, true),
    ] {
        left_at(&memory, LEFT, FILM);
        let mut video = open(&players, cx);
        video.load(Some(duration));
        assert_eq!(video.sees("resume-notice"), is_offered, "{duration}");
        close(video);
    }
}

#[gpui::test]
fn going_to_the_next_file_remembers_it_too(cx: &mut TestAppContext) {
    let Fakes {
        players, folder, ..
    } = cx.update(|cx| {
        app::init(Language::English, cx);
        use_fake_files(cx)
    });
    let memory = cx.update(use_fake_memory);
    folder.lock().unwrap().names = vec!["trip.mp4", "1x1.png"];
    let mut video = open(&players, cx);
    video.load(Some(FILM));
    video.event(MediaEvent::Time { ms: LEFT });
    assert_eq!(memory.lock().unwrap().left, []);
    press(&mut video.cx, "pagedown");
    video.cx.run_until_parked();
    assert_eq!(video.cx.window_title().as_deref(), Some("1x1.png - Leview"));
    assert_eq!(memory.lock().unwrap().left, [(TRIP.to_owned(), LEFT)]);
}

#[gpui::test]
fn a_video_that_never_played_changes_nothing(cx: &mut TestAppContext) {
    let (players, memory) = begin(cx);
    let video = open(&players, cx);
    close(video);
    // Nor one whose drive has not said which one it is.
    memory.lock().unwrap().is_slow = true;
    let mut video = open(&players, cx);
    video.load(Some(FILM));
    video.event(MediaEvent::Time { ms: LEFT });
    close(video);
    assert_eq!(memory.lock().unwrap().left, []);
}

/// FR-27/AC-3 and P16/AC-5.
#[gpui::test]
fn turned_off_it_neither_remembers_nor_offers(cx: &mut TestAppContext) {
    let (players, memory) = begin(cx);
    left_at(&memory, LEFT, FILM);
    let set = |on, cx: &mut App| {
        Preferences::change(cx, |settings| settings.video_history = on);
        cx.refresh_windows();
    };
    let mut video = open(&players, cx);
    video.load(Some(FILM));
    assert!(video.sees("resume-notice"));
    cx.update(|cx| set(false, cx));
    assert!(!video.sees("resume-notice"));
    video.event(MediaEvent::Time { ms: 2 * MINUTE });
    close(video);
    let mut video = open(&players, cx);
    video.load(Some(FILM));
    assert!(!video.sees("resume-notice"));
    close(video);
    assert_eq!(memory.lock().unwrap().left, []);

    cx.update(|cx| set(true, cx));
    let mut video = open(&players, cx);
    video.load(Some(FILM));
    assert_announced(&mut video.cx, "Button", "Continue from 43:10");
}

#[gpui::test]
fn every_open_video_is_remembered_before_the_program_ends(cx: &mut TestAppContext) {
    let (players, memory) = begin(cx);
    let mut video = open(&players, cx);
    video.load(Some(FILM));
    video.event(MediaEvent::Time { ms: LEFT });
    cx.update(crate::windows::media::remember_videos);
    assert_eq!(memory.lock().unwrap().left, [(TRIP.to_owned(), LEFT)]);
}

#[gpui::test]
fn the_offer_is_whole_in_the_smallest_window(cx: &mut TestAppContext) {
    for language in [Language::Spanish, Language::English] {
        let players = cx.update(|cx| {
            app::init(language, cx);
            use_fake_files(cx).players
        });
        let memory = cx.update(use_fake_memory);
        left_at(&memory, 70 * MINUTE + 10_000, FILM);
        let mut video = open(&players, cx);
        video.cx.simulate_resize(size(px(420.0), px(480.0)));
        video.load(Some(FILM));
        let [notice, button, dismiss] = ["resume-notice", "resume", "resume-dismiss"]
            .map(|id| video.cx.debug_bounds(id).unwrap());
        assert!(
            notice.left() == px(16.0) && notice.right() <= px(404.0),
            "{notice:?}"
        );
        assert!(button.right() <= dismiss.left() && dismiss.right() < notice.right());
        assert!(
            button.left() > notice.left() + px(60.0),
            "the text has room"
        );
        let bar = video.cx.debug_bounds("player-bar").unwrap();
        assert!(notice.bottom() <= bar.top());
    }
}
