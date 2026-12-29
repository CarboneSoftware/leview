//! What the user does to a video, and how FFmpeg saves it (architecture, section 5.7). Nothing here reads a file or starts a
//! program: [`plan_export`] decides from what `ffprobe` has said.

use serde::{Deserialize, Serialize};

use crate::formats::{FormatId, FormatInfo};
use crate::limits::TRACKS;
use crate::picture::Size;
use crate::save;
use crate::{Error, ErrorKind};

/// The shortest part that can be kept.
pub const LEAST_MS: u64 = 100;
/// A start that is so near the chosen one looks the same as it, because times are written with tenths.
const SAME_US: u64 = 50_000;
/// Where a copy starts to look for its first picture: a bit before it, so that rounding its time never leaves it out.
const BEFORE_US: u64 = 1;

/// How a video is cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cut {
    /// The tracks are copied, so it starts in a key picture.
    #[default]
    Quick,
    /// It starts and ends where the user said, and the picture and the sound are compressed again.
    Exact,
}

/// What was done to a video. It is small, so undoing keeps a whole one for each step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoEdit {
    length_ms: u64,
    start_ms: u64,
    end_ms: u64,
    pub cut: Cut,
    /// Clockwise quarter turns, from 0 to 3.
    turns: u8,
    pub mute: bool,
}

impl VideoEdit {
    /// All of a video of that length, as it is.
    pub fn new(length_ms: u64) -> Self {
        Self {
            length_ms,
            start_ms: 0,
            end_ms: length_ms,
            cut: Cut::default(),
            turns: 0,
            mute: false,
        }
    }

    pub fn length_ms(&self) -> u64 {
        self.length_ms
    }

    pub fn start_ms(&self) -> u64 {
        self.start_ms
    }

    pub fn end_ms(&self) -> u64 {
        self.end_ms
    }

    pub fn selected_ms(&self) -> u64 {
        self.end_ms - self.start_ms
    }

    /// Whether something is left out.
    pub fn is_trimmed(&self) -> bool {
        self.start_ms > 0 || self.end_ms < self.length_ms
    }

    /// Moves the start, which never reaches the end.
    pub fn set_start(&mut self, ms: u64) {
        self.start_ms = ms.min(self.end_ms.saturating_sub(LEAST_MS));
    }

    pub fn set_end(&mut self, ms: u64) {
        let least = self.start_ms.saturating_add(LEAST_MS).min(self.length_ms);
        self.end_ms = ms.clamp(least, self.length_ms);
    }

    /// Clockwise, or the other way if it is below zero.
    pub fn turn(&mut self, quarters: i8) {
        self.turns = (i16::from(self.turns) + i16::from(quarters)).rem_euclid(4) as u8;
    }

