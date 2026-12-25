//! The formats Leview knows. This is the only list of them: opening, the Open dialog, the registration in
//! Windows and Settings read it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::ErrorKind;

/// How much of a file is read to recognise it.
pub const HEAD_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormatId {
    Jpeg,
    Png,
    Gif,
    Webp,
    Bmp,
    Tiff,
    Ico,
    Mp4,
    Mov,
    ThreeGp,
    Mkv,
    Webm,
    Avi,
    Wmv,
    Flv,
    Mpeg,
    Ts,
    Vob,
    Ogv,
}

/// The view that opens a format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Image,
    Video,
    Audio,
}

/// What the requirements promise about a format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Required,
    BestEffort,
}

#[derive(Debug)]
pub struct FormatInfo {
    pub id: FormatId,
    pub family: Family,
    /// The name the user sees, the same in every language.
    pub name: &'static str,
    /// In lower case, without the dot. The first one is the usual one.
    pub extensions: &'static [&'static str],
    /// The demuxers of FFmpeg that read it. libmpv and FFmpeg use no others, because some open the files and the
    /// addresses that a file names.
    pub demuxers: &'static [&'static str],
    /// Recognises the format by the first bytes of a file.
    signature: fn(&[u8]) -> bool,
    /// Whether Leview can save it.
    pub writable: bool,
    pub level: Level,
}

pub static FORMATS: [FormatInfo; 19] = [
    FormatInfo {
        id: FormatId::Jpeg,
        family: Family::Image,
        name: "JPEG",
        extensions: &["jpg", "jpeg", "jpe", "jfif"],
        demuxers: &[],
        signature: |head| head.starts_with(&[0xFF, 0xD8, 0xFF]),
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Png,
        family: Family::Image,
        name: "PNG",
        extensions: &["png"],
        demuxers: &[],
        signature: |head| head.starts_with(b"\x89PNG\r\n\x1A\n"),
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Gif,
        family: Family::Image,
        name: "GIF",
        extensions: &["gif"],
        demuxers: &[],
        signature: |head| head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a"),
        writable: false,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Webp,
        family: Family::Image,
        name: "WebP",
        extensions: &["webp"],
        demuxers: &[],
        signature: |head| head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP"),
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Bmp,
        family: Family::Image,
        name: "BMP",
        extensions: &["bmp", "dib"],
        demuxers: &[],
        signature: is_bmp,
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Tiff,
        family: Family::Image,
        name: "TIFF",
        extensions: &["tif", "tiff"],
        demuxers: &[],
        // The usual kind and BigTIFF, in both byte orders.
        signature: |head| {
            [b"II\x2A\0", b"MM\0\x2A", b"II\x2B\0", b"MM\0\x2B"]
                .iter()
                .any(|mark| head.starts_with(*mark))
        },
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Ico,
        family: Family::Image,
        name: "ICO",
        extensions: &["ico"],
        demuxers: &[],
        signature: is_ico,
        writable: false,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Mp4,
        family: Family::Video,
        name: "MP4",
        extensions: &["mp4", "m4v"],
        demuxers: &["mov"],
        signature: is_mp4,
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Mov,
        family: Family::Video,
        name: "MOV",
        extensions: &["mov"],
        demuxers: &["mov"],
        signature: is_mov,
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::ThreeGp,
        family: Family::Video,
        name: "3GP",
        extensions: &["3gp"],
        demuxers: &["mov"],
        signature: |head| {
            brand(head).is_some_and(|brand| brand.starts_with(b"3gp") || brand.starts_with(b"3g2"))
        },
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Mkv,
        family: Family::Video,
        name: "MKV",
        extensions: &["mkv"],
        demuxers: &["matroska"],
        signature: |head| is_ebml(head, b"matroska"),
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Webm,
        family: Family::Video,
        name: "WebM",
        extensions: &["webm"],
        demuxers: &["matroska"],
        signature: |head| is_ebml(head, b"webm"),
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Avi,
        family: Family::Video,
        name: "AVI",
        extensions: &["avi"],
        demuxers: &["avi"],
        signature: |head| head.starts_with(b"RIFF") && head.get(8..12) == Some(b"AVI "),
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Wmv,
        family: Family::Video,
        name: "WMV",
        extensions: &["wmv"],
        demuxers: &["asf"],
        signature: |head| head.starts_with(b"\x30\x26\xB2\x75\x8E\x66\xCF\x11"),
        writable: false,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Flv,
        family: Family::Video,
        name: "FLV",
        extensions: &["flv"],
        demuxers: &["flv"],
        signature: |head| head.starts_with(b"FLV\x01"),
        writable: false,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Mpeg,
        family: Family::Video,
        name: "MPEG",
        extensions: &["mpg", "mpeg"],
        demuxers: &["mpeg", "mpegvideo"],
        signature: is_mpeg,
        writable: false,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Ts,
        family: Family::Video,
        name: "MPEG-TS",
        extensions: &["ts", "m2ts", "mts"],
        demuxers: &["mpegts"],
        signature: is_ts,
        writable: true,
        level: Level::Required,
    },
    // The content is that of an MPEG: only its name tells it apart.
    FormatInfo {
        id: FormatId::Vob,
        family: Family::Video,
        name: "VOB",
        extensions: &["vob"],
        demuxers: &["mpeg", "mpegvideo"],
        signature: is_mpeg,
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Ogv,
        family: Family::Video,
        name: "OGV",
        extensions: &["ogv"],
        demuxers: &["ogg"],
        signature: |head| head.starts_with(b"OggS") && contains(head, b"\x80theora"),
        writable: false,
        level: Level::BestEffort,
    },
];

