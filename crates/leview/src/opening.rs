//! A file on its way to a window: which kind it is, who opens it and which ones are next to it.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::{io, thread};

use futures_channel::mpsc::Receiver as NewsReceiver;
use futures_channel::oneshot::{self, Canceled};
use gpui::Global;
use leview_core::formats::{Family, family_of_name};
use leview_core::ipc::MediaCommand;
use leview_core::picture::Size;
use leview_core::queue::Queue;
use leview_core::sequence::FolderSequence;
use leview_core::{Error, ErrorKind};
use leview_win::folder;

use crate::media_worker::{MediaWorker, News, Plays};
use crate::player::playback::Place;
use crate::preferences::sandbox;
use crate::viewer::image::ImageSource;
use crate::workers::{ImageWorker, Opened, Pending, Song, Spare, recognise};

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
    /// A song. If it is already known that it cannot be played, it also says why: the ones that go with it may play.
    Music(Box<dyn Playing + Send>, NewsReceiver<News>, Option<Error>),
}

/// Who reads the tags of the songs. The tests use another one.
pub trait SongSource {
    /// With a size, also the cover, drawn to fit it.
    fn song(&self, path: PathBuf, fit: Option<Size>) -> Pending<Song>;
}

impl SongSource for ImageWorker {
    fn song(&self, path: PathBuf, fit: Option<Size>) -> Pending<Song> {
        Self::song(self, path, fit)
    }
}

/// What a music window starts besides what plays its first song.
pub struct MusicTools {
    /// Another player, instead of one that has ended.
    pub player: Rc<StartPlayer>,
    pub tags: Rc<dyn Fn() -> Rc<dyn SongSource>>,
}

type StartPlayer = dyn Fn() -> (Box<dyn Playing>, NewsReceiver<News>);

impl Global for MusicTools {}

impl Default for MusicTools {
    fn default() -> Self {
        // Without a program there is no process, and that is told as any other failure of one.
        let program = || std::env::current_exe().unwrap_or_default();
        Self {
            player: Rc::new(move || {
                let (worker, news) = MediaWorker::start(program(), Plays::Music);
                (Box::new(worker), news)
            }),
            tags: Rc::new(move || Rc::new(ImageWorker::start(program(), sandbox()))),
        }
    }
}

/// How to look for the source of a file, for a stage of that many real pixels. An image is opened by what opens
/// the images of the window, if there is something already.
pub struct Sources(pub Rc<StartSource>);

type StartSource = dyn Fn(PathBuf, Size, Option<Arc<dyn ImageSource>>) -> Pending<Source>;

impl Global for Sources {}

impl Default for Sources {
    fn default() -> Self {
        Self(Rc::new(|path, stage, images| {
            start(path, stage, images, None)
        }))
    }
}

impl Sources {
    /// The first image of each window is opened by the worker that waits for it, if there is one.
    pub fn with(spare: Arc<Spare>) -> Self {
        Self(Rc::new(move |path, stage, images| {
            start(path, stage, images, Some(spare.clone()))
        }))
    }
}

/// The spare of the image workers, in the same sandbox as the others.
pub fn spare() -> Spare {
    Spare::new(|| ImageWorker::spare(std::env::current_exe().unwrap_or_default(), sandbox()))
}

/// Something that a disk takes its time to say. It is never waited for on the UI thread.
pub type Slow<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Whether a file with this name goes with the one that was opened.
pub type Belongs = fn(&Path) -> bool;

/// Where the files are.
pub trait Folders {
    /// The files that go with this one, in order. `belongs` says which ones, by their names.
    fn read(&self, file: PathBuf, belongs: Belongs) -> Slow<io::Result<FolderSequence>>;
    /// The folder after going that many files further on, without those that are not there any more.
    fn go(&self, folder: FolderSequence, steps: isize) -> Slow<FolderSequence>;
    /// The folder without its current file, which has been deleted, at the one that takes its place.
    fn leave(&self, folder: FolderSequence) -> Slow<Option<FolderSequence>>;
}

/// The folders of this computer. The tests use others.
struct Disk;

