//! What the user does to a video or a song, and how FFmpeg saves it (architecture, section 5.7). Nothing here reads a file or
//! starts a program: [`plan_export`] decides from what `ffprobe` has said.

use serde::{Deserialize, Serialize};

use crate::formats::{Family, FormatId, FormatInfo};
use crate::limits::{COVER_BYTES, TRACKS};
use crate::picture::Size;
use crate::save;
use crate::{Error, ErrorKind};

/// The shortest part that can be kept.
pub const LEAST_MS: u64 = 100;
/// A start that is so near the chosen one looks the same as it, because times are written with tenths.
const SAME_US: u64 = 50_000;
/// The same in a song. Its copies start almost always some hundredths before, and nobody would notice.
const SAME_IN_SONG_US: u64 = 100_000;
/// Where a copy starts to look for its first picture: a bit before it, so that rounding its time never leaves it out.
const BEFORE_US: u64 = 1;

/// How much before its start a song that is written again is read, so that its codec already gives the sound that is there.
const PREROLL_US: u64 = 500_000;

/// How a video or a song is cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cut {
    /// The tracks are copied, so it starts in a key picture, or in a packet of the sound of a song.
    #[default]
    Quick,
    /// It starts and ends where the user said, and the picture and the sound are compressed again.
    Exact,
}

/// What was done to a video, or to a song, which has no picture to turn. It is small, so undoing keeps a whole one for each step.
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
    /// All of a file of that length, as it is.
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
    /// What a cover is of, with the number that the tags of songs have for it.
    pub cover_of: u32,
    /// How large a cover is.
    pub cover_bytes: Option<u64>,
}

/// The number of the front of an album.
pub const FRONT: u32 = 3;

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
            cover_of: 0,
            cover_bytes: None,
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
    /// The names of its tags and of those of its sound, as FFmpeg says them.
    pub tags: Vec<String>,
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

    /// Whether it is only to be heard. Its container can also be one of those of the videos.
    pub fn is_song(&self) -> bool {
        FormatInfo::of(self.format).family == Family::Audio
            || self.of_kind(StreamKind::Video).next().is_none()
    }

    /// The track that says where a copy can start: the picture, or the sound of a song.
    pub fn guide(&self) -> Option<&Stream> {
        let kind = if self.is_song() {
            StreamKind::Audio
        } else {
            StreamKind::Video
        };
        self.of_kind(kind).next()
    }

    /// How much before a point a copy has to start, in millionths of a second, so that a song sounds right from that point:
    /// most codecs need what is before a packet to make its sound, and are silent or wrong until they have it.
    pub fn lead_us(&self) -> u64 {
        let of = |stream: &Stream| match stream.codec.as_str() {
            codec if is_lossless(codec) => 0,
            // What its specification asks for.
            "opus" => 80_000,
            // Two packets of the longest kind, which give no sound.
            codec if codec.starts_with("wma") => 100_000,
            _ => 50_000,
        };
        let sounds = self.of_kind(StreamKind::Audio).map(of);
        sounds.max().filter(|_| self.is_song()).unwrap_or_default()
    }

    /// The only cover that goes where they are a text of the tags: the front of the album, if there is one.
    fn main_cover(&self) -> Option<&Stream> {
        let covers = || self.of_kind(StreamKind::Cover).filter(|of| is_text(of));
        covers()
            .find(|cover| cover.cover_of == FRONT)
            .or_else(|| covers().next())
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
    /// It is a cover, which is written as a text of the tags: that of the plan.
    Tag,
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
    /// Leview does not write that kind of picture, or of sound, in that of the original, although it is only copied.
    Codec,
}

/// What the user has to know before saving.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// It starts before the chosen point, where a copy can. In milliseconds.
    StartsEarlier {
        at_ms: u64,
        chosen_ms: u64,
    },
    OtherFormat {
        to: FormatId,
        from: FormatId,
        because: Because,
    },
    /// The copy has the format of the original, which Leview does not write in the place of a file of the user.
    OnlyCopy,
    /// The picture is compressed again only to turn it.
    Compressed,
    /// The sound is compressed again because the new file, which has this format, cannot have it as it is.
    SoundCompressed(FormatId),
    Lost(Vec<Lost>),
    /// The new file, which has this format, has no place for these tags. They are as in [`Contents::tags`].
    LostTags(FormatId, Vec<String>),
}

