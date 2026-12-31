//! The window of one file, and of those that are with it in its folder (FR-03). Without a file it is the
//! start screen.

use std::num::NonZeroIsize;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_channel::mpsc::Receiver;
use futures_channel::oneshot;
use gpui::{
    AnyElement, App, AppContext, Context, DispatchPhase, Div, DragMoveEvent, Empty, Entity,
    ExternalPaths, FileDropEvent, FocusHandle, InteractiveElement, IntoElement, KeyBinding,
    MouseUpEvent, ParentElement, PathPromptOptions, Render, SharedString, Size, Styled,
    Subscription, Task, Window, WindowBackgroundAppearance, WindowOptions, canvas, div,
    prelude::FluentBuilder,
};
use leview_core::formats::{Family, family_of_name};
use leview_core::open_plan::OpenPlan;
use leview_core::queue::Queue;
use leview_core::sequence::{self, FolderSequence};
use leview_core::{Error, ErrorKind, picture, trace};
use leview_win::window::Screen;

use super::bar::bar;
use super::file_notice::FileNotice;
use super::more::{Acts, Edits, more_menu};
use super::music::{MusicEvent, MusicView, Songs};
use super::start::{drop_screen, settings_button, start_screen};
use super::{APP_NAME, default_app, window_options};
use crate::app::{self, FocusNext, FocusPrevious, OpenFiles, Origin, Underway};
use crate::appearance::follow_from;
use crate::default_app::{DefaultApp, is_everything};
use crate::i18n::{t, t_with};
use crate::info::rows::{Kind, Subject};
use crate::info::{self, InfoPanel, ShowInformation};
use crate::media_worker::News;
use crate::opening::{FolderSource, MusicTools, Opening, Playing, Source, Sources, received};
use crate::player::playback::{Place, Playback, PlaybackEvent, Sound};
use crate::player::{Before, FullScreen, LeaveFullScreen, PlayOrPause, PlayerEvent, PlayerView};
use crate::preferences::Preferences;
use crate::ui::dialog::Dialog;
use crate::ui::focus::{CONTROL, TEXT};
use crate::ui::frame::{
    TitleBar, WindowFrame, bring_to_front, native_handle, repeat_activation, stage,
};
use crate::ui::icon::Icon;
use crate::ui::menu::{MENU, MenuButton};
use crate::ui::notice::notices;
use crate::ui::tokens::size as sizes;
use crate::update::{self as updates, notice};
use crate::viewer::file_error::{file_error, file_name};
use crate::viewer::image::{ImageSource, ImageView, LOADING_DELAY, loading, whole_stage};
use crate::workers::{Opened, Pending};

mod controls;
mod edit;
mod files;
mod frame;
mod print;
mod save;
mod trim;
mod update;

use controls::WindowControls;
use edit::{Editing, Intent};
use files::Deletion;
use print::Printing;
use save::Saving;
use update::Updating;

pub use frame::remember_videos;

gpui::actions!(
    media,
    [
        Previous,
        Next,
        ZoomIn,
        ZoomOut,
        PanLeft,
        PanRight,
        PanUp,
        PanDown,
        CopyFile,
        DeleteFile,
        ShowInFolder,
        SaveAs,
        PrintFile,
        EditFile,
        SaveFrame,
        SaveFrameAs,
        ShowSavedFrame
    ]
);

/// The key contexts of a window with a file, and of one without a player.
const FILE: &str = "File";
const VIEWER: &str = "Viewer";

/// How long the files that are next to the first one wait to be prepared, so that they do not make it slower.
const PREFETCH_DELAY: Duration = Duration::from_millis(500);

/// The keys of FR-45. Those that also move or press a control are its own while it has the focus.
pub fn keys() -> Vec<KeyBinding> {
    let view = Some(VIEWER);
    let outside = format!("{VIEWER} && !{CONTROL}");
    let outside = Some(outside.as_str());
    // What is marked in a text is what is copied from it.
    let copy = format!("{FILE} && !{TEXT} && !{MENU}");
    let delete = format!("{FILE} && !{MENU}");
    vec![
        KeyBinding::new("pageup", Previous, Some(FILE)),
        KeyBinding::new("pagedown", Next, Some(FILE)),
        KeyBinding::new("i", ShowInformation, Some(FILE)),
        KeyBinding::new("e", EditFile, Some(FILE)),
        KeyBinding::new("ctrl-c", CopyFile, Some(&copy)),
        KeyBinding::new("ctrl-s", SaveAs, Some(&delete)),
        KeyBinding::new("ctrl-shift-s", SaveFrame, Some(&delete)),
        KeyBinding::new("ctrl-p", PrintFile, Some(&delete)),
        KeyBinding::new("delete", DeleteFile, Some(&delete)),
        KeyBinding::new("left", Previous, outside),
        KeyBinding::new("right", Next, outside),
        KeyBinding::new("space", PlayOrPause, outside),
        KeyBinding::new("+", ZoomIn, view),
        // The same key without Shift, where they share one.
        KeyBinding::new("=", ZoomIn, view),
        KeyBinding::new("-", ZoomOut, view),
        KeyBinding::new("ctrl-left", PanLeft, view),
        KeyBinding::new("ctrl-right", PanRight, view),
        KeyBinding::new("ctrl-up", PanUp, view),
        KeyBinding::new("ctrl-down", PanDown, view),
        KeyBinding::new("f11", FullScreen, view),
        KeyBinding::new("escape", LeaveFullScreen, view),
    ]
}

/// First sizes, reduced to fit the screen. In design pixels. The first one is for the start screen and for songs.
pub const START_SIZE: Size<f32> = Size {
    width: 960.0,
    height: 640.0,
};
const MEDIA_SIZE: Size<f32> = Size {
    width: 1280.0,
    height: 800.0,
};

/// The real pixels that the first window will have for its image in this screen. It is known before the
/// window exists, so that the image can be ready at the same time as it.
pub fn first_stage(screen: Screen) -> picture::Size {
    let side = |design: f32, screen_side: i32, bars: f32| {
        let whole = (design * screen.scale).min(screen_side as f32);
        (whole - bars * screen.scale).round().max(1.0) as u32
    };
    [
        side(MEDIA_SIZE.width, screen.width, 0.0),
        side(
            MEDIA_SIZE.height,
            screen.height,
            sizes::TITLE_BAR + sizes::BAR_IMAGE,
        ),
    ]
}

