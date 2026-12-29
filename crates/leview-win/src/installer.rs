//! The installer of a new version, from the moment in which its file is written until it runs (decision 0013).

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;
use std::{mem, ptr};

use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
use windows::Win32::System::Threading::{
    CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::{system_folder, wide};

/// Makes the file, which nobody else can open until it is closed.
pub fn create(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(path)
}

/// Opens the file so that, while it is open, nobody can write in it, rename it, delete it nor put another one in its
/// place. Windows can still run it. What is read from here is what will run.
pub fn lock(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        // If it is a link, it is the link what is open, and there is nothing to read in it.
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    if !file.metadata()?.file_type().is_file() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    Ok(file)
}

/// Starts it by its whole path, with arguments without spaces nor quotes. It gets no handle of Leview, and it goes on when
/// Leview ends.
pub fn start(path: &Path, arguments: &[&str]) -> io::Result<()> {
    let is_plain = |argument: &&str| !argument.contains([' ', '"', '\t']);
    if !path.is_absolute() || !arguments.iter().all(is_plain) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let application = wide(path);
    // A path cannot have quotes.
    let mut command = std::ffi::OsString::from("\"");
    command.push(path);
    command.push("\"");
    for argument in arguments {
        command.push(" ");
        command.push(argument);
    }
    let mut command = wide(command);
    // Not the current one, which may have files of others.
    let folder = wide(system_folder()?);
    let startup = STARTUPINFOW {
        cb: mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut started = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is to a value that lives until the end of this function, and the texts end with zero.
    unsafe {
        CreateProcessW(
            PCWSTR(application.as_ptr()),
            Some(PWSTR(command.as_mut_ptr())),
            None,
            None,
            false,
            PROCESS_CREATION_FLAGS::default(),
            None,
            PCWSTR(folder.as_ptr()),
            ptr::from_ref(&startup),
            &mut started,
        )?;
    }
    // SAFETY: both are new handles that nobody else owns.
    unsafe {
        drop(OwnedHandle::from_raw_handle(started.hProcess.0));
        drop(OwnedHandle::from_raw_handle(started.hThread.0));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{Read, Write};
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_locked_file_runs_and_nobody_changes_it() {
        let folder = std::env::temp_dir().join(format!("leview-installer-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("setup.exe");
        // A program of Windows that ends by itself and shows nothing.
        let bytes = fs::read(system_folder().unwrap().join("where.exe")).unwrap();
        let mut file = create(&path).unwrap();
        file.write_all(&bytes).unwrap();
        assert!(File::open(&path).is_err(), "it is being written");
        assert!(lock(&path).is_err());
        drop(file);

        let mut locked = lock(&path).unwrap();
        let mut read = Vec::new();
        locked.read_to_end(&mut read).unwrap();
        assert_eq!(read, bytes);
        assert!(OpenOptions::new().write(true).open(&path).is_err());
        assert!(create(&path).is_err());
        assert!(fs::remove_file(&path).is_err());
        assert!(fs::rename(&path, folder.join("other.exe")).is_err());
        assert!(fs::rename(&folder, folder.with_extension("other")).is_err());
        start(&path, &["/Q", "nothing-has-this-name"]).unwrap();

        for wrong in [["a b"], ["a\"b"]] {
            assert!(start(&path, &wrong).is_err());
        }
        assert!(start(Path::new("setup.exe"), &[]).is_err());
        drop(locked);
        // Until it ends, Windows does not let its file go.
        for _ in 0..100 {
            if fs::remove_file(&path).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
