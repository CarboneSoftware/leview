//! Who Leview is for Windows, which has no package to ask. The taskbar, the Start menu and the media controls know a
//! program by this name, and take what the user reads and its icon from the shortcut of the Start menu that has the same
//! one.

use std::io;

use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::core::PCWSTR;

use crate::wide;

/// The AppUserModelID. The shortcut that the installer makes and the types of file have it too. It never changes: what
/// the user has pinned is known by it.
pub const ID: &str = "Servaltek.Leview";

/// Gives it to this process and all its windows. Before the first one, and before anything that Windows shows.
pub fn assume() -> io::Result<()> {
    let id = wide(ID);
    // SAFETY: the text ends with a zero, and Windows copies it.
    unsafe { SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr()))? };
    Ok(())
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::GetCurrentProcessExplicitAppUserModelID;

    use super::*;

    #[test]
    fn the_process_has_the_name_that_windows_accepts() {
        assume().unwrap();
        // SAFETY: Windows gives a text of ours, which is released once.
        let now = unsafe {
            let text = GetCurrentProcessExplicitAppUserModelID().unwrap();
            let now = text.to_string().unwrap();
            CoTaskMemFree(Some(text.0.cast()));
            now
        };
        assert_eq!(now, ID);
        // What Microsoft asks of it. A version in it would lose what is pinned with each update.
        assert!(ID.len() <= 128 && !ID.contains(' '));
        assert_eq!(ID.split('.').count(), 2);
    }
}
