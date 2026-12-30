//! Asks `ffprobe` what a video or a song is (architecture, sections 5.5 and 5.7).

use std::io;
use std::path::Path;
use std::time::Duration;

use leview_core::facts::{
    AudioFacts, Channels, Details, Group, Location, MediaFacts, Moment, Recording, SongTags,
    SubtitleFacts, VideoFacts, device, value,
};
use leview_core::formats;
use leview_core::{Error, ErrorKind};
use leview_win::process::output_of;
use serde_json::{Map, Value};

mod contents;

pub use contents::{contents, key_before};

/// The program, beside that of Leview.
pub const PROBE: &str = "ffprobe.exe";

const TIME: Duration = Duration::from_secs(10);
const ANSWER_BYTES: usize = 4 << 20;
const MEMORY: usize = 1 << 30;
/// The first packets of a song are its covers, whose size is not part of its sound.
const PACKETS: &str = "%+#8";
const ENTRIES: &str = "format=format_name,duration,size,bit_rate:format_tags\
    :stream=index,codec_type,codec_name,profile,width,height,avg_frame_rate,r_frame_rate,bit_rate,\
    sample_rate,channels,channel_layout:stream_tags:stream_disposition=attached_pic\
    :stream_side_data=rotation:packet=stream_index,size";

/// How FFmpeg is told which file it reads. With its protocol before it, no name is taken for an option or for an address.
pub(crate) fn input(file: &Path) -> Result<String, Error> {
    let name = file
        .to_str()
        .ok_or_else(|| Error::new(ErrorKind::Unsupported, "its name is not a text"))?;
    Ok(format!("file:{name}"))
}

/// What goes before each file that FFmpeg opens: it reads no other, whatever is in it.
pub(crate) fn only_files() -> [String; 4] {
    let demuxers: Vec<_> = formats::demuxers().into_iter().collect();
    [
        "-protocol_whitelist".to_owned(),
        "file,pipe".to_owned(),
        "-format_whitelist".to_owned(),
        demuxers.join(","),
    ]
}

/// What the program writes about a file.
fn answer(
    program: &Path,
    file: &Path,
    questions: &[&str],
    time: Duration,
    is_needless: impl Fn() -> bool,
) -> Result<Vec<u8>, Error> {
    let (input, only_files) = (input(file)?, only_files());
    let mut arguments = vec!["-v", "quiet", "-hide_banner"];
    arguments.extend(only_files.iter().map(String::as_str));
    arguments.extend(questions);
    arguments.extend(["-i", &input]);
    let answer = output_of(program, &arguments, MEMORY, ANSWER_BYTES, time, is_needless)?;
    Ok(answer)
}

/// Reads what a file says. It takes up to 10 seconds, less if `is_needless` says that nobody waits for it.
pub fn probe(
    program: &Path,
    file: &Path,
    is_needless: impl Fn() -> bool,
) -> Result<MediaFacts, Error> {
    let questions = [
        "-print_format",
        "json=compact=1",
        "-show_entries",
        ENTRIES,
        "-read_intervals",
        PACKETS,
    ];
    let answer = answer(program, file, &questions, TIME, is_needless)?;
    let answer = serde_json::from_slice(&answer).map_err(io::Error::from)?;
    let extension = file.extension().and_then(|name| name.to_str());
    facts(&answer, extension.unwrap_or_default())
        .ok_or_else(|| Error::new(ErrorKind::Damaged, "nothing is known about it"))
}

/// Nothing if it could not be opened, which is an answer without a format.
fn facts(answer: &Value, extension: &str) -> Option<MediaFacts> {
    let format = answer.get("format")?;
    let list = |name: &str| answer.get(name).and_then(Value::as_array);
    let streams: Vec<_> = list("streams").into_iter().flatten().collect();
    let of_kind = |kind: &'static str| {
        let streams = streams.iter().copied();
        streams.filter(move |stream| text(stream, "codec_type") == Some(kind))
    };

    let seconds = number(format, "duration").filter(|seconds| *seconds > 0.0);
    let sound = of_kind("audio").next();
    let sound_bit_rate = sound
        .and_then(|sound| number(sound, "bit_rate"))
        .or_else(|| rate_without_covers(answer))
        .and_then(whole);
    let video = of_kind("video").find(|stream| !is_cover(stream)).map(video);

    let nothing = Map::new();
    let tags_of = |of: &'_ Value| of.get("tags").and_then(Value::as_object).cloned();
    let of_format = tags_of(format).unwrap_or_else(|| nothing.clone());
    let of_sound = sound.and_then(tags_of).unwrap_or(nothing);
    // Ogg has them in its sound, and the others in the file.
    let tags = Tags([&of_format, &of_sound]);
    let (song, rest) = tags.of_song();
    Some(MediaFacts {
        container: text(format, "format_name")
            .and_then(|names| formats::of_demuxers(names, extension)),
        duration_ms: seconds.and_then(|seconds| whole(seconds * 1000.0)),
        bit_rate: number(format, "bit_rate").and_then(whole),
        sound_bit_rate,
        video,
        audio: of_kind("audio").map(audio).collect(),
        subtitles: of_kind("subtitle").map(subtitles).collect(),
        recording: tags.recording(),
        song,
        tags: rest,
    })
}

