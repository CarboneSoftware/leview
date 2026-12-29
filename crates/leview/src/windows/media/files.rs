//! What the user does with the file of the window: copy it, show it in its folder and delete it (FR-07).

use std::path::{Path, PathBuf};

use futures_channel::oneshot;
use gpui::{App, AppContext, Context, FocusHandle, Task, Window};
use leview_core::ErrorKind;
use leview_core::sequence;

use super::edit::Editing;
use super::update::Updating;
use super::{APP_NAME, CopyFile, DeleteFile, MediaWindow, ShowInFolder, View};
use crate::app::Underway;
use crate::file_actions::{Fate, FileTools, Judged, Outcome, Reason};
use crate::i18n::{t, t_with};
use crate::opening::{FolderSource, received};
use crate::player::playback::Place;
use crate::ui::dialog::Dialog;
use crate::viewer::file_error::file_name;
use crate::windows::file_notice::{Action, Said};

/// A file that the user wants to delete.
pub(super) struct Deletion {
    path: PathBuf,
    stage: Stage,
}

enum Stage {
    /// Windows is being asked where it would go.
    Asking { _answer: Task<()> },
    /// The user is being asked.
    Asked { judged: Judged, focus: FocusHandle },
    /// It is being deleted.
    Working,
}

impl Deletion {
    pub(super) fn focus(&self) -> Option<&FocusHandle> {
        match &self.stage {
            Stage::Asked { focus, .. } => Some(focus),
            _ => None,
        }
    }

    /// Whether the window has to stay with its file until it ends.
    pub(super) fn is_working(&self) -> bool {
        matches!(self.stage, Stage::Working)
    }
}

impl MediaWindow {
    /// Says what happened with a file, instead of what was said before.
    pub fn say(&self, said: Option<Said>, cx: &mut Context<Self>) {
        self.notice.update(cx, |notice, cx| notice.say(said, cx));
    }

    /// The file on screen, if something can be done with it now.
    pub(super) fn file_at_hand(&self, cx: &App) -> Option<PathBuf> {
        // During a change, what is on screen is not the file of the window.
        let file = self.file.as_ref().filter(|file| file.change.is_none())?;
        match &file.view {
            View::Image(_) | View::Player { .. } => Some(file.path.clone()),
            View::Music { view, .. } => Some(view.read(cx).queue().current().to_owned()),
            View::Opening | View::Failed(_) => None,
        }
        .filter(|_| self.deletion.is_none() && self.saving.is_none() && self.printing.is_none())
    }

    pub(super) fn copy_file(&mut self, _: &CopyFile, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.file_at_hand(cx).filter(|_| self.editing.is_none()) else {
            return;
        };
        // It is asked for now, because the user may go to another image.
        let images = self.image().and(self.images.clone());
        let picture = images.as_ref().map(|images| images.whole());
        self.say(None, cx);
        // The last copy that the user asks for is the one that stays.
        let (done, is_done) = oneshot::channel();
        let before = self.copying.replace(is_done);
        let files = cx.global::<FileTools>().0.clone();
        let name = file_name(&path);
        let is_picture = picture.is_some();
        let underway = Underway::new(cx);
        cx.spawn_in(window, async move |this, cx| {
            let picture = match picture {
                Some(picture) => received(picture.await).map(Some).map_err(Reason::from),
                None => Ok(None),
            };
            // Its worker is needed until here, even if the window has closed.
            drop(images);
            if let Some(before) = before {
                let _ = before.await;
            }
            let copied = match picture {
                Ok(picture) => {
                    cx.background_spawn(async move { files.copy(path, picture) })
                        .await
                }
                Err(reason) => Err(reason),
            };
            drop(done);
            let said = match copied {
                Ok(()) => Said::Copied { is_picture },
                Err(reason) => Said::Failed {
                    what: Action::Copy,
                    name,
                    reason,
                },
            };
            let _ = this.update(cx, |this, cx| this.say(Some(said), cx));
            drop(underway);
        })
        .detach();
    }

    pub(super) fn show_in_folder(
        &mut self,
        _: &ShowInFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One that cannot be opened has a folder too.
        let failed = self.file.as_ref().filter(|_| self.can_show());
        let failed = failed.filter(|file| matches!(file.view, View::Failed(_)));
        let failed = failed.map(|file| file.path.clone());
        if let Some(path) = self.file_at_hand(cx).or(failed) {
            self.show_path(path, window, cx);
        }
    }

