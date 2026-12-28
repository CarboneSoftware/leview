//! Who reads what the panel says: the disk, the image worker for the photos, and FFprobe for the rest. Nothing of a
//! file is parsed in this process.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;
use std::{fs, io, thread};

use futures_channel::oneshot;
use gpui::Global;
use leview_core::Error;
use leview_core::facts::{MediaFacts, PhotoFacts};
use leview_media::PROBE;
use leview_win::link;
use leview_win::locale::{Regional, language_name};

use crate::i18n::{Language, Texts};
use crate::opening::Slow;
use crate::preferences::sandbox;
use crate::workers::{ImageWorker, Pending};

/// What the disk says of a file, and how the user writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Basics {
    pub regional: Regional,
    /// Nothing if the disk does not answer.
    pub disk: Option<Disk>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    pub size: u64,
    pub created: Option<SystemTime>,
    pub modified: Option<SystemTime>,
}

/// What a video or a song says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    pub facts: MediaFacts,
    pub languages: Languages,
}

/// The names in English and in Spanish of the languages of its tracks, by their codes.
pub type Languages = HashMap<String, [Option<String>; 2]>;

/// The tests use another one.
pub trait FactSource {
    fn basics(&self, path: PathBuf) -> Slow<Basics>;
    fn photo(&self, path: PathBuf) -> Pending<PhotoFacts>;
    fn media(&self, path: PathBuf) -> Pending<Media>;
}

/// The files of this computer.
#[derive(Default)]
struct Files {
    /// One of the panel, because that of the window may be busy drawing. It has no process until the first photo.
    photos: OnceCell<ImageWorker>,
}

impl FactSource for Files {
    fn basics(&self, path: PathBuf) -> Slow<Basics> {
        Box::pin(async move { basics(&path) })
    }

    fn photo(&self, path: PathBuf) -> Pending<PhotoFacts> {
        // Without a program there is no process, and that is told as any other failure of one.
        let start = || ImageWorker::start(std::env::current_exe().unwrap_or_default(), sandbox());
        self.photos.get_or_init(start).metadata(path)
    }

    fn media(&self, path: PathBuf) -> Pending<Media> {
        let (sender, pending) = oneshot::channel();
        // FFprobe takes its time. If there is no thread, the answer never arrives, which is an error.
        let _ = thread::Builder::new()
            .name("details".to_owned())
            .spawn(move || {
                let answer = std::env::current_exe()
                    .map_err(Error::from)
                    .and_then(|program| {
                        media(&program.with_file_name(PROBE), &path, || {
                            sender.is_canceled()
                        })
                    });
                let _ = sender.send(answer);
            });
        pending
    }
}

pub fn basics(path: &Path) -> Basics {
    let disk = fs::metadata(path).map(|disk| Disk {
        size: disk.len(),
        created: disk.created().ok(),
        modified: disk.modified().ok(),
    });
    Basics {
        regional: Regional::of_user(),
        disk: disk.ok(),
    }
}

/// `probe` is the program of FFmpeg that says it.
pub fn media(probe: &Path, path: &Path, is_needless: impl Fn() -> bool) -> Result<Media, Error> {
    let facts = leview_media::probe(probe, path, is_needless)?;
    let audio = facts.audio.iter().map(|track| &track.language);
    let codes = audio.chain(facts.subtitles.iter().map(|track| &track.language));
    let languages = languages(codes.flatten());
    Ok(Media { facts, languages })
}

/// Never call it from the UI thread: Windows may have to load what knows them.
pub fn languages<'a>(codes: impl Iterator<Item = &'a String>) -> Languages {
    codes
        .map(|code| (code.clone(), ["en", "es"].map(|of| language_name(code, of))))
        .collect()
}

/// The name of a language in that of the texts, if it is known.
pub fn language_of<'a>(
    code: Option<&String>,
    languages: &'a Languages,
    texts: &Texts,
) -> Option<&'a String> {
    let [english, spanish] = languages.get(code?)?;
    match texts.language() {
        Language::English => english.as_ref(),
        Language::Spanish => spanish.as_ref(),
    }
}

