//! The files of a camera. What is shown is the photo that the camera made and left inside, as a JPEG, and not a
//! new development of what its sensor saw (decision 0015).

use std::collections::HashSet;

use leview_core::formats::FormatId;
use leview_core::{Error, ErrorKind};
use memchr::memmem;

use super::tiff::ByteOrder;
use super::{Decoded, jpeg, tiff};
use crate::failure;

const COMPRESSION: u64 = 259;
const PHOTOMETRIC: u64 = 262;
const STRIP_PLACES: u64 = 273;
const ORIENTATION: u64 = 274;
const STRIP_LENGTHS: u64 = 279;
const OTHER_IMAGES: u64 = 330;
const JPEG_PLACE: u64 = 513;

/// More images than any camera puts in a file.
const IMAGES: usize = 64;

pub fn decode(bytes: &[u8]) -> Result<Decoded, Error> {
    let structure = Structure::read(bytes, 0);
    // Where a file says that its photos are. Some cameras say it in a part that only they understand, and then
    // they are looked for.
    let said = largest(bytes, structure.photos.iter().copied());
    let found = said.or_else(|| largest(bytes, starts(bytes)));
    let Some(photo) = found else {
        // Some have no JPEG, but a small picture as any other TIFF.
        return if bytes.starts_with(b"II\x2A\0") || bytes.starts_with(b"MM\0\x2A") {
            let picture = tiff::decode(bytes)?;
            Ok(Decoded {
                format: FormatId::Raw,
                pages: 1,
                ..picture
            })
        } else {
            Err(failure(ErrorKind::Unsupported, "it has no photo inside"))
        };
    };
    let turn = structure.orientation.or_else(|| turn_of_canon(bytes));
    let picture = jpeg::decode_turned(&bytes[photo..], turn)?;
    Ok(Decoded {
        format: FormatId::Raw,
        ..picture
    })
}

/// The photo with most pixels, of those that start in these places.
fn largest(bytes: &[u8], places: impl Iterator<Item = usize>) -> Option<usize> {
    places
        .filter_map(|place| Some((pixels(bytes.get(place..)?)?, place)))
        // The first one, if two are equal.
        .max_by_key(|(pixels, place)| (*pixels, usize::MAX - place))
        .map(|(_, place)| place)
}

/// Every place where a JPEG may start.
fn starts(bytes: &[u8]) -> impl Iterator<Item = usize> {
    memmem::find_iter(bytes, b"\xFF\xD8\xFF")
}

/// How many pixels the JPEG that starts here has. Nothing if it is not one, or if it is of the kind without losses
/// in which some cameras keep what the sensor saw.
fn pixels(jpeg: &[u8]) -> Option<u64> {
    const MAX_SEGMENTS: usize = 256;
    let mut rest = jpeg.strip_prefix(&[0xFF, 0xD8])?;
    for _ in 0..MAX_SEGMENTS {
        let [0xFF, marker, after @ ..] = rest else {
            return None;
        };
        if *marker == 0xFF {
            // Filling.
            rest = &rest[1..];
            continue;
        }
        let length = usize::from(u16::from_be_bytes(*after.first_chunk()?));
        let segment = after.get(2..length)?;
        match marker {
            0xC0..=0xC2 => {
                let [8, high, low, wide, narrow, 1 | 3, ..] = segment else {
                    return None;
                };
                let side = |high, low| u64::from(u16::from_be_bytes([high, low]));
                return Some(side(*high, *low) * side(*wide, *narrow)).filter(|count| *count > 0);
            }
            // Tables, information and comments.
            0xC4 | 0xDB | 0xDD | 0xE0..=0xEF | 0xFE => rest = &after[length..],
            _ => return None,
        }
    }
    None
}

/// What a file with the shape of a TIFF says.
#[derive(Default)]
struct Structure {
    photos: Vec<usize>,
    /// How to turn the first image, which the others share.
    orientation: Option<u16>,
}

impl Structure {
    /// Reads the one that starts in `base`. What cannot be read is as if it were not there.
    fn read(bytes: &[u8], base: usize) -> Self {
        let mut this = Self::default();
        let Some(tiff) = bytes.get(base..) else {
            return this;
        };
        let order = match tiff {
            [b'I', b'I', ..] => ByteOrder::Little,
            [b'M', b'M', ..] => ByteOrder::Big,
            _ => return this,
        };
        let mut waiting: Vec<u64> = order.read(tiff, 4, 4).into_iter().collect();
        let mut seen = HashSet::new();
        while let Some(image) = waiting.pop() {
            if image != 0 && seen.len() < IMAGES && seen.insert(image) {
                this.read_image(tiff, order, image, &mut waiting);
            }
        }
        this
    }

    fn read_image(&mut self, tiff: &[u8], order: ByteOrder, image: u64, waiting: &mut Vec<u64>) {
        let image = image as usize;
        let Some(count) = order.read(tiff, image, 2) else {
            return;
        };
        let entries = image + 2;
        // The value of an entry, or the first of them.
        let values = |wanted: u64| -> Option<(usize, usize, usize)> {
            (0..count as usize).find_map(|index| {
                let entry = entries + index * 12;
                (order.read(tiff, entry, 2)? == wanted).then_some(())?;
                let size = match order.read(tiff, entry + 2, 2)? {
                    3 => 2,
                    4 | 13 => 4,
                    _ => return None,
                };
                let count = order.read(tiff, entry + 4, 4)? as usize;
                let place = if count.checked_mul(size)? <= 4 {
                    entry + 8
                } else {
                    order.read(tiff, entry + 8, 4)? as usize
                };
                Some((place, size, count))
            })
        };
        let value = |wanted| {
            let (place, size, count) = values(wanted)?;
            (count > 0).then(|| order.read(tiff, place, size)).flatten()
        };
        if self.orientation.is_none() && image as u64 == order.read(tiff, 4, 4).unwrap_or(0) {
            self.orientation = value(ORIENTATION).and_then(|turn| turn.try_into().ok());
        }
        if let Some(place) = value(JPEG_PLACE) {
            self.photos.push(place as usize);
        }
        // A picture in one piece. What the sensor saw can have the same compression, but not these colours.
        let is_one_piece = values(STRIP_LENGTHS).is_some_and(|(.., count)| count == 1);
        let is_photo = matches!(value(COMPRESSION), Some(6 | 7))
            && matches!(value(PHOTOMETRIC), None | Some(2 | 6));
        if let (true, true, Some(place)) = (is_one_piece, is_photo, value(STRIP_PLACES)) {
            self.photos.push(place as usize);
        }
        if let Some((place, size, count)) = values(OTHER_IMAGES) {
            let others = (0..count.min(IMAGES))
                .filter_map(|index| order.read(tiff, place + index * size, size));
            waiting.extend(others);
        }
        waiting.extend(order.read(tiff, entries + count as usize * 12, 4));
    }
}

/// CR3 has the shape of an MP4, with a small TIFF inside that says how to turn the photo.
fn turn_of_canon(bytes: &[u8]) -> Option<u16> {
    /// It is in the first part of the file.
    const NEAR: usize = 64 << 10;
    const MARK: &[u8] = b"CMT1";
    if bytes.get(4..12) != Some(b"ftypcrx ") {
        return None;
    }
    let head = &bytes[..bytes.len().min(NEAR)];
    let place = head.windows(MARK.len()).position(|part| part == MARK)?;
    Structure::read(bytes, place + MARK.len()).orientation
}
