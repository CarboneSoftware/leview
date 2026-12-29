//! What only a song has in its editor: its cover, small, and its texts (FR-37). The rest is that of a video. Design:
//! `audio-editor-*`.

use gpui::{App, Div, Entity, ParentElement, Styled, Window, px};

use super::NAMELESS;
use crate::ui::frame::stage;
use crate::windows::music::{MusicView, SMALL_COVER};

/// The side of the cover where the strip and its buttons, or the panel, leave little room.
const LEAST_COVER: f32 = 96.0;

/// The song that is edited, as `music` knows it.
pub(super) fn song(music: &Entity<MusicView>, window: &Window, cx: &App) -> Div {
    let side = if window.viewport_size().width < px(NAMELESS) {
        LEAST_COVER
    } else {
        SMALL_COVER
    };
    stage(cx)
        .relative()
        .min_h_0()
        .children(music.read(cx).edited(side, cx))
}
