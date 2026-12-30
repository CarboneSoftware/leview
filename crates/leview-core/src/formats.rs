//! The formats Leview knows. This is the only list of them: opening, the Open dialog, the registration in
//! Windows and Settings read it.

use std::collections::BTreeSet;
use std::path::Path;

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
    Heic,
    Avif,
    Svg,
    Raw,
    Jxl,
    Jpeg2000,
    Tga,
    Dds,
    Exr,
    Hdr,
    Qoi,
    Pnm,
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
    Mp3,
    M4a,
    Aac,
    Flac,
    Wav,
    Opus,
    Ogg,
    Wma,
    Aiff,
    Ape,
    Ac3,
    Dts,
    Amr,
    Mka,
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

pub static FORMATS: [FormatInfo; 45] = [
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
        id: FormatId::Heic,
        family: Family::Image,
        name: "HEIC",
        extensions: &["heic", "heif", "hif"],
        demuxers: &[],
        signature: is_heic,
        writable: false,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Avif,
        family: Family::Image,
        name: "AVIF",
        extensions: &["avif"],
        demuxers: &[],
        signature: is_avif,
        writable: false,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Svg,
        family: Family::Image,
        name: "SVG",
        extensions: &["svg"],
        demuxers: &[],
        signature: is_svg,
        writable: false,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Raw,
        family: Family::Image,
        name: "RAW",
        extensions: &["dng", "cr2", "cr3", "nef", "arw", "raf", "orf", "rw2"],
        demuxers: &[],
        signature: is_raw,
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Jxl,
        family: Family::Image,
        name: "JPEG XL",
        extensions: &["jxl"],
        demuxers: &[],
        signature: |head| {
            // The picture alone, or inside a container.
            head.starts_with(&[0xFF, 0x0A]) || head.starts_with(b"\0\0\0\x0CJXL \r\n\x87\n")
        },
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Jpeg2000,
        family: Family::Image,
        name: "JPEG 2000",
        extensions: &["jp2", "j2k"],
        demuxers: &[],
        signature: |head| {
            head.starts_with(b"\0\0\0\x0CjP  \r\n\x87\n")
                || head.starts_with(&[0xFF, 0x4F, 0xFF, 0x51])
        },
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Tga,
        family: Family::Image,
        name: "TGA",
        extensions: &["tga"],
        demuxers: &[],
        signature: is_tga,
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Dds,
        family: Family::Image,
        name: "DDS",
        extensions: &["dds"],
        demuxers: &[],
        signature: |head| head.starts_with(b"DDS \x7C\0\0\0"),
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Exr,
        family: Family::Image,
        name: "EXR",
        extensions: &["exr"],
        demuxers: &[],
        signature: |head| head.starts_with(b"\x76\x2F\x31\x01"),
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Hdr,
        family: Family::Image,
        name: "HDR",
        extensions: &["hdr"],
        demuxers: &[],
        signature: |head| head.starts_with(b"#?RADIANCE") || head.starts_with(b"#?RGBE"),
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Qoi,
        family: Family::Image,
        name: "QOI",
        extensions: &["qoi"],
        demuxers: &[],
        signature: |head| head.starts_with(b"qoif"),
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Pnm,
        family: Family::Image,
        name: "PNM",
        extensions: &["ppm", "pgm", "pbm", "pnm", "pam"],
        demuxers: &[],
        signature: is_pnm,
        writable: false,
        level: Level::BestEffort,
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
        signature: is_asf,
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
    // A tag can be longer than what is read, and then it hides what comes after it. Almost always it is an MP3.
    FormatInfo {
        id: FormatId::Mp3,
        family: Family::Audio,
        name: "MP3",
        extensions: &["mp3"],
        demuxers: &["mp3"],
        signature: is_mp3,
        writable: true,
        level: Level::Required,
    },
    // AAC or ALAC in an MP4. Some programs write it with the mark of a video.
    FormatInfo {
        id: FormatId::M4a,
        family: Family::Audio,
        name: "M4A",
        extensions: &["m4a", "m4b"],
        demuxers: &["mov"],
        signature: is_m4a,
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Aac,
        family: Family::Audio,
        name: "AAC",
        extensions: &["aac"],
        demuxers: &["aac"],
        signature: |head| after_tag(head).is_none_or(|sound| has_frames(sound, aac_frame)),
        writable: false,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Flac,
        family: Family::Audio,
        name: "FLAC",
        extensions: &["flac"],
        demuxers: &["flac"],
        signature: |head| after_tag(head).is_none_or(|sound| sound.starts_with(b"fLaC")),
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Wav,
        family: Family::Audio,
        name: "WAV",
        extensions: &["wav"],
        demuxers: &["wav"],
        signature: is_wav,
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Opus,
        family: Family::Audio,
        name: "Opus",
        extensions: &["opus"],
        demuxers: &["ogg"],
        signature: |head| head.starts_with(b"OggS") && contains(head, b"OpusHead"),
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Ogg,
        family: Family::Audio,
        name: "OGG",
        extensions: &["ogg", "oga"],
        demuxers: &["ogg"],
        signature: is_ogg,
        writable: true,
        level: Level::Required,
    },
    // The content is that of a WMV: only its name tells it apart.
    FormatInfo {
        id: FormatId::Wma,
        family: Family::Audio,
        name: "WMA",
        extensions: &["wma"],
        demuxers: &["asf"],
        signature: is_asf,
        writable: false,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Aiff,
        family: Family::Audio,
        name: "AIFF",
        extensions: &["aiff", "aif", "aifc"],
        demuxers: &["aiff"],
        signature: is_aiff,
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Ape,
        family: Family::Audio,
        name: "APE",
        extensions: &["ape"],
        demuxers: &["ape"],
        signature: |head| after_tag(head).is_none_or(|sound| sound.starts_with(b"MAC ")),
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Ac3,
        family: Family::Audio,
        name: "AC-3",
        extensions: &["ac3"],
        demuxers: &["ac3"],
        signature: |head| has_frames(head, ac3_frame),
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Dts,
        family: Family::Audio,
        name: "DTS",
        extensions: &["dts"],
        demuxers: &["dts"],
        signature: is_dts,
        writable: false,
        level: Level::BestEffort,
    },
    FormatInfo {
        id: FormatId::Amr,
        family: Family::Audio,
        name: "AMR",
        extensions: &["amr"],
        demuxers: &["amr"],
        signature: |head| head.starts_with(b"#!AMR\n") || head.starts_with(b"#!AMR-WB\n"),
        writable: false,
        level: Level::BestEffort,
    },
    // The content is that of an MKV: only its name tells it apart.
    FormatInfo {
        id: FormatId::Mka,
        family: Family::Audio,
        name: "MKA",
        extensions: &["mka"],
        demuxers: &["matroska"],
        signature: |head| is_ebml(head, b"matroska") || is_ebml(head, b"webm"),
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

/// All of them: the first one, and those that a program needs to know one of.
fn brands(head: &[u8]) -> impl Iterator<Item = &[u8]> {
    let length = head
        .first_chunk()
        .map_or(0, |size| u32::from_be_bytes(*size));
    let others = head.get(16..(length as usize).min(head.len()));
    let others = others.unwrap_or_default().as_chunks::<4>().0;
    let others = others.iter().map(<[u8; 4]>::as_slice);
    brand(head).into_iter().chain(others)
}

/// The brands of the pictures made of one or several pieces of HEVC.
const HEVC_PICTURES: [&[u8]; 6] = [b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx"];

/// Any picture of this container that is not AVIF. Some only say that they are a picture.
fn is_heic(head: &[u8]) -> bool {
    brand(head).is_some_and(|brand| {
        HEVC_PICTURES.contains(&brand) || (matches!(brand, b"mif1" | b"msf1") && !is_avif(head))
    })
}

fn is_avif(head: &[u8]) -> bool {
    let is_picture = |brand: &[u8]| matches!(brand, b"avif" | b"avis");
    match brand(head) {
        Some(b"mif1" | b"msf1") => {
            brands(head).any(is_picture)
                && !brands(head).any(|brand| HEVC_PICTURES.contains(&brand))
        }
        brand => brand.is_some_and(is_picture),
    }
}

/// XML whose first element is a drawing. What can come before it does not count.
fn is_svg(head: &[u8]) -> bool {
    let mut rest = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    loop {
        rest = rest.trim_ascii_start();
        let end: &[u8] = if rest.starts_with(b"<?") {
            b"?>"
        } else if rest.starts_with(b"<!--") {
            b"-->"
        } else if rest.starts_with(b"<!DOCTYPE") {
            let marks = rest.iter().position(|byte| matches!(byte, b'[' | b'>'));
            // With names of its own, it ends after them.
            if marks.is_some_and(|place| rest[place] == b'[') {
                b"]>"
            } else {
                b">"
            }
        } else {
            break;
        };
        match rest.windows(end.len()).position(|part| part == end) {
            Some(place) => rest = &rest[place + end.len()..],
            None => return false,
        }
    }
    let Some(element) = rest.strip_prefix(b"<") else {
        return false;
    };
    let length = element
        .iter()
        .position(|byte| byte.is_ascii_whitespace() || matches!(byte, b'>' | b'/'));
    // Its name can have a prefix.
    length
        .is_some_and(|length| element[..length].rsplit(|byte| *byte == b':').next() == Some(b"svg"))
}

/// The files of a camera. Most have the content of a TIFF, and then their name says it.
fn is_raw(head: &[u8]) -> bool {
    const MARKS: [&[u8]; 7] = [
        b"II\x2A\0",
        b"MM\0\x2A",
        // Olympus.
        b"IIRO",
        b"IIRS",
        b"MMOR",
        // Panasonic.
        b"IIU\0",
        b"FUJIFILMCCD-RAW",
    ];
    brand(head) == Some(b"crx ") || MARKS.iter().any(|mark| head.starts_with(mark))
}

/// It has no mark, so all that its header says has to make sense.
fn is_tga(head: &[u8]) -> bool {
    let Some(
        &[
            _,
            table,
            kind,
            first,
            first_high,
            length,
            length_high,
            entry,
            _,
            _,
            _,
            _,
            width,
            width_high,
            height,
            height_high,
            bits,
            flags,
        ],
    ) = head.first_chunk::<18>()
    else {
        return false;
    };
    let table_is_right = match table {
        0 => [first, first_high, length, length_high, entry] == [0; 5],
        1 => [length, length_high] != [0; 2] && matches!(entry, 15 | 16 | 24 | 32),
        _ => false,
    };
    let bits_are_right = match kind {
        1 | 9 => table == 1 && bits == 8,
        2 | 10 => matches!(bits, 15 | 16 | 24 | 32),
        3 | 11 => matches!(bits, 8 | 16),
        _ => false,
    };
    table_is_right
        && bits_are_right
        && [width, width_high] != [0; 2]
        && [height, height_high] != [0; 2]
        // Bits of transparency, and two that are always zero.
        && flags & 0xF <= 8
        && flags & 0xC0 == 0
}

/// A letter and a number, and then a size, a comment or, in the last kind, its fields.
fn is_pnm(head: &[u8]) -> bool {
    match head {
        [b'P', b'1'..=b'6', space, next, ..] => {
            space.is_ascii_whitespace()
                && (next.is_ascii_digit() || next.is_ascii_whitespace() || *next == b'#')
        }
        _ => head.starts_with(b"P7\n"),
    }
}

/// Any file of its family that is not one of the others: a photo, a song, a MOV or a 3GP.
fn is_mp4(head: &[u8]) -> bool {
    const OTHERS: [&[u8]; 9] = [
        b"qt  ", b"3gp", b"3g2", b"M4A ", b"M4B ", b"M4P ", b"mif1", b"msf1", b"crx ",
    ];
    let is_other = |brand: &[u8]| OTHERS.iter().any(|other| brand.starts_with(other));
    brand(head).is_some_and(|brand| {
        !is_other(brand) && !HEVC_PICTURES.contains(&brand) && !brand.starts_with(b"avi")
    })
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

fn is_asf(head: &[u8]) -> bool {
    head.starts_with(b"\x30\x26\xB2\x75\x8E\x66\xCF\x11")
}

/// Any file of the family of MP4 that is not a photo. The mark of a song is the usual one.
fn is_m4a(head: &[u8]) -> bool {
    is_mp4(head)
        || brand(head).is_some_and(|brand| {
            [b"M4A ", b"M4B ", b"M4P ", b"3gp4", b"3gp5", b"qt  "]
                .iter()
                .any(|song| brand == *song)
        })
}

/// Also the kinds for files of more than 4 GB.
fn is_wav(head: &[u8]) -> bool {
    [b"RIFF", b"RF64", b"BW64"]
        .iter()
        .any(|kind| head.starts_with(*kind))
        && head.get(8..12) == Some(b"WAVE")
}

fn is_aiff(head: &[u8]) -> bool {
    head.starts_with(b"FORM") && matches!(head.get(8..12), Some(b"AIFF" | b"AIFC"))
}

/// Vorbis, FLAC, Speex or Opus, without a picture that moves.
fn is_ogg(head: &[u8]) -> bool {
    head.starts_with(b"OggS")
        && !contains(head, b"\x80theora")
        && [&b"\x01vorbis"[..], b"\x7FFLAC", b"Speex   ", b"OpusHead"]
            .iter()
            .any(|codec| contains(head, codec))
}

/// The four ways to write its mark: with 16 or 14 bits in each word, and in both byte orders.
fn is_dts(head: &[u8]) -> bool {
    [
        b"\x7F\xFE\x80\x01",
        b"\xFE\x7F\x01\x80",
        b"\x1F\xFF\xE8\x00",
        b"\xFF\x1F\x00\xE8",
    ]
    .iter()
    .any(|mark| head.starts_with(*mark))
}

/// What comes after the ID3 tag that a song can start with, or the whole head if there is none. Nothing if the tag
/// is longer than what was read.
fn after_tag(head: &[u8]) -> Option<&[u8]> {
    let [b'I', b'D', b'3', 2..=4, _, flags, size @ ..] = head else {
        return Some(head);
    };
    let size = size.get(..4)?;
    // Seven bits in each byte.
    let length = size
        .iter()
        .fold(0, |length, byte| length << 7 | usize::from(*byte & 0x7F));
    let footer = if flags & 0x10 == 0 { 0 } else { 10 };
    head.get(10 + length + footer..)
        .filter(|rest| !rest.is_empty())
}

/// How many frames, one after another, are enough to know that it is not a coincidence.
const FRAMES: usize = 3;

/// Whether frames follow each other from the beginning. `length` says how long the one that starts there is, if one
/// does. A short file can have fewer.
fn has_frames(sound: &[u8], length: fn(&[u8]) -> Option<usize>) -> bool {
    let mut at = 0;
    for found in 0..FRAMES {
        match sound.get(at..) {
            None | Some([]) => return found > 0,
            Some(rest) => match length(rest) {
                Some(length) => at += length,
                None => return false,
            },
        }
    }
    true
}

/// Some files have something else before their first frame, such as the zeros that a tag leaves for later.
fn is_mp3(head: &[u8]) -> bool {
    let Some(sound) = after_tag(head) else {
        return true;
    };
    has_frames(sound, mpeg_frame)
        || (1..sound.len()).any(|start| {
            let mut at = start;
            (0..FRAMES).all(|_| {
                let length = sound.get(at..).and_then(mpeg_frame);
                at += length.unwrap_or_default();
                length.is_some()
            })
        })
}

/// The bytes of a frame of MPEG audio of layer 3 or 2.
fn mpeg_frame(frame: &[u8]) -> Option<usize> {
    const V1_LAYER_3: [usize; 16] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
    ];
    const V1_LAYER_2: [usize; 16] = [
        0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 0,
    ];
    const V2: [usize; 16] = [
        0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
    ];
    let &[0xFF, second, third, ..] = frame else {
        return None;
    };
    if second & 0xE0 != 0xE0 {
        return None;
    }
    // How many times lower the sample rate is than in MPEG-1.
    let slower = match second >> 3 & 3 {
        3 => 1,
        2 => 2,
        0 => 4,
        _ => return None,
    };
    let is_layer_3 = match second >> 1 & 3 {
        1 => true,
        2 => false,
        _ => return None,
    };
    let kilobits = match (slower, is_layer_3) {
        (1, true) => V1_LAYER_3,
        (1, false) => V1_LAYER_2,
        _ => V2,
    }[usize::from(third >> 4)];
    let rate = [44_100, 48_000, 32_000].get(usize::from(third >> 2 & 3))? / slower;
    let padding = usize::from(third >> 1 & 1);
    // Eighths of the samples of a frame, in bits.
    let samples = if is_layer_3 && slower > 1 { 72 } else { 144 };
    (kilobits > 0).then(|| samples * kilobits * 1000 / rate + padding)
}

/// The bytes of a frame of AAC, which says them itself.
fn aac_frame(frame: &[u8]) -> Option<usize> {
    let &[0xFF, second, third, fourth, fifth, sixth, ..] = frame else {
        return None;
    };
    let length = usize::from(fourth & 3) << 11 | usize::from(fifth) << 3 | usize::from(sixth >> 5);
    // Its layer is always 0, and there are 13 sample rates. Its own header has 7 bytes.
    (second & 0xF6 == 0xF0 && third >> 2 & 0xF < 13 && length > 7).then_some(length)
}

/// The bytes of a frame of AC-3.
fn ac3_frame(frame: &[u8]) -> Option<usize> {
    const KILOBITS: [usize; 19] = [
        32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 576, 640,
    ];
    let &[0x0B, 0x77, _, _, fifth, sixth, ..] = frame else {
        return None;
    };
    let kilobits = KILOBITS.get(usize::from(fifth & 0x3F) / 2)?;
    // In words of two bytes. The last bit says that there is one more, when they do not divide evenly.
    let words = match fifth >> 6 {
        0 => kilobits * 2,
        1 => kilobits * 320 / 147 + usize::from(fifth & 1),
        2 => kilobits * 3,
        _ => return None,
    };
    // The versions after the tenth are E-AC-3, which has another header.
    (sixth >> 3 <= 10).then_some(words * 2)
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

/// The files of subtitles that Leview reads: their extensions, and the demuxer of each one.
pub const SUBTITLES: [(&str, &str); 4] = [
    ("srt", "srt"),
    ("ass", "ass"),
    ("ssa", "ass"),
    ("vtt", "webvtt"),
];

/// Whether a file with this name has subtitles.
pub fn is_subtitle(name: &Path) -> bool {
    let extension = name.extension().map(|text| text.to_string_lossy());
    extension.is_some_and(|name| {
        let is_it = |(extension, _): &(&str, &str)| name.eq_ignore_ascii_case(extension);
        SUBTITLES.iter().any(is_it)
    })
}

/// Every demuxer that Leview uses, for the `format_whitelist` of FFmpeg.
pub fn demuxers() -> BTreeSet<&'static str> {
    let formats = FORMATS.iter().flat_map(|format| format.demuxers);
    let subtitles = SUBTITLES.iter().map(|(_, demuxer)| demuxer);
    formats.chain(subtitles).copied().collect()
}

/// The format of a file that one of these demuxers reads, as FFmpeg writes them: `matroska,webm`. Several formats can
/// share one, and then the extension of the file says which.
pub fn of_demuxers(names: &str, extension: &str) -> Option<FormatId> {
    let is_read =
        |format: &&FormatInfo| names.split(',').any(|name| format.demuxers.contains(&name));
    let extension = extension.to_lowercase();
    FORMATS
        .iter()
        .filter(is_read)
        .find(|format| format.extensions.contains(&extension.as_str()))
        .or_else(|| FORMATS.iter().find(is_read))
        .map(|format| format.id)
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

/// What a file seems to be by its name alone.
pub fn family_of_name(name: &Path) -> Option<Family> {
    let extension = name.extension()?.to_string_lossy().to_lowercase();
    let format = FORMATS
        .iter()
        .find(|format| format.extensions.contains(&extension.as_str()))?;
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

    /// The README says what opens and what is saved, for whoever has not installed it.
    #[test]
    fn the_readme_has_every_format() {
        let readme = include_str!("../../../README.md");
        for (family, label) in [
            (Family::Image, "Images"),
            (Family::Video, "Videos"),
            (Family::Audio, "Music"),
        ] {
            let of = |level| {
                let of_family = FORMATS.iter().filter(move |format| format.family == family);
                of_family.filter(move |format| format.level == level)
            };
            let names: Vec<_> = of(Level::Required).map(|format| format.name).collect();
            let saved: Vec<_> = of(Level::Required)
                .filter(|format| format.writable)
                .map(|format| format.name)
                .collect();
            let row = format!("| {label} | {} | {} |", names.join(", "), saved.join(", "));
            assert!(readme.contains(&row), "{row}");
            let row = readme
                .lines()
                .rfind(|line| line.starts_with(&format!("| {label} | ")));
            for format in of(Level::BestEffort) {
                assert!(row.unwrap().contains(format.name), "{}", format.name);
                assert!(!format.writable, "{}", format.name);
            }
        }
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
            (b"\0\0\0\x18ftypheic\0\0\0\0mif1heic", FormatId::Heic),
            (b"\0\0\0\x18ftypmif1\0\0\0\0mif1heic", FormatId::Heic),
            (b"\0\0\0\x14ftypmsf1\0\0\0\0msf1", FormatId::Heic),
            (b"\0\0\0\x18ftypavif\0\0\0\0mif1miaf", FormatId::Avif),
            (b"\0\0\0\x18ftypmif1\0\0\0\0mif1avif", FormatId::Avif),
            (b"\0\0\0\x18ftypcrx \0\0\0\x01crx isom", FormatId::Raw),
            (b"IIRO\x08\0\0\0", FormatId::Raw),
            (b"IIU\0\x18\0\0\0", FormatId::Raw),
            (b"FUJIFILMCCD-RAW 0201", FormatId::Raw),
            (b"\xFF\x0A\x7A\x1F", FormatId::Jxl),
            (b"\0\0\0\x0CJXL \r\n\x87\n\0\0", FormatId::Jxl),
            (b"\0\0\0\x0CjP  \r\n\x87\n\0\0", FormatId::Jpeg2000),
            (b"\xFF\x4F\xFF\x51\0\x2F", FormatId::Jpeg2000),
            (
                b"\0\0\x02\0\0\0\0\0\0\0\0\0\x40\0\x40\0\x18\0",
                FormatId::Tga,
            ),
            (
                b"\0\x01\x01\0\0\0\x01\x18\0\0\0\0\x40\0\x40\0\x08\x20",
                FormatId::Tga,
            ),
            (b"DDS \x7C\0\0\0\x07\x10", FormatId::Dds),
            (b"\x76\x2F\x31\x01\x02\0\0\0", FormatId::Exr),
            (b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n", FormatId::Hdr),
            (b"qoif\0\0\0\x01", FormatId::Qoi),
            (b"P6\n640 400\n255\n", FormatId::Pnm),
            (b"P7\nWIDTH 640\n", FormatId::Pnm),
        ] {
            assert_eq!(id(head, "jpg"), Ok(format));
            assert_eq!(id(head, ""), Ok(format));
        }
        bmp[14] = 41;
        assert_eq!(id(&bmp, "bmp"), Err(ErrorKind::Unsupported));
    }

    #[test]
    fn a_drawing_is_recognised_after_what_comes_before_it() {
        for head in [
            &b"<svg xmlns=\"http://www.w3.org/2000/svg\">"[..],
            b"\xEF\xBB\xBF\n<?xml version=\"1.0\"?>\r\n<!-- A > B --><svg>",
            b"<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"svg11.dtd\"><svg/>",
            b"<!DOCTYPE svg [ <!ENTITY ns \"http://www.w3.org/2000/svg\"> ]>\n<s:svg xmlns:s=\"&ns;\">",
        ] {
            assert_eq!(id(head, "svg"), Ok(FormatId::Svg));
            for end in 0..head.len() {
                // It only has to end.
                let _ = id(&head[..end], "svg");
            }
        }
    }

    #[test]
    fn the_name_tells_the_file_of_a_camera_from_a_tiff() {
        let head = b"II\x2A\0\x08\0\0\0";
        assert_eq!(id(head, "nef"), Ok(FormatId::Raw));
        assert_eq!(id(head, "tif"), Ok(FormatId::Tiff));
        assert_eq!(id(head, ""), Ok(FormatId::Tiff));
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

    /// As many frames as fit in the head.
    fn frames(header: &[u8], length: usize) -> Vec<u8> {
        let mut frame = header.to_vec();
        frame.resize(length, 0x55);
        let mut frames = frame.repeat(HEAD_BYTES / length + 1);
        frames.truncate(HEAD_BYTES);
        frames
    }

    fn tagged(length: u8, sound: &[u8]) -> Vec<u8> {
        let mut file = b"ID3\x04\0\0\0\0\0".to_vec();
        file.push(length);
        file.resize(10 + usize::from(length), 0);
        file.extend(sound);
        file
    }

    #[test]
    fn songs_are_recognised_by_their_content() {
        // 128 kbit/s at 44.1 kHz, with and without the byte that rounds it.
        let mp3 = frames(b"\xFF\xFB\x90\x64", 417);
        let slow_mp3 = frames(b"\xFF\xF3\x40\xC4", 104);
        let aac = frames(b"\xFF\xF1\x50\x80\x2E\x7F\xFC", 371);
        let ac3 = frames(b"\x0B\x77\0\0\x14\x40", 768);
        for (head, format) in [
            (mp3.as_slice(), FormatId::Mp3),
            (&slow_mp3, FormatId::Mp3),
            (&mp3[..417], FormatId::Mp3),
            (&aac, FormatId::Aac),
            (&ac3, FormatId::Ac3),
            (b"fLaC\0\0\0\x22", FormatId::Flac),
            (b"RIFF\x10\0\0\0WAVEfmt ", FormatId::Wav),
            (b"RF64\xFF\xFF\xFF\xFFWAVEds64", FormatId::Wav),
            (b"\0\0\0\x18ftypM4A \0\0\0\0", FormatId::M4a),
            (b"OggS\0\x02\0\0\0\0\x01vorbis", FormatId::Ogg),
            (b"OggS\0\x02\0\0\0\0\x7FFLAC", FormatId::Ogg),
            (b"OggS\0\x02\0\0\0\0OpusHead", FormatId::Opus),
            (b"FORM\0\0\0\x20AIFFCOMM", FormatId::Aiff),
            (b"FORM\0\0\0\x20AIFCFVER", FormatId::Aiff),
            (b"MAC \x96\x0F\0\0", FormatId::Ape),
            (b"\x7F\xFE\x80\x01\xFC\x3C", FormatId::Dts),
            (b"#!AMR\n\x3C", FormatId::Amr),
            (b"#!AMR-WB\n\x44", FormatId::Amr),
        ] {
            assert_eq!(id(head, ""), Ok(format));
            assert_eq!(id(head, "jpg"), Ok(format));
        }
    }

    #[test]
    fn a_tag_before_a_song_does_not_hide_what_it_is() {
        let mp3 = frames(b"\xFF\xFB\x90\x64", 417);
        assert_eq!(id(&tagged(100, &mp3), ""), Ok(FormatId::Mp3));
        assert_eq!(id(&tagged(100, b"fLaC\0\0"), "mp3"), Ok(FormatId::Flac));
        // Some programs leave zeros after the tag, or a frame cut in half.
        let late = [&[0; 300], &mp3[200..]].concat();
        assert_eq!(id(&tagged(9, &late), "mp3"), Ok(FormatId::Mp3));

        // With a cover, the tag is longer than what is read.
        let mut long = b"ID3\x03\0\0\0\x7F\x7F\x7F".to_vec();
        long.resize(HEAD_BYTES, 0);
        for (extension, format) in [
            ("mp3", FormatId::Mp3),
            ("", FormatId::Mp3),
            ("aac", FormatId::Aac),
            ("flac", FormatId::Flac),
        ] {
            assert_eq!(id(&long, extension), Ok(format));
        }
    }

    #[test]
    fn the_name_tells_a_song_from_a_video_with_the_same_content() {
        for (head, video, song) in [
            (
                &b"\0\0\0\x20ftypisom\0\0\x02\0"[..],
                FormatId::Mp4,
                ("m4a", FormatId::M4a),
            ),
            (
                b"\x30\x26\xB2\x75\x8E\x66\xCF\x11",
                FormatId::Wmv,
                ("wma", FormatId::Wma),
            ),
            (
                b"\x1A\x45\xDF\xA3\xA3\x42\x82\x88matroska",
                FormatId::Mkv,
                ("mka", FormatId::Mka),
            ),
            (
                b"OggS\0\x02\0\0\0\0OpusHead",
                FormatId::Opus,
                ("ogg", FormatId::Ogg),
            ),
        ] {
            assert_eq!(id(head, "xyz"), Ok(video));
            assert_eq!(id(head, song.0), Ok(song.1));
        }
        // A picture that moves is a video whatever its name.
        assert_eq!(
            id(b"OggS\0\x02\0\0\x80theora\x01vorbis", "ogg"),
            Ok(FormatId::Ogv)
        );
    }

    #[test]
    fn a_header_that_is_cut_is_no_song() {
        let whole = tagged(20, &frames(b"\xFF\xFB\x90\x64", 417));
        for end in 0..whole.len().min(600) {
            // It only has to end.
            let _ = id(&whole[..end], "mp3");
        }
        assert_eq!(id(b"\xFF\xFB\x90", ""), Ok(FormatId::Mp3));
        assert_eq!(id(b"\xFF\xFB", ""), Err(ErrorKind::Unsupported));
    }

    #[test]
    fn what_looks_like_a_video_is_not_one() {
        for head in [
            &b"OggS\0\x02\0\0\0\0fishead\0"[..],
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
            b"RIFF\x10\0\0\0ACONanih",
            b"hello",
            // A text in UTF-16 starts like a frame of MPEG audio.
            b"\xFF\xFEH\0o\0l\0a\0 \0t\0o\0d\0o\0s\0",
            b"ID3 is a kind of tag",
            b"\x0B\x77 are two bytes",
            b"\0\0\x01\0\0\0",
            // A pointer of the mouse, which starts like a TGA.
            b"\0\0\x02\0\x01\0\x20\x20\0\0\0\0\x30\x01\0\0\x16\0\0\0",
            b"P6 is a kind of picture",
            b"P\n",
            b"8BPS\0\x01\0\0\0\0\0\0\0\x03",
            b"<html><svg></svg></html>",
            b"<?xml version=\"1.0\"?><!-- <svg -->",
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

    #[test]
    fn a_demuxer_of_several_formats_leaves_it_to_the_extension() {
        let names = "mov,mp4,m4a,3gp,3g2,mj2";
        for (names, extension, format) in [
            ("matroska,webm", "mkv", Some(FormatId::Mkv)),
            ("matroska,webm", "WEBM", Some(FormatId::Webm)),
            ("matroska,webm", "mka", Some(FormatId::Mka)),
            ("matroska,webm", "mp4", Some(FormatId::Mkv)),
            (names, "m4a", Some(FormatId::M4a)),
            (names, "mov", Some(FormatId::Mov)),
            (names, "", Some(FormatId::Mp4)),
            ("mp3", "mp3", Some(FormatId::Mp3)),
            ("image2", "jpg", None),
            ("", "mp4", None),
        ] {
            assert_eq!(of_demuxers(names, extension), format, "{names} {extension}");
        }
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

    #[test]
    fn subtitles_are_known_by_their_name() {
        for name in ["a.srt", "A.B.ASS", "a.ssa", "a.es.vtt"] {
            assert!(is_subtitle(Path::new(name)), "{name}");
        }
        for name in ["a.sub", "a.mks", "srt", "a", "a.srt.txt"] {
            assert!(!is_subtitle(Path::new(name)), "{name}");
        }
    }
}
