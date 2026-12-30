//! The video or the song of the window is edited over its player, which goes on being the one that plays it (FR-29, FR-30,
//! FR-37).

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{App, AppContext, Context, Entity, Window};
use leview_core::Error;

use super::MediaWindow;
use super::edit::{Editing, Editor, Intent};
use crate::editor::save_dialog::{Reel, Subject};
use crate::editor::trim::{Seen, TrimEditor, TrimEvent, Work};
use crate::file_actions::Reason;
use crate::opening::{Source, Sources, received};
use crate::player::playback::{Place, Playback};
use crate::player::surface::VideoSurface;
use crate::viewer::file_error::file_name;
use crate::viewer::image::whole_stage;
use crate::windows::file_notice::{Action, Said};

impl MediaWindow {
    /// The editor of the video or the song.
    pub(super) fn trimming(&self) -> Option<&Entity<TrimEditor>> {
        self.editing.as_ref().and_then(Editing::trim)
    }

    /// What plays the video or the song of the window.
    pub(super) fn playback(&self, cx: &App) -> Option<Entity<Playback>> {
        let playback = if let Some(player) = self.player() {
            player.read(cx).playback()
        } else {
            self.music()?.read(cx).playback()
        };
        Some(playback.clone())
    }

    pub(super) fn trim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(path), Some(playback), None) =
            (self.file_at_hand(cx), self.playback(cx), &self.editing)
        else {
            return;
        };
        let (seen, length_ms) = if let Some(music) = self.music() {
            (
                Seen::Song(music.clone()),
                music.read(cx).editable_length(cx),
            )
        } else {
            let player = self.player();
            let length_ms = player.and_then(|player| player.read(cx).editable_length(cx));
            (Seen::Video, length_ms)
        };
        let Some(length_ms) = length_ms else {
            return;
        };
        self.say(None, cx);
        // Its tools are in the bars.
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        self.set_aside(true, window, cx);
        let notice = self.notice.clone();
        let editor =
            cx.new(|cx| TrimEditor::new(seen, path, length_ms, playback, notice, window, cx));
        let events = cx.subscribe_in(&editor, window, |this, _, event, window, cx| match event {
            TrimEvent::Leave => this.finish_editing(Intent::Leave, window, cx),
            TrimEvent::Save { is_late } => {
                let after = this
                    .editing
                    .as_mut()
                    .and_then(|editing| editing.after.take());
                this.save_edits(after.filter(|_| *is_late), window, cx);
            }
            TrimEvent::Failed(error) => {
                this.carry_out(Intent::Leave, window, cx);
                this.say_not_edited(error.clone(), cx);
            }
        });
        let events = Self::guarded(&editor, events, cx);
        let editing = Editing::new(Editor::Trim(editor), events);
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

    /// The player gives its place to the editor, or takes it again.
    fn set_aside(&self, is_aside: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(player) = self.player().cloned() {
            player.update(cx, |player, cx| player.set_aside(is_aside, window, cx));
        } else if let Some(music) = self.music().cloned() {
            music.update(cx, |music, cx| music.set_aside(is_aside, cx));
        }
    }

    /// The player is again as the user left it.
    pub(super) fn end_trimming(
        &self,
        editor: &Entity<TrimEditor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        editor.update(cx, |editor, cx| editor.end(cx));
        self.set_aside(false, window, cx);
    }

    /// Asks how to save the video or the song. If it is not known yet where it would start, it waits.
    pub(super) fn save_trimmed(
        &mut self,
        after: Option<Intent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(path), Some(editor), Some(playback)) = (
            self.file_at_hand(cx),
            self.trimming().cloned(),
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
            is_song: editor.read(cx).is_song(),
            let_go: Rc::new(move |cx| {
                playback.update(cx, |playback, _| {
                    playback.let_go();
                });
            }),
        };
        self.open_saving(Subject::of_film(path, file, film), false, after, window, cx);
    }

    /// Opens again what was let go of to be replaced, if it was not.
    pub(super) fn play_trimmed_again(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(file), Some(_), Some(playback)) =
            (&self.file, self.trimming(), self.playback(cx))
        else {
            return;
        };
        if playback.read(cx).has_worker() {
            return;
        }
        if let Some(music) = self.music().cloned() {
            let place = Place {
                ms: playback.read(cx).position_ms(),
                paused: true,
            };
            return music.update(cx, |music, cx| music.take_back(place, cx));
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