/// How large a cover is, if it is one of the first packets of the file.
fn cover_bytes(answer: &Value, cover: &Value) -> Option<f64> {
    let packets = answer.get("packets").and_then(Value::as_array)?;
    let is_its = |packet: &&Value| packet.get("stream_index") == cover.get("index");
    number(packets.iter().find(is_its)?, "size")
}

/// Bits per second of a file that has only a sound, besides its covers.
fn rate_without_covers(answer: &Value) -> Option<f64> {
    let format = answer.get("format")?;
    let streams = answer.get("streams").and_then(Value::as_array)?;
    let covers = streams.iter().filter(|stream| is_cover(stream));
    let covers: f64 = covers.filter_map(|cover| cover_bytes(answer, cover)).sum();
    let seconds = number(format, "duration").filter(|seconds| *seconds > 0.0)?;
    Some((number(format, "size")? - covers) * 8.0 / seconds)
}

pub(crate) fn text<'a>(of: &'a Value, name: &str) -> Option<&'a str> {
    of.get(name)?.as_str()
}

/// It writes some numbers as texts.
pub(crate) fn number(of: &Value, name: &str) -> Option<f64> {
    let number = match of.get(name)? {
        Value::String(text) => text.parse().ok()?,
        number => number.as_f64()?,
    };
    number.is_finite().then_some(number)
}

/// One that says something, without its decimals.
pub(crate) fn whole(number: f64) -> Option<u64> {
    let number = number.round();
    (number >= 1.0 && number < u64::MAX as f64).then_some(number as u64)
}

pub(crate) fn is_cover(stream: &Value) -> bool {
    let of = stream.get("disposition");
    of.and_then(|of| number(of, "attached_pic")) == Some(1.0)
}

pub(crate) fn language(stream: &Value) -> Option<String> {
    value(text(stream.get("tags")?, "language")?)
}

fn video(stream: &Value) -> VideoFacts {
    let side = |name| number(stream, name).and_then(|side| u32::try_from(whole(side)?).ok());
    let turn = stream
        .get("side_data_list")
        .and_then(Value::as_array)
        .and_then(|all| all.iter().find_map(|data| number(data, "rotation")))
        .unwrap_or_default();
    let size = side("width").zip(side("height")).map(|(width, height)| {
        // The panel agrees with the picture, which is upright.
        if (turn / 90.0).round() as i64 % 2 == 0 {
            [width, height]
        } else {
            [height, width]
        }
    });
    let rate = |name| {
        let (above, below) = text(stream, name)?.split_once('/')?;
        let rate = above.parse::<f64>().ok()? / below.parse::<f64>().ok()?;
        (rate.is_finite() && rate > 0.0).then_some(rate)
    };
    VideoFacts {
        codec: codec(stream, VIDEO_CODECS),
        size,
        fps: rate("avg_frame_rate").or_else(|| rate("r_frame_rate")),
    }
}

fn audio(stream: &Value) -> AudioFacts {
    AudioFacts {
        codec: codec(stream, AUDIO_CODECS),
        channels: channels(
            text(stream, "channel_layout").unwrap_or_default(),
            number(stream, "channels").and_then(whole),
        ),
        sample_rate: number(stream, "sample_rate").and_then(|rate| whole(rate)?.try_into().ok()),
        language: language(stream),
    }
}

fn subtitles(stream: &Value) -> SubtitleFacts {
    SubtitleFacts {
        format: codec(stream, SUBTITLE_CODECS),
        language: language(stream),
    }
}

