//! What happened with a file that was copied, shown in its folder, saved or deleted. Design: `image-viewer-copied`,
//! `save-image-saved`, `print-sent` and `message-deleted`. The window has one, and whatever it shows gives it a place.

use std::path::{Path, PathBuf};

use gpui::{App, ClickEvent, Context, IntoElement, Render, SharedString, Window, div, prelude::*};

use super::media::{ShowInFolder, ShowSavedFrame};
use crate::file_actions::{Fate, Reason};
use leview_core::print::Reason as Unprinted;

use crate::i18n::{t, t_with, t_with_all};
use crate::print::text_of;
use crate::ui::button::Button;
use crate::ui::icon::Icon;
use crate::ui::notice::Notice;
use crate::update::{self, Trouble};
use crate::viewer::file_error::file_name;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Copied {
        is_picture: bool,
    },
    Deleted(SharedString, Fate),
    /// The picture of the editor could not be drawn with the last change.
    NotDrawn,
    /// An animation cannot be edited.
    NotEditable,
    /// The copy is the file of the window now. With the name of the file that it has replaced, if Windows did not let it
    /// be deleted.
    Saved(Option<SharedString>),
    /// The same, when the window has gone to another file since then.
    SavedBefore(Option<SharedString>),
    /// The original has the new picture. The same with the old one.
    Replaced(SharedString, Option<SharedString>),
    /// It was saved in the place of another one, and what is hidden may still be beside its content. With the name of the old
    /// one, if it could not be deleted.
    Exposed(SharedString, Option<SharedString>),
    /// A frame of the video is this image now. The window goes on with the video. With the name of the file that it has
    /// replaced, if it could not be deleted.
    FrameSaved(PathBuf, Option<SharedString>),
    /// The user has cancelled the save of a video.
    NotSaved,
    /// The printer has it.
    Printed(SharedString),
    /// The printer could not do it.
    NotPrinted(SharedString, Unprinted),
    Failed {
        what: Action,
        name: SharedString,
        reason: Reason,
    },
    /// The new version is not installed, and this one goes on working.
    NotUpdated(Trouble),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Copy,
    Show,
    Delete,
    Edit,
    Print,
    Frame,
}

impl Said {
    /// Whether something went wrong with a file of the user or with what was done with it.
    fn is_trouble(&self) -> bool {
        match self {
            Self::NotDrawn | Self::Exposed(..) | Self::NotPrinted(..) | Self::Failed { .. } => true,
            Self::Saved(old)
            | Self::SavedBefore(old)
            | Self::Replaced(_, old)
            | Self::FrameSaved(_, old) => old.is_some(),
            Self::Copied { .. }
            | Self::Deleted(..)
            | Self::NotEditable
            | Self::NotSaved
            | Self::Printed(_)
            | Self::NotUpdated(_) => false,
        }
    }
}

#[derive(Default)]
pub struct FileNotice {
    said: Option<Said>,
    /// It is from after the last time that the user wanted to update Leview.
    is_new: bool,
}

impl FileNotice {
    /// Says something instead of what it said, or nothing any more.
    pub fn say(&mut self, said: Option<Said>, cx: &mut Context<Self>) {
        self.is_new = true;
        if self.said != said {
            self.said = said;
            cx.notify();
        }
    }

    /// Says no more something that is not so any more. If it says something else, that stays.
    pub fn take_back(&mut self, said: &Said, cx: &mut Context<Self>) {
        if self.said.as_ref() == Some(said) {
            self.say(None, cx);
        }
    }

    /// The user wants to update Leview. It says no more why there was no update, and the rest was there to be seen.
    pub fn begin_update(&mut self, cx: &mut Context<Self>) {
        if matches!(self.said, Some(Said::NotUpdated(_))) {
            self.say(None, cx);
        }
        self.is_new = false;
    }

    /// Whether something has gone wrong since then, and is still said.
    pub fn has_new_trouble(&self) -> bool {
        self.is_new && self.said.as_ref().is_some_and(Said::is_trouble)
    }

    /// The image that the notice is about, if it is a frame of a video.
    pub fn saved_frame(&self) -> Option<&Path> {
        match &self.said {
            Some(Said::FrameSaved(path, _)) => Some(path),
            _ => None,
        }
    }

