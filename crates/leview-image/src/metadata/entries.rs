//! Reads the values of a TIFF as they are in the file. EXIF is a TIFF without a picture.
//!
//! The reader of the library takes as much memory as the file asks for, since any number of values can be the same bytes.
//! This one has limits.

use std::io::{self, Read, Seek, SeekFrom};

use leview_core::facts::VALUES;

use super::BLOCK_BYTES;

/// Bytes of a value that are read. What is longer is not for people.
const VALUE_BYTES: u64 = 64 << 10;
/// Of all the values of a file.
const VALUES_BYTES: u64 = 4 << 20;

/// The values that say where the other parts are.
pub const CAPTURE: u16 = 0x8769;
pub const PLACE: u16 = 0x8825;
pub const INTEROP: u16 = 0xA005;
pub const XMP: u16 = 0x02BC;
pub const IPTC: u16 = 0x83BB;

/// How the numbers of more than one byte are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Little,
    Big,
}

impl Order {
    /// A number of up to 8 bytes.
    pub fn number(self, bytes: &[u8]) -> u64 {
        let add = |all: u64, byte: &u8| all << 8 | u64::from(*byte);
        match self {
            Self::Little => bytes.iter().rev().fold(0, add),
            Self::Big => bytes.iter().fold(0, add),
        }
    }

    pub fn short(self, number: u16) -> [u8; 2] {
        match self {
            Self::Little => number.to_le_bytes(),
            Self::Big => number.to_be_bytes(),
        }
    }

    pub fn long(self, number: u32) -> [u8; 4] {
        match self {
            Self::Little => number.to_le_bytes(),
            Self::Big => number.to_be_bytes(),
        }
    }
}

/// The groups of values of a photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    /// The picture.
    Image,
    /// How it was taken.
    Capture,
    /// Where.
    Place,
    Interop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub part: Part,
    pub number: u16,
    /// Of which type it is, by the number that TIFF gives it.
    pub kind: u16,
    /// In the order of the whole.
    pub bytes: Vec<u8>,
    /// Where it was, if it was not beside its number.
    pub place: Option<u64>,
}

/// The values of the first picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entries {
    pub order: Order,
    pub list: Vec<Entry>,
    /// Those that are in it when it is a whole TIFF.
    pub xmp: Option<Vec<u8>>,
    pub iptc: Option<Vec<u8>>,
    /// Those that are too long to be here, or that come after too many.
    pub left_out: Vec<(Part, u16)>,
}

/// Bytes of each number of a type. Nothing if nobody knows it.
pub fn size_of(kind: u16) -> Option<usize> {
    Some(match kind {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 | 16 | 17 | 18 => 8,
        _ => return None,
    })
}

/// Nothing if it is not a TIFF. What cannot be read is left out.
pub fn read(file: &mut (impl Read + Seek)) -> Option<Entries> {
    let mut head = [0; 8];
    file.read_exact(&mut head).ok()?;
    let order = match &head[..2] {
        b"II" => Order::Little,
        b"MM" => Order::Big,
        _ => return None,
    };
    let mut reader = Reader {
        file,
        is_big: false,
        entries: Entries {
            order,
            list: Vec::new(),
            xmp: None,
            iptc: None,
            left_out: Vec::new(),
        },
        seen: 0,
        bytes: 0,
    };
    let start = match order.number(&head[2..4]) {
        42 => order.number(&head[4..8]),
        43 => {
            reader.is_big = true;
            let mut start = [0; 8];
            reader.file.read_exact(&mut start).ok()?;
            order.number(&start)
        }
        _ => return None,
    };
    let mut left = vec![(Part::Image, start)];
    let mut seen = Vec::new();
    while let Some((part, start)) = left.pop() {
        if !seen.contains(&start) {
            seen.push(start);
            // One that is cut leaves the values that it has.
            reader.directory(part, start, &mut left).ok();
        }
    }
    Some(reader.entries)
}

struct Reader<'a, F> {
    file: &'a mut F,
    /// Whether its places have 8 bytes instead of 4.
    is_big: bool,
    entries: Entries,
    seen: usize,
    bytes: u64,
}

impl<F: Read + Seek> Reader<'_, F> {
    fn number(&self, bytes: &[u8]) -> u64 {
        self.entries.order.number(bytes)
    }

    fn directory(&mut self, part: Part, start: u64, left: &mut Vec<(Part, u64)>) -> io::Result<()> {
        let (count, entry) = if self.is_big { (8, 20) } else { (2, 12) };
        self.file.seek(SeekFrom::Start(start))?;
        let mut bytes = [0; 8];
        self.file.read_exact(&mut bytes[..count])?;
        let count = self.number(&bytes[..count]).min(VALUES as u64);
        let mut entries = Vec::new();
        self.file
            .by_ref()
            .take(count * entry)
            .read_to_end(&mut entries)?;
        for bytes in entries.chunks_exact(entry as usize) {
            self.seen += 1;
            if self.seen > VALUES {
                break;
            }
            let number = self.number(&bytes[..2]) as u16;
            let kind = self.number(&bytes[2..4]) as u16;
            let (count, place) = bytes[4..].split_at((bytes.len() - 4) / 2);
            let count = self.number(count);
            let below = match (part, number) {
                (Part::Image, CAPTURE) => Some(Part::Capture),
                (Part::Image, PLACE) => Some(Part::Place),
                (Part::Capture, INTEROP) => Some(Part::Interop),
                _ => None,
            };
            if let Some(below) = below {
                left.push((below, self.number(place)));
                continue;
            }
            // Its place is one of the next ones, so an error does not stop them.
            self.value(part, number, kind, count, place).ok();
        }
        Ok(())
    }

    fn value(
        &mut self,
        part: Part,
        number: u16,
        kind: u16,
        count: u64,
        place: &[u8],
    ) -> io::Result<()> {
        let Some(size) = size_of(kind) else {
            return Ok(());
        };
        let length = count.saturating_mul(size as u64);
        let is_block = part == Part::Image && matches!(number, XMP | IPTC);
        let limit = if is_block { BLOCK_BYTES } else { VALUE_BYTES };
        if length == 0 {
            return Ok(());
        }
        if length > limit || self.bytes + length > VALUES_BYTES {
            self.entries.left_out.push((part, number));
            return Ok(());
        }
        self.bytes += length;
        let mut bytes = vec![0; length as usize];
        let mut far = None;
        if let Some(here) = place.get(..bytes.len()) {
            bytes.copy_from_slice(here);
        } else {
            let start = self.number(place);
            self.file.seek(SeekFrom::Start(start))?;
            self.file.read_exact(&mut bytes)?;
            far = Some(start);
        }
        match number {
            XMP if is_block => self.entries.xmp = Some(bytes),
            IPTC if is_block => self.entries.iptc = Some(bytes),
            _ => self.entries.list.push(Entry {
                part,
                number,
                kind,
                bytes,
                place: far,
            }),
        }
        Ok(())
    }
}
