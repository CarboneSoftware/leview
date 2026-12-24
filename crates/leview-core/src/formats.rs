//! The formats Leview knows. This is the only list of them: opening, the Open dialog, the registration in
//! Windows and Settings read it.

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
    /// Recognises the format by the first bytes of a file.
    signature: fn(&[u8]) -> bool,
    /// Whether Leview can save it.
    pub writable: bool,
    pub level: Level,
}

pub static FORMATS: [FormatInfo; 7] = [
    FormatInfo {
        id: FormatId::Jpeg,
        family: Family::Image,
        name: "JPEG",
        extensions: &["jpg", "jpeg", "jpe", "jfif"],
        signature: |head| head.starts_with(&[0xFF, 0xD8, 0xFF]),
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Png,
        family: Family::Image,
        name: "PNG",
        extensions: &["png"],
        signature: |head| head.starts_with(b"\x89PNG\r\n\x1A\n"),
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Gif,
        family: Family::Image,
        name: "GIF",
        extensions: &["gif"],
        signature: |head| head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a"),
        writable: false,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Webp,
        family: Family::Image,
        name: "WebP",
        extensions: &["webp"],
        signature: |head| head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP"),
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Bmp,
        family: Family::Image,
        name: "BMP",
        extensions: &["bmp", "dib"],
        signature: is_bmp,
        writable: true,
        level: Level::Required,
    },
    FormatInfo {
        id: FormatId::Tiff,
        family: Family::Image,
        name: "TIFF",
        extensions: &["tif", "tiff"],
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
        signature: is_ico,
        writable: false,
        level: Level::Required,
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

impl FormatInfo {
    pub fn of(id: FormatId) -> &'static Self {
        // Every identifier has its row, which a test checks.
        FORMATS
            .iter()
            .find(|format| format.id == id)
            .unwrap_or(&FORMATS[0])
    }
}

/// Recognises a file by its first [`HEAD_BYTES`]. The extension, in lower case, only helps to explain why
/// a file is not recognised.
pub fn identify(head: &[u8], extension: &str) -> Result<&'static FormatInfo, ErrorKind> {
    if let Some(format) = FORMATS.iter().find(|format| (format.signature)(head)) {
        return Ok(format);
    }
    let known = FORMATS
        .iter()
        .any(|format| format.extensions.contains(&extension));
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

    #[test]
    fn the_table_is_consistent() {
        let mut extensions = Vec::new();
        for format in &FORMATS {
            assert_eq!(FormatInfo::of(format.id).name, format.name);
            for extension in format.extensions {
                assert_eq!(*extension, extension.to_lowercase());
                assert!(!extensions.contains(extension), "{extension} is repeated");
                extensions.push(extension);
            }
        }
    }
}
