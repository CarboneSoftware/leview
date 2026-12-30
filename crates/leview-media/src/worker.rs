//! The media worker: a process that plays the file of one window with libmpv.

use std::io::{self, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use leview_core::formats;
use leview_core::ipc::{
    MediaCommand, MediaDone, MediaEvent, MediaInfo, Outcome, PlayState, Reply, Request, Track,
    TrackKind, VideoInfo, read_message, write_message,
};
use leview_core::picture::{Size, byte_length};
use leview_core::{Error, ErrorKind, limits, trace};
use leview_win::graphics::Driver;
use leview_win::shm::Canvas;
use leview_win::{file, process};

use crate::length;
use crate::mpv::{Event, Format, Mpv, Shot, Value};
use crate::preview::{Answer, Film, Previews, Wanted};

/// The library, beside the program.
pub const LIBRARY: &str = "libmpv-2.dll";

/// What the user cannot change (architecture, section 5.4).
const OPTIONS: [(&str, &str); 34] = [
    // Nothing of an mpv that the user may have.
    ("config", "no"),
    ("load-scripts", "no"),
    // Nor the scripts that mpv has inside, which are its own controls: each one is a thread with its own Lua.
    ("load-stats-overlay", "no"),
    ("load-console", "no"),
    ("load-select", "no"),
    ("load-positioning", "no"),
    ("load-commands", "no"),
    ("load-auto-profiles", "no"),
    ("load-context-menu", "no"),
    ("ytdl", "no"),
    // A file opens no other files nor addresses, except its subtitles beside it.
    ("access-references", "no"),
    ("load-unsafe-playlists", "no"),
    ("autocreate-playlist", "no"),
    ("ordered-chapters", "no"),
    ("cover-art-auto", "no"),
    ("sub-auto", "exact"),
    // What is read before it is needed, and what is kept after. mpv takes 150 and 50 MiB by itself,
    // which is too much for a window (NFR-04).
    ("demuxer-max-bytes", "80MiB"),
    ("demuxer-max-back-bytes", "16MiB"),
    // Leview draws the controls and receives the keys.
    ("media-controls", "no"),
    ("osc", "no"),
    ("osd-level", "0"),
    ("input-default-bindings", "no"),
    ("input-vo-keyboard", "no"),
    ("input-cursor", "no"),
    ("keep-open", "yes"),
    ("idle", "yes"),
    ("hwdec", "auto"),
    // How a video grows to fill the window, and its colours, which most videos have at half the size: `cscale` follows this
    // one. The one that mpv takes by itself is sharper, but takes 40 MB more, and the first film ever would go over the limit
    // (NFR-04). `fbo-format` does not change that: the renderer that mpv uses does not read it. A picture that shrinks has
    // another option.
    ("scale", "bilinear"),
    ("audio-pitch-correction", "yes"),
    // What is chosen for a file is not for the next one.
    ("reset-on-next-file", "aid,sid,sub-delay"),
    ("audio-display", "no"),
    ("stop-screensaver", "yes"),
    ("volume-max", "100"),
    // Without a sound device, the picture plays at its speed anyway.
    ("audio-fallback-to-null", "yes"),
];

/// What changes when there are only songs. They have no picture, and some seconds of one are much smaller.
const MUSIC_OPTIONS: [(&str, &str); 5] = [
    ("vo", "null"),
    ("vid", "no"),
    ("sub-auto", "no"),
    ("demuxer-max-bytes", "8MiB"),
    ("demuxer-max-back-bytes", "2MiB"),
];

/// The least time between two positions.
const TIME_STEP: Duration = Duration::from_millis(100);
/// How much of the end can be missing without taking the file as damaged: the lengths that files say are
/// not exact.
const MISSING_MS: u64 = 2_000;
/// Who says in the log of mpv that something is wrong in the structure of a file.
const DEMUXERS: [&str; 3] = ["ffmpeg/demuxer", "lavf", "mkv"];
/// Their warnings that are about a cut or broken file, and not about how it is played.
const FAULTS: [&str; 3] = ["incomplete file", "Packet corrupt", "partial file"];
/// Seconds before the point of a jump where mpv starts to read an MPEG stream. These have no index, and the
/// search finds the key picture after the point: without this, a jump ends up to some seconds late, or without a
/// picture if there is no other.
const EARLIER: &str = "3";
/// After this, a jump is taken as done also without news of it.
const JUMP_LIMIT: Duration = Duration::from_secs(2);

/// The kinds of song that say how long they are. For the others FFmpeg works it out, and can be wrong by minutes: an
/// MP3 whose quality changes has no better guess than the one of its first frames.
const EXACT_SONGS: [&str; 6] = ["ape", "aiff", "flac", "mkv", "mov", "wav"];

/// Subtitles that this libmpv has no decoder for (decision 0017). They would show nothing, so nobody is told of them.
const TELETEXT: &str = "dvb_teletext";

/// Numbers of the observed properties.
const PAUSE: u64 = 1;
const END: u64 = 2;
const BUFFERING: u64 = 3;
const POSITION: u64 = 4;
const TRACKS: u64 = 5;
/// Number of the commands whose answer is not for the UI process. Its own numbers start at 1.
const QUIET: u64 = 0;

type Command = Request<MediaCommand>;

/// What FFmpeg may open, also for the subtitles beside a video and for what it opens by itself. With only the
/// first list, a text that names other files would be played, and one of them can be in another computer.
pub fn lavf_options() -> String {
    let demuxers: Vec<_> = formats::demuxers().into_iter().collect();
    // For mpv, a comma outside the quotes starts the next option.
    format!(
        r#"protocol_whitelist=file,format_whitelist="{}""#,
        demuxers.join(",")
    )
}

/// What every player has. `lavf` is what [`lavf_options`] says.
pub fn safe_options(lavf: &str) -> Vec<(&str, &str)> {
    let mut options = OPTIONS.to_vec();
    options.push(("demuxer-lavf-o", lavf));
    options
}

/// The extensions of the subtitles that mpv looks for beside a video.
fn subtitle_extensions() -> String {
    formats::SUBTITLES.map(|(extension, _)| extension).join(",")
}

/// What the process is for.
pub enum Plays<'a> {
    /// In `cache`, mpv keeps what it compiles for the graphics card, so that the next videos start sooner.
    Video { cache: Option<&'a Path> },
    /// Only sound.
    Music,
}

/// Plays what it is asked until the UI process closes the pipe. `library` is the file of libmpv.
pub fn run(library: &Path, plays: &Plays<'_>) -> Result<(), Error> {
    process::prepare_worker();
    let driver = match plays {
        // mpv needs it with the first video, while the UI process makes its window.
        Plays::Video { .. } => Driver::load()
            .inspect_err(|error| trace::failure("driver_failed", error))
            .ok(),
        Plays::Music => None,
    };
    let (sender, commands) = mpsc::channel();
    let mpv = start_mpv(library, plays, &[]);
    let output = io::stdout().lock();
    match mpv {
        Ok(mpv) => {
            let mpv = Arc::new(mpv);
            read_commands(sender, Some(mpv.clone()))?;
            trace::event("mpv_ready");
            let mut player = Player::new(&mpv, driver, output);
            if matches!(plays, Plays::Video { .. }) {
                let (answers, received) = mpsc::channel();
                player.previews = Some((Previews::new(library, mpv.clone(), answers), received));
            }
            player.run(&commands)?;
        }
        Err(error) => {
            trace::failure("mpv_failed", &error);
            read_commands(sender, None)?;
            refuse(&error, &commands, output)?;
        }
    }
    Ok(())
}

/// `more` are options that go after those of Leview.
fn start_mpv(library: &Path, plays: &Plays<'_>, more: &[(&str, &str)]) -> Result<Mpv, Error> {
    let (lavf, subtitles) = (lavf_options(), subtitle_extensions());
    let mut options = safe_options(&lavf);
    options.push(("sub-auto-exts", &subtitles));
    match plays {
        Plays::Video { cache } => {
            if let Some(cache) = cache.and_then(Path::to_str) {
                options.push(("gpu-shader-cache-dir", cache));
            }
        }
        // The last value of an option is the one that counts.
        Plays::Music => options.extend(MUSIC_OPTIONS),
    }
    options.extend(more);
    let mpv = Mpv::new(library, &options)?;
    mpv.observe(PAUSE, "pause", Format::Flag)?;
    mpv.observe(END, "eof-reached", Format::Flag)?;
    mpv.observe(BUFFERING, "paused-for-cache", Format::Flag)?;
    mpv.observe(POSITION, "time-pos", Format::Number)?;
    mpv.observe(TRACKS, "track-list", Format::Nothing)?;
    mpv.observe_log("warn")?;
    Ok(mpv)
}

/// Reads the commands in a thread of its own, because the main one waits for mpv.
fn read_commands(commands: Sender<Command>, mpv: Option<Arc<Mpv>>) -> io::Result<()> {
    thread::Builder::new()
        .name("commands".to_owned())
        .spawn(move || {
            let mut input = BufReader::new(io::stdin().lock());
            while let Ok(Some(command)) = read_message(&mut input) {
                if commands.send(command).is_err() {
                    break;
                }
                if let Some(mpv) = &mpv {
                    mpv.wake();
                }
            }
            // The other side of the channel closes before the player is woken up to see it.
            drop(commands);
            if let Some(mpv) = &mpv {
                mpv.wake();
            }
        })?;
    Ok(())
}

/// Without mpv, every command has the same answer.
fn refuse(error: &Error, commands: &Receiver<Command>, mut output: impl Write) -> io::Result<()> {
    for Request { id, .. } in commands {
        let outcome = Outcome::<MediaDone>::Err(error.clone());
        write_message(&mut output, &Reply { id, outcome })?;
    }
    Ok(())
}

struct Player<'a, W> {
    mpv: &'a Mpv,
    /// Until mpv uses it itself.
    driver: Option<Driver>,
    output: W,
    /// The number of the `load` that has no answer yet.
    loading: Option<u64>,
    /// Whether the picture of the file is played, if it has one.
    wants_video: bool,
    /// The user wants it paused. mpv also pauses at the end by itself.
    is_paused: bool,
    /// The `seek` that has no answer yet.
    jumping: Option<Jump>,
    /// The jumps that were answered before mpv said whether it accepts them, which it always does. That is not another answer.
    answered: Vec<u64>,
    /// The numbers of the commands that choose a track and have no answer yet, and whether they ask for a sound.
    choosing: Vec<(u64, bool)>,
    /// The file that is open.
    file: Option<OpenFile>,
    /// What reads the file found something wrong in it.
    has_faults: bool,
    /// The number of the `save_frame` that has no answer yet, and the picture that it gave to the last one.
    framing: Option<u64>,
    frame: Option<Shot>,
    /// Who draws the pictures of the timeline, and what they say.
    previews: Option<(Previews, Receiver<Answer>)>,
    /// What mpv says now, and what was said last.
    state: PlayState,
    said: Option<PlayState>,
}

