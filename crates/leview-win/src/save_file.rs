//! Writes files without ever leaving half of one: everything goes to a temporary file beside the final place, which takes
//! it only when it is whole (architecture, section 5.8). None of this can be called from the UI thread.

use std::collections::hash_map::RandomState;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use leview_core::trace;
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, ERROR_HANDLE_EOF,
    ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_LOCK_VIOLATION, ERROR_NOT_SUPPORTED,
    ERROR_SHARING_VIOLATION, ERROR_UNABLE_TO_MOVE_REPLACEMENT_2, ERROR_UNABLE_TO_REMOVE_REPLACED,
    GENERIC_READ, GENERIC_WRITE,
};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_DISPOSITION_INFO, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FileDispositionInfo, FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard,
    GetDiskFreeSpaceExW, MOVEFILE_WRITE_THROUGH, MoveFileExW, REPLACE_FILE_FLAGS, ReplaceFileW,
    WIN32_FIND_STREAM_DATA,
};
use windows::core::{HRESULT, PCWSTR};

use crate::file::{FileId, id_of, mark_as_deleted, open_link, plain, set};
use crate::wide;

/// What Leview calls the files that are not whole yet.
const TEMPORARY: &str = "leview-tmp";
/// The longest name of a file, in UTF-16 units.
const NAME_UNITS: usize = 255;
/// How long another program, such as an antivirus that looks at every new file, may keep one.
const RELEASE: Duration = Duration::from_secs(2);
const AGAIN: Duration = Duration::from_millis(50);

/// What there is in the final place, as far as the user knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Nothing.
    Free,
    /// This file, which the user has agreed to lose.
    Over(FileId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The new file is in its place.
    Done {
        /// The old one, with another name, if Windows did not let it be deleted.
        leftover: Option<PathBuf>,
    },
    /// Nothing was touched, because this file is there and the user does not know it.
    Taken(FileId),
    /// Nothing was touched, because nobody wants it any more.
    Cancelled,
    /// Windows failed halfway and nothing has the name any more. Both files are whole, with these other names.
    Aside {
        old: PathBuf,
        new: PathBuf,
        /// Without it, it could not be looked at how they are: the old one may also be in its place.
        is_certain: bool,
    },
}

impl Outcome {
    const DONE: Self = Self::Done { leftover: None };
}

/// What Windows does when a file takes its place. A test makes it fail.
trait Steps {
    /// Fails if there is something in the new place.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Gives to `new` the name and the permissions of `old`, which stays as `aside`.
    fn replace(&self, old: &Path, new: &Path, aside: &Path) -> io::Result<()>;
    fn delete(&self, file: &File) -> io::Result<()>;
    /// Which file is there.
    fn look(&self, path: &Path) -> io::Result<Option<FileId>>;
}

struct Windows;

impl Steps for Windows {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        rename(from, to)
    }

    fn replace(&self, old: &Path, new: &Path, aside: &Path) -> io::Result<()> {
        replace(old, new, aside)
    }

    fn delete(&self, file: &File) -> io::Result<()> {
        mark_as_deleted(file)
    }

    fn look(&self, path: &Path) -> io::Result<Option<FileId>> {
        identify(path)
    }
}

