//! Windows services for Leview. Every direct call to Windows lives in this crate.
#![allow(unsafe_code)]

pub mod activation;
pub mod appearance;
pub mod clipboard;
pub mod default_app;
pub mod drawing;
pub mod file;
pub mod folder;
pub mod fonts;
pub mod graphics;
pub mod instance;
mod job;
pub mod letters;
pub mod library;
pub mod link;
pub mod locale;
pub mod process;
pub mod recycle;
pub mod registration;
pub mod sandbox;
pub mod save_file;
pub mod shell;
pub mod shm;
pub mod surface;
pub mod window;

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, BorrowedHandle};

use windows::Win32::Foundation::HANDLE;

/// A text as Windows wants it: in UTF-16 with a zero at its end.
fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn raw(handle: BorrowedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}