    /// Degrees, clockwise.
    pub fn rotation(&self) -> u16 {
        u16::from(self.turns) * 90
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamKind {
    Video,
    /// A picture that goes with the file.
    Cover,
    Audio,
    Subtitle,
    /// A file inside the file, such as the fonts of the subtitles.
    Attachment,
    /// Something that is neither seen nor heard, such as the position of a camera.
    Data,
}

/// A track of a file, as `ffprobe` says it. Its texts come from the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    /// Its place in the file.
    pub index: u32,
    pub kind: StreamKind,
    /// As FFmpeg calls it. Empty if it does not know it.
    pub codec: String,
    /// The four letters with which the container names it.
    pub tag: String,
    pub language: Option<String>,
    pub title: Option<String>,
    /// Bits of each channel of the picture.
    pub bits: u8,
    /// It has more light than a common screen.
    pub is_hdr: bool,
    pub is_interlaced: bool,
    /// Of the picture in the file, before it is turned.
    pub size: Size,
    /// Degrees that it is turned to be upright, clockwise.
    pub rotation: i32,
    /// It is also seen as in a mirror.
    pub is_mirrored: bool,
    pub channels: u32,
    pub sample_rate: u32,
    pub bit_rate: Option<u64>,
    /// When it ends, in millionths of a second from the beginning of the file, if the file says it.
    pub end_us: Option<u64>,
    pub is_default: bool,
    pub is_forced: bool,
}

impl Default for Stream {
    fn default() -> Self {
        Self {
            index: 0,
            kind: StreamKind::Video,
            codec: String::new(),
            tag: String::new(),
            language: None,
            title: None,
            bits: 8,
            is_hdr: false,
            is_interlaced: false,
            size: [0, 0],
            rotation: 0,
            is_mirrored: false,
            channels: 0,
            sample_rate: 0,
            bit_rate: None,
            end_us: None,
            is_default: false,
            is_forced: false,
        }
    }
}

/// What there is in a file, for whoever has to write it again.
#[derive(Clone, Debug, PartialEq)]
pub struct Contents {
    pub format: FormatId,
    /// That of its name, in lower case.
    pub extension: String,
    pub bytes: Option<u64>,
    /// What the clock of the file says at its beginning, in millionths of a second.
    pub start_us: i64,
    pub streams: Vec<Stream>,
    pub has_chapters: bool,
    /// It has the tags with which phones say where and with what it was recorded.
    pub has_phone_tags: bool,
    /// When it was recorded, if it is a date that can be written again.
    pub recorded: Option<String>,
}

impl Contents {
    fn of_kind(&self, kind: StreamKind) -> impl Iterator<Item = &Stream> {
        self.streams
            .iter()
            .filter(move |stream| stream.kind == kind)
    }

    pub fn has_sound(&self) -> bool {
        self.of_kind(StreamKind::Audio).next().is_some()
    }

    /// Whether turning it compresses its picture again, because the container has no mark that says how it is seen.
    pub fn turning_compresses(&self) -> bool {
        !has_turn_mark(self.format)
    }

    /// Whether the picture of what is saved is another one, and not a copy.
    fn encodes(&self, edit: &VideoEdit) -> bool {
        let is_exact = edit.cut == Cut::Exact && edit.is_trimmed();
        is_exact || edit.rotation() != 0 && self.turning_compresses()
    }
}

/// What happens with a track.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Copy,
    /// It is written again with this encoder, or kind of subtitles.
    Encode(&'static str),
    Drop,
}

/// A track that will not be in what is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub kind: StreamKind,
    pub title: Option<String>,
    pub language: Option<String>,
}

/// Why what is saved is in another format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Because {
    /// Leview does not write that of the original.
    Unwritable,
    /// That of the original cannot have what the picture turns into when it is compressed again.
    Picture,
    /// Leview does not write that kind of picture in that of the original, although it is only copied.
    Codec,
}

/// What the user has to know before saving.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// It starts in the key picture before the chosen point. In milliseconds.
    StartsEarlier {
        at_ms: u64,
        chosen_ms: u64,
    },
    OtherFormat {
        to: FormatId,
        from: FormatId,
        because: Because,
    },
    /// The picture is compressed again only to turn it.
    Compressed,
    /// The sound is compressed again because the new file, which has this format, cannot have it as it is.
    SoundCompressed(FormatId),
    Lost(Vec<Lost>),
}

/// Why the original cannot be replaced (BR-02).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoReplacement {
    /// What is saved has another format.
    OtherFormat,
    /// Some of its tracks would be lost.
    Lost,
}

/// How a video is saved.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportPlan {
    pub format: FormatId,
    /// That of the file, without the dot.
    pub extension: String,
    /// What happens with each track, by its place in the original.
    pub tracks: Vec<(u32, Action)>,
    /// Where it really starts, in millionths of a second.
    pub start_us: u64,
    /// How long it is, more or less.
    pub length_us: u64,
    /// How long its picture is. It is less if that of the original ends before the rest.
    pub picture_us: u64,
    pub notices: Vec<Notice>,
    pub replacement: Result<(), NoReplacement>,
    /// What it takes on the disk, more or less, if everything is copied.
    pub bytes: Option<u64>,
    /// Each time that FFmpeg opens the original, with its options.
    inputs: Vec<Vec<String>>,
    output: Vec<String>,
}

