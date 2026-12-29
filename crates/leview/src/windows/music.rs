//! The view of a music window: what plays, who made it, its cover and its queue. Design: `music-player-*`.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, ParentElement, Render, RenderImage, Role, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Subscription, Task, Window, div, img, px,
    size, text,
};
use leview_core::export_plan::LEAST_MS;
use leview_core::ipc::SongInfo;
use leview_core::queue::{Queue, RESTART_MS, Removed, Repeat};
use leview_core::{Error, ErrorKind, sequence, trace};
use leview_win::smtc::About;

use super::file_notice::FileNotice;
use super::more::{Acts, Editable, Edits, edit_button, more_menu};
use super::queue_panel::{self, QueueEvent, QueuePanel};
use crate::i18n::{t, t_with, t_with_all};
use crate::info::{self, InfoPanel};
use crate::opening::{FolderSource, MusicTools, SongSource};
use crate::player::bar::{Bar, is_narrow};
use crate::player::media_controls::png_of;
use crate::player::playback::{Place, Playback, PlaybackEvent};
use crate::player::tracks::{ChooseSpeed, speed_menu, speed_text};
use crate::player::{time, with_keys};
use crate::ui::bar_menu::BarMenu;
use crate::ui::button::IconButton;
use crate::ui::frame::{TitleBar, stage};
use crate::ui::icon::{Icon, icon};
use crate::ui::menu::MenuButton;
use crate::ui::notice::{Notice, notices};
use crate::ui::tokens::{BODY, DISPLAY, SUBTITLE, StyledText, Theme, radius, space};
use crate::update::notice;
use crate::viewer::file_error::file_name;
use crate::viewer::image::{LOADING_DELAY, real_pixels, to_image};

/// The sides of the cover: alone in the stage, and with less room.
const COVER: f32 = 288.0;
pub const SMALL_COVER: f32 = 208.0;
const NEUTRAL_ICON: f32 = 72.0;
const TITLE_LINES: usize = 3;

/// A song that stops before this point has not really played.
const TOO_SOON_MS: u64 = 1_000;

/// Where the order of the shuffled songs comes from.
pub fn random() -> u64 {
    RandomState::new().build_hasher().finish()
}

/// What a music window plays.
pub struct Songs {
    pub first: PathBuf,
    /// Those that were opened together, the first one too. If there are none, they are those of its folder.
    pub all: Vec<PathBuf>,
    /// The queue that they had, when they come back after an update.
    pub queue: Option<Queue>,
}

pub enum MusicEvent {
    /// It plays another song.
    Changed(PathBuf),
    /// The only song cannot be played.
    Failed(ErrorKind),
    /// There are no songs left.
    Empty,
    /// The queue is on screen, where the information was.
    QueueShown,
    /// The song that is being edited cannot be played any more. See [`MusicView::fail`].
    Broken(ErrorKind),
}

impl EventEmitter<MusicEvent> for MusicView {}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Message {
    /// How many songs in a row were skipped, and the name of the last one.
    Skipped(usize, SharedString),
    /// The song could not go on from that moment. The next one plays, unless it was the last one.
    Damaged {
        name: SharedString,
        from: String,
        goes_on: bool,
    },
    NothingPlays,
}

impl Message {
    /// A song of that length, if it is known, is damaged from a point.
    fn damaged(name: SharedString, ms: u64, length_ms: Option<u64>, goes_on: bool) -> Self {
        let total = time::total(length_ms.unwrap_or(ms));
        let from = time::clock(time::elapsed(ms, total), total);
        Self::Damaged {
            name,
            from,
            goes_on,
        }
    }
}

/// What Windows is told of a song.
struct Told {
    song: PathBuf,
    about: About,
}

/// What is said of a song.
struct Shown {
    song: PathBuf,
    info: SongInfo,
    cover: Option<Arc<RenderImage>>,
}

