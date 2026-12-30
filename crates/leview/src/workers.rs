//! The UI side of the workers: starts them, asks them for pictures and survives their crashes
//! (architecture, section 5.3).
//!
//! It depends on no other module, so that `tests/worker.rs` can use it with real workers.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, PipeReader, PipeWriter, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use std::{fmt, mem, thread};

use futures_channel::{mpsc as stream, oneshot};
use leview_core::facts::PhotoFacts;
use leview_core::formats::{self, Family, FormatInfo, HEAD_BYTES};
use leview_core::ipc::{
    Done, ExportMetadata, FRAME_SLOTS, FrameInfo, ImageCommand, ImageEvent, ImageInfo, PREFETCHED,
    Reply, Request, SongInfo, read_line, write_message,
};
use leview_core::limits::{IMAGE_WORKER_BYTES, check_file_size, check_image_size};
use leview_core::picture::{self, Size};
use leview_core::text::cleaned;
use leview_core::{Error, ErrorKind, trace};
use leview_win::file::{self, FileId};
use leview_win::process::{Confinement, Pipes, Worker};
use leview_win::sandbox::Sandbox;
use leview_win::shm::{Lent, Section};
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// Processor time without an answer after which a worker is taken as lost in a broken file. The largest
/// pictures need much less, and waiting for a slow disk does not count.
pub const PATIENCE: Duration = Duration::from_secs(60);
/// How often that time is looked at.
pub const WATCH: Duration = Duration::from_secs(1);
/// How long a file waits for what nobody needs any more. Starting another worker takes about the same.
const GRACE: Duration = Duration::from_millis(250);
/// How often that is looked at.
const HURRY: Duration = Duration::from_millis(50);

/// How long a process that has nothing of use waits for another request. The tags of the next song may be needed
/// in some minutes, and until then it only takes memory.
const IDLE: Duration = Duration::from_secs(30);

/// How long a spare waits before it starts its process, so that it takes nothing from the image that is being opened.
const SPARE_PAUSE: Duration = Duration::from_secs(1);
/// The longest wait before another process, when those of a spare keep ending.
const LONGEST_SPARE_PAUSE: Duration = Duration::from_secs(600);

/// How long a spare waits for its next process, after having started so many. Each wait is twice the one before.
fn spare_pause(started: u32) -> Duration {
    let times = 1_u32.checked_shl(started).unwrap_or(u32::MAX);
    SPARE_PAUSE.saturating_mul(times).min(LONGEST_SPARE_PAUSE)
}

/// Something that arrives later, or never if nobody can give it any more.
pub type Pending<T> = oneshot::Receiver<Result<T, Error>>;

/// Pixels for the screen: blue, green, red and alpha, without space between rows.
pub struct Pixels {
    pub size: Size,
    /// With their edges repeated around them, one pixel wide. When a picture is stretched, the graphics card
    /// mixes each pixel with the next one, which at the edge would be one of another picture. It is done here
    /// because the UI thread has no time for it.
    pub bytes: Vec<u8>,
}

impl Pixels {
    /// The size of what is in `bytes`.
    pub fn whole_size(&self) -> Size {
        self.size.map(|side| side + 2)
    }
}

/// The whole picture of a file with its own size, for other programs: blue, green, red and alpha.
pub struct Whole {
    pub size: Size,
    /// Without space between rows, and without anything around it.
    pub bytes: Vec<u8>,
}

impl fmt::Debug for Whole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Whole({:?})", self.size)
    }
}

/// The same, in memory that another process can read. This one does not look at it, except for one that it keeps.
pub struct Picture {
    pub size: Size,
    /// Whether something can be seen through it.
    pub has_alpha: bool,
    pub section: Section,
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Picture({:?})", self.size)
    }
}

impl Picture {
    /// The same picture in memory that no worker has written, which this process can look at while it is edited.
    pub fn keep(self) -> Result<(Self, Lent), Error> {
        let (section, view) = self.section.keep(self.size)?;
        Ok((Self { section, ..self }, view))
    }
}

/// A picture that the worker has open, already drawn to fit the stage.
pub struct Opened {
    pub info: ImageInfo,
    pub pixels: Pixels,
    /// Which file it was, so that nobody writes over another one.
    pub file: FileId,
}

/// What a song says about itself, and its cover if it was asked for and has one.
pub struct Song {
    pub info: SongInfo,
    pub cover: Option<Pixels>,
}

/// A picture of an animation. While it exists, the worker does not write in its place.
pub struct Frame {
    pub pixels: Pixels,
    pub delay: Duration,
    /// Its number in the file.
    pub index: u32,
    _place: Option<Place>,
    #[cfg(test)]
    gone: Option<oneshot::Sender<()>>,
}

#[cfg(test)]
impl Frame {
    /// One that comes from no worker.
    pub fn free(pixels: Pixels, delay: Duration) -> Self {
        Self {
            pixels,
            delay,
            index: 0,
            _place: None,
            gone: None,
        }
    }