struct OpenFile {
    /// For the pictures of the timeline.
    film: Film,
    /// Those that were said last.
    tracks: Vec<Track>,
    /// Its jumps need `EARLIER`.
    is_mpeg: bool,
    duration_ms: Option<u64>,
    has_video: bool,
    has_sound: bool,
    /// It has other tracks, which are not played and can be longer.
    has_more: bool,
    /// The length that it says can be trusted.
    is_exact: bool,
    /// Its first picture, or its first sound, is out.
    started: bool,
    /// The last position said, and when.
    said: Option<(u64, Instant)>,
    /// One that has not been said yet.
    position: Option<u64>,
}

impl<'a, W: Write> Player<'a, W> {
    fn new(mpv: &'a Mpv, driver: Option<Driver>, output: W) -> Self {
        Self {
            mpv,
            driver,
            output,
            loading: None,
            wants_video: false,
            is_paused: false,
            jumping: None,
            answered: Vec::new(),
            choosing: Vec::new(),
            file: None,
            has_faults: false,
            framing: None,
            frame: None,
            previews: None,
            state: PlayState::default(),
            said: None,
        }
    }

    fn run(&mut self, commands: &Receiver<Command>) -> io::Result<()> {
        loop {
            let event = self
                .mpv
                .wait(patience(self.file.as_ref(), self.jumping).as_secs_f64());
            if event == Event::Shutdown {
                return Ok(());
            }
            self.react(event)?;
            loop {
                match commands.try_recv() {
                    Ok(Request { id, command }) => {
                        if command == MediaCommand::Quit {
                            return self.answer(id, Ok(()));
                        }
                        if let Err(error) = self.obey(id, command) {
                            self.answer(id, Err(error))?;
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    // The window has closed.
                    Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                }
            }
            while let Some((id, result)) = self.previewed() {
                self.answer_with(id, result.map(Some))?;
            }
            if let Some(jump) = self.jumping
                && Instant::now() >= jump.until
            {
                self.arrive()?;
            }
            self.say_position()?;
        }
    }

    /// What was said of a picture of the timeline, if there is something.
    fn previewed(&self) -> Option<Answer> {
        self.previews.as_ref()?.1.try_recv().ok()
    }

    /// Lets go of what there was of the file before.
    fn forget(&mut self) {
        self.frame = None;
        if let Some((previews, _)) = &self.previews {
            previews.close();
        }
    }

    /// Passes a command to mpv. Its answer comes later, as an event, unless there is an error here.
    fn obey(&mut self, id: u64, command: MediaCommand) -> Result<(), Error> {
        let mpv = self.mpv;
        match command {
            MediaCommand::Load {
                path,
                paused,
                start_ms,
                video,
                window,
            } => {
                let path = readable(path.into())?;
                if let Some(id) = self.loading.take() {
                    self.answer(
                        id,
                        Err(Error::new(ErrorKind::Internal, "another file came")),
                    )?;
                }
                self.arrive()?;
                self.forget();
                self.file = None;
                self.has_faults = false;
                self.wants_video = video;
                match window {
                    Some(window) => mpv.command(QUIET, &["set", "wid", &window.to_string()])?,
                    None => mpv.command(QUIET, &["set", "vo", "null"])?,
                }
                mpv.command(QUIET, &["set", "vid", if video { "auto" } else { "no" }])?;
                // From its beginning there is nothing to look for, and in some files the search would miss the first
                // pictures.
                let start = if start_ms == 0 {
                    "none".to_owned()
                } else {
                    seconds(start_ms)
                };
                mpv.command(QUIET, &["set", "start", &start])?;
                self.is_paused = paused;
                mpv.command(QUIET, &["set", "pause", flag(paused)])?;
                mpv.command(id, &["loadfile", &path])?;
                trace::event("load_started");
                self.loading = Some(id);
            }
            MediaCommand::Play => {
                self.is_paused = false;
                if self.state.ended || self.at_end() {
                    mpv.command(QUIET, &["seek", "0", "absolute+exact"])?;
                }
                mpv.command(id, &["set", "pause", "no"])?;
            }
            MediaCommand::Pause => {
                self.is_paused = true;
                mpv.command(id, &["set", "pause", "yes"])?;
            }
            MediaCommand::Stop => {
                self.forget();
                mpv.command(id, &["stop"])?;
            }
            MediaCommand::Seek { ms, exact } => {
                // The offset is only for exact jumps.
                let mode = if exact || self.file.as_ref().is_some_and(|file| file.is_mpeg) {
                    "absolute+exact"
                } else {
                    "absolute+keyframes"
                };
                self.arrive()?;
                let goes_on = self.at_end() && !self.is_paused;
                mpv.command(id, &["seek", &seconds(ms), mode])?;
                self.jumping = Some(Jump {
                    id,
                    until: Instant::now() + JUMP_LIMIT,
                    step: Step::Asked,
                });
                if let Some(file) = &mut self.file {
                    file.position = None;
                }
                if goes_on {
                    // mpv pauses at the end by itself.
                    mpv.command(QUIET, &["set", "pause", "no"])?;
                }
            }
            MediaCommand::Volume { value } => {
                mpv.command(id, &["set", "volume", &value.min(100).to_string()])?;
            }
            MediaCommand::Mute { value } => mpv.command(id, &["set", "mute", flag(value)])?,
            MediaCommand::Speed { value } => {
                mpv.command(id, &["set", "speed", &value.to_string()])?;
            }
            MediaCommand::Rotate { degrees } => {
                mpv.command(id, &["set", "video-rotate", &(degrees % 360).to_string()])?;
            }
            MediaCommand::AudioTrack { track } => {
                mpv.command(id, &["set", "aid", &track_number(track)])?;
                self.choosing.push((id, track.is_some()));
            }
            MediaCommand::SubtitleTrack { track } => {
                mpv.command(id, &["set", "sid", &track_number(track)])?;
                self.choosing.push((id, false));
            }
            MediaCommand::AddSubtitle { path } => {
                let path = PathBuf::from(path);
                if !formats::is_subtitle(&path) {
                    return Err(Error::new(ErrorKind::Unsupported, "it has no subtitles"));
                }
                // The same file again is chosen, and not added twice.
                mpv.command(id, &["sub-add", &readable(path)?, "cached"])?;
            }
            MediaCommand::SubtitleDelay { ms } => {
                let seconds = ms as f64 / 1000.0;
                mpv.command(id, &["set", "sub-delay", &seconds.to_string()])?;
            }
            MediaCommand::SubtitleRoom { percent } => {
                let position = 100 - percent.min(100);
                mpv.command(id, &["set", "sub-pos", &position.to_string()])?;
            }
            MediaCommand::SaveFrame => {
                if self.framing.is_some() {
                    return Err(Error::new(ErrorKind::InUse, "there is another one"));
                }
                // Without its subtitles.
                mpv.command(id, &["screenshot-raw", "video"])?;
                self.framing = Some(id);
            }
            MediaCommand::FramePixels { section } => {
                let frame = self.frame.take();
                let frame = frame.ok_or_else(|| Error::new(ErrorKind::Internal, "no frame"))?;
                let mut canvas = Canvas::receive(section, byte_length(frame.size))?;
                canvas.bytes().copy_from_slice(&frame.bytes);
                self.answer(id, Ok(()))?;
            }
            MediaCommand::Preview { ms, size, section } => {
                limits::check_image_size(size[0], size[1])?;
                let canvas = Canvas::receive(section, byte_length(size))?;
                let film = self.file.as_ref().filter(|file| file.has_video);
                let (Some(film), Some((previews, _))) = (film, &mut self.previews) else {
                    return Err(Error::new(ErrorKind::Unsupported, "there is no picture"));
                };
                previews.show(Wanted {
                    id,
                    film: film.film.clone(),
                    ms,
                    size,
                    canvas,
                })?;
            }
            MediaCommand::PreviewEnd => {
                if let Some((previews, _)) = &self.previews {
                    previews.end();
                }
                self.answer(id, Ok(()))?;
            }
            // `run` ends before.
            MediaCommand::Quit => {}
        }
        Ok(())
    }

    fn at_end(&self) -> bool {
        self.mpv.flag("eof-reached").unwrap_or_default()
    }

    fn react(&mut self, event: Event) -> io::Result<()> {
        match event {
            Event::Answer(QUIET, Some(error)) => trace::failure("mpv_command_failed", &error),
            Event::Answer(QUIET, None) => {}
            Event::Answer(id, _) if self.answered.contains(&id) => {
                self.answered.retain(|answered| *answered != id);
            }
            Event::Answer(id, error) => {
                if self.framing == Some(id) {
                    self.framing = None;
                }
                let is_load = self.loading == Some(id);
                let is_jump = self.jumping.is_some_and(|jump| jump.id == id);
                match error {
                    // The file is open, or the point is reached, some time later.
                    None if is_load => {}
                    None if is_jump => self.advance(Step::Asked, Step::Accepted),
                    error => {
                        if is_load {
                            self.loading = None;
                        }
                        if is_jump {
                            self.jumping = None;
                        }
                        self.answer(id, error.map_or(Ok(()), Err))?;
                    }
                }
                let chosen = self.choosing.iter().position(|(chosen, _)| *chosen == id);
                if let Some(place) = chosen {
                    let (_, wants_sound) = self.choosing.remove(place);
                    self.say_tracks(true, wants_sound)?;
                }
            }
            Event::Shot(id, shot) => {
                self.framing = None;
                let size = shot.map(|shot| self.frame.insert(shot).size);
                self.answer_with(id, size.map(Some))?;
            }
            Event::Loaded => self.loaded()?,
            Event::Redirected => {
                let _ = self.mpv.command(QUIET, &["stop"]);
                self.fail(Error::new(ErrorKind::Unsupported, "it is a list of files"))?;
            }
            Event::Ended(Some(error)) => self.fail(error)?,
            // The file before this one.
            Event::Ended(None) => {}
            Event::Seeking => self.advance(Step::Accepted, Step::Moving),
            Event::Restarted => {
                // Any other is of the opening of the file, or of the jump before this one.
                if self.jumping.is_some_and(|jump| jump.step == Step::Moving) {
                    // mpv says this before the new position, and what it said last can be of before the jump.
                    if let Some(file) = &mut self.file {
                        file.position = self.mpv.number("time-pos").map(milliseconds);
                    }
                    self.arrive()?;
                }
                self.started()?;
            }
            Event::Changed(PAUSE, Value::Flag(paused)) => {
                self.state.paused = paused;
                self.say_state()?;
            }
            Event::Changed(BUFFERING, value) => {
                self.state.buffering = value == Value::Flag(true);
                self.say_state()?;
            }
            Event::Changed(END, value) => self.ended(value == Value::Flag(true))?,
            Event::Changed(POSITION, Value::Number(position)) => {
                if let Some(file) = &mut self.file {
                    file.position = Some(milliseconds(position));
                }
            }
            Event::Changed(TRACKS, _) => self.say_tracks(false, false)?,
            Event::Log {
                prefix,
                level,
                text,
            } => {
                if is_fault(&prefix, &level, &text) {
                    self.has_faults = true;
                }
                trace::failure("mpv_log", &format!("[{prefix}] {level}: {text}"));
            }
            Event::Changed(..) | Event::Nothing | Event::Shutdown | Event::Other => {}
        }
        Ok(())
    }

    fn loaded(&mut self) -> io::Result<()> {
        trace::event("loaded");
        let mut info = info(self.mpv);
        if !self.wants_video {
            info.video = None;
        }
        let format = self.mpv.text("file-format").unwrap_or_default();
        let is_mpeg = format == "mpegts" || format == "mpeg";
        let earlier = if is_mpeg { EARLIER } else { "0" };
        if let Err(error) = self
            .mpv
            .command(QUIET, &["set", "hr-seek-demuxer-offset", earlier])
        {
            trace::failure("mpv_command_failed", &error);
        }
        let has_video = info.video.is_some();
        let own = info.tracks.iter().filter(|track| !track.external);
        let has_sound = own.clone().any(|track| track.kind == TrackKind::Audio);
        let has_more = own.count() > usize::from(has_video) + usize::from(has_sound);
        info.tracks.retain(can_be_played);
        // Several names of the same format come together.
        let is_exact = has_video || format.split(',').any(|name| EXACT_SONGS.contains(&name));
        self.file = Some(OpenFile {
            film: Film {
                path: self.mpv.text("path").unwrap_or_default(),
                is_mpeg,
                rotation: info.video.map_or(0, |video| video.rotation),
            },
            tracks: info.tracks.clone(),
            is_mpeg,
            is_exact,
            duration_ms: info.duration_ms,
            has_video,
            has_sound,
            has_more,
            started: false,
            said: None,
            position: None,
        });
        self.state.ended = false;
        self.said = None;
        self.say(&MediaEvent::Loaded(info))?;
        if let Some(id) = self.loading.take() {
            self.answer(id, Ok(()))?;
        }
        self.say_state()
    }

    /// Says the tracks if they have changed, or also if they have not when somebody has `chosen` one: whoever did
    /// expects it to be the one that is played, and it may not be. mpv tells of them also while it opens a file, whose tracks
    /// are said when it is open.
    fn say_tracks(&mut self, chosen: bool, wants_sound: bool) -> io::Result<()> {
        let Some(file) = &mut self.file else {
            return Ok(());
        };
        let mut tracks = info(self.mpv).tracks;
        tracks.retain(can_be_played);
        // Between two files there are none.
        if tracks.is_empty() || (!chosen && tracks == file.tracks) {
            return Ok(());
        }
        // Nobody asks for none, so if none is left, the one that was chosen has no decoder.
        let has_sound = |tracks: &[Track]| {
            let mut tracks = tracks.iter();
            tracks.any(|track| track.kind == TrackKind::Audio && track.selected)
        };
        let expects_sound = wants_sound || has_sound(&file.tracks);
        let is_silent = file.started && expects_sound && !has_sound(&tracks);
        file.tracks.clone_from(&tracks);
        self.say(&MediaEvent::Tracks { tracks })?;
        if is_silent {
            self.say(&MediaEvent::Warning {
                sound_unsupported: true,
            })?;
        }
        Ok(())
    }

    /// The first picture is out. From here on it is known which tracks mpv could decode.
    fn started(&mut self) -> io::Result<()> {
        let Some(file) = &mut self.file else {
            return Ok(());
        };
        if file.started {
            return Ok(());
        }
        file.started = true;
        self.driver = None;
        let (has_video, has_sound) = (file.has_video, file.has_sound);
        let is_off = |name| self.mpv.text(name).is_none_or(|track| track == "no");
        if has_video && self.mpv.text("vo").is_some() && is_off("vid") {
            return self.fail(Error::new(
                ErrorKind::Unsupported,
                "its picture has no decoder",
            ));
        }
        if has_video && !self.mpv.flag("vo-configured").unwrap_or_default() {
            return self.fail(Error::new(ErrorKind::Damaged, "it has no picture"));
        }
        if has_video {
            trace::event("first_frame");
            self.say(&MediaEvent::FirstFrame)?;
        }
        if !has_video {
            if is_off("aid") {
                return self.fail(Error::new(
                    ErrorKind::Unsupported,
                    "its sound has no decoder",
                ));
            }
            trace::event("audio_started");
            return Ok(());
        }
        if has_sound && is_off("aid") {
            self.say(&MediaEvent::Warning {
                sound_unsupported: true,
            })?;
        }
        Ok(())
    }

    /// Playback has reached the end, or has left it.
    fn ended(&mut self, ended: bool) -> io::Result<()> {
        let Some(file) = &mut self.file else {
            return Ok(());
        };
        if ended {
            let dropped = ["frame-drop-count", "decoder-frame-drop-count"]
                .iter()
                .filter_map(|name| u64::try_from(self.mpv.integer(name)?).ok())
                .sum();
            trace::count("frames_dropped", dropped);
            let ms = self
                .mpv
                .number("time-pos")
                .map(milliseconds)
                .or(file.position)
                .or(file.said.map(|(ms, _)| ms))
                .unwrap_or_default();
            file.position = Some(ms);
            self.arrive()?;
            let is_cut = self.file.as_ref().is_some_and(|file| {
                let is_short = |duration| ms + MISSING_MS < duration;
                // A track that is not played, such as the subtitles, can be what lasts longer.
                file.is_exact
                    && file.duration_ms.is_some_and(is_short)
                    && (self.has_faults || !file.has_more)
                    || self.length_before_cut().is_some_and(is_short)
            });
            if is_cut {
                self.say(&MediaEvent::Stopped {
                    ms,
                    kind: ErrorKind::Damaged,
                })?;
            }
            self.state.ended = !is_cut;
        } else {
            self.state.ended = false;
        }
        self.say_state()
    }

    /// How long the file was, if it says itself that a part of it is missing.
    fn length_before_cut(&self) -> Option<u64> {
        let path = self.mpv.text("path")?;
        length::of_cut_file(Path::new(&path))
            .inspect_err(|error| trace::failure("length_failed", error))
            .ok()?
    }

    /// The file cannot be opened, or mpv has closed it because of an error.
    fn fail(&mut self, error: Error) -> io::Result<()> {
        if let Some(id) = self.loading.take() {
            return self.answer(id, Err(error));
        }
        trace::failure("playback_failed", &error);
        let Some(file) = self.file.take() else {
            return Ok(());
        };
        self.arrive()?;
        self.say(&MediaEvent::Stopped {
            ms: file
                .position
                .or(file.said.map(|(ms, _)| ms))
                .unwrap_or_default(),
            kind: error.kind,
        })?;
        if file.started && file.has_video {
            // There is nothing left to play nor to look at. The end of this process says it.
            return Err(io::Error::other(error));
        }
        Ok(())
    }

    /// The point that was asked for is on screen, or will not be.
    fn arrive(&mut self) -> io::Result<()> {
        match self.jumping.take() {
            Some(jump) => {
                if jump.step == Step::Asked {
                    self.answered.push(jump.id);
                }
                self.answer(jump.id, Ok(()))
            }
            None => Ok(()),
        }
    }

    fn advance(&mut self, from: Step, to: Step) {
        if let Some(jump) = &mut self.jumping
            && jump.step == from
        {
            jump.step = to;
        }
    }

    fn say_position(&mut self) -> io::Result<()> {
        // Until it arrives, mpv may still say where it was.
        if self.jumping.is_some() {
            return Ok(());
        }
        let Some(file) = &mut self.file else {
            return Ok(());
        };
        let is_time = file.said.is_none_or(|(_, at)| at.elapsed() >= TIME_STEP);
        if is_time && let Some(ms) = file.position.take() {
            let is_new = file.said.is_none_or(|(said, _)| said != ms);
            file.said = Some((ms, Instant::now()));
            if is_new {
                return self.say(&MediaEvent::Time { ms });
            }
        }
        Ok(())
    }

    fn say_state(&mut self) -> io::Result<()> {
        // mpv pauses by itself at the end, and may say it a little later.
        let state = PlayState {
            paused: self.state.paused || self.state.ended,
            ..self.state
        };
        if self.file.is_none() || self.said == Some(state) {
            return Ok(());
        }
        self.said = Some(state);
        self.say(&MediaEvent::State(state))
    }

    fn say(&mut self, event: &MediaEvent) -> io::Result<()> {
        write_message(&mut self.output, event)
    }

    fn answer(&mut self, id: u64, result: Result<(), Error>) -> io::Result<()> {
        self.answer_with(id, result.map(|()| None))
    }

    /// `size` is that of a picture, if it was asked for one.
    fn answer_with(&mut self, id: u64, size: Result<Option<Size>, Error>) -> io::Result<()> {
        let outcome = Outcome::from(size.map(|size| MediaDone { size }));
        write_message(&mut self.output, &Reply { id, outcome })
    }
}

/// The file as mpv takes it, if it is one and can be read.
fn readable(path: PathBuf) -> Result<String, Error> {
    // For mpv, an address is a file as well.
    if !path.is_absolute() {
        return Err(Error::new(ErrorKind::Internal, "it is not a file"));
    }
    // mpv does not say why a file cannot be read, and it would open a device.
    file::open(&path)?;
    path.into_os_string().into_string().map_err(|_| {
        let detail = "mpv cannot open a name that is not Unicode";
        Error::new(ErrorKind::Internal, detail)
    })
}

fn track_number(track: Option<i64>) -> String {
    track.map_or_else(|| "no".to_owned(), |track| track.to_string())
}

/// Whether what mpv says in its log means that the file is damaged.
fn is_fault(prefix: &str, level: &str, text: &str) -> bool {
    DEMUXERS.contains(&prefix)
        && (level != "warn" || FAULTS.iter().any(|fault| text.contains(fault)))
}

/// A jump to another point that was asked for.
#[derive(Clone, Copy)]
struct Jump {
    /// The number of the command.
    id: u64,
    /// Until when it is waited for.
    until: Instant,
    step: Step,
}

/// What mpv has said of a jump, in this order. Then it says that it plays again.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Asked,
    Accepted,
    Moving,
}

/// How long nothing has to be done if mpv says nothing.
fn patience(file: Option<&OpenFile>, jumping: Option<Jump>) -> Duration {
    let next = match (jumping, file) {
        // Until it arrives, no position is said.
        (Some(jump), _) => Some(jump.until),
        (None, Some(file)) if file.position.is_some() => file.said.map(|(_, at)| at + TIME_STEP),
        _ => None,
    };
    next.map_or(Duration::from_secs(60), |moment| {
        moment.saturating_duration_since(Instant::now())
    })
}

fn can_be_played(track: &Track) -> bool {
    track.codec.as_deref() != Some(TELETEXT)
}

/// What mpv knows about the file that it has just opened.
fn info(mpv: &Mpv) -> MediaInfo {
    let mut info = MediaInfo {
        duration_ms: mpv
            .number("duration")
            .filter(|duration| *duration > 0.0)
            .map(milliseconds),
        ..MediaInfo::default()
    };
    // So that a false file does not fill the message.
    let count = mpv.integer("track-list/count").unwrap_or_default();
    let count = count.min(limits::TRACKS as i64);
    for index in 0..count {
        let name = |field: &str| format!("track-list/{index}/{field}");
        let text = |field| {
            let text = mpv.text(&name(field))?;
            Some(text.chars().take(limits::TRACK_LETTERS).collect())
                .filter(|text: &String| !text.is_empty())
        };
        let positive = |field| {
            let number = mpv.integer(&name(field))?;
            u32::try_from(number).ok().filter(|number| *number > 0)
        };
        let kind = match mpv.text(&name("type")).as_deref() {
            Some("video") => TrackKind::Video,
            Some("audio") => TrackKind::Audio,
            Some("sub") => TrackKind::Subtitle,
            _ => continue,
        };
        // The cover of a song is not a video.
        let is_picture = mpv.flag(&name("albumart")).unwrap_or_default();
        if kind == TrackKind::Video && is_picture {
            continue;
        }
        if kind == TrackKind::Video && info.video.is_none() {
            info.video = Some(VideoInfo {
                width: positive("demux-w").unwrap_or_default(),
                height: positive("demux-h").unwrap_or_default(),
                rotation: positive("demux-rotation").unwrap_or_default() % 360,
                fps: mpv.number(&name("demux-fps")).filter(|fps| *fps > 0.0),
            });
        }
        info.tracks.push(Track {
            id: mpv.integer(&name("id")).unwrap_or_default(),
            kind,
            language: text("lang"),
            title: text("title"),
            codec: text("codec"),
            channels: positive("demux-channel-count"),
            external: mpv.flag(&name("external")).unwrap_or_default(),
            selected: mpv.flag(&name("selected")).unwrap_or_default(),
        });
    }
    info
}

fn milliseconds(seconds: f64) -> u64 {
    (seconds.max(0.0) * 1000.0).round() as u64
}

pub fn seconds(milliseconds: u64) -> String {
    format!("{}.{:03}", milliseconds / 1000, milliseconds % 1000)
}

fn flag(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

#[cfg(test)]
mod picture_tests;
#[cfg(test)]
mod track_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_go_to_mpv_and_back_without_losing_milliseconds() {
        for ms in [0, 5, 1_000, 61_040, 7_199_999] {
            assert_eq!(milliseconds(seconds(ms).parse().unwrap()), ms);
        }
        assert_eq!(seconds(61_040), "61.040");
        assert_eq!(milliseconds(-0.02), 0);
    }

    #[test]
    fn a_position_that_waits_for_a_jump_does_not_keep_the_processor_busy() {
        let now = Instant::now();
        let file = OpenFile {
            film: Film {
                path: String::new(),
                is_mpeg: false,
                rotation: 0,
            },
            tracks: Vec::new(),
            is_mpeg: false,
            is_exact: true,
            duration_ms: None,
            has_video: true,
            has_sound: true,
            has_more: false,
            started: true,
            said: Some((1_000, now - Duration::from_secs(1))),
            position: Some(1_040),
        };
        assert_eq!(patience(Some(&file), None), Duration::ZERO);
        let jump = Jump {
            id: 7,
            until: now + JUMP_LIMIT,
            step: Step::Asked,
        };
        let wait = patience(Some(&file), Some(jump));
        assert!(wait > Duration::from_secs(1), "{wait:?}");
        assert_eq!(patience(None, None), Duration::from_secs(60));
    }

    #[test]
    fn only_what_is_wrong_in_the_file_is_a_fault() {
        let cut = "mkv metadata beyond end of file - incomplete file?";
        assert!(is_fault("mkv", "warn", cut));
        assert!(is_fault(
            "ffmpeg/demuxer",
            "error",
            "mov: stream 1, offset 0x87e02"
        ));
        let full = "Too many packets in the demuxer packet queues:";
        assert!(!is_fault("mkv", "warn", full));
        assert!(!is_fault(
            "ffmpeg/video",
            "error",
            "h264: Invalid NAL unit size"
        ));
    }

    /// Needs the libmpv of `cargo xtask fetch-native`.
    #[test]
    fn both_lists_of_what_ffmpeg_may_open_arrive() {
        let library =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../native/cache/mpv/libmpv-2.dll");
        let library = std::path::absolute(library).unwrap();
        let options = lavf_options();
        let mpv = Mpv::new(&library, &[("demuxer-lavf-o", &options)]).unwrap();
        // mpv writes them back without quotes.
        assert_eq!(
            mpv.text("demuxer-lavf-o").unwrap(),
            options.replace('"', "")
        );
        // And without them, it does not take the demuxers for one list.
        let unquoted = options.replace('"', "");
        assert!(Mpv::new(&library, &[("demuxer-lavf-o", &unquoted)]).is_err());
    }

    #[test]
    fn without_mpv_every_command_has_an_answer() {
        let (sender, commands) = mpsc::channel();
        for id in [1, 2] {
            let command = MediaCommand::Play;
            sender.send(Request { id, command }).unwrap();
        }
        drop(sender);
        let mut output = Vec::new();
        let error = Error::new(ErrorKind::Internal, "a test");
        refuse(&error, &commands, &mut output).unwrap();
        let answers = String::from_utf8(output).unwrap();
        assert_eq!(answers.lines().count(), 2);
        assert!(
            answers
                .lines()
                .all(|line| line.contains(r#""kind":"internal""#))
        );
    }
}
