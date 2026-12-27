//! What the processes of Leview say to each other: one JSON object per line (architecture, 5.2 and 5.3).

use std::ffi::OsString;
use std::io::{self, BufRead, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::formats::FormatId;
use crate::limits::MESSAGE_BYTES;
use crate::picture::Size;
use crate::{Error, ErrorKind};

/// A path as Windows has it, in UTF-16 units, because a name may not be valid Unicode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WidePath(Vec<u16>);

impl From<&Path> for WidePath {
    fn from(path: &Path) -> Self {
        Self(path.as_os_str().encode_wide().collect())
    }
}

impl From<WidePath> for PathBuf {
    fn from(path: WidePath) -> Self {
        OsString::from_wide(&path.0).into()
    }
}

/// What a second Leview asks of the first one. Without files, a start screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenRequest {
    pub open: Vec<WidePath>,
}

/// The first Leview has opened what was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accepted {
    pub ok: bool,
}

/// An object that this process can use, by its number: a file or a section of shared memory.
pub type HandleValue = u64;

/// A numbered request to a worker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request<C> {
    pub id: u64,
    #[serde(flatten)]
    pub command: C,
}

/// The answer to the request with the same number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply<T> {
    pub id: u64,
    #[serde(flatten)]
    pub outcome: Outcome<T>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome<T> {
    Ok(T),
    Err(Error),
}

impl<T> From<Result<T, Error>> for Outcome<T> {
    fn from(result: Result<T, Error>) -> Self {
        match result {
            Ok(value) => Self::Ok(value),
            Err(error) => Self::Err(error),
        }
    }
}

impl<T> From<Outcome<T>> for Result<T, Error> {
    fn from(outcome: Outcome<T>) -> Self {
        match outcome {
            Outcome::Ok(value) => Ok(value),
            Outcome::Err(error) => Err(error),
        }
    }
}

/// What an image worker can do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ImageCommand {
    /// Decodes a file, keeps its picture and writes it, reduced to fit, in `section`.
    Open {
        file: HandleValue,
        /// In lower case, without the dot.
        extension: String,
        /// The size of the stage, in real pixels.
        fit: Size,
        section: HandleValue,
    },
    /// Writes a part of the open picture, with another size, in `section`.
    Render {
        /// Left, top, width and height in the upright picture.
        region: [u32; 4],
        out: Size,
        section: HandleValue,
    },
    /// Decodes a file that may be opened next, and keeps only its picture reduced to fit. The worker has
    /// room for [`PREFETCHED`] of them and forgets the oldest one.
    Prefetch {
        key: u64,
        file: HandleValue,
        extension: String,
        fit: Size,
    },
    /// Writes the picture that was prefetched with this key, with the same answer as `open`. The whole picture
    /// was not kept: to draw a part of it, the file has to be opened.
    UsePrefetched { key: u64, section: HandleValue },
    /// Plays the open file, whose frames are reduced to fit, until another one is opened. They come as
    /// events, each one in a section that nobody else writes until it is released.
    Animate {
        fit: Size,
        sections: [HandleValue; FRAME_SLOTS],
    },
    /// Gives back the section of a frame. It has no answer.
    Release { slot: usize },
    /// Forgets the open picture and its animation. Those that were prefetched stay.
    Close,
    /// Reads the tags of a song, and nothing of what the worker has changes. With a section, it also writes the
    /// cover there, reduced to fit.
    Song {
        file: HandleValue,
        extension: String,
        fit: Size,
        section: Option<HandleValue>,
    },
    /// Reads what an image says about itself besides its pixels, and nothing of what the worker has changes.
    Metadata { file: HandleValue },
}

/// Sections in which the frames of an animation come.
pub const FRAME_SLOTS: usize = 4;
/// Files that a worker keeps prefetched: the next one and the previous one.
pub const PREFETCHED: usize = 2;

/// What an image worker says without being asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum ImageEvent {
    /// The next frame of the animation is in a section.
    Frame {
        slot: usize,
        /// How long it stays on screen.
        delay_ms: u32,
        /// Its number in the file.
        index: u32,
    },
    /// There are no more: it has played as many times as its file says, or it cannot go on.
    AnimationEnd,
}

/// The open picture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageInfo {
    pub format: FormatId,
    /// Size of the upright picture.
    pub width: u32,
    pub height: u32,
    /// Bits of each channel in the file.
    pub bit_depth: u8,
    /// Bits of each pixel in the file, with all its channels.
    pub pixel_bits: u16,
    /// Whether something can be seen through it.
    pub has_alpha: bool,
    pub pages: u32,
    pub animated: bool,
    /// Size of what was written in the section.
    pub rendered: Size,
}

/// What the tags of a song say. The texts are in one line and never empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SongInfo {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    /// Size of the cover that was written in the section. Nothing if it has none that can be shown, or if nobody
    /// asked for it.
    pub cover: Option<Size>,
}

