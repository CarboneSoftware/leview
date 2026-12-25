//! The UI side of the workers: starts them, asks them for pictures and survives their crashes
//! (architecture, section 5.3).
//!
//! It depends on no other module, so that `tests/worker.rs` can use it with real workers.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, PipeReader, PipeWriter, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use futures_channel::oneshot;
use leview_core::formats::{self, Family, FormatInfo, HEAD_BYTES};
use leview_core::ipc::{Done, ImageCommand, ImageInfo, Reply, Request, read_line, write_message};
use leview_core::limits::{IMAGE_WORKER_BYTES, check_file_size, check_image_size};
use leview_core::picture::{self, Size};
use leview_core::{Error, ErrorKind, trace};
use leview_win::file;
use leview_win::process::{Pipes, Worker};
use leview_win::shm::Section;
use serde::de::DeserializeOwned;

/// Processor time without an answer after which a worker is taken as lost in a broken file. The largest
/// pictures need much less, and waiting for a slow disk does not count.
pub const PATIENCE: Duration = Duration::from_secs(60);
/// How often that time is looked at.
pub const WATCH: Duration = Duration::from_secs(1);

/// Something that arrives later, or never if nobody can give it any more.
pub type Pending<T> = oneshot::Receiver<Result<T, Error>>;

/// Pixels for the screen: blue, green, red and alpha, without space between rows.
pub struct Pixels {
    pub size: Size,
    pub bytes: Vec<u8>,
}

/// A picture that the worker has open, already drawn to fit the stage.
pub struct Opened {
    pub info: ImageInfo,
    pub pixels: Pixels,
}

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
}