    /// `gone` closes with the frame.
    pub fn tell_when_gone(&mut self, gone: oneshot::Sender<()>) {
        self.gone = Some(gone);
    }
}

/// The section of a frame, which goes back to the worker with this value.
struct Place {
    animation: u64,
    slot: usize,
    events: Sender<Event>,
}

impl Drop for Place {
    fn drop(&mut self) {
        // Without a thread there is no worker that waits for it.
        let _ = self.events.send(Event::Release {
            animation: self.animation,
            slot: self.slot,
        });
    }
}

/// The frames of an animation, until it ends or its worker does.
pub type Frames = stream::UnboundedReceiver<Frame>;

enum Job {
    Open {
        path: PathBuf,
        fit: Size,
        reply: oneshot::Sender<Result<Opened, Error>>,
    },
    Render {
        region: [u32; 4],
        out: Size,
        reply: oneshot::Sender<Result<Pixels, Error>>,
    },
    Whole {
        reply: oneshot::Sender<Result<Whole, Error>>,
    },
    Picture {
        frame: Option<u32>,
        reply: oneshot::Sender<Result<Picture, Error>>,
    },
    ExportMetadata {
        size: Size,
        hides: bool,
        reply: oneshot::Sender<Result<ExportMetadata, Error>>,
    },
    Animate {
        fit: Size,
        frames: stream::UnboundedSender<Frame>,
    },
    Close,
    Song {
        path: PathBuf,
        /// Without a size, the cover is not needed.
        fit: Option<Size>,
        reply: oneshot::Sender<Result<Song, Error>>,
    },
    Metadata {
        path: PathBuf,
        reply: oneshot::Sender<Result<PhotoFacts, Error>>,
    },
}

enum Event {
    Job(Job),
    /// Files to have ready, the most likely one first, instead of those that were asked for before.
    Prefetch(Vec<PathBuf>, Size),
    /// Nobody uses that frame any more.
    Release {
        animation: u64,
        slot: usize,
    },
    /// What the process with this number writes: a line, or nothing if it has closed.
    Said(u32, Option<Vec<u8>>),
    /// The window has closed.
    Quit,
}

/// The image worker of a window. Dropping it ends the process, whatever it is doing.
pub struct ImageWorker {
    events: Sender<Event>,
}

impl ImageWorker {
    /// Starts `program` as an image worker in that sandbox. It waits for nothing: errors come with the first request.
    pub fn start(program: PathBuf, sandbox: Sandbox) -> Self {
        Self::supervised(program, sandbox, None)
    }

    /// The same for one that waits, for as long as it takes, for its first request. Its process starts a moment later, and
    /// another one takes its place if it ends. If there is none when the request comes, one starts for it.
    pub fn spare(program: PathBuf, sandbox: Sandbox) -> Self {
        Self::supervised(program, sandbox, Some(0))
    }

    fn supervised(program: PathBuf, sandbox: Sandbox, spare: Option<u32>) -> Self {
        let (events, received) = mpsc::channel();
        let supervisor = Supervisor {
            program,
            sandbox,
            events: events.clone(),
            received,
            waiting: VecDeque::new(),
            likely: VecDeque::new(),
            process: None,
            prefetched: VecDeque::new(),
            animation: None,
            last_id: 0,
            file: None,
            stamp: None,
            spare,
        };
        // If there is no thread, every request ends without an answer, which is an error.
        let _ = thread::Builder::new()
            .name("image worker".to_owned())
            .spawn(move || supervisor.run());
        Self { events }
    }

    /// Opens a file, drawn whole to fit a stage of that many real pixels.
    pub fn open(&self, path: PathBuf, fit: Size) -> Pending<Opened> {
        let (reply, pending) = oneshot::channel();
        self.ask(Job::Open { path, fit, reply });
        pending
    }

    /// Draws a part of the open file (left, top, width and height in the upright picture) with another
    /// size.
    pub fn render(&self, region: [u32; 4], out: Size) -> Pending<Pixels> {
        let (reply, pending) = oneshot::channel();
        self.ask(Job::Render { region, out, reply });
        pending
    }

    /// The whole picture of the open file, or the first one if it moves.
    pub fn whole(&self) -> Pending<Whole> {
        let (reply, pending) = oneshot::channel();
        self.ask(Job::Whole { reply });
        pending
    }

    /// The whole picture of the open file, or that frame if it moves, for a worker that saves it.
    pub fn picture(&self, frame: Option<u32>) -> Pending<Picture> {
        let (reply, pending) = oneshot::channel();
        self.ask(Job::Picture { frame, reply });
        pending
    }

    /// What goes with the open file in one that is saved from it with that size.
    pub fn export_metadata(&self, size: Size, hides: bool) -> Pending<ExportMetadata> {
        let (reply, pending) = oneshot::channel();
        self.ask(Job::ExportMetadata { size, hides, reply });
        pending
    }

    /// Prepares files that may be opened next, drawn to fit that stage, when there is nothing else to do.
    pub fn prefetch(&self, paths: Vec<PathBuf>, fit: Size) {
        let _ = self.events.send(Event::Prefetch(paths, fit));
    }

