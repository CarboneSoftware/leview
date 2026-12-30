//! The image, the video or the song of the window is edited in it, and nobody leaves its edits behind without being asked
//! (FR-11).

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, IntoElement, Subscription, Window,
};

use super::{EditFile, MediaWindow, View};
use crate::editor::trim::TrimEditor;
use crate::editor::{EditorEvent, ImageEditor, Start};
use crate::file_actions::Reason;
use crate::i18n::{t, t_with};
use crate::ui::button::{Button, IconButton};
use crate::ui::dialog::Dialog;
use crate::viewer::file_error::file_name;
use crate::windows::file_notice::{Action, Said};
use crate::windows::more::{self, Editable};

/// Why the user leaves the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Intent {
    /// To see the image as it is.
    Leave,
    /// To close the window.
    Close,
    /// To go so many files further on, or back.
    Browse(isize),
}

/// What the file is edited with.
#[derive(Clone)]
pub(super) enum Editor {
    Image(Entity<ImageEditor>),
    /// Of a video or a song.
    Trim(Entity<TrimEditor>),
}

impl Editor {
    pub(super) fn view(&self) -> AnyElement {
        match self {
            Self::Image(editor) => editor.clone().into_any_element(),
            Self::Trim(editor) => editor.clone().into_any_element(),
        }
    }

    fn is_edited(&self, cx: &App) -> bool {
        match self {
            Self::Image(editor) => editor.read(cx).is_edited(),
            Self::Trim(editor) => editor.read(cx).is_edited(),
        }
    }

    fn can_save(&self, cx: &App) -> bool {
        match self {
            Self::Image(editor) => editor.read(cx).can_save(),
            Self::Trim(editor) => editor.read(cx).can_save(),
        }
    }
}

pub(super) struct Editing {
    pub(super) editor: Editor,
    /// The user is being asked what to do with the edits before this.
    question: Option<(Intent, FocusHandle)>,
    /// What the user wants to do after a save that has to wait.
    pub(super) after: Option<Intent>,
    _events: Subscription,
}

impl Editing {
    pub(super) fn new(editor: Editor, events: Subscription) -> Self {
        Self {
            editor,
            question: None,
            after: None,
            _events: events,
        }
    }

    #[cfg(test)]
    pub(super) fn image(&self) -> &Entity<ImageEditor> {
        match &self.editor {
            Editor::Image(editor) => editor,
            Editor::Trim(_) => panic!("it is not an image"),
        }
    }

    pub(super) fn trim(&self) -> Option<&Entity<TrimEditor>> {
        match &self.editor {
            Editor::Image(_) => None,
            Editor::Trim(editor) => Some(editor),
        }
    }

    /// That of the text that is being written, of what is selected or of the editor, in this order.
    pub(super) fn focus(&self, cx: &App) -> FocusHandle {
        match &self.editor {
            Editor::Image(editor) => editor.read(cx).home(),
            Editor::Trim(editor) => editor.read(cx).focus().clone(),
        }
    }

    pub(super) fn question_focus(&self) -> Option<&FocusHandle> {
        self.question.as_ref().map(|(_, focus)| focus)
    }
}

impl MediaWindow {
    /// The button of the title bar. An image that moves cannot be edited, and it says so.
    pub(super) fn edit_button(&self, cx: &App) -> Option<IconButton> {
        let file = self.file.as_ref()?;
        let is_late = file.change.as_ref().is_some_and(|change| change.late);
        let editable = match &file.view {
            View::Image(image) if image.read(cx).info().animated => {
                Editable::Never(t(cx, "edit-animated"))
            }
            View::Opening if is_late => Editable::Waiting,
            View::Image(_) | View::Opening => Editable::Now,
            // The players have their own.
            View::Player { .. } | View::Music { .. } | View::Failed(_) => return None,
        };
        Some(more::edit_button(&self.focus, editable, false, cx))
    }

    pub(super) fn edit_file(&mut self, _: &EditFile, window: &mut Window, cx: &mut Context<Self>) {
        if self.player().is_some() || self.music().is_some() {
            return self.trim(window, cx);
        }
        // Its button is there from the first instant, before the image.
        if let Some(file) = self.file.as_mut().filter(|file| file.change.is_some()) {
            file.wants_edit = self.editing.is_none();
            return;
        }
        let (Some(path), Some(image), Some(images), None) = (
            self.file_at_hand(cx),
            self.image().cloned(),
            self.images.clone(),
            &self.editing,
        ) else {
            return;
        };
        let image = image.read(cx);
        if image.info().animated {
            return self.say(Some(Said::NotEditable), cx);
        }
        let (pixels, drawing) = image.whole();
        let start = Start {
            name: file_name(&path),
            info: image.info().clone(),
            images,
            pixels,
            drawing,
            notice: self.notice.clone(),
        };
        self.say(None, cx);
        // Its tools are in the bars.
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        let editor = cx.new(|cx| ImageEditor::new(start, window, cx));
        let events = cx.subscribe_in(&editor, window, |this, _, event, window, cx| match event {
            EditorEvent::Leave => this.finish_editing(Intent::Leave, window, cx),
            EditorEvent::Save => this.save_edits(None, window, cx),
            EditorEvent::Failed(error) => {
                let Some(file) = &this.file else {
                    return;
                };
                let said = Said::Failed {
                    what: Action::Edit,
                    name: file_name(&file.path),
                    reason: Reason::from(error.clone()),
                };
                this.carry_out(Intent::Leave, window, cx);
                this.say(Some(said), cx);
            }
        });
        let events = Self::guarded(&editor, events, cx);
        let editing = Editing::new(Editor::Image(editor), events);
        window.focus(&editing.focus(cx), cx);
        self.editing = Some(editing);
        cx.notify();
    }

