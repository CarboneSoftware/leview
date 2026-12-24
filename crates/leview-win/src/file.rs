//! Opening the user's files, which is never done on the UI thread: a network drive can take seconds.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsHandle;
use std::path::Path;

use leview_core::{Error, ErrorKind};
use windows::Win32::Storage::FileSystem::{FILE_TYPE_DISK, GetFileType, SECURITY_IDENTIFICATION};

use crate::raw;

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