    /// Plays the open file from its first frame, until another one is opened.
    pub fn animate(&self, fit: Size) -> Frames {
        let (frames, receiver) = stream::unbounded();
        self.ask(Job::Animate { fit, frames });
        receiver
    }

    /// Reads the tags of a song and, with a size, its cover drawn to fit it. The open file stays.
    pub fn song(&self, path: PathBuf, fit: Option<Size>) -> Pending<Song> {
        let (reply, pending) = oneshot::channel();
        self.ask(Job::Song { path, fit, reply });
        pending
    }

    /// Reads what an image says about itself besides its pixels. The open file stays.
    pub fn metadata(&self, path: PathBuf) -> Pending<PhotoFacts> {
        let (reply, pending) = oneshot::channel();
        self.ask(Job::Metadata { path, reply });
        pending
    }

    /// Forgets the open file, whose picture may be large. Those that were prepared stay.
    pub fn close(&self) {
        self.ask(Job::Close);
    }

    fn ask(&self, job: Job) {
        // Without a thread, the job is lost and its answer with it.
        let _ = self.events.send(Event::Job(job));
    }
}

impl Drop for ImageWorker {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Quit);
    }
}

/// What waits, ready, for the next image. There is one at most.
pub struct Spare<T = ImageWorker> {
    make: Box<dyn Fn() -> T + Send + Sync>,
    /// Nothing while it is not wanted.
    kept: Mutex<Option<T>>,
}

impl<T> Spare<T> {
    /// `make` is called while others wait, so it has to be quick.
    pub fn new(make: impl Fn() -> T + Send + Sync + 'static) -> Self {
        Self {
            make: Box::new(make),
            kept: Mutex::default(),
        }
    }

    /// Has one from now on, or none.
    pub fn keep(&self, is_wanted: bool) {
        let mut kept = self.lock();
        if !is_wanted {
            *kept = None;
        } else if kept.is_none() {
            *kept = Some((self.make)());
        }
    }

    /// Gives the one that waits, if it is wanted, and leaves another one in its place.
    pub fn take(&self) -> Option<T> {
        let mut kept = self.lock();
        let kept = kept.as_mut()?;
        Some(mem::replace(kept, (self.make)()))
    }

    #[cfg(test)]
    pub fn is_kept(&self) -> bool {
        self.lock().is_some()
    }

    fn lock(&self) -> MutexGuard<'_, Option<T>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The thread that owns the process. It answers one request at a time, in order.
struct Supervisor {
    program: PathBuf,
    sandbox: Sandbox,
    events: Sender<Event>,
    received: Receiver<Event>,
    /// Requests that arrived while another was in progress.
    waiting: VecDeque<Job>,
    /// Files to prefetch when nothing waits.
    likely: VecDeque<(PathBuf, Size)>,
    process: Option<Process>,
    /// What the process has prefetched, the oldest one first.
    prefetched: VecDeque<Prefetched>,
    animation: Option<Animation>,
    last_id: u64,
    /// The file that was asked for last.
    file: Option<PathBuf>,
    /// How it was when its picture was given to whoever asked.
    stamp: Option<Stamp>,
    /// How many processes it has started while it waits for its first request, if it is a spare.
    spare: Option<u32>,
}

struct Prefetched {
    key: u64,
    path: PathBuf,
    fit: Size,
    stamp: Stamp,
}

/// What changes in a file when another program writes in it.
type Stamp = (u64, Option<SystemTime>);

struct Animation {
    id: u64,
    size: Size,
    sections: [Section; FRAME_SLOTS],
    frames: stream::UnboundedSender<Frame>,
    /// Processor time of the worker when it gave the last frame.
    at: Duration,
}

/// A line of the worker.
#[derive(Deserialize)]
#[serde(untagged)]
enum Message<T> {
    Event(ImageEvent),
    Reply(Reply<T>),
}

struct Process {
    worker: Worker,
    requests: PipeWriter,
    /// The size of the picture of the current file, if it has the whole of it. A new process has nothing, and
    /// a file that was prefetched is not whole.
    picture: Option<Size>,
    /// Whether something can be seen through it.
    has_alpha: bool,
}

/// Why there is no answer.
enum Failure {
    /// The worker says so, or the request makes no sense.
    Error(Error),
    /// Another file waits and nobody needs this any more.
    Needless,
    /// The window has closed.
    Quit,
}

impl<E: Into<Error>> From<E> for Failure {
    fn from(error: E) -> Self {
        Self::Error(error.into())
    }
}

impl Supervisor {
    fn run(mut self) {
        // So that it is ready when the first request arrives. If it fails, the request tries again.
        if self.spare.is_none()
            && let Err(error) = self.start()
        {
            trace::failure("worker_failed", &error);
        }
        while let Some(job) = self.next_job() {
            let quit = match job {
                // Nobody waits for it any more.
                Job::Open { reply, .. } if reply.is_canceled() => false,
                Job::Render { reply, .. } if reply.is_canceled() => false,
                Job::Whole { reply } if reply.is_canceled() => false,
                Job::Picture { reply, .. } if reply.is_canceled() => false,
                Job::ExportMetadata { reply, .. } if reply.is_canceled() => false,
                Job::Animate { frames, .. } if frames.is_closed() => false,
                Job::Song { reply, .. } if reply.is_canceled() => false,
                Job::Metadata { reply, .. } if reply.is_canceled() => false,
                Job::Open { path, fit, reply } => {
                    // They were for the file before it.
                    self.likely.clear();
                    let result = self.open(path, fit, &|_| reply.is_canceled());
                    answer(reply, result)
                }
                Job::Render { region, out, reply } => {
                    let result = self.render(region, out, &|_| reply.is_canceled());
                    answer(reply, result)
                }
                Job::Whole { reply } => {
                    let result = self.whole(&|_| reply.is_canceled());
                    answer(reply, result)
                }
                Job::Picture { frame, reply } => {
                    let result = self.picture(frame, &|_| reply.is_canceled());
                    answer(reply, result)
                }
                Job::ExportMetadata { size, hides, reply } => {
                    let result = self.export_metadata(size, hides, &|_| reply.is_canceled());
                    answer(reply, result)
                }
                Job::Animate { fit, frames } => {
                    matches!(self.animate(fit, frames), Err(Failure::Quit))
                }
                Job::Close => matches!(self.close(), Err(Failure::Quit)),
                Job::Song { path, fit, reply } => {
                    let result = self.song(&path, fit, &|_| reply.is_canceled());
                    answer(reply, result)
                }
                Job::Metadata { path, reply } => {
                    let result = self.metadata(&path, &|_| reply.is_canceled());
                    answer(reply, result)
                }
            };
            if quit {
                break;
            }
        }
        // The process ends with `self`.
    }

