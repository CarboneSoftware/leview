//! The view of a video: its picture with the controls over it. Design: `video-player-*`.

pub mod bar;
pub mod media_controls;
pub mod playback;
mod preview;
mod resume;
pub mod surface;
pub mod time;
pub mod tracks;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use futures_channel::mpsc::Receiver;
use gpui::prelude::FluentBuilder;
use gpui::{
    Action, AnyElement, App, AppContext, ClickEvent, Context, DispatchPhase, Div, Entity,
    EventEmitter, FocusHandle, Global, InteractiveElement, IntoElement, KeyBinding, KeyDownEvent,
    MouseMoveEvent, ParentElement, Pixels, Point, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, WindowBackgroundAppearance,
    actions, canvas, div, px, rgb, text,
};
use leview_core::export_plan::LEAST_MS;
use leview_core::{Error, ErrorKind, trace};
use leview_win::messages::StillPointer;

use self::bar::Bar;
use self::playback::{Place, Playback, PlaybackEvent, Sound};
use self::resume::Resume;
use self::surface::VideoSurface;
use self::tracks::{ChooseSpeed, speed_menu, subtitle_formats, tracks_menu};
use crate::app::{FocusNext, FocusPrevious};
use crate::i18n::{t, t_with};
use crate::info::{self, InfoPanel};
use crate::media_worker::News;
use crate::opening::Playing;
use crate::ui::bar_menu::{BarMenu, Face};
use crate::ui::button::{Button, ButtonKind, IconButton};
use crate::ui::focus::{CONTROL, TEXT};
use crate::ui::frame::{TitleBar, native_handle};
use crate::ui::icon::Icon;
use crate::ui::menu::MenuButton;
use crate::ui::notice::{Notice, notices};
use crate::ui::tokens::{BODY, StyledText, Theme, size as sizes, space};
use crate::update::notice;
use crate::viewer::file_error::file_name;
use crate::viewer::image::LOADING_DELAY;
use crate::windows::file_notice::FileNotice;
use crate::windows::more::{Acts, Editable, Edits, edit_button, more_menu};

actions!(
    player,
    [
        PlayOrPause,
        Back,
        Forward,
        VolumeUp,
        VolumeDown,
        Mute,
        FullScreen,
        LeaveFullScreen
    ]
);

/// The key context of a player.
pub const PLAYER: &str = "Player";
/// The controls hide after the pointer has been still for this long.
const STILL: Duration = Duration::from_secs(3);
/// While they are hidden, how often the pointer is hidden again in case Windows has shown it.
const HIDE_AGAIN: Duration = Duration::from_millis(50);

/// Behind a video there is black in both themes.
pub const BLACK: u32 = 0x000000;
const WHITE: u32 = 0xFFFFFF;

/// How to hide the pointer until it moves, which GPUI only does by itself while the user types.
pub struct Pointer {
    hide: Rc<dyn Fn()>,
    is_over: fn(&Window) -> bool,
}

impl Global for Pointer {}

impl Pointer {
    pub fn new(hide: impl Fn() + 'static) -> Self {
        Self {
            hide: Rc::new(hide),
            is_over: Window::is_window_hovered,
        }
    }

    /// Hides it if it is over this window. Over another one, it is not for this one to say.
    fn hide(window: &Window, cx: &App) {
        let Self { hide, is_over } = cx.global();
        if is_over(window) {
            hide();
        }
    }
}

/// The keys of FR-45. Those that also move or press a control are its own while it has the focus.
pub fn keys() -> Vec<KeyBinding> {
    let view = Some(PLAYER);
    let outside = format!("{PLAYER} && !{CONTROL}");
    let outside = Some(outside.as_str());
    let off_texts = format!("{PLAYER} && !{CONTROL} && !{TEXT}");
    let off_texts = Some(off_texts.as_str());
    vec![
        KeyBinding::new("space", PlayOrPause, outside),
        KeyBinding::new("left", Back, outside),
        KeyBinding::new("right", Forward, outside),
        KeyBinding::new("up", VolumeUp, off_texts),
        KeyBinding::new("down", VolumeDown, off_texts),
        KeyBinding::new("m", Mute, view),
        KeyBinding::new("f", FullScreen, view),
        KeyBinding::new("f11", FullScreen, view),
        KeyBinding::new("escape", LeaveFullScreen, view),
    ]
}

/// What the window of a player has to do.
pub enum PlayerEvent {
    /// The file cannot be played, or its worker has ended. The view is of no more use.
    Failed(ErrorKind),
    /// The user wants another file, that many further on.
    Browse(isize),
    /// The file has no picture. It goes on playing, and another view can take it.
    OnlySound,
}

