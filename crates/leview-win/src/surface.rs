//! The window inside a window where another process draws the video (architecture, section 5.4).

use std::io;
use std::num::NonZeroIsize;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, PostMessageW, RegisterClassExW, SWP_ASYNCWINDOWPOS,
    SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOOWNERZORDER, SWP_NOZORDER, SetWindowPos, WM_CLOSE,
    WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_DISABLED, WS_EX_NOPARENTNOTIFY, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::window::native;

const CLASS: PCWSTR = w!("LeviewVideo");

/// A child window at the top left of its parent. It is disabled, and so is the one that the other process makes
/// inside it, so the pointer and the keyboard always go to the parent.
///
/// It belongs to the thread that creates it, which must be that of the parent.
pub struct Surface(HWND);

impl Surface {
    pub fn new(parent: NonZeroIsize, [width, height]: [u32; 2]) -> io::Result<Self> {
        register()?;
        // SAFETY: the class is registered, and Windows checks the parent.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_NOPARENTNOTIFY,
                CLASS,
                PCWSTR::null(),
                WS_CHILD | WS_DISABLED | WS_VISIBLE | WS_CLIPCHILDREN,
                0,
                0,
                width as i32,
                height as i32,
                Some(native(parent)),
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?
        };
        Ok(Self(window))
    }

    /// Its number, with which the other process draws in it.
    pub fn id(&self) -> i64 {
        self.0.0 as i64
    }

    /// Changes its place in the parent and its size, in real pixels. The other process follows when it can: nobody waits
    /// for it.
    pub fn place(&self, [left, top]: [i32; 2], [width, height]: [u32; 2]) -> io::Result<()> {
        // SAFETY: the window is ours and exists while `self` does.
        unsafe {
            SetWindowPos(
                self.0,
                None,
                left,
                top,
                width as i32,
                height as i32,
                SWP_NOZORDER
                    | SWP_NOOWNERZORDER
                    | SWP_NOACTIVATE
                    | SWP_NOCOPYBITS
                    | SWP_ASYNCWINDOWPOS,
            )?;
        }
        Ok(())
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // Posted, because destroying it here would wait for the window of the other process, which may be ending.
        // SAFETY: the window is ours. It fails if it went away with its parent.
        let _ = unsafe { PostMessageW(Some(self.0), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

fn register() -> io::Result<()> {
    static CLASS_ID: OnceLock<u16> = OnceLock::new();
    // SAFETY: the class only names a function of this program and an object of Windows.
    let class = *CLASS_ID.get_or_init(|| unsafe {
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: CLASS,
            ..Default::default()
        })
    });
    if class == 0 {
        return Err(io::Error::other("the class of the video window failed"));
    }
    Ok(())
}

extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows calls it with the values of a message.
    unsafe { DefWindowProcW(window, message, w, l) }
}
