//! The images and videos of a folder, in order, and which one is showing (FR-03, BR-05). The songs of a folder
//! have the same order in their queue.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::formats::{Family, family_of_name};

/// Whether a file with this name takes part. Songs do not: they have a queue.
pub fn belongs(name: &Path) -> bool {
    matches!(family_of_name(name), Some(Family::Image | Family::Video))
}

/// Whether a file with this name goes in the queue of a song of its folder (FR-34).
pub fn is_song(name: &Path) -> bool {
    family_of_name(name) == Some(Family::Audio)
}

/// It knows nothing about disks: who uses it says how names are ordered and which files still exist.
/// Cloning it is cheap, so that both can be done away from the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderSequence {
    files: Arc<[PathBuf]>,
    current: usize,
}

impl FolderSequence {
    /// `files` are those of the folder of `current`, in any order. The current one has its place even if
    /// it is not among them, because it was deleted or its name says nothing. `compare` gets the names of two
    /// files.
    pub fn new(
        files: Vec<PathBuf>,
        current: &Path,
        compare: impl Fn(&OsStr, &OsStr) -> Ordering,
    ) -> Self {
        let mut files = files;
        // Two names may be the same for Windows, and even so they need an order.
        let order = |one: &Path, other: &Path| {
            let [first, second] = [one, other].map(|path| path.file_name().unwrap_or_default());
            compare(first, second).then_with(|| first.cmp(second))
        };
        files.sort_by(|one, other| order(one, other));
        files.dedup();
        let same_name = |file: &PathBuf| {
            let [name, current] =
                [file.as_path(), current].map(|path| path.file_name().unwrap_or_default());
            name == current || compare(name, current).is_eq()
        };
        // The user may have written the name with other capitals.
        let place = files
            .iter()
            .position(|file| file.file_name() == current.file_name())
            .or_else(|| files.iter().position(same_name));
        let current = place.unwrap_or_else(|| {
            let place = files.partition_point(|file| order(file, current).is_lt());
            files.insert(place, current.to_owned());
            place
        });
        Self {
            files: files.into(),
            current,
        }
    }

    pub fn current(&self) -> &Path {
        &self.files[self.current]
    }

    /// All the files, and the place of the current one.
    pub fn into_files(self) -> (Vec<PathBuf>, usize) {
        (self.files.to_vec(), self.current)
    }

    /// The one after the current one, which may not exist any more.
    pub fn next(&self) -> Option<&Path> {
        self.files.get(self.current + 1).map(PathBuf::as_path)
    }

    /// The one before the current one, which may not exist any more.
    pub fn previous(&self) -> Option<&Path> {
        self.files
            .get(self.current.checked_sub(1)?)
            .map(PathBuf::as_path)
    }

    /// Moves forward that many files, or backward if it is negative. Those that do not exist any more
    /// are passed over and forgotten. If there are not enough, it stays at the last one that there is.
    pub fn go(&mut self, steps: isize, exists: impl Fn(&Path) -> bool) {
        let mut missing = BTreeSet::new();
        let mut reached = self.current;
        let mut left = steps.unsigned_abs();
        let mut place = self.current;
        while left > 0 {
            let next = if steps > 0 {
                Some(place + 1).filter(|next| *next < self.files.len())
            } else {
                place.checked_sub(1)
            };
            let Some(next) = next else { break };
            place = next;
            if exists(&self.files[place]) {
                reached = place;
                left -= 1;
            } else {
                missing.insert(place);
            }
        }
        self.current = reached;
        if !missing.is_empty() {
            self.current -= missing.range(..reached).count();
            self.files = (0..)
                .zip(self.files.iter())
                .filter(|(place, _)| !missing.contains(place))
                .map(|(_, file)| file.clone())
                .collect();
        }
    }