    fn next_job(&mut self) -> Option<Job> {
        if let Some(job) = self.waiting.pop_front() {
            return Some(job);
        }
        loop {
            // What is prefetched would stop an animation: the worker does one thing at a time, and may crash.
            let is_moving = self
                .animation
                .as_ref()
                .is_some_and(|animation| !animation.frames.is_closed());
            let event = if !self.likely.is_empty() && !is_moving {
                match self.received.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => {
                        if matches!(self.prefetch(), Err(Failure::Quit)) {
                            return None;
                        }
                        if let Some(job) = self.waiting.pop_front() {
                            return Some(job);
                        }
                        continue;
                    }
                    event => event.ok()?,
                }
            } else if self.animation.is_some() {
                match self.received.recv_timeout(WATCH) {
                    Err(RecvTimeoutError::Timeout) => {
                        self.watch_animation();
                        continue;
                    }
                    event => event.ok()?,
                }
            } else if let Some(started) = self.spare {
                if self.process.is_some() {
                    self.received.recv().ok()?
                } else {
                    match self.received.recv_timeout(spare_pause(started)) {
                        Err(RecvTimeoutError::Timeout) => {
                            self.start_spare(started);
                            continue;
                        }
                        event => event.ok()?,
                    }
                }
            } else if self.is_idle() {
                match self.received.recv_timeout(IDLE) {
                    Err(RecvTimeoutError::Timeout) => {
                        if let Some(process) = &self.process {
                            trace::count("worker_idle", process.worker.id().into());
                        }
                        self.lose_process();
                        continue;
                    }
                    event => event.ok()?,
                }
            } else {
                self.received.recv().ok()?
            };
            match event {
                Event::Job(job) => {
                    // It is that of a window from now on.
                    self.spare = None;
                    return Some(job);
                }
                Event::Quit => return None,
                Event::Prefetch(paths, fit) => self.like(paths, fit),
                Event::Release { animation, slot } => self.release(animation, slot),
                Event::Said(process, said) if self.is_current(process) => {
                    let event = said.as_deref().map(serde_json::from_slice);
                    match event {
                        Some(Ok(event)) => self.hear(event),
                        // Either it has ended or it is broken.
                        _ => {
                            trace::event(if event.is_some() {
                                "worker_broken"
                            } else {
                                "worker_ended"
                            });
                            self.lose_process();
                        }
                    }
                }
                Event::Said(..) => {}
            }
        }
    }

    fn start_spare(&mut self, started: u32) {
        self.spare = Some(started.saturating_add(1));
        match self.start() {
            Ok(process) => trace::count("spare_started", process.worker.id().into()),
            Err(error) => trace::failure("worker_failed", &error),
        }
    }

    /// Whether there is a process that has nothing that another one would have to read again.
    fn is_idle(&self) -> bool {
        self.process.is_some() && self.file.is_none() && self.prefetched.is_empty()
    }

    fn like(&mut self, paths: Vec<PathBuf>, fit: Size) {
        self.likely = paths.into_iter().map(|path| (path, fit)).collect();
    }

    /// Ends the process, if it has not ended, and forgets what it had.
    fn lose_process(&mut self) {
        self.process = None;
        self.prefetched.clear();
        self.animation = None;
    }

