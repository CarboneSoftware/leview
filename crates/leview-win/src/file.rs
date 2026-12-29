//! Opening the user's files, which is never done on the UI thread: a network drive can take seconds.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsHandle;
use std::path::Path;

use leview_core::{Error, ErrorKind};
use windows::Win32::Foundation::{
    ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY, FILE_BASIC_INFO,
    FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX,
    FILE_DISPOSITION_INFO_EX_FLAGS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
    FILE_INFO_BY_HANDLE_CLASS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FILE_TYPE_DISK, FileBasicInfo, FileDispositionInfo, FileDispositionInfoEx, FileIdInfo,
    GetFileInformationByHandle, GetFileInformationByHandleEx, GetFileType, LockFile,
    SECURITY_IDENTIFICATION, SetFileInformationByHandle,
};

use crate::raw;

/// Which file a path was, so that another one that takes its name, or a change in it, is noticed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileId {
    drive: u64,
    number: [u8; 16],
    written: u64,
}

impl FileId {
    /// One of no drive, for the tests.
    pub fn with_number(number: u64) -> Self {
        Self {
            number: u128::from(number).to_le_bytes(),
            ..Self::default()
        }
    }

    /// Whether it is that file, although it may have changed.
    pub fn is_same_file(&self, other: &Self) -> bool {
        (self.drive, self.number) == (other.drive, other.number)
    }
}

/// Nobody else can read that part of a file while it is open, which gives them the errors of a disk that fails. It is for
/// the tests.
pub fn hold(file: &File, at: u64, bytes: u32) -> io::Result<()> {
    // SAFETY: the handle is open while `file` lives, and Windows checks the rest.
    unsafe {
        LockFile(
            raw(file.as_handle()),
            at as u32,
            (at >> 32) as u32,
            bytes,
            0,
        )
    }
    .map_err(io::Error::from)
}

/// Opens a file to read it. Other programs can still write, rename and delete it.
pub fn open(path: &Path) -> Result<File, Error> {
    let mut options = OpenOptions::new();
    // The path may be a pipe of another program: it may know who we are, but not act as us.
    options
        .read(true)
        .security_qos_flags(SECURITY_IDENTIFICATION.0);
    let file = options.open(path).map_err(|error| {
        // Windows says that a folder is not found, or that there is no permission.
        if path.is_dir() {
            Error::new(ErrorKind::Unsupported, "it is a folder")
        } else {
            error.into()
        }
    })?;
    // SAFETY: the handle is open while `file` lives.
    if unsafe { GetFileType(raw(file.as_handle())) } != FILE_TYPE_DISK {
        // Names such as `NUL` or `\\.\pipe\…`.
        return Err(Error::new(ErrorKind::Unsupported, "it is a device"));
    }
    Ok(file)
}

/// Opens a file, or the link itself if it is one, without getting in the way of anybody.
pub(crate) fn open_link(path: &Path, access: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
}

/// Which file is open.
pub fn id_of(file: &File) -> io::Result<FileId> {
    let written = file.metadata()?.last_write_time();
    let mut id = FILE_ID_INFO::default();
    // SAFETY: the handle is open, and Windows is told the size of the structure.
    let known = unsafe {
        GetFileInformationByHandleEx(
            raw(file.as_handle()),
            FileIdInfo,
            (&raw mut id).cast(),
            size_of_val(&id) as u32,
        )
    };
    if known.is_ok() {
        return Ok(FileId {
            drive: id.VolumeSerialNumber,
            number: id.FileId.Identifier,
            written,
        });
    }
    // Some drives, such as those of the network, only have the older number.
    let mut old = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open, and the structure is of the type that Windows writes.
    unsafe { GetFileInformationByHandle(raw(file.as_handle()), &mut old)? };
    let number = u128::from(old.nFileIndexHigh) << 32 | u128::from(old.nFileIndexLow);
    Ok(FileId {
        drive: old.dwVolumeSerialNumber.into(),
        number: number.to_le_bytes(),
        written,
    })
}