fn channels(layout: &str, count: Option<u64>) -> Option<Channels> {
    // `5.1(side)` is one of the ways to place the same ones.
    let layout = layout.split('(').next().unwrap_or_default();
    Some(match (layout, count) {
        ("mono", _) | (_, Some(1)) => Channels::Mono,
        ("stereo", _) | (_, Some(2)) => Channels::Stereo,
        (layout, _) if layout.starts_with(|first: char| first.is_ascii_digit()) => {
            Channels::Named(value(layout)?)
        }
        (_, count) => Channels::Count(count?.try_into().ok()?),
    })
}

type Names = &'static [(&'static str, &'static str)];

const VIDEO_CODECS: Names = &[
    ("h264", "H.264"),
    ("hevc", "H.265 (HEVC)"),
    ("vvc", "H.266 (VVC)"),
    ("h263", "H.263"),
    ("av1", "AV1"),
    ("vp8", "VP8"),
    ("vp9", "VP9"),
    ("mpeg1video", "MPEG-1"),
    ("mpeg2video", "MPEG-2"),
    ("mpeg4", "MPEG-4"),
    ("msmpeg4v1", "Microsoft MPEG-4 v1"),
    ("msmpeg4v2", "Microsoft MPEG-4 v2"),
    ("msmpeg4v3", "Microsoft MPEG-4 v3"),
    ("mjpeg", "Motion JPEG"),
    ("prores", "ProRes"),
    ("dnxhd", "DNxHD"),
    ("theora", "Theora"),
    ("flv1", "Sorenson Spark"),
    ("vp6f", "VP6"),
    ("wmv1", "Windows Media Video 7"),
    ("wmv2", "Windows Media Video 8"),
    ("wmv3", "Windows Media Video 9"),
    ("vc1", "VC-1"),
];
const AUDIO_CODECS: Names = &[
    ("aac", "AAC"),
    ("mp3", "MP3"),
    ("mp2", "MP2"),
    ("ac3", "AC-3"),
    ("eac3", "E-AC-3"),
    ("dts", "DTS"),
    ("truehd", "TrueHD"),
    ("flac", "FLAC"),
    ("alac", "ALAC"),
    ("ape", "Monkey's Audio"),
    ("opus", "Opus"),
    ("vorbis", "Vorbis"),
    ("wmav1", "WMA"),
    ("wmav2", "WMA"),
    ("wmapro", "WMA Pro"),
    ("wmalossless", "WMA Lossless"),
    ("wmavoice", "WMA Voice"),
    ("amr_nb", "AMR-NB"),
    ("amr_wb", "AMR-WB"),
];
const SUBTITLE_CODECS: Names = &[
    ("subrip", "SubRip"),
    ("ass", "ASS"),
    ("ssa", "SSA"),
    ("webvtt", "WebVTT"),
    ("mov_text", "Timed Text"),
    ("hdmv_pgs_subtitle", "PGS"),
    ("dvd_subtitle", "VobSub"),
    ("dvb_subtitle", "DVB"),
    ("dvb_teletext", "Teletext"),
];

/// The name that people know. One that is not in the list is shown as FFmpeg writes it.
fn codec(stream: &Value, names: Names) -> Option<String> {
    let codec = text(stream, "codec_name")?;
    if codec.starts_with("pcm_") {
        return Some("PCM".to_owned());
    }
    let known = names.iter().find(|(name, _)| *name == codec);
    // This one says in it which of its kinds it is.
    if codec == "dts" {
        let profile = text(stream, "profile").filter(|profile| profile.starts_with("DTS"));
        return value(profile.unwrap_or("DTS"));
    }
    known.map_or_else(
        || value(&codec.replace('_', " ").to_uppercase()),
        |(_, name)| Some((*name).to_owned()),
    )
}

/// The tags of the file and those of its sound.
struct Tags<'a>([&'a Map<String, Value>; 2]);

