//! What there is in a video or a song, for whoever has to write it again, and where it can be cut without compressing it.

use std::io;
use std::path::Path;
use std::time::Duration;

use leview_core::export_plan::{Contents, Stream, StreamKind};
use leview_core::facts::value;
use leview_core::formats;
use leview_core::limits::{TRACK_LETTERS, TRACKS};
use leview_core::{Error, ErrorKind};
use serde_json::Value;

use super::{
    PACKETS, TIME, answer, cover_bytes, is_cover, language, number, rate_without_covers, text,
    whole,
};

const ENTRIES: &str = "format=format_name,size,start_time,duration:format_tags:chapter=id\
    :stream=index,codec_type,codec_name,codec_tag_string,width,height,pix_fmt,color_transfer,field_order,\
    bit_rate,sample_rate,channels,start_time,duration:stream_tags\
    :stream_disposition=default,forced,attached_pic:stream_side_data=rotation,displaymatrix\
    :packet=stream_index,size";
/// Between two key pictures there can be many seconds of a large video, in a slow disk.
const KEY_TIME: Duration = Duration::from_secs(30);
/// How much earlier it looks each time that it has found no key picture: some containers lead to any picture.
const EARLIER_US: [i64; 4] = [0, 2_000_000, 10_000_000, 60_000_000];
/// How far it reads after the point, because pictures are not in the order in which they are seen.
const MARGIN_US: i64 = 500_000;

/// What a cover is of, as FFmpeg says it: the place of each one is the number that the tags of songs have for it.
const COVERS: [&str; 21] = [
    "Other",
    "32x32 pixels 'file icon'",
    "Other file icon",
    "Cover (front)",
    "Cover (back)",
    "Leaflet page",
    "Media (e.g. label side of CD)",
    "Lead artist/lead performer/soloist",
    "Artist/performer",
    "Conductor",
    "Band/Orchestra",
    "Composer",
    "Lyricist/text writer",
    "Recording Location",
    "During recording",
    "During performance",
    "Movie/video screen capture",
    "A bright coloured fish",
    "Illustration",
    "Band/artist logotype",
    "Publisher/Studio logotype",
];

/// Reads what tracks a video or a song has.
pub fn contents(
    program: &Path,
    file: &Path,
    is_needless: impl Fn() -> bool,
) -> Result<Contents, Error> {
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
    read(&answer, &extension.unwrap_or_default().to_lowercase())
        .ok_or_else(|| Error::new(ErrorKind::Damaged, "nothing is known about it"))
}

fn read(answer: &Value, extension: &str) -> Option<Contents> {
    let format = answer.get("format")?;
    let list = |name: &str| {
        let list = answer.get(name).and_then(Value::as_array);
        list.into_iter().flatten()
    };
    let tags = format.get("tags").and_then(Value::as_object);
    let mut tags = tags.into_iter().flatten();
    let is_of_phone = |name: &str| {
        ["com.apple.", "com.android."]
            .iter()
            .any(|of| name.starts_with(of))
    };
    let start_us = number(format, "start_time").map_or(0, micros);
    let mut streams: Vec<_> = list("streams")
        .filter_map(|of| {
            let mut stream = stream(of, start_us)?;
            if stream.kind == StreamKind::Cover {
                stream.cover_bytes = cover_bytes(answer, of).and_then(whole);
            }
            Some(stream)
        })
        .collect();
    let is_heard = |of: &&mut Stream| of.kind != StreamKind::Cover;
    let mut heard: Vec<_> = streams.iter_mut().filter(is_heard).collect();
    if let [sound] = &mut heard[..]
        && sound.kind == StreamKind::Audio
        && sound.bit_rate.is_none()
    {
        sound.bit_rate = rate_without_covers(answer).and_then(whole);
    }
    let sound = list("streams").find(|of| text(of, "codec_type") == Some("audio"));
    let names = [Some(format), sound].into_iter().flatten();
    let names = names.filter_map(|of| of.get("tags").and_then(Value::as_object));
    let names = names.flat_map(|tags| tags.keys());
    let names = names.filter(|name| name.chars().count() <= TRACK_LETTERS);
    Some(Contents {
        format: formats::of_demuxers(text(format, "format_name")?, extension)?,
        extension: extension.to_owned(),
        bytes: number(format, "size").and_then(whole),
        start_us,
        streams,
        has_chapters: list("chapters").next().is_some(),
        has_phone_tags: tags.clone().any(|(name, _)| is_of_phone(name)),
        recorded: tags
            .find(|(name, _)| name.eq_ignore_ascii_case("creation_time"))
            .and_then(|(_, date)| recorded(date.as_str()?)),
        tags: names.take(TRACKS).cloned().collect(),
    })
}