/// Why the original cannot be replaced (BR-02).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoReplacement {
    /// What is saved has another format, or Leview only makes copies in that of the original.
    OtherFormat,
    /// Some of its tracks would be lost.
    Lost,
}

/// A cover that FFmpeg does not write in the container by itself. It goes in the tags as a text, with what the tags say of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cover {
    /// Its place in the original.
    pub index: u32,
    pub mime: &'static str,
    /// See [`Stream::cover_of`].
    pub of: u32,
    pub size: Size,
    pub description: String,
}

/// How a video or a song is saved.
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
    /// How long its picture is, or the sound of a song. It is less if that of the original ends before the rest.
    pub picture_us: u64,
    pub notices: Vec<Notice>,
    pub replacement: Result<(), NoReplacement>,
    /// What it takes on the disk, more or less, if everything is copied.
    pub bytes: Option<u64>,
    /// FFmpeg has to be given its text, as tags in its own format, in its standard input.
    pub cover: Option<Cover>,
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
        if self.cover.is_some() {
            put(&mut all, ["-protocol_whitelist", "pipe"]);
            put(&mut all, ["-format_whitelist", "ffmetadata"]);
            put(&mut all, ["-f", "ffmetadata", "-i", "pipe:0"]);
        }
        all.extend(self.output.iter().cloned());
        all
    }
}

/// Those whose files say how their picture is turned.
fn has_turn_mark(format: FormatId) -> bool {
    matches!(format, FormatId::Mp4 | FormatId::Mov | FormatId::ThreeGp)
}

/// The kinds of picture that a tag with a cover can have.
fn mime(codec: &str) -> Option<&'static str> {
    Some(match codec {
        "mjpeg" => "image/jpeg",
        "png" => "image/png",
        "bmp" => "image/bmp",
        "gif" => "image/gif",
        "tiff" => "image/tiff",
        "webp" => "image/webp",
        _ => return None,
    })
}

