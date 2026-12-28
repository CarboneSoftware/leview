//! "Save frame": the picture of the video that is on screen goes to an image beside it (FR-31). Its pixels come from the
//! player and are written by an export worker, as those of any other image.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, Context, Window};
use leview_core::edit::EditDoc;
use leview_core::formats::FormatId;
use leview_core::ipc::ExportMetadata;
use leview_core::save::{ExportOptions, QUALITY, frame_name};
use leview_core::text::steady;
use leview_core::{Error, ErrorKind, trace};
use leview_win::file::FileId;

use super::{MediaWindow, SaveFrame, SaveFrameAs, ShowSavedFrame};
use crate::app::Underway;
use crate::editor::save_dialog::{SaveTools, Subject, Taken};
use crate::file_actions::Reason;
use crate::opening::received;
use crate::player::time;
use crate::saving::Order;
use crate::viewer::file_error::file_name;
use crate::windows::file_notice::{Action, Said};
use crate::workers::Picture;

/// Whether the user chooses where it goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Beside,
    Asking,
}

/// What came of a frame.
enum Outcome {
    /// It is this image.
    Saved(PathBuf),
    /// The user has to choose where it goes: it was asked for, or it could not go beside the video because of this.
    Unplaced(Arc<Picture>, Option<Error>),
}

impl MediaWindow {
    pub(super) fn save_frame(
        &mut self,
        _: &SaveFrame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_frame(Way::Beside, window, cx);
    }

    pub(super) fn save_frame_as(
        &mut self,
        _: &SaveFrameAs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_frame(Way::Asking, window, cx);
    }

    fn take_frame(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let player = self.player().filter(|_| !self.is_framing);
        let playback = player.map(|player| player.read(cx).playback().clone());
        let playback = playback.filter(|playback| playback.read(cx).has_picture());
        let (Some(path), Some(playback)) = (self.file_at_hand(cx), playback) else {
            return;
        };
        self.say(None, cx);
        self.is_framing = true;
        let seconds = playback.read(cx).position_ms() / 1000;
        let frame = playback.update(cx, |playback, _| playback.take_frame());
        let original = path.file_stem().unwrap_or_default().to_string_lossy();
        let name = frame_name(&steady(&original), &time::clock(seconds, seconds));
        let saver = cx.global::<SaveTools>().0.clone();
        // Even if the window closes in the meantime, because the user has asked for it.
        let underway = Underway::new(cx);
        cx.spawn_in(window, async move |this, cx| {
            let saved = async {
                let picture = Arc::new(received(frame.await)?);
                if way == Way::Asking {
                    return Ok(Outcome::Unplaced(picture, None));
                }
                let folder = path.parent().unwrap_or(&path).to_owned();
                let order = order(picture.clone());
                match received(saver.save_beside(order, folder, name.clone()).await) {
                    Ok(path) => Ok(Outcome::Saved(path)),
                    // The user can choose another folder.
                    Err(error)
                        if matches!(error.kind, ErrorKind::NoPermission | ErrorKind::NotFound) =>
                    {
                        trace::failure("frame_folder_failed", &error);
                        Ok(Outcome::Unplaced(picture, Some(error)))
                    }
                    Err(error) => Err(error),
                }
            };
            let saved: Result<Outcome, Error> = saved.await;
            let file = match &saved {
                // So that the video itself is never written over.
                Ok(Outcome::Unplaced(..)) => {
                    received(saver.look(path.clone()).await).ok().flatten()
                }
                _ => None,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.is_framing = false;
                let failure = match saved {
                    Ok(Outcome::Saved(path)) => {
                        return this.say(Some(Said::FrameSaved(path, None)), cx);
                    }
                    // The user may have gone to another file, or be answering something else.
                    Ok(Outcome::Unplaced(_, failure))
                        if this.file_at_hand(cx).as_ref() != Some(&path) =>
                    {
                        failure
                    }
                    Ok(Outcome::Unplaced(picture, _)) => {
                        let taken = Taken { picture, name };
                        return this.choose_place(
                            path,
                            file.unwrap_or_default(),
                            taken,
                            window,
                            cx,
                        );
                    }
                    Err(error) => Some(error),
                };
                if let Some(error) = failure {
                    let said = Said::Failed {
                        what: Action::Frame,
                        name: file_name(&path),
                        reason: Reason::from(error),
                    };
                    this.say(Some(said), cx);
                }
            });
            drop(underway);
        })
        .detach();
    }

    /// Asks where the frame goes, and in which format. The video waits.
    fn choose_place(
        &mut self,
        path: PathBuf,
        file: FileId,
        taken: Taken,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_playing = self.pause_video(cx);
        let subject = Subject::of_frame(path, file, taken);
        self.open_saving(subject, was_playing, None, window, cx);
    }

    /// Whether it was playing.
    fn pause_video(&self, cx: &mut Context<Self>) -> bool {
        let Some(playback) = self
            .player()
            .map(|player| player.read(cx).playback().clone())
        else {
            return false;
        };
        let was_playing = playback.read(cx).is_playing();
        if was_playing {
            playback.update(cx, |playback, cx| playback.play_or_pause(cx));
        }
        was_playing
    }

    /// Goes on playing the video that waited.
    pub(super) fn resume_video(&self, cx: &mut Context<Self>) {
        if let Some(player) = self.player() {
            let playback = player.read(cx).playback().clone();
            if !playback.read(cx).is_playing() {
                playback.update(cx, |playback, cx| playback.play_or_pause(cx));
            }
        }
    }

    pub(super) fn show_saved_frame(
        &mut self,
        _: &ShowSavedFrame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = self.notice.read(cx).saved_frame() {
            self.show_path(path.to_owned(), window, cx);
        }
    }
}

/// A frame as an image without any loss.
fn order(picture: Arc<Picture>) -> Order {
    let [width, height] = picture.size;
    Order {
        picture,
        edit: EditDoc::default(),
        options: ExportOptions {
            format: FormatId::Png,
            quality: QUALITY,
            width,
            height,
        },
        metadata: ExportMetadata::default(),
    }
}

/// Every window says where its video is, before the program ends.
pub fn remember_videos(cx: &mut App) {
    for window in cx.windows() {
        let Some(window) = window.downcast::<MediaWindow>() else {
            continue;
        };
        let remembered = window.read_with(cx, |media, cx| {
            if let Some(player) = media.player() {
                player.read(cx).remember(cx);
            }
        });
        // One that has just closed has already said it.
        let _ = remembered;
    }
}
