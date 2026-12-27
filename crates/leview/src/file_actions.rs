//! What is done with the file of a window: copy it, show it in its folder and delete it (FR-07). All of it waits for
//! Windows, so none of it is called from the UI thread.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use gpui::Global;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use leview_core::picture::PIXEL_BYTES;
use leview_core::{Error, ErrorKind, trace};
use leview_win::clipboard::{self, Picture};
use leview_win::{recycle, shell};

pub use leview_win::recycle::{Fate, Judged, Outcome};

use crate::workers::Whole;

/// How long a file may still be in use by a process that has just ended, or by one that is reading its details.
const RELEASE: Duration = Duration::from_secs(2);
const AGAIN: Duration = Duration::from_millis(50);

/// Why something could not be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Another program does not let go of the clipboard.
    Clipboard,
    File(ErrorKind),
}

impl Reason {
    /// The key of its text.
    pub fn text(self) -> &'static str {
        match self {
            Self::Clipboard => "reason-clipboard",
            Self::File(ErrorKind::InUse) => "reason-in-use",
            Self::File(ErrorKind::NoPermission) => "reason-no-permission",
            Self::File(ErrorKind::NotFound) => "reason-not-found",
            Self::File(ErrorKind::TooLarge) => "reason-too-large",
            Self::File(ErrorKind::Damaged) => "reason-damaged",
            Self::File(ErrorKind::DiskFull) => "reason-disk-full",
            Self::File(ErrorKind::Unsupported | ErrorKind::Internal) => "reason-unknown",
        }
    }
}

impl From<Error> for Reason {
    fn from(error: Error) -> Self {
        trace::failure("file_action_failed", &error);
        Self::File(error.kind)
    }
}

impl From<io::Error> for Reason {
    fn from(error: io::Error) -> Self {
        Error::from(error).into()
    }
}

/// Who does it. The tests use another one.
pub trait Files: Send + Sync {
    /// Puts a file in the clipboard and, if there is one, its picture.
    fn copy(&self, path: PathBuf, picture: Option<Whole>) -> Result<(), Reason>;
    /// Opens the folder of a file with it selected.
    fn show(&self, path: PathBuf) -> Result<(), Reason>;
    /// Where a file goes if it is deleted, and which file it is.
    fn fate(&self, path: &Path) -> Result<Judged, Reason>;
    /// Whether it can be deleted now.
    fn check(&self, path: &Path) -> Result<(), Reason>;
    /// Deletes the file that the user was asked about, as the user was told.
    fn delete(&self, path: &Path, judged: Judged) -> Result<Outcome, Reason>;
}

pub struct FileTools(pub Arc<dyn Files>);

impl Global for FileTools {}

impl FileTools {
    pub fn windows() -> Self {
        Self(Arc::new(Windows))
    }
}

/// Before the program says otherwise, nothing is touched.
impl Default for FileTools {
    fn default() -> Self {
        Self(Arc::new(Nobody))
    }
}

struct Windows;

impl Files for Windows {
    fn copy(&self, path: PathBuf, picture: Option<Whole>) -> Result<(), Reason> {
        let picture = picture.map(for_others).transpose()?;
        clipboard::copy(path, picture).map_err(|error| {
            if error.kind() == io::ErrorKind::ResourceBusy {
                trace::failure("clipboard_busy", &error);
                Reason::Clipboard
            } else {
                error.into()
            }
        })
    }

    fn show(&self, path: PathBuf) -> Result<(), Reason> {
        Ok(shell::show_in_folder(path)?)
    }

    fn fate(&self, path: &Path) -> Result<Judged, Reason> {
        Ok(recycle::fate(path)?)
    }

    fn check(&self, path: &Path) -> Result<(), Reason> {
        Ok(recycle::check(path)?)
    }

    fn delete(&self, path: &Path, judged: Judged) -> Result<Outcome, Reason> {
        let start = Instant::now();
        loop {
            let result = match judged.fate {
                Fate::RecycleBin => recycle::recycle(path, judged.file),
                Fate::Nowhere => recycle::destroy(path, judged.file),
            };
            match result.map_err(Error::from) {
                Err(error) if error.kind == ErrorKind::InUse && start.elapsed() < RELEASE => {
                    sleep(AGAIN);
                }
                result => return Ok(result?),
            }
        }
    }
}

/// The picture as the clipboard takes it. It is made from pixels: no file is read here.
fn for_others(Whole { size, mut bytes }: Whole) -> Result<Picture, Error> {
    for pixel in bytes.as_chunks_mut::<PIXEL_BYTES>().0 {
        pixel.swap(0, 2);
    }
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&bytes, size[0], size[1], ExtendedColorType::Rgba8)
        .map_err(|error| Error::new(ErrorKind::Internal, error))?;
    Ok(Picture {
        size,
        rgba: bytes,
        png,
    })
}

struct Nobody;

const NOBODY: Reason = Reason::File(ErrorKind::Unsupported);

impl Files for Nobody {
    fn copy(&self, _: PathBuf, _: Option<Whole>) -> Result<(), Reason> {
        Err(NOBODY)
    }

    fn show(&self, _: PathBuf) -> Result<(), Reason> {
        Err(NOBODY)
    }

    fn fate(&self, _: &Path) -> Result<Judged, Reason> {
        Err(NOBODY)
    }

    fn check(&self, _: &Path) -> Result<(), Reason> {
        Err(NOBODY)
    }

