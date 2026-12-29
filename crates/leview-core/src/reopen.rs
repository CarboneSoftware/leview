//! The windows that have to come back after an update: `reopen.json` (architecture, section 4). It is written just before the
//! update and read once. Another program may have written it, so nothing in it is taken for granted.

use std::path::{Component, Path, PathBuf, Prefix};
use std::{fs, io};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ipc::WidePath;
use crate::queue::Repeat;
use crate::settings::{field, write_whole};

/// The name of the file in the data folder of Leview.
pub const FILE: &str = "reopen.json";
/// More than what is written with [`MOST_SONGS`] of long paths, so that another thing with its name is not read whole.
const MAX_BYTES: u64 = 32 << 20;
const MOST_WINDOWS: usize = 200;
/// A window with more songs comes back with those of the folder of the current one.
pub const MOST_SONGS: usize = 20_000;
/// More than what any file lasts.
const MOST_MS: u64 = 1_000 * 60 * 60 * 1000;
/// In design pixels, how far a window can be from the corner of the main screen, and how large it can be.
const FARTHEST: f32 = 100_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// An image, a video or the start screen.
    Media,
    Music,
    Settings,
}

/// A path that can be read in the file or, if it is not valid Unicode, its units.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum Name {
    Text(String),
    Units(WidePath),
}

impl From<&Path> for Name {
    fn from(path: &Path) -> Self {
        path.to_str()
            .map_or_else(|| Self::Units(path.into()), |text| Self::Text(text.into()))
    }
}

impl From<Name> for PathBuf {
    fn from(name: Name) -> Self {
        match name {
            Name::Text(text) => text.into(),
            Name::Units(units) => units.into(),
        }
    }
}

/// A window as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Reopened {
    pub kind: Kind,
    /// One, none for the start screen and the settings, or the songs of a queue.
    pub files: Vec<PathBuf>,
    /// Which of the files it was at.
    pub current: usize,
    pub position_ms: u64,
    /// Left, top, width and height in design pixels, while it is not maximised.
    pub bounds: Option<[f32; 4]>,
    pub is_maximised: bool,
    /// The numbers in `files` of what plays in each place, if they were shuffled.
    pub order: Option<Vec<usize>>,
    pub repeat: Repeat,
}

/// The same in the file.
#[derive(Serialize)]
struct Written<'a> {
    kind: Kind,
    files: Vec<Name>,
    current: usize,
    position_ms: u64,
    bounds: Option<[f32; 4]>,
    maximised: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    order: Option<&'a [usize]>,
    repeat: Repeat,
}

impl<'a> From<&'a Reopened> for Written<'a> {
    fn from(window: &'a Reopened) -> Self {
        Self {
            kind: window.kind,
            files: window
                .files
                .iter()
                .map(|file| file.as_path().into())
                .collect(),
            current: window.current,
            position_ms: window.position_ms,
            bounds: window.bounds,
            maximised: window.is_maximised,
            order: window.order.as_deref(),
            repeat: window.repeat,
        }
    }
}

/// Writes the file whole or not at all. The window in front goes last.
pub fn write(windows: &[Reopened], path: &Path) -> io::Result<()> {
    #[derive(Serialize)]
    struct File<'a> {
        version: u32,
        windows: Vec<Written<'a>>,
    }
    let file = File {
        version: 1,
        windows: windows.iter().map(Written::from).collect(),
    };
    write_whole(path, &file)
}

/// Reads the file and deletes it, so that the windows come back only once. What makes no sense in it is left out.
pub fn take(path: &Path) -> io::Result<Vec<Reopened>> {
    let read = match fs::metadata(path) {
        Ok(file) if file.len() > MAX_BYTES => Ok(Vec::new()),
        Ok(_) => fs::read(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => Err(error),
    };
    fs::remove_file(path)?;
    Ok(parse(&read?))
}

fn parse(text: &[u8]) -> Vec<Reopened> {
    let fields: Map<String, Value> = serde_json::from_slice(text).unwrap_or_default();
    if field::<u32>(&fields, "version") != Some(1) {
        return Vec::new();
    }
    let windows = fields.get("windows").and_then(Value::as_array);
    let windows = windows.into_iter().flatten().filter_map(Value::as_object);
    windows.filter_map(window).take(MOST_WINDOWS).collect()
}

fn window(fields: &Map<String, Value>) -> Option<Reopened> {
    let kind = field(fields, "kind")?;
    let files: Vec<Name> = field(fields, "files").unwrap_or_default();
    let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
    let current = field(fields, "current").unwrap_or_default();
    let is_right = match kind {
        Kind::Media => files.len() <= 1,
        Kind::Music => (1..=MOST_SONGS).contains(&files.len()) && current < files.len(),
        Kind::Settings => files.is_empty(),
    };
    if !is_right || !files.iter().all(|file| is_of_a_drive(file)) {
        return None;
    }
    Some(Reopened {
        kind,
        files,
        current: if kind == Kind::Music { current } else { 0 },
        position_ms: field(fields, "position_ms")
            .filter(|ms| *ms <= MOST_MS)
            .unwrap_or_default(),
        bounds: field(fields, "bounds").filter(is_a_place),
        is_maximised: field(fields, "maximised").unwrap_or_default(),
        order: field(fields, "order"),
        repeat: field(fields, "repeat").unwrap_or_default(),
    })
}

/// Whether it is the whole path of something in a drive or in a network, and not a device or a pipe.
fn is_of_a_drive(path: &Path) -> bool {
    let is_known = match path.components().next() {
        Some(Component::Prefix(prefix)) => matches!(
            prefix.kind(),
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) | Prefix::UNC(..) | Prefix::VerbatimUNC(..)
        ),
        _ => false,
    };
    is_known && path.is_absolute()
}

