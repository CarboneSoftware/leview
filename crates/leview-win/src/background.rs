//! How others ask a Leview without windows to end. The installer cannot close a window that is not there, so there is one
//! that nobody sees (decision 0016). `installer/leview.iss` has the name of its class too.

use std::cell::RefCell;
use std::io;
use std::num::NonZeroIsize;
use std::thread;

use leview_core::trace;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowExW, GetMessageW,
    GetWindowThreadProcessId, MSG, RegisterClassExW, WM_CLOSE, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

/// Later versions of the installer look for it in this one, so it never changes.
const CLASS: PCWSTR = w!("LeviewBackground");

thread_local! {
    /// What the window of this thread does when it is asked to close.
    static ASKED: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Makes the window, in a thread of its own, and does not wait for it. It lasts as long as the process, and calls `asked`
/// each time that somebody wants to close it.
pub fn listen(asked: impl Fn() + Send + 'static) -> io::Result<()> {
    thread::Builder::new()
        .name("background".to_owned())
        .spawn(move || {
            ASKED.set(Some(Box::new(asked)));
            // Without it, the installer says that Leview is open.
            if let Err(error) = serve() {
                trace::failure("background_failed", &error);
            }
        })?;
    Ok(())
}

fn serve() -> io::Result<()> {
    // SAFETY: the class names a function of this program, and the window and its messages are only of this thread.
    unsafe {
        let program = GetModuleHandleW(None)?;
        let class = RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: program.into(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        if class == 0 {
            return Err(io::Error::last_os_error());
        }
        // It is of the desktop, because those that are only for messages are not in the list of windows.
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLASS,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(program.into()),
            None,
        )?;
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_CLOSE {
        // It stays, because the program may not be able to end yet.
        ASKED.with_borrow(|asked| {
            if let Some(asked) = asked {
                asked();
            }
        });
        return LRESULT(0);
    }
    // SAFETY: Windows calls it with the values of a message.
    unsafe { DefWindowProcW(window, message, w, l) }
}

/// That window of a process, for the tests, which do with it what the installer does.
pub fn window_of(process: u32) -> Option<NonZeroIsize> {
    let mut last = None;
    loop {
        // SAFETY: the name ends with zero, and Windows checks the handle and only writes in the number.
        unsafe {
            let window = FindWindowExW(None, last, CLASS, PCWSTR::null()).ok()?;
            let mut owner = 0;
            GetWindowThreadProcessId(window, Some(&mut owner));
            if owner == process {
                return NonZeroIsize::new(window.0 as isize);
            }
            last = Some(window);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::window::{close, windows_of};

    #[test]
    fn it_is_never_seen_and_says_each_time_that_it_is_asked_to_close() {
        let ours = std::process::id();
        assert_eq!(window_of(ours), None);
        let (sender, asked) = mpsc::channel();
        listen(move || sender.send(()).unwrap()).unwrap();
        let start = Instant::now();
        let window = loop {
            if let Some(window) = window_of(ours) {
                break window;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        };
        assert!(!windows_of(ours).contains(&window));
        for _ in 0..2 {
            close(window);
            asked.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        assert_eq!(window_of(ours), Some(window), "it is still there");
    }
}