/// What a window with a file shows.
enum View {
    /// Nothing yet, or that it is opening if it takes long.
    Opening,
    Image(Entity<ImageView>),
    /// It covers the whole window and has its own title bar.
    Player {
        view: Entity<PlayerView>,
        _events: [Subscription; 3],
    },
    /// It has its own title bar too.
    Music {
        view: Entity<MusicView>,
        _events: [Subscription; 2],
    },
    Failed(ErrorKind),
}

struct OpenFile {
    /// The file that is shown or, during a change, the one that is about to be.
    path: PathBuf,
    /// The name of what is on screen.
    name: SharedString,
    view: View,
    /// The files that go with it, once they are known.
    folder: Option<FolderSequence>,
    /// The songs that were opened together with it.
    songs: Vec<PathBuf>,
    /// The queue that they had, if they come back after an update.
    queue: Option<Queue>,
    reading: Option<Task<()>>,
    /// The next file is on its way. Until it takes long, the one before it stays on screen.
    change: Option<Change>,
    /// How many files further on the user has asked for during the change.
    steps: isize,
    /// The user has asked during the change to edit the image that comes.
    wants_edit: bool,
}

struct Change {
    /// It has taken long enough to say so.
    late: bool,
    /// It is not known yet which file it is. Until then, what the user asks for waits in `steps`.
    looking: bool,
    waiting: Task<()>,
    _slow: Task<()>,
}

/// Files that wait until the user says whether to open so many windows.
struct Question {
    plan: OpenPlan<Opening>,
    focus: FocusHandle,
}

/// The offer to make Leview the default application.
struct Offer {
    focus: FocusHandle,
    stage: Stage,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// It says what to do.
    Steps,
    /// Windows Settings is open. When the user comes back, Windows is asked how it was left.
    Away,
    /// It says how it was left.
    Outcome,
}

pub struct MediaWindow {
    focus: FocusHandle,
    /// That of an image or an error. The players have their own.
    more: Entity<MenuButton>,
    /// Without one it is the start screen.
    file: Option<OpenFile>,
    /// What opens the images of the window, from the first one on.
    images: Option<Arc<dyn ImageSource>>,
    /// The volume of the last video of the window.
    sound: Option<Sound>,
    /// Where the user went last: -1 or 1, or 0 if there is only one file so far.
    direction: isize,
    prefetching: Option<Task<()>>,
    /// The files that the user is holding over the window.
    held_files: Option<ExternalPaths>,
    question: Option<Question>,
    deletion: Option<Deletion>,
    saving: Option<Saving>,
    printing: Option<Printing>,
    /// A frame of the video is being saved.
    is_framing: bool,
    /// The file is being edited, over its view.
    editing: Option<Editing>,
    offer: Option<Offer>,
    /// What happened with a file that the user did something with.
    notice: Entity<FileNotice>,
    /// The last copy, which the next one waits for.
    copying: Option<oneshot::Receiver<()>>,
    /// Where the video that is about to open has to go on, if it was already playing.
    resuming: Option<Place>,
    /// It stays open when the file changes.
    info: Option<(Entity<InfoPanel>, Subscription)>,
    /// What Windows shows of what plays here, from the first time that something does.
    controls: Option<WindowControls>,
    /// What there is to do here before Leview can end to be updated.
    updating: Option<Updating>,
    /// Why Windows was told that the session cannot end.
    session_reason: Option<SharedString>,
    /// What Windows knows it by. A test window has none.
    native: Option<NonZeroIsize>,
    _closing: Subscription,
}

impl MediaWindow {
    /// Opens a new window with a file, or with the start screen. `from_outside` if the user is in another
    /// program, whose windows would cover it.
    pub fn open(file: Option<Opening>, from_outside: bool, cx: &mut App) {
        let size = Self::first_size(file.as_ref());
        Self::open_file(
            file,
            from_outside,
            window_options(size, APP_NAME.into(), cx),
            cx,
        );
    }

    fn first_size(file: Option<&Opening>) -> Size<f32> {
        match file {
            Some(file) if !file.is_song() => MEDIA_SIZE,
            _ => START_SIZE,
        }
    }

