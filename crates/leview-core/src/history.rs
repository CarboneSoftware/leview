//! Where the user left the long videos: `history.json` (FR-27 and architecture, section 4). It never leaves the computer.

use std::path::Path;
use std::{fs, io};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::settings::write_whole;

/// The name of the file in the data folder of Leview.
pub const FILE: &str = "history.json";
/// The most videos that are remembered.
pub const MOST: usize = 200;
/// A shorter video is seen again from its beginning.
const LONG_MS: u64 = 10 * 60 * 1000;
/// Whoever leaves a video this soon has not begun it.
const BEGINNING_MS: u64 = 30 * 1000;
/// The part of a video, in percent, after which it has been seen.
const SEEN: u64 = 95;
/// More than a file with [`MOST`] of the longest paths, so that another thing with its name is not read whole.
const MAX_BYTES: u64 = 32 << 20;

/// Whether there is something to remember of a video of that length.
pub fn is_long(duration_ms: u64) -> bool {
    duration_ms >= LONG_MS
}

/// Whether a video that was left at that point is offered from it.
pub fn is_halfway(position_ms: u64, duration_ms: u64) -> bool {
    let is_seen = u128::from(position_ms) * 100 >= u128::from(duration_ms) * u128::from(SEEN);
    is_long(duration_ms) && position_ms >= BEGINNING_MS && !is_seen
}

/// Which video it is. Another one that takes its name almost never has its size too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Video {
    pub path: String,
    pub size: u64,
}

impl Video {
    /// For Windows, the letters of a name are the same in capitals.
    fn has_name_of(&self, other: &Self) -> bool {
        self.path.to_lowercase() == other.path.to_lowercase()
    }
}

/// Where a video was left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    #[serde(flatten)]
    video: Video,
    position_ms: u64,
    duration_ms: u64,
    /// Milliseconds since 1970, in universal time.
    saved_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct History {
    version: u32,
    /// The oldest one first.
    entries: Vec<Entry>,
}

impl Default for History {
    fn default() -> Self {
        Self {
            version: 1,
            entries: Vec::new(),
        }
    }
}

/// What there was in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub history: History,
    /// The file has something that is not in `history`, such as a video that nobody would see nor forget. It has to be
    /// replaced.
    pub is_damaged: bool,
}

impl History {
    /// Reads the file. What makes no sense in it is left out.
    pub fn read(path: &Path) -> io::Result<Read> {
        let default = |is_damaged| Read {
            history: Self::default(),
            is_damaged,
        };
        match fs::metadata(path) {
            Ok(file) if file.len() > MAX_BYTES => return Ok(default(true)),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(default(false)),
            Err(error) => return Err(error),
        }
        Ok(Self::parse(&fs::read(path)?))
    }

    fn parse(text: &[u8]) -> Read {
        let fields: Map<String, Value> = serde_json::from_slice(text).unwrap_or_default();
        let written = fields.get("entries").and_then(Value::as_array);
        let count = written.map(Vec::len);
        let mut entries: Vec<Entry> = written
            .into_iter()
            .flatten()
            .filter_map(|entry| Entry::deserialize(entry).ok())
            .filter(|entry| is_halfway(entry.position_ms, entry.duration_ms))
            .collect();
        entries.sort_by_key(|entry| entry.saved_at);
        let mut history = Self {
            entries,
            ..Self::default()
        };
        history.shorten();
        Read {
            is_damaged: count != Some(history.entries.len()),
            history,
        }
    }

    /// Writes the file whole or not at all.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        write_whole(path, self)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Where a video was left, if it was halfway.
    pub fn position_of(&self, video: &Video) -> Option<u64> {
        let is_it =
            |entry: &&Entry| entry.video.size == video.size && entry.video.has_name_of(video);
        self.entries
            .iter()
            .rfind(is_it)
            .map(|entry| entry.position_ms)
    }

