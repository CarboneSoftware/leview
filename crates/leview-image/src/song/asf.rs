//! The tags of a WMA, which the library does not read. A file is a row of objects: the first one is the header, and
//! has others inside. Each one starts with 16 bytes that say what it is and 8 with its length.

use std::io::{Read, Seek};
use std::time::Duration;

use leview_core::text::cleaned;
use leview_core::{Error, ErrorKind};

use super::{TAG_BYTES, Tags, joined};
use crate::failure;

const HEADER: Kind = kind(0x75B2_2630, 0x668E, 0x11CF, 0xA6D9_00AA_0062_CE6C);
const FILE: Kind = kind(0x8CAB_DCA1, 0xA947, 0x11CF, 0x8EE4_00C0_0C20_5365);
/// Title, author and others, always in the same places.
const DESCRIPTION: Kind = kind(0x75B2_2633, 0x668E, 0x11CF, 0xA6D9_00AA_0062_CE6C);
/// Fields with a name.
const FIELDS: Kind = kind(0xD2D0_A440, 0xE307, 0x11D2, 0x97F0_00A0_C95E_A850);
/// More objects.
const EXTENSION: Kind = kind(0x5FBF_03B5, 0xA92E, 0x11CF, 0x8EE3_00C0_0C20_5365);
/// Fields that can be long, such as a large cover.
const LIBRARY: Kind = kind(0x4423_1C94, 0x9498, 0x49D1, 0xA141_1D13_4E45_7054);

/// In a field, the type of the value that is a text.
const TEXT: u16 = 0;
/// Artists of a song that are read. Each one is compared with the others.
const ARTISTS: usize = 32;
/// The number that says that a picture is the front cover, in every kind of tag.
const FRONT: u8 = 3;

type Kind = [u8; 16];

/// As these numbers are written: the first three backwards.
const fn kind(first: u32, second: u16, third: u16, rest: u64) -> Kind {
    let number = (first.swap_bytes() as u128) << 96
        | (second.swap_bytes() as u128) << 80
        | (third.swap_bytes() as u128) << 64
        | rest as u128;
    number.to_be_bytes()
}

pub fn read(file: &mut (impl Read + Seek), with_cover: bool) -> Result<Tags, Error> {
    let mut start = [0; 30];
    file.read_exact(&mut start)?;
    let mut start = Bytes(&start);
    let length = start.object().filter(|(kind, _)| *kind == HEADER);
    let length = length.map(|(_, length)| length).ok_or_else(damaged)?;
    let mut header = Vec::new();
    file.take(length.min(TAG_BYTES as u64))
        .read_to_end(&mut header)?;
    let mut found = Found::default();
    found.objects(Bytes(&header), with_cover);
    let Found {
        title,
        author,
        artist,
        album_artist,
        album,
        duration,
        cover,
    } = found;
    Ok(Tags {
        title,
        artist: joined(artist.iter().map(String::as_str))
            .or(author)
            .or(album_artist),
        album,
        duration,
        cover: cover.map(|(_, picture)| picture),
    })
}

fn damaged() -> Error {
    failure(ErrorKind::Damaged, "it has no header")
}

#[derive(Default)]
struct Found {
    title: Option<String>,
    author: Option<String>,
    artist: Vec<String>,
    album_artist: Option<String>,
    album: Option<String>,
    duration: Option<Duration>,
    /// What it shows, and its file.
    cover: Option<(u8, Vec<u8>)>,
}

impl Found {
    /// Stops at the first thing that makes no sense, with what it has until then.
    fn objects(&mut self, mut bytes: Bytes<'_>, with_cover: bool) {
        while let Some((kind, length)) = bytes.object() {
            let Some(body) = usize::try_from(length)
                .ok()
                .and_then(|length| bytes.take(length))
            else {
                return;
            };
            let mut body = Bytes(body);
            // A field that is missing leaves the ones before it.
            let _ = match kind {
                FILE => self.file(body),
                DESCRIPTION => self.description(body),
                FIELDS => self.fields(body, with_cover),
                LIBRARY => self.library(body, with_cover),
                EXTENSION => {
                    // There is only one, and it has no other inside.
                    if body.take(22).is_some() && !self.is_inside(&body) {
                        self.objects(body, with_cover);
                    }
                    Some(())
                }
                _ => Some(()),
            };
        }
    }

    /// Whether an extension has another one, which would let a file make this call itself without end.
    fn is_inside(&self, body: &Bytes<'_>) -> bool {
        body.0
            .windows(EXTENSION.len())
            .any(|bytes| bytes == EXTENSION)
    }