    /// Opens the folder of a file, and says if it could not.
    pub(super) fn show_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.say(None, cx);
        let files = cx.global::<FileTools>().0.clone();
        let name = file_name(&path);
        let shown = cx.background_spawn(async move { files.show(path) });
        let underway = Underway::new(cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Err(reason) = shown.await {
                let said = Said::Failed {
                    what: Action::Show,
                    name,
                    reason,
                };
                let _ = this.update(cx, |this, cx| this.say(Some(said), cx));
            }
            drop(underway);
        })
        .detach();
    }

    /// Whether the file of the window is in a folder.
    pub(super) fn can_show(&self) -> bool {
        let view = self.file.as_ref().map(|file| &file.view);
        !matches!(view, None | Some(View::Failed(ErrorKind::NotFound)))
    }

    /// Asks the user before deleting the file, once it is known where it would go.
    pub(super) fn delete_file(
        &mut self,
        _: &DeleteFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.file_at_hand(cx).filter(|_| self.editing.is_none()) else {
            return;
        };
        self.say(None, cx);
        self.look_into(path, window, cx);
    }

    /// Finds out where a file would go, and then asks the user.
    fn look_into(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let files = cx.global::<FileTools>().0.clone();
        let of = path.clone();
        let judged = cx.background_spawn(async move { files.fate(&of) });
        let answer = cx.spawn_in(window, async move |this, cx| {
            let judged = judged.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(Deletion { path, .. }) = this.deletion.take() else {
                    return;
                };
                match judged {
                    Ok(judged) => this.ask_to_delete(path, judged, window, cx),
                    Err(reason) => this.say_not_deleted(&path, reason, cx),
                }
            });
        });
        self.deletion = Some(Deletion {
            path,
            stage: Stage::Asking { _answer: answer },
        });
    }

    fn ask_to_delete(
        &mut self,
        path: PathBuf,
        judged: Judged,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        self.held_files = None;
        self.deletion = Some(Deletion {
            path,
            stage: Stage::Asked { judged, focus },
        });
        // Another question may be waiting for its answer.
        let focus = self.right_focus(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    fn say_not_deleted(&self, path: &Path, reason: Reason, cx: &mut Context<Self>) {
        let said = Said::Failed {
            what: Action::Delete,
            name: file_name(path),
            reason,
        };
        self.say(Some(said), cx);
    }

    pub(super) fn deletion_dialog(&self, cx: &mut Context<Self>) -> Option<Dialog> {
        let Deletion { path, stage } = self.deletion.as_ref()?;
        let Stage::Asked { judged, focus } = stage else {
            return None;
        };
        let (title, text, accept) = match judged.fate {
            Fate::RecycleBin => ("delete-title", "delete-text", "delete-accept"),
            Fate::Nowhere => (
                "delete-forever-title",
                "delete-forever-text",
                "delete-forever-accept",
            ),
        };
        let answer = |accepted: bool| {
            let this = cx.weak_entity();
            move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.answer_deletion(accepted, window, cx));
            }
        };
        let dialog = Dialog::new(
            focus.clone(),
            t_with(cx, title, "name", file_name(path).to_string()),
            t(cx, text),
            t(cx, accept),
            answer(true),
            answer(false),
            cx,
        );
        Some(dialog.danger())
    }

    fn answer_deletion(&mut self, accepted: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Deletion {
            path,
            stage: Stage::Asked { judged, .. },
        }) = self.deletion.take()
        else {
            return;
        };
        if accepted {
            self.delete(path, judged, window, cx);
        }
        let focus = self.right_focus(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Deletes a file as the user was told. Even if the window closes in the meantime, because the user has said so.
    fn delete(
        &mut self,
        path: PathBuf,
        judged: Judged,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.deletion = Some(Deletion {
            path: path.clone(),
            stage: Stage::Working,
        });
        let files = cx.global::<FileTools>().0.clone();
        let underway = Underway::new(cx);
        cx.spawn_in(window, async move |this, cx| {
            // While another program has it, what plays goes on without a pause.
            let (of, by) = (path.clone(), files.clone());
            let checked = cx.background_spawn(async move { by.check(&of) }).await;
            let mut place = None;
            let result = match checked {
                Ok(()) => {
                    let let_go = this.update(cx, |this, cx| this.let_go(&path, cx));
                    place = let_go.ok().flatten();
                    let of = path.clone();
                    cx.background_spawn(async move { files.delete(&of, judged) })
                        .await
                }
                Err(reason) => Err(reason),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.deletion = None;
                match result {
                    // It is said where it is, also if Windows did not keep its word.
                    Ok(Outcome::Gone(fate)) => {
                        this.say(Some(Said::Deleted(file_name(&path), fate)), cx);
                        this.go_on_without(&path, window, cx);
                    }
                    // What the user has accepted is not true any more.
                    Ok(Outcome::AskAgain) => {
                        this.take_back(&path, place, window, cx);
                        this.look_into(path, window, cx);
                    }
                    Err(reason) => {
                        this.take_back(&path, place, window, cx);
                        this.say_not_deleted(&path, reason, cx);
                    }
                }
            });
            drop(underway);
        })
        .detach();
    }

    /// Ends what plays a file, which has it open. Returns where it was.
    fn let_go(&self, path: &Path, cx: &mut Context<Self>) -> Option<Place> {
        let playback = if let Some(music) = self.music() {
            let music = music.read(cx);
            // It may have ended while the user was thinking.
            (music.queue().current() == path).then(|| music.playback().clone())
        } else {
            let is_same = self.file.as_ref().is_some_and(|file| file.path == path);
            let player = self.player().filter(|_| is_same);
            player.map(|player| player.read(cx).playback().clone())
        };
        playback.map(|playback| playback.update(cx, |playback, _| playback.let_go()))
    }

    /// Goes on playing a file that is still there, from where it was.
    fn take_back(
        &mut self,
        path: &Path,
        place: Option<Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(place) = place else {
            return;
        };
        if let Some(music) = self.music().cloned() {
            // The user may have chosen another song.
            if music.read(cx).queue().current() == path {
                music.update(cx, |music, cx| music.take_back(place, cx));
            }
        } else if self.player().is_some() {
            self.begin_change(window, cx);
            // Only for this change: the user may go to another file before it ends.
            self.resuming = Some(place);
            self.load(None, window, cx);
        }
    }

    /// Shows the file that takes the place of one that is not there any more.
    fn go_on_without(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(music) = self.music().cloned() {
            return music.update(cx, |music, cx| music.remove(path, window, cx));
        }
        let folders = cx.global::<FolderSource>().0.clone();
        let Some(file) = &mut self.file else {
            return;
        };
        if file.path != path {
            return self.read_folder(window, cx);
        }
        file.steps = 0;
        // What is being read may still have it.
        file.reading = None;
        let known = file.folder.clone();
        let read = known
            .is_none()
            .then(|| folders.read(path.to_owned(), sequence::belongs));
        let read = read.map(|read| cx.background_spawn(read));
        let waiting = cx.spawn_in(window, async move |this, cx| {
            let folder = match (known, read) {
                (Some(folder), _) => Some(folder),
                // Without its folder, there is nothing next to it.
                (None, Some(read)) => read.await.ok(),
                (None, None) => None,
            };
            let left = match folder {
                Some(folder) => cx.background_spawn(folders.leave(folder)).await,
                None => None,
            };
            let _ = this.update_in(cx, |this, window, cx| match left {
                Some(folder) => this.moved(folder, window, cx),
                None => this.empty(window, cx),
            });
        });
        self.begin_change(window, cx);
        if let Some(change) = self.file.as_mut().and_then(|file| file.change.as_mut()) {
            change.waiting = waiting;
            change.looking = true;
        }
        if self.direction == 0 {
            self.direction = 1;
        }
    }

    /// There are no files left, so it is the start screen again.
    pub(super) fn empty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(window, cx);
        self.file = None;
        self.info = None;
        self.prefetching = None;
        self.direction = 0;
        if let Some(images) = &self.images {
            images.close();
        }
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        self.tell_windows(window, cx);
        window.set_window_title(APP_NAME);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The focus of what has to be answered or, if there is nothing, that of what is on screen.
    pub(super) fn right_focus(&self, cx: &App) -> FocusHandle {
        self.dialog_focus()
            .cloned()
            .unwrap_or_else(|| self.view_focus(cx))
    }

    pub(super) fn dialog_focus(&self) -> Option<&FocusHandle> {
        let updating = self.updating.as_ref().and_then(Updating::focus);
        let question = || self.question.as_ref().map(|question| &question.focus);
        let saving = || self.saving.as_ref().map(|saving| &saving.focus);
        let printing = || self.printing.as_ref().map(|printing| &printing.focus);
        let leaving = || self.editing.as_ref().and_then(Editing::question_focus);
        let deletion = || self.deletion.as_ref().and_then(Deletion::focus);
        let offer = || self.offer.as_ref().map(|offer| &offer.focus);
        updating
            .or_else(question)
            .or_else(saving)
            .or_else(printing)
            .or_else(leaving)
            .or_else(deletion)
            .or_else(offer)
    }
}