impl Tags<'_> {
    fn all(&self) -> impl Iterator<Item = (&str, &str)> {
        let all = self.0.into_iter().flatten();
        all.filter_map(|(name, value)| Some((name.as_str(), value.as_str()?)))
    }

    /// The first of those names that says something.
    fn get(&self, names: &[&str]) -> Option<String> {
        names.iter().find_map(|name| {
            let mut all = self.all();
            all.find_map(|(of, text)| of.eq_ignore_ascii_case(name).then(|| value(text))?)
        })
    }

    fn recording(&self) -> Recording {
        let moment = |names: &[&str]| Moment::read(&self.get(names)?);
        Recording {
            // The first one is by the clock of the place, and the other one always by universal time.
            date: moment(&["com.apple.quicktime.creationdate"])
                .or_else(|| moment(&["creation_time"])),
            device: device(
                self.get(&[
                    "com.apple.quicktime.make",
                    "com.android.manufacturer",
                    "make",
                ]),
                self.get(&["com.apple.quicktime.model", "com.android.model", "model"]),
            ),
            location: self
                .get(&["com.apple.quicktime.location.ISO6709", "location"])
                .and_then(|text| Location::read(&text)),
        }
    }

    /// The tags with a place of their own, and the rest.
    fn of_song(&self) -> (SongTags, Details) {
        const DATES: [&str; 3] = ["date", "year", "TYER"];
        const OWN: [&str; 7] = [
            "title",
            "artist",
            "album",
            "album_artist",
            "track",
            "genre",
            // It says nothing that is not in the panel.
            "language",
        ];
        let date = self.get(&DATES);
        let year = date.as_ref().map(|date| {
            // `2019-05-03` has a year at its beginning.
            let is_year = date.len() > 4 && date.bytes().take(4).all(|b| b.is_ascii_digit());
            date.get(..4)
                .filter(|_| is_year && !date.as_bytes()[4].is_ascii_digit())
                .unwrap_or(date)
                .to_owned()
        });
        let song = SongTags {
            title: self.get(&["title"]),
            artist: self.get(&["artist"]),
            album: self.get(&["album"]),
            album_artist: self.get(&["album_artist", "albumartist"]),
            track: self.get(&["track"]),
            genre: self.get(&["genre"]),
            year,
        };
        let mut rest = Details::default();
        for (name, text) in self.all() {
            let is = |other: &&str| name.eq_ignore_ascii_case(other);
            let is_shown = OWN.iter().any(&is)
                || name.eq_ignore_ascii_case("albumartist")
                || DATES.iter().any(is) && value(text) == song.year;
            if !is_shown && !rest.add(Group::File, &tag_name(name), text) {
                break;
            }
        }
        (song, rest.sorted())
    }
}