    fn open_file(file: Option<Opening>, from_outside: bool, options: WindowOptions, cx: &mut App) {
        let show = move |media: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if from_outside {
                bring_to_front(window);
            }
            match file {
                Some(file) => media.show(file, window, cx),
                None => media.consider_offer(window, cx),
            }
        };
        Self::open_as(options, show, cx);
    }

    /// Opens a new window, which `init` prepares before it is seen.
    pub fn open_with(
        first_size: Size<f32>,
        init: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut App,
    ) {
        Self::open_as(window_options(first_size, APP_NAME.into(), cx), init, cx);
    }

    fn open_as(
        options: WindowOptions,
        init: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut App,
    ) {
        let opening = cx.open_window(options, move |window, cx| {
            // The first frame is on screen when the second one starts.
            window.on_next_frame(|window, _| {
                window.on_next_frame(|_, _| trace::event("window_visible"));
            });
            cx.new(|cx| {
                let mut media = Self::new(window, cx);
                init(&mut media, window, cx);
                // It opens again after the update. If it has something to answer, it is asked for first.
                if updates::is_installing(cx) && media.question.is_none() {
                    media.wait_for_update(window, cx);
                }
                media
            })
        });
        let underway = Underway::new(cx);
        cx.spawn(async move |cx| {
            let opened = opening.await;
            drop(underway);
            if let Err(error) = opened {
                trace::failure("window_failed", &error);
                cx.update(|cx| {
                    // Without a window nothing would ever close the program.
                    if cx.windows().is_empty() {
                        cx.quit();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        follow_from(window, cx);
        repeat_activation(window);
        // While the user was somewhere else, the folder may have changed.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.read_folder(window, cx);
                this.come_back(cx);
            }
        })
        .detach();
        cx.observe_global_in::<DefaultApp>(window, |this, window, cx| {
            this.consider_offer(window, cx);
            this.follow_default_app(cx);
        })
        .detach();
        // They may arrive after the window.
        cx.observe_global_in::<Preferences>(window, |this, window, cx| {
            this.consider_offer(window, cx);
        })
        .detach();
        // The control that had it may be gone or disabled.
        cx.on_focus_lost(window, |this, window, cx| {
            if let Some(focus) = this.dialog_focus().cloned() {
                window.focus(&focus, cx);
            } else if this.editing.is_some() || this.player().is_none() && this.music().is_none() {
                let focus = this.view_focus(cx);
                window.focus(&focus, cx);
            }
        })
        .detach();
        Self::guard_closing(window, cx);
        let closing = Self::end_with_window(window, cx);
        cx.observe_self(|this, cx| this.guard_session(cx)).detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            more: more_menu(&focus, window, cx),
            focus,
            file: None,
            images: None,
            sound: None,
            direction: 0,
            prefetching: None,
            held_files: None,
            question: None,
            deletion: None,
            saving: None,
            printing: None,
            is_framing: false,
            editing: None,
            offer: None,
            notice: cx.new(|_| FileNotice::default()),
            copying: None,
            resuming: None,
            info: None,
            controls: None,
            updating: None,
            native: native_handle(window),
            session_reason: None,
            _closing: closing,
        }
    }

    /// What plays ends with its window, although something still holds what the window had. In the background the program goes
    /// on, so nobody else would end it.
    fn end_with_window(window: &Window, cx: &mut Context<Self>) -> Subscription {
        let (own, this) = (window.window_handle().window_id(), cx.weak_entity());
        cx.on_window_closed(move |cx, closed| {
            if closed != own {
                return;
            }
            let this = this.clone();
            // Nearly always there is nothing left by then.
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| {
                    trace::event("closed_window_held");
                    this.controls = None;
                    // Before it ends, while it is known where it is.
                    if let Some(player) = this.player() {
                        player.read(cx).remember(cx);
                    }
                    if let Some(playback) = this.playback(cx) {
                        playback.update(cx, |playback, _| playback.let_go());
                    }
                    this.prefetching = None;
                    this.info = None;
                    this.editing = None;
                    this.file = None;
                    this.images = None;
                });
            });
        })
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn player(&self) -> Option<&Entity<PlayerView>> {
        match &self.file.as_ref()?.view {
            View::Player { view, .. } => Some(view),
            _ => None,
        }
    }

    pub fn music(&self) -> Option<&Entity<MusicView>> {
        match &self.file.as_ref()?.view {
            View::Music { view, .. } => Some(view),
            _ => None,
        }
    }

    fn image(&self) -> Option<&Entity<ImageView>> {
        match &self.file.as_ref()?.view {
            View::Image(image) => Some(image),
            _ => None,
        }
    }

    /// Whether a file can be shown in it, and nobody is asking anything in it.
    pub fn is_start_screen(&self) -> bool {
        self.file.is_none()
            && self.question.is_none()
            && self.offer.is_none()
            && self.updating.is_none()
    }

    /// Asks whether to open all these windows.
    pub fn ask_to_open(
        &mut self,
        plan: OpenPlan<Opening>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.held_files = None;
        self.question = Some(Question { plan, focus });
        cx.notify();
    }

    fn answer(&mut self, accepted: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Question { plan, .. }) = self.question.take() else {
            return;
        };
        // An update may have been waiting for this. The window is a start screen again.
        self.updating = None;
        let focus = self.right_focus(cx);
        window.focus(&focus, cx);
        cx.notify();
        if let Some(handle) = window
            .window_handle()
            .downcast::<Self>()
            .filter(|_| accepted)
        {
            cx.defer(move |cx| app::open_plan(plan, Origin::Window(handle), cx));
        }
    }

    /// The first start screen of all offers to make Leview the default application, unless it already is.
    fn consider_offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_known = !Preferences::are_coming(cx);
        if !self.is_start_screen() || !is_known || Preferences::of(cx).default_app_offer_done {
            return;
        }
        let Some(defaults) = DefaultApp::known(cx) else {
            return DefaultApp::ask_once(cx);
        };
        // Without the installer, Windows does not know Leview and nobody can choose it.
        if !defaults.is_registered {
            return;
        }
        let is_needed = !is_everything(defaults);
        Preferences::change(cx, |settings| settings.default_app_offer_done = true);
        if is_needed {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            self.held_files = None;
            self.offer = Some(Offer {
                focus,
                stage: Stage::Steps,
            });
            cx.notify();
        }
    }

    /// The user is in Leview again.
    fn come_back(&self, cx: &mut Context<Self>) {
        let is_waiting = |offer: &Offer| offer.stage != Stage::Steps;
        if self.offer.as_ref().is_some_and(is_waiting) {
            DefaultApp::ask(cx);
        }
    }

    /// Windows has said which formats open with Leview now.
    fn follow_default_app(&mut self, cx: &mut Context<Self>) {
        if let Some(offer) = self.offer.as_mut().filter(|_| !DefaultApp::is_asking(cx)) {
            if offer.stage == Stage::Away {
                offer.stage = Stage::Outcome;
            }
            cx.notify();
        }
    }

    fn open_windows_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(offer) = &mut self.offer {
            offer.stage = Stage::Away;
            DefaultApp::open_settings(cx);
        }
    }

    fn repeat_offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(offer) = &mut self.offer {
            offer.stage = Stage::Steps;
            // The button that was pressed goes away.
            window.focus(&offer.focus, cx);
            cx.notify();
        }
    }

    fn close_offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.offer = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn offer(&self, window: &Window, cx: &mut Context<Self>) -> Option<Dialog> {
        let Offer { focus, stage } = self.offer.as_ref()?;
        let on = |act: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let this = cx.weak_entity();
            move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| act(this, window, cx));
            }
        };
        let close = || on(Self::close_offer);
        let defaults = DefaultApp::known(cx).filter(|_| *stage == Stage::Outcome);
        let Some(defaults) = defaults else {
            let dialog = Dialog::new(
                focus.clone(),
                t(cx, "offer-title"),
                t(cx, "offer-text"),
                t(cx, "default-open"),
                on(|this, _, cx| this.open_windows_settings(cx)),
                close(),
                cx,
            );
            return Some(
                dialog
                    .cancel(t(cx, "offer-not-now"))
                    .accept_icon(Icon::External)
                    .content(default_app::steps(window, cx)),
            );
        };
        let everything = is_everything(defaults);
        let (title, accept) = if everything {
            ("offer-done-title", "offer-done")
        } else if defaults.ours.contains(&true) {
            ("offer-some-title", "offer-close")
        } else {
            ("offer-none-title", "offer-close")
        };
        let dialog = Dialog::new(
            focus.clone(),
            t(cx, title),
            SharedString::default(),
            t(cx, accept),
            close(),
            close(),
            cx,
        );
        let dialog = dialog.content(default_app::outcome(defaults, cx));
        Some(if everything {
            dialog.only_accept()
        } else {
            dialog.other(t(cx, "offer-again"), on(Self::repeat_offer))
        })
    }

    fn dialog(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(updating) = self.updating_dialog(cx) {
            return Some(updating.into_any_element());
        }
        if self.question.is_none() {
            if let Some(saving) = &self.saving {
                return Some(saving.dialog.clone().into_any_element());
            }
            if let Some(printing) = &self.printing {
                return Some(printing.dialog.clone().into_any_element());
            }
            if let Some(leaving) = self.leaving_dialog(cx) {
                return Some(leaving.into_any_element());
            }
            let deletion = self.deletion_dialog(cx);
            let dialog = deletion.or_else(|| self.offer(window, cx));
            return dialog.map(IntoElement::into_any_element);
        }
        let Question { plan, focus } = self.question.as_ref()?;
        let windows = plan.windows();
        let mut text = t_with(cx, "open-many-text", "count", plan.media.len()).to_string();
        if !plan.songs.is_empty() {
            text.push(' ');
            text.push_str(&t_with(cx, "open-many-songs", "count", plan.songs.len()));
        }
        let answer = |accepted: bool| {
            let this = cx.weak_entity();
            move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.answer(accepted, window, cx));
            }
        };
        let dialog = Dialog::new(
            focus.clone(),
            t_with(cx, "open-many-title", "count", windows),
            text.into(),
            t_with(cx, "open-many-accept", "count", windows),
            answer(true),
            answer(false),
            cx,
        );
        Some(dialog.into_any_element())
    }

    /// Shows a file in this window, instead of the start screen.
    pub fn show(&mut self, file: Opening, window: &mut Window, cx: &mut Context<Self>) {
        let Opening {
            path,
            early,
            songs,
            back,
        } = file;
        let (place, queue) = back.map(|back| (back.place, back.queue)).unzip();
        self.editing = None;
        self.say(None, cx);
        // The control that had the focus is gone.
        window.focus(&self.focus, cx);
        self.file = Some(OpenFile {
            name: file_name(&path),
            path,
            view: View::Opening,
            folder: None,
            songs,
            queue: queue.flatten(),
            reading: None,
            change: None,
            steps: 0,
            wants_edit: false,
        });
        self.follow_name(window);
        self.begin_change(window, cx);
        self.resuming = place;
        self.load(early, window, cx);
        self.read_folder(window, cx);
        cx.notify();
    }

    /// Says the name of the file in the window.
    fn follow_name(&mut self, window: &mut Window) {
        if let Some(file) = &mut self.file {
            file.name = file_name(&file.path);
            window.set_window_title(&format!("{} - {APP_NAME}", file.name));
        }
    }

    fn begin_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.resuming = None;
        let Some(file) = &mut self.file else {
            return;
        };
        let slow = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(LOADING_DELAY).await;
            let _ = this.update_in(cx, |this, window, cx| this.is_late(window, cx));
        });
        file.change = Some(Change {
            // If the user already sees that the one before it was opening, that does not blink.
            late: file.change.as_ref().is_some_and(|change| change.late),
            looking: false,
            waiting: Task::ready(()),
            _slow: slow,
        });
    }

    fn is_late(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(change) = self.file.as_mut().and_then(|file| file.change.as_mut()) {
            change.late = true;
            self.leave(window, cx);
            self.follow_name(window);
            self.tell_info(cx);
            cx.notify();
        }
    }

    /// Takes away what is on screen.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = &mut self.file else {
            return;
        };
        let playback = match std::mem::replace(&mut file.view, View::Opening) {
            View::Player { view, .. } => view.read(cx).playback().clone(),
            View::Music { view, .. } => view.read(cx).playback().clone(),
            _ => return,
        };
        self.sound = Some(playback.read(cx).sound());
        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        window.focus(&self.focus, cx);
    }

    /// Calls `then` with the answer: at once if it is already there, or during the change.
    fn wait<T: 'static>(
        &mut self,
        mut pending: Pending<T>,
        then: impl FnOnce(&mut Self, Result<T, Error>, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(known) = pending.try_recv().transpose() {
            return then(self, received(known), window, cx);
        }
        let waiting = cx.spawn_in(window, async move |this, cx| {
            let answer = received(pending.await);
            let _ = this.update_in(cx, |this, window, cx| then(this, answer, window, cx));
        });
        if let Some(change) = self.file.as_mut().and_then(|file| file.change.as_mut()) {
            change.waiting = waiting;
        }
    }

    /// Opens the file of the change. `early` is its source, if it was already asked for.
    fn load(
        &mut self,
        early: Option<Pending<Source>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = &self.file else {
            return;
        };
        let source = early.unwrap_or_else(|| {
            let sources = cx.global::<Sources>().0.clone();
            let stage = whole_stage(self.beside(window), window);
            sources(file.path.clone(), stage, self.images.clone())
        });
        self.wait(source, Self::found, window, cx);
    }

    /// It is known what the file is.
    fn found(
        &mut self,
        source: Result<Source, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = self.resuming.take().unwrap_or_default();
        // The songs that go with it have to play, whatever this one turns out to be.
        if self
            .file
            .as_ref()
            .is_some_and(|file| !file.songs.is_empty() || file.queue.is_some())
        {
            let (worker, news, refused) = match source {
                Ok(Source::Music(worker, news, refused)) => {
                    (worker as Box<dyn Playing>, news, refused)
                }
                other => {
                    let (worker, news) = (cx.global::<MusicTools>().player.clone())();
                    (worker, news, other.err())
                }
            };
            return self.play_songs((worker, news), refused, place, window, cx);
        }
        match source {
            Ok(Source::Image(images, opened)) => {
                self.images = Some(images);
                self.wait(opened, Self::opened, window, cx);
            }
            Ok(Source::Video(worker, news)) => {
                self.leave(window, cx);
                // The last image may be large, and nobody sees it any more.
                if let Some(images) = &self.images {
                    images.close();
                }
                let (sound, Some(file)) = (self.sound, &mut self.file) else {
                    return;
                };
                let path = file.path.clone();
                let before = Before {
                    sound,
                    late: file.change.as_ref().is_some_and(|change| change.late),
                    place,
                };
                let notice = self.notice.clone();
                let player = cx.new(|cx| {
                    let mut player = PlayerView::new(path, worker, news, before, window, cx);
                    player.set_file_notice(notice, cx);
                    player
                });
                let events =
                    cx.subscribe_in(&player, window, |this, _, event, window, cx| match event {
                        PlayerEvent::Failed(kind) => this.player_failed(*kind, window, cx),
                        PlayerEvent::Browse(steps) => this.browse(*steps, window, cx),
                        PlayerEvent::OnlySound => this.only_sound(window, cx),
                    });
                let followed = cx.observe_in(&player, window, |this, _, window, cx| {
                    this.tell_windows(window, cx);
                });
                // With its controls hidden, the view says nothing of the time.
                let playback = player.read(cx).playback().clone();
                let passed = cx.subscribe_in(&playback, window, |this, _, event, window, cx| {
                    if matches!(event, PlaybackEvent::Moved { new_second: true }) {
                        this.tell_windows(window, cx);
                    }
                });
                file.view = View::Player {
                    view: player,
                    _events: [events, followed, passed],
                };
                self.changed(window, cx);
            }
            Ok(Source::Music(worker, news, refused)) => {
                self.play_songs((worker, news), refused, place, window, cx);
            }
            Err(error) => {
                trace::failure("open_failed", &error);
                self.fail(error.kind, window, cx);
            }
        }
    }

    fn play_songs(
        &mut self,
        (worker, news): (Box<dyn Playing>, Receiver<News>),
        refused: Option<Error>,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave(window, cx);
        let sound = self.sound;
        let playback = cx.new(|cx| Playback::new(worker, news, sound, cx));
        self.show_music(playback, refused, place, window, cx);
    }

    /// What was taken for a video has only sound, so it is a song. Between the images and videos of a folder it stays
    /// where it is: its neighbours are not songs.
    fn only_sound(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_only_one = self.direction == 0
            && self
                .file
                .as_ref()
                .is_some_and(|file| file.change.is_none() && file.steps == 0);
        if let Some(player) = self.player().filter(|_| is_only_one) {
            let playback = player.read(cx).playback().clone();
            self.leave(window, cx);
            self.show_music(playback, None, Place::default(), window, cx);
        }
    }

    /// Goes on with the file of the window, and those that go with it, as songs.
    fn show_music(
        &mut self,
        playback: Entity<Playback>,
        refused: Option<Error>,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = &mut self.file else {
            return;
        };
        // Those of its folder are other ones.
        file.folder = None;
        file.reading = None;
        let songs = Songs {
            first: file.path.clone(),
            all: std::mem::take(&mut file.songs),
            queue: file.queue.take(),
        };
        let late = file.change.as_ref().is_some_and(|change| change.late);
        let notice = self.notice.clone();
        let view = cx.new(|cx| {
            let mut music = MusicView::new(songs, playback, refused, (late, place), window, cx);
            music.set_file_notice(notice, cx);
            music
        });
        let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
            MusicEvent::Changed(path) => {
                if let Some(file) = &mut this.file {
                    file.path = path.clone();
                }
                this.follow_name(window);
                this.tell_info(cx);
            }
            MusicEvent::Failed(kind) => this.fail(*kind, window, cx),
            MusicEvent::Broken(kind) => {
                // Without what plays it, nobody can go on editing it.
                this.carry_out(Intent::Leave, window, cx);
                if let Some(music) = this.music().cloned() {
                    music.update(cx, |music, cx| music.fail(*kind, window, cx));
                }
            }
            MusicEvent::Empty => this.empty(window, cx),
            MusicEvent::QueueShown => {
                this.info = None;
                cx.notify();
            }
        });
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        let followed = cx.observe_in(&view, window, |this, _, window, cx| {
            this.tell_windows(window, cx);
        });
        file.view = View::Music {
            view,
            _events: [events, followed],
        };
        self.changed(window, cx);
    }

    fn opened(
        &mut self,
        opened: Result<Opened, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let opened = match opened {
            Ok(opened) => opened,
            Err(error) => {
                trace::failure("open_failed", &error);
                return self.fail(error.kind, window, cx);
            }
        };
        self.leave(window, cx);
        let beside = self.beside(window);
        if let (Some(file), Some(images)) = (&mut self.file, self.images.clone()) {
            let name = file_name(&file.path);
            file.view =
                View::Image(cx.new(|cx| ImageView::new(name, images, opened, beside, window, cx)));
        }
        self.changed(window, cx);
    }

    fn player_failed(&mut self, kind: ErrorKind, window: &mut Window, cx: &mut Context<Self>) {
        let is_changing = self.file.as_ref().is_some_and(|file| file.change.is_some());
        if is_changing {
            // The error is not of the file that is on its way.
            self.leave(window, cx);
            cx.notify();
        } else {
            // Without what plays it, nobody can go on editing it.
            self.editing = None;
            self.fail(kind, window, cx);
        }
    }

    /// Says why the file cannot be shown.
    fn fail(&mut self, kind: ErrorKind, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(window, cx);
        if let Some(file) = &mut self.file {
            file.view = View::Failed(kind);
        }
        // What can be done now is in the bars.
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        self.changed(window, cx);
    }

    /// The file is on screen. The user may have asked for another one since then.
    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_name(window);
        if let Some(file) = &mut self.file {
            file.change = None;
            if file.steps != 0 {
                self.go(window, cx);
            } else if std::mem::take(&mut file.wants_edit) && matches!(file.view, View::Image(_)) {
                self.edit_file(&EditFile, window, cx);
            }
        }
        // The new view takes the focus, even from a dialog over it.
        if let Some(focus) = self.dialog_focus().cloned() {
            window.focus(&focus, cx);
        }
        self.prefetch(window, cx);
        self.tell_player(cx);
        self.tell_info(cx);
        self.share_info(cx);
        self.tell_windows(window, cx);
        cx.notify();
    }

    /// The width that the information panel takes from the file.
    fn beside(&self, window: &Window) -> f32 {
        self.info.as_ref().map_or(0.0, |_| info::room(window))
    }

    /// What the information panel is about.
    fn subject(&self, cx: &App) -> Option<Subject> {
        let file = self.file.as_ref()?;
        // What is on screen is still the file before the one of the path.
        let is_ahead = file.change.as_ref().is_some_and(|change| !change.looking);
        let kind = match &file.view {
            _ if is_ahead => Kind::Unknown,
            View::Image(image) => Kind::Image(image.read(cx).info().clone()),
            View::Player { .. } => Kind::Video,
            View::Music { .. } => Kind::Song,
            View::Opening | View::Failed(_) => Kind::Unknown,
        };
        let path = file.path.clone();
        Some(Subject { path, kind })
    }

    /// Whether there is something to say of the file. One that is not there has only its name.
    fn has_info(&self) -> bool {
        let is_missing = |file: &OpenFile| matches!(file.view, View::Failed(ErrorKind::NotFound));
        self.file.as_ref().is_some_and(|file| !is_missing(file))
    }

    fn tell_info(&self, cx: &mut Context<Self>) {
        if let (Some((info, _)), Some(subject)) = (&self.info, self.subject(cx)) {
            info.update(cx, |info, cx| info.follow(subject, cx));
        }
    }

    /// Gives the panel to a view that covers the whole window.
    fn share_info(&self, cx: &mut Context<Self>) {
        let info = self.info.as_ref().map(|(info, _)| info.clone());
        if let Some(player) = self.player().cloned() {
            player.update(cx, |player, cx| player.set_info(info, cx));
        } else if let Some(music) = self.music().cloned() {
            music.update(cx, |music, cx| music.set_info(info, cx));
        }
    }

    fn turn_info(&mut self, _: &ShowInformation, window: &mut Window, cx: &mut Context<Self>) {
        // It would open where nobody sees it.
        if !info::is_seen(window) || self.editing.is_some() {
            return;
        }
        if self.info.is_some() {
            return self.close_info(window, cx);
        }
        if let Some(subject) = self.subject(cx).filter(|_| self.has_info()) {
            trace::event("input");
            // It is on screen when the frame after the next one starts.
            window.on_next_frame(|window, _| {
                window.on_next_frame(|_, _| trace::event("info_visible"));
            });
            self.info = Some(info::open(subject, Self::close_info, window, cx));
            self.share_info(cx);
            cx.notify();
        }
    }

    fn close_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.info = None;
        self.share_info(cx);
        // What had it may have been in the panel.
        let focus = self.view_focus(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// The focus of what is on screen.
    fn view_focus(&self, cx: &App) -> FocusHandle {
        if let Some(editing) = &self.editing {
            return editing.focus(cx);
        }
        match self.file.as_ref().map(|file| &file.view) {
            Some(View::Player { view, .. }) => view.read(cx).focus().clone(),
            Some(View::Music { view, .. }) => view.read(cx).focus().clone(),
            _ => self.focus.clone(),
        }
    }

    /// Goes that many files further on in the folder, or back.
    pub fn browse(&mut self, steps: isize, window: &mut Window, cx: &mut Context<Self>) {
        let is_asked = self.updating.as_ref().is_some_and(Updating::is_asking);
        let is_busy = self.saving.is_some() || self.printing.is_some() || is_asked;
        if is_busy || self.deletion.as_ref().is_some_and(Deletion::is_working) {
            return;
        }
        if self.editing.is_some() {
            return match self.music().map(|music| music.read(cx)) {
                // As in the player, it only starts again.
                Some(music) if steps < 0 && !music.would_change(steps, cx) => {
                    let playback = music.playback().clone();
                    playback.update(cx, |playback, cx| playback.jump(0, true, cx));
                }
                _ => self.finish_editing(Intent::Browse(steps), window, cx),
            };
        }
        // Nobody asks about a file that is not on screen any more.
        self.deletion = None;
        self.say(None, cx);
        if let Some(music) = self.music().cloned() {
            return music.update(cx, |music, cx| music.browse(steps, window, cx));
        }
        let Some(file) = self.file.as_mut().filter(|file| file.folder.is_some()) else {
            return;
        };
        trace::event("input");
        self.direction = steps.signum();
        file.steps += steps;
        file.wants_edit = false;
        // A file that is about to be seen is not skipped, so that something is seen while a key is held down.
        let can_start = |change: &Change| change.late && !change.looking;
        if file.change.as_ref().is_none_or(can_start) {
            self.go(window, cx);
        }
    }

    /// Looks for the file that the user has asked for, passing over those that are not there any more.
    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = &mut self.file else {
            return;
        };
        let steps = std::mem::take(&mut file.steps);
        let Some(folder) = file.folder.clone() else {
            return;
        };
        let moved = cx.background_spawn(cx.global::<FolderSource>().0.go(folder, steps));
        let waiting = cx.spawn_in(window, async move |this, cx| {
            let folder = moved.await;
            let _ = this.update_in(cx, |this, window, cx| this.moved(folder, window, cx));
        });
        self.begin_change(window, cx);
        if let Some(change) = self.file.as_mut().and_then(|file| file.change.as_mut()) {
            change.waiting = waiting;
            change.looking = true;
        }
    }

    fn moved(&mut self, folder: FolderSequence, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = &mut self.file else {
            return;
        };
        let is_same = folder.current() == file.path;
        file.path = folder.current().to_owned();
        file.folder = Some(folder);
        let mut is_late = false;
        if let Some(change) = &mut file.change {
            change.looking = false;
            is_late = change.late;
        }
        if is_late && file.steps != 0 {
            // The user has already asked for another one, and there is nothing on screen to keep.
            self.go(window, cx);
        } else if is_same && !matches!(file.view, View::Opening) {
            // There was nothing else on that side.
            self.changed(window, cx);
        } else {
            self.load(None, window, cx);
        }
    }

    /// Reads which files go with this one.
    fn read_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A song has its own queue, which does not change while it plays.
        let needs_it = |file: &&mut OpenFile| {
            file.reading.is_none() && !matches!(file.view, View::Music { .. })
        };
        let Some(file) = self.file.as_mut().filter(needs_it) else {
            return;
        };
        let read = cx
            .global::<FolderSource>()
            .0
            .read(file.path.clone(), sequence::belongs);
        let read = cx.background_spawn(read);
        file.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let folder = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(file) = &mut this.file else {
                    return;
                };
                file.reading = None;
                match folder {
                    // The user has gone to another file in the meantime.
                    Ok(folder) if !is_same_file(&folder, file) => this.read_folder(window, cx),
                    Ok(folder) => {
                        trace::event("folder_read");
                        file.folder = Some(folder);
                        this.prefetch(window, cx);
                        this.tell_player(cx);
                        cx.notify();
                    }
                    Err(error) => trace::failure("folder_failed", &error),
                }
            });
        }));
    }

    /// Whether there is a previous file and a next one.
    fn can_go(&self) -> [bool; 2] {
        let folder = self.file.as_ref().and_then(|file| file.folder.as_ref());
        folder.map_or([false; 2], |folder| {
            [folder.previous().is_some(), folder.next().is_some()]
        })
    }

    fn tell_player(&self, cx: &mut Context<Self>) {
        let can_go = self.can_go();
        if let Some(player) = self.player().cloned() {
            player.update(cx, |player, cx| player.set_neighbours(can_go, cx));
        }
    }

    /// Prepares the images that are next to this file, first the one that the user is going to.
    fn prefetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let delay = if self.direction == 0 {
            PREFETCH_DELAY
        } else {
            Duration::ZERO
        };
        self.prefetching = Some(cx.spawn_in(window, async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let _ = this.update_in(cx, |this, window, _| this.prefetch_now(window));
        }));
    }

    fn prefetch_now(&self, window: &Window) {
        let file = self.file.as_ref().filter(|file| file.change.is_none());
        let folder = file.and_then(|file| file.folder.as_ref());
        let (Some(folder), Some(images)) = (folder, &self.images) else {
            return;
        };
        let mut likely = [folder.next(), folder.previous()];
        if self.direction < 0 {
            likely.reverse();
        }
        let is_image = |path: &std::path::Path| family_of_name(path) == Some(Family::Image);
        let likely = likely.into_iter().flatten().filter(|path| is_image(path));
        let stage = whole_stage(self.beside(window), window);
        images.prefetch(likely.map(Into::into).collect(), stage);
    }

    fn change_image(
        &self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut ImageView, &mut Context<ImageView>),
    ) {
        if let Some(image) = self.image().cloned() {
            image.update(cx, act);
        }
    }

    fn play_or_pause(&mut self, _: &PlayOrPause, window: &mut Window, cx: &mut Context<Self>) {
        self.change_image(cx, |image, cx| image.play_or_pause(window, cx));
    }

    fn full_screen(&mut self, _: &FullScreen, window: &mut Window, _: &mut Context<Self>) {
        // Out of it, an error would have no bars. An editor needs its own.
        if self.editing.is_none() && (window.is_fullscreen() || self.image().is_some()) {
            window.toggle_fullscreen();
        }
    }

    fn leave_full_screen(
        &mut self,
        _: &LeaveFullScreen,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
    }

    fn choose_files(&mut self, _: &OpenFiles, window: &mut Window, cx: &mut Context<Self>) {
        let Some(handle) = window.window_handle().downcast::<Self>() else {
            return;
        };
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |_, cx| match chosen.await {
            Ok(Ok(Some(paths))) => cx.update(|cx| app::open(paths, Origin::Window(handle), cx)),
            Ok(Err(error)) => trace::failure("open_dialog_failed", &error),
            // Cancelled, or the window closed.
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    fn hold_files(&mut self, files: &ExternalPaths, cx: &mut Context<Self>) {
        if self.held_files.as_ref() != Some(files) {
            self.held_files = Some(files.clone());
            cx.notify();
        }
    }

    /// They are over the window no more, because they have left it or have been dropped.
    fn release_files(&mut self, cx: &mut Context<Self>) -> Option<ExternalPaths> {
        let files = self.held_files.take()?;
        cx.notify();
        Some(files)
    }

    fn drop_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(files) = self.release_files(cx) else {
            return;
        };
        // They would be drawn in the windows that open now.
        cx.stop_active_drag(window);
        if let Some(handle) = window.window_handle().downcast::<Self>() {
            app::open(files.paths().to_vec(), Origin::Window(handle), cx);
        }
    }
}

