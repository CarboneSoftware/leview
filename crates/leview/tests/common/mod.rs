//! What the tests with real workers share.
#![allow(dead_code, reason = "not every test uses all of it")]

#[path = "../../src/workers.rs"]
pub mod workers;

#[path = "../../src/media_worker.rs"]
pub mod media_worker;

#[path = "../../src/saving.rs"]
pub mod saving;

#[path = "../../src/printing.rs"]
pub mod printing;

use std::future::Future;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use leview_core::Error;

use futures_channel::mpsc::Receiver;
use leview_core::ipc::{MediaCommand, MediaEvent, WidePath};
use leview_win::sandbox::{Sandbox, Trial};
use media_worker::{MediaWorker, News, Plays};
use saving::Exporter;
use sha2::{Digest, Sha256};
use workers::{Frame, Frames, ImageWorker, Opened, Pending};

pub const STAGE: [u32; 2] = [1280, 756];
/// More than any request can take, also without optimisation and with every processor busy.
const LIMIT: Duration = Duration::from_secs(60);

/// An image worker in the sandbox of the tests. The worker goes away before its sandbox.
pub struct Confined {
    worker: ImageWorker,
    _trial: Trial,
}

impl Deref for Confined {
    type Target = ImageWorker;

    fn deref(&self) -> &ImageWorker {
        &self.worker
    }
}

impl Confined {
    /// Saves in the same sandbox.
    pub fn exporter(&self) -> Exporter {
        Exporter::new(self._trial.program().to_owned(), Sandbox::new(false))
    }
}

pub fn worker() -> Confined {
    let trial = Trial::of(Path::new(env!("CARGO_BIN_EXE_leview"))).unwrap();
    Confined {
        worker: ImageWorker::start(trial.program().to_owned(), Sandbox::new(false)),
        _trial: trial,
    }
}

pub fn fixture(name: &str) -> PathBuf {
    sample("image", name)
}

pub fn sample(kind: &str, name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .join(kind)
        .join(name);
    assert!(
        path.exists(),
        "{name} is missing: run `cargo xtask fixtures`"
    );
    path
}

/// Waits for an answer. One that does not come makes the test fail.
pub fn wait<T>(pending: Pending<T>) -> Result<T, Error> {
    block_on(pending, LIMIT)
        .expect("a request without an answer in a minute")
        .expect("a request without an answer")
}

/// What the future gives, or nothing if it takes longer than `limit`.
fn block_on<F: Future>(future: F, limit: Duration) -> Option<F::Output> {
    struct Unpark(Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    let start = Instant::now();
    loop {
        if let Poll::Ready(answer) = future.as_mut().poll(&mut context) {
            return Some(answer);
        }
        thread::park_timeout(limit.checked_sub(start.elapsed())?);
    }
}

pub fn open(worker: &ImageWorker, name: &str) -> Result<Opened, Error> {
    wait(worker.open(fixture(name), STAGE))
}

/// A mark of the contents of a file: another one has another mark.
pub fn mark(path: &Path) -> String {
    let digest = Sha256::digest(std::fs::read(path).unwrap());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The names in a folder, in order.
pub fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The next frame of an animation, or nothing if it has ended.
pub fn next_frame(frames: &mut Frames) -> Option<Frame> {
    block_on(frames.recv(), LIMIT)
        .expect("an animation without frames in a minute")
        .ok()
}

/// The next thing that is said, or nothing if there are no more.
pub fn next<T>(news: &mut futures_channel::mpsc::UnboundedReceiver<T>) -> Option<T> {
    block_on(news.recv(), LIMIT)
        .expect("nothing is said in a minute")
        .ok()
}

/// A media worker without a window: it decodes the picture and shows it nowhere. It is always muted.
pub struct Media {
    worker: MediaWorker,
    news: Receiver<News>,
}

impl Media {
    /// Starts to play a video.
    pub fn open(path: &Path) -> Self {
        Self::start(path, Plays::Video)
    }

    /// Starts to play a song.
    pub fn open_song(path: &Path) -> Self {
        Self::start(path, Plays::Music)
    }

    fn start(path: &Path, plays: Plays) -> Self {
        let video = matches!(plays, Plays::Video);
        let (worker, news) = MediaWorker::start(env!("CARGO_BIN_EXE_leview").into(), plays);
        worker.send(MediaCommand::Mute { value: true });
        let media = Self { worker, news };
        media.load(path, video);
        media
    }

    /// Plays another file instead.
    pub fn load(&self, path: &Path, video: bool) {
        self.send(MediaCommand::Load {
            path: WidePath::from(path),
            paused: false,
            start_ms: 0,
            video,
            window: None,
        });
    }

    pub fn send(&self, command: MediaCommand) {
        self.worker.send(command);
    }

    /// The next news, or nothing if there are none for that long.
    pub fn next(&mut self, limit: Duration) -> Option<News> {
        block_on(self.news.recv(), limit).map(|news| news.expect("the news have ended"))
    }

    /// Passes over the news until one of them says what is expected. A failure or a silence is not.
    pub fn until<T>(&mut self, mut wanted: impl FnMut(&News) -> Option<T>) -> T {
        loop {
            let news = self.next(LIMIT).expect("the worker says nothing");
            if let Some(found) = wanted(&news) {
                return found;
            }
            if let News::Failed(error) | News::Refused(error) = news {
                panic!("it failed: {error}");
            }
        }
    }

    pub fn until_event<T>(&mut self, mut wanted: impl FnMut(&MediaEvent) -> Option<T>) -> T {
        self.until(|news| match news {
            News::Event(event) => wanted(event),
            _ => None,
        })
    }

    /// Why the file cannot be opened.
    pub fn failure(&mut self) -> Error {
        self.until(|news| match news {
            News::Failed(error) | News::Refused(error) => Some(error.clone()),
            _ => None,
        })
    }
}