pub struct MusicView {
    focus: FocusHandle,
    more: Entity<MenuButton>,
    speed: Entity<BarMenu>,
    playback: Entity<Playback>,
    queue: Queue,
    /// The rest of the folder is on its way.
    reading: Option<Task<()>>,
    /// The song was deleted before it was known which ones go with it.
    deleted: Option<PathBuf>,
    /// The first song cannot be played, and it is not known yet whether there are others.
    waiting: Option<ErrorKind>,
    tags: Rc<dyn SongSource>,
    /// That of the current song, or of the one before it for the moment that its tags take.
    shown: Option<Shown>,
    told: Option<Told>,
    describing: Task<()>,
    waiting_long: Task<()>,
    /// It has taken long enough to say that it is opening.
    late: bool,
    /// Nothing plays until the user asks for another song.
    stopped: bool,
    /// Songs in a row that could not be played.
    skipped: usize,
    message: Option<Message>,
    /// Real pixels of the timeline that were filled when it was last drawn because of the time.
    filled: u64,
    panel: Option<(Entity<QueuePanel>, Subscription)>,
    /// The other panel. There is only one at a time.
    info: Option<Entity<InfoPanel>>,
    file_notice: Option<Entity<FileNotice>>,
    /// The song is being edited in another view, which plays it. The queue waits.
    is_aside: bool,
    _events: Subscription,
}