    /// Without the current file, which has been deleted: the one after it takes its place, or the one before it if it
    /// was the last one. Nothing if there are no others.
    pub fn without_current(mut self, exists: impl Fn(&Path) -> bool) -> Option<Self> {
        let deleted = self.current().to_owned();
        self.go(1, &exists);
        if self.current() == deleted {
            self.go(-1, &exists);
        }
        if self.current() == deleted {
            return None;
        }
        let (mut files, current) = self.into_files();
        let place = files.iter().position(|file| *file == deleted)?;
        files.remove(place);
        Some(Self {
            files: files.into(),
            current: current - usize::from(place < current),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names
            .iter()
            .map(|name| Path::new(r"C:\Fotos").join(name))
            .collect()
    }

    /// Numbers as numbers and capitals as if they were not, as Windows does.
    fn natural(one: &OsStr, other: &OsStr) -> Ordering {
        let key = |name: &OsStr| {
            let name = name.to_string_lossy().to_lowercase();
            let digits: String = name.chars().filter(char::is_ascii_digit).collect();
            let letters: String = name.chars().filter(|c| !c.is_ascii_digit()).collect();
            (letters, digits.parse::<u64>().unwrap_or(0))
        };
        key(one).cmp(&key(other))
    }

    fn sequence(names: &[&str], current: &str) -> FolderSequence {
        FolderSequence::new(paths(names), &Path::new(r"C:\Fotos").join(current), natural)
    }

    fn name(path: &Path) -> &str {
        path.file_name().unwrap().to_str().unwrap()
    }

    /// The names from the current one to the last.
    fn rest(sequence: &FolderSequence) -> Vec<String> {
        let mut sequence = sequence.clone();
        let mut names = vec![name(sequence.current()).to_owned()];
        while sequence.next().is_some() {
            sequence.go(1, |_| true);
            names.push(name(sequence.current()).to_owned());
        }
        names
    }

    #[test]
    fn images_and_videos_belong_and_nothing_else() {
        for name in ["a.jpg", "A.JPEG", "b.mp4", "c.Webp", "d.mkv"] {
            assert!(belongs(Path::new(name)), "{name}");
        }
        for name in ["c.mp3", "notes.txt", "jpg", ".jpg", "a.jpg.txt"] {
            assert!(!belongs(Path::new(name)), "{name}");
        }
        for (name, song) in [
            ("c.Mp3", true),
            ("d.opus", true),
            ("a.jpg", false),
            ("mp3", false),
        ] {
            assert_eq!(is_song(Path::new(name)), song, "{name}");
        }
    }

    #[test]
    fn files_are_in_the_order_that_is_given() {
        let sequence = sequence(&["IMG_10.jpg", "img_1.jpg", "IMG_2.jpg"], "img_1.jpg");
        assert_eq!(rest(&sequence), ["img_1.jpg", "IMG_2.jpg", "IMG_10.jpg"]);
        assert_eq!(sequence.previous(), None);
        assert_eq!(name(sequence.next().unwrap()), "IMG_2.jpg");
    }

    #[test]
    fn it_goes_both_ways_and_stops_at_the_ends() {
        let mut sequence = sequence(&["1", "2", "3", "4", "5"], "2");
        let mut go = |steps| {
            sequence.go(steps, |_| true);
            name(sequence.current()).to_owned()
        };
        assert_eq!(go(1), "3");
        assert_eq!(go(-2), "1");
        assert_eq!(go(-1), "1");
        assert_eq!(go(3), "4");
        assert_eq!(go(0), "4");
        assert_eq!(go(isize::MAX), "5");
        assert_eq!(go(isize::MIN), "1");
    }

    #[test]
    fn files_that_do_not_exist_are_passed_over_and_forgotten() {
        let gone = |names: &'static [&str]| move |path: &Path| !names.contains(&name(path));
        let mut middle = sequence(&["1", "2", "3", "4", "5"], "2");
        middle.go(1, gone(&["3"]));
        assert_eq!(name(middle.current()), "4");
        middle.go(-1, |_| true);
        assert_eq!(name(middle.current()), "2", "the 3 is not there any more");

        // Two steps are two files that exist.
        let mut two = sequence(&["1", "2", "3", "4", "5"], "5");
        two.go(-2, gone(&["4", "2"]));
        assert_eq!(name(two.current()), "1");
        assert_eq!(rest(&two), ["1", "3", "5"]);

        // Nothing is left that way: it stays, and the control can be disabled.
        let mut last = sequence(&["1", "2", "3"], "1");
        last.go(1, gone(&["2", "3"]));
        assert_eq!(name(last.current()), "1");
        assert_eq!(last.next(), None);
    }

    #[test]
    fn the_current_file_always_has_a_place() {
        assert_eq!(rest(&sequence(&["1", "3"], "2")), ["2", "3"]);
        assert_eq!(rest(&sequence(&[], "a")), ["a"]);
        // The same file for Windows, with the name that it has in the folder.
        let other = sequence(&["Ab.jpg", "b.jpg"], "AB.JPG");
        assert_eq!(rest(&other), ["Ab.jpg", "b.jpg"]);
        let (files, place) = sequence(&["1", "3"], "2").into_files();
        assert_eq!((files, place), (paths(&["1", "2", "3"]), 1));
        assert_eq!(other.previous(), None);
    }

    #[test]
    fn it_does_not_look_at_more_files_than_it_needs() {
        let many: Vec<String> = (0..10_000).map(|number| number.to_string()).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let mut sequence = sequence(&many, "5000");
        let looked = std::cell::Cell::new(0);
        sequence.go(1, |_| {
            looked.set(looked.get() + 1);
            true
        });
        assert_eq!(looked.get(), 1);
        assert_eq!(name(sequence.current()), "5001");
    }

    #[test]
    fn a_deleted_file_leaves_its_place_to_the_next_one_or_to_the_one_before() {
        let after = |current: &str, gone: &[&str]| {
            let files = sequence(&["1.jpg", "2.jpg", "3.jpg", "4.jpg"], current);
            let exists = |file: &Path| !gone.contains(&name(file));
            files.without_current(exists).map(|left| {
                let current = name(left.current()).to_owned();
                let names: Vec<_> = left.files.iter().map(|file| name(file)).collect();
                (current, names.join(" ").replace(".jpg", ""))
            })
        };
        let is = |current: &str, left: &str| Some((format!("{current}.jpg"), left.to_owned()));
        assert_eq!(after("1.jpg", &[]), is("2", "2 3 4"));
        assert_eq!(after("3.jpg", &[]), is("4", "1 2 4"));
        assert_eq!(after("4.jpg", &[]), is("3", "1 2 3"));
        // Another program has deleted others.
        assert_eq!(after("2.jpg", &["3.jpg"]), is("4", "1 4"));
        assert_eq!(after("3.jpg", &["4.jpg", "2.jpg"]), is("1", "1"));
        assert_eq!(after("1.jpg", &["2.jpg", "3.jpg", "4.jpg"]), None);
        assert_eq!(
            sequence(&["1.jpg"], "1.jpg").without_current(|_| true),
            None
        );
    }
}