impl ExportPlan {
    /// The arguments of FFmpeg, without those that are the same for all the files nor that of where it writes. `common` goes
    /// before each time that the original is opened, whose name is `input`.
    pub fn arguments(&self, common: &[String], input: &str) -> Vec<String> {
        let mut all = Vec::new();
        for options in &self.inputs {
            all.extend(common.iter().chain(options).cloned());
            all.extend(["-i".to_owned(), input.to_owned()]);
        }
        all.extend(self.output.iter().cloned());
        all
    }
}

/// Those whose files say how their picture is turned.
fn has_turn_mark(format: FormatId) -> bool {
    matches!(format, FormatId::Mp4 | FormatId::Mov | FormatId::ThreeGp)
}

/// What a video turns into when it is compressed again.
fn picture_encoder(stream: &Stream) -> &'static str {
    if stream.bits > 8 || stream.is_hdr {
        "libx265"
    } else {
        "libx264"
    }
}

fn codec_of(encoder: &str) -> &str {
    match encoder {
        "libx264" => "h264",
        "libx265" => "hevc",
        "libmp3lame" => "mp3",
        "libopus" => "opus",
        "libvorbis" => "vorbis",
        other => other,
    }
}

/// The one that writes a sound in its own codec, if there is one that people would not hear.
fn sound_encoder(stream: &Stream) -> Option<&'static str> {
    // These two do not write more channels.
    let is_surround = stream.channels > 6;
    Some(match stream.codec.as_str() {
        "aac" => "aac",
        "mp3" if stream.channels <= 2 => "libmp3lame",
        "mp2" if stream.channels <= 2 => "mp2",
        "ac3" if !is_surround => "ac3",
        "eac3" if !is_surround => "eac3",
        "opus" => "libopus",
        "vorbis" => "libvorbis",
        "flac" => "flac",
        "alac" => "alac",
        codec => PCM.iter().copied().find(|known| *known == codec)?,
    })
}

/// The kinds of sound without compression that can be written as they are read.
const PCM: [&str; 13] = [
    "pcm_s16le",
    "pcm_s16be",
    "pcm_s24le",
    "pcm_s24be",
    "pcm_s32le",
    "pcm_s32be",
    "pcm_f32le",
    "pcm_f32be",
    "pcm_f64le",
    "pcm_f64be",
    "pcm_u8",
    "pcm_alaw",
    "pcm_mulaw",
];

/// Kbit/s of a sound that is written again: not less than it had, within what the codec allows.
fn sound_rate(encoder: &str, stream: &Stream) -> Option<u64> {
    let channels = u64::from(stream.channels.max(1));
    let own = stream.bit_rate.map(|rate| rate.div_ceil(1000));
    let is_own = stream.codec == codec_of(encoder);
    let of_own = |usual: u64, most: u64| own.map_or(usual, |own| own.max(usual)).min(most);
    Some(match encoder {
        "aac" if is_own => of_own((64 * channels).max(128), 512 * channels.min(2)),
        "aac" => (64 * channels).max(256),
        "libmp3lame" => of_own(192, 320),
        // What it allows depends on both.
        "mp2" if stream.sample_rate < 32_000 => 80 * channels,
        "mp2" => 192 * channels,
        "ac3" => of_own(96 * channels.max(2), 640),
        "eac3" => of_own(96 * channels.max(2), 3_024),
        "libopus" => of_own(64 * channels.max(2), 256 * channels),
        _ => return None,
    })
}

const TEXTS: [&str; 6] = ["subrip", "ass", "ssa", "webvtt", "mov_text", "text"];

