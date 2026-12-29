//! What the processes of Leview say to each other: one JSON object per line (architecture, 5.2 and 5.3).

use std::ffi::OsString;
use std::io::{self, BufRead, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::edit::EditDoc;
use crate::formats::FormatId;
use crate::glyphs::Lettering;
use crate::limits::MESSAGE_BYTES;
use crate::picture::Size;
use crate::print::{Details, Fit, Options, Printer, Reason};
use crate::save::ExportOptions;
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
    /// Writes a frame of the open animation, whole and with its own size, in `section`.
    Frame {
        /// Its number in the file.
        index: u32,
        section: HandleValue,
    },
    /// Gives the metadata of the open file for a saved picture of this size, which is upright.
    ExportMetadata {
        width: u32,
        height: u32,
        /// Something of the picture is hidden, so all that may have a copy of it is left out.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        hides: bool,
    },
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
    /// What the file has besides what is shown, each thing once.
    pub unseen: Vec<Unseen>,
    /// What a phone has left in it besides its picture, each thing once.
    pub attached: Vec<Attached>,
    /// How many dots per inch the file says that it has, in hundredths. Across and down of the upright picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density: Option<[u32; 2]>,
    /// Size of what was written in the section.
    pub rendered: Size,
}

/// Something in a file that nobody sees in its picture, and that a new file in its place would not have (BR-02).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unseen {
    /// Those of an image editor.
    Layers,
    /// Channels that are not colours nor transparency, such as a selection that was saved.
    Channels,
    /// Pictures that are not a smaller copy of the one that is shown.
    Pictures,
}

/// Something in a photo that is not seen in Leview, and that a file saved from it does not have. The user is told, and can
/// replace the photo anyway.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Attached {
    /// The short video of a photo that moves.
    Video,
    /// How much brighter each part is on a screen with more light.
    Hdr,
    /// How far each part is, with which some programs blur what is behind.
    Depth,
}

/// A frame of an animation has been written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameInfo {
    /// Whether something can be seen through it. The other frames may be different.
    pub has_alpha: bool,
}

/// The metadata of an image, ready to be written in another file. Each block is empty if there is nothing to write.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportMetadata {
    /// A TIFF without a picture.
    #[serde(with = "hexadecimal")]
    pub exif: Vec<u8>,
    #[serde(with = "hexadecimal")]
    pub xmp: Vec<u8>,
    /// The records alone.
    #[serde(with = "hexadecimal")]
    pub iptc: Vec<u8>,
    /// The texts of the format itself, with their names.
    pub texts: Vec<(String, String)>,
    /// The original has more than this, which is too long or cannot be understood.
    pub is_partial: bool,
}

impl ExportMetadata {
    /// The most bytes of each block, so that all of them fit in a message.
    pub const EXIF_BYTES: usize = 65_000;
    pub const XMP_BYTES: usize = 256 << 10;
    pub const IPTC_BYTES: usize = 65_000;
    /// The same for the texts, as they are in the message.
    pub const TEXTS_BYTES: usize = 180 << 10;

    /// Whether there is nothing that a file could keep.
    pub fn is_empty(&self) -> bool {
        self.exif.is_empty()
            && self.xmp.is_empty()
            && self.iptc.is_empty()
            && self.texts.is_empty()
            && !self.is_partial
    }
}

/// Bytes as a text with two digits for each one, which is shorter than a list of numbers.
mod hexadecimal {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let digit = |value: u8| char::from(DIGITS[usize::from(value)]);
        let text: String = bytes
            .iter()
            .flat_map(|byte| [digit(byte >> 4), digit(byte & 15)])
            .collect();
        serializer.serialize_str(&text)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        let (pairs, rest) = text.as_bytes().as_chunks::<2>();
        let value = |digit: u8| char::from(digit).to_digit(16);
        let byte = |[high, low]: &[u8; 2]| Some((value(*high)? << 4 | value(*low)?) as u8);
        let bytes: Option<Vec<u8>> = pairs.iter().map(byte).collect();
        bytes
            .filter(|_| rest.is_empty())
            .ok_or_else(|| D::Error::custom("they are not bytes"))
    }
}

/// Memory that a worker only reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub section: HandleValue,
    /// Bytes.
    pub length: usize,
}

/// What the user has done to a picture, with what is needed to draw it where there are no fonts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edits {
    pub doc: EditDoc,
    pub lettering: Lettering,
}

/// What an export worker can do. It does it once and ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ExportCommand {
    /// Encodes a picture and writes it in a file. Without one, it only says how large it would be.
    Export {
        /// The section with the picture, which has `size`. The worker only reads it.
        pixels: HandleValue,
        size: Size,
        /// What the user has done to it: an [`Edits`], which can be too long for a message. `options` has the size of what
        /// comes out of here, or another one.
        edit: Option<Block>,
        /// The files of the fonts of [`Edits::lettering`]. In the sandbox there are none.
        fonts: Vec<Block>,
        options: ExportOptions,
        metadata: ExportMetadata,
        file: Option<HandleValue>,
    },
}