/// Two letters are not enough to tell a BMP from a text, so the size of its second header counts too.
fn is_bmp(head: &[u8]) -> bool {
    let header = head.get(14..18).and_then(|bytes| bytes.try_into().ok());
    head.starts_with(b"BM")
        && header
            .map(u32::from_le_bytes)
            .is_some_and(|size| matches!(size, 12 | 16 | 40 | 52 | 56 | 64 | 108 | 124))
}

/// Four bytes and at least one picture, whose reserved byte is almost always zero.
fn is_ico(head: &[u8]) -> bool {
    head.starts_with(&[0, 0, 1, 0])
        && head.get(4..6).is_some_and(|count| count != [0, 0])
        && head
            .get(9)
            .is_some_and(|reserved| matches!(reserved, 0 | 255))
}

/// The first brand of a file of the family of MP4, which says what it is.
fn brand(head: &[u8]) -> Option<&[u8]> {
    (head.get(4..8) == Some(b"ftyp"))
        .then(|| head.get(8..12))
        .flatten()
}

/// Any file of its family that is not one of the others: a photo, a song, a MOV or a 3GP.
fn is_mp4(head: &[u8]) -> bool {
    const OTHERS: [&[u8]; 16] = [
        b"qt  ", b"3gp", b"3g2", b"M4A ", b"M4B ", b"M4P ", b"heic", b"heix", b"heim", b"heis",
        b"hevc", b"hevx", b"mif1", b"msf1", b"avi", b"crx ",
    ];
    brand(head).is_some_and(|brand| !OTHERS.iter().any(|other| brand.starts_with(other)))
}

/// The old ones start with any of their parts, without saying what they are.
fn is_mov(head: &[u8]) -> bool {
    brand(head) == Some(b"qt  ")
        || matches!(
            head.get(4..8),
            Some(b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot")
        )
}

/// Matroska or WebM: `kind` is in the first fields.
fn is_ebml(head: &[u8], kind: &[u8]) -> bool {
    head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) && contains(&head[..head.len().min(80)], kind)
}

/// A program stream, or MPEG-1 or MPEG-2 video alone.
fn is_mpeg(head: &[u8]) -> bool {
    head.starts_with(&[0, 0, 1, 0xBA]) || head.starts_with(&[0, 0, 1, 0xB3])
}

