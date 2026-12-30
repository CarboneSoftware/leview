//! Tracks, subtitles, speed and the media controls of Windows. It needs the files of `cargo xtask fixtures`. The media
//! keys are of the whole computer: none is sent unless every player that Windows has is one of the test.
#![allow(
    unsafe_code,
    clippy::unwrap_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::expected;
use leview_e2e::Leview;
use leview_win::identity::ID;
use uiautomation::UIElement;
use uiautomation::patterns::{
    UIExpandCollapsePattern, UIInvokePattern, UISelectionItemPattern, UIValuePattern,
    UIWindowPattern,
};
use uiautomation::types::{ExpandCollapseState, WindowVisualState};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Played,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK,
    VK_MEDIA_PLAY_PAUSE, keybd_event,
};

fn fixture(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .join(name);
    let path = path.canonicalize().unwrap_or_default();
    PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\"))
}

/// Opens the menu of a button.
fn open(leview: &Leview, menu: &str) {
    let button = leview.find(menu).unwrap();
    let button: UIExpandCollapsePattern = button.get_pattern().unwrap();
    // The one that was open before takes a moment to close, and Windows refuses to open it twice.
    leview
        .wait_for("the closed menu", || {
            (button.get_state().ok()? == ExpandCollapseState::Collapsed).then_some(())
        })
        .unwrap();
    button.expand().unwrap();
}

/// Opens a menu and chooses something in it.
fn choose(leview: &Leview, menu: &str, id: &str) {
    open(leview, menu);
    let choice = leview.find(id).unwrap();
    let choice: UISelectionItemPattern = choice.get_pattern().unwrap();
    choice.select().unwrap();
}

/// Whether it is the one in use, which the menu says while it is open.
fn is_chosen(leview: &Leview, menu: &str, id: &str) -> bool {
    open(leview, menu);
    let choice = leview.find(id).unwrap();
    let choice: UISelectionItemPattern = choice.get_pattern().unwrap();
    let is_chosen = choice.is_selected().unwrap();
    leview.press("{esc}").unwrap();
    is_chosen
}

fn elapsed(leview: &Leview, window: &UIElement) -> u64 {
    let timeline = leview.find_in(window, "timeline").unwrap();
    let text = timeline.get_pattern::<UIValuePattern>().unwrap();
    let text = text.get_value().unwrap();
    let clock = text.rsplit(' ').next().unwrap();
    let add = |total: u64, part: &str| total * 60 + part.parse::<u64>().unwrap();
    clock.split(':').fold(0, add)
}

/// The white pixels over the bar, where the subtitles are.
fn letters(leview: &Leview) -> usize {
    let picture = leview.screenshot().unwrap();
    let [width, height] = picture.size();
    let bar = leview
        .find("play")
        .unwrap()
        .get_bounding_rectangle()
        .unwrap();
    let window = leview.window().unwrap().get_bounding_rectangle().unwrap();
    let bottom = u32::try_from(bar.get_top() - window.get_top()).unwrap();
    let rows = (height / 2)..bottom.saturating_sub(height / 20);
    let is_white = |x: u32, y: u32| picture.at(x, y).is_some_and(|colour| colour >= [250; 3]);
    // The middle, away from the white corner of the picture.
    rows.flat_map(|y| (width / 3..width * 2 / 3).map(move |x| (x, y)))
        .filter(|(x, y)| is_white(*x, *y))
        .count()
}

/// FR-25/AC-1, AC-2 and P15/AC-1.
#[test]
fn a_track_is_chosen_while_it_plays_and_its_subtitles_are_over_the_bar() {
    let leview = Leview::start(&[fixture("tracks/two-audio.mkv")]).unwrap();
    let window = leview.window().unwrap();
    leview.find("elapsed").unwrap();
    choose(&leview, "tracks", "audio-2");
    let before = elapsed(&leview, &window);
    assert!(is_chosen(&leview, "tracks", "audio-2"));
    // The film has no other white there.
    leview.invoke("play").unwrap();
    leview
        .wait_for("the picture alone", || {
            (letters(&leview) == 0).then_some(())
        })
        .unwrap();
    choose(&leview, "tracks", "subtitle-1");
    leview
        .wait_for("the subtitles", || (letters(&leview) > 50).then_some(()))
        .unwrap();
    choose(&leview, "tracks", "subtitle-none");
    leview
        .wait_for("no subtitles", || (letters(&leview) == 0).then_some(()))
        .unwrap();
    assert!(
        elapsed(&leview, &window) >= before,
        "it did not start again"
    );
}