    /// Does something when the editor has done all that the user did before, if it is still at it. It says whether it is.
    pub(super) fn waits_for_editor(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        let editor = self.editing.as_ref().map(|editing| editing.editor.clone());
        let Some(Editor::Image(editor)) = editor else {
            return false;
        };
        if !editor.read(cx).is_busy() {
            return false;
        }
        let this = cx.weak_entity();
        editor.update(cx, |editor, cx| {
            editor.when_done(window, cx, move |window, cx| {
                let _ = this.update(cx, |this, cx| act(this, window, cx));
            });
        });
        true
    }

    /// Whether there are edits that nobody has saved, or something that may still be one.
    pub(super) fn has_edits(&self, cx: &App) -> bool {
        let editing = self.editing.as_ref();
        editing.is_some_and(|editing| editing.editor.is_edited(cx))
    }

    /// Whether there is a file on that side.
    pub(super) fn can_browse(&self, steps: isize, cx: &App) -> bool {
        let [has_previous, has_next] = match self.music().map(|music| music.read(cx).queue()) {
            Some(queue) => [queue.has_previous(), queue.has_next()],
            None => self.can_go(),
        };
        if steps < 0 { has_previous } else { has_next }
    }

    /// Leaves the editor. If it has edits, the user is asked first.
    pub(super) fn finish_editing(
        &mut self,
        intent: Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // There is nothing to ask if there is nowhere to go.
        if matches!(intent, Intent::Browse(steps) if !self.can_browse(steps, cx)) {
            return;
        }
        let again = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.finish_editing(intent, window, cx);
        };
        if self.waits_for_editor(window, cx, again) {
            return;
        }
        if !self.has_edits(cx) {
            return self.carry_out(intent, window, cx);
        }
        let focus = cx.focus_handle();
        self.held_files = None;
        if let Some(editing) = &mut self.editing {
            editing.question = Some((intent, focus));
        }
        // Another question may be waiting for its answer.
        let focus = self.right_focus(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Leaves the editor and its edits.
    pub(super) fn carry_out(
        &mut self,
        intent: Intent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editing = self.editing.take();
        if let Some(editor) = editing.as_ref().and_then(Editing::trim) {
            self.end_trimming(editor, window, cx);
        }
        let focus = self.right_focus(cx);
        window.focus(&focus, cx);
        cx.notify();
        match intent {
            Intent::Leave => {}
            Intent::Close => window.remove_window(),
            Intent::Browse(steps) => match self.music().cloned() {
                // It is known that it is to another one.
                Some(music) => {
                    self.say(None, cx);
                    music.update(cx, |music, cx| music.go(steps, window, cx));
                }
                None => self.browse(steps, window, cx),
            },
        }
    }

    /// What to do with the edits. Design: `image-editor-leave-*`.
    pub(super) fn leaving_dialog(&self, cx: &mut Context<Self>) -> Option<Dialog> {
        let editing = self.editing.as_ref()?;
        let (_, focus) = editing.question.as_ref()?;
        let can_save = editing.editor.can_save(cx);
        let name = file_name(&self.file.as_ref()?.path).to_string();
        let on = |act: fn(&mut Self, Intent, &mut Window, &mut Context<Self>)| {
            let this = cx.weak_entity();
            move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    let editing = this.editing.as_mut();
                    let question = editing.and_then(|editing| editing.question.take());
                    if let Some((intent, _)) = question {
                        act(this, intent, window, cx);
                    }
                });
            }
        };
        let stay = |this: &mut Self, _, window: &mut Window, cx: &mut Context<Self>| {
            let focus = this.right_focus(cx);
            window.focus(&focus, cx);
            cx.notify();
        };
        let press = on(stay);
        let dialog = Dialog::new(
            focus.clone(),
            t(cx, "edit-leave-title"),
            t_with(cx, "edit-leave-text", "name", name),
            t(cx, "edit-leave-save"),
            on(|this, intent, window, cx| {
                // To leave is only to see what was saved, which is what happens anyway.
                let after = Some(intent).filter(|intent| *intent != Intent::Leave);
                this.save_edits(after, window, cx);
            }),
            on(stay),
            cx,
        );
        Some(
            dialog
                // Not until the pixels of the image are there, or what there is in the video is known.
                .waiting(!can_save)
                .other(t(cx, "edit-leave-discard"), on(Self::carry_out))
                .aside(
                    Button::new("edit-stay", t(cx, "edit-leave-stay"))
                        .shortcut(t(cx, "shortcut-cancel"))
                        .on_click(move |_, window, cx| press(window, cx)),
                ),
        )
    }
}
