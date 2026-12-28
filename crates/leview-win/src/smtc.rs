//! What a player says to the media controls of Windows, and what their buttons and the media keys ask of it.
//!
//! Each window has its own: with several in one process, Windows shows them apart and gives each key only to the one that
//! it takes as current.

use std::num::NonZeroIsize;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use leview_core::trace;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{
    DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
};
use windows::Win32::System::WinRT::{
    ISystemMediaTransportControlsInterop, RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
};
use windows::core::{HSTRING, Result, factory};

use crate::window::native;

/// Windows counts the time in steps of 100 nanoseconds.
const TICKS: u64 = 10_000;

/// What the user asks for from outside the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Play,
    Pause,
    Next,
    Previous,
}

/// What is played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    /// It is a video and not a song.
    pub is_video: bool,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// The cover as a PNG that this program has written. Nothing of the file of the user goes to Windows as it is.
    pub cover: Option<Arc<Vec<u8>>>,
}

/// How a player is.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub about: About,
    pub is_playing: bool,
    /// Whether there is something before it and after it.
    pub can_go: [bool; 2],
    pub position_ms: u64,
    /// Nothing if it is not known.
    pub duration_ms: Option<u64>,
    pub speed: f64,
}

/// The media controls of a window. They go away with this value.
///
/// Windows answers from another process, so a thread of its own talks to it and nobody waits.
pub struct Controls(Sender<Option<Status>>);

impl Controls {
    /// `press` is called in a thread of Windows.
    pub fn new(window: NonZeroIsize, press: impl Fn(Button) + Send + Sync + 'static) -> Self {
        let (sender, statuses) = mpsc::channel();
        // Without a thread, the player works without them.
        let _ = thread::Builder::new()
            .name("media controls".to_owned())
            .spawn(move || serve(window, Arc::new(press), &statuses));
        Self(sender)
    }

    /// Shows this, or takes the player away from Windows if there is nothing to play.
    pub fn tell(&self, status: Option<Status>) {
        let _ = self.0.send(status);
    }
}

type Press = Arc<dyn Fn(Button) + Send + Sync>;

fn serve(window: NonZeroIsize, press: Press, statuses: &Receiver<Option<Status>>) {
    // SAFETY: it is undone below, when nothing of Windows is left here.
    let is_ready = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let mut session: Option<Session> = None;
    while let Ok(mut status) = statuses.recv() {
        // Only the last one matters.
        while let Ok(later) = statuses.try_recv() {
            status = later;
        }
        let Some(status) = status else {
            session = None;
            continue;
        };
        let shown = match &mut session {
            Some(session) => session.show(status),
            None => Session::start(window, press.clone()).and_then(|mut new| {
                let shown = new.show(status);
                session = Some(new);
                shown
            }),
        };
        if let Err(error) = shown {
            trace::failure("media_controls_failed", &error);
        }
    }
    drop(session);
    if is_ready.is_ok() {
        // SAFETY: this thread did it before.
        unsafe { RoUninitialize() };
    }
}

/// A player that Windows shows.
struct Session {
    controls: SystemMediaTransportControls,
    token: i64,
    /// What was told last.
    shown: Option<Status>,
}

