//! Messages of Windows that a window has to answer before GPUI does.
//!
//! - The end of the session, when Windows shuts down, restarts or signs out. GPUI always agrees, so a window that would lose
//!   something refuses by itself, and Windows shows why (BR-08).
//! - The news that the pointer moved when it did not. Windows gives them whenever something changes below it, and GPUI shows
//!   a hidden pointer again.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::marker::PhantomData;
use std::num::NonZeroIsize;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, ENDSESSION_CRITICAL, GWLP_WNDPROC, SetWindowLongPtrW,
    WM_MOUSEMOVE, WM_NCDESTROY, WM_NCMOUSEMOVE, WM_QUERYENDSESSION, WNDPROC,
};
use windows::core::PCWSTR;

use crate::window::{close, native};

/// The most that Windows shows of a reason, `MAX_STR_BLOCKREASON` of `winuser.h`, with the zero at its end.
const LONGEST: usize = 256;

/// A window that is looked after.
struct Watched {
    /// What answers all its other messages.
    before: WNDPROC,
    /// Why the session cannot end now.
    reason: Option<String>,
    /// How many want the pointer to move only when it does.
    still: usize,
    /// Where the pointer was, as the last message said it.
    pointer: Option<(u32, isize)>,
}

thread_local! {
    /// By the number of each window. A window and its messages belong to one thread.
    static WATCHED: RefCell<HashMap<isize, Watched>> = RefCell::default();
}

/// Refuses the end of the session while there is a reason, which Windows shows with the title of the window. Then the
/// window is also asked to close, so that the user finds the question in it.
///
/// It is for the thread of the window. It does nothing if nothing changes.
pub fn hold_session(window: NonZeroIsize, reason: Option<&str>) -> io::Result<()> {
    let number = window.get();
    let known = WATCHED.with_borrow(|watched| watched.get(&number).map(|it| it.reason.clone()));
    if known.clone().flatten().as_deref() == reason {
        return Ok(());
    }
    watch(window)?;
    let window = native(window);
    change(number, |watched| watched.reason = reason.map(str::to_owned));
    // SAFETY: the window is of this thread, and the text is ours and ends in zero.
    unsafe {
        match reason {
            Some(reason) => {
                let text = shown(reason);
                ShutdownBlockReasonCreate(window, PCWSTR(text.as_ptr()))?;
            }
            None => ShutdownBlockReasonDestroy(window)?,
        }
    }
    Ok(())
}

/// While it exists, a pointer that has not moved is not told to have moved.
pub struct StillPointer {
    window: isize,
    /// The messages are of the thread of the window.
    _here: PhantomData<*const ()>,
}

impl StillPointer {
    /// It is for the thread of the window.
    pub fn new(window: NonZeroIsize) -> io::Result<Self> {
        watch(window)?;
        let window = window.get();
        change(window, |watched| watched.still += 1);
        Ok(Self {
            window,
            _here: PhantomData,
        })
    }
}

impl Drop for StillPointer {
    fn drop(&mut self) {
        change(self.window, |watched| watched.still -= 1);
    }
}

/// Does nothing with a window that has gone.
fn change(window: isize, how: impl FnOnce(&mut Watched)) {
    // The thread may be ending.
    let _ = WATCHED.try_with(|watched| watched.borrow_mut().get_mut(&window).map(how));
}

/// Takes the messages of a window before who had them, unless it does already.
fn watch(window: NonZeroIsize) -> io::Result<()> {
    let number = window.get();
    if WATCHED.with_borrow(|watched| watched.contains_key(&number)) {
        return Ok(());
    }
    // No message arrives before `before` is known, because they are for this thread.
    // SAFETY: Windows checks the handle, and `procedure` lives as long as the program.
    let before = unsafe {
        SetWindowLongPtrW(
            native(window),
            GWLP_WNDPROC,
            procedure as *const () as usize as isize,
        )
    };
    if before == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: it is what Windows calls for this window, and `WNDPROC` is how it is called.
    let before = unsafe { std::mem::transmute::<isize, WNDPROC>(before) };
    let watched = Watched {
        before,
        reason: None,
        still: 0,
        pointer: None,
    };
    WATCHED.with_borrow_mut(|all| all.insert(number, watched));
    Ok(())
}

/// Whether the message says that the pointer moved to where it already was, and somebody does not want to know.
fn is_repeated(watched: &mut Watched, message: u32, position: isize) -> bool {
    match message {
        WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
            let now = Some((message, position));
            watched.pointer.replace((message, position)) == now && watched.still > 0
        }
        // GPUI has to know that it is back, wherever it is.
        WM_MOUSELEAVE => {
            watched.pointer = None;
            false
        }
        _ => false,
    }
}

/// A reason as Windows wants it. A longer one would not be shown at all.
fn shown(reason: &str) -> Vec<u16> {
    let mut text = Vec::new();
    for letter in reason.chars() {
        let mut units = [0; 2];
        let units = letter.encode_utf16(&mut units);
        if text.len() + units.len() >= LONGEST {
            break;
        }
        text.extend_from_slice(units);
    }
    text.push(0);
    text
}

extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let number = window.0 as isize;
    if message == WM_QUERYENDSESSION {
        let is_held = WATCHED.with_borrow(|watched| {
            let watched = watched.get(&number);
            watched.is_some_and(|watched| watched.reason.is_some())
        });
        if is_held {
            // If it cannot wait, the answer is not read.
            if l.0 as u32 & ENDSESSION_CRITICAL == 0
                && let Some(window) = NonZeroIsize::new(number)
            {
                close(window);
            }
            return LRESULT(0);
        }
    }
    let is_repeated = WATCHED.with_borrow_mut(|watched| {
        let watched = watched.get_mut(&number);
        watched.is_some_and(|watched| is_repeated(watched, message, l.0))
    });
    if is_repeated {
        return LRESULT(0);
    }
    let before = WATCHED.with_borrow_mut(|watched| {
        if message == WM_NCDESTROY {
            watched.remove(&number).map(|watched| watched.before)
        } else {
            watched.get(&number).map(|watched| watched.before)
        }
    });
    // SAFETY: Windows calls it with the values of a message, which go on to who answered them before.
    unsafe {
        match before {
            Some(before) => CallWindowProcW(before, window, message, w, l),
            None => DefWindowProcW(window, message, w, l),
        }
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, IsWindow, MSG, PM_REMOVE, PeekMessageW, SendMessageW,
        WM_CLOSE, WM_GETTEXTLENGTH, WM_SETTEXT, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::w;

    use super::*;

    /// A window out of the screen.
    fn window() -> HWND {
        // SAFETY: the class is one of Windows, and the window goes away in this thread.
        unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("a"),
                WS_POPUP,
                -9000,
                -9000,
                1,
                1,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap()
    }

    fn number_of(window: HWND) -> NonZeroIsize {
        NonZeroIsize::new(window.0 as isize).unwrap()
    }

    #[test]
    fn a_pointer_that_has_not_moved_is_not_told_to_move() {
        thread_local! {
            static MOVES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        }
        extern "system" fn count(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if message == WM_MOUSEMOVE {
                MOVES.set(MOVES.get() + 1);
            }
            // SAFETY: Windows calls it with the values of a message.
            unsafe { DefWindowProcW(window, message, w, l) }
        }
        let window = window();
        // SAFETY: the window is ours, and `count` lives as long as the program.
        unsafe { SetWindowLongPtrW(window, GWLP_WNDPROC, count as *const () as usize as isize) };
        // SAFETY: the window is ours, and the messages carry only a position.
        let send = |message: u32, position: isize| unsafe {
            SendMessageW(window, message, None, Some(LPARAM(position)));
            MOVES.replace(0)
        };
        let still = StillPointer::new(number_of(window)).unwrap();
        // The first one can be a move.
        assert_eq!(send(WM_MOUSEMOVE, 5), 1);
        assert_eq!(send(WM_MOUSEMOVE, 5), 0);
        assert_eq!(send(WM_MOUSEMOVE, 6), 1);
        // It went out and came back.
        send(WM_MOUSELEAVE, 0);
        assert_eq!(send(WM_MOUSEMOVE, 6), 1);
        assert_eq!(send(WM_MOUSEMOVE, 6), 0);
        let other = StillPointer::new(number_of(window)).unwrap();
        drop(still);
        assert_eq!(send(WM_MOUSEMOVE, 6), 0);
        // Whoever draws below the pointer may want to know.
        drop(other);
        assert_eq!(send(WM_MOUSEMOVE, 6), 1);
        let still = StillPointer::new(number_of(window)).unwrap();
        // SAFETY: it is ours, and nobody uses it after this.
        unsafe { DestroyWindow(window) }.unwrap();
        drop(still);
    }

    #[test]
    fn the_session_does_not_end_while_there_is_a_reason() {
        let window = window();
        let number = number_of(window);
        // SAFETY: the window is ours, and the messages carry nothing.
        let may_end = |why: u32| unsafe {
            SendMessageW(
                window,
                WM_QUERYENDSESSION,
                None,
                Some(LPARAM(why as i32 as isize)),
            )
            .0 != 0
        };
        // SAFETY: only what was posted to the window is taken, in a structure of ours.
        let is_asked = || unsafe {
            let mut message = MSG::default();
            PeekMessageW(&mut message, Some(window), WM_CLOSE, WM_CLOSE, PM_REMOVE).as_bool()
        };
        assert!(may_end(0) && !is_asked());
        // Nothing to say is nothing to do.
        hold_session(number, None).unwrap();
        assert!(WATCHED.with_borrow(HashMap::is_empty));

        hold_session(number, Some("Foto.jpg tiene cambios sin guardar.")).unwrap();
        assert!(!may_end(0) && is_asked());
        assert!(!may_end(ENDSESSION_CRITICAL) && !is_asked());
        // The rest of its messages go where they went.
        // SAFETY: the text is ours and ends in zero.
        unsafe {
            SendMessageW(
                window,
                WM_SETTEXT,
                None,
                Some(LPARAM(w!("four").as_ptr() as isize)),
            );
            assert_eq!(SendMessageW(window, WM_GETTEXTLENGTH, None, None).0, 4);
        }
        hold_session(number, Some("Otra razón")).unwrap();
        assert!(!may_end(0) && is_asked());
        hold_session(number, None).unwrap();
        assert!(may_end(0) && !is_asked());

        hold_session(number, Some("a")).unwrap();
        // SAFETY: it is ours, and nobody uses it after this.
        unsafe {
            DestroyWindow(window).unwrap();
            assert!(!IsWindow(Some(window)).as_bool());
        }
        assert!(WATCHED.with_borrow(HashMap::is_empty));
        assert!(hold_session(number, Some("a")).is_err());
    }

    #[test]
    fn a_long_reason_is_cut_between_letters() {
        let long = "😀".repeat(200);
        let text = shown(&long);
        assert_eq!(text.len(), 255);
        assert_eq!(text.last(), Some(&0));
        assert_eq!(String::from_utf16(&text[..254]).unwrap(), "😀".repeat(127));
        assert_eq!(shown("a"), [u16::from(b'a'), 0]);
    }
}