/// A container that Leview writes, with what FFmpeg can put in it.
#[derive(Clone, Copy)]
struct Container {
    format: FormatId,
    /// The camera of a Blu-ray, whose packets are longer.
    is_m2ts: bool,
}

impl Container {
    fn new(format: FormatId, extension: &str) -> Self {
        Self {
            format,
            is_m2ts: format == FormatId::Ts && matches!(extension, "m2ts" | "mts"),
        }
    }

    fn holds_picture(self, codec: &str) -> bool {
        match self.format {
            FormatId::Mp4 => matches!(
                codec,
                "h264"
                    | "hevc"
                    | "av1"
                    | "vp9"
                    | "vvc"
                    | "mpeg4"
                    | "mpeg2video"
                    | "mpeg1video"
                    | "mjpeg"
            ),
            FormatId::ThreeGp => matches!(codec, "h264" | "mpeg4" | "h263"),
            FormatId::Webm => matches!(codec, "vp8" | "vp9" | "av1"),
            FormatId::Ts => matches!(
                codec,
                "h264" | "hevc" | "vvc" | "mpeg4" | "mpeg2video" | "mpeg1video" | "vc1"
            ),
            // Those of the original are there already, but nobody reads this one in it.
            FormatId::Avi => !codec.is_empty() && codec != "hevc",
            _ => !codec.is_empty(),
        }
    }

    fn holds_sound(self, codec: &str) -> bool {
        match self.format {
            FormatId::Mp4 => {
                matches!(
                    codec,
                    "aac" | "mp3" | "mp2" | "ac3" | "eac3" | "alac" | "flac" | "opus" | "dts"
                ) || is_plain(codec)
            }
            FormatId::ThreeGp => matches!(codec, "aac" | "amr_nb" | "amr_wb"),
            FormatId::Webm => matches!(codec, "opus" | "vorbis"),
            FormatId::Ts => {
                matches!(
                    codec,
                    "aac" | "aac_latm" | "mp3" | "mp2" | "ac3" | "eac3" | "dts" | "truehd" | "opus"
                ) || self.is_m2ts && codec == "pcm_bluray"
            }
            // These have a layout that only their container knows.
            FormatId::Mkv => {
                !matches!(
                    codec,
                    "" | "pcm_dvd" | "pcm_bluray" | "speex" | "nellymoser"
                ) && !codec.starts_with("adpcm_swf")
            }
            _ => !codec.is_empty(),
        }
    }

    /// What happens with subtitles.
    fn subtitles(self, codec: &str) -> Action {
        let is_text = TEXTS.contains(&codec);
        match self.format {
            FormatId::Mp4 | FormatId::Mov | FormatId::ThreeGp => match codec {
                "mov_text" => Action::Copy,
                "eia_608" if self.format == FormatId::Mov => Action::Copy,
                "dvd_subtitle" if self.format == FormatId::Mp4 => Action::Copy,
                _ if is_text => Action::Encode("mov_text"),
                _ => Action::Drop,
            },
            FormatId::Mkv => match codec {
                "mov_text" | "text" => Action::Encode("subrip"),
                "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle" | "hdmv_text_subtitle" => {
                    Action::Copy
                }
                _ if is_text => Action::Copy,
                _ => Action::Drop,
            },
            FormatId::Webm if codec == "webvtt" => Action::Copy,
            FormatId::Webm if is_text => Action::Encode("webvtt"),
            FormatId::Ts => match codec {
                "dvb_subtitle" | "dvb_teletext" => Action::Copy,
                "hdmv_pgs_subtitle" if self.is_m2ts => Action::Copy,
                _ => Action::Drop,
            },
            _ => Action::Drop,
        }
    }