/// Whether a folder was read for the file that the window has now, whose name may have other capitals in it.
fn is_same_file(folder: &FolderSequence, file: &OpenFile) -> bool {
    let name = |path: &std::path::Path| path.as_os_str().to_string_lossy().to_lowercase();
    name(folder.current()) == name(&file.path)
}

impl Render for MediaWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(file) = &self.file else {
            let screen = match &self.held_files {
                Some(files) => drop_screen(files.paths().len(), cx).into_any_element(),
                None => start_screen(cx).into_any_element(),
            };
            let bar = TitleBar::new(APP_NAME.into())
                .notice(notice::of(false, window, cx))
                .actions(settings_button(cx));
            let body = stage(cx).relative().child(screen).child(self.notices());
            let frame = WindowFrame::new(bar, body);
            return self.whole(frame, window, cx);
        };
        if let Some(editing) = &self.editing {
            return self.whole(editing.editor.view(), window, cx);
        }
        let is_late = file.change.as_ref().is_some_and(|change| change.late);
        let view: AnyElement = match &file.view {
            View::Player { view, .. } => return self.whole(view.clone(), window, cx),
            View::Music { view, .. } => return self.whole(view.clone(), window, cx),
            View::Image(image) => {
                let image = image.clone();
                let beside = self.beside(window);
                image.update(cx, |image, cx| image.follow(beside, window, cx));
                image.into_any_element()
            }
            View::Opening if is_late => loading(cx).into_any_element(),
            View::Opening => Empty.into_any_element(),
            View::Failed(reason) => file_error(file.name.clone(), *reason, cx).into_any_element(),
        };
        let edits = match &file.view {
            View::Failed(_) => Edits::Never,
            View::Opening if is_late => Edits::Waiting,
            _ => Edits::Allowed,
        };
        let view = stage(cx)
            .relative()
            .min_h_0()
            .child(view)
            .child(self.notices());
        if window.is_fullscreen() {
            return self.whole(view.size_full(), window, cx);
        }
        let name = file.name.clone();
        let (image, can_go) = (self.image().cloned(), self.can_go());
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(view)
                    .children(self.info.as_ref().map(|(info, _)| info.clone())),
            )
            .child(bar(image.as_ref(), can_go, window, cx));
        let is_open = self.info.is_some();
        let info = info::button(&self.focus, is_open, cx).disabled(!self.has_info() && !is_open);
        let acts = Acts {
            view: &self.focus,
            edit: self.edit_button(cx),
            info,
            more: &self.more,
            edits,
            can_show: self.can_show(),
            can_save: matches!(file.view, View::Image(_) | View::Opening),
            can_print: matches!(file.view, View::Image(_)),
            can_frame: false,
            speed: None,
            unseen: false,
        };
        let title = TitleBar::new(name)
            .notice(notice::of(false, window, cx))
            .actions(acts.bar(window, cx));
        self.whole(WindowFrame::new(title, body), window, cx)
    }
}