/// It goes away when it is closed, also if it is read-only: that is about its contents, and the user has been asked.
pub(crate) fn mark_as_deleted(file: &File) -> io::Result<()> {
    // Its name is free at once, even if others still have the file open.
    let at_once = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_INFO_EX_FLAGS(
            FILE_DISPOSITION_FLAG_DELETE.0
                | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0
                | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE.0,
        ),
    };
    // SAFETY: the structure is that of the class.
    let Err(error) = (unsafe { set(file, FileDispositionInfoEx, &at_once) }) else {
        return Ok(());
    };
    // Not every drive has it.
    let is_unknown = [
        ERROR_INVALID_FUNCTION,
        ERROR_INVALID_PARAMETER,
        ERROR_NOT_SUPPORTED,
    ]
    .iter()
    .any(|code| error.code() == code.to_hresult());
    if is_unknown {
        mark_as_deleted_plainly(file)
    } else {
        Err(plain(error))
    }
}

/// The same for the drives that only have the older way, which refuses the files that are read-only.
pub(crate) fn mark_as_deleted_plainly(file: &File) -> io::Result<()> {
    let attributes = file.metadata()?.file_attributes();
    let set_attributes = |attributes: u32| {
        // The times that are zero stay as they are.
        let info = FILE_BASIC_INFO {
            FileAttributes: attributes,
            ..Default::default()
        };
        // SAFETY: the structure is that of the class.
        unsafe { set(file, FileBasicInfo, &info) }
    };
    let is_read_only = attributes & FILE_ATTRIBUTE_READONLY.0 != 0;
    if is_read_only {
        // Without any other, it needs this one: zero would change nothing.
        let others = attributes & !FILE_ATTRIBUTE_READONLY.0;
        set_attributes(if others == 0 {
            FILE_ATTRIBUTE_NORMAL.0
        } else {
            others
        })
        .map_err(plain)?;
    }
    let gone = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the structure is that of the class.
    let result = unsafe { set(file, FileDispositionInfo, &gone) };
    if result.is_err() && is_read_only {
        // The first error is the one that matters.
        let _ = set_attributes(attributes);
    }
    result.map_err(plain)
}

/// The error with the number that Windows gave, and not with the one of COM that the `windows` library makes of it, which
/// nobody else understands.
pub(crate) fn plain(error: windows::core::Error) -> io::Error {
    WIN32_ERROR::from_error(&error).map_or_else(
        || error.into(),
        |code| io::Error::from_raw_os_error(code.0 as i32),
    )
}

/// Changes something of an open file.
///
/// # Safety
///
/// `info` has to be the structure of that class.
pub(crate) unsafe fn set<T>(
    file: &File,
    class: FILE_INFO_BY_HANDLE_CLASS,
    info: &T,
) -> windows::core::Result<()> {
    // SAFETY: the handle is open, and Windows is told the size of the structure, which is the right one.
    unsafe {
        SetFileInformationByHandle(
            raw(file.as_handle()),
            class,
            (&raw const *info).cast(),
            size_of::<T>() as u32,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Read;

    use super::*;

    fn refused(path: impl AsRef<Path>) -> ErrorKind {
        open(path.as_ref()).unwrap_err().kind
    }

    #[test]
    fn what_is_not_a_file_says_why() {
        assert_eq!(refused(std::env::temp_dir()), ErrorKind::Unsupported);
        assert_eq!(refused("NUL"), ErrorKind::Unsupported);
        assert_eq!(
            refused(std::env::temp_dir().join("leview no such file.jpg")),
            ErrorKind::NotFound
        );
        assert_eq!(refused(r"C:\a<b>.jpg"), ErrorKind::NotFound);
    }

    #[test]
    fn an_open_file_can_still_be_deleted() {
        let path = std::env::temp_dir().join(format!("leview-open-{}.txt", std::process::id()));
        fs::write(&path, "text").unwrap();
        let mut file = open(&path).unwrap();
        fs::remove_file(&path).unwrap();
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "text");
    }
}
