//! A long video remembers where the user left it, and offers to go on from there (FR-27). It plays from its beginning in the
//! meantime. Design: `video-player-continue`.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{App, ClickEvent, Context, Task, Window};
use leview_core::history::{is_halfway, is_long};
use leview_core::trace;

use super::PlayerView;
use super::playback::Playback;
use super::time;
use crate::history::{Seen, VideoHistory};
use crate::i18n::t_with;
use crate::opening::received;
use crate::ui::button::Button;
use crate::ui::notice::Notice;

/// The offer is on screen for ten seconds, and the frames in which it comes and goes do not count.
const OFFER: Duration = Duration::from_millis(10_500);

/// What is known of where a video was left.
pub(super) struct Resume {
    /// Nothing until its drive has answered.
    seen: Option<Seen>,
    _looking: Task<()>,
    /// The point that is offered now.
    offer: Option<u64>,
    _ending: Task<()>,
}

impl Resume {
    /// `is_first` if it has just been opened. One that goes on from where it was needs no offer.
    pub(super) fn new(path: PathBuf, is_first: bool, cx: &mut Context<PlayerView>) -> Self {
        let looking = VideoHistory::of(cx).look(path);
        Self {
            seen: None,
            _looking: cx.spawn(async move |this, cx| {
                let Ok(mut seen) = received(looking.await) else {
                    return;
                };
                if !is_first {
                    seen.left_at = None;
                }
                let _ = this.update(cx, |this, cx| {
                    this.resume.seen = Some(seen);
                    this.offer_to_resume(cx);
                });
            }),
            offer: None,
            _ending: Task::ready(()),
        }
    }
}

impl PlayerView {
    /// Offers it once, when the video is on screen and it is known where it was left.
    pub(super) fn offer_to_resume(&mut self, cx: &mut Context<Self>) {
        if self.is_aside {
            return;
        }
        let playback = self.playback.read(cx);
        let Some(duration) = playback.duration_ms().filter(|_| playback.has_picture()) else {
            return;
        };
        let left_at = self
            .resume
            .seen
            .as_mut()
            .and_then(|seen| seen.left_at.take());
        // The one that is there now can have another length.
        let left_at = left_at.filter(|left_at| is_halfway(*left_at, duration));
        let Some(left_at) = left_at.filter(|_| VideoHistory::is_on(cx)) else {
            return;
        };
        trace::count("resume_offered", left_at);
        self.resume.offer = Some(left_at);
        self.resume._ending = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(OFFER).await;
            let _ = this.update(cx, |this, cx| {
                this.resume.offer = None;
                cx.notify();
            });
        });
        cx.notify();
    }

    /// The user is doing something else with it.
    pub(super) fn withdraw_offer(&mut self) {
        self.resume.offer = None;
    }

    fn end_offer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<u64> {
        // The button that was pressed goes away.
        window.focus(&self.focus, cx);
        cx.notify();
        self.resume.offer.take()
    }

    fn continue_from_there(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ms) = self.end_offer(window, cx) {
            self.playback
                .update(cx, |playback, cx| playback.jump(ms, true, cx));
        }
    }

    pub(super) fn offer(&self, cx: &mut Context<Self>) -> Option<Notice> {
        let ms = self.resume.offer.filter(|_| VideoHistory::is_on(cx))?;
        // With hours only if that point has them, unlike the times of the bar.
        let at = time::clock(ms / 1000, ms / 1000);
        let accept = Button::new("resume", t_with(cx, "player-continue", "time", at.clone()))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.continue_from_there(window, cx);
            }));
        let dismiss = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.end_offer(window, cx);
        });
        let text = t_with(cx, "player-left-at", "time", at);
        let notice = Notice::message(text, dismiss, cx).action(accept);
        Some(notice.named("resume-notice", "resume-dismiss"))
    }

    /// Remembers where the video is, if it is a long one and the user wants that. It is called when the view goes away: with
    /// its window, with another file or before the program ends.
    pub fn remember(&self, cx: &App) {
        let playback: &Playback = self.playback.read(cx);
        let (Some(seen), Some(duration)) = (&self.resume.seen, playback.duration_ms()) else {
            return;
        };
        if !playback.has_picture() || !is_long(duration) || !VideoHistory::is_on(cx) {
            return;
        }
        let position = if playback.state().ended {
            duration
        } else {
            playback.position_ms()
        };
        VideoHistory::of(cx).leave(seen.video.clone(), position, duration);
    }
}
