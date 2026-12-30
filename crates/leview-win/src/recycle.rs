//! Deletes files. Whether one goes to the Recycle Bin depends on its drive, its size and what the user has chosen, so
//! Windows is asked and nothing is guessed. None of this can be called from the UI thread.

mod limit;
mod trial;

use std::cell::{Cell, RefCell};
use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use windows::Win32::Foundation::E_ABORT;
use windows::Win32::Storage::FileSystem::{DELETE, FILE_READ_ATTRIBUTES, FILE_WRITE_ATTRIBUTES};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::{
    COPYENGINE_E_ACCESS_DENIED_SRC, COPYENGINE_E_ACCESSDENIED_READONLY,
    COPYENGINE_E_PATH_NOT_FOUND_SRC, COPYENGINE_E_REQUIRES_ELEVATION,
    COPYENGINE_E_SHARING_VIOLATION_SRC, FOF_ALLOWUNDO, FOF_NO_CONNECTED_ELEMENTS, FOF_NO_UI,
    FOF_WANTNUKEWARNING, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation,
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{HRESULT, PCWSTR, Ref, implement};

pub use self::trial::TrialFolder;
pub use crate::file::FileId;

use crate::file::{id_of, mark_as_deleted, open_link};
use crate::link::in_apartment;
use crate::wide;

/// Where a file that is deleted goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    RecycleBin,
    /// Nobody can bring it back.
    Nowhere,
}

/// What the user is told before a file is deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Judged {
    pub fate: Fate,
    pub file: FileId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The file is not there any more, and it went here.
    Gone(Fate),
    /// Nothing was touched, because what the user was told is not true any more.
    AskAgain,
}

/// Where a file would go. It stays where it is.
pub fn fate(path: &Path) -> io::Result<Judged> {
    run(path, None)?.judged
}

/// Sends to the Recycle Bin the file that was judged.
pub fn recycle(path: &Path, file: FileId) -> io::Result<Outcome> {
    send(path, file).map(|(outcome, _)| outcome)
}

/// Deletes for ever the file that was judged.
pub fn destroy(path: &Path, file: FileId) -> io::Result<Outcome> {
    // From here on no other file can take its place.
    let access = DELETE | FILE_READ_ATTRIBUTES;
    // The last right is only for the files that are read-only in some drives, and there may be no permission for it.
    let open = match open_link(path, (access | FILE_WRITE_ATTRIBUTES).0) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => open_link(path, access.0)?,
        open => open?,
    };
    if id_of(&open)? != file {
        return Ok(Outcome::AskAgain);
    }
    mark_as_deleted(&open)?;
    Ok(Outcome::Gone(Fate::Nowhere))
}

/// Whether a file could be deleted now, and if not, why. It is an error if a program has it open and does not let the
/// others delete it.
pub fn check(path: &Path) -> io::Result<()> {
    open_link(path, DELETE.0).map(|_| ())
}

/// Also returns the item of the Recycle Bin, which only the tests need.
fn send(path: &Path, file: FileId) -> io::Result<(Outcome, Option<PathBuf>)> {
    let ran = run(path, Some(file))?;
    if !ran.is_allowed {
        return ran.judged.map(|_| (Outcome::AskAgain, None));
    }
    if ran.is_in_bin {
        return Ok((Outcome::Gone(Fate::RecycleBin), ran.item));
    }
    let is_gone =
        fs::symlink_metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
    if is_gone {
        // Windows had said something else, and what is true has to be told.
        return Ok((Outcome::Gone(Fate::Nowhere), None));
    }
    let error = ran
        .failure
        .map_or_else(|| io::Error::other("Windows has not deleted it"), reason);
    Err(error)
}

/// What happened when Windows was told to delete a file.
struct Ran {
    judged: io::Result<Judged>,
    /// It was not stopped.
    is_allowed: bool,
    is_in_bin: bool,
    item: Option<PathBuf>,
    failure: Option<HRESULT>,
}

/// Tells Windows to delete a file, and stops it unless it is `expected` and goes to the Recycle Bin.
fn run(path: &Path, expected: Option<FileId>) -> io::Result<Ran> {
    // The shell of Windows deletes folders with all that is in them.
    if fs::symlink_metadata(path)?.is_dir() {
        return Err(io::ErrorKind::IsADirectory.into());
    }
    let path = path.to_owned();
    in_apartment(move || operate(path, expected))
}

