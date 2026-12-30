//! Windows services for Leview. Every direct call to Windows lives in this crate.
#![allow(unsafe_code)]

pub mod activation;
pub mod appearance;
pub mod background;
pub mod clipboard;
pub mod default_app;
pub mod drawing;
pub mod file;
pub mod folder;
pub mod fonts;
pub mod graphics;
pub mod identity;
pub mod installer;
pub mod instance;
mod job;
pub mod letters;
pub mod library;
pub mod link;
pub mod locale;
pub mod messages;
pub mod print;
pub mod process;
pub mod recycle;
pub mod registration;
pub mod sandbox;
pub mod save_file;
pub mod shell;
pub mod shm;
pub mod smtc;
pub mod startup;
pub mod surface;
pub mod window;

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, BorrowedHandle};
use std::path::PathBuf;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

/// A text as Windows wants it: in UTF-16 with a zero at its end.
fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn raw(handle: BorrowedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// The folder of the libraries of Windows.
fn system_folder() -> io::Result<PathBuf> {
    let mut path = [0; 512];
    // SAFETY: the memory is ours, and the call gets its length.
    let length = unsafe { GetSystemDirectoryW(Some(&mut path)) } as usize;
    match path.get(..length) {
        Some(path) if !path.is_empty() => Ok(OsString::from_wide(path).into()),
        _ => Err(io::Error::last_os_error()),
    }
}
