//! The window of one file, and of those that are with it in its folder (FR-03). Without a file it is the
//! start screen.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Div, DragMoveEvent, Empty, Entity, ExternalPaths,
    FileDropEvent, FocusHandle, InteractiveElement, IntoElement, KeyBinding, ParentElement,
    PathPromptOptions, Render, SharedString, Size, Styled, Subscription, Task, TitlebarOptions,
    Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, actions, canvas, div,
    prelude::FluentBuilder, px, size,
};
use leview_core::formats::{Family, family_of};
use leview_core::sequence::FolderSequence;
use leview_core::{Error, ErrorKind, picture, trace};
use leview_win::window::Screen;

use super::bar::bar;
use super::start::{drop_screen, start_screen};
use crate::app::{self, FocusNext, FocusPrevious, OpenFiles, Origin};
use crate::opening::{FolderSource, Opening, Source, Sources, received};
use crate::player::{FullScreen, LeaveFullScreen, PlayOrPause, PlayerEvent, PlayerView, Sound};
use crate::ui::focus::CONTROL;
use crate::ui::frame::{WindowFrame, bring_to_front, stage};
use crate::ui::tokens::{Theme, size as sizes};
use crate::viewer::file_error::{file_error, file_name};
use crate::viewer::image::{ImageSource, ImageView, LOADING_DELAY, loading, whole_stage};
use crate::workers::{Opened, Pending};

actions!(
    media,
    [
        Previous, Next, ZoomIn, ZoomOut, PanLeft, PanRight, PanUp, PanDown
    ]
);

