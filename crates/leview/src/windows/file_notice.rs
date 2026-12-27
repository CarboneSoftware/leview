//! What happened with a file that was copied, shown in its folder or deleted. Design: `image-viewer-copied` and
//! `message-deleted`. The window has one, and whatever it shows gives it a place.

use gpui::{App, ClickEvent, Context, IntoElement, Render, SharedString, Window, div, prelude::*};

use crate::file_actions::{Fate, Reason};
use crate::i18n::{t, t_with};
use crate::ui::icon::Icon;
use crate::ui::notice::Notice;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Copied {
        is_picture: bool,
    },
    Deleted(SharedString, Fate),
    Failed {
        what: Action,
        name: SharedString,
        reason: Reason,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Copy,
    Show,
    Delete,
}

#[derive(Default)]
pub struct FileNotice(Option<Said>);

impl FileNotice {
    /// Says something instead of what it said, or nothing any more.
    pub fn say(&mut self, said: Option<Said>, cx: &mut Context<Self>) {
        if self.0 != said {
            self.0 = said;
            cx.notify();
        }
    }

    fn notice(&self, cx: &mut Context<Self>) -> Option<Notice> {
        // The control that had the focus goes away, and the view takes it.
        let dismiss = cx.listener(|this, _: &ClickEvent, _, cx| this.say(None, cx));
        let notice = match self.0.as_ref()? {
            Said::Copied { is_picture } => {
                let text = if *is_picture {
                    "picture-copied"
                } else {
                    "file-copied"
                };
                Notice::success(t(cx, text), dismiss, cx)
            }
            Said::Deleted(name, fate) => {
                let text = match fate {
                    Fate::RecycleBin => "file-in-bin",
                    Fate::Nowhere => "file-deleted",
                };
                Notice::plain(Icon::Trash, with_name(text, name, cx), dismiss, cx)
            }
            Said::Failed { what, name, reason } => {
                let text = match what {
                    Action::Copy => "copy-failed",
                    Action::Show => "show-failed",
                    Action::Delete => "delete-failed",
                };
                let text = format!("{} {}", with_name(text, name, cx), t(cx, reason.text()));
                Notice::warning(text.into(), dismiss, cx)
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
