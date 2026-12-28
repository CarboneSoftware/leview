//! The UI side of the media worker: starts it, sends it commands and passes on what it says
//! (architecture, section 5.3).
//!
//! It depends only on `workers`, so that the tests can use it with real workers.

use std::collections::VecDeque;
use std::io::PipeWriter;
use std::mem::{Discriminant, discriminant};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use futures_channel::mpsc::{Receiver as NewsReceiver, Sender as NewsSender, channel};
use leview_core::ipc::{
    HandleValue, MediaCommand, MediaDone, MediaEvent, Reply, Request, write_message,
};
use leview_core::limits::{MEDIA_WORKER_BYTES, check_image_size};
use leview_core::picture::{Size, byte_length};
use leview_core::{Error, ErrorKind, trace};
use leview_win::process::{Confinement, Pipes, Worker};
use leview_win::shm::Section;
use serde::Deserialize;

use super::workers::{PATIENCE, Picture, WATCH, Whole, listen};

/// Messages of the worker that can wait for this process. After them, the worker waits.
const WAITING_NEWS: usize = 256;
/// How long to wait before looking again whether there is room for another.
const ROOM: Duration = Duration::from_millis(5);

/// What the player needs to know.
#[derive(Debug)]
pub enum News {
    /// From here on, the news are of the file of that `load`, counted from 1. Those of a file that was changed for
    /// another before its turn never come.
    Opening(u64),
    Event(MediaEvent),
    /// The last point that was asked for is on screen. From here on, positions are true again.
    Arrived,
    /// The file cannot be opened. The worker can open another one.
    Refused(Error),
    /// The file of subtitles cannot be read. What plays goes on.
    NotAdded,
    /// The picture of the video near that point, or nothing if there is none.
    Preview(u64, Option<Whole>),
    /// The frame that was asked for, with the size of the video.
    Frame(Result<Picture, Error>),
    /// The worker has ended. Nothing comes after this.
    Failed(Error),
}

/// A line of the worker.
#[derive(Deserialize)]
#[serde(untagged)]
enum Message {
    Event(MediaEvent),
    Reply(Reply<MediaDone>),
}

enum Task {
    Command(MediaCommand),
    /// What the process writes: a line, or nothing if it has closed.
    Said(Option<Vec<u8>>),
}

/// What a worker is for. One for songs has nothing of what a picture needs, which is most of its memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plays {
    Video,
    Music,
}

impl Plays {
    fn argument(self) -> &'static str {
        match self {
            Self::Video => "media",
            Self::Music => "music",
        }
    }
}

/// The process, which either side can end.
#[derive(Default)]
struct Shared {
    worker: Option<Worker>,
    closed: bool,
}

type Process = Arc<Mutex<Shared>>;

/// The media worker of a window. Dropping it ends the process at once, whatever it is doing.
pub struct MediaWorker {
    tasks: Sender<Task>,
    process: Process,
}

impl MediaWorker {
    /// Starts `program` as a media worker. It waits for nothing: errors come as news.
    pub fn start(program: PathBuf, plays: Plays) -> (Self, NewsReceiver<News>) {
        let (tasks, received) = mpsc::channel();
        let (news, receiver) = channel(WAITING_NEWS);
        let process = Process::default();
        let supervisor = Supervisor {
            process: process.clone(),
            unread: Arc::default(),
            news,
            sent: Vec::new(),
            waiting: VecDeque::new(),
            last_id: 0,
            loads: 0,
            is_opening: false,
            previews: None,
            frame: None,
        };
        let own_tasks = tasks.clone();
        // If there is no thread, the news end, which is an error.
        let _ = thread::Builder::new()
            .name("media worker".to_owned())
            .spawn(move || supervisor.run(&program, plays, own_tasks, received));
        (Self { tasks, process }, receiver)
    }

    /// Sends a command. If there are others of its kind waiting, it takes their place.
    pub fn send(&self, command: MediaCommand) {
        // Without a thread, the news have ended too.
        let _ = self.tasks.send(Task::Command(command));
    }
}