    fn delete(&self, _: &Path, _: Judged) -> Result<Outcome, Reason> {
        Err(NOBODY)
    }
}

/// Files that nobody deletes, for the tests.
#[cfg(test)]
pub mod testing {
    use std::sync::Mutex;

    use gpui::App;
    use leview_win::recycle::FileId;

    use super::*;

    /// What was done, and what happens with it.
    #[derive(Default)]
    pub struct FakeFiles {
        /// In order: `copy a.png`, `copy a.png with 2x1`, `show`, `check`, `recycle` and `destroy`.
        pub done: Vec<String>,
        /// The drive has no Recycle Bin. With `loses_bin`, it is known when the file is about to go there.
        pub has_no_bin: bool,
        pub loses_bin: bool,
        /// Windows deletes for ever what it said that would go to the Recycle Bin.
        pub breaks_word: bool,
        /// Another file has taken its name since the user was asked.
        pub is_replaced: bool,
        /// Why each of the things that are done fails.
        pub failures: Vec<(&'static str, Reason)>,
    }

    impl FakeFiles {
        fn act(&mut self, what: &str, path: &Path, with: &str) -> Result<(), Reason> {
            let name = path.file_name().unwrap().to_string_lossy();
            self.done.push(format!("{what} {name}{with}"));
            let failure = self.failures.iter().find(|(of, _)| *of == what);
            failure.map_or(Ok(()), |(_, reason)| Err(*reason))
        }

        /// What was done since the last time.
        pub fn take(&mut self) -> Vec<String> {
            std::mem::take(&mut self.done)
        }
    }

    struct Shared(Arc<Mutex<FakeFiles>>);

    impl Files for Shared {
        fn copy(&self, path: PathBuf, picture: Option<Whole>) -> Result<(), Reason> {
            let with = picture.map_or_else(String::new, |picture| {
                format!(" with {}x{}", picture.size[0], picture.size[1])
            });
            self.0.lock().unwrap().act("copy", &path, &with)
        }

        fn show(&self, path: PathBuf) -> Result<(), Reason> {
            self.0.lock().unwrap().act("show", &path, "")
        }

        fn fate(&self, path: &Path) -> Result<Judged, Reason> {
            let mut files = self.0.lock().unwrap();
            // It is not something that is done.
            let result = files.act("ask", path, "");
            files.done.pop();
            result.map(|()| {
                let fate = if files.has_no_bin {
                    Fate::Nowhere
                } else {
                    Fate::RecycleBin
                };
                Judged {
                    fate,
                    file: FileId::default(),
                }
            })
        }

        fn check(&self, path: &Path) -> Result<(), Reason> {
            self.0.lock().unwrap().act("check", path, "")
        }

        fn delete(&self, path: &Path, judged: Judged) -> Result<Outcome, Reason> {
            let mut files = self.0.lock().unwrap();
            let what = match judged.fate {
                Fate::RecycleBin => "recycle",
                Fate::Nowhere => "destroy",
            };
            files.act(what, path, "")?;
            if std::mem::take(&mut files.is_replaced) {
                return Ok(Outcome::AskAgain);
            }
            if judged.fate == Fate::RecycleBin && files.loses_bin {
                files.has_no_bin = true;
                return Ok(Outcome::AskAgain);
            }
            Ok(Outcome::Gone(if files.breaks_word {
                Fate::Nowhere
            } else {
                judged.fate
            }))
        }
    }

    pub fn use_fake_actions(cx: &mut App) -> Arc<Mutex<FakeFiles>> {
        let files = Arc::<Mutex<FakeFiles>>::default();
        cx.set_global(FileTools(Arc::new(Shared(files.clone()))));
        files
    }
}

#[cfg(test)]
mod tests {
    use image::GenericImageView;

    use super::*;

    #[test]
    fn a_picture_is_the_same_in_both_forms() {
        // A red pixel and a half transparent blue one.
        let whole = Whole {
            size: [2, 1],
            bytes: vec![0, 0, 255, 255, 200, 0, 0, 128],
        };
        let Picture { size, rgba, png } = for_others(whole).unwrap();
        assert_eq!(size, [2, 1]);
        assert_eq!(rgba, [255, 0, 0, 255, 0, 0, 200, 128]);
        let read = image::load_from_memory(&png).unwrap();
        assert_eq!(read.dimensions(), (2, 1));
        assert_eq!(read.to_rgba8().into_raw(), rgba);
    }

    #[test]
    fn a_locked_file_is_waited_for_and_then_deleted() {
        let folder = std::env::temp_dir().join(format!("leview-actions-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("song.txt");
        std::fs::write(&path, "text").unwrap();
        // This is what the media worker does until its process ends.
        use std::os::windows::fs::OpenOptionsExt;
        let judged = Judged {
            fate: Fate::Nowhere,
            ..Windows.fate(&path).unwrap()
        };
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        assert_eq!(Windows.check(&path), Err(Reason::File(ErrorKind::InUse)));
        let release = std::thread::spawn(move || {
            sleep(Duration::from_millis(300));
            drop(lock);
        });
        assert_eq!(
            Windows.delete(&path, judged),
            Ok(Outcome::Gone(Fate::Nowhere))
        );
        release.join().unwrap();
        assert!(!path.exists());
        assert_eq!(
            Windows.delete(&path, judged),
            Err(Reason::File(ErrorKind::NotFound))
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