/// Packets of 188 bytes, or of 192 on discs and cameras, that start with the same byte. A recording may
/// begin in the middle of one.
fn is_ts(head: &[u8]) -> bool {
    const MARK: u8 = 0x47;
    const PACKETS: usize = 5;
    [188, 192].iter().any(|length| {
        (0..*length).any(|start| {
            let mut marks = head.iter().skip(start).step_by(*length);
            marks.clone().count() >= PACKETS && marks.all(|byte| *byte == MARK)
        })
    }) && head.iter().any(|byte| *byte != MARK)
}

/// The demuxers of the subtitles that Leview reads beside a video: SRT, ASS and SSA, and VTT.
const SUBTITLE_DEMUXERS: [&str; 3] = ["srt", "ass", "webvtt"];

/// Every demuxer that Leview uses, for the `format_whitelist` of FFmpeg.
pub fn demuxers() -> BTreeSet<&'static str> {
    let formats = FORMATS.iter().flat_map(|format| format.demuxers);
    formats.chain(&SUBTITLE_DEMUXERS).copied().collect()
}

fn contains(head: &[u8], part: &[u8]) -> bool {
    head.windows(part.len()).any(|window| window == part)
}

impl FormatInfo {
    pub fn of(id: FormatId) -> &'static Self {
        // Every identifier has its row, which a test checks.
        FORMATS
            .iter()
            .find(|format| format.id == id)
            .unwrap_or(&FORMATS[0])
    }
}

/// What a file seems to be by its name alone. `extension` is in lower case.
pub fn family_of(extension: &str) -> Option<Family> {
    let format = FORMATS
        .iter()
        .find(|format| format.extensions.contains(&extension))?;
    Some(format.family)
}

