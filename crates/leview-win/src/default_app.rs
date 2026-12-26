//! Which formats open with Leview, and the page of Windows Settings where the user chooses it. Only the user
//! can change it, and only there.

use std::{io, mem, thread};

use leview_core::formats::{FORMATS, FormatInfo};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    AL_EFFECTIVE, AT_FILEEXTENSION, ApplicationAssociationRegistration,
    IApplicationAssociationRegistration, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::PCWSTR;
use windows_registry::LOCAL_MACHINE;

use crate::registration::{APPLICATION, is_ours, is_registered};
use crate::wide;

/// What Leview knows about its place among the applications of Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Defaults {
    /// Whether each format opens with Leview, in the order of `FORMATS`.
    pub ours: Vec<bool>,
    /// Whether Windows knows Leview. Until it is installed, it cannot be chosen.
    pub is_registered: bool,
    pub page: Page,
}

/// What Windows Settings can show first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// That of Leview.
    Own,
    /// The list of applications.
    General,
}

impl Page {
    fn address(self) -> String {
        match self {
            Self::Own => format!("ms-settings:defaultapps?registeredAppUser={APPLICATION}"),
            Self::General => "ms-settings:defaultapps".to_owned(),
        }
    }
}

/// Asks Windows. It can take a while, so never call it from the UI thread.
pub fn read() -> io::Result<Defaults> {
    let is_registered = is_registered();
    let has_own_pages = windows_version().is_some_and(has_own_pages);
    Ok(Defaults {
        ours: in_apartment(formats)?,
        is_registered,
        page: if is_registered && has_own_pages {
            Page::Own
        } else {
            Page::General
        },
    })
}

fn formats() -> io::Result<Vec<bool>> {
    // SAFETY: COM is ready in this thread.
    let registration: IApplicationAssociationRegistration = unsafe {
        CoCreateInstance(
            &ApplicationAssociationRegistration,
            None,
            CLSCTX_INPROC_SERVER,
        )?
    };
    let opens = |extension: &str| {
        let extension = wide(format!(".{extension}"));
        // SAFETY: the text ends with zero. Windows reserves the answer, which is released after its only use.
        unsafe {
            // It is an error if no application opens it.
            let name = registration
                .QueryCurrentDefault(PCWSTR(extension.as_ptr()), AT_FILEEXTENSION, AL_EFFECTIVE)
                .ok()?;
            let copy = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            copy.ok()
        }
    };
    let is_ours = |format: &FormatInfo| {
        let mut extensions = format.extensions.iter();
        extensions.all(|extension| opens(extension).is_some_and(|name| is_ours(format, &name)))
    };
    Ok(FORMATS.iter().map(is_ours).collect())
}

/// Opens Windows Settings, in the general page if that of Leview cannot be opened. Never call it from the UI
/// thread.
pub fn open_settings(page: Page) -> io::Result<()> {
    in_apartment(move || match page {
        Page::Own => open(&Page::Own.address()).or_else(|_| open(&Page::General.address())),
        Page::General => open(&Page::General.address()),
    })
}

fn open(address: &str) -> io::Result<()> {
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
fn in_apartment<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    let thread = thread::Builder::new()
        .name("default applications".to_owned())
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

/// The build of Windows and its last part, which says the monthly update.
fn windows_version() -> Option<(u32, u32)> {
    let version = LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .ok()?;
    let build = version.get_string("CurrentBuildNumber").ok()?;
    Some((
        build.parse().ok()?,
        version.get_u32("UBR").unwrap_or_default(),
    ))
}

/// Whether Windows Settings has a page for each application that can be opened by its address. The first
/// versions of Windows 11 got it with the update of April 2023.
fn has_own_pages((build, update): (u32, u32)) -> bool {
    match build {
        22000 => update >= 1817,
        22621 => update >= 1555,
        _ => build > 22621,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_answers_for_every_format() {
        let defaults = read().unwrap();
        assert_eq!(defaults.ours.len(), FORMATS.len());
        assert_eq!(defaults.is_registered, is_registered());
    }

    #[test]
    fn the_page_of_an_application_came_with_an_update() {
        for (version, has_it) in [
            ((22000, 1816), false),
            ((22000, 1817), true),
            ((22621, 1), false),
            ((22621, 1555), true),
            ((22631, 0), true),
            ((26100, 0), true),
            ((19045, 9999), false),
        ] {
            assert_eq!(has_own_pages(version), has_it, "{version:?}");
        }
        assert!(windows_version().unwrap().0 >= 22000);
        assert_eq!(
            Page::Own.address(),
            "ms-settings:defaultapps?registeredAppUser=Leview"
        );
    }
}