const APP_NAME: &str = "Leview";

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
    vec![
        KeyBinding::new("pageup", Previous, Some(FILE)),
        KeyBinding::new("pagedown", Next, Some(FILE)),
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

/// First sizes, reduced to fit the screen, and the smallest one. In design pixels.
const START_SIZE: Size<f32> = Size {
    width: 960.0,
    height: 640.0,
};
const MEDIA_SIZE: Size<f32> = Size {
    width: 1280.0,
    height: 800.0,
};
const MIN_SIZE: Size<f32> = Size {
    width: 420.0,
    height: 480.0,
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
        _events: Subscription,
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
    reading: Option<Task<()>>,
    /// The next file is on its way. Until it takes long, the one before it stays on screen.
    change: Option<Change>,
    /// How many files further on the user has asked for during the change.
    steps: isize,
}

struct Change {
    /// It has taken long enough to say so.
    late: bool,
    /// It is not known yet which file it is. Until then, what the user asks for waits in `steps`.
    looking: bool,
    waiting: Task<()>,
    _slow: Task<()>,
}

pub struct MediaWindow {
    focus: FocusHandle,
    /// Without one it is the start screen.
    file: Option<OpenFile>,
    /// What opens the images of the window, from the first one on.
    images: Option<Arc<dyn ImageSource>>,
    /// The volume of the last video of the window.
    sound: Option<Sound>,
    /// Where the user went last: -1 or 1, or 0 if there is only one file so far.
    direction: isize,
    prefetching: Option<Task<()>>,
    /// How many files the user is holding over the window.
    held_files: Option<usize>,
}

impl MediaWindow {
    /// Opens a new window with a file, or with the start screen. `from_outside` if the user is in another
    /// program, whose windows would cover it.
    pub fn open(file: Option<Opening>, from_outside: bool, cx: &mut App) {
        let first_size = if file.is_some() {
            MEDIA_SIZE
        } else {
            START_SIZE
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(first_size.width), px(first_size.height)),
                cx,
            ))),
            window_min_size: Some(size(px(MIN_SIZE.width), px(MIN_SIZE.height))),
            titlebar: Some(TitlebarOptions {
                title: Some(APP_NAME.into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let opening = cx.open_window(options, move |window, cx| {
            // The first frame is on screen when the second one starts.
            window.on_next_frame(|window, _| {
                window.on_next_frame(|_, _| trace::event("window_visible"));
            });
            if from_outside {
                bring_to_front(window);
            }
            cx.new(|cx| {
                let mut media = Self::new(window, cx);
                if let Some(file) = file {
                    media.show(file, window, cx);
                }
                media
            })
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opening.await {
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

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_appearance(window, |_, window, cx| {
            Theme::follow(window.appearance(), cx);
        })
        .detach();
        // While the user was somewhere else, the folder may have changed.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.read_folder(window, cx);
            }
        })
        .detach();
        // The control that had it may be gone or disabled.
        cx.on_focus_lost(window, |this, window, cx| {
            if this.player().is_none() {
                window.focus(&this.focus, cx);
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            focus,
            file: None,
            images: None,
            sound: None,
            direction: 0,
            prefetching: None,
            held_files: None,
        }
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

    fn image(&self) -> Option<&Entity<ImageView>> {
        match &self.file.as_ref()?.view {
            View::Image(image) => Some(image),
            _ => None,
        }
    }

    pub fn is_start_screen(&self) -> bool {
        self.file.is_none()
    }

    /// Shows a file in this window, instead of the start screen.
    pub fn show(&mut self, file: Opening, window: &mut Window, cx: &mut Context<Self>) {
        let Opening { path, early } = file;
        // The control that had the focus is gone.
        window.focus(&self.focus, cx);
        self.held_files = None;
        self.file = Some(OpenFile {
            name: file_name(&path),
            path,
            view: View::Opening,
            folder: None,
            reading: None,
            change: None,
            steps: 0,
        });
        self.follow_name(window);
        self.begin_change(window, cx);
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
            cx.notify();
        }
    }

    /// Takes away what is on screen.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = &mut self.file else {
            return;
        };
        if let View::Player { view, .. } = std::mem::replace(&mut file.view, View::Opening) {
            self.sound = Some(view.read(cx).sound());
            window.set_background_appearance(WindowBackgroundAppearance::Opaque);
            window.focus(&self.focus, cx);
        }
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
            sources(file.path.clone(), whole_stage(window), self.images.clone())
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
                let (path, late) = (
                    file.path.clone(),
                    file.change.as_ref().is_some_and(|change| change.late),
                );
                let player =
                    cx.new(|cx| PlayerView::new(path, worker, news, sound, late, window, cx));
                let events =
                    cx.subscribe_in(&player, window, |this, _, event, window, cx| match event {
                        PlayerEvent::Failed(kind) => this.player_failed(*kind, window, cx),
                        PlayerEvent::Browse(steps) => this.browse(*steps, window, cx),
                    });
                file.view = View::Player {
                    view: player,
                    _events: events,
                };
                self.changed(window, cx);
            }
            Err(error) => {
                trace::failure("open_failed", &error);
                self.fail(error.kind, window, cx);
            }
        }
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
        if let (Some(file), Some(images)) = (&mut self.file, self.images.clone()) {
            let name = file_name(&file.path);
            file.view = View::Image(cx.new(|cx| ImageView::new(name, images, opened, window, cx)));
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
            }
        }
        self.prefetch(window, cx);
        self.tell_player(cx);
        cx.notify();
    }

    /// Goes that many files further on in the folder, or back.
    pub fn browse(&mut self, steps: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.file.as_mut().filter(|file| file.folder.is_some()) else {
            return;
        };
        trace::event("input");
        self.direction = steps.signum();
        file.steps += steps;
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
        let Some(file) = self.file.as_mut().filter(|file| file.reading.is_none()) else {
            return;
        };
        let read = cx.global::<FolderSource>().0.read(file.path.clone());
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
        let is_image = |path: &std::path::Path| {
            path.extension().is_some_and(|extension| {
                let extension = extension.to_string_lossy().to_lowercase();
                family_of(&extension) == Some(Family::Image)
            })
        };
        let likely = likely.into_iter().flatten().filter(|path| is_image(path));
        images.prefetch(likely.map(Into::into).collect(), whole_stage(window));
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
        // Out of it, an error would have no bars.
        if window.is_fullscreen() || self.image().is_some() {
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

    fn drop_files(&mut self, files: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        self.hold_files(None, cx);
        if let Some(handle) = window.window_handle().downcast::<Self>() {
            app::open(files.paths().to_vec(), Origin::Window(handle), cx);
        }
    }

    fn hold_files(&mut self, files: Option<usize>, cx: &mut Context<Self>) {
        if self.held_files != files {
            self.held_files = files;
            cx.notify();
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
            let screen = match self.held_files {
                Some(files) => drop_screen(files, cx).into_any_element(),
                None => start_screen(cx).into_any_element(),
            };
            let frame = WindowFrame::new(APP_NAME.into(), stage(cx).child(screen));
            return self.whole(frame, cx);
        };
        let is_late = file.change.as_ref().is_some_and(|change| change.late);
        let view: AnyElement = match &file.view {
            View::Player { view, .. } => return self.whole(view.clone(), cx),
            View::Image(image) => {
                let image = image.clone();
                image.update(cx, |image, cx| image.follow(window, cx));
                image.into_any_element()
            }
            View::Opening if is_late => loading(cx).into_any_element(),
            View::Opening => Empty.into_any_element(),
            View::Failed(reason) => file_error(file.name.clone(), *reason, cx).into_any_element(),
        };
        let view = stage(cx).min_h_0().child(view);
        if window.is_fullscreen() {
            return self.whole(view.size_full(), cx);
        }
        let name = file.name.clone();
        let (image, can_go) = (self.image().cloned(), self.can_go());
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(view)
            .child(bar(image.as_ref(), can_go, window, cx));
        self.whole(WindowFrame::new(name, body), cx)
    }
}

impl MediaWindow {
    /// What every window answers to, around what it shows.
    fn whole(&self, content: impl IntoElement, cx: &mut Context<Self>) -> Div {
        let context = match (&self.file, self.player()) {
            (None, _) => None,
            (Some(_), Some(_)) => Some(FILE.to_owned()),
            (Some(_), None) => Some(format!("{FILE} {VIEWER}")),
        };
        div()
            .relative()
            .size_full()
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
            .on_action(cx.listener(Self::leave_full_screen))
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                    let files = event.drag(cx).paths().len();
                    this.hold_files(Some(files), cx);
                }),
            )
            .on_drop(cx.listener(Self::drop_files))
            .child(content)
            .child(files_left(cx))
    }
}

/// Listens for held files that leave the window without being dropped. GPUI has no event of an element
/// for it.
fn files_left(cx: &mut Context<MediaWindow>) -> impl IntoElement {
    let this = cx.entity().downgrade();
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            window.on_mouse_event(move |event: &FileDropEvent, _, _, cx| {
                if matches!(event, FileDropEvent::Exited) {
                    let _ = this.update(cx, |this, cx| this.hold_files(None, cx));
                }
            });
        },
    )
    .absolute()
}

#[cfg(test)]
mod folder_tests;
#[cfg(test)]
mod tests;