    fn processor_time(&self) -> Duration {
        self.process
            .as_ref()
            .and_then(|process| process.worker.processor_time().ok())
            .unwrap_or_default()
    }

    fn is_current(&self, process: u32) -> bool {
        self.process
            .as_ref()
            .is_some_and(|current| current.worker.id() == process)
    }

    fn start(&mut self) -> Result<&mut Process, Error> {
        let trace = trace::file();
        let confinement = Confinement {
            memory: IMAGE_WORKER_BYTES,
            sandbox: Some(self.sandbox),
            trace: trace.as_ref(),
            is_behind: false,
        };
        let (worker, Pipes { requests, replies }) =
            Worker::start(&self.program, "image", &confinement)?;
        let (process, events) = (worker.id(), self.events.clone());
        listen(replies, move |line| {
            events.send(Event::Said(process, line)).is_ok()
        })?;
        Ok(self.process.insert(Process {
            worker,
            requests,
            picture: None,
            has_alpha: false,
        }))
    }

    /// `is_needless` says whether the answer is no use any more if the file that it is given waits.
    fn open(
        &mut self,
        path: PathBuf,
        fit: Size,
        is_needless: &dyn Fn(&Path) -> bool,
    ) -> Result<Opened, Failure> {
        self.file = Some(path.clone());
        self.stamp = None;
        self.animation = None;
        if let Some(process) = &mut self.process {
            process.picture = None;
        }
        let (file, extension) = open_file(&path)?;
        let stamp = stamp_of(&file)?;
        let id = file::id_of(&file)?;
        self.stamp = Some(stamp);
        let ready = self.use_prefetched(&path, stamp, is_needless)?;
        let (info, pixels) = match ready {
            Some(ready) => ready,
            None => self.read(&file, &extension, fit, is_needless)?,
        };
        Ok(Opened {
            info,
            pixels,
            file: id,
        })
    }

    /// Has the worker read the whole picture of a file.
    fn read(
        &mut self,
        file: &File,
        extension: &str,
        fit: Size,
        is_needless: &dyn Fn(&Path) -> bool,
    ) -> Result<(ImageInfo, Pixels), Failure> {
        let fit = fit.map(|side| side.max(1));
        let section = Section::new(picture::byte_length(fit))?;
        let info = self.request(
            |worker| {
                Ok(ImageCommand::Open {
                    file: worker.give_file(file)?,
                    extension: extension.to_owned(),
                    fit,
                    section: worker.give_section(&section)?,
                })
            },
            is_needless,
        )?;
        let (info, pixels) = self.opened(info, fit, &section)?;
        if let Some(process) = &mut self.process {
            process.picture = Some([info.width, info.height]);
            process.has_alpha = info.has_alpha;
        }
        Ok((info, pixels))
    }

    /// Frees the picture of the open file.
    fn close(&mut self) -> Result<(), Failure> {
        self.animation = None;
        self.file = None;
        self.stamp = None;
        let Some(process) = &mut self.process else {
            return Ok(());
        };
        process.picture = None;
        let closed = self.request(|_| Ok(ImageCommand::Close), &|_| false);
        closed.map(|Done {}| ())
    }

    fn song(
        &mut self,
        path: &Path,
        fit: Option<Size>,
        is_needless: &dyn Fn(&Path) -> bool,
    ) -> Result<Song, Failure> {
        let (file, extension, format) = read_head(path)?;
        if format.family == Family::Image {
            return Err(Error::new(ErrorKind::Unsupported, "it is not a song").into());
        }
        let fit = fit.map(|fit| fit.map(|side| side.max(1)));
        let section = fit
            .map(|fit| Section::new(picture::byte_length(fit)))
            .transpose()?;
        let mut info: SongInfo = self.request(
            |worker| {
                let section = section.as_ref();
                Ok(ImageCommand::Song {
                    file: worker.give_file(&file)?,
                    extension: extension.clone(),
                    fit: fit.unwrap_or([1, 1]),
                    section: section
                        .map(|section| worker.give_section(section))
                        .transpose()?,
                })
            },
            is_needless,
        )?;
        for text in [&mut info.title, &mut info.artist, &mut info.album] {
            // The worker does it too, if it is in order.
            *text = text.take().and_then(|text| cleaned(&text));
        }
        let cover = match (info.cover, fit, section) {
            (Some(size), Some(fit), Some(section)) => {
                let fits = (0..2).all(|side| (1..=fit[side]).contains(&size[side]));
                if !fits {
                    return Err(self.give_up("the reply makes no sense"));
                }
                let bytes = section.copy_bordered(size)?;
                Some(Pixels { size, bytes })
            }
            _ => None,
        };
        Ok(Song { info, cover })
    }

    fn metadata(
        &mut self,
        path: &Path,
        is_needless: &dyn Fn(&Path) -> bool,
    ) -> Result<PhotoFacts, Failure> {
        let (file, _) = open_file(path)?;
        let facts: PhotoFacts = self.request(
            |worker| {
                Ok(ImageCommand::Metadata {
                    file: worker.give_file(&file)?,
                })
            },
            is_needless,
        )?;
        // The worker does it too, if it is in order.
        Ok(facts.checked())
    }

