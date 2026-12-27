//! ICO: several sizes of one icon, of which the largest is shown.

use std::io::Cursor;

use image::codecs::ico::IcoDecoder;
use leview_core::formats::FormatId;
use leview_core::{Error, ErrorKind};

use super::{Decoded, bitmap_bits, from_image, png, still};
use crate::failure;

const HEADER: usize = 6;
const ENTRY: usize = 16;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1A\n";

pub fn decode(bytes: &[u8]) -> Result<Decoded, Error> {
    let count = usize::from(u16::from_le_bytes([bytes[4], bytes[5]]));
    let entry = bytes[HEADER..]
        .as_chunks::<ENTRY>()
        .0
        .iter()
        .take(count)
        .max_by_key(|entry| {
            let [width, height, _, _, _, _, bits_low, bits_high, ..] = **entry;
            // Zero is 256.
            let side = |value: u8| if value == 0 { 256 } else { u32::from(value) };
            let bits = u16::from_le_bytes([bits_low, bits_high]);
            (side(width) * side(height), bits)
        })
        .ok_or_else(|| failure(ErrorKind::Damaged, "it has no pictures"))?;
    let [width, height, look @ .., l0, l1, l2, l3, s0, s1, s2, s3] = entry;
    let length = u32::from_le_bytes([*l0, *l1, *l2, *l3]) as usize;
    let start = u32::from_le_bytes([*s0, *s1, *s2, *s3]) as usize;
    let end = start.saturating_add(length).min(bytes.len());
    let picture = bytes
        .get(start..end)
        .filter(|picture| !picture.is_empty())
        .ok_or_else(|| failure(ErrorKind::Damaged, "its picture is not in the file"))?;

    // The decoder of icons takes only the PNG that have 8 bits, red, green, blue and alpha.
    if picture.starts_with(PNG_SIGNATURE) {
        return Ok(Decoded {
            format: FormatId::Ico,
            animated: false,
            ..png(picture)?
        });
    }

    // The decoder chooses the one with more colours, even if it is tiny, so it gets only ours. It also
    // refuses one whose size is not that of its entry, so the entry says the size that the picture has.
    let [width, height] = bitmap_size(picture).unwrap_or([*width, *height]);
    let mut icon = Vec::with_capacity(HEADER + ENTRY + picture.len());
    icon.extend([0, 0, 1, 0, 1, 0]);
    icon.extend([width, height]);
    icon.extend(look);
    icon.extend((picture.len() as u32).to_le_bytes());
    icon.extend(((HEADER + ENTRY) as u32).to_le_bytes());
    icon.extend(picture);
    let decoder = IcoDecoder::new(Cursor::new(&icon)).map_err(from_image)?;
    let decoded = still(FormatId::Ico, decoder)?;
    Ok(Decoded {
        pixel_bits: bitmap_bits(picture).unwrap_or(decoded.pixel_bits),
        ..decoded
    })
}

/// The size that a bitmap says it has, as an entry writes it: zero is 256 or more.
fn bitmap_size(picture: &[u8]) -> Option<[u8; 2]> {
    let number = |place: usize| {
        let bytes = picture.get(place..)?.first_chunk()?;
        Some(u32::from_le_bytes(*bytes))
    };
    // The older header of 12 bytes has smaller numbers.
    if number(0)? < 40 {
        return None;
    }
    // Its height counts the picture and its mask.
    let sides = [number(4)?, number(8)? / 2];
    Some(sides.map(|side| u8::try_from(side).unwrap_or(0)))
}