fn is_a_place(bounds: &[f32; 4]) -> bool {
    let [left, top, width, height] = *bounds;
    let is_near = |distance: f32| distance.abs() <= FARTHEST;
    let is_size = |side: f32| (1.0..=FARTHEST).contains(&side);
    is_near(left) && is_near(top) && is_size(width) && is_size(height)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    use super::*;

    fn window(kind: Kind, files: &[&str]) -> Reopened {
        Reopened {
            kind,
            files: files.iter().map(PathBuf::from).collect(),
            current: 0,
            position_ms: 0,
            bounds: Some([10.0, 20.5, 1280.0, 800.0]),
            is_maximised: false,
            order: None,
            repeat: Repeat::Off,
        }
    }

    #[test]
    fn the_windows_come_back_once() {
        let folder = std::env::temp_dir().join(format!("leview-reopen-{}", std::process::id()));
        let path = folder.join(FILE);
        assert_eq!(take(&path).unwrap(), []);
        let odd = OsString::from_wide(&[0x43, 0x3A, 0x5C, 0xD800, 0x61]);
        let windows = [
            window(Kind::Settings, &[]),
            window(Kind::Media, &[]),
            Reopened {
                files: vec![odd.into()],
                is_maximised: true,
                ..window(Kind::Media, &[])
            },
            Reopened {
                position_ms: 240_000,
                ..window(Kind::Media, &[r"\\server\videos\Bahía.mp4"])
            },
            Reopened {
                current: 2,
                order: Some(vec![2, 0, 1]),
                repeat: Repeat::All,
                ..window(Kind::Music, &[r"C:\1.mp3", r"C:\2.mp3", r"C:\3.mp3"])
            },
        ];
        write(&windows, &path).unwrap();
        let text: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(text["version"], 1);
        assert_eq!(text["windows"][3]["files"][0], r"\\server\videos\Bahía.mp4");
        assert_eq!(text["windows"][4]["repeat"], "all");
        assert_eq!(take(&path).unwrap(), windows);
        assert!(!path.exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_makes_no_sense_is_left_out() {
        let read = |windows: Value| {
            let file = serde_json::json!({"version": 1, "windows": windows, "new": 1});
            parse(file.to_string().as_bytes())
        };
        let song = r"C:\1.mp3";
        for wrong in [
            serde_json::json!(7),
            serde_json::json!({"files": [song]}),
            serde_json::json!({"kind": "other"}),
            serde_json::json!({"kind": "media", "files": [song, song]}),
            serde_json::json!({"kind": "media", "files": ["1.png"]}),
            serde_json::json!({"kind": "media", "files": ["C:1.png"]}),
            serde_json::json!({"kind": "media", "files": [r"\1.png"]}),
            serde_json::json!({"kind": "media", "files": ["--register"]}),
            serde_json::json!({"kind": "media", "files": [r"\\.\pipe\other"]}),
            serde_json::json!({"kind": "media", "files": [r"\\?\GLOBALROOT\Device\x"]}),
            serde_json::json!({"kind": "music", "files": []}),
            serde_json::json!({"kind": "music", "files": [song], "current": 1}),
            serde_json::json!({"kind": "settings", "files": [song]}),
        ] {
            assert_eq!(read(serde_json::json!([wrong])), [], "{wrong}");
        }

        let odd = serde_json::json!([7, {
            "kind": "media", "files": [r"C:\1.png"], "current": 9, "position_ms": u64::MAX,
            "bounds": [0, 0, 1e30, 5], "maximised": 1, "repeat": "never"
        }]);
        let expected = Reopened {
            bounds: None,
            ..window(Kind::Media, &[r"C:\1.png"])
        };
        assert_eq!(read(odd), [expected]);
        for bounds in ["[0,0,0,0]", "[0,0,-5,5]", "[0,0,5]", "[null,0,5,5]", "7"] {
            let text =
                format!(r#"{{"version":1,"windows":[{{"kind":"settings","bounds":{bounds}}}]}}"#);
            assert_eq!(parse(text.as_bytes())[0].bounds, None, "{bounds}");
        }
        let many = vec![serde_json::json!({"kind": "media"}); MOST_WINDOWS + 1];
        assert_eq!(read(many.into()).len(), MOST_WINDOWS);
        for broken in [
            "",
            "[]",
            "{}",
            r#"{"version":2,"windows":[{"kind":"media"}]}"#,
        ] {
            assert_eq!(parse(broken.as_bytes()), [], "{broken}");
        }
    }
}