    fn file(&mut self, mut body: Bytes<'_>) -> Option<()> {
        body.take(40)?;
        let units = body.long()?;
        body.take(8)?;
        // Players wait that time before they start, and it counts in the duration.
        let wait = body.long()?;
        let length = (units / 10_000).checked_sub(wait)?;
        self.duration = Some(Duration::from_millis(length)).filter(|length| !length.is_zero());
        Some(())
    }

    fn description(&mut self, mut body: Bytes<'_>) -> Option<()> {
        let title = body.short()?;
        let author = body.short()?;
        body.take(6)?;
        self.title = text(body.take(title.into())?).or(self.title.take());
        self.author = text(body.take(author.into())?);
        Some(())
    }

    fn fields(&mut self, mut body: Bytes<'_>, with_cover: bool) -> Option<()> {
        for _ in 0..body.short()? {
            let name = body.short()?;
            let name = body.take(name.into())?;
            let kind = body.short()?;
            let length = body.short()?;
            self.field(name, kind, body.take(length.into())?, with_cover);
        }
        Some(())
    }

    fn library(&mut self, mut body: Bytes<'_>, with_cover: bool) -> Option<()> {
        for _ in 0..body.short()? {
            body.take(4)?;
            let name = body.short()?;
            let kind = body.short()?;
            let length = body.int()?;
            let name = body.take(name.into())?;
            let value = body.take(usize::try_from(length).ok()?)?;
            self.field(name, kind, value, with_cover);
        }
        Some(())
    }

    fn field(&mut self, name: &[u8], kind: u16, value: &[u8], with_cover: bool) {
        let Some(name) = text(name) else {
            return;
        };
        if name == "WM/Picture" {
            if with_cover
                && let Some((shows, file)) = picture(value)
                && self
                    .cover
                    .as_ref()
                    .is_none_or(|(before, _)| *before != FRONT)
            {
                self.cover = Some((shows, file.to_vec()));
            }
            return;
        }
        let Some(value) = (kind == TEXT).then(|| text(value)).flatten() else {
            return;
        };
        match name.as_str() {
            "Title" => self.title = Some(value),
            // Two fields can say the same.
            "Author" if self.artist.len() < ARTISTS && !self.artist.contains(&value) => {
                self.artist.push(value);
            }
            "WM/AlbumArtist" => self.album_artist = Some(value),
            "WM/AlbumTitle" => self.album = Some(value),
            _ => {}
        }
    }
}

/// What it shows, and its file: they come with their type and a description.
fn picture(value: &[u8]) -> Option<(u8, &[u8])> {
    let mut bytes = Bytes(value);
    let [shows] = *bytes.take(1)? else {
        return None;
    };
    let length = usize::try_from(bytes.int()?).ok()?;
    for _ in 0..2 {
        while bytes.short()? != 0 {}
    }
    Some((shows, bytes.take(length)?))
}

/// In UTF-16.
fn text(bytes: &[u8]) -> Option<String> {
    let units: Vec<_> = bytes
        .as_chunks()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .collect();
    cleaned(&String::from_utf16_lossy(&units))
}