/// Whether a cover can be a text of the tags.
fn is_text(cover: &Stream) -> bool {
    mime(&cover.codec).is_some() && cover.cover_bytes.is_none_or(|bytes| bytes <= COVER_BYTES)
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
const PCM: [&str; 14] = [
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
    "pcm_s8",
];

/// Whether nothing is lost when a sound is written again in another one of these.
fn is_lossless(codec: &str) -> bool {
    codec.starts_with("pcm_")
        || matches!(
            codec,
            "flac" | "alac" | "ape" | "tta" | "wavpack" | "wmalossless" | "shorten" | "tak"
        )
}

/// Kbit/s of a sound that is written again: not less than it had, within what the codec allows.
fn sound_rate(encoder: &str, stream: &Stream) -> Option<u64> {
    let channels = u64::from(stream.channels.max(1));
    let own = stream.bit_rate.map(|rate| rate.div_ceil(1000));
    let is_own = stream.codec == codec_of(encoder);
    let of_own = |usual: u64, most: u64| own.map_or(usual, |own| own.max(usual)).min(most);
    Some(match encoder {
        "aac" if is_own => of_own((64 * channels).max(128), 512 * channels.min(2)),
        "aac" => (64 * channels).max(256),
        // It takes the nearest of these, which could be less.
        "libmp3lame" => {
            let rate = of_own(192, 320);
            let rates = [192, 224, 256, 320].into_iter();
            rates.rev().take_while(|one| *one >= rate).last()?
        }
        // What it allows depends on both.
        "mp2" if stream.sample_rate < 32_000 => 80 * channels,
        "mp2" => 192 * channels,
        "ac3" => of_own(96 * channels.max(2), 640),
        "eac3" => of_own(96 * channels.max(2), 3_024),
        "libopus" => of_own(64 * channels.max(2), 256 * channels),
        _ => return None,
    })
}

/// The quality of a Vorbis that is written again: one that takes at least what it had, by the table of its library, which is
/// for two channels.
fn vorbis_quality(stream: &Stream) -> &'static str {
    let rate = stream.bit_rate.unwrap_or_default() * 2 / u64::from(stream.channels.max(1));
    // The most that each quality is for.
    let table = [(224_000, "7"), (256_000, "8"), (320_000, "9")];
    let enough = table.iter().find(|(most, _)| rate <= *most);
    enough.map_or("10", |(_, quality)| quality)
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
            _ => !codec.is_empty() && !self.is_of_songs(),
        }
    }

    fn is_of_songs(self) -> bool {
        FormatInfo::of(self.format).family == Family::Audio
    }

    fn holds_sound(self, codec: &str) -> bool {
        match self.format {
            FormatId::Mp3 => codec == "mp3",
            FormatId::Flac => codec == "flac",
            FormatId::Wav => codec.starts_with("pcm_") && !codec.ends_with("be"),
            // The other ones whose smallest byte goes first have no name in it.
            FormatId::Aiff => {
                codec == "pcm_s16le" || PCM.contains(&codec) && !codec.ends_with("le")
            }
            FormatId::Ogg | FormatId::Opus => {
                matches!(codec, "vorbis" | "opus" | "flac" | "speex")
            }
            FormatId::Mp4 | FormatId::M4a => {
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
            FormatId::Mkv | FormatId::Mka => {
                !matches!(
                    codec,
                    "" | "pcm_dvd" | "pcm_bluray" | "speex" | "nellymoser" | "ape"
                ) && !codec.starts_with("adpcm_swf")
            }
            _ => !codec.is_empty(),
        }
    }

    /// What happens with subtitles.
    fn subtitles(self, codec: &str) -> Action {
        let is_text = TEXTS.contains(&codec);
        match self.format {
            FormatId::Mp4 | FormatId::M4a | FormatId::Mov | FormatId::ThreeGp => match codec {
                "mov_text" => Action::Copy,
                "eia_608" if self.format == FormatId::Mov => Action::Copy,
                "dvd_subtitle" if self.format == FormatId::Mp4 => Action::Copy,
                _ if is_text => Action::Encode("mov_text"),
                _ => Action::Drop,
            },
            FormatId::Mkv | FormatId::Mka => match codec {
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

    /// Whether a cut writes this sound again although it is only copied, because its header says how much there is, and
    /// checks it, or because it could be cut only in large pieces. All of them lose nothing.
    fn is_rewritten(self, codec: &str) -> bool {
        match self.format {
            FormatId::Wav | FormatId::Aiff | FormatId::Flac => true,
            FormatId::Ogg | FormatId::Opus => codec == "flac",
            _ => false,
        }
    }

    /// The one for a sound that cannot be written in its own codec.
    fn any_sound(self) -> &'static str {
        match self.format {
            FormatId::Wav => "pcm_s16le",
            FormatId::Aiff => "pcm_s16be",
            FormatId::Ogg | FormatId::Opus => "libvorbis",
            _ => "aac",
        }
    }

    /// `encodes` if its sound has to be written again to be cut where it was said.
    fn sound(self, stream: &Stream, encodes: bool) -> Action {
        let codec = stream.codec.as_str();
        if codec.is_empty() {
            return Action::Drop;
        }
        let is_rewritten = self.is_rewritten(codec);
        if !encodes && !is_rewritten && self.holds_sound(codec) {
            return Action::Copy;
        }
        let own = sound_encoder(stream).filter(|encoder| self.holds_sound(codec_of(encoder)));
        // Without compression, nothing is lost in one that loses nothing.
        let flac = (is_lossless(codec) && self.holds_sound("flac")).then_some("flac");
        let encoder = if encodes || is_rewritten {
            own.or(flac)
        } else {
            flac.or(own)
        };
        Action::Encode(encoder.unwrap_or_else(|| self.any_sound()))
    }

    /// Whether what a sound turns into can be in it. In a quick cut of a song, only a copy or one that loses nothing.
    fn fits_sound(self, stream: &Stream, encodes: bool) -> bool {
        match self.sound(stream, encodes) {
            Action::Encode(encoder) => {
                self.holds_sound(codec_of(encoder)) && (encodes || is_lossless(codec_of(encoder)))
            }
            _ => true,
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
            StreamKind::Cover => self.cover(stream, contents),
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

    /// The others lose it, or make a video of it.
    fn cover(self, stream: &Stream, contents: &Contents) -> Action {
        let codec = stream.codec.as_str();
        let is_kept = match self.format {
            FormatId::Mp4 | FormatId::M4a => matches!(codec, "mjpeg" | "png" | "bmp"),
            FormatId::Mp3 | FormatId::Aiff => mime(codec).is_some(),
            FormatId::Flac => mime(codec).is_some() && codec != "gif",
            FormatId::Ogg | FormatId::Opus => {
                let main = contents.main_cover();
                if main.is_some_and(|main| main.index == stream.index) {
                    return Action::Tag;
                }
                false
            }
            _ => false,
        };
        if is_kept { Action::Copy } else { Action::Drop }
    }

    /// Those of the tags of a song for which it has no place. The others write any name.
    fn lost_tags(self, contents: &Contents) -> Vec<String> {
        let known: &[&str] = match self.format {
            FormatId::M4a => &M4A_TAGS,
            FormatId::Wav => &WAV_TAGS,
            _ => return Vec::new(),
        };
        let is_one = |all: &[&str], name: &str| all.iter().any(|of| of.eq_ignore_ascii_case(name));
        let lost = contents.tags.iter().filter(|name| {
            !is_one(known, name) && !is_one(&COMMON_TAGS, name) && !is_one(&TECHNICAL_TAGS, name)
        });
        lost.cloned().collect()
    }

    /// `codecs` are those of the sound that it will have.
    fn arguments<'a>(self, mut codecs: impl Iterator<Item = &'a str>) -> Vec<String> {
        let name = match self.format {
            FormatId::Mp3 => "mp3",
            // What music programs expect, which takes only these.
            FormatId::M4a if codecs.all(|codec| matches!(codec, "aac" | "alac" | "ac3")) => "ipod",
            FormatId::Flac => "flac",
            FormatId::Wav => "wav",
            FormatId::Ogg | FormatId::Opus => "ogg",
            FormatId::Aiff => "aiff",
            FormatId::Mka => "matroska",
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
            put(&mut arguments, ["-mpegts_m2ts_mode", "1"]);
        }
        match self.format {
            // The version of its tags that more programs read.
            FormatId::Mp3 => put(&mut arguments, ["-id3v2_version", "3"]),
            FormatId::Aiff => put(&mut arguments, ["-write_id3v2", "1", "-id3v2_version", "3"]),
            // One of more than 4 GB.
            FormatId::Wav => put(&mut arguments, ["-rf64", "auto"]),
            _ => {}
        }
        arguments
    }
}

/// The tags that every container of songs has, those that only some have, and those that say nothing to a person or that FFmpeg
/// writes by itself. All with the names of FFmpeg.
const COMMON_TAGS: [&str; 8] = [
    "title",
    "artist",
    "album",
    "comment",
    "genre",
    "date",
    "track",
    "copyright",
];
const M4A_TAGS: [&str; 18] = [
    "album_artist",
    "composer",
    "disc",
    "grouping",
    "lyrics",
    "description",
    "synopsis",
    "show",
    "episode_id",
    "network",
    "keywords",
    "season_number",
    "episode_sort",
    "compilation",
    "media_type",
    "hd_video",
    "gapless_playback",
    "creation_time",
];
const WAV_TAGS: [&str; 16] = [
    "encoded_by",
    "IARL",
    "ICMS",
    "ICRP",
    "IDIM",
    "IDPI",
    "IENG",
    "IKEY",
    "ILGT",
    "ILNG",
    "IMED",
    "IPLT",
    "ISBJ",
    "ISHP",
    "ISRC",
    "ITCH",
];
const TECHNICAL_TAGS: [&str; 12] = [
    "encoder",
    "language",
    "major_brand",
    "minor_version",
    "compatible_brands",
    "handler_name",
    "vendor_id",
    "duration",
    "iTunNORM",
    "iTunSMPB",
    "iTunPGAP",
    "Encoding Params",
];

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

/// The same for a song, whose copy is an M4A if that is what its sound usually goes in, or an MKA.
fn song_container(contents: &Contents, encodes: bool) -> (Container, Option<Because>) {
    let own = Container::new(contents.format, &contents.extension);
    let mut sounds = contents.of_kind(StreamKind::Audio);
    let because = if !FormatInfo::of(contents.format).writable {
        Because::Unwritable
    } else if !sounds.all(|stream| own.fits_sound(stream, encodes)) {
        Because::Codec
    } else {
        return (own, None);
    };
    let codec = |stream: &Stream| match sound_encoder(stream) {
        Some(encoder) if encodes => codec_of(encoder).to_owned(),
        None if encodes && is_lossless(&stream.codec) => "flac".to_owned(),
        None if encodes => "aac".to_owned(),
        _ => stream.codec.clone(),
    };
    let mut sounds = contents.of_kind(StreamKind::Audio);
    let format = if sounds.all(|stream| matches!(&codec(stream)[..], "aac" | "alac")) {
        FormatId::M4a
    } else {
        FormatId::Mka
    };
    (Container::new(format, ""), Some(because))
}

/// Where it goes, and why if it is not the container of the original.
fn container(contents: &Contents, wanted: Wanted) -> (Container, Option<Because>) {
    if contents.is_song() {
        return song_container(contents, wanted.sound);
    }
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

/// Decides how a video or a song is saved with what was done to it. `key_us` is where the last key picture at or before the
/// start is, or the last packet of a song that is as much before it as [`Contents::lead_us`] says. A quick cut starts in it,
/// and an exact one is read from it on, so it has to be known whenever the start has moved. Without that it does not matter.
pub fn plan_export(
    contents: &Contents,
    edit: &VideoEdit,
    key_us: u64,
) -> Result<ExportPlan, Error> {
    let is_song = contents.is_song();
    let is_picture_encoded = !is_song && contents.encodes(edit);
    let wanted = Wanted {
        picture: is_picture_encoded,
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
    let main = if is_song {
        StreamKind::Audio
    } else {
        StreamKind::Video
    };
    if !contents.of_kind(main).any(is_kept) {
        let detail = "it has neither a picture nor a sound that can be kept";
        return Err(Error::new(ErrorKind::Unsupported, detail));
    }
    // A song that is written again starts where it was said, although it is a quick cut.
    let is_sound_encoded = is_song
        && contents
            .streams
            .iter()
            .zip(&tracks)
            .all(|(stream, (_, action))| {
                stream.kind != StreamKind::Audio || !matches!(action, Action::Copy)
            });
    let is_encoded = is_picture_encoded || is_sound_encoded;

    let chosen_us = edit.start_ms * 1000;
    let key_us = key_us.min(chosen_us);
    let start_us = if is_encoded { chosen_us } else { key_us };
    let mut notices = Vec::new();
    let same_us = if is_song { SAME_IN_SONG_US } else { SAME_US };
    if chosen_us - start_us >= same_us {
        notices.push(Notice::StartsEarlier {
            at_ms: start_us / 1000,
            chosen_ms: edit.start_ms,
        });
    }
    if let Some(because) = because {
        notices.push(if container.format == contents.format {
            Notice::OnlyCopy
        } else {
            Notice::OtherFormat {
                to: container.format,
                from: contents.format,
                because,
            }
        });
    }
    if is_picture_encoded && !wanted.sound {
        notices.push(Notice::Compressed);
    }
    let is_worse = |(stream, (_, action)): (&Stream, &(u32, Action))| {
        stream.kind == StreamKind::Audio
            && matches!(action, Action::Encode(encoder) if !is_lossless(encoder))
    };
    let is_worse = contents.streams.iter().zip(&tracks).any(is_worse);
    if !wanted.sound && is_worse {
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
    let lost_tags = container.lost_tags(contents);
    if !lost_tags.is_empty() {
        notices.push(Notice::LostTags(container.format, lost_tags));
    }

    let length_us = edit.end_ms * 1000 - start_us;
    let mains = contents.of_kind(main).filter(|of| is_kept(of));
    let ends: Option<Vec<_>> = mains.map(|stream| stream.end_us).collect();
    let picture_end = ends.and_then(|ends| ends.into_iter().max());
    let picture_us =
        picture_end.map_or(length_us, |end| end.saturating_sub(start_us).min(length_us));
    let dropped: Option<u64> = contents
        .streams
        .iter()
        .filter(|stream| !is_kept(stream) && stream.kind == StreamKind::Audio)
        .map(|stream| Some(stream.bit_rate? / 8 * edit.length_ms / 1000))
        .sum();
    // One that loses nothing takes about the same as the original.
    let is_known = !is_picture_encoded && !(is_song && (wanted.sound || is_worse));
    let bytes = contents.bytes.zip(dropped).filter(|_| is_known);
    let bytes = bytes.map(|(bytes, dropped)| {
        let part = length_us as f64 / (edit.length_ms.max(1) * 1000) as f64;
        (bytes.saturating_sub(dropped) as f64 * part.min(1.0)) as u64
    });
    let is_tag = |stream: &&Stream| tracks.contains(&(stream.index, Action::Tag));
    let cover = contents.main_cover().filter(is_tag).and_then(|cover| {
        Some(Cover {
            index: cover.index,
            mime: mime(&cover.codec)?,
            of: cover.cover_of,
            size: cover.size,
            description: cover.title.clone().unwrap_or_default(),
        })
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
        cover,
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
        .filter(|(_, (_, action))| !matches!(action, Action::Drop | Action::Tag))
        .map(|(stream, (_, action))| (stream, action))
        .collect();
    let is_song = contents.is_song();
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
    let from_us = if start_us <= key_us {
        key_us.saturating_sub(BEFORE_US)
    } else if is_song {
        start_us.saturating_sub(PREROLL_US)
    } else if has_cover {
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
    let mut chapters = 0;
    if is_song && skipped_us > 0 && contents.has_chapters {
        // They move with where an input starts, which is not where the sound does.
        chapters = inputs.len();
        inputs.push(["-ss".to_owned(), seconds(start_us)].into());
    }

    let has_tag = tracks.iter().any(|(_, action)| *action == Action::Tag);
    let tags = if has_tag { inputs.len() } else { 0 };
    let mut output = Arguments::new();
    if skipped_us > 0 && !is_song {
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
    // Where the cover is a text, the others are of the sound, and go with it.
    put(
        &mut output,
        [
            "-map_metadata",
            &tags.to_string(),
            "-map_chapters",
            &chapters.to_string(),
        ],
    );
    put(&mut output, ["-c", "copy"]);
    if edit.start_ms > 0 && from_us > 0 {
        // Without it, a copy also has what there is between the point where it began to look and its start. From the
        // beginning nothing is left out: the first key picture may be a bit before what is seen.
        put(&mut output, ["-copypriorss", "0"]);
    }
    for (place, (stream, action)) in kept.iter().enumerate() {
        encoding(&mut output, place, stream, action, container, edit);
        if skipped_us > 0 && is_song && matches!(action, Action::Encode(_)) {
            // Only the sound, because the cover is at the beginning.
            let from = seconds(skipped_us);
            let filter = format!("atrim=start={from},asetpts=PTS-STARTPTS");
            put(&mut output, [&format!("-filter:{place}"), &filter]);
        }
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
    let sounds = kept
        .iter()
        .filter(|(stream, _)| stream.kind == StreamKind::Audio);
    output.extend(
        container.arguments(sounds.map(|(stream, action)| match action {
            Action::Encode(encoder) => codec_of(encoder),
            _ => &stream.codec,
        })),
    );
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
            put(output, [&of("q"), vorbis_quality(stream)]);
        } else if *encoder == "flac" {
            // Without it, one of 32 bits would lose some.
            put(output, [&of("strict"), "experimental"]);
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
