//! The window to which those of a printer belong.
//!
//! The one with which Windows asks for the name of a file belongs to whichever window is in front when it opens, also if it is
//! of another program, and that one is disabled until it closes. If the process that asks ends first, it stays disabled. So a
//! window of this process has to be in front then.

use std::io;
use std::num::NonZeroIsize;
use std::thread::sleep;
use std::time::Duration;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GW_OWNER, GetForegroundWindow, GetWindow,
    GetWindowRect, GetWindowThreadProcessId, LWA_ALPHA, MSG, PM_REMOVE, PeekMessageW, PostMessageW,
    SW_SHOWNOACTIVATE, SetForegroundWindow, SetLayeredWindowAttributes, ShowWindow, WM_CLOSE,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

use crate::window::{native, windows_of};

const STEP: Duration = Duration::from_millis(20);
/// From the corner of the window of Leview to where those of the printer open.
const APART: i32 = 80;

/// What a window needs to be in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// That of the process of Leview.
    Permission,
    /// It has waited long enough: the user has to come back to Leview, or to put it in front from there.
    User,
}

/// A window that nobody can see. It is used only by the thread that makes it.
pub struct Owner {
    window: HWND,
    /// The one of Leview.
    app: HWND,
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: Windows checks the handle and writes only the number.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

impl Owner {
    /// `app` is the window where the user is.
    pub fn new(app: NonZeroIsize) -> io::Result<Self> {
        let app = native(app);
        let mut place = RECT::default();
        // SAFETY: Windows checks the handle of the other window, and the class is one of its own.
        let window = unsafe {
            GetWindowRect(app, &mut place)?;
            let window = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                None,
                WS_POPUP,
                place.left + APART,
                place.top + APART,
                1,
                1,
                None,
                None,
                None,
                None,
            )?;
            Self { window, app }
        };
        // SAFETY: it is ours. Nothing of it is painted.
        unsafe {
            SetLayeredWindowAttributes(window.window, COLORREF(0), 0, LWA_ALPHA)?;
            let _ = ShowWindow(window.window, SW_SHOWNOACTIVATE);
        }
        Ok(window)
    }

    pub fn number(&self) -> Option<NonZeroIsize> {
        NonZeroIsize::new(self.window.0 as isize)
    }

    /// Waits until it is in front. It only takes the place of a window of Leview: while the user is in another program, it
    /// waits. `tell` hears what it needs for that. It says no if `is_wanted` does.
    pub fn come_forward(&self, tell: &dyn Fn(Need), is_wanted: &dyn Fn() -> bool) -> bool {
        /// Steps between one permission and the next.
        const PATIENCE: u32 = 10;
        /// Steps until the user has to know. It is longer than what Windows needs when all goes well.
        const ALONE: u32 = 25;
        let app = process_of(self.app);
        // With a window of Leview in front, and in all.
        let (mut tries, mut steps) = (0, 0);
        while is_wanted() {
            // SAFETY: it only looks at which one it is.
            let front = unsafe { GetForegroundWindow() };
            if front == self.window {
                return true;
            }
            if app != 0 && process_of(front) == app {
                if tries % PATIENCE == 0 {
                    tell(Need::Permission);
                }
                // SAFETY: both are windows, and Windows says no if it has no permission.
                let _ = unsafe { SetForegroundWindow(self.window) };
                tries += 1;
            }
            steps += 1;
            if steps == ALONE {
                tell(Need::User);
            }
            self.attend();
            sleep(STEP);
        }
        false
    }

    /// Lets Windows tell its windows what happens to them.
    fn attend(&self) {
        let mut message = MSG::default();
        // SAFETY: the message is ours, and those of this thread are for windows that it has made.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: Windows checks the handles, and nobody uses this one afterwards. The user goes back to Leview only from here.
        unsafe {
            if process_of(GetForegroundWindow()) == std::process::id() {
                let _ = SetForegroundWindow(self.app);
            }
            let _ = DestroyWindow(self.window);
        }
    }
}

/// The windows of the printer in this process, the one in front first. `owner` is not one of them.
pub fn asking(owner: Option<NonZeroIsize>) -> Vec<NonZeroIsize> {
    let mut windows = windows_of(std::process::id());
    windows.retain(|window| Some(*window) != owner);
    windows
}

/// Whether a window of this process belongs to one of another program, which is disabled because of it.
pub fn is_of_others(window: NonZeroIsize) -> bool {
    // SAFETY: Windows checks the handle.
    let owner = unsafe { GetWindow(native(window), GW_OWNER) };
    owner.is_ok_and(|owner| !owner.is_invalid() && process_of(owner) != std::process::id())
}

/// Closes a window of the printer as the user would, so that it enables the one it belongs to. One that waits for another one
/// stays until that one is closed.
pub fn close(window: NonZeroIsize) {
    // SAFETY: Windows checks the handle, and the message carries nothing.
    unsafe {
        if IsWindowEnabled(native(window)).as_bool() {
            let _ = PostMessageW(Some(native(window)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one that the user has in front, of another program, stays there.
    #[test]
    fn it_never_takes_the_place_of_another_program() {
        // SAFETY: it only looks at which one it is.
        let front = || unsafe { GetForegroundWindow() };
        let before = front();
        let Some(app) = NonZeroIsize::new(before.0 as isize) else {
            return;
        };
        let owner = Owner::new(app).unwrap();
        assert_eq!(front(), before);
        assert!(asking(None).contains(&owner.number().unwrap()));
        assert!(!asking(owner.number()).contains(&owner.number().unwrap()));
        assert!(!is_of_others(owner.number().unwrap()));
        // As if it were of a Leview that is not in front.
        let owner = Owner {
            window: owner.window,
            app: owner.window,
        };
        let asked = std::cell::Cell::new(0);
        let is_wanted = || {
            asked.set(asked.get() + 1);
            asked.get() < 40
        };
        // The user is told once, and nobody is asked for what is of the other program.
        let told = std::cell::RefCell::new(Vec::new());
        let tell = |need| told.borrow_mut().push(need);
        assert!(!owner.come_forward(&tell, &is_wanted));
        assert_eq!(told.into_inner(), [Need::User]);
        assert_eq!(front(), before);
        std::mem::forget(owner);
    }
}
