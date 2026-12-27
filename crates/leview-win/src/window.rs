//! Changes to a window that GPUI does not offer, and the screen where windows open.

use std::ffi::OsString;
use std::io;
use std::num::NonZeroIsize;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, ScreenToClient,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, IsIconic, PostMessageW, SMTO_NORMAL, SW_RESTORE,
    SendMessageTimeoutW, SetForegroundWindow, ShowWindowAsync, USER_DEFAULT_SCREEN_DPI, WM_CLOSE,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL,
};
use windows::core::PWSTR;

pub(crate) fn native(window: NonZeroIsize) -> HWND {
    HWND(window.get() as *mut _)
}

/// Returns a maximised or minimised window to its previous size and place.
///
/// It only posts the request, so it is safe to call from the UI thread. A handle that is no longer a
/// window has no effect.
pub fn restore(window: NonZeroIsize) {
    // SAFETY: Windows checks the handle, and no memory of ours is involved.
    let _ = unsafe { ShowWindowAsync(native(window), SW_RESTORE) };
}

/// Puts a window in front of those of other programs, if the user has just asked for it. Otherwise
/// Windows only marks it in the taskbar.
///
/// The `activate_window` of GPUI is not used because it presses the Alt key, which could reach the
/// program that the user has in front.
pub fn bring_to_front(window: NonZeroIsize) {
    // SAFETY: Windows checks the handle, and no memory of ours is involved.
    unsafe {
        if IsIconic(native(window)).as_bool() {
            let _ = ShowWindowAsync(native(window), SW_RESTORE);
        }
        let _ = SetForegroundWindow(native(window));
    }
}

/// Asks a window to close, as its frame does: the window can still ask the user first.
///
/// It only posts the request, so it is safe to call from the UI thread.
pub fn close(window: NonZeroIsize) {
    // SAFETY: Windows checks the handle, and the message carries nothing.
    let _ = unsafe { PostMessageW(Some(native(window)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

/// The program that the user has in front, with its process, for the messages of the tests.
pub fn front_program() -> Option<(PathBuf, u32)> {
    let mut id = 0;
    let mut path = [0; 1024];
    let mut length = path.len() as u32;
    // SAFETY: Windows only writes in `id`, and in `path` up to its length. The process is a new handle that
    // nobody else owns.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut id));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let _process = OwnedHandle::from_raw_handle(process.0);
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        )
        .ok()?;
    }
    Some((OsString::from_wide(&path[..length as usize]).into(), id))
}

/// How long a window takes to answer to a message that asks for nothing, for the tests. Nothing if it is longer than
/// `limit`.
pub fn answer_time(window: NonZeroIsize, limit: Duration) -> Option<Duration> {
    let start = Instant::now();
    let limit = u32::try_from(limit.as_millis()).ok()?;
    // SAFETY: Windows checks the handle, and the message carries nothing.
    let answer = unsafe {
        SendMessageTimeoutW(
            native(window),
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_NORMAL,
            limit,
            None,
        )
    };
    (answer.0 != 0).then(|| start.elapsed())
}

/// The main screen without the taskbar.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    /// Real pixels.
    pub width: i32,
    pub height: i32,
    /// Real pixels of each design pixel.
    pub scale: f32,
}

pub fn main_screen() -> Option<Screen> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut same) = (0, 0);
    // SAFETY: Windows only writes in `info`, which has its size, and in the two numbers.
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut info).ok().ok()?;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same).ok()?;
    }
    Some(Screen {
        width: info.rcWork.right - info.rcWork.left,
        height: info.rcWork.bottom - info.rcWork.top,
        scale: dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32,
    })
}

/// What the first button of a mouse does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Down,
    /// It moves with the button down.
    Drag,
    Up,
}

/// Tells a window that the pointer is at a point of the screen, for `xtask bench`. The one of the user stays where it is.
pub fn tell_pointer(window: isize, press: Press, at: [i32; 2]) -> io::Result<()> {
    /// `MK_LBUTTON` of `winuser.h`.
    const LEFT: usize = 1;
    let window = HWND(window as *mut _);
    let mut at = POINT { x: at[0], y: at[1] };
    let (message, keys) = match press {
        Press::Down => (WM_LBUTTONDOWN, LEFT),
        Press::Drag => (WM_MOUSEMOVE, LEFT),
        Press::Up => (WM_LBUTTONUP, 0),
    };
    // SAFETY: the place is ours. If the window is not there any more, both calls say so.
    unsafe {
        ScreenToClient(window, &mut at).ok()?;
        let place = (at.x as u16 as isize) | ((at.y as u16 as isize) << 16);
        PostMessageW(Some(window), message, WPARAM(keys), LPARAM(place))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::main_screen;

    #[test]
    fn the_main_screen_has_a_size_and_a_scale() {
        let screen = main_screen().unwrap();
        assert!(screen.width > 0 && screen.height > 0);
        assert!((1.0..=5.0).contains(&screen.scale));
    }
}
