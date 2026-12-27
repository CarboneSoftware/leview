//! Opens addresses with the application that the user has for them.

use std::{io, mem, thread};

use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::PCWSTR;

use crate::wide;

/// Opens a page in the browser. Anything else, such as a file, is refused. Never call it from the UI thread.
pub fn open_page(address: String) -> io::Result<()> {
    if !address.starts_with("https://") {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    in_apartment(move || open(&address))
}

/// It needs a thread where COM is ready.
pub(crate) fn open(address: &str) -> io::Result<()> {
    let address = wide(address);
    let mut request = SHELLEXECUTEINFOW {
        cbSize: mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        // The thread ends when it returns.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(address.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the structure has its size, and its only text lives until the end of this function.
    unsafe { ShellExecuteExW(&mut request)? };
    Ok(())
}

/// Runs `work` in a thread of its own where COM is ready, as the shell of Windows wants it.
pub(crate) fn in_apartment<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    let thread = thread::Builder::new()
        .name("shell of Windows".to_owned())
        .spawn(move || {
            // SAFETY: the thread is new, and COM ends in it after its last use.
            unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
                let result = work();
                CoUninitialize();
                result
            }
        })?;
    thread
        .join()
        .unwrap_or_else(|_| Err(io::Error::other("the thread has ended")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pages_are_opened() {
        for address in ["", "http://example.com", r"C:\Windows\notepad.exe", "calc"] {
            assert!(open_page(address.to_owned()).is_err(), "{address}");
        }
    }
}