    /// The file as it was prefetched, if it was and has not changed. It may have been for another stage.
    fn use_prefetched(
        &mut self,
        path: &Path,
        current: Stamp,
        is_needless: &dyn Fn(&Path) -> bool,
    ) -> Result<Option<(ImageInfo, Pixels)>, Failure> {
        let place = self.prefetched.iter().position(|file| file.path == path);
        let Some(Prefetched {
            key, fit, stamp, ..
        }) = place.and_then(|place| self.prefetched.remove(place))
        else {
            return Ok(None);
        };
        if stamp != current {
            return Ok(None);
        }
        let section = Section::new(picture::byte_length(fit))?;
        let info = self.request(
            |worker| {
                Ok(ImageCommand::UsePrefetched {
                    key,
                    section: worker.give_section(&section)?,
                })
            },
            is_needless,
        );
        match info {
            Ok(info) => self.opened(info, fit, &section).map(Some),
            // Its process may have ended. The file is still there.
            Err(Failure::Error(_)) => Ok(None),
            Err(failure) => Err(failure),
        }
    }

    /// Takes the picture of a file that the worker has just opened.
    fn opened(
        &mut self,
        info: ImageInfo,
        fit: Size,
        section: &Section,
    ) -> Result<(ImageInfo, Pixels), Failure> {
        // A worker could be saying anything: the size of what is copied is worked out here.
        let size = picture::fitted([info.width, info.height], fit);
        if check_image_size(info.width, info.height).is_err() || info.rendered != size {
            return Err(self.give_up("the reply makes no sense"));
        }
        let bytes = section.copy_bordered(size)?;
        Ok((info, Pixels { size, bytes }))
    }

    /// Gives the file that was opened last to a worker that does not have the whole of it, because it was
    /// prefetched or because the one that had it crashed.
    fn open_again(&mut self, is_needless: &dyn Fn(&Path) -> bool) -> Result<(), Failure> {
        let has_file = self
            .process
            .as_ref()
            .is_some_and(|process| process.picture.is_some());
        if !has_file {
            let path = self
                .file
                .as_ref()
                .ok_or_else(|| Error::new(ErrorKind::Internal, "no file is open"))?;
            let (file, extension) = open_file(path)?;
            if self.stamp != Some(stamp_of(&file)?) {
                // Another program has written in it. What is on screen must not be mixed with the new picture.
                return Err(Error::new(ErrorKind::Damaged, "the file has changed").into());
            }
            self.read(&file, &extension, [1, 1], is_needless)?;
        }
        Ok(())
    }

    fn render(
        &mut self,
        region: [u32; 4],
        out: Size,
        is_needless: &dyn Fn(&Path) -> bool,
    ) -> Result<Pixels, Failure> {
        self.open_again(is_needless)?;
        let section = self.draw(region, out, is_needless)?;
        Ok(Pixels {
            size: out,
            bytes: section.copy_bordered(out)?,
        })
    }

    fn whole(&mut self, is_needless: &dyn Fn(&Path) -> bool) -> Result<Whole, Failure> {
        let Picture { size, section, .. } = self.picture(None, is_needless)?;
        let bytes = section
            .copy(size)
            .map_err(|error| Error::new(ErrorKind::TooLarge, error))?;
        Ok(Whole { size, bytes })
    }

    fn picture(
        &mut self,
        frame: Option<u32>,
        is_needless: &dyn Fn(&Path) -> bool,
    ) -> Result<Picture, Failure> {
        self.open_again(is_needless)?;
        let size = self.process.as_ref().and_then(|process| process.picture);
        let size = size.ok_or_else(|| Error::new(ErrorKind::Internal, "no picture is open"))?;
        let Some(index) = frame else {
            let section = self.draw([0, 0, size[0], size[1]], size, is_needless)?;
            let has_alpha = self
                .process
                .as_ref()
                .is_some_and(|process| process.has_alpha);
            return Ok(Picture {
                size,
                has_alpha,
                section,
            });
        };
        let section = Section::new(picture::byte_length(size))?;
        let FrameInfo { has_alpha } = self.request(
            |worker| {
                Ok(ImageCommand::Frame {
                    index,
                    section: worker.give_section(&section)?,
                })
            },
            is_needless,
        )?;
        Ok(Picture {
            size,
            has_alpha,
            section,
        })
    }

    fn export_metadata(
        &mut self,
        [width, height]: Size,
        hides: bool,
        is_needless: &dyn Fn(&Path) -> bool,
    ) -> Result<ExportMetadata, Failure> {
        self.open_again(is_needless)?;
        self.request(
            |_| {
                Ok(ImageCommand::ExportMetadata {
                    width,
                    height,
                    hides,
                })
            },
            is_needless,
        )
    }

