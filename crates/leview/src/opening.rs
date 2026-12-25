//! A file on its way to a window: which kind it is, who opens it and which ones are next to it.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::{io, thread};

use futures_channel::mpsc::Receiver as NewsReceiver;
use futures_channel::oneshot::{self, Canceled};
use gpui::Global;
use leview_core::formats::Family;
use leview_core::ipc::MediaCommand;
use leview_core::picture::Size;
use leview_core::sequence::{self, FolderSequence};
use leview_core::{Error, ErrorKind};
use leview_win::folder;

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
    Image(Arc<dyn ImageSource>, Pending<Opened>),
    /// A video. Its worker waits for the window where the picture goes.
    Video(Box<dyn Playing + Send>, NewsReceiver<News>),
}

/// How to look for the source of a file, for a stage of that many real pixels. An image is opened by what opens
/// the images of the window, if there is something already.
pub struct Sources(pub Rc<StartSource>);

type StartSource = dyn Fn(PathBuf, Size, Option<Arc<dyn ImageSource>>) -> Pending<Source>;

impl Global for Sources {}

impl Default for Sources {
    fn default() -> Self {
        Self(Rc::new(start))
    }
}

/// Something that a disk takes its time to say. It is never waited for on the UI thread.
pub type Slow<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Where the files are.
pub trait Folders {
    /// The files that go with this one, in order.
    fn read(&self, file: PathBuf) -> Slow<io::Result<FolderSequence>>;
    /// The folder after going that many files further on, without those that are not there any more.
    fn go(&self, folder: FolderSequence, steps: isize) -> Slow<FolderSequence>;
}

/// The folders of this computer. The tests use others.
struct Disk;

impl Folders for Disk {
    fn read(&self, file: PathBuf) -> Slow<io::Result<FolderSequence>> {
        Box::pin(async move {
            let folder = file
                .parent()
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
            let files = folder::files(folder, sequence::belongs)?;
            Ok(FolderSequence::new(files, &file, folder::compare))
        })
    }

    fn go(&self, mut folder: FolderSequence, steps: isize) -> Slow<FolderSequence> {
        Box::pin(async move {
            // If it cannot be known, opening it says why.
            folder.go(steps, |file| file.try_exists().unwrap_or(true));
            folder
        })
    }
}

pub struct FolderSource(pub Rc<dyn Folders>);

impl Global for FolderSource {}

impl Default for FolderSource {
    fn default() -> Self {
        Self(Rc::new(Disk))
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
        let early = Some(start(path.clone(), stage, None));
        Self { path, early }
    }
}

impl From<PathBuf> for Opening {
    fn from(path: PathBuf) -> Self {
        Self { path, early: None }
    }
}

/// Looks at the file in a thread of its own, because its disk may be slow, and starts the worker for it.
fn start(path: PathBuf, stage: Size, images: Option<Arc<dyn ImageSource>>) -> Pending<Source> {
    let (sender, pending) = oneshot::channel();
    // If there is no thread, the answer never arrives, which is an error.
    let _ = thread::Builder::new()
        .name("opening".to_owned())
        .spawn(move || sender.send(source(&path, stage, images)));
    pending
}

fn source(path: &Path, stage: Size, images: Option<Arc<dyn ImageSource>>) -> Result<Source, Error> {
    let program = std::env::current_exe()?;
    match recognise(path)?.family {
        Family::Image => {
            let worker = images.unwrap_or_else(|| Arc::new(ImageWorker::start(program)));
            let opened = worker.open(path.to_owned(), stage);
            Ok(Source::Image(worker, opened))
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
    use crate::viewer::image::testing::{Asked, FakeSource, Shared, never, now};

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

    /// The files of the only folder, in order, and those that another program has deleted.
    #[derive(Default)]
    pub struct FakeFolder {
        pub names: Vec<&'static str>,
        pub gone: Vec<&'static str>,
        pub reads: usize,
        /// Who waits for the disk, while a test holds it back.
        pub waiting: Vec<oneshot::Sender<()>>,
        pub hold: bool,
    }

    impl FakeFolder {
        /// What has to be waited for before an answer.
        fn turn(&mut self) -> oneshot::Receiver<()> {
            let (sender, turn) = oneshot::channel();
            if self.hold {
                self.waiting.push(sender);
            }
            turn
        }

        /// The disk answers what was asked until now.
        pub fn let_go(&mut self) {
            self.waiting.clear();
        }
    }

    struct SharedFolder(Arc<Mutex<FakeFolder>>);

    impl Folders for SharedFolder {
        fn read(&self, file: PathBuf) -> Slow<io::Result<FolderSequence>> {
            let mut folder = self.0.lock().unwrap();
            folder.reads += 1;
            let (names, turn) = (folder.names.clone(), folder.turn());
            Box::pin(async move {
                let _ = turn.await;
                let files = names.iter().map(|name| file.with_file_name(name)).collect();
                // In the order in which they are given.
                let place = |name: &std::ffi::OsStr| names.iter().position(|other| name == *other);
                Ok(FolderSequence::new(files, &file, |one, other| {
                    place(one).cmp(&place(other))
                }))
            })
        }

        fn go(&self, mut sequence: FolderSequence, steps: isize) -> Slow<FolderSequence> {
            let mut folder = self.0.lock().unwrap();
            let (gone, turn) = (folder.gone.clone(), folder.turn());
            Box::pin(async move {
                let _ = turn.await;
                sequence.go(steps, |file| !gone.iter().any(|name| file.ends_with(name)));
                sequence
            })
        }
    }

    pub struct Fakes {
        pub images: Shared,
        pub folder: Arc<Mutex<FakeFolder>>,
        pub players: Rc<RefCell<Vec<FakeWorker>>>,
    }

    /// Makes the windows use files that do not exist. The extension says which kind they are; `slow` is
    /// one that never gets to be known.
    pub fn use_fake_files(cx: &mut App) -> Fakes {
        let images = Arc::new(Mutex::new(Asked::default()));
        let players = Rc::new(RefCell::new(Vec::new()));
        let fakes = Fakes {
            images: images.clone(),
            folder: Arc::default(),
            players: players.clone(),
        };
        cx.set_global(FolderSource(Rc::new(SharedFolder(fakes.folder.clone()))));
        cx.set_global(Sources(Rc::new(move |path, stage, _| {
            match path.extension().and_then(|extension| extension.to_str()) {
                Some("png" | "gif") => {
                    let source = FakeSource(images.clone());
                    let opened = source.open(path, stage);
                    now(Ok(Source::Image(Arc::new(source), opened)))
                }
                Some("mp4") => {
                    let told = Arc::default();
                    let (news, receiver) = channel(16);
                    let player = FakePlayer(Arc::clone(&told));
                    players.borrow_mut().push(FakeWorker { told, news });
                    now(Ok(Source::Video(Box::new(player), receiver)))
                }
                Some("slow") => never(),
                _ => now(Err(Error::new(ErrorKind::Unsupported, "a test"))),
            }
        })));
        fakes
    }
}