fn operate(path: PathBuf, expected: Option<FileId>) -> io::Result<Ran> {
    let seen = Rc::<Seen>::default();
    let text = wide(&path);
    let sink: IFileOperationProgressSink = Sink {
        seen: seen.clone(),
        path: path.clone(),
        expected,
    }
    .into();
    let mut flags = FOF_NO_UI
        | FOF_ALLOWUNDO
        | FOF_NO_CONNECTED_ELEMENTS
        | FOFX_EARLYFAILURE
        | FOFX_RECYCLEONDELETE;
    if expected.is_some() {
        // If in the end it does not fit, Windows asks, although it should not come to it.
        flags |= FOF_WANTNUKEWARNING;
    }
    // SAFETY: COM is ready in this thread. The text ends with a zero and lives until the end of this function.
    let done = unsafe {
        let operation: IFileOperation =
            CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        operation.SetOperationFlags(flags)?;
        let item: IShellItem = match SHCreateItemFromParsingName(PCWSTR(text.as_ptr()), None) {
            Ok(item) => item,
            // The shell does not find the paths of a network with 260 characters or more, although the file is there. What it
            // cannot name cannot go to the Recycle Bin.
            Err(error) => {
                let missing = reason(error.code());
                return match judge(&path, false) {
                    Ok(judged) if missing.kind() == io::ErrorKind::NotFound => Ok(Ran {
                        judged: Ok(judged),
                        is_allowed: false,
                        is_in_bin: false,
                        item: None,
                        failure: None,
                    }),
                    _ => Err(missing),
                };
            }
        };
        operation.DeleteItem(&item, &sink)?;
        operation.PerformOperations()
    };
    let done = done.err().map(|error| error.code());
    let Some(judged) = seen.judged.take() else {
        // It has not come to it.
        return Err(done.map_or_else(|| io::Error::other("Windows has not deleted it"), reason));
    };
    let outcome = seen.outcome.get().filter(|outcome| outcome.is_err());
    Ok(Ran {
        judged,
        is_allowed: seen.is_allowed.get(),
        is_in_bin: seen.is_in_bin.get(),
        item: seen.item.take(),
        failure: outcome.or(done),
    })
}

/// Which file is there now and where it would go. `is_for_bin` is what Windows says.
fn judge(path: &Path, is_for_bin: bool) -> io::Result<Judged> {
    let file = open_link(path, FILE_READ_ATTRIBUTES.0)?;
    let is_kept = is_for_bin && limit::fits(&file, file.metadata()?.file_size());
    Ok(Judged {
        fate: if is_kept {
            Fate::RecycleBin
        } else {
            Fate::Nowhere
        },
        file: id_of(&file)?,
    })
}

/// The path of an item of the Recycle Bin.
fn path_of(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: the text is of this function, which releases it after its only use.
    unsafe {
        let text = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0.cast()));
        path
    }
}

/// What Windows says while it deletes.
#[derive(Default)]
struct Seen {
    judged: RefCell<Option<io::Result<Judged>>>,
    is_allowed: Cell<bool>,
    outcome: Cell<Option<HRESULT>>,
    is_in_bin: Cell<bool>,
    item: RefCell<Option<PathBuf>>,
}

#[implement(IFileOperationProgressSink)]
struct Sink {
    seen: Rc<Seen>,
    path: PathBuf,
    /// The file that can go to the Recycle Bin. Without one, nothing is deleted.
    expected: Option<FileId>,
}

#[allow(
    non_snake_case,
    reason = "these are the names that Windows gives to them"
)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    /// Windows is about to delete it, and an error stops it. The flag says that the file will be in the Recycle Bin, but
    /// it is also there for one that does not fit, so the size is looked at too. Nothing else prevents it from being
    /// deleted for ever.
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
        let is_for_bin = flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0;
        let judged = judge(&self.path, is_for_bin);
        let is_allowed = judged.as_ref().is_ok_and(|judged| {
            judged.fate == Fate::RecycleBin && self.expected == Some(judged.file)
        });
        self.seen.judged.replace(Some(judged));
        self.seen.is_allowed.set(is_allowed);
        if is_allowed {
            Ok(())
        } else {
            Err(E_ABORT.into())
        }
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        outcome: HRESULT,
        in_bin: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.seen.is_in_bin.set(in_bin.is_some());
        self.seen.item.replace(in_bin.as_ref().and_then(path_of));
        self.seen.outcome.set(Some(outcome));
        Ok(())
    }

    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }

    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// An error of the shell of Windows with the number that any other function would give.