    /// `encodes` if its sound has to be written again to be cut where it was said.
    fn sound(self, stream: &Stream, encodes: bool) -> Action {
        if !encodes && self.holds_sound(&stream.codec) {
            return Action::Copy;
        }
        // Without compression, nothing is lost in one that loses nothing.
        if !encodes && stream.codec.starts_with("pcm_") && self.holds_sound("flac") {
            return Action::Encode("flac");
        }
        let own = sound_encoder(stream).filter(|encoder| self.holds_sound(codec_of(encoder)));
        if stream.codec.is_empty() {
            Action::Drop
        } else {
            Action::Encode(own.unwrap_or("aac"))
        }
    }

    fn action(self, stream: &Stream, contents: &Contents, wanted: Wanted) -> Action {
        match stream.kind {
            StreamKind::Video if stream.codec.is_empty() => Action::Drop,
            StreamKind::Video if wanted.picture => Action::Encode(picture_encoder(stream)),
            StreamKind::Video if self.holds_picture(&stream.codec) => Action::Copy,
            StreamKind::Audio if wanted.no_sound => Action::Drop,
            StreamKind::Audio => self.sound(stream, wanted.sound),
            StreamKind::Subtitle => self.subtitles(&stream.codec),
            // The others lose it, or make a video of it.
            StreamKind::Cover
                if self.format == FormatId::Mp4
                    && matches!(stream.codec.as_str(), "mjpeg" | "png" | "bmp") =>
            {
                Action::Copy
            }
            StreamKind::Attachment
                if self.format == FormatId::Mkv && contents.format == FormatId::Mkv =>
            {
                Action::Copy
            }
            // What a sports camera measures.
            StreamKind::Data
                if stream.tag == "gpmd" && matches!(self.format, FormatId::Mp4 | FormatId::Mov) =>
            {
                Action::Copy
            }
            _ => Action::Drop,
        }
    }

    fn arguments(self) -> Vec<String> {
        let name = match self.format {
            FormatId::Mov => "mov",
            FormatId::ThreeGp => "3gp",
            FormatId::Mkv => "matroska",
            FormatId::Webm => "webm",
            FormatId::Avi => "avi",
            FormatId::Ts => "mpegts",
            _ => "mp4",
        };
        let mut arguments = vec!["-f".to_owned(), name.to_owned()];
        if self.is_m2ts {
            arguments.extend(["-mpegts_m2ts_mode", "1"].map(str::to_owned));
        }
        arguments
    }
}

fn is_plain(codec: &str) -> bool {
    PCM[..10].contains(&codec)
}

/// What has to be compressed again.
#[derive(Clone, Copy)]
struct Wanted {
    picture: bool,
    sound: bool,
    no_sound: bool,
}

/// Whether a file of another format can become an MP4 with all that it has, and players would read it.
fn fits_mp4(contents: &Contents, wanted: Wanted) -> bool {
    let of_all = |kind, fits: &dyn Fn(&Stream) -> bool| contents.of_kind(kind).all(fits);
    let picture = |stream: &Stream| {
        wanted.picture
            || matches!(
                stream.codec.as_str(),
                "h264" | "hevc" | "av1" | "vp9" | "mpeg4"
            )
    };
    let sound = |stream: &Stream| {
        let is_read = |codec: &str| {
            matches!(
                codec,
                "aac" | "mp3" | "ac3" | "eac3" | "alac" | "flac" | "opus"
            )
        };
        wanted.no_sound
            || is_read(&stream.codec)
            // Written again in its own codec, it would not fit either.
            || wanted.sound && sound_encoder(stream).is_none()
    };
    let subtitles = |stream: &Stream| TEXTS.contains(&stream.codec.as_str());
    of_all(StreamKind::Video, &picture)
        && of_all(StreamKind::Audio, &sound)
        && of_all(StreamKind::Subtitle, &subtitles)
        && of_all(StreamKind::Attachment, &|_| false)
}

