//! The files of a folder, as File Explorer shows them. It is never read on the UI thread: a network drive can
//! take seconds.

use std::cmp::Ordering;
use std::ffi::OsStr;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::{fs, io};

use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_FLAGS_AND_ATTRIBUTES,
};
use windows::Win32::UI::Shell::StrCmpLogicalW;
use windows::core::PCWSTR;

use crate::wide;

/// What never takes part, although it is in the folder.
const LEFT_OUT: FILE_FLAGS_AND_ATTRIBUTES =
    FILE_FLAGS_AND_ATTRIBUTES(FILE_ATTRIBUTE_DIRECTORY.0 | FILE_ATTRIBUTE_HIDDEN.0);

/// The files of a folder whose name is `wanted`, in no particular order, without subfolders or hidden files.
pub fn files(folder: &Path, wanted: impl Fn(&Path) -> bool) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        // One that goes away meanwhile is as if it had never been there.
        let Ok(entry) = entry else { continue };
        if !wanted(Path::new(&entry.file_name())) {
            continue;
        }
        // Windows has already given them with the name, so this does not go to the disk.
        let Ok(attributes) = entry.metadata().map(|data| data.file_attributes()) else {
            continue;
        };
        if attributes & LEFT_OUT.0 == 0 {
            files.push(entry.path());
        }
    }
    Ok(files)
}

/// The order of names of File Explorer: numbers as numbers, and capitals like small letters (BR-05).
pub fn compare(one: &OsStr, other: &OsStr) -> Ordering {
    let (one, other) = (wide(one), wide(other));
    // SAFETY: both texts end with a zero and live until the call returns.
    let order = unsafe { StrCmpLogicalW(PCWSTR(one.as_ptr()), PCWSTR(other.as_ptr())) };
    order.cmp(&0)
}

#[cfg(test)]
mod tests {
    use windows::Win32::Storage::FileSystem::SetFileAttributesW;

    use super::*;

    #[test]
    fn names_have_the_order_of_file_explorer() {
        let mut names = [
            "IMG_10.jpg",
            "img_9.jpg",
            "IMG_2.jpg",
            "b.jpg",
            "Á.jpg",
            "a (2).jpg",
            "a.jpg",
            "a (10).jpg",
            "IMG_0002b.jpg",
        ];
        names.sort_by(|one, other| compare(one.as_ref(), other.as_ref()));
        let place = |name| names.iter().position(|other| *other == name).unwrap();
        for (first, second) in [
            ("IMG_2.jpg", "img_9.jpg"),
            ("img_9.jpg", "IMG_10.jpg"),
            ("a (2).jpg", "a (10).jpg"),
            ("a.jpg", "b.jpg"),
            ("Á.jpg", "b.jpg"),
            ("b.jpg", "IMG_2.jpg"),
        ] {
            assert!(place(first) < place(second), "{names:?}");
        }
        assert_eq!(compare("A.JPG".as_ref(), "a.jpg".as_ref()), Ordering::Equal);
    }

    #[test]
    fn hidden_files_subfolders_and_other_files_are_left_out() {
        let folder = std::env::temp_dir().join(format!("leview-folder-{}", std::process::id()));
        fs::create_dir_all(folder.join("folder.jpg")).unwrap();
        for name in ["IMG_10.jpg", "IMG_2.jpg", "IMG_3.jpg", "notes.txt"] {
            fs::write(folder.join(name), "").unwrap();
        }
        let hidden = wide(folder.join("IMG_3.jpg"));
        // SAFETY: the text ends with a zero.
        unsafe { SetFileAttributesW(PCWSTR(hidden.as_ptr()), FILE_ATTRIBUTE_HIDDEN) }.unwrap();

        let mut found = files(&folder, |name| {
            name.extension().is_some_and(|extension| extension == "jpg")
        })
        .unwrap();
        fs::remove_dir_all(&folder).unwrap();
        found.sort_by(|one, other| compare(one.as_os_str(), other.as_os_str()));
        assert_eq!(found, [folder.join("IMG_2.jpg"), folder.join("IMG_10.jpg")]);
        assert!(
            files(&folder, |_| true).is_err(),
            "it is not there any more"
        );
    }
}