/// Which file has that name, if there is one.
pub fn identify(path: &Path) -> io::Result<Option<FileId>> {
    match open_link(&target_of(path), FILE_READ_ATTRIBUTES.0) {
        Ok(file) => id_of(&file).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// How many bytes the user can still write in the folder of a file.
pub fn room_for(path: &Path) -> io::Result<u64> {
    let target = target_of(path);
    let folder = target
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    // It wants the last bar in the names of the network.
    let folder = wide(verbatim(folder).join(""));
    let mut room = 0;
    // SAFETY: the name ends with a zero, and the number is ours. Both live until the call returns.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(folder.as_ptr()), Some(&mut room), None, None) }
        .map_err(plain)?;
    Ok(room)
}

/// A file that is being written. If it is not finished it goes away, even if Leview ends before. That can wait for another
/// program, so it has to be dropped where it was written.
pub struct NewFile {
    /// Nothing once it is whole.
    file: Option<File>,
    path: PathBuf,
    /// Its final place.
    target: PathBuf,
    /// It is whole, and the user needs it although it is not in its place.
    is_kept: bool,
}

impl NewFile {
    /// Creates it in the folder of `target`, which has to be there. What is in `target` is not touched.
    pub fn create(target: &Path) -> io::Result<Self> {
        const ATTEMPTS: usize = 100;
        let target = target_of(target);
        let mut error = io::Error::from(io::ErrorKind::AlreadyExists);
        for _ in 0..ATTEMPTS {
            let path = target.with_file_name(temporary_name(&target)?);
            let file = OpenOptions::new()
                .access_mode(GENERIC_WRITE.0 | DELETE.0 | FILE_READ_ATTRIBUTES.0)
                .create_new(true)
                .write(true)
                // Nobody has to see it before it is whole.
                .share_mode(0)
                .open(verbatim(&path));
            match file {
                Ok(file) => {
                    // Windows removes it when it closes, whatever happens to this process. A drive that does not know how
                    // leaves it to `drop`.
                    if let Err(error) = go_when_closed(&file, true) {
                        trace::failure("temporary_not_marked", &error);
                    }
                    return Ok(Self {
                        file: Some(file),
                        path,
                        target,
                        is_kept: false,
                    });
                }
                Err(taken) if taken.kind() == io::ErrorKind::AlreadyExists => error = taken,
                Err(error) => return Err(error),
            }
        }
        Err(error)
    }

    /// Where to write. A file that is finished has nothing to give.
    pub fn file(&self) -> io::Result<&File> {
        self.file
            .as_ref()
            .ok_or_else(|| io::Error::other("the file is finished"))
    }

    /// Puts the file in its place, once all of it is on the disk. The file that it replaces is never opened to write in
    /// it, and leaves its permissions and its date of creation to the new one.
    ///
    /// To put a large file on the disk takes seconds, and another program can make it wait, so `is_cancelled` is asked just
    /// before each time that a file would change its name.
    pub fn finish(self, place: Place, is_cancelled: impl Fn() -> bool) -> io::Result<Outcome> {
        self.finish_by(&Windows, place, &is_cancelled)
    }

    fn finish_by(
        mut self,
        steps: &impl Steps,
        place: Place,
        is_cancelled: &dyn Fn() -> bool,
    ) -> io::Result<Outcome> {
        let Some(file) = self.file.take() else {
            return Err(io::Error::other("the file is finished"));
        };
        file.sync_all()?;
        if is_cancelled() {
            return Ok(Outcome::Cancelled);
        }
        go_when_closed(&file, false)?;
        drop(file);
        match place {
            Place::Free => self.take_free(steps, is_cancelled),
            Place::Over(known) => self.take_over(steps, known, is_cancelled),
        }
        // If it did not take its place, it goes away with `self`.
    }

    fn take_free(
        &self,
        steps: &impl Steps,
        is_cancelled: &dyn Fn() -> bool,
    ) -> io::Result<Outcome> {
        let result = patiently_unless(is_cancelled, &BUSY, || {
            steps.rename(&self.path, &self.target)
        });
        match result {
            Ok(None) => Ok(Outcome::Cancelled),
            Ok(Some(())) => Ok(Outcome::DONE),
            Err(error) if is(&error, &[ERROR_ALREADY_EXISTS.0, ERROR_FILE_EXISTS.0]) => {
                // It has appeared since it was looked at. If it has gone away again, that is an error.
                identify(&self.target)?.map_or(Err(error), |file| Ok(Outcome::Taken(file)))
            }
            Err(error) => Err(error),
        }
    }

    fn take_over(
        &mut self,
        steps: &impl Steps,
        known: FileId,
        is_cancelled: &dyn Fn() -> bool,
    ) -> io::Result<Outcome> {
        let mut options = OpenOptions::new();
        options
            .access_mode(GENERIC_READ.0 | DELETE.0)
            // From here on nobody can write in it.
            .share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0);
        let opened = patiently_unless(is_cancelled, &BUSY, || options.open(verbatim(&self.target)));
        let old = match opened {
            Ok(Some(old)) => old,
            Ok(None) => return Ok(Outcome::Cancelled),
            // The user agreed to lose it, and it is already lost.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return self.take_free(steps, is_cancelled);
            }
            Err(error) => return Err(error),
        };
        let current = id_of(&old)?;
        if current != known {
            return Ok(Outcome::Taken(current));
        }
        // Without a name for the old one, Windows can lose it if it fails halfway.
        let aside = self.target.with_file_name(temporary_name(&self.target)?);
        let replaced = patiently_unless(is_cancelled, &BUSY, || {
            steps.replace(&self.target, &self.path, &aside)
        });
        match replaced {
            Ok(Some(())) => {}
            // Both files are still as they were.
            Ok(None) => return Ok(Outcome::Cancelled),
            Err(error) => return self.put_back(steps, known, aside, error),
        }
        // This is still the old file, now with the other name. An antivirus may be looking at it.
        let deleted = patiently(&HELD, || steps.delete(&old));
        Ok(Outcome::Done {
            leftover: deleted
                .inspect_err(|error| trace::failure("old_file_stays", error))
                .err()
                .map(|_| aside),
        })
    }

    /// Leaves the old file with its name after a failure of Windows, which says `error`.
    fn put_back(
        &mut self,
        steps: &impl Steps,
        known: FileId,
        aside: PathBuf,
        error: io::Error,
    ) -> io::Result<Outcome> {
        // Whether it is the old one. Nothing if it cannot be known, such as when the network is gone.
        let is_old = |path: &Path| {
            let there = steps.look(path).ok()?;
            Some(there.is_some_and(|there| there.is_same_file(&known)))
        };
        if is_old(&self.target) == Some(true) {
            return Err(error);
        }
        // Windows says with a number that the old file has the other name, but it is looked at anyway.
        let says_so = is(&error, &[ERROR_UNABLE_TO_MOVE_REPLACEMENT_2.0]);
        let is_aside = is_old(&aside);
        // If only the old file can have that name, giving it back its own does no harm.
        let back = patiently(&BUSY, || steps.rename(&aside, &self.target));
        match back {
            Ok(()) => Err(error),
            Err(failure) => {
                trace::failure("original_aside", &failure);
                self.is_kept = true;
                Ok(Outcome::Aside {
                    old: aside,
                    new: self.path.clone(),
                    is_certain: says_so || is_aside == Some(true),
                })
            }
        }
    }
}