/// What a media worker can do. It answers `load` when the file is open or cannot be opened, `seek` when
/// the point is reached or after 2 s, and the others at once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum MediaCommand {
    /// Opens a file, instead of the one it had.
    Load {
        path: WidePath,
        paused: bool,
        start_ms: u64,
        /// Whether to play its picture, and not only its sound.
        video: bool,
        /// The window where the picture goes. Without one it is decoded and not shown.
        window: Option<i64>,
    },
    Play,
    Pause,
    /// Closes the file.
    Stop,
    Quit,
    Seek {
        ms: u64,
        /// Goes to that point and not to a near one, which is faster.
        exact: bool,
    },
    /// From 0 to 100.
    Volume {
        value: u8,
    },
    Mute {
        value: bool,
    },
    Speed {
        value: f64,
    },
}

/// What a media worker says without being asked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum MediaEvent {
    /// The file is open.
    Loaded(MediaInfo),
    /// Its first picture is on screen.
    FirstFrame,
    /// The position, ten times per second at most.
    Time {
        ms: u64,
    },
    State(PlayState),
    Warning {
        sound_unsupported: bool,
    },
    /// Playback cannot go past this point, because of the file.
    Stopped {
        ms: u64,
        kind: ErrorKind,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MediaInfo {
    /// Nothing if the file does not say it.
    pub duration_ms: Option<u64>,
    pub video: Option<VideoInfo>,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoInfo {
    /// Size of the picture in the file, before turning it. Zero if it is not known before decoding it.
    pub width: u32,
    pub height: u32,
    /// Degrees that it is turned clockwise to be upright.
    pub rotation: u32,
    pub fps: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    /// Its number among those of its kind.
    pub id: i64,
    pub kind: TrackKind,
    pub language: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    pub channels: Option<u32>,
    /// Whether it comes from another file.
    pub external: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayState {
    pub paused: bool,
    pub ended: bool,
    /// It waits for the disk.
    pub buffering: bool,
}

/// An answer that says only that the work is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Done {}

/// Writes a message, at once so that messages of several threads do not mix.
pub fn write_message(output: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    if line.len() > MESSAGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the message is too long",
        ));
    }
    output.write_all(&line)?;
    output.flush()
}

/// Reads a line, or nothing if the other side has closed. It never keeps more than [`MESSAGE_BYTES`].
pub fn read_line(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    input
        .by_ref()
        .take(MESSAGE_BYTES as u64)
        .read_until(b'\n', &mut line)?;
    match line.last() {
        None => Ok(None),
        Some(b'\n') => Ok(Some(line)),
        Some(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a message without an end",
        )),
    }
}

