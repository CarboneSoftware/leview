//! "Print…": the image of the window goes to a printer, with the edits that nobody has saved yet (FR-19).

use gpui::{AppContext, Context, Entity, FocusHandle, Subscription, Window};

use super::edit::{Editing, Editor, Intent};
use super::{MediaWindow, PrintFile};
use crate::print::{PrintDialog, PrintEvent, Subject};
use crate::viewer::file_error::file_name;
use crate::windows::file_notice::{Action, Said};

/// The image that the user is printing.
pub(super) struct Printing {
    pub(super) dialog: Entity<PrintDialog>,
    pub(super) focus: FocusHandle,
    /// The animation was playing, and goes on afterwards.
    was_playing: bool,
    _events: Subscription,
}

impl MediaWindow {
    pub(super) fn print_file(
        &mut self,
        _: &PrintFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // What the user did before may be still to be done, and it has to be on paper.
        let again = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.print_file(&PrintFile, window, cx);
        };
        if self.waits_for_editor(window, cx, again) {
            return;
        }
        let (Some(path), Some(image), Some(images)) = (
            self.file_at_hand(cx),
            self.image().cloned(),
            self.images.clone(),
        ) else {
            return;
        };
        let (edit, canvas) = match &self.editing {
            Some(Editing {
                editor: Editor::Image(editor),
                ..
            }) => editor.read(cx).to_print(),
            _ => Default::default(),
        };
        // The frame that is printed is the one that the user goes on seeing.
        let was_playing = image.read(cx).is_playing() == Some(true);
        if was_playing {
            image.update(cx, |image, cx| image.play_or_pause(window, cx));
        }
        let image = image.read(cx);
        let info = image.info();
        let subject = Subject {
            name: file_name(&path),
            size: edit.size([info.width, info.height]),
            density: info.density,
            edit,
            canvas,
            images,
            frame: image.frame(),
        };
        self.say(None, cx);
        self.held_files = None;
        let dialog = cx.new(|cx| PrintDialog::new(subject, window, cx));
        let events = cx.subscribe_in(&dialog, window, |this, _, event, window, cx| {
            let said = match event {
                PrintEvent::Closed => None,
                PrintEvent::CloseWindow => {
                    this.leave_printing(window, cx);
                    // The edits are still not saved.
                    return this.finish_editing(Intent::Close, window, cx);
                }
                PrintEvent::Sent(printer) => Some(Said::Printed(printer.clone())),
                PrintEvent::Failed(printer, reason) => {
                    Some(Said::NotPrinted(printer.clone(), *reason))
                }
                PrintEvent::NoPicture(error) => this.file.as_ref().map(|file| Said::Failed {
                    what: Action::Print,
                    name: file_name(&file.path),
                    reason: error.clone().into(),
                }),
            };
            this.leave_printing(window, cx);
            this.say(said, cx);
        });
        let guarded = Self::guarded(&dialog, events, cx);
        self.printing = Some(Printing {
            focus: dialog.read(cx).focus().clone(),
            dialog,
            was_playing,
            _events: guarded,
        });
        cx.notify();
    }

    fn leave_printing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(printing) = self.printing.take() else {
            return;
        };
        if printing.was_playing
            && let Some(image) = self.image().cloned()
        {
            image.update(cx, |image, cx| image.play_or_pause(window, cx));
        }
        let focus = self.right_focus(cx);
        window.focus(&focus, cx);
        cx.notify();
    }
}