/// Recognises a file by its first [`HEAD_BYTES`]. The extension, in lower case, only tells apart formats
/// with the same content and explains why a file is not recognised.
pub fn identify(head: &[u8], extension: &str) -> Result<&'static FormatInfo, ErrorKind> {
    let has_extension = |format: &&FormatInfo| format.extensions.contains(&extension);
    let mut found = FORMATS.iter().filter(|format| (format.signature)(head));
    if let Some(first) = found.next() {
        let named = Some(first).filter(has_extension);
        return Ok(named.or_else(|| found.find(has_extension)).unwrap_or(first));
    }
    let known = FORMATS.iter().any(|format| has_extension(&format));
    // What a failed copy or a full disk leaves: a file with nothing in it, or only zeros.
    if known && head.iter().all(|byte| *byte == 0) {
        Err(ErrorKind::Damaged)
    } else {
        Err(ErrorKind::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(head: &[u8], extension: &str) -> Result<FormatId, ErrorKind> {
        identify(head, extension).map(|format| format.id)
    }

    #[test]
    fn files_are_recognised_by_their_content() {
        let mut bmp = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
        for (head, format) in [
            (&b"\xFF\xD8\xFF\xE0\0\x10JFIF"[..], FormatId::Jpeg),
            (b"\x89PNG\r\n\x1A\n\0\0\0\rIHDR", FormatId::Png),
            (b"GIF89a\x01\0\x01\0", FormatId::Gif),
            (b"RIFF\x10\0\0\0WEBPVP8 ", FormatId::Webp),
            (&bmp, FormatId::Bmp),
            (b"MM\0\x2A\0\0\0\x08", FormatId::Tiff),
            (b"II\x2B\0\x08\0\0\0", FormatId::Tiff),
            (b"\0\0\x01\0\x01\0\x10\x10\0\0\x01\0", FormatId::Ico),
        ] {
            assert_eq!(id(head, "jpg"), Ok(format));
            assert_eq!(id(head, ""), Ok(format));
        }
        bmp[14] = 41;
        assert_eq!(id(&bmp, "bmp"), Err(ErrorKind::Unsupported));
    }

    #[test]
    fn videos_are_recognised_by_their_content() {
        let mut camera = vec![0_u8; HEAD_BYTES];
        camera
            .iter_mut()
            .skip(4)
            .step_by(192)
            .for_each(|byte| *byte = 0x47);
        let mut broadcast = vec![1_u8; HEAD_BYTES];
        broadcast
            .iter_mut()
            .skip(100)
            .step_by(188)
            .for_each(|byte| *byte = 0x47);
        for (head, format) in [
            (&b"\0\0\0\x20ftypisom\0\0\x02\0"[..], FormatId::Mp4),
            (b"\0\0\0\x20ftypM4V \0\0\0\0", FormatId::Mp4),
            (b"\0\0\0\x14ftypqt  \0\0\0\0", FormatId::Mov),
            (b"\0\0\0\x08wide\0\0\0\0mdat", FormatId::Mov),
            (b"\0\0\0\x18ftyp3gp4\0\0\0\0", FormatId::ThreeGp),
            (b"\x1A\x45\xDF\xA3\xA3\x42\x82\x88matroska", FormatId::Mkv),
            (b"\x1A\x45\xDF\xA3\x9F\x42\x82\x84webm", FormatId::Webm),
            (b"RIFF\x10\0\0\0AVI LIST", FormatId::Avi),
            (b"\x30\x26\xB2\x75\x8E\x66\xCF\x11\xA6\xD9", FormatId::Wmv),
            (b"FLV\x01\x05\0\0\0\x09", FormatId::Flv),
            (b"\0\0\x01\xBA\x44\0\x04", FormatId::Mpeg),
            (b"OggS\0\x02\0\0\0\0\x80theora", FormatId::Ogv),
            (&camera, FormatId::Ts),
            (&broadcast, FormatId::Ts),
        ] {
            assert_eq!(id(head, ""), Ok(format));
            assert_eq!(id(head, "jpg"), Ok(format));
        }
        assert_eq!(id(b"\0\0\x01\xBA\x44\0\x04", "vob"), Ok(FormatId::Vob));
    }

    #[test]
    fn what_looks_like_a_video_is_not_one() {
        for head in [
            &b"\0\0\0\x18ftypheic\0\0\0\0"[..],
            b"\0\0\0\x18ftypavif\0\0\0\0",
            b"\0\0\0\x18ftypM4A \0\0\0\0",
            b"OggS\0\x02\0\0\0\0\x01vorbis",
            b"#EXTM3U\nhttp://example.com/video.ts\n",
            &[0x47; HEAD_BYTES],
        ] {
            assert_eq!(id(head, "mp4"), Err(ErrorKind::Unsupported));
        }
    }

    #[test]
    fn other_contents_are_not_supported_whatever_their_name() {
        for head in [
            &b"BMW is a brand of cars"[..],
            b"RIFF\x10\0\0\0WAVEfmt ",
            b"hello",
            b"\0\0\x01\0\0\0",
        ] {
            assert_eq!(id(head, "jpg"), Err(ErrorKind::Unsupported));
            assert_eq!(id(head, "prproj"), Err(ErrorKind::Unsupported));
        }
    }

    #[test]
    fn a_picture_with_nothing_in_it_is_damaged() {
        assert_eq!(id(b"", "jpg"), Err(ErrorKind::Damaged));
        assert_eq!(id(&[0; HEAD_BYTES], "tiff"), Err(ErrorKind::Damaged));
        assert_eq!(id(b"", "prproj"), Err(ErrorKind::Unsupported));
    }

    /// These open other files, or addresses.
    #[test]
    fn no_demuxer_opens_what_a_file_names() {
        let used = demuxers();
        for demuxer in [
            "concat",
            "hls",
            "dash",
            "sdp",
            "rtsp",
            "rtp",
            "imf",
            "avisynth",
            "vapoursynth",
            "image2",
        ] {
            assert!(!used.contains(demuxer), "{demuxer}");
        }
        assert!(used.contains("mov") && used.contains("srt"));
    }

    #[test]
    fn the_table_is_consistent() {
        let mut extensions = Vec::new();
        for format in &FORMATS {
            assert_eq!(FormatInfo::of(format.id).name, format.name);
            assert_eq!(format.demuxers.is_empty(), format.family == Family::Image);
            for extension in format.extensions {
                assert_eq!(*extension, extension.to_lowercase());
                assert!(!extensions.contains(extension), "{extension} is repeated");
                extensions.push(extension);
            }
        }
    }
}
