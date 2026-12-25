//! Libraries that are loaded while the program runs, only from a full path.

use std::ffi::{CStr, c_void};
use std::io;
use std::path::Path;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{PCSTR, PCWSTR};

use crate::wide;

/// A library that stays loaded until the process ends, so what it gives is always valid.
#[derive(Clone, Copy)]
pub struct Library(HMODULE);

impl Library {
    /// Loads the library of this file. What it needs in turn can only come from Windows.
    pub fn load(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a library needs its full path",
            ));
        }
        let path = wide(path);
        // SAFETY: the path ends with zero. The library is one of those that Leview installs.
        let library =
            unsafe { LoadLibraryExW(PCWSTR(path.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32)? };
        Ok(Self(library))
    }

    /// The address of a function, never null.
    pub fn function(&self, name: &CStr) -> io::Result<*const c_void> {
        // SAFETY: the library is loaded and the name ends with zero.
        let address = unsafe { GetProcAddress(self.0, PCSTR(name.as_ptr().cast())) };
        address
            .map(|address| address as *const c_void)
            .ok_or_else(io::Error::last_os_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_library_with_its_full_path_is_loaded() {
        assert!(Library::load(Path::new("version.dll")).is_err());
        let windows = std::env::var_os("SystemRoot").unwrap();
        let path = Path::new(&windows).join(r"System32\version.dll");
        let library = Library::load(&path).unwrap();
        assert!(!library.function(c"VerQueryValueW").unwrap().is_null());
        assert!(library.function(c"NoSuchFunction").is_err());
    }
}
