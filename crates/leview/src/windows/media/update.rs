//! Before Leview ends to be updated, nobody loses what this window has not saved, and it says how to open it again. Design:
//! `message-update-unsaved-*`.

use gpui::{App, Context, Entity, FocusHandle, SharedString, Subscription, Window};
use leview_core::queue::{Queue, Repeat};
use leview_core::reopen::{Kind, MOST_SONGS, Reopened};
use leview_core::update::Version;

use super::{MediaWindow, OpenFile, View};
use crate::i18n::{t, t_with, t_with_all};
use crate::opening::{Back, Opening};
use crate::player::playback::{Place, Playback};
use crate::ui::button::Button;
use crate::ui::dialog::Dialog;
use crate::ui::frame::bring_to_front;
use crate::update::{self, Ready};
use crate::viewer::file_error::file_name;
use crate::windows::music::random;
use crate::windows::{APP_NAME, options_again, place_of};

/// What there is to do in the window before Leview can end.
pub(super) struct Updating {
    version: Version,
    focus: FocusHandle,
    stage: Stage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// It is saving or printing, and the user is asked whether to wait.
    Working,
    /// The user is asked about the edits.
    Unsaved,
    /// The window is as always, because the user has chosen to wait, or how to save the edits, or has something else to
    /// answer in it. `has_begun` once that is seen.
    Following { has_begun: bool },
    /// The user has given up the edits, which are lost only if Leview does end.
    Agreed,
    /// Leview is about to end. `has_agreed` if the user has given up the edits.
    Ending { has_agreed: bool },
}

impl Updating {
    /// Whether it covers the window.
    pub(super) fn is_asking(&self) -> bool {
        !matches!(self.stage, Stage::Following { .. })
    }

    pub(super) fn focus(&self) -> Option<&FocusHandle> {
        self.is_asking().then_some(&self.focus)
    }
}

impl MediaWindow {
    /// Whether something is on its way to a file or to a printer.
    pub(super) fn is_working(&self, cx: &App) -> bool {
        let is_saving = |saving: &super::Saving| saving.dialog.read(cx).is_working();
        let is_printing = |printing: &super::Printing| printing.dialog.read(cx).is_working();
        self.saving.as_ref().is_some_and(is_saving)
            || self.printing.as_ref().is_some_and(is_printing)
    }

    /// Whether Leview can end without losing anything of this window. If not, the user is asked, and this window tells
    /// when something changes.
    pub fn can_close_to_update(
        &mut self,
        version: Version,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Ready {
        let stage = self.updating.as_ref().map(|updating| updating.stage);
        // What went wrong has to be seen, and nobody would if Leview ended.
        if self.notice.read(cx).has_new_trouble() {
            window.activate_window();
            bring_to_front(window);
            return Ready::NotNow;
        }
        let is_working = self.is_working(cx);
        let has_dialog = self.saving.is_some() || self.printing.is_some();
        let is_failure_open = self.has_failed_to_save(cx);
        let next = match stage {
            // The files that wait for an answer would be lost.
            _ if self.question.is_some() => Stage::Following { has_begun: true },
            Some(Stage::Agreed | Stage::Ending { .. }) => return Ready::Yes,
            Some(Stage::Following { .. }) if is_working || has_dialog => {
                Stage::Following { has_begun: true }
            }
            // Its dialog says how it has ended, and the user decides there what to do.
            Some(Stage::Working) if !is_working && has_dialog => {
                Stage::Following { has_begun: true }
            }
            None if is_failure_open => Stage::Following { has_begun: true },
            // What was asked for has not come yet.
            Some(following @ Stage::Following { has_begun: false }) => following,
            _ if is_working => Stage::Working,
            _ if self.has_edits(cx) => Stage::Unsaved,
            _ => {
                self.end_update(window, cx);
                return Ready::Yes;
            }
        };
        if stage != Some(next) {
            self.set_updating(version, next, window, cx);
            // The user is already there if it is what was chosen.
            if !matches!(stage, Some(Stage::Following { .. })) || next == Stage::Unsaved {
                window.activate_window();
                bring_to_front(window);
            }
        }
        Ready::NotYet
    }

    fn has_failed_to_save(&self, cx: &App) -> bool {
        let saving = self.saving.as_ref();
        saving.is_some_and(|saving| saving.dialog.read(cx).has_failed())
    }

    /// Tells when something changes in what the window is saving or printing, which the window itself does not say.
    pub fn follow_work(
        media: &Entity<Self>,
        tell: fn(&mut App),
        cx: &mut App,
    ) -> Vec<Subscription> {
        let saving = media.read(cx).saving.as_ref();
        let saving = saving.map(|saving| saving.dialog.clone());
        let printing = media.read(cx).printing.as_ref();
        let printing = printing.map(|printing| printing.dialog.clone());
        let saving = saving.map(|dialog| cx.observe(&dialog, move |_, cx| tell(cx)));
        let printing = printing.map(|dialog| cx.observe(&dialog, move |_, cx| tell(cx)));
        saving.into_iter().chain(printing).collect()
    }

    fn set_updating(
        &mut self,
        version: Version,
        stage: Stage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.held_files = None;
        self.updating = Some(Updating {
            version,
            focus: cx.focus_handle(),
            stage,
        });
        let focus = self.right_focus(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Asks again, in front of the other windows, what has no answer yet.
    pub fn ask_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_pending = |updating: &Updating| updating.stage != Stage::Agreed;
        if self.updating.as_ref().is_some_and(is_pending) && self.saving.is_none() {
            self.updating = None;
            cx.notify();
        } else if self.updating.is_some() {
            window.activate_window();
        }
    }

    /// Nobody can change anything in the window any more, unless the update fails.
    pub fn wait_for_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stage = self.updating.as_ref().map(|updating| updating.stage);
        let has_agreed = match stage {
            Some(Stage::Ending { .. }) => return,
            Some(Stage::Agreed) => true,
            _ => false,
        };
        let version = update::current();
        self.set_updating(version, Stage::Ending { has_agreed }, window, cx);
    }

    /// Leview does not end yet, because another window has something to ask.
    pub fn uncover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.updating.as_ref().map(|updating| updating.stage) {
            Some(Stage::Ending { has_agreed: true }) => {
                self.set_updating(update::current(), Stage::Agreed, window, cx);
            }
            Some(Stage::Ending { has_agreed: false }) => self.end_update(window, cx),
            _ => {}
        }
    }