impl MusicView {
    /// `playback` is what plays the first song, or `refused` says why it cannot. `late` if the user already sees that
    /// it is opening. It starts in `place`.
    pub fn new(
        songs: Songs,
        playback: Entity<Playback>,
        refused: Option<Error>,
        (late, place): (bool, Place),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.on_focus_lost(window, |this, window, cx| {
            if !this.is_aside {
                window.focus(&this.focus, cx);
            }
        })
        .detach();
        cx.on_release_in(window, |this, window, cx| {
            this.show(None, window, cx);
        })
        .detach();
        let Songs { first, all, queue } = songs;
        let has_others = !all.is_empty() || queue.as_ref().is_some_and(|queue| queue.len() > 1);
        let others = all.into_iter().skip(1);
        let tags = (cx.global::<MusicTools>().tags.clone())();
        let mut this = Self {
            more: more_menu(&focus, window, cx),
            speed: speed_menu(&playback, &focus, window, cx),
            focus,
            _events: cx.subscribe_in(&playback, window, |this, _, event, window, cx| {
                this.hear(event, window, cx);
            }),
            queue: queue.unwrap_or_else(|| Queue::new(first.clone(), others, random())),
            reading: None,
            deleted: None,
            waiting: None,
            tags,
            shown: None,
            told: None,
            describing: Task::ready(()),
            waiting_long: Task::ready(()),
            late,
            stopped: false,
            skipped: 0,
            message: None,
            filled: 0,
            panel: None,
            info: None,
            file_notice: None,
            is_aside: false,
            playback,
        };
        if late {
            this.show_name(window, cx);
        }
        this.describe(window, cx);
        if !has_others {
            this.read_folder(window, cx);
        }
        if let Some(error) = refused {
            trace::failure("open_failed", &error);
            let kind = error.kind;
            // Later, because its window does not listen yet.
            cx.defer_in(window, move |this, window, cx| this.fail(kind, window, cx));
        } else if !this.playback.read(cx).is_open() {
            this.playback.update(cx, |playback, _| {
                playback.load_song(&first, place);
            });
        }
        this
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn playback(&self) -> &Entity<Playback> {
        &self.playback
    }

    /// Another view plays the song, or gives it back.
    pub fn set_aside(&mut self, is_aside: bool, cx: &mut Context<Self>) {
        self.is_aside = is_aside;
        if is_aside {
            self.message = None;
        }
        cx.notify();
    }

    /// Whether the song can be edited now.
    fn editable(&self, cx: &App) -> Editable {
        let playback = self.playback.read(cx);
        if !playback.is_ready() {
            Editable::Waiting
        } else if playback.duration_ms().is_none_or(|ms| ms < LEAST_MS) {
            Editable::Never(t(cx, "trim-song-no-length"))
        } else {
            Editable::Now
        }
    }

    /// How long the song is, if it can be edited now.
    pub fn editable_length(&self, cx: &App) -> Option<u64> {
        let is_now = matches!(self.editable(cx), Editable::Now);
        self.duration_ms(cx).filter(|_| is_now)
    }

    /// The panel of the information, which takes the place of the queue.
    pub fn set_info(&mut self, info: Option<Entity<InfoPanel>>, cx: &mut Context<Self>) {
        if info.is_some() {
            self.panel = None;
        }
        self.info = info;
        cx.notify();
    }

    /// What the window says of its file, which is seen here.
    pub fn set_file_notice(&mut self, notice: Entity<FileNotice>, cx: &mut Context<Self>) {
        self.file_notice = Some(notice);
        cx.notify();
    }

    /// It was about something that the user did before.
    fn forget_file_notice(&self, cx: &mut Context<Self>) {
        if let Some(notice) = &self.file_notice {
            notice.update(cx, |notice, cx| notice.say(None, cx));
        }
    }

    /// What is known of the current song, for Windows. Nothing until its tags are read or it takes long.
    pub fn about(&self) -> Option<&About> {
        let told = self.told.as_ref();
        told.filter(|told| told.song == self.queue.current())
            .map(|told| &told.about)
    }

    /// Whether there is something to play before the current song and after it. The one that plays starts again if there is
    /// nothing before it.
    pub fn can_go(&self, cx: &App) -> [bool; 2] {
        let can_go_back = self.playback.read(cx).is_ready() || self.queue.has_previous();
        [can_go_back, self.queue.has_next()]
    }

    /// Whether the user, who asks for the song before this one or after it, would hear another one.
    pub fn would_change(&self, steps: isize, cx: &App) -> bool {
        if steps > 0 {
            self.queue.has_next()
        } else {
            self.queue.has_previous() && self.playback.read(cx).position_ms() < RESTART_MS
        }
    }

    pub fn queue(&self) -> &Queue {
        &self.queue
    }

    /// The length of the song that plays, as its player knows it.
    pub fn duration_ms(&self, cx: &App) -> Option<u64> {
        self.playback.read(cx).duration_ms()
    }

    /// The songs that go with the first one, which plays meanwhile.
    fn read_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read = cx
            .global::<FolderSource>()
            .0
            .read(self.queue.current().to_owned(), sequence::is_song);
        let read = cx.background_spawn(async move { Ok(read.await?.into_files()) });
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let folder: std::io::Result<_> = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.reading = None;
                match folder {
                    Ok((songs, current)) => {
                        this.queue.surround(songs, current);
                        trace::event("folder_read");
                    }
                    Err(error) => trace::failure("folder_failed", &error),
                }
                this.show_place(cx);
                if let Some(kind) = this.waiting.take() {
                    this.fail(kind, window, cx);
                }
                if let Some(song) = this.deleted.take() {
                    this.remove(&song, window, cx);
                }
                cx.notify();
            });
        }));
    }

    fn hear(&mut self, event: &PlaybackEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // Who edits it hears its end many times.
            PlaybackEvent::Ended if self.is_aside => self.has_played(),
            PlaybackEvent::Stopped { ms, .. } if self.is_aside => {
                // It is said when the user comes back, and meanwhile another point may be fine.
                let name = self.name_of(self.queue.current(), cx);
                let message = Message::damaged(name, *ms, self.duration_ms(cx), false);
                self.message = Some(message);
            }
            PlaybackEvent::Ended => {
                let playback = self.playback.read(cx);
                // One without any sound would go round for ever if it is repeated.
                if playback.position_ms() == 0 && playback.duration_ms().unwrap_or(0) == 0 {
                    self.fail(ErrorKind::Damaged, window, cx);
                } else {
                    self.has_played();
                    if self.queue.advance() {
                        self.message = None;
                        self.play(window, cx);
                    }
                }
            }
            PlaybackEvent::Stopped { ms, kind } => {
                if *ms < TOO_SOON_MS {
                    self.fail(*kind, window, cx);
                } else {
                    self.cut(*ms, window, cx);
                }
            }
            PlaybackEvent::Silent => self.lose(ErrorKind::Unsupported, window, cx),
            PlaybackEvent::Refused(error) => {
                trace::failure("open_failed", error);
                self.lose(error.kind, window, cx);
            }
            PlaybackEvent::Failed(error) => {
                trace::failure("worker_failed", error);
                self.need_worker(cx);
                self.lose(error.kind, window, cx);
            }
            PlaybackEvent::Moved { new_second } => {
                if self.playback.read(cx).position_ms() >= TOO_SOON_MS {
                    self.has_played();
                }
                // Ten times per second, and most of them change nothing.
                if !self.fills_more(window, cx) && !new_second {
                    return;
                }
            }
            // It is open, but it may still stop at once.
            PlaybackEvent::Ready
            | PlaybackEvent::FirstFrame
            | PlaybackEvent::Turned
            | PlaybackEvent::Tracks
            | PlaybackEvent::NotAdded
            | PlaybackEvent::Previewed(_)
            | PlaybackEvent::Used => {}
        }
        cx.notify();
    }

    /// Starts another worker if there is none.
    fn need_worker(&self, cx: &mut Context<Self>) {
        if !self.playback.read(cx).has_worker() {
            let (player, news) = (cx.global::<MusicTools>().player.clone())();
            self.playback
                .update(cx, |playback, cx| playback.use_worker(player, news, cx));
        }
    }

    /// Goes on with the song after it was let go of, because it is still there.
    pub fn take_back(&mut self, place: Place, cx: &mut Context<Self>) {
        self.need_worker(cx);
        let song = self.queue.current().to_owned();
        self.playback
            .update(cx, |playback, _| playback.load_song(&song, place));
        cx.notify();
    }

    /// A song has been deleted. If it was the one that played, another one does.
    pub fn remove(&mut self, song: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            self.deleted = Some(song.to_owned());
            return;
        }
        match self.queue.remove(song) {
            Removed::Other => self.show_place(cx),
            Removed::Current => {
                self.message = None;
                self.skipped = 0;
                self.play(window, cx);
            }
            Removed::Everything => cx.emit(MusicEvent::Empty),
        }
        cx.notify();
    }

    /// The song is not one of those that only seem to open.
    fn has_played(&mut self) {
        self.skipped = 0;
        self.queue.sounded();
    }

    /// Whether the timeline has another pixel to fill since the last time.
    fn fills_more(&mut self, window: &Window, cx: &App) -> bool {
        let playback = self.playback.read(cx);
        let Some(duration) = playback.duration_ms().filter(|duration| *duration > 0) else {
            return false;
        };
        let rail = f32::from(window.viewport_size().width) - 2.0 * space::S16;
        let played = playback.position_ms() as f64 / duration as f64;
        let filled = (f64::from(rail * window.scale_factor()) * played) as u64;
        std::mem::replace(&mut self.filled, filled) != filled
    }

    /// The song is damaged from that point, and what comes before has played.
    fn cut(&mut self, ms: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.has_played();
        let (name, length) = (self.name_of(self.queue.current(), cx), self.duration_ms(cx));
        let goes_on = self.queue.advance();
        if goes_on {
            self.play(window, cx);
        }
        self.message = Some(Message::damaged(name, ms, length, goes_on));
    }

    /// The current song cannot be played. Who is editing it has to leave it first.
    fn lose(&mut self, kind: ErrorKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_aside {
            cx.emit(MusicEvent::Broken(kind));
        } else {
            self.fail(kind, window, cx);
        }
    }

    /// The current song cannot be played: another one plays, if there is one.
    pub fn fail(&mut self, kind: ErrorKind, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        self.playback.update(cx, |playback, _| playback.close());
        if self.reading.is_some() {
            self.waiting = Some(kind);
            return;
        }
        let name = self.name_of(self.queue.current(), cx);
        let goes_on = self.queue.skip();
        self.skipped += 1;
        if goes_on {
            self.message = Some(Message::Skipped(self.skipped, name));
            self.play(window, cx);
            return;
        }
        self.stopped = true;
        self.show_name(window, cx);
        trace::event("queue_stopped");
        if self.queue.len() == 1 {
            cx.emit(MusicEvent::Failed(kind));
        } else if self.queue.is_hopeless() {
            self.message = Some(Message::NothingPlays);
        } else {
            self.message = Some(Message::Skipped(self.skipped, name));
        }
    }

    /// Plays the current song of the queue from its beginning.
    fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let song = self.queue.current().to_owned();
        self.stopped = false;
        self.late = false;
        self.waiting = None;
        self.need_worker(cx);
        self.playback.update(cx, |playback, _| {
            playback.load_song(&song, Place::default());
        });
        self.describe(window, cx);
        self.show_place(cx);
        cx.emit(MusicEvent::Changed(song));
        cx.notify();
    }

    /// Goes to another song because the user asks for it, forward or backward.
    pub fn browse(&mut self, steps: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_file_notice(cx);
        for _ in 0..steps.unsigned_abs() {
            let position = self.playback.read(cx).position_ms();
            if !self.step(steps, position, window, cx) && steps < 0 {
                self.playback
                    .update(cx, |playback, cx| playback.jump(0, true, cx));
            }
        }
    }

    /// Plays the next song, or the one before if the current one is not further than there. It says whether there is one.
    fn step(
        &mut self,
        steps: isize,
        position_ms: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let has_moved = if steps > 0 {
            self.queue.forward()
        } else {
            self.queue.back(position_ms)
        };
        if has_moved {
            self.message = None;
            self.skipped = 0;
            self.play(window, cx);
        }
        has_moved
    }

    /// Goes to another song because the user asked for it before, wherever the current one is now.
    pub fn go(&mut self, steps: isize, window: &mut Window, cx: &mut Context<Self>) {
        for _ in 0..steps.unsigned_abs() {
            self.step(steps, 0, window, cx);
        }
    }

    /// Plays what was made of the current song: a copy, which goes after it in the queue, or itself with other contents.
    pub fn play_saved(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.forget(path, cx);
        self.message = None;
        self.skipped = 0;
        if self.queue.current() != path {
            self.queue.play_after(path.to_owned());
            if self.reading.is_some() {
                // What is on its way does not have it.
                self.read_folder(window, cx);
            }
        }
        self.play(window, cx);
    }

    /// The file of a song has other contents.
    pub fn forget(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Some((panel, _)) = &self.panel {
            panel.update(cx, |panel, cx| panel.forget(path, cx));
        }
    }

    fn pick(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_file_notice(cx);
        self.queue.pick(place);
        self.message = None;
        self.skipped = 0;
        self.play(window, cx);
    }

    /// Reads the tags and the cover of the current song. What was on screen stays for a moment, so that nothing
    /// blinks.
    fn describe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let song = self.queue.current().to_owned();
        let side = px(COVER);
        let fit = real_pixels(size(side, side), window);
        let pending = self.tags.song(song.clone(), Some(fit));
        self.describing = cx.spawn_in(window, async move |this, cx| {
            let (info, cover) = match pending.await {
                Ok(Ok(song)) => (song.info, song.cover.map(to_image)),
                Ok(Err(error)) => {
                    trace::failure("tags_failed", &error);
                    Default::default()
                }
                Err(_) => Default::default(),
            };
            let (of, for_windows) = (song.clone(), cover.clone());
            let mut about = about(&song, &info);
            let shown = this.update_in(cx, |this, window, cx| {
                this.show(Some(Shown { song, info, cover }), window, cx);
                trace::event("tags_shown");
            });
            if shown.is_err() {
                return;
            }
            if let Some(cover) = for_windows {
                let cover = cx.background_spawn(async move { png_of(&cover) });
                about.cover = cover.await.map(Arc::new);
            }
            let _ = this.update(cx, |this, cx| {
                this.told = Some(Told { song: of, about });
                cx.notify();
            });
        });
        self.waiting_long = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(LOADING_DELAY).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.late = true;
                this.show_name(window, cx);
                cx.notify();
            });
        });
    }

    fn show(&mut self, shown: Option<Shown>, window: &mut Window, cx: &mut App) {
        let before = std::mem::replace(&mut self.shown, shown);
        // Its pixels are also in the memory of the graphics card.
        if let Some(cover) = before.and_then(|shown| shown.cover) {
            cx.drop_image(cover, Some(window));
        }
        window.refresh();
    }

    /// Shows the current song only by its name, unless its tags are already there.
    fn show_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let song = self.queue.current();
        if self.shown.as_ref().is_some_and(|shown| shown.song == song) {
            return;
        }
        let shown = Shown {
            song: song.to_owned(),
            info: SongInfo::default(),
            cover: None,
        };
        self.told = Some(Told {
            song: song.to_owned(),
            about: about(song, &shown.info),
        });
        self.show(Some(shown), window, cx);
    }

    /// The title of a song if it is known, or the name of its file.
    fn name_of(&self, song: &Path, cx: &App) -> SharedString {
        let shown = self.shown.as_ref().filter(|shown| shown.song == song);
        let in_panel = || self.panel.as_ref()?.0.read(cx).info(song);
        shown
            .map(|shown| &shown.info)
            .or_else(in_panel)
            .and_then(|info| info.title.clone())
            .map_or_else(|| song_name(song), SharedString::from)
    }

    fn show_place(&self, cx: &mut Context<Self>) {
        if let Some((panel, _)) = &self.panel {
            let place = self.queue.place();
            panel.update(cx, |panel, cx| panel.show(place, cx));
        }
    }

    fn turn_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((panel, _)) = self.panel.take() {
            // The control that had the focus goes away.
            if queue_panel::has_focus(&panel, window, cx) {
                window.focus(&self.focus, cx);
            }
        } else {
            let (music, tags) = (cx.entity(), self.tags.clone());
            let panel = cx.new(|cx| QueuePanel::new(&music, tags, cx));
            let events =
                cx.subscribe_in(&panel, window, |this, _, event, window, cx| match event {
                    QueueEvent::Picked(place) => this.pick(*place, window, cx),
                    QueueEvent::Closed => {
                        this.panel = None;
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }
                });
            self.panel = Some((panel, events));
            self.show_place(cx);
            if self.info.take().is_some() {
                cx.emit(MusicEvent::QueueShown);
            }
        }
        cx.notify();
    }

    fn cover(&self, shown: &Shown, side: f32, cx: &App) -> AnyElement {
        let Some(cover) = &shown.cover else {
            return neutral_cover(side, cx).into_any_element();
        };
        let of = match (&shown.info.album, &shown.info.title) {
            (Some(name), _) | (None, Some(name)) => name.clone(),
            (None, None) => song_name(&shown.song).to_string(),
        };
        div()
            .id("cover")
            .debug_selector(|| "cover".to_owned())
            .role(Role::Image)
            .accessibility_id("cover")
            .aria_label(t_with(cx, "music-cover", "name", of))
            .flex_none()
            .size(px(side))
            .child(
                img(Arc::clone(cover))
                    .size_full()
                    .object_fit(gpui::ObjectFit::Contain)
                    .rounded(px(radius::CONTROL)),
            )
            .into_any_element()
    }

    /// The cover and the texts of the song that is being edited, with a cover of that side.
    pub fn edited(&self, side: f32, cx: &App) -> Option<impl IntoElement + use<>> {
        self.identity(side, false, false, cx)
    }

    /// The same in this view.
    fn playing(&self, window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
        let is_narrow = is_narrow(window);
        let side = if self.panel.is_some() || self.info.is_some() || is_narrow {
            SMALL_COVER
        } else {
            COVER
        };
        let is_opening = self.late && !self.stopped && !self.playback.read(cx).is_ready();
        self.identity(side, is_narrow, is_opening, cx)
    }

    /// The cover and the texts of the song. `is_narrow` if they go below it.
    fn identity(
        &self,
        side: f32,
        is_narrow: bool,
        is_opening: bool,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        let shown = self.shown.as_ref()?;
        let colours = Theme::of(cx).colours;
        let title = shown
            .info
            .title
            .clone()
            .map_or_else(|| song_name(&shown.song), SharedString::from);
        // GPUI only cuts a line, so a very long title takes some of them.
        let line = |id: &'static str, text: &Option<String>| {
            let text = SharedString::from(text.clone()?);
            Some(
                div()
                    .id(id)
                    .debug_selector(|| id.to_owned())
                    .w_full()
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(text!(text)),
            )
        };
        Some(
            div()
                .debug_selector(|| "identity".to_owned())
                .flex()
                .items_center()
                .gap(px(space::S32))
                .p(px(space::S24))
                .max_w_full()
                .when(is_narrow, |identity| identity.flex_col().items_start())
                .child(self.cover(shown, side, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(space::S4))
                        .min_w_0()
                        .when(is_narrow, Styled::w_full)
                        .child(
                            div()
                                .id("song-title")
                                .debug_selector(|| "song-title".to_owned())
                                .role(Role::Heading)
                                .accessibility_id("song-title")
                                .aria_level(1)
                                .aria_label(title.clone())
                                .text(DISPLAY)
                                // The end of a "j" is below its line, and what is outside is cut.
                                .pb(px(space::S4))
                                .mb(px(-space::S4))
                                .line_clamp(TITLE_LINES)
                                .text_ellipsis()
                                .child(title),
                        )
                        .children(
                            line("song-artist", &shown.info.artist).map(|line| line.text(SUBTITLE)),
                        )
                        .children(
                            line("song-album", &shown.info.album)
                                .map(|line| line.text_color(colours.text_2)),
                        )
                        .when(is_opening, |texts| {
                            let label = t(cx, "file-loading");
                            texts.child(
                                div()
                                    .id("loading")
                                    .debug_selector(|| "loading".to_owned())
                                    .role(Role::Status)
                                    .aria_label(label.clone())
                                    .text_color(colours.text_2)
                                    .child(label),
                            )
                        }),
                ),
        )
    }

    fn notice(&self, cx: &mut Context<Self>) -> Option<Notice> {
        let text = match self.message.as_ref()? {
            Message::Skipped(1, name) => t_with(cx, "music-skipped", "name", name.to_string()),
            Message::Skipped(count, _) => t_with(cx, "music-skipped-many", "count", *count),
            Message::Damaged {
                name,
                from,
                goes_on,
            } => {
                let key = if *goes_on {
                    "music-damaged"
                } else {
                    "music-damaged-last"
                };
                t_with_all(
                    cx,
                    key,
                    [("name", name.to_string()), ("time", from.clone())],
                )
            }
            Message::NothingPlays => t(cx, "music-nothing-plays"),
        };
        let dismiss = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.message = None;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        Some(Notice::warning(text, dismiss, cx))
    }

    fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar = Bar {
            playback: self.playback.clone(),
            focus: self.focus.clone(),
            hidden: false,
        };
        let press = |act: fn(&mut Self, &mut Window, &mut Context<Self>), cx: &Context<Self>| {
            let this = cx.weak_entity();
            bar.press(move |window, cx| {
                let _ = this.update(cx, |this, cx| act(this, window, cx));
            })
        };
        let browse = |steps: isize, can_go: bool, cx: &Context<Self>| {
            let this = cx.weak_entity();
            let act = move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.browse(steps, window, cx));
            };
            bar.browse(steps, can_go, act, cx)
        };
        let shuffle = IconButton::new("shuffle", Icon::Shuffle, t(cx, "music-shuffle"))
            .toggled(self.queue.is_shuffled())
            .on_click(press(Self::shuffle, cx));
        let (image, label) = match self.queue.repeat() {
            Repeat::Off => (Icon::Repeat, "music-repeat-off"),
            Repeat::All => (Icon::Repeat, "music-repeat-all"),
            Repeat::One => (Icon::RepeatOne, "music-repeat-one"),
        };
        let repeat = IconButton::new("repeat", image, t(cx, label))
            .active(self.queue.repeat() != Repeat::Off)
            .on_click(press(Self::repeat, cx));
        let queue = IconButton::new("show-queue", Icon::Queue, t(cx, "queue-title"))
            .toggled(self.panel.is_some())
            .on_click(press(Self::turn_panel, cx));
        let [can_go_back, can_go_on] = self.can_go(cx);
        bar.empty(cx)
            // Everything has to fit, also with the times of a file of ten hours.
            .when(is_narrow(window), |bar| bar.gap_0().px(px(space::S8)))
            .child(browse(-1, can_go_back, cx))
            .child(bar.play(cx))
            .child(browse(1, can_go_on, cx))
            .children(bar.times(window, cx))
            .child(div().flex_1())
            .child(shuffle)
            .child(repeat)
            .child(bar.speed(&self.speed, window, cx))
            .child(bar.volume(window, cx))
            .child(queue)
    }

    fn choose_speed(&mut self, _: &ChooseSpeed, window: &mut Window, cx: &mut Context<Self>) {
        let by_keyboard = window.last_input_was_keyboard();
        self.speed
            .update(cx, |menu, cx| menu.open(by_keyboard, window, cx));
    }

    fn shuffle(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.queue.set_shuffled(!self.queue.is_shuffled());
        self.show_place(cx);
        cx.notify();
    }

    fn repeat(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.queue.set_repeat(self.queue.repeat().next());
        cx.notify();
    }
}

