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
/// The one of the Leview that the updates are tested with, which is another program for Windows.
pub const TRIAL_ID: &str = "Servaltek.LeviewUpdateTrial";

/// Gives it to this process and all its windows. Before the first one, and before anything that Windows shows.
pub fn assume(id: &str) -> io::Result<()> {
    let id = wide(id);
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
        assume(ID).unwrap();
        // SAFETY: Windows gives a text of ours, which is released once.
        let now = unsafe {
            let text = GetCurrentProcessExplicitAppUserModelID().unwrap();
            let now = text.to_string().unwrap();
            CoTaskMemFree(Some(text.0.cast()));
            now
        };
        assert_eq!(now, ID);
        // What Microsoft asks of it. A version in it would lose what is pinned with each update.
        for id in [ID, TRIAL_ID] {
            assert!(id.len() <= 128 && !id.contains(' '));
            assert_eq!(id.split('.').count(), 2);
        }
        assert_ne!(ID, TRIAL_ID);
    }
}