impl EventEmitter<PlayerEvent> for PlayerView {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Message {
    SoundUnsupported,
    /// It cannot go on from this moment.
    DamagedFrom(u64),
    /// The file that the user chose has no subtitles that can be read.
    SubtitlesFailed,
}

/// What there was in the window before a video.
#[derive(Clone, Copy, Debug, Default)]
pub struct Before {
    /// That of the last video.
    pub sound: Option<Sound>,
    /// The user already sees that it is opening.
    pub late: bool,
    /// Where the same video was.
    pub place: Place,
}

pub struct PlayerView {
    focus: FocusHandle,
    more: Entity<MenuButton>,
    speed: Entity<BarMenu>,
    tracks: Entity<BarMenu>,
    _menus: [Subscription; 3],
    info: Option<Entity<InfoPanel>>,
    file_notice: Option<Entity<FileNotice>>,
    name: SharedString,
    playback: Entity<Playback>,
    /// Where the user left this video the last time.
    resume: Resume,
    /// It has taken long enough to say that it is opening.
    late: bool,
    /// Whether there is a previous file and a next one.
    can_go: [bool; 2],
    message: Option<Message>,
    controls_hidden: bool,
    /// An editor is in its place, with the same playback. It neither takes the focus nor hides anything.
    is_aside: bool,
    /// The last time that the user did something, and where the pointer was.
    stirred: Instant,
    pointer: Option<Point<Pixels>>,
    /// Hides the controls. Only while the video plays.
    hiding: Option<Task<()>>,
    /// Keeps the pointer hidden. Only while the controls are.
    keeping_hidden: Option<Task<()>>,
    _events: Subscription,
    _late: Task<()>,
}

impl PlayerView {
    pub fn new(
        path: PathBuf,
        worker: Box<dyn Playing>,
        news: Receiver<News>,
        before: Before,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Before { sound, late, place } = before;
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.on_focus_lost(window, |this, window, cx| {
            if !this.is_aside {
                window.focus(&this.focus, cx);
            }
        })
        .detach();
        let playback = cx.new(|cx| Playback::new(worker, news, sound, cx));
        let more = more_menu(&focus, window, cx);
        let speed = speed_menu(&playback, &focus, window, cx);
        let tracks = tracks_menu(&playback, &focus, window, cx);
        let mut this = Self {
            // The controls stay while one is open, and for a while after it closes.
            _menus: [
                cx.observe_in(&more, window, |this, _, window, cx| this.stir(window, cx)),
                cx.observe_in(&speed, window, |this, _, window, cx| this.stir(window, cx)),
                cx.observe_in(&tracks, window, |this, _, window, cx| this.stir(window, cx)),
            ],
            more,
            speed,
            tracks,
            info: None,
            file_notice: None,
            focus,
            name: file_name(&path),
            _events: cx.subscribe_in(&playback, window, Self::hear),
            playback,
            resume: Resume::new(path.clone(), place == Place::default(), cx),
            late,
            can_go: [false; 2],
            message: None,
            controls_hidden: false,
            is_aside: false,
            stirred: cx.background_executor().now(),
            pointer: None,
            hiding: None,
            keeping_hidden: None,
            _late: cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOADING_DELAY).await;
                let _ = this.update(cx, |this, cx| {
                    this.late = true;
                    cx.notify();
                });
            }),
        };
        cx.on_release(|this, cx| this.remember(cx)).detach();
        match VideoSurface::new(window) {
            Ok(surface) => {
                // Without this, GPUI would paint black where the view paints nothing.
                window.set_background_appearance(WindowBackgroundAppearance::Transparent);
                this.load(&path, surface, place, cx);
            }
            Err(error) => this.fail(&error.into(), cx),
        }
        this
    }

    fn load(
        &self,
        path: &Path,
        surface: Option<VideoSurface>,
        from: Place,
        cx: &mut Context<Self>,
    ) {
        self.playback.update(cx, |playback, _| {
            playback.load_video(path, surface, from);
        });
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn playback(&self) -> &Entity<Playback> {
        &self.playback
    }

    #[cfg(test)]
    pub fn are_controls_hidden(&self) -> bool {
        self.controls_hidden
    }

    /// Whether an editor takes its place.
    pub fn set_aside(&mut self, is_aside: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_aside = is_aside;
        self.withdraw_offer();
        self.stir(window, cx);
        cx.notify();
    }

    /// Whether the video can be edited now.
    fn editable(&self, cx: &App) -> Editable {
        let playback = self.playback.read(cx);
        if !playback.has_picture() {
            Editable::Waiting
        } else if playback.duration_ms().is_none_or(|ms| ms < LEAST_MS) {
            Editable::Never(t(cx, "trim-no-length"))
        } else {
            Editable::Now
        }
    }

    /// How long the video is, if it can be edited now.
    pub fn editable_length(&self, cx: &App) -> Option<u64> {
        let is_now = matches!(self.editable(cx), Editable::Now);
        self.playback.read(cx).duration_ms().filter(|_| is_now)
    }

    /// Whether there is a previous file and a next one.
    pub fn can_go(&self) -> [bool; 2] {
        self.can_go
    }

    /// `can_go` says whether there is a previous file and a next one.
    pub fn set_neighbours(&mut self, can_go: [bool; 2], cx: &mut Context<Self>) {
        if self.can_go != can_go {
            self.can_go = can_go;
            cx.notify();
        }
    }

    /// The panel at the right of the picture. It does not hide with the controls.
    pub fn set_info(&mut self, info: Option<Entity<InfoPanel>>, cx: &mut Context<Self>) {
        self.info = info;
        cx.notify();
    }

    /// What the window says of its file, which is seen here.
    pub fn set_file_notice(&mut self, notice: Entity<FileNotice>, cx: &mut Context<Self>) {
        self.file_notice = Some(notice);
        cx.notify();
    }

    /// The panel, if it is seen now, and the width that it takes from the picture.
    fn side(&self, window: &Window) -> (Option<Entity<InfoPanel>>, f32) {
        let info = self.info.clone().filter(|_| info::is_seen(window));
        let room = info.as_ref().map_or(0.0, |_| info::room(window));
        (info, room)
    }

    fn hear(
        &mut self,
        _: &Entity<Playback>,
        event: &PlaybackEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            PlaybackEvent::Ready => {
                self.stir(window, cx);
                if self.playback.read(cx).info().video.is_none() {
                    cx.emit(PlayerEvent::OnlySound);
                }
                self.offer_to_resume(cx);
            }
            PlaybackEvent::FirstFrame => {
                // The black over it goes away in the next frame of the window, which is on screen when
                // the one after it starts.
                window.on_next_frame(|window, _| {
                    window.on_next_frame(|_, _| trace::event("video_first_frame"));
                });
            }
            PlaybackEvent::Moved { new_second } => {
                // Hidden controls are only drawn for the screen reader, and that is not needed more often.
                if self.controls_hidden && !(*new_second && window.is_a11y_active()) {
                    return;
                }
            }
            PlaybackEvent::Turned => self.stir(window, cx),
            PlaybackEvent::Previewed(ms) => {
                if self.controls_hidden {
                    return;
                }
                if let Some(ms) = *ms {
                    // It is on screen when the frame after the next one starts.
                    window.on_next_frame(move |window, _| {
                        window.on_next_frame(move |_, _| trace::count("preview_visible", ms));
                    });
                }
            }
            PlaybackEvent::Used => {
                let playback = self.playback.read(cx);
                let goes_on = playback.is_playing() || playback.is_jumping();
                if goes_on && matches!(self.message, Some(Message::DamagedFrom(_))) {
                    self.message = None;
                }
                self.stir(window, cx);
            }
            PlaybackEvent::Silent => self.message = Some(Message::SoundUnsupported),
            PlaybackEvent::NotAdded => {
                self.message = Some(Message::SubtitlesFailed);
                self.stir(window, cx);
            }
            PlaybackEvent::Tracks => {
                // Others may be heard or read.
                let is_solved = match self.message {
                    Some(Message::SoundUnsupported) => self.playback.read(cx).has_sound_on(),
                    Some(Message::SubtitlesFailed) => true,
                    _ => false,
                };
                if is_solved {
                    self.message = None;
                }
            }
            PlaybackEvent::Stopped { ms, .. } => {
                self.message = Some(Message::DamagedFrom(*ms));
                self.stir(window, cx);
            }
            PlaybackEvent::Ended => {}
            PlaybackEvent::Refused(error) | PlaybackEvent::Failed(error) => self.fail(error, cx),
        }
        cx.notify();
    }

    fn fail(&mut self, error: &Error, cx: &mut Context<Self>) {
        trace::failure("open_failed", error);
        self.late = false;
        self.hiding = None;
        self.keeping_hidden = None;
        self.controls_hidden = false;
        self.playback.update(cx, |playback, _| playback.end());
        // Later, because it may still be on its way to its window, which does not listen yet.
        let (this, kind) = (cx.entity(), error.kind);
        cx.defer(move |cx| this.update(cx, |_, cx| cx.emit(PlayerEvent::Failed(kind))));
    }

    /// Whether a menu is open.
    fn is_choosing(&self, cx: &App) -> bool {
        self.more.read(cx).is_open()
            || self.speed.read(cx).is_open()
            || self.tracks.read(cx).is_open()
    }

    fn choose_speed(&mut self, _: &ChooseSpeed, window: &mut Window, cx: &mut Context<Self>) {
        let by_keyboard = window.last_input_was_keyboard();
        self.speed
            .update(cx, |menu, cx| menu.open(by_keyboard, window, cx));
    }

    /// The user has done something, or there is something new to see: the controls are shown, and hide
    /// later if the video plays.
    fn stir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stirred = cx.background_executor().now();
        if self.controls_hidden {
            self.controls_hidden = false;
            self.keeping_hidden = None;
            cx.notify();
        }
        if self.is_aside || !self.playback.read(cx).is_playing() {
            self.hiding = None;
        } else if self.hiding.is_none() {
            self.hiding = Some(cx.spawn_in(window, async move |this, cx| {
                let mut left = STILL;
                loop {
                    cx.background_executor().timer(left).await;
                    let now = cx.background_executor().now();
                    let still = this.read_with(cx, |this, cx| {
                        let is_choosing = this.is_choosing(cx);
                        if is_choosing {
                            Duration::ZERO
                        } else {
                            now - this.stirred
                        }
                    });
                    let Ok(still) = still else {
                        return;
                    };
                    left = STILL.saturating_sub(still);
                    if left.is_zero() {
                        break;
                    }
                }
                let _ = this.update_in(cx, |this, window, cx| {
                    this.hiding = None;
                    this.controls_hidden = true;
                    this.playback
                        .update(cx, |playback, cx| playback.look_away(cx));
                    this.keep_pointer_hidden(window, cx);
                    cx.notify();
                });
            }));
        }
    }

    /// Windows repeats the last message of the mouse when something changes below the pointer, such as the
    /// controls that have just gone. GPUI shows the pointer again with it and tells nobody, because it has not moved.
    /// The news of the video are not enough to notice: one of few frames per second has them seldom.
    fn keep_pointer_hidden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Pointer::hide(window, cx);
        // Most of the time this is enough, and nobody sees it for an instant.
        let still = native_handle(window).map(StillPointer::new);
        if let Some(Err(error)) = &still {
            trace::failure("pointer_not_still", error);
        }
        self.keeping_hidden = Some(cx.spawn_in(window, async move |_, cx| {
            let _still = still;
            loop {
                cx.background_executor().timer(HIDE_AGAIN).await;
                if cx.update(|window, cx| Pointer::hide(window, cx)).is_err() {
                    return;
                }
            }
        }));
    }

    fn pointer_moved(&mut self, to: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // Windows repeats the last position when something changes below the pointer.
        if self.pointer.replace(to).is_some_and(|from| from != to) {
            self.stir(window, cx);
        }
    }

    fn full_screen(&mut self, _: &FullScreen, window: &mut Window, cx: &mut Context<Self>) {
        window.toggle_fullscreen();
        self.stir(window, cx);
    }

    fn leave_full_screen(
        &mut self,
        _: &LeaveFullScreen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.is_fullscreen() {
            window.toggle_fullscreen();
            self.stir(window, cx);
        }
    }

    /// Everything over the picture.
    fn chrome(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx);
        let title = (!window.is_fullscreen()).then(|| {
            let info = info::button(&self.focus, self.info.is_some(), cx);
            let acts = Acts {
                view: &self.focus,
                edit: Some(edit_button(
                    &self.focus,
                    self.editable(cx),
                    self.controls_hidden,
                    cx,
                )),
                info: info.unseen(self.controls_hidden),
                more: &self.more,
                edits: Edits::Allowed,
                can_show: true,
                can_save: false,
                can_print: false,
                can_frame: self.playback.read(cx).has_picture(),
                speed: Some(tracks::speed_text(self.playback.read(cx).speed(), cx)),
                unseen: self.controls_hidden,
            };
            TitleBar::new(self.name.clone())
                .notice(notice::of(self.controls_hidden, window, cx))
                .actions(acts.bar(window, cx))
        });
        // They stay where they are for the keyboard and for screen readers.
        let hides = |part: Div| {
            part.flex_none()
                .when(self.controls_hidden, |part| part.opacity(0.0))
        };
        div()
            .debug_selector(|| "player-controls".to_owned())
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .children(title.map(|title| hides(div()).bg(theme.colours.surface).child(title)))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .justify_center()
                            .children(self.middle(cx)),
                    )
                    .children(self.side(window).0),
            )
            .child(hides(div()).child(self.bar(window, cx)))
    }

    /// What is said over the picture, away from the bars.
    fn middle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let playback = self.playback.read(cx);
        match playback.is_ready() {
            false if self.late => {
                let label = t(cx, "file-loading");
                let status = div()
                    .id("loading")
                    .debug_selector(|| "loading".to_owned())
                    .role(Role::Status)
                    .aria_label(label.clone())
                    .text_color(rgb(WHITE))
                    .child(text!(label));
                Some(status.into_any_element())
            }
            true if playback.state().ended => {
                let button = Button::new("play-again", t(cx, "player-play-again"))
                    .icon(Icon::Again)
                    .kind(ButtonKind::Primary)
                    .large()
                    .shortcut(t(cx, "shortcut-play"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        // The button goes away.
                        window.focus(&this.focus, cx);
                        this.playback.update(cx, Playback::play_or_pause);
                    }));
                Some(button.into_any_element())
            }
            _ => None,
        }
    }

    fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = Bar {
            playback: self.playback.clone(),
            focus: self.focus.clone(),
            hidden: self.controls_hidden,
        };
        let browse = |steps: isize, can_go: bool, cx: &mut Context<Self>| {
            let this = cx.weak_entity();
            let act = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |_, cx| cx.emit(PlayerEvent::Browse(steps)));
            };
            bar.browse(steps, can_go, act, cx)
        };
        let [has_previous, has_next] = self.can_go;
        bar.empty(cx)
            .child(browse(-1, has_previous, cx))
            .child(bar.play(cx))
            .child(browse(1, has_next, cx))
            .children(bar.times(window, cx))
            .child(div().flex_1())
            .child(bar.speed(&self.speed, window, cx))
            .child(bar.volume(window, cx))
            .child(self.tracks_button(cx))
            .child(self.full_screen_button(&bar, window, cx))
    }

    fn tracks_button(&self, cx: &mut Context<Self>) -> Entity<BarMenu> {
        let face = Face {
            disabled: !self.playback.read(cx).is_ready(),
            unseen: self.controls_hidden,
            ..Face::default()
        };
        self.tracks.update(cx, |menu, _| menu.set_face(face));
        self.tracks.clone()
    }

    fn full_screen_button(
        &self,
        bar: &Bar,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (icon, label, keys) = if window.is_fullscreen() {
            (
                Icon::ExitFullScreen,
                "player-exit-full-screen",
                "shortcut-exit-full-screen",
            )
        } else {
            (
                Icon::FullScreen,
                "player-full-screen",
                "shortcut-full-screen-video",
            )
        };
        IconButton::new("full-screen", icon, t(cx, label))
            .unseen(self.controls_hidden)
            .shortcut(t(cx, keys))
            .on_click(bar.press({
                let this = cx.weak_entity();
                move |window, cx| {
                    let _ = this.update(cx, |this, cx| this.full_screen(&FullScreen, window, cx));
                }
            }))
    }

    /// Messages stay when the controls hide, because nobody may have seen them yet.
    fn notice(&self, cx: &mut Context<Self>) -> Option<Notice> {
        let text = match self.message? {
            Message::SoundUnsupported => t(cx, "player-sound-unsupported"),
            Message::SubtitlesFailed => {
                let formats = subtitle_formats();
                t_with(cx, "player-subtitles-failed", "formats", formats)
            }
            Message::DamagedFrom(ms) => {
                let total = time::total(self.playback.read(cx).duration_ms().unwrap_or(ms));
                let from = time::clock(time::elapsed(ms, total), total);
                t_with(cx, "player-damaged", "time", from)
            }
        };
        let dismiss = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.message = None;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        Some(Notice::warning(text, dismiss, cx))
    }

    /// The part of the picture that the user can press, behind everything else.
    fn picture(&self, beside: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let shows_picture = self.playback.read(cx).has_picture();
        div()
            .id("video")
            .debug_selector(|| "video".to_owned())
            .role(Role::Video)
            .accessibility_id("video")
            .aria_label(self.name.clone())
            .absolute()
            .inset_0()
            .right(px(beside))
            // Over the video there is nothing, so that it is seen.
            .when(!shows_picture, |picture| picture.bg(rgb(BLACK)))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if event.standard_click() && event.click_count() == 2 {
                    this.full_screen(&FullScreen, window, cx);
                }
            }))
    }
}