/// What an export worker says while it works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum ExportEvent {
    Progress { percent: u8 },
}

/// The picture is encoded, and written if there was a file for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exported {
    pub bytes: u64,
}

/// What a print worker can do. It does it once and ends. If its input ends before, nobody wants it any more.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum PrintCommand {
    /// The printers of the user.
    Printers,
    /// How one of them is, and its paper.
    Describe { printer: String },
    /// Prints a picture. The worker gets it already decoded, and knows nothing of its file.
    Print {
        printer: String,
        options: Options,
        fit: Fit,
        /// What Windows calls it while it waits.
        title: String,
        /// Where it goes, if it is not where the printer says.
        output: Option<WidePath>,
        /// Dots per inch of what comes out of `edit`, across and down.
        density: [f64; 2],
        /// As in [`ExportCommand::Export`]. The worker only reads all of it.
        pixels: HandleValue,
        size: Size,
        edit: Option<Block>,
        fonts: Vec<Block>,
        /// The one of Leview where the user is. What the printer asks opens for it, but does not belong to it.
        window: Option<i64>,
    },
    /// Takes out of the queue of a printer a job whose worker ended without stopping it, if it is still the same one.
    Forget {
        printer: String,
        job: u32,
        title: String,
    },
}

/// What a print worker says while it prints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum PrintEvent {
    /// The job is in the queue of the printer, with this number of Windows.
    Started {
        job: u32,
    },
    Progress {
        percent: u8,
    },
    /// The printer is about to ask something, and needs the permission of the process where the user is to be in front.
    WantsFront,
    /// It has something to ask and has waited to be in front, because the user is in another program or Windows does not let
    /// it. It goes on waiting.
    NeedsUser,
    /// Whether the printer has a window open, such as the one that asks for the name of a file.
    Asking {
        is_asking: bool,
    },
    /// Windows has all of it. Whatever happens to the worker from here on, it is printed.
    Sent,
}

/// What a print worker answers. A printer that says no is an answer too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintAnswer {
    Printers(Vec<Printer>),
    Details(Details),
    Printed,
    /// Whether the job was still in the queue.
    Forgotten(bool),
    Refused(Reason),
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
/// the point is reached or after 2 s, `preview` and `save_frame` when there is a picture, and the others at once.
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
    /// Shows the picture turned that many degrees clockwise, besides how it is turned in the file.
    Rotate {
        degrees: u16,
    },
    /// The sound that is heard, by the number of its track. Nothing for none.
    AudioTrack {
        // Not `id`, which is that of the request.
        track: Option<i64>,
    },
    /// The subtitles that are shown.
    SubtitleTrack {
        track: Option<i64>,
    },
    /// Reads the subtitles of another file, and shows them.
    AddSubtitle {
        path: WidePath,
    },
    /// How much later the subtitles are shown, or earlier if it is below zero.
    SubtitleDelay {
        ms: i64,
    },
    /// The part of the picture, from its bottom, that something else covers. The subtitles go above it.
    SubtitleRoom {
        percent: u8,
    },
    /// Keeps the picture that is on screen, without subtitles, and answers its size. It is not written in a file here: the
    /// export worker does that, from its pixels.
    SaveFrame,
    /// Writes the picture that was kept in `section`, and forgets it.
    FramePixels {
        section: HandleValue,
    },
    /// Draws the picture of the video near a point in `section`, to fill `size`, and answers the size that it has. What
    /// plays does not change. If another one is asked for before it is drawn, only the last one is.
    Preview {
        ms: u64,
        size: Size,
        section: HandleValue,
    },
    /// Nobody looks at those pictures any more.
    PreviewEnd,
}

/// What a media worker answers. It says a size only to what gives a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaDone {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
}