/// What is told of a song with these tags, without its cover.
fn about(song: &Path, info: &SongInfo) -> About {
    let title = info.title.clone();
    About {
        is_video: false,
        title: title.unwrap_or_else(|| song_name(song).to_string()),
        artist: info.artist.clone(),
        album: info.album.clone(),
        cover: None,
    }
}

/// The name of a file that has no title.
pub fn song_name(path: &Path) -> SharedString {
    path.file_stem().map_or_else(
        || file_name(path),
        |name| name.to_string_lossy().into_owned().into(),
    )
}

/// In the place of the cover of a song that has none.
fn neutral_cover(side: f32, cx: &App) -> impl IntoElement + use<> {
    let colours = Theme::of(cx).colours;
    div()
        .id("no-cover")
        .debug_selector(|| "no-cover".to_owned())
        .role(Role::Image)
        .accessibility_id("no-cover")
        .aria_label(t(cx, "music-no-cover"))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .border_1()
        .border_color(colours.line)
        .rounded(px(radius::CONTROL))
        .bg(colours.surface)
        .child(icon(Icon::Music, NEUTRAL_ICON, colours.text_2))
}

impl Render for MusicView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colours = Theme::of(cx).colours;
        let bar = self.bar(window, cx);
        let notices = notices()
            .children(self.notice(cx))
            .children(self.file_notice.clone());
        let acts = Acts {
            view: &self.focus,
            edit: Some(edit_button(&self.focus, self.editable(cx), false, cx)),
            info: info::button(&self.focus, self.info.is_some(), cx),
            more: &self.more,
            edits: Edits::Allowed,
            can_show: true,
            can_save: false,
            can_print: false,
            can_frame: false,
            speed: Some(speed_text(self.playback.read(cx).speed(), cx)),
            unseen: false,
        };
        let title = TitleBar::new(file_name(self.queue.current()))
            .notice(notice::of(false, window, cx))
            .actions(acts.bar(window, cx));
        div()
            .track_focus(&self.focus)
            .map(|view| with_keys(view, &self.playback))
            .on_action(cx.listener(Self::choose_speed))
            .flex()
            .flex_col()
            .size_full()
            .bg(colours.surface)
            .text(BODY)
            .text_color(colours.text)
            .child(title)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        stage(cx)
                            .relative()
                            .children(self.playing(window, cx))
                            .child(notices),
                    )
                    .children(self.panel.as_ref().map(|(panel, _)| panel.clone()))
                    .children(self.info.clone()),
            )
            .child(bar)
    }
}

#[cfg(test)]
mod tests;
