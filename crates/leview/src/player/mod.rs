//! The view of a video: its picture with the controls over it. Design: `video-player-*`.

mod surface;
mod time;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use futures_channel::mpsc::Receiver;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, ClickEvent, Context, DispatchPhase, EventEmitter, FocusHandle, Global,
    InteractiveElement, IntoElement, KeyBinding, KeyDownEvent, MouseMoveEvent, ParentElement,
    Pixels, Point, Render, Role, SharedString, StatefulInteractiveElement, Styled, Subscription,
    Task, Window, WindowBackgroundAppearance, actions, canvas, div, px, rgb, text,
};
use leview_core::ipc::{MediaCommand, MediaEvent, MediaInfo, PlayState, WidePath};
use leview_core::settings::TimeDisplay;
use leview_core::{Error, ErrorKind, trace};

use self::surface::VideoSurface;
use crate::i18n::{t, t_with};
use crate::media_worker::News;
use crate::opening::Playing;
use crate::preferences::Preferences;
use crate::ui::button::{Button, ButtonKind, IconButton};
use crate::ui::focus::{CONTROL, TabOrder, focus_handle, focus_ring};
use crate::ui::frame::TitleBar;
use crate::ui::icon::Icon;
use crate::ui::notice::Notice;
use crate::ui::slider::{self, Move, Slider, pending_rail};
use crate::ui::tokens::{BODY, StyledText, Theme, radius, size as sizes, space};
use crate::ui::tooltip::Tooltip;
use crate::viewer::file_error::file_name;
use crate::viewer::image::LOADING_DELAY;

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

/// The key context of the view.
const PLAYER: &str = "Player";
/// How far the arrow keys move.
const JUMP_MS: u64 = 5_000;
const VOLUME_STEP: u8 = 5;
/// The controls hide after the pointer has been still for this long.
const STILL: Duration = Duration::from_secs(3);

/// Behind a video there is black in both themes.
const BLACK: u32 = 0x000000;
const WHITE: u32 = 0xFFFFFF;
/// Where the timeline is in the bar, and how far above the bar its label ends.
const TIMELINE_TOP: f32 = 2.0;
const LABEL_GAP: f32 = space::S8;
const VOLUME_WIDTH: f32 = 80.0;
/// In a narrower window, the volume has only its button.
const NARROW: f32 = 640.0;
const TIME_HEIGHT: f32 = 28.0;

/// How to hide the pointer until it moves, which GPUI only does by itself while the user types.
pub struct Pointer(pub Rc<dyn Fn()>);

impl Global for Pointer {}

/// The keys of FR-45. Those that also move or press a control are its own while it has the focus.
pub fn keys() -> Vec<KeyBinding> {
    let view = Some(PLAYER);
    let outside = format!("{PLAYER} && !{CONTROL}");
    let outside = Some(outside.as_str());
    vec![
        KeyBinding::new("space", PlayOrPause, outside),
        KeyBinding::new("left", Back, outside),
        KeyBinding::new("right", Forward, outside),
        KeyBinding::new("up", VolumeUp, outside),
        KeyBinding::new("down", VolumeDown, outside),
        KeyBinding::new("m", Mute, view),
        KeyBinding::new("f", FullScreen, view),
        KeyBinding::new("f11", FullScreen, view),
        KeyBinding::new("escape", LeaveFullScreen, view),
    ]
}

enum Status {
    /// `late` once it has taken long enough to say so.
    Loading {
        late: bool,
    },
    Ready,
}

/// What the window of a player has to do.
pub enum PlayerEvent {
    /// The file cannot be played, or its worker has ended. The view is of no more use.
    Failed(ErrorKind),
    /// The user wants another file, that many further on.
    Browse(isize),
}

impl EventEmitter<PlayerEvent> for PlayerView {}

/// The volume, and whether it is muted. They belong to the window and go from one video to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound {
    volume: u8,
    muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Message {
    SoundUnsupported,
    /// It cannot go on from this moment.
    DamagedFrom(u64),
}