    /// The window goes on as it was, because there is no update for now.
    pub fn end_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.updating.take().is_some() {
            let focus = self.right_focus(cx);
            window.focus(&focus, cx);
            cx.notify();
        }
    }

    /// The user has accepted the update.
    pub fn forget_troubles(&self, cx: &mut Context<Self>) {
        self.notice.update(cx, |notice, cx| notice.begin_update(cx));
    }

    /// Whether the window can close although it is asking about the update. Nothing if that is not what decides.
    pub(super) fn closes_during_update(&mut self, cx: &mut Context<Self>) -> Option<bool> {
        match self.updating.as_ref()?.stage {
            // The user has already given up its edits.
            Stage::Agreed => Some(true),
            Stage::Ending { .. } => Some(false),
            Stage::Following { .. } => None,
            Stage::Working | Stage::Unsaved => {
                // Whoever closes the window has another thing in mind.
                self.updating = None;
                update::leave_for_later(cx);
                None
            }
        }
    }

    pub(super) fn updating_dialog(&self, cx: &mut Context<Self>) -> Option<Dialog> {
        let updating = self
            .updating
            .as_ref()
            .filter(|updating| updating.is_asking())?;
        let version = updating.version.short();
        let on = |act: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let this = cx.weak_entity();
            move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| act(this, window, cx));
            }
        };
        let later = |_: &mut Window, cx: &mut App| update::leave_for_later(cx);
        let file = self.file.as_ref();
        let name = file.map_or(APP_NAME.into(), |file| file_name(&file.path));
        let values = || [("name", name.to_string()), ("version", version.clone())];
        let focus = updating.focus.clone();
        let nothing = SharedString::default;
        Some(match updating.stage {
            Stage::Following { .. } => return None,
            Stage::Unsaved => Dialog::new(
                focus,
                t(cx, "update-unsaved-title"),
                t_with_all(cx, "update-unsaved-text", values()),
                t(cx, "edit-leave-save"),
                on(Self::save_to_update),
                later,
                cx,
            )
            .other(t(cx, "update-discard"), on(Self::give_up_edits))
            .aside(
                Button::new("update-later", t(cx, "update-later"))
                    .shortcut(t(cx, "shortcut-cancel"))
                    .on_click(move |_, window, cx| later(window, cx)),
            ),
            Stage::Working => Dialog::new(
                focus,
                t(cx, "update-working-title"),
                t_with_all(cx, "update-working-text", values()),
                t(cx, "update-working-wait"),
                on(Self::wait_to_update),
                later,
                cx,
            )
            .cancel(t(cx, "update-later")),
            Stage::Agreed => Dialog::new(
                focus,
                t(cx, "update-agreed-title"),
                t_with(cx, "update-agreed-text", "name", name.to_string()),
                nothing(),
                |_, _| {},
                later,
                cx,
            )
            .cancel(t(cx, "update-later"))
            .only_cancel(),
            Stage::Ending { .. } => Dialog::new(
                focus,
                t(cx, "update-ending-title"),
                t(cx, "update-ending-text"),
                nothing(),
                |_, _| {},
                |_, _| {},
                cx,
            )
            .no_buttons(),
        })
    }

    fn save_to_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(version) = self.updating.as_ref().map(|updating| updating.version) else {
            return;
        };
        let has_begun = self.saving.is_some();
        self.set_updating(version, Stage::Following { has_begun }, window, cx);
        // If the user was already choosing how to save them, goes on with it.
        if !has_begun {
            // It would be over the question of how to save them.
            self.printing = None;
            self.save_edits(None, window, cx);
        }
    }

    fn give_up_edits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(version) = self.updating.as_ref().map(|updating| updating.version) {
            self.set_updating(version, Stage::Agreed, window, cx);
        }
    }

    fn wait_to_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(version) = self.updating.as_ref().map(|updating| updating.version) {
            let following = Stage::Following { has_begun: true };
            self.set_updating(version, following, window, cx);
        }
    }

    /// How to open the window again after the update.
    pub fn as_it_is(&self, window: &Window, cx: &App) -> Reopened {
        let (bounds, is_maximised) = place_of(window);
        let empty = Reopened {
            kind: Kind::Media,
            files: Vec::new(),
            current: 0,
            position_ms: 0,
            bounds,
            is_maximised,
            order: None,
            repeat: Repeat::Off,
        };
        let Some(file) = &self.file else {
            return empty;
        };
        let place = |playback: &Playback| {
            // One that has ended is at its beginning again.
            let has_ended = playback.state().ended;
            if has_ended { 0 } else { playback.position_ms() }
        };
        // During a change, what plays is still the file before.
        let position_ms = match self.playback(cx).filter(|_| file.change.is_none()) {
            Some(playback) => place(playback.read(cx)),
            None => self.resuming.map_or(0, |place| place.ms),
        };
        if let Some(queue) = queue_of(file, cx) {
            return with_songs(
                queue,
                Reopened {
                    position_ms,
                    ..empty
                },
            );
        }
        Reopened {
            files: vec![file.path.clone()],
            position_ms,
            ..empty
        }
    }

    /// Opens a window as it was before the update, with what played paused.
    pub fn open_again(was: Reopened, cx: &mut App) {
        let place = Place {
            ms: was.position_ms,
            paused: true,
        };
        let (path, queue) = match was.kind {
            Kind::Music => {
                let (order, repeat) = (was.order.clone(), was.repeat);
                let files = was.files.clone();
                let queue = Queue::restore(files, was.current, order, repeat, random());
                // The order may be wrong, but the songs are those.
                let queue = queue.or_else(|| {
                    Queue::restore(was.files.clone(), was.current, None, repeat, random())
                });
                (was.files.get(was.current).cloned(), queue)
            }
            Kind::Media | Kind::Settings => (was.files.first().cloned(), None),
        };
        let file = path.map(|path| Opening {
            back: Some(Back { place, queue }),
            ..Opening::from(path)
        });
        let size = Self::first_size(file.as_ref());
        let options = options_again(&was, size, APP_NAME.into(), cx);
        Self::open_file(file, true, options, cx);
    }
}

/// The songs of a window, although it has not opened the first one yet.
fn queue_of(file: &OpenFile, cx: &App) -> Option<Queue> {
    if let View::Music { view, .. } = &file.view {
        return Some(view.read(cx).queue().clone());
    }
    let others = file.songs.iter().skip(1).cloned();
    let opened = (!file.songs.is_empty()).then(|| Queue::new(file.path.clone(), others, 0));
    file.queue.clone().or(opened)
}

fn with_songs(queue: Queue, was: Reopened) -> Reopened {
    let is_long = queue.songs().nth(MOST_SONGS).is_some();
    let was = Reopened {
        kind: Kind::Music,
        repeat: queue.repeat(),
        ..was
    };
    if is_long {
        // Those of its folder will go with it.
        return Reopened {
            files: vec![queue.current().to_owned()],
            ..was
        };
    }
    Reopened {
        files: queue.songs().map(Into::into).collect(),
        current: queue.current_song(),
        order: queue.order().map(<[usize]>::to_vec),
        ..was
    }
}
