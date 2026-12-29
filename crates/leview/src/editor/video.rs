//! What only a video has in its editor: its picture, which can be turned, and its sound, which can be taken away (FR-30).
//! Design: `video-editor-*`.

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Div, InteractiveElement, IntoElement, ParentElement, Role, StatefulInteractiveElement,
    Styled, canvas, div, px, rgb,
};
use leview_core::ipc::TrackKind;
use leview_core::trace;

use super::panel::{caption, column, wide};
use super::save_dialog::hint;
use super::trim::TrimEditor;
use crate::i18n::t;
use crate::player::BLACK;
use crate::ui::button::Button;
use crate::ui::icon::Icon;
use crate::ui::switch::Switch;
use crate::ui::tokens::space;

impl TrimEditor {
    pub(super) fn turn_options(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let button = |id, icon, label, quarters: i8, cx: &mut Context<Self>| {
            let press = Self::press(cx, move |this, cx| {
                this.act(None, |edit| edit.turn(quarters), cx);
            });
            wide(Button::new(id, t(cx, label)).icon(icon).on_click(press))
        };
        let left = button("turn-left", Icon::RotateLeft, "edit-left", -1, cx);
        let right = button("turn-right", Icon::RotateRight, "edit-right", 1, cx);
        let label = t(cx, "edit-turn");
        let is_slow = self
            .known
            .as_ref()
            .is_some_and(|known| known.contents.turning_compresses());
        let slow = is_slow.then(|| {
            let text = t(cx, "trim-turn-slow");
            hint("trim-turn-slow", Icon::Info, text, cx)
        });
        column(space::S8)
            .id("edit-turn")
            .role(Role::Group)
            .aria_label(label.clone())
            .child(caption(label, cx))
            .child(div().flex().gap(px(space::S8)).child(left).child(right))
            .children(slow)
    }

    pub(super) fn sound_option(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        // While its file is let go of, the player knows no tracks.
        let has_sound = match &self.known {
            Some(known) => known.contents.has_sound(),
            None => {
                let playback = self.playback.read(cx);
                playback.tracks(TrackKind::Audio).next().is_some()
            }
        };
        let label = t(cx, "trim-mute");
        let this = cx.weak_entity();
        has_sound.then(|| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S8))
                .child(div().min_w_0().child(label.clone()))
                .child(Switch::new(
                    "trim-mute",
                    label,
                    self.edit().mute,
                    move |mute, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            if !window.last_input_was_keyboard() {
                                window.focus(&this.focus, cx);
                            }
                            this.act(None, |edit| edit.mute = mute, cx);
                        });
                    },
                ))
        })
    }

    /// Where the player draws the video, under everything else.
    pub(super) fn video(&self, cx: &mut Context<Self>) -> Div {
        let shows_picture = self.playback.read(cx).has_picture();
        let playback = self.playback.clone();
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            // Over the video there is nothing, so that it is seen.
            .when(!shows_picture, |stage| stage.bg(rgb(BLACK)))
            .child(
                div()
                    .id("video")
                    .debug_selector(|| "video".to_owned())
                    .role(Role::Video)
                    .accessibility_id("video")
                    .aria_label(self.name.clone())
                    .absolute()
                    .inset_0(),
            )
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let covered = playback.update(cx, |playback, _| {
                            playback
                                .surface()
                                .map_or(Ok(()), |surface| surface.cover(bounds, window))
                        });
                        if let Err(error) = covered {
                            trace::failure("surface_failed", &error);
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
    }
}
