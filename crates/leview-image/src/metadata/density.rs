//! How many dots per inch a picture says that it has, with which it is printed at its actual size (FR-19).

use leview_core::formats::FormatId;
use leview_core::print;

use super::entries::{Entries, Part};

const INCH: f64 = 25.4;
/// Those of the picture, and what they are of.
const ACROSS: u16 = 0x011A;
const DOWN: u16 = 0x011B;
const UNIT: u16 = 0x0128;
const ORIENTATION: u16 = 0x0112;
/// Bytes at the beginning of a file where its own way of saying it has to be.
const NEAR: usize = 64 << 10;

/// Across and down of the upright picture, in hundredths of dots per inch. What the format itself says goes before its
/// metadata, which some programs forget to change.
pub fn of(bytes: &[u8], format: FormatId, entries: Option<&Entries>) -> Option<[u32; 2]> {
    let own = match format {
        FormatId::Jpeg => of_jpeg(bytes),
        FormatId::Png => of_png(bytes),
        FormatId::Bmp => of_bitmap(bytes),
        _ => None,
    };
    let [across, down] = own.or_else(|| of_entries(entries?))?;
    let [across, down] = print::density(across, down)?;
    let turn = entries.and_then(|entries| number(entries, ORIENTATION));
    let is_on_its_side = turn.is_some_and(|turn| (5.0..=8.0).contains(&turn));
    let sides = if is_on_its_side {
        [down, across]
    } else {
        [across, down]
    };
    Some(sides.map(|side| (side * 100.0).round() as u32))
}

/// The first segment of most files.
fn of_jpeg(bytes: &[u8]) -> Option<[f64; 2]> {
    let block = bytes.strip_prefix(b"\xFF\xD8\xFF\xE0")?.get(2..)?;
    let [_, _, unit, a, b, c, d, ..] = *block.strip_prefix(b"JFIF\0")? else {
        return None;
    };
    let sides = [[a, b], [c, d]].map(|side| f64::from(u16::from_be_bytes(side)));
    match unit {
        1 => Some(sides),
        2 => Some(sides.map(|side| side * 2.54)),
        // It only says the form of each dot.
        _ => None,
    }
}

/// A part that goes before the pixels.
fn of_png(bytes: &[u8]) -> Option<[f64; 2]> {
    let mut rest = bytes.get(8..bytes.len().min(NEAR))?;
    loop {
        let (length, after) = rest.split_first_chunk::<4>()?;
        let (name, after) = after.split_first_chunk::<4>()?;
        match name {
            b"pHYs" => {
                let [a, b, c, d, e, f, g, h, 1, ..] = *after else {
                    return None;
                };
                let sides = [[a, b, c, d], [e, f, g, h]].map(u32::from_be_bytes);
                return Some(sides.map(of_metre));
            }
            b"IDAT" => return None,
            // With the four bytes that check it.
            _ => rest = after.get((u32::from_be_bytes(*length) as usize).checked_add(4)?..)?,
        }
    }
}

fn of_bitmap(bytes: &[u8]) -> Option<[f64; 2]> {
    let number = |place: usize| {
        let four = bytes.get(place..)?.first_chunk()?;
        Some(u32::from_le_bytes(*four))
    };
    // The oldest header does not say it.
    if number(14)? < 40 {
        return None;
    }
    Some([number(38)?, number(42)?].map(of_metre))
}

fn of_metre(dots: u32) -> f64 {
    f64::from(dots) * INCH / 1000.0
}

fn of_entries(entries: &Entries) -> Option<[f64; 2]> {
    let sides = [number(entries, ACROSS)?, number(entries, DOWN)?];
    match number(entries, UNIT) {
        // Without it, they are inches.
        None | Some(2.0) => Some(sides),
        Some(3.0) => Some(sides.map(|side| side * 2.54)),
        Some(_) => None,
    }
}