/// `encoded_by` and `COMPOSER` as people write them. The codes of four letters of ID3 stay as they are.
pub fn tag_name(name: &str) -> String {
    let mut name = name.replace('_', " ");
    if name.len() > 4 && !name.chars().any(char::is_lowercase) {
        name = name.to_lowercase();
    }
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests {
    use leview_core::facts::DateTime;
    use leview_core::formats::FormatId;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_video_says_everything_about_its_tracks() {
        let answer = json!({
            "packets": [{ "stream_index": 0, "size": "5000" }],
            "streams": [
                {
                    "index": 0, "codec_type": "video", "codec_name": "hevc", "width": 1920, "height": 1080,
                    "avg_frame_rate": "24000/1001", "r_frame_rate": "24000/1001",
                    "side_data_list": [{}, { "rotation": -90 }],
                },
                {
                    "index": 1, "codec_type": "audio", "codec_name": "eac3", "channels": 6,
                    "channel_layout": "5.1(side)", "sample_rate": "48000", "tags": { "language": "eng" },
                },
                { "index": 2, "codec_type": "audio", "codec_name": "adpcm_ms", "channels": 3 },
                { "index": 3, "codec_type": "subtitle", "codec_name": "ass", "tags": { "language": "spa" } },
                { "index": 4, "codec_type": "video", "codec_name": "png", "disposition": { "attached_pic": 1 } },
            ],
            "format": {
                "format_name": "matroska,webm", "duration": "5530.25", "size": "4423816315",
                "bit_rate": "6400000",
                "tags": {
                    "creation_time": "2026-11-04T18:42:00.000000Z",
                    "com.apple.quicktime.creationdate": "2026-11-04T15:42:00-0300",
                    "com.apple.quicktime.make": "Apple",
                    "com.apple.quicktime.model": "iPhone 17",
                    "com.apple.quicktime.location.ISO6709": "-41.1335-071.3103+782.000/",
                },
            },
        });
        let facts = facts(&answer, "mkv").unwrap();
        assert_eq!(facts.container, Some(FormatId::Mkv));
        assert_eq!(facts.duration_ms, Some(5_530_250));
        assert_eq!(facts.bit_rate, Some(6_400_000));
        let video = facts.video.unwrap();
        assert_eq!(video.codec.as_deref(), Some("H.265 (HEVC)"));
        assert_eq!(video.size, Some([1080, 1920]), "it is upright");
        assert!((video.fps.unwrap() - 23.976).abs() < 0.001);
        assert_eq!(
            facts.audio,
            [
                AudioFacts {
                    codec: Some("E-AC-3".to_owned()),
                    channels: Some(Channels::Named("5.1".to_owned())),
                    sample_rate: Some(48_000),
                    language: Some("eng".to_owned()),
                },
                AudioFacts {
                    codec: Some("ADPCM MS".to_owned()),
                    channels: Some(Channels::Count(3)),
                    ..AudioFacts::default()
                },
            ]
        );
        assert_eq!(facts.subtitles[0].format.as_deref(), Some("ASS"));
        assert_eq!(facts.subtitles[0].language.as_deref(), Some("spa"));
        let there = DateTime::new([2026, 11, 4, 15, 42, 0]).unwrap();
        assert_eq!(facts.recording.date, Some(Moment::There(there)));
        assert_eq!(facts.recording.device.as_deref(), Some("Apple iPhone 17"));
        assert_eq!(facts.recording.location, Location::new(-41.1335, -71.3103));
    }

    #[test]
    fn a_song_says_its_tags_wherever_they_are() {
        let answer = json!({
            "packets": [
                { "stream_index": 1, "size": "25000" },
                { "stream_index": 0, "size": "370" },
            ],
            "streams": [
                {
                    "index": 0, "codec_type": "audio", "codec_name": "flac", "channels": 2,
                    "tags": { "TITLE": "Bruma", "COMPOSER": "Ana\nRuiz", "language": "spa", "date": "2019-05-03" },
                },
                { "index": 1, "codec_type": "video", "codec_name": "mjpeg", "disposition": { "attached_pic": 1 } },
            ],
            "format": {
                "format_name": "flac", "duration": "10.0", "size": "1025000",
                "tags": { "artist": "Los Faroles", "album_artist": " ", "encoded_by": "x", "TBPM": "120" },
            },
        });
        let facts = facts(&answer, "flac").unwrap();
        assert_eq!(facts.video, None, "a cover is not a video");
        assert_eq!(facts.sound_bit_rate, Some(800_000), "without its cover");
        assert_eq!(
            facts.song,
            SongTags {
                title: Some("Bruma".to_owned()),
                artist: Some("Los Faroles".to_owned()),
                year: Some("2019".to_owned()),
                ..SongTags::default()
            }
        );
        let rest: Vec<_> = facts
            .tags
            .list()
            .iter()
            .map(|tag| (&tag.name[..], &tag.value[..]))
            .collect();
        assert_eq!(
            rest,
            [
                ("Composer", "Ana Ruiz"),
                ("Date", "2019-05-03"),
                ("Encoded by", "x"),
                ("TBPM", "120"),
            ]
        );
    }

    #[test]
    fn strange_answers_say_nothing() {
        assert_eq!(facts(&json!({}), "mp4"), None);
        let facts = facts(
            &json!({
                "streams": [{ "codec_type": "video", "width": -1, "height": "x", "avg_frame_rate": "0/0" }, 7],
                "format": {
                    "duration": "N/A", "bit_rate": "nan", "size": [],
                    "tags": { "location": "+200.0+009.0/", "creation_time": "never", "date": "ñandú" },
                },
            }),
            "mp4",
        )
        .unwrap();
        assert_eq!(facts.video, Some(VideoFacts::default()));
        assert_eq!(facts.recording, Recording::default());
        assert_eq!(facts.duration_ms.or(facts.bit_rate), None);
        assert_eq!(facts.song.year.as_deref(), Some("ñandú"));
    }

    #[test]
    fn the_program_answers_for_a_real_file_and_not_for_others() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let program = folder.join("debug").join(PROBE);
        let probe = |name: &str| probe(&program, &folder.join("fixtures").join(name), || false);
        let facts = probe("video/rotated.mp4").unwrap();
        assert_eq!(facts.video.unwrap().size, Some([640, 360]));
        // The player does not show the first one, but the file has it.
        let facts = probe("tracks/teletext.ts").unwrap();
        let formats = facts.subtitles.iter().map(|track| track.format.as_deref());
        assert_eq!(formats.collect::<Vec<_>>(), [Some("Teletext"), Some("DVB")]);
        // These are not formats of Leview, although FFmpeg can read the second one.
        for name in ["image/not-an-image.jpg", "image/sample.png", "none.mp4"] {
            assert!(probe(name).is_err(), "{name}");
        }
    }
}
