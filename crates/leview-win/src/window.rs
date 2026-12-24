//! Changes to a window that GPUI does not offer.

use std::num::NonZeroIsize;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{SW_RESTORE, ShowWindowAsync};

/// Returns a maximised or minimised window to its previous size and place.
///
/// It only posts the request, so it is safe to call from the UI thread. A handle that is no longer a
/// window has no effect.
pub fn restore(window: NonZeroIsize) {
    // SAFETY: Windows checks the handle, and no memory of ours is involved.
    let _ = unsafe { ShowWindowAsync(HWND(window.get() as *mut _), SW_RESTORE) };
}
