//! The media controls of Windows and the media keys, for what plays in a window (FR-38).

use gpui::{Context, Task, Window};
use leview_win::smtc::{About, Button, Status};

use super::MediaWindow;
use crate::player::media_controls::{ControlTools, Told};

pub(super) struct WindowControls {
    told: Told,
    _pressed: Task<()>,
}

impl MediaWindow {
    /// Tells Windows how what plays here is now. During a change of file nothing is told: without a player for a
    /// moment, the next press of a key would be for the one of another window.
    pub(super) fn tell_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let playback = if let Some(player) = self.player() {
            player.read(cx).playback().clone()
        } else if let Some(music) = self.music() {
            music.read(cx).playback().clone()
        } else {
            return self.follow_controls(None, cx);
        };
        let is_shown = |controls: &WindowControls| controls.told.is_shown();
        let was_shown = self.controls.as_ref().is_some_and(is_shown);
        let playback = playback.read(cx);
        // The first time, until it is known that it plays.
        if !playback.is_ready() && !was_shown {
            return;
        }
        let (about, can_go) = if let Some(player) = self.player() {
            let name = self.file.as_ref().map(|file| file.name.to_string());
            let about = About {
                is_video: true,
                title: name.unwrap_or_default(),
                artist: None,
                album: None,
                cover: None,
            };
            (about, player.read(cx).can_go())
        } else if let Some(music) = self.music().map(|music| music.read(cx)) {
            // Its tags are on their way.
            let Some(about) = music.about() else {
                return;
            };
            (about.clone(), music.can_go(cx))
        } else {
            return;
        };
        let state = playback.state();
        let status = Status {
            about,
            // While it opens, it is about to play.
            is_playing: playback.is_open() && !state.paused && !state.ended,
            can_go,
            position_ms: match playback.duration_ms() {
                Some(duration) if state.ended => duration,
                _ => playback.position_ms(),
            },
            duration_ms: playback.duration_ms(),
            speed: playback.speed().value(),
        };
        if self.controls.is_none() {
            let start = cx.global::<ControlTools>().0.clone();
            let Some((shows, mut pressed)) = start(window) else {
                return;
            };
            self.controls = Some(WindowControls {
                told: Told::new(shows),
                _pressed: cx.spawn_in(window, async move |this, cx| {
                    while let Ok(button) = pressed.recv().await {
                        let press =
                            |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                                this.press_control(button, window, cx);
                            };
                        if this.update_in(cx, press).is_err() {
                            break;
                        }
                    }
                }),
            });
        }
        self.follow_controls(Some(status), cx);
    }

    fn follow_controls(&mut self, status: Option<Status>, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if let Some(controls) = &mut self.controls {
            controls.told.follow(status, now);
        }
    }

    /// The user has pressed a media key, or a button of the media controls of Windows.
    fn press_control(&mut self, button: Button, window: &mut Window, cx: &mut Context<Self>) {
        let is_shown = |controls: &WindowControls| controls.told.is_shown();
        if !self.controls.as_ref().is_some_and(is_shown) {
            return;
        }
        let steps = match button {
            Button::Next => 1,
            Button::Previous => -1,
            Button::Play | Button::Pause => 0,
        };
        // Also during a change of file that takes long, when there is no player.
        if steps != 0 {
            return self.browse(steps, window, cx);
        }
        let playback = if let Some(player) = self.player() {
            player.read(cx).playback().clone()
        } else if let Some(music) = self.music() {
            music.read(cx).playback().clone()
        } else {
            return;
        };
        // Windows says which one it wants, and may be a little late.
        if playback.read(cx).is_playing() == (button == Button::Pause) {
            playback.update(cx, |playback, cx| playback.play_or_pause(cx));
        }
    }
}