impl Drop for MediaWorker {
    fn drop(&mut self) {
        let mut process = lock(&self.process);
        process.closed = true;
        process.worker = None;
    }
}

fn lock(process: &Process) -> std::sync::MutexGuard<'_, Shared> {
    process.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_jump(command: &MediaCommand) -> bool {
    matches!(command, MediaCommand::Seek { .. })
}

fn is_load(command: &MediaCommand) -> bool {
    matches!(command, MediaCommand::Load { .. })
}

/// Whether it is about the file that is open, and not about all of them.
fn is_for_one_file(command: &MediaCommand) -> bool {
    matches!(
        command,
        MediaCommand::Play
            | MediaCommand::Pause
            | MediaCommand::Stop
            | MediaCommand::Seek { .. }
            | MediaCommand::AudioTrack { .. }
            | MediaCommand::SubtitleTrack { .. }
            | MediaCommand::AddSubtitle { .. }
            | MediaCommand::SubtitleDelay { .. }
            | MediaCommand::SaveFrame
            | MediaCommand::FramePixels { .. }
            | MediaCommand::Preview { .. }
            | MediaCommand::PreviewEnd
    )
}

/// What a command gives besides being done.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Gives {
    Nothing,
    /// A picture of the timeline near a point, no larger than that.
    Preview(u64, Size),
    /// The size of a frame, and then its pixels.
    FrameSize,
    Frame,
}

impl From<&MediaCommand> for Gives {
    fn from(command: &MediaCommand) -> Self {
        match command {
            MediaCommand::Preview { ms, size, .. } => Self::Preview(*ms, *size),
            MediaCommand::SaveFrame => Self::FrameSize,
            MediaCommand::FramePixels { .. } => Self::Frame,
            _ => Self::Nothing,
        }
    }
}

/// A command without an answer yet.
struct Sent {
    id: u64,
    kind: Discriminant<MediaCommand>,
    is_load: bool,
    is_jump: bool,
    is_subtitle: bool,
    gives: Gives,
    /// Processor time that the worker had used when it was sent.
    at: Duration,
}

/// The thread that talks to the process.
struct Supervisor {
    process: Process,
    /// Lines that were read and that this thread has not seen yet.
    unread: Arc<AtomicUsize>,
    news: NewsSender<News>,
    /// One of each kind at most, so that the pipe is never full and a jump does not wait for older ones.
    sent: Vec<Sent>,
    waiting: VecDeque<MediaCommand>,
    last_id: u64,
    /// How many times a file was asked for.
    loads: u64,
    /// The worker was asked for a file and has not opened it: what it says is still about the one before.
    is_opening: bool,
    /// Where the pictures of the timeline are drawn, and their size.
    previews: Option<(Section, Size)>,
    /// Where a frame is being written, and its size.
    frame: Option<(Section, Size)>,
}

impl Supervisor {
    fn run(mut self, program: &Path, plays: Plays, tasks: Sender<Task>, received: Receiver<Task>) {
        if let Err(error) = self.serve(program, plays, tasks, &received) {
            let closed = {
                let mut process = lock(&self.process);
                process.worker = None;
                process.closed
            };
            // The window ends the process when it closes: that is not a failure.
            if !closed {
                trace::failure("media_failed", &error);
                self.tell(News::Failed(error));
            }
        }
    }