    /// Has the worker draw a part of its picture.
    fn draw(
        &mut self,
        region: [u32; 4],
        out: Size,
        is_needless: &dyn Fn(&Path) -> bool,
    ) -> Result<Section, Failure> {
        let section = Section::new(picture::byte_length(out))?;
        let Done {} = self.request(
            |worker| {
                Ok(ImageCommand::Render {
                    region,
                    out,
                    section: worker.give_section(&section)?,
                })
            },
            is_needless,
        )?;
        Ok(section)
    }

    /// Prepares the first of the likely files.
    fn prefetch(&mut self) -> Result<(), Failure> {
        let Some((path, fit)) = self.likely.pop_front() else {
            return Ok(());
        };
        if self.prefetched.iter().any(|file| file.path == path) {
            return Ok(());
        }
        let (file, extension) = open_file(&path)?;
        let stamp = stamp_of(&file)?;
        let fit = fit.map(|side| side.max(1));
        // The worker forgets the same one.
        if self.prefetched.len() >= PREFETCHED {
            self.prefetched.pop_front();
        }
        let key = self.last_id + 1;
        let Done {} = self.request(
            |worker| {
                Ok(ImageCommand::Prefetch {
                    key,
                    file: worker.give_file(&file)?,
                    extension: extension.clone(),
                    fit,
                })
            },
            &|next| next != path,
        )?;
        self.prefetched.push_back(Prefetched {
            key,
            path,
            fit,
            stamp,
        });
        Ok(())
    }

    fn animate(
        &mut self,
        fit: Size,
        frames: stream::UnboundedSender<Frame>,
    ) -> Result<(), Failure> {
        self.animation = None;
        let is_needless = {
            let frames = frames.clone();
            move |_: &Path| frames.is_closed()
        };
        self.open_again(&is_needless)?;
        let Some([width, height]) = self.process.as_ref().and_then(|process| process.picture)
        else {
            return Ok(());
        };
        let size = picture::fitted([width, height], fit.map(|side| side.max(1)));
        let section = || Section::new(picture::byte_length(size));
        // The first frames can come before the answer.
        self.animation = Some(Animation {
            id: self.last_id + 1,
            size,
            sections: [section()?, section()?, section()?, section()?],
            frames,
            at: self.processor_time(),
        });
        let Some(process) = &self.process else {
            return Ok(());
        };
        let mut given = [0; FRAME_SLOTS];
        if let Some(animation) = &self.animation {
            for (given, section) in given.iter_mut().zip(&animation.sections) {
                *given = process.worker.give_section(section)?;
            }
        }
        let started = self.request(
            |_| {
                Ok(ImageCommand::Animate {
                    fit: size,
                    sections: given,
                })
            },
            &is_needless,
        );
        if started.is_err() {
            self.animation = None;
        }
        started.map(|Done {}| ())
    }

    fn hear(&mut self, event: ImageEvent) {
        let at = self.processor_time();
        let Some(animation) = &mut self.animation else {
            return;
        };
        let ImageEvent::Frame {
            slot,
            delay_ms,
            index,
        } = event
        else {
            // Without who gives them, the frames end.
            self.animation = None;
            return;
        };
        animation.at = at;
        let Some(section) = animation.sections.get(slot) else {
            return;
        };
        match section.copy_bordered(animation.size) {
            Ok(bytes) => {
                // If nobody looks at them any more, the place never goes back and the worker waits.
                let _ = animation.frames.unbounded_send(Frame {
                    pixels: Pixels {
                        size: animation.size,
                        bytes,
                    },
                    delay: Duration::from_millis(delay_ms.into()),
                    index,
                    _place: Some(Place {
                        animation: animation.id,
                        slot,
                        events: self.events.clone(),
                    }),
                    #[cfg(test)]
                    gone: None,
                });
            }
            Err(error) => {
                trace::failure("frame_failed", &error);
                self.animation = None;
            }
        }
    }

    fn release(&mut self, animation: u64, slot: usize) {
        let is_current = self
            .animation
            .as_ref()
            .is_some_and(|current| current.id == animation && !current.frames.is_closed());
        if !is_current {
            return;
        }
        self.last_id += 1;
        let request = Request {
            id: self.last_id,
            command: ImageCommand::Release { slot },
        };
        if let Some(process) = &mut self.process {
            // If it has ended, the supervisor is about to know.
            let _ = write_message(&mut process.requests, &request);
        }
    }

    /// Gives up if the next frame needs too much work.
    fn watch_animation(&mut self) {
        let now = self.processor_time();
        if let Some(animation) = &self.animation
            && now.saturating_sub(animation.at) > PATIENCE
        {
            trace::event("animation_stuck");
            self.lose_process();
        }
    }