impl Drop for NewFile {
    fn drop(&mut self) {
        // Closed first, because nobody else can touch it while it is open.
        self.file = None;
        if !self.is_kept {
            // It is almost always gone, or in its place under its own name. If not, an antivirus may be looking at it.
            let path = verbatim(&self.path);
            match patiently(&HELD, || fs::remove_file(&path)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    trace::failure("temporary_stays", &error);
                }
                _ => {}
            }
        }
    }
}

/// The file itself, if the path is a link to it: a link would be replaced, and the file would stay as it was.
fn target_of(path: &Path) -> PathBuf {
    let is_link = fs::symlink_metadata(path).is_ok_and(|data| data.is_symlink());
    let real = is_link.then(|| fs::canonicalize(path).ok()).flatten();
    real.unwrap_or_else(|| path.to_owned())
}

/// `.<name>.<random>.leview-tmp`. A name that is too long loses its end.
fn temporary_name(target: &Path) -> io::Result<OsString> {
    let name = target
        .file_name()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    // Each of these is made with other random numbers.
    let random = RandomState::new().build_hasher().finish();
    let end = format!(".{random:016x}.{TEMPORARY}");
    let units = name.encode_wide().take(NAME_UNITS - 1 - end.len());
    let mut whole = OsString::from(".");
    whole.push(OsString::from_wide(&units.collect::<Vec<_>>()));
    whole.push(end);
    Ok(whole)
}

/// Whether Windows removes a file when its last handle closes.
fn go_when_closed(file: &File, goes: bool) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: goes };
    // SAFETY: the structure is that of the class.
    unsafe { set(file, FileDispositionInfo, &info) }.map_err(plain)
}

/// Fails if there is something in the new place.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (wide(verbatim(from)), wide(verbatim(to)));
    // SAFETY: both texts end with a zero and live until the call returns.
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(plain)
}

fn replace(old: &Path, new: &Path, aside: &Path) -> io::Result<()> {
    let [old, new, aside] = [old, new, aside].map(|path| wide(verbatim(path)));
    // SAFETY: the three texts end with a zero and live until the call returns.
    unsafe {
        ReplaceFileW(
            PCWSTR(old.as_ptr()),
            PCWSTR(new.as_ptr()),
            PCWSTR(aside.as_ptr()),
            REPLACE_FILE_FLAGS(0),
            None,
            None,
        )
    }
    .map_err(plain)
}

/// Takes away what a file has beside its content, which some programs use for a small copy of the picture. Windows gives it
/// to the file that takes the place of another one. The mark of those that come from the Internet stays. If one cannot be
/// deleted it goes on with the others, and then it is an error.
pub fn forget_streams(path: &Path) -> io::Result<()> {
    const MARK: &str = "Zone.Identifier";
    let path = verbatim(&target_of(path));
    let name = wide(&path);
    let mut found = WIN32_FIND_STREAM_DATA::default();
    // SAFETY: the name ends with a zero, and the structure is the one that the level asks for. Both live until the call
    // returns.
    let search = unsafe {
        FindFirstStreamW(
            PCWSTR(name.as_ptr()),
            FindStreamInfoStandard,
            (&raw mut found).cast(),
            None,
        )
    };
    let search = match search {
        Ok(search) => search,
        // The drive does not know of them.
        Err(error)
            if [
                ERROR_HANDLE_EOF,
                ERROR_INVALID_PARAMETER,
                ERROR_INVALID_FUNCTION,
                ERROR_NOT_SUPPORTED,
            ]
            .map(HRESULT::from)
            .contains(&error.code()) =>
        {
            return Ok(());
        }
        Err(error) => return Err(plain(error)),
    };
    let mut names = Vec::new();
    loop {
        names.push(found.cStreamName);
        // SAFETY: the search is open, and the structure is ours.
        if unsafe { FindNextStreamW(search, (&raw mut found).cast()) }.is_err() {
            break;
        }
    }
    // SAFETY: it is open, and nobody uses it after this.
    unsafe {
        let _ = FindClose(search);
    }
    let mut result = Ok(());
    for name in names {
        let end = name.iter().position(|unit| *unit == 0);
        let name = OsString::from_wide(&name[..end.unwrap_or(name.len())]);
        // `:name:$DATA`, and without a name it is the content.
        let text = name.to_string_lossy();
        if text.starts_with("::") || text.starts_with(&format!(":{MARK}:")) {
            continue;
        }
        let mut whole = path.as_os_str().to_owned();
        whole.push(name);
        result = result.and(patiently(&HELD, || fs::remove_file(&whole)));
    }
    result
}