    /// Works until the process ends or cannot go on, which is always an error.
    fn serve(
        &mut self,
        program: &Path,
        plays: Plays,
        tasks: Sender<Task>,
        received: &Receiver<Task>,
    ) -> Result<(), Error> {
        let (
            worker,
            Pipes {
                mut requests,
                replies,
            },
        ) = Worker::start(
            program,
            plays.argument(),
            &Confinement::of_memory(MEDIA_WORKER_BYTES),
        )?;
        {
            let mut process = lock(&self.process);
            if process.closed {
                return Err(Error::new(ErrorKind::Internal, "the window has closed"));
            }
            process.worker = Some(worker);
        }
        let unread = self.unread.clone();
        listen(replies, move |line| {
            while unread.load(Ordering::Relaxed) >= WAITING_NEWS {
                thread::sleep(ROOM);
            }
            unread.fetch_add(1, Ordering::Relaxed);
            tasks.send(Task::Said(line)).is_ok()
        })?;

        loop {
            match received.recv_timeout(WATCH) {
                Ok(Task::Command(command)) => {
                    let is_load = is_load(&command);
                    self.loads += u64::from(is_load);
                    self.waiting.retain(|other| {
                        discriminant(other) != discriminant(&command)
                            && !(is_load && is_for_one_file(other))
                    });
                    if command == MediaCommand::PreviewEnd {
                        self.waiting
                            .retain(|other| !matches!(other, MediaCommand::Preview { .. }));
                    }
                    self.waiting.push_back(command);
                    self.send(&mut requests)?;
                }
                Ok(Task::Said(line)) => {
                    self.unread.fetch_sub(1, Ordering::Relaxed);
                    let line =
                        line.ok_or_else(|| Error::new(ErrorKind::Damaged, "the worker has ended"))?;
                    self.hear(&line)?;
                    self.send(&mut requests)?;
                }
                Err(RecvTimeoutError::Timeout) => self.watch()?,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(Error::new(ErrorKind::Internal, "nobody is listening"));
                }
            }
        }
    }

    /// Sends the commands that wait, except those of a kind that has one without an answer.
    fn send(&mut self, requests: &mut PipeWriter) -> Result<(), Error> {
        let mut index = 0;
        while let Some(command) = self.waiting.get(index) {
            let kind = discriminant(command);
            // What is for the next file does not reach the one before.
            let is_early = is_for_one_file(command) && self.waiting.iter().take(index).any(is_load);
            if is_early || self.sent.iter().any(|sent| sent.kind == kind) {
                index += 1;
                continue;
            }
            let Some(mut command) = self.waiting.remove(index) else {
                break;
            };
            if let Err(error) = self.lend(&mut command) {
                trace::failure("section_failed", &error);
                self.give(Gives::from(&command), Err(error));
                continue;
            }
            self.last_id += 1;
            let id = self.last_id;
            let sent = Sent {
                id,
                kind,
                is_load: is_load(&command),
                is_jump: is_jump(&command),
                is_subtitle: matches!(command, MediaCommand::AddSubtitle { .. }),
                gives: Gives::from(&command),
                at: self.processor_time(),
            };
            if sent.is_load {
                self.is_opening = true;
                self.tell(News::Opening(self.loads));
            }
            write_message(requests, &Request { id, command })
                .map_err(|error| Error::new(ErrorKind::Damaged, error))?;
            self.sent.push(sent);
        }
        Ok(())
    }

    /// Gives the worker the memory for the picture of a command.
    fn lend(&mut self, command: &mut MediaCommand) -> Result<(), Error> {
        let (kept, section) = match command {
            MediaCommand::Preview { size, section, .. } => {
                check_image_size(size[0], size[1])?;
                if self.previews.as_ref().is_none_or(|(_, last)| last != size) {
                    self.previews = Some((Section::new(byte_length(*size))?, *size));
                }
                (&self.previews, section)
            }
            MediaCommand::FramePixels { section } => (&self.frame, section),
            _ => return Ok(()),
        };
        let nothing = || Error::new(ErrorKind::Internal, "there is nothing to lend");
        let (kept, _) = kept.as_ref().ok_or_else(nothing)?;
        let process = lock(&self.process);
        *section = process
            .worker
            .as_ref()
            .ok_or_else(nothing)?
            .give_section(kept)?;
        Ok(())
    }

    /// Passes on the picture that a command has given, if it gives one.
    fn give(&mut self, gives: Gives, done: Result<MediaDone, Error>) {
        /// The supervisor fills it in when the command is sent.
        const LATER: HandleValue = 0;
        let nonsense = || Error::new(ErrorKind::Internal, "the picture makes no sense");
        let size = |done: MediaDone| done.size.ok_or_else(nonsense);
        match gives {
            Gives::Nothing => {}
            Gives::Preview(ms, most) => {
                let picture = done.and_then(size).and_then(|size| {
                    let fits = size.iter().zip(most).all(|(side, most)| *side <= most);
                    let (section, _) = self
                        .previews
                        .as_ref()
                        .filter(|_| fits)
                        .ok_or_else(nonsense)?;
                    let bytes = section.copy(size)?;
                    Ok(Whole { size, bytes })
                });
                self.tell(News::Preview(ms, picture.ok()));
            }
            Gives::FrameSize => {
                let section = done.and_then(size).and_then(|size| {
                    check_image_size(size[0], size[1])?;
                    Ok((Section::new(byte_length(size))?, size))
                });
                match section {
                    Ok(section) => {
                        self.frame = Some(section);
                        let section = LATER;
                        self.waiting
                            .push_back(MediaCommand::FramePixels { section });
                    }
                    Err(error) => self.tell(News::Frame(Err(error))),
                }
            }
            Gives::Frame => {
                let section = self.frame.take().ok_or_else(nonsense);
                let picture = done.and(section).map(|(section, size)| Picture {
                    size,
                    has_alpha: false,
                    section,
                });
                self.tell(News::Frame(picture));
            }
        }
    }

    fn hear(&mut self, line: &[u8]) -> Result<(), Error> {
        let nonsense = || Error::new(ErrorKind::Damaged, "the worker makes no sense");
        match serde_json::from_slice(line).map_err(|_| nonsense())? {
            Message::Event(event) => {
                if matches!(event, MediaEvent::Loaded(_)) {
                    self.is_opening = false;
                }
                if !self.is_opening {
                    self.tell(News::Event(event));
                }
            }
            Message::Reply(Reply { id, outcome }) => {
                let index = self
                    .sent
                    .iter()
                    .position(|sent| sent.id == id)
                    .ok_or_else(nonsense)?;
                let sent = self.sent.remove(index);
                if sent.is_load {
                    self.is_opening = false;
                }
                let done = Result::<MediaDone, Error>::from(outcome);
                if sent.gives != Gives::Nothing {
                    self.give(sent.gives, done);
                } else if let Err(error) = done {
                    trace::failure("media_command_failed", &error);
                    // The rest are changes that can be asked for again.
                    if sent.is_load {
                        self.tell(News::Refused(error));
                    } else if sent.is_subtitle {
                        self.tell(News::NotAdded);
                    }
                }
                if sent.is_jump && !self.waiting.iter().any(is_jump) {
                    self.tell(News::Arrived);
                }
            }
        }
        Ok(())
    }

    /// Gives up if a command has no answer after much work. Playing also uses the processor, but it does not
    /// keep the worker from answering.
    fn watch(&self) -> Result<(), Error> {
        // The pictures of the timeline are not made by what plays, which goes on without them.
        let of_playback = |sent: &&Sent| !matches!(sent.gives, Gives::Preview(..));
        let sent = self.sent.iter().filter(of_playback);
        let Some(oldest) = sent.map(|sent| sent.at).min() else {
            return Ok(());
        };
        if self.processor_time().saturating_sub(oldest) > PATIENCE {
            return Err(Error::new(ErrorKind::Damaged, "the worker does not answer"));
        }
        Ok(())
    }

    fn processor_time(&self) -> Duration {
        lock(&self.process)
            .worker
            .as_ref()
            .and_then(|worker| worker.processor_time().ok())
            .unwrap_or_default()
    }

    /// Waits if the window has too much to read.
    fn tell(&mut self, mut news: News) {
        while let Err(error) = self.news.try_send(news) {
            if !error.is_full() || lock(&self.process).closed {
                break;
            }
            news = error.into_inner();
            thread::sleep(ROOM);
        }
    }
}