/// A file that was written by FFmpeg can say its date twice, one after the other.
fn recorded(date: &str) -> Option<String> {
    let first = date.split(';').next()?.trim();
    let is_date = |letter: char| letter.is_ascii_digit() || "-:.TZ+ ".contains(letter);
    (!first.is_empty() && first.chars().all(is_date)).then(|| first.to_owned())
}

fn micros(seconds: f64) -> i64 {
    (seconds * 1e6).round() as i64
}

/// When a track ends, from the beginning of the file, which is at `start_us`.
fn end(stream: &Value, start_us: i64) -> Option<u64> {
    let length = number(stream, "duration").filter(|length| *length > 0.0);
    let end = match length {
        Some(length) => micros(number(stream, "start_time").unwrap_or_default() + length),
        // A Matroska says it with a tag: `00:01:00.040000000`.
        None => {
            let tag = text(stream.get("tags")?, "DURATION")?;
            let seconds = tag.split(':').try_fold(0.0, |all, part| {
                let part = part.trim().parse::<f64>().ok()?;
                Some(all * 60.0 + part)
            })?;
            return u64::try_from(micros(seconds)).ok().filter(|end| *end > 0);
        }
    };
    u64::try_from(end.checked_sub(start_us)?).ok()
}

fn stream(stream: &Value, start_us: i64) -> Option<Stream> {
    let whole_of = |name| number(stream, name).and_then(whole);
    let small = |name| whole_of(name).and_then(|number| u32::try_from(number).ok());
    let is_marked = |name| {
        let of = stream.get("disposition");
        of.and_then(|of| number(of, name)) == Some(1.0)
    };
    let one_of = |name, of: &[&str]| text(stream, name).is_some_and(|text| of.contains(&text));
    let kind = match text(stream, "codec_type")? {
        "video" if is_cover(stream) => StreamKind::Cover,
        "video" => StreamKind::Video,
        "audio" => StreamKind::Audio,
        "subtitle" => StreamKind::Subtitle,
        "attachment" => StreamKind::Attachment,
        _ => StreamKind::Data,
    };
    let (rotation, is_mirrored) = turn(stream);
    let of = |name| text(stream.get("tags")?, name);
    let cover_of = of("comment").and_then(|name| COVERS.iter().position(|cover| *cover == name));
    Some(Stream {
        index: number(stream, "index")? as u32,
        kind,
        codec: text(stream, "codec_name")
            .filter(|name| !matches!(*name, "unknown" | "none"))
            .unwrap_or_default()
            .to_owned(),
        tag: text(stream, "codec_tag_string")
            .unwrap_or_default()
            .to_owned(),
        language: language(stream).filter(|language| language != "und"),
        title: stream
            .get("tags")
            .and_then(|tags| value(text(tags, "title")?)),
        bits: text(stream, "pix_fmt").map_or(8, bits),
        is_hdr: one_of("color_transfer", &["smpte2084", "arib-std-b67"]),
        is_interlaced: one_of("field_order", &["tt", "bb", "tb", "bt"]),
        size: [
            small("width").unwrap_or_default(),
            small("height").unwrap_or_default(),
        ],
        rotation,
        is_mirrored,
        channels: small("channels").unwrap_or_default(),
        sample_rate: small("sample_rate").unwrap_or_default(),
        bit_rate: whole_of("bit_rate"),
        end_us: end(stream, start_us),
        is_default: is_marked("default"),
        is_forced: is_marked("forced"),
        cover_of: cover_of.unwrap_or_default() as u32,
        cover_bytes: None,
    })
}

/// Bits of each channel of a kind of pixel. Those with more than 8 say in which order their bytes go: `yuv420p10le`.
fn bits(pixels: &str) -> u8 {
    let Some(name) = pixels.strip_suffix("le").or(pixels.strip_suffix("be")) else {
        return 8;
    };
    let digits = name.trim_start_matches(|letter: char| !letter.is_ascii_digit());
    let last = digits
        .rsplit(|letter: char| !letter.is_ascii_digit())
        .next();
    match last.and_then(|digits| digits.parse::<u32>().ok()) {
        Some(bits @ 9..=16) => bits as u8,
        // Those that say the bits of the whole pixel.
        Some(48 | 64) => 16,
        _ => 8,
    }
}

