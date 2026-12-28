//! Where the user left the long videos (FR-27). A thread of its own has the file, because nothing here waits for a disk.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, thread};

use futures_channel::oneshot;
use gpui::{App, Global};
use leview_core::history::{self, History, Read, Video};
use leview_core::{Error, ErrorKind, trace};

use crate::preferences::{Preferences, data_folder};
use crate::workers::Pending;

/// The longest wait for the last position to be written when Leview ends.
const LIMIT: Duration = Duration::from_secs(1);

/// A video that has been opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub video: Video,
    /// Where it was left the last time, if it was halfway.
    pub left_at: Option<u64>,
}

/// Who remembers it. The tests use another one.
pub trait Memory: Send + Sync {
    /// Which video is there, and where it was left.
    fn look(&self, path: PathBuf) -> Pending<Seen>;
    /// The user leaves a video at a point of its length, both in milliseconds.
    fn leave(&self, video: Video, position_ms: u64, duration_ms: u64);
    /// Whether nothing is remembered.
    fn is_empty(&self) -> Pending<bool>;
    /// Forgets everything.
    fn clear(&self) -> Pending<()>;
    /// Waits until all that was asked for is done. Call it when the program ends.
    fn flush(&self);
}

pub struct VideoHistory(pub Arc<dyn Memory>);

impl Global for VideoHistory {}

impl VideoHistory {
    pub fn of_user() -> Self {
        match data_folder() {
            Some(folder) => Self(Arc::new(Disk::new(folder.join(history::FILE)))),
            None => Self::default(),
        }
    }

    pub fn of(cx: &App) -> Arc<dyn Memory> {
        cx.global::<Self>().0.clone()
    }

    /// Whether the user wants it. Until that is known, nothing is remembered.
    pub fn is_on(cx: &App) -> bool {
        !Preferences::are_coming(cx) && Preferences::of(cx).video_history
    }
}

/// Before the program says otherwise, nothing is remembered.
impl Default for VideoHistory {
    fn default() -> Self {
        Self(Arc::new(Nobody))
    }
}

struct Nobody;

impl Memory for Nobody {
    fn look(&self, _: PathBuf) -> Pending<Seen> {
        oneshot::channel().1
    }

    fn leave(&self, _: Video, _: u64, _: u64) {}

    fn is_empty(&self) -> Pending<bool> {
        oneshot::channel().1
    }

    fn clear(&self) -> Pending<()> {
        oneshot::channel().1
    }

    fn flush(&self) {}
}

type Reply<T> = oneshot::Sender<Result<T, Error>>;

enum Task {
    Look(Video, Reply<Seen>),
    Leave(Video, u64, u64),
    IsEmpty(Reply<bool>),
    Clear(Reply<()>),
    Finish(Sender<()>),
}

/// The file of the user.
struct Disk {
    tasks: Sender<Task>,
}

impl Disk {
    fn new(path: PathBuf) -> Self {
        let (tasks, received) = mpsc::channel();
        // If there is no thread, nothing is remembered and nobody gets an answer.
        let _ = thread::Builder::new()
            .name("history".to_owned())
            .spawn(move || serve(&path, &received));
        Self { tasks }
    }

    fn ask<T>(&self, task: impl FnOnce(Reply<T>) -> Task) -> Pending<T> {
        let (reply, pending) = oneshot::channel();
        let _ = self.tasks.send(task(reply));
        pending
    }
}

impl Memory for Disk {
    fn look(&self, path: PathBuf) -> Pending<Seen> {
        let (reply, pending) = oneshot::channel();
        let tasks = self.tasks.clone();
        // The drive of the video may be slow, and the history of the others does not wait for it.
        let _ = thread::Builder::new()
            .name("video size".to_owned())
            .spawn(move || {
                let size = fs::metadata(&path).map(|file| file.len());
                // mpv does not open one whose name is not Unicode.
                let video = size.ok().zip(path.into_os_string().into_string().ok());
                if let Some((size, path)) = video {
                    let _ = tasks.send(Task::Look(Video { path, size }, reply));
                }
            });
        pending
    }

    fn leave(&self, video: Video, position_ms: u64, duration_ms: u64) {
        let _ = self
            .tasks
            .send(Task::Leave(video, position_ms, duration_ms));
    }

    fn is_empty(&self) -> Pending<bool> {
        self.ask(Task::IsEmpty)
    }

    fn clear(&self) -> Pending<()> {
        self.ask(Task::Clear)
    }

    fn flush(&self) {
        let (done, wait) = mpsc::channel();
        if self.tasks.send(Task::Finish(done)).is_ok() {
            let _ = wait.recv_timeout(LIMIT);
        }
    }
}

fn serve(path: &Path, tasks: &Receiver<Task>) {
    // It is read the first time that it is needed. If it cannot be, it is not written either.
    let mut known: Option<Read> = None;
    for task in tasks {
        if let Task::Finish(done) = task {
            let _ = done.send(());
            continue;
        }
        if known.is_none() {
            known = History::read(path)
                .inspect_err(|error| trace::failure("history_failed", error))
                .ok();
        }
        let Some(Read {
            history,
            is_damaged,
        }) = &mut known
        else {
            // Nobody gets an answer, which is an error.
            continue;
        };
        // What is left out could be the path of a video, and nobody would see it to forget it.
        if *is_damaged {
            *is_damaged = write(history, path).is_err();
        }
        match task {
            Task::Look(video, reply) => {
                let left_at = history.position_of(&video);
                let _ = reply.send(Ok(Seen { video, left_at }));
            }
            Task::Leave(video, position_ms, duration_ms) => {
                let now = SystemTime::now().duration_since(UNIX_EPOCH);
                let now = now.map_or(0, |now| now.as_millis() as u64);
                if history.leave(video, position_ms, duration_ms, now) {
                    let _ = write(history, path);
                    trace::event("history_written");
                }
            }
            Task::IsEmpty(reply) => {
                let _ = reply.send(Ok(history.is_empty() && !*is_damaged));
            }
            Task::Clear(reply) => {
                let before = history.clone();
                history.clear();
                let result = write(history, path);
                if result.is_ok() {
                    *is_damaged = false;
                } else {
                    // It is still there.
                    *history = before;
                }
                let _ = reply.send(result);
            }
            Task::Finish(_) => {}
        }
    }
}