    /// A video has been left at that point. If it is not halfway, what was known of it is not true any more. It says whether
    /// something has changed.
    pub fn leave(&mut self, video: Video, position_ms: u64, duration_ms: u64, now: u64) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|entry| !entry.video.has_name_of(&video));
        let is_new = is_halfway(position_ms, duration_ms);
        if is_new {
            // The clock of the computer may have gone back, and this is the last one anyway.
            let last = self.entries.last().map_or(0, |entry| entry.saved_at);
            self.entries.push(Entry {
                video,
                position_ms,
                duration_ms,
                saved_at: now.max(last),
            });
            self.shorten();
        }
        is_new || self.entries.len() != before
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Forgets the oldest ones if there are too many.
    fn shorten(&mut self) {
        let extra = self.entries.len().saturating_sub(MOST);
        self.entries.drain(..extra);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: u64 = 60_000;
    const FILM: u64 = 90 * MINUTE;
    /// 43:10.
    const LEFT: u64 = 43 * MINUTE + 10_000;

    fn video(name: &str) -> Video {
        Video {
            path: format!(r"C:\Vídeos\{name}"),
            size: 7,
        }
    }

    /// FR-27/AC-2.
    #[test]
    fn only_what_is_halfway_is_remembered() {
        for (position, duration, expected) in [
            (LEFT, FILM, true),
            (29_999, FILM, false),
            (30_000, FILM, true),
            (20_000, FILM, false),
            // 1:25:30 is where its last 5 % begins.
            (85 * MINUTE + 29_999, FILM, true),
            (85 * MINUTE + 30_000, FILM, false),
            (88 * MINUTE, FILM, false),
            (5 * MINUTE, 10 * MINUTE, true),
            (5 * MINUTE, 10 * MINUTE - 1, false),
            (u64::MAX, u64::MAX, false),
            (0, 0, false),
        ] {
            assert_eq!(is_halfway(position, duration), expected, "{position}");
            let mut history = History::default();
            assert_eq!(history.leave(video("a"), position, duration, 1), expected);
            assert_eq!(
                history.position_of(&video("a")),
                expected.then_some(position)
            );
        }
    }

    #[test]
    fn a_video_is_the_one_with_its_path_and_its_size() {
        let mut history = History::default();
        history.leave(video("Ñandú.mkv"), LEFT, FILM, 1);
        assert_eq!(history.position_of(&video("ñANDÚ.MKV")), Some(LEFT));
        assert_eq!(history.position_of(&video("other.mkv")), None);
        let other = Video {
            size: 8,
            ..video("Ñandú.mkv")
        };
        assert_eq!(history.position_of(&other), None);
        // It has taken its place.
        history.leave(other.clone(), MINUTE, FILM, 2);
        assert_eq!(history.position_of(&other), Some(MINUTE));
        assert_eq!(history.entries.len(), 1);
    }

    #[test]
    fn what_was_seen_to_the_end_is_forgotten() {
        let mut history = History::default();
        history.leave(video("a"), LEFT, FILM, 1);
        assert!(history.leave(video("a"), FILM, FILM, 2));
        assert!(history.is_empty());
        assert!(!history.leave(video("a"), FILM, FILM, 3), "it was nothing");
    }

    /// FR-27/AC-4.
    #[test]
    fn the_oldest_one_goes_when_there_are_too_many() {
        let mut history = History::default();
        for number in 0..MOST as u64 {
            history.leave(video(&number.to_string()), LEFT, FILM, number);
        }
        // The first one is the last one again.
        history.leave(video("0"), LEFT, FILM, 1_000);
        history.leave(video("new"), LEFT, FILM, 1_001);
        assert_eq!(history.entries.len(), MOST);
        assert_eq!(history.position_of(&video("1")), None);
        for name in ["0", "2", "199", "new"] {
            assert_eq!(history.position_of(&video(name)), Some(LEFT), "{name}");
        }
        // Also if the clock goes back.
        history.leave(video("late"), LEFT, FILM, 5);
        let read = History::parse(&serde_json::to_vec(&history).unwrap());
        assert!(!read.is_damaged);
        let read = read.history;
        assert_eq!(read, history);
        assert_eq!(read.position_of(&video("2")), None);
        assert_eq!(read.position_of(&video("late")), Some(LEFT));
    }

    #[test]
    fn the_file_is_that_of_the_architecture_and_what_is_wrong_in_it_is_left_out() {
        let folder = std::env::temp_dir().join(format!("leview-history-{}", std::process::id()));
        let path = folder.join(FILE);
        let read = |path| {
            let Read {
                history,
                is_damaged,
            } = History::read(path).unwrap();
            (history, is_damaged)
        };
        assert_eq!(read(&path), (History::default(), false));
        let mut history = History::default();
        history.leave(video("a"), LEFT, FILM, 9);
        history.write(&path).unwrap();
        let text: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let entry = serde_json::json!({
            "path": r"C:\Vídeos\a", "size": 7, "position_ms": LEFT, "duration_ms": FILM, "saved_at": 9
        });
        assert_eq!(text, serde_json::json!({"version": 1, "entries": [entry]}));
        assert_eq!(read(&path), (history.clone(), false));

        let mut seen = entry.clone();
        seen["position_ms"] = FILM.into();
        let some = serde_json::json!({"entries": [7, {"path": "b"}, seen, entry], "new": 1});
        fs::write(&path, some.to_string()).unwrap();
        assert_eq!(read(&path), (history, true));
        for broken in ["", "[]", "{\"entries\":{}}", "\0\0"] {
            fs::write(&path, broken).unwrap();
            assert_eq!(read(&path), (History::default(), true), "{broken}");
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
