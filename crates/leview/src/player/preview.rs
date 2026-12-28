//! The small picture over the timeline (FR-24). Only the last point under the pointer matters, and nothing is asked for
//! while the pointer is somewhere else. Design: `video-player-timeline-preview` and `-pending`.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, RenderImage, Role,
    StatefulInteractiveElement, Styled, Task, Window, div, img, px,
};
use image::{Frame, RgbaImage};
use leview_core::ipc::MediaCommand;
use leview_core::picture::Size;
use leview_core::trace;

use super::playback::{Playback, PlaybackEvent};
use crate::i18n::t;
use crate::ui::tokens::radius;
use crate::workers::Whole;

/// The most that a picture takes, in design pixels.
const PLACE: [f32; 2] = [192.0, 108.0];
/// How long the picture of the point before stays while the one of this point is on its way, so that it does not blink.
const STALE: Duration = Duration::from_millis(250);

/// What there is over the timeline.
#[derive(Default)]
pub struct Preview {
    /// The point under the pointer, in milliseconds.
    asked: Option<u64>,
    /// The last picture that came, its point and its size.
    shown: Option<Shown>,
    /// Takes away a picture that is of another point.
    fading: Option<Task<()>>,
}

struct Shown {
    ms: u64,
    size: Size,
    pixels: Arc<RenderImage>,
}

impl Playback {
    /// The pointer is over that point of the timeline of a video.
    pub fn look_at(&mut self, ms: u64, window: &Window, cx: &mut Context<Self>) {
        if !self.has_picture() || self.preview.asked == Some(ms) {
            return;
        }
        if self.preview.asked.is_none() {
            // It was of the last time that somebody looked.
            self.forget_picture(cx);
        }
        self.preview.asked = Some(ms);
        trace::count("preview_asked", ms);
        let scale = window.scale_factor();
        self.send(MediaCommand::Preview {
            ms,
            size: PLACE.map(|side| (side * scale).round().max(1.0) as u32),
            // It is made when the command is sent.
            section: 0,
        });
        self.fade(cx);
    }

    /// The pointer is not there any more. What was being done for it stops.
    pub fn look_away(&mut self, cx: &mut Context<Self>) {
        if self.preview.asked.take().is_some() {
            self.send(MediaCommand::PreviewEnd);
            self.forget_picture(cx);
        }
    }

    /// The picture that is over the timeline now, if there is one.
    pub fn preview(&self, cx: &App) -> Option<AnyElement> {
        let Shown { size, pixels, .. } = self.preview.shown.as_ref()?;
        let [width, height] = size.map(|side| side.max(1) as f32);
        let times = (PLACE[0] / width).min(PLACE[1] / height);
        // The label around it has a border, and this goes inside.
        let corner = px(radius::CONTROL - 1.0);
        let picture = div()
            .id("timeline-picture")
            .debug_selector(|| "timeline-picture".to_owned())
            .role(Role::Image)
            .accessibility_id("timeline-picture")
            .aria_label(t(cx, "player-preview"))
            .child(
                img(pixels.clone())
                    .w(px(width * times))
                    .h(px(height * times))
                    .rounded_tl(corner)
                    .rounded_tr(corner),
            );
        Some(picture.into_any_element())
    }

    /// A picture has come, or it is known that there is none.
    pub(super) fn previewed(&mut self, ms: u64, picture: Option<Whole>, cx: &mut Context<Self>) {
        let Some(asked) = self.preview.asked else {
            return;
        };
        let Some(Whole { size, bytes }) = picture else {
            if ms == asked {
                self.forget_picture(cx);
                cx.emit(PlaybackEvent::Previewed(None));
            }
            return;
        };
        let Some(pixels) = RgbaImage::from_raw(size[0], size[1], bytes) else {
            return;
        };
        self.forget_picture(cx);
        self.preview.shown = Some(Shown {
            ms,
            size,
            pixels: Arc::new(RenderImage::new([Frame::new(pixels)])),
        });
        self.fade(cx);
        cx.emit(PlaybackEvent::Previewed(Some(ms)));
    }

    /// Takes the picture away in a while, unless the one of the point under the pointer comes before.
    fn fade(&mut self, cx: &mut Context<Self>) {
        let shown = self.preview.shown.as_ref().map(|shown| shown.ms);
        if shown.is_none() || shown == self.preview.asked {
            self.preview.fading = None;
        } else if self.preview.fading.is_none() {
            self.preview.fading = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STALE).await;
                let _ = this.update(cx, |this, cx| {
                    this.forget_picture(cx);
                    cx.emit(PlaybackEvent::Previewed(None));
                });
            }));
        }
    }

    /// Its pixels are also in the memory of the graphics card.
    pub(super) fn forget_picture(&mut self, cx: &mut App) {
        self.preview.fading = None;
        if let Some(Shown { pixels, .. }) = self.preview.shown.take() {
            cx.drop_image(pixels, None);
        }
    }
}