/// How many degrees a picture is turned to be upright, clockwise, and whether it is also seen as in a mirror.
fn turn(stream: &Value) -> (i32, bool) {
    let data = stream.get("side_data_list").and_then(Value::as_array);
    let Some(data) =
        data.and_then(|all| all.iter().find(|data| number(data, "rotation").is_some()))
    else {
        return (0, false);
    };
    let degrees = number(data, "rotation").unwrap_or_default();
    // Three lines, each one with its place and three numbers.
    let lines = text(data, "displaymatrix").unwrap_or_default().lines();
    let numbers: Vec<f64> = lines
        .filter_map(|line| line.split_once(':'))
        .flat_map(|(_, numbers)| numbers.split_whitespace())
        .filter_map(|number| number.parse().ok())
        .collect();
    let is_mirrored = match numbers[..] {
        [a, b, _, c, d, ..] => a * d - b * c < 0.0,
        _ => false,
    };
    ((-degrees).round() as i32, is_mirrored)
}

/// Where a copy can start so that it has all that there is from a point, both in millionths of a second from the beginning of
/// the file: the last key picture of a video at or before it, or the last packet of a song that is long enough before it.
pub fn key_before(
    program: &Path,
    file: &Path,
    contents: &Contents,
    at_us: u64,
    is_needless: impl Fn() -> bool,
) -> Result<u64, Error> {
    let Some(guide) = contents.guide().map(|stream| stream.index.to_string()) else {
        let detail = "it has neither a picture nor a sound";
        return Err(Error::new(ErrorKind::Unsupported, detail));
    };
    let at = i64::try_from(at_us.saturating_sub(contents.lead_us()))
        .ok()
        .and_then(|at| at.checked_add(contents.start_us))
        .ok_or_else(|| Error::new(ErrorKind::Internal, "there is no such point"))?;
    let seconds = |us: i64| format!("{:.6}", us as f64 / 1e6);
    for earlier in EARLIER_US {
        let from = at - earlier;
        if from <= contents.start_us && earlier > 0 {
            break;
        }
        let interval = format!("{}%{}", seconds(from), seconds(at + MARGIN_US));
        let questions = questions(&guide, &interval);
        let answer = answer(program, file, &questions, KEY_TIME, &is_needless)?;
        if let Some(key) = last_key(&String::from_utf8_lossy(&answer), at) {
            return Ok(u64::try_from(key - contents.start_us).unwrap_or_default());
        }
    }
    // Everything until the point, which is only for what says very little of itself.
    let interval = format!("%{}", seconds(at + MARGIN_US));
    let questions = questions(&guide, &interval);
    let answer = answer(program, file, &questions, KEY_TIME, &is_needless)?;
    let key = last_key(&String::from_utf8_lossy(&answer), at);
    // Without any before it, a copy starts at the beginning.
    Ok(key.map_or(0, |key| {
        u64::try_from(key - contents.start_us).unwrap_or_default()
    }))
}

fn questions<'a>(track: &'a str, interval: &'a str) -> [&'a str; 8] {
    [
        "-select_streams",
        track,
        "-read_intervals",
        interval,
        "-show_entries",
        "packet=pts_time,dts_time,flags",
        "-print_format",
        "csv=print_section=0",
    ]
}