    fn notice(&self, cx: &mut Context<Self>) -> Option<Notice> {
        // The control that had the focus goes away, and the view takes it.
        let dismiss = cx.listener(|this, _: &ClickEvent, _, cx| this.say(None, cx));
        let notice = match self.said.as_ref()? {
            Said::Copied { is_picture } => {
                let text = if *is_picture {
                    "picture-copied"
                } else {
                    "file-copied"
                };
                Notice::success(t(cx, text), dismiss, cx)
            }
            Said::Saved(Some(old)) | Said::SavedBefore(Some(old)) => {
                Notice::warning(with_name("copy-saved-leftover", old, cx), dismiss, cx)
            }
            Said::Replaced(name, Some(old)) => {
                let values = [("name", name.to_string()), ("old", old.to_string())];
                let text = t_with_all(cx, "original-replaced-leftover", values);
                Notice::warning(text, dismiss, cx)
            }
            Said::Exposed(name, old) => {
                let mut text = with_name("saved-exposed", name, cx).to_string();
                if let Some(old) = old {
                    text.push(' ');
                    text.push_str(&with_name("saved-exposed-leftover", old, cx));
                }
                Notice::warning(text.into(), dismiss, cx)
            }
            Said::Saved(None) => {
                let show = Button::new("file-notice-show", t(cx, "file-show"))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(ShowInFolder), cx));
                Notice::success(t(cx, "copy-saved"), dismiss, cx).action(show)
            }
            Said::FrameSaved(path, old) => {
                let show = Button::new("file-notice-show", t(cx, "file-show"))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(ShowSavedFrame), cx));
                let text = with_name("frame-saved", &file_name(path), cx);
                let notice = match old {
                    Some(old) => {
                        let old = with_name("saved-exposed-leftover", old, cx);
                        Notice::warning(format!("{text}. {old}").into(), dismiss, cx)
                    }
                    None => Notice::success(text, dismiss, cx),
                };
                notice.action(show)
            }
            // The button would show the file that the window has now.
            Said::SavedBefore(None) => Notice::success(t(cx, "copy-saved"), dismiss, cx),
            Said::Replaced(name, None) => {
                Notice::success(with_name("original-replaced", name, cx), dismiss, cx)
            }
            Said::Deleted(name, fate) => {
                let text = match fate {
                    Fate::RecycleBin => "file-in-bin",
                    Fate::Nowhere => "file-deleted",
                };
                Notice::plain(Icon::Trash, with_name(text, name, cx), dismiss, cx)
            }
            Said::NotDrawn => Notice::warning(t(cx, "edit-not-drawn"), dismiss, cx),
            Said::NotEditable => Notice::plain(Icon::Info, t(cx, "edit-animated"), dismiss, cx),
            Said::NotSaved => Notice::plain(Icon::Info, t(cx, "film-cancelled"), dismiss, cx),
            Said::Printed(printer) => {
                let text = t_with(cx, "print-sent", "printer", printer.to_string());
                Notice::plain(Icon::Print, text, dismiss, cx)
            }
            Said::NotPrinted(printer, reason) => {
                let text = t_with(cx, "print-not-sent", "printer", printer.to_string());
                let text = format!("{text} {}", t(cx, text_of(*reason)));
                Notice::warning(text.into(), dismiss, cx)
            }
            Said::Failed { what, name, reason } => {
                let text = match what {
                    Action::Copy => "copy-failed",
                    Action::Show => "show-failed",
                    Action::Delete => "delete-failed",
                    Action::Edit => "edit-failed",
                    Action::Print => "print-failed",
                    Action::Frame => "frame-failed",
                };
                let text = format!("{} {}", with_name(text, name, cx), t(cx, reason.text()));
                Notice::warning(text.into(), dismiss, cx)
            }
            Said::NotUpdated(trouble) => {
                let again = Button::new("update-again", t(cx, "update-again"))
                    .on_click(|_, window, cx| update::accept(window.window_handle(), cx));
                Notice::warning(t(cx, trouble.text()), dismiss, cx).action(again)
            }
        };
        Some(notice.named("file-notice", "file-notice-dismiss"))
    }
}

fn with_name(text: &'static str, name: &SharedString, cx: &App) -> SharedString {
    t_with(cx, text, "name", name.to_string())
}

impl Render for FileNotice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().max_w_full().children(self.notice(cx))
    }
}