fn write(history: &History, path: &Path) -> Result<(), Error> {
    history.write(path).map_err(|error| {
        trace::failure("history_failed", &error);
        Error::new(ErrorKind::Internal, error)
    })
}

#[cfg(test)]
pub mod testing {
    use std::sync::Mutex;

    use super::*;
    use crate::viewer::image::testing::{never, now};

    /// What was done, and what happens with it.
    #[derive(Default)]
    pub struct FakeMemory {
        pub history: History,
        /// Each video that was left: its path and the point.
        pub left: Vec<(String, u64)>,
        /// The drive of the videos does not answer.
        pub is_slow: bool,
        /// The file cannot be written.
        pub is_locked: bool,
    }

    /// The size of every video.
    pub const SIZE: u64 = 7;

    struct Shared(Arc<Mutex<FakeMemory>>);

    impl Memory for Shared {
        fn look(&self, path: PathBuf) -> Pending<Seen> {
            let memory = self.0.lock().unwrap();
            if memory.is_slow {
                return never();
            }
            let path = path.to_str().unwrap().to_owned();
            let video = Video { path, size: SIZE };
            let left_at = memory.history.position_of(&video);
            now(Ok(Seen { video, left_at }))
        }

        fn leave(&self, video: Video, position_ms: u64, duration_ms: u64) {
            let mut memory = self.0.lock().unwrap();
            memory.left.push((video.path.clone(), position_ms));
            memory.history.leave(video, position_ms, duration_ms, 0);
        }

        fn is_empty(&self) -> Pending<bool> {
            now(Ok(self.0.lock().unwrap().history.is_empty()))
        }

        fn clear(&self) -> Pending<()> {
            let mut memory = self.0.lock().unwrap();
            if memory.is_locked {
                return now(Err(Error::new(ErrorKind::Internal, "a test")));
            }
            memory.history.clear();
            now(Ok(()))
        }

        fn flush(&self) {}
    }

    pub fn use_fake_memory(cx: &mut App) -> Arc<Mutex<FakeMemory>> {
        let memory = Arc::<Mutex<FakeMemory>>::default();
        cx.set_global(VideoHistory(Arc::new(Shared(memory.clone()))));
        memory
    }
}

#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    const FILM: u64 = 90 * 60_000;
    const LEFT: u64 = 2_590_000;

    fn answer<T>(mut pending: Pending<T>) -> Option<Result<T, Error>> {
        for _ in 0..500 {
            match pending.try_recv() {
                Ok(Some(answer)) => return Some(answer),
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(oneshot::Canceled) => return None,
            }
        }
        panic!("there is no answer");
    }

    #[test]
    fn what_is_left_is_there_the_next_time_until_it_is_cleared() {
        let folder = env::temp_dir().join(format!("leview-memory-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (file, film) = (
            folder.join("data").join(history::FILE),
            folder.join("Film.mkv"),
        );
        fs::write(&film, "film").unwrap();

        let disk = Disk::new(file.clone());
        let seen = answer(disk.look(film.clone())).unwrap().unwrap();
        assert_eq!((seen.video.size, seen.left_at), (4, None));
        assert_eq!(answer(disk.look(folder.join("nothing.mkv"))), None);
        assert_eq!(answer(disk.is_empty()).unwrap(), Ok(true));
        assert!(!file.exists(), "nothing has been left");

        disk.leave(seen.video.clone(), LEFT, FILM);
        disk.flush();
        let other = Disk::new(file.clone());
        let upper = folder.join("FILM.MKV");
        let left = |disk: &Disk| answer(disk.look(upper.clone())).unwrap().unwrap().left_at;
        assert_eq!(left(&other), Some(LEFT));
        assert_eq!(answer(other.is_empty()).unwrap(), Ok(false));
        assert_eq!(answer(other.clear()).unwrap(), Ok(()));
        assert_eq!(left(&other), None);
        assert_eq!(left(&Disk::new(file.clone())), None);
        assert!(!fs::read_to_string(&file).unwrap().contains("Film"));

        // One that cannot be written says so, and nothing is lost.
        other.leave(seen.video, LEFT, FILM);
        other.flush();
        fs::create_dir(file.with_added_extension("new")).unwrap();
        assert!(answer(other.clear()).unwrap().is_err());
        assert_eq!(left(&other), Some(LEFT));
        fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn a_damaged_file_keeps_no_paths() {
        let folder = env::temp_dir().join(format!("leview-torn-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(history::FILE);
        let torn = r#"{"version":1,"entries":[{"path":"C:\\Film.mkv","#;
        fs::write(&file, torn).unwrap();
        // While it cannot be replaced, there is still something to clear.
        let new = file.with_added_extension("new");
        fs::create_dir(&new).unwrap();
        let disk = Disk::new(file.clone());
        assert_eq!(answer(disk.is_empty()).unwrap(), Ok(false));
        assert_eq!(fs::read_to_string(&file).unwrap(), torn);
        fs::remove_dir(new).unwrap();
        assert_eq!(answer(disk.is_empty()).unwrap(), Ok(true));
        assert!(!fs::read_to_string(&file).unwrap().contains("Film"));
        fs::remove_dir_all(folder).unwrap();
    }
}