/// A value of the picture that is only one number.
fn number(entries: &Entries, number: u16) -> Option<f64> {
    let is_it = |part, of| part == Part::Image && of == number;
    let entry = entries
        .list
        .iter()
        .find(|entry| is_it(entry.part, entry.number))?;
    let read = |bytes: &[u8]| entries.order.number(bytes) as f64;
    match entry.kind {
        3 => Some(read(entry.bytes.get(..2)?)),
        4 => Some(read(entry.bytes.get(..4)?)),
        5 => {
            let (above, below) = entry.bytes.get(..8)?.split_at(4);
            Some(read(above) / read(below))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::entries::{Entry, Order};
    use super::*;

    fn entries(unit: Option<u16>, sides: [u32; 2], turn: u16) -> Entries {
        let order = Order::Big;
        let entry = |number, kind, bytes: Vec<u8>| Entry {
            part: Part::Image,
            number,
            kind,
            bytes,
            place: None,
        };
        let ratio = |side: u32| [order.long(side), order.long(1)].concat();
        let mut list = vec![
            entry(ACROSS, 5, ratio(sides[0])),
            entry(DOWN, 5, ratio(sides[1])),
            entry(ORIENTATION, 3, order.short(turn).to_vec()),
        ];
        list.extend(unit.map(|unit| entry(UNIT, 3, order.short(unit).to_vec())));
        Entries {
            order,
            list,
            xmp: None,
            iptc: None,
            left_out: Vec::new(),
        }
    }

    #[test]
    fn each_format_says_it_in_its_own_way() {
        let jpeg = |unit, density: u8| {
            [
                &b"\xFF\xD8\xFF\xE0\0\x10JFIF\0\x01\x02"[..],
                &[unit, 0, density, 0, density, 0, 0],
            ]
            .concat()
        };
        let own = |bytes: &[u8], format| of(bytes, format, None);
        assert_eq!(own(&jpeg(1, 200), FormatId::Jpeg), Some([20_000; 2]));
        assert_eq!(own(&jpeg(2, 100), FormatId::Jpeg), Some([25_400; 2]));
        assert_eq!(own(&jpeg(0, 1), FormatId::Jpeg), None);
        assert_eq!(own(&jpeg(1, 0), FormatId::Jpeg), None);

        let png = |unit: u8| {
            let mut bytes = b"\x89PNG\r\n\x1A\n\0\0\0\x02tEXtab1234\0\0\0\x09pHYs".to_vec();
            bytes.extend([11_811_u32.to_be_bytes(), 5906_u32.to_be_bytes()].concat());
            bytes.push(unit);
            bytes
        };
        assert_eq!(own(&png(1), FormatId::Png), Some([30_000, 15_001]));
        assert_eq!(own(&png(0), FormatId::Png), None);

        let mut bitmap = vec![0; 54];
        bitmap[14] = 40;
        bitmap[38..42].copy_from_slice(&3780_u32.to_le_bytes());
        bitmap[42..46].copy_from_slice(&3780_u32.to_le_bytes());
        assert_eq!(own(&bitmap, FormatId::Bmp), Some([9601; 2]));
        bitmap[14] = 12;
        assert_eq!(own(&bitmap, FormatId::Bmp), None);

        // Any other one, in its metadata.
        let other = |entries: &Entries| of(&[], FormatId::Tiff, Some(entries));
        assert_eq!(other(&entries(Some(2), [300, 300], 1)), Some([30_000; 2]));
        assert_eq!(other(&entries(None, [204, 98], 1)), Some([20_400, 9800]));
        assert_eq!(other(&entries(Some(3), [100, 100], 1)), Some([25_400; 2]));
        assert_eq!(other(&entries(Some(1), [1, 1], 1)), None);
        assert_eq!(other(&entries(Some(2), [0, 0], 1)), None);
        // The picture is upright, and what was across is down.
        assert_eq!(
            other(&entries(Some(2), [200, 100], 6)),
            Some([10_000, 20_000])
        );
    }

    #[test]
    fn what_the_format_says_goes_first_and_what_is_cut_says_nothing() {
        let camera = entries(Some(2), [72, 72], 1);
        let jpeg = b"\xFF\xD8\xFF\xE0\0\x10JFIF\0\x01\x02\x01\x01\x2C\x01\x2C\0\0";
        assert_eq!(of(jpeg, FormatId::Jpeg, Some(&camera)), Some([30_000; 2]));
        for length in 0..18 {
            let cut = of(
                &jpeg[..length.min(jpeg.len())],
                FormatId::Jpeg,
                Some(&camera),
            );
            assert_eq!(cut, Some([7200; 2]), "{length}");
        }
        for length in 0..=34 {
            let png =
                &b"\x89PNG\r\n\x1A\n\xFF\xFF\xFF\xFFtEXtab1234\0\0\0\x09pHYs\0\0\0\0"[..length];
            assert_eq!(of(png, FormatId::Png, None), None);
        }
    }
}