fn reason(error: HRESULT) -> io::Error {
    /// The part of the numbers that are those of Windows itself.
    const WIN32: u32 = 0x8007_0000;
    let code = match error {
        COPYENGINE_E_SHARING_VIOLATION_SRC => 32,
        COPYENGINE_E_ACCESS_DENIED_SRC
        | COPYENGINE_E_ACCESSDENIED_READONLY
        | COPYENGINE_E_REQUIRES_ELEVATION => 5,
        COPYENGINE_E_PATH_NOT_FOUND_SRC => 3,
        HRESULT(code) if code as u32 & 0xFFFF_0000 == WIN32 => code & 0xFFFF,
        _ => return windows::core::Error::from(error).into(),
    };
    io::Error::from_raw_os_error(code)
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsHandle;

    use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_READ};
    use windows::Win32::System::IO::DeviceIoControl;

    use super::*;
    use crate::file::mark_as_deleted_plainly;
    use crate::raw;

    fn folder(name: &str) -> TrialFolder {
        TrialFolder::new(&format!("delete-{name}")).unwrap()
    }

    fn set_read_only(path: &Path) {
        let mut permissions = path.metadata().unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).unwrap();
    }

    fn write(folder: &TrialFolder, name: &str) -> PathBuf {
        let path = folder.path().join(name);
        fs::write(&path, "a test of Leview").unwrap();
        path
    }

    /// Sends a file to the Recycle Bin and takes it out of there, so that nothing is left in that of the user.
    fn send_and_take_out(folder: &TrialFolder, path: &Path) {
        let judged = fate(path).unwrap();
        assert!(path.exists());
        let (outcome, item) = send(path, judged.file).unwrap();
        if judged.fate == Fate::Nowhere {
            // The user may have turned the Recycle Bin off.
            assert_eq!(outcome, Outcome::AskAgain);
            assert!(path.exists());
            return;
        }
        assert_eq!(outcome, Outcome::Gone(Fate::RecycleBin));
        assert!(!path.exists());
        let item = item.unwrap();
        assert!(item.exists());
        assert!(folder.take_out(&item).unwrap());
        assert!(!item.exists());
    }

    /// The same file through the network, where there is no Recycle Bin. Only an administrator can reach it.
    fn through_network(path: &Path) -> Option<PathBuf> {
        let path = path.to_str()?.replacen(':', "$", 1);
        Some(PathBuf::from(format!(r"\\localhost\{path}"))).filter(|path| path.exists())
    }

    #[test]
    fn asking_where_a_file_goes_leaves_it_there() {
        let folder = folder("ask");
        let file = write(&folder, "Año nuevo.txt");
        // The user may have turned the Recycle Bin off, so what it says does not matter here.
        fate(&file).unwrap();
        assert!(file.exists());
        match through_network(&file) {
            Some(far) => {
                let judged = fate(&far).unwrap();
                assert_eq!(judged.fate, Fate::Nowhere);
                assert_eq!(recycle(&far, judged.file).unwrap(), Outcome::AskAgain);
                assert!(file.exists(), "it is only deleted if it can come back");
                let gone = destroy(&far, judged.file).unwrap();
                assert_eq!(gone, Outcome::Gone(Fate::Nowhere));
                assert!(!file.exists());
            }
            None => println!("this user cannot reach the files through the network"),
        }
    }

    #[test]
    fn a_file_goes_to_the_recycle_bin() {
        let folder = folder("recycle");
        send_and_take_out(&folder, &write(&folder, "leview test.txt"));
    }

    /// It is never sent to the Recycle Bin, which could make room for it with what the user has there.
    #[test]
    fn a_file_that_does_not_fit_in_the_recycle_bin_goes_nowhere() {
        const SET_SPARSE: u32 = 0x9_00C4;
        /// More than what the Recycle Bin of any drive of these days may have.
        const SIZE: u64 = 15 << 40;
        let folder = folder("large");
        let path = write(&folder, "large.bin");
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        // SAFETY: the file is open, and this order takes and gives nothing.
        unsafe {
            let handle = raw(file.as_handle());
            DeviceIoControl(handle, SET_SPARSE, None, 0, None, 0, None, None).unwrap();
        }
        // It takes no space in the drive.
        file.set_len(SIZE).unwrap();
        drop(file);
        let judged = fate(&path).unwrap();
        assert_eq!(judged.fate, Fate::Nowhere);
        let gone = destroy(&path, judged.file).unwrap();
        assert_eq!(gone, Outcome::Gone(Fate::Nowhere));
        assert!(!path.exists());
    }

    #[test]
    fn a_file_that_takes_the_name_of_another_is_not_deleted() {
        let folder = folder("replaced");
        let path = write(&folder, "a.txt");
        let asked = fate(&path).unwrap().file;
        let other = write(&folder, "b.txt");
        fs::rename(&other, &path).unwrap();
        assert_eq!(recycle(&path, asked).unwrap(), Outcome::AskAgain);
        assert_eq!(destroy(&path, asked).unwrap(), Outcome::AskAgain);
        assert!(path.exists());

        // Neither is one with other contents.
        let asked = fate(&path).unwrap().file;
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(later).unwrap();
        drop(file);
        assert_eq!(recycle(&path, asked).unwrap(), Outcome::AskAgain);
        assert_eq!(destroy(&path, asked).unwrap(), Outcome::AskAgain);
        let asked = fate(&path).unwrap().file;
        assert_eq!(fate(&path).unwrap().file, asked);
        let gone = destroy(&path, asked).unwrap();
        assert_eq!(gone, Outcome::Gone(Fate::Nowhere));
        assert!(!path.exists());
    }

    #[test]
    fn what_cannot_be_deleted_says_why() {
        let folder = folder("why");
        let file = write(&folder, "locked.txt");
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(&file)
            .unwrap();
        let judged = fate(&file).unwrap();
        let in_use = |error: io::Error| assert_eq!(error.raw_os_error(), Some(32));
        in_use(check(&file).unwrap_err());
        in_use(destroy(&file, judged.file).unwrap_err());
        if judged.fate == Fate::RecycleBin {
            in_use(recycle(&file, judged.file).unwrap_err());
        }
        assert!(file.exists());
        drop(lock);
        check(&file).unwrap();
        assert!(file.exists());
        destroy(&file, judged.file).unwrap();
        assert!(!file.exists());

        for missing in [
            check(&file).unwrap_err(),
            fate(&file).unwrap_err(),
            recycle(&file, judged.file).unwrap_err(),
            destroy(&file, judged.file).unwrap_err(),
        ] {
            assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        }
        // A folder is never taken for a file.
        assert!(fate(folder.path()).is_err() && recycle(folder.path(), judged.file).is_err());
        assert!(destroy(folder.path(), judged.file).is_err() && folder.path().exists());
    }

    /// The user has confirmed it, so both ways delete it.
    #[test]
    fn a_read_only_file_goes_too() {
        let folder = folder("read-only");
        let new = |name| {
            let path = write(&folder, name);
            set_read_only(&path);
            check(&path).unwrap();
            path
        };
        send_and_take_out(&folder, &new("kept.txt"));

        let path = new("gone.txt");
        let judged = fate(&path).unwrap();
        let gone = destroy(&path, judged.file).unwrap();
        assert_eq!(gone, Outcome::Gone(Fate::Nowhere));
        assert!(!path.exists());

        // As in the drives that do not have the newer way.
        let path = new("plain.txt");
        let access = DELETE | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES;
        let file = open_link(&path, access.0).unwrap();
        mark_as_deleted_plainly(&file).unwrap();
        drop(file);
        assert!(!path.exists());
    }

    #[test]
    fn what_is_not_deleted_goes_on_being_read_only() {
        let folder = folder("read-only-stays");
        // Windows refuses to delete a folder with something in it.
        let full = folder.path().join("full");
        fs::create_dir(&full).unwrap();
        fs::write(full.join("a.txt"), "text").unwrap();
        set_read_only(&full);
        let access = DELETE | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES;
        let open = OpenOptions::new()
            .access_mode(access.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(&full)
            .unwrap();
        mark_as_deleted_plainly(&open).unwrap_err();
        drop(open);
        assert!(full.join("a.txt").exists());
        assert!(full.metadata().unwrap().permissions().readonly());
    }

    #[test]
    fn a_file_with_a_very_long_path_goes_too() {
        let folder = folder("long");
        let mut path = folder.path().to_owned();
        for _ in 0..4 {
            path.push("a very long name of a folder ".repeat(3).trim_end());
        }
        fs::create_dir_all(&path).unwrap();
        let file = path.join("file.txt");
        fs::write(&file, "text").unwrap();
        assert!(file.as_os_str().len() > 260);
        send_and_take_out(&folder, &file);

        // The shell of Windows does not find this one, and it has no Recycle Bin.
        fs::write(&file, "text").unwrap();
        match through_network(&file) {
            Some(far) => {
                let judged = fate(&far).unwrap();
                assert_eq!(judged.fate, Fate::Nowhere);
                assert_eq!(recycle(&far, judged.file).unwrap(), Outcome::AskAgain);
                assert!(file.exists());
                let gone = destroy(&far, judged.file).unwrap();
                assert_eq!(gone, Outcome::Gone(Fate::Nowhere));
                assert!(!file.exists());
            }
            None => println!("this user cannot reach the files through the network"),
        }
    }

    #[test]
    fn everything_of_a_test_can_be_taken_out_of_the_recycle_bin() {
        let (one, other) = (folder("own"), folder("other"));
        let files = [
            write(&one, "a.txt"),
            write(&one, "b.txt"),
            write(&other, "c.txt"),
        ];
        for file in &files {
            let judged = fate(file).unwrap();
            if judged.fate == Fate::Nowhere {
                return;
            }
            recycle(file, judged.file).unwrap();
        }
        assert_eq!(one.take_out_all().unwrap(), 2);
        assert_eq!(one.take_out_all().unwrap(), 0);
        assert_eq!(other.take_out_all().unwrap(), 1);
    }
}