impl Folders for Disk {
    fn read(&self, file: PathBuf, belongs: Belongs) -> Slow<io::Result<FolderSequence>> {
        Box::pin(async move {
            let folder = file
                .parent()
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
            let files = folder::files(folder, belongs)?;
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

    fn leave(&self, folder: FolderSequence) -> Slow<Option<FolderSequence>> {
        Box::pin(async move { folder.without_current(|file| file.try_exists().unwrap_or(true)) })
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
    /// The songs that were opened together with it, which is the first one of them. If there are none, a song plays
    /// those of its folder.
    pub songs: Vec<PathBuf>,
    /// How it was, if it comes back after an update.
    pub back: Option<Back>,
}

/// How something that played was when Leview closed it.
pub struct Back {
    pub place: Place,
    /// The one of the songs, where the first one is the current one.
    pub queue: Option<Queue>,
}

impl Opening {
    /// Starts to open a file before there is a window, whose stage will have `stage` real pixels.
    pub fn early(path: PathBuf, stage: Size) -> Self {
        let early = Some(start(path.clone(), stage, None, None));
        Self {
            path,
            early,
            songs: Vec::new(),
            back: None,
        }
    }

    /// Whether it is for a music window, as far as its name says.
    pub fn is_song(&self) -> bool {
        !self.songs.is_empty() || family_of_name(&self.path) == Some(Family::Audio)
    }
}

impl From<PathBuf> for Opening {
    fn from(path: PathBuf) -> Self {
        Self {
            path,
            early: None,
            songs: Vec::new(),
            back: None,
        }
    }
}

/// Looks at the file in a thread of its own, because its disk may be slow, and starts the worker for it.
fn start(
    path: PathBuf,
    stage: Size,
    images: Option<Arc<dyn ImageSource>>,
    spare: Option<Arc<Spare>>,
) -> Pending<Source> {
    let (sender, pending) = oneshot::channel();
    // If there is no thread, the answer never arrives, which is an error.
    let _ = thread::Builder::new()
        .name("opening".to_owned())
        .spawn(move || sender.send(source(&path, stage, images, spare.as_deref())));
    pending
}

fn source(
    path: &Path,
    stage: Size,
    images: Option<Arc<dyn ImageSource>>,
    spare: Option<&Spare>,
) -> Result<Source, Error> {
    let program = std::env::current_exe()?;
    let family = match recognise(path) {
        Ok(format) => format.family,
        // Those that go with a song play even if it does not.
        Err(error) if family_of_name(path) == Some(Family::Audio) => {
            let (worker, news) = MediaWorker::start(program, Plays::Music);
            return Ok(Source::Music(Box::new(worker), news, Some(error)));
        }
        Err(error) => return Err(error),
    };
    match family {
        Family::Image => {
            let worker = images.unwrap_or_else(|| {
                let ready = spare.and_then(Spare::take);
                Arc::new(ready.unwrap_or_else(|| ImageWorker::start(program, sandbox())))
            });
            let opened = worker.open(path.to_owned(), stage);
            Ok(Source::Image(worker, opened))
        }
        Family::Video => {
            let (worker, news) = MediaWorker::start(program, Plays::Video);
            Ok(Source::Video(Box::new(worker), news))
        }
        Family::Audio => {
            let (worker, news) = MediaWorker::start(program, Plays::Music);
            Ok(Source::Music(Box::new(worker), news, None))
        }
    }
}

/// An answer that never arrives is one more error.
pub fn received<T>(answer: Result<Result<T, Error>, Canceled>) -> Result<T, Error> {
    answer.unwrap_or_else(|_| Err(Error::new(ErrorKind::Internal, "there is no worker")))
}

/// Files without workers or disks, for the tests.
#[cfg(test)]
pub mod testing {
    use std::cell::{Cell, RefCell};
    use std::sync::{Arc, Mutex};

    use futures_channel::mpsc::{Sender, channel};
    use gpui::App;

    use super::*;
    use crate::file_actions::testing::{FakeFiles, use_fake_actions};
    use crate::info::source::testing::{FakeFacts, use_fake_facts};
    use crate::viewer::image::testing::{Asked, FakeSource, Shared, never, now, pixels};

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
        fn read(&self, file: PathBuf, belongs: Belongs) -> Slow<io::Result<FolderSequence>> {
            let mut folder = self.0.lock().unwrap();
            folder.reads += 1;
            let (mut names, turn) = (folder.names.clone(), folder.turn());
            names.retain(|name| belongs(Path::new(name)));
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

        fn leave(&self, sequence: FolderSequence) -> Slow<Option<FolderSequence>> {
            let mut folder = self.0.lock().unwrap();
            let (gone, turn) = (folder.gone.clone(), folder.turn());
            Box::pin(async move {
                let _ = turn.await;
                sequence.without_current(|file| !gone.iter().any(|name| file.ends_with(name)))
            })
        }
    }

    type Answer = oneshot::Sender<Result<Song, Error>>;

    /// What was asked for of the tags, and what they say.
    #[derive(Default)]
    pub struct FakeTags {
        pub asked: Vec<(String, Option<Size>)>,
        /// Those whose tags end the process that reads them.
        pub traps: Vec<&'static str>,
        /// The songs without tags are not here.
        pub known: std::collections::HashMap<&'static str, leview_core::ipc::SongInfo>,
        /// Who waits for them, while a test holds them back.
        waiting: Vec<(PathBuf, Option<Size>, Answer)>,
        pub hold: bool,
    }

    impl FakeTags {
        fn song(&self, path: &Path, fit: Option<Size>) -> Song {
            let name = path.file_name().unwrap().to_str().unwrap();
            let info = self.known.get(name).cloned().unwrap_or_default();
            let cover = fit.and(info.cover).map(pixels);
            Song { info, cover }
        }

        /// Answers to who still waits.
        pub fn let_go(&mut self) {
            self.hold = false;
            for (path, fit, sender) in std::mem::take(&mut self.waiting) {
                let _ = sender.send(Ok(self.song(&path, fit)));
            }
        }
    }

    struct SharedTags(Arc<Mutex<FakeTags>>);

    impl SongSource for SharedTags {
        fn song(&self, path: PathBuf, fit: Option<Size>) -> Pending<Song> {
            let mut tags = self.0.lock().unwrap();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            tags.asked.push((name, fit));
            if tags.hold {
                let (sender, pending) = oneshot::channel();
                tags.waiting.push((path, fit, sender));
                return pending;
            }
            if tags.traps.iter().any(|name| path.ends_with(name)) {
                return now(Err(Error::new(ErrorKind::Internal, "a test")));
            }
            now(Ok(tags.song(&path, fit)))
        }
    }

    pub struct Fakes {
        pub tags: Arc<Mutex<FakeTags>>,
        pub images: Shared,
        pub folder: Arc<Mutex<FakeFolder>>,
        pub players: Rc<RefCell<Vec<FakeWorker>>>,
        pub facts: Arc<Mutex<FakeFacts>>,
        pub actions: Arc<Mutex<FakeFiles>>,
        /// The videos that are opened from now on never get to be known.
        pub hold_videos: Rc<Cell<bool>>,
    }

    /// Makes the windows use files that do not exist. The extension says which kind they are; `slow` is
    /// one that never gets to be known.
    pub fn use_fake_files(cx: &mut App) -> Fakes {
        let images = Arc::new(Mutex::new(Asked::default()));
        let players = Rc::new(RefCell::new(Vec::new()));
        let new_player = {
            let players = players.clone();
            move || {
                let told = Arc::default();
                let (news, receiver) = channel(16);
                let player = FakePlayer(Arc::clone(&told));
                players.borrow_mut().push(FakeWorker { told, news });
                (Box::new(player), receiver)
            }
        };
        let fakes = Fakes {
            tags: Arc::default(),
            images: images.clone(),
            folder: Arc::default(),
            players: players.clone(),
            facts: use_fake_facts(cx),
            actions: use_fake_actions(cx),
            hold_videos: Rc::default(),
        };
        cx.set_global(FolderSource(Rc::new(SharedFolder(fakes.folder.clone()))));
        let (tags, another) = (fakes.tags.clone(), new_player.clone());
        cx.set_global(MusicTools {
            player: Rc::new(move || {
                let (player, news) = another();
                (player, news)
            }),
            tags: Rc::new(move || Rc::new(SharedTags(tags.clone()))),
        });
        let hold_videos = fakes.hold_videos.clone();
        cx.set_global(Sources(Rc::new(move |path, stage, _| {
            match path.extension().and_then(|extension| extension.to_str()) {
                Some("png" | "gif") => {
                    let source = FakeSource(images.clone());
                    let opened = source.open(path, stage);
                    now(Ok(Source::Image(Arc::new(source), opened)))
                }
                Some("mp4") if hold_videos.get() => never(),
                Some("mp4") => {
                    let (player, news) = new_player();
                    now(Ok(Source::Video(player, news)))
                }
                Some("mp3" | "flac") => {
                    let (player, news) = new_player();
                    let is_broken = path.ends_with("broken.mp3");
                    let error = is_broken.then(|| Error::new(ErrorKind::Damaged, "a test"));
                    now(Ok(Source::Music(player, news, error)))
                }
                Some("slow") => never(),
                _ => now(Err(Error::new(ErrorKind::Unsupported, "a test"))),
            }
        })));
        fakes
    }
}