type StartSource = dyn Fn() -> Rc<dyn FactSource>;
type OpenPage = dyn Fn(String) -> io::Result<()> + Send + Sync;

/// What the panels use.
pub struct InfoTools {
    pub facts: Rc<StartSource>,
    /// Opens the browser of the user. It waits for Windows.
    pub open_page: Arc<OpenPage>,
}

impl Global for InfoTools {}

impl InfoTools {
    pub fn windows() -> Self {
        Self {
            facts: Rc::new(|| Rc::new(Files::default())),
            open_page: Arc::new(link::open_page),
        }
    }
}

/// Before the program says otherwise nothing is read, and no browser opens.
impl Default for InfoTools {
    fn default() -> Self {
        Self {
            facts: Rc::new(|| Rc::new(Nobody)),
            open_page: Arc::new(|_| Err(io::ErrorKind::Unsupported.into())),
        }
    }
}

struct Nobody;

impl FactSource for Nobody {
    fn basics(&self, _: PathBuf) -> Slow<Basics> {
        Box::pin(std::future::pending())
    }

    fn photo(&self, _: PathBuf) -> Pending<PhotoFacts> {
        oneshot::channel().1
    }

    fn media(&self, _: PathBuf) -> Pending<Media> {
        oneshot::channel().1
    }
}

/// Details of files that do not exist, for the tests.
#[cfg(test)]
pub mod testing {
    use std::sync::Mutex;

    use gpui::App;
    use leview_core::ErrorKind;

    use super::*;

    /// What was asked for, and what it says.
    #[derive(Default)]
    pub struct FakeFacts {
        pub asked: Vec<String>,
        /// The files without details are not here.
        pub photos: HashMap<&'static str, PhotoFacts>,
        pub media: HashMap<&'static str, Media>,
        /// The pages that were opened.
        pub opened: Vec<String>,
        /// Whether nobody answers until `let_go`.
        pub hold: bool,
        waiting: Vec<oneshot::Sender<()>>,
    }

    impl FakeFacts {
        fn turn(&mut self) -> oneshot::Receiver<()> {
            let (sender, turn) = oneshot::channel();
            if self.hold {
                self.waiting.push(sender);
            }
            turn
        }

        pub fn let_go(&mut self) {
            self.hold = false;
            self.waiting.clear();
        }
    }

    struct Shared(Arc<Mutex<FakeFacts>>);

    fn answer<T>(known: Option<T>) -> Pending<T> {
        let (sender, pending) = oneshot::channel();
        let nothing = || Error::new(ErrorKind::Damaged, "a test");
        let _ = sender.send(known.ok_or_else(nothing));
        pending
    }

    fn name(path: &Path) -> String {
        path.file_name().unwrap().to_string_lossy().into_owned()
    }

    impl FactSource for Shared {
        fn basics(&self, path: PathBuf) -> Slow<Basics> {
            let mut facts = self.0.lock().unwrap();
            facts.asked.push(name(&path));
            let turn = facts.turn();
            Box::pin(async move {
                let _ = turn.await;
                let disk = Disk {
                    size: 5_000_000,
                    created: Some(SystemTime::UNIX_EPOCH),
                    modified: None,
                };
                Basics {
                    regional: Regional::named("en-US"),
                    disk: Some(disk),
                }
            })
        }

        fn photo(&self, path: PathBuf) -> Pending<PhotoFacts> {
            let facts = self.0.lock().unwrap();
            answer(facts.photos.get(name(&path).as_str()).cloned())
        }

        fn media(&self, path: PathBuf) -> Pending<Media> {
            let facts = self.0.lock().unwrap();
            answer(facts.media.get(name(&path).as_str()).cloned())
        }
    }

    pub fn use_fake_facts(cx: &mut App) -> Arc<Mutex<FakeFacts>> {
        let fakes = Arc::<Mutex<FakeFacts>>::default();
        let (facts, pages) = (fakes.clone(), fakes.clone());
        cx.set_global(InfoTools {
            facts: Rc::new(move || Rc::new(Shared(facts.clone()))),
            open_page: Arc::new(move |page| {
                pages.lock().unwrap().opened.push(page);
                Ok(())
            }),
        });
        fakes
    }
}