impl Session {
    fn start(window: NonZeroIsize, press: Press) -> Result<Self> {
        let windows =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: Windows checks the window, which can be gone.
        let controls: SystemMediaTransportControls =
            unsafe { windows.GetForWindow(native(window))? };
        let pressed = TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, event| {
            if let Some(event) = event.as_ref()
                && let Some(button) = known(event.Button()?)
            {
                press(button);
            }
            Ok(())
        });
        let token = controls.ButtonPressed(&pressed)?;
        let session = Self {
            controls,
            token,
            shown: None,
        };
        session.controls.SetIsPlayEnabled(true)?;
        session.controls.SetIsPauseEnabled(true)?;
        Ok(session)
    }

    fn show(&mut self, status: Status) -> Result<()> {
        let controls = &self.controls;
        let before = self.shown.take();
        let is_new = |same: fn(&Status, &Status) -> bool| {
            before.as_ref().is_none_or(|before| !same(before, &status))
        };
        if is_new(|one, other| one.can_go == other.can_go) {
            let [previous, next] = status.can_go;
            controls.SetIsPreviousEnabled(previous)?;
            controls.SetIsNextEnabled(next)?;
        }
        if is_new(|one, other| one.about == other.about) {
            self.describe(&status.about)?;
        }
        if is_new(|one, other| one.speed == other.speed) {
            controls.SetPlaybackRate(status.speed)?;
        }
        let times = SystemMediaTransportControlsTimelineProperties::new()?;
        if let Some(duration) = status.duration_ms {
            times.SetEndTime(span(duration))?;
            times.SetPosition(span(status.position_ms.min(duration)))?;
        }
        controls.UpdateTimelineProperties(&times)?;
        // Last, so that Windows never shows as playing what it does not know yet.
        if before.is_none() {
            controls.SetIsEnabled(true)?;
        }
        if is_new(|one, other| one.is_playing == other.is_playing) {
            controls.SetPlaybackStatus(if status.is_playing {
                MediaPlaybackStatus::Playing
            } else {
                MediaPlaybackStatus::Paused
            })?;
        }
        self.shown = Some(status);
        Ok(())
    }

    fn describe(&self, about: &About) -> Result<()> {
        let updater = self.controls.DisplayUpdater()?;
        updater.ClearAll()?;
        let text = |text: &Option<String>| HSTRING::from(text.as_deref().unwrap_or_default());
        if about.is_video {
            updater.SetType(MediaPlaybackType::Video)?;
            updater
                .VideoProperties()?
                .SetTitle(&HSTRING::from(&about.title))?;
        } else {
            updater.SetType(MediaPlaybackType::Music)?;
            let song = updater.MusicProperties()?;
            song.SetTitle(&HSTRING::from(&about.title))?;
            song.SetArtist(&text(&about.artist))?;
            song.SetAlbumTitle(&text(&about.album))?;
        }
        if let Some(cover) = &about.cover {
            updater.SetThumbnail(&in_memory(cover)?)?;
        }
        updater.Update()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Without this, Windows goes on showing it, even when its window is gone.
        let _ = self.controls.SetPlaybackStatus(MediaPlaybackStatus::Closed);
        let _ = self.controls.SetIsEnabled(false);
        let _ = self.controls.RemoveButtonPressed(self.token);
        if let Ok(updater) = self.controls.DisplayUpdater() {
            let _ = updater.ClearAll();
        }
    }
}

/// A file that is only in the memory of this process, where Windows reads it.
fn in_memory(bytes: &[u8]) -> Result<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}

fn span(milliseconds: u64) -> TimeSpan {
    let ticks = milliseconds.saturating_mul(TICKS);
    TimeSpan {
        Duration: i64::try_from(ticks).unwrap_or(i64::MAX),
    }
}

/// The buttons that a player of Leview has.
fn known(button: SystemMediaTransportControlsButton) -> Option<Button> {
    Some(match button {
        SystemMediaTransportControlsButton::Play => Button::Play,
        SystemMediaTransportControlsButton::Pause => Button::Pause,
        SystemMediaTransportControlsButton::Next => Button::Next,
        SystemMediaTransportControlsButton::Previous => Button::Previous,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_buttons_of_a_player_are_known() {
        for (button, wanted) in [
            (SystemMediaTransportControlsButton::Play, Some(Button::Play)),
            (
                SystemMediaTransportControlsButton::Pause,
                Some(Button::Pause),
            ),
            (SystemMediaTransportControlsButton::Next, Some(Button::Next)),
            (
                SystemMediaTransportControlsButton::Previous,
                Some(Button::Previous),
            ),
            (SystemMediaTransportControlsButton::Record, None),
        ] {
            assert_eq!(known(button), wanted);
        }
    }

    #[test]
    fn a_time_that_makes_no_sense_does_not_wrap() {
        assert_eq!(span(1_500).Duration, 15_000_000);
        assert_eq!(span(u64::MAX).Duration, i64::MAX);
    }
}
