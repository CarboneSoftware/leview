//! "Save as": the image of the window, or the video or the song that is being edited, is saved from it, and the window then shows what
//! was saved (FR-18).

use std::path::Path;

use gpui::{App, AppContext, Context, Entity, FocusHandle, SharedString, Subscription, Window};
use leview_core::ipc::ImageInfo;
use leview_core::trace;
use leview_win::messages::hold_session;

use super::edit::{Editor, Intent};
use super::{MediaWindow, SaveAs};
use crate::editor::save_dialog::{SaveDialog, SaveEvent, Subject};
use crate::i18n::t_with;
use crate::opening::Opening;
use crate::print::PrintDialog;
use crate::viewer::file_error::file_name;
use crate::windows::file_notice::Said;

/// The image that the user is saving.
pub(super) struct Saving {
    pub(super) dialog: Entity<SaveDialog>,
    pub(super) focus: FocusHandle,
    /// The animation or the video was playing, and goes on if nothing is saved.
    was_playing: bool,
    /// What the user wanted to do when asked about the edits.
    after: Option<Intent>,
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
        // The editor says itself what there is to save.
        if self.editing.is_some() {
            return;
        }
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
            edited: None,
            taken: None,
            film: None,
            frame: image.frame(),
            images,
        };
        self.open_saving(subject, was_playing, None, window, cx);
    }

    /// Saves what the editor has. `after` is what the user wanted to do when asked about the edits.
    pub(super) fn save_edits(
        &mut self,
        after: Option<Intent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.trimming().is_some() {
            return self.save_trimmed(after, window, cx);
        }
        let again = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.save_edits(after, window, cx);
        };
        if self.waits_for_editor(window, cx, again) {
            return;
        }
        let (Some(path), Some(image), Some(images), Some(editing)) = (
            self.file_at_hand(cx),
            self.image().cloned(),
            self.images.clone(),
            &self.editing,
        ) else {
            return;
        };
        let Editor::Image(editor) = editing.editor.clone() else {
            return;
        };
        let Some((edited, size)) = editor.update(cx, |editor, cx| editor.take_edits(cx)) else {
            return;
        };
        let image = image.read(cx);
        let info = ImageInfo {
            has_alpha: edited.picture.has_alpha,
            ..image.info().clone()
        };
        let subject = Subject {
            path,
            file: image.file(),
            size,
            info,
            edited: Some(edited),
            taken: None,
            film: None,
            frame: None,
            images,
        };
        self.open_saving(subject, false, after, window, cx);
    }

    pub(super) fn open_saving(
        &mut self,
        subject: Subject,
        was_playing: bool,
        after: Option<Intent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.say(None, cx);
        self.held_files = None;
        let is_frame = subject.taken.is_some();
        let dialog = cx.new(|cx| SaveDialog::new(subject, window, cx));
        let events = cx.subscribe_in(
            &dialog,
            window,
            move |this, _, event, window, cx| match event {
                SaveEvent::Closed => this.leave_saving(window, cx),
                SaveEvent::Cancelled => {
                    this.leave_saving(window, cx);
                    this.say(Some(Said::NotSaved), cx);
                }
                SaveEvent::CloseWindow => window.remove_window(),
                SaveEvent::Saved {
                    path,
                    is_copy,
                    leftover,
                    is_exposed,
                    is_too_late,
                } => {
                    let leftover = leftover.as_deref().map(file_name);
                    if is_frame {
                        // The video goes on being that of the window.
                        this.leave_saving(window, cx);
                        return this.say(Some(Said::FrameSaved(path.clone(), leftover)), cx);
                    }
                    let after = this.saving.take().and_then(|saving| saving.after);
                    // Whoever has cancelled it to close the window has to know that it was saved.
                    let after = after.filter(|_| !is_too_late);
                    let remains = (leftover, *is_exposed);
                    this.go_on_after_saving(path, *is_copy, remains, after, window, cx);
                }
            },
        );
        let guarded = Self::guarded(&dialog, events, cx);
        self.saving = Some(Saving {
            focus: dialog.read(cx).focus().clone(),
            dialog,
            was_playing,
            after,
            _events: guarded,
        });
        cx.notify();
    }

    /// Does what the user wanted before being asked about the edits or, if it was nothing else, shows what was saved.
    fn go_on_after_saving(
        &mut self,
        path: &Path,
        is_copy: bool,
        (leftover, is_exposed): (Option<SharedString>, bool),
        after: Option<Intent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let said = |copy: fn(Option<SharedString>) -> Said| {
            if is_exposed {
                Said::Exposed(file_name(path), leftover.clone())
            } else if is_copy {
                copy(leftover.clone())
            } else {
                Said::Replaced(file_name(path), leftover.clone())
            }
        };
        match after {
            // Nobody would see what has to be said of the old file.
            Some(Intent::Close) if leftover.is_none() && !is_exposed => window.remove_window(),
            Some(Intent::Browse(steps)) if self.can_browse(steps, cx) => {
                self.forget_replaced(path, is_copy, cx);
                self.carry_out(Intent::Browse(steps), window, cx);
                self.say(Some(said(Said::SavedBefore)), cx);
            }
            _ if let Some(music) = self.music().cloned() => {
                // The songs that go with it go on being the same.
                self.carry_out(Intent::Leave, window, cx);
                self.forget_replaced(path, is_copy, cx);
                music.update(cx, |music, cx| music.play_saved(path, window, cx));
                self.say(Some(said(Said::Saved)), cx);
            }
            _ => {
                // What played the original, if it is a video, ends and says how loud it was.
                self.leave(window, cx);
                self.show(Opening::from(path.to_owned()), window, cx);
                self.say(Some(said(Said::Saved)), cx);
            }
        }
    }

    /// What is known of a song that was replaced is not true any more.
    fn forget_replaced(&self, path: &Path, is_copy: bool, cx: &mut Context<Self>) {
        let Some(music) = self.music().filter(|_| !is_copy).cloned() else {
            return;
        };
        music.update(cx, |music, cx| music.forget(path, cx));
        if let Some((info, _)) = &self.info {
            info.update(cx, |info, cx| info.read_again(cx));
        }
    }

    fn leave_saving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(saving) = self.saving.take() else {
            return;
        };
        if saving.was_playing {
            match self.image().cloned() {
                Some(image) => image.update(cx, |image, cx| image.play_or_pause(window, cx)),
                None => self.resume_video(cx),
            }
        }
        self.play_trimmed_again(window, cx);
        let focus = self.right_focus(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Whether the window can close now. If it is saving, or has edits that are not saved, the user is asked first (BR-08).
    pub(super) fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(may_close) = self.closes_during_update(cx) {
            return may_close;
        }
        if let Some(saving) = &self.saving {
            let dialog = saving.dialog.clone();
            if !dialog.update(cx, |dialog, cx| dialog.may_close(window, cx)) {
                return false;
            }
        }
        if let Some(printing) = &self.printing
            && !printing.dialog.clone().update(cx, PrintDialog::may_close)
        {
            return false;
        }
        if !self.has_edits(cx) {
            return true;
        }
        // The question takes the place of the dialog that was saving them.
        self.saving = None;
        self.printing = None;
        self.play_trimmed_again(window, cx);
        self.finish_editing(Intent::Close, window, cx);
        false
    }

    /// While something here would be lost, Windows does not end the session without the user knowing why. After that, the
    /// window asks as if it were being closed. It does not wait to be drawn, because a window that is minimised may not be.
    pub(super) fn guard_session(&mut self, cx: &App) {
        let name = self.file.as_ref().map(|file| file_name(&file.path));
        let reason = name.and_then(|name| {
            let reason = if self.is_working(cx) {
                "session-working"
            } else if self.has_edits(cx) {
                "edit-leave-text"
            } else {
                return None;
            };
            Some(t_with(cx, reason, "name", name.to_string()))
        });
        if reason == self.session_reason {
            return;
        }
        if let Some(handle) = self.native
            && let Err(error) = hold_session(handle, reason.as_deref())
        {
            trace::failure("session_not_held", &error);
        }
        self.session_reason = reason;
    }

    /// The session also follows what happens in an editor or a dialog, whose `events` these are.
    pub(super) fn guarded<T: 'static>(
        entity: &Entity<T>,
        events: Subscription,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let changes = cx.observe(entity, |this, _, cx| this.guard_session(cx));
        Subscription::join(events, changes)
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