enum Event {
    Job(Job),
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
    /// Starts `program` as an image worker. It waits for nothing: errors come with the first request.
    pub fn start(program: PathBuf) -> Self {
        let (events, received) = mpsc::channel();
        let supervisor = Supervisor {
            program,
            events: events.clone(),
            received,
            waiting: VecDeque::new(),
            process: None,
            last_id: 0,
            file: None,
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

/// The thread that owns the process. It answers one request at a time, in order.
struct Supervisor {
    program: PathBuf,
    events: Sender<Event>,
    received: Receiver<Event>,
    /// Requests that arrived while another was in progress.
    waiting: VecDeque<Job>,
    process: Option<Process>,
    last_id: u64,
    /// The file that was asked for last.
    file: Option<PathBuf>,
}

struct Process {
    worker: Worker,
    requests: PipeWriter,
    /// Whether it has the current file open. A new one has nothing.
    has_file: bool,
}

/// Why there is no answer.
enum Failure {
    /// The worker says so, or the request makes no sense.
    Error(Error),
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
        if let Err(error) = self.start() {
            trace::failure("worker_failed", &error);
        }
        while let Some(job) = self.next_job() {
            let quit = match job {
                // Nobody waits for it any more.
                Job::Open { reply, .. } if reply.is_canceled() => false,
                Job::Render { reply, .. } if reply.is_canceled() => false,
                Job::Open { path, fit, reply } => {
                    let result = self.open(path, fit);
                    answer(reply, result)
                }
                Job::Render { region, out, reply } => {
                    let result = self.render(region, out);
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
            match self.received.recv().ok()? {
                Event::Job(job) => return Some(job),
                Event::Quit => return None,
                Event::Said(process, said) => {
                    // It speaks only when it is asked, so either it has ended or it is broken.
                    if self.is_current(process) {
                        trace::event(if said.is_some() {
                            "worker_broken"
                        } else {
                            "worker_ended"
                        });
                        self.process = None;
                    }
                }
            }
        }
    }

    fn is_current(&self, process: u32) -> bool {
        self.process
            .as_ref()
            .is_some_and(|current| current.worker.id() == process)
    }

    fn start(&mut self) -> Result<&mut Process, Error> {
        let (worker, Pipes { requests, replies }) =
            Worker::start(&self.program, "image", IMAGE_WORKER_BYTES)?;
        let (process, events) = (worker.id(), self.events.clone());
        listen(replies, move |line| {
            events.send(Event::Said(process, line)).is_ok()
        })?;
        Ok(self.process.insert(Process {
            worker,
            requests,
            has_file: false,
        }))
    }

    fn open(&mut self, path: PathBuf, fit: Size) -> Result<Opened, Failure> {
        self.file = Some(path.clone());
        if let Some(process) = &mut self.process {
            process.has_file = false;
        }
        let (file, extension) = open_file(&path)?;

        let fit = fit.map(|side| side.max(1));
        let section = Section::new(picture::byte_length(fit))?;
        let info: ImageInfo = self.request(|worker| {
            Ok(ImageCommand::Open {
                file: worker.give_file(&file)?,
                extension: extension.clone(),
                fit,
                section: worker.give_section(&section)?,
            })
        })?;
        // A worker could be saying anything: the size of what is copied is worked out here.
        let size = picture::fitted([info.width, info.height], fit);
        if check_image_size(info.width, info.height).is_err() || info.rendered != size {
            self.process = None;
            return Err(Error::new(ErrorKind::Damaged, "the reply makes no sense").into());
        }
        if let Some(process) = &mut self.process {
            process.has_file = true;
        }
        let bytes = section.copy(picture::byte_length(size))?;
        Ok(Opened {
            info,
            pixels: Pixels { size, bytes },
        })
    }

    fn render(&mut self, region: [u32; 4], out: Size) -> Result<Pixels, Failure> {
        let has_file = self
            .process
            .as_ref()
            .is_some_and(|process| process.has_file);
        if !has_file {
            // The worker that had it crashed.
            let path = self
                .file
                .clone()
                .ok_or_else(|| Error::new(ErrorKind::Internal, "no file is open"))?;
            self.open(path, [1, 1])?;
        }
        let length = picture::byte_length(out);
        let section = Section::new(length)?;
        let Done {} = self.request(|worker| {
            Ok(ImageCommand::Render {
                region,
                out,
                section: worker.give_section(&section)?,
            })
        })?;
        Ok(Pixels {
            size: out,
            bytes: section.copy(length)?,
        })
    }

    /// Sends a request and waits for its reply. `command` gives the worker what it needs for it.
    fn request<T: DeserializeOwned>(
        &mut self,
        command: impl Fn(&Worker) -> std::io::Result<ImageCommand>,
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
            self.process = None;
            send(self.start()?)?;
        }

        let result = self.wait(id);
        if let Err(Failure::Error(error)) = &result {
            trace::failure("image_failed", error);
        }
        result
    }

    fn wait<T: DeserializeOwned>(&mut self, id: u64) -> Result<T, Failure> {
        let used = |process: &Option<Process>| {
            let process = process.as_ref()?;
            process.worker.processor_time().ok()
        };
        let before = used(&self.process).unwrap_or_default();
        loop {
            match self.received.recv_timeout(WATCH) {
                Ok(Event::Job(job)) => self.waiting.push_back(job),
                Ok(Event::Quit) | Err(RecvTimeoutError::Disconnected) => return Err(Failure::Quit),
                Ok(Event::Said(process, _)) if !self.is_current(process) => {}
                Ok(Event::Said(_, Some(line))) => {
                    match serde_json::from_slice::<Reply<T>>(&line) {
                        Ok(reply) if reply.id == id => return Ok(Result::from(reply.outcome)?),
                        // It answers in order, so any other thing comes from a broken worker.
                        _ => return Err(self.give_up("the reply makes no sense")),
                    }
                }
                Ok(Event::Said(_, None)) => return Err(self.give_up("the worker crashed")),
                Err(RecvTimeoutError::Timeout) => {
                    let spent = used(&self.process).unwrap_or_default();
                    if spent.saturating_sub(before) > PATIENCE {
                        return Err(self.give_up("the worker does not finish"));
                    }
                }
            }
        }
    }

    /// Ends the process because of the file it was reading. The next request starts another one.
    fn give_up(&mut self, reason: &str) -> Failure {
        self.process = None;
        Error::new(ErrorKind::Damaged, reason).into()
    }
}

/// Gives the result to who asked for it. It says whether the window has closed.
fn answer<T>(reply: oneshot::Sender<Result<T, Error>>, result: Result<T, Failure>) -> bool {
    let result = match result {
        Ok(value) => Ok(value),
        Err(Failure::Error(error)) => Err(error),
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