/// Reads a message, or nothing if the other side has closed.
pub fn read_message<T: DeserializeOwned>(input: &mut impl BufRead) -> io::Result<Option<T>> {
    match read_line(input)? {
        Some(line) => Ok(Some(serde_json::from_slice(&line)?)),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_replies_are_those_of_the_architecture() {
        let request = Request {
            id: 7,
            command: ImageCommand::Open {
                file: 12,
                extension: "jpg".to_owned(),
                fit: [1280, 756],
                section: 16,
            },
        };
        let text = serde_json::to_string(&request).unwrap();
        assert_eq!(
            text,
            r#"{"id":7,"cmd":"open","file":12,"extension":"jpg","fit":[1280,756],"section":16}"#
        );
        assert_eq!(
            serde_json::from_str::<Request<ImageCommand>>(&text).unwrap(),
            request
        );

        for (command, text) in [
            (
                ImageCommand::Prefetch {
                    key: 3,
                    file: 12,
                    extension: "jpg".to_owned(),
                    fit: [1280, 704],
                },
                r#"{"id":7,"cmd":"prefetch","key":3,"file":12,"extension":"jpg","fit":[1280,704]}"#,
            ),
            (
                ImageCommand::UsePrefetched {
                    key: 3,
                    section: 16,
                },
                r#"{"id":7,"cmd":"use_prefetched","key":3,"section":16}"#,
            ),
            (
                ImageCommand::Animate {
                    fit: [1280, 704],
                    sections: [16, 20, 24, 28],
                },
                r#"{"id":7,"cmd":"animate","fit":[1280,704],"sections":[16,20,24,28]}"#,
            ),
            (
                ImageCommand::Release { slot: 2 },
                r#"{"id":7,"cmd":"release","slot":2}"#,
            ),
            (ImageCommand::Close, r#"{"id":7,"cmd":"close"}"#),
            (
                ImageCommand::Song {
                    file: 12,
                    extension: "mp3".to_owned(),
                    fit: [288, 288],
                    section: None,
                },
                r#"{"id":7,"cmd":"song","file":12,"extension":"mp3","fit":[288,288],"section":null}"#,
            ),
            (
                ImageCommand::Metadata { file: 12 },
                r#"{"id":7,"cmd":"metadata","file":12}"#,
            ),
        ] {
            let request = Request { id: 7, command };
            assert_eq!(serde_json::to_string(&request).unwrap(), text);
            assert_eq!(
                serde_json::from_str::<Request<ImageCommand>>(text).unwrap(),
                request
            );
        }
        let frame = ImageEvent::Frame {
            slot: 1,
            delay_ms: 40,
            index: 9,
        };
        assert_eq!(
            serde_json::to_string(&frame).unwrap(),
            r#"{"event":"frame","slot":1,"delay_ms":40,"index":9}"#
        );

        let song = SongInfo {
            title: Some("Bruma".to_owned()),
            duration_ms: Some(5_000),
            ..SongInfo::default()
        };
        assert_eq!(
            serde_json::to_string(&song).unwrap(),
            r#"{"title":"Bruma","artist":null,"album":null,"duration_ms":5000,"cover":null}"#
        );

        let done = Reply {
            id: 7,
            outcome: Outcome::Ok(Done {}),
        };
        assert_eq!(serde_json::to_string(&done).unwrap(), r#"{"id":7,"ok":{}}"#);
        let failed: Reply<Done> =
            serde_json::from_str(r#"{"id":7,"err":{"kind":"damaged","detail":"…"}}"#).unwrap();
        assert_eq!(
            Result::from(failed.outcome).unwrap_err().kind,
            ErrorKind::Damaged
        );
    }

    #[test]
    fn the_messages_of_a_player_are_those_of_the_architecture() {
        let commands = [
            (
                MediaCommand::Load {
                    path: WidePath::from(Path::new("a")),
                    paused: false,
                    start_ms: 0,
                    video: true,
                    window: Some(66),
                },
                r#"{"id":1,"cmd":"load","path":[97],"paused":false,"start_ms":0,"video":true,"window":66}"#,
            ),
            (MediaCommand::Pause, r#"{"id":1,"cmd":"pause"}"#),
            (
                MediaCommand::Seek {
                    ms: 90,
                    exact: true,
                },
                r#"{"id":1,"cmd":"seek","ms":90,"exact":true}"#,
            ),
            (
                MediaCommand::Volume { value: 40 },
                r#"{"id":1,"cmd":"volume","value":40}"#,
            ),
        ];
        for (command, text) in commands {
            let request = Request { id: 1, command };
            assert_eq!(serde_json::to_string(&request).unwrap(), text);
            assert_eq!(
                serde_json::from_str::<Request<MediaCommand>>(text).unwrap(),
                request
            );
        }
        let events = [
            (MediaEvent::FirstFrame, r#"{"event":"first_frame"}"#),
            (MediaEvent::Time { ms: 5 }, r#"{"event":"time","ms":5}"#),
            (
                MediaEvent::State(PlayState::default()),
                r#"{"event":"state","paused":false,"ended":false,"buffering":false}"#,
            ),
            (
                MediaEvent::Loaded(MediaInfo::default()),
                r#"{"event":"loaded","duration_ms":null,"video":null,"tracks":[]}"#,
            ),
            (
                MediaEvent::Stopped {
                    ms: 9,
                    kind: ErrorKind::Damaged,
                },
                r#"{"event":"stopped","ms":9,"kind":"damaged"}"#,
            ),
        ];
        for (event, text) in events {
            assert_eq!(serde_json::to_string(&event).unwrap(), text);
            assert_eq!(serde_json::from_str::<MediaEvent>(text).unwrap(), event);
        }
    }

    #[test]
    fn a_path_that_is_not_unicode_survives_the_trip() {
        let path = PathBuf::from(OsString::from_wide(&[0x43, 0x3A, 0x5C, 0xD800, 0xF1]));
        let mut line = Vec::new();
        let request = OpenRequest {
            open: vec![WidePath::from(path.as_path())],
        };
        write_message(&mut line, &request).unwrap();
        let read: OpenRequest = read_message(&mut line.as_slice()).unwrap().unwrap();
        assert_eq!(PathBuf::from(read.open[0].clone()), path);
    }

    #[test]
    fn a_message_ends_with_its_line_and_has_a_limit() {
        let mut two: &[u8] = b"{\"ok\":true}\n{\"ok\":false}\n";
        assert!(read_message::<Accepted>(&mut two).unwrap().unwrap().ok);
        assert!(!read_message::<Accepted>(&mut two).unwrap().unwrap().ok);
        assert!(read_message::<Accepted>(&mut two).unwrap().is_none());

        assert!(read_line(&mut &b"{\"ok\":tr"[..]).is_err());
        let endless = vec![b' '; MESSAGE_BYTES + 1];
        assert!(read_line(&mut endless.as_slice()).is_err());
        assert!(write_message(&mut Vec::new(), &"x".repeat(MESSAGE_BYTES)).is_err());
    }
}
