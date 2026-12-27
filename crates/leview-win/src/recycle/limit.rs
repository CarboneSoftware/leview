//! How large a file may be to fit in the Recycle Bin. The shell of Windows says that a file goes there also when it is
//! larger than what the bin may have, and then it deletes it for ever.

use std::ffi::OsString;
use std::fs::File;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::AsHandle;

use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetFinalPathNameByHandleW, VOLUME_NAME_GUID,
};
use windows::core::PCWSTR;
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

use crate::{raw, wide};

const VOLUMES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
const POLICIES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
const MEGABYTE: u64 = 1 << 20;

/// What the user or who administers the computer has chosen for a drive.
#[derive(Default)]
struct Settings {
    /// Files are deleted at once.
    is_off: bool,
    megabytes: Option<u32>,
    /// The most that it may have, as a part of the drive.
    percent: Option<u32>,
}

impl Settings {
    fn of(volume: &str) -> Self {
        let mut settings = Self::default();
        if let Ok(key) = CURRENT_USER.open(format!(r"{VOLUMES}\{volume}")) {
            settings.is_off = key.get_u32("NukeOnDelete").is_ok_and(|value| value != 0);
            settings.megabytes = key.get_u32("MaxCapacity").ok();
        }
        for policies in [CURRENT_USER, LOCAL_MACHINE].map(|root| root.open(POLICIES)) {
            let Ok(policies) = policies else {
                continue;
            };
            settings.is_off |= policies
                .get_u32("NoRecycleFiles")
                .is_ok_and(|value| value != 0);
            let percent = policies.get_u32("RecycleBinSize").ok();
            settings.percent = settings.percent.into_iter().chain(percent).min();
        }
        settings
    }

    /// The size, in bytes, from which a file does not fit. `drive` is that of the whole drive, if it is known.
    fn limit(&self, drive: Option<u64>) -> u64 {
        if self.is_off {
            return 0;
        }
        let part = |percent: u32| drive.map_or(0, |drive| drive / 100 * u64::from(percent));
        let chosen = self
            .megabytes
            .map(|megabytes| u64::from(megabytes) * MEGABYTE);
        // Without a choice Windows takes a little more than this part of the drive.
        let own = chosen.unwrap_or_else(|| part(5));
        self.percent.map_or(own, |percent| own.min(part(percent)))
    }
}

/// Whether a file of this size fits in the Recycle Bin of its drive. If it cannot be known, it does not.
pub(super) fn fits(file: &File, size: u64) -> bool {
    fits_in(volume_of(file).as_deref(), size)
}

fn fits_in(volume: Option<&str>, size: u64) -> bool {
    // Without it, what the user has chosen for that place is not known either.
    let Some(volume) = volume else {
        return false;
    };
    let drive = size_of_drive(&format!(r"\\?\Volume{volume}\"));
    size < Settings::of(volume).limit(drive)
}

/// The identifier of the drive where a file really is, with its braces.
fn volume_of(file: &File) -> Option<String> {
    let mut path = vec![0; 1 << 15];
    // SAFETY: the handle is open, and Windows is told the size of the buffer.
    let length =
        unsafe { GetFinalPathNameByHandleW(raw(file.as_handle()), &mut path, VOLUME_NAME_GUID) };
    let path = OsString::from_wide(path.get(..length as usize)?);
    let path = path.to_string_lossy();
    let end = path.find('}')?;
    let volume = path.get(..=end)?.strip_prefix(r"\\?\Volume")?;
    Some(volume.to_owned())
}

fn size_of_drive(place: &str) -> Option<u64> {
    let place = wide(place);
    let mut size = 0;
    // SAFETY: the text ends with a zero, and both live until the call returns.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(place.as_ptr()), None, Some(&mut size), None) }.ok()?;
    Some(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRIVE: Option<u64> = Some(1_000 * MEGABYTE);

    #[test]
    fn the_limit_is_the_strictest_one() {
        let chosen = |megabytes| Settings {
            megabytes: Some(megabytes),
            ..Settings::default()
        };
        assert_eq!(chosen(300).limit(DRIVE), 300 * MEGABYTE);
        assert_eq!(chosen(300).limit(None), 300 * MEGABYTE);
        assert_eq!(Settings::default().limit(DRIVE), 50 * MEGABYTE);
        assert_eq!(Settings::default().limit(None), 0, "nothing is known");
        let ruled = |percent| Settings {
            percent: Some(percent),
            ..chosen(300)
        };
        assert_eq!(ruled(10).limit(DRIVE), 100 * MEGABYTE);
        assert_eq!(ruled(90).limit(DRIVE), 300 * MEGABYTE);
        assert_eq!(ruled(10).limit(None), 0);
        let off = Settings {
            is_off: true,
            ..chosen(300)
        };
        assert_eq!(off.limit(DRIVE), 0);
    }

    #[test]
    fn the_drive_of_a_file_is_known() {
        let program = std::env::current_exe().unwrap();
        let volume = volume_of(&File::open(&program).unwrap()).unwrap();
        assert!(volume.starts_with('{') && volume.ends_with('}'), "{volume}");
        let drive = size_of_drive(&format!(r"\\?\Volume{volume}\")).unwrap();
        assert!(drive > MEGABYTE);
        assert!(!fits_in(Some(&volume), drive));
    }

    #[test]
    fn nothing_fits_in_a_drive_that_is_not_known() {
        for volume in [None, Some("{00000000-0000-0000-0000-000000000000}")] {
            assert!(!fits_in(volume, 0), "{volume:?}");
        }
    }
}
