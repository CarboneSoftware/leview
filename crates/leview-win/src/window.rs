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
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetActiveWindow, IsWindowEnabled};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GW_OWNER, GetClassNameW, GetForegroundWindow, GetWindow,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SMTO_NORMAL, SW_RESTORE,
    SendMessageTimeoutW, SendMessageW, SetForegroundWindow, ShowWindowAsync,
    USER_DEFAULT_SCREEN_DPI, WA_ACTIVE, WM_ACTIVATE, WM_CLOSE, WM_ENDSESSION, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL, WM_QUERYENDSESSION,
};
use windows::core::{BOOL, PWSTR};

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

/// Tells a window of this thread again that it is the active one, if it is. The window answers before this returns, so
/// nothing of it can be in use.
pub fn repeat_activation(window: NonZeroIsize) {
    // SAFETY: Windows checks the handle, which is of this thread, and the message has nothing but a number.
    unsafe {
        // Not `GetForegroundWindow`, which has no answer while Windows goes from a window to another. This one always
        // agrees with the last message.
        if GetActiveWindow() == native(window) {
            SendMessageW(
                native(window),
                WM_ACTIVATE,
                Some(WPARAM(WA_ACTIVE as usize)),
                None,
            );
        }
    }
}

/// Lets a process of ours, such as the one that prints, put its windows in front. Windows only allows it while the user is in
/// one of Leview.
pub fn let_in_front(process: u32) {
    // SAFETY: Windows checks the number. If it fails, those windows open behind the others.
    let _ = unsafe { AllowSetForegroundWindow(process) };
}

/// The windows of a process that can be seen, the one in front first.
pub fn windows_of(process: u32) -> Vec<NonZeroIsize> {
    let mut windows = all_windows_of(process);
    // SAFETY: Windows checks the handle.
    windows.retain(|window| unsafe { IsWindowVisible(native(*window)) }.as_bool());
    windows
}

/// The same with those that cannot be seen.
fn all_windows_of(process: u32) -> Vec<NonZeroIsize> {
    struct Search {
        process: u32,
        found: Vec<NonZeroIsize>,
    }
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: it is the search of below, which nobody else uses until the call that brings it here returns.
        unsafe {
            let search = &mut *(search.0 as *mut Search);
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            if process == search.process {
                search.found.extend(NonZeroIsize::new(window.0 as isize));
            }
        }
        BOOL(1)
    }
    let mut search = Search {
        process,
        found: Vec::new(),
    };
    // SAFETY: `search` lives until the call returns, and `look` gets nothing else.
    let _ = unsafe { EnumWindows(Some(look), LPARAM((&raw mut search) as isize)) };
    search.found
}

/// Whether Windows made it to write in other languages. Each window has some of them, which are never seen.
fn is_for_writing(window: HWND) -> bool {
    let mut class = [0; 32];
    // SAFETY: Windows checks the handle and writes only in the text, up to its length.
    let length = unsafe { GetClassNameW(window, &mut class) };
    let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
    ["IME", "MSCTFIME UI"].contains(&class.as_str())
}

/// Those of some windows to which another one of them belongs, also through others.
fn owners(windows: &[NonZeroIsize]) -> Vec<NonZeroIsize> {
    let mut owners = Vec::new();
    for window in windows {
        let mut window = native(*window);
        while !is_for_writing(window) {
            // SAFETY: Windows checks the handle.
            let owner = unsafe { GetWindow(window, GW_OWNER) }.unwrap_or_default();
            let Some(number) = NonZeroIsize::new(owner.0 as isize) else {
                break;
            };
            // Those over one that is known are known too.
            if owners.contains(&number) {
                break;
            }
            owners.push(number);
            window = owner;
        }
    }
    owners
}