/// FR-25/AC-3.
#[test]
fn the_subtitles_beside_a_video_are_in_its_menu() {
    let leview = Leview::start(&[fixture("tracks/film.mp4")]).unwrap();
    leview.find("elapsed").unwrap();
    open(&leview, "tracks");
    for id in ["subtitle-1", "subtitle-2", "subtitle-3"] {
        leview.find(id).unwrap();
    }
}

/// Decision 0017: teletext is not a choice, because nothing would be seen, but the panel says that the file has it.
#[test]
fn teletext_is_not_in_the_menu_but_the_panel_says_it() {
    let leview = Leview::start(&[fixture("tracks/teletext.ts")]).unwrap();
    let window = leview.window().unwrap();
    leview.find("elapsed").unwrap();
    leview.resize(1_100.0, 1_000.0).unwrap();
    open(&leview, "tracks");
    leview.find("subtitle-2").unwrap();
    let parts = leview.parts_of_window(&window).unwrap();
    let has = |id: &str| {
        parts
            .iter()
            .any(|part| part.get_automation_id().is_ok_and(|other| other == id))
    };
    assert!(has("subtitle-2") && !has("subtitle-1"));
    leview.press("{esc}").unwrap();

    choose(&leview, "tracks", "subtitle-2");
    leview
        .wait_for("the other subtitles", || {
            (letters(&leview) > 50).then_some(())
        })
        .unwrap();
    choose(&leview, "tracks", "subtitle-none");
    leview
        .wait_for("no subtitles", || (letters(&leview) == 0).then_some(()))
        .unwrap();
    leview.press("i").unwrap();
    for (id, format) in [
        ("info-subtitles-1", "Teletext"),
        ("info-subtitles-2", "DVB"),
    ] {
        leview
            .wait_for(&format!("{id} with {format}"), || {
                let said = leview.find(id).ok()?.get_name().ok()?;
                said.ends_with(&format!(": {format}")).then_some(())
            })
            .unwrap();
    }
    let before = elapsed(&leview, &window);
    leview
        .wait_for("the video goes on", || {
            (elapsed(&leview, &window) > before).then_some(())
        })
        .unwrap();
    drop(leview);

    let leview = Leview::start(&[fixture("tracks/only-teletext.ts")]).unwrap();
    let window = leview.window().unwrap();
    leview
        .wait_for("the video with only teletext", || {
            (elapsed(&leview, &window) >= 2).then_some(())
        })
        .unwrap();
}

/// FR-26/AC-1 and AC-2.
#[test]
fn a_faster_video_goes_faster_and_another_window_does_not() {
    let film = fixture("tracks/film.mp4");
    let leview = Leview::start(&[&film]).unwrap();
    let window = leview.window().unwrap();
    leview.find("elapsed").unwrap();
    choose(&leview, "speed", "speed-2");
    let (from, start) = (elapsed(&leview, &window), Instant::now());
    sleep(Duration::from_secs(4));
    let went = (elapsed(&leview, &window) - from) as f64 / start.elapsed().as_secs_f64();
    assert!((1.5..2.6).contains(&went), "it goes at {went}");
    assert!(is_chosen(&leview, "speed", "speed-2"));

    leview
        .start_later(&[fixture("tracks/two-audio.mkv")])
        .unwrap();
    let other = leview.titled("two-audio.mkv - Leview").unwrap();
    let name = leview.find_in(&other, "speed").unwrap().get_name().unwrap();
    // With another speed, its name has the value.
    assert_eq!(name, expected("Velocidad", "Speed"));
}

/// Title and artist of what Windows shows of Leview, and whether it plays.
fn shown() -> windows::core::Result<Vec<(String, String, bool)>> {
    let all = Sessions::RequestAsync()?.join()?;
    let mut shown = Vec::new();
    for session in all.GetSessions()? {
        let id = session.SourceAppUserModelId()?.to_string();
        if id == ID {
            let about = session.TryGetMediaPropertiesAsync()?.join()?;
            let is_playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Played::Playing;
            shown.push((
                about.Title()?.to_string(),
                about.Artist()?.to_string(),
                is_playing,
            ));
        }
    }
    shown.sort();
    Ok(shown)
}