/// What a media worker says without being asked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum MediaEvent {
    /// The file is open.
    Loaded(MediaInfo),
    /// Its first picture is on screen.
    FirstFrame,
    /// The file has other tracks than those that were said, or plays others.
    Tracks {
        tracks: Vec<Track>,
    },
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
    /// Whether it is the one of its kind that is played.
    pub selected: bool,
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
            (
                ImageCommand::Frame {
                    index: 9,
                    section: 16,
                },
                r#"{"id":7,"cmd":"frame","index":9,"section":16}"#,
            ),
            (
                ImageCommand::ExportMetadata {
                    width: 1600,
                    height: 1200,
                    hides: false,
                },
                r#"{"id":7,"cmd":"export_metadata","width":1600,"height":1200}"#,
            ),
            (
                ImageCommand::ExportMetadata {
                    width: 16,
                    height: 12,
                    hides: true,
                },
                r#"{"id":7,"cmd":"export_metadata","width":16,"height":12,"hides":true}"#,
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
            (
                MediaCommand::SubtitleTrack { track: None },
                r#"{"id":1,"cmd":"subtitle_track","track":null}"#,
            ),
            (
                MediaCommand::SubtitleDelay { ms: -500 },
                r#"{"id":1,"cmd":"subtitle_delay","ms":-500}"#,
            ),
            (MediaCommand::SaveFrame, r#"{"id":1,"cmd":"save_frame"}"#),
            (
                MediaCommand::Preview {
                    ms: 90,
                    size: [192, 108],
                    section: 16,
                },
                r#"{"id":1,"cmd":"preview","ms":90,"size":[192,108],"section":16}"#,
            ),
            (MediaCommand::PreviewEnd, r#"{"id":1,"cmd":"preview_end"}"#),
        ];
        for (command, text) in commands {
            let request = Request { id: 1, command };
            assert_eq!(serde_json::to_string(&request).unwrap(), text);
            assert_eq!(
                serde_json::from_str::<Request<MediaCommand>>(text).unwrap(),
                request
            );
        }
        for (size, text) in [(None, "{}"), (Some([192, 108]), r#"{"size":[192,108]}"#)] {
            let done = MediaDone { size };
            assert_eq!(serde_json::to_string(&done).unwrap(), text);
            assert_eq!(serde_json::from_str::<MediaDone>(text).unwrap(), done);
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
    fn the_messages_of_a_save_are_those_of_the_architecture() {
        let request = Request {
            id: 1,
            command: ExportCommand::Export {
                pixels: 12,
                size: [4032, 3024],
                edit: Some(Block {
                    section: 16,
                    length: 900,
                }),
                fonts: vec![Block {
                    section: 20,
                    length: 5000,
                }],
                options: ExportOptions {
                    format: FormatId::Jpeg,
                    quality: 90,
                    width: 1600,
                    height: 1200,
                },
                metadata: ExportMetadata {
                    exif: vec![0x4D, 0x0A, 0xFF],
                    texts: vec![("Author".to_owned(), "Ana".to_owned())],
                    ..ExportMetadata::default()
                },
                file: None,
            },
        };
        let text = serde_json::to_string(&request).unwrap();
        assert_eq!(
            text,
            r#"{"id":1,"cmd":"export","pixels":12,"size":[4032,3024],"edit":{"section":16,"length":900},"fonts":[{"section":20,"length":5000}],"options":{"format":"jpeg","quality":90,"width":1600,"height":1200},"metadata":{"exif":"4d0aff","xmp":"","iptc":"","texts":[["Author","Ana"]],"is_partial":false},"file":null}"#
        );
        let read: Request<ExportCommand> = serde_json::from_str(&text).unwrap();
        assert_eq!(read, request);
        let edits = Edits {
            doc: EditDoc::default(),
            lettering: Lettering::default(),
        };
        assert_eq!(
            serde_json::to_string(&edits).unwrap(),
            r#"{"doc":{"geometry":{"mirrored":false,"turns":0,"tilt":0,"crop":null},"adjust":{"brightness":0,"contrast":0,"saturation":0}},"lettering":{"faces":[],"texts":[]}}"#
        );
        for broken in ["4d0", "4g", "ñ"] {
            let text = text.replace("4d0aff", broken);
            assert!(serde_json::from_str::<Request<ExportCommand>>(&text).is_err());
        }
        let event = ExportEvent::Progress { percent: 40 };
        assert_eq!(
            serde_json::to_string(&event).unwrap(),
            r#"{"event":"progress","percent":40}"#
        );
    }

    #[test]
    fn the_largest_metadata_fits_in_a_message() {
        // Each of these letters takes six bytes in a message, which is the most.
        let text = "\u{1}".repeat(ExportMetadata::TEXTS_BYTES / 6);
        let metadata = ExportMetadata {
            exif: vec![0; ExportMetadata::EXIF_BYTES],
            xmp: vec![0; ExportMetadata::XMP_BYTES],
            iptc: vec![0; ExportMetadata::IPTC_BYTES],
            texts: vec![(String::new(), text)],
            is_partial: true,
        };
        let reply = Reply {
            id: u64::MAX,
            outcome: Outcome::Ok(metadata),
        };
        let mut line = Vec::new();
        write_message(&mut line, &reply).unwrap();
        // With room for the rest of the order of a save.
        assert!(line.len() + 1000 < MESSAGE_BYTES);
        let read: Reply<ExportMetadata> = read_message(&mut line.as_slice()).unwrap().unwrap();
        assert_eq!(read, reply);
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