/// Enables the windows of this process that were left disabled by one of another process, which has ended. One that has a
/// window of its own, such as the one that opens files, stays as it is: that one disabled it, also if it is not seen yet, or
/// if it waits for another one. It is for the UI thread.
pub fn free_own() {
    let all = all_windows_of(std::process::id());
    let owners = owners(&all);
    for window in all.into_iter().filter(|window| !owners.contains(window)) {
        let window = native(window);
        // SAFETY: Windows checks the handles, which are of this process.
        unsafe {
            if IsWindowVisible(window).as_bool() && !IsWindowEnabled(window).as_bool() {
                let _ = EnableWindow(window, true);
            }
        }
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

/// Asks all the windows of a process whether the session can end, as Windows does when it shuts down, for the tests. If all
/// of them agree and it `ends`, they are also told that it does.
pub fn ask_to_end_session(process: u32, ends: bool, limit: Duration) -> bool {
    let limit = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX);
    let windows = all_windows_of(process);
    let send = |window: &NonZeroIsize, message: u32, yes: usize| {
        let mut answer = 0;
        // SAFETY: Windows checks the handle and only writes in the answer, and the message carries only numbers.
        let sent = unsafe {
            SendMessageTimeoutW(
                native(*window),
                message,
                WPARAM(yes),
                LPARAM(0),
                SMTO_NORMAL,
                limit,
                Some(&mut answer),
            )
        };
        sent.0 != 0 && answer != 0
    };
    let mut agree = true;
    for window in &windows {
        // All of them are asked, as each one has its own question.
        agree &= send(window, WM_QUERYENDSESSION, 0);
    }
    if agree && ends {
        for window in &windows {
            send(window, WM_ENDSESSION, 1);
        }
    }
    agree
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

/// What a mouse does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// The first button.
    Down,
    /// It moves with the button down.
    Drag,
    Up,
    /// It moves without any button.
    Move,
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
        Press::Move => (WM_MOUSEMOVE, 0),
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
    use std::cell::Cell;

    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::Input::KeyboardAndMouse::SetActiveWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_WNDPROC, SetWindowLongPtrW,
        WINDOW_STYLE, WS_DISABLED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    };
    use windows::core::{PCWSTR, w};

    use super::*;

    /// It is out of the screen and takes nothing from the user.
    fn make(owner: Option<HWND>, style: WINDOW_STYLE) -> HWND {
        make_of(w!("STATIC"), owner, style)
    }

    fn make_of(class: PCWSTR, owner: Option<HWND>, style: WINDOW_STYLE) -> HWND {
        // SAFETY: the class is one of Windows, and the window goes away in this thread.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class,
                None,
                WS_POPUP | style,
                -9000,
                -9000,
                1,
                1,
                owner,
                None,
                None,
                None,
            )
        };
        window.unwrap()
    }

    /// Only one that waits for nothing of ours is enabled.
    #[test]
    fn a_window_that_waits_for_a_dialog_stays_disabled() {
        let is_enabled = |window: HWND| unsafe { IsWindowEnabled(window) }.as_bool();
        let disabled = WS_VISIBLE | WS_DISABLED;
        let left = make(None, disabled);
        // A dialog with a message over it.
        let first = make(None, disabled);
        let dialog = make(Some(first), disabled);
        let message = make(Some(dialog), WS_VISIBLE);
        // One that is not seen yet, and one that is disabled too.
        let second = make(None, disabled);
        let opening = make(Some(second), WINDOW_STYLE(0));
        let third = make(None, disabled);
        let last = make(Some(third), WS_DISABLED);
        // Windows gives one like this to those of Leview. It is never seen, and does not count.
        let writer = make_of(w!("IME"), Some(left), WS_DISABLED);
        assert!(is_for_writing(writer) && !is_for_writing(opening));

        free_own();
        assert!(is_enabled(left));
        for window in [first, dialog, second, third] {
            assert!(!is_enabled(window));
        }
        // SAFETY: they are ours. Those that belong to one go away with it.
        unsafe {
            DestroyWindow(message).unwrap();
            free_own();
            // The dialog is seen and nothing is over it any more, but the one below it still has it.
            assert!(is_enabled(dialog) && !is_enabled(first));
            DestroyWindow(dialog).unwrap();
            DestroyWindow(opening).unwrap();
            DestroyWindow(last).unwrap();
            free_own();
            for window in [first, second, third] {
                assert!(is_enabled(window));
            }
            for window in [left, first, second, third] {
                DestroyWindow(window).unwrap();
            }
        }
    }

    thread_local! {
        static ACTIVATIONS: Cell<usize> = const { Cell::new(0) };
    }

    extern "system" fn count(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message == WM_ACTIVATE && w.0 == WA_ACTIVE as usize {
            ACTIVATIONS.set(ACTIVATIONS.get() + 1);
        }
        // SAFETY: Windows calls it with the values of a message.
        unsafe { DefWindowProcW(window, message, w, l) }
    }

    /// Also when Windows does not say yet that it is in front, as here, where another program is.
    #[test]
    fn only_the_active_window_is_told_again() {
        let [active, other] = [make(None, WS_VISIBLE), make(None, WS_VISIBLE)];
        let number = |window: HWND| NonZeroIsize::new(window.0 as isize).unwrap();
        // SAFETY: they are ours, and `count` is there for as long as the program.
        unsafe {
            for window in [active, other] {
                SetWindowLongPtrW(window, GWLP_WNDPROC, count as *const () as isize);
            }
            let _ = SetActiveWindow(active);
        }
        ACTIVATIONS.set(0);
        repeat_activation(number(other));
        assert_eq!(ACTIVATIONS.get(), 0);
        repeat_activation(number(active));
        assert_eq!(ACTIVATIONS.get(), 1);
        // SAFETY: they are ours, and nobody uses them after this.
        unsafe {
            DestroyWindow(active).unwrap();
            DestroyWindow(other).unwrap();
        }
    }

    #[test]
    fn the_windows_of_a_process_are_known() {
        let ours = || windows_of(std::process::id());
        let window = make(None, WS_VISIBLE);
        let number = NonZeroIsize::new(window.0 as isize).unwrap();
        assert!(ours().contains(&number));
        // SAFETY: it is ours, and nobody uses it after this.
        unsafe { DestroyWindow(window).unwrap() };
        assert!(!ours().contains(&number));
    }

    #[test]
    fn the_main_screen_has_a_size_and_a_scale() {
        let screen = main_screen().unwrap();
        assert!(screen.width > 0 && screen.height > 0);
        assert!((1.0..=5.0).contains(&screen.scale));
    }
}