/// FR-38/AC-1 and AC-3. A Leview of the user that plays something at the same time would be in the list too.
#[test]
fn windows_shows_a_song_and_a_video_apart_until_they_close() {
    let mut leview = Leview::start(&[fixture("bench/song/Marea baja.mp3")]).unwrap();
    let see = |wanted: &[(&str, &str, bool)]| {
        let is_it = |(title, artist, plays): &(String, String, bool)| {
            wanted.contains(&(title.as_str(), artist.as_str(), *plays))
        };
        leview
            .wait_for(&format!("{wanted:?} in the controls of Windows"), || {
                let shown = shown().ok()?;
                (shown.len() == wanted.len() && shown.iter().all(is_it)).then_some(())
            })
            .unwrap();
    };
    let song = ("Marea baja", "Los Faroles", true);
    see(&[song]);
    leview.start_later(&[fixture("tracks/film.mp4")]).unwrap();
    see(&[song, ("film.mp4", "", true)]);
    let video = leview.titled("film.mp4 - Leview").unwrap();
    let play = leview.find_in(&video, "play").unwrap();
    let play: UIInvokePattern = play.get_pattern().unwrap();
    play.invoke().unwrap();
    see(&[song, ("film.mp4", "", false)]);
    video
        .get_pattern::<UIWindowPattern>()
        .unwrap()
        .close()
        .unwrap();
    see(&[song]);
    leview.close().unwrap();
    leview.wait_for_exit().unwrap();
    assert_eq!(shown().unwrap(), []);
}

/// Presses a media key once Windows has exactly these players and `current` is the one that it takes for the keys.
/// With any other player, it presses nothing and fails: the key could be for one of the user.
fn press_media_key(leview: &Leview, key: VIRTUAL_KEY, current: &str, all: &[&str]) {
    let is_safe = || {
        let sessions = Sessions::RequestAsync().ok()?.join().ok()?;
        let title = sessions.GetCurrentSession().ok()?;
        let title = title.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let title = title.Title().ok()?.to_string();
        let ours = shown().ok()?;
        let is_known = ours.iter().all(|(title, ..)| all.contains(&title.as_str()));
        let count = sessions.GetSessions().ok()?.Size().ok()? as usize;
        (is_known && ours.len() == all.len() && count == all.len() && title == current)
            .then_some(())
    };
    leview
        .wait_for("Windows with only the players of the test", is_safe)
        .unwrap();
    let key_code = u8::try_from(key.0).unwrap();
    for up in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
        // SAFETY: it has no pointers.
        unsafe { keybd_event(key_code, 0, KEYEVENTF_EXTENDEDKEY | up, 0) };
    }
}

/// FR-38/AC-2 and AC-4 and P15/AC-3, with the window of the song minimised.
#[test]
fn a_media_key_is_only_for_the_player_that_windows_shows() {
    let leview = Leview::start(&[fixture("music/01 Costa sur.mp3")]).unwrap();
    let song = leview.window().unwrap();
    // It is short, and it must not end by itself meanwhile.
    choose(&leview, "speed", "speed-0.25");
    let state = |title: &str| {
        let shown = shown().ok()?;
        shown.into_iter().find(|(shown, ..)| shown == title)
    };
    let wait = |title: &str, plays: bool| {
        leview
            .wait_for(&format!("{title}, playing: {plays}"), || {
                (state(title)?.2 == plays).then_some(())
            })
            .unwrap();
    };
    wait("Costa sur", true);
    leview.start_later(&[fixture("tracks/film.mp4")]).unwrap();
    wait("film.mp4", true);
    let video = leview.titled("film.mp4 - Leview").unwrap();
    let play = leview.find_in(&video, "play").unwrap();
    let play: UIInvokePattern = play.get_pattern().unwrap();
    play.invoke().unwrap();
    wait("film.mp4", false);
    let paused_at = elapsed(&leview, &video);

    let song = song.get_pattern::<UIWindowPattern>().unwrap();
    song.set_window_visual_state(WindowVisualState::Minimized)
        .unwrap();
    press_media_key(
        &leview,
        VK_MEDIA_NEXT_TRACK,
        "Costa sur",
        &["Costa sur", "film.mp4"],
    );
    let next = "Sal en las ventanas";
    wait(next, true);
    press_media_key(&leview, VK_MEDIA_PLAY_PAUSE, next, &[next, "film.mp4"]);
    wait(next, false);

    // Neither key has done anything to the video.
    wait("film.mp4", false);
    assert_eq!(elapsed(&leview, &video), paused_at);
}