/// Makes a view answer to the keys that every player has.
pub fn with_keys<V: InteractiveElement>(view: V, playback: &Entity<Playback>) -> V {
    fn on<A: Action, V: InteractiveElement>(
        view: V,
        playback: &Entity<Playback>,
        act: fn(&mut Playback, &mut Context<Playback>),
    ) -> V {
        let playback = playback.clone();
        view.on_action(move |_: &A, _, cx| playback.update(cx, act))
    }
    let view = view.key_context(PLAYER);
    let view = on::<PlayOrPause, _>(view, playback, Playback::play_or_pause);
    let view = on::<Back, _>(view, playback, Playback::back);
    let view = on::<Forward, _>(view, playback, Playback::forward);
    let view = on::<VolumeUp, _>(view, playback, Playback::volume_up);
    let view = on::<VolumeDown, _>(view, playback, Playback::volume_down);
    on::<Mute, _>(view, playback, Playback::mute)
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (_, beside) = self.side(window);
        let followed = self.playback.update(cx, |playback, _| {
            playback
                .surface()
                .map_or(Ok(()), |surface| surface.follow(beside, window))
        });
        if let Err(error) = followed {
            trace::failure("surface_failed", &error);
        }
        // The subtitles are read above the bar, as long as it is there.
        let covered = if self.controls_hidden {
            0.0
        } else {
            px(sizes::BAR_PLAYER) / window.viewport_size().height.max(px(1.0))
        };
        let percent = (covered * 100.0).ceil().min(100.0) as u8;
        self.playback
            .update(cx, |playback, _| playback.leave_room(percent));
        let this = cx.weak_entity();
        div()
            .id("player")
            .track_focus(&self.focus)
            .map(|view| with_keys(view, &self.playback))
            .on_action(cx.listener(Self::full_screen))
            .on_action(cx.listener(Self::leave_full_screen))
            .on_action(cx.listener(Self::choose_speed))
            .capture_key_down(cx.listener(|this, _: &KeyDownEvent, window, cx| {
                this.stir(window, cx);
            }))
            // A key that has an action does not arrive as a key, and the focus has to be seen where it goes.
            .capture_action(cx.listener(|this, _: &FocusNext, window, cx| {
                this.stir(window, cx);
            }))
            .capture_action(cx.listener(|this, _: &FocusPrevious, window, cx| {
                this.stir(window, cx);
            }))
            .relative()
            .size_full()
            .text(BODY)
            .text_color(Theme::of(cx).colours.text)
            // The picture does not reach what is under the panel, and the window is transparent.
            .children((beside > 0.0).then(|| {
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom_0()
                    .w(px(beside))
                    .bg(rgb(BLACK))
            }))
            .child(self.picture(beside, cx))
            .child(self.chrome(window, cx))
            .child(
                notices()
                    .right(px(beside + space::S16))
                    .bottom(px(sizes::BAR_PLAYER + space::S16))
                    .children(self.notice(cx))
                    .children(self.offer(cx))
                    .children(self.file_notice.clone()),
            )
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, (), window, _| {
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                let _ = this.update(cx, |this, cx| {
                                    this.pointer_moved(event.position, window, cx);
                                });
                            }
                        });
                    },
                )
                .absolute(),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex};

    use futures_channel::mpsc::Sender;
    use gpui::{
        Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualContext,
        VisualTestContext, point, size,
    };
    use leview_core::ipc::{MediaCommand, MediaEvent, MediaInfo, PlayState, Track, VideoInfo};
    use leview_core::settings::{Settings, TimeDisplay};

    use super::*;
    use crate::app;
    use crate::i18n::Language;
    use crate::opening::testing::{FakeWorker, Fakes, use_fake_files};
    use crate::preferences::Preferences;
    use crate::preferences::testing::late;
    use crate::ui::testing::{
        accessibility_tree, announced, assert_announced, assert_tooltip, focused, press,
    };
    use crate::windows::media::MediaWindow;

    mod pictures;
    mod resume;
    mod tracks;

    const MINUTE: u64 = 60_000;

    /// A window with a video, as its worker sees it.
    struct Video {
        told: Arc<Mutex<Vec<MediaCommand>>>,
        news: Option<Sender<News>>,
        cx: VisualTestContext,
    }

    fn start(cx: &mut TestAppContext) -> Rc<RefCell<Vec<FakeWorker>>> {
        start_in(Language::English, cx)
    }

    fn start_in(language: Language, cx: &mut TestAppContext) -> Rc<RefCell<Vec<FakeWorker>>> {
        let Fakes { players, .. } = cx.update(|cx| {
            app::init(language, cx);
            use_fake_files(cx)
        });
        players
    }

    fn open(players: &RefCell<Vec<FakeWorker>>, cx: &mut TestAppContext) -> Video {
        let before = cx.windows();
        cx.update(|cx| MediaWindow::open(Some(PathBuf::from(r"C:\trip.mp4").into()), false, cx));
        cx.run_until_parked();
        let window = cx
            .windows()
            .into_iter()
            .find(|window| !before.contains(window))
            .unwrap();
        let mut cx = VisualTestContext::from_window(window, cx);
        cx.simulate_accessibility_activation();
        cx.simulate_resize(size(px(1000.0), px(700.0)));
        let FakeWorker { told, news } = players.borrow_mut().pop().unwrap();
        Video {
            told,
            news: Some(news),
            cx,
        }
    }

    /// One of ten minutes that is already playing.
    fn playing(cx: &mut TestAppContext) -> Video {
        let players = start(cx);
        let mut video = open(&players, cx);
        video.load(Some(10 * MINUTE));
        video.told();
        video
    }

    impl Video {
        fn say(&mut self, news: News) {
            self.news.as_mut().unwrap().try_send(news).unwrap();
            self.cx.run_until_parked();
        }

        fn event(&mut self, event: MediaEvent) {
            self.say(News::Event(event));
        }

        fn state(&mut self, paused: bool, ended: bool) {
            self.event(MediaEvent::State(PlayState {
                paused,
                ended,
                buffering: false,
            }));
        }

        fn load(&mut self, duration_ms: Option<u64>) {
            self.load_with(duration_ms, Vec::new());
        }

        fn load_with(&mut self, duration_ms: Option<u64>, tracks: Vec<Track>) {
            self.event(MediaEvent::Loaded(MediaInfo {
                duration_ms,
                video: Some(VideoInfo {
                    width: 1920,
                    height: 1080,
                    rotation: 0,
                    fps: Some(60.0),
                }),
                tracks,
            }));
            self.event(MediaEvent::FirstFrame);
        }

        /// What it was told since the last time.
        fn told(&mut self) -> Vec<MediaCommand> {
            self.cx.run_until_parked();
            std::mem::take(&mut self.told.lock().unwrap())
        }

        fn wait(&mut self, milliseconds: u64) {
            self.cx
                .executor()
                .advance_clock(Duration::from_millis(milliseconds));
            self.cx.run_until_parked();
        }

        fn is_hidden(&mut self) -> bool {
            self.cx.run_until_parked();
            let root = self.cx.window_handle().downcast::<MediaWindow>().unwrap();
            root.read_with(&self.cx, |media, cx| {
                media.player().unwrap().read(cx).controls_hidden
            })
            .unwrap()
        }

        fn click(&mut self, id: &'static str) {
            self.cx.run_until_parked();
            let centre = self.cx.debug_bounds(id).unwrap().center();
            self.cx.simulate_click(centre, Modifiers::default());
        }

        fn double_click(&mut self, position: Point<Pixels>) {
            for click_count in [1, 2] {
                self.cx.simulate_event(MouseDownEvent {
                    position,
                    button: MouseButton::Left,
                    click_count,
                    ..Default::default()
                });
                self.cx.simulate_event(MouseUpEvent {
                    position,
                    button: MouseButton::Left,
                    click_count,
                    ..Default::default()
                });
            }
            self.cx.run_until_parked();
        }

        fn is_full(&mut self) -> bool {
            self.cx.update(|window, _| window.is_fullscreen())
        }

        fn sees(&mut self, id: &'static str) -> bool {
            self.cx.run_until_parked();
            self.cx.debug_bounds(id).is_some()
        }
    }

    #[gpui::test]
    fn it_opens_and_plays_without_being_asked(cx: &mut TestAppContext) {
        let players = start(cx);
        let mut video = open(&players, cx);
        let told = video.told();
        assert_eq!(told[0], MediaCommand::Volume { value: 100 });
        assert!(
            matches!(
                &told[1],
                MediaCommand::Load {
                    paused: false,
                    start_ms: 0,
                    video: true,
                    ..
                }
            ),
            "{told:?}"
        );
        assert_eq!(told.len(), 2);

        // While it loads, only what already works can be used.
        assert!(!video.sees("loading"));
        video.wait(250);
        assert_announced(&mut video.cx, "Status", "Opening…");
        assert!(!video.sees("elapsed") && !video.sees("timeline"));
        press(&mut video.cx, "space right");
        assert_eq!(video.told(), []);
        press(&mut video.cx, "m");
        assert_eq!(video.told(), [MediaCommand::Mute { value: true }]);

        video.load(Some(10 * MINUTE));
        assert!(!video.sees("loading"));
        for (role, name) in [
            ("Video", "trip.mp4"),
            ("Slider", "Position"),
            ("Button", "Pause"),
            ("Button", "Unmute"),
            ("Slider", "Volume"),
            ("Button", "Full screen"),
            ("Label", "Elapsed time: 0:00"),
            ("Button", "Remaining time. Click to show the total"),
        ] {
            assert_announced(&mut video.cx, role, name);
        }
    }

    #[gpui::test]
    fn the_keys_of_the_view_work_without_touching_anything(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        video.event(MediaEvent::Time { ms: 4 * MINUTE });
        for (keys, command) in [
            ("space", MediaCommand::Pause),
            ("space", MediaCommand::Play),
            (
                "right",
                MediaCommand::Seek {
                    ms: 4 * MINUTE + 5_000,
                    exact: true,
                },
            ),
            (
                "left",
                MediaCommand::Seek {
                    ms: 4 * MINUTE,
                    exact: true,
                },
            ),
            ("down", MediaCommand::Volume { value: 95 }),
            ("up", MediaCommand::Volume { value: 100 }),
            ("up", MediaCommand::Volume { value: 100 }),
            ("m", MediaCommand::Mute { value: true }),
            ("m", MediaCommand::Mute { value: false }),
        ] {
            press(&mut video.cx, keys);
            assert_eq!(video.told(), [command], "{keys}");
        }
    }

    #[gpui::test]
    fn a_control_with_the_focus_has_the_keys_that_move_it(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        let mut reach = |name: &str| {
            for _ in 0..12 {
                press(&mut video.cx, "tab");
                if focused(&mut video.cx) == name {
                    return;
                }
            }
            panic!("Tab does not reach {name}");
        };
        reach("Volume");
        press(&mut video.cx, "left");
        assert_eq!(video.told(), [MediaCommand::Volume { value: 95 }]);
        // The rest go on being shortcuts.
        press(&mut video.cx, "m");
        assert_eq!(video.told(), [MediaCommand::Mute { value: true }]);
        press(&mut video.cx, "tab");
        assert_eq!(focused(&mut video.cx), "Audio and subtitles");
        press(&mut video.cx, "tab");
        assert_eq!(focused(&mut video.cx), "Full screen");
        press(&mut video.cx, "space");
        assert!(video.is_full());
        assert_eq!(video.told(), []);

        // With the pointer, the focus stays where the keys are those of the view.
        video.click("mute");
        video.told();
        press(&mut video.cx, "space");
        assert_eq!(video.told(), [MediaCommand::Pause]);
    }

    #[gpui::test]
    fn dragging_the_timeline_goes_near_and_letting_go_goes_exactly_there(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        let rail = video.cx.debug_bounds("timeline").unwrap();
        let at = |part: f32| point(rail.left() + rail.size.width * part, rail.center().y);
        let none = Modifiers::default();
        video
            .cx
            .simulate_mouse_down(at(0.25), MouseButton::Left, none);
        video
            .cx
            .simulate_mouse_move(at(0.5), MouseButton::Left, none);
        video.cx.simulate_mouse_up(at(0.5), MouseButton::Left, none);
        let seek = |ms, exact| MediaCommand::Seek { ms, exact };
        assert_eq!(
            video.told(),
            [
                seek(150_000, false),
                seek(5 * MINUTE, false),
                seek(5 * MINUTE, true)
            ]
        );

        // The worker still says where it was: the knob does not go back.
        video.event(MediaEvent::Time { ms: 1_000 });
        assert_announced(&mut video.cx, "Label", "Elapsed time: 5:00");
        video.say(News::Arrived);
        video.event(MediaEvent::Time {
            ms: 5 * MINUTE + 1_000,
        });
        assert_announced(&mut video.cx, "Label", "Elapsed time: 5:01");
    }

    #[gpui::test]
    fn the_second_time_is_what_is_left_or_the_total_in_every_window(cx: &mut TestAppContext) {
        let players = start(cx);
        let mut video = open(&players, cx);
        video.load(Some(10 * MINUTE));
        video.event(MediaEvent::Time { ms: 4 * MINUTE });
        assert_announced(&mut video.cx, "Label", "Elapsed time: 4:00");
        assert_announced(
            &mut video.cx,
            "Button",
            "Remaining time. Click to show the total",
        );
        video.click("second-time");
        let total = "Total time. Click to show the remaining";
        assert_announced(&mut video.cx, "Button", total);

        let mut other = open(&players, cx);
        other.load(Some(2 * 60 * MINUTE));
        assert_announced(&mut other.cx, "Button", total);
        assert_announced(&mut other.cx, "Label", "Elapsed time: 0:00:00");
        assert_eq!(
            cx.update(|cx| Preferences::of(cx).time_display),
            TimeDisplay::Total
        );
    }

    #[gpui::test]
    fn without_a_duration_there_is_nothing_to_choose(cx: &mut TestAppContext) {
        let players = start(cx);
        let mut video = open(&players, cx);
        video.load(None);
        video.event(MediaEvent::Time { ms: 61_000 });
        assert_announced(&mut video.cx, "Label", "Elapsed time: 1:01");
        assert!(!video.sees("timeline") && !video.sees("second-time"));
    }

    #[gpui::test]
    fn volume_and_mute_belong_to_the_window_and_the_next_one_starts_with_the_last(
        cx: &mut TestAppContext,
    ) {
        let players = start(cx);
        let mut first = open(&players, cx);
        first.load(Some(MINUTE));
        first.told();
        press(&mut first.cx, "down down m");
        first.told();

        let mut second = open(&players, cx);
        assert_eq!(second.told()[0], MediaCommand::Volume { value: 90 });
        second.load(Some(MINUTE));
        assert_announced(&mut second.cx, "Button", "Mute");
        press(&mut second.cx, "down");
        assert_eq!(first.told(), []);
        assert_announced(&mut first.cx, "Button", "Unmute");
        // Turning the volume up is asking for sound.
        press(&mut first.cx, "up");
        assert_eq!(
            first.told(),
            [
                MediaCommand::Volume { value: 5 },
                MediaCommand::Mute { value: false }
            ]
        );
    }

    #[gpui::test]
    fn the_controls_hide_only_while_it_plays_and_nobody_moves(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        let hidden = Rc::new(RefCell::new(0));
        let count = hidden.clone();
        cx.update(|cx| {
            cx.set_global(Pointer {
                is_over: |_| true,
                ..Pointer::new(move || *count.borrow_mut() += 1)
            });
        });
        let moved = |video: &mut Video, x: f32| {
            let to = point(px(x), px(300.0));
            video.cx.simulate_mouse_move(to, None, Modifiers::default());
        };

        moved(&mut video, 300.0);
        video.wait(2_000);
        moved(&mut video, 310.0);
        video.wait(2_000);
        assert!(!video.is_hidden());
        video.wait(1_100);
        assert!(video.is_hidden());
        assert!(*hidden.borrow() > 0);
        // They still say where it is, but are not drawn again for each position.
        let mut said = |ms| {
            video.event(MediaEvent::Time { ms });
            let tree = accessibility_tree(&mut video.cx);
            let nodes = tree["nodes"].as_object().unwrap();
            let slider = nodes.values().find(|node| node["aria"]["role"] == "Slider");
            slider.unwrap()["aria"]["numeric_value"].as_f64()
        };
        assert_eq!(said(7_000), Some(7.0));
        assert_eq!(said(7_900), Some(7.0));
        assert_eq!(said(8_000), Some(8.0));
        // The same position again is not a movement.
        moved(&mut video, 310.0);
        assert!(video.is_hidden());
        // They are still there for a screen reader and for the keyboard.
        assert_announced(&mut video.cx, "Button", "Pause");
        moved(&mut video, 320.0);
        assert!(!video.is_hidden());

        video.wait(3_100);
        press(&mut video.cx, "right");
        assert!(!video.is_hidden());

        press(&mut video.cx, "space");
        video.state(true, false);
        video.wait(10_000);
        assert!(!video.is_hidden(), "it is paused");
        press(&mut video.cx, "space");
        video.state(false, false);
        video.wait(3_100);
        assert!(video.is_hidden());
        video.state(false, true);
        assert!(!video.is_hidden(), "it has ended");
        video.wait(10_000);
        assert!(!video.is_hidden());
    }

    #[gpui::test]
    fn the_focus_is_seen_where_it_goes(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        for keys in ["tab", "tab", "shift-tab"] {
            video.wait(3_100);
            assert!(video.is_hidden());
            let before = focused(&mut video.cx);
            press(&mut video.cx, keys);
            assert_ne!(focused(&mut video.cx), before);
            assert!(!video.is_hidden(), "after {keys}");
            assert!(video.sees("focus-ring"));
            // Each key gives the same time to use what has the focus.
            video.wait(2_900);
            press(&mut video.cx, keys);
            video.wait(2_900);
            assert!(!video.is_hidden(), "after {keys}");
        }
        // The key that presses a control shows it first.
        while focused(&mut video.cx) != "Mute" {
            press(&mut video.cx, "tab");
        }
        video.wait(3_100);
        assert!(video.is_hidden());
        video.cx.simulate_keystrokes("space");
        assert!(!video.is_hidden());
    }

    #[gpui::test]
    fn the_pointer_is_hidden_again_but_not_over_another_window(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        let hidden = Rc::new(RefCell::new(0));
        let mut wait_over = |is_over: fn(&Window) -> bool| {
            *hidden.borrow_mut() = 0;
            let count = hidden.clone();
            cx.update(|cx| {
                cx.set_global(Pointer {
                    is_over,
                    ..Pointer::new(move || *count.borrow_mut() += 1)
                });
            });
            press(&mut video.cx, "right");
            video.event(MediaEvent::Time { ms: 20_000 });
            assert_eq!(*hidden.borrow(), 0, "the controls are on screen");
            video.wait(3_100);
            assert!(video.is_hidden());
            let first = *hidden.borrow();
            // Windows may have shown it since then, and says nothing. Neither does the video.
            video.wait(100);
            let again = *hidden.borrow();
            press(&mut video.cx, "right");
            video.wait(1_000);
            assert_eq!(*hidden.borrow(), again, "the controls are back");
            [first > 0, again > first]
        };
        assert_eq!(wait_over(|_| true), [true, true]);
        assert_eq!(wait_over(|_| false), [false, false]);
    }

    #[gpui::test]
    fn settings_that_arrive_late_do_not_undo_what_the_user_did(cx: &mut TestAppContext) {
        let players = start(cx);
        let settings = cx.update(late);
        let mut untouched = open(&players, cx);
        let mut touched = open(&players, cx);
        for video in [&mut untouched, &mut touched] {
            video.load(Some(10 * MINUTE));
        }
        press(&mut touched.cx, "m");
        press(&mut touched.cx, "m");
        touched.click("second-time");
        untouched.told();
        touched.told();

        let mut file = Settings::default();
        file.volume = 30;
        settings.send(file).unwrap();
        for video in [&mut untouched, &mut touched] {
            assert_eq!(video.told(), [MediaCommand::Volume { value: 30 }]);
            assert_announced(
                &mut video.cx,
                "Button",
                "Total time. Click to show the remaining",
            );
        }
        // From here on, the volume is of each window.
        press(&mut touched.cx, "down");
        assert_eq!(touched.told(), [MediaCommand::Volume { value: 25 }]);
        assert_eq!(untouched.told(), []);
    }

    #[gpui::test]
    fn a_volume_given_before_the_settings_arrive_stays(cx: &mut TestAppContext) {
        let players = start(cx);
        let settings = cx.update(late);
        let mut video = open(&players, cx);
        video.load(Some(10 * MINUTE));
        press(&mut video.cx, "down");
        video.told();
        let mut file = Settings::default();
        file.volume = 30;
        settings.send(file).unwrap();
        assert_eq!(video.told(), []);
        assert_eq!(cx.update(|cx| Preferences::of(cx).volume), 95);
    }

    #[gpui::test]
    fn nothing_of_a_control_under_the_pointer_stays_over_the_picture(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        for (control, over) in [
            ("timeline", "slider-label"),
            ("play", "tooltip"),
            ("mute", "tooltip"),
            ("volume", "tooltip"),
            ("second-time", "tooltip"),
            ("full-screen", "tooltip"),
        ] {
            let at = video.cx.debug_bounds(control).unwrap().center();
            video.cx.simulate_mouse_move(at, None, Modifiers::default());
            video.wait(1_000);
            assert!(video.sees(over), "{control}");
            video.wait(2_100);
            assert!(video.is_hidden());
            assert!(!video.sees(over), "the {over} of {control} stays");
            // It comes back with the rest. The first movement only shows the controls.
            for x in [1.0, 2.0] {
                let to = at + point(px(x), px(0.0));
                video.cx.simulate_mouse_move(to, None, Modifiers::default());
                video.cx.run_until_parked();
            }
            video.wait(1_000);
            assert!(!video.is_hidden());
            assert!(video.sees(over), "{control}");
        }
    }

    #[gpui::test]
    fn a_paused_video_that_goes_to_its_end_and_back_stays_paused(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        while focused(&mut video.cx) != "Position" {
            press(&mut video.cx, "tab");
        }
        for (is_paused, name) in [(false, "Pause"), (true, "Play")] {
            if is_paused {
                video.click("play");
                video.state(true, false);
                while focused(&mut video.cx) != "Position" {
                    press(&mut video.cx, "tab");
                }
            }
            press(&mut video.cx, "end");
            video.state(true, true);
            press(&mut video.cx, "left");
            assert_announced(&mut video.cx, "Button", name);
            video.state(is_paused, false);
            assert_announced(&mut video.cx, "Button", name);
        }
    }

    /// FR-45/AC-3.
    #[gpui::test]
    fn the_sliders_and_the_full_screen_say_their_keys(cx: &mut TestAppContext) {
        for (language, volume, volume_keys, full_screen, position_keys) in [
            (
                Language::English,
                "Volume",
                "Up / Down",
                "Full screen",
                "slider keys: Left / Right",
            ),
            (
                Language::Spanish,
                "Volumen",
                "Arriba / Abajo",
                "Pantalla completa",
                "slider keys: Izquierda / Derecha",
            ),
        ] {
            let players = start_in(language, cx);
            let mut video = open(&players, cx);
            video.load(Some(10 * MINUTE));
            assert_tooltip(&mut video.cx, "volume", volume, volume_keys);
            assert_tooltip(&mut video.cx, "full-screen", full_screen, "F11 / F");
            let rail = video.cx.debug_bounds("timeline").unwrap().center();
            video
                .cx
                .simulate_mouse_move(rail, None, Modifiers::default());
            video.wait(1_000);
            // Beside the time, so that nothing covers it or the picture.
            let [keys, label, bar] = [position_keys, "slider-label", "player-bar"]
                .map(|id| video.cx.debug_bounds(id).unwrap());
            assert!(keys.left() > label.left() && keys.right() < label.right());
            assert!(label.bottom() < bar.top());
            assert!(!video.sees("tooltip"));
        }
    }

    #[gpui::test]
    fn at_the_end_it_stays_and_offers_to_play_again(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        video.event(MediaEvent::Time { ms: 10 * MINUTE });
        video.state(false, true);
        assert_announced(&mut video.cx, "Label", "Elapsed time: 10:00");
        let again = announced(&mut video.cx)
            .into_iter()
            .filter(|(_, name)| name == "Play again");
        assert_eq!(again.count(), 2, "over the picture and in the bar");
        assert_eq!(video.told(), []);

        video.click("play-again");
        assert_eq!(video.told(), [MediaCommand::Play]);
        assert_announced(&mut video.cx, "Label", "Elapsed time: 0:00");
        assert!(!video.sees("play-again"));
        video.state(false, true);
        press(&mut video.cx, "space");
        assert_eq!(video.told(), [MediaCommand::Play]);
    }

    #[gpui::test]
    fn full_screen_comes_and_goes_without_a_title_bar(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        let picture = point(px(500.0), px(300.0));
        video.double_click(picture);
        assert!(video.is_full());
        assert!(!video.sees("window-close"));
        assert_announced(&mut video.cx, "Button", "Exit full screen");
        press(&mut video.cx, "escape");
        assert!(!video.is_full());
        assert!(video.sees("window-close"));
        press(&mut video.cx, "escape");
        assert!(!video.is_full(), "Escape only leaves it");

        for keys in ["f", "f11"] {
            press(&mut video.cx, keys);
            assert!(video.is_full(), "{keys}");
            press(&mut video.cx, keys);
            assert!(!video.is_full(), "{keys}");
        }
        video.click("full-screen");
        assert!(video.is_full());
        // A double click on the bar is for its controls.
        let bar = video.cx.debug_bounds("player-bar").unwrap();
        video.double_click(point(bar.center().x, bar.bottom() - px(20.0)));
        assert!(video.is_full());
        assert_eq!(video.told(), []);
    }

    #[gpui::test]
    fn sound_that_cannot_be_decoded_is_a_notice(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        video.event(MediaEvent::Warning {
            sound_unsupported: true,
        });
        let text = "The sound of this video isn’t supported. Only the picture will play.";
        assert_announced(&mut video.cx, "Status", text);
        let [notice, bar] = ["notice", "player-bar"].map(|id| video.cx.debug_bounds(id).unwrap());
        assert!(notice.bottom() <= bar.top());
        video.click("notice-dismiss");
        assert!(!video.sees("notice"));
        press(&mut video.cx, "space");
        assert_eq!(video.told(), [MediaCommand::Pause]);
    }

    #[gpui::test]
    fn a_video_that_cannot_go_on_says_from_where(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        video.event(MediaEvent::Stopped {
            ms: 4 * MINUTE,
            kind: ErrorKind::Damaged,
        });
        video.state(true, false);
        assert_announced(
            &mut video.cx,
            "Status",
            "The video is damaged from 4:00 and can’t continue.",
        );
        assert_announced(&mut video.cx, "Button", "Play");
        // Another point may be fine.
        press(&mut video.cx, "left");
        assert!(!video.sees("notice"));
    }

    #[gpui::test]
    fn a_failure_is_an_error_of_the_file_in_a_normal_window(cx: &mut TestAppContext) {
        for during_playback in [false, true] {
            let players = start(cx);
            let mut video = open(&players, cx);
            if during_playback {
                video.load(Some(MINUTE));
                press(&mut video.cx, "f11");
            }
            video.say(News::Failed(Error::new(ErrorKind::Damaged, "a test")));
            assert_announced(&mut video.cx, "Alert", "This file is damaged");
            assert!(!video.is_full());
            assert!(!video.sees("player-bar") && video.sees("window-close"));
            // The worker is gone: only the test still knows what it was told.
            assert_eq!(Arc::strong_count(&video.told), 1);
            press(&mut video.cx, "ctrl-o");
            assert!(video.cx.did_prompt_for_paths());
            video.cx.simulate_path_prompt_response(|_| None);
        }
    }

    #[gpui::test]
    fn a_worker_that_says_nothing_more_is_a_failure(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        video.news = None;
        assert_announced(&mut video.cx, "Alert", "Leview couldn’t open this file");
    }

    #[gpui::test]
    fn everything_fits_in_the_smallest_window(cx: &mut TestAppContext) {
        let mut video = playing(cx);
        assert!(video.sees("volume"));
        video.cx.simulate_resize(size(px(420.0), px(480.0)));
        assert!(!video.sees("volume") && video.sees("mute"));
        for id in ["play", "second-time", "mute", "full-screen", "timeline"] {
            let bounds = video.cx.debug_bounds(id).unwrap();
            assert!(
                bounds.left() >= px(0.0)
                    && bounds.right() <= px(420.0)
                    && bounds.bottom() <= px(480.0),
                "{id} is at {bounds:?}"
            );
        }
        let [times, mute] = ["second-time", "mute"].map(|id| video.cx.debug_bounds(id).unwrap());
        assert!(times.right() <= mute.left());
    }
}