/// What Windows says while another program is using a file.
const BUSY: [u32; 3] = [
    ERROR_SHARING_VIOLATION.0,
    ERROR_LOCK_VIOLATION.0,
    // Both files are still as they were.
    ERROR_UNABLE_TO_REMOVE_REPLACED.0,
];
/// The same when it is deleted. The last one is of a file that is in the memory of a program.
const HELD: [u32; 3] = [
    ERROR_SHARING_VIOLATION.0,
    ERROR_LOCK_VIOLATION.0,
    ERROR_ACCESS_DENIED.0,
];

/// Tries again for a while if the error is one of these.
fn patiently<T>(busy: &[u32], attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let done = patiently_unless(&|| false, busy, attempt)?;
    done.ok_or_else(|| io::Error::from(io::ErrorKind::Interrupted))
}

/// The same, but it does nothing any more, and says so with nothing, once `is_cancelled` says that nobody wants it.
fn patiently_unless<T>(
    is_cancelled: &dyn Fn() -> bool,
    busy: &[u32],
    mut attempt: impl FnMut() -> io::Result<T>,
) -> io::Result<Option<T>> {
    let start = Instant::now();
    loop {
        if is_cancelled() {
            return Ok(None);
        }
        match attempt() {
            Err(error) if is(&error, busy) && start.elapsed() < RELEASE => sleep(AGAIN),
            Err(error) if is(&error, busy) => {
                return Err(io::Error::from_raw_os_error(
                    ERROR_SHARING_VIOLATION.0 as i32,
                ));
            }
            result => return result.map(Some),
        }
    }
}

/// Whether an error is one of these of Windows.
fn is(error: &io::Error, codes: &[u32]) -> bool {
    let code = error.raw_os_error();
    codes.iter().any(|known| code == Some(*known as i32))
}