impl MediaWindow {
    fn notices(&self) -> Div {
        notices().child(self.notice.clone())
    }

    /// What every window answers to, around what it shows.
    fn whole(&self, content: impl IntoElement, window: &Window, cx: &mut Context<Self>) -> Div {
        let context = match self.file.as_ref().map(|file| &file.view) {
            // It has its own keys.
            _ if self.editing.is_some() => None,
            None => None,
            Some(View::Player { .. } | View::Music { .. }) => Some(FILE.to_owned()),
            Some(_) => Some(format!("{FILE} {VIEWER}")),
        };
        let whole = div().relative().size_full();
        if let Some(dialog) = self.dialog(window, cx) {
            // What is behind does nothing until there is an answer.
            return whole.child(content).child(dialog);
        }
        whole
            .track_focus(&self.focus)
            .when_some(context, |window, context| {
                window.key_context(context.as_str())
            })
            .on_action(cx.listener(Self::choose_files))
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
            .on_action(cx.listener(|this, _: &Previous, window, cx| this.browse(-1, window, cx)))
            .on_action(cx.listener(|this, _: &Next, window, cx| this.browse(1, window, cx)))
            .when(self.image().is_some(), |window| {
                let zoom = |steps| {
                    move |this: &mut Self, cx: &mut Context<Self>| {
                        this.change_image(cx, |image, cx| image.zoom_by_steps(steps, cx));
                    }
                };
                let pan = |towards| {
                    move |this: &mut Self, cx: &mut Context<Self>| {
                        this.change_image(cx, |image, cx| image.pan(towards, cx));
                    }
                };
                let (zoom_in, zoom_out) = (zoom(1), zoom(-1));
                let (left, right) = (pan([-1.0, 0.0]), pan([1.0, 0.0]));
                let (up, down) = (pan([0.0, -1.0]), pan([0.0, 1.0]));
                window
                    .on_action(cx.listener(move |this, _: &ZoomIn, _, cx| zoom_in(this, cx)))
                    .on_action(cx.listener(move |this, _: &ZoomOut, _, cx| zoom_out(this, cx)))
                    .on_action(cx.listener(move |this, _: &PanLeft, _, cx| left(this, cx)))
                    .on_action(cx.listener(move |this, _: &PanRight, _, cx| right(this, cx)))
                    .on_action(cx.listener(move |this, _: &PanUp, _, cx| up(this, cx)))
                    .on_action(cx.listener(move |this, _: &PanDown, _, cx| down(this, cx)))
                    .on_action(cx.listener(Self::play_or_pause))
            })
            .on_action(cx.listener(Self::full_screen))
            .when(self.file.is_some(), |window| {
                window
                    .on_action(cx.listener(Self::turn_info))
                    .on_action(cx.listener(Self::copy_file))
                    .on_action(cx.listener(Self::delete_file))
                    .on_action(cx.listener(Self::save_as))
                    .on_action(cx.listener(Self::print_file))
                    .on_action(cx.listener(Self::save_frame))
                    .on_action(cx.listener(Self::save_frame_as))
                    .on_action(cx.listener(Self::show_saved_frame))
                    .on_action(cx.listener(Self::edit_file))
                    .on_action(cx.listener(Self::show_in_folder))
            })
            .on_action(cx.listener(Self::leave_full_screen))
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                    let files = event.drag(cx).clone();
                    this.hold_files(&files, cx);
                }),
            )
            .child(content)
            .child(held_files_end(cx))
    }
}

