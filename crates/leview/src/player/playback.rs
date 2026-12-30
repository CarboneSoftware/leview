//! What plays in a window, and what the user does with it: the part of a player that is the same for a video and
//! for a song.

use std::path::Path;

use futures_channel::mpsc::Receiver;
use futures_channel::oneshot;
use gpui::{AppContext, Context, EventEmitter, Subscription, Task};
use leview_core::ipc::{
    MediaCommand, MediaEvent, MediaInfo, PlayState, Track, TrackKind, WidePath,
};
use leview_core::limits::{TRACK_LETTERS, TRACKS};
use leview_core::text::cleaned_to;
use leview_core::{Error, ErrorKind};

use super::preview::Preview;
use super::surface::VideoSurface;
use crate::info::source::{Languages, languages};
use crate::media_worker::News;
use crate::opening::Playing;
use crate::preferences::Preferences;
use crate::workers::{Pending, Picture};

/// How far the arrow keys move.
pub const JUMP_MS: u64 = 5_000;
pub const VOLUME_STEP: u8 = 5;

/// How far each step moves the subtitles.
pub const DELAY_STEP_MS: i64 = 100;

/// How fast it plays, in quarters. The tone of the sound is always the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Speed(u8);

impl Speed {
    /// Those that can be chosen, from 0.25 to 2.
    pub const ALL: [Self; 8] = [
        Self(1),
        Self(2),
        Self(3),
        Self(4),
        Self(5),
        Self(6),
        Self(7),
        Self(8),
    ];

    pub fn value(self) -> f64 {
        f64::from(self.0) / 4.0
    }
}

impl Default for Speed {
    fn default() -> Self {
        Self(4)
    }
}

/// The volume, whether it is muted, and the speed. They belong to the window and go from one file to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound {
    pub volume: u8,
    pub muted: bool,
    pub speed: Speed,
}

/// Where a file starts to play. It is not the beginning if it was playing before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub ms: u64,
    pub paused: bool,
}

/// What the view around it may have to do.
#[derive(Debug)]
pub enum PlaybackEvent {
    /// The file is open, and there is something to play.
    Ready,
    /// The first picture of a video is on screen.
    FirstFrame,
    /// It is in another point. `new_second` if what is written about it changes.
    Moved { new_second: bool },
    /// It plays, or has stopped playing.
    Turned,
    /// It has reached the end.
    Ended,
    /// The user has changed something.
    Used,
    /// It has other tracks, or plays others.
    Tracks,
    /// The file of subtitles cannot be read. What plays goes on.
    NotAdded,
    /// The picture over the timeline is of this point now, or there is none.
    Previewed(Option<u64>),
    /// Its sound cannot be decoded.
    Silent,
    /// It cannot go on from that point, because of the file.
    Stopped { ms: u64, kind: ErrorKind },
    /// The file cannot be opened. Another one can.
    Refused(Error),
    /// The worker has ended.
    Failed(Error),
}

impl EventEmitter<PlaybackEvent> for Playback {}

pub struct Playback {
    // Before the surface, so that the process that draws in it has ended when it goes away.
    worker: Option<Box<dyn Playing>>,
    surface: Option<VideoSurface>,
    ready: bool,
    info: MediaInfo,
    /// The names of the languages of its tracks, once Windows has said them.
    languages: Languages,
    naming: Task<()>,
    state: PlayState,
    /// The user wants it paused. It also stops at the end by itself.
    is_paused: bool,
    position_ms: u64,
    /// A point was asked for, and the worker may still say others.
    jumping: bool,
    volume: u8,
    /// The volume is that of the settings, or the one that the user has given it. Until then, it is a default one.
    volume_known: bool,
    muted: bool,
    speed: Speed,
    /// What the editor shows of what it would save: the degrees that the picture is turned, and that there is no sound.
    turned: u16,
    silenced: bool,
    /// How much later the subtitles are shown.
    delay_ms: i64,
    /// The part of the picture that the controls cover, as the worker knows it.
    room: u8,
    /// How many files the worker was asked for, and which of them the news are about.
    asked: u64,
    heard: u64,
    news: Task<()>,
    /// What is over the timeline.
    pub(super) preview: Preview,
    /// Who waits for the frame on screen.
    taking: Option<oneshot::Sender<Result<Picture, Error>>>,
    _settings: Subscription,
}