/// Where it goes, and why if it is not the container of the original.
fn container(contents: &Contents, wanted: Wanted) -> (Container, Option<Because>) {
    let own = Container::new(contents.format, &contents.extension);
    let fits = contents.of_kind(StreamKind::Video).all(|stream| {
        let codec = if wanted.picture {
            codec_of(picture_encoder(stream))
        } else {
            &stream.codec
        };
        codec.is_empty() || own.holds_picture(codec)
    });
    let because = if !FormatInfo::of(contents.format).writable {
        Because::Unwritable
    } else if !fits {
        if wanted.picture {
            Because::Picture
        } else {
            Because::Codec
        }
    } else {
        return (own, None);
    };
    let format = if fits_mp4(contents, wanted) {
        FormatId::Mp4
    } else {
        FormatId::Mkv
    };
    (Container::new(format, ""), Some(because))
}

/// Whether the container writes this again by itself, from what it knows of the rest.
fn is_made_again(stream: &Stream, contents: &Contents) -> bool {
    match stream.tag.as_str() {
        // The names of the chapters.
        "text" => contents.has_chapters,
        // The hour of the camera, which is also a tag.
        "tmcd" => true,
        _ => false,
    }
}

/// Decides how a video is saved with what was done to it. `key_us` is where the last key picture at or before the start is.
/// A quick cut starts in it, and an exact one is read from it on, so it has to be known whenever the start has moved. Without
/// that it does not matter.
pub fn plan_export(
    contents: &Contents,
    edit: &VideoEdit,
    key_us: u64,
) -> Result<ExportPlan, Error> {
    let is_encoded = contents.encodes(edit);
    let wanted = Wanted {
        picture: is_encoded,
        sound: edit.cut == Cut::Exact && edit.is_trimmed(),
        no_sound: edit.mute,
    };
    let (container, because) = container(contents, wanted);
    let mut tracks = Vec::new();
    let mut lost = Vec::new();
    for (place, stream) in contents.streams.iter().enumerate() {
        let action = if place < TRACKS {
            container.action(stream, contents, wanted)
        } else {
            Action::Drop
        };
        let is_unwanted = stream.kind == StreamKind::Audio && edit.mute;
        if action == Action::Drop && !is_unwanted && !is_made_again(stream, contents) {
            lost.push(Lost {
                kind: stream.kind,
                title: stream.title.clone(),
                language: stream.language.clone(),
            });
        }
        tracks.push((stream.index, action));
    }
    let is_kept = |stream: &Stream| {
        let action = tracks.iter().find(|(index, _)| *index == stream.index);
        action.is_some_and(|(_, action)| *action != Action::Drop)
    };
    if !contents.of_kind(StreamKind::Video).any(is_kept) {
        return Err(Error::new(ErrorKind::Unsupported, "it has no picture"));
    }

    let chosen_us = edit.start_ms * 1000;
    let key_us = key_us.min(chosen_us);
    let start_us = if is_encoded { chosen_us } else { key_us };
    let mut notices = Vec::new();
    if chosen_us - start_us >= SAME_US {
        notices.push(Notice::StartsEarlier {
            at_ms: start_us / 1000,
            chosen_ms: edit.start_ms,
        });
    }
    if let Some(because) = because {
        notices.push(Notice::OtherFormat {
            to: container.format,
            from: contents.format,
            because,
        });
    }
    if is_encoded && !wanted.sound {
        notices.push(Notice::Compressed);
    }
    let is_worse = |(stream, (_, action)): (&Stream, &(u32, Action))| {
        stream.kind == StreamKind::Audio
            && matches!(action, Action::Encode(encoder) if *encoder != "flac")
    };
    if !wanted.sound && contents.streams.iter().zip(&tracks).any(is_worse) {
        notices.push(Notice::SoundCompressed(container.format));
    }
    let replacement = if because.is_some() {
        Err(NoReplacement::OtherFormat)
    } else if !lost.is_empty() {
        Err(NoReplacement::Lost)
    } else {
        Ok(())
    };
    if !lost.is_empty() {
        notices.push(Notice::Lost(lost));
    }

    let length_us = edit.end_ms * 1000 - start_us;
    let pictures = contents.of_kind(StreamKind::Video).filter(|of| is_kept(of));
    let ends: Option<Vec<_>> = pictures.map(|stream| stream.end_us).collect();
    let picture_end = ends.and_then(|ends| ends.into_iter().max());
    let picture_us =
        picture_end.map_or(length_us, |end| end.saturating_sub(start_us).min(length_us));
    let dropped: Option<u64> = contents
        .streams
        .iter()
        .filter(|stream| !is_kept(stream) && stream.kind == StreamKind::Audio)
        .map(|stream| Some(stream.bit_rate? / 8 * edit.length_ms / 1000))
        .sum();
    let bytes = contents.bytes.zip(dropped).filter(|_| !is_encoded);
    let bytes = bytes.map(|(bytes, dropped)| {
        let part = length_us as f64 / (edit.length_ms.max(1) * 1000) as f64;
        (bytes.saturating_sub(dropped) as f64 * part.min(1.0)) as u64
    });
    let (inputs, output) = arguments(contents, edit, container, &tracks, key_us, start_us);
    Ok(ExportPlan {
        format: container.format,
        extension: save::extension(container.format, &contents.extension).to_owned(),
        tracks,
        start_us,
        length_us,
        picture_us,
        notices,
        replacement,
        bytes,
        inputs,
        output,
    })
}