/// The path in the form that has no limit of 260 letters, which the functions of Windows have if the user has not
/// changed it. One that is not whole stays as it is.
fn verbatim(path: &Path) -> PathBuf {
    let text: Vec<u16> = path.as_os_str().encode_wide().collect();
    let starts = |prefix: &str| {
        let prefix: Vec<u16> = prefix.encode_utf16().collect();
        text.starts_with(&prefix)
    };
    if starts(r"\\?\") || starts(r"\\.\") || !path.is_absolute() {
        return path.to_owned();
    }
    // It resolves the dots and the bars, which are not understood in that form.
    let Ok(path) = std::path::absolute(path) else {
        return path.to_owned();
    };
    let mut whole = OsString::from(r"\\?\");
    if starts(r"\\") {
        whole.push(r"UNC\");
        let rest: Vec<u16> = path.as_os_str().encode_wide().skip(2).collect();
        whole.push(OsString::from_wide(&rest));
    } else {
        whole.push(path);
    }
    whole.into()
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::io::AsHandle;

    use leview_core::{Error, ErrorKind};
    use windows::Win32::Foundation::WIN32_ERROR;

    use super::*;
    use crate::raw;
    use crate::recycle::TrialFolder;

    fn folder(name: &str) -> TrialFolder {
        TrialFolder::new(&format!("save-{name}")).unwrap()
    }

    fn begin(target: &Path, text: &str) -> NewFile {
        let new = NewFile::create(target).unwrap();
        new.file().unwrap().write_all(text.as_bytes()).unwrap();
        new
    }

    fn names(folder: &TrialFolder) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn a_new_file_appears_when_it_is_whole() {
        let folder = folder("new");
        let target = folder.path().join("Añil 日本.jpg");
        assert_eq!(identify(&target).unwrap(), None);
        let new = begin(&target, "whole");
        assert!(!target.exists());
        let [temporary] = &names(&folder)[..] else {
            panic!("{:?}", names(&folder));
        };
        assert!(temporary.starts_with(".Añil 日本.jpg.") && temporary.ends_with(".leview-tmp"));
        assert_eq!(new.finish(Place::Free, || false).unwrap(), Outcome::DONE);
        assert_eq!(names(&folder), ["Añil 日本.jpg"]);
        assert_eq!(read(&target), "whole");
        assert!(identify(&target).unwrap().is_some());
    }

    #[test]
    fn the_room_of_a_disk_is_known() {
        let folder = folder("room");
        assert!(room_for(&folder.path().join("a.mp4")).unwrap() > 0);
        assert!(room_for(&folder.path().join("none").join("a.mp4")).is_err());
    }

    #[test]
    fn a_file_that_is_not_finished_leaves_nothing() {
        let folder = folder("dropped");
        let target = folder.path().join("a.jpg");
        fs::write(&target, "original").unwrap();
        drop(begin(&target, "half"));
        assert_eq!(names(&folder), ["a.jpg"]);

        // As if the process had ended: only the handle closes.
        let mut new = begin(&target, "half");
        new.path = PathBuf::new();
        assert_eq!(names(&folder).len(), 2);
        drop(new.file.take());
        assert_eq!(names(&folder), ["a.jpg"]);
        assert_eq!(read(&target), "original");
    }

    #[test]
    fn a_file_that_appears_meanwhile_is_not_overwritten() {
        let folder = folder("appears");
        let target = folder.path().join("a.jpg");
        let new = begin(&target, "new");
        fs::write(&target, "of another program").unwrap();
        let outcome = new.finish(Place::Free, || false).unwrap();
        let there = identify(&target).unwrap().unwrap();
        assert_eq!(outcome, Outcome::Taken(there));
        assert_eq!(read(&target), "of another program");
        assert_eq!(names(&folder), ["a.jpg"]);

        // The user has said yes.
        let new = begin(&target, "new");
        assert_eq!(
            new.finish(Place::Over(there), || false).unwrap(),
            Outcome::DONE
        );
        assert_eq!(read(&target), "new");
        assert_eq!(names(&folder), ["a.jpg"]);
    }

    /// Windows puts in the new file what the old one had beside its content (BR-04).
    #[test]
    fn what_a_file_has_beside_its_content_can_be_taken_away() {
        let folder = folder("streams");
        let target = folder.path().join("a.jpg");
        let beside = |name: &str| folder.path().join(format!("a.jpg:{name}"));
        fs::write(&target, "original").unwrap();
        fs::write(beside("small copy"), "of the original").unwrap();
        fs::write(beside("Zone.Identifier"), "[ZoneTransfer]").unwrap();
        let known = identify(&target).unwrap().unwrap();
        let new = begin(&target, "new");
        assert_eq!(
            new.finish(Place::Over(known), || false).unwrap(),
            Outcome::DONE
        );
        assert!(fs::exists(beside("small copy")).unwrap());
        forget_streams(&target).unwrap();
        assert!(!fs::exists(beside("small copy")).unwrap());
        assert_eq!(read(&beside("Zone.Identifier")), "[ZoneTransfer]");
        assert_eq!(read(&target), "new");
        forget_streams(&target).unwrap();
    }

    #[test]
    fn what_cannot_be_taken_away_is_told_and_the_rest_goes() {
        let folder = folder("held-streams");
        let target = folder.path().join("a.jpg");
        let beside = |name: &str| folder.path().join(format!("a.jpg:{name}"));
        fs::write(&target, "new").unwrap();
        for name in ["first", "held", "last"] {
            fs::write(beside(name), "of the original").unwrap();
        }
        // Nobody can delete it meanwhile.
        let hold = || {
            let mut options = OpenOptions::new();
            options.read(true).share_mode(FILE_SHARE_READ.0);
            options.open(beside("held")).unwrap()
        };
        let held = hold();
        assert!(forget_streams(&target).is_err());
        let is_there = |name| fs::exists(beside(name)).unwrap();
        assert!(!is_there("first") && !is_there("last"));
        drop(held);
        assert!(is_there("held"));
        // One that is let go soon is waited for.
        let held = hold();
        let letting_go = std::thread::spawn(move || {
            sleep(Duration::from_millis(300));
            drop(held);
        });
        forget_streams(&target).unwrap();
        letting_go.join().unwrap();
        assert!(!is_there("held"));
        assert_eq!(read(&target), "new");
    }

    #[test]
    fn a_file_that_changes_meanwhile_is_not_replaced() {
        let folder = folder("changes");
        let target = folder.path().join("a.jpg");
        fs::write(&target, "original").unwrap();
        let known = identify(&target).unwrap().unwrap();
        let new = begin(&target, "new");
        let later = std::time::SystemTime::now() + Duration::from_secs(60);
        let file = OpenOptions::new().write(true).open(&target).unwrap();
        file.set_modified(later).unwrap();
        drop(file);
        let Outcome::Taken(current) = new.finish(Place::Over(known), || false).unwrap() else {
            panic!("it was replaced");
        };
        assert!(current != known && current.is_same_file(&known));
        assert_eq!(read(&target), "original");

        // Another file with its name.
        let other = folder.path().join("b.jpg");
        fs::write(&other, "other").unwrap();
        let new = begin(&target, "new");
        fs::rename(&other, &target).unwrap();
        let Outcome::Taken(current) = new.finish(Place::Over(current), || false).unwrap() else {
            panic!("it was replaced");
        };
        assert!(!current.is_same_file(&known));
        assert_eq!(read(&target), "other");
        assert_eq!(names(&folder), ["a.jpg"]);

        // One that is gone does not stop anything.
        let new = begin(&target, "new");
        fs::remove_file(&target).unwrap();
        assert_eq!(
            new.finish(Place::Over(current), || false).unwrap(),
            Outcome::DONE
        );
        assert_eq!(read(&target), "new");
    }

    /// The date of creation stands for all that a file has besides its contents.
    #[test]
    fn the_new_file_keeps_what_the_old_one_was() {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::Storage::FileSystem::SetFileTime;

        let folder = folder("keeps");
        let target = folder.path().join("a.jpg");
        fs::write(&target, "original").unwrap();
        let file = OpenOptions::new().write(true).open(&target).unwrap();
        let old = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0x01C0_0000,
        };
        // SAFETY: the file is open, and Windows only reads the date.
        unsafe { SetFileTime(raw(file.as_handle()), Some(&old), None, None).unwrap() };
        drop(file);
        let created = target.metadata().unwrap().creation_time();
        let known = identify(&target).unwrap().unwrap();
        let outcome = begin(&target, "new")
            .finish(Place::Over(known), || false)
            .unwrap();
        assert_eq!(outcome, Outcome::DONE);
        assert_eq!(target.metadata().unwrap().creation_time(), created);
        assert_eq!(read(&target), "new");
        assert_eq!(names(&folder), ["a.jpg"]);
    }

    #[test]
    fn a_file_in_use_stays_as_it_was_and_says_so() {
        let folder = folder("in-use");
        let target = folder.path().join("a.jpg");
        fs::write(&target, "original").unwrap();
        let known = identify(&target).unwrap().unwrap();
        // One that lets nobody delete it, and one that is writing.
        for (access, share) in [(GENERIC_READ.0, FILE_SHARE_READ.0), (GENERIC_WRITE.0, 7)] {
            let lock = OpenOptions::new()
                .access_mode(access)
                .share_mode(share)
                .open(&target)
                .unwrap();
            let error = begin(&target, "new")
                .finish(Place::Over(known), || false)
                .unwrap_err();
            assert_eq!(Error::from(error).kind, ErrorKind::InUse);
            drop(lock);
            assert_eq!(read(&target), "original");
            assert_eq!(names(&folder), ["a.jpg"]);
        }

        // One that is only reading it, as Leview does, goes on with what it had.
        let mut reader = crate::file::open(&target).unwrap();
        let outcome = begin(&target, "new")
            .finish(Place::Over(known), || false)
            .unwrap();
        assert_eq!(outcome, Outcome::DONE);
        let mut text = String::new();
        io::Read::read_to_string(&mut reader, &mut text).unwrap();
        assert_eq!((text.as_str(), read(&target).as_str()), ("original", "new"));
        drop(reader);
        assert_eq!(names(&folder), ["a.jpg"]);
    }

    /// An antivirus looks at a file for a moment.
    #[test]
    fn a_file_that_is_let_go_soon_is_waited_for() {
        let folder = folder("soon");
        let target = folder.path().join("a.jpg");
        fs::write(&target, "original").unwrap();
        let known = identify(&target).unwrap().unwrap();
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(&target)
            .unwrap();
        let release = std::thread::spawn(move || {
            sleep(Duration::from_millis(300));
            drop(lock);
        });
        let outcome = begin(&target, "new")
            .finish(Place::Over(known), || false)
            .unwrap();
        release.join().unwrap();
        assert_eq!(outcome, Outcome::DONE);
        assert_eq!(read(&target), "new");
    }

    #[test]
    fn a_read_only_file_is_not_replaced() {
        let folder = folder("read-only");
        let target = folder.path().join("a.jpg");
        fs::write(&target, "original").unwrap();
        let mut permissions = target.metadata().unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&target, permissions.clone()).unwrap();
        let known = identify(&target).unwrap().unwrap();
        let error = begin(&target, "new")
            .finish(Place::Over(known), || false)
            .unwrap_err();
        assert_eq!(Error::from(error).kind, ErrorKind::NoPermission);
        assert_eq!(read(&target), "original");
        assert_eq!(names(&folder), ["a.jpg"]);
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "in Windows it lets nobody else write"
        )]
        permissions.set_readonly(false);
        fs::set_permissions(&target, permissions).unwrap();
    }

    #[test]
    fn a_folder_where_it_cannot_be_says_why() {
        let folder = folder("why");
        let reason = |target: &Path| Error::from(NewFile::create(target).err().unwrap()).kind;
        let missing = folder.path().join("none").join("a.jpg");
        assert_eq!(reason(&missing), ErrorKind::NotFound);
        // Nobody can create files in it.
        let forbidden = folder.path().join("forbidden");
        fs::create_dir(&forbidden).unwrap();
        let denied = std::process::Command::new("icacls")
            .arg(&forbidden)
            .args(["/deny", "*S-1-1-0:(WD)"])
            .output()
            .unwrap();
        assert!(denied.status.success());
        let target = forbidden.join("a.jpg");
        assert_eq!(reason(&target), ErrorKind::NoPermission);
        assert_eq!(fs::read_dir(&forbidden).unwrap().count(), 0);
        assert_eq!(names(&folder), ["forbidden"]);
    }

    #[test]
    fn long_names_and_long_paths_have_room() {
        let folder = folder("long");
        let mut deep = folder.path().to_owned();
        for _ in 0..4 {
            deep.push("a very long name of a folder ".repeat(3).trim_end());
        }
        fs::create_dir_all(verbatim(&deep)).unwrap();
        for name in ["a.jpg".to_owned(), format!("{}.jpg", "🙂".repeat(125))] {
            let target = deep.join(name);
            assert!(target.as_os_str().len() > 260);
            let first = begin(&target, "first")
                .finish(Place::Free, || false)
                .unwrap();
            assert_eq!(first, Outcome::DONE);
            let known = identify(&verbatim(&target)).unwrap().unwrap();
            let second = begin(&target, "second")
                .finish(Place::Over(known), || false)
                .unwrap();
            assert_eq!(second, Outcome::DONE);
            assert_eq!(read(&verbatim(&target)), "second");
        }
        assert_eq!(fs::read_dir(verbatim(&deep)).unwrap().count(), 2);
    }

    /// Through the shares of this computer, which only an administrator can reach.
    #[test]
    fn a_file_of_the_network_is_replaced_like_any_other() {
        let folder = folder("network");
        let local = folder.path().join("a.jpg");
        fs::write(&local, "original").unwrap();
        let far = local.to_string_lossy().replacen(':', "$", 1);
        let far = PathBuf::from(format!(r"\\localhost\{far}"));
        if !far.exists() {
            return println!("this user cannot reach the files through the network");
        }
        let known = identify(&far).unwrap().unwrap();
        assert_eq!(
            begin(&far, "new").finish(Place::Free, || false).unwrap(),
            Outcome::Taken(known)
        );
        drop(begin(&far, "half"));
        assert_eq!(
            (read(&local).as_str(), names(&folder).len()),
            ("original", 1)
        );
        assert_eq!(
            begin(&far, "new")
                .finish(Place::Over(known), || false)
                .unwrap(),
            Outcome::DONE
        );
        assert_eq!((read(&local).as_str(), names(&folder).len()), ("new", 1));
        let other = far.with_file_name("b.jpg");
        assert_eq!(
            begin(&other, "b").finish(Place::Free, || false).unwrap(),
            Outcome::DONE
        );
        assert_eq!(names(&folder), ["a.jpg", "b.jpg"]);
    }

    #[test]
    fn a_path_without_limits_is_the_same_place() {
        for (path, whole) in [
            (r"C:\a\b.jpg", r"\\?\C:\a\b.jpg"),
            (r"C:/a/../b.jpg", r"\\?\C:\b.jpg"),
            (r"\\server\share\b.jpg", r"\\?\UNC\server\share\b.jpg"),
            (r"\\?\C:\a.jpg", r"\\?\C:\a.jpg"),
            (r"b.jpg", r"b.jpg"),
        ] {
            assert_eq!(verbatim(Path::new(path)), Path::new(whole));
        }
    }

    /// Windows, with some steps that fail after doing what it says.
    #[derive(Default)]
    struct Failing {
        /// The old file gets its other name and the new one stays where it is. This is the error.
        halfway: Option<u32>,
        no_rename: bool,
        /// The files cannot be looked at any more.
        is_blind: bool,
        /// How many times the old file cannot be deleted.
        held: std::cell::Cell<usize>,
    }

    impl Steps for Failing {
        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            if self.no_rename {
                return Err(io::Error::from_raw_os_error(ERROR_ACCESS_DENIED.0 as i32));
            }
            rename(from, to)
        }

        fn replace(&self, old: &Path, new: &Path, aside: &Path) -> io::Result<()> {
            let Some(code) = self.halfway else {
                return replace(old, new, aside);
            };
            rename(old, aside).unwrap();
            Err(io::Error::from_raw_os_error(code as i32))
        }

        fn delete(&self, file: &File) -> io::Result<()> {
            match self.held.get().checked_sub(1) {
                Some(left) => {
                    self.held.set(left);
                    Err(io::Error::from_raw_os_error(ERROR_ACCESS_DENIED.0 as i32))
                }
                None => mark_as_deleted(file),
            }
        }

        fn look(&self, path: &Path) -> io::Result<Option<FileId>> {
            if self.is_blind {
                // The network is gone.
                return Err(io::Error::from_raw_os_error(64));
            }
            identify(path)
        }
    }

    /// Replaces a file by those steps.
    fn replace_by(folder: &TrialFolder, steps: &Failing) -> io::Result<Outcome> {
        let target = folder.path().join("a.jpg");
        fs::write(&target, "original").unwrap();
        let known = identify(&target).unwrap().unwrap();
        begin(&target, "new").finish_by(steps, Place::Over(known), &|| false)
    }

    /// The second number is not the one that Windows documents for it.
    #[test]
    fn a_replacement_that_fails_halfway_is_undone() {
        for code in [ERROR_UNABLE_TO_MOVE_REPLACEMENT_2.0, ERROR_ACCESS_DENIED.0] {
            let folder = folder("halfway");
            let steps = Failing {
                halfway: Some(code),
                ..Failing::default()
            };
            let error = replace_by(&folder, &steps).unwrap_err();
            assert_eq!(error.raw_os_error(), Some(code as i32));
            assert_eq!(names(&folder), ["a.jpg"]);
            assert_eq!(read(&folder.path().join("a.jpg")), "original");
        }
    }

    #[test]
    fn what_cannot_be_put_back_is_told_and_nothing_is_lost() {
        for code in [ERROR_UNABLE_TO_MOVE_REPLACEMENT_2.0, ERROR_ACCESS_DENIED.0] {
            let folder = folder("aside");
            let steps = Failing {
                halfway: Some(code),
                no_rename: true,
                ..Failing::default()
            };
            let Outcome::Aside {
                old,
                new,
                is_certain,
            } = replace_by(&folder, &steps).unwrap()
            else {
                panic!("it is not told");
            };
            assert!(is_certain);
            assert_eq!((read(&old), read(&new)), ("original".into(), "new".into()));
            assert_eq!(names(&folder).len(), 2);
            assert!(!folder.path().join("a.jpg").exists());
        }
    }

    /// Nobody can say then that the original is as it was.
    #[test]
    fn what_cannot_be_looked_at_is_not_taken_for_intact() {
        let steps = |no_rename, code: WIN32_ERROR| Failing {
            halfway: Some(code.0),
            no_rename,
            is_blind: true,
            ..Failing::default()
        };
        let folder = folder("blind");
        for (code, certain) in [
            (ERROR_ACCESS_DENIED, false),
            // Windows says it.
            (ERROR_UNABLE_TO_MOVE_REPLACEMENT_2, true),
        ] {
            let Outcome::Aside {
                old,
                new,
                is_certain,
            } = replace_by(&folder, &steps(true, code)).unwrap()
            else {
                panic!("it is not told");
            };
            assert_eq!(is_certain, certain);
            assert_eq!((read(&old), read(&new)), ("original".into(), "new".into()));
            fs::remove_file(old).unwrap();
            fs::remove_file(new).unwrap();
        }
        // It could be put back, so it is intact.
        replace_by(&folder, &steps(false, ERROR_ACCESS_DENIED)).unwrap_err();
        assert_eq!(read(&folder.path().join("a.jpg")), "original");
        assert_eq!(names(&folder), ["a.jpg"]);
    }

    /// BR-03: whoever cancels until the last moment has the old file.
    #[test]
    fn a_file_that_nobody_wants_any_more_does_not_take_its_place() {
        // It is asked once it is on the disk, before the old one is opened and before both change their names.
        for asked_until in 0..3 {
            for is_free in [true, false] {
                if is_free && asked_until > 1 {
                    continue;
                }
                let folder = folder("cancelled");
                let target = folder.path().join("a.jpg");
                let mut place = Place::Free;
                if !is_free {
                    fs::write(&target, "original").unwrap();
                    place = Place::Over(identify(&target).unwrap().unwrap());
                }
                let times = std::cell::Cell::new(0);
                let is_cancelled = || times.replace(times.get() + 1) >= asked_until;
                let outcome = begin(&target, "new").finish(place, is_cancelled).unwrap();
                assert_eq!(outcome, Outcome::Cancelled, "{asked_until}");
                if is_free {
                    assert!(names(&folder).is_empty());
                } else {
                    assert_eq!(names(&folder), ["a.jpg"]);
                    assert_eq!(read(&target), "original");
                }
            }
        }
    }

    /// An antivirus looks at the new file as soon as it is closed, and the user cancels or it cannot take its place.
    #[test]
    fn a_file_that_is_held_for_a_moment_goes_away_too() {
        for is_cancelled in [true, false] {
            let folder = folder("held");
            let target = folder.path().join("a.jpg");
            let times = std::cell::Cell::new(0);
            let holder = std::cell::Cell::new(None);
            let asked = || {
                times.set(times.get() + 1);
                // The first time it is still open.
                if times.get() == 2 {
                    let path = folder.path().join(&names(&folder)[0]);
                    let mut options = OpenOptions::new();
                    let held = options.read(true).share_mode(1).open(path).unwrap();
                    // For longer than it takes to give up the rename, in the second case.
                    let time = if is_cancelled {
                        AGAIN * 4
                    } else {
                        RELEASE + AGAIN * 10
                    };
                    holder.set(Some(std::thread::spawn(move || {
                        sleep(time);
                        drop(held);
                    })));
                }
                is_cancelled && times.get() >= 2
            };
            let outcome = begin(&target, "new").finish(Place::Free, asked);
            assert_eq!(names(&folder), [""; 0], "{outcome:?}");
            if is_cancelled {
                assert_eq!(outcome.unwrap(), Outcome::Cancelled);
            } else {
                assert!(is(&outcome.unwrap_err(), &BUSY));
            }
            holder.take().unwrap().join().unwrap();
        }
    }

    /// Another program has the old file, and the user cancels while it is waited for.
    #[test]
    fn a_wait_can_be_cancelled() {
        let folder = folder("cancelled-wait");
        let target = folder.path().join("a.jpg");
        fs::write(&target, "original").unwrap();
        let known = identify(&target).unwrap().unwrap();
        let held = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&target)
            .unwrap();
        let start = Instant::now();
        let is_cancelled = || start.elapsed() > AGAIN * 2;
        let outcome = begin(&target, "new").finish(Place::Over(known), is_cancelled);
        assert_eq!(outcome.unwrap(), Outcome::Cancelled);
        assert!(start.elapsed() < RELEASE);
        drop(held);
        assert_eq!(read(&target), "original");
        assert_eq!(names(&folder), ["a.jpg"]);
    }

    #[test]
    fn an_old_file_that_stays_is_told() {
        let folder = folder("leftover");
        let held = |times| Failing {
            held: std::cell::Cell::new(times),
            ..Failing::default()
        };
        // An antivirus lets go of it soon.
        assert_eq!(replace_by(&folder, &held(3)).unwrap(), Outcome::DONE);
        assert_eq!(names(&folder), ["a.jpg"]);

        let Outcome::Done {
            leftover: Some(old),
        } = replace_by(&folder, &held(usize::MAX)).unwrap()
        else {
            panic!("it is not told");
        };
        assert_eq!(read(&old), "original");
        assert_eq!(read(&folder.path().join("a.jpg")), "new");
        assert_eq!(names(&folder).len(), 2);
    }
}