/// The tracks that a worker says, whose texts come from the file and are not to be trusted.
fn presentable(mut tracks: Vec<Track>) -> Vec<Track> {
    tracks.truncate(TRACKS);
    for track in &mut tracks {
        for text in [&mut track.language, &mut track.title] {
            *text = text
                .take()
                .and_then(|text| cleaned_to(&text, TRACK_LETTERS));
        }
    }
    tracks
}

impl Playback {
    /// `sound` is that of what was before in the window.
    pub fn new(
        worker: Box<dyn Playing>,
        news: Receiver<News>,
        sound: Option<Sound>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            worker: None,
            surface: None,
            ready: false,
            info: MediaInfo::default(),
            languages: Languages::default(),
            naming: Task::ready(()),
            state: PlayState::default(),
            is_paused: false,
            position_ms: 0,
            jumping: false,
            volume: sound.map_or(Preferences::of(cx).volume, |sound| sound.volume),
            volume_known: sound.is_some() || !Preferences::are_coming(cx),
            muted: sound.is_some_and(|sound| sound.muted),
            speed: sound.map_or_else(Speed::default, |sound| sound.speed),
            turned: 0,
            silenced: false,
            delay_ms: 0,
            room: 0,
            asked: 0,
            heard: 1,
            news: Task::ready(()),
            preview: Preview::default(),
            taking: None,
            _settings: cx.observe_global::<Preferences>(Self::take_volume),
        };
        this.use_worker(worker, news, cx);
        cx.on_release(Self::forget_picture).detach();
        this
    }

    /// Plays with this worker from here on. The one before has ended.
    pub fn use_worker(
        &mut self,
        worker: Box<dyn Playing>,
        mut news: Receiver<News>,
        cx: &mut Context<Self>,
    ) {
        self.worker = Some(worker);
        self.asked = 0;
        self.heard = 1;
        self.send(MediaCommand::Volume { value: self.volume });
        if self.muted || self.silenced {
            self.send(MediaCommand::Mute { value: true });
        }
        if self.turned != 0 {
            self.send(MediaCommand::Rotate {
                degrees: self.turned,
            });
        }
        if self.speed != Speed::default() {
            self.send(MediaCommand::Speed {
                value: self.speed.value(),
            });
        }
        self.room = 0;
        self.news = cx.spawn(async move |this, cx| {
            loop {
                let news = news.recv().await.unwrap_or_else(|_| {
                    News::Failed(Error::new(ErrorKind::Internal, "there is no worker"))
                });
                let is_last = matches!(news, News::Failed(_));
                if this.update(cx, |this, cx| this.hear(news, cx)).is_err() || is_last {
                    break;
                }
            }
        });
    }

    /// Ends the worker, and then what it draws in.
    pub fn end(&mut self) {
        self.worker = None;
        self.surface = None;
        self.ready = false;
        self.taking = None;
    }

    /// Lets go of the file, so that it can be deleted, and says where it was. Only a worker ends for sure with everything
    /// that it has open.
    pub fn let_go(&mut self) -> Place {
        // The end of this worker is not a failure.
        self.news = Task::ready(());
        self.end();
        let PlayState { paused, ended, .. } = self.state;
        Place {
            ms: if ended { 0 } else { self.position_ms },
            paused: paused || ended,
        }
    }

    pub fn has_worker(&self) -> bool {
        self.worker.is_some()
    }

    /// Closes a file that has not really played, as if it had been refused. What the worker still says of it is no use.
    pub fn close(&mut self) {
        self.state.paused = true;
        if self.ready {
            self.ready = false;
            self.heard = 0;
            self.send(MediaCommand::Stop);
        }
    }

    /// Plays a file with its picture, which goes there.
    pub fn load_video(&mut self, path: &Path, surface: Option<VideoSurface>, from: Place) {
        self.surface = surface;
        let window = self.surface.as_ref().map(VideoSurface::id);
        self.load(path, true, window, from);
    }

    /// Plays only the sound of a file.
    pub fn load_song(&mut self, path: &Path, from: Place) {
        self.load(path, false, None, from);
        self.surface = None;
    }

    fn load(&mut self, path: &Path, video: bool, window: Option<i64>, from: Place) {
        self.ready = false;
        self.info = MediaInfo::default();
        self.state = PlayState {
            paused: from.paused,
            ..PlayState::default()
        };
        self.position_ms = from.ms;
        self.jumping = false;
        self.delay_ms = 0;
        self.taking = None;
        self.asked += 1;
        self.is_paused = from.paused;
        self.send(MediaCommand::Load {
            path: WidePath::from(path),
            paused: from.paused,
            start_ms: from.ms,
            video,
            window,
        });
    }

    pub fn surface(&mut self) -> Option<&mut VideoSurface> {
        self.surface.as_mut()
    }

    /// Whether there is a file, although it may still be opening.
    pub fn is_open(&self) -> bool {
        self.asked > 0 && self.worker.is_some()
    }

    pub fn sound(&self) -> Sound {
        Sound {
            volume: self.volume,
            muted: self.muted,
            speed: self.speed,
        }
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    pub fn info(&self) -> &MediaInfo {
        &self.info
    }

    pub fn state(&self) -> PlayState {
        self.state
    }

    pub fn is_playing(&self) -> bool {
        self.ready && !self.state.paused && !self.state.ended
    }

    /// Whether a video is on screen.
    pub fn has_picture(&self) -> bool {
        self.ready && self.info.video.is_some()
    }

    /// The picture on screen, with the size of the video and without subtitles. Only one can be asked for at a time.
    pub fn take_frame(&mut self) -> Pending<Picture> {
        let (sender, frame) = oneshot::channel();
        if self.has_picture() {
            self.taking = Some(sender);
            self.send(MediaCommand::SaveFrame);
        }
        frame
    }

    /// Whether it is on its way to another point.
    pub fn is_jumping(&self) -> bool {
        self.jumping
    }

    pub fn position_ms(&self) -> u64 {
        self.position_ms
    }

    pub fn duration_ms(&self) -> Option<u64> {
        self.info.duration_ms
    }

    /// The volume that is heard.
    pub fn audible(&self) -> u8 {
        if self.muted { 0 } else { self.volume }
    }

    /// Takes the volume of the settings if they have arrived after this.
    fn take_volume(&mut self, cx: &mut Context<Self>) {
        if !self.volume_known && !Preferences::are_coming(cx) {
            self.volume_known = true;
            self.volume = Preferences::of(cx).volume;
            self.send(MediaCommand::Volume { value: self.volume });
            cx.emit(PlaybackEvent::Moved { new_second: true });
        }
    }

    pub(super) fn send(&self, command: MediaCommand) {
        if let Some(worker) = &self.worker {
            worker.send(command);
        }
    }

    fn hear(&mut self, news: News, cx: &mut Context<Self>) {
        match news {
            News::Opening(load) => {
                self.heard = load;
                return;
            }
            News::Failed(error) => {
                self.end();
                return cx.emit(PlaybackEvent::Failed(error));
            }
            // They are about a file that has been changed for another.
            _ if self.heard != self.asked => return,
            _ => {}
        }
        match news {
            News::Event(MediaEvent::Loaded(info)) => {
                // A video is ready with its first picture.
                self.ready = info.video.is_none();
                self.info = MediaInfo {
                    tracks: presentable(info.tracks),
                    ..info
                };
                self.name_languages(cx);
                if self.ready {
                    cx.emit(PlaybackEvent::Ready);
                }
            }
            News::Event(MediaEvent::FirstFrame) => {
                self.ready = true;
                cx.emit(PlaybackEvent::FirstFrame);
                cx.emit(PlaybackEvent::Ready);
            }
            News::Event(MediaEvent::Tracks { tracks }) => {
                self.info.tracks = presentable(tracks);
                self.name_languages(cx);
                cx.emit(PlaybackEvent::Tracks);
            }
            News::NotAdded => cx.emit(PlaybackEvent::NotAdded),
            News::Preview(ms, picture) => self.previewed(ms, picture, cx),
            News::Frame(frame) => {
                if let Some(taking) = self.taking.take() {
                    // Whoever asked for it may have gone.
                    let _ = taking.send(frame);
                }
            }
            News::Event(MediaEvent::Time { ms }) => {
                if self.jumping || self.position_ms == ms {
                    return;
                }
                let new_second = self.position_ms / 1000 != ms / 1000;
                self.position_ms = ms;
                cx.emit(PlaybackEvent::Moved { new_second });
            }
            News::Event(MediaEvent::State(state)) => {
                let (was_playing, had_ended) = (self.is_playing(), self.state.ended);
                self.state = state;
                if was_playing != self.is_playing() {
                    cx.emit(PlaybackEvent::Turned);
                }
                if state.ended && !had_ended {
                    cx.emit(PlaybackEvent::Ended);
                }
            }
            News::Event(MediaEvent::Warning { sound_unsupported }) => {
                if sound_unsupported {
                    cx.emit(PlaybackEvent::Silent);
                }
            }
            News::Event(MediaEvent::Stopped { ms, kind }) => {
                if self.ready {
                    self.state.paused = true;
                    self.position_ms = ms;
                    cx.emit(PlaybackEvent::Stopped { ms, kind });
                } else {
                    self.state.paused = true;
                    let error = Error::new(kind, "it has no first picture");
                    cx.emit(PlaybackEvent::Refused(error));
                }
            }
            News::Refused(error) => {
                self.state.paused = true;
                cx.emit(PlaybackEvent::Refused(error));
            }
            News::Arrived => self.jumping = false,
            News::Opening(_) | News::Failed(_) => {}
        }
    }

    /// At the end, it plays from the beginning.
    pub fn play_or_pause(&mut self, cx: &mut Context<Self>) {
        if !self.ready {
            return;
        }
        if self.state.ended {
            // The worker goes back to the beginning by itself.
            self.state = PlayState::default();
            self.position_ms = 0;
        } else {
            self.state.paused = !self.state.paused;
        }
        self.is_paused = self.state.paused;
        self.send(if self.is_paused {
            MediaCommand::Pause
        } else {
            MediaCommand::Play
        });
        cx.emit(PlaybackEvent::Used);
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        self.jump(self.position_ms.saturating_sub(JUMP_MS), true, cx);
    }

    pub fn forward(&mut self, cx: &mut Context<Self>) {
        self.jump(self.position_ms + JUMP_MS, true, cx);
    }

    /// Goes to a point of the file, or near it if it is not `exact`, which is faster.
    pub fn jump(&mut self, ms: u64, exact: bool, cx: &mut Context<Self>) {
        let (true, Some(duration)) = (self.ready, self.info.duration_ms) else {
            return;
        };
        let ms = ms.min(duration);
        self.position_ms = ms;
        self.jumping = true;
        if self.state.ended {
            // It goes on playing from there, unless it was already paused when it went to its end.
            self.state = PlayState {
                paused: self.is_paused,
                ..PlayState::default()
            };
        }
        self.send(MediaCommand::Seek { ms, exact });
        cx.emit(PlaybackEvent::Used);
    }

    pub fn volume_up(&mut self, cx: &mut Context<Self>) {
        self.set_volume(self.audible() + VOLUME_STEP, cx);
    }

    pub fn volume_down(&mut self, cx: &mut Context<Self>) {
        self.set_volume(self.audible().saturating_sub(VOLUME_STEP), cx);
    }

    pub fn set_volume(&mut self, volume: u8, cx: &mut Context<Self>) {
        self.volume = volume.min(100);
        self.volume_known = true;
        self.send(MediaCommand::Volume { value: self.volume });
        if self.muted {
            self.muted = false;
            self.send(MediaCommand::Mute {
                value: self.silenced,
            });
        }
        Preferences::change(cx, |settings| settings.volume = self.volume);
        cx.emit(PlaybackEvent::Used);
    }

    pub fn mute(&mut self, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        self.send(MediaCommand::Mute {
            value: self.muted || self.silenced,
        });
        cx.emit(PlaybackEvent::Used);
    }

    /// Plays it as an edit leaves it: turned so many degrees clockwise, and without its sound. The volume of the user is
    /// the same.
    pub fn show_edit(&mut self, degrees: u16, is_silent: bool) {
        if self.turned != degrees {
            self.turned = degrees;
            self.send(MediaCommand::Rotate { degrees });
        }
        if self.silenced != is_silent {
            self.silenced = is_silent;
            self.send(MediaCommand::Mute {
                value: self.muted || is_silent,
            });
        }
    }

    pub fn speed(&self) -> Speed {
        self.speed
    }

    pub fn set_speed(&mut self, speed: Speed, cx: &mut Context<Self>) {
        self.speed = speed;
        self.send(MediaCommand::Speed {
            value: speed.value(),
        });
        cx.emit(PlaybackEvent::Used);
    }

    /// Those of a kind, in the order of the file.
    pub fn tracks(&self, kind: TrackKind) -> impl Iterator<Item = &Track> {
        let tracks = self.info.tracks.iter();
        tracks.filter(move |track| track.kind == kind)
    }

    pub fn languages(&self) -> &Languages {
        &self.languages
    }

    fn name_languages(&mut self, cx: &mut Context<Self>) {
        let codes = self.info.tracks.iter().filter_map(|track| {
            let code = track.language.as_ref()?;
            (!self.languages.contains_key(code)).then(|| code.clone())
        });
        let codes: Vec<_> = codes.collect();
        if codes.is_empty() {
            return;
        }
        let names = cx.background_spawn(async move { languages(codes.iter()) });
        self.naming = cx.spawn(async move |this, cx| {
            let names = names.await;
            let _ = this.update(cx, |this, cx| {
                this.languages.extend(names);
                cx.emit(PlaybackEvent::Tracks);
            });
        });
    }

    pub fn has_sound_on(&self) -> bool {
        self.tracks(TrackKind::Audio).any(|track| track.selected)
    }

    pub fn has_subtitles_on(&self) -> bool {
        self.tracks(TrackKind::Subtitle).any(|track| track.selected)
    }

    /// Plays this track instead of the one of its kind that plays, or none. The worker says later whether it could.
    pub fn choose_track(&mut self, kind: TrackKind, id: Option<i64>, cx: &mut Context<Self>) {
        for track in &mut self.info.tracks {
            if track.kind == kind {
                track.selected = Some(track.id) == id;
            }
        }
        self.send(if kind == TrackKind::Audio {
            MediaCommand::AudioTrack { track: id }
        } else {
            MediaCommand::SubtitleTrack { track: id }
        });
        cx.emit(PlaybackEvent::Used);
    }

    pub fn add_subtitles(&self, path: &Path) {
        self.send(MediaCommand::AddSubtitle {
            path: WidePath::from(path),
        });
    }

    pub fn delay_ms(&self) -> i64 {
        self.delay_ms
    }

    /// Shows the subtitles that many steps later, or earlier if it is below zero.
    pub fn delay_subtitles(&mut self, steps: i64, cx: &mut Context<Self>) {
        self.delay_ms += steps * DELAY_STEP_MS;
        self.send(MediaCommand::SubtitleDelay { ms: self.delay_ms });
        cx.emit(PlaybackEvent::Used);
    }

    /// The controls cover this part of the picture, from its bottom, so the subtitles go above it.
    pub fn leave_room(&mut self, percent: u8) {
        if self.room != percent && self.has_subtitles_on() {
            self.room = percent;
            self.send(MediaCommand::SubtitleRoom { percent });
        }
    }
}