/// `12.345678`.
fn seconds(us: u64) -> String {
    format!("{}.{:06}", us / 1_000_000, us % 1_000_000)
}

type Arguments = Vec<String>;

fn put<const N: usize>(all: &mut Arguments, more: [&str; N]) {
    all.extend(more.map(str::to_owned));
}

/// The options of each input, and those of the output.
fn arguments(
    contents: &Contents,
    edit: &VideoEdit,
    container: Container,
    tracks: &[(u32, Action)],
    key_us: u64,
    start_us: u64,
) -> (Vec<Arguments>, Arguments) {
    let kept: Vec<_> = contents
        .streams
        .iter()
        .zip(tracks)
        .filter(|(_, (_, action))| *action != Action::Drop)
        .map(|(stream, (_, action))| (stream, action))
        .collect();
    let mut first = Arguments::new();
    if matches!(contents.format, FormatId::Mpeg | FormatId::Vob) {
        // Many of its pictures do not say when they are shown.
        put(&mut first, ["-fflags", "+genpts"]);
    }
    if edit.rotation() != 0 {
        // The mark is written as it is, or the picture is turned as it says if it is compressed again.
        for (place, stream) in contents.of_kind(StreamKind::Video).enumerate() {
            let turn = i32::from(edit.rotation());
            // The mirror goes after the turn.
            let turned = if stream.is_mirrored {
                stream.rotation - turn
            } else {
                stream.rotation + turn
            };
            // It counts the other way.
            let degrees = (-turned).rem_euclid(360).to_string();
            put(
                &mut first,
                [&format!("-display_rotation:v:{place}"), &degrees],
            );
            if stream.is_mirrored {
                first.push(format!("-display_hflip:v:{place}"));
            }
        }
    }
    let has_cover = kept
        .iter()
        .any(|(stream, _)| stream.kind == StreamKind::Cover);
    // It looks from the key picture on, because some containers only find those. An MP4 finds any, and there a cut of what
    // comes out would also take the cover away.
    let from_us = if has_cover && start_us > key_us {
        start_us
    } else {
        key_us.saturating_sub(BEFORE_US)
    };
    if edit.start_ms > 0 && from_us > 0 {
        put(&mut first, ["-ss", &seconds(from_us)]);
    }
    // From there, what is left until the start.
    let skipped_us = if edit.start_ms > 0 && start_us > key_us {
        start_us - from_us
    } else {
        0
    };
    let mut inputs = vec![first];
    if has_cover {
        // It is only at the beginning, so the file is read again from there.
        inputs.push(Arguments::new());
    }

    let mut output = Arguments::new();
    if skipped_us > 0 {
        put(&mut output, ["-ss", &seconds(skipped_us)]);
    }
    if edit.end_ms < edit.length_ms {
        let length = edit.end_ms * 1000 - start_us;
        put(&mut output, ["-t", &seconds(length)]);
    }
    for (stream, _) in &kept {
        let input = usize::from(stream.kind == StreamKind::Cover);
        put(&mut output, ["-map", &format!("{input}:{}", stream.index)]);
    }
    put(&mut output, ["-map_metadata", "0", "-map_chapters", "0"]);
    put(&mut output, ["-c", "copy"]);
    if edit.start_ms > 0 && from_us > 0 {
        // Without it, a copy also has what there is between the point where it began to look and its start. From the
        // beginning nothing is left out: the first key picture may be a bit before what is seen.
        put(&mut output, ["-copypriorss", "0"]);
    }
    for (place, (stream, action)) in kept.iter().enumerate() {
        encoding(&mut output, place, stream, action, container, edit);
        disposition(&mut output, place, stream);
    }
    if has_turn_mark(container.format) {
        if contents.has_phone_tags && !has_cover {
            // Otherwise it only writes those that it knows. With them, it writes no cover.
            put(&mut output, ["-movflags", "+use_metadata_tags"]);
        }
        if let Some(recorded) = &contents.recorded {
            // Such a file can say it twice, and then nobody understands it.
            put(
                &mut output,
                ["-metadata", &format!("creation_time={recorded}")],
            );
        }
    }
    output.extend(container.arguments());
    (inputs, output)
}

