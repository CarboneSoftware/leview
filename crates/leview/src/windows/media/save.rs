//! "Save as": the image of the window is saved from it, and the window then shows what was saved (FR-18).

use gpui::{App, AppContext, Context, Entity, FocusHandle, Subscription, Window};

use super::{MediaWindow, SaveAs};
use crate::editor::save_dialog::{SaveDialog, SaveEvent, Subject};
use crate::opening::Opening;
use crate::viewer::file_error::file_name;
use crate::windows::file_notice::Said;

/// The image that the user is saving.
pub(super) struct Saving {
    pub(super) dialog: Entity<SaveDialog>,
    pub(super) focus: FocusHandle,
    /// The animation was playing, and goes on if nothing is saved.
    was_playing: bool,
    _events: Subscription,
}

impl MediaWindow {
    pub(super) fn save_as(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(path), Some(image), Some(images)) = (
            self.file_at_hand(cx),
            self.image().cloned(),
            self.images.clone(),
        ) else {
            return;
        };
        self.say(None, cx);
        self.held_files = None;
        // The frame that is saved is the one that the user goes on seeing.
        let was_playing = image.read(cx).is_playing() == Some(true);
        if was_playing {
            image.update(cx, |image, cx| image.play_or_pause(window, cx));
        }
        let image = image.read(cx);
        let info = image.info().clone();
        let subject = Subject {
            path,
            file: image.file(),
            size: [info.width, info.height],
            info,
            is_edited: false,
            frame: image.frame(),
            images,
        };
        let dialog = cx.new(|cx| SaveDialog::new(subject, window, cx));
        let events = cx.subscribe_in(&dialog, window, |this, _, event, window, cx| match event {
            SaveEvent::Closed => this.leave_saving(window, cx),
            SaveEvent::CloseWindow => window.remove_window(),
            SaveEvent::Saved {
                path,
                is_copy,
                leftover,
            } => {
                this.saving = None;
                this.show(Opening::from(path.clone()), window, cx);
                let leftover = leftover.as_deref().map(file_name);
                let said = if *is_copy {
                    Said::Saved(leftover)
                } else {
                    Said::Replaced(file_name(path), leftover)
                };
                this.say(Some(said), cx);
            }
        });
        self.saving = Some(Saving {
            focus: dialog.read(cx).focus().clone(),
            dialog,
            was_playing,
            _events: events,
        });
        cx.notify();
    }

    fn leave_saving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(saving) = self.saving.take() else {
            return;
        };
        if saving.was_playing
            && let Some(image) = self.image().cloned()
        {
            image.update(cx, |image, cx| image.play_or_pause(window, cx));
        }
        let focus = self.right_focus(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Whether the window can close now. If it is saving, the user is asked first (BR-08).
    pub(super) fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(saving) = &self.saving else {
            return true;
        };
        let dialog = saving.dialog.clone();
        dialog.update(cx, |dialog, cx| dialog.may_close(window, cx))
    }

    /// Asks before the window closes, however the user closes it.
    pub(super) fn guard_closing(window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.may_close(window, cx))
                .unwrap_or(true)
        });
    }
}