    /// Sends a request and waits for its reply. `command` gives the worker what it needs for it.
    fn request<T: DeserializeOwned>(
        &mut self,
        command: impl Fn(&Worker) -> std::io::Result<ImageCommand>,
        is_needless: &dyn Fn(&Path) -> bool,
    ) -> Result<T, Failure> {
        self.last_id += 1;
        let id = self.last_id;
        let send = |process: &mut Process| {
            let command = command(&process.worker)?;
            write_message(&mut process.requests, &Request { id, command })
        };
        // One that has just ended may not have been noticed yet.
        let sent = self
            .process
            .as_mut()
            .is_some_and(|process| send(process).is_ok());
        if !sent {
            self.lose_process();
            send(self.start()?)?;
        }

        let result = self.wait(id, is_needless);
        if let Err(Failure::Error(error)) = &result {
            trace::failure("image_failed", error);
        }
        result
    }

    fn wait<T: DeserializeOwned>(
        &mut self,
        id: u64,
        is_needless: &dyn Fn(&Path) -> bool,
    ) -> Result<T, Failure> {
        let (start, before) = (Instant::now(), self.processor_time());
        loop {
            let next = self.waiting.iter().rev().find_map(|job| match job {
                Job::Open { path, reply, .. } if !reply.is_canceled() => Some(path),
                Job::Metadata { path, reply } if !reply.is_canceled() => Some(path),
                _ => None,
            });
            let hurry = next.is_some_and(|next| is_needless(next));
            if hurry && start.elapsed() > GRACE {
                trace::event("worker_left");
                self.lose_process();
                return Err(Failure::Needless);
            }
            let watch = if hurry { HURRY } else { WATCH };
            match self.received.recv_timeout(watch) {
                Ok(Event::Job(job)) => self.waiting.push_back(job),
                Ok(Event::Prefetch(paths, fit)) => self.like(paths, fit),
                Ok(Event::Release { animation, slot }) => self.release(animation, slot),
                Ok(Event::Quit) | Err(RecvTimeoutError::Disconnected) => return Err(Failure::Quit),
                Ok(Event::Said(process, _)) if !self.is_current(process) => {}
                Ok(Event::Said(_, Some(line))) => {
                    match serde_json::from_slice::<Message<T>>(&line) {
                        Ok(Message::Event(event)) => self.hear(event),
                        Ok(Message::Reply(reply)) if reply.id == id => {
                            return Ok(Result::from(reply.outcome)?);
                        }
                        // It answers in order, so any other thing comes from a broken worker.
                        _ => return Err(self.give_up("the reply makes no sense")),
                    }
                }
                Ok(Event::Said(_, None)) => return Err(self.give_up("the worker crashed")),
                Err(RecvTimeoutError::Timeout) => {
                    if self.processor_time().saturating_sub(before) > PATIENCE {
                        return Err(self.give_up("the worker does not finish"));
                    }
                }
            }
        }
    }

    /// Ends the process because of the file it was reading. The next request starts another one.
    fn give_up(&mut self, reason: &str) -> Failure {
        self.lose_process();
        Error::new(ErrorKind::Damaged, reason).into()
    }
}

/// Gives the result to who asked for it. It says whether the window has closed.
fn answer<T>(reply: oneshot::Sender<Result<T, Error>>, result: Result<T, Failure>) -> bool {
    let result = match result {
        Ok(value) => Ok(value),
        Err(Failure::Error(error)) => Err(error),
        Err(Failure::Needless) => return false,
        Err(Failure::Quit) => return true,
    };
    // Whoever asked may have changed their mind: then it is ignored.
    let _ = reply.send(result);
    false
}

/// Reads what a process writes, in a thread of its own, until it closes. `tell` gets each line, and nothing at
/// the end. It says whether there is still someone to listen.
pub fn listen(
    replies: PipeReader,
    tell: impl Fn(Option<Vec<u8>>) -> bool + Send + 'static,
) -> std::io::Result<()> {
    thread::Builder::new()
        .name("worker replies".to_owned())
        .spawn(move || {
            let mut replies = BufReader::new(replies);
            loop {
                let line = read_line(&mut replies).ok().flatten();
                let closed = line.is_none();
                if !tell(line) || closed {
                    break;
                }
            }
        })?;
    Ok(())
}

/// Says what a file is by its first bytes, which are the only ones that are read here.
pub fn recognise(path: &Path) -> Result<&'static FormatInfo, Error> {
    Ok(read_head(path)?.2)
}

/// Opens a file for a worker, if it seems an image that Leview knows.
fn open_file(path: &Path) -> Result<(File, String), Error> {
    let (file, extension, format) = read_head(path)?;
    if format.family != Family::Image {
        return Err(Error::new(ErrorKind::Unsupported, "it is not an image"));
    }
    check_file_size(file.metadata()?.len())?;
    Ok((file, extension))
}

fn stamp_of(file: &File) -> std::io::Result<Stamp> {
    let data = file.metadata()?;
    Ok((data.len(), data.modified().ok()))
}

fn read_head(path: &Path) -> Result<(File, String, &'static FormatInfo), Error> {
    let file = file::open(path)?;
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut head = Vec::with_capacity(HEAD_BYTES);
    (&file).take(HEAD_BYTES as u64).read_to_end(&mut head)?;
    let format = formats::identify(&head, &extension)
        .map_err(|kind| Error::new(kind, "its first bytes are of no known format"))?;
    Ok((file, extension, format))
}