/// How a track is written, by its place in the new file.
fn encoding(
    output: &mut Arguments,
    place: usize,
    stream: &Stream,
    action: &Action,
    container: Container,
    edit: &VideoEdit,
) {
    let Action::Encode(encoder) = action else {
        return;
    };
    let of = |name: &str| format!("-{name}:{place}");
    put(output, [&of("c"), encoder]);
    if stream.kind != StreamKind::Video {
        if let Some(rate) = sound_rate(encoder, stream) {
            put(output, [&of("b"), &format!("{rate}k")]);
        } else if *encoder == "libvorbis" {
            put(output, [&of("q"), "7"]);
        }
        return;
    }
    let is_deep = *encoder == "libx265";
    let (quality, pixels) = if is_deep {
        ("20", "yuv420p10le")
    } else {
        ("18", "yuv420p")
    };
    put(output, [&of("crf"), quality]);
    put(output, [&of("preset"), "medium"]);
    put(output, [&of("pix_fmt"), pixels]);
    if is_deep {
        put(output, [&of("x265-params"), "log-level=error"]);
        if has_turn_mark(container.format) {
            // The name with which every player knows it.
            put(output, [&of("tag"), "hvc1"]);
        }
    } else if stream.is_interlaced && edit.rotation() == 0 {
        // Its two halves are of different moments, and the player has to know it.
        put(output, [&of("flags"), "+ilme+ildct"]);
    }
    if stream.size.iter().any(|side| side % 2 != 0) {
        // Its colours take squares of two pixels.
        put(output, [&of("filter"), "crop=trunc(iw/2)*2:trunc(ih/2)*2"]);
    }
}

/// Which tracks a player chooses. If nobody says it, FFmpeg turns on subtitles that were off.
fn disposition(output: &mut Arguments, place: usize, stream: &Stream) {
    let marks = match stream.kind {
        StreamKind::Cover => "attached_pic",
        StreamKind::Attachment | StreamKind::Data => return,
        _ => match (stream.is_default, stream.is_forced) {
            (true, true) => "default+forced",
            (true, false) => "default",
            (false, true) => "forced",
            (false, false) => "0",
        },
    };
    put(output, [&format!("-disposition:{place}"), marks]);
}

#[cfg(test)]
mod tests;
