//! What a song says about itself: its title, who plays it, its album, how long it lasts and its cover (FR-33).
//! Its contents can be anything: nothing here trusts them.

mod asf;
mod near;

use std::fs::File;
use std::io::{Read, Seek};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use leview_core::formats::{self, FormatId, HEAD_BYTES};
use leview_core::text::{LETTERS, cleaned};
use leview_core::{Error, ErrorKind, trace};
use lofty::config::{GlobalOptions, ParseOptions, apply_global_options};
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, Tag};
use near::Near;

use crate::failure;

/// A tag with its cover. A larger one is as if it were not there.
const TAG_BYTES: usize = 64 << 20;

/// Everything can be missing.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<Duration>,
    /// A file with a picture, as it comes.
    pub cover: Option<Vec<u8>>,
}

/// Tags that cannot be read are as if they were not there: the song may play all the same. It fails if the file is
/// not one that can be played.
pub fn read(file: &mut File, extension: &str, with_cover: bool) -> Result<Tags, Error> {
    // The UI process has read the beginning, and both share the place where they are in the file.
    file.rewind()?;
    let mut head = Vec::new();
    file.by_ref()
        .take(HEAD_BYTES as u64)
        .read_to_end(&mut head)?;
    let format = formats::identify(&head, extension)
        .map_err(|kind| failure(kind, "its first bytes are of no known format"))?;
    if format.demuxers.is_empty() {
        return Err(failure(ErrorKind::Unsupported, "it does not sound"));
    }
    file.rewind()?;
    let read = catch_unwind(AssertUnwindSafe(|| match format.id {
        FormatId::Wma | FormatId::Wmv => asf::read(file, with_cover),
        id => match library_type(id, &head) {
            Some(kind) => with_library(file, kind, with_cover),
            None => Ok(Tags::default()),
        },
    }));
    Ok(match read {
        Ok(Ok(tags)) => tags,
        Ok(Err(error)) => {
            trace::failure("tags_failed", &error);
            Tags::default()
        }
        Err(_) => {
            trace::failure("tags_failed", &failure(ErrorKind::Damaged, "panic"));
            Tags::default()
        }
    })
}

/// How the library calls a format. It does not know those that are missing.
fn library_type(format: FormatId, head: &[u8]) -> Option<FileType> {
    Some(match format {
        FormatId::Mp3 => FileType::Mpeg,
        FormatId::M4a | FormatId::Mp4 | FormatId::Mov => FileType::Mp4,
        FormatId::Aac => FileType::Aac,
        FormatId::Flac => FileType::Flac,
        FormatId::Wav => FileType::Wav,
        FormatId::Opus => FileType::Opus,
        // Its name does not say which of the two it has.
        FormatId::Ogg if head.windows(8).any(|bytes| bytes == b"OpusHead") => FileType::Opus,
        FormatId::Ogg => FileType::Vorbis,
        FormatId::Aiff => FileType::Aiff,
        FormatId::Ape => FileType::Ape,
        _ => return None,
    })
}

fn with_library(file: &mut File, kind: FileType, with_cover: bool) -> Result<Tags, Error> {
    apply_global_options(
        GlobalOptions::new()
            .allocation_limit(TAG_BYTES)
            .use_custom_resolvers(false)
            .preserve_format_specific_items(false),
    );
    let song = Probe::with_file_type(Near::new(file)?, kind)
        .options(ParseOptions::new().read_cover_art(with_cover))
        .read()
        .map_err(|error| failure(ErrorKind::Damaged, error))?;
    let duration = song.properties().duration();
    // The main one first: the others are often old or cut.
    let main = song.primary_tag();
    let tags: Vec<&Tag> = main
        .into_iter()
        .chain(
            song.tags()
                .iter()
                .filter(|tag| Some(tag.tag_type()) != main.map(Tag::tag_type)),
        )
        .collect();
    let text = |keys: &[ItemKey]| {
        keys.iter()
            .flat_map(|key| tags.iter().map(move |tag| (*tag, *key)))
            .find_map(|(tag, key)| joined(tag.get_strings(key)))
    };
    let pictures = || tags.iter().flat_map(|tag| tag.pictures());
    let cover = pictures()
        .find(|picture| picture.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures().next());
    Ok(Tags {
        title: text(&[ItemKey::TrackTitle]),
        artist: text(&[ItemKey::TrackArtist, ItemKey::AlbumArtist]),
        album: text(&[ItemKey::AlbumTitle]),
        duration: Some(duration).filter(|duration| !duration.is_zero()),
        cover: cover.map(|picture| picture.data().to_vec()),
    })
}

