//! Shows files in File Explorer.

use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{SHOpenFolderAndSelectItems, SHParseDisplayName};
use windows::core::PCWSTR;

use crate::link::in_apartment;
use crate::wide;

/// Opens the folder of a file, with the file selected. Never call it from the UI thread.
pub fn show_in_folder(path: PathBuf) -> io::Result<()> {
    in_apartment(move || {
        let item = Item::of(&path)?;
        // SAFETY: COM is ready in this thread, and the item lives until the call returns. Without a list of items,
        // it is the one that is selected in its folder.
        unsafe { SHOpenFolderAndSelectItems(item.0, None, 0)? };
        Ok(())
    })
}

/// A file as the shell of Windows knows it.
struct Item(*mut ITEMIDLIST);

impl Item {
    /// Fails if it is not there.
    fn of(path: &Path) -> io::Result<Self> {
        // The shell of Windows has its own words for a file that is missing.
        path.symlink_metadata()?;
        let path = wide(path);
        let mut item = std::ptr::null_mut();
        // SAFETY: the text ends with a zero, and Windows only writes in `item`.
        unsafe { SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut item, 0, None)? };
        Ok(Self(item))
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        // SAFETY: Windows has reserved it for this value, and nobody else uses it.
        unsafe { CoTaskMemFree(Some(self.0.cast())) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_found_and_a_missing_one_says_so() {
        let folder = std::env::temp_dir().join(format!("leview-show-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("Añil, 日本 & co.txt");
        std::fs::write(&file, "text").unwrap();
        // Only what comes before the window: no test opens File Explorer.
        let find = |path: PathBuf| in_apartment(move || Item::of(&path).map(|_| ()));
        assert!(find(file.clone()).is_ok());
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(
            show_in_folder(file).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }
}
