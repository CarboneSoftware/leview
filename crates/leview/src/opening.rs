//! A file on its way to a window: which kind it is and who opens it.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread;

use futures_channel::mpsc::Receiver as NewsReceiver;
use futures_channel::oneshot::{self, Canceled};
use gpui::Global;
use leview_core::formats::Family;
use leview_core::ipc::MediaCommand;
use leview_core::picture::Size;
use leview_core::{Error, ErrorKind};

use crate::media_worker::{MediaWorker, News};
use crate::viewer::image::ImageSource;
use crate::workers::{ImageWorker, Opened, Pending, recognise};

/// What plays the file of a window. The tests use another one.
pub trait Playing {
    fn send(&self, command: MediaCommand);
}

impl Playing for MediaWorker {
    fn send(&self, command: MediaCommand) {
        Self::send(self, command);
    }
}

/// Who opens a file, once it is known what it is.
pub enum Source {
    /// An image, which is already being opened.
    Image(Box<dyn ImageSource + Send>, Pending<Opened>),
    /// A video. Its worker waits for the window where the picture goes.
    Video(Box<dyn Playing + Send>, NewsReceiver<News>),
}

/// How to look for the source of a file, for a stage of that many real pixels.
pub struct Sources(pub Rc<dyn Fn(PathBuf, Size) -> Pending<Source>>);

impl Global for Sources {}

impl Default for Sources {
    fn default() -> Self {
        Self(Rc::new(start))
    }
}

/// A file that a window has to show.
pub struct Opening {
    pub path: PathBuf,
    /// Its source, if it did not wait for the window.
    pub early: Option<Pending<Source>>,
}

impl Opening {
    /// Starts to open a file before there is a window, whose stage will have `stage` real pixels.
    pub fn early(path: PathBuf, stage: Size) -> Self {
        let early = Some(start(path.clone(), stage));
        Self { path, early }
    }
}

impl From<PathBuf> for Opening {
    fn from(path: PathBuf) -> Self {
        Self { path, early: None }
    }
}

/// Looks at the file in a thread of its own, because its disk may be slow, and starts the worker for it.
fn start(path: PathBuf, stage: Size) -> Pending<Source> {
    let (sender, pending) = oneshot::channel();
    // If there is no thread, the answer never arrives, which is an error.
    let _ = thread::Builder::new()
        .name("opening".to_owned())
        .spawn(move || sender.send(source(&path, stage)));
    pending
}

fn source(path: &Path, stage: Size) -> Result<Source, Error> {
    let program = std::env::current_exe()?;
    match recognise(path)?.family {
        Family::Image => {
            let worker = ImageWorker::start(program);
            let opened = worker.open(path.to_owned(), stage);
            Ok(Source::Image(Box::new(worker), opened))
        }
        Family::Video => {
            let (worker, news) = MediaWorker::start(program);
            Ok(Source::Video(Box::new(worker), news))
        }
        Family::Audio => Err(Error::new(ErrorKind::Unsupported, "a song")),
    }
}

/// An answer that never arrives is one more error.
pub fn received<T>(answer: Result<Result<T, Error>, Canceled>) -> Result<T, Error> {
    answer.unwrap_or_else(|_| Err(Error::new(ErrorKind::Internal, "there is no worker")))
}

/// Files without workers or disks, for the tests.
#[cfg(test)]
pub mod testing {
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex};

    use futures_channel::mpsc::{Sender, channel};
    use gpui::App;

    use super::*;
    use crate::viewer::image::testing::{Asked, FakeSource, Shared, now};

    /// What the test sees of a worker: what it was told, and how to answer.
    pub struct FakeWorker {
        pub told: Arc<Mutex<Vec<MediaCommand>>>,
        pub news: Sender<News>,
    }

    struct FakePlayer(Arc<Mutex<Vec<MediaCommand>>>);

    impl Playing for FakePlayer {
        fn send(&self, command: MediaCommand) {
            self.0.lock().unwrap().push(command);
        }
    }

    pub struct Fakes {
        pub images: Shared,
        pub players: Rc<RefCell<Vec<FakeWorker>>>,
    }

    /// Makes the windows use files that do not exist. The extension says which kind they are; `slow` is
    /// one that never gets to be known.
    pub fn use_fake_files(cx: &mut App) -> Fakes {
        let images = Arc::new(Mutex::new(Asked::default()));
        let players = Rc::new(RefCell::new(Vec::new()));
        let fakes = Fakes {
            images: images.clone(),
            players: players.clone(),
        };
        cx.set_global(Sources(Rc::new(move |path, stage| {
            match path.extension().and_then(|extension| extension.to_str()) {
                Some("png") => {
                    let source = FakeSource(images.clone());
                    let opened = source.open(path, stage);
                    now(Ok(Source::Image(Box::new(source), opened)))
                }
                Some("mp4") => {
                    let told = Arc::default();
                    let (news, receiver) = channel(16);
                    let player = FakePlayer(Arc::clone(&told));
                    players.borrow_mut().push(FakeWorker { told, news });
                    now(Ok(Source::Video(Box::new(player), receiver)))
                }
                Some("slow") => {
                    let (sender, pending) = oneshot::channel();
                    std::mem::forget(sender);
                    pending
                }
                _ => now(Err(Error::new(ErrorKind::Unsupported, "a test"))),
            }
        })));
        fakes
    }
}