/// A song can have several artists.
fn joined<'a>(texts: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut all = String::new();
    for text in texts.filter_map(cleaned) {
        if !all.is_empty() {
            all.push_str(", ");
        }
        all.push_str(&text);
        if all.len() > LETTERS {
            break;
        }
    }
    cleaned(&all)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::ZlibEncoder;

    use super::*;

    #[test]
    fn several_artists_are_one_text_that_is_not_endless() {
        assert_eq!(
            joined(["Los Faroles", " ", "Ana"].into_iter()).as_deref(),
            Some("Los Faroles, Ana")
        );
        assert_eq!(joined([""].into_iter()), None);
        let many = joined(std::iter::repeat_n("Los Faroles", 100_000)).unwrap();
        assert_eq!(many.chars().count(), LETTERS);
    }

    fn read_bytes(name: &str, bytes: &[u8]) -> Result<Tags, Error> {
        let path = std::env::temp_dir().join(format!("leview-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let tags = read(&mut File::open(&path).unwrap(), "", true);
        std::fs::remove_file(path).unwrap();
        tags
    }

    /// An MP3 with a tag of ID3 2.3 that only has this frame. `packed` is how long it says that it is, if it is
    /// compressed.
    fn with_frame(name: &[u8; 4], packed: Option<usize>, body: &[u8]) -> Vec<u8> {
        let long = |length: usize| (length as u32).to_be_bytes();
        let real = packed.map(long).unwrap_or_default();
        let real = if packed.is_some() { &real[..] } else { &[] };
        let marks = [0, if packed.is_some() { 0x80 } else { 0 }];
        let frame = [name, &long(real.len() + body.len())[..], &marks, real, body].concat();
        let size = [21, 14, 7, 0].map(|bits| (frame.len() >> bits & 0x7F) as u8);
        // Silence of 128 kbit/s.
        let mut sound = vec![0; 417];
        sound[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0]);
        [b"ID3\x03\0\0", &size[..], &frame, &sound.repeat(10)].concat()
    }

    #[test]
    fn a_compressed_frame_is_not_opened() {
        let title = with_frame(b"TIT2", None, b"\0Marea baja");
        let title = read_bytes("plain.mp3", &title).unwrap().title;
        assert_eq!(title.as_deref(), Some("Marea baja"));

        let block = vec![b'A'; 1 << 16];
        for (name, start) in [
            (b"TIT2", &b"\0"[..]),
            (b"APIC", &b"\0image/png\0\x03\0"[..]),
        ] {
            // Also one that would fit: nothing of it is read, whatever its length.
            for length in [1 << 20, 2 * TAG_BYTES] {
                let mut packed = ZlibEncoder::new(Vec::new(), Compression::best());
                packed.write_all(start).unwrap();
                for _ in 0..length >> 16 {
                    packed.write_all(&block).unwrap();
                }
                let packed = packed.finish().unwrap();
                assert!(packed.len() < length / 500, "the file is small");
                let song = with_frame(name, Some(start.len() + length), &packed);
                let tags = read_bytes("packed.mp3", &song).unwrap();
                assert_eq!((tags.title, tags.cover), (None, None), "{length}");
            }
        }
    }

    #[test]
    fn a_tag_that_lies_is_as_if_it_were_not_there() {
        // It says that it has 256 MB, and that its title has 4 GB.
        let tag = b"ID3\x03\0\0\x7F\x7F\x7F\x7FTIT2\xFF\xFF\xFF\xFF\0\0\0Marea".repeat(200);
        assert_eq!(read_bytes("long.mp3", &tag).unwrap(), Tags::default());
        let song = b"fLaC\x84\xFF\xFF\xFF\xFF\xFF\xFF\xFF".repeat(20);
        assert_eq!(read_bytes("long.flac", &song).unwrap(), Tags::default());
        // Something that is no song has no tags to look for.
        assert_eq!(
            read_bytes("picture", b"\xFF\xD8\xFF\xE0\0\x10JFIF")
                .unwrap_err()
                .kind,
            ErrorKind::Unsupported
        );
    }
}