pub struct PlayerView {
    focus: FocusHandle,
    name: SharedString,
    // Before the surface, so that the process that draws in it has ended when it goes away.
    worker: Option<Box<dyn Playing>>,
    surface: Option<VideoSurface>,
    status: Status,
    info: MediaInfo,
    state: PlayState,
    position_ms: u64,
    /// A point was asked for, and the worker may still say others.
    jumping: bool,
    volume: u8,
    /// The volume is that of the settings, or the one that the user has given it. Until then, it is a default one.
    volume_known: bool,
    muted: bool,
    /// Whether there is a previous file and a next one.
    can_go: [bool; 2],
    message: Option<Message>,
    controls_hidden: bool,
    /// The last time that the user did something, and where the pointer was.
    stirred: Instant,
    pointer: Option<Point<Pixels>>,
    /// Hides the controls. Only while the video plays.
    hiding: Option<Task<()>>,
    _news: Task<()>,
    _settings: Subscription,
    _late: Task<()>,
}

impl PlayerView {
    /// `sound` is that of the video that was before in the window. `late` if the user already sees that it is
    /// opening.
    pub fn new(
        path: PathBuf,
        worker: Box<dyn Playing>,
        news: Receiver<News>,
        sound: Option<Sound>,
        late: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();
        let mut this = Self {
            focus,
            name: file_name(&path),
            worker: Some(worker),
            surface: None,
            status: Status::Loading { late },
            info: MediaInfo::default(),
            state: PlayState::default(),
            position_ms: 0,
            jumping: false,
            volume: sound.map_or(Preferences::of(cx).volume, |sound| sound.volume),
            volume_known: sound.is_some() || !Preferences::are_coming(cx),
            muted: sound.is_some_and(|sound| sound.muted),
            can_go: [false; 2],
            message: None,
            controls_hidden: false,
            stirred: cx.background_executor().now(),
            pointer: None,
            hiding: None,
            _news: Self::listen(news, window, cx),
            _settings: cx.observe_global::<Preferences>(Self::take_volume),
            _late: cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOADING_DELAY).await;
                let _ = this.update(cx, |this, cx| {
                    if let Status::Loading { late } = &mut this.status {
                        *late = true;
                        cx.notify();
                    }
                });
            }),
        };
        match VideoSurface::new(window) {
            Ok(surface) => {
                // Without this, GPUI would paint black where the view paints nothing.
                window.set_background_appearance(WindowBackgroundAppearance::Transparent);
                this.surface = surface;
                this.load(&path);
            }
            Err(error) => this.fail(error.into(), cx),
        }
        this
    }

    pub fn sound(&self) -> Sound {
        Sound {
            volume: self.volume,
            muted: self.muted,
        }
    }

    /// `can_go` says whether there is a previous file and a next one.
    pub fn set_neighbours(&mut self, can_go: [bool; 2], cx: &mut Context<Self>) {
        if self.can_go != can_go {
            self.can_go = can_go;
            cx.notify();
        }
    }

    fn listen(mut news: Receiver<News>, window: &Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let news = news.recv().await.unwrap_or_else(|_| {
                    News::Failed(Error::new(ErrorKind::Internal, "there is no worker"))
                });
                let is_last = matches!(news, News::Failed(_));
                let heard = this.update_in(cx, |this, window, cx| this.hear(news, window, cx));
                if heard.is_err() || is_last {
                    break;
                }
            }
        })
    }

    fn load(&self, path: &Path) {
        self.send(MediaCommand::Volume { value: self.volume });
        if self.muted {
            self.send(MediaCommand::Mute { value: true });
        }
        self.send(MediaCommand::Load {
            path: WidePath::from(path),
            paused: false,
            start_ms: 0,
            video: true,
            window: self.surface.as_ref().map(VideoSurface::id),
        });
    }

    /// Takes the volume of the settings if they have arrived after this view.
    fn take_volume(&mut self, cx: &mut Context<Self>) {
        if !self.volume_known && !Preferences::are_coming(cx) {
            self.volume_known = true;
            self.volume = Preferences::of(cx).volume;
            self.send(MediaCommand::Volume { value: self.volume });
            cx.notify();
        }
    }

    fn send(&self, command: MediaCommand) {
        if let Some(worker) = &self.worker {
            worker.send(command);
        }
    }

    fn hear(&mut self, news: News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Event(MediaEvent::Loaded(info)) => {
                let has_picture = info.video.is_some();
                self.info = info;
                if !has_picture {
                    self.ready(window, cx);
                }
            }
            News::Event(MediaEvent::FirstFrame) => {
                // The black over it goes away in the next frame of the window, which is on screen when
                // the one after it starts.
                window.on_next_frame(|window, _| {
                    window.on_next_frame(|_, _| trace::event("video_first_frame"));
                });
                self.ready(window, cx);
            }
            News::Event(MediaEvent::Time { ms }) => {
                if self.jumping || self.position_ms == ms {
                    return;
                }
                let is_new_second = self.position_ms / 1000 != ms / 1000;
                self.position_ms = ms;
                // Hidden controls are only drawn for the screen reader, and that is not needed more often.
                if self.controls_hidden && !(is_new_second && window.is_a11y_active()) {
                    return;
                }
            }
            News::Event(MediaEvent::State(state)) => {
                let was_playing = self.is_playing();
                self.state = state;
                if was_playing != self.is_playing() {
                    self.stir(window, cx);
                }
            }
            News::Event(MediaEvent::Warning { sound_unsupported }) => {
                if sound_unsupported {
                    self.message = Some(Message::SoundUnsupported);
                }
            }
            News::Event(MediaEvent::Stopped { ms, kind }) => {
                if matches!(self.status, Status::Loading { .. }) {
                    self.fail(Error::new(kind, "it has no first picture"), cx);
                } else {
                    self.state.paused = true;
                    self.position_ms = ms;
                    self.message = Some(Message::DamagedFrom(ms));
                    self.stir(window, cx);
                }
            }
            News::Arrived => {
                self.jumping = false;
                return;
            }
            News::Failed(error) => self.fail(error, cx),
        }
        cx.notify();
    }

    fn ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.status = Status::Ready;
        self.stir(window, cx);
    }

    fn fail(&mut self, error: Error, cx: &mut Context<Self>) {
        trace::failure("open_failed", &error);
        self.status = Status::Loading { late: false };
        self.hiding = None;
        self.controls_hidden = false;
        self.worker = None;
        self.surface = None;
        // Later, because it may still be on its way to its window, which does not listen yet.
        let this = cx.entity();
        cx.defer(move |cx| this.update(cx, |_, cx| cx.emit(PlayerEvent::Failed(error.kind))));
    }

    fn is_playing(&self) -> bool {
        matches!(self.status, Status::Ready) && !self.state.paused && !self.state.ended
    }

    /// The user has done something, or there is something new to see: the controls are shown, and hide
    /// later if the video plays.
    fn stir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stirred = cx.background_executor().now();
        if self.controls_hidden {
            self.controls_hidden = false;
            cx.notify();
        }
        if !self.is_playing() {
            self.hiding = None;
        } else if self.hiding.is_none() {
            self.hiding = Some(cx.spawn_in(window, async move |this, cx| {
                let mut left = STILL;
                loop {
                    cx.background_executor().timer(left).await;
                    let now = cx.background_executor().now();
                    let Ok(still) = this.read_with(cx, |this, _| now - this.stirred) else {
                        return;
                    };
                    left = STILL.saturating_sub(still);
                    if left.is_zero() {
                        break;
                    }
                }
                let _ = this.update(cx, |this, cx| {
                    this.hiding = None;
                    this.controls_hidden = true;
                    (cx.global::<Pointer>().0.clone())();
                    cx.notify();
                });
            }));
        }
    }

    fn pointer_moved(&mut self, to: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // Windows repeats the last position when something changes below the pointer.
        if self.pointer.replace(to).is_some_and(|from| from != to) {
            self.stir(window, cx);
        }
    }

    fn play_or_pause(&mut self, _: &PlayOrPause, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.status, Status::Ready) {
            return;
        }
        if self.state.ended {
            return self.play_again(window, cx);
        }
        self.state.paused = !self.state.paused;
        if self.state.paused {
            self.send(MediaCommand::Pause);
        } else {
            self.forget_damage();
            self.send(MediaCommand::Play);
        }
        self.stir(window, cx);
        cx.notify();
    }

    fn play_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state = PlayState::default();
        self.position_ms = 0;
        // The worker goes back to the beginning by itself.
        self.send(MediaCommand::Play);
        self.stir(window, cx);
        cx.notify();
    }

    fn forget_damage(&mut self) {
        if let Some(Message::DamagedFrom(_)) = self.message {
            self.message = None;
        }
    }

    fn back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        self.jump(self.position_ms.saturating_sub(JUMP_MS), true, window, cx);
    }

    fn forward(&mut self, _: &Forward, window: &mut Window, cx: &mut Context<Self>) {
        self.jump(self.position_ms + JUMP_MS, true, window, cx);
    }

    /// Goes to a point of the file, or near it if it is not `exact`, which is faster.
    fn jump(&mut self, ms: u64, exact: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Status::Ready, Some(duration)) = (&self.status, self.info.duration_ms) else {
            return;
        };
        let ms = ms.min(duration);
        self.position_ms = ms;
        self.jumping = true;
        self.forget_damage();
        if self.state.ended {
            // It goes on playing from there.
            self.state = PlayState::default();
        }
        self.send(MediaCommand::Seek { ms, exact });
        self.stir(window, cx);
        cx.notify();
    }

    fn volume_up(&mut self, _: &VolumeUp, window: &mut Window, cx: &mut Context<Self>) {
        self.set_volume(self.audible() + VOLUME_STEP, window, cx);
    }

    fn volume_down(&mut self, _: &VolumeDown, window: &mut Window, cx: &mut Context<Self>) {
        self.set_volume(self.audible().saturating_sub(VOLUME_STEP), window, cx);
    }

    /// The volume that is heard.
    fn audible(&self) -> u8 {
        if self.muted { 0 } else { self.volume }
    }

    fn set_volume(&mut self, volume: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.volume = volume.min(100);
        self.volume_known = true;
        self.send(MediaCommand::Volume { value: self.volume });
        if self.muted {
            self.muted = false;
            self.send(MediaCommand::Mute { value: false });
        }
        Preferences::change(cx, |settings| settings.volume = self.volume);
        self.stir(window, cx);
        cx.notify();
    }

    fn mute(&mut self, _: &Mute, window: &mut Window, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        self.send(MediaCommand::Mute { value: self.muted });
        self.stir(window, cx);
        cx.notify();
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

    /// What a control does when it is pressed. The pointer does not leave the focus on it, so that the
    /// keys go on being those of the view.
    fn press(
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, event: &ClickEvent, window, cx| {
            if !event.is_keyboard() {
                window.focus(&this.focus, cx);
            }
            act(this, window, cx);
        })
    }

    /// Everything over the picture.
    fn chrome(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx);
        let title = (!window.is_fullscreen()).then(|| TitleBar::new(self.name.clone()));
        div()
            .debug_selector(|| "player-controls".to_owned())
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            // They stay where they are for the keyboard and for screen readers.
            .when(self.controls_hidden, |chrome| chrome.opacity(0.0))
            .children(title.map(|title| div().flex_none().bg(theme.colours.surface).child(title)))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .children(self.middle(cx)),
            )
            .child(self.bar(window, cx))
    }

    /// What is said over the picture, away from the bars.
    fn middle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.status {
            Status::Loading { late: true } => {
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
            Status::Ready if self.state.ended => {
                let button = Button::new("play-again", t(cx, "player-play-again"))
                    .icon(Icon::Again)
                    .kind(ButtonKind::Primary)
                    .large()
                    .shortcut(t(cx, "shortcut-play"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        // The button goes away.
                        window.focus(&this.focus, cx);
                        this.play_again(window, cx);
                    }));
                Some(button.into_any_element())
            }
            _ => None,
        }
    }

    fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colours = Theme::of(cx).colours;
        let ready = matches!(self.status, Status::Ready);
        let (icon, label) = if self.state.ended {
            (Icon::Again, "player-play-again")
        } else if self.state.paused {
            (Icon::Play, "player-play")
        } else {
            (Icon::Pause, "player-pause")
        };
        let is_wide = window.viewport_size().width >= px(NARROW);
        div()
            .debug_selector(|| "player-bar".to_owned())
            // Clicks on it are not for the picture behind it.
            .occlude()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::S4))
            .h(px(sizes::BAR_PLAYER))
            .pt(px(slider::HEIGHT))
            .px(px(space::S12))
            .bg(colours.surface)
            .child(
                div()
                    .absolute()
                    .top(px(TIMELINE_TOP))
                    .left(px(space::S16))
                    .right(px(space::S16))
                    .children(self.timeline(cx)),
            )
            .child(self.browse_button(-1, cx))
            .child(
                IconButton::new("play", icon, t(cx, label))
                    .main()
                    .unseen(self.controls_hidden)
                    .shortcut(t(cx, "shortcut-play"))
                    .disabled(!ready)
                    .on_click(Self::press(cx, |this, window, cx| {
                        this.play_or_pause(&PlayOrPause, window, cx);
                    })),
            )
            .child(self.browse_button(1, cx))
            .when(ready, |bar| bar.child(self.times(window, cx)))
            .child(div().flex_1())
            .child(self.volume(is_wide, cx))
            .child(self.full_screen_button(window, cx))
    }

    /// The button of the previous file, if `steps` is -1, or of the next one, if it is 1.
    fn browse_button(&self, steps: isize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let [has_previous, has_next] = self.can_go;
        let (id, icon, label, keys, can_go) = if steps < 0 {
            (
                "previous",
                Icon::PreviousTrack,
                "media-previous",
                "shortcut-page-up",
                has_previous,
            )
        } else {
            (
                "next",
                Icon::NextTrack,
                "media-next",
                "shortcut-page-down",
                has_next,
            )
        };
        IconButton::new(id, icon, t(cx, label))
            .unseen(self.controls_hidden)
            .shortcut(t(cx, keys))
            .disabled(!can_go)
            .on_click(Self::press(cx, move |_, _, cx| {
                cx.emit(PlayerEvent::Browse(steps));
            }))
    }

    fn timeline(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !matches!(self.status, Status::Ready) {
            return Some(pending_rail(cx).into_any_element());
        }
        let duration = self.info.duration_ms?;
        let total = time::total(duration);
        let position = if self.state.ended {
            duration
        } else {
            self.position_ms
        };
        let this = cx.weak_entity();
        let timeline = Slider::new(
            "timeline",
            t(cx, "player-position"),
            [position, duration, JUMP_MS].map(|ms| ms as f64 / 1000.0),
            time::clock(time::elapsed(position, total), total).into(),
            move |seconds, moved, window, cx| {
                let ms = (seconds * 1000.0).round() as u64;
                let _ = this.update(cx, |this, cx| {
                    this.jump(ms, moved == Move::Done, window, cx);
                });
            },
        );
        // GPUI paints the label apart, so it would stay when the controls hide.
        let timeline = if self.controls_hidden {
            timeline
        } else {
            timeline.hover(TIMELINE_TOP + LABEL_GAP, move |seconds| {
                time::clock((seconds as u64).min(total), total).into()
            })
        };
        Some(timeline.into_any_element())
    }

    fn times(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let total = self.info.duration_ms.map(time::total);
        let known = total.unwrap_or(u64::MAX);
        let elapsed = if self.state.ended && total.is_some() {
            known
        } else {
            time::elapsed(self.position_ms, known)
        };
        let shown = time::clock(elapsed, total.unwrap_or(elapsed));
        let label = t(cx, "player-elapsed");
        div()
            .flex()
            .flex_none()
            .items_center()
            .ml(px(space::S8))
            .tabular()
            .child(
                div()
                    .id("elapsed")
                    .debug_selector(|| "elapsed".to_owned())
                    .role(Role::Label)
                    .accessibility_id("elapsed")
                    // AccessKit names a label by its value.
                    .aria_value(format!("{label}: {shown}"))
                    .pr(px(space::S4))
                    .child(shown),
            )
            .children(total.map(|total| self.second_time(elapsed, total, window, cx)))
    }

    /// What is left, or the total: a click changes from one to the other.
    fn second_time(
        &self,
        elapsed: u64,
        total: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        const ID: &str = "second-time";
        const RING: f32 = space::S4;
        let colours = Theme::of(cx).colours;
        let (shown, label) = match Preferences::of(cx).time_display {
            TimeDisplay::Remaining => (time::remaining(elapsed, total), "player-remaining"),
            TimeDisplay::Total => (time::clock(total, total), "player-total"),
        };
        let label = t(cx, label);
        let focus = focus_handle(ID, TabOrder::Content, window, cx);
        div()
            .id(ID)
            .debug_selector(|| ID.to_owned())
            .role(Role::Button)
            .accessibility_id(ID)
            .aria_label(label.clone())
            .aria_value(shown.clone())
            .track_focus(&focus)
            .key_context(CONTROL)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(TIME_HEIGHT))
            .px(px(space::S4))
            .rounded(px(radius::CONTROL))
            .text_color(colours.text_2)
            .cursor_pointer()
            .hover(|style| style.bg(colours.hover))
            .active(|style| style.bg(colours.pressed))
            .when(!self.controls_hidden, |time| {
                time.tooltip(Tooltip::builder(label, None))
            })
            .on_click(Self::press(cx, |_, _, cx| {
                Preferences::change(cx, |settings| {
                    settings.time_display = settings.time_display.other();
                });
                // The other players show the same one.
                cx.refresh_windows();
            }))
            .child(shown)
            .children(focus_ring(&focus, RING, radius::CONTROL + RING, window, cx))
    }

    fn volume(&self, is_wide: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (icon, label) = if self.muted {
            (Icon::Mute, "player-unmute")
        } else {
            (Icon::Volume, "player-mute")
        };
        let volume = self.audible();
        let this = cx.weak_entity();
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(
                IconButton::new("mute", icon, t(cx, label))
                    .unseen(self.controls_hidden)
                    .shortcut(t(cx, "shortcut-mute"))
                    .on_click(Self::press(cx, |this, window, cx| {
                        this.mute(&Mute, window, cx);
                    })),
            )
            .when(is_wide, |group| {
                group.child(
                    div()
                        .w(px(VOLUME_WIDTH))
                        .mr(px(space::S8))
                        .child(Slider::new(
                            "volume",
                            t(cx, "player-volume"),
                            [f64::from(volume), 100.0, f64::from(VOLUME_STEP)],
                            format!("{volume} %").into(),
                            move |value, _, window, cx| {
                                let _ = this.update(cx, |this, cx| {
                                    this.set_volume(value.round() as u8, window, cx);
                                });
                            },
                        )),
                )
            })
    }

    fn full_screen_button(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                "shortcut-full-screen",
            )
        };
        IconButton::new("full-screen", icon, t(cx, label))
            .unseen(self.controls_hidden)
            .shortcut(t(cx, keys))
            .on_click(Self::press(cx, |this, window, cx| {
                this.full_screen(&FullScreen, window, cx);
            }))
    }

    /// Messages stay when the controls hide, because nobody may have seen them yet.
    fn notice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let text = match self.message? {
            Message::SoundUnsupported => t(cx, "player-sound-unsupported"),
            Message::DamagedFrom(ms) => {
                let total = time::total(self.info.duration_ms.unwrap_or(ms));
                let from = time::clock(time::elapsed(ms, total), total);
                t_with(cx, "player-damaged", "time", from)
            }
        };
        let dismiss = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.message = None;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        Some(
            div()
                .absolute()
                .left(px(space::S16))
                .right(px(space::S16))
                .bottom(px(sizes::BAR_PLAYER + space::S16))
                .flex()
                .child(Notice::warning(text, dismiss, cx)),
        )
    }

    /// The part of the picture that the user can press, behind everything else.
    fn picture(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shows_picture = matches!(self.status, Status::Ready) && self.info.video.is_some();
        div()
            .id("video")
            .debug_selector(|| "video".to_owned())
            .role(Role::Video)
            .accessibility_id("video")
            .aria_label(self.name.clone())
            .absolute()
            .inset_0()
            // Over the video there is nothing, so that it is seen.
            .when(!shows_picture, |picture| picture.bg(rgb(BLACK)))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if event.standard_click() && event.click_count() == 2 {
                    this.full_screen(&FullScreen, window, cx);
                }
            }))
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(surface) = &mut self.surface
            && let Err(error) = surface.follow(window)
        {
            trace::failure("surface_failed", &error);
        }
        let this = cx.weak_entity();
        div()
            .id("player")
            .key_context(PLAYER)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::play_or_pause))
            .on_action(cx.listener(Self::back))
            .on_action(cx.listener(Self::forward))
            .on_action(cx.listener(Self::volume_up))
            .on_action(cx.listener(Self::volume_down))
            .on_action(cx.listener(Self::mute))
            .on_action(cx.listener(Self::full_screen))
            .on_action(cx.listener(Self::leave_full_screen))
            .capture_key_down(cx.listener(|this, _: &KeyDownEvent, window, cx| {
                this.stir(window, cx);
            }))
            .relative()
            .size_full()
            .text(BODY)
            .text_color(Theme::of(cx).colours.text)
            .child(self.picture(cx))
            .child(self.chrome(window, cx))
            .children(self.notice(cx))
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
    use leview_core::ipc::VideoInfo;
    use leview_core::settings::Settings;

    use super::*;
    use crate::app;
    use crate::i18n::Language;
    use crate::opening::testing::{FakeWorker, Fakes, use_fake_files};
    use crate::preferences::testing::late;
    use crate::ui::testing::{accessibility_tree, announced, assert_announced, focused, press};
    use crate::windows::media::MediaWindow;

    const MINUTE: u64 = 60_000;

    /// A window with a video, as its worker sees it.
    struct Video {
        told: Arc<Mutex<Vec<MediaCommand>>>,
        news: Option<Sender<News>>,
        cx: VisualTestContext,
    }

    fn start(cx: &mut TestAppContext) -> Rc<RefCell<Vec<FakeWorker>>> {
        let Fakes { players, .. } = cx.update(|cx| {
            app::init(Language::English, cx);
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
            self.event(MediaEvent::Loaded(MediaInfo {
                duration_ms,
                video: Some(VideoInfo {
                    width: 1920,
                    height: 1080,
                    rotation: 0,
                    fps: Some(60.0),
                }),
                tracks: Vec::new(),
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
        cx.update(|cx| cx.set_global(Pointer(Rc::new(move || *count.borrow_mut() += 1))));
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
        assert_eq!(*hidden.borrow(), 1);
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
