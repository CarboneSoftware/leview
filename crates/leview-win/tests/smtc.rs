//! What Windows shows of several players of one process. It only reads the sessions, and those of other programs are
//! left out by their names.
#![allow(
    unsafe_code,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

use std::num::NonZeroIsize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{env, thread};

use leview_win::smtc::{About, Controls, Status};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Played,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
};
use windows::core::w;

/// One black pixel.
const COVER: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0,
    0, 0, 58, 126, 155, 85, 0, 0, 0, 10, 73, 68, 65, 84, 120, 156, 99, 96, 0, 0, 0, 2, 0, 1, 72,
    175, 164, 113, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn window() -> NonZeroIsize {
    // SAFETY: the class is one of Windows, and the names live for ever.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            w!(""),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            10,
            10,
            None,
            None,
            None,
            None,
        )
    };
    NonZeroIsize::new(window.unwrap().0 as isize).unwrap()
}

/// Title, artist, whether it plays, whether there is a next one, position, length and speed.
type Seen = (String, String, bool, bool, i64, i64, f64);

fn seen(session: &Session) -> windows::core::Result<Seen> {
    let about = session.TryGetMediaPropertiesAsync()?.join()?;
    let how = session.GetPlaybackInfo()?;
    let times = session.GetTimelineProperties()?;
    let seconds = |ticks: i64| ticks / 10_000_000;
    Ok((
        about.Title()?.to_string(),
        about.Artist()?.to_string(),
        how.PlaybackStatus()? == Played::Playing,
        how.Controls()?.IsNextEnabled()?,
        seconds(times.Position()?.Duration),
        seconds(times.EndTime()?.Duration),
        how.PlaybackRate()?.Value()?,
    ))
}

/// Those of this process.
fn sessions(all: &Sessions) -> Vec<Session> {
    let program = env::current_exe().unwrap();
    let program = program
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_lowercase();
    let is_ours = |session: &Session| {
        let id = session.SourceAppUserModelId().unwrap_or_default();
        id.to_string().to_lowercase().contains(&program)
    };
    all.GetSessions()
        .unwrap()
        .into_iter()
        .filter(is_ours)
        .collect()
}

/// Waits until Windows shows these, in any order.
#[track_caller]
fn shows(all: &Sessions, wanted: &[Seen]) {
    let start = Instant::now();
    loop {
        let mut now: Vec<_> = sessions(all).iter().flat_map(seen).collect();
        now.sort_by(|one, other| one.0.cmp(&other.0));
        if now == wanted {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{now:?} and not {wanted:?}"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

fn song(title: &str) -> Status {
    Status {
        about: About {
            is_video: false,
            title: title.to_owned(),
            artist: Some("Los Faroles".to_owned()),
            album: None,
            cover: Some(Arc::new(COVER.to_vec())),
        },
        is_playing: true,
        can_go: [false, true],
        position_ms: 5_000,
        duration_ms: Some(60_000),
        speed: 1.0,
    }
}

/// FR-38/AC-3, and the ground of AC-4 and P15/AC-3: they are not joined.
#[test]
fn windows_shows_each_player_apart_until_it_goes_away() {
    let all = Sessions::RequestAsync().unwrap().join().unwrap();
    let windows = [window(), window()];
    let [first, second] = windows.map(|window| Controls::new(window, |_| {}));
    let artist = || "Los Faroles".to_owned();
    first.tell(Some(song("1")));
    let one = ("1".to_owned(), artist(), true, true, 5, 60, 1.0);
    shows(&all, std::slice::from_ref(&one));

    let video = About {
        is_video: true,
        title: "2".to_owned(),
        artist: None,
        album: None,
        cover: None,
    };
    second.tell(Some(Status {
        about: video,
        is_playing: false,
        can_go: [false; 2],
        speed: 1.5,
        ..song("")
    }));
    let two = ("2".to_owned(), String::new(), false, false, 5, 60, 1.5);
    shows(&all, &[one, two.clone()]);

    // The cover is the one that was given, and that of the video is none.
    let covers = sessions(&all).into_iter().map(|session| {
        let about = session
            .TryGetMediaPropertiesAsync()
            .unwrap()
            .join()
            .unwrap();
        let cover = about.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
        let mut bytes = vec![0; cover.Size().unwrap() as usize];
        let reader = DataReader::CreateDataReader(&cover).unwrap();
        reader
            .LoadAsync(bytes.len() as u32)
            .unwrap()
            .join()
            .unwrap();
        reader.ReadBytes(&mut bytes).unwrap();
        Some(bytes)
    });
    let covers: Vec<_> = covers.flatten().collect();
    assert_eq!(covers, [COVER]);

    // Another song in the same window, of which only the last news matter.
    for at in 0..50 {
        first.tell(Some(Status {
            position_ms: at * 1_000,
            ..song("0")
        }));
    }
    first.tell(Some(Status {
        is_playing: false,
        can_go: [true, false],
        position_ms: 70_000,
        ..song("0")
    }));
    let other = ("0".to_owned(), artist(), false, false, 60, 60, 1.0);
    shows(&all, &[other, two.clone()]);
    first.tell(None);
    shows(&all, std::slice::from_ref(&two));
    first.tell(Some(song("3")));
    let three = ("3".to_owned(), artist(), true, true, 5, 60, 1.0);
    shows(&all, &[two, three.clone()]);

    // The window goes first, as when the user closes it.
    // SAFETY: the window is of this thread.
    unsafe { DestroyWindow(HWND(windows[1].get() as _)).unwrap() };
    drop(second);
    shows(&all, &[three]);
    drop(first);
    shows(&all, &[]);
}
