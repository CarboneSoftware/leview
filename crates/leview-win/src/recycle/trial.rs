//! For the tests: a folder of their own, and what they send from it to the Recycle Bin of the user.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{env, fs, io, process};

use windows::Win32::System::Threading::GetCurrentProcess;

use crate::instance::user_of;

/// A new temporary folder, removed at its end.
///
/// What was in it can be taken out of the Recycle Bin. Everything else there belongs to the user or to other tests, and
/// it is neither touched nor told.
pub struct TrialFolder {
    path: PathBuf,
    since: SystemTime,
}

impl TrialFolder {
    pub fn new(name: &str) -> io::Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("leview-{name}-{}-{count}", process::id());
        let (path, since) = (env::temp_dir().join(name), SystemTime::now());
        // One that is already there is not of this test.
        fs::create_dir(&path)?;
        Ok(Self { path, since })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Deletes one item of the Recycle Bin for ever, if it was a file of this folder. Returns whether it was.
    pub fn take_out(&self, item: &Path) -> io::Result<bool> {
        let name = item.file_name().unwrap_or_default().to_string_lossy();
        // Each item is a file with its contents and another that says what it was.
        let Some(rest) = name.strip_prefix("$R") else {
            return Ok(false);
        };
        let record = item.with_file_name(format!("$I{rest}"));
        if !self.is_own(&fs::read(&record)?) {
            return Ok(false);
        }
        fs::remove_file(item)?;
        fs::remove_file(record)?;
        Ok(true)
    }

    /// Does the same with everything that was in this folder. Returns how many there were.
    pub fn take_out_all(&self) -> io::Result<usize> {
        // SAFETY: this handle is always open.
        let user = user_of(unsafe { GetCurrentProcess() })?;
        let root = self.path.ancestors().last().unwrap_or(&self.path);
        let mut count = 0;
        for entry in fs::read_dir(root.join("$Recycle.Bin").join(user))? {
            let path = entry?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let Some(rest) = name.strip_prefix("$I") else {
                continue;
            };
            // One that cannot be read is not of this test.
            let is_own = fs::read(&path).is_ok_and(|record| self.is_own(&record));
            if is_own && self.take_out(&path.with_file_name(format!("$R{rest}")))? {
                count += 1;
            }
        }
        Ok(count)
    }

    /// Whether a record is about a file that was in this folder, deleted since the folder is there.
    fn is_own(&self, record: &[u8]) -> bool {
        let Some((original, deleted)) = read_record(record) else {
            return false;
        };
        let is_plain = original
            .components()
            .all(|part| part != Component::ParentDir);
        is_plain
            && original != self.path
            && original.starts_with(&self.path)
            && deleted >= self.since
    }
}

impl Drop for TrialFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Where a file was and when it was deleted, as Windows 10 and later write it.
fn read_record(record: &[u8]) -> Option<(PathBuf, SystemTime)> {
    /// From 1601, where the times of Windows start, to 1970.
    const TO_UNIX: Duration = Duration::from_secs(11_644_473_600);
    let number = |from: usize| Some(u64::from_le_bytes(*record.get(from..)?.first_chunk()?));
    if number(0)? != 2 {
        return None;
    }
    let since_1601 = number(16)?;
    let since_1601 = Duration::from_secs(since_1601 / 10_000_000)
        + Duration::from_nanos(since_1601 % 10_000_000 * 100);
    let deleted = UNIX_EPOCH + since_1601.checked_sub(TO_UNIX)?;
    let units: Vec<_> = record
        .get(28..)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .take_while(|unit| *unit != 0)
        .collect();
    let path = OsString::from_wide(&units);
    // That of a very long path has the prefix for them.
    let short = path.to_str().and_then(|path| path.strip_prefix(r"\\?\"));
    let path = short.map_or_else(|| PathBuf::from(&path), PathBuf::from);
    Some((path, deleted))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(version: u64, path: &str, deleted: SystemTime) -> Vec<u8> {
        let deleted = deleted.duration_since(UNIX_EPOCH).unwrap();
        let time = (deleted.as_secs() + 11_644_473_600) * 10_000_000;
        let time = time + u64::from(deleted.subsec_nanos()) / 100;
        let units: Vec<_> = path.encode_utf16().chain([0]).collect();
        let mut record: Vec<u8> = [version, 5, time].map(u64::to_le_bytes).concat();
        record.extend((units.len() as u32).to_le_bytes());
        record.extend(units.into_iter().flat_map(u16::to_le_bytes));
        record
    }

    #[test]
    fn only_what_was_in_the_folder_is_its_own() {
        let folder = TrialFolder::new("records").unwrap();
        let inside = |name: &str| format!(r"{}\{name}", folder.path().display());
        let now = SystemTime::now() + Duration::from_secs(1);
        assert!(folder.is_own(&record(2, &inside("a.png"), now)));
        assert!(folder.is_own(&record(2, &inside(r"b\c.png"), now)));
        assert!(folder.is_own(&record(2, &format!(r"\\?\{}", inside("a.png")), now)));

        let path = folder.path().display();
        for other in [
            format!("{path}"),
            format!("{path}0\\a.png"),
            format!(r"{path}\..\a.png"),
            r"C:\Fotos\a.png".to_owned(),
            String::new(),
        ] {
            assert!(!folder.is_own(&record(2, &other, now)), "{other}");
        }
        // Another run may have had a folder with the same name.
        let before = now - Duration::from_secs(3_600);
        assert!(!folder.is_own(&record(2, &inside("a.png"), before)));
        assert!(!folder.is_own(&record(1, &inside("a.png"), now)));
        assert!(!folder.is_own(&[]) && !folder.is_own(&[2; 20]));
    }

    #[test]
    fn what_is_not_in_the_bin_is_not_taken_out() {
        let folder = TrialFolder::new("not-in-bin").unwrap();
        let file = folder.path().join("a.txt");
        fs::write(&file, "text").unwrap();
        assert!(!folder.take_out(&file).unwrap());
        assert!(file.exists());
    }
}
