//! The video of the window is edited over its player, which goes on being the one that plays it (FR-29, FR-30).

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{App, AppContext, Context, Entity, Window};
use leview_core::Error;

use super::MediaWindow;
use super::edit::{Editing, Editor, Intent};
use crate::editor::save_dialog::{Reel, Subject};
use crate::editor::video::{VideoEditor, VideoEvent, Work};
use crate::file_actions::Reason;
use crate::opening::{Source, Sources, received};
use crate::player::playback::{Place, Playback};
use crate::player::surface::VideoSurface;
use crate::viewer::file_error::file_name;
use crate::viewer::image::whole_stage;
use crate::windows::file_notice::{Action, Said};

impl MediaWindow {
    /// The video that is being edited.
    pub(super) fn edited_video(&self) -> Option<&Entity<VideoEditor>> {
        self.editing.as_ref().and_then(Editing::video)
    }

    fn playback(&self, cx: &App) -> Option<Entity<Playback>> {
        self.player()
            .map(|player| player.read(cx).playback().clone())
    }

    pub(super) fn edit_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(path), Some(player), None) =
            (self.file_at_hand(cx), self.player().cloned(), &self.editing)
        else {
            return;
        };
        let Some(length_ms) = player.read(cx).editable_length(cx) else {
            return;
        };
        self.say(None, cx);
        // Its tools are in the bars.
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        player.update(cx, |player, cx| player.set_aside(true, window, cx));
        let playback = player.read(cx).playback().clone();
        let (name, notice) = (file_name(&path), self.notice.clone());
        let editor =
            cx.new(|cx| VideoEditor::new(path, name, length_ms, playback, notice, window, cx));
        let events = cx.subscribe_in(&editor, window, |this, _, event, window, cx| match event {
            VideoEvent::Leave => this.finish_editing(Intent::Leave, window, cx),
            VideoEvent::Save { is_late } => {
                let after = this
                    .editing
                    .as_mut()
                    .and_then(|editing| editing.after.take());
                this.save_edits(after.filter(|_| *is_late), window, cx);
            }
            VideoEvent::Failed(error) => {
                this.carry_out(Intent::Leave, window, cx);
                this.say_not_edited(error.clone(), cx);
            }
        });
        let editing = Editing::new(Editor::Video(editor), events);
        window.focus(&editing.focus(cx), cx);
        self.editing = Some(editing);
        cx.notify();
    }

    fn say_not_edited(&mut self, error: Error, cx: &mut Context<Self>) {
        let Some(file) = &self.file else {
            return;
        };
        let said = Said::Failed {
            what: Action::Edit,
            name: file_name(&file.path),
            reason: Reason::from(error),
        };
        self.say(Some(said), cx);
    }

    /// The player is again as the user left it.
    pub(super) fn end_video(
        &self,
        editor: &Entity<VideoEditor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        editor.update(cx, |editor, cx| editor.end(cx));
        if let Some(player) = self.player().cloned() {
            player.update(cx, |player, cx| player.set_aside(false, window, cx));
        }
    }

    /// Asks how to save the video. If it is not known yet where it would start, it waits.
    pub(super) fn save_video(
        &mut self,
        after: Option<Intent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(path), Some(editor), Some(playback)) = (
            self.file_at_hand(cx),
            self.edited_video().cloned(),
            self.playback(cx),
        ) else {
            return;
        };
        let Work {
            plan,
            edit,
            file,
            languages,
        } = match editor.update(cx, |editor, cx| editor.work(cx)) {
            Some(Ok(work)) => work,
            Some(Err(error)) => return self.say_not_edited(error, cx),
            None => {
                if let Some(editing) = &mut self.editing {
                    editing.after = after;
                }
                return;
            }
        };
        // Nobody hears it under the dialog.
        playback.update(cx, |playback, cx| {
            if playback.is_playing() {
                playback.play_or_pause(cx);
            }
        });
        let film = Reel {
            plan,
            edit,
            languages,
            let_go: Rc::new(move |cx| {
                playback.update(cx, |playback, _| {
                    playback.let_go();
                });
            }),
        };
        self.open_saving(Subject::of_film(path, file, film), false, after, window, cx);
    }

    /// Opens again the video that was let go of to be replaced, if it was not.
    pub(super) fn play_edited_again(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(file), Some(_), Some(playback)) =
            (&self.file, self.edited_video(), self.playback(cx))
        else {
            return;
        };
        if playback.read(cx).has_worker() {
            return;
        }
        let path: PathBuf = file.path.clone();
        let sources = cx.global::<Sources>().0.clone();
        let source = sources(path.clone(), whole_stage(0.0, window), self.images.clone());
        cx.spawn_in(window, async move |this, cx| {
            let source = received(source.await);
            let _ = this.update_in(cx, |this, window, cx| {
                // It may have been let go of again, to try once more.
                let is_needed = this.saving.is_none()
                    && this.playback(cx).as_ref() == Some(&playback)
                    && !playback.read(cx).has_worker();
                if !is_needed {
                    return;
                }
                let opened = source.and_then(|source| match source {
                    Source::Video(worker, news) => Ok((worker, news, VideoSurface::new(window)?)),
                    Source::Image(..) | Source::Music(..) => {
                        let kind = leview_core::ErrorKind::Damaged;
                        Err(Error::new(kind, "it is not a video any more"))
                    }
                });
                match opened {
                    Ok((worker, news, surface)) => playback.update(cx, |playback, cx| {
                        let place = Place {
                            ms: playback.position_ms(),
                            paused: true,
                        };
                        playback.use_worker(worker, news, cx);
                        playback.load_video(&path, surface, place);
                    }),
                    Err(error) => {
                        leview_core::trace::failure("open_failed", &error);
                        this.player_failed(error.kind, window, cx);
                    }
                }
            });
        })
        .detach();
    }
}