/// What is left to read.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    fn number<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn short(&mut self) -> Option<u16> {
        self.number().map(u16::from_le_bytes)
    }

    fn int(&mut self) -> Option<u32> {
        self.number().map(u32::from_le_bytes)
    }

    fn long(&mut self) -> Option<u64> {
        self.number().map(u64::from_le_bytes)
    }

    /// What the next object is, and the length of what comes after this.
    fn object(&mut self) -> Option<(Kind, u64)> {
        let kind = self.number()?;
        let length = self.long()?.checked_sub(24)?;
        Some((kind, length))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    fn object(kind: Kind, body: &[u8]) -> Vec<u8> {
        let length = body.len() as u64 + 24;
        [&kind[..], &length.to_le_bytes(), body].concat()
    }

    fn song(objects: &[Vec<u8>]) -> Vec<u8> {
        let objects = objects.concat();
        let mut song = HEADER.to_vec();
        song.extend((objects.len() as u64 + 30).to_le_bytes());
        song.extend([1, 0, 0, 0, 1, 2]);
        song.extend(objects);
        song.extend([0x55; 100]);
        song
    }

    fn short(length: usize) -> [u8; 2] {
        (length as u16).to_le_bytes()
    }

    fn description(title: &str, author: &str) -> Vec<u8> {
        let (title, author) = (wide(title), wide(author));
        let lengths = [
            short(title.len()),
            short(author.len()),
            [0; 2],
            [0; 2],
            [0; 2],
        ];
        object(
            DESCRIPTION,
            &[&lengths.concat(), &title[..], &author].concat(),
        )
    }

    fn fields(all: &[(&str, u16, Vec<u8>)]) -> Vec<u8> {
        let mut body = short(all.len()).to_vec();
        for (name, kind, value) in all {
            let name = wide(name);
            body.extend(short(name.len()));
            body.extend(name);
            body.extend(kind.to_le_bytes());
            body.extend(short(value.len()));
            body.extend(value);
        }
        object(FIELDS, &body)
    }

    fn cover(shows: u8, file: &[u8]) -> Vec<u8> {
        let length = (file.len() as u32).to_le_bytes();
        [&[shows], &length[..], &wide("image/png"), &wide(""), file].concat()
    }

    /// The object with long fields, inside the extension of the header.
    fn extension(name: &str, value: &[u8]) -> Vec<u8> {
        let name = wide(name);
        let mut body = [short(1), [0; 2], [0; 2], short(name.len()), short(1)].concat();
        body.extend((value.len() as u32).to_le_bytes());
        body.extend(name);
        body.extend(value);
        object(EXTENSION, &[vec![0; 22], object(LIBRARY, &body)].concat())
    }

    fn read_all(song: &[u8]) -> Tags {
        read(&mut Cursor::new(song), true).unwrap()
    }

    #[test]
    fn the_tags_of_a_song_are_read() {
        let mut file = vec![0; 40];
        for field in [50_000_000_u64, 0, 3_000] {
            file.extend(field.to_le_bytes());
        }
        let song = song(&[
            object([9; 16], b"something else"),
            object(FILE, &file),
            description("Marea baja", "Los Faroles"),
            fields(&[
                ("WM/AlbumTitle", TEXT, wide("Costa sur")),
                ("WM/Year", 3, vec![1, 0, 0, 0]),
                ("WM/Picture", 1, cover(4, b"back")),
                ("WM/Picture", 1, cover(3, b"front")),
                ("WM/Picture", 1, cover(5, b"another")),
            ]),
        ]);
        let tags = Tags {
            title: Some("Marea baja".to_owned()),
            artist: Some("Los Faroles".to_owned()),
            album: Some("Costa sur".to_owned()),
            duration: Some(Duration::from_secs(2)),
            cover: Some(b"front".to_vec()),
        };
        assert_eq!(read_all(&song), tags);
        let without = read(&mut Cursor::new(&song), false).unwrap();
        assert_eq!(
            without,
            Tags {
                cover: None,
                ..tags
            }
        );
    }

    #[test]
    fn a_large_cover_and_several_artists_are_read() {
        let large = vec![7; 100_000];
        let song = song(&[
            extension("WM/Picture", &cover(3, &large)),
            fields(&[
                ("Author", TEXT, wide("Ana")),
                ("Author", TEXT, wide("Luis")),
                ("WM/AlbumArtist", TEXT, wide("Varios")),
            ]),
        ]);
        let tags = read_all(&song);
        assert_eq!(tags.cover, Some(large));
        assert_eq!(tags.artist.as_deref(), Some("Ana, Luis"));
        assert_eq!((tags.title, tags.album, tags.duration), (None, None, None));
    }

    #[test]
    fn the_artists_have_an_end() {
        let names: Vec<_> = (0..1_000).map(|number| format!("{number:03}")).collect();
        let all: Vec<_> = names
            .iter()
            .map(|name| ("Author", TEXT, wide(name)))
            .collect();
        let tags = read_all(&song(&[fields(&all)]));
        assert_eq!(tags.artist, Some(names[..ARTISTS].join(", ")));
    }

    #[test]
    fn a_header_that_is_cut_or_lies_ends_well() {
        let song = song(&[
            description("Marea baja", "Los Faroles"),
            fields(&[("WM/Picture", 1, cover(3, b"front"))]),
            extension("WM/Picture", &cover(3, b"front")),
        ]);
        for end in 0..song.len() {
            // What matters is that it does not panic.
            let _ = read(&mut Cursor::new(&song[..end]), true);
            let mut wrong = song.clone();
            wrong[end] = 0xFF;
            let _ = read(&mut Cursor::new(&wrong), true);
        }
        // Extensions inside others, as many as fit.
        let mut nested = Vec::new();
        for _ in 0..2_000 {
            nested = object(EXTENSION, &[vec![0; 22], nested].concat());
        }
        assert_eq!(read_all(&self::song(&[nested])), Tags::default());
        assert!(read(&mut Cursor::new(b"RIFF"), true).is_err());
    }
}