/// The last key picture that is seen at or before a point, of those in the lines `seen,decoded,flags`. All the packets of
/// most sounds are as one.
fn last_key(lines: &str, at_us: i64) -> Option<i64> {
    lines
        .lines()
        .filter_map(|line| {
            let mut parts = line.trim().split(',');
            let (seen, decoded, flags) = (parts.next()?, parts.next()?, parts.next()?);
            let at = seen.parse().or_else(|_| decoded.parse::<f64>()).ok()?;
            flags.starts_with('K').then_some(micros(at))
        })
        .filter(|key| *key <= at_us)
        .max()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use leview_core::formats::FormatId;
    use serde_json::json;

    use super::super::PROBE;
    use super::*;

    #[test]
    fn a_video_says_what_each_track_needs() {
        let matrix = "\n00000000:            0       65536           0\n00000001:        65536           0           0\n\
            00000002:            0           0  1073741824\n";
        let answer = json!({
            "chapters": [{ "id": 0 }],
            "streams": [
                {
                    "index": 0, "codec_type": "video", "codec_name": "hevc", "codec_tag_string": "hvc1",
                    "width": 1920, "height": 1080, "pix_fmt": "yuv420p10le", "color_transfer": "smpte2084",
                    "field_order": "progressive", "start_time": "1.500", "duration": "10.0", "disposition": { "default": 1 },
                    "side_data_list": [{}, { "rotation": -90, "displaymatrix": matrix }],
                },
                {
                    "index": 1, "codec_type": "audio", "codec_name": "aac", "bit_rate": "128000",
                    "channels": 6, "sample_rate": "48000",
                    "tags": { "language": "eng", "title": "Notes", "DURATION": "00:01:02.500000000" },
                },
                { "index": 2, "codec_type": "video", "codec_name": "png", "disposition": { "attached_pic": 1 } },
                { "index": 3, "codec_type": "data", "codec_tag_string": "tmcd", "tags": { "language": "und" } },
                { "index": 4, "codec_type": "subtitle", "codec_name": "ass", "disposition": { "forced": 1 } },
                { "index": 5, "codec_type": "attachment", "codec_name": "ttf" },
                { "codec_type": "audio" },
            ],
            "format": {
                "format_name": "mov,mp4,m4a,3gp,3g2,mj2", "size": "1000", "start_time": "1.400000",
                "tags": {
                    "creation_time": "2026-11-04T18:42:00.000000Z;2026-11-04T18:42:00.000000Z",
                    "com.apple.quicktime.make": "Apple",
                },
            },
        });
        let contents = read(&answer, "mov").unwrap();
        assert_eq!(contents.format, FormatId::Mov);
        assert_eq!((contents.bytes, contents.start_us), (Some(1000), 1_400_000));
        assert!(contents.has_chapters && contents.has_phone_tags);
        assert_eq!(
            contents.recorded.as_deref(),
            Some("2026-11-04T18:42:00.000000Z")
        );
        let kinds: Vec<_> = contents.streams.iter().map(|stream| stream.kind).collect();
        use StreamKind::{Attachment, Audio, Cover, Data, Subtitle, Video};
        assert_eq!(kinds, [Video, Audio, Cover, Data, Subtitle, Attachment]);
        let picture = &contents.streams[0];
        assert_eq!((picture.bits, picture.is_hdr), (10, true));
        assert_eq!((picture.rotation, picture.is_mirrored), (90, true));
        assert!(picture.is_default && !picture.is_interlaced);
        assert_eq!(picture.end_us, Some(10_100_000));
        let sound = &contents.streams[1];
        assert_eq!((sound.channels, sound.bit_rate), (6, Some(128_000)));
        assert_eq!(sound.title.as_deref(), Some("Notes"));
        assert_eq!(sound.end_us, Some(62_500_000));
        assert_eq!(contents.streams[4].end_us, None);
        assert_eq!(contents.streams[3].codec, "");
        assert_eq!(contents.streams[3].language, None);
        assert!(contents.streams[4].is_forced);
    }

    #[test]
    fn only_a_date_is_written_again() {
        assert_eq!(
            recorded("2026-11-04 18:42;x").as_deref(),
            Some("2026-11-04 18:42")
        );
        assert_eq!(recorded("today\n"), None);
        assert_eq!(recorded(""), None);
    }

    #[test]
    fn the_bits_of_a_pixel_are_known_by_its_name() {
        for (pixels, expected) in [
            ("yuv420p", 8),
            ("nv12", 8),
            ("yuv420p10le", 10),
            ("p010le", 10),
            ("yuv444p12be", 12),
            ("rgb48le", 16),
            ("rgb565le", 8),
        ] {
            assert_eq!(bits(pixels), expected, "{pixels}");
        }
    }

    #[test]
    fn the_key_picture_is_the_last_one_that_is_seen_before() {
        let lines =
            "8.0,7.9,K__\n9.0,8.9,___\nN/A,9.5,K__\n10.0,9.9,KD_\nN/A,N/A,K__\nx\n12.0,11,K__\n";
        assert_eq!(last_key(lines, 11_999_999), Some(10_000_000));
        assert_eq!(last_key(lines, 12_000_000), Some(12_000_000));
        assert_eq!(last_key(lines, 9_700_000), Some(9_500_000));
        assert_eq!(last_key(lines, 7_000_000), None);
    }

    fn folder() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target")
    }

    /// FR-29/AC-2, with a key picture each 10 seconds.
    #[test]
    fn the_key_picture_of_a_real_video_is_found() {
        let program = folder().join("debug").join(PROBE);
        let file = folder().join("fixtures/video/keyframes-10s.mp4");
        let contents = contents(&program, &file, || false).unwrap();
        for (at, expected) in [(0, 0), (9_999, 0), (10_000, 10_000), (24_500, 20_000)] {
            let key = key_before(&program, &file, &contents, at * 1000, || false).unwrap();
            assert_eq!(key, expected * 1000, "{at}");
        }
    }
}