/// Listens for held files that leave the window or are dropped, which GPUI tells as the release of a button. Its
/// `on_drop` does nothing if the last thing that was used is the keyboard: until the pointer moves by itself, and that
/// of a file that is held does not count, it takes no element as being under it.
fn held_files_end(cx: &mut Context<MediaWindow>) -> impl IntoElement {
    let this = cx.entity().downgrade();
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            let left = this.clone();
            window.on_mouse_event(move |event: &FileDropEvent, _, _, cx| {
                if matches!(event, FileDropEvent::Exited) {
                    let _ = left.update(cx, |this, cx| this.release_files(cx));
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    let _ = this.update(cx, |this, cx| this.drop_files(window, cx));
                }
            });
        },
    )
    .absolute()
}

#[cfg(test)]
mod controls_tests;
#[cfg(test)]
mod edit_object_tests;
#[cfg(test)]
mod edit_tests;
#[cfg(test)]
mod edit_video_tests;
#[cfg(test)]
mod file_tests;
#[cfg(test)]
mod folder_tests;
#[cfg(test)]
mod frame_tests;
#[cfg(test)]
mod info_tests;
#[cfg(test)]
mod offer_tests;
#[cfg(test)]
mod print_tests;
#[cfg(test)]
mod save_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod update_tests;
